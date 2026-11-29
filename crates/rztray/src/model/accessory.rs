//! The capabilities of the Accessory page and the OLED screen, put
//! together so that [`super::DeviceView`] and [`super::Change`] hold them
//! as one: the OLED screen ([`super::oled`], on a keyboard's Lighting
//! page), docks ([`super::dock`]), fans ([`super::fans`]), chair
//! haptics ([`super::haptics`]), ARGB controllers ([`super::argb`]), the
//! AIO cooler ([`super::aio`]) and the capture card
//! ([`super::capture_card`], on the Camera page). [`AccValue`] names
//! their sliders.

use rzproto::cap::aio::Part;
use rzproto::cap::capture::Channel;
use rzproto::catalog::{Cap, DeviceInfo, HidChannel, TransportSpec};
use rzproto::{CapKind, SettingKey};

use super::aio::{AioEdit, AioView};
use super::argb::{ArgbEdit, ArgbView};
use super::capture_card::{CaptureEdit, CaptureView};
use super::dock::{DockEdit, DockView};
use super::fans::{FansEdit, FansView};
use super::haptics::{HapticsEdit, HapticsView};
use super::oled::{OledEdit, OledView};
use super::{Change, Edit, Scale};

/// What the window shows of these capabilities.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessoryView {
    pub oled: OledView,
    pub dock: DockView,
    pub fans: FansView,
    pub haptics: HapticsView,
    pub argb: ArgbView,
    pub aio: AioView,
    pub capture: CaptureView,
}

/// Whether rztray talks to `info` over a HID family of its own rather
/// than the 90-byte report: the AIO cooler's 64-byte reports, the capture card's
/// report 0x5A.
pub fn own_family(info: &DeviceInfo) -> bool {
    aio_reachable(info) || capture_reachable(info)
}

/// Whether `info` is an AIO cooler on its 64-byte reports.
pub fn aio_reachable(info: &DeviceInfo) -> bool {
    matches!(
        info.transport,
        TransportSpec::Hid {
            channel: HidChannel::Aio64,
            ..
        }
    ) && info.has(|c| matches!(c, Cap::Aio { modes, .. } if !modes.is_empty()))
}

/// Whether `info` is a capture card on report 0x5A.
pub fn capture_reachable(info: &DeviceInfo) -> bool {
    rzproto::cap::capture::is_ripsaw(info) && info.has(|c| matches!(c, Cap::Capture))
}

impl AccessoryView {
    /// Nothing read yet; fans, dock features and haptic levels come from
    /// the entry.
    pub fn new(info: &DeviceInfo) -> AccessoryView {
        let cap = |kind| info.caps.iter().find(|c: &&Cap| c.kind() == kind);
        AccessoryView {
            oled: OledView::default(),
            dock: DockView::new(cap(CapKind::Dock)),
            fans: FansView::new(cap(CapKind::Fans)),
            haptics: HapticsView::new(cap(CapKind::Haptics)),
            argb: ArgbView::new(cap(CapKind::Argb)),
            aio: AioView::new(cap(CapKind::Aio)),
            capture: CaptureView::new(cap(CapKind::Capture)),
        }
    }

    /// Whether a value of `kind` was read; `None` for the kinds this view
    /// does not hold.
    pub fn is_read(&self, kind: CapKind) -> Option<bool> {
        Some(match kind {
            CapKind::Oled => self.oled.any_read(),
            CapKind::Dock => self.dock.any_read(),
            CapKind::Fans => self.fans.any_read(),
            CapKind::Haptics => self.haptics.value.is_some(),
            CapKind::Argb => self.argb.any_read(),
            CapKind::Aio => self.aio.any_read(),
            CapKind::Capture => self.capture.any_read(),
            _ => return None,
        })
    }

