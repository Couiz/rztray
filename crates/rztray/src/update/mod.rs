//! Whether a newer rztray is out: one HEAD request to GitHub, at most once
//! a day, on a worker thread of its own (one at a time, normally gone in
//! well under a second); and installing it with one click.
//!
//! The latest stable release comes from `<REPO>/releases/latest`, which
//! GitHub answers with a redirect to `<REPO>/releases/tag/vX.Y.Z`. The
//! redirect is not followed: its `Location` header is read and the tag
//! parsed ([`latest_of`]). No JSON, no API, no token. Pre-releases never
//! appear there, so only stable versions are offered.
//!
//! When: shortly after startup (not while a fullscreen game or
//! presentation runs, see `tray.rs`) and each time the settings window
//! opens, never more often than once per [`EVERY`] ([`due`]); "Check now"
//! ignores that limit. The time of the last attempt, the time of the last
//! answer and the latest version known live in rztray's stored settings
//! (`HKCU\Software\rztray`, which "Remove rztray from this PC" deletes).
//! Turned off, nothing is ever requested.
//!
//! The decisions ([`due`], [`begin`], [`finish`], [`shown`]) are plain
//! code over a [`Store`] and a [`Fetcher`], tested on any host. On
//! Windows the request runs on its own thread (`platform::head`) and
//! posts its answer to the tray window, whose thread stores it: the worker
//! never touches the settings, and an answer that arrives once rztray
//! began to exit is dropped (`ending::admits`). The demo never contacts
//! the network and shows a fixed sample ([`DEMO_VERSION`]).
//!
//! Installing: the Install button beside "Release notes" asks first, then
//! a worker (the same one-at-a-time slot as the check) downloads the
//! release's `SHA256SUMS` and exes from github.com, checks them, swaps
//! them in and posts the outcome; the tray then exits and starts the new
//! `rztray.exe`. Its blocks: [`sha256`], [`sums`] (a release's
//! `SHA256SUMS`), [`swap`] (the exes swapped with their `.new`, all or
//! nothing, and the leftovers cleaned at startup), [`install`] (the whole
//! sequence over a downloader and a file system), [`installer`] (when it
//! is refused, the install on its way, what follows its outcome) and, on
//! Windows, the download (`platform/http.rs`). None of it is in the demo,
//! whose button only says it cannot install.

use std::cmp::Ordering;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::Duration;

// Not in the demo, which cannot install.
#[cfg(any(test, not(feature = "demo")))]
pub mod install;
#[cfg(any(test, not(feature = "demo")))]
pub mod installer;
/// Also hashes the battery history's keys, in every build.
pub mod sha256;
#[cfg(any(test, not(feature = "demo")))]
pub mod sums;
#[cfg(any(test, not(feature = "demo")))]
pub mod swap;

/// The repository releases are published in. Every URL rztray contacts or
/// opens is built from this, never from what a server sent.
pub const REPO: &str = "https://github.com/Couiz/rztray";

/// The host every request is first sent to. The update check asks nothing
/// else. A download follows a redirect from it only to GitHub's own file
/// hosts (`install::redirect`): GitHub serves a release's files from
/// `release-assets.githubusercontent.com`.
pub const HOST: &str = "github.com";

/// The least time between two automatic checks, in seconds.
pub const EVERY: u64 = 24 * 60 * 60;

/// How long after startup the first check runs: the network may not be up
/// yet at sign-in.
pub const STARTUP_DELAY: Duration = Duration::from_secs(20);

/// How long a check may stay on its way, in milliseconds of the tick
/// clock: an older one counts as failed and its answer is ignored
/// ([`Flight`]). Above what the HTTP layer's timeouts allow a server that
/// stops answering; it keeps the status truthful when a request is held
/// up longer (a trickling server) or its answer is lost on its way.
pub const CHECK_LIMIT_MS: u64 = 30_000;

/// What the demo says is available.
pub const DEMO_VERSION: &str = "9.9.9";

/// The stored settings' names, under rztray's own key.
const ON_VALUE: &str = "UpdateCheck";
const TRIED_VALUE: &str = "UpdateTried";
const CHECKED_VALUE: &str = "UpdateChecked";
const LATEST_VALUE: &str = "UpdateLatest";
/// The version rztray installed itself, for the status after the restart.
const INSTALLED_VALUE: &str = "UpdateInstalled";

/// Nothing longer is a version or a redirect rztray accepts.
const MAX_VERSION: usize = 64;
const MAX_LOCATION: usize = 512;

// ---- versions --------------------------------------------------------------------

/// A pre-release identifier: numbers sort below words, numerically.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Ident {
    Num(u64),
    Word(String),
}

/// A semantic version; build metadata is dropped when parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<Ident>,
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            // A release sorts above its pre-releases.
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (i, id) in self.pre.iter().enumerate() {
            f.write_str(if i == 0 { "-" } else { "." })?;
            match id {
                Ident::Num(n) => write!(f, "{n}")?,
                Ident::Word(w) => f.write_str(w)?,
            }
        }
        Ok(())
    }
}

/// A number without a leading zero, as semantic versions write them.
fn number(s: &str) -> Option<u64> {
    let ok = !s.is_empty()
        && s.len() <= 18
        && s.bytes().all(|b| b.is_ascii_digit())
        && (s == "0" || !s.starts_with('0'));
    ok.then(|| s.parse().ok()).flatten()
}

/// `X.Y.Z`, `vX.Y.Z`, with an optional `-pre.release` and `+build`;
/// `None` for anything else.
pub fn parse_version(s: &str) -> Option<Version> {
    if s.len() > MAX_VERSION || !s.is_ascii() {
        return None;
    }
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    let (s, build) = match s.split_once('+') {
        Some((s, b)) => (s, Some(b)),
        None => (s, None),
    };
    let ident_ok =
        |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if build.is_some_and(|b| !b.split('.').all(ident_ok)) {
        return None;
    }
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let (major, minor, patch) = (
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    );
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre {
        None => Vec::new(),
        Some(p) => p
            .split('.')
            .map(|id| {
                if !ident_ok(id) {
                    None
                } else if id.bytes().all(|b| b.is_ascii_digit()) {
                    number(id).map(Ident::Num)
                } else {
                    Some(Ident::Word(id.to_string()))
                }
            })
            .collect::<Option<_>>()?,
    };
    Some(Version {
        major,
        minor,
        patch,
        pre,
    })
}

/// The version running.
pub fn running() -> Version {
    parse_version(env!("CARGO_PKG_VERSION")).expect("the crate's version is semantic")
}

// ---- the request and its answer ---------------------------------------------------------

/// The path asked for on [`HOST`].
pub fn latest_path() -> String {
    let path = REPO.strip_prefix("https://github.com").unwrap_or(REPO);
    format!("{path}/releases/latest")
}

