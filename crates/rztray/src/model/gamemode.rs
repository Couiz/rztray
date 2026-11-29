//! Game mode ([`rzproto::catalog::Cap::GameMode`]): on a keyboard, the
//! Windows keys and some shortcuts stop working.
//!
//! Every keyboard switches game mode with its LED ([`GameModeEdit`]). On
//! the keyboards with the firmware selection (`00/5a`, see
//! [`rzproto::cap::gamemode`]) the keyboard also stores what game mode
//! locks, per onboard profile: the Win key always, Alt+Tab, Alt+F4 and up
//! to three custom key combos ([`GameLocks`], [`GameLockEdit`]).

use rzproto::cap::gamemode::{Combo, Selection, COMBOS};
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// Game mode on or off. The window keeps it as an `Option<bool>`, `None`
/// until read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameModeEdit(pub bool);

impl GameModeEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(CapKind::GameMode)
    }
}

impl Edit for GameModeEdit {
    type Target = Option<bool>;

    fn apply(&self, v: &mut Option<bool>) {
        if let Some(on) = v.as_mut() {
            *on = self.0;
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &Option<bool>) -> GameModeEdit {
        GameModeEdit(v.unwrap_or(self.0))
    }
}

/// What game mode locks on a keyboard with the firmware selection, as
/// read from one onboard profile. Each part is `None` until read; on the
/// other keyboards nothing is ever read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameLocks {
    /// The onboard profile it was read from (the active one, or 1 on a
    /// keyboard without profiles); `None` when the keyboard did not say
    /// which profile is active.
    pub slot: Option<u8>,
    pub selection: Option<Selection>,
    /// The custom combos; only some keyboards have them.
    pub combos: Option<[Combo; COMBOS]>,
}

/// One lock the window offers a switch for. The Win key is not one: the
/// keyboard always locks it in game mode (Synapse always sets it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lock {
    AltTab,
    AltF4,
    /// A custom combo, 0-based.
    Combo(u8),
}

impl Lock {
    /// Whether `sel` locks it.
    pub fn on(self, sel: Selection) -> bool {
        match self {
            Lock::AltTab => sel.alt_tab(),
            Lock::AltF4 => sel.alt_f4(),
            Lock::Combo(i) => sel.combo(i as usize),
        }
    }

    /// `sel` with it locked or not; the other bits are kept.
    pub fn with(self, sel: Selection, on: bool) -> Selection {
        match self {
            Lock::AltTab => sel.with_alt_tab(on),
            Lock::AltF4 => sel.with_alt_f4(on),
            Lock::Combo(i) => sel.with_combo(i as usize, on),
        }
    }
}

impl GameLocks {
    /// The locks to show a switch for, with their state: Alt+Tab, Alt+F4,
    /// then the custom combos that have keys (locking an empty combo does
    /// nothing). Empty until the selection was read.
    pub fn options(&self) -> Vec<(Lock, bool)> {
        let Some(sel) = self.selection else {
            return Vec::new();
        };
        let mut v = vec![Lock::AltTab, Lock::AltF4];
        if let Some(combos) = &self.combos {
            for (i, c) in combos.iter().enumerate() {
                if !c.ids().is_empty() {
                    v.push(Lock::Combo(i as u8));
                }
            }
        }
        v.into_iter().map(|l| (l, l.on(sel))).collect()
    }

    /// The keys of custom combo `i`, when read.
    pub fn combo(&self, i: u8) -> Option<Combo> {
        self.combos.and_then(|c| c.get(i as usize).copied())
    }

    /// The edit that switches `lock`; `None` until the selection was read.
    pub fn toggle(&self, lock: Lock) -> Option<GameLockEdit> {
        let (slot, sel) = (self.slot?, self.selection?);
        Some(GameLockEdit {
            slot,
            selection: lock.with(sel, !lock.on(sel)),
        })
    }
}

/// The selection of onboard profile `slot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameLockEdit {
    pub slot: u8,
    pub selection: Selection,
}

impl GameLockEdit {
    /// The key rzproto's `cap::gamemode` reads and writes the selection
    /// of a profile under.
    pub fn key(&self) -> SettingKey {
        SettingKey::new(CapKind::GameMode, 0x100 | self.slot as u32)
    }
}

impl Edit for GameLockEdit {
    type Target = GameLocks;

    fn apply(&self, v: &mut GameLocks) {
        if v.slot == Some(self.slot) {
            if let Some(sel) = v.selection.as_mut() {
                *sel = self.selection;
            }
        }
    }