    /// The scale of slider `a`; an empty one when it has none.
    pub fn scale(&self, a: AccValue) -> Scale {
        match a {
            AccValue::OledBrightness | AccValue::OledLowBattery => Scale::linear(0, 100),
            AccValue::OledDim => Scale::linear(0, rzproto::cap::oled::DIM_MAX as i32),
            AccValue::FanDuty(_) | AccValue::FanRpm(_) => {
                self.fans.scale().unwrap_or(Scale::linear(0, 0))
            }
            AccValue::ArgbLeds(port) => self.argb.scale(port),
            AccValue::AioDuty(_) => self.aio.duty_scale(),
            AccValue::AioBrightness(_) => Scale::linear(0, rzproto::cap::aio::MAX as i32),
            AccValue::Volume(_) => CaptureView::scale(),
        }
    }

    /// What slider `a` shows.
    pub fn value(&self, a: AccValue) -> i32 {
        let o = &self.oled;
        match a {
            AccValue::OledBrightness => o.brightness.map_or(0, i32::from),
            AccValue::OledDim => o.dim.map_or(0, i32::from),
            AccValue::OledLowBattery => o.low_battery.map_or(0, i32::from),
            AccValue::FanDuty(fan) | AccValue::FanRpm(fan) => self.fans.slider_value(fan),
            AccValue::ArgbLeds(port) => self.argb.value(port),
            AccValue::AioDuty(part) => self.aio.duty(part),
            AccValue::AioBrightness(part) => self.aio.brightness_of(part).map_or(0, i32::from),
            AccValue::Volume(c) => self.capture.volume(c).map_or(0, i32::from),
        }
    }

    /// The change `n` on slider `a` makes (already within its scale).
    pub fn edit(&self, a: AccValue, n: i32) -> Option<AccessoryEdit> {
        let byte = u8::try_from(n).ok();
        Some(match a {
            AccValue::OledBrightness => OledEdit::Brightness(byte?).into(),
            AccValue::OledDim => OledEdit::Dim(byte?).into(),
            AccValue::OledLowBattery => OledEdit::LowBattery(byte?).into(),
            AccValue::FanDuty(fan) | AccValue::FanRpm(fan) => self.fans.slide(fan, n)?.into(),
            AccValue::ArgbLeds(port) => self.argb.slide(port, n)?.into(),
            AccValue::AioDuty(part) => self.aio.slide_duty(part, n)?.into(),
            AccValue::AioBrightness(part) => self.aio.slide_brightness(part, n)?.into(),
            AccValue::Volume(c) => self.capture.slide(c, n)?.into(),
        })
    }
}

/// A slider of these capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccValue {
    /// Percent.
    OledBrightness,
    /// Minutes, 0 for never.
    OledDim,
    /// Percent, 0 for off.
    OledLowBattery,
    /// A PWM fan's duty cycle in percent, by fan id.
    FanDuty(u8),
    /// A fan's fixed speed in rpm (the cooling pad's slot, the Core X), by
    /// fan id.
    FanRpm(u8),
    /// An ARGB port's LED count, by port (1-based).
    ArgbLeds(u8),
    /// The cooler's pump or fans duty cycle, in percent.
    AioDuty(Part),
    /// The LED brightness of the pump cap or the fans, in percent.
    AioBrightness(Part),
    /// A capture card channel's volume, in percent.
    Volume(Channel),
}

/// One change to these capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessoryEdit {
    Oled(OledEdit),
    Dock(DockEdit),
    Fans(FansEdit),
    Haptics(HapticsEdit),
    Argb(ArgbEdit),
    Aio(AioEdit),
    Capture(CaptureEdit),
}

impl AccessoryEdit {
    pub fn key(&self) -> SettingKey {
        match self {
            AccessoryEdit::Oled(e) => e.key(),
            AccessoryEdit::Dock(e) => e.key(),
            AccessoryEdit::Fans(e) => e.key(),
            AccessoryEdit::Haptics(e) => e.key(),
            AccessoryEdit::Argb(e) => e.key(),
            AccessoryEdit::Aio(e) => e.key(),
            AccessoryEdit::Capture(e) => e.key(),
        }
    }
}

