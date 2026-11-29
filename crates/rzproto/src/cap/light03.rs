//! Lighting class 03 ("LED" commands): legacy mice, the BlackWidow Chroma
//! matrix, the Firefly Hard Edition, the Cynosa Pro's single LED and the
//! Blade and Book laptop keyboards.
//!
//! Layout: docs/protocol.md section 3.10.
//!
//! | Command | Arguments | Use |
//! |---|---|---|
//! | `03/0a` | `[effect, ...]`, 1..9 bytes | the effect of every LED at once; no read |
//! | `03/0d` | `[1, 1, effect, rgb...]` | sent before `03/0a` by mice whose host applies brightness |
//! | `03/0b` | `[0xff, row, start, end, rgb...]`, at most 22 LEDs | a custom frame row |
//! | `03/0c` | `[start, end, rgb...]`, at most 26 LEDs | a custom frame on a one-row "lighting bar" |
//! | `03/03`, `03/83` | `[store, led, value]` | brightness of one LED id |
//! | `03/00`, `03/80` | `[store, led, on]` | an LED on or off |
//! | `03/02`, `03/82` | `[store, led, effect]` | an LED's own effect: 0 static, 2 breathing, 4 spectrum |
//! | `03/01`, `03/81` | `[store, led, r, g, b]` | an LED's own colour |
//! | `03/89` | none | `[count, led id...]`: the LED ids the device has |
//!
//! Regions are LED ids (1 scroll wheel, 4 logo, 5 backlight, ...). How a
//! family uses the commands:
//!
//! - [`LightFamily::L03`]: one effect for the whole device (`03/0a`),
//!   brightness per LED. Keyboards draw frames with `03/0b`, the mice and
//!   the Firefly with `03/0c`; both then show them with `03/0a [5, 0]`.
//!   The Naga Hex V2 and Naga Chroma (brightness applied by the host) send
//!   `03/0d` before each effect but custom.
//! - [`LightFamily::L03Single`] (Cynosa Pro): effect and colour of one LED
//!   (`03/02`, `03/01`); both can be read back. No frames.
//! - Laptops ([`LightFamily::Laptop03`] and its variants): `03/0a` for the
//!   keyboard, brightness on LED 5 in 6.25 % steps (and on the VC LED, id
//!   38, when the entry has it), and the lid logo (LED 4) on or off,
//!   static or breathing (`03/02` then `03/00`). Frames are `03/0b` rows,
//!   shown with `03/0a [5, 0]` on `Laptop03` and as they arrive on the
//!   others. `Laptop03Batch` sends its frame rows to its auxiliary
//!   collection (interface 3) without reading answers ([`set_frame`]).
//!
//! `03/0a` has no read command. On untested devices the write-after-read
//! rule takes the LED id list (`03/89`) as the read that allows effects
//! and frames: it shows that the device answers class 03 at all. Where
//! the list does not answer and the device stores its brightness, a
//! brightness read of the main LED does instead. Nothing can be read back
//! after the write.
//!
//! The storage byte is 1 (openrazer's `VARSTORE`; Synapse sends 1 for the
//! laptop backlight, 0 for some LED-state writes).

use super::{from_percent_ceil, invalid, to_percent, CapKind, Readings, SettingKey};
use crate::catalog::{BrightnessKind, Cap, Category, EffectMask, LightFamily, Region};
use crate::effect::{Colors, Direction, Effect, Rgb, Speed};
use crate::proto::p25::Command;
use crate::session::{Session, Unreadable};
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const LED_STATE_SET: Command = Command::new(0x03, 0x00, 3);
    pub const LED_STATE_GET: Command = Command::new(0x03, 0x80, 3);
    pub const LED_RGB_SET: Command = Command::new(0x03, 0x01, 5);
    pub const LED_RGB_GET: Command = Command::new(0x03, 0x81, 5);
    pub const LED_EFFECT_SET: Command = Command::new(0x03, 0x02, 3);
    pub const LED_EFFECT_GET: Command = Command::new(0x03, 0x82, 3);
    pub const BRIGHTNESS_SET: Command = Command::new(0x03, 0x03, 3);
    pub const BRIGHTNESS_GET: Command = Command::new(0x03, 0x83, 3);
    pub const LED_IDS: Command = Command::new(0x03, 0x89, 80);
    /// Sent with the effect's own length (1..9).
    pub const MATRIX_EFFECT: Command = Command::new(0x03, 0x0a, 80);
    /// Sent with `4 + 3n`.
    pub const MATRIX_FRAME: Command = Command::new(0x03, 0x0b, 70);
    /// Sent with `2 + 3n`.
    pub const BAR_FRAME: Command = Command::new(0x03, 0x0c, 80);
    /// Sent with `3 + colour bytes`.
    pub const EXTENDED_EFFECT: Command = Command::new(0x03, 0x0d, 80);
}

/// The storage byte (see the module documentation).
const STORE: u8 = 0x01;

/// LED ids the code needs by name.
pub const LOGO: u8 = 0x04;
pub const BACKLIGHT: u8 = 0x05;
/// The laptops' "VC" LED, which takes the backlight's brightness.
pub const VC_LED: u8 = 0x26;

/// LEDs per `03/0b` report: `(70 - 4) / 3`.
pub const ROW_LEDS: usize = 22;
/// LEDs per `03/0c` report: `(80 - 2) / 3`.
pub const BAR_LEDS: usize = 26;

/// The `03/0b` frame id byte.
const FRAME_ID: u8 = 0xff;

/// Effect ids of `03/0a`.
mod id {
    pub const OFF: u8 = 0x00;
    pub const WAVE: u8 = 0x01;
    pub const REACTIVE: u8 = 0x02;
    pub const BREATHING: u8 = 0x03;
    pub const SPECTRUM: u8 = 0x04;
    pub const CUSTOM: u8 = 0x05;
    pub const STATIC: u8 = 0x06;
    pub const RIPPLE: u8 = 0x13;
    pub const STARLIGHT: u8 = 0x19;
}

/// The long form of `03/0a` (ripple, starlight): `[id, flags, rate, up
/// to two colours]`, always 9 bytes.
const LONG_LEN: usize = 9;

/// LED effect ids of `03/02`.
mod led_effect {
    pub const STATIC: u8 = 0;
    pub const BREATHING: u8 = 2;
    pub const SPECTRUM: u8 = 4;
}

/// The rate byte Synapse sends with ripple (it offers no speed).
const RIPPLE_RATE: u8 = 0x28;

// ---- encodings (no capability check) --------------------------------------------

fn dir_code(d: Direction) -> u8 {
    match d {
        Direction::Right => 1,
        Direction::Left => 2,
    }
}

/// How long a lit LED stays lit, 3 the longest (as openrazer's speed for
/// reactive and starlight).
fn fade(s: Speed) -> u8 {
    match s {
        Speed::Slow => 3,
        Speed::Medium => 2,
        Speed::Fast => 1,
    }
}

fn colors_flags(c: Colors) -> u8 {
    match c {
        Colors::One(_) => 1,
        Colors::Two(..) => 2,
        Colors::Random => 3,
    }
}

fn rgb_bytes(colors: &[Rgb]) -> Vec<u8> {
    colors.iter().flat_map(|c| [c.0, c.1, c.2]).collect()
}