    /// Unread, or read from another profile: `self`, so there is nothing
    /// to change or undo.
    fn current(&self, v: &GameLocks) -> GameLockEdit {
        match (v.slot, v.selection) {
            (Some(slot), Some(selection)) if slot == self.slot => GameLockEdit { slot, selection },
            _ => *self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    #[test]
    fn undo_and_redo() {
        let mut v = Some(false);
        let mut h = History::<GameModeEdit>::default();
        assert_eq!(h.apply(&mut v, GameModeEdit(false)), None, "no-op");
        let w = h.apply(&mut v, GameModeEdit(true)).unwrap();
        assert_eq!(w.before, GameModeEdit(false));
        assert_eq!(v, Some(true));
        h.undo(&mut v);
        assert_eq!(v, Some(false));
        h.redo(&mut v);
        assert_eq!(v, Some(true));
        assert_eq!(GameModeEdit(true).key(), SettingKey::of(CapKind::GameMode));
    }

    #[test]
    fn unread_changes_nothing() {
        let mut v = None;
        let mut h = History::<GameModeEdit>::default();
        assert_eq!(h.apply(&mut v, GameModeEdit(true)), None);
        assert_eq!(v, None);
    }

    fn combo(ids: &[u8]) -> Combo {
        Combo::new(ids).unwrap()
    }

    /// Profile 2, Win and Alt+F4 locked, the Mac half set; combo 2 has
    /// keys and is locked, combo 1 has keys, combo 3 none.
    fn read() -> GameLocks {
        GameLocks {
            slot: Some(2),
            selection: Some(Selection {
                sel: 0x5b,
                ext: 0x04,
            }),
            combos: Some([combo(&[58, 38]), combo(&[31]), Combo::NONE]),
        }
    }

    #[test]
    fn options_follow_what_was_read() {
        assert!(GameLocks::default().options().is_empty());
        assert_eq!(GameLocks::default().toggle(Lock::AltTab), None);
        let v = read();
        assert_eq!(
            v.options(),
            [
                (Lock::AltTab, false),
                (Lock::AltF4, true),
                (Lock::Combo(0), false),
                (Lock::Combo(1), true),
            ],
            "the empty combo 3 is left out"
        );
        assert_eq!(v.combo(1), Some(combo(&[31])));
        assert_eq!(v.combo(3), None);
        // A keyboard without combos: Alt+Tab and Alt+F4 only.
        let v = GameLocks {
            combos: None,
            ..read()
        };
        assert_eq!(v.options().len(), 2);
    }

    #[test]
    fn toggles_flip_one_bit_and_keep_the_rest() {
        let v = read();
        let e = v.toggle(Lock::AltTab).unwrap();
        assert_eq!(e.slot, 2);
        assert_eq!((e.selection.sel, e.selection.ext), (0x5f, 0x04));
        let e = v.toggle(Lock::AltF4).unwrap();
        assert_eq!((e.selection.sel, e.selection.ext), (0x53, 0x04));
        let e = v.toggle(Lock::Combo(1)).unwrap();
        assert_eq!((e.selection.sel, e.selection.ext), (0x5b, 0x00));
        let e = v.toggle(Lock::Combo(0)).unwrap();
        assert_eq!((e.selection.sel, e.selection.ext), (0x5b, 0x06));
        // Unknown active profile: nothing to write to.
        let v = GameLocks {
            slot: None,
            ..read()
        };
        assert_eq!(v.toggle(Lock::AltTab), None);
    }

    #[test]
    fn selection_undo_and_redo() {
        let mut v = read();
        let mut h = History::<GameLockEdit>::default();
        let e = v.toggle(Lock::AltTab).unwrap();
        let w = h.apply(&mut v, e).unwrap();
        assert_eq!(w.before.selection.sel, 0x5b);
        assert!(v.selection.unwrap().alt_tab());
        assert_eq!(h.apply(&mut v, e), None, "already set");
        h.undo(&mut v);
        assert_eq!(v, read());
        h.redo(&mut v);
        assert!(v.selection.unwrap().alt_tab());
        assert_eq!(
            e.key(),
            SettingKey::new(CapKind::GameMode, 0x102),
            "rzproto's selection key of profile 2"
        );
    }

    #[test]
    fn unread_or_other_profile_changes_nothing() {
        let e = GameLockEdit {
            slot: 2,
            selection: Selection { sel: 0x07, ext: 0 },
        };
        let mut h = History::<GameLockEdit>::default();
        let mut unread = GameLocks::default();
        assert_eq!(h.apply(&mut unread, e), None);
        assert_eq!(unread, GameLocks::default());
        let mut other = GameLocks {
            slot: Some(1),
            ..read()
        };
        assert_eq!(h.apply(&mut other, e), None);
        assert_eq!(other.selection, read().selection);
    }

    /// The Huntsman V3 Pro Mini 8KHz: the selection, five profiles.
    const SELECTION_KBD: u16 = 0x02d1;

    #[test]
    fn the_locks_show_game_mode_on_the_view() {
        use crate::model::{Change, DeviceView};
        let info = rzproto::catalog::by_pid(SELECTION_KBD).unwrap();
        let mut v = DeviceView::new(info);
        assert!(!v.shown(CapKind::GameMode));
        // The LED read failed, the selection did not: the card shows.
        v.game_locks = read();
        assert!(v.shown(CapKind::GameMode));
        let mut h = History::<Change>::default();
        let c: Change = v.game_locks.toggle(Lock::AltTab).unwrap().into();
        assert!(!c.in_snapshot(None) && c.undoable());
        assert_eq!(c.kind(), CapKind::GameMode);
        let w = h.apply(&mut v, c).unwrap();
        assert!(v.game_locks.selection.unwrap().alt_tab());
        w.failed(&mut v);
        assert_eq!(v.game_locks, read(), "a failed write shows the old value");
    }

    #[test]
    fn the_flyout_switches_game_mode_on_every_keyboard() {
        use crate::devices::Quick;
        use rzproto::catalog::{self, Cap, GameModeCmd};
        let mut keyboards = 0;
        for info in catalog::all() {
            let Some(&Cap::GameMode { cmd }) =
                info.caps.iter().find(|c| c.kind() == CapKind::GameMode)
            else {
                continue;
            };
            // Laptop game mode (00/08) joins the button too.
            let want = info.p25().is_some();
            assert_eq!(Quick::of(info).game_mode, want, "{}", info.name);
            keyboards += (want && cmd != GameModeCmd::Laptop08) as usize;
        }
        assert!(keyboards > 10, "{keyboards}");
        let q = Quick::of(catalog::by_pid(SELECTION_KBD).unwrap());
        assert!(q.game_mode && q.controls());
    }
}
