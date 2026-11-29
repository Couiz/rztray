//! The crash log. Release builds abort on a panic, which would end the tray
//! app without a trace; a panic hook first appends one line to
//! `%LOCALAPPDATA%\rztray\crash.log` (the demo writes `crash-demo.log`):
//! UTC time, version, thread id, location and message. The file keeps only
//! its last [`CAP`] bytes, whole lines.
//!
//! The hook formats into a fixed buffer, opens no window and never fails
//! loudly: any error writing the log is ignored. Only the first panic is
//! logged, the abort follows it. A panic on another thread meanwhile waits
//! (up to [`WAIT_FOR_WRITER`]) for that record to be written before going
//! on to the default hook and the abort. That is a bound, not a guarantee:
//! a write still blocked in the file system after it is cut off.
//!
//! Nothing in the hook may panic, since a panic inside a hook aborts at
//! once. Hence the thread is named by its system id and not through
//! `std::thread::current()`, which panics on a thread whose locals are
//! already destroyed.
//!
//! Removing rztray ([`crate::removal`]) turns the hook's writing off
//! first ([`stop`]): the folder it deletes is not made again.
//!
//! The file is read, trimmed and appended to while no one else has it open
//! (two demo runs share `crash-demo.log`): Windows opens it with share mode
//! 0, other hosts take an exclusive lock. A busy file is retried for a short
//! while, then the record is dropped.

use std::cell::Cell;
use std::fmt::{self, Write as _};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// The most the log keeps, in bytes.
pub const CAP: usize = 64 * 1024;

/// The longest record, newline included; a longer message is cut.
const RECORD_MAX: usize = 2048;

/// The logs the hook writes in the data folder: rztray's, then the
/// demo's. Both are rztray's, which its removal deletes.
pub const LOG_FILES: [&str; 2] = ["crash.log", "crash-demo.log"];

#[cfg(not(feature = "demo"))]
const FILE_NAME: &str = LOG_FILES[0];
#[cfg(feature = "demo")]
const FILE_NAME: &str = LOG_FILES[1];

/// Off once rztray is being removed.
static WRITING_ON: AtomicBool = AtomicBool::new(true);

/// No more records from now on: rztray is removing its data folder.
pub fn stop() {
    WRITING_ON.store(false, Ordering::SeqCst);
}

/// How long a later panic waits for the first one's record.
const WAIT_FOR_WRITER: Duration = Duration::from_secs(1);

/// How often, and how far apart, a busy log file is tried.
const OPEN_TRIES: u32 = 10;
const OPEN_PAUSE: Duration = Duration::from_millis(20);

/// Who writes the one record: idle until a panic claims it, then writing,
/// then done. Later panics wait for done.
struct Gate(AtomicU8);

const IDLE: u8 = 0;
const WRITING: u8 = 1;
const DONE: u8 = 2;

impl Gate {
    const fn new() -> Gate {
        Gate(AtomicU8::new(IDLE))
    }

