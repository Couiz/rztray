//! Laptop extras: the battery charge limit ([`Cap::ChargeLimit`]), the
//! power-control bits ([`Cap::PowerBits`]) and the [`Cap::LaptopMisc`]
//! features (Fn key mode, touchpad LED, boot animation, mini-LED panel
//! mode). Laptop game mode is [`super::gamemode`], as on keyboards.
//!
//! The mute LEDs are not here: they have no read and hold no setting
//! (Synapse lights them on Windows mute events), so the window, which
//! shows a control only once its value was read, has nothing to show.

use rzproto::cap::laptop::{ChargeLimit, FnKeyMode, PanelMode, PowerBit};
use rzproto::catalog::{Cap, LaptopMask, Span};
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// The laptop extras as the window shows them. A value is `None` until
/// read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaptopView {
    /// The entry's charge-limit range, in percent.
    pub charge_range: Option<Span<u8>>,
    pub charge: Option<ChargeLimit>,
    /// The power-control bits the entry has, in bit order.
    pub power_bits: Vec<PowerBit>,
    /// Each of those bits, on or off.
    pub power: Option<Vec<(PowerBit, bool)>>,
    /// The entry's [`Cap::LaptopMisc`] features.
    pub features: LaptopMask,
    pub fn_key: Option<FnKeyMode>,
    pub touchpad_led: Option<bool>,
    pub boot_animation: Option<bool>,
    pub panel: Option<PanelMode>,
}

impl LaptopView {
    /// Nothing read yet, with the ranges and features of `caps`.
    pub fn new(caps: &[Cap]) -> LaptopView {
        let mut v = LaptopView::default();
        for c in caps {
            match *c {
                Cap::ChargeLimit { range } => v.charge_range = Some(range),
                Cap::PowerBits { mask } => v.power_bits = PowerBit::in_mask(mask).collect(),
                Cap::LaptopMisc { features } => v.features = features,
                _ => {}
            }
        }
        v
    }

    pub fn has(&self, f: LaptopMask) -> bool {
        f.0 != 0 && self.features.contains(f)
    }

    /// Whether any [`Cap::LaptopMisc`] setting was read.
    pub fn misc_read(&self) -> bool {
        self.fn_key.is_some()
            || self.touchpad_led.is_some()
            || self.boot_animation.is_some()
            || self.panel.is_some()
    }

    /// The charge limit the slider shows: the one read when it is in the
    /// entry's range, else Synapse's default (80 %) put in the range. The
    /// laptop may hold anything while the limit is off.
    pub fn charge_percent(&self) -> Option<u8> {
        let range = self.charge_range?;
        let l = self.charge?;
        Some(if range.contains(l.percent) {
            l.percent
        } else {
            ChargeLimit::DEFAULT_PERCENT.clamp(range.min, range.max)
        })
    }

    /// The charge limit on or off, at the percentage shown.
    pub fn toggle_charge(&self) -> Option<LaptopEdit> {
        let l = self.charge?;
        Some(LaptopEdit::ChargeLimit(ChargeLimit {
            enabled: !l.enabled,
            percent: self.charge_percent()?,
        }))
    }

    /// The power bit `bit` flipped; `None` before the bits were read.
    pub fn toggle_power(&self, bit: PowerBit) -> Option<LaptopEdit> {
        let (_, on) = self.power.as_ref()?.iter().find(|(b, _)| *b == bit)?;
        Some(LaptopEdit::PowerBit(bit, !on))
    }
}

/// One change to the laptop extras.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaptopEdit {
    ChargeLimit(ChargeLimit),
    PowerBit(PowerBit, bool),
    FnKey(FnKeyMode),
    TouchpadLed(bool),
    BootAnimation(bool),
    Panel(PanelMode),
}

/// The setting of one [`LaptopMask`] feature, as rzproto names it: the
/// feature's bit.
fn misc(f: LaptopMask) -> SettingKey {
    SettingKey::new(CapKind::LaptopMisc, f.0)
}

impl LaptopEdit {
    pub fn key(&self) -> SettingKey {
        match self {
            LaptopEdit::ChargeLimit(_) => SettingKey::of(CapKind::ChargeLimit),
            // The bits are one byte, read and written as a whole.
            LaptopEdit::PowerBit(..) => SettingKey::of(CapKind::PowerBits),
            LaptopEdit::FnKey(_) => misc(LaptopMask::FN_KEY),
            LaptopEdit::TouchpadLed(_) => misc(LaptopMask::TOUCHPAD_LED),
            LaptopEdit::BootAnimation(_) => misc(LaptopMask::BOOT_ANIMATION),
            LaptopEdit::Panel(_) => misc(LaptopMask::MINI_LED),
        }
    }
}

/// Sets `slot` to `value` when it was read.
fn set<T>(slot: &mut Option<T>, value: T) {
    if let Some(now) = slot.as_mut() {
        *now = value;
    }
}

impl Edit for LaptopEdit {
    type Target = LaptopView;