/// The release's page, built from [`REPO`] and the parsed version.
pub fn release_url(v: &Version) -> String {
    format!("{REPO}/releases/tag/v{v}")
}

/// The request's only header: rztray and its version, nothing else.
pub fn user_agent() -> String {
    format!("rztray/{}", env!("CARGO_PKG_VERSION"))
}

/// How the request went, as the HTTP layer reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// An answer: its status and its `Location` header.
    Answer {
        status: u16,
        location: Option<String>,
    },
    /// No answer within the timeouts.
    TimedOut,
    /// No connection, TLS refused, no proxy, ...
    Failed,
}

/// The latest release an answer names; `None` when it names none: not a
/// redirect, a redirect elsewhere (another host, another repository, the
/// releases list of a repository without releases), or a tag that is not
/// a version.
pub fn latest_of(f: &Fetched) -> Option<Version> {
    match f {
        Fetched::Answer {
            status: 301 | 302 | 303 | 307 | 308,
            location: Some(l),
        } => tag_of(l),
        _ => None,
    }
}

/// A release tag as rztray's are written: `v` and three numbers without
/// leading zeros (`vX.Y.Z`), nothing before or after. Not a pre-release,
/// not build metadata: "Release notes" opens `<REPO>/releases/tag/vX.Y.Z`,
/// so that is the only tag offered.
fn release_tag(tag: &str) -> Option<Version> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let (major, minor, patch) = (
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    );
    parts.next().is_none().then_some(Version {
        major,
        minor,
        patch,
        pre: Vec::new(),
    })
}

/// The version in `<REPO>/releases/tag/vX.Y.Z[/...][?...][#...]`. GitHub
/// may spell the owner and repository with other capitals.
fn tag_of(location: &str) -> Option<Version> {
    if location.len() > MAX_LOCATION || !location.is_ascii() {
        return None;
    }
    let repo = location.get(..REPO.len())?;
    if !repo.eq_ignore_ascii_case(REPO) {
        return None;
    }
    let rest = location[REPO.len()..].strip_prefix("/releases/tag/")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    release_tag(&rest[..end])
}

// ---- the decisions ------------------------------------------------------------------

/// rztray's stored settings, as the check uses them.
pub trait Store {
    fn get(&self, name: &str) -> Option<String>;
    /// `None` removes the value. Fails once saving stopped (rztray is
    /// being removed).
    fn set(&mut self, name: &str, value: Option<&str>) -> Result<(), String>;
}

/// Starts the request; its answer comes back through [`finish`].
pub trait Fetcher {
    fn start(&mut self);
}

/// What the stored settings say.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub on: bool,
    /// The last attempt, in seconds since 1970.
    pub tried: Option<u64>,
    /// When the last attempt was answered with a version; `None` while
    /// the last attempt has not been (it is cleared when one begins), and
    /// when absent or malformed.
    pub checked: Option<u64>,
    pub latest: Option<Version>,
    /// The version rztray last installed itself, until it runs and a
    /// check answered.
    pub installed: Option<Version>,
}

impl Saved {
    pub fn load(st: &impl Store) -> Saved {
        let time = |name| st.get(name).and_then(|v| v.parse::<u64>().ok());
        Saved {
            on: st.get(ON_VALUE).as_deref() != Some("0"),
            tried: time(TRIED_VALUE),
            checked: time(CHECKED_VALUE),
            latest: st.get(LATEST_VALUE).and_then(|v| parse_version(&v)),
            installed: st.get(INSTALLED_VALUE).and_then(|v| parse_version(&v)),
        }
    }
}

/// Turns the check on or off; on is the default, stored as no value.
pub fn set_on(st: &mut impl Store, on: bool) -> Result<(), String> {
    st.set(ON_VALUE, (!on).then_some("0"))
}

/// Whether a check may run at `now`: on, and none tried in the last
/// [`EVERY`], or `forced` ("Check now"). A last attempt in the future
/// (the clock was set back) does not hold checks off.
pub fn due(saved: &Saved, now: u64, forced: bool) -> bool {
    saved.on && (forced || saved.tried.is_none_or(|t| now < t || now - t >= EVERY))
}

/// Starts a check if one is [`due`] and none is `running` ([`Flight`]):
/// the attempt is stored first, so a request that never answers still
/// counts, and the last answer's time is cleared, so until this one is
/// answered with a version it shows as "could not check". Nothing is
/// requested when that cannot be stored (saving stopped). True when it
/// started.
///
/// `worker_alive` ([`WorkerSlot::alive`]): an earlier request's thread has
/// not ended yet, though its check expired. No request starts then, so
/// that there is never more than one: an automatic check is skipped
/// without recording an attempt, and "Check now" (`forced`) records one
/// that is never answered, which shows as "could not check" at once.
pub fn begin(
    st: &mut impl Store,
    now: u64,
    forced: bool,
    running: bool,
    worker_alive: bool,
    f: &mut impl Fetcher,
) -> bool {
    if running || !due(&Saved::load(st), now, forced) || (worker_alive && !forced) {
        return false;
    }
    let stored = st
        .set(CHECKED_VALUE, None)
        .and_then(|_| st.set(TRIED_VALUE, Some(&now.to_string())));
    if stored.is_err() || worker_alive {
        return false;
    }
    f.start();
    true
}

/// Whether a request's worker thread is alive, process-wide; independent
/// of [`Flight`], which gives up on a check after [`CHECK_LIMIT_MS`] while
/// its thread may still be blocked. Set by [`WorkerSlot::claim`] right
/// before the thread is spawned; the [`WorkerAlive`] it returns moves into
/// the thread and clears it when dropped: when the thread ends, however
/// it ends, or when spawning fails (the closure is dropped unrun).
#[derive(Debug, Default)]
pub struct WorkerSlot(AtomicBool);

impl WorkerSlot {
    pub const fn new() -> WorkerSlot {
        WorkerSlot(AtomicBool::new(false))
    }

    pub fn alive(&self) -> bool {
        self.0.load(AtomicOrdering::Acquire)
    }

    /// Marks a worker alive; `None` when one already is.
    pub fn claim(&self) -> Option<WorkerAlive<'_>> {
        self.0
            .compare_exchange(false, true, AtomicOrdering::AcqRel, AtomicOrdering::Acquire)
            .ok()
            .map(|_| WorkerAlive(self))
    }
}

/// A worker is alive while this exists ([`WorkerSlot`]).
#[derive(Debug)]
pub struct WorkerAlive<'a>(&'a WorkerSlot);

impl Drop for WorkerAlive<'_> {
    fn drop(&mut self) {
        self.0 .0.store(false, AtomicOrdering::Release);
    }
}

