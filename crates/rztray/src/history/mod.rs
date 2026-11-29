//! The battery history: what the registry's battery reads said over time,
//! one history per physical unit, kept in `%LOCALAPPDATA%\rztray\`.
//!
//! A history is a list of [`Run`]s: a level and a charging state, from
//! the read that first showed them to the last read that confirmed them.
//! A run follows the one before it when it began at most [`GAP`] after
//! that one's end with nothing in between that broke the reading off.
//! Anything else is a gap: nobody read the battery then (the PC was off
//! or asleep, rztray closed, the device asleep, a fullscreen game
//! running, a read that failed, the device's links changed). So
//! "unchanged for five hours" (one long run) and "no data for five
//! hours" (two runs with a gap) stay different, and the chart never has
//! to guess.
//!
//! A history belongs to a unit ([`Id`]): one that told its serial number
//! has a file, named by a hash of it ([`Key`]); any other device has a
//! history in memory only, for as long as its links stay as they are. A
//! position among the connected devices never names a unit.
//!
//! - [`recorder`] turns reads into runs: the two-read rule, gaps, and a
//!   clock that went backwards.
//! - [`record`] is the file format: fixed-size records, each with a
//!   checksum, appended; and its recovery from a torn or corrupt file.
//! - [`store`] keeps the files: loaded and written on worker threads
//!   only. The tray's thread never touches a file and never waits for a
//!   lock that is held while one is.
//! - `demo` (feature `demo`) is the demo's synthetic history: the demo
//!   build neither reads nor writes the files.
//!
//! Known limits, accepted:
//!
//! - In a file damaged in the middle, a slot that passes the checksum by
//!   chance with a time far in the future makes the loader skip the real
//!   records after it, and the next rewrite drops them.
//! - A clock that is ahead, even briefly at a load, thins or drops for
//!   good what is old by its time.
//! - A false record that repeats the start and state of the run before
//!   it lengthens that run until the hold cuts it.
//! - The hold's hour starts again when rztray restarts.
//! - A history whose newest run is over a year old is empty after its
//!   load.
//!
//! All times are seconds since the Unix epoch, UTC.

#[cfg(feature = "demo")]
mod demo;
#[cfg(any(test, not(feature = "demo")))]
pub mod record;
#[cfg(any(test, not(feature = "demo")))]
pub mod recorder;
#[cfg(any(test, not(feature = "demo")))]
pub mod store;

use crate::update::sha256::Sha256;

/// Reads at most this far apart confirm one another, in seconds: the
/// battery is read every 60 s, so two reads may fail in a row.
pub const GAP: i64 = 180;

/// One day, in seconds.
pub const DAY: i64 = 86_400;

/// A level and a charging state the device reported from `start` until
/// `end`, with reads at most [`GAP`] apart. `start == end` for a state
/// seen by one read only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: i64,
    pub end: i64,
    /// Percent, 0 to 100.
    pub level: u8,
    pub charging: bool,
    /// The reading was broken off between the run before and this one (a
    /// read failed, the system slept, rztray was closed, the device's
    /// links changed): it does not follow that run, however close.
    pub gap: bool,
}

impl Run {
    /// Whether `next` follows this run without a gap.
    pub fn joins(&self, next: &Run) -> bool {
        !next.gap && next.start - self.end <= GAP
    }
}

/// Where a battery read came from: a connected device under one link
/// generation ([`crate::devices`]). Reads of one source follow each
/// other; a history whose reads come from another source goes on after a
/// gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    pub dev: crate::devices::DevId,
    pub gen: crate::devices::Gen,
}

/// Whose history: a unit's, or that of whatever is behind a device's
/// links for as long as they stay as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    /// The unit that answered with its serial number: kept in a file.
    Stored(Key),
    /// A device that told no serial number (it has none to ask for, as
    /// over Bluetooth, or its one request failed): in memory only, never
    /// in a file, and gone with the link generation or with rztray.
    Session(Source),
}

impl Id {
    /// A number that differs between histories, for the demo's.
    #[cfg(feature = "demo")]
    fn seed(&self) -> u64 {
        match self {
            Id::Stored(key) => u64::from_le_bytes(key.0),
            Id::Session(from) => u64::from(from.dev),
        }
    }
}

/// Which unit a history is of: a hash, so that neither the file's name
/// nor its contents carry a serial number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key([u8; 8]);

impl Key {
    fn hashed(kind: u8, product: u16, rest: &[u8]) -> Key {
        let mut h = Sha256::new();
        h.update(b"rztray battery history\0");
        h.update(&[kind]);
        h.update(&product.to_le_bytes());
        h.update(rest);
        let digest = h.finish();
        let mut key = [0; 8];
        key.copy_from_slice(&digest[..8]);
        Key(key)
    }