    fn apply(&self, v: &mut LaptopView) {
        match *self {
            LaptopEdit::ChargeLimit(l) => set(&mut v.charge, l),
            LaptopEdit::PowerBit(bit, on) => {
                let bits = v.power.iter_mut().flatten();
                if let Some(b) = bits.into_iter().find(|b| b.0 == bit) {
                    b.1 = on;
                }
            }
            LaptopEdit::FnKey(m) => set(&mut v.fn_key, m),
            LaptopEdit::TouchpadLed(on) => set(&mut v.touchpad_led, on),
            LaptopEdit::BootAnimation(on) => set(&mut v.boot_animation, on),
            LaptopEdit::Panel(m) => set(&mut v.panel, m),
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &LaptopView) -> LaptopEdit {
        use LaptopEdit as E;
        match *self {
            E::ChargeLimit(_) => v.charge.map_or(*self, E::ChargeLimit),
            E::PowerBit(bit, _) => v
                .power
                .iter()
                .flatten()
                .find(|(b, _)| *b == bit)
                .map_or(*self, |(_, on)| E::PowerBit(bit, *on)),
            E::FnKey(_) => v.fn_key.map_or(*self, E::FnKey),
            E::TouchpadLed(_) => v.touchpad_led.map_or(*self, E::TouchpadLed),
            E::BootAnimation(_) => v.boot_animation.map_or(*self, E::BootAnimation),
            E::Panel(_) => v.panel.map_or(*self, E::Panel),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    /// A laptop with a charge limit, power bits and the Fn key.
    fn entry() -> &'static rzproto::DeviceInfo {
        rzproto::catalog::all()
            .find(|i| {
                let v = LaptopView::new(i.caps);
                v.charge_range.is_some() && v.power_bits.len() >= 2 && v.has(LaptopMask::FN_KEY)
            })
            .expect("the laptops table has such a laptop")
    }

    fn read() -> LaptopView {
        let mut v = LaptopView::new(entry().caps);
        v.charge = Some(ChargeLimit {
            enabled: false,
            percent: 0,
        });
        v.power = Some(v.power_bits.iter().map(|b| (*b, false)).collect());
        v.fn_key = Some(FnKeyMode::FunctionKeys);
        v.boot_animation = Some(true);
        v
    }

    #[test]
    fn the_entry_gives_ranges_and_features() {
        let v = LaptopView::new(entry().caps);
        assert!(v.charge_range.is_some());
        assert!(!v.misc_read() && v.charge.is_none() && v.power.is_none());
        assert!(!v.has(LaptopMask::NONE));
        assert_eq!(v.toggle_charge(), None, "not read");
        assert_eq!(v.toggle_power(v.power_bits[0]), None);
        assert_eq!(LaptopView::new(&[]), LaptopView::default());
    }

    #[test]
    fn the_charge_limit_turns_on_in_range() {
        let mut v = read();
        let range = v.charge_range.unwrap();
        // Off with 0 % stored: on starts at 80 %, put in the range.
        let on = v.toggle_charge().unwrap();
        let LaptopEdit::ChargeLimit(l) = on else {
            panic!("{on:?}")
        };
        assert!(l.enabled && range.contains(l.percent));
        assert_eq!(
            l.percent,
            ChargeLimit::DEFAULT_PERCENT.clamp(range.min, range.max)
        );
        let mut h = History::<LaptopEdit>::default();
        h.apply(&mut v, on);
        assert_eq!(v.charge, Some(l));
        h.apply(
            &mut v,
            LaptopEdit::ChargeLimit(ChargeLimit {
                enabled: true,
                percent: range.min,
            }),
        );
        assert_eq!(v.charge_percent(), Some(range.min));
        h.undo(&mut v);
        h.undo(&mut v);
        assert_eq!(v, read());
    }

    #[test]
    fn power_bits_flip_one_at_a_time() {
        let mut v = read();
        let (a, b) = (v.power_bits[0], v.power_bits[1]);
        let mut h = History::<LaptopEdit>::default();
        let flip = v.toggle_power(b).unwrap();
        let w = h.apply(&mut v, flip).unwrap();
        assert_eq!(w.before, LaptopEdit::PowerBit(b, false));
        let power = v.power.clone().unwrap();
        assert!(power.contains(&(b, true)) && power.contains(&(a, false)));
        h.undo(&mut v);
        assert_eq!(v, read());
        assert_eq!(w.change.key(), SettingKey::of(CapKind::PowerBits));
    }

    #[test]
    fn misc_settings_and_keys() {
        let mut v = read();
        let mut h = History::<LaptopEdit>::default();
        h.apply(&mut v, LaptopEdit::FnKey(FnKeyMode::MediaKeys));
        h.apply(&mut v, LaptopEdit::BootAnimation(false));
        assert_eq!(v.fn_key, Some(FnKeyMode::MediaKeys));
        assert_eq!(v.boot_animation, Some(false));
        // Not read: nothing to change.
        assert_eq!(h.apply(&mut v, LaptopEdit::TouchpadLed(true)), None);
        assert_eq!(h.apply(&mut v, LaptopEdit::Panel(PanelMode::Fhd)), None);
        assert_eq!(
            LaptopEdit::FnKey(FnKeyMode::MediaKeys).key(),
            SettingKey::new(CapKind::LaptopMisc, LaptopMask::FN_KEY.0)
        );
        assert_eq!(
            LaptopEdit::Panel(PanelMode::Uhd).key().kind,
            CapKind::LaptopMisc
        );
        assert_eq!(
            LaptopEdit::ChargeLimit(ChargeLimit {
                enabled: true,
                percent: 60
            })
            .key(),
            SettingKey::of(CapKind::ChargeLimit)
        );
    }
}
