//! Putting verified new exes in place of the installed ones, and removing
//! what an earlier update left behind. Only `std::fs`, through [`Fs`], so
//! it is tested on any host, with failures injected at every step.
//!
//! Windows lets a running exe be renamed, not deleted or written: rztray
//! cannot replace its own file, but it can move it aside. So each exe
//! `X.exe` with a verified `X.exe.new` beside it is swapped by two
//! renames, `X.exe` to `X.exe.old` (a stale `X.exe.old` removed first) and
//! `X.exe.new` to `X.exe`. Across the set it is all or nothing: if a step
//! fails, what was already renamed is renamed back, so that the folder
//! still holds the exes it held before (and their `.new` files). The
//! `.old` files stay until [`clean`] removes them, at the next start, once
//! nothing runs from them.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::sha256::{Digest, Sha256};

/// The installed exes an update replaces, by their exact names: rztray
/// itself and, when installed beside it, `rzctl.exe`.
pub const RZTRAY: &str = "rztray.exe";
pub const RZCTL: &str = "rzctl.exe";
pub const EXES: [&str; 2] = [RZTRAY, RZCTL];

/// What a path is, without following a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Missing,
    File,
    /// A directory, a link or anything else that is not a regular file.
    Other,
    /// Its metadata could not be read.
    Unknown,
}

/// The file operations a swap and a clean-up use.
pub trait Fs {
    fn kind(&self, p: &Path) -> Kind;
    /// The SHA-256 of the file's content as it is on disk now.
    fn sha256(&self, p: &Path) -> io::Result<Digest>;
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&mut self, p: &Path) -> io::Result<()>;
}

/// The real file system.
pub struct RealFs;

impl Fs for RealFs {
    fn kind(&self, p: &Path) -> Kind {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.file_type().is_file() => Kind::File,
            Ok(_) => Kind::Other,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Kind::Missing,
            Err(_) => Kind::Unknown,
        }
    }
    fn sha256(&self, p: &Path) -> io::Result<Digest> {
        let mut file = std::fs::File::open(p)?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                return Ok(hash.finish());
            }
            hash.update(&buf[..n]);
        }
    }
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
    fn remove_file(&mut self, p: &Path) -> io::Result<()> {
        std::fs::remove_file(p)
    }
}

/// `name` with `suffix` after it, in `dir`.
pub fn beside(dir: &Path, name: &str, suffix: &str) -> PathBuf {
    dir.join(format!("{name}{suffix}"))
}

/// One operation done or tried, by file names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A stale `.old` removed.
    Removed(String),
    Renamed {
        from: String,
        to: String,
    },
    /// The operation that failed: a removal when `to` is `None`.
    Failed {
        from: String,
        to: Option<String>,
        error: io::ErrorKind,
    },
}

/// Why a swap did not start: nothing was touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The set to swap is empty, lacks rztray, or names a file twice or
    /// one that is not ours.
    BadSet,
    /// The installed file is missing or not a regular file.
    NoExe(String),
    /// Its `.new` is missing or not a regular file.
    NoNew(String),
    /// Its `.old` is there but not a regular file.
    OldInTheWay(String),
    /// Installing here was allowed when it began and is refused now, asked
    /// again just before the renames (`installer::swap_unless`): the
    /// folder or the exe is reached through a link or junction by now.
    Moved,
}

/// How a swap ended, with every step it took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Swapped {
    /// Every exe of the set is the new one; the old ones are `.old`.
    Done(Vec<Step>),
    /// Nothing was done.
    Refused(Refusal),
    /// A step failed and every rename before it was undone: the exes are
    /// the ones installed before, the `.new` files are back. Stale `.old`
    /// files removed on the way stay removed.
    RolledBack(Vec<Step>),
    /// A step failed and undoing failed too: the steps say where each file
    /// is. Not expected outside a failing disk or another program holding
    /// the files.
    Broken(Vec<Step>),
}

fn rename(fs: &mut impl Fs, dir: &Path, from: &str, to: &str, log: &mut Vec<Step>) -> bool {
    match fs.rename(&dir.join(from), &dir.join(to)) {
        Ok(()) => {
            log.push(Step::Renamed {
                from: from.into(),
                to: to.into(),
            });
            true
        }
        Err(e) => {
            log.push(Step::Failed {
                from: from.into(),
                to: Some(to.into()),
                error: e.kind(),
            });
            false
        }
    }
}