fn colors_of(c: Colors) -> Vec<Rgb> {
    match c {
        Colors::One(a) => vec![a],
        Colors::Two(a, b) => vec![a, b],
        Colors::Random => vec![],
    }
}

/// The arguments of `03/0a` for `effect`, at their own length.
pub fn encode_0a(effect: &Effect) -> Result<Vec<u8>> {
    let long = |id: u8, flags: u8, rate: u8, colors: &[Rgb]| {
        let mut v = vec![id, flags, rate];
        v.extend(rgb_bytes(colors));
        v.resize(LONG_LEN, 0);
        v
    };
    Ok(match effect {
        Effect::Off => vec![id::OFF],
        Effect::Wave { direction, .. } => vec![id::WAVE, dir_code(*direction)],
        Effect::Reactive { color, speed } => {
            vec![id::REACTIVE, fade(*speed), color.0, color.1, color.2]
        }
        Effect::Breathing(c) => {
            let mut v = vec![id::BREATHING, colors_flags(*c)];
            v.extend(rgb_bytes(&colors_of(*c)));
            v
        }
        Effect::Spectrum => vec![id::SPECTRUM],
        Effect::Static(c) => vec![id::STATIC, c.0, c.1, c.2],
        Effect::Ripple(c) => long(id::RIPPLE, 0, RIPPLE_RATE, &[*c]),
        Effect::Starlight { colors, speed } => long(
            id::STARLIGHT,
            colors_flags(*colors),
            fade(*speed),
            &colors_of(*colors),
        ),
        Effect::Wheel(_) => return invalid("class 03 lighting has no wheel effect"),
        Effect::CustomFrame => {
            return invalid("custom frames come from a program, not a stored effect")
        }
        Effect::Other { id, data } => {
            let mut v = vec![*id];
            v.extend_from_slice(data);
            v
        }
    })
}

/// The colours an effect carries, as `03/0d` takes them.
fn effect_colors(effect: &Effect) -> Vec<Rgb> {
    match effect {
        Effect::Static(c) | Effect::Ripple(c) => vec![*c],
        Effect::Reactive { color, .. } => vec![*color],
        Effect::Breathing(c) | Effect::Starlight { colors: c, .. } => colors_of(*c),
        _ => vec![],
    }
}

fn sized(c: Command, args: &[u8]) -> Command {
    Command {
        size: args.len() as u8,
        ..c
    }
}

pub(crate) fn set_effect_0a(s: &mut Session, effect: &Effect) -> Result<()> {
    let args = encode_0a(effect)?;
    s.command(sized(cmd::MATRIX_EFFECT, &args), &args).map(drop)
}

/// `03/0d [1, 1, effect, rgb...]`, what the Naga Hex V2 and Naga Chroma
/// get before `03/0a`.
pub(crate) fn set_extended_0d(s: &mut Session, effect: &Effect) -> Result<()> {
    let id = encode_0a(effect)?[0];
    let mut args = vec![1, 1, id];
    args.extend(rgb_bytes(&effect_colors(effect)));
    s.command(sized(cmd::EXTENDED_EFFECT, &args), &args)
        .map(drop)
}

/// Brightness of LED `led`, 0..=100 %.
pub(crate) fn brightness_83(s: &mut Session, led: u8) -> Result<u8> {
    let d = s.query(cmd::BRIGHTNESS_GET, &[STORE, led], 3)?;
    Ok(to_percent(d[2]))
}

pub(crate) fn set_brightness_03(s: &mut Session, led: u8, raw: u8) -> Result<()> {
    s.command(cmd::BRIGHTNESS_SET, &[STORE, led, raw]).map(drop)
}

pub(crate) fn led_state_80(s: &mut Session, led: u8) -> Result<bool> {
    let d = s.query(cmd::LED_STATE_GET, &[STORE, led], 3)?;
    Ok(d[2] != 0)
}

pub(crate) fn set_led_state_00(s: &mut Session, led: u8, on: bool) -> Result<()> {
    s.command(cmd::LED_STATE_SET, &[STORE, led, on as u8])
        .map(drop)
}

pub(crate) fn led_effect_82(s: &mut Session, led: u8) -> Result<u8> {
    let d = s.query(cmd::LED_EFFECT_GET, &[STORE, led], 3)?;
    Ok(d[2])
}

pub(crate) fn set_led_effect_02(s: &mut Session, led: u8, effect: u8) -> Result<()> {
    s.command(cmd::LED_EFFECT_SET, &[STORE, led, effect])
        .map(drop)
}

pub(crate) fn led_rgb_81(s: &mut Session, led: u8) -> Result<Rgb> {
    let d = s.query(cmd::LED_RGB_GET, &[STORE, led], 5)?;
    Ok(Rgb(d[2], d[3], d[4]))
}

pub(crate) fn set_led_rgb_01(s: &mut Session, led: u8, c: Rgb) -> Result<()> {
    s.command(cmd::LED_RGB_SET, &[STORE, led, c.0, c.1, c.2])
        .map(drop)
}

/// The LED ids the device lists: `[count, id...]`. Zeros and repeats are
/// skipped. An answer without the count, or with fewer ids than it
/// declares, is no list: the probe that allows the effect writes takes
/// any list as an answer.
pub(crate) fn led_ids_89(s: &mut Session) -> Result<Vec<u8>> {
    let d = s.command(cmd::LED_IDS, &[])?;
    let count = match d.first() {
        Some(&n) if d.len() > n as usize => n as usize,
        _ => {
            return Err(Error::Unexpected {
                cmd: cmd::LED_IDS,
                data: d,
            })
        }
    };
    let mut out: Vec<u8> = Vec::new();
    for &id in &d[1..1 + count] {
        if id != 0 && !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

/// The `03/0b` reports of one row: at most [`ROW_LEDS`] LEDs each.
fn row_reports(row: u8, colors: &[Rgb]) -> Vec<Vec<u8>> {
    colors
        .chunks(ROW_LEDS)
        .enumerate()
        .map(|(i, chunk)| {
            let start = i * ROW_LEDS;
            let end = start + chunk.len() - 1;
            let mut args = vec![FRAME_ID, row, start as u8, end as u8];
            args.extend(rgb_bytes(chunk));
            args
        })
        .collect()
}

/// One `03/0b` row, in reports of at most [`ROW_LEDS`] LEDs.
pub(crate) fn send_row_0b(s: &mut Session, row: u8, colors: &[Rgb]) -> Result<()> {
    for args in row_reports(row, colors) {
        s.command(sized(cmd::MATRIX_FRAME, &args), &args)?;
    }
    Ok(())
}

/// One `03/0b` row sent to the auxiliary collection, without waiting for
/// answers ([`LightFamily::Laptop03Batch`]).
pub(crate) fn send_row_0b_aux(s: &mut Session, row: u8, colors: &[Rgb]) -> Result<()> {
    for args in row_reports(row, colors) {
        s.send_aux(sized(cmd::MATRIX_FRAME, &args), &args)?;
    }
    Ok(())
}

/// A `03/0c` lighting bar, in reports of at most [`BAR_LEDS`] LEDs.
pub(crate) fn send_bar_0c(s: &mut Session, colors: &[Rgb]) -> Result<()> {
    for (i, chunk) in colors.chunks(BAR_LEDS).enumerate() {
        let start = i * BAR_LEDS;
        let end = start + chunk.len() - 1;
        let mut args = vec![start as u8, end as u8];
        args.extend(rgb_bytes(chunk));
        s.command(sized(cmd::BAR_FRAME, &args), &args)?;
    }
    Ok(())
}

// ---- the entry ------------------------------------------------------------------

/// The entry's class 03 lighting.
fn cap(s: &Session) -> Result<&'static Cap> {
    s.need(CapKind::Lighting)?;
    s.info()
        .caps
        .iter()
        .find(|c| matches!(c, Cap::Lighting { family, .. } if *family != LightFamily::L0f))
        .ok_or_else(|| {
            Error::Unsupported(format!(
                "{} has class 0f lighting, not class 03",
                s.info().name
            ))
        })
}

/// Whether the entry's lighting is class 03 (else class 0f, or none).
pub fn is_class03(s: &Session) -> bool {
    cap(s).is_ok()
}

struct Params {
    family: LightFamily,
    regions: &'static [Region],
    effects: EffectMask,
    brightness: BrightnessKind,
    matrix: Option<(u8, u8)>,
}

fn params(s: &Session) -> Result<Params> {
    let Cap::Lighting {
        family,
        regions,
        effects,
        brightness,
        matrix,
    } = *cap(s)?
    else {
        unreachable!()
    };
    Ok(Params {
        family,
        regions,
        effects,
        brightness,
        matrix,
    })
}

fn is_laptop(f: LightFamily) -> bool {
    matches!(
        f,
        LightFamily::Laptop03 | LightFamily::Laptop03Direct | LightFamily::Laptop03Batch
    )
}

/// The entry's regions (LED ids).
pub fn regions(s: &Session) -> Result<&'static [Region]> {
    Ok(params(s)?.regions)
}