    /// The unit of `product` (the PID that names it, the same over its
    /// cable and its dongle) with this serial number.
    pub fn of_serial(product: u16, serial: &str) -> Key {
        Key::hashed(1, product, serial.as_bytes())
    }

    /// The history's file in the data folder: `battery-<16 hex>.rzb`.
    #[cfg_attr(feature = "demo", allow(dead_code))]
    pub fn file_name(&self) -> String {
        format!("{FILE_PREFIX}{}{FILE_SUFFIX}", self.hex())
    }

    /// The file a rewrite goes to before it takes the history's place.
    #[cfg_attr(feature = "demo", allow(dead_code))]
    pub fn temp_name(&self) -> String {
        format!("{FILE_PREFIX}{}{TEMP_SUFFIX}", self.hex())
    }

    fn hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

const FILE_PREFIX: &str = "battery-";
const FILE_SUFFIX: &str = ".rzb";
const TEMP_SUFFIX: &str = ".tmp";

/// Whether `name` is a history file or its temporary file, exactly as
/// [`Key::file_name`] and [`Key::temp_name`] make them (in any case, as
/// Windows matches names): what "Remove rztray from this PC" deletes
/// besides the crash logs.
pub fn is_file_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix(FILE_PREFIX) else {
        return false;
    };
    let Some(hex) = rest
        .strip_suffix(FILE_SUFFIX)
        .or_else(|| rest.strip_suffix(TEMP_SUFFIX))
    else {
        return false;
    };
    hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The serial number as a history is keyed by it: `None` for an answer
/// that names no unit (empty, too short, not plain letters and digits,
/// or one character repeated, as an unprogrammed device answers).
pub fn usable_serial(serial: &str) -> Option<&str> {
    let s = serial.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    let first = s.bytes().next()?;
    (s.len() >= 4 && s.bytes().all(|b| b.is_ascii_alphanumeric()) && s.bytes().any(|b| b != first))
        .then_some(s)
}

/// A battery read on its way to the history: [`begin`] before the device
/// is asked, [`Reading::answered`] when it answered, then [`sample`].
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    /// How often the reading had been broken off when it began: the
    /// history takes it only while that is still so.
    #[cfg_attr(feature = "demo", allow(dead_code))]
    epoch: u64,
    /// When the device answered.
    #[cfg_attr(feature = "demo", allow(dead_code))]
    at: i64,
}

impl Reading {
    /// The battery just answered: this is the time its level is of,
    /// whenever it is recorded.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn answered(&mut self) {
        self.at = now();
    }
}

/// The time now, in seconds since the Unix epoch; 0 for a clock set
/// before it. The demo's clock stands where its command line put it.
pub fn now() -> i64 {
    #[cfg(feature = "demo")]
    if let Some(at) = crate::demo::fixed_now() {
        return at;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().min(i64::MAX as u64) as i64)
}

#[cfg(not(feature = "demo"))]
mod live {
    use std::sync::OnceLock;

    use super::store::Files;
    use super::{recorder::Sample, Id, Reading, Run, Source};

    fn files() -> &'static Files {
        static FILES: OnceLock<Files> = OnceLock::new();
        FILES.get_or_init(|| Files::new(crate::crashlog::data_dir()))
    }

    /// A battery read begins. Taken before the device is asked, so that
    /// whatever breaks the reading off from here on (the system sleeping
    /// or waking, a read that failed, the ending) keeps this read out of
    /// the history, however late it is handed over. Touches no file.
    pub fn begin() -> Reading {
        Reading {
            epoch: files().epoch(),
            at: super::now(),
        }
    }

    /// The battery read `read` of `id`, made under `from`: recorded at
    /// the time the device answered, and written when it changed
    /// something (see [`Files::take`]). Called on the worker that read
    /// the device; it may read and write the unit's file. Counted as an
    /// accepted write while it runs, so that the ending waits for it (a
    /// bounded time), and refused once the ending began.
    pub fn sample(id: Id, from: Source, read: Reading, level: u8, charging: bool) {
        let Some(_accepted) = crate::devices::accept_write() else {
            return;
        };
        files().take(
            id,
            from,
            read.epoch,
            Sample {
                at: read.at,
                level,
                charging,
            },
        );
    }

    /// A battery read under `from` failed: the level is confirmed no
    /// further than the last read that got through. Touches no file.
    pub fn missed(from: Source) {
        files().missed(from);
    }

    /// Runs `f` on the history of `id`, oldest first; `None` while
    /// nothing of it is in memory (no read of it since rztray started).
    /// Touches no file.
    pub fn view<R>(id: Id, f: impl FnOnce(&[Run]) -> R) -> Option<R> {
        files().view(id, f)
    }

    /// A number that is another one once a history in memory may have
    /// changed ([`Files::revision`]): what [`view`] showed holds while
    /// it stays. Takes no lock.
    pub fn revision() -> u64 {
        files().revision()
    }

    /// Hands what the files do not hold yet to a worker of its own, as an
    /// accepted write: the ending waits for it as for any other (a
    /// bounded time). Nothing once the registry stopped accepting writes.
    fn hand_over() {
        if !files().dirty() {
            return;
        }
        let Some(accepted) = crate::devices::accept_write() else {
            return;
        };
        std::thread::spawn(move || {
            let _accepted = accepted;
            files().checkpoint(super::now());
        });
    }

    /// The system is about to sleep: every run ends at its last read, and
    /// what is only in memory is handed to a worker. For the tray's
    /// thread: no file is touched here, and no lock held during file I/O
    /// is waited for.
    pub fn suspend() {
        files().interrupt();
        hand_over();
    }

    /// The system is back from sleep: no run goes on across it.
    pub fn resumed() {
        files().interrupt();
    }

    /// The ending begins: no read is taken any more, and what is only in
    /// memory is handed to a worker, to be written while the ending waits
    /// for the accepted writes. Call it before the registry stops
    /// accepting writes. For the tray's thread, like [`suspend`].
    pub fn close() {
        if files().close() {
            hand_over();
        }
    }

    /// The ending's wait is over: no file operation begins from now on.
    /// What was not written yet is dropped.
    pub fn seal() {
        files().seal();
    }

    /// rztray is being removed: no read is taken and no file operation
    /// begins from now on, not even for what is only in memory.
    pub fn stop() {
        files().seal();
        files().close();
    }
}

