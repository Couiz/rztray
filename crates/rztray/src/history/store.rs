//! The history files and the histories in memory.
//!
//! A unit's file is read when its first read arrives, on the worker that
//! read the device, and from then on its history lives in memory. It is
//! written:
//!
//! - when a run begins (the level or the charging state changed), at once;
//! - while a run is only confirmed, at most once an hour ([`EVERY`]),
//!   with the read that finds the hour over: nothing wakes up for it;
//! - before the system suspends and when the ending begins
//!   ([`Files::checkpoint`]), on a worker the tray's thread hands it to.
//!
//! So a crash or a power cut loses at most the last hour of "still the
//! same level", which then shows as a gap, never as a wrong level.
//!
//! A history without a file ([`Id::Session`]: a device that told no
//! serial number) is the same in memory and never reaches a disk: it is
//! neither loaded nor written, and no file or folder is made for it.
//!
//! A write appends records. The file is written anew (to a temporary
//! file that then takes its place, so there is always one whole file)
//! when it was damaged, when old runs were thinned or dropped, when the
//! clock cut the history's end off, when an append failed, and once the
//! records appended outnumber the runs by [`SLACK`].
//!
//! A history stays small while rztray runs, not only when it starts:
//! with the read that is recorded a day after the last look, old runs
//! are thinned and those older than a year dropped, by the time of that
//! read and only while no run ends after it (`recorder::thin`); and it
//! never holds more than [`MOST`] runs, the oldest going first. Either
//! writes the file anew, so a file never holds more than
//! `MOST + SLACK + 1` records.
//!
//! Two locks. `io` orders the reads and writes of the files and is held
//! through them: only workers take it. `mem` guards the histories and is
//! never held during file I/O. The tray's thread (the settings window's
//! painting, the suspend, the ending) takes only `mem` and reads the
//! `sealed` flag, so it never waits for a disk. Both locks are leaves of
//! the registry's lock order: nothing else is taken under them.
//!
//! Once sealed ([`Files::seal`]: the ending's wait is over, or rztray is
//! being removed) no file operation begins: a write that did not get
//! that far is dropped, and one that is under way looks at the seal
//! between its file operations ([`Disk`]) and stops there, taking back
//! the temporary file it made. A write of bytes is as many operations as
//! the system takes for it ([`write_all`]): the seal is looked at before
//! each, also when the one before wrote only a part. The one system
//! call that is in progress when the seal comes cannot be called back;
//! the ending waited its bounded time for it. An append that stops
//! after a part (the seal, an error, a crash) leaves a record cut short
//! at the file's end. Nothing is ever appended after it, which is what
//! lets the file be read in whole records only: this rztray writes the
//! file anew with its next write ([`Unit::failed`]), and the next one
//! finds bytes that fill no record when it reads the file, takes it for
//! damaged and writes it anew before it appends ([`Unit::loaded`]).
//!
//! A read is taken only when nothing broke the reading off since it
//! began ([`Epoch`]): a level read before the system slept, a read
//! failed or the ending began, and handed over only afterwards, is
//! dropped, so it can never begin a run that goes on across that.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use super::record;
use super::recorder::{Effect, Recorder, Sample};
use super::{Id, Key, Run, Source, DAY};

/// A run that is only confirmed is written this often, in seconds.
pub const EVERY: i64 = 3600;

/// How many records a file may hold beyond its runs before it is written
/// anew: an hour's confirmations for three weeks.
pub const SLACK: usize = 512;

/// The most runs a history holds, whatever they are: 240 KB of records.
/// A year of heavy use is under half of it; a device whose state changes
/// with every read would otherwise grow its history by 17 KB a day.
pub const MOST: usize = 20_000;

/// The most histories without a file kept in memory.
const SESSIONS: usize = 16;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// How often the reading was broken off: [`Files::epoch`] before a
/// battery read begins says which reads still follow each other when it
/// is handed over.
pub type Epoch = u64;

/// The file operations a history write is made of, one system call
/// each: the store looks at its seal between them. Tests stall one.
pub trait Disk: Send + Sync {
    /// Makes the folder; whether it was not there before.
    fn make_dir(&self, dir: &Path) -> io::Result<bool>;
    /// A new, empty file in place of whatever is there.
    fn create(&self, path: &Path) -> io::Result<Box<dyn Out>>;
    /// A file that exists, to append to; it is never made here.
    fn open(&self, path: &Path) -> io::Result<Box<dyn Out>>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Removes the folder when nothing is in it.
    fn remove_dir(&self, dir: &Path) -> io::Result<()>;
}

/// An open file being written.
pub trait Out {
    /// One write, which may take only the beginning of `bytes`: how many
    /// it took. Never repeated here: [`write_all`] does that.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize>;
    fn sync(&mut self) -> io::Result<()>;
}

/// The system's files.
struct System;

impl Disk for System {
    fn make_dir(&self, dir: &Path) -> io::Result<bool> {
        if dir.is_dir() {
            return Ok(false);
        }
        fs::create_dir_all(dir).map(|()| true)
    }
    fn create(&self, path: &Path) -> io::Result<Box<dyn Out>> {
        Ok(Box::new(fs::File::create(path)?))
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn Out>> {
        Ok(Box::new(fs::OpenOptions::new().append(true).open(path)?))
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
    fn remove_dir(&self, dir: &Path) -> io::Result<()> {
        fs::remove_dir(dir)
    }
}

impl Out for fs::File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        io::Write::write(self, bytes)
    }
    fn sync(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}

/// What to do to a unit's file.
#[derive(Debug, PartialEq, Eq)]
enum Write {
    Append(Vec<u8>),
    Whole(Vec<u8>),
}

/// One history and how much of it its file holds.
#[derive(Debug, Default)]
struct Unit {
    rec: Recorder,
    /// Whether it has a file. Without one it is never written.
    stored: bool,
    /// Where its last read came from.
    from: Option<Source>,
    /// The runs the file holds, the last as `last_saved`.
    saved: usize,
    last_saved: Option<Run>,
    /// The records the file holds.
    records: usize,
    /// The file is as the appends left it: the next write may append.
    /// Otherwise it is written anew.
    sound: bool,
    /// Another version's file: never written.
    foreign: bool,
    /// When it was last written (or loaded).
    written: i64,
    /// When the old runs were last looked at.
    tidied: Option<i64>,
    /// When it was last read, by the store's count of reads.
    touched: u64,
}

impl Unit {
    /// A history as loaded at `now`. A file that was damaged (a record
    /// skipped, one cut short at its end) is not `sound`: it is written
    /// anew before anything is appended to it. The old runs are old by
    /// `now`, and none is while a run ends after it.
    fn loaded(l: record::Loaded, now: i64) -> Unit {
        let mut rec = Recorder::new(l.runs);
        let changed = rec.thin(now) | rec.limit(MOST);
        let runs = rec.runs();
        Unit {
            stored: true,
            saved: runs.len(),
            last_saved: runs.last().copied(),
            records: l.records,
            // A file that does not exist yet is written whole, too.
            sound: !l.damaged && !changed && l.records > 0 && l.records <= runs.len() + SLACK,
            foreign: l.foreign,
            written: now,
            tidied: Some(now),
            rec,
            ..Unit::default()
        }
    }

    /// A history that has no file, begun at `now`.
    fn in_memory(now: i64) -> Unit {
        Unit {
            written: now,
            ..Unit::default()
        }
    }

    /// Whether the file holds all of the history.
    fn clean(&self) -> bool {
        let runs = self.rec.runs();
        // Nothing to hold yet, and nothing in the file to take back.
        if runs.is_empty() && self.records == 0 {
            return true;
        }
        self.sound && self.saved == runs.len() && self.last_saved == runs.last().copied()
    }

    /// Whether a write would change its file.
    fn dirty(&self) -> bool {
        self.stored && !self.foreign && !self.clean()
    }

    /// Thins the old runs at `now` once it is a day later than at the
    /// last look (or earlier: the clock went back), and drops the oldest
    /// beyond [`MOST`]; true when either changed the history: its file
    /// is then written anew.
    fn tidy(&mut self, now: i64) -> bool {
        let mut changed = false;
        if self.tidied.is_none_or(|t| now < t || now - t >= DAY) {
            self.tidied = Some(now);
            changed |= self.rec.thin(now);
        }
        changed |= self.rec.limit(MOST);
        if changed {
            self.sound = false;
        }
        changed
    }