/// The region a word names: one of the entry's, by name or id.
pub fn find_region(s: &Session, word: &str) -> Result<Option<u8>> {
    let id: Option<u8> = word.parse().ok();
    Ok(regions(s)?
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(word) || Some(r.id) == id)
        .map(|r| r.id))
}

fn main_of(p: &Params) -> u8 {
    if p.regions.iter().any(|r| r.id == BACKLIGHT) {
        BACKLIGHT
    } else {
        p.regions.first().map_or(BACKLIGHT, |r| r.id)
    }
}

/// The region commands act on by default: the backlight when the entry
/// lists it, else its first region.
pub fn main_region(s: &Session) -> Result<u8> {
    Ok(main_of(&params(s)?))
}

pub fn brightness_kind(s: &Session) -> Result<BrightnessKind> {
    Ok(params(s)?.brightness)
}

pub fn effects(s: &Session) -> Result<EffectMask> {
    Ok(params(s)?.effects)
}

/// `region` itself, or the main region for 0; an error for a region the
/// entry does not list.
fn resolve(p: &Params, region: u8) -> Result<u8> {
    if region == 0 {
        return Ok(main_of(p));
    }
    if !p.regions.iter().any(|r| r.id == region) {
        return invalid(format!("this device has no LED region {region}"));
    }
    Ok(region)
}

/// What an effect of a region is set through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// `03/0a`: every LED of the device at once.
    Matrix,
    /// A laptop's lid logo: on or off, static or breathing.
    Logo,
    /// One LED's own effect and colour (Cynosa Pro).
    Led(u8),
}

/// What an effect on `region` is set through.
pub fn target(s: &Session, region: u8) -> Result<Target> {
    let p = params(s)?;
    let led = resolve(&p, region)?;
    if p.family == LightFamily::L03Single {
        return Ok(Target::Led(led));
    }
    if is_laptop(p.family) && led == LOGO {
        return Ok(Target::Logo);
    }
    if led != main_of(&p) {
        return invalid(format!(
            "effects on the {} cover every LED; they are not set per region",
            s.info().name
        ));
    }
    Ok(Target::Matrix)
}

// ---- keys -----------------------------------------------------------------------

/// Selector parts, above class 0f's (0 and 1) so an entry could list both.
const PART_BRIGHTNESS: u32 = 0x10;
const PART_MATRIX: u32 = 0x11;
const PART_LOGO: u32 = 0x12;
const PART_LED: u32 = 0x13;

/// Selector: `part << 8 | led`.
fn key_of(part: u32, led: u8) -> SettingKey {
    SettingKey::new(CapKind::Lighting, part << 8 | led as u32)
}

/// The key of the brightness of LED `led`.
pub fn brightness_key(led: u8) -> SettingKey {
    key_of(PART_BRIGHTNESS, led)
}

/// The key the class 03 probe records ([`effect`] of the whole device):
/// it shows the device answers class 03, it is not a read of the effect
/// (`03/0a` has none). Whole-device effects and frames need it first, as
/// writes that are not read back ([`Unreadable`]).
pub const PROBE_KEY: SettingKey = SettingKey::new(CapKind::Lighting, PART_MATRIX << 8);

/// The key of an effect target. The whole device's is [`PROBE_KEY`]: its
/// effect has no read.
pub fn effect_key(t: Target) -> SettingKey {
    match t {
        Target::Matrix => PROBE_KEY,
        Target::Logo => key_of(PART_LOGO, LOGO),
        Target::Led(led) => key_of(PART_LED, led),
    }
}

// ---- brightness -----------------------------------------------------------------

/// The LED whose brightness `region` means.
fn brightness_led(s: &Session, p: &Params, region: u8) -> Result<u8> {
    match p.brightness {
        BrightnessKind::Hw => {}
        BrightnessKind::Software => {
            return Err(Error::Unsupported(format!(
                "{} keeps no brightness: the host scales the effect's colours",
                s.info().name
            )))
        }
        BrightnessKind::None => return invalid("this device has no brightness setting"),
    }
    let led = resolve(p, region)?;
    if is_laptop(p.family) && led == LOGO {
        return invalid("the lid logo has no brightness, only on, off and breathing");
    }
    Ok(led)
}

/// Laptops take brightness in 6.25 % steps (16 of them): `percent`
/// rounded to the nearest step, as the device value
/// `ceil(step * 255 / 100)`.
pub fn laptop_raw(percent: u8) -> u8 {
    let step = (percent as u32 * 100 + 312) / 625;
    (step * 625 * 255).div_ceil(10_000).min(255) as u8
}

/// The value `03/03` takes for `percent` on this entry.
fn raw_brightness(p: &Params, percent: u8) -> u8 {
    if is_laptop(p.family) {
        laptop_raw(percent)
    } else {
        from_percent_ceil(percent)
    }
}

pub fn brightness(s: &mut Session, region: u8) -> Result<u8> {
    let p = params(s)?;
    let led = brightness_led(s, &p, region)?;
    s.reading(brightness_key(led), |s| brightness_83(s, led))
}

/// Sets the brightness of `region`'s LED (`03/03`), rounded up as
/// Synapse does, to 6.25 % steps on laptops. A laptop that has the VC
/// LED gets the backlight's value on it too.
pub fn set_brightness(s: &mut Session, region: u8, percent: u8) -> Result<()> {
    let p = params(s)?;
    let led = brightness_led(s, &p, region)?;
    if percent > 100 {
        return invalid("brightness must be 0..=100 %");
    }
    let k = brightness_key(led);
    s.may_write(k)?;
    let raw = raw_brightness(&p, percent);
    set_brightness_03(s, led, raw)?;
    if is_laptop(p.family) && led == BACKLIGHT && p.regions.iter().any(|r| r.id == VC_LED) {
        set_brightness_03(s, VC_LED, raw)?;
    }
    s.kept(k, to_percent(raw), |s| brightness_83(s, led))
}

