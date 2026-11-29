//! A named mutex per device, shared by every process using this crate
//! (rztray, rzctl), so one does not read the answer to another's command.
//!
//! The name is `Local\rzproto-` plus the entry's legacy lock name
//! (`viper-v4-pro`, `blackwidow-v3-pro`: an old and a new binary still
//! exclude each other), else the product PID in hex. Every link of a
//! product shares it.

use super::Found;
use crate::catalog::{by_pid, DeviceInfo};

pub const PREFIX: &str = "Local\\rzproto-";

/// The mutex name of a device.
pub fn lock_name(info: &DeviceInfo) -> String {
    match info.lock {
        Some(name) => format!("{PREFIX}{name}"),
        None => format!("{PREFIX}{:04x}", info.product),
    }
}

/// The mutex name for opening `found` as `info`. Both devices of a
/// DualLink dongle take the dongle's, so they never talk over its one
/// collection at once; a stand-in entry (another PID's) takes the
/// connected PID's; else the entry's own.
pub fn lock_name_for(found: &Found, info: &DeviceInfo) -> String {
    if let Some(s) = found.shared {
        return match by_pid(s.dongle) {
            Some(d) => lock_name(d),
            None => format!("{PREFIX}{:04x}", s.dongle),
        };
    }
    if info.pid != found.pid {
        return format!("{PREFIX}{:04x}", found.pid);
    }
    lock_name(info)
}

pub use super::platform::lock::DeviceLock;

/// Takes a device's lock with `acquire` (which may wait for another
/// program, rzctl, holding it), then asks `cancel`: a read called off
/// meanwhile (the caller exits, or the window it reads for closed) lets
/// the device go before any probe or request, with an
/// [`io::ErrorKind::Interrupted`](std::io::ErrorKind::Interrupted) error.
/// Writes pass no `cancel`: once accepted, they are sent.
pub fn acquire_unless<L>(
    acquire: impl FnOnce() -> crate::Result<L>,
    cancel: Option<&dyn Fn() -> bool>,
) -> crate::Result<L> {
    let lock = acquire()?;
    if cancel.is_some_and(|c| c()) {
        drop(lock);
        return Err(crate::Error::Io(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "called off while waiting for the device",
        )));
    }
    Ok(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::by_pid;

    #[test]
    fn a_read_called_off_while_it_waited_for_the_lock_lets_it_go() {
        use std::cell::Cell;
        struct Held<'a>(&'a Cell<bool>);
        impl Drop for Held<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        let held = Cell::new(false);
        let off = Cell::new(false);
        let cancel = || off.get();
        // The lock comes free only after the reader was called off (rzctl
        // held it while rztray exited).
        let acquire = || {
            off.set(true);
            held.set(true);
            Ok(Held(&held))
        };
        let r = acquire_unless(acquire, Some(&cancel));
        assert!(matches!(
            r,
            Err(crate::Error::Io(ref e)) if e.kind() == std::io::ErrorKind::Interrupted
        ));
        assert!(!held.get(), "the lock is let go at once");
        // A write passes no cancel: it gets the device.
        let r = acquire_unless(|| Ok(Held(&held)), None);
        assert!(r.is_ok());
        // Not called off: the device is taken.
        off.set(false);
        assert!(acquire_unless(|| Ok(()), Some(&cancel)).is_ok());
    }

    #[test]
    fn verified_devices_keep_their_lock_names() {
        for pid in [0x00e5, 0x00e6] {
            assert_eq!(
                lock_name(by_pid(pid).unwrap()),
                "Local\\rzproto-viper-v4-pro"
            );
        }
        for pid in [0x025a, 0x025c] {
            assert_eq!(
                lock_name(by_pid(pid).unwrap()),
                "Local\\rzproto-blackwidow-v3-pro"
            );
        }
    }

    #[test]
    fn both_devices_of_a_duallink_dongle_share_its_lock() {
        use super::super::duallink::{split, Paired, Pairing};
        use crate::catalog::Guid;
        let dongle = Found {
            info: by_pid(0x00c1),
            pid: 0x00c1,
            link: crate::Link::Dongle,
            container: Some(Guid(1)),
            collections: vec![],
            shared: None,
        };
        let pairing = Pairing {
            devices: vec![Paired {
                pid: 0x02c9,
                status: 1,
            }],
            primary: None,
        };
        let both = split(&dongle, &pairing);
        let names: Vec<String> = both
            .iter()
            .map(|f| lock_name_for(f, f.info.unwrap()))
            .collect();
        assert_eq!(names, ["Local\\rzproto-00c0", "Local\\rzproto-00c0"]);
        // Alone, the dongle and a stand-in entry keep their names.
        assert_eq!(
            lock_name_for(&dongle, dongle.info.unwrap()),
            "Local\\rzproto-00c0"
        );
        assert_eq!(
            lock_name_for(&dongle, &crate::session::UNKNOWN_P25),
            "Local\\rzproto-00c1"
        );
        // The verified devices keep theirs.
        for pid in [0x00e5, 0x00e6, 0x025a, 0x025c] {
            let info = by_pid(pid).unwrap();
            let f = Found {
                info: Some(info),
                pid,
                ..dongle.clone()
            };
            assert_eq!(lock_name_for(&f, info), lock_name(info));
        }
    }

    #[test]
    fn other_devices_lock_their_product() {
        let mut d = *by_pid(0x025b).unwrap();
        assert_eq!(d.lock, None);
        assert_eq!(lock_name(&d), "Local\\rzproto-025a");
        d.product = 0x00c0;
        assert_eq!(lock_name(&d), "Local\\rzproto-00c0");
    }
}