    /// Takes a read that came from `from`; what to write for it.
    fn sample(&mut self, from: Source, s: Sample) -> Option<Write> {
        // Other links, or another connection of the device: nothing was
        // read between the last read of the old ones and this one.
        if self.from != Some(from) {
            self.rec.interrupt();
            self.from = Some(from);
        }
        let effect = self.rec.sample(s);
        let tidied = effect != Effect::Nothing && self.tidy(s.at);
        let due = tidied
            || match effect {
                Effect::Nothing => false,
                // Also when the clock went back since the last write.
                Effect::Confirmed => s.at - self.written >= EVERY || s.at < self.written,
                Effect::Changed => true,
                Effect::Cut => {
                    self.sound = false;
                    true
                }
            };
        if due {
            self.write(s.at)
        } else {
            None
        }
    }

    /// What brings the file up to date; `None` when it is, or when there
    /// is none to write. The unit counts it as written: [`Unit::failed`]
    /// says otherwise.
    fn write(&mut self, now: i64) -> Option<Write> {
        if !self.dirty() {
            return None;
        }
        self.written = now;
        if self.sound && self.records - self.rec.runs().len().min(self.records) > SLACK {
            self.sound = false;
        }
        if !self.sound {
            self.rec.thin(now);
            self.rec.limit(MOST);
        }
        let runs = self.rec.runs();
        let write = if self.sound {
            // The last run saved again when it was confirmed since.
            let from = match self.saved.checked_sub(1) {
                Some(last) if runs.get(last).copied() != self.last_saved => last,
                _ => self.saved,
            };
            let mut bytes = Vec::new();
            for r in &runs[from.min(runs.len())..] {
                if let Some(rec) = record::encode(r) {
                    bytes.extend_from_slice(&rec);
                    self.records += 1;
                }
            }
            Write::Append(bytes)
        } else {
            let bytes = record::image(runs);
            self.records = (bytes.len() - record::HEADER) / record::SIZE;
            self.sound = true;
            Write::Whole(bytes)
        };
        self.saved = runs.len();
        self.last_saved = runs.last().copied();
        Some(write)
    }

    /// The write did not get through: the next one writes the file anew.
    fn failed(&mut self) {
        self.sound = false;
    }
}

#[derive(Default)]
struct Mem {
    units: HashMap<Id, Unit>,
    /// The ending began: no read is taken any more.
    closed: bool,
    /// Counts the reads taken, for [`Unit::touched`].
    reads: u64,
    /// Counts what broke the reading off: see [`Files::epoch`].
    epoch: Epoch,
}

impl Mem {
    /// Takes a history just begun or loaded in; false for one that is
    /// out of date. A history without a file replaces those of its
    /// device's earlier link generations, and the one read longest ago
    /// goes when there are too many.
    fn admit(&mut self, id: Id, unit: Unit) -> bool {
        if let Id::Session(new) = id {
            let of_dev = |k: &Id| matches!(k, Id::Session(o) if o.dev == new.dev);
            if self
                .units
                .keys()
                .any(|k| matches!(k, Id::Session(o) if o.dev == new.dev && o.gen > new.gen))
            {
                return false;
            }
            self.units.retain(|k, _| !of_dev(k));
            loop {
                let sessions = || {
                    self.units
                        .iter()
                        .filter(|(k, _)| matches!(k, Id::Session(_)))
                };
                if sessions().count() < SESSIONS {
                    break;
                }
                let Some(oldest) = sessions().min_by_key(|(_, u)| u.touched).map(|(k, _)| *k)
                else {
                    break;
                };
                self.units.remove(&oldest);
            }
        }
        self.units.insert(id, unit);
        true
    }
}

/// The histories of everything read since rztray started, and the files
/// in `dir`.
pub struct Files {
    /// The data folder; `None` when it cannot be told: the histories
    /// then live in memory only.
    dir: Option<PathBuf>,
    disk: Box<dyn Disk>,
    io: Mutex<()>,
    mem: Mutex<Mem>,
    /// Counts what may have changed a history in memory: see
    /// [`Files::revision`].
    revision: AtomicU64,
    /// No file operation begins any more.
    sealed: AtomicBool,
}

impl Files {
    pub fn new(dir: Option<PathBuf>) -> Files {
        Files::on(dir, Box::new(System))
    }

    /// The histories with their files on `disk`.
    fn on(dir: Option<PathBuf>, disk: Box<dyn Disk>) -> Files {
        Files {
            dir,
            disk,
            io: Mutex::new(()),
            mem: Mutex::new(Mem::default()),
            revision: AtomicU64::new(0),
            sealed: AtomicBool::new(false),
        }
    }

    /// A number that is another one after anything that may have changed
    /// a history in memory (a read taken, a run ended, old runs thinned):
    /// while it stays, what [`Files::view`] showed still holds, and
    /// whoever kept that need not look again. Takes no lock.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Something may have changed a history. Counted after the change:
    /// whoever then sees the new number also sees the change.
    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// What a battery read takes before it begins and hands over with
    /// what it read ([`Files::take`]). It changes whenever the reading is
    /// broken off: the system sleeps or wakes, a read failed, the ending
    /// began. Touches no file.
    pub fn epoch(&self) -> Epoch {
        lock(&self.mem).epoch
    }

    /// A read just made, for the tests.
    #[cfg(test)]
    pub fn sample(&self, id: Id, from: Source, s: Sample) {
        self.take(id, from, self.epoch(), s);
    }

    /// Takes a read of `id` that came from `from` and began at `epoch`:
    /// loads its history when this is its first (one with a file),
    /// records the read and writes what it changed. A read that the
    /// reading was broken off after (it waited here for the file I/O
    /// before it, say, while the system slept) is dropped: it follows
    /// nothing and nothing follows it. For the worker that read the
    /// device.
    pub fn take(&self, id: Id, from: Source, epoch: Epoch, s: Sample) {
        let _io = lock(&self.io);
        let known = {
            let mem = lock(&self.mem);
            if mem.closed || mem.epoch != epoch {
                return;
            }
            mem.units.contains_key(&id)
        };
        // Read with `mem` free: the window may paint meanwhile.
        let loaded = (!known).then(|| match id {
            Id::Stored(key) => self.load(key, s.at),
            Id::Session(_) => Unit::in_memory(s.at),
        });
        let write = {
            let mut mem = lock(&self.mem);
            // Looked at again, and under the lock the interruptions take:
            // the wait for `io` and the load were time to sleep in.
            if mem.closed || mem.epoch != epoch {
                return;
            }
            if let Some(unit) = loaded {
                if !mem.admit(id, unit) {
                    return;
                }
            }
            mem.reads += 1;
            let reads = mem.reads;
            mem.units.get_mut(&id).and_then(|u| {
                u.touched = reads;
                u.sample(from, s)
            })
        };
        self.changed();
        if let Some(w) = write {
            self.run(id, w);
        }
    }

    /// A battery read that came from `from` failed: the runs of what is
    /// read from there end at their last read, and a read that began
    /// before this is known is not taken any more (it may be one made
    /// before the failure). Touches no file.
    pub fn missed(&self, from: Source) {
        let mut mem = lock(&self.mem);
        mem.epoch += 1;
        for u in mem.units.values_mut().filter(|u| u.from == Some(from)) {
            u.rec.interrupt();
        }
        drop(mem);
        self.changed();
    }

    /// Reading stops for a while (the system sleeps) or stopped (it is
    /// back): every run ends at its last read, and a read that began
    /// before is not taken any more. Touches no file.
    pub fn interrupt(&self) {
        let mut mem = lock(&self.mem);
        mem.epoch += 1;
        for u in mem.units.values_mut() {
            u.rec.interrupt();
        }
        drop(mem);
        self.changed();
    }

    /// Runs `f` on the history of `id`; `None` when it is not in memory.
    /// Touches no file.
    pub fn view<R>(&self, id: Id, f: impl FnOnce(&[Run]) -> R) -> Option<R> {
        lock(&self.mem).units.get(&id).map(|u| f(u.rec.runs()))
    }

    /// No read is taken from now on; true the first time. What is in
    /// memory may still be written ([`Files::checkpoint`]) until the
    /// store is sealed. Touches no file.
    pub fn close(&self) -> bool {
        let mut mem = lock(&self.mem);
        mem.epoch += 1;
        !std::mem::replace(&mut mem.closed, true)
    }

    /// No file operation begins from now on. Touches no file and waits
    /// for none.
    pub fn seal(&self) {
        self.sealed.store(true, Ordering::SeqCst);
    }

    fn sealed(&self) -> bool {
        self.sealed.load(Ordering::SeqCst)
    }

