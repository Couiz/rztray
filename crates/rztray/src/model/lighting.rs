//! Lighting ([`Cap::Lighting`]): brightness and effect per LED region, and
//! the reads and writes behind them, which the settings window and the
//! flyout share.
//!
//! The window drives the lighting families in [`Driver`]: class 0f
//! (rzproto's `light0f`) and class 03 (`light03`: legacy mice, the
//! BlackWidow Chroma boards, the Firefly Hard Edition, the Cynosa Pro's
//! single LED and the Blade and Book keyboards).
//!
//! Most devices store a brightness. A few keep none, and the host dims the
//! effect's colours instead ([`BrightnessKind::Software`]): rztray then
//! remembers, while it runs, the undimmed effect and the percent it last
//! sent for each region, and recognises them when it reads the dimmed
//! effect back. A device read for the first time (or changed by another
//! program) shows 100 % with the colours it holds.
//!
//! Class 03 sets one effect for every LED at once (`03/0a`), which the
//! device cannot report back ([`EffectScope::Whole`]). Its card appears
//! once the device answered class 03 (the read rzproto takes as allowing
//! the write) and says the current effect is not readable; after a pick it
//! shows the effect last set in the window. Brightness is per LED, and a
//! laptop's lid logo and the Cynosa Pro's LED have effects of their own,
//! which read back. The two mice whose host dims class 03 colours (Naga
//! Hex V2, Naga Chroma) show no brightness: with no effect to read there
//! is nothing to dim.

use std::sync::Mutex;

use rzproto::cap::{light03, light0f};
use rzproto::catalog::{BrightnessKind, Cap, EffectMask, LightFamily, Region};
use rzproto::{Colors, Effect, Error, Rgb, Session, SettingKey};

use super::Edit;

/// A lighting family the window reads and writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    /// Class 0f, rzproto's `light0f`.
    L0f,
    /// Class 03 in all its variants, rzproto's `light03`.
    L03,
}

impl Driver {
    /// The driver of a family; `None` for families rzproto does not
    /// implement yet (their controls stay hidden).
    pub fn of(family: LightFamily) -> Option<Driver> {
        match family {
            LightFamily::L0f => Some(Driver::L0f),
            LightFamily::L03
            | LightFamily::L03Single
            | LightFamily::Laptop03
            | LightFamily::Laptop03Direct
            | LightFamily::Laptop03Batch => Some(Driver::L03),
        }
    }
}

/// The entry's lighting the window drives: its first [`Cap::Lighting`]
/// of a family in [`Driver`], class 0f first when it lists both.
#[derive(Clone, Copy, Debug)]
struct Light {
    driver: Driver,
    family: LightFamily,
    regions: &'static [Region],
    effects: EffectMask,
    brightness: BrightnessKind,
}

fn light(caps: &[Cap]) -> Option<Light> {
    let of = |c: &Cap| match *c {
        Cap::Lighting {
            family,
            regions,
            effects,
            brightness,
            ..
        } => Driver::of(family).map(|driver| Light {
            driver,
            family,
            regions,
            effects,
            brightness,
        }),
        _ => None,
    };
    let mut all = caps.iter().filter_map(of);
    let first = all.next()?;
    Some(
        std::iter::once(first)
            .chain(all)
            .find(|l| l.driver == Driver::L0f)
            .unwrap_or(first),
    )
}

fn is_laptop(f: LightFamily) -> bool {
    matches!(
        f,
        LightFamily::Laptop03 | LightFamily::Laptop03Direct | LightFamily::Laptop03Batch
    )
}

/// The regions of the entry's lighting: those it lists, or region 0 (all
/// LEDs) when a class 0f entry lists none. A laptop's VC LED is left out:
/// it takes the backlight's brightness, which rzproto sets on both.
fn regions_of(l: &Light) -> Vec<Region> {
    match (l.driver, l.regions) {
        (Driver::L0f, &[]) => vec![light0f::ALL],
        (Driver::L03, r) => r
            .iter()
            .filter(|r| !(is_laptop(l.family) && r.id == light03::VC_LED))
            .copied()
            .collect(),
        (_, r) => r.to_vec(),
    }
}

/// Whether the window can show a lighting summary, before any reads.
pub fn has_regions(caps: &[Cap]) -> bool {
    light(caps).is_some_and(|l| match (l.driver, l.regions) {
        (Driver::L0f, &[]) => true,
        (Driver::L03, r) => r
            .iter()
            .any(|r| !(is_laptop(l.family) && r.id == light03::VC_LED)),
        (_, r) => !r.is_empty(),
    })
}

/// The LED class 03 sets effects and frames through: the backlight when
/// the entry lists it, else its first region (as `light03::main_region`).
fn main_led(l: &Light) -> Option<u8> {
    if l.regions.iter().any(|r| r.id == light03::BACKLIGHT) {
        Some(light03::BACKLIGHT)
    } else {
        l.regions.first().map(|r| r.id)
    }
}

/// How region `id`'s effect is set and read.
fn scope_of(l: &Light, id: u8) -> EffectScope {
    match l.driver {
        Driver::L0f => EffectScope::Region,
        Driver::L03 if l.family == LightFamily::L03Single => EffectScope::Led,
        Driver::L03 if is_laptop(l.family) && id == light03::LOGO => EffectScope::Logo,
        Driver::L03 if Some(id) == main_led(l) => EffectScope::Whole,
        Driver::L03 => EffectScope::None,
    }
}

/// Whether region `id` has a brightness the window can read: the device
/// stores one, and it is not a laptop's lid logo (on or off only).
fn has_brightness(l: &Light, id: u8) -> bool {
    match (l.driver, l.brightness) {
        (_, BrightnessKind::None) => false,
        (Driver::L0f, _) => true,
        (Driver::L03, BrightnessKind::Software) => false,
        (Driver::L03, BrightnessKind::Hw) => scope_of(l, id) != EffectScope::Logo,
    }
}

