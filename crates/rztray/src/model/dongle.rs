//! The dongle's indicator LEDs ([`rzproto::catalog::Cap::DongleLeds`]):
//! what each of the HyperSpeed dongle's three LEDs shows.

use rzproto::{CapKind, LedMode, SettingKey};

use super::Edit;

/// The three LEDs, left to right. The window keeps them as an
/// `Option<[LedMode; 3]>`, `None` until read (and on a cable, where the
/// mouse has no dongle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DongleEdit(pub [LedMode; 3]);

impl DongleEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(CapKind::DongleLeds)
    }
}

impl Edit for DongleEdit {
    type Target = Option<[LedMode; 3]>;

    fn apply(&self, v: &mut Option<[LedMode; 3]>) {
        if let Some(l) = v.as_mut() {
            *l = self.0;
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &Option<[LedMode; 3]>) -> DongleEdit {
        DongleEdit(v.unwrap_or(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::LedMode::*;

    #[test]
    fn undo_and_redo() {
        let mut v = Some([Battery, LinkQuality, Off]);
        let mut h = History::<DongleEdit>::default();
        let w = h.apply(&mut v, DongleEdit([Off, Off, Off])).unwrap();
        assert_eq!(w.before, DongleEdit([Battery, LinkQuality, Off]));
        h.undo(&mut v);
        assert_eq!(v, Some([Battery, LinkQuality, Off]));
        h.redo(&mut v);
        assert_eq!(v, Some([Off, Off, Off]));
        assert_eq!(w.change.key(), SettingKey::of(CapKind::DongleLeds));
    }

    #[test]
    fn unread_changes_nothing() {
        let mut v = None;
        let mut h = History::<DongleEdit>::default();
        assert_eq!(h.apply(&mut v, DongleEdit([Off, Off, Off])), None);
        assert_eq!(v, None);
    }
}