/// Each capability's edit is an [`AccessoryEdit`] and a [`Change`].
macro_rules! from_edit {
    ($($edit:ty => $variant:ident),* $(,)?) => {
        $(impl From<$edit> for AccessoryEdit {
            fn from(e: $edit) -> AccessoryEdit {
                AccessoryEdit::$variant(e)
            }
        }

        impl From<$edit> for Change {
            fn from(e: $edit) -> Change {
                Change::Accessory(AccessoryEdit::$variant(e))
            }
        })*
    };
}

from_edit!(
    OledEdit => Oled,
    DockEdit => Dock,
    FansEdit => Fans,
    HapticsEdit => Haptics,
    ArgbEdit => Argb,
    AioEdit => Aio,
    CaptureEdit => Capture,
);

impl Edit for AccessoryEdit {
    type Target = AccessoryView;

    fn apply(&self, v: &mut AccessoryView) {
        match self {
            AccessoryEdit::Oled(e) => e.apply(&mut v.oled),
            AccessoryEdit::Dock(e) => e.apply(&mut v.dock),
            AccessoryEdit::Fans(e) => e.apply(&mut v.fans),
            AccessoryEdit::Haptics(e) => e.apply(&mut v.haptics),
            AccessoryEdit::Argb(e) => e.apply(&mut v.argb),
            AccessoryEdit::Aio(e) => e.apply(&mut v.aio),
            AccessoryEdit::Capture(e) => e.apply(&mut v.capture),
        }
    }