/// The region whose brightness the flyout sets: the backlight, else the
/// logo, else the first region. `None` without a brightness.
pub fn quick_region(caps: &[Cap]) -> Option<u8> {
    let l = light(caps)?;
    let regions: Vec<Region> = regions_of(&l)
        .into_iter()
        .filter(|r| has_brightness(&l, r.id))
        .collect();
    ["backlight", "logo"]
        .iter()
        .find_map(|n| regions.iter().find(|r| r.name == *n))
        .or(regions.first())
        .map(|r| r.id)
}

/// The region the flyout names next to its brightness: the
/// [`quick_region`] of an entry with several regions.
pub fn quick_named(caps: &[Cap]) -> Option<Region> {
    let regions = regions_of(&light(caps)?);
    let id = quick_region(caps)?;
    regions
        .iter()
        .find(|r| r.id == id)
        .copied()
        .filter(|_| regions.len() > 1)
}

/// Whether an effect has colours a brightness the host applies can dim.
pub fn has_colors(e: &Effect) -> bool {
    match e {
        Effect::Static(_) | Effect::Ripple(_) | Effect::Reactive { .. } => true,
        Effect::Breathing(c) | Effect::Starlight { colors: c, .. } => *c != Colors::Random,
        _ => false,
    }
}

/// How a region's effect is set and read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectScope {
    /// Its own effect, read and set per region (class 0f).
    Region,
    /// Class 03's effect of every LED at once (`03/0a`): set, never read
    /// back.
    Whole,
    /// A laptop's lid logo: off, static or breathing, in its one colour.
    Logo,
    /// One LED's own effect, in one colour (the Cynosa Pro).
    Led,
    /// No effect of its own: a class 03 LED the whole-device effect
    /// covers.
    None,
}

/// The lid logo's one colour, as rzproto reads it back.
const LOGO_COLOR: Rgb = Rgb(0xff, 0xff, 0xff);

/// One LED region as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionView {
    pub region: Region,
    /// Percent; `None` until read.
    pub brightness: Option<u8>,
    /// `None` until read. With brightness the host applies, the undimmed
    /// effect. For an effect that cannot be read back (`unreadable`), the
    /// one last set in the window, `None` before that.
    pub effect: Option<Effect>,
    /// How its effect is set and read.
    pub scope: EffectScope,
    /// The effect can be set but not read back: the device answered the
    /// read that allows it (class 03's whole-device effect).
    pub unreadable: bool,
}

impl RegionView {
    /// Whether the page shows an effect card for it.
    pub fn effect_shown(&self) -> bool {
        self.effect.is_some() || self.unreadable
    }

    /// Whether its effect's colours can be picked (not the lid logo's).
    pub fn colored(&self) -> bool {
        self.scope != EffectScope::Logo
    }

    /// Whether its effects can have two colours or random ones (not one
    /// LED's or the lid logo's).
    pub fn multicolor(&self) -> bool {
        matches!(self.scope, EffectScope::Region | EffectScope::Whole)
    }

    /// Whether its wave has a speed. Class 03's wave (`03/0a [1, dir]`)
    /// runs at the device's one speed.
    pub fn wave_speed(&self) -> bool {
        self.scope == EffectScope::Region
    }

    /// `e` as this region can show it: the lid logo in its own colour,
    /// one LED breathing in one colour. What the device reads back.
    pub fn fit(&self, e: Effect) -> Effect {
        match (self.scope, e) {
            (EffectScope::Logo, Effect::Static(_)) => Effect::Static(LOGO_COLOR),
            (EffectScope::Logo, Effect::Breathing(_)) => Effect::Breathing(Colors::One(LOGO_COLOR)),
            (EffectScope::Led, Effect::Breathing(Colors::Two(a, _))) => {
                Effect::Breathing(Colors::One(a))
            }
            (EffectScope::Led, Effect::Breathing(Colors::Random)) => {
                Effect::Breathing(Colors::One(Rgb(0, 0xff, 0)))
            }
            (_, e) => e,
        }
    }
}

/// The lighting as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct LightingView {
    /// The effects the entry offers.
    pub effects: EffectMask,
    /// Whether the device stores a brightness.
    pub brightness: BrightnessKind,
    /// Empty without lighting the window drives.
    pub regions: Vec<RegionView>,
}

impl Default for LightingView {
    fn default() -> Self {
        LightingView {
            effects: EffectMask::NONE,
            brightness: BrightnessKind::None,
            regions: Vec::new(),
        }
    }
}

impl LightingView {
    /// Nothing read yet, for the lighting of `caps` the window drives.
    pub fn new(caps: &[Cap]) -> LightingView {
        let Some(l) = light(caps) else {
            return LightingView::default();
        };
        LightingView {
            effects: l.effects,
            brightness: l.brightness,
            regions: regions_of(&l)
                .into_iter()
                .map(|region| RegionView {
                    region,
                    brightness: None,
                    effect: None,
                    scope: scope_of(&l, region.id),
                    unreadable: false,
                })
                .collect(),
        }
    }

    pub fn region(&self, id: u8) -> Option<&RegionView> {
        self.regions.iter().find(|r| r.region.id == id)
    }

    fn region_mut(&mut self, id: u8) -> Option<&mut RegionView> {
        self.regions.iter_mut().find(|r| r.region.id == id)
    }

    /// Stores what the reads of region `id` found (`None`: that read
    /// failed, hide its control).
    pub fn set_read(&mut self, id: u8, brightness: Option<u8>, effect: Option<Effect>) {
        if let Some(r) = self.region_mut(id) {
            r.brightness = brightness;
            r.effect = effect;
            r.unreadable = false;
        }
    }