/// The check on its way, on the UI thread, timed with the monotonic tick
/// clock (milliseconds). Each check gets a number, and its answer carries
/// it. Nothing waits for the worker: a check older than
/// [`CHECK_LIMIT_MS`] ends whenever it is looked at ([`Flight::running`]),
/// with no timer, and shows as failed, since [`begin`] stored the attempt
/// and cleared the last answer. That also covers an answer whose message
/// to the tray window was lost.
#[derive(Debug, Default)]
pub struct Flight {
    /// The last check's number.
    seq: u64,
    /// When it started, until it is answered or expires.
    since: Option<u64>,
}

impl Flight {
    pub const fn new() -> Flight {
        Flight {
            seq: 0,
            since: None,
        }
    }

    /// Whether a check is on its way at `now`; one older than the limit
    /// ends here.
    pub fn running(&mut self, now: u64) -> bool {
        if self
            .since
            .is_some_and(|t| now.saturating_sub(t) >= CHECK_LIMIT_MS)
        {
            self.since = None;
        }
        self.since.is_some()
    }

    /// A check starts at `now`: its number.
    pub fn start(&mut self, now: u64) -> u64 {
        self.seq += 1;
        self.since = Some(now);
        self.seq
    }

    /// The check could not start after all (no thread).
    pub fn abandon(&mut self) {
        self.since = None;
    }

    /// The answer among `answers` that belongs to the check on its way,
    /// which then ends; answers of earlier or expired checks are dropped.
    pub fn take(&mut self, answers: Vec<(u64, Fetched)>, now: u64) -> Option<Fetched> {
        if !self.running(now) {
            return None;
        }
        let answer = answers
            .into_iter()
            .find_map(|(seq, f)| (seq == self.seq).then_some(f))?;
        self.since = None;
        Some(answer)
    }
}

/// Stores what an answer says. Dropped when the check was turned off
/// meanwhile. An answer without a version leaves the attempt stored by
/// [`begin`] as the last word: "could not check".
pub fn finish(st: &mut impl Store, now: u64, fetched: &Fetched) {
    if !Saved::load(st).on {
        return;
    }
    if let Some(v) = latest_of(fetched) {
        let now = now.to_string();
        // Saving may have stopped meanwhile: nothing more is stored then.
        let _ = st
            .set(LATEST_VALUE, Some(&v.to_string()))
            .and_then(|_| st.set(CHECKED_VALUE, Some(&now)))
            .and_then(|_| st.set(TRIED_VALUE, Some(&now)));
    }
}

/// Why an install failed, in the few words the status says.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    all(feature = "demo", not(test)),
    expect(dead_code, reason = "the demo cannot install")
)]
pub enum Why {
    /// The release or one of its files is not on github.com.
    NotFound,
    /// No connection, a timeout, a broken transfer, an unexpected answer.
    Download,
    /// The release's `SHA256SUMS` was refused or a file did not match it.
    Checksum,
    /// The folder (named) could not be written: a `.new` file not made or
    /// not removed, the exes not renamed (and put back).
    Folder(String),
    /// The UI stopped waiting ([`installer::INSTALL_LIMIT_MS`]).
    TimedOut,
    /// The swap failed and could not be undone, in the folder named:
    /// `rztray.exe` may be missing, the running program is
    /// `rztray.exe.old`.
    Broken(String),
}

/// What the settings show under "Check for updates".
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    all(feature = "demo", not(test)),
    expect(
        dead_code,
        reason = "the demo never installs: no `Installing`, no `InstallFailed`"
    )
)]
pub enum Shown {
    /// Turned off: nothing.
    Off,
    /// Never checked: nothing.
    Unknown,
    Checking,
    Available(Version),
    /// Answered, no newer version; when, in seconds since 1970.
    UpToDate(u64),
    /// The last attempt got no version.
    Failed,
    /// Downloading and installing this version.
    Installing(Version),
    /// Installing it failed, or the UI stopped waiting; `left` names the
    /// `.new` files that could not be removed. Offered again.
    InstallFailed {
        version: Version,
        why: Why,
        left: Vec<String>,
    },
    /// Installed while rztray ran on (the UI had stopped waiting): it runs
    /// from the next start.
    Installed(Version),
    /// rztray installed this version, which now runs.
    Updated(Version),
}

/// What to show, with the install's state: `job` is what the install on
/// its way says ([`installer::Job::shown`]), which wins over the rest; a
/// version installed but not running yet ([`Saved::installed`]) comes
/// next, then [`shown`], whose "up to date" is "updated" while the
/// version rztray installed runs.
pub fn shown_with(saved: &Saved, running: &Version, checking: bool, job: Option<Shown>) -> Shown {
    if !saved.on {
        return Shown::Off;
    }
    if let Some(j) = job {
        return j;
    }
    if let Some(i) = saved.installed.as_ref().filter(|i| *i > running) {
        return Shown::Installed(i.clone());
    }
    match shown(saved, running, checking) {
        Shown::UpToDate(_) if saved.installed.as_ref() == Some(running) => {
            Shown::Updated(running.clone())
        }
        s => s,
    }
}

/// What to show for `saved`, with `running` the version that runs and
/// `checking` while a request is on its way.
pub fn shown(saved: &Saved, running: &Version, checking: bool) -> Shown {
    if !saved.on {
        return Shown::Off;
    }
    if checking {
        return Shown::Checking;
    }
    if let Some(l) = saved.latest.as_ref().filter(|l| *l > running) {
        return Shown::Available(l.clone());
    }
    match (saved.tried, saved.checked) {
        (_, Some(c)) => Shown::UpToDate(c),
        (Some(_), None) => Shown::Failed,
        (None, None) => Shown::Unknown,
    }
}

/// The version an Install button installs, when the status offers one:
/// not after a broken swap, which is mended by hand first.
pub fn installable(shown: &Shown) -> Option<&Version> {
    match shown {
        Shown::InstallFailed {
            why: Why::Broken(_),
            ..
        } => None,
        Shown::Available(v) | Shown::InstallFailed { version: v, .. } => Some(v),
        _ => None,
    }
}

/// The version whose release notes the status offers, if it does: one
/// that can be installed, or that was installed. The settings page draws
/// "Release notes" for exactly these, and its click opens this one.
pub fn release_notes(shown: &Shown) -> Option<&Version> {
    match shown {
        Shown::Installed(v) => Some(v),
        _ => installable(shown),
    }
}

/// The demo's fixed sample.
pub fn demo_shown(on: bool) -> Shown {
    if on {
        Shown::Available(parse_version(DEMO_VERSION).expect("a version"))
    } else {
        Shown::Off
    }
}

