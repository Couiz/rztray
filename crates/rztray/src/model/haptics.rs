//! Chair haptics ([`Cap::Haptics`]): on or off and the intensity level,
//! the one setting the firmware keeps (`rzproto::cap::haptics`).
//!
//! [`Cap::Haptics`]: rzproto::catalog::Cap::Haptics

use rzproto::cap::haptics::{Haptics, Params};
use rzproto::catalog::Cap;
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// What the window shows; `None` until read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HapticsView {
    /// The entry's levels; `None` without [`Cap::Haptics`].
    pub params: Option<Params>,
    pub value: Option<Haptics>,
}

impl HapticsView {
    pub fn new(cap: Option<&Cap>) -> HapticsView {
        HapticsView {
            params: cap.and_then(Params::of),
            value: None,
        }
    }

    /// The level numbers the window offers, the entry's.
    pub fn levels(&self) -> Vec<u8> {
        self.params
            .map_or(Vec::new(), |p| (p.min_level()..=p.max_level()).collect())
    }

    /// The change that turns haptics on or off, keeping the level.
    pub fn toggle(&self) -> Option<HapticsEdit> {
        let h = self.value?;
        Some(HapticsEdit(Haptics { on: !h.on, ..h }))
    }

    /// The change to level `level`, which also turns haptics on (as
    /// Synapse's slider does). A level the chair does not have, or one
    /// already set, changes nothing.
    pub fn set_level(&self, level: u8) -> Option<HapticsEdit> {
        let h = self.value?;
        let want = Haptics { on: true, level };
        (self.levels().contains(&level) && want != h).then_some(HapticsEdit(want))
    }
}

/// The new setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HapticsEdit(pub Haptics);

impl HapticsEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(CapKind::Haptics)
    }
}

impl Edit for HapticsEdit {
    type Target = HapticsView;

    fn apply(&self, v: &mut HapticsView) {
        if let Some(h) = v.value.as_mut() {
            *h = self.0;
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &HapticsView) -> HapticsEdit {
        HapticsEdit(v.value.unwrap_or(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn view() -> HapticsView {
        let info = rzproto::catalog::by_pid(0x0f6d).unwrap();
        HapticsView::new(info.caps.iter().find(|c| c.kind() == CapKind::Haptics))
    }

    #[test]
    fn levels_toggle_and_undo() {
        let mut v = view();
        assert_eq!(v.levels(), [1, 2, 3, 4, 5, 6]);
        assert_eq!(v.toggle(), None);
        assert_eq!(v.set_level(3), None);
        v.value = Some(Haptics {
            on: false,
            level: 4,
        });
        let e = v.toggle().unwrap();
        assert_eq!(e.0, Haptics { on: true, level: 4 });
        assert_eq!(e.key(), SettingKey::of(CapKind::Haptics));
        // A level turns haptics on; out of range is refused.
        assert_eq!(v.set_level(2).unwrap().0, Haptics { on: true, level: 2 });
        assert_eq!(v.set_level(0), None);
        assert_eq!(v.set_level(7), None);
        let mut h = History::<HapticsEdit>::default();
        h.apply(&mut v, e).unwrap();
        assert_eq!(v.set_level(4), None);
        h.undo(&mut v).unwrap();
        assert_eq!(v.value.map(|h| h.on), Some(false));
        assert!(HapticsView::new(None).levels().is_empty());
    }
}