/// Swaps each exe of `names` in `dir` (a subset of [`EXES`] holding
/// [`RZTRAY`]) for its `.new`. rztray goes last, so that a failure with
/// another one leaves it untouched.
pub fn swap(fs: &mut impl Fs, dir: &Path, names: &[&str]) -> Swapped {
    let ours = names.iter().all(|n| EXES.contains(n));
    let unique = names
        .iter()
        .enumerate()
        .all(|(i, n)| !names[..i].contains(n));
    if !ours || !unique || !names.contains(&RZTRAY) {
        return Swapped::Refused(Refusal::BadSet);
    }
    let mut order: Vec<&str> = names.iter().copied().filter(|n| *n != RZTRAY).collect();
    order.push(RZTRAY);
    for &n in &order {
        if fs.kind(&dir.join(n)) != Kind::File {
            return Swapped::Refused(Refusal::NoExe(n.into()));
        }
        if fs.kind(&beside(dir, n, ".new")) != Kind::File {
            return Swapped::Refused(Refusal::NoNew(n.into()));
        }
        if !matches!(fs.kind(&beside(dir, n, ".old")), Kind::Missing | Kind::File) {
            return Swapped::Refused(Refusal::OldInTheWay(n.into()));
        }
    }
    let mut log = Vec::new();
    // How far each exe got: 1 when moved to `.old`, 2 when swapped.
    let mut done: Vec<(&str, u8)> = Vec::new();
    let mut failed = false;
    for &n in &order {
        let (old, new) = (format!("{n}.old"), format!("{n}.new"));
        if fs.kind(&dir.join(&old)) == Kind::File {
            match fs.remove_file(&dir.join(&old)) {
                Ok(()) => log.push(Step::Removed(old.clone())),
                Err(e) => {
                    log.push(Step::Failed {
                        from: old.clone(),
                        to: None,
                        error: e.kind(),
                    });
                    failed = true;
                    break;
                }
            }
        }
        if !rename(fs, dir, n, &old, &mut log) {
            failed = true;
            break;
        }
        done.push((n, 1));
        if !rename(fs, dir, &new, n, &mut log) {
            failed = true;
            break;
        }
        done.last_mut().expect("pushed").1 = 2;
    }
    if !failed {
        return Swapped::Done(log);
    }
    // Undo in reverse: the new exe back to `.new`, the old one back.
    let mut whole = true;
    for &(n, stage) in done.iter().rev() {
        let (old, new) = (format!("{n}.old"), format!("{n}.new"));
        if stage == 2 && !rename(fs, dir, n, &new, &mut log) {
            // Leave the old one aside rather than over the new one.
            whole = false;
            continue;
        }
        whole &= rename(fs, dir, &old, n, &mut log);
    }
    if whole {
        Swapped::RolledBack(log)
    } else {
        Swapped::Broken(log)
    }
}

/// What [`clean`] did, by file names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    pub removed: Vec<String>,
    /// Regular files that could not be removed (one still running).
    pub kept: Vec<String>,
    /// Names that are there but not a regular file, and `.old` files
    /// without their exe beside them: left alone.
    pub skipped: Vec<String>,
}

/// Removes what an update leaves behind in `dir`: `X.exe.old` and
/// `X.exe.new` for the two exes, by their exact names, only if they are
/// regular files (not links, not directories). An `X.exe.old` goes only
/// while `X.exe` is a regular file beside it: after a broken swap it may
/// be the only copy. A file that cannot be removed (still running) is
/// kept and reported; nothing else is touched.
pub fn clean(fs: &mut impl Fs, dir: &Path) -> Cleaned {
    let mut c = Cleaned::default();
    for n in EXES {
        for suffix in [".old", ".new"] {
            let name = format!("{n}{suffix}");
            let p = dir.join(&name);
            match fs.kind(&p) {
                Kind::Missing => {}
                Kind::File if suffix == ".old" && fs.kind(&dir.join(n)) != Kind::File => {
                    c.skipped.push(name)
                }
                Kind::File => match fs.remove_file(&p) {
                    Ok(()) => c.removed.push(name),
                    Err(_) => c.kept.push(name),
                },
                Kind::Other | Kind::Unknown => c.skipped.push(name),
            }
        }
    }
    c
}