    fn current(&self, v: &AccessoryView) -> AccessoryEdit {
        match self {
            AccessoryEdit::Oled(e) => AccessoryEdit::Oled(e.current(&v.oled)),
            AccessoryEdit::Dock(e) => AccessoryEdit::Dock(e.current(&v.dock)),
            AccessoryEdit::Fans(e) => AccessoryEdit::Fans(e.current(&v.fans)),
            AccessoryEdit::Haptics(e) => AccessoryEdit::Haptics(e.current(&v.haptics)),
            AccessoryEdit::Argb(e) => AccessoryEdit::Argb(e.current(&v.argb)),
            AccessoryEdit::Aio(e) => AccessoryEdit::Aio(e.current(&v.aio)),
            AccessoryEdit::Capture(e) => AccessoryEdit::Capture(e.current(&v.capture)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rzproto::cap::fans::FanSetting;

    fn view(pid: u16) -> AccessoryView {
        AccessoryView::new(rzproto::catalog::by_pid(pid).unwrap())
    }

    #[test]
    fn the_verified_devices_hold_none_of_it() {
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            let v = view(pid);
            assert!(v.fans.params.is_none() && v.haptics.params.is_none());
            assert!(v.fans.rows.is_empty());
            for k in [
                CapKind::Oled,
                CapKind::Dock,
                CapKind::Fans,
                CapKind::Haptics,
                CapKind::Argb,
                CapKind::Aio,
                CapKind::Capture,
            ] {
                assert_eq!(v.is_read(k), Some(false), "{pid:04x}");
            }
        }
        assert_eq!(view(rzproto::PID_WIRED).is_read(CapKind::Dpi), None);
    }

    #[test]
    fn sliders() {
        let mut v = view(0x02b3);
        assert_eq!(v.scale(AccValue::OledDim).max, 60);
        assert_eq!(v.edit(AccValue::OledBrightness, 300), None);
        v.oled.brightness = Some(75);
        assert_eq!(v.value(AccValue::OledBrightness), 75);
        assert_eq!(v.value(AccValue::OledDim), 0);
        assert_eq!(
            v.edit(AccValue::OledDim, 5),
            Some(AccessoryEdit::Oled(OledEdit::Dim(5)))
        );
        let mut f = view(0x0f3c);
        assert_eq!(f.scale(AccValue::FanDuty(5)), Scale::linear(0, 100));
        f.fans.rows[0].setting = Some(FanSetting::Duty(40));
        assert_eq!(f.value(AccValue::FanDuty(5)), 40);
        let e = f.edit(AccValue::FanDuty(5), 60).unwrap();
        assert_eq!(e.key(), SettingKey::new(CapKind::Fans, 5));
        let mut h = crate::model::History::<AccessoryEdit>::default();
        h.apply(&mut f, e).unwrap();
        assert_eq!(f.fans.setting(5), Some(FanSetting::Duty(60)));
        h.undo(&mut f).unwrap();
        assert_eq!(f.fans.setting(5), Some(FanSetting::Duty(40)));
        // No slider on a fan whose mode is a preset.
        assert_eq!(view(0x0f3c).edit(AccValue::FanDuty(5), 60), None);
    }

    #[test]
    fn argb_aio_and_capture_sliders() {
        use rzproto::cap::aio::{Brightness, Cooling, Fans};
        use rzproto::cap::capture::Volumes;
        // ARGB: a port's LED count.
        let mut a = view(0x0f2c);
        a.argb.max_leds = 120;
        a.argb.set_counts(&[10, 20, 30]);
        assert_eq!(a.is_read(CapKind::Argb), Some(true));
        assert_eq!(a.scale(AccValue::ArgbLeds(2)), Scale::linear(0, 120));
        assert_eq!(a.value(AccValue::ArgbLeds(3)), 30);
        let e = a.edit(AccValue::ArgbLeds(1), 50).unwrap();
        assert_eq!(e.key(), SettingKey::new(CapKind::Argb, 1));
        // The cooler: the fans' duty, the pump cap's brightness.
        let mut c = view(0x0f35);
        assert_eq!(c.edit(AccValue::AioDuty(Part::Fans), 50), None);
        c.aio.fans = Some(Fans {
            count: 2,
            detected: true,
            set: Cooling { mode: 1, duty: 20 },
            actual: Cooling { mode: 1, duty: 20 },
            rpm: 700,
        });
        c.aio.brightness = Some(Brightness { pump: 40, fans: 50 });
        assert_eq!(c.is_read(CapKind::Aio), Some(true));
        assert_eq!(c.scale(AccValue::AioDuty(Part::Fans)).min, 20);
        assert_eq!(c.value(AccValue::AioBrightness(Part::Pump)), 40);
        let mut h = crate::model::History::<AccessoryEdit>::default();
        let e = c.edit(AccValue::AioDuty(Part::Fans), 65).unwrap();
        h.apply(&mut c, e).unwrap();
        assert_eq!(c.value(AccValue::AioDuty(Part::Fans)), 65);
        h.undo(&mut c).unwrap();
        assert_eq!(c.value(AccValue::AioDuty(Part::Fans)), 20);
        // The capture card: a channel's volume.
        let mut r = view(0x0d03);
        assert_eq!(r.is_read(CapKind::Capture), Some(false));
        r.capture.volumes = Some(Volumes([1, 2, 3, 4, 5]));
        assert_eq!(r.value(AccValue::Volume(Channel::Pc)), 4);
        assert_eq!(
            r.edit(AccValue::Volume(Channel::Pc), 90),
            Some(AccessoryEdit::Capture(CaptureEdit::Volume(Channel::Pc, 90)))
        );
    }

    #[test]
    fn the_cooler_and_the_capture_card_talk_their_own_family() {
        let by = |pid| rzproto::catalog::by_pid(pid).unwrap();
        assert!(aio_reachable(by(0x0f35)) && own_family(by(0x0f35)));
        assert!(capture_reachable(by(0x0d03)) && own_family(by(0x0d03)));
        // 90-byte report devices, the ARGB controllers among them, do not.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
            0x0f1f,
        ] {
            assert!(!own_family(by(pid)), "{pid:04x}");
        }
        for info in rzproto::catalog::all() {
            if own_family(info) {
                assert!(info.p25().is_none(), "{}", info.name);
            }
        }
    }
}
