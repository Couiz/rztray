//! Installing a release as the app runs it, as plain decisions tested on
//! any host: when it is refused before anything is downloaded
//! ([`refusal`]), the install on its way on the tray's thread ([`Job`],
//! timed like the check's `Flight`), what its outcome says ([`Outcome`])
//! and what the tray does after it ([`apply`]).
//!
//! The sequence itself is [`super::install`]; on Windows it runs on a
//! worker thread taken through the check's `WorkerSlot` (one worker at a
//! time, check or install), which posts its outcome to the tray window.
//! The worker never touches the settings: the tray thread stores what an
//! outcome says, through the save gate. None of this is in the demo.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use super::swap::{self, Swapped};
use super::{Shown, Store, Version, Why, INSTALLED_VALUE};
use crate::devices::Gate;

/// How long the UI waits for an install: afterwards it says the install
/// did not finish. A download has no overall deadline (see
/// `platform::http`), so the worker may still be running; its outcome is
/// then ignored for display, except a success or a broken swap, which
/// changed the files and are acted on whenever they come ([`Job::take`]).
pub const INSTALL_LIMIT_MS: u64 = 5 * 60 * 1000;

/// The exe name installing replaces (as [`super::swap::RZTRAY`]).
const EXE: &str = "rztray.exe";

/// Why installing is refused before anything is downloaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Update checks are turned off.
    Off,
    /// The running exe's path is unknown or not absolute.
    NoFolder,
    /// The running exe is not named `rztray.exe`.
    NotRztray,
    /// Its folder belongs to winget (`\WinGet\` in its path).
    WinGet,
    /// The exe or its folder is reached through a link or junction: its
    /// canonical path differs from it in more than case.
    Link,
    /// A check or an install is still running.
    Busy,
}

/// Whether `p` is a full Windows path: `C:\...` or `\\server\...`.
fn absolute(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
        || p.starts_with(r"\\")
}

/// A path in the usual form: an extended-length prefix (`\\?\C:\...`,
/// `\\?\UNC\server\...`, as `std::fs::canonicalize` gives it on Windows
/// and as Windows may start an exe) taken off.
fn plain(p: &str) -> String {
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        p.strip_prefix(r"\\?\").unwrap_or(p).to_string()
    }
}

/// Whether `folder`, in the usual form and without a trailing `\`, is the
/// root of a drive (`D:`) or of a share (`\\server\share`).
fn is_root(folder: &str) -> bool {
    let b = folder.as_bytes();
    if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return true;
    }
    folder
        .strip_prefix(r"\\")
        .is_some_and(|rest| rest.split('\\').filter(|c| !c.is_empty()).count() == 2)
}