/// A file system that fails on command, over the real one: for this
/// module's tests and the install's.
#[cfg(test)]
pub mod faulty {
    use super::*;

    /// Which operation fails.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Op {
        Rename(String, String),
        Remove(String),
    }

    /// [`RealFs`], except that the operations in `fail` fail (by file
    /// names), and every operation is recorded.
    #[derive(Default)]
    pub struct Faulty {
        pub fail: Vec<Op>,
        pub done: Vec<Op>,
    }

    fn name(p: &Path) -> String {
        p.file_name().unwrap().to_string_lossy().into_owned()
    }

    impl Fs for Faulty {
        fn kind(&self, p: &Path) -> Kind {
            RealFs.kind(p)
        }
        fn sha256(&self, p: &Path) -> io::Result<Digest> {
            RealFs.sha256(p)
        }
        fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            let op = Op::Rename(name(from), name(to));
            if self.fail.contains(&op) {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            self.done.push(op);
            RealFs.rename(from, to)
        }
        fn remove_file(&mut self, p: &Path) -> io::Result<()> {
            let op = Op::Remove(name(p));
            if self.fail.contains(&op) {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            self.done.push(op);
            RealFs.remove_file(p)
        }
    }

    pub fn rename(a: &str, b: &str) -> Op {
        Op::Rename(a.into(), b.into())
    }
}