    /// Stores what the window's load of region `id` found, as [`effect`]
    /// answers: `Some(None)` is an effect that can be set but not read.
    pub fn set_loaded(&mut self, id: u8, brightness: Option<u8>, effect: Option<Option<Effect>>) {
        self.set_read(id, brightness, effect.clone().flatten());
        if let Some(r) = self.region_mut(id) {
            r.unreadable = effect == Some(None);
        }
    }

    /// Whether region `r` takes `e`: the entry's effects, but only off,
    /// static and breathing on the lid logo, and no more than those and
    /// spectrum on one LED. Effects this crate does not model (custom
    /// frames, unknown ids) are never offered.
    pub fn offers_in(&self, r: &RegionView, e: &Effect) -> bool {
        let basic = EffectMask::OFF
            .with(EffectMask::STATIC)
            .with(EffectMask::BREATHING);
        let mask = match r.scope {
            EffectScope::Region | EffectScope::Whole => self.effects,
            EffectScope::Logo => basic,
            EffectScope::Led => EffectMask(self.effects.0 & basic.with(EffectMask::SPECTRUM).0),
            EffectScope::None => EffectMask::NONE,
        };
        effect_flag(e).is_some_and(|f| mask.contains(f))
    }

    /// The regions with something read, in the entry's order: the others
    /// stay hidden.
    pub fn shown(&self) -> Vec<&RegionView> {
        self.regions
            .iter()
            .filter(|r| r.brightness.is_some() || r.effect_shown())
            .collect()
    }

    /// Whether the page shows a zone picker: more than one region was read.
    pub fn picker(&self) -> bool {
        self.shown().len() > 1
    }

    /// The regions whose controls the page shows: with a picker, the
    /// picked one (the first when `picked` is not shown); without, the
    /// one region read.
    pub fn focus(&self, picked: Option<u8>) -> Vec<&RegionView> {
        let shown = self.shown();
        if shown.len() <= 1 {
            return shown;
        }
        let at = shown
            .iter()
            .position(|r| Some(r.region.id) == picked)
            .unwrap_or(0);
        vec![shown[at]]
    }

    /// Whether `r`'s effect is the only one the device has and covers
    /// every LED (class 03's whole-device effect, without a lid logo or
    /// LED of its own beside it).
    pub fn covers_all(&self, r: &RegionView) -> bool {
        r.scope == EffectScope::Whole
            && !self
                .regions
                .iter()
                .any(|o| matches!(o.scope, EffectScope::Logo | EffectScope::Led))
    }

    /// The regions whose effect cards the page shows: the focused ones
    /// with an effect, and an effect that covers every LED whichever zone
    /// is picked.
    pub fn effect_cards(&self, picked: Option<u8>) -> Vec<&RegionView> {
        let mut out: Vec<&RegionView> = self
            .focus(picked)
            .into_iter()
            .filter(|r| r.effect_shown())
            .collect();
        for r in self.shown() {
            if r.effect_shown()
                && self.covers_all(r)
                && !out.iter().any(|o| o.region.id == r.region.id)
            {
                out.push(r);
            }
        }
        out
    }

    /// Whether region `r`'s brightness has a control: it was read, and
    /// with brightness the host applies, its effect has colours to dim.
    pub fn brightness_shown(&self, r: &RegionView) -> bool {
        r.brightness.is_some()
            && match self.brightness {
                BrightnessKind::Hw => true,
                BrightnessKind::Software => r.effect.as_ref().is_some_and(has_colors),
                BrightnessKind::None => false,
            }
    }
}

/// The [`EffectMask`] bit of an effect.
pub fn effect_flag(e: &Effect) -> Option<EffectMask> {
    Some(match e {
        Effect::Off => EffectMask::OFF,
        Effect::Static(_) => EffectMask::STATIC,
        Effect::Breathing(_) => EffectMask::BREATHING,
        Effect::Spectrum => EffectMask::SPECTRUM,
        Effect::Wave { .. } => EffectMask::WAVE,
        Effect::Reactive { .. } => EffectMask::REACTIVE,
        Effect::Ripple(_) => EffectMask::RIPPLE,
        Effect::Starlight { .. } => EffectMask::STARLIGHT,
        Effect::Wheel(_) => EffectMask::WHEEL,
        Effect::CustomFrame | Effect::Other { .. } => return None,
    })
}

/// One lighting change.
#[derive(Clone, Debug, PartialEq)]
pub enum LightingEdit {
    /// Percent.
    Brightness {
        region: u8,
        percent: u8,
    },
    Effect {
        region: u8,
        effect: Effect,
    },
    /// An effect that cannot be read back, as it was before the window
    /// first set it: not known. What undoing that first pick goes back
    /// to; it writes nothing, since there is nothing known to restore.
    Unread {
        region: u8,
    },
}

impl LightingEdit {
    /// The setting it changes: class 0f's selector, which tells regions,
    /// brightness and effect apart (class 03 writes go through rzproto's
    /// own selectors).
    pub fn key(&self) -> SettingKey {
        match *self {
            LightingEdit::Brightness { region, .. } => light0f::key(region, false),
            LightingEdit::Effect { region, .. } | LightingEdit::Unread { region } => {
                light0f::key(region, true)
            }
        }
    }

    pub fn region(&self) -> u8 {
        match *self {
            LightingEdit::Brightness { region, .. }
            | LightingEdit::Effect { region, .. }
            | LightingEdit::Unread { region } => region,
        }
    }
}

impl Edit for LightingEdit {
    type Target = LightingView;

    fn apply(&self, v: &mut LightingView) {
        let Some(r) = v.region_mut(self.region()) else {
            return;
        };
        match self {
            LightingEdit::Brightness { percent, .. } => {
                if let Some(b) = r.brightness.as_mut() {
                    *b = *percent;
                }
            }
            LightingEdit::Effect { effect, .. } => {
                if r.effect.is_some() || r.unreadable {
                    r.effect = Some(effect.clone());
                }
            }
            LightingEdit::Unread { .. } => {
                if r.unreadable {
                    r.effect = None;
                }
            }
        }
    }