// ---- effects --------------------------------------------------------------------

/// Reads what can be read of an effect: the laptop logo and single LEDs
/// in full; for the whole-device effect, which has no read, only that the
/// device answers class 03 (`None`, see the module documentation).
pub fn effect(s: &mut Session, region: u8) -> Result<Option<Effect>> {
    let t = target(s, region)?;
    s.reading(effect_key(t), |s| read_target(s, t))
}

const WHITE: Rgb = Rgb(0xff, 0xff, 0xff);

fn read_target(s: &mut Session, t: Target) -> Result<Option<Effect>> {
    match t {
        Target::Matrix => probe(s).map(|_| None),
        Target::Logo => read_logo(s).map(Some),
        Target::Led(led) => {
            let e = led_effect_82(s, led)?;
            let c = led_rgb_81(s, led)?;
            Ok(Some(match e {
                led_effect::STATIC if c == Rgb(0, 0, 0) => Effect::Off,
                led_effect::STATIC => Effect::Static(c),
                led_effect::BREATHING => Effect::Breathing(Colors::One(c)),
                led_effect::SPECTRUM => Effect::Spectrum,
                other => Effect::Other {
                    id: other,
                    data: vec![c.0, c.1, c.2],
                },
            }))
        }
    }
}

/// The read that allows whole-device effects and frames: the LED id list,
/// else the main LED's brightness when the device stores it.
fn probe(s: &mut Session) -> Result<()> {
    let p = params(s)?;
    match led_ids_89(s) {
        Ok(_) => Ok(()),
        Err(e) if p.brightness == BrightnessKind::Hw => {
            brightness_83(s, main_of(&p)).map(drop).map_err(|_| e)
        }
        Err(e) => Err(e),
    }
}

/// The lid logo: off, or on and static or breathing. The logo has one
/// colour; it reads as white.
fn read_logo(s: &mut Session) -> Result<Effect> {
    if !led_state_80(s, LOGO)? {
        return Ok(Effect::Off);
    }
    Ok(match led_effect_82(s, LOGO)? {
        led_effect::BREATHING => Effect::Breathing(Colors::One(WHITE)),
        _ => Effect::Static(WHITE),
    })
}

/// The bit of an effect in [`EffectMask`], for the effects class 03 has.
fn mask_of(e: &Effect) -> Option<EffectMask> {
    Some(match e {
        Effect::Off => EffectMask::OFF,
        Effect::Static(_) => EffectMask::STATIC,
        Effect::Breathing(_) => EffectMask::BREATHING,
        Effect::Spectrum => EffectMask::SPECTRUM,
        Effect::Wave { .. } => EffectMask::WAVE,
        Effect::Reactive { .. } => EffectMask::REACTIVE,
        Effect::Ripple(_) => EffectMask::RIPPLE,
        Effect::Starlight { .. } => EffectMask::STARLIGHT,
        _ => return None,
    })
}

/// Sets the effect of `region`: the whole device's (`03/0a`, after
/// `03/0d` on the mice that need it), the laptop logo's or one LED's.
pub fn set_effect(s: &mut Session, region: u8, effect: &Effect) -> Result<()> {
    let p = params(s)?;
    let t = target(s, region)?;
    if !s.is_verified() && !mask_of(effect).is_some_and(|m| p.effects.contains(m)) {
        return invalid(format!("this device does not list the {effect} effect"));
    }
    match t {
        Target::Matrix => {
            encode_0a(effect)?;
            s.may_write_unreadable(Unreadable::MatrixEffect, Some(PROBE_KEY))?;
            if p.family == LightFamily::L03 && p.brightness == BrightnessKind::Software {
                set_extended_0d(s, effect)?;
            }
            set_effect_0a(s, effect)
        }
        Target::Logo => {
            let (code, on) = match effect {
                Effect::Off => (led_effect::STATIC, false),
                Effect::Static(_) => (led_effect::STATIC, true),
                Effect::Breathing(_) => (led_effect::BREATHING, true),
                _ => return invalid("the lid logo takes off, static or breathing"),
            };
            let k = effect_key(t);
            s.may_write(k)?;
            set_led_effect_02(s, LOGO, code)?;
            set_led_state_00(s, LOGO, on)?;
            let want = match effect {
                Effect::Off => Effect::Off,
                Effect::Static(_) => Effect::Static(WHITE),
                _ => Effect::Breathing(Colors::One(WHITE)),
            };
            s.kept(k, Some(want), |s| read_target(s, t))
        }
        Target::Led(led) => {
            let (code, color, want) = match effect {
                Effect::Off => (led_effect::STATIC, Rgb(0, 0, 0), Effect::Off),
                // Static black is how an LED stores off, and reads back as off.
                Effect::Static(c) if *c == Rgb(0, 0, 0) => (led_effect::STATIC, *c, Effect::Off),
                Effect::Static(c) => (led_effect::STATIC, *c, effect.clone()),
                Effect::Breathing(Colors::One(c)) => (led_effect::BREATHING, *c, effect.clone()),
                Effect::Spectrum => (led_effect::SPECTRUM, Rgb(0, 0, 0), Effect::Spectrum),
                _ => {
                    return invalid(
                        "this LED takes off, static, breathing with one colour or spectrum",
                    )
                }
            };
            let k = effect_key(t);
            s.may_write(k)?;
            set_led_effect_02(s, led, code)?;
            set_led_rgb_01(s, led, color)?;
            s.kept(k, Some(want), |s| read_target(s, t))
        }
    }
}

/// Sets `effect` with its colours dimmed to `percent`: the brightness of
/// devices whose host applies it ([`BrightnessKind::Software`]).
pub fn set_effect_scaled(s: &mut Session, region: u8, effect: &Effect, percent: u8) -> Result<()> {
    if percent > 100 {
        return invalid("brightness must be 0..=100 %");
    }
    set_effect(s, region, &effect.scaled(percent))
}

// ---- frames ---------------------------------------------------------------------