/// The folder of `exe`, a full path: everything before its last `\`, with
/// the `\` kept when the folder is a root (`D:\`, `\\server\share\`), as
/// `Path::parent` gives it on Windows. Without it, `D:` would be the
/// current directory of drive D, not its root. `None` for a server alone
/// (`\\server`) or nothing.
pub fn folder_of(exe: &str) -> Option<String> {
    let f = &exe[..exe.rfind('\\')?];
    let usual = plain(f);
    if is_root(&usual) {
        return Some(format!(r"{f}\"));
    }
    let server_only = usual.starts_with(r"\\") && !usual[2..].contains('\\');
    (!usual.is_empty() && usual != r"\" && !server_only).then(|| f.to_string())
}

/// Why installing is refused, if it is: `exe` the running exe's path,
/// `canonical` that path resolved (links followed), `on` whether update
/// checks are on, `busy` whether a check or an install worker runs. Both
/// paths are compared in the usual form ([`plain`]): either may carry the
/// extended-length prefix.
pub fn refusal(
    exe: Option<&str>,
    canonical: Option<&str>,
    on: bool,
    busy: bool,
) -> Option<Refusal> {
    if !on {
        return Some(Refusal::Off);
    }
    let Some(exe) = exe.filter(|e| absolute(e) && folder_of(e).is_some()) else {
        return Some(Refusal::NoFolder);
    };
    let name = exe.rsplit('\\').next().unwrap_or("");
    if !name.eq_ignore_ascii_case(EXE) {
        return Some(Refusal::NotRztray);
    }
    if exe.to_ascii_lowercase().contains(r"\winget\") {
        return Some(Refusal::WinGet);
    }
    let same = canonical.is_some_and(|c| plain(c).to_lowercase() == plain(exe).to_lowercase());
    if !same {
        return Some(Refusal::Link);
    }
    busy.then_some(Refusal::Busy)
}

/// The swap, unless installing is refused by now: `refused` is
/// [`refusal`] asked again once everything is downloaded, just before the
/// renames. The click's answer is minutes old by then, and the folder may
/// have become a link or junction since. Nothing is renamed then.
pub fn swap_unless(refused: Option<Refusal>, swap: &mut dyn FnMut() -> Swapped) -> Swapped {
    match refused {
        Some(_) => Swapped::Refused(swap::Refusal::Moved),
        None => swap(),
    }
}

/// The swap (and its roll-back) in progress, process-wide. The install
/// worker holds a guard of `gate` exactly around the renames; the ending
/// closes `gate` when it begins (no swap starts after that) and waits,
/// bounded, for the guard like for the accepted device writes, so the
/// process never ends between two renames. A swap that broke (not undone)
/// is put in `broken` before the guard goes, so the ending finds it even
/// when the worker's outcome is dropped.
pub struct Commits {
    pub gate: &'static Gate,
    pub broken: &'static Mutex<Option<(Version, String)>>,
}

impl Commits {
    /// Runs `swap` for version `v` in `folder` (as messages name it),
    /// unless the ending began: `None` then, nothing renamed.
    pub fn commit(
        &self,
        v: &Version,
        folder: &str,
        swap: &mut dyn FnMut() -> Swapped,
    ) -> Option<Swapped> {
        let _guard = self.gate.accept()?;
        let r = swap();
        if matches!(r, Swapped::Broken(_)) {
            *self.broken.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((v.clone(), folder.to_string()));
        }
        Some(r)
    }

    /// The broken swap not reported yet, if any; once.
    pub fn take_broken(&self) -> Option<(Version, String)> {
        self.broken.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// The crash log's line after a broken swap, when no box may show (the
/// session is ending).
pub fn broken_note(v: &Version, folder: &str) -> String {
    format!(
        "rztray could not install {v} and could not put all of its files back. In {folder}: if rztray.exe is missing, rename rztray.exe.old to rztray.exe (and rzctl.exe.old to rzctl.exe if rzctl.exe is missing)."
    )
}

/// How an install ended, as the worker reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The exes are the release's; the running one is `rztray.exe.old`.
    Done,
    /// Nothing changed but `left`, `.new` files that could not be removed.
    Failed { why: Why, left: Vec<String> },
}

/// What the tray does after an outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Installed while the UI waited: remember it, exit, start the new exe.
    Restart(Version),
    /// Installed after the UI stopped waiting: remember it; it runs from
    /// the next start.
    InstalledLate(Version),
    /// The swap broke: say what to do by hand; no restart.
    Broken(Version, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Running {
        seq: u64,
        since: u64,
        version: Version,
    },
    Failed {
        version: Version,
        why: Why,
        left: Vec<String>,
    },
}

/// The install on its way, on the tray's thread, timed with the tick clock
/// (milliseconds). Each install gets a number its outcome carries.
#[derive(Debug)]
pub struct Job {
    seq: u64,
    phase: Phase,
}

impl Default for Job {
    fn default() -> Self {
        Job::new()
    }
}

impl Job {
    pub const fn new() -> Job {
        Job {
            seq: 0,
            phase: Phase::Idle,
        }
    }

    /// An install older than the limit at `now` stops being waited for.
    fn expire(&mut self, now: u64) {
        if let Phase::Running { since, version, .. } = &self.phase {
            if now.saturating_sub(*since) >= INSTALL_LIMIT_MS {
                self.phase = Phase::Failed {
                    version: version.clone(),
                    why: Why::TimedOut,
                    left: Vec::new(),
                };
            }
        }
    }

    /// What the status shows for it at `now`, if anything.
    pub fn shown(&mut self, now: u64) -> Option<Shown> {
        self.expire(now);
        match &self.phase {
            Phase::Idle => None,
            Phase::Running { version, .. } => Some(Shown::Installing(version.clone())),
            Phase::Failed { version, why, left } => Some(Shown::InstallFailed {
                version: version.clone(),
                why: why.clone(),
                left: left.clone(),
            }),
        }
    }

    /// An install of `v` starts at `now`: its number.
    pub fn start(&mut self, now: u64, v: &Version) -> u64 {
        self.seq += 1;
        self.phase = Phase::Running {
            seq: self.seq,
            since: now,
            version: v.clone(),
        };
        self.seq
    }

    /// The install could not start after all (no thread).
    pub fn abandon(&mut self) {
        self.phase = Phase::Idle;
    }

    /// Takes the workers' outcomes (number, version, outcome) at `now`.
    /// The one of the install waited for sets what the status shows. A
    /// late success (or one of another install) still replaced the files:
    /// it is acted on as installed for the next start, and a broken swap
    /// is always reported. A late failure changed nothing: ignored.
    pub fn take(&mut self, answers: Vec<(u64, Version, Outcome)>, now: u64) -> Vec<Act> {
        self.expire(now);
        let mut acts = Vec::new();
        for (seq, version, outcome) in answers {
            let waited = matches!(&self.phase, Phase::Running { seq: s, .. } if *s == seq);
            match outcome {
                Outcome::Done if waited => {
                    self.phase = Phase::Idle;
                    acts.push(Act::Restart(version));
                }
                Outcome::Done => {
                    // The "did not finish" it may show is no longer true.
                    if matches!(
                        &self.phase,
                        Phase::Failed {
                            why: Why::TimedOut,
                            ..
                        }
                    ) {
                        self.phase = Phase::Idle;
                    }
                    acts.push(Act::InstalledLate(version));
                }
                Outcome::Failed { why, left } => {
                    if let Why::Broken(folder) = &why {
                        acts.push(Act::Broken(version.clone(), folder.clone()));
                    } else if !waited {
                        continue;
                    }
                    self.phase = Phase::Failed { version, why, left };
                }
            }
        }
        acts
    }
}

/// Starts the new `rztray.exe` in `dir` as a plain start (no argument:
/// the tray, no window), its output nowhere.
pub fn relaunch(dir: &Path) -> std::io::Result<()> {
    command(dir).spawn().map(drop)
}

fn command(dir: &Path) -> Command {
    let mut c = Command::new(dir.join(EXE));
    c.current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

/// Remembers that `v` was installed, for the status after the restart
/// (or until it, when installed late).
pub fn set_installed<S: Store + ?Sized>(st: &mut S, v: &Version) -> Result<(), String> {
    st.set(INSTALLED_VALUE, Some(&v.to_string()))
}

/// Forgets the installed version once it runs and a check answered.
pub fn forget_installed(st: &mut impl Store, running: &Version) {
    let installed = st
        .get(INSTALLED_VALUE)
        .and_then(|v| super::parse_version(&v));
    if installed.is_some_and(|i| i <= *running) {
        let _ = st.set(INSTALLED_VALUE, None);
    }
}

/// What the tray does after an install, as [`apply`] uses it.
pub trait After {
    /// rztray's stored settings.
    fn store(&mut self) -> &mut dyn Store;
    /// Start the new `rztray.exe` once the tray is gone.
    fn restart_on_exit(&mut self, v: &Version);
    /// Exit as on Exit (the bounded drain of `ending`).
    fn exit(&mut self);
    /// Says what to do by hand after a broken swap.
    fn broken(&mut self, v: &Version, folder: &str);
    /// The status may have changed: what shows it is drawn again.
    fn changed(&mut self);
}

/// Does what the outcomes ask. What they store is stored first, then the
/// status is drawn again (so it shows what was stored), then the rest.
/// The restart is asked for only after a successful swap the UI waited
/// for, and then the tray exits.
pub fn apply(acts: &[Act], h: &mut impl After) {
    for a in acts {
        if let Act::Restart(v) | Act::InstalledLate(v) = a {
            // Saving may have stopped (a removal confirmed meanwhile):
            // the restart still goes ahead, the status is only words.
            let _ = set_installed(h.store(), v);
        }
    }
    h.changed();
    for a in acts {
        match a {
            Act::Restart(v) => {
                h.restart_on_exit(v);
                h.exit();
            }
            Act::InstalledLate(_) => {}
            Act::Broken(v, folder) => h.broken(v, folder),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{installable, parse_version, shown_with, Saved};
    use super::*;
    use std::collections::HashMap;

    fn v(s: &str) -> Version {
        parse_version(s).unwrap()
    }

    const EXE_PATH: &str = r"C:\Users\me\AppData\Local\Programs\rztray\rztray.exe";

    #[test]
    fn installing_is_refused_up_front() {
        let ok = |exe: &str, canon: &str| refusal(Some(exe), Some(canon), true, false);
        assert_eq!(ok(EXE_PATH, &format!(r"\\?\{EXE_PATH}")), None);
        // Other capitals only: the same file.
        assert_eq!(
            ok(EXE_PATH, &format!(r"\\?\{}", EXE_PATH.to_uppercase())),
            None
        );
        assert_eq!(
            ok(r"\\srv\share\rztray.exe", r"\\?\UNC\srv\share\rztray.exe"),
            None
        );
        assert_eq!(ok(r"D:\RZTRAY.EXE", r"D:\RZTRAY.EXE"), None);
        // Checks off.
        assert_eq!(
            refusal(Some(EXE_PATH), Some(EXE_PATH), false, false),
            Some(Refusal::Off)
        );
        // No path, or not a full one.
        assert_eq!(refusal(None, None, true, false), Some(Refusal::NoFolder));
        for exe in [
            "rztray.exe",
            r"rztray\rztray.exe",
            r"\rztray.exe",
            "C:rztray.exe",
            "",
        ] {
            assert_eq!(ok(exe, exe), Some(Refusal::NoFolder), "{exe:?}");
        }
        // Another name.
        for exe in [
            r"C:\x\rztray-demo.exe",
            r"C:\x\rztray (1).exe",
            r"C:\x\rztray.exe.old",
        ] {
            assert_eq!(ok(exe, exe), Some(Refusal::NotRztray), "{exe:?}");
        }
        // winget's folder.
        let winget =
            r"C:\Users\me\AppData\Local\Microsoft\WinGet\Packages\Example.rztray_x\rztray.exe";
        assert_eq!(ok(winget, winget), Some(Refusal::WinGet));
        assert_eq!(
            ok(&winget.to_lowercase(), &winget.to_lowercase()),
            Some(Refusal::WinGet)
        );
        // A link or junction on the way, or a path that cannot be resolved.
        assert_eq!(ok(EXE_PATH, r"\\?\D:\real\rztray.exe"), Some(Refusal::Link));
        assert_eq!(
            ok(
                r"C:\PROGRA~1\rztray\rztray.exe",
                r"C:\Program Files\rztray\rztray.exe"
            ),
            Some(Refusal::Link)
        );
        assert_eq!(
            refusal(Some(EXE_PATH), None, true, false),
            Some(Refusal::Link)
        );
        // A worker running.
        assert_eq!(
            refusal(Some(EXE_PATH), Some(EXE_PATH), true, true),
            Some(Refusal::Busy)
        );
        assert_eq!(
            folder_of(EXE_PATH).as_deref(),
            Some(r"C:\Users\me\AppData\Local\Programs\rztray")
        );
    }

    #[test]
    fn a_root_folder_keeps_its_separator() {
        // `D:` alone is the current directory of drive D, not its root.
        for (exe, folder) in [
            (r"D:\rztray.exe", r"D:\"),
            (r"D:\a\rztray.exe", r"D:\a"),
            (r"\\srv\share\rztray.exe", r"\\srv\share\"),
            (r"\\srv\share\a\rztray.exe", r"\\srv\share\a"),
            (r"\\?\D:\rztray.exe", r"\\?\D:\"),
            (r"\\?\UNC\srv\share\rztray.exe", r"\\?\UNC\srv\share\"),
            // A last component that looks like a drive is not a root.
            (r"C:\x\D:\rztray.exe", r"C:\x\D:"),
            (r"\\srv\share\D:\rztray.exe", r"\\srv\share\D:"),
        ] {
            assert_eq!(folder_of(exe).as_deref(), Some(folder), "{exe:?}");
            assert_eq!(refusal(Some(exe), Some(exe), true, false), None, "{exe:?}");
            // What Windows itself takes as the folder.
            #[cfg(windows)]
            assert_eq!(
                std::path::Path::new(exe).parent(),
                Some(std::path::Path::new(folder)),
                "{exe:?}"
            );
        }
        // A server alone has no folder.
        for exe in [r"\\srv\rztray.exe", r"\\?\rztray.exe", r"\rztray.exe"] {
            assert_eq!(folder_of(exe), None, "{exe:?}");
        }
    }

    #[test]
    fn an_extended_length_path_is_the_same_file() {
        let ext = format!(r"\\?\{EXE_PATH}");
        let unc = r"\\srv\share\x\rztray.exe";
        let unc_ext = r"\\?\UNC\srv\share\x\rztray.exe";
        // Either form on either side, other capitals too.
        for (exe, canon) in [
            (EXE_PATH, ext.as_str()),
            (ext.as_str(), ext.as_str()),
            (ext.as_str(), EXE_PATH),
            (&ext.to_uppercase(), EXE_PATH),
            (unc, unc_ext),
            (unc_ext, unc_ext),
            (unc_ext, unc),
        ] {
            assert_eq!(
                refusal(Some(exe), Some(canon), true, false),
                None,
                "{exe:?} {canon:?}"
            );
        }
        // A real difference is still a link.
        for (exe, canon) in [
            (ext.as_str(), r"\\?\D:\real\rztray.exe"),
            (
                ext.as_str(),
                r"C:\Users\me\AppData\Local\Programs\other\rztray.exe",
            ),
            (unc_ext, r"\\?\UNC\srv\other\x\rztray.exe"),
            (unc_ext, r"\\?\C:\srv\share\x\rztray.exe"),
        ] {
            assert_eq!(
                refusal(Some(exe), Some(canon), true, false),
                Some(Refusal::Link),
                "{exe:?} {canon:?}"
            );
        }
    }

    #[test]
    fn nothing_is_swapped_once_installing_is_refused() {
        let mut ran = 0;
        let mut swap = || {
            ran += 1;
            Swapped::Done(vec![])
        };
        assert_eq!(swap_unless(None, &mut swap), Swapped::Done(vec![]));
        for r in [Refusal::Link, Refusal::WinGet, Refusal::NotRztray] {
            assert_eq!(
                swap_unless(Some(r), &mut swap),
                Swapped::Refused(swap::Refusal::Moved)
            );
        }
        assert_eq!(ran, 1);
        // What the worker asks again: the folder became a junction.
        let exe = r"C:\Apps\rztray\rztray.exe";
        let now = refusal(Some(exe), Some(r"\\?\D:\Elsewhere\rztray.exe"), true, false);
        assert_eq!(now, Some(Refusal::Link));
        assert_eq!(refusal(Some(exe), Some(exe), true, false), None);
    }

    #[test]
    fn a_broken_swap_is_kept_until_reported_once() {
        use super::super::swap::Step;
        let c = Commits {
            gate: Box::leak(Box::new(Gate::new())),
            broken: Box::leak(Box::new(Mutex::new(None))),
        };
        let nine = v("9.0.0");
        let r = c.commit(&nine, "F", &mut || Swapped::RolledBack(vec![]));
        assert_eq!(r, Some(Swapped::RolledBack(vec![])));
        assert_eq!(c.take_broken(), None);
        let broke = Swapped::Broken(vec![Step::Removed("x".into())]);
        assert_eq!(c.commit(&nine, "F", &mut || broke.clone()), Some(broke));
        assert_eq!(c.gate.pending(), 0);
        assert_eq!(c.take_broken(), Some((nine.clone(), "F".to_string())));
        assert_eq!(c.take_broken(), None);
        let note = broken_note(&nine, r"D:\");
        assert!(
            note.contains(r"In D:\: if rztray.exe is missing, rename rztray.exe.old to rztray.exe")
        );
    }

    #[test]
    fn install_is_offered_with_a_newer_version_or_after_a_failure() {
        let nine = v("9.0.0");
        assert_eq!(installable(&Shown::Available(nine.clone())), Some(&nine));
        let failed = Shown::InstallFailed {
            version: nine.clone(),
            why: Why::Download,
            left: vec![],
        };
        assert_eq!(installable(&failed), Some(&nine));
        let broken = Shown::InstallFailed {
            version: nine.clone(),
            why: Why::Broken("F".into()),
            left: vec![],
        };
        assert_eq!(installable(&broken), None);
        for s in [
            Shown::Off,
            Shown::Unknown,
            Shown::Checking,
            Shown::UpToDate(0),
            Shown::Failed,
            Shown::Installing(nine.clone()),
            Shown::Installed(nine.clone()),
            Shown::Updated(nine.clone()),
        ] {
            assert_eq!(installable(&s), None, "{s:?}");
        }
    }

    fn failed(why: Why) -> Outcome {
        Outcome::Failed { why, left: vec![] }
    }

    #[test]
    fn each_outcome_shows_what_it_says() {
        let nine = v("9.0.0");
        let mut j = Job::new();
        assert_eq!(j.shown(0), None);
        let seq = j.start(100, &nine);
        assert_eq!(j.shown(200), Some(Shown::Installing(nine.clone())));
        // Success while waited for: restart, nothing more shown.
        assert_eq!(
            j.take(vec![(seq, nine.clone(), Outcome::Done)], 300),
            [Act::Restart(nine.clone())]
        );
        assert_eq!(j.shown(300), None);
        // Each failure: shown, with what was left; offered again.
        for why in [
            Why::NotFound,
            Why::Download,
            Why::Checksum,
            Why::Folder(r"C:\x".into()),
        ] {
            let seq = j.start(1000, &nine);
            let left = vec![r"C:\x\rztray.exe.new".to_string()];
            let o = Outcome::Failed {
                why: why.clone(),
                left: left.clone(),
            };
            assert_eq!(j.take(vec![(seq, nine.clone(), o)], 1001), []);
            let shown = j.shown(1002).unwrap();
            assert_eq!(
                shown,
                Shown::InstallFailed {
                    version: nine.clone(),
                    why,
                    left
                }
            );
            assert_eq!(installable(&shown), Some(&nine));
        }
        // A broken swap: its own act, shown as failed, no restart.
        let seq = j.start(2000, &nine);
        let acts = j.take(
            vec![(seq, nine.clone(), failed(Why::Broken(r"C:\x".into())))],
            2001,
        );
        assert_eq!(acts, [Act::Broken(nine.clone(), r"C:\x".into())]);
        assert!(matches!(
            j.shown(2002),
            Some(Shown::InstallFailed {
                why: Why::Broken(_),
                ..
            })
        ));
        // A thread that could not start leaves nothing.
        j.start(3000, &nine);
        j.abandon();
        assert_eq!(j.shown(3000), None);
    }

    #[test]
    fn a_late_answer_after_the_wait_limit() {
        let nine = v("9.0.0");
        let mut j = Job::new();
        let seq = j.start(0, &nine);
        assert_eq!(
            j.shown(INSTALL_LIMIT_MS - 1),
            Some(Shown::Installing(nine.clone()))
        );
        let timed_out = Shown::InstallFailed {
            version: nine.clone(),
            why: Why::TimedOut,
            left: vec![],
        };
        assert_eq!(j.shown(INSTALL_LIMIT_MS), Some(timed_out.clone()));
        // A late failure changes nothing.
        let late = INSTALL_LIMIT_MS + 5;
        assert_eq!(
            j.take(vec![(seq, nine.clone(), failed(Why::Download))], late),
            []
        );
        assert_eq!(j.shown(late), Some(timed_out));
        // A late success replaced the files: installed for the next
        // start, never a restart.
        assert_eq!(
            j.take(vec![(seq, nine.clone(), Outcome::Done)], late),
            [Act::InstalledLate(nine.clone())]
        );
        assert_eq!(j.shown(late), None);
        // A late broken swap is still reported.
        let mut j = Job::new();
        let seq = j.start(0, &nine);
        let acts = j.take(
            vec![(seq, nine.clone(), failed(Why::Broken("F".into())))],
            INSTALL_LIMIT_MS * 2,
        );
        assert_eq!(acts, [Act::Broken(nine.clone(), "F".into())]);
        // Exactly at the limit is too late.
        let mut j = Job::new();
        let seq = j.start(10, &nine);
        assert_eq!(
            j.take(
                vec![(seq, nine.clone(), Outcome::Done)],
                10 + INSTALL_LIMIT_MS
            ),
            [Act::InstalledLate(nine.clone())]
        );
        // An earlier install's success while a later one runs: late too.
        let mut j = Job::new();
        let first = j.start(0, &nine);
        j.abandon();
        let _second = j.start(1, &nine);
        assert_eq!(
            j.take(vec![(first, nine.clone(), Outcome::Done)], 2),
            [Act::InstalledLate(nine.clone())]
        );
        assert_eq!(j.shown(2), Some(Shown::Installing(nine)));
    }

    /// Writes the file `RZTRAY_TEST_STARTED` names, when set (by
    /// [`the_new_exe_is_started_from_its_folder`]), with the folder it
    /// runs in.
    #[test]
    #[ignore = "a helper the relaunch test starts in a child process"]
    fn started_helper() {
        if let Some(to) = std::env::var_os("RZTRAY_TEST_STARTED") {
            let cwd = std::env::current_dir().unwrap();
            std::fs::write(to, cwd.display().to_string()).unwrap();
        }
    }

    /// The restart's last step with a copy of this test exe as the new
    /// `rztray.exe`: started from its folder, in it, and it runs.
    #[cfg(windows)]
    #[test]
    fn the_new_exe_is_started_from_its_folder() {
        use super::super::swap::TempDir;
        let d = TempDir::new("relaunch");
        std::fs::copy(std::env::current_exe().unwrap(), d.0.join(EXE)).unwrap();
        let marker = d.0.join("started");
        let mut c = command(&d.0);
        c.args([
            "update::installer::tests::started_helper",
            "--exact",
            "--ignored",
            "--test-threads=1",
        ])
        .env("RZTRAY_TEST_STARTED", &marker);
        let mut child = c.spawn().unwrap();
        assert!(child.wait().unwrap().success());
        let cwd = std::fs::read_to_string(&marker).unwrap();
        println!("started in {cwd}");
        assert_eq!(
            std::fs::canonicalize(cwd).unwrap(),
            std::fs::canonicalize(&d.0).unwrap()
        );
        // Nothing there: an error, not a panic.
        let empty = TempDir::new("relaunch");
        assert!(relaunch(&empty.0).is_err());
    }

    #[derive(Default)]
    struct Fake {
        values: HashMap<String, String>,
        stopped: bool,
        log: Vec<String>,
        /// What the job shows when the status is drawn again.
        job: Option<Shown>,
        /// The status each time it was drawn again, rztray 1.0.0 running.
        drawn: Vec<Shown>,
    }

    impl Store for Fake {
        fn get(&self, name: &str) -> Option<String> {
            self.values.get(name).cloned()
        }
        fn set(&mut self, name: &str, value: Option<&str>) -> Result<(), String> {
            if self.stopped {
                return Err("stopped".into());
            }
            match value {
                Some(v) => self.values.insert(name.into(), v.into()),
                None => self.values.remove(name),
            };
            Ok(())
        }
    }

    impl After for Fake {
        fn store(&mut self) -> &mut dyn Store {
            self
        }
        fn restart_on_exit(&mut self, v: &Version) {
            self.log.push(format!("restart {v}"));
        }
        fn exit(&mut self) {
            self.log.push("exit".into());
        }
        fn broken(&mut self, v: &Version, folder: &str) {
            self.log.push(format!("broken {v} {folder}"));
        }
        fn changed(&mut self) {
            let saved = Saved::load(self);
            let shown = shown_with(&saved, &v("1.0.0"), false, self.job.clone());
            self.drawn.push(shown);
        }
    }

    #[test]
    fn after_a_late_success_the_status_says_installed() {
        // The page offered 9.0.0, the UI stopped waiting, then the worker
        // swapped the files.
        let nine = v("9.0.0");
        let mut j = Job::new();
        let seq = j.start(0, &nine);
        let late = INSTALL_LIMIT_MS + 1;
        assert!(matches!(j.shown(late), Some(Shown::InstallFailed { .. })));
        let acts = j.take(vec![(seq, nine.clone(), Outcome::Done)], late);
        let mut h = Fake {
            job: j.shown(late),
            ..Fake::default()
        };
        h.values
            .insert(super::super::LATEST_VALUE.into(), "9.0.0".into());
        apply(&acts, &mut h);
        // Drawn once, after the store: not "available" with Install.
        assert_eq!(h.drawn, [Shown::Installed(nine.clone())]);
        assert_eq!(installable(&h.drawn[0]), None);
        // Drawn with no act at all too (a late failure ignored).
        let mut h = Fake::default();
        apply(&[], &mut h);
        assert_eq!(h.drawn.len(), 1);
    }

    #[test]
    fn the_restart_flag_is_set_only_after_a_successful_swap() {
        let nine = v("9.0.0");
        let mut h = Fake::default();
        apply(&[Act::Restart(nine.clone())], &mut h);
        assert_eq!(h.log, ["restart 9.0.0", "exit"]);
        assert_eq!(h.get(INSTALLED_VALUE).as_deref(), Some("9.0.0"));
        // Late: remembered, no restart, no exit.
        let mut h = Fake::default();
        apply(&[Act::InstalledLate(nine.clone())], &mut h);
        assert!(h.log.is_empty());
        assert_eq!(h.get(INSTALLED_VALUE).as_deref(), Some("9.0.0"));
        // Broken: the box, no restart.
        let mut h = Fake::default();
        apply(&[Act::Broken(nine.clone(), "F".into())], &mut h);
        assert_eq!(h.log, ["broken 9.0.0 F"]);
        assert!(h.values.is_empty());
        // Failures act on nothing.
        let mut j = Job::new();
        let seq = j.start(0, &nine);
        let acts = j.take(vec![(seq, nine.clone(), failed(Why::Checksum))], 1);
        let mut h = Fake::default();
        apply(&acts, &mut h);
        assert!(h.log.is_empty() && h.values.is_empty());
        // Saving stopped: the restart still happens.
        let mut h = Fake {
            stopped: true,
            ..Fake::default()
        };
        apply(&[Act::Restart(nine)], &mut h);
        assert_eq!(h.log, ["restart 9.0.0", "exit"]);
    }

    #[test]
    fn the_status_after_an_install() {
        let saved = |installed: Option<&str>, latest: &str| Saved {
            on: true,
            tried: Some(1),
            checked: Some(1),
            latest: Some(v(latest)),
            installed: installed.map(v),
        };
        // Installed late: shown until the next start.
        assert_eq!(
            shown_with(&saved(Some("9.0.0"), "9.0.0"), &v("1.0.0"), false, None),
            Shown::Installed(v("9.0.0"))
        );
        // After the restart.
        assert_eq!(
            shown_with(&saved(Some("9.0.0"), "9.0.0"), &v("9.0.0"), false, None),
            Shown::Updated(v("9.0.0"))
        );
        // Something newer since: offered.
        assert_eq!(
            shown_with(&saved(Some("9.0.0"), "9.1.0"), &v("9.0.0"), false, None),
            Shown::Available(v("9.1.0"))
        );
        // The job's state wins; checks off hide everything.
        let job = Shown::Installing(v("9.1.0"));
        assert_eq!(
            shown_with(&saved(None, "9.1.0"), &v("9.0.0"), true, Some(job.clone())),
            job
        );
        let mut off = saved(None, "9.1.0");
        off.on = false;
        assert_eq!(shown_with(&off, &v("9.0.0"), false, Some(job)), Shown::Off);
        // Forgotten once it runs; kept while it does not yet.
        let mut st = Fake::default();
        set_installed(&mut st, &v("9.0.0")).unwrap();
        forget_installed(&mut st, &v("1.0.0"));
        assert!(st.get(INSTALLED_VALUE).is_some());
        forget_installed(&mut st, &v("9.0.0"));
        assert!(st.get(INSTALLED_VALUE).is_none());
    }
}