    /// Unread (or no such region): `self`, so there is nothing to change
    /// or undo. An effect that cannot be read back and was not set yet:
    /// [`LightingEdit::Unread`].
    fn current(&self, v: &LightingView) -> LightingEdit {
        let r = v.region(self.region());
        match self {
            LightingEdit::Brightness { region, percent } => LightingEdit::Brightness {
                region: *region,
                percent: r.and_then(|r| r.brightness).unwrap_or(*percent),
            },
            LightingEdit::Effect { region, .. } if r.is_some_and(|r| r.unreadable) => {
                match r.and_then(|r| r.effect.clone()) {
                    Some(effect) => LightingEdit::Effect {
                        region: *region,
                        effect,
                    },
                    None => LightingEdit::Unread { region: *region },
                }
            }
            LightingEdit::Effect { region, effect } => LightingEdit::Effect {
                region: *region,
                effect: r.and_then(|r| r.effect.as_ref()).unwrap_or(effect).clone(),
            },
            LightingEdit::Unread { region } => {
                match r.filter(|r| r.unreadable).and_then(|r| r.effect.clone()) {
                    Some(effect) => LightingEdit::Effect {
                        region: *region,
                        effect,
                    },
                    None => self.clone(),
                }
            }
        }
    }
}

// ---- brightness the host applies ------------------------------------------------

/// What rztray last sent to a region whose brightness it applies: the
/// undimmed effect and the percent.
#[derive(Clone, Debug, PartialEq)]
struct Dimmed {
    product: u16,
    region: u8,
    percent: u8,
    base: Effect,
}

/// For as long as rztray runs; the window and the flyout share it.
static DIMMED: Mutex<Vec<Dimmed>> = Mutex::new(Vec::new());

/// The percent and undimmed effect behind `read`: what was last sent, when
/// the device still shows it; else 100 % and `read` itself.
fn recall_in(list: &[Dimmed], product: u16, region: u8, read: &Effect) -> (u8, Effect) {
    list.iter()
        .find(|d| d.product == product && d.region == region && d.base.scaled(d.percent) == *read)
        .map_or_else(|| (100, read.clone()), |d| (d.percent, d.base.clone()))
}

fn remember_in(list: &mut Vec<Dimmed>, product: u16, region: u8, percent: u8, base: &Effect) {
    list.retain(|d| d.product != product || d.region != region);
    list.push(Dimmed {
        product,
        region,
        percent,
        base: base.clone(),
    });
}

fn dimmed() -> std::sync::MutexGuard<'static, Vec<Dimmed>> {
    DIMMED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads region `region`'s effect: the percent and the undimmed effect.
fn read_dimmed(s: &mut Session, region: u8) -> rzproto::Result<(u8, Effect)> {
    let read = light0f::effect(s, region)?;
    Ok(recall_in(&dimmed(), s.info().product, region, &read))
}

/// Sends `base` dimmed to `percent`, and remembers both.
fn write_dimmed(s: &mut Session, region: u8, base: &Effect, percent: u8) -> rzproto::Result<()> {
    light0f::set_effect_scaled(s, region, base, percent)?;
    remember_in(&mut dimmed(), s.info().product, region, percent, base);
    Ok(())
}

// ---- reads and writes -------------------------------------------------------------

/// The driver and brightness of the session's entry.
fn driven(s: &Session) -> rzproto::Result<(Driver, BrightnessKind)> {
    light(s.info().caps)
        .map(|l| (l.driver, l.brightness))
        .ok_or_else(|| Error::Unsupported("lighting rztray does not drive yet".into()))
}

fn no_brightness() -> Error {
    Error::Unsupported("this device has no brightness setting".into())
}

/// Class 03 with brightness the host applies: the effect it would dim
/// cannot be read back.
fn no_class03_dimming() -> Error {
    Error::Unsupported(
        "this device keeps no brightness, and its effect cannot be read back to dim".into(),
    )
}

/// The brightness of `region`, in percent.
pub fn brightness(s: &mut Session, region: u8) -> rzproto::Result<u8> {
    match driven(s)? {
        (_, BrightnessKind::None) => Err(no_brightness()),
        (Driver::L0f, BrightnessKind::Hw) => light0f::brightness(s, region),
        (Driver::L0f, BrightnessKind::Software) => Ok(read_dimmed(s, region)?.0),
        (Driver::L03, BrightnessKind::Hw) => light03::brightness(s, region),
        (Driver::L03, BrightnessKind::Software) => Err(no_class03_dimming()),
    }
}

/// The brightness the flyout shows: as [`brightness`], but none when the
/// host applies it and the effect has no colours to dim.
pub fn quick_brightness(s: &mut Session, region: u8) -> rzproto::Result<u8> {
    match driven(s)? {
        (Driver::L0f, BrightnessKind::Software) => match read_dimmed(s, region)? {
            (p, e) if has_colors(&e) => Ok(p),
            _ => Err(Error::Unsupported(
                "the effect has no colours to dim".into(),
            )),
        },
        _ => brightness(s, region),
    }
}

/// The effect of `region` (with brightness the host applies, undimmed).
/// `None`: the effect can be set but not read back (class 03's
/// whole-device effect, once the device answered the read that allows
/// it).
pub fn effect(s: &mut Session, region: u8) -> rzproto::Result<Option<Effect>> {
    match driven(s)? {
        (Driver::L0f, BrightnessKind::Software) => Ok(Some(read_dimmed(s, region)?.1)),
        (Driver::L0f, _) => light0f::effect(s, region).map(Some),
        (Driver::L03, _) => light03::effect(s, region),
    }
}