/// A temporary directory removed when dropped, for the tests.
#[cfg(test)]
pub struct TempDir(pub PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "rztray-test-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    pub fn write(&self, name: &str, data: &str) {
        std::fs::write(self.0.join(name), data).unwrap();
    }

    pub fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(name)).ok()
    }

    /// The directory's file names, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        // Read-only files left by a test would stop the removal on Windows.
        if let Ok(entries) = std::fs::read_dir(&self.0) {
            for e in entries.flatten() {
                if let Ok(m) = e.metadata() {
                    let mut p = m.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    p.set_readonly(false);
                    let _ = std::fs::set_permissions(e.path(), p);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::faulty::{rename as ren, Faulty, Op};
    use super::*;

    /// rztray and rzctl installed ("1"), new ones staged ("2").
    fn staged(both: bool) -> TempDir {
        let d = TempDir::new("swap");
        d.write("rztray.exe", "tray 1");
        d.write("rztray.exe.new", "tray 2");
        if both {
            d.write("rzctl.exe", "ctl 1");
            d.write("rzctl.exe.new", "ctl 2");
        }
        d
    }

    fn untouched(d: &TempDir, both: bool) {
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 1"));
        assert_eq!(d.read("rztray.exe.new").as_deref(), Some("tray 2"));
        if both {
            assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 1"));
            assert_eq!(d.read("rzctl.exe.new").as_deref(), Some("ctl 2"));
        }
    }

    #[test]
    fn both_exes_are_swapped_rzctl_first() {
        let d = staged(true);
        let r = swap(&mut RealFs, &d.0, &[RZTRAY, RZCTL]);
        let Swapped::Done(steps) = &r else {
            panic!("{r:?}")
        };
        assert_eq!(
            steps,
            &[
                Step::Renamed {
                    from: "rzctl.exe".into(),
                    to: "rzctl.exe.old".into()
                },
                Step::Renamed {
                    from: "rzctl.exe.new".into(),
                    to: "rzctl.exe".into()
                },
                Step::Renamed {
                    from: "rztray.exe".into(),
                    to: "rztray.exe.old".into()
                },
                Step::Renamed {
                    from: "rztray.exe.new".into(),
                    to: "rztray.exe".into()
                },
            ]
        );
        assert_eq!(
            d.names(),
            ["rzctl.exe", "rzctl.exe.old", "rztray.exe", "rztray.exe.old"]
        );
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
        assert_eq!(d.read("rztray.exe.old").as_deref(), Some("tray 1"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 2"));
        assert_eq!(d.read("rzctl.exe.old").as_deref(), Some("ctl 1"));
    }

    #[test]
    fn rztray_alone_and_a_stale_old() {
        let d = staged(false);
        d.write("rztray.exe.old", "tray 0");
        let r = swap(&mut RealFs, &d.0, &[RZTRAY]);
        let Swapped::Done(steps) = &r else {
            panic!("{r:?}")
        };
        assert_eq!(steps[0], Step::Removed("rztray.exe.old".into()));
        assert_eq!(d.names(), ["rztray.exe", "rztray.exe.old"]);
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
        assert_eq!(d.read("rztray.exe.old").as_deref(), Some("tray 1"));
    }

    #[test]
    fn bad_sets_and_missing_files_are_refused_untouched() {
        let d = staged(true);
        for set in [
            &[][..],
            &[RZCTL],
            &[RZTRAY, RZTRAY],
            &[RZTRAY, "other.exe"],
            &[RZTRAY, "../rztray.exe"],
        ] {
            assert_eq!(
                swap(&mut RealFs, &d.0, set),
                Swapped::Refused(Refusal::BadSet),
                "{set:?}"
            );
        }
        untouched(&d, true);

        // No rzctl installed but asked for.
        let d = staged(false);
        d.write("rzctl.exe.new", "ctl 2");
        assert_eq!(
            swap(&mut RealFs, &d.0, &[RZTRAY, RZCTL]),
            Swapped::Refused(Refusal::NoExe(RZCTL.into()))
        );
        // Its `.new` missing.
        let d = staged(true);
        std::fs::remove_file(d.0.join("rzctl.exe.new")).unwrap();
        assert_eq!(
            swap(&mut RealFs, &d.0, &[RZTRAY, RZCTL]),
            Swapped::Refused(Refusal::NoNew(RZCTL.into()))
        );
        untouched(&d, false);
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 1"));
    }

    #[test]
    fn a_directory_where_a_file_is_expected_is_refused() {
        for (dir_name, want) in [
            ("rztray.exe.new", Refusal::NoNew(RZTRAY.into())),
            ("rztray.exe.old", Refusal::OldInTheWay(RZTRAY.into())),
            ("rzctl.exe.old", Refusal::OldInTheWay(RZCTL.into())),
        ] {
            let d = staged(true);
            let _ = std::fs::remove_file(d.0.join(dir_name));
            std::fs::create_dir(d.0.join(dir_name)).unwrap();
            assert_eq!(
                swap(&mut RealFs, &d.0, &[RZTRAY, RZCTL]),
                Swapped::Refused(want)
            );
            assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 1"));
            assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 1"));
        }
        let d = TempDir::new("swap");
        std::fs::create_dir(d.0.join("rztray.exe")).unwrap();
        d.write("rztray.exe.new", "tray 2");
        assert_eq!(
            swap(&mut RealFs, &d.0, &[RZTRAY]),
            Swapped::Refused(Refusal::NoExe(RZTRAY.into()))
        );
    }

    /// Every operation of a two-exe swap fails in turn: each time the
    /// folder is as before (stale `.old` files aside), never without
    /// `rztray.exe`.
    #[test]
    fn every_failure_point_rolls_back() {
        let points = [
            Op::Remove("rzctl.exe.old".into()),
            ren("rzctl.exe", "rzctl.exe.old"),
            ren("rzctl.exe.new", "rzctl.exe"),
            Op::Remove("rztray.exe.old".into()),
            ren("rztray.exe", "rztray.exe.old"),
            ren("rztray.exe.new", "rztray.exe"),
        ];
        for point in points {
            let d = staged(true);
            d.write("rzctl.exe.old", "ctl 0");
            d.write("rztray.exe.old", "tray 0");
            let mut fs = Faulty {
                fail: vec![point.clone()],
                ..Faulty::default()
            };
            let r = swap(&mut fs, &d.0, &[RZTRAY, RZCTL]);
            let Swapped::RolledBack(steps) = &r else {
                panic!("{point:?}: {r:?}")
            };
            assert!(
                steps.iter().any(|s| matches!(s, Step::Failed { .. })),
                "{point:?}: {steps:?}"
            );
            untouched(&d, true);
            // Each rename done was undone.
            let renames = fs
                .done
                .iter()
                .filter(|o| matches!(o, Op::Rename(..)))
                .count();
            assert_eq!(renames % 2, 0, "{point:?}: {:?}", fs.done);
        }
    }

    #[test]
    fn a_failed_undo_is_reported_broken() {
        let d = staged(true);
        let mut fs = Faulty {
            fail: vec![
                ren("rztray.exe.new", "rztray.exe"),
                ren("rzctl.exe", "rzctl.exe.new"),
            ],
            ..Faulty::default()
        };
        let r = swap(&mut fs, &d.0, &[RZTRAY, RZCTL]);
        assert!(matches!(r, Swapped::Broken(_)), "{r:?}");
        // rztray itself was put back; rzctl is the new one, its old one aside.
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 1"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 2"));
        assert_eq!(d.read("rzctl.exe.old").as_deref(), Some("ctl 1"));
    }

    /// Read-only files do not stop a swap: a read-only installed exe or
    /// `.new` is renamed, and a read-only stale `.old` removed (`std`
    /// clears the attribute on Windows, as measured; on Linux the folder's
    /// permissions decide). A `.old` that cannot be removed is a failure
    /// point of [`every_failure_point_rolls_back`].
    #[test]
    fn read_only_files() {
        let ro = |d: &TempDir, n: &str| {
            let p = d.0.join(n);
            let mut perm = std::fs::metadata(&p).unwrap().permissions();
            perm.set_readonly(true);
            std::fs::set_permissions(&p, perm).unwrap();
        };
        let d = staged(true);
        ro(&d, "rztray.exe");
        ro(&d, "rzctl.exe.new");
        let r = swap(&mut RealFs, &d.0, &[RZTRAY, RZCTL]);
        assert!(matches!(r, Swapped::Done(_)), "{r:?}");
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 2"));

        let d = staged(true);
        d.write("rztray.exe.old", "tray 0");
        ro(&d, "rztray.exe.old");
        let r = swap(&mut RealFs, &d.0, &[RZTRAY, RZCTL]);
        assert!(matches!(r, Swapped::Done(_)), "{r:?}");
        assert_eq!(d.read("rztray.exe.old").as_deref(), Some("tray 1"));
    }

    #[test]
    fn clean_removes_leftovers_by_exact_name_only() {
        let d = TempDir::new("clean");
        for n in [
            "rztray.exe",
            "rzctl.exe",
            "rztray.exe.old",
            "rzctl.exe.old",
            "rztray.exe.new",
            "rzctl.exe.new",
            "other.exe.old",
            "rztray.exe.old.bak",
            "RZTRAY.EXE.OLD.txt",
            "settings.json.new",
        ] {
            d.write(n, n);
        }
        let c = clean(&mut RealFs, &d.0);
        assert_eq!(
            c.removed,
            [
                "rztray.exe.old",
                "rztray.exe.new",
                "rzctl.exe.old",
                "rzctl.exe.new"
            ]
        );
        assert!(c.kept.is_empty() && c.skipped.is_empty());
        assert_eq!(
            d.names(),
            [
                "RZTRAY.EXE.OLD.txt",
                "other.exe.old",
                "rzctl.exe",
                "rztray.exe",
                "rztray.exe.old.bak",
                "settings.json.new"
            ]
        );
        // Nothing to do.
        assert_eq!(clean(&mut RealFs, &d.0), Cleaned::default());
    }

    /// After a broken swap `X.exe.old` may be the only copy: it stays
    /// while `X.exe` is missing or not a regular file.
    #[test]
    fn clean_keeps_an_old_exe_without_its_exe() {
        let d = TempDir::new("clean");
        d.write("rztray.exe.old", "tray 1");
        d.write("rztray.exe.new", "tray 2");
        std::fs::create_dir(d.0.join("rzctl.exe")).unwrap();
        d.write("rzctl.exe.old", "ctl 1");
        let c = clean(&mut RealFs, &d.0);
        assert_eq!(c.removed, ["rztray.exe.new"]);
        assert_eq!(c.skipped, ["rztray.exe.old", "rzctl.exe.old"]);
        assert_eq!(d.read("rztray.exe.old").as_deref(), Some("tray 1"));
        // Once the exe is back, it goes.
        d.write("rztray.exe", "tray 1");
        assert_eq!(clean(&mut RealFs, &d.0).removed, ["rztray.exe.old"]);
    }

    #[test]
    fn clean_leaves_directories_and_files_in_use() {
        let d = TempDir::new("clean");
        std::fs::create_dir(d.0.join("rztray.exe.old")).unwrap();
        d.write("rztray.exe.old/inside", "x");
        d.write("rztray.exe", "x");
        d.write("rzctl.exe", "x");
        d.write("rzctl.exe.old", "x");
        d.write("rztray.exe.new", "x");
        let mut fs = Faulty {
            fail: vec![Op::Remove("rzctl.exe.old".into())],
            ..Faulty::default()
        };
        let c = clean(&mut fs, &d.0);
        assert_eq!(c.removed, ["rztray.exe.new"]);
        assert_eq!(c.kept, ["rzctl.exe.old"]);
        assert_eq!(c.skipped, ["rztray.exe.old"]);
        assert_eq!(d.read("rztray.exe.old/inside").as_deref(), Some("x"));
    }

    /// A link named like a leftover is not followed or removed.
    #[cfg(unix)]
    #[test]
    fn clean_leaves_links() {
        let d = TempDir::new("clean");
        let outside = TempDir::new("outside");
        outside.write("target", "keep");
        std::os::unix::fs::symlink(outside.0.join("target"), d.0.join("rztray.exe.old")).unwrap();
        let c = clean(&mut RealFs, &d.0);
        assert_eq!(c.skipped, ["rztray.exe.old"]);
        assert_eq!(outside.read("target").as_deref(), Some("keep"));
        assert_eq!(d.names(), ["rztray.exe.old"]);
    }

    /// Exits at once unless started by
    /// [`a_running_exe_can_be_renamed_not_deleted`], which runs a copy of
    /// this test exe with `RZTRAY_TEST_HOLD` set: then holds until that
    /// file appears (30 s at most), so that the copy runs while the test
    /// works on its file.
    #[test]
    #[ignore = "a helper the rename test starts in a child process"]
    fn hold_helper() {
        let Some(stop) = std::env::var_os("RZTRAY_TEST_HOLD") else {
            return;
        };
        let stop = PathBuf::from(stop);
        let start = std::time::Instant::now();
        while !stop.exists() && start.elapsed() < std::time::Duration::from_secs(30) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// What the swap relies on: while an exe runs, Windows refuses to
    /// delete or overwrite its file but lets it be renamed. A copy of
    /// this test exe, named `rztray.exe`, runs [`hold_helper`] while
    /// [`swap`] replaces it; [`clean`] cannot remove the `.old` until the
    /// copy has exited, then does.
    #[cfg(windows)]
    #[test]
    fn a_running_exe_can_be_renamed_not_deleted() {
        use std::fs::OpenOptions;
        use std::process::Command;
        let d = TempDir::new("running");
        let exe = d.0.join(RZTRAY);
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        d.write("rztray.exe.new", "tray 2");
        let stop = d.0.join("stop");
        let mut child = Command::new(&exe)
            .args([
                "update::swap::tests::hold_helper",
                "--exact",
                "--ignored",
                "--test-threads=1",
            ])
            .env("RZTRAY_TEST_HOLD", &stop)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // The image is mapped once the process exists; give it a moment to
        // be sure it is still running.
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none(), "the copy ended early");
        let deleted = std::fs::remove_file(&exe);
        let written = OpenOptions::new().write(true).open(&exe);
        println!(
            "running: delete {deleted:?}, open for writing {:?}",
            written.as_ref().map(|_| ())
        );
        assert!(deleted.is_err());
        assert!(written.is_err());
        drop(written);
        let r = swap(&mut RealFs, &d.0, &[RZTRAY]);
        println!("running: swap {r:?}");
        assert!(matches!(r, Swapped::Done(_)), "{r:?}");
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
        let c = clean(&mut RealFs, &d.0);
        println!("running: clean {c:?}");
        assert_eq!(c.kept, ["rztray.exe.old"]);
        std::fs::write(&stop, "").unwrap();
        let status = child.wait().unwrap();
        assert!(status.success(), "{status:?}");
        // Windows may release the image a moment after the exit.
        let start = std::time::Instant::now();
        let c = loop {
            let c = clean(&mut RealFs, &d.0);
            if c.kept.is_empty() || start.elapsed() > std::time::Duration::from_secs(5) {
                break c;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        println!("exited: clean {c:?}");
        assert_eq!(c.removed, ["rztray.exe.old"]);
        assert_eq!(d.names(), ["rztray.exe", "stop"]);
    }
}