/// Sends a custom frame, `rows[r][c]` the colour of the LED at row `r`,
/// column `c` (fewer rows or columns than the matrix leave the rest as
/// they are), and shows it where the device needs `03/0a [5, 0]`.
///
/// Laptops of [`LightFamily::Laptop03Batch`] take the same `03/0b` rows
/// on their auxiliary collection (interface 3), sent one after the other
/// without reading answers, as Synapse's batch sender does; the frame
/// shows as it arrives. Without that collection they get
/// [`Error::Unsupported`]. Not tried on hardware: whether the firmware
/// answers there, and whether it takes a 1-row frame in 22-LED pieces,
/// are open.
pub fn set_frame(s: &mut Session, rows: &[Vec<Rgb>]) -> Result<()> {
    let p = params(s)?;
    let Some((height, width)) = p.matrix else {
        return Err(Error::Unsupported(format!(
            "{} has no per-LED frames",
            s.info().name
        )));
    };
    let batch = p.family == LightFamily::Laptop03Batch;
    if batch {
        // Says why there is no second collection before anything else.
        s.aux()?;
    }
    if rows.is_empty() || rows.len() > height as usize {
        return invalid(format!("a frame has 1..={height} rows"));
    }
    if rows
        .iter()
        .any(|r| r.is_empty() || r.len() > width as usize)
    {
        return invalid(format!("a frame row has 1..={width} LEDs"));
    }
    let bar = p.family == LightFamily::L03
        && !matches!(s.info().category, Category::Keyboard | Category::Keypad);
    if bar && rows.len() > 1 {
        return invalid("this device's LEDs are one row");
    }
    s.may_write_unreadable(Unreadable::Frame, Some(PROBE_KEY))?;
    if batch {
        for (i, row) in rows.iter().enumerate() {
            send_row_0b_aux(s, i as u8, row)?;
        }
        return Ok(());
    }
    if bar {
        send_bar_0c(s, &rows[0])?;
    } else {
        for (i, row) in rows.iter().enumerate() {
            send_row_0b(s, i as u8, row)?;
        }
    }
    if matches!(p.family, LightFamily::Laptop03Direct) {
        return Ok(());
    }
    let args = [id::CUSTOM, 0];
    s.command(sized(cmd::MATRIX_EFFECT, &args), &args).map(drop)
}

// ---- dump -----------------------------------------------------------------------

/// The LED ids the device lists (`03/89`). A plain read: it records
/// nothing.
pub fn led_ids(s: &mut Session) -> Result<Vec<u8>> {
    cap(s)?;
    led_ids_89(s)
}

