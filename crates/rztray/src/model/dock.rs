//! Docks and chargers ([`Cap::Dock`]): the dock's LED following the
//! docked device, the charging lighting effect, and what the dock only
//! reports: the charging state of the device on it and the devices paired
//! with its receiver. Which of them a dock has comes from its entry's
//! [`DockMask`], as in `rzproto::cap::dock`. The dock's own lighting and
//! brightness are on the Lighting page, like any other LED.
//!
//! [`Cap::Dock`]: rzproto::catalog::Cap::Dock

use rzproto::cap::dock::PairedSlot;
use rzproto::catalog::{Cap, DockMask};
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// What the window shows of a dock; each is `None` until read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DockView {
    /// The entry's features; none without [`Cap::Dock`].
    pub features: DockMask,
    pub led_sync: Option<bool>,
    pub charging_effect: Option<bool>,
    /// Read only: the raw charging state (not decoded anywhere).
    pub charge_status: Option<u8>,
    /// Read only: the receiver's slots, empty ones included.
    pub paired: Option<Vec<PairedSlot>>,
}

impl DockView {
    /// Nothing read yet, with the features of `cap`.
    pub fn new(cap: Option<&Cap>) -> DockView {
        DockView {
            features: match cap {
                Some(Cap::Dock { features }) => *features,
                _ => DockMask::NONE,
            },
            ..DockView::default()
        }
    }

    pub fn any_read(&self) -> bool {
        self.led_sync.is_some()
            || self.charging_effect.is_some()
            || self.charge_status.is_some()
            || self.paired.is_some()
    }

    /// The paired devices, without the empty slots.
    pub fn paired_devices(&self) -> Vec<PairedSlot> {
        self.paired
            .iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .copied()
            .collect()
    }
}

/// One change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEdit {
    LedSync(bool),
    ChargingEffect(bool),
}

impl DockEdit {
    /// The setting it changes: `rzproto::cap::dock` keys each by its
    /// feature's bit.
    pub fn key(&self) -> SettingKey {
        let f = match self {
            DockEdit::LedSync(_) => DockMask::LED_SYNC,
            DockEdit::ChargingEffect(_) => DockMask::CHARGING_EFFECT,
        };
        SettingKey::new(CapKind::Dock, f.0)
    }
}

impl Edit for DockEdit {
    type Target = DockView;

    fn apply(&self, v: &mut DockView) {
        let (slot, on) = match *self {
            DockEdit::LedSync(on) => (&mut v.led_sync, on),
            DockEdit::ChargingEffect(on) => (&mut v.charging_effect, on),
        };
        if let Some(s) = slot.as_mut() {
            *s = on;
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &DockView) -> DockEdit {
        match *self {
            DockEdit::LedSync(on) => DockEdit::LedSync(v.led_sync.unwrap_or(on)),
            DockEdit::ChargingEffect(on) => {
                DockEdit::ChargingEffect(v.charging_effect.unwrap_or(on))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::cap::dock::EMPTY_SLOT;

    fn view(pid: u16) -> DockView {
        let info = rzproto::catalog::by_pid(pid).unwrap();
        DockView::new(info.caps.iter().find(|c| c.kind() == CapKind::Dock))
    }

    #[test]
    fn features_come_from_the_entry() {
        // Mouse Dock Pro: all four.
        let d = view(0x00a4);
        for f in [
            DockMask::CHARGE_STATUS,
            DockMask::LED_SYNC,
            DockMask::CHARGING_EFFECT,
            DockMask::PAIRED,
        ] {
            assert!(d.features.contains(f));
        }
        // The HyperPolling dongle only lists its paired devices.
        assert_eq!(view(0x00b3).features, DockMask::PAIRED);
        assert!(!d.any_read());
    }

    #[test]
    fn switches_apply_and_undo() {
        let mut v = DockView {
            led_sync: Some(false),
            charging_effect: Some(true),
            ..view(0x00a4)
        };
        let mut h = History::<DockEdit>::default();
        h.apply(&mut v, DockEdit::LedSync(true)).unwrap();
        h.apply(&mut v, DockEdit::ChargingEffect(false)).unwrap();
        assert_eq!((v.led_sync, v.charging_effect), (Some(true), Some(false)));
        h.undo(&mut v).unwrap();
        assert_eq!(v.charging_effect, Some(true));
        assert!(h.apply(&mut v, DockEdit::LedSync(true)).is_none());
        assert_eq!(DockEdit::LedSync(true).key().sel, DockMask::LED_SYNC.0);
        // Unread: nothing happens.
        let mut u = view(0x00a4);
        assert!(h.apply(&mut u, DockEdit::LedSync(true)).is_none());
        assert_eq!(u.led_sync, None);
    }

    #[test]
    fn empty_slots_are_left_out() {
        let slot = |pid| PairedSlot { status: 3, pid };
        let v = DockView {
            paired: Some(vec![slot(0x00b6), slot(EMPTY_SLOT), slot(0x00b7)]),
            ..view(0x00b3)
        };
        assert!(v.any_read());
        assert_eq!(v.paired_devices(), [slot(0x00b6), slot(0x00b7)]);
        assert!(view(0x00b3).paired_devices().is_empty());
    }
}
