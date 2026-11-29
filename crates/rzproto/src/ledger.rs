//! Write-after-read bookkeeping (docs/protocol.md, section 5): which settings of a
//! device were read successfully in this process.
//!
//! A successful read records its [`SettingKey`], a failed one removes it;
//! a write to a device whose entry is not verified needs its key here
//! (see [`crate::session`], which also lists the writes that are not read
//! back, or only in part, [`crate::session::Unreadable`]). There is one ledger per
//! process and per device, shared by every session opened on it. This
//! module does not watch for devices: a long-running application drops
//! the ledgers of disconnected devices by calling [`retain`] after each
//! enumeration, and until it does, a device that comes back keeps what
//! was read from it before. A one-shot process (rzctl) ends with its
//! ledgers.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use crate::cap::SettingKey;
use crate::io::{Collection, Found};

/// The settings read from one device.
#[derive(Debug, Default)]
pub struct Ledger {
    read: Mutex<HashSet<SettingKey>>,
}

impl Ledger {
    fn set(&self) -> std::sync::MutexGuard<'_, HashSet<SettingKey>> {
        // A panic while holding the lock leaves a valid set behind.
        self.read.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn record(&self, key: SettingKey) {
        self.set().insert(key);
    }

    pub fn forget(&self, key: SettingKey) {
        self.set().remove(&key);
    }

    /// Whether `key` was read successfully (and not failed since).
    pub fn has(&self, key: SettingKey) -> bool {
        self.set().contains(&key)
    }

    pub fn clear(&self) {
        self.set().clear();
    }

    /// The keys read so far, sorted.
    pub fn keys(&self) -> Vec<SettingKey> {
        let mut keys: Vec<SettingKey> = self.set().iter().copied().collect();
        keys.sort();
        keys
    }
}

/// Which physical device a ledger belongs to: the PID and the unit. The
/// unit is the device's container id, which Windows derives from the USB
/// serial number when the device has one, so it identifies one device
/// while it stays plugged in; without a container, the path of a
/// collection: its first one for [`LedgerId::of`], the one a session
/// talks through for its ledger ([`LedgerId::of_channel`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LedgerId {
    pub pid: u16,
    pub unit: String,
}

impl LedgerId {
    /// The unit `found` is: what tells it from the other devices of an
    /// enumeration, and from one enumeration to the next.
    pub fn of(found: &Found) -> LedgerId {
        LedgerId::with_path(found, found.collections.first().map(|c| c.path.as_str()))
    }

    /// The ledger of a session that talks to `found` through `channel`.
    /// Without a container id nothing says that the collections of
    /// `found` are one device (two units of one PID can be listed as
    /// one), so what was read through one collection allows writes
    /// through that collection only: when its unit is unplugged, the
    /// reads do not pass to the unit that is left.
    pub fn of_channel(found: &Found, channel: &Collection) -> LedgerId {
        LedgerId::with_path(found, Some(&channel.path))
    }

    fn with_path(found: &Found, path: Option<&str>) -> LedgerId {
        let mut unit = match found.container {
            Some(g) => g.to_string(),
            None => path.unwrap_or_default().to_ascii_lowercase(),
        };
        // The keyboard on a Turret receiver has the receiver's PID: the
        // guest of a DualLink dongle is another device than its host.
        if found.is_guest() {
            unit.push_str(" guest");
        }
        LedgerId {
            pid: found.pid,
            unit,
        }
    }
}

fn registry() -> std::sync::MutexGuard<'static, HashMap<LedgerId, Arc<Ledger>>> {
    static LEDGERS: OnceLock<Mutex<HashMap<LedgerId, Arc<Ledger>>>> = OnceLock::new();
    LEDGERS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The ledger of a device, created on first use.
pub fn for_device(id: &LedgerId) -> Arc<Ledger> {
    let mut ledgers = registry();
    // Every session asks; the id is copied only for a device's first.
    if let Some(ledger) = ledgers.get(id) {
        return ledger.clone();
    }
    ledgers.entry(id.clone()).or_default().clone()
}

/// Drops the ledgers of devices that are no longer connected: call it
/// with the result of each enumeration. A device that comes back starts
/// with an empty ledger. A device without a container id keeps the
/// ledger of each collection it still has ([`LedgerId::of_channel`]).
pub fn retain(present: &[Found]) {
    let ids = ids_of(present);
    registry().retain(|id, _| ids.contains(id));
}