    /// Whether a checkpoint would write anything. Touches no file.
    pub fn dirty(&self) -> bool {
        !self.sealed() && lock(&self.mem).units.values().any(Unit::dirty)
    }

    /// Writes what the files do not hold yet. For a worker: it waits for
    /// the file I/O before it.
    pub fn checkpoint(&self, now: i64) {
        let _io = lock(&self.io);
        if self.sealed() {
            return;
        }
        let writes: Vec<(Id, Write)> = lock(&self.mem)
            .units
            .iter_mut()
            .filter_map(|(id, u)| u.write(now).map(|w| (*id, w)))
            .collect();
        // A write of the whole file thins the old runs first.
        self.changed();
        for (id, w) in writes {
            self.run(id, w);
        }
    }

    /// The history in the file of `key`. A file that cannot be read (but
    /// is there) is left alone, like another version's.
    fn load(&self, key: Key, now: i64) -> Unit {
        let bytes = match self.dir.as_ref().map(|d| fs::read(d.join(key.file_name()))) {
            Some(Ok(bytes)) => bytes,
            None => Vec::new(),
            Some(Err(e)) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Some(Err(_)) => {
                return Unit {
                    stored: true,
                    foreign: true,
                    written: now,
                    ..Unit::default()
                }
            }
        };
        Unit::loaded(record::load(&bytes), now)
    }