/// Sets the brightness of `region`. With brightness the host applies, the
/// effect the device shows is sent again, dimmed.
pub fn set_brightness(s: &mut Session, region: u8, percent: u8) -> rzproto::Result<()> {
    match driven(s)? {
        (_, BrightnessKind::None) => Err(no_brightness()),
        (Driver::L0f, BrightnessKind::Hw) => light0f::set_brightness(s, region, percent),
        (Driver::L0f, BrightnessKind::Software) => {
            let (_, base) = read_dimmed(s, region)?;
            write_dimmed(s, region, &base, percent)
        }
        (Driver::L03, BrightnessKind::Hw) => light03::set_brightness(s, region, percent),
        (Driver::L03, BrightnessKind::Software) => Err(no_class03_dimming()),
    }
}

/// Sets the effect of `region`. With brightness the host applies, dimmed
/// to the brightness it has now (class 0f; class 03 sends it undimmed).
pub fn set_effect(s: &mut Session, region: u8, effect: &Effect) -> rzproto::Result<()> {
    match driven(s)? {
        (Driver::L0f, BrightnessKind::Software) => {
            let (percent, _) = read_dimmed(s, region)?;
            write_dimmed(s, region, effect, percent)
        }
        (Driver::L0f, _) => light0f::set_effect(s, region, effect),
        (Driver::L03, _) => light03::set_effect(s, region, effect),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{History, Write};
    use rzproto::catalog::{self, Category};
    use rzproto::{Direction, Rgb, Speed};

    fn keyboard() -> LightingView {
        let info = catalog::by_pid(rzproto::KBD_PID_WIRED).unwrap();
        let mut v = LightingView::new(info.caps);
        v.set_read(0, Some(50), Some(Effect::Spectrum));
        v
    }

    fn brightness(percent: u8) -> LightingEdit {
        LightingEdit::Brightness { region: 0, percent }
    }

    const fn region(id: u8, name: &'static str) -> Region {
        Region { id, name }
    }

    static MOUSE_REGIONS: [Region; 3] = [
        region(1, "scroll-wheel"),
        region(4, "logo"),
        region(0x0a, "underglow"),
    ];

    fn lighting(
        family: LightFamily,
        regions: &'static [Region],
        brightness: BrightnessKind,
    ) -> Cap {
        Cap::Lighting {
            family,
            regions,
            effects: EffectMask::OFF
                .with(EffectMask::STATIC)
                .with(EffectMask::SPECTRUM),
            brightness,
            matrix: None,
        }
    }

    #[test]
    fn regions_and_effects_come_from_the_entry() {
        let v = keyboard();
        assert_eq!(v.regions.len(), 1);
        assert_eq!(v.region(0).unwrap().region.name, "backlight");
        assert_eq!(v.brightness, BrightnessKind::Hw);
        let r = v.region(0).unwrap();
        assert_eq!(r.scope, EffectScope::Region);
        assert!(r.wave_speed());
        assert!(r.colored() && r.multicolor() && !r.unreadable);
        assert!(v.offers_in(r, &Effect::Wheel(Direction::Left)));
        assert!(v.offers_in(r, &Effect::Static(Rgb(1, 2, 3))));
        assert!(!v.offers_in(r, &Effect::CustomFrame), "Synapse's frames");
        assert!(!v.offers_in(
            r,
            &Effect::Other {
                id: 9,
                data: Vec::new()
            }
        ));
        let mouse = catalog::by_pid(rzproto::PID_WIRED).unwrap();
        assert_eq!(LightingView::new(mouse.caps), LightingView::default());
    }

    #[test]
    fn entries_without_regions_have_region_0() {
        let mat = [lighting(LightFamily::L0f, &[], BrightnessKind::Hw)];
        let v = LightingView::new(&mat);
        assert_eq!(v.regions.len(), 1);
        assert_eq!(v.regions[0].region, light0f::ALL);
        assert_eq!(quick_region(&mat), Some(0));
        // Every class 0f entry of the catalog without regions gets it.
        let mats = catalog::all().filter(|i| {
            i.caps.iter().any(|c| {
                matches!(
                    c,
                    Cap::Lighting {
                        family: LightFamily::L0f,
                        regions: &[],
                        ..
                    }
                )
            })
        });
        for info in mats {
            assert_eq!(
                LightingView::new(info.caps).regions.len(),
                1,
                "{}",
                info.name
            );
        }
    }

    #[test]
    fn every_class_03_family_has_a_driver() {
        for f in [
            LightFamily::L03,
            LightFamily::L03Single,
            LightFamily::Laptop03,
            LightFamily::Laptop03Direct,
            LightFamily::Laptop03Batch,
        ] {
            assert_eq!(Driver::of(f), Some(Driver::L03), "{f:?}");
        }
        assert_eq!(Driver::of(LightFamily::L0f), Some(Driver::L0f));
        // An entry with class 03 lighting for some LEDs and class 0f for
        // the rest: the class 0f regions, as before class 03 had a driver.
        let both = [
            lighting(LightFamily::L03, &MOUSE_REGIONS[..1], BrightnessKind::Hw),
            lighting(LightFamily::L0f, &MOUSE_REGIONS[1..], BrightnessKind::Hw),
        ];
        let v = LightingView::new(&both);
        let ids: Vec<u8> = v.regions.iter().map(|r| r.region.id).collect();
        assert_eq!(ids, [4, 0x0a]);
    }

    /// The class 03 entry of `pid`, read: brightness where the device keeps
    /// one, the effects that read back, and the whole-device effect
    /// answered (set but not read).
    fn class03(pid: u16) -> LightingView {
        let info = catalog::by_pid(pid).unwrap();
        let mut v = LightingView::new(info.caps);
        let ids: Vec<(u8, EffectScope)> =
            v.regions.iter().map(|r| (r.region.id, r.scope)).collect();
        let hw = v.brightness == BrightnessKind::Hw;
        for (id, scope) in ids {
            let b = (hw && scope != EffectScope::Logo).then_some(60);
            let e = match scope {
                EffectScope::Whole => Some(None),
                EffectScope::Logo => Some(Some(Effect::Off)),
                EffectScope::Led => Some(Some(Effect::Static(Rgb(1, 2, 3)))),
                _ => None,
            };
            v.set_loaded(id, b, e);
        }
        v
    }

    fn scopes(v: &LightingView) -> Vec<(u8, EffectScope)> {
        v.regions.iter().map(|r| (r.region.id, r.scope)).collect()
    }

    #[test]
    fn class_03_regions_and_scopes() {
        use EffectScope::*;
        // BlackWidow Chroma: one effect for the board, brightness for the
        // backlight and the logo.
        let bw = class03(0x0203);
        assert_eq!(scopes(&bw), [(5, Whole), (4, None)]);
        assert!(bw.picker());
        let cards = |v: &LightingView, picked| {
            v.effect_cards(picked)
                .iter()
                .map(|r| r.region.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(cards(&bw, Some(5)), [5]);
        assert_eq!(cards(&bw, Some(4)), [5], "the effect covers the logo too");
        assert!(bw.covers_all(bw.region(5).unwrap()));
        assert!(!bw.region(5).unwrap().wave_speed(), "03/0a sends no speed");
        // Mamba Elite: the first region carries the effect.
        let elite = class03(0x0046);
        assert_eq!(scopes(&elite), [(1, Whole), (4, None), (0x0b, None)]);
        assert_eq!(cards(&elite, Some(0x0b)), [1]);
        // Blade 18: the lid logo has its own effect; the VC LED follows
        // the backlight and is not shown.
        let blade = class03(0x02c7);
        assert_eq!(scopes(&blade), [(4, Logo), (5, Whole)]);
        assert!(!blade.covers_all(blade.region(5).unwrap()));
        assert_eq!(cards(&blade, Some(4)), [4]);
        assert_eq!(cards(&blade, Some(5)), [5]);
        assert_eq!(blade.region(4).unwrap().brightness, Option::None);
        // Cynosa Pro: one LED, read back.
        let cynosa = class03(0x028e);
        assert_eq!(scopes(&cynosa), [(5, Led)]);
        assert!(!cynosa.region(5).unwrap().unreadable);
        // Naga Chroma: the host would dim colours it cannot read: an
        // effect only.
        let naga = class03(0x0053);
        assert_eq!(scopes(&naga), [(1, Whole), (4, None), (0x0a, None)]);
        assert_eq!(naga.shown().len(), 1);
        assert!(naga.region(1).unwrap().unreadable);
        assert_eq!(naga.region(1).unwrap().brightness, Option::None);
        assert_eq!(
            quick_region(catalog::by_pid(0x0053).unwrap().caps),
            Option::None
        );
    }

    #[test]
    fn every_class_03_entry_gets_a_page() {
        let mut n = 0;
        for info in catalog::all() {
            let Some(l) = light(info.caps) else { continue };
            if l.driver != Driver::L03 {
                continue;
            }
            n += 1;
            let v = LightingView::new(info.caps);
            // Exactly one region carries the effect of every LED or of the
            // one LED, and it is the main LED rzproto picks.
            let main: Vec<&RegionView> = v
                .regions
                .iter()
                .filter(|r| matches!(r.scope, EffectScope::Whole | EffectScope::Led))
                .collect();
            assert_eq!(main.len(), 1, "{}", info.name);
            assert_eq!(Some(main[0].region.id), main_led(&l), "{}", info.name);
            if is_laptop(l.family) {
                assert_eq!(main[0].region.id, light03::BACKLIGHT, "{}", info.name);
                assert_eq!(quick_region(info.caps), Some(light03::BACKLIGHT));
            }
            assert!(
                !v.regions.iter().any(|r| r.region.id == light03::VC_LED),
                "{}",
                info.name
            );
            // Read, it shows something.
            assert!(!class03(info.pid).shown().is_empty(), "{}", info.name);
        }
        assert!(n >= 40, "{n}");
    }

    #[test]
    fn region_effects_and_colours() {
        let blade = class03(0x02c7);
        let logo = blade.region(4).unwrap();
        let back = blade.region(5).unwrap();
        let red = Effect::Static(Rgb(255, 0, 0));
        assert!(blade.offers_in(logo, &Effect::Off));
        assert!(blade.offers_in(logo, &red));
        assert!(blade.offers_in(logo, &Effect::Breathing(Colors::Random)));
        assert!(!blade.offers_in(logo, &Effect::Spectrum));
        assert!(blade.offers_in(back, &Effect::Ripple(Rgb(1, 1, 1))));
        assert!(!blade.offers_in(back, &Effect::Wheel(Direction::Left)));
        assert!(!logo.colored() && !logo.multicolor());
        assert_eq!(logo.fit(red.clone()), Effect::Static(LOGO_COLOR));
        assert_eq!(
            logo.fit(Effect::Breathing(Colors::Two(Rgb(1, 1, 1), Rgb(2, 2, 2)))),
            Effect::Breathing(Colors::One(LOGO_COLOR))
        );
        assert_eq!(back.fit(red.clone()), red);

        let cynosa = class03(0x028e);
        let led = cynosa.region(5).unwrap();
        assert!(led.colored() && !led.multicolor());
        assert!(cynosa.offers_in(led, &Effect::Spectrum));
        assert!(!cynosa.offers_in(led, &Effect::Ripple(Rgb(1, 1, 1))));
        assert_eq!(
            led.fit(Effect::Breathing(Colors::Two(Rgb(1, 1, 1), Rgb(2, 2, 2)))),
            Effect::Breathing(Colors::One(Rgb(1, 1, 1)))
        );

        // The Mamba Elite lists no ripple; its logo has no effect.
        let elite = class03(0x0046);
        assert!(!elite.offers_in(elite.region(1).unwrap(), &Effect::Ripple(Rgb(1, 1, 1))));
        assert!(!elite.offers_in(elite.region(4).unwrap(), &Effect::Off));
    }

    #[test]
    fn unreadable_effects_show_what_was_set_and_undo_to_unknown() {
        let mut v = class03(0x0203);
        let mut h = History::<LightingEdit>::default();
        assert_eq!(v.region(5).unwrap().effect, None, "not readable");
        let red = LightingEdit::Effect {
            region: 5,
            effect: Effect::Static(Rgb(255, 0, 0)),
        };
        // The first pick is written although nothing was read.
        let w = h.apply(&mut v, red.clone()).unwrap();
        assert_eq!(w.before, LightingEdit::Unread { region: 5 });
        assert_eq!(
            v.region(5).unwrap().effect,
            Some(Effect::Static(Rgb(255, 0, 0)))
        );
        assert_eq!(h.apply(&mut v, red.clone()), None, "the same again");
        let spectrum = LightingEdit::Effect {
            region: 5,
            effect: Effect::Spectrum,
        };
        assert_eq!(h.apply(&mut v, spectrum).unwrap().before, red);
        // Undo goes back to red, then to not known (which writes nothing).
        assert_eq!(h.undo(&mut v).unwrap().change, red);
        let w = h.undo(&mut v).unwrap();
        assert_eq!(w.change, LightingEdit::Unread { region: 5 });
        assert_eq!(v.region(5).unwrap().effect, None);
        assert!(v.region(5).unwrap().effect_shown(), "the card stays");
        h.redo(&mut v);
        assert_eq!(
            v.region(5).unwrap().effect,
            Some(Effect::Static(Rgb(255, 0, 0)))
        );
        // A failed first write shows "not readable" again.
        let mut v = class03(0x0203);
        let w = History::<LightingEdit>::default()
            .apply(&mut v, red.clone())
            .unwrap();
        w.failed(&mut v);
        assert_eq!(v.region(5).unwrap().effect, None);
        // A region whose read failed takes nothing, a picked one included.
        let mut v = class03(0x0203);
        v.set_loaded(5, None, None);
        assert_eq!(h.apply(&mut v, red), None);
        assert_eq!(
            h.apply(&mut v, LightingEdit::Unread { region: 5 }),
            None,
            "nothing to forget"
        );
        assert!(!v.region(5).unwrap().effect_shown());
    }

    #[test]
    fn the_flyout_sets_the_main_region() {
        let kbd = catalog::by_pid(rzproto::KBD_PID_WIRED).unwrap();
        assert_eq!(quick_region(kbd.caps), Some(0), "the backlight");
        let mouse = [lighting(
            LightFamily::L0f,
            &MOUSE_REGIONS,
            BrightnessKind::Hw,
        )];
        assert_eq!(quick_region(&mouse), Some(4), "the logo");
        assert_eq!(quick_named(&mouse), Some(MOUSE_REGIONS[1]));
        assert_eq!(quick_named(kbd.caps), None, "one region");
        let wheel = [lighting(
            LightFamily::L0f,
            &MOUSE_REGIONS[..1],
            BrightnessKind::Software,
        )];
        assert_eq!(quick_region(&wheel), Some(1), "the first region");
        let none = [lighting(
            LightFamily::L0f,
            &MOUSE_REGIONS,
            BrightnessKind::None,
        )];
        assert_eq!(quick_region(&none), None);
        // Class 03: the logo of a legacy mouse, a laptop's backlight (its
        // lid logo has no brightness).
        let l03 = [lighting(
            LightFamily::L03,
            &MOUSE_REGIONS,
            BrightnessKind::Hw,
        )];
        assert_eq!(quick_region(&l03), Some(4));
        static LID_FIRST: [Region; 2] = [region(4, "logo"), region(5, "backlight")];
        let laptop = [lighting(
            LightFamily::Laptop03Direct,
            &LID_FIRST,
            BrightnessKind::Hw,
        )];
        assert_eq!(quick_region(&laptop), Some(5));
        let lid_only = [lighting(
            LightFamily::Laptop03,
            &LID_FIRST[..1],
            BrightnessKind::Hw,
        )];
        assert_eq!(quick_region(&lid_only), None);
        // Every keyboard with lighting: its backlight.
        for info in catalog::all().filter(|i| i.category == Category::Keyboard) {
            let Some(l) = light(info.caps) else { continue };
            if l.brightness == BrightnessKind::None {
                continue;
            }
            let id = quick_region(info.caps).unwrap();
            let regions = regions_of(&l);
            let r = regions.iter().find(|r| r.id == id).unwrap();
            assert!(
                r.name == "backlight" || !l.regions.iter().any(|r| r.name == "backlight"),
                "{}",
                info.name
            );
        }
    }

    #[test]
    fn a_picker_once_two_regions_were_read() {
        let caps = [lighting(
            LightFamily::L0f,
            &MOUSE_REGIONS,
            BrightnessKind::Hw,
        )];
        let mut v = LightingView::new(&caps);
        assert!(v.shown().is_empty() && v.focus(None).is_empty());
        // One region answered: no picker, that region.
        v.set_read(4, Some(30), None);
        assert!(!v.picker());
        let ids = |r: Vec<&RegionView>| r.iter().map(|r| r.region.id).collect::<Vec<_>>();
        assert_eq!(ids(v.focus(Some(1))), [4]);
        // Two: the picked one, else the first shown.
        v.set_read(0x0a, None, Some(Effect::Spectrum));
        assert!(v.picker());
        assert_eq!(ids(v.focus(Some(0x0a))), [0x0a]);
        assert_eq!(ids(v.focus(Some(1))), [4], "region 1 is not shown");
        assert_eq!(ids(v.focus(None)), [4]);
        // Class 0f effect cards follow the picker only.
        assert_eq!(ids(v.effect_cards(Some(0x0a))), [0x0a]);
        assert!(v.effect_cards(Some(4)).is_empty());
    }

    #[test]
    fn software_brightness_shows_with_colours_only() {
        let caps = [lighting(
            LightFamily::L0f,
            &MOUSE_REGIONS,
            BrightnessKind::Software,
        )];
        let mut v = LightingView::new(&caps);
        v.set_read(1, Some(100), Some(Effect::Static(Rgb(1, 2, 3))));
        v.set_read(4, Some(100), Some(Effect::Spectrum));
        v.set_read(0x0a, Some(100), Some(Effect::Breathing(Colors::Random)));
        let shown: Vec<bool> = v.regions.iter().map(|r| v.brightness_shown(r)).collect();
        assert_eq!(shown, [true, false, false]);
        // Stored brightness: whatever the effect.
        let mut kbd = keyboard();
        assert!(kbd.brightness_shown(&kbd.regions[0]));
        kbd.set_read(0, None, Some(Effect::Spectrum));
        assert!(!kbd.brightness_shown(&kbd.regions[0]), "not read");
    }

    #[test]
    fn colours_to_dim() {
        let c = Rgb(1, 2, 3);
        for e in [
            Effect::Static(c),
            Effect::Ripple(c),
            Effect::Reactive {
                color: c,
                speed: Speed::Fast,
            },
            Effect::Breathing(Colors::Two(c, c)),
            Effect::Starlight {
                colors: Colors::One(c),
                speed: Speed::Slow,
            },
        ] {
            assert!(has_colors(&e), "{e}");
            assert_ne!(e.scaled(50), e, "{e}");
        }
        for e in [
            Effect::Off,
            Effect::Spectrum,
            Effect::Wheel(Direction::Left),
            Effect::Breathing(Colors::Random),
            Effect::CustomFrame,
        ] {
            assert!(!has_colors(&e), "{e}");
            assert_eq!(e.scaled(50), e, "{e}");
        }
    }

    #[test]
    fn dimmed_effects_are_recognised() {
        let base = Effect::Static(Rgb(200, 100, 0));
        let mut list = Vec::new();
        // Nothing sent yet: what the device shows, at 100 %.
        assert_eq!(recall_in(&list, 5, 1, &base), (100, base.clone()));
        remember_in(&mut list, 5, 1, 25, &base);
        let dim = base.scaled(25);
        assert_eq!(recall_in(&list, 5, 1, &dim), (25, base.clone()));
        // Off: black keeps its colour too.
        remember_in(&mut list, 5, 1, 0, &base);
        assert_eq!(list.len(), 1, "one per region");
        let black = Effect::Static(Rgb(0, 0, 0));
        assert_eq!(recall_in(&list, 5, 1, &black), (0, base.clone()));
        // Another region, another product, or an effect set elsewhere.
        assert_eq!(recall_in(&list, 5, 4, &black), (100, black.clone()));
        assert_eq!(recall_in(&list, 6, 1, &black), (100, black.clone()));
        let other = Effect::Static(Rgb(1, 1, 1));
        assert_eq!(recall_in(&list, 5, 1, &other), (100, other));
    }

    #[test]
    fn undo_and_redo() {
        let mut v = keyboard();
        let mut h = History::<LightingEdit>::default();
        assert_eq!(h.apply(&mut v, brightness(50)), None, "no-op");
        h.apply(&mut v, brightness(80));
        let red = LightingEdit::Effect {
            region: 0,
            effect: Effect::Static(Rgb(255, 0, 0)),
        };
        h.apply(&mut v, red.clone());
        assert_eq!(
            v.region(0).unwrap().effect,
            Some(Effect::Static(Rgb(255, 0, 0)))
        );
        assert_eq!(
            h.undo(&mut v),
            Some(Write {
                change: LightingEdit::Effect {
                    region: 0,
                    effect: Effect::Spectrum
                },
                before: red,
            })
        );
        h.undo(&mut v);
        assert_eq!(v.region(0).unwrap().brightness, Some(50));
        h.redo(&mut v);
        assert_eq!(v.region(0).unwrap().brightness, Some(80));
    }

    #[test]
    fn unread_settings_and_missing_regions_change_nothing() {
        let mut v = keyboard();
        v.set_read(0, Some(50), None);
        let before = v.clone();
        let mut h = History::<LightingEdit>::default();
        let effect = LightingEdit::Effect {
            region: 0,
            effect: Effect::Off,
        };
        assert_eq!(h.apply(&mut v, effect), None, "effect not read");
        let other = LightingEdit::Brightness {
            region: 4,
            percent: 10,
        };
        assert_eq!(h.apply(&mut v, other), None, "no region 4");
        assert_eq!(
            h.apply(&mut v, LightingEdit::Unread { region: 0 }),
            None,
            "class 0f effects read back"
        );
        assert_eq!(v, before);
        assert!(
            h.apply(&mut v, brightness(10)).is_some(),
            "brightness was read"
        );
    }

    #[test]
    fn keys_split_brightness_and_effect() {
        let e = LightingEdit::Effect {
            region: 0,
            effect: Effect::Off,
        };
        assert_eq!(e.key(), light0f::key(0, true));
        assert_eq!(brightness(1).key(), light0f::key(0, false));
        assert_ne!(e.key(), brightness(1).key());
        assert_eq!(e.region(), 0);
        let unread = LightingEdit::Unread { region: 5 };
        assert_eq!(unread.key(), light0f::key(5, true));
        assert_eq!(unread.region(), 5);
    }
}
