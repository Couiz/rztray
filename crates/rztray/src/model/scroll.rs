//! The scroll wheel ([`Cap::Scroll`]): its mode (tactile, free spin and,
//! on ScrollModeV2 wheels, micro-tactile), the modes its mode button
//! switches between (HaptiCore wheels), scroll acceleration and smart
//! reel. Which of them a device has comes from its entry's
//! [`ScrollMask`], as in `rzproto::cap::scroll`.

use rzproto::cap::scroll::{EnabledModes, WheelMode};
use rzproto::catalog::{Cap, ScrollMask};
use rzproto::{CapKind, SettingKey};

use super::Edit;

const V2: [(ScrollMask, WheelMode); 3] = [
    (ScrollMask::TACTILE_V2, WheelMode::Tactile),
    (ScrollMask::FREE_SPIN_V2, WheelMode::FreeSpin),
    (ScrollMask::MICRO_V2, WheelMode::MicroTactile),
];

/// The scroll settings as the window shows them. A setting is `None`
/// until read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollView {
    /// The entry's features; none without [`Cap::Scroll`].
    pub features: ScrollMask,
    pub mode: Option<WheelMode>,
    /// The modes the wheel's mode button switches between.
    pub enabled: Option<EnabledModes>,
    pub acceleration: Option<bool>,
    /// Shown, not set: its range is not known.
    pub acceleration_level: Option<u8>,
    pub smart_reel: Option<bool>,
    /// Shown, not set: its range is not known.
    pub smart_reel_level: Option<u8>,
}

impl ScrollView {
    /// Nothing read yet, with the features of `cap`.
    pub fn new(cap: Option<&Cap>) -> ScrollView {
        let features = match cap {
            Some(Cap::Scroll { features }) => *features,
            _ => ScrollMask::NONE,
        };
        ScrollView {
            features,
            ..ScrollView::default()
        }
    }

    /// Whether the mode is set with ScrollModeV2 (`02/30`, `15/0b`).
    pub fn v2(&self) -> bool {
        V2.iter().any(|&(b, _)| self.features.contains(b))
    }

    /// The modes the wheel can be set to, in Synapse's order (the order
    /// the mode button cycles through); empty when it has no mode switch.
    pub fn modes(&self) -> Vec<WheelMode> {
        if self.v2() {
            self.button_modes()
        } else if self.features.contains(ScrollMask::MODE) {
            vec![WheelMode::Tactile, WheelMode::FreeSpin]
        } else {
            Vec::new()
        }
    }

    /// The modes the mode button can switch between: the ScrollModeV2
    /// ones, or all three on a HaptiCore wheel without them; empty when
    /// the wheel has no such setting.
    pub fn button_modes(&self) -> Vec<WheelMode> {
        if self.v2() {
            V2.iter()
                .filter(|&&(b, _)| self.features.contains(b))
                .map(|&(_, m)| m)
                .collect()
        } else if self.features.contains(ScrollMask::HAPTIC) {
            V2.iter().map(|&(_, m)| m).collect()
        } else {
            Vec::new()
        }
    }

    /// Whether any setting was read.
    pub fn any_read(&self) -> bool {
        self.mode.is_some()
            || self.enabled.is_some()
            || self.acceleration.is_some()
            || self.smart_reel.is_some()
    }
}

/// `enabled` with `mode` turned on or off. At least one mode stays on:
/// turning off the last one gives `None`.
pub fn toggled(enabled: EnabledModes, mode: WheelMode) -> Option<EnabledModes> {
    let on = enabled.contains(mode);
    let modes: Vec<WheelMode> = WheelMode::NAMES
        .iter()
        .map(|&(_, m)| m)
        .filter(|&m| if m == mode { !on } else { enabled.contains(m) })
        .collect();
    // Bits we do not know stay as they were.
    let kept = enabled.0 & !EnabledModes::of(&WheelMode::NAMES.map(|(_, m)| m)).0;
    (!modes.is_empty()).then(|| EnabledModes(EnabledModes::of(&modes).0 | kept))
}

/// One scroll change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollEdit {
    /// On a ScrollModeV2 wheel the mode is also enabled for the mode
    /// button, as the device does.
    Mode(WheelMode),
    /// On a ScrollModeV2 wheel whose mode is no longer enabled, the wheel
    /// switches to the first enabled one, as the device does.
    Enabled(EnabledModes),
    Acceleration(bool),
    SmartReel(bool),
}

impl ScrollEdit {
    /// The setting it changes, as `rzproto::cap::scroll` names them.
    pub fn key(&self) -> SettingKey {
        SettingKey::new(
            CapKind::Scroll,
            match self {
                ScrollEdit::Mode(_) => 0,
                ScrollEdit::Enabled(_) => 1,
                ScrollEdit::Acceleration(_) => 2,
                ScrollEdit::SmartReel(_) => 4,
            },
        )
    }
}