/// The display form of a list of LED ids: `1 scroll-wheel, 4 logo`.
pub fn format_ids(ids: &[u8]) -> String {
    if ids.is_empty() {
        return "none".into();
    }
    ids.iter()
        .map(|&id| match super::light0f::region_name(id) {
            Some(n) => format!("{id} {n}"),
            None => id.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Reads the LED id list, each region's brightness, and the effects that
/// can be read. The whole-device effect gets a line saying it cannot.
pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Cap::Lighting {
        family,
        regions,
        brightness: kind,
        ..
    } = *cap
    else {
        return;
    };
    out.read(s, "LEDs (03/89)", |s| led_ids(s).map(|l| format_ids(&l)));
    for r in regions {
        let laptop_logo = is_laptop(family) && r.id == LOGO;
        if kind == BrightnessKind::Hw && !laptop_logo {
            out.read(s, format!("brightness {} ({})", r.name, r.id), |s| {
                brightness(s, r.id).map(|p| format!("{p} %"))
            });
        }
        if laptop_logo || family == LightFamily::L03Single {
            out.read(s, format!("effect {} ({})", r.name, r.id), |s| {
                effect(s, r.id).map(|e| e.map_or_else(String::new, |e| e.to_string()))
            });
        }
    }
    if family != LightFamily::L03Single {
        out.read(s, "effect (03/0a)", |_| {
            Err(Error::Unsupported(
                "the effect (03/0a) can be set but not read".into(),
            ))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, FAST};
    use crate::catalog::*;
    use crate::io::fake::FakeHid;
    use crate::proto::p25::Report;
    use crate::session::{Dir, Via};
    use crate::Error;

    const fn wired(iface: u8) -> TransportSpec {
        TransportSpec::Hid {
            iface: Some(iface),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                timing: FAST,
            },
            aux: None,
        }
    }

    const ALL_03: EffectMask = EffectMask::OFF
        .with(EffectMask::STATIC)
        .with(EffectMask::BREATHING)
        .with(EffectMask::SPECTRUM)
        .with(EffectMask::WAVE)
        .with(EffectMask::REACTIVE)
        .with(EffectMask::RIPPLE)
        .with(EffectMask::STARLIGHT)
        .with(EffectMask::CUSTOM);

    const fn region(id: u8, name: &'static str) -> Region {
        Region { id, name }
    }

    /// As the Mamba Elite (0x0046): 16 LEDs in one row, stored
    /// brightness.
    static LEGACY_MOUSE: DeviceInfo = DeviceInfo {
        pid: 0xfff4,
        name: "Test Legacy Mouse",
        product: 0xfff4,
        category: Category::Mouse,
        link: Link::Wired,
        status: Status::FromSynapse,
        provenance: Provenance::Family,
        transport: wired(0),
        caps: &[Cap::Lighting {
            family: LightFamily::L03,
            regions: &[
                region(0x01, "scroll-wheel"),
                region(0x04, "logo"),
                region(0x0b, "side-stripe"),
            ],
            effects: EffectMask::OFF
                .with(EffectMask::STATIC)
                .with(EffectMask::BREATHING)
                .with(EffectMask::SPECTRUM)
                .with(EffectMask::WAVE)
                .with(EffectMask::REACTIVE),
            brightness: BrightnessKind::Hw,
            matrix: Some((1, 16)),
        }],
        lock: None,
    };

    /// As the Naga Chroma (0x0053): brightness applied by the host.
    static NAGA: DeviceInfo = DeviceInfo {
        pid: 0xfff5,
        name: "Test Naga",
        caps: &[Cap::Lighting {
            family: LightFamily::L03,
            regions: &[
                region(0x01, "scroll-wheel"),
                region(0x04, "logo"),
                region(0x0a, "underglow"),
            ],
            effects: EffectMask::OFF
                .with(EffectMask::STATIC)
                .with(EffectMask::BREATHING)
                .with(EffectMask::SPECTRUM)
                .with(EffectMask::REACTIVE),
            brightness: BrightnessKind::Software,
            matrix: Some((1, 3)),
        }],
        ..LEGACY_MOUSE
    };

    /// As the BlackWidow Chroma (0x0203).
    static BW_CHROMA: DeviceInfo = DeviceInfo {
        pid: 0xfff6,
        name: "Test Chroma Board",
        category: Category::Keyboard,
        transport: wired(2),
        caps: &[Cap::Lighting {
            family: LightFamily::L03,
            regions: &[region(0x05, "backlight"), region(0x04, "logo")],
            effects: ALL_03,
            brightness: BrightnessKind::Hw,
            matrix: Some((6, 22)),
        }],
        ..LEGACY_MOUSE
    };

    /// As the Cynosa Pro (0x028E).
    static SINGLE: DeviceInfo = DeviceInfo {
        pid: 0xfff7,
        name: "Test Single LED",
        category: Category::Keyboard,
        transport: wired(2),
        caps: &[Cap::Lighting {
            family: LightFamily::L03Single,
            regions: &[region(0x05, "backlight")],
            effects: EffectMask::OFF
                .with(EffectMask::STATIC)
                .with(EffectMask::BREATHING)
                .with(EffectMask::SPECTRUM),
            brightness: BrightnessKind::Hw,
            matrix: None,
        }],
        ..LEGACY_MOUSE
    };

    const LAPTOP_REGIONS: &[Region] = &[
        region(0x04, "logo"),
        region(0x05, "backlight"),
        region(0x26, "vc-led"),
    ];

    /// As the Blade 18 (0x02C7): per-key, frames shown as they arrive, a
    /// VC LED.
    static BLADE: DeviceInfo = DeviceInfo {
        pid: 0xfff8,
        name: "Test Blade",
        category: Category::Laptop,
        transport: wired(2),
        caps: &[Cap::Lighting {
            family: LightFamily::Laptop03Direct,
            regions: LAPTOP_REGIONS,
            effects: ALL_03,
            brightness: BrightnessKind::Hw,
            matrix: Some((7, 19)),
        }],
        ..LEGACY_MOUSE
    };

    /// A laptop that shows frames with `03/0a`, with rows longer than one
    /// report.
    static BLADE_BASE: DeviceInfo = DeviceInfo {
        pid: 0xfff9,
        caps: &[Cap::Lighting {
            family: LightFamily::Laptop03,
            regions: &[region(0x05, "backlight")],
            effects: ALL_03,
            brightness: BrightnessKind::Hw,
            matrix: Some((1, 30)),
        }],
        ..BLADE
    };

    /// As the Blade 16 (0x02E0): frames on interface 3.
    static BLADE_BATCH: DeviceInfo = DeviceInfo {
        pid: 0xfffa,
        caps: &[Cap::Lighting {
            family: LightFamily::Laptop03Batch,
            regions: LAPTOP_REGIONS,
            effects: ALL_03,
            brightness: BrightnessKind::Hw,
            matrix: Some((1, 102)),
        }],
        ..BLADE
    };

    fn hex(v: &[u8]) -> String {
        v.iter().map(|b| format!("{b:02x}")).collect()
    }

    const RED: Rgb = Rgb(0xff, 0, 0);
    const BLUE: Rgb = Rgb(0, 0, 0xff);

    #[test]
    fn effects_encode_as_the_specs_say() {
        let cases = [
            (Effect::Off, "00"),
            (
                Effect::Wave {
                    direction: Direction::Right,
                    speed: Speed::Fast,
                },
                "0101",
            ),
            (
                Effect::Wave {
                    direction: Direction::Left,
                    speed: Speed::Slow,
                },
                "0102",
            ),
            (
                Effect::Reactive {
                    color: RED,
                    speed: Speed::Slow,
                },
                "0203ff0000",
            ),
            (Effect::Breathing(Colors::One(RED)), "0301ff0000"),
            (
                Effect::Breathing(Colors::Two(RED, BLUE)),
                "0302ff00000000ff",
            ),
            (Effect::Breathing(Colors::Random), "0303"),
            (Effect::Spectrum, "04"),
            (Effect::Static(RED), "06ff0000"),
            (Effect::Ripple(RED), "130028ff0000000000"),
            (
                Effect::Starlight {
                    colors: Colors::One(RED),
                    speed: Speed::Fast,
                },
                "190101ff0000000000",
            ),
            (
                Effect::Starlight {
                    colors: Colors::Two(RED, BLUE),
                    speed: Speed::Medium,
                },
                "190202ff00000000ff",
            ),
            (
                Effect::Starlight {
                    colors: Colors::Random,
                    speed: Speed::Slow,
                },
                "190303000000000000",
            ),
        ];
        for (e, want) in cases {
            assert_eq!(hex(&encode_0a(&e).unwrap()), want, "{e}");
        }
        assert!(encode_0a(&Effect::Wheel(Direction::Left)).is_err());
        assert!(encode_0a(&Effect::CustomFrame).is_err());
    }

    #[test]
    fn laptop_brightness_steps() {
        for (p, raw) in [
            (0, 0),
            (3, 0),
            (4, 16),
            (6, 16),
            (13, 32),
            (50, 128),
            (94, 240),
            (97, 255),
            (100, 255),
        ] {
            assert_eq!(laptop_raw(p), raw, "{p} %");
        }
    }

    #[test]
    fn legacy_mouse_effects_need_the_led_list_first() {
        let fake = testing::fake();
        fake.answer(0x03, 0x89, &[3, 1, 4, 0x0b]);
        let mut s = testing::session(&LEGACY_MOUSE, &fake);
        assert_eq!(main_region(&s).unwrap(), 1);
        assert!(matches!(
            set_effect(&mut s, 0, &Effect::Static(RED)),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        // The effect covers every LED: it is not set per region.
        assert!(matches!(effect(&mut s, 4), Err(Error::InvalidArgument(_))));
        assert_eq!(effect(&mut s, 0).unwrap(), None);
        assert_eq!(effect(&mut s, 1).unwrap(), None);
        // Not in the entry's effects.
        assert!(matches!(
            set_effect(&mut s, 0, &Effect::Ripple(RED)),
            Err(Error::InvalidArgument(_))
        ));
        set_effect(&mut s, 0, &Effect::Static(RED)).unwrap();
        set_effect(
            &mut s,
            1,
            &Effect::Reactive {
                color: BLUE,
                speed: Speed::Medium,
            },
        )
        .unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/89 [new] n=80 ".to_string() + &"00".repeat(80),
                "03/89 [new] n=80 ".to_string() + &"00".repeat(80),
                "03/0a [new] n=4 06ff0000".to_string(),
                "03/0a [new] n=5 02020000ff".to_string(),
            ]
        );
        assert_eq!(led_ids(&mut s).unwrap(), [1, 4, 0x0b]);
        // What the probe recorded is the class 03 probe, and the write is
        // one of the writes that are not read back.
        assert_eq!(s.ledger().keys(), [PROBE_KEY]);
        s.set_read_only(true);
        match set_effect(&mut s, 0, &Effect::Static(RED)) {
            Err(Error::ReadOnly(m)) => assert_eq!(m, Unreadable::MatrixEffect.to_string()),
            r => panic!("{r:?}"),
        }
        match set_frame(&mut s, &[vec![RED]]) {
            Err(Error::ReadOnly(m)) => assert_eq!(m, Unreadable::Frame.to_string()),
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn a_cut_led_list_is_no_probe() {
        let fake = testing::fake();
        // No count byte at all, and a brightness read that fails too.
        fake.answer_exact(0x03, 0x89, &[]);
        fake.status(0x03, 0x83, 5);
        let mut s = testing::session(&LEGACY_MOUSE, &fake);
        assert!(matches!(led_ids(&mut s), Err(Error::Unexpected { .. })));
        assert!(matches!(effect(&mut s, 0), Err(Error::Unexpected { .. })));
        assert!(s.ledger().keys().is_empty());
        assert!(matches!(
            set_effect(&mut s, 0, &Effect::Static(RED)),
            Err(Error::NotRead(_))
        ));
        // Fewer ids than the count.
        fake.answer_exact(0x03, 0x89, &[3, 1, 4]);
        assert!(matches!(led_ids(&mut s), Err(Error::Unexpected { .. })));
        assert!(effect(&mut s, 0).is_err());
        assert!(matches!(
            set_effect(&mut s, 0, &Effect::Static(RED)),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        // A list of no LEDs, properly encoded, is an answer.
        fake.answer_exact(0x03, 0x89, &[0]);
        assert_eq!(led_ids(&mut s).unwrap(), Vec::<u8>::new());
        // And the brightness fallback still probes when the list fails.
        fake.answer_exact(0x03, 0x89, &[]);
        fake.status(0x03, 0x83, 2);
        fake.answer(0x03, 0x83, &[1, 1, 0x80]);
        assert_eq!(effect(&mut s, 0).unwrap(), None);
        assert_eq!(s.ledger().keys(), [PROBE_KEY]);
        set_effect(&mut s, 0, &Effect::Static(RED)).unwrap();
    }

    #[test]
    fn legacy_mouse_brightness_per_led() {
        let fake = testing::fake();
        fake.answer(0x03, 0x83, &[1, 4, 0x80]);
        let mut s = testing::session(&LEGACY_MOUSE, &fake);
        assert_eq!(brightness(&mut s, 4).unwrap(), 50);
        assert!(matches!(
            set_brightness(&mut s, 1, 30),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            brightness(&mut s, 5),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_brightness(&mut s, 4, 30).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/83 [new] n=3 010400",
                // ceil(30 * 2.55) = 77
                "03/03 [new] n=3 01044d",
                "03/83 [new] n=3 010400",
            ]
        );
        // The device did not keep it.
        fake.remember_writes(false);
        fake.answer(0x03, 0x83, &[1, 4, 0x10]);
        assert!(matches!(
            set_brightness(&mut s, 4, 30),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn legacy_mouse_frames_use_the_lighting_bar() {
        let fake = testing::fake();
        let mut s = testing::session(&LEGACY_MOUSE, &fake);
        let row: Vec<Rgb> = (0..16).map(|i| Rgb(i, 0, 0)).collect();
        assert!(matches!(
            set_frame(&mut s, std::slice::from_ref(&row)),
            Err(Error::NotRead(_))
        ));
        effect(&mut s, 0).unwrap();
        fake.clear_log();
        assert!(matches!(
            set_frame(&mut s, &[row.clone(), row.clone()]),
            Err(Error::InvalidArgument(_))
        ));
        let mut long = row.clone();
        long.push(RED);
        assert!(matches!(
            set_frame(&mut s, &[long]),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        set_frame(&mut s, &[row]).unwrap();
        let colors: String = (0..16u8).map(|i| format!("{i:02x}0000")).collect();
        assert_eq!(
            fake.sent_lines(),
            [
                format!("03/0c [new] n=50 000f{colors}"),
                "03/0a [new] n=2 0500".to_string(),
            ]
        );
    }

    #[test]
    fn host_brightness_mice_send_the_extended_effect_first() {
        let fake = testing::fake();
        let mut s = testing::session(&NAGA, &fake);
        assert!(matches!(brightness(&mut s, 1), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_brightness(&mut s, 1, 50),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
        effect(&mut s, 0).unwrap();
        fake.clear_log();
        set_effect_scaled(&mut s, 0, &Effect::Static(Rgb(0xff, 0x80, 0x40)), 50).unwrap();
        set_effect(&mut s, 0, &Effect::Spectrum).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/0d [new] n=6 010106804020",
                "03/0a [new] n=4 06804020",
                "03/0d [new] n=3 010104",
                "03/0a [new] n=1 04",
            ]
        );
    }

    #[test]
    fn the_led_list_falls_back_to_a_brightness_read() {
        let fake = testing::fake();
        fake.status(0x03, 0x89, 5);
        fake.answer(0x03, 0x83, &[1, 5, 0xff]);
        let mut s = testing::session(&BW_CHROMA, &fake);
        assert_eq!(effect(&mut s, 0).unwrap(), None);
        assert_eq!(fake.sent_lines()[1], "03/83 [new] n=3 010500");
        // Without stored brightness there is nothing else to read.
        let fake = testing::fake();
        fake.status(0x03, 0x89, 5);
        let mut s = testing::session(&NAGA, &fake);
        assert!(effect(&mut s, 0).is_err());
        assert_eq!(fake.sent().len(), 1);
        assert!(matches!(
            set_effect(&mut s, 0, &Effect::Spectrum),
            Err(Error::NotRead(_))
        ));
    }

    #[test]
    fn keyboard_frames_go_by_rows() {
        let fake = testing::fake();
        let mut s = testing::session(&BW_CHROMA, &fake);
        assert_eq!(main_region(&s).unwrap(), BACKLIGHT);
        assert_eq!(find_region(&s, "LOGO").unwrap(), Some(4));
        assert_eq!(find_region(&s, "5").unwrap(), Some(5));
        assert_eq!(find_region(&s, "underglow").unwrap(), None);
        effect(&mut s, 5).unwrap();
        fake.clear_log();
        let row: Vec<Rgb> = vec![Rgb(1, 2, 3); 22];
        set_frame(&mut s, &[row.clone(), row]).unwrap();
        let colors = "010203".repeat(22);
        assert_eq!(
            fake.sent_lines(),
            [
                format!("03/0b [new] n=70 ff000015{colors}"),
                format!("03/0b [new] n=70 ff010015{colors}"),
                "03/0a [new] n=2 0500".to_string(),
            ]
        );
        // The logo is part of the matrix: no effect of its own.
        assert!(matches!(
            set_effect(&mut s, 4, &Effect::Spectrum),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn single_led_effects_read_and_write() {
        let fake = testing::fake();
        fake.answer(0x03, 0x82, &[1, 5, 2]);
        fake.answer(0x03, 0x81, &[1, 5, 0, 0xff, 0]);
        let mut s = testing::session(&SINGLE, &fake);
        assert_eq!(target(&s, 0).unwrap(), Target::Led(5));
        assert_eq!(
            effect(&mut s, 5).unwrap(),
            Some(Effect::Breathing(Colors::One(Rgb(0, 0xff, 0))))
        );
        assert!(matches!(
            set_effect(&mut s, 5, &Effect::Breathing(Colors::Two(RED, BLUE))),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_frame(&mut s, &[vec![RED]]),
            Err(Error::Unsupported(_))
        ));
        fake.clear_log();
        fake.remember_writes(true);
        set_effect(&mut s, 5, &Effect::Static(RED)).unwrap();
        set_effect(&mut s, 5, &Effect::Off).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/02 [new] n=3 010500",
                "03/01 [new] n=5 0105ff0000",
                "03/82 [new] n=3 010500",
                "03/81 [new] n=5 0105000000",
                "03/02 [new] n=3 010500",
                "03/01 [new] n=5 0105000000",
                "03/82 [new] n=3 010500",
                "03/81 [new] n=5 0105000000",
            ]
        );
        // Static black reads back as off and is kept, also when a
        // brightness of 0 % scales a colour down to it.
        fake.clear_log();
        set_effect(&mut s, 5, &Effect::Static(Rgb(0, 0, 0))).unwrap();
        set_effect_scaled(&mut s, 5, &Effect::Static(RED), 0).unwrap();
        assert_eq!(
            fake.sent_lines()[..2],
            ["03/02 [new] n=3 010500", "03/01 [new] n=5 0105000000"]
        );
        fake.clear_log();
        set_effect(&mut s, 5, &Effect::Spectrum).unwrap();
        assert_eq!(fake.sent_lines()[0], "03/02 [new] n=3 010504");
    }

    #[test]
    fn laptop_backlight_logo_and_vc_led() {
        let fake = testing::fake();
        fake.answer(0x03, 0x83, &[1, 5, 0xff]);
        fake.answer(0x03, 0x80, &[1, 4, 1]);
        fake.answer(0x03, 0x82, &[1, 4, 2]);
        let mut s = testing::session(&BLADE, &fake);
        // Region 0 and the default are the backlight.
        assert_eq!(main_region(&s).unwrap(), BACKLIGHT);
        assert_eq!(brightness(&mut s, 0).unwrap(), 100);
        assert!(matches!(
            brightness(&mut s, LOGO),
            Err(Error::InvalidArgument(_))
        ));
        fake.clear_log();
        fake.remember_writes(true);
        set_brightness(&mut s, 0, 50).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/03 [new] n=3 010580",
                "03/03 [new] n=3 012680",
                "03/83 [new] n=3 010500",
            ]
        );

        // The logo: read on, breathing.
        fake.clear_log();
        fake.remember_writes(false);
        assert_eq!(target(&s, LOGO).unwrap(), Target::Logo);
        assert_eq!(
            effect(&mut s, LOGO).unwrap(),
            Some(Effect::Breathing(Colors::One(WHITE)))
        );
        assert!(matches!(
            set_effect(&mut s, LOGO, &Effect::Spectrum),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_effect(&mut s, LOGO, &Effect::Static(RED)).unwrap();
        set_effect(&mut s, LOGO, &Effect::Off).unwrap();
        assert_eq!(
            fake.sent_lines()[2..],
            [
                "03/02 [new] n=3 010400",
                "03/00 [new] n=3 010401",
                "03/80 [new] n=3 010400",
                "03/82 [new] n=3 010400",
                "03/02 [new] n=3 010400",
                "03/00 [new] n=3 010400",
                "03/80 [new] n=3 010400",
            ]
        );
        // The VC LED takes brightness, not effects.
        assert!(matches!(
            set_effect(&mut s, VC_LED, &Effect::Spectrum),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn laptop_frames() {
        // Shown as the rows arrive: no 03/0a.
        let fake = testing::fake();
        let mut s = testing::session(&BLADE, &fake);
        effect(&mut s, 0).unwrap();
        fake.clear_log();
        set_frame(&mut s, &[vec![RED; 19]]).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [format!("03/0b [new] n=61 ff000012{}", "ff0000".repeat(19))]
        );

        // Rows longer than a report are split; 03/0a shows the frame.
        let fake = testing::fake();
        let mut s = testing::session(&BLADE_BASE, &fake);
        effect(&mut s, 0).unwrap();
        fake.clear_log();
        set_frame(&mut s, &[vec![BLUE; 30]]).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                format!("03/0b [new] n=70 ff000015{}", "0000ff".repeat(22)),
                format!("03/0b [new] n=28 ff00161d{}", "0000ff".repeat(8)),
                "03/0a [new] n=2 0500".to_string(),
            ]
        );

        // Without its second collection a batch laptop takes no frames;
        // effects still go to the main one.
        let fake = testing::fake();
        let mut s = testing::session(&BLADE_BATCH, &fake);
        effect(&mut s, 0).unwrap();
        fake.clear_log();
        assert!(matches!(
            set_frame(&mut s, &[vec![RED; 10]]),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
        set_effect(&mut s, 0, &Effect::Spectrum).unwrap();
        assert_eq!(fake.sent_lines(), ["03/0a [new] n=1 04"]);
    }

    #[test]
    fn batch_laptop_frames_go_to_the_second_collection() {
        let fake = testing::fake();
        let frames = FakeHid::features_only();
        let mut s = testing::session(&BLADE_BATCH, &fake).with_aux(Box::new(frames.clone()));
        // The write-after-read rule holds as on the other laptops.
        assert!(matches!(
            set_frame(&mut s, &[vec![RED; 10]]),
            Err(Error::NotRead(_))
        ));
        assert!(frames.sent().is_empty());
        effect(&mut s, 0).unwrap();
        fake.clear_log();
        let mut row = vec![RED; 23];
        row[22] = BLUE;
        set_frame(&mut s, &[row]).unwrap();
        // Nothing on the main collection, not even 03/0a.
        assert!(fake.sent().is_empty());
        let sent = frames.sent();
        assert_eq!(sent.len(), 2);
        assert!(sent
            .iter()
            .all(|(via, b)| *via == Via::Feature && b.len() == 91));
        // 90-byte reports with the session's next ids: 03/0b with
        // [ff, row, start, end, rgb...] and the CRC.
        let reports: Vec<Report> = sent
            .iter()
            .map(|(_, b)| P25Frame::STANDARD.decode(b).unwrap())
            .collect();
        assert_eq!(
            format!("{:?}", reports[0]),
            format!("03/0b [new] n=70 ff000015{}", "ff0000".repeat(22))
        );
        assert_eq!(
            format!("{:?}", reports[1]),
            "03/0b [new] n=7 ff0016160000ff"
        );
        assert_eq!(reports[0].transaction_id + 1, reports[1].transaction_id);
        // No answers are read.
        assert!(frames.frames().iter().all(|f| f.dir == Dir::Out));

        // Read-only sessions send no frames.
        frames.clear_log();
        s.set_read_only(true);
        assert!(matches!(
            set_frame(&mut s, &[vec![RED; 10]]),
            Err(Error::ReadOnly(_))
        ));
        assert!(frames.sent().is_empty());
    }

    #[test]
    fn read_only_dump() {
        let fake = testing::fake();
        fake.answer(0x03, 0x89, &[2, 4, 5]);
        fake.answer(0x03, 0x80, &[1, 4, 0]);
        let mut s = testing::session(&BLADE, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump(&mut s, &BLADE.caps[0], &mut out);
        let names: Vec<&str> = out.items.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "LEDs (03/89)",
                "effect logo (4)",
                "brightness backlight (5)",
                "brightness vc-led (38)",
                "effect (03/0a)",
            ]
        );
        assert_eq!(out.items[0].value.as_ref().unwrap(), "4 logo, 5 backlight");
        assert_eq!(out.items[1].value.as_ref().unwrap(), "off");
        assert!(out.items[4].value.is_err());
        assert!(out.items[4].frames.is_empty());
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));

        let fake = testing::fake();
        let mut s = testing::session(&SINGLE, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump(&mut s, &SINGLE.caps[0], &mut out);
        let names: Vec<&str> = out.items.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "LEDs (03/89)",
                "brightness backlight (5)",
                "effect backlight (5)",
            ]
        );
    }

    #[test]
    fn class_0f_entries_are_not_class_03() {
        let fake = testing::fake();
        let s = testing::session(&testing::TEST_KBD, &fake);
        assert!(!is_class03(&s));
        assert!(matches!(main_region(&s), Err(Error::Unsupported(_))));
        let s = testing::session(&BW_CHROMA, &fake);
        assert!(is_class03(&s));
    }

    #[test]
    fn every_class_03_entry_resolves_its_main_region() {
        let mut n = 0;
        for d in crate::catalog::all() {
            let Some(Cap::Lighting {
                family, regions, ..
            }) = d.caps.iter().find(|c| matches!(c, Cap::Lighting { .. }))
            else {
                continue;
            };
            if *family == LightFamily::L0f || d.p25().is_none() {
                continue;
            }
            n += 1;
            let fake = testing::fake();
            let s = testing::session(d, &fake);
            let main = main_region(&s).unwrap();
            assert!(regions.iter().any(|r| r.id == main), "{:04x}", d.pid);
            let t = target(&s, 0).unwrap();
            assert!(
                matches!(t, Target::Matrix | Target::Led(_)),
                "{:04x} {t:?}",
                d.pid
            );
            if is_laptop(*family) {
                assert_eq!(main, BACKLIGHT, "{:04x}", d.pid);
            }
        }
        assert!(n >= 40, "{n}");
    }
}