/// Held by the tests that count on what the registry holds, or call
/// [`retain`]: tests run side by side, and the registry is the process's.
#[cfg(test)]
pub(crate) fn registry_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The ledgers the devices of an enumeration can have.
pub(crate) fn ids_of(present: &[Found]) -> Vec<LedgerId> {
    let mut ids: Vec<LedgerId> = Vec::new();
    for f in present {
        ids.push(LedgerId::of(f));
        if f.container.is_none() {
            ids.extend(f.collections.iter().map(|c| LedgerId::of_channel(f, c)));
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::CapKind;
    use crate::catalog::{Guid, Link};

    fn found(pid: u16, container: Option<u128>, path: &str) -> Found {
        Found {
            info: None,
            pid,
            link: Link::Wired,
            container: container.map(Guid),
            collections: vec![Collection {
                path: path.into(),
                mi: None,
                col: None,
                usage_page: 0,
                usage: 0,
                input_len: 0,
                output_len: 0,
                feature_len: 91,
            }],
            shared: None,
        }
    }

    #[test]
    fn records_and_forgets() {
        let l = Ledger::default();
        let k = SettingKey::of(CapKind::Sleep);
        assert!(!l.has(k));
        l.record(k);
        assert!(l.has(k));
        l.forget(k);
        assert!(!l.has(k));
        l.record(k);
        l.clear();
        assert!(l.keys().is_empty());
    }

    #[test]
    fn one_ledger_per_device_until_it_disappears() {
        let _registry = registry_test_lock();
        // PIDs no other test uses.
        let a = found(0xfe01, Some(0xa), "x");
        let b = found(0xfe01, Some(0xb), "x");
        let c = found(0xfe02, None, r"\\?\HID#A");
        let k = SettingKey::of(CapKind::Dpi);
        for_device(&LedgerId::of(&a)).record(k);
        assert!(for_device(&LedgerId::of(&a)).has(k));
        assert!(!for_device(&LedgerId::of(&b)).has(k));
        for_device(&LedgerId::of(&c)).record(k);
        assert_eq!(LedgerId::of(&c).unit, r"\\?\hid#a");

        // `a` is unplugged; the others stay. (No other test relies on
        // ledgers kept in the registry.)
        retain(&[b, c.clone()]);
        assert!(!for_device(&LedgerId::of(&a)).has(k));
        assert!(for_device(&LedgerId::of(&c)).has(k));
    }

    #[test]
    fn without_a_container_reads_stay_with_the_collection_they_came_through() {
        // Two units of one PID that Windows gave no container id, listed
        // as one device: A's first collection, then B's and A's channels.
        // (Ids only: the registry is another test's.)
        let mut both = found(0xfe04, None, "a0");
        let base = both.collections[0].clone();
        let channel = |path: &str| Collection {
            path: path.into(),
            ..base.clone()
        };
        let (a3, b3) = (channel("A3"), channel("b3"));
        both.collections.extend([a3.clone(), b3.clone()]);
        // A session reads through B's channel: not the ledger of A's, nor
        // the one the first path names.
        let read = LedgerId::of_channel(&both, &b3);
        assert_eq!(read.unit, "b3");
        assert_eq!(LedgerId::of_channel(&both, &a3).unit, "a3");
        assert_ne!(read, LedgerId::of_channel(&both, &a3));
        assert_ne!(read, LedgerId::of(&both));
        assert!(ids_of(std::slice::from_ref(&both)).contains(&read));
        // B is unplugged: the first path stays, but B's ledger goes, and
        // what is left opens A's channel, which was not read.
        both.collections.pop();
        let left = ids_of(std::slice::from_ref(&both));
        assert!(!left.contains(&read));
        assert!(left.contains(&LedgerId::of_channel(&both, &a3)));

        // With a container, every collection is the device's.
        let mut one = found(0xfe05, Some(0xd), "x0");
        one.collections.push(channel("x3"));
        assert_eq!(
            LedgerId::of_channel(&one, &one.collections[1]),
            LedgerId::of(&one)
        );
        assert_eq!(ids_of(std::slice::from_ref(&one)), [LedgerId::of(&one)]);
        // A guest's ledger is not its host's, through the same channel.
        let mut guest = both.clone();
        guest.shared = Some(crate::io::Shared {
            dongle: 0xfe04,
            guest: true,
            primary: None,
        });
        assert_ne!(
            LedgerId::of_channel(&both, &a3),
            LedgerId::of_channel(&guest, &a3)
        );
    }

    #[test]
    fn the_guest_of_a_dongle_has_its_own_ledger() {
        let host = found(0xfe03, Some(0xc), "x");
        let mut guest = host.clone();
        guest.shared = Some(crate::io::Shared {
            dongle: 0xfe03,
            guest: true,
            primary: None,
        });
        assert_ne!(LedgerId::of(&host), LedgerId::of(&guest));
    }
}