    /// Does a write, unless the store is sealed; when it was not done the
    /// unit's next write is a whole file. Only a history with a file
    /// gets here ([`Unit::write`]), and only [`Id::Stored`] names one.
    fn run(&self, id: Id, w: Write) {
        let (Some(dir), Id::Stored(key)) = (&self.dir, id) else {
            return;
        };
        let path = dir.join(key.file_name());
        let stop = || self.sealed();
        let done = match &w {
            _ if stop() => Err(dropped()),
            Write::Append(bytes) => append(&*self.disk, &path, bytes, &stop),
            Write::Whole(bytes) => {
                let temp = dir.join(key.temp_name());
                replace(&*self.disk, dir, &temp, &path, bytes, &stop)
            }
        };
        if done.is_err() {
            if let Some(u) = lock(&self.mem).units.get_mut(&id) {
                u.failed();
            }
        }
    }
}

/// What a write that was not begun because the store is sealed returns.
fn dropped() -> io::Error {
    io::Error::other("the battery history is sealed")
}

/// Writes all of `bytes`, one write after another for as long as each
/// takes only a part or is interrupted. `stop` is asked before every one
/// of them: once it says so no write is begun, whatever is left.
fn write_all(f: &mut dyn Out, mut bytes: &[u8], stop: &dyn Fn() -> bool) -> io::Result<()> {
    while !bytes.is_empty() {
        if stop() {
            return Err(dropped());
        }
        match f.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n.min(bytes.len())..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Appends to a file that exists; it is never made here. A file that
/// was opened only once `stop` says so is not written to, and one that
/// took only a part of `bytes` when `stop` says so keeps a record cut
/// short at its end, which [`record::load`] skips.
fn append(disk: &dyn Disk, path: &Path, bytes: &[u8], stop: &dyn Fn() -> bool) -> io::Result<()> {
    let mut f = disk.open(path)?;
    if stop() {
        return Err(dropped());
    }
    write_all(&mut *f, bytes, stop)
}

/// Writes `bytes` to `temp`, then moves it over `path`: there is a whole
/// file under `path` at every moment, the old one or the new one. `stop`
/// is asked after every file operation that may have taken long, so
/// before the next one (every single write among them, [`write_all`]):
/// once it says so nothing more is written and the
/// new file does not take the old one's place. Whatever ends it early,
/// `stop` or an error, the temporary file is removed again; and when it
/// was `stop`, so is the folder if this made it (and nothing is in it).
fn replace(
    disk: &dyn Disk,
    dir: &Path,
    temp: &Path,
    path: &Path,
    bytes: &[u8],
    stop: &dyn Fn() -> bool,
) -> io::Result<()> {
    let made = disk.make_dir(dir)?;
    let unmake = || {
        if made && stop() {
            let _ = disk.remove_dir(dir);
        }
    };
    if stop() {
        unmake();
        return Err(dropped());
    }
    let mut f = match disk.create(temp) {
        Ok(f) => f,
        Err(e) => {
            unmake();
            return Err(e);
        }
    };
    let go = || if stop() { Err(dropped()) } else { Ok(()) };
    let filled = go()
        .and_then(|()| write_all(&mut *f, bytes, stop))
        .and_then(|()| go())
        .and_then(|()| f.sync());
    // Closed before it is moved or removed.
    drop(f);
    let done = filled
        .and_then(|()| go())
        .and_then(|()| disk.rename(temp, path));
    if done.is_err() {
        let _ = disk.remove_file(temp);
        unmake();
    }
    done
}

#[cfg(test)]
mod tests {
    use super::super::recorder::tests::{gapped, run};
    use super::super::recorder::KEEP;
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    const T: i64 = 1_800_000_000;

    /// A folder of its own under the system's temporary one, removed
    /// when dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Dir {
            static N: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "rztray-history-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            );
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            // One level deeper: the store makes the folder itself.
            Dir(dir)
        }

        fn files(&self) -> Files {
            Files::new(Some(self.0.join("rztray")))
        }

        fn file(&self, key: Key) -> PathBuf {
            self.0.join("rztray").join(key.file_name())
        }

        /// The store over the system's files, with every file operation
        /// noted.
        fn watched(&self) -> (Arc<Files>, Arc<Watch>) {
            let watch = Arc::new(Watch::default());
            let disk = Box::new(Watched(Arc::clone(&watch)));
            let files = Files::on(Some(self.0.join("rztray")), disk);
            (Arc::new(files), watch)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.0.join("rztray"))
                .map(|d| {
                    d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            names
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Op {
        MakeDir,
        Create,
        Open,
        Write,
        Sync,
        Rename,
        RemoveFile,
        RemoveDir,
    }

    type Then = Box<dyn Fn(Op) + Send>;

    /// What a [`Watched`] disk was asked to do, and what happens while
    /// one of its operations is under way.
    #[derive(Default)]
    struct Watch {
        ops: Mutex<Vec<Op>>,
        /// Called at the end of every operation, before it returns: as
        /// if the operation had taken that long.
        then: Mutex<Option<Then>>,
        /// The operation that fails instead of being done.
        fail: Mutex<Option<Op>>,
        /// The most bytes one write takes; 0 for all of them.
        short: Mutex<usize>,
        /// How many of the next writes are interrupted instead.
        interrupted: Mutex<u32>,
    }

    impl Watch {
        fn ops(&self) -> Vec<Op> {
            lock(&self.ops).clone()
        }

        /// The store is sealed while the next `stall` is under way.
        fn seal_at(&self, files: &Arc<Files>, stall: Op) {
            let files = Arc::clone(files);
            *lock(&self.then) = Some(Box::new(move |op| {
                if op == stall {
                    files.seal();
                }
            }));
        }

        /// Lets go of the store.
        fn forget(&self) {
            lock(&self.then).take();
        }

        fn note<T>(&self, op: Op, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
            lock(&self.ops).push(op);
            let done = if *lock(&self.fail) == Some(op) {
                Err(io::Error::other("made to fail"))
            } else {
                f()
            };
            if let Some(then) = &*lock(&self.then) {
                then(op);
            }
            done
        }
    }

    /// The system's files, watched.
    struct Watched(Arc<Watch>);

    struct WatchedOut(Arc<Watch>, Box<dyn Out>);

    impl Disk for Watched {
        fn make_dir(&self, dir: &Path) -> io::Result<bool> {
            self.0.note(Op::MakeDir, || System.make_dir(dir))
        }
        fn create(&self, path: &Path) -> io::Result<Box<dyn Out>> {
            let f = self.0.note(Op::Create, || System.create(path))?;
            Ok(Box::new(WatchedOut(Arc::clone(&self.0), f)))
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn Out>> {
            let f = self.0.note(Op::Open, || System.open(path))?;
            Ok(Box::new(WatchedOut(Arc::clone(&self.0), f)))
        }
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.0.note(Op::Rename, || System.rename(from, to))
        }
        fn remove_file(&self, path: &Path) -> io::Result<()> {
            self.0.note(Op::RemoveFile, || System.remove_file(path))
        }
        fn remove_dir(&self, dir: &Path) -> io::Result<()> {
            self.0.note(Op::RemoveDir, || System.remove_dir(dir))
        }
    }

    impl Out for WatchedOut {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let most = match *lock(&self.0.short) {
                0 => bytes.len(),
                n => n.min(bytes.len()),
            };
            let interrupted = {
                let mut left = lock(&self.0.interrupted);
                let now = *left > 0;
                *left -= u32::from(now);
                now
            };
            self.0.note(Op::Write, || {
                if interrupted {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                self.1.write(&bytes[..most])
            })
        }
        fn sync(&mut self) -> io::Result<()> {
            self.0.note(Op::Sync, || self.1.sync())
        }
    }

    fn key() -> Key {
        Key::of_serial(0x00e5, "PM2412H12345678")
    }

    /// The unit with a serial number, and the links its reads come over.
    const UNIT: fn() -> Id = || Id::Stored(key());
    const FROM: Source = Source { dev: 1, gen: 1 };

    fn at(at: i64, level: u8) -> Sample {
        Sample {
            at,
            level,
            charging: false,
        }
    }

    /// A read of the unit over its links.
    fn put(f: &Files, s: Sample) {
        f.sample(UNIT(), FROM, s);
    }

    fn runs_of(f: &Files, id: Id) -> Vec<Run> {
        f.view(id, <[Run]>::to_vec).unwrap_or_default()
    }

    fn on_disk(path: &Path) -> record::Loaded {
        record::load(&fs::read(path).unwrap_or_default())
    }

    #[test]
    fn the_revision_moves_with_whatever_may_change_a_history() {
        let dir = Dir::new();
        let f = dir.files();
        let id = Id::Stored(key());
        let mut seen = f.revision();
        let mut moved = |f: &Files| std::mem::replace(&mut seen, f.revision()) != f.revision();
        assert!(!moved(&f));
        // Looking changes nothing.
        assert_eq!(f.view(id, <[Run]>::len), None);
        assert!(!f.dirty() && !moved(&f));
        // A read, also one that only confirms the level.
        put(&f, at(T, 80));
        assert!(moved(&f));
        put(&f, at(T + 60, 80));
        assert!(moved(&f));
        assert_eq!(runs_of(&f, id).len(), 1);
        assert!(!moved(&f));
        // What ends the runs, and a checkpoint (it may thin them).
        f.missed(FROM);
        assert!(moved(&f));
        f.interrupt();
        assert!(moved(&f));
        f.checkpoint(T + 120);
        assert!(moved(&f));
        // A read that is not taken changes nothing.
        f.close();
        put(&f, at(T + 180, 79));
        assert!(!moved(&f));
    }

    #[test]
    fn a_change_is_written_at_once_and_read_back() {
        let dir = Dir::new();
        let f = dir.files();
        assert!(f.view(UNIT(), |_| ()).is_none());
        put(&f, at(T, 57));
        // One sighting: in memory, nothing to write yet, no file; not
        // even for a checkpoint.
        assert_eq!(f.view(UNIT(), <[Run]>::len), Some(0));
        assert!(!f.dirty());
        f.checkpoint(T + 1);
        assert!(dir.names().is_empty());
        put(&f, at(T + 60, 57));
        assert_eq!(on_disk(&dir.file(key())).runs, [run(T, T + 60, 57, false)]);
        put(&f, at(T + 120, 56));
        put(&f, at(T + 180, 56));
        let want = [run(T, T + 60, 57, false), run(T + 120, T + 180, 56, false)];
        assert_eq!(on_disk(&dir.file(key())).runs, want);
        assert_eq!(dir.names(), [key().file_name()]);
        // Another rztray, a minute later: the same history, and it goes
        // on after a gap, for nobody read in between.
        let f = dir.files();
        put(&f, at(T + 240, 56));
        assert_eq!(runs_of(&f, UNIT()), want);
        put(&f, at(T + 300, 56));
        let want = [want[0], want[1], gapped(T + 240, T + 300, 56, false)];
        assert_eq!(runs_of(&f, UNIT()), want);
        assert_eq!(on_disk(&dir.file(key())).runs, want);
    }

    #[test]
    fn a_confirmed_level_is_written_once_an_hour_and_by_a_checkpoint() {
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        let size = |d: &Dir| fs::metadata(d.file(key())).unwrap().len();
        let first = size(&dir);
        for m in 2..60 {
            put(&f, at(T + m * 60, 57));
        }
        assert_eq!(size(&dir), first, "written within the hour");
        assert_eq!(on_disk(&dir.file(key())).runs, [run(T, T + 60, 57, false)]);
        // The hour is over: this read writes.
        put(&f, at(T + 3660, 57));
        assert_eq!(size(&dir), first + record::SIZE as u64);
        assert_eq!(
            on_disk(&dir.file(key())).runs,
            [run(T, T + 3660, 57, false)]
        );
        // A checkpoint writes what is only in memory, once.
        put(&f, at(T + 3720, 57));
        assert!(f.dirty());
        f.checkpoint(T + 3721);
        assert!(!f.dirty());
        assert_eq!(
            on_disk(&dir.file(key())).runs,
            [run(T, T + 3720, 57, false)]
        );
        let written = size(&dir);
        f.checkpoint(T + 3722);
        assert_eq!(size(&dir), written);
        // A crash here loses nothing that was written; the minutes after
        // would be a gap.
        let again = dir.files();
        put(&again, at(T + 9000, 57));
        put(&again, at(T + 9060, 57));
        assert_eq!(
            runs_of(&again, UNIT()),
            [
                run(T, T + 3720, 57, false),
                gapped(T + 9000, T + 9060, 57, false)
            ]
        );
    }

    #[test]
    fn a_failed_read_or_other_links_end_the_run() {
        let dir = Dir::new();
        let f = dir.files();
        // 57 % at T and T + 60, two reads that fail, 57 % again.
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        f.missed(FROM);
        f.missed(FROM);
        put(&f, at(T + 240, 57));
        assert_eq!(runs_of(&f, UNIT()), [run(T, T + 60, 57, false)]);
        put(&f, at(T + 300, 57));
        let two = [
            run(T, T + 60, 57, false),
            gapped(T + 240, T + 300, 57, false),
        ];
        assert_eq!(runs_of(&f, UNIT()), two);
        // The gap is in the file, although the runs are close.
        let l = on_disk(&dir.file(key()));
        assert_eq!(l.runs, two);
        assert!(!l.runs[0].joins(&l.runs[1]));
        // A read of another device that failed is none of its business.
        f.missed(Source { dev: 2, gen: 1 });
        put(&f, at(T + 360, 57));
        assert_eq!(runs_of(&f, UNIT())[1], gapped(T + 240, T + 360, 57, false));
        // The cable is pulled and the dongle takes over: the same unit
        // under another link generation, after a gap.
        let dongle = Source { dev: 1, gen: 2 };
        f.sample(UNIT(), dongle, at(T + 420, 57));
        f.sample(UNIT(), dongle, at(T + 480, 57));
        assert_eq!(
            runs_of(&f, UNIT())[1..],
            [
                gapped(T + 240, T + 360, 57, false),
                gapped(T + 420, T + 480, 57, false)
            ]
        );
        // The system sleeps for a moment and wakes.
        f.interrupt();
        f.sample(UNIT(), dongle, at(T + 500, 57));
        f.sample(UNIT(), dongle, at(T + 560, 57));
        assert_eq!(runs_of(&f, UNIT())[3], gapped(T + 500, T + 560, 57, false));
    }

    #[test]
    fn a_read_handed_over_late_follows_nothing() {
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        // A worker reads 57 % at T + 120 and waits for the file I/O
        // before it. The system sleeps at T + 130 and is back at T + 150;
        // only then is the read handed over.
        let before = f.epoch();
        f.interrupt();
        f.interrupt();
        f.take(UNIT(), FROM, before, at(T + 120, 57));
        // The read after the sleep confirms nothing from before it.
        put(&f, at(T + 180, 57));
        assert_eq!(runs_of(&f, UNIT()), [run(T, T + 60, 57, false)]);
        put(&f, at(T + 240, 57));
        let two = [
            run(T, T + 60, 57, false),
            gapped(T + 180, T + 240, 57, false),
        ];
        assert_eq!(runs_of(&f, UNIT()), two);
        assert_eq!(on_disk(&dir.file(key())).runs, two);

        // The same with a read that failed in between: the level read
        // before it, handed over after it, is not taken.
        let before = f.epoch();
        f.missed(FROM);
        f.take(UNIT(), FROM, before, at(T + 300, 57));
        put(&f, at(T + 360, 57));
        assert_eq!(runs_of(&f, UNIT()), two);
        // A failed read told late ends the run that went on meanwhile:
        // a gap too many, never a run across the failure.
        put(&f, at(T + 420, 57));
        put(&f, at(T + 480, 57));
        f.missed(FROM);
        put(&f, at(T + 540, 57));
        put(&f, at(T + 600, 57));
        assert_eq!(
            runs_of(&f, UNIT())[2..],
            [
                gapped(T + 360, T + 480, 57, false),
                gapped(T + 540, T + 600, 57, false)
            ]
        );
        // A read made under the links before, handed over after one
        // under the new ones: the links changed between them, so neither
        // confirms the other.
        let dongle = Source { dev: 1, gen: 2 };
        f.sample(UNIT(), dongle, at(T + 720, 57));
        put(&f, at(T + 730, 57));
        f.sample(UNIT(), dongle, at(T + 780, 57));
        assert_eq!(runs_of(&f, UNIT()).len(), 4);
        // And one handed over once the ending began is not taken.
        let before = f.epoch();
        f.close();
        f.take(UNIT(), dongle, before, at(T + 840, 57));
        f.sample(UNIT(), dongle, at(T + 900, 57));
        assert_eq!(runs_of(&f, UNIT()).len(), 4);
    }

    #[test]
    fn a_seal_stops_a_write_between_its_file_operations() {
        use Op::*;
        // A file written anew, sealed while each of its operations was
        // under way (the ending's wait ran out, or a removal began):
        // nothing is begun after it but the taking back.
        for stall in [MakeDir, Create, Write, Sync] {
            let dir = Dir::new();
            let (f, watch) = dir.watched();
            watch.seal_at(&f, stall);
            put(&f, at(T, 57));
            put(&f, at(T + 60, 57));
            let ops = watch.ops();
            let cut = ops.iter().position(|o| *o == stall).expect("not reached");
            assert!(
                ops[cut + 1..]
                    .iter()
                    .all(|o| [RemoveFile, RemoveDir].contains(o)),
                "{stall:?}: {ops:?}"
            );
            assert!(dir.names().is_empty(), "{stall:?}: {:?}", dir.names());
            // The folder this write made is gone again.
            assert!(!dir.0.join("rztray").exists(), "{stall:?}");
            watch.forget();
        }

        // The same over a file that is there: it stays as it was.
        for stall in [Create, Write, Sync] {
            let dir = Dir::new();
            fs::create_dir_all(dir.0.join("rztray")).unwrap();
            fs::write(dir.file(key()), b"not a history").unwrap();
            let (f, watch) = dir.watched();
            watch.seal_at(&f, stall);
            put(&f, at(T, 57));
            put(&f, at(T + 60, 57));
            let ops = watch.ops();
            assert_eq!(ops.last(), Some(&RemoveFile), "{stall:?}: {ops:?}");
            assert_eq!(fs::read(dir.file(key())).unwrap(), b"not a history");
            assert_eq!(dir.names(), [key().file_name()], "{stall:?}");
            watch.forget();
        }

        // An append whose file was opened when the seal came does not
        // write to it.
        let dir = Dir::new();
        let (f, watch) = dir.watched();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        let before = fs::read(dir.file(key())).unwrap();
        let so_far = watch.ops().len();
        watch.seal_at(&f, Open);
        put(&f, at(T + 120, 56));
        put(&f, at(T + 180, 56));
        assert_eq!(watch.ops()[so_far..], [Open]);
        assert_eq!(fs::read(dir.file(key())).unwrap(), before);
        assert_eq!(dir.names(), [key().file_name()]);
        watch.forget();

        // A write that fails takes its temporary file back, too.
        for fail in [Write, Sync, Rename] {
            let dir = Dir::new();
            let (f, watch) = dir.watched();
            *lock(&watch.fail) = Some(fail);
            put(&f, at(T, 57));
            put(&f, at(T + 60, 57));
            assert_eq!(watch.ops().last(), Some(&RemoveFile), "{fail:?}");
            assert!(dir.names().is_empty(), "{fail:?}: {:?}", dir.names());
            // The next write makes up for it.
            *lock(&watch.fail) = None;
            put(&f, at(T + 120, 57));
            f.checkpoint(T + 121);
            assert_eq!(on_disk(&dir.file(key())).runs, runs_of(&f, UNIT()));
            assert_eq!(dir.names(), [key().file_name()]);
        }
    }

    #[test]
    fn a_seal_stops_a_write_that_took_only_a_part() {
        use Op::*;
        // A file written anew whose first write takes 5 bytes, or is
        // interrupted, while the store is sealed: no second write.
        for interrupted in [false, true] {
            let dir = Dir::new();
            let (f, watch) = dir.watched();
            *lock(&watch.short) = 5;
            *lock(&watch.interrupted) = u32::from(interrupted);
            watch.seal_at(&f, Write);
            put(&f, at(T, 57));
            put(&f, at(T + 60, 57));
            assert_eq!(
                watch.ops(),
                [MakeDir, Create, Write, RemoveFile, RemoveDir],
                "interrupted: {interrupted}"
            );
            assert!(!dir.0.join("rztray").exists());
            watch.forget();
        }

        // Not sealed, the parts and the interrupted writes add up to
        // the whole file.
        let dir = Dir::new();
        let (f, watch) = dir.watched();
        *lock(&watch.short) = 5;
        *lock(&watch.interrupted) = 2;
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        let one = [run(T, T + 60, 57, false)];
        let l = on_disk(&dir.file(key()));
        assert_eq!((l.runs.as_slice(), l.damaged), (&one[..], false));
        let writes = watch.ops().iter().filter(|o| **o == Write).count();
        assert_eq!(writes, 2 + (record::HEADER + record::SIZE).div_ceil(5));

        // An append sealed during its first part: nothing more is
        // written, and the file keeps a record cut short.
        let whole = fs::read(dir.file(key())).unwrap();
        let so_far = watch.ops().len();
        watch.seal_at(&f, Write);
        put(&f, at(T + 120, 56));
        put(&f, at(T + 180, 56));
        assert_eq!(watch.ops()[so_far..], [Open, Write]);
        let torn = fs::read(dir.file(key())).unwrap();
        assert_eq!(torn.len(), whole.len() + 5);
        assert_eq!(torn[..whole.len()], whole);
        assert_eq!(dir.names(), [key().file_name()]);
        watch.forget();
        // The next rztray reads what was whole, and writes the file anew
        // before it appends: every record after is read.
        let l = on_disk(&dir.file(key()));
        assert_eq!((l.runs.as_slice(), l.damaged), (&one[..], true));
        let f = dir.files();
        for (t, level) in [(T + 600, 55), (T + 660, 55), (T + 720, 54), (T + 780, 54)] {
            put(&f, at(t, level));
        }
        let want = [
            one[0],
            gapped(T + 600, T + 660, 55, false),
            run(T + 720, T + 780, 54, false),
        ];
        let l = on_disk(&dir.file(key()));
        assert_eq!((l.runs.as_slice(), l.damaged), (&want[..], false));
        assert_eq!(fs::read(dir.file(key())).unwrap(), record::image(&want));
    }

    #[test]
    fn a_file_with_a_record_cut_short_is_written_anew_before_any_append() {
        use Op::*;
        let one = run(T, T + 60, 57, false);
        let next = record::encode(&run(T + 120, T + 180, 56, false)).unwrap();
        // An append that got only so far when rztray crashed.
        for cut in 1..record::SIZE {
            let dir = Dir::new();
            fs::create_dir_all(dir.0.join("rztray")).unwrap();
            let mut bytes = record::image(&[one]);
            bytes.extend_from_slice(&next[..cut]);
            fs::write(dir.file(key()), &bytes).unwrap();
            // The next rztray: its first write is the whole file.
            let (f, watch) = dir.watched();
            put(&f, at(T + 600, 55));
            put(&f, at(T + 660, 55));
            assert_eq!(
                watch.ops(),
                [MakeDir, Create, Write, Sync, Rename],
                "{cut} bytes"
            );
            let want = [one, gapped(T + 600, T + 660, 55, false)];
            assert_eq!(fs::read(dir.file(key())).unwrap(), record::image(&want));
            // Only then does it append, and every record is read.
            put(&f, at(T + 720, 54));
            put(&f, at(T + 780, 54));
            assert_eq!(watch.ops()[5..], [Open, Write]);
            let want = [want[0], want[1], run(T + 720, T + 780, 54, false)];
            let l = on_disk(&dir.file(key()));
            assert_eq!((l.runs.as_slice(), l.damaged), (&want[..], false));
            assert_eq!(runs_of(&f, UNIT()), want);
        }
    }

    #[test]
    fn bytes_that_pass_as_a_record_cut_no_history() {
        // A review's bytes after a history of most of a year: a byte of
        // garbage, a record cut short and a whole record. Twelve of them
        // pass as 26 % from 2030 on, which must not make the rest old.
        const TAIL: [u8; 15] = [
            0xff, 0x01, 0x1a, 0x01, 0x37, 0x79, 0x71, 0x54, 0x65, 0x3c, 0x00, 0x00, 0x00, 0xb5,
            0x31,
        ];
        let made_up = run(1_903_769_345, 1_907_727_445, 26, false);
        let t = record::EARLIEST;
        let late = t + 300 * DAY;
        let kept = [
            run(t + 600, t + 1200, 57, false),
            run(late, late + 600, 60, false),
        ];
        let first = late + 1000;
        // Not in a slot: never read, and the reads go on at once.
        let dir = Dir::new();
        fs::create_dir_all(dir.0.join("rztray")).unwrap();
        let mut bytes = record::image(&kept);
        bytes.extend_from_slice(&TAIL);
        fs::write(dir.file(key()), &bytes).unwrap();
        let f = dir.files();
        put(&f, at(first, 50));
        assert_eq!(runs_of(&f, UNIT()), kept);
        put(&f, at(first + 60, 50));
        let want = [kept[0], kept[1], gapped(first, first + 60, 50, false)];
        assert_eq!(runs_of(&f, UNIT()), want);
        assert_eq!(fs::read(dir.file(key())).unwrap(), record::image(&want));

        // In a slot of its own, the last of the file: read as a run that
        // is years ahead. Nothing is old because of it, and nothing is
        // recorded while the clock reads earlier than its end.
        let dir = Dir::new();
        fs::create_dir_all(dir.0.join("rztray")).unwrap();
        let mut bytes = record::image(&kept);
        bytes.extend_from_slice(&TAIL[1..]);
        fs::write(dir.file(key()), &bytes).unwrap();
        let f = dir.files();
        let held = [kept[0], kept[1], made_up];
        for m in 0..60 {
            put(&f, at(first + m * 60, 50));
            assert_eq!(runs_of(&f, UNIT()), held, "minute {m}");
        }
        // A file written meanwhile (it was damaged) holds them all.
        f.checkpoint(first + 59 * 60);
        assert_eq!(fs::read(dir.file(key())).unwrap(), record::image(&held));
        // After an hour of that it goes, and only it.
        let hour = first + 3600;
        put(&f, at(hour, 50));
        assert_eq!(runs_of(&f, UNIT()), kept);
        assert_eq!(fs::read(dir.file(key())).unwrap(), record::image(&kept));
        // And recording goes on.
        put(&f, at(hour + 60, 50));
        let want = [kept[0], kept[1], gapped(hour, hour + 60, 50, false)];
        assert_eq!(runs_of(&f, UNIT()), want);
        let l = on_disk(&dir.file(key()));
        assert_eq!((l.runs.as_slice(), l.damaged), (&want[..], false));
    }

    /// Six runs within the hour that begins at `t`, each following the
    /// one before: one run once they are old.
    fn hour_of_runs(t: i64) -> Vec<Run> {
        (0..6)
            .map(|i| run(t + i * 600, t + i * 600 + 540, 80 - i as u8, false))
            .collect()
    }

    #[test]
    fn a_clock_behind_at_load_costs_no_history() {
        // A review's file: a run two days after what the clock says when
        // rztray starts. With a record cut short at its end, so that the
        // checkpoint writes it anew, and without.
        let a = run(T, T + 600, 57, false);
        let b = run(T + 2 * DAY, T + 2 * DAY + 600, 50, false);
        for torn in [false, true] {
            let dir = Dir::new();
            fs::create_dir_all(dir.0.join("rztray")).unwrap();
            let mut bytes = record::image(&[a, b]);
            if torn {
                bytes.extend_from_slice(&[1, 50, 0]);
            }
            fs::write(dir.file(key()), &bytes).unwrap();
            let f = dir.files();
            // The first battery read, then a checkpoint a second later.
            put(&f, at(T + 1000, 50));
            assert_eq!(runs_of(&f, UNIT()), [a, b], "torn: {torn}");
            assert_eq!(f.dirty(), torn);
            f.checkpoint(T + 1001);
            assert_eq!(
                fs::read(dir.file(key())).unwrap(),
                record::image(&[a, b]),
                "torn: {torn}"
            );
            put(&f, at(T + 1060, 50));
            // The clock is corrected: the run is still there, in memory
            // and in the file, and the next one follows it.
            let now = b.end + 1000;
            put(&f, at(now, 50));
            put(&f, at(now + 60, 50));
            let want = [a, b, gapped(now, now + 60, 50, false)];
            assert_eq!(runs_of(&f, UNIT()), want, "torn: {torn}");
            let l = on_disk(&dir.file(key()));
            assert_eq!((l.runs.as_slice(), l.damaged), (&want[..], false));
            // And after a restart.
            let f = dir.files();
            put(&f, at(now + 120, 50));
            assert_eq!(runs_of(&f, UNIT()), want, "torn: {torn}");
        }
    }

    #[test]
    fn a_copy_of_an_older_run_after_a_newer_one_costs_no_history() {
        // A review's file: a run, one two days later, and the first
        // written once more after it; read while the clock is behind the
        // second. The copy goes back in time: it is refused, and the two
        // runs before it stay.
        let a = run(T, T + 60, 80, false);
        let b = run(T + 2 * DAY, T + 2 * DAY + 60, 70, false);
        let dir = Dir::new();
        fs::create_dir_all(dir.0.join("rztray")).unwrap();
        let mut bytes = record::image(&[a, b]);
        bytes.extend(record::encode(&a).unwrap());
        fs::write(dir.file(key()), &bytes).unwrap();
        let f = dir.files();
        put(&f, at(T + 1000, 50));
        assert_eq!(runs_of(&f, UNIT()), [a, b]);
        // A record was refused: the file is written anew, with both.
        assert!(f.dirty());
        f.checkpoint(T + 1001);
        assert!(!f.dirty());
        assert_eq!(fs::read(dir.file(key())).unwrap(), record::image(&[a, b]));
        // And after a restart.
        let f = dir.files();
        put(&f, at(T + 1060, 50));
        assert_eq!(runs_of(&f, UNIT()), [a, b]);
        assert!(!f.dirty());
    }

    #[test]
    fn a_clock_behind_thins_and_drops_nothing() {
        // 200 days of history: an hour of runs at its beginning, another
        // 150 days later, and its newest run.
        let newest = T + 200 * DAY;
        let mut runs = hour_of_runs(T);
        runs.extend(hour_of_runs(T + 150 * DAY));
        runs.push(run(newest - 60, newest, 44, false));
        // Read by a clock behind by more than a year (before all of it),
        // and by less (within it).
        for behind in [400 * DAY, 100 * DAY] {
            let dir = Dir::new();
            fs::create_dir_all(dir.0.join("rztray")).unwrap();
            // A record cut short: the file is written anew.
            let mut bytes = record::image(&runs);
            bytes.extend_from_slice(&[1, 50, 0]);
            fs::write(dir.file(key()), &bytes).unwrap();
            let f = dir.files();
            let now = newest - behind;
            put(&f, at(now, 50));
            put(&f, at(now + 60, 50));
            f.checkpoint(now + 61);
            assert_eq!(runs_of(&f, UNIT()), runs, "{} days", behind / DAY);
            assert_eq!(fs::read(dir.file(key())).unwrap(), record::image(&runs));
            assert!(!f.dirty());
            // The clock is right again: old is what is old by it. The
            // first hour (200 days ago) is one run, the second (50 days)
            // too, and nothing is dropped.
            put(&f, at(newest + 600, 50));
            put(&f, at(newest + 660, 50));
            let want = [
                run(T, T + 3540, 80, false),
                run(T + 150 * DAY, T + 150 * DAY + 3540, 80, false),
                run(newest - 60, newest, 44, false),
                gapped(newest + 600, newest + 660, 50, false),
            ];
            assert_eq!(runs_of(&f, UNIT()), want, "{} days", behind / DAY);
            assert_eq!(on_disk(&dir.file(key())).runs, want);
        }
        // A year on by a clock that is right, the first hour is dropped.
        let dir = Dir::new();
        fs::create_dir_all(dir.0.join("rztray")).unwrap();
        fs::write(dir.file(key()), record::image(&runs)).unwrap();
        let f = dir.files();
        let now = T + KEEP + DAY;
        put(&f, at(now, 50));
        assert_eq!(
            runs_of(&f, UNIT()),
            [
                run(T + 150 * DAY, T + 150 * DAY + 3540, 80, false),
                run(newest - 60, newest, 44, false),
            ]
        );
    }

    #[test]
    fn a_record_dropped_on_load_leaves_a_gap_in_the_file_written_anew() {
        let dir = Dir::new();
        fs::create_dir_all(dir.0.join("rztray")).unwrap();
        // 57 % until T + 60, a failed read, 57 % from T + 120 after a
        // gap and on from T + 240; the middle record is damaged.
        let a = run(T, T + 60, 57, false);
        let mut bytes = record::image(&[
            a,
            gapped(T + 120, T + 180, 57, false),
            run(T + 240, T + 300, 57, false),
        ]);
        bytes[record::HEADER + record::SIZE + 3] ^= 0x10;
        fs::write(dir.file(key()), &bytes).unwrap();
        let f = dir.files();
        put(&f, at(T + 5000, 50));
        put(&f, at(T + 5060, 50));
        let want = [
            a,
            gapped(T + 240, T + 300, 57, false),
            gapped(T + 5000, T + 5060, 50, false),
        ];
        assert_eq!(runs_of(&f, UNIT()), want);
        let l = on_disk(&dir.file(key()));
        assert_eq!((l.runs.as_slice(), l.damaged), (&want[..], false));
        assert!(!l.runs[0].joins(&l.runs[1]));
    }

    #[test]
    fn nothing_is_taken_once_closed_and_nothing_written_once_sealed() {
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        put(&f, at(T + 120, 57));
        // The ending begins: no read is taken any more, and what is in
        // memory goes out with the checkpoint handed to a worker.
        assert!(f.close());
        assert!(!f.close());
        put(&f, at(T + 180, 20));
        put(&f, at(T + 240, 20));
        assert_eq!(runs_of(&f, UNIT()), [run(T, T + 120, 57, false)]);
        assert_eq!(on_disk(&dir.file(key())).runs, [run(T, T + 60, 57, false)]);
        assert!(f.dirty());
        f.checkpoint(T + 241);
        assert_eq!(on_disk(&dir.file(key())).runs, [run(T, T + 120, 57, false)]);

        // The ending's wait ran out before the checkpoint: dropped.
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        put(&f, at(T + 120, 57));
        let before = fs::read(dir.file(key())).unwrap();
        f.close();
        f.seal();
        assert!(!f.dirty());
        f.checkpoint(T + 121);
        assert_eq!(fs::read(dir.file(key())).unwrap(), before);
        assert_eq!(dir.names(), [key().file_name()]);

        // Sealed while reads still arrive (a removal): nothing is
        // written, not even a new unit's first file, and no temporary
        // file is left.
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        let before = fs::read(dir.file(key())).unwrap();
        f.seal();
        put(&f, at(T + 120, 56));
        put(&f, at(T + 180, 56));
        let other = Id::Stored(Key::of_serial(0x025a, "XY1234"));
        f.sample(other, Source { dev: 2, gen: 1 }, at(T, 80));
        f.sample(other, Source { dev: 2, gen: 1 }, at(T + 60, 80));
        f.checkpoint(T + 181);
        assert_eq!(fs::read(dir.file(key())).unwrap(), before);
        assert_eq!(dir.names(), [key().file_name()]);
        // A whole file on its way when the seal came does not take the
        // history's place.
        let temp = dir.0.join("rztray").join(key().temp_name());
        let done = replace(
            &System,
            &dir.0.join("rztray"),
            &temp,
            &dir.file(key()),
            b"new",
            &|| true,
        );
        assert!(done.is_err());
        assert_eq!(fs::read(dir.file(key())).unwrap(), before);
        assert_eq!(dir.names(), [key().file_name()]);
    }

    #[test]
    fn the_tray_thread_never_waits_for_file_io() {
        let dir = Dir::new();
        let f = Arc::new(dir.files());
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        put(&f, at(T + 120, 57));
        // A worker is in the middle of a slow read or write.
        let io = lock(&f.io);
        let (done, wait) = mpsc::channel();
        let tray = Arc::clone(&f);
        let thread = std::thread::spawn(move || {
            // What the tray's thread calls: painting, a failed read's
            // note, the suspend, the ending, a removal.
            let seen = tray.view(UNIT(), <[Run]>::len);
            tray.missed(FROM);
            tray.interrupt();
            let dirty = tray.dirty();
            let first = tray.close();
            tray.seal();
            done.send((seen, dirty, first)).unwrap();
        });
        let got = wait.recv_timeout(Duration::from_secs(20));
        drop(io);
        thread.join().unwrap();
        assert_eq!(
            got,
            Ok((Some(1), true, true)),
            "waited for the lock held during file I/O"
        );
        // And none of it wrote: the file is as the worker left it.
        assert_eq!(on_disk(&dir.file(key())).runs, [run(T, T + 60, 57, false)]);
    }

    #[test]
    fn units_have_files_of_their_own() {
        let dir = Dir::new();
        let f = dir.files();
        let (a, b) = (key(), Key::of_serial(0x025a, "XY1234"));
        for (n, (k, level)) in [(a, 57), (b, 80)].into_iter().enumerate() {
            let from = Source {
                dev: n as u32,
                gen: 1,
            };
            f.sample(Id::Stored(k), from, at(T, level));
            f.sample(Id::Stored(k), from, at(T + 60, level));
        }
        assert_eq!(runs_of(&f, Id::Stored(a)), [run(T, T + 60, 57, false)]);
        assert_eq!(runs_of(&f, Id::Stored(b)), [run(T, T + 60, 80, false)]);
        let mut names = [a.file_name(), b.file_name()];
        names.sort();
        assert_eq!(dir.names(), names);
        for name in dir.names() {
            assert!(crate::history::is_file_name(&name));
        }
    }

    #[test]
    fn a_device_without_a_serial_number_has_no_file() {
        let dir = Dir::new();
        let f = dir.files();
        // Unit A, read under its links: shown, from memory.
        let a = Source { dev: 7, gen: 1 };
        for (t, level) in [(T, 57), (T + 60, 57), (T + 120, 56), (T + 180, 56)] {
            f.sample(Id::Session(a), a, at(t, level));
        }
        let shown = [run(T, T + 60, 57, false), run(T + 120, T + 180, 56, false)];
        assert_eq!(runs_of(&f, Id::Session(a)), shown);
        // Nothing of it reaches the disk: not with a change, not after
        // an hour, not with a checkpoint. Not even the folder is made.
        for m in 4..70 {
            f.sample(Id::Session(a), a, at(T + m * 60, 56));
        }
        assert!(!f.dirty());
        f.checkpoint(T + 4300);
        assert!(dir.names().is_empty());
        assert!(!dir.0.join("rztray").exists());
        // Unit B takes its place (other links, or the same position
        // after A was unplugged): it starts empty, and A's is gone.
        let b = Source { dev: 7, gen: 2 };
        f.sample(Id::Session(b), b, at(T + 5000, 90));
        assert_eq!(f.view(Id::Session(b), <[Run]>::len), Some(0));
        assert!(f.view(Id::Session(a), |_| ()).is_none());
        f.sample(Id::Session(b), b, at(T + 5060, 90));
        assert_eq!(
            runs_of(&f, Id::Session(b)),
            [run(T + 5000, T + 5060, 90, false)]
        );
        // A late read of the links before is not taken.
        f.sample(Id::Session(a), a, at(T + 5100, 56));
        assert!(f.view(Id::Session(a), |_| ()).is_none());
        // Plugged in again as another connection: empty again.
        let c = Source { dev: 8, gen: 1 };
        f.sample(Id::Session(c), c, at(T + 6000, 90));
        assert_eq!(f.view(Id::Session(c), <[Run]>::len), Some(0));
        // rztray starts again: nothing was kept.
        f.close();
        f.checkpoint(T + 6001);
        assert!(!dir.0.join("rztray").exists());
        let again = dir.files();
        assert!(again.view(Id::Session(b), |_| ()).is_none());
        again.sample(Id::Session(b), b, at(T + 7000, 90));
        assert_eq!(again.view(Id::Session(b), <[Run]>::len), Some(0));
        // Many devices that came and went do not pile up.
        for dev in 100..200 {
            let from = Source { dev, gen: 1 };
            again.sample(Id::Session(from), from, at(T + 8000, 50));
        }
        assert_eq!(lock(&again.mem).units.len(), SESSIONS);
        let last = Source { dev: 199, gen: 1 };
        assert!(again.view(Id::Session(last), |_| ()).is_some());
    }

    #[test]
    fn a_damaged_file_is_read_as_far_as_it_goes_and_written_anew() {
        let dir = Dir::new();
        fs::create_dir_all(dir.0.join("rztray")).unwrap();
        let runs = [
            run(T, T + 600, 57, false),
            run(T + 660, T + 900, 56, false),
            run(T + 960, T + 1200, 55, false),
        ];
        let mut bytes = record::image(&runs);
        // The second record damaged, the last torn.
        bytes[record::HEADER + record::SIZE + 3] ^= 0x10;
        bytes.truncate(bytes.len() - 5);
        fs::write(dir.file(key()), &bytes).unwrap();

        let f = dir.files();
        put(&f, at(T + 5000, 50));
        assert_eq!(runs_of(&f, UNIT()), [runs[0]]);
        put(&f, at(T + 5060, 50));
        let l = on_disk(&dir.file(key()));
        assert_eq!(l.runs, [runs[0], gapped(T + 5000, T + 5060, 50, false)]);
        assert!(!l.damaged, "the file was not written anew");
        assert_eq!(
            dir.names(),
            [key().file_name()],
            "the temporary file stayed"
        );

        // Not a history at all: replaced with the first run.
        fs::write(dir.file(key()), b"not a history").unwrap();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        let l = on_disk(&dir.file(key()));
        assert_eq!((l.runs.len(), l.damaged), (1, false));
    }

    #[test]
    fn another_versions_file_is_left_alone() {
        let dir = Dir::new();
        fs::create_dir_all(dir.0.join("rztray")).unwrap();
        let mut bytes = record::image(&[run(T, T + 600, 57, false)]);
        bytes[4] = 9;
        fs::write(dir.file(key()), &bytes).unwrap();
        let f = dir.files();
        put(&f, at(T + 1000, 50));
        put(&f, at(T + 1060, 50));
        assert!(!f.dirty());
        f.close();
        f.checkpoint(T + 1061);
        assert_eq!(fs::read(dir.file(key())).unwrap(), bytes);
        // This session's reads still show.
        assert_eq!(runs_of(&f, UNIT()), [run(T + 1000, T + 1060, 50, false)]);
    }

    #[test]
    fn many_confirmations_are_folded_away() {
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        // A level that holds for a month and a half, read every minute
        // (a tick skipped now and then): one run, confirmed every hour.
        let hours = SLACK as i64 + 301;
        for m in 1..=hours * 60 {
            if m % 7 != 0 {
                put(&f, at(T + m * 60, 57));
            }
        }
        f.checkpoint(T + hours * 3600 + 1);
        let l = on_disk(&dir.file(key()));
        assert_eq!(l.runs, [run(T, T + hours * 3600, 57, false)]);
        assert!(l.records <= SLACK + 2, "{} records", l.records);
        assert!(!l.damaged);
        // Loaded with that many, the next start appends.
        let end = T + hours * 3600;
        let f = dir.files();
        put(&f, at(end + 60, 57));
        put(&f, at(end + 120, 57));
        assert_eq!(on_disk(&dir.file(key())).records, l.records + 1);
        // Loaded with too many, the next write folds them.
        let mut bytes = fs::read(dir.file(key())).unwrap();
        let one = bytes[record::HEADER..record::HEADER + record::SIZE].to_vec();
        for _ in 0..SLACK + 5 {
            bytes.extend_from_slice(&one);
        }
        fs::write(dir.file(key()), &bytes).unwrap();
        let f = dir.files();
        put(&f, at(end + 180, 57));
        put(&f, at(end + 240, 57));
        assert_eq!(on_disk(&dir.file(key())).records, 3);
    }

    #[test]
    fn a_history_stays_bounded_while_rztray_runs() {
        // A device whose charging state flips with every read: a run a
        // minute, none of them redundant, none of them thinned.
        let dir = Dir::new();
        let f = dir.files();
        let most = (record::HEADER + (MOST + SLACK + 1) * record::SIZE) as u64;
        let reads = (MOST + MOST / 2) as i64;
        for m in 0..reads {
            put(
                &f,
                Sample {
                    at: T + m * 60,
                    level: 50,
                    charging: m > 1 && m % 2 == 0,
                },
            );
            if m % 997 == 0 || m == reads - 1 {
                let size = fs::metadata(dir.file(key())).map_or(0, |d| d.len());
                assert!(size <= most, "{size} bytes after {m} reads");
                assert!(f.view(UNIT(), <[Run]>::len).unwrap() <= MOST);
            }
        }
        // The newest are the ones kept, and the file holds what memory
        // does, without a restart.
        let runs = runs_of(&f, UNIT());
        assert!(runs.len() > MOST / 2);
        assert_eq!(runs.last().unwrap().end, T + (reads - 1) * 60);
        assert_eq!(on_disk(&dir.file(key())).runs, runs);
        assert_eq!(dir.names(), [key().file_name()]);
        // A history without a file is bounded the same.
        let from = Source { dev: 9, gen: 1 };
        for m in 0..reads {
            f.sample(
                Id::Session(from),
                from,
                Sample {
                    at: T + m * 60,
                    level: 50,
                    charging: m > 1 && m % 2 == 0,
                },
            );
        }
        assert!(f.view(Id::Session(from), <[Run]>::len).unwrap() <= MOST);
    }

    #[test]
    fn old_runs_are_thinned_and_dropped_while_rztray_runs() {
        // A run an hour for 400 days, two reads each, far apart: nothing
        // to thin, nothing redundant, and a year is the limit.
        let dir = Dir::new();
        let f = dir.files();
        let hours = 400 * 24;
        for h in 0..hours {
            let t = T + h * 3600;
            put(&f, at(t, 50 + (h % 2) as u8));
            put(&f, at(t + 60, 50 + (h % 2) as u8));
        }
        let newest = T + (hours - 1) * 3600 + 60;
        let l = on_disk(&dir.file(key()));
        assert_eq!(l.runs.last().unwrap().end, newest);
        let oldest = l.runs[0].end;
        assert!(
            newest - oldest <= KEEP + DAY,
            "{} days kept",
            (newest - oldest) / DAY
        );
        assert!(newest - oldest > KEEP - DAY);
        assert_eq!(runs_of(&f, UNIT()), l.runs);
        assert!(!l.damaged);

        // A level that changes every ten minutes, read every minute for
        // 40 days: what is older than 30 days keeps a point an hour.
        let dir = Dir::new();
        let f = dir.files();
        for m in 0..40 * 1440 {
            put(&f, at(T + m * 60, 50 + (m / 10 % 2) as u8));
        }
        let runs = runs_of(&f, UNIT());
        // 144 runs a day in full, 24 once thinned; a day's worth may
        // wait for the next look.
        assert!(runs.len() <= 31 * 144 + 10 * 24, "{} runs", runs.len());
        assert!(runs.len() >= 30 * 144);
        f.checkpoint(T + 40 * DAY);
        assert_eq!(on_disk(&dir.file(key())).runs, runs);
    }

    #[test]
    fn a_clock_that_stays_back_rewrites_the_file_without_its_end() {
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        let ahead = T + super::super::DAY;
        put(&f, at(ahead, 50));
        put(&f, at(ahead + 60, 50));
        assert_eq!(on_disk(&dir.file(key())).runs.len(), 2);
        for m in 0..=60 {
            put(&f, at(T + 600 + m * 60, 56));
        }
        let l = on_disk(&dir.file(key()));
        assert_eq!(l.runs, [run(T, T + 60, 57, false)]);
        assert_eq!((l.records, l.damaged), (1, false));
    }

    #[test]
    fn without_a_data_folder_the_history_lives_in_memory() {
        let f = Files::new(None);
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        f.close();
        f.checkpoint(T + 61);
        assert_eq!(runs_of(&f, UNIT()), [run(T, T + 60, 57, false)]);
    }

    #[test]
    fn a_failed_write_is_made_up_for_by_the_next() {
        let dir = Dir::new();
        let f = dir.files();
        put(&f, at(T, 57));
        put(&f, at(T + 60, 57));
        // The file goes away under rztray: the append fails.
        fs::remove_file(dir.file(key())).unwrap();
        put(&f, at(T + 120, 56));
        put(&f, at(T + 180, 56));
        assert!(!dir.file(key()).exists());
        // The next write brings all of it back.
        put(&f, at(T + 240, 55));
        put(&f, at(T + 300, 55));
        assert_eq!(on_disk(&dir.file(key())).runs, runs_of(&f, UNIT()));
        assert_eq!(runs_of(&f, UNIT()).len(), 3);
    }
}
