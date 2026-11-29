//! Onboard profiles ([`Cap::Profiles`]): the slots a device keeps its
//! settings in, which of them hold a profile, the one in use, and
//! switching to another. Creating and deleting profiles is left to rzctl:
//! a slot filled here would have no name in Synapse.

use std::ops::RangeInclusive;

use rzproto::catalog::Cap;
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// What one slot holds, as the window shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The profile in use.
    InUse,
    /// A profile the device can switch to.
    Saved,
    /// Nothing: Synapse has to fill it first.
    Empty,
    /// The list of filled slots was not read.
    Unknown,
}

/// The onboard profiles as the window shows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfilesView {
    /// The entry's slot count; 0 without [`Cap::Profiles`].
    pub slots: u8,
    /// The profile in use; `None` until read.
    pub active: Option<u8>,
    /// The slots that hold a profile; `None` when not read.
    pub filled: Option<Vec<u8>>,
    /// The names Synapse gave the profiles, by slot (index 0 is slot 1);
    /// `None` where there is none or it was not read.
    pub names: Vec<Option<String>>,
}

impl ProfilesView {
    /// Nothing read yet, for `cap`, or no profiles for other capabilities.
    pub fn new(cap: Option<&Cap>) -> ProfilesView {
        let slots = match cap {
            Some(&Cap::Profiles { slots }) => slots,
            _ => 0,
        };
        ProfilesView {
            slots,
            names: vec![None; slots as usize],
            ..ProfilesView::default()
        }
    }

    /// The slot ids, from 1.
    pub fn ids(&self) -> RangeInclusive<u8> {
        1..=self.slots
    }

    /// What slot `id` holds. The one in use always holds a profile, even
    /// when the list leaves it out.
    pub fn slot(&self, id: u8) -> Slot {
        if self.active == Some(id) {
            return Slot::InUse;
        }
        match &self.filled {
            Some(f) if f.contains(&id) => Slot::Saved,
            Some(_) => Slot::Empty,
            None => Slot::Unknown,
        }
    }

    /// Whether a click on slot `id` switches to it: the profile in use was
    /// read, and the slot is another one that may hold a profile (when the
    /// list was not read, the device says whether it does).
    pub fn can_switch(&self, id: u8) -> bool {
        self.active.is_some()
            && self.ids().contains(&id)
            && matches!(self.slot(id), Slot::Saved | Slot::Unknown)
    }

    /// The name of slot `id`, when it has one.
    pub fn name(&self, id: u8) -> Option<&str> {
        self.names.get(id.checked_sub(1)? as usize)?.as_deref()
    }

    /// Records the name read for slot `id`; blank names are none.
    pub fn set_name(&mut self, id: u8, name: Option<String>) {
        let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        if let Some(slot) = id
            .checked_sub(1)
            .and_then(|i| self.names.get_mut(i as usize))
        {
            *slot = name;
        }
    }
}

/// Switches to the profile in slot `.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileEdit(pub u8);

impl ProfileEdit {
    /// rzproto's selector 0: the profile in use.
    pub fn key(&self) -> SettingKey {
        SettingKey::new(CapKind::Profiles, 0)
    }
}

impl Edit for ProfileEdit {
    type Target = ProfilesView;

    fn apply(&self, v: &mut ProfilesView) {
        if let Some(a) = v.active.as_mut() {
            *a = self.0;
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &ProfilesView) -> ProfileEdit {
        ProfileEdit(v.active.unwrap_or(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    /// The Razer Lancehead: four slots.
    fn lancehead() -> ProfilesView {
        let info = rzproto::catalog::by_pid(0x0059).unwrap();
        ProfilesView::new(info.caps.iter().find(|c| c.kind() == CapKind::Profiles))
    }

    fn read() -> ProfilesView {
        ProfilesView {
            active: Some(1),
            filled: Some(vec![1, 3]),
            ..lancehead()
        }
    }

    #[test]
    fn slots_come_from_the_entry() {
        let v = lancehead();
        assert_eq!(v.slots, 4);
        assert_eq!(v.ids().collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(v.names.len(), 4);
        assert_eq!(v.active, None, "unread");
        assert!(!v.can_switch(2), "nothing to switch from");
        let none = ProfilesView::new(None);
        assert_eq!(none.slots, 0);
        assert_eq!(none.ids().count(), 0);
    }

    #[test]
    fn what_each_slot_holds() {
        let mut v = read();
        assert_eq!(v.slot(1), Slot::InUse);
        assert_eq!(v.slot(2), Slot::Empty);
        assert_eq!(v.slot(3), Slot::Saved);
        assert!(v.can_switch(3));
        assert!(!v.can_switch(1), "already in use");
        assert!(!v.can_switch(2), "empty");
        assert!(!v.can_switch(5), "no such slot");
        // The one in use holds a profile even when the list leaves it out.
        v.active = Some(4);
        assert_eq!(v.slot(4), Slot::InUse);
        assert!(v.can_switch(1));
        // Without the list, the device decides.
        v.filled = None;
        assert_eq!(v.slot(2), Slot::Unknown);
        assert!(v.can_switch(2));
    }

    #[test]
    fn names() {
        let mut v = read();
        v.set_name(3, Some("  Gaming ".into()));
        v.set_name(2, Some("   ".into()));
        v.set_name(9, Some("nowhere".into()));
        v.set_name(0, Some("nowhere".into()));
        assert_eq!(v.name(3), Some("Gaming"));
        assert_eq!(v.name(2), None, "blank");
        assert_eq!(v.name(1), None);
        assert_eq!(v.name(0), None);
        assert_eq!(v.name(9), None);
    }

    #[test]
    fn undo_and_redo() {
        let mut v = read();
        let mut h = History::<ProfileEdit>::default();
        assert_eq!(h.apply(&mut v, ProfileEdit(1)), None, "no-op");
        let w = h.apply(&mut v, ProfileEdit(3)).unwrap();
        assert_eq!((w.change, w.before), (ProfileEdit(3), ProfileEdit(1)));
        assert_eq!(v.active, Some(3));
        assert_eq!((v.slot(1), v.slot(3)), (Slot::Saved, Slot::InUse));
        assert_eq!(h.undo(&mut v).map(|w| w.change), Some(ProfileEdit(1)));
        assert_eq!(v.active, Some(1));
        assert_eq!(h.redo(&mut v).map(|w| w.change), Some(ProfileEdit(3)));
    }

    #[test]
    fn unread_profile_changes_nothing() {
        let mut v = lancehead();
        let mut h = History::<ProfileEdit>::default();
        assert_eq!(h.apply(&mut v, ProfileEdit(2)), None);
        assert_eq!(v.active, None);
        assert_eq!(
            ProfileEdit(2).key(),
            SettingKey::new(CapKind::Profiles, 0),
            "rzproto's selector of the profile in use"
        );
    }
}