#[cfg(not(feature = "demo"))]
#[cfg_attr(not(windows), allow(unused_imports))]
pub use live::{begin, close, missed, resumed, revision, sample, seal, stop, suspend, view};

/// The demo records nothing, has no files, and shows a synthetic history
/// for every unit.
#[cfg(feature = "demo")]
mod simulated {
    use super::{Id, Reading, Run, Source};

    pub fn begin() -> Reading {
        Reading { epoch: 0, at: 0 }
    }

    pub fn sample(_id: Id, _from: Source, _read: Reading, _level: u8, _charging: bool) {}

    pub fn missed(_from: Source) {}

    pub fn view<R>(id: Id, f: impl FnOnce(&[Run]) -> R) -> Option<R> {
        Some(f(&super::demo::runs(id.seed(), super::now())))
    }

    /// The made-up history changes with the clock only.
    pub fn revision() -> u64 {
        0
    }

    pub fn suspend() {}

    pub fn resumed() {}

    pub fn close() {}

    pub fn seal() {}
}

#[cfg(feature = "demo")]
#[cfg_attr(not(windows), allow(unused_imports))]
pub use simulated::{begin, close, missed, resumed, revision, sample, seal, suspend, view};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_name_units_without_their_serial() {
        let a = Key::of_serial(0x00e5, "PM2412H12345678");
        // The same unit over its cable and its dongle: one product.
        assert_eq!(a, Key::of_serial(0x00e5, "PM2412H12345678"));
        assert_ne!(a, Key::of_serial(0x00e5, "PM2412H12345679"));
        assert_ne!(a, Key::of_serial(0x025a, "PM2412H12345678"));
        let name = a.file_name();
        assert!(!name.contains("PM24") && !name.contains("5678"), "{name}");
        assert_eq!(name.len(), "battery-0123456789abcdef.rzb".len());
        assert!(is_file_name(&name) && is_file_name(&a.temp_name()));
    }

    #[test]
    fn only_history_files_match_by_name() {
        for ours in [
            "battery-0123456789abcdef.rzb",
            "BATTERY-0123456789ABCDEF.RZB",
            "battery-0123456789abcdef.tmp",
        ] {
            assert!(is_file_name(ours), "{ours}");
        }
        for other in [
            "battery-0123456789abcde.rzb",
            "battery-0123456789abcdef0.rzb",
            "battery-0123456789abcdeg.rzb",
            "battery-0123456789abcdef.rzb.bak",
            "battery-0123456789abcdef",
            "xbattery-0123456789abcdef.rzb",
            "battery-..\\..\\x.rzb",
            "crash.log",
            "",
        ] {
            assert!(!is_file_name(other), "{other}");
        }
    }

    #[test]
    fn serials_that_name_no_unit_are_not_used() {
        assert_eq!(usable_serial("PM2412H1234\0\0"), Some("PM2412H1234"));
        assert_eq!(usable_serial("  AB12 "), Some("AB12"));
        for bad in [
            "",
            "\0\0\0",
            "000000000000",
            "AB1",
            "AB 12",
            "ÿÿÿÿ",
            "A/B\\C",
        ] {
            assert_eq!(usable_serial(bad), None, "{bad:?}");
        }
    }
}