impl Edit for ScrollEdit {
    type Target = ScrollView;

    fn apply(&self, v: &mut ScrollView) {
        let v2 = v.v2();
        match *self {
            ScrollEdit::Mode(m) => {
                if let Some(mode) = v.mode.as_mut() {
                    *mode = m;
                    if let Some(e) = v.enabled.as_mut().filter(|e| v2 && !e.contains(m)) {
                        *e = e.with(m);
                    }
                }
            }
            ScrollEdit::Enabled(want) => {
                if let Some(e) = v.enabled.as_mut() {
                    *e = want;
                    if let Some(mode) = v.mode.as_mut().filter(|m| v2 && !want.contains(**m)) {
                        if let Some(&first) = want.modes().first() {
                            *mode = first;
                        }
                    }
                }
            }
            ScrollEdit::Acceleration(on) => {
                if let Some(a) = v.acceleration.as_mut() {
                    *a = on;
                }
            }
            ScrollEdit::SmartReel(on) => {
                if let Some(r) = v.smart_reel.as_mut() {
                    *r = on;
                }
            }
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &ScrollView) -> ScrollEdit {
        match *self {
            ScrollEdit::Mode(m) => ScrollEdit::Mode(v.mode.unwrap_or(m)),
            ScrollEdit::Enabled(e) => ScrollEdit::Enabled(v.enabled.unwrap_or(e)),
            ScrollEdit::Acceleration(on) => ScrollEdit::Acceleration(v.acceleration.unwrap_or(on)),
            ScrollEdit::SmartReel(on) => ScrollEdit::SmartReel(v.smart_reel.unwrap_or(on)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use WheelMode::*;

    fn view(pid: u16) -> ScrollView {
        let info = rzproto::catalog::by_pid(pid).unwrap();
        ScrollView::new(info.caps.iter().find(|c| c.kind() == CapKind::Scroll))
    }

    /// Basilisk V4 Pro: ScrollModeV2 with all three modes.
    fn basilisk_v4() -> ScrollView {
        ScrollView {
            mode: Some(Tactile),
            enabled: Some(EnabledModes::of(&[Tactile, FreeSpin])),
            acceleration: Some(false),
            acceleration_level: Some(2),
            smart_reel: Some(true),
            smart_reel_level: Some(2),
            ..view(0x00e2)
        }
    }

    #[test]
    fn features_come_from_the_entry() {
        let v4 = view(0x00e2);
        assert!(v4.v2());
        assert_eq!(v4.modes(), [Tactile, FreeSpin, MicroTactile]);
        assert_eq!(v4.button_modes(), v4.modes());
        assert!(v4.features.contains(ScrollMask::ACCELERATION));
        assert!(!v4.any_read());
        // Basilisk V3 Pro: tactile or free spin with 02/14, no mode button.
        let v3 = view(0x00aa);
        assert!(!v3.v2());
        assert_eq!(v3.modes(), [Tactile, FreeSpin]);
        assert!(v3.button_modes().is_empty());
        // The verified devices have no scroll settings.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
        ] {
            let v = view(pid);
            assert_eq!(v, ScrollView::default(), "{pid:04x}");
            assert!(v.modes().is_empty() && v.button_modes().is_empty());
        }
        // HaptiCore without ScrollModeV2 bits: all three for the button,
        // no mode switch of its own.
        let haptic = ScrollView {
            features: ScrollMask::HAPTIC,
            ..ScrollView::default()
        };
        assert!(haptic.modes().is_empty());
        assert_eq!(haptic.button_modes(), [Tactile, FreeSpin, MicroTactile]);
    }

    #[test]
    fn toggling_keeps_one_mode() {
        let tf = EnabledModes::of(&[Tactile, FreeSpin]);
        assert_eq!(toggled(tf, MicroTactile), Some(EnabledModes(7)));
        assert_eq!(toggled(tf, FreeSpin), Some(EnabledModes(1)));
        assert_eq!(toggled(EnabledModes(1), Tactile), None, "the last one");
        assert_eq!(
            toggled(EnabledModes(0x81), FreeSpin),
            Some(EnabledModes(0x83))
        );
    }

    #[test]
    fn a_v2_mode_is_enabled_when_picked() {
        let mut v = basilisk_v4();
        let mut h = History::<ScrollEdit>::default();
        assert_eq!(h.apply(&mut v, ScrollEdit::Mode(Tactile)), None, "no-op");
        let w = h.apply(&mut v, ScrollEdit::Mode(MicroTactile)).unwrap();
        assert_eq!(w.before, ScrollEdit::Mode(Tactile));
        assert_eq!(v.mode, Some(MicroTactile));
        assert_eq!(v.enabled, Some(EnabledModes(7)));
        // Undo sets the mode back; the mode stays enabled, as on the device.
        h.undo(&mut v);
        assert_eq!(v.mode, Some(Tactile));
        assert_eq!(v.enabled, Some(EnabledModes(7)));
    }

    #[test]
    fn disabling_the_mode_switches_to_the_first_enabled() {
        let mut v = basilisk_v4();
        v.mode = Some(FreeSpin);
        let mut h = History::<ScrollEdit>::default();
        let micro = EnabledModes::of(&[MicroTactile]);
        let w = h.apply(&mut v, ScrollEdit::Enabled(micro)).unwrap();
        assert_eq!(w.before, ScrollEdit::Enabled(EnabledModes(3)));
        assert_eq!(v.mode, Some(MicroTactile));
        h.undo(&mut v);
        assert_eq!(v.enabled, Some(EnabledModes(3)));
        assert_eq!(v.mode, Some(Tactile), "the first of tactile and free");
        // A mode still enabled stays.
        let w = h.apply(&mut v, ScrollEdit::Enabled(EnabledModes(5)));
        assert!(w.is_some());
        assert_eq!(v.mode, Some(Tactile));
    }

    #[test]
    fn a_02_14_wheel_does_not_link_mode_and_button() {
        let mut v = ScrollView {
            features: ScrollMask::MODE.with(ScrollMask::HAPTIC),
            mode: Some(FreeSpin),
            enabled: Some(EnabledModes(1)),
            ..ScrollView::default()
        };
        ScrollEdit::Mode(Tactile).apply(&mut v);
        ScrollEdit::Mode(FreeSpin).apply(&mut v);
        assert_eq!(v.enabled, Some(EnabledModes(1)));
        ScrollEdit::Enabled(EnabledModes(4)).apply(&mut v);
        assert_eq!(v.mode, Some(FreeSpin));
    }

    #[test]
    fn switches_undo_and_redo() {
        let mut v = basilisk_v4();
        let mut h = History::<ScrollEdit>::default();
        h.apply(&mut v, ScrollEdit::Acceleration(true));
        h.apply(&mut v, ScrollEdit::SmartReel(false));
        assert_eq!((v.acceleration, v.smart_reel), (Some(true), Some(false)));
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(ScrollEdit::SmartReel(true))
        );
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(ScrollEdit::Acceleration(false))
        );
        h.redo(&mut v);
        assert_eq!(v.acceleration, Some(true));
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = view(0x00e2);
        let before = v.clone();
        let mut h = History::<ScrollEdit>::default();
        for e in [
            ScrollEdit::Mode(FreeSpin),
            ScrollEdit::Enabled(EnabledModes(2)),
            ScrollEdit::Acceleration(true),
            ScrollEdit::SmartReel(true),
        ] {
            assert_eq!(h.apply(&mut v, e), None, "{e:?}");
        }
        assert_eq!(v, before);
    }

    #[test]
    fn keys_follow_rzproto() {
        let k = |e: ScrollEdit| e.key();
        assert_eq!(
            k(ScrollEdit::Mode(Tactile)),
            SettingKey::new(CapKind::Scroll, 0)
        );
        assert_eq!(
            k(ScrollEdit::Enabled(EnabledModes(1))),
            SettingKey::new(CapKind::Scroll, 1)
        );
        assert_eq!(k(ScrollEdit::Acceleration(true)).kind, CapKind::Scroll);
        assert_ne!(
            k(ScrollEdit::Acceleration(true)),
            k(ScrollEdit::SmartReel(true))
        );
    }

    #[test]
    fn the_page_shows_once_read() {
        use crate::model::{Change, DeviceView};
        let mut v = DeviceView::new(rzproto::catalog::by_pid(0x00e2).unwrap());
        assert!(v.has(CapKind::Scroll) && !v.shown(CapKind::Scroll));
        let mut h = History::<Change>::default();
        assert_eq!(h.apply(&mut v, ScrollEdit::SmartReel(true).into()), None);
        v.scroll.smart_reel = Some(false);
        assert!(v.shown(CapKind::Scroll));
        let w = h.apply(&mut v, ScrollEdit::SmartReel(true).into()).unwrap();
        assert_eq!(w.before, Change::from(ScrollEdit::SmartReel(false)));
        assert_eq!(w.change.kind(), CapKind::Scroll);
        assert!(!w.change.in_snapshot(None));
        assert_eq!(v.scroll.smart_reel, Some(true));
    }
}