    /// True for the one caller that gets to write.
    fn claim(&self) -> bool {
        self.0
            .compare_exchange(IDLE, WRITING, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    fn finish(&self) {
        self.0.store(DONE, Ordering::SeqCst);
    }

    /// Sleeps until the writer is done or `bound` has passed. True when it
    /// is done.
    fn wait_done(&self, bound: Duration) -> bool {
        let start = Instant::now();
        loop {
            if self.0.load(Ordering::SeqCst) == DONE {
                return true;
            }
            if start.elapsed() >= bound {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Installs the hook, ahead of the default one (which still prints to
/// stderr, when there is one).
pub fn install() {
    static GATE: Gate = Gate::new();
    thread_local! {
        /// Set while this thread runs the hook: a panic inside it must not
        /// wait for itself.
        static IN_HOOK: Cell<bool> = const { Cell::new(false) };
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A thread whose locals are gone cannot be inside the hook already.
        let nested = IN_HOOK.try_with(|h| h.replace(true)).unwrap_or(false);
        if nested {
            default(info);
            return;
        }
        if !GATE.claim() {
            GATE.wait_done(WAIT_FOR_WRITER);
        } else {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| info.payload().downcast_ref::<String>().map(|s| s.as_str()))
                .unwrap_or("(no message)");
            let location = info.location().map(|l| (l.file(), l.line(), l.column()));
            let mut rec = Record::new();
            rec.format(
                unix_now(),
                env!("CARGO_PKG_VERSION"),
                thread_id(),
                location,
                message,
            );
            if let Some(path) = WRITING_ON.load(Ordering::SeqCst).then(log_path).flatten() {
                let _ = append_capped(&path, rec.bytes(), CAP);
            }
            GATE.finish();
        }
        let _ = IN_HOOK.try_with(|h| h.set(false));
        default(info);
    }));
}

/// Appends a line that is not a panic: UTC time, version and `message`.
/// Ignored once writing stopped, and on any error.
#[cfg(all(windows, not(feature = "demo")))]
pub fn note(message: &str) {
    let mut rec = Record::new();
    rec.note(unix_now(), env!("CARGO_PKG_VERSION"), message);
    if let Some(path) = WRITING_ON.load(Ordering::SeqCst).then(log_path).flatten() {
        let _ = append_capped(&path, rec.bytes(), CAP);
    }
}

/// The system's id of this thread (0 where there is none to ask). Unlike
/// `std::thread::current()` it needs no thread-local, so it cannot panic.
fn thread_id() -> u32 {
    #[cfg(windows)]
    {
        rzsys::os::current_thread_id()
    }
    #[cfg(not(windows))]
    0
}

/// rztray's data folder, `%LOCALAPPDATA%\rztray`; `None` when that cannot
/// be told ([`data_dir_in`]): then nothing is written there or removed.
pub fn data_dir() -> Option<PathBuf> {
    data_dir_in(std::env::var_os("LOCALAPPDATA").as_deref())
}

/// `<local>\rztray`, only for a `local` that is an absolute path below a
/// root. Unset, empty or relative, it would name a folder under the
/// current directory; a bare drive or share root is no one's own folder.
fn data_dir_in(local: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let local = Path::new(local?);
    (local.is_absolute() && local.parent().is_some()).then(|| local.join("rztray"))
}

/// `%LOCALAPPDATA%\rztray\<file>`, the folder created; `None` without a
/// data folder.
fn log_path() -> Option<PathBuf> {
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(FILE_NAME))
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// One log line in a fixed buffer. Line breaks in the message become
/// spaces; what does not fit is dropped (on a character boundary).
struct Record {
    buf: [u8; RECORD_MAX],
    len: usize,
}

impl Record {
    fn new() -> Record {
        Record {
            buf: [0; RECORD_MAX],
            len: 0,
        }
    }

    fn format(
        &mut self,
        unix_secs: u64,
        version: &str,
        thread: u32,
        location: Option<(&str, u32, u32)>,
        message: &str,
    ) {
        let (y, mo, d) = civil_from_days((unix_secs / 86_400) as i64);
        let s = unix_secs % 86_400;
        let _ = write!(
            self,
            "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02} UTC rztray {version} thread {thread} panicked",
            s / 3600,
            s / 60 % 60,
            s % 60
        );
        if let Some((file, line, col)) = location {
            let _ = write!(self, " at {file}:{line}:{col}");
        }
        let _ = write!(self, ": {message}");
        // Room for the newline is always kept.
        self.buf[self.len] = b'\n';
        self.len += 1;
    }

    /// A line of [`note`].
    #[cfg(any(test, all(windows, not(feature = "demo"))))]
    fn note(&mut self, unix_secs: u64, version: &str, message: &str) {
        let (y, mo, d) = civil_from_days((unix_secs / 86_400) as i64);
        let s = unix_secs % 86_400;
        let _ = write!(
            self,
            "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02} UTC rztray {version}: {message}",
            s / 3600,
            s / 60 % 60,
            s % 60
        );
        self.buf[self.len] = b'\n';
        self.len += 1;
    }

    fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl fmt::Write for Record {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            let c = if c == '\r' || c == '\n' { ' ' } else { c };
            let mut tmp = [0; 4];
            let e = c.encode_utf8(&mut tmp).as_bytes();
            // The last byte stays free for the newline.
            if self.len + e.len() >= RECORD_MAX {
                break;
            }
            self.buf[self.len..self.len + e.len()].copy_from_slice(e);
            self.len += e.len();
        }
        Ok(())
    }
}

/// The date (year, month, day) of a day count since 1970-01-01, in the
/// proleptic Gregorian calendar.
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m as u32, d as u32)
}

/// Where the kept part of `old` starts so that it and a record of
/// `record_len` bytes fit in `cap`: the start of a line.
fn keep_from(old: &[u8], record_len: usize, cap: usize) -> usize {
    let excess = (old.len() + record_len).saturating_sub(cap);
    if excess == 0 {
        return 0;
    }
    if excess > old.len() {
        return old.len();
    }
    if old[excess - 1] == b'\n' {
        return excess;
    }
    old[excess..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(old.len(), |i| excess + i + 1)
}

/// Calls `attempt` up to `tries` times, `pause` apart, while it fails with
/// an error `busy` accepts; returns the first other result, or the last.
fn retry_busy<T>(
    mut attempt: impl FnMut() -> io::Result<T>,
    busy: impl Fn(&io::Error) -> bool,
    tries: u32,
    pause: Duration,
) -> io::Result<T> {
    let mut left = tries.max(1);
    loop {
        match attempt() {
            Err(e) if busy(&e) && left > 1 => {
                left -= 1;
                std::thread::sleep(pause);
            }
            r => return r,
        }
    }
}

/// Opens (creating) the file at `path` for reading and writing, with no
/// one else able to open it until it is closed.
#[cfg(windows)]
fn open_exclusive(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
}

/// Opens (creating) the file at `path` for reading and writing, holding
/// an exclusive lock on it until it is closed.
#[cfg(not(windows))]
fn open_exclusive(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    f.try_lock().map_err(io::Error::from)?;
    Ok(f)
}

/// Whether someone else has the file: a sharing or lock violation on
/// Windows, the lock elsewhere.
fn is_busy(e: &io::Error) -> bool {
    #[cfg(windows)]
    {
        // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
        matches!(e.raw_os_error(), Some(32 | 33))
    }
    #[cfg(not(windows))]
    {
        e.kind() == io::ErrorKind::WouldBlock
    }
}

/// Appends `record` to the file at `path`, dropping its oldest lines when
/// it would grow past `cap` bytes. The file is held exclusively from the
/// size check to the last write.
fn append_capped(path: &Path, record: &[u8], cap: usize) -> io::Result<()> {
    let mut f = retry_busy(|| open_exclusive(path), is_busy, OPEN_TRIES, OPEN_PAUSE)?;
    let len = f.metadata()?.len();
    if len + record.len() as u64 <= cap as u64 {
        f.seek(SeekFrom::End(0))?;
        return f.write_all(record);
    }
    let mut old = Vec::new();
    old.try_reserve_exact(cap)
        .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
    f.seek(SeekFrom::Start(len.saturating_sub(cap as u64)))?;
    (&mut f).take(cap as u64).read_to_end(&mut old)?;
    let from = keep_from(&old, record.len(), cap);
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&old[from..])?;
    f.write_all(record)?;
    let end = f.stream_position()?;
    f.set_len(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(secs: u64, location: Option<(&str, u32, u32)>, message: &str) -> String {
        let mut r = Record::new();
        r.format(secs, "0.1.0", 4242, location, message);
        String::from_utf8(r.bytes().to_vec()).unwrap()
    }

    #[test]
    fn a_note_is_one_line_without_a_panic() {
        let mut r = Record::new();
        r.note(1_794_355_200 + 3_723, "0.2.0", "could not start\nagain");
        assert_eq!(
            String::from_utf8(r.bytes().to_vec()).unwrap(),
            "2026-11-11 01:02:03 UTC rztray 0.2.0: could not start again\n"
        );
    }

    #[test]
    fn the_data_folder_needs_a_full_path() {
        use std::ffi::OsStr;
        let dir = |s: &str| data_dir_in(Some(OsStr::new(s)));
        assert_eq!(data_dir_in(None), None, "unset");
        assert_eq!(dir(""), None, "empty");
        assert_eq!(dir("AppData"), None, "relative");
        assert_eq!(dir("AppData/Local"), None, "relative");
        #[cfg(windows)]
        {
            assert_eq!(dir(r"C:\"), None, "a drive root");
            assert_eq!(dir("C:"), None, "a drive, relative");
            assert_eq!(dir("C:Users"), None, "relative to a drive");
            assert_eq!(dir(r"\Users\me"), None, "no drive");
            assert_eq!(dir(r"\\server\share\"), None, "a share root");
            assert_eq!(
                dir(r"C:\Users\me\AppData\Local"),
                Some(PathBuf::from(r"C:\Users\me\AppData\Local\rztray"))
            );
            assert_eq!(
                dir(r"\\server\share\me"),
                Some(PathBuf::from(r"\\server\share\me\rztray"))
            );
        }
        #[cfg(not(windows))]
        {
            assert_eq!(dir("/"), None, "the root");
            assert_eq!(
                dir("/home/me/.local"),
                Some(PathBuf::from("/home/me/.local/rztray"))
            );
        }
    }

    #[test]
    fn a_record_is_one_line() {
        assert_eq!(
            record(1_700_000_000, Some(("src/tray.rs", 12, 5)), "boom\r\nagain"),
            "2023-11-14 22:13:20 UTC rztray 0.1.0 thread 4242 panicked \
             at src/tray.rs:12:5: boom  again\n"
        );
        assert_eq!(
            record(0, None, "x"),
            "1970-01-01 00:00:00 UTC rztray 0.1.0 thread 4242 panicked: x\n"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(20_768), (2026, 11, 11));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn a_long_message_is_cut_on_a_char_boundary() {
        let r = record(0, None, &"ż".repeat(RECORD_MAX));
        assert!(r.len() <= RECORD_MAX);
        assert!(r.ends_with("żż\n"));
        assert_eq!(r.matches('\n').count(), 1);
    }

    #[test]
    fn whole_lines_are_dropped_to_fit() {
        let old = b"aaaa\nbbbb\ncccc\n";
        assert_eq!(keep_from(old, 5, 20), 0);
        assert_eq!(keep_from(old, 5, 19), 5);
        assert_eq!(keep_from(old, 5, 15), 5);
        // One byte more and "bbbb" goes too.
        assert_eq!(keep_from(old, 6, 15), 10);
        assert_eq!(keep_from(old, 5, 5), old.len());
        assert_eq!(keep_from(old, 50, 20), old.len());
        assert_eq!(keep_from(b"no newline", 5, 10), 10);
    }

    #[test]
    fn one_claims_the_gate_and_the_rest_wait_for_it() {
        let gate = Gate::new();
        assert!(!gate.wait_done(Duration::ZERO), "nothing written yet");
        assert!(gate.claim());
        assert!(!gate.claim(), "a second panic does not write");
        let t = Instant::now();
        assert!(!gate.wait_done(Duration::from_millis(30)), "still writing");
        assert!(t.elapsed() >= Duration::from_millis(30));
        gate.finish();
        assert!(gate.wait_done(Duration::ZERO));
        assert!(!gate.claim(), "done stays done");
    }

    #[test]
    fn a_waiter_goes_on_once_the_writer_is_done() {
        let gate = std::sync::Arc::new(Gate::new());
        assert!(gate.claim());
        let g = gate.clone();
        let waiter = std::thread::spawn(move || g.wait_done(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(20));
        gate.finish();
        assert!(waiter.join().unwrap());
    }

    #[test]
    fn a_busy_file_is_tried_again_then_given_up() {
        let busy = |e: &io::Error| e.kind() == io::ErrorKind::WouldBlock;
        let would_block = || io::Error::from(io::ErrorKind::WouldBlock);

        let mut calls = 0;
        let got = retry_busy(
            || {
                calls += 1;
                if calls < 3 {
                    Err(would_block())
                } else {
                    Ok(calls)
                }
            },
            busy,
            5,
            Duration::ZERO,
        );
        assert_eq!(got.unwrap(), 3);

        let mut calls = 0;
        let got: io::Result<()> = retry_busy(
            || {
                calls += 1;
                Err(would_block())
            },
            busy,
            4,
            Duration::ZERO,
        );
        assert!(busy(&got.unwrap_err()));
        assert_eq!(calls, 4);

        // Any other error ends it at once.
        let mut calls = 0;
        let got: io::Result<()> = retry_busy(
            || {
                calls += 1;
                Err(io::Error::from(io::ErrorKind::NotFound))
            },
            busy,
            4,
            Duration::ZERO,
        );
        assert_eq!(got.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(calls, 1);
    }

    #[test]
    fn the_log_is_held_exclusively() {
        let path =
            std::env::temp_dir().join(format!("rztray-crashlog-x-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let held = open_exclusive(&path).unwrap();
        let e = open_exclusive(&path).unwrap_err();
        assert!(is_busy(&e), "{e}");
        let e = append_capped(&path, b"x\n", 100).unwrap_err();
        assert!(is_busy(&e), "{e}");
        drop(held);
        append_capped(&path, b"x\n", 100).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"x\n");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_file_stays_under_the_cap() {
        let path = std::env::temp_dir().join(format!("rztray-crashlog-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        for i in 0..50 {
            let line = format!("record {i:02} {}\n", "x".repeat(20));
            append_capped(&path, line.as_bytes(), 200).unwrap();
        }
        let got = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(got.len() <= 200, "{} bytes", got.len());
        assert!(got.ends_with(&format!("record 49 {}\n", "x".repeat(20))));
        // 31-byte lines: the last six.
        assert_eq!(got.lines().count(), 6);
        assert!(got.starts_with("record 44 "));
    }
}