/// A date as `YYYY-MM-DD`.
pub fn iso_date(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// `secs` since 1970 as the local date, `YYYY-MM-DD`.
pub fn date(secs: u64) -> String {
    #[cfg(windows)]
    let (y, m, d) = crate::platform::local_date(secs).unwrap_or_else(|| utc_date(secs));
    #[cfg(not(windows))]
    let (y, m, d) = utc_date(secs);
    iso_date(y, m, d)
}

/// The UTC date of `secs` since 1970, where the local one is unknown.
pub fn utc_date(secs: u64) -> (i32, u32, u32) {
    // Howard Hinnant's days-to-civil.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

// ---- on Windows --------------------------------------------------------------------

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use std::sync::{Mutex, MutexGuard};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::platform;

    /// The check on its way.
    static FLIGHT: Mutex<Flight> = Mutex::new(Flight::new());
    /// The workers' answers with their checks' numbers, for the tray
    /// window's thread.
    static ANSWERS: Mutex<Vec<(u64, Fetched)>> = Mutex::new(Vec::new());
    /// Whether a worker thread is alive: at most one at a time.
    static WORKER: WorkerSlot = WorkerSlot::new();

    fn flight() -> MutexGuard<'static, Flight> {
        FLIGHT.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tick() -> u64 {
        rzsys::os::tick_count()
    }

    /// rztray's stored settings (the demo's in memory).
    struct Registry;

    impl Store for Registry {
        fn get(&self, name: &str) -> Option<String> {
            platform::setting(name)
        }
        fn set(&mut self, name: &str, value: Option<&str>) -> Result<(), String> {
            platform::save_setting(name, value)
        }
    }

    /// The request on a thread of its own, which posts its answer to the
    /// tray window and ends. Never waited for: the process exits with it
    /// still running if it must. If the post fails, there is nothing more
    /// to do: the check expires ([`Flight`]). It holds [`WORKER`] from
    /// right before it is spawned until it ends.
    struct Worker;

    impl Fetcher for Worker {
        fn start(&mut self) {
            // `check` saw no worker alive, and only this thread spawns
            // them: the claim succeeds. Were it not to, the attempt `begin`
            // stored stays unanswered: "could not check".
            let Some(alive) = WORKER.claim() else {
                return;
            };
            let seq = flight().start(tick());
            // If spawning fails, the closure, with `alive`, is dropped.
            let spawned = std::thread::Builder::new()
                .name("update check".into())
                .spawn(move || {
                    let _alive = alive;
                    let answer = platform::head(HOST, &latest_path(), &user_agent());
                    ANSWERS
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((seq, answer));
                    crate::tray::post_update_checked();
                });
            if spawned.is_err() {
                flight().abandon();
            }
        }
    }

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    /// Checks if one is due (any time when `forced`). On the UI thread.
    pub fn check(forced: bool) {
        if cfg!(feature = "demo") {
            return;
        }
        let running = flight().running(tick());
        let started = begin(
            &mut Registry,
            now(),
            forced,
            running,
            WORKER.alive(),
            &mut Worker,
        );
        // "Check now" may have stored an attempt without starting one.
        if started || forced {
            crate::settings::update_changed();
        }
    }

    /// The worker's answer arrived (`WM_APP + 6`), the tray still running:
    /// stores it. On the UI thread.
    pub fn checked() {
        let answers = std::mem::take(&mut *ANSWERS.lock().unwrap_or_else(|e| e.into_inner()));
        let answer = flight().take(answers, tick());
        if let Some(a) = answer {
            finish(&mut Registry, now(), &a);
            // The version rztray installed runs: "updated" until now.
            #[cfg(not(feature = "demo"))]
            if latest_of(&a).is_some() && Saved::load(&Registry).on {
                installer::forget_installed(&mut Registry, &running());
            }
        }
        crate::settings::update_changed();
    }

    pub fn is_on() -> bool {
        Saved::load(&Registry).on
    }

    pub fn turn_on(on: bool) -> Result<(), String> {
        set_on(&mut Registry, on)
    }

    /// What to show now.
    pub fn status() -> Shown {
        let saved = Saved::load(&Registry);
        if cfg!(feature = "demo") {
            return demo_shown(saved.on);
        }
        let checking = flight().running(tick());
        #[cfg(not(feature = "demo"))]
        let job = installing::job().shown(tick());
        #[cfg(feature = "demo")]
        let job = None;
        shown_with(&saved, &running(), checking, job)
    }

    /// The Install button: the demo says it cannot install; rztray asks,
    /// then installs on a worker ([`installing`]).
    pub fn install_clicked(owner: platform::Window) {
        #[cfg(feature = "demo")]
        platform::notice(owner, crate::i18n::demo_install(), false);
        #[cfg(not(feature = "demo"))]
        installing::clicked(owner);
    }

    /// The release's page in the default browser; the demo's sample has
    /// none.
    pub fn open_release(v: &Version) {
        if cfg!(feature = "demo") {
            return;
        }
        platform::open_url(&release_url(v));
    }

    /// Installing, on Windows: the click, the worker and its outcome.
    #[cfg(not(feature = "demo"))]
    pub mod installing {
        use std::path::PathBuf;
        use std::sync::OnceLock;

        use super::installer::{self, After, Commits, Job, Outcome, Refusal};
        use super::*;
        use crate::devices::Gate;
        use crate::i18n;
        use crate::platform::Window;

        /// The install on its way.
        static JOB: Mutex<Job> = Mutex::new(Job::new());
        /// The workers' outcomes, with their installs' numbers.
        type Answer = (u64, Version, Outcome);
        static OUTCOMES: Mutex<Vec<Answer>> = Mutex::new(Vec::new());
        /// The swap in progress and a broken one not reported yet
        /// ([`Commits`]).
        static COMMIT_GATE: Gate = Gate::new();
        static BROKEN: Mutex<Option<(Version, String)>> = Mutex::new(None);

        pub fn job() -> MutexGuard<'static, Job> {
            JOB.lock().unwrap_or_else(|e| e.into_inner())
        }

        fn commits() -> Commits {
            Commits {
                gate: &COMMIT_GATE,
                broken: &BROKEN,
            }
        }

        /// The running exe's path as text, read once.
        fn exe_text() -> Option<&'static str> {
            static EXE: OnceLock<Option<String>> = OnceLock::new();
            EXE.get_or_init(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.to_str().map(str::to_string))
            })
            .as_deref()
        }

        /// The running exe's folder ([`installer::folder_of`]: a root
        /// keeps its `\`), derived once. The install, the clean-up at
        /// startup and the restart all use this one value.
        pub fn exe_folder() -> Option<&'static PathBuf> {
            static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
            FOLDER
                .get_or_init(|| exe_text().and_then(installer::folder_of).map(PathBuf::from))
                .as_ref()
        }

        /// Why installing is refused now, if it is ([`installer::refusal`]),
        /// with the running exe's path resolved at this moment.
        fn refused(on: bool, busy: bool) -> Option<Refusal> {
            let exe = exe_text();
            let canonical = exe
                .and_then(|e| std::fs::canonicalize(e).ok())
                .and_then(|p| p.to_str().map(str::to_string));
            installer::refusal(exe, canonical.as_deref(), on, busy)
        }

        /// The running exe's folder, unless installing is refused.
        fn folder() -> Result<&'static PathBuf, Refusal> {
            let busy = WORKER.alive();
            if let Some(r) = refused(is_on(), busy) {
                return Err(r);
            }
            exe_folder().ok_or(Refusal::NoFolder)
        }

        /// The ending began: no swap starts from now on.
        pub fn stop_commits() {
            COMMIT_GATE.close();
        }

        /// Whether a swap (or its roll-back) is in progress.
        pub fn committing() -> bool {
            COMMIT_GATE.pending() > 0
        }

        /// Once the ending began: says what to do by hand after a broken
        /// swap not reported yet, in a box, or (`boxed` false: the session
        /// is ending) in a crash-log line, if the crash log is still on.
        /// Nothing is saved and nothing restarts.
        pub fn report_broken(boxed: bool) {
            let Some((v, folder)) = commits().take_broken() else {
                return;
            };
            if boxed {
                let text = i18n::install_broken(&v.to_string(), &folder);
                platform::notice(Window::NONE, &text, true);
            } else {
                crate::crashlog::note(&installer::broken_note(&v, &folder));
            }
        }

        /// The Install button, on the UI thread: refused with a message,
        /// or asked (Cancel by default), then started.
        pub fn clicked(owner: Window) {
            let Some(v) = installable(&status()).cloned() else {
                return;
            };
            let dir = match folder() {
                Ok(d) => d,
                Err(r) => return platform::notice(owner, &i18n::install_refused(r), true),
            };
            let shown = dir.display().to_string();
            if !platform::confirm_cancel(owner, &i18n::install_confirm(&v.to_string(), &shown)) {
                return;
            }
            // A check may have started while the box was up.
            let Some(alive) = WORKER.claim() else {
                return platform::notice(owner, &i18n::install_refused(Refusal::Busy), true);
            };
            let seq = job().start(tick(), &v);
            // If spawning fails, the closure, with `alive`, is dropped.
            let spawned = std::thread::Builder::new()
                .name("update install".into())
                .spawn(move || {
                    let _alive = alive;
                    // Only the renames hold the guard, not the downloads.
                    // Under it, the click's question is asked again: where
                    // the exe is (its name, winget, a link or junction on
                    // the way) may have changed while the files came down.
                    // Not the setting, which this thread never reads, nor
                    // the worker, which is this one.
                    let r = install::install_with(
                        &v,
                        dir,
                        &mut platform::Release::new(&v),
                        &mut swap::RealFs,
                        |s| {
                            commits().commit(&v, &shown, &mut || {
                                installer::swap_unless(refused(true, false), s)
                            })
                        },
                    );
                    let outcome = install::outcome_of(&r, &shown);
                    OUTCOMES
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((seq, v, outcome));
                    crate::tray::post_update_installed();
                });
            if spawned.is_err() {
                job().abandon();
            }
            crate::settings::update_changed();
        }

        /// The tray after an install ([`installer::apply`]).
        struct Tray(Registry);

        impl After for Tray {
            fn store(&mut self) -> &mut dyn Store {
                &mut self.0
            }
            fn restart_on_exit(&mut self, v: &Version) {
                crate::tray::restart_on_exit(v);
            }
            fn exit(&mut self) {
                crate::tray::exit();
            }
            fn broken(&mut self, v: &Version, folder: &str) {
                // Shown once: the ending may have reported it already.
                if commits().take_broken().is_some() {
                    let text = i18n::install_broken(&v.to_string(), folder);
                    platform::notice(Window::NONE, &text, true);
                }
            }
            fn changed(&mut self) {
                crate::settings::update_changed();
            }
        }

        /// The worker's outcome arrived (`WM_APP + 7`), the tray still
        /// running. On the UI thread.
        pub fn installed() {
            let answers = std::mem::take(&mut *OUTCOMES.lock().unwrap_or_else(|e| e.into_inner()));
            let acts = job().take(answers, tick());
            installer::apply(&acts, &mut Tray(Registry));
        }

        /// At startup, once this is the only rztray: removes what an
        /// update left beside the running exe ([`swap::clean`]). Only
        /// where an install could have left it: not when the exe has
        /// another name, is winget's, or is reached through a link or
        /// junction, where rztray installs nothing and so deletes
        /// nothing. A few lookups when there is nothing; shows nothing.
        pub fn clean_leftovers() {
            if refused(true, false).is_some() {
                return;
            }
            if let Some(dir) = exe_folder() {
                swap::clean(&mut swap::RealFs, dir);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn v(s: &str) -> Version {
        parse_version(s).unwrap_or_else(|| panic!("{s:?}"))
    }

    #[test]
    fn versions_parse_as_semver() {
        assert_eq!(v("1.2.3").to_string(), "1.2.3");
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("V0.10.0").to_string(), "0.10.0");
        assert_eq!(v("1.2.3-beta.1").to_string(), "1.2.3-beta.1");
        // Build metadata is ignored.
        assert_eq!(v("1.2.3+abc.5"), v("1.2.3"));
        assert_eq!(v("1.2.3-rc.1+x-y"), v("1.2.3-rc.1"));
        for bad in [
            "",
            "v",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.02.3",
            "1.2.3-",
            "1.2.3-beta..1",
            "1.2.3-01",
            "1.2.3+",
            "1.2.3+a+b",
            "1.2.3-be ta",
            "vv1.2.3",
            " 1.2.3",
            "1.2.3 ",
            "-1.2.3",
            "1.2.x",
            "1.2.3-ß",
            "１.2.3",
            "1.2.3\u{0}",
            "99999999999999999999.0.0",
        ] {
            assert_eq!(parse_version(bad), None, "{bad:?}");
        }
        let long = format!("1.2.3-{}", "a".repeat(10_000));
        assert_eq!(parse_version(&long), None);
        let long = format!("1.2.3+{}", "a.".repeat(5_000));
        assert_eq!(parse_version(&long), None);
        assert_eq!(running().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn versions_order_as_semver() {
        let order = [
            "0.1.0-alpha",
            "0.1.0-alpha.1",
            "0.1.0-alpha.beta",
            "0.1.0-beta",
            "0.1.0-beta.2",
            "0.1.0-beta.11",
            "0.1.0-rc.1",
            "0.1.0",
            "0.1.1",
            "0.2.0-beta.1",
            "0.2.0",
            "0.10.0",
            "1.0.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert_eq!(v("1.0.0+a").cmp(&v("1.0.0+b")), Ordering::Equal);
    }

    fn redirect(to: &str) -> Fetched {
        Fetched::Answer {
            status: 302,
            location: Some(to.into()),
        }
    }

    #[test]
    fn the_latest_version_comes_from_the_redirect_only() {
        let at = |tail: &str| redirect(&format!("{REPO}/releases/tag/{tail}"));
        assert_eq!(latest_of(&at("v1.4.0")), Some(v("1.4.0")));
        assert_eq!(latest_of(&at("v0.10.0")), Some(v("0.10.0")));
        assert_eq!(latest_of(&at("v1.4.0/extra?x=1#y")), Some(v("1.4.0")));
        assert_eq!(latest_of(&at("v1.4.0?tab=readme")), Some(v("1.4.0")));
        let upper = format!(
            "{}/releases/tag/v2.0.0",
            REPO.to_uppercase()
                .replace("HTTPS://GITHUB.COM", "https://github.com")
        );
        assert_eq!(latest_of(&redirect(&upper)), Some(v("2.0.0")));
        for f in [
            // No tag: a repository without releases sends to its list.
            redirect(&format!("{REPO}/releases")),
            at(""),
            at("latest"),
            at("v1.4"),
            at("v1.4.0%20"),
            at("nightly"),
            // Not a tag as rztray's are written: "Release notes" opens
            // `vX.Y.Z`, and only stable releases are offered.
            at("1.4.0"),
            at("V1.4.0"),
            at("vv1.4.0"),
            at("v1.4.0.1"),
            at("v01.4.0"),
            at("v1.04.0"),
            at("v1.4.00"),
            at("v1.4.0-beta.1"),
            at("v1.4.0-rc1"),
            at("v1.4.0+build.7"),
            at("v1.4.0%2Bbuild.7"),
            at("v1.4.0%2bbuild.7"),
            at("v1.4.0 "),
            // Another host or repository.
            redirect("https://evil.example/Couiz/rztray/releases/tag/v9.0.0"),
            // As long as the real one: only the comparison rejects it.
            redirect("https://evilxx.com/Couiz/rztray/releases/tag/v9.0.0"),
            redirect("https://github.com/Couiz/rztrax/releases/tag/v9.0.0"),
            redirect("http://github.com/Couiz/rztray/releases/tag/v9.0.0"),
            redirect("https://github.com/Couiz/rztray-fork/releases/tag/v9.0.0"),
            redirect("https://github.com/someone/rztray/releases/tag/v9.0.0"),
            redirect("https://github.com.evil.example/Couiz/rztray/releases/tag/v9.0.0"),
            redirect("/Couiz/rztray/releases/tag/v9.0.0"),
            redirect(&format!("{REPO}/releases/tag/v1.0.0{}", "0".repeat(1_000))),
            redirect(&format!("{REPO}/releases/tag/v1.0.0-é")),
            // Not a redirect.
            Fetched::Answer {
                status: 200,
                location: Some(format!("{REPO}/releases/tag/v9.0.0")),
            },
            Fetched::Answer {
                status: 404,
                location: None,
            },
            Fetched::Answer {
                status: 302,
                location: None,
            },
            Fetched::TimedOut,
            Fetched::Failed,
        ] {
            assert_eq!(latest_of(&f), None, "{f:?}");
        }
    }

    #[test]
    fn urls_come_from_the_constant() {
        assert_eq!(latest_path(), "/Couiz/rztray/releases/latest");
        assert_eq!(
            release_url(&v("v1.2.3+meta")),
            "https://github.com/Couiz/rztray/releases/tag/v1.2.3"
        );
        assert!(REPO.starts_with(&format!("https://{HOST}/")));
        assert_eq!(
            user_agent(),
            format!("rztray/{}", env!("CARGO_PKG_VERSION"))
        );
    }

    /// Stored settings in memory; refuses writes once `stopped`.
    #[derive(Default)]
    struct Fake {
        values: HashMap<String, String>,
        stopped: bool,
    }

    impl Store for Fake {
        fn get(&self, name: &str) -> Option<String> {
            self.values.get(name).cloned()
        }
        fn set(&mut self, name: &str, value: Option<&str>) -> Result<(), String> {
            if self.stopped {
                return Err("rztray is being removed".into());
            }
            match value {
                Some(v) => self.values.insert(name.into(), v.into()),
                None => self.values.remove(name),
            };
            Ok(())
        }
    }

    #[derive(Default)]
    struct Requests(usize);

    impl Fetcher for Requests {
        fn start(&mut self) {
            self.0 += 1;
        }
    }

    const T0: u64 = 1_800_000_000;

    #[test]
    fn checks_run_at_most_once_a_day() {
        let (mut st, mut f) = (Fake::default(), Requests::default());
        // First run: due.
        assert!(begin(&mut st, T0, false, false, false, &mut f));
        assert_eq!(f.0, 1);
        // Not while one runs, even forced.
        assert!(!begin(&mut st, T0 + 1, true, true, false, &mut f));
        finish(&mut st, T0 + 2, &Fetched::TimedOut);
        // Less than a day later: not due, failed or not.
        assert!(!begin(&mut st, T0 + EVERY - 1, false, false, false, &mut f));
        assert_eq!(f.0, 1);
        // "Check now" ignores the limit.
        assert!(begin(&mut st, T0 + 60, true, false, false, &mut f));
        assert_eq!(f.0, 2);
        // A day after the last attempt: due again.
        assert!(!begin(
            &mut st,
            T0 + 60 + EVERY - 1,
            false,
            false,
            false,
            &mut f
        ));
        assert!(begin(&mut st, T0 + 60 + EVERY, false, false, false, &mut f));
        assert_eq!(f.0, 3);
        // The clock set back before the last attempt: due, and the new
        // attempt is the one counted from then on.
        assert!(begin(&mut st, T0 - 5 * EVERY, false, false, false, &mut f));
        assert_eq!(f.0, 4);
        assert!(!begin(
            &mut st,
            T0 - 5 * EVERY + 10,
            false,
            false,
            false,
            &mut f
        ));
        assert_eq!(Saved::load(&st).tried, Some(T0 - 5 * EVERY));
    }

    #[test]
    fn turned_off_nothing_is_requested() {
        let (mut st, mut f) = (Fake::default(), Requests::default());
        assert!(Saved::load(&st).on, "on by default");
        set_on(&mut st, false).unwrap();
        assert_eq!(st.get(ON_VALUE).as_deref(), Some("0"));
        for forced in [false, true] {
            assert!(!begin(&mut st, T0, forced, false, false, &mut f));
        }
        assert_eq!(f.0, 0);
        assert!(st.get(TRIED_VALUE).is_none());
        assert_eq!(shown(&Saved::load(&st), &v("0.1.0"), false), Shown::Off);
        // Turned off while a request ran: its answer is dropped.
        set_on(&mut st, true).unwrap();
        assert!(st.get(ON_VALUE).is_none(), "the default stores nothing");
        assert!(begin(&mut st, T0, false, false, false, &mut f));
        set_on(&mut st, false).unwrap();
        finish(
            &mut st,
            T0 + 1,
            &redirect(&format!("{REPO}/releases/tag/v9.0.0")),
        );
        assert_eq!(Saved::load(&st).latest, None);
    }

    #[test]
    fn each_answer_shows_what_it_says() {
        let running = v("0.2.0");
        let after = |f: Fetched, stored: Option<&str>| {
            let (mut st, mut req) = (Fake::default(), Requests::default());
            if let Some(l) = stored {
                st.values.insert(LATEST_VALUE.into(), l.into());
                st.values
                    .insert(CHECKED_VALUE.into(), (T0 - EVERY).to_string());
                st.values
                    .insert(TRIED_VALUE.into(), (T0 - EVERY).to_string());
            }
            assert_eq!(shown(&Saved::load(&st), &running, true), Shown::Checking);
            assert!(begin(&mut st, T0, false, false, false, &mut req));
            finish(&mut st, T0 + 3, &f);
            shown(&Saved::load(&st), &running, false)
        };
        let tag = |t: &str| redirect(&format!("{REPO}/releases/tag/{t}"));
        assert_eq!(after(tag("v0.3.0"), None), Shown::Available(v("0.3.0")));
        assert_eq!(after(tag("v0.2.0"), None), Shown::UpToDate(T0 + 3));
        assert_eq!(after(tag("v0.1.9"), None), Shown::UpToDate(T0 + 3));
        // The running version is a pre-release of the latest: older.
        assert_eq!(
            shown(
                &Saved {
                    on: true,
                    tried: Some(T0),
                    checked: Some(T0),
                    latest: Some(v("0.2.0")),
                    installed: None,
                },
                &v("0.2.0-beta.1"),
                false
            ),
            Shown::Available(v("0.2.0"))
        );
        let failed = [
            redirect("https://example.com/Couiz/rztray/releases/tag/v9.0.0"),
            redirect("https://github.com/other/repo/releases/tag/v9.0.0"),
            redirect(&format!("{REPO}/releases")),
            Fetched::Answer {
                status: 200,
                location: None,
            },
            Fetched::Answer {
                status: 404,
                location: None,
            },
            Fetched::TimedOut,
            Fetched::Failed,
        ];
        for f in failed {
            assert_eq!(after(f.clone(), None), Shown::Failed, "{f:?}");
            // A newer version known from before stays offered; nothing
            // newer known: "could not check", not "up to date".
            assert_eq!(
                after(f.clone(), Some("0.9.0")),
                Shown::Available(v("0.9.0"))
            );
            assert_eq!(after(f.clone(), Some("0.2.0")), Shown::Failed, "{f:?}");
            assert_eq!(after(f, Some("garbage")), Shown::Failed);
        }
        // Never checked.
        assert_eq!(
            shown(&Saved::load(&Fake::default()), &running, false),
            Shown::Unknown
        );
        // Updated by hand past what was known: up to date.
        let mut st = Fake::default();
        st.values.insert(LATEST_VALUE.into(), "0.3.0".into());
        st.values.insert(CHECKED_VALUE.into(), T0.to_string());
        st.values.insert(TRIED_VALUE.into(), T0.to_string());
        assert_eq!(
            shown(&Saved::load(&st), &v("0.3.0"), false),
            Shown::UpToDate(T0)
        );
    }

    #[test]
    fn a_failed_attempt_shows_failed_whatever_came_before() {
        let running = v("0.2.0");
        let (mut st, mut f) = (Fake::default(), Requests::default());
        let ok = redirect(&format!("{REPO}/releases/tag/v0.2.0"));
        assert!(begin(&mut st, T0, false, false, false, &mut f));
        finish(&mut st, T0, &ok);
        assert_eq!(
            shown(&Saved::load(&st), &running, false),
            Shown::UpToDate(T0)
        );
        // "Check now" within the same second, and it fails.
        assert!(begin(&mut st, T0, true, false, false, &mut f));
        finish(&mut st, T0, &Fetched::TimedOut);
        assert_eq!(shown(&Saved::load(&st), &running, false), Shown::Failed);
        // An attempt never answered: failed too.
        assert!(begin(&mut st, T0 + 1, true, false, false, &mut f));
        finish(&mut st, T0 + 1, &ok);
        assert!(begin(&mut st, T0 + 1, true, false, false, &mut f));
        assert_eq!(shown(&Saved::load(&st), &running, false), Shown::Failed);
        // Until one succeeds.
        finish(&mut st, T0 + 2, &ok);
        assert_eq!(
            shown(&Saved::load(&st), &running, false),
            Shown::UpToDate(T0 + 2)
        );
        // Absent or malformed values read as unknown.
        for (tried, checked) in [
            (None, None),
            (Some("x"), None),
            (Some(""), Some("-1")),
            (Some("1e9"), Some("soon")),
        ] {
            let mut st = Fake::default();
            for (name, value) in [(TRIED_VALUE, tried), (CHECKED_VALUE, checked)] {
                if let Some(value) = value {
                    st.values.insert(name.into(), value.into());
                }
            }
            let saved = Saved::load(&st);
            assert_eq!((saved.tried, saved.checked), (None, None));
            assert_eq!(shown(&saved, &running, false), Shown::Unknown);
        }
    }

    #[test]
    fn a_check_never_answered_expires() {
        let running = v("0.2.0");
        let (mut st, mut f, mut fl) = (Fake::default(), Requests::default(), Flight::new());
        let tag = |t: &str| redirect(&format!("{REPO}/releases/tag/{t}"));
        let status = |st: &Fake, fl: &mut Flight, ms| {
            let checking = fl.running(ms);
            shown(&Saved::load(st), &running, checking)
        };
        let limit = CHECK_LIMIT_MS;
        assert!(begin(&mut st, T0, false, fl.running(0), false, &mut f));
        let first = fl.start(0);
        assert_eq!(status(&st, &mut fl, limit - 1), Shown::Checking);
        assert!(!begin(
            &mut st,
            T0 + 29,
            true,
            fl.running(limit - 1),
            false,
            &mut f
        ));
        // No answer within the limit: failed, and another check may start.
        assert_eq!(status(&st, &mut fl, limit), Shown::Failed);
        assert!(begin(
            &mut st,
            T0 + 30,
            true,
            fl.running(limit),
            false,
            &mut f
        ));
        let second = fl.start(limit);
        assert_eq!(f.0, 2);
        // The first check's late answer is ignored.
        let late = vec![(first, tag("v9.0.0"))];
        assert_eq!(fl.take(late.clone(), limit + 1), None);
        assert_eq!(status(&st, &mut fl, limit + 1), Shown::Checking);
        // The second's, within the limit, is taken, also beside the late
        // one; once it is, nothing else is.
        let both = vec![(first, tag("v9.0.0")), (second, tag("v0.2.0"))];
        let at = 2 * limit - 1;
        let answer = fl.take(both, at).expect("taken");
        finish(&mut st, T0 + 59, &answer);
        assert_eq!(status(&st, &mut fl, at), Shown::UpToDate(T0 + 59));
        assert_eq!(fl.take(late, at), None);
        assert_eq!(fl.take(vec![(second, tag("v9.0.0"))], at), None);
        assert_eq!(status(&st, &mut fl, at), Shown::UpToDate(T0 + 59));
        // An answer at the limit is too late.
        let third = fl.start(at);
        assert!(fl.running(at + limit - 1));
        assert_eq!(fl.take(vec![(third, tag("v9.0.0"))], at + limit), None);
        // A thread that could not start leaves nothing on its way.
        fl.start(0);
        fl.abandon();
        assert!(!fl.running(0));
    }

    #[test]
    fn no_request_starts_while_a_worker_is_alive() {
        let running = v("0.2.0");
        let ok = redirect(&format!("{REPO}/releases/tag/v0.2.0"));
        let (mut st, mut f, mut fl) = (Fake::default(), Requests::default(), Flight::new());
        assert!(begin(&mut st, T0, false, fl.running(0), false, &mut f));
        let first = fl.start(0);
        // Its check expires; its worker is still blocked.
        let limit = CHECK_LIMIT_MS;
        assert!(!fl.running(limit));
        let before = st.values.clone();
        // An automatic check, due: skipped, no attempt recorded.
        let later = T0 + EVERY;
        assert!(!begin(
            &mut st,
            later,
            false,
            fl.running(limit),
            true,
            &mut f
        ));
        assert_eq!((f.0, &st.values), (1, &before));
        // "Check now": nothing sent, "could not check" at once.
        assert!(!begin(
            &mut st,
            later,
            true,
            fl.running(limit),
            true,
            &mut f
        ));
        assert_eq!(f.0, 1);
        let saved = Saved::load(&st);
        assert_eq!((saved.tried, saved.checked), (Some(later), None));
        assert_eq!(shown(&saved, &running, fl.running(limit)), Shown::Failed);
        // The worker's late answer is still ignored.
        assert_eq!(fl.take(vec![(first, ok.clone())], limit + 1), None);
        // Once it ended, "Check now" starts a request again.
        assert!(begin(
            &mut st,
            later,
            true,
            fl.running(limit),
            false,
            &mut f
        ));
        assert_eq!(f.0, 2);
        let second = fl.start(limit + 2);
        let answer = fl.take(vec![(second, ok)], limit + 3).expect("taken");
        finish(&mut st, later + 1, &answer);
        assert_eq!(
            shown(&Saved::load(&st), &running, false),
            Shown::UpToDate(later + 1)
        );
        // A check on its way still wins over a worker: nothing stored.
        let before = st.values.clone();
        fl.start(limit + 4);
        assert!(!begin(
            &mut st,
            later + 2,
            true,
            fl.running(limit + 5),
            true,
            &mut f
        ));
        assert_eq!((f.0, &st.values), (2, &before));
    }

    #[test]
    fn the_worker_flag_is_cleared_when_the_worker_ends() {
        static SLOT: WorkerSlot = WorkerSlot::new();
        assert!(!SLOT.alive());
        let alive = SLOT.claim().expect("free");
        assert!(SLOT.alive());
        assert!(SLOT.claim().is_none());
        // Ends normally.
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            let _alive = alive;
            wait.recv().unwrap();
        });
        assert!(SLOT.alive());
        go.send(()).unwrap();
        worker.join().unwrap();
        assert!(!SLOT.alive());
        // Ends with a panic.
        let alive = SLOT.claim().expect("free again");
        let worker = std::thread::spawn(move || {
            let _alive = alive;
            panic!("the worker panics");
        });
        assert!(worker.join().is_err());
        assert!(!SLOT.alive());
        // Never runs (as when spawning fails): dropped with its closure.
        let alive = SLOT.claim().expect("free again");
        let closure = move || drop(alive);
        assert!(SLOT.alive());
        drop(closure);
        assert!(!SLOT.alive());
    }

    #[test]
    fn nothing_is_requested_or_stored_once_saving_stopped() {
        // Removal began before the check: no request.
        let (mut st, mut f) = (Fake::default(), Requests::default());
        st.stopped = true;
        assert!(!begin(&mut st, T0, true, false, false, &mut f));
        assert_eq!(f.0, 0);
        // Began during the request: its answer writes nothing.
        let (mut st, mut f) = (Fake::default(), Requests::default());
        assert!(begin(&mut st, T0, false, false, false, &mut f));
        st.stopped = true;
        finish(
            &mut st,
            T0 + 1,
            &redirect(&format!("{REPO}/releases/tag/v9.0.0")),
        );
        assert_eq!(st.values.keys().collect::<Vec<_>>(), [TRIED_VALUE]);
    }

    #[test]
    fn an_answer_after_the_ending_began_is_dropped() {
        // The tray window drops it before `finish` sees it.
        struct Ending;
        impl crate::ending::Host for Ending {
            fn stop_work(&mut self) -> bool {
                true
            }
            fn exiting_since(&self) -> Option<u32> {
                Some(0)
            }
            fn now(&self) -> u32 {
                0
            }
            fn writes_pending(&self) -> usize {
                0
            }
            fn committing(&self) -> bool {
                false
            }
            fn seal(&mut self) {}
            fn report_broken(&mut self, _: bool) {}
            fn exit_timer(&mut self, _: bool) {}
            fn begin_removal(&mut self) {}
            fn take_confirmation(&mut self) -> bool {
                false
            }
            fn take_removal(&mut self) -> bool {
                false
            }
            fn remove(&mut self, _: bool) {}
            fn destroy(&mut self) {}
            fn sleep(&mut self, _: Duration) {}
        }
        assert!(!crate::ending::admits(
            crate::ending::WM_UPDATE_CHECKED,
            &Ending
        ));
    }

    #[test]
    fn the_demo_shows_a_sample() {
        assert_eq!(demo_shown(true), Shown::Available(v(DEMO_VERSION)));
        assert_eq!(demo_shown(false), Shown::Off);
    }

    #[test]
    fn dates() {
        assert_eq!(utc_date(0), (1970, 1, 1));
        assert_eq!(utc_date(951_782_400), (2000, 2, 29));
        assert_eq!(utc_date(1_794_355_200), (2026, 11, 11));
        assert_eq!(iso_date(2026, 1, 5), "2026-01-05");
    }
}
