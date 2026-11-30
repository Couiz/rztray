//! Installing a release, as one plain sequence over a [`Downloader`] and an
//! [`Fs`], tested on any host with fakes of both:
//!
//! 1. Which exes: `rztray.exe` in the folder of the running exe (it must
//!    be a regular file there), and `rzctl.exe` only if one is installed
//!    beside it.
//! 2. Leftover `.new` files of an earlier attempt are removed.
//! 3. The release's `SHA256SUMS` is fetched and must give a digest for
//!    every exe to fetch ([`super::sums`]).
//! 4. Each exe is fetched to `X.exe.new`, created new beside it, and its
//!    digest compared with the sums'.
//! 5. Once every exe is down and right, each `.new` is read back from
//!    disk and its digest compared again: the first one waited, closed,
//!    while the others came down.
//! 6. Only then are they swapped in ([`super::swap`]), all or nothing.
//!
//! Every URL is built from [`REPO`], the parsed version and a fixed asset
//! name ([`asset_path`]). Any failure before the swap, and a swap that was
//! rolled back, leaves the installed exes as they were and removes the
//! `.new` files made, as far as it can: removal is best effort, and the
//! failure ([`Failed`]) names any that stayed. Success means the exes on
//! disk are the release's: the running rztray is still the old one, as
//! `rztray.exe.old`, until it restarts (not done here).

use std::path::{Path, PathBuf};

use super::installer::Outcome;
use super::sha256::Digest;
use super::sums::{self, SumsError, MAX_SUMS};
use super::swap::{self, beside, Fs, Kind, Swapped, RZCTL, RZTRAY};
use super::{Version, Why, REPO};

/// More is not one of ours: the exes are about 2 MB each.
pub const MAX_EXE: u64 = 32 * 1024 * 1024;

/// A release's files, by their fixed names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asset {
    Sums,
    Rztray,
    Rzctl,
}

impl Asset {
    pub fn name(self) -> &'static str {
        match self {
            Asset::Sums => "SHA256SUMS",
            Asset::Rztray => RZTRAY,
            Asset::Rzctl => RZCTL,
        }
    }

    /// The largest download accepted.
    pub fn max(self) -> u64 {
        match self {
            Asset::Sums => MAX_SUMS as u64,
            Asset::Rztray | Asset::Rzctl => MAX_EXE,
        }
    }
}

/// The asset's path on [`super::HOST`]:
/// `<REPO path>/releases/download/vX.Y.Z/<name>`.
pub fn asset_path(v: &Version, a: Asset) -> String {
    let repo = REPO.strip_prefix("https://github.com").unwrap_or(REPO);
    format!("{repo}/releases/download/v{v}/{}", a.name())
}

/// Where a redirect sends a download: the host to ask next, over HTTPS on
/// its usual port, and the path with its query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redirect {
    pub host: String,
    pub path: String,
}

/// Whether a download may be asked of `host`: [`super::HOST`], or a host
/// under `githubusercontent.com`, where GitHub serves release files from
/// (`release-assets.githubusercontent.com` today,
/// `objects.githubusercontent.com` before it). In lower case, as plain
/// labels: no port, no user, no address in brackets.
fn asset_host(host: &str) -> bool {
    let label = |l: &str| {
        !l.is_empty()
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    host.split('.').all(label) && (host == super::HOST || host.ends_with(".githubusercontent.com"))
}

/// Where the `Location` that `from` answered with leads, when a download
/// may follow it: an `https://` URL on a host [`asset_host`] accepts (port
/// 443 or none), or a path on `from` itself. Anything else is `None`:
/// plain http, another host or port, a user in the URL, a path relative to
/// the current one, a character outside printable ASCII. A fragment is
/// dropped; it is never sent.
pub fn redirect(from: &str, location: &str) -> Option<Redirect> {
    let location = location.split('#').next().unwrap_or("");
    if !location.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    if location.starts_with('/') {
        // `//host/...` names another host without a scheme.
        return (!location.starts_with("//")).then(|| Redirect {
            host: from.to_string(),
            path: location.to_string(),
        });
    }
    const SCHEME: &str = "https://";
    let scheme = location.get(..SCHEME.len())?;
    if !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let rest = &location[SCHEME.len()..];
    let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .to_ascii_lowercase();
    asset_host(&host).then(|| Redirect {
        host,
        path: if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        },
    })
}

/// A file downloaded: its length and SHA-256, as streamed to disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloaded {
    pub bytes: u64,
    pub sha256: Digest,
}

/// Why a download failed. What it wrote is removed, best effort: see
/// [`Failed::left`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// 404 (or 410): the release has no such file.
    NotFound,
    /// Another final status than 200, a redirect not followed
    /// ([`redirect`] refused where it led) included.
    Status(u16),
    /// Longer than allowed, announced or received.
    TooLarge,
    /// The body ended before its `Content-Length`.
    Short,
    /// No answer, or no more of it, within the timeouts.
    TimedOut,
    /// No connection, TLS refused, too many redirects, a broken transfer.
    Network,
    /// The destination could not be created (it exists) or written.
    File(std::io::ErrorKind),
    /// Not one of the release's assets: the downloader asks for nothing
    /// else (`platform::http::Release`).
    Refused,
}

/// Downloads an asset, given its path on [`super::HOST`].
pub trait Downloader {
    /// Into memory, at most `max` bytes.
    fn bytes(&mut self, path: &str, max: u64) -> Result<Vec<u8>, DownloadError>;
    /// To `dest`, created new (never over an existing file), at most `max`
    /// bytes. After a failure, `dest` is removed if this made it; when
    /// that removal fails, [`Failed::left`] names it.
    fn file(
        &mut self,
        path: &str,
        dest: &Path,
        max: u64,
    ) -> Result<Downloaded, Failed<DownloadError>>;
}

/// A failure, and the files it made that its clean-up could not remove
/// (removal is best effort; the next start's clean-up tries them again).
/// `left` is empty when nothing stayed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed<E> {
    pub error: E,
    pub left: Vec<PathBuf>,
}

impl From<DownloadError> for Failed<DownloadError> {
    fn from(error: DownloadError) -> Self {
        Failed {
            error,
            left: Vec::new(),
        }
    }
}

impl From<Failure> for Failed<Failure> {
    fn from(error: Failure) -> Self {
        Failed {
            error,
            left: Vec::new(),
        }
    }
}

/// Why an install failed. Unless the swap broke ([`Swapped::Broken`]),
/// the installed exes are as they were. The `.new` files are removed,
/// best effort: [`install`] names those that stayed in [`Failed::left`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// `rztray.exe` is not a regular file beside the running exe.
    NotInstalled,
    /// A leftover `.new` could not be removed.
    Leftover(Asset),
    Download(Asset, DownloadError),
    /// The sums were refused or lack the asset.
    Sums(Asset, SumsError),
    /// The asset's digest is not the one in the sums: as downloaded, or
    /// as its `.new` is on disk just before the swap.
    Mismatch(Asset),
    /// The swap was refused, rolled back or broken: see its steps.
    Swap(Swapped),
    /// rztray began to end before the swap: nothing renamed.
    Stopped,
}

/// The exes to update in `dir`, rztray first.
fn targets(fs: &impl Fs, dir: &Path) -> Result<Vec<Asset>, Failure> {
    if fs.kind(&dir.join(RZTRAY)) != Kind::File {
        return Err(Failure::NotInstalled);
    }
    let mut t = vec![Asset::Rztray];
    if fs.kind(&dir.join(RZCTL)) == Kind::File {
        t.push(Asset::Rzctl);
    }
    Ok(t)
}

/// Removes the `.new` files of `assets`; returns those that stay. A file
/// that is gone when the removal fails (someone else removed it in
/// between) does not stay.
fn remove_new(fs: &mut impl Fs, dir: &Path, assets: &[Asset]) -> Vec<(Asset, PathBuf)> {
    let mut left = Vec::new();
    for &a in assets {
        let p = beside(dir, a.name(), ".new");
        if fs.kind(&p) != Kind::Missing
            && fs.remove_file(&p).is_err()
            && fs.kind(&p) != Kind::Missing
        {
            left.push((a, p));
        }
    }
    left
}

/// [`install_with`], always allowed to swap.
#[cfg(test)]
pub fn install(
    v: &Version,
    dir: &Path,
    fetcher: &mut impl Downloader,
    fs: &mut impl Fs,
) -> Result<Vec<Asset>, Failed<Failure>> {
    install_with(v, dir, fetcher, fs, |s| Some(s()))
}

/// Installs release `v` into `dir`, the running exe's folder. Returns the
/// exes replaced, or the failure with the `.new` files left. `commit`
/// runs the swap it is given (the renames and their roll-back) unless
/// rztray is ending, `None` then ([`super::installer::Commits`]): nothing
/// is renamed and the `.new` files are removed.
pub fn install_with(
    v: &Version,
    dir: &Path,
    fetcher: &mut impl Downloader,
    fs: &mut impl Fs,
    mut commit: impl FnMut(&mut dyn FnMut() -> Swapped) -> Option<Swapped>,
) -> Result<Vec<Asset>, Failed<Failure>> {
    let targets = targets(fs, dir)?;
    let left = remove_new(fs, dir, &targets);
    if let Some(&(first, _)) = left.first() {
        return Err(Failed {
            error: Failure::Leftover(first),
            left: left.into_iter().map(|(_, p)| p).collect(),
        });
    }
    let result = fetch_all(v, dir, &targets, fetcher).and_then(|wanted| {
        still_right(fs, dir, &wanted)?;
        let names: Vec<&str> = targets.iter().map(|a| a.name()).collect();
        match commit(&mut || swap::swap(fs, dir, &names)) {
            Some(Swapped::Done(_)) => Ok(targets.clone()),
            Some(other) => Err(Failure::Swap(other)),
            None => Err(Failure::Stopped),
        }
    });
    result.map_err(|error| {
        // `.new` names only ever hold downloaded copies: a rolled-back or
        // broken swap puts an installed exe back under its own name or
        // `.old`, never `.new`. A download that could not remove its own
        // file is retried here too.
        let left = remove_new(fs, dir, &targets);
        Failed {
            error,
            left: left.into_iter().map(|(_, p)| p).collect(),
        }
    })
}

/// What [`install`]'s result says, in the status's words; `folder` is
/// the folder as the messages name it.
pub fn outcome_of(r: &Result<Vec<Asset>, Failed<Failure>>, folder: &str) -> Outcome {
    let Err(f) = r else {
        return Outcome::Done;
    };
    let why = match &f.error {
        Failure::Download(_, DownloadError::NotFound) => Why::NotFound,
        Failure::Download(_, DownloadError::File(_))
        | Failure::NotInstalled
        | Failure::Leftover(_)
        | Failure::Swap(Swapped::Refused(_) | Swapped::RolledBack(_) | Swapped::Done(_)) => {
            Why::Folder(folder.to_string())
        }
        Failure::Download(..) => Why::Download,
        Failure::Sums(..) | Failure::Mismatch(_) => Why::Checksum,
        Failure::Swap(Swapped::Broken(_)) => Why::Broken(folder.to_string()),
        // Did not finish; never shown: the ending drops the outcome.
        Failure::Stopped => Why::TimedOut,
    };
    Outcome::Failed {
        why,
        left: f.left.iter().map(|p| p.display().to_string()).collect(),
    }
}

/// Step 5: every `.new`, as it is on disk now, still has the digest the
/// sums give. A download is hashed as it is written and its file closed;
/// the renames come later, by name, after the other downloads. A `.new`
/// that changed in between, or cannot be read, is not swapped in.
fn still_right(fs: &impl Fs, dir: &Path, wanted: &[(Asset, Digest)]) -> Result<(), Failure> {
    for (a, want) in wanted {
        let on_disk = fs.sha256(&beside(dir, a.name(), ".new"));
        if on_disk.ok().as_ref() != Some(want) {
            return Err(Failure::Mismatch(*a));
        }
    }
    Ok(())
}

/// Steps 3 and 4: the sums, then each exe to `.new`, checked. Returns the
/// digest each exe must have.
fn fetch_all(
    v: &Version,
    dir: &Path,
    targets: &[Asset],
    fetcher: &mut impl Downloader,
) -> Result<Vec<(Asset, Digest)>, Failure> {
    let sums = fetcher
        .bytes(&asset_path(v, Asset::Sums), Asset::Sums.max())
        .map_err(|e| Failure::Download(Asset::Sums, e))?;
    let mut wanted = Vec::new();
    for &a in targets {
        let d = sums::digest_of(&sums, a.name()).map_err(|e| Failure::Sums(a, e))?;
        wanted.push((a, d));
    }
    for &(a, want) in &wanted {
        let dest = beside(dir, a.name(), ".new");
        let got = fetcher
            .file(&asset_path(v, a), &dest, a.max())
            .map_err(|e| Failure::Download(a, e.error))?;
        if got.sha256 != want {
            return Err(Failure::Mismatch(a));
        }
    }
    Ok(wanted)
}

#[cfg(test)]
mod tests {
    use super::super::parse_version;
    use super::super::sha256::{digest, hex};
    use super::super::swap::faulty::{rename, Faulty};
    use super::super::swap::{RealFs, TempDir};
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;

    /// A release served from memory; records what was asked.
    #[derive(Default)]
    struct Fake {
        files: HashMap<String, Vec<u8>>,
        asked: Vec<String>,
    }

    impl Fake {
        /// Release 1.2.3 with these exes, and sums for them.
        fn release(exes: &[(Asset, &str)]) -> Fake {
            let mut f = Fake::default();
            let mut sums = String::new();
            for &(a, body) in exes {
                sums.push_str(&format!(
                    "{}  {}\n",
                    hex(&digest(body.as_bytes())),
                    a.name()
                ));
                f.put(a, body.as_bytes());
            }
            f.put(Asset::Sums, sums.as_bytes());
            f
        }

        fn put(&mut self, a: Asset, body: &[u8]) {
            self.files.insert(asset_path(&v(), a), body.to_vec());
        }
    }

    impl Downloader for Fake {
        fn bytes(&mut self, path: &str, max: u64) -> Result<Vec<u8>, DownloadError> {
            self.asked.push(path.into());
            let body = self.files.get(path).ok_or(DownloadError::NotFound)?;
            if body.len() as u64 > max {
                return Err(DownloadError::TooLarge);
            }
            Ok(body.clone())
        }

        fn file(
            &mut self,
            path: &str,
            dest: &Path,
            max: u64,
        ) -> Result<Downloaded, Failed<DownloadError>> {
            let body = self.bytes(path, max)?;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dest)
                .map_err(|e| DownloadError::File(e.kind()))?;
            f.write_all(&body)
                .map_err(|e| DownloadError::File(e.kind()))?;
            Ok(Downloaded {
                bytes: body.len() as u64,
                sha256: digest(&body),
            })
        }
    }

    fn v() -> Version {
        parse_version("1.2.3").unwrap()
    }

    fn installed(both: bool) -> TempDir {
        let d = TempDir::new("install");
        d.write("rztray.exe", "tray 1");
        if both {
            d.write("rzctl.exe", "ctl 1");
        }
        d
    }

    fn path(a: Asset) -> String {
        asset_path(&v(), a)
    }

    #[test]
    fn asset_urls_come_from_the_repository_and_the_version() {
        assert_eq!(
            path(Asset::Sums),
            "/Couiz/rztray/releases/download/v1.2.3/SHA256SUMS"
        );
        assert_eq!(
            format!("https://{}{}", super::super::HOST, path(Asset::Rztray)),
            format!("{REPO}/releases/download/v1.2.3/rztray.exe")
        );
        assert_eq!(
            asset_path(&parse_version("v0.2.0-pre.1").unwrap(), Asset::Rzctl),
            "/Couiz/rztray/releases/download/v0.2.0-pre.1/rzctl.exe"
        );
        assert_eq!(Asset::Sums.max(), MAX_SUMS as u64);
        assert_eq!(Asset::Rztray.max(), MAX_EXE);
    }

    #[test]
    fn a_redirect_is_followed_only_to_github() {
        let to = |host: &str, path: &str| {
            Some(Redirect {
                host: host.into(),
                path: path.into(),
            })
        };
        let from = super::super::HOST;
        // What GitHub answers a release asset with, shortened.
        assert_eq!(
            redirect(
                from,
                "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sp=r&sig=a%2Bb%3D&response-content-disposition=attachment%3B%20filename%3Drztray.exe"
            ),
            to(
                "release-assets.githubusercontent.com",
                "/github-production-release-asset/1/2?sp=r&sig=a%2Bb%3D&response-content-disposition=attachment%3B%20filename%3Drztray.exe"
            )
        );
        assert_eq!(
            redirect(from, "https://objects.githubusercontent.com/a"),
            to("objects.githubusercontent.com", "/a")
        );
        assert_eq!(
            redirect(from, "HTTPS://GitHub.com:443/Couiz/rztray/x#top"),
            to("github.com", "/Couiz/rztray/x")
        );
        assert_eq!(
            redirect(from, "https://github.com?x=1"),
            to("github.com", "/?x=1")
        );
        assert_eq!(redirect(from, "https://github.com"), to("github.com", "/"));
        // A path on the host that answered.
        assert_eq!(
            redirect("objects.githubusercontent.com", "/b?c=d"),
            to("objects.githubusercontent.com", "/b?c=d")
        );
        for refused in [
            "",
            "#x",
            "x",
            "../x",
            "//evil.example/x",
            "http://github.com/x",
            "ftp://github.com/x",
            "https:/github.com/x",
            "https:///x",
            "https://evil.example/x",
            "https://github.com.evil.example/x",
            "https://evilgithub.com/x",
            "https://www.github.com/x",
            "https://githubusercontent.com/x",
            "https://.githubusercontent.com/x",
            "https://a..githubusercontent.com/x",
            "https://evilgithubusercontent.com/x",
            "https://x.githubusercontent.com.evil.example/x",
            "https://github.com:8443/x",
            "https://github.com:/x",
            "https://github.com@evil.example/x",
            "https://evil.example@github.com/x",
            "https://user:pw@github.com/x",
            "https://evil.example\\@github.com/x",
            "https://github.com\\evil.example/x",
            "https://github.com%2eevil.example/x",
            "https://[::1]/x",
            "https://140.82.121.3/x",
            "https://github.com/a b",
            "https://github.com/a\r\nHost: evil.example",
            "https://github.com/\u{17c}",
            "https://xn--githb-0ra.com/x",
            "https://g\u{131}thub.com/x",
        ] {
            assert_eq!(redirect(from, refused), None, "{refused:?}");
        }
    }

    #[test]
    fn success_fetches_sums_first_then_swaps_both() {
        let d = installed(true);
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        let r = install(&v(), &d.0, &mut f, &mut RealFs);
        assert_eq!(r, Ok(vec![Asset::Rztray, Asset::Rzctl]));
        assert_eq!(
            f.asked,
            [path(Asset::Sums), path(Asset::Rztray), path(Asset::Rzctl)]
        );
        assert_eq!(
            d.names(),
            ["rzctl.exe", "rzctl.exe.old", "rztray.exe", "rztray.exe.old"]
        );
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 2"));
    }

    #[test]
    fn rzctl_absent_is_not_fetched() {
        let d = installed(false);
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Ok(vec![Asset::Rztray])
        );
        assert_eq!(f.asked, [path(Asset::Sums), path(Asset::Rztray)]);
        assert_eq!(d.names(), ["rztray.exe", "rztray.exe.old"]);
        // Not a file: left alone, not fetched.
        let d = installed(false);
        std::fs::create_dir(d.0.join("rzctl.exe")).unwrap();
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Ok(vec![Asset::Rztray])
        );
    }

    #[test]
    fn no_rztray_beside_is_refused_before_fetching() {
        let d = TempDir::new("install");
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2")]);
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Err(Failure::NotInstalled.into())
        );
        assert!(f.asked.is_empty());
    }

    /// The folder as installed, no `.new` left.
    fn as_before(d: &TempDir) {
        assert_eq!(d.names(), ["rzctl.exe", "rztray.exe"]);
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 1"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 1"));
    }

    #[test]
    fn once_rztray_is_ending_nothing_is_swapped() {
        use super::super::installer::Commits;
        use crate::devices::Gate;
        use std::sync::Mutex;
        let commits = || Commits {
            gate: Box::leak(Box::new(Gate::new())),
            broken: Box::leak(Box::new(Mutex::new(None))),
        };
        let release = || Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        // The ending began while downloading: no rename, `.new` removed.
        let c = commits();
        c.gate.close();
        let d = installed(true);
        let mut f = release();
        assert_eq!(
            install_with(&v(), &d.0, &mut f, &mut RealFs, |s| c.commit(&v(), "F", s)),
            Err(Failure::Stopped.into())
        );
        assert_eq!(f.asked.len(), 3, "downloaded, then stopped");
        as_before(&d);
        assert_eq!(c.gate.pending(), 0);
        assert_eq!(
            outcome_of(&Err(Failure::Stopped.into()), "F"),
            Outcome::Failed {
                why: Why::TimedOut,
                left: vec![]
            }
        );
        // Running: the swap runs inside the guard, which goes after it.
        let c = commits();
        let d = installed(true);
        let mut inside = 0;
        let r = install_with(&v(), &d.0, &mut release(), &mut RealFs, |s| {
            c.commit(&v(), "F", &mut || {
                inside = c.gate.pending();
                s()
            })
        });
        assert_eq!(r, Ok(vec![Asset::Rztray, Asset::Rzctl]));
        assert_eq!((inside, c.gate.pending()), (1, 0));
        assert_eq!(c.take_broken(), None);
    }

    #[test]
    fn a_digest_mismatch_swaps_nothing() {
        let d = installed(true);
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        f.put(Asset::Rzctl, b"ctl 2, altered");
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Err(Failure::Mismatch(Asset::Rzctl).into())
        );
        as_before(&d);
    }

    /// A release whose `rztray.exe.new` is changed on disk (`Some`: what
    /// is written over it; `None`: removed) while rzctl comes down.
    struct Altering<'a>(Fake, &'a Path, Option<&'static str>);

    impl Downloader for Altering<'_> {
        fn bytes(&mut self, path: &str, max: u64) -> Result<Vec<u8>, DownloadError> {
            self.0.bytes(path, max)
        }

        fn file(
            &mut self,
            path: &str,
            dest: &Path,
            max: u64,
        ) -> Result<Downloaded, Failed<DownloadError>> {
            let r = self.0.file(path, dest, max);
            if path == super::asset_path(&v(), Asset::Rzctl) {
                let first = self.1.join("rztray.exe.new");
                match self.2 {
                    Some(body) => std::fs::write(first, body).unwrap(),
                    None => std::fs::remove_file(first).unwrap(),
                }
            }
            r
        }
    }

    #[test]
    fn a_new_file_changed_before_the_swap_is_not_swapped_in() {
        for change in [Some("tray 2, altered"), Some(""), None] {
            let d = installed(true);
            let release = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
            let mut f = Altering(release, &d.0, change);
            let r = install(&v(), &d.0, &mut f, &mut RealFs);
            assert_eq!(
                r,
                Err(Failure::Mismatch(Asset::Rztray).into()),
                "{change:?}"
            );
            assert_eq!(
                outcome_of(&r, "F"),
                Outcome::Failed {
                    why: Why::Checksum,
                    left: vec![]
                }
            );
            as_before(&d);
        }
    }

    #[test]
    fn missing_assets_fail_before_any_swap() {
        for missing in [Asset::Sums, Asset::Rztray, Asset::Rzctl] {
            let d = installed(true);
            let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
            f.files.remove(&path(missing));
            assert_eq!(
                install(&v(), &d.0, &mut f, &mut RealFs),
                Err(Failure::Download(missing, DownloadError::NotFound).into()),
            );
            as_before(&d);
        }
    }

    #[test]
    fn sums_without_the_name_or_refused_fetch_no_exe() {
        let d = installed(true);
        // rzctl is installed but the release's sums do not name it.
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2")]);
        f.put(Asset::Rzctl, b"ctl 2");
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Err(Failure::Sums(Asset::Rzctl, SumsError::Missing).into())
        );
        assert_eq!(f.asked, [path(Asset::Sums)]);
        as_before(&d);
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        f.put(Asset::Sums, b"not sums\n");
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Err(Failure::Sums(Asset::Rztray, SumsError::BadLine(1)).into())
        );
        assert_eq!(f.asked, [path(Asset::Sums)]);
        as_before(&d);
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        f.put(Asset::Sums, &vec![b'0'; MAX_SUMS + 1]);
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Err(Failure::Download(Asset::Sums, DownloadError::TooLarge).into())
        );
        as_before(&d);
    }

    #[test]
    fn leftover_new_files_are_replaced() {
        let d = installed(true);
        d.write("rztray.exe.new", "half of an earlier try");
        d.write("rzctl.exe.new", "half of an earlier try");
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        assert!(install(&v(), &d.0, &mut f, &mut RealFs).is_ok());
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
        // One that cannot be removed stops the install before fetching.
        let d = installed(true);
        d.write("rzctl.exe.new", "x");
        let mut fs = Faulty {
            fail: vec![swap::faulty::Op::Remove("rzctl.exe.new".into())],
            ..Faulty::default()
        };
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut fs),
            Err(Failed {
                error: Failure::Leftover(Asset::Rzctl),
                left: vec![d.0.join("rzctl.exe.new")],
            })
        );
        assert!(f.asked.is_empty());
    }

    #[test]
    fn a_failed_swap_is_rolled_back_and_the_new_files_removed() {
        let d = installed(true);
        let mut fs = Faulty {
            fail: vec![rename("rztray.exe.new", "rztray.exe")],
            ..Faulty::default()
        };
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        let r = install(&v(), &d.0, &mut f, &mut fs);
        assert!(
            matches!(&r, Err(Failed { error: Failure::Swap(Swapped::RolledBack(_)), left }) if left.is_empty()),
            "{r:?}"
        );
        as_before(&d);
    }

    #[test]
    fn a_download_that_fails_half_way_leaves_nothing() {
        struct Broken(Fake);
        impl Downloader for Broken {
            fn bytes(&mut self, path: &str, max: u64) -> Result<Vec<u8>, DownloadError> {
                self.0.bytes(path, max)
            }
            fn file(
                &mut self,
                path: &str,
                dest: &Path,
                max: u64,
            ) -> Result<Downloaded, Failed<DownloadError>> {
                if path.ends_with(RZCTL) {
                    // As the real one: nothing left behind.
                    return Err(DownloadError::Short.into());
                }
                self.0.file(path, dest, max)
            }
        }
        let d = installed(true);
        let mut f = Broken(Fake::release(&[
            (Asset::Rztray, "tray 2"),
            (Asset::Rzctl, "ctl 2"),
        ]));
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut RealFs),
            Err(Failure::Download(Asset::Rzctl, DownloadError::Short).into())
        );
        // rztray.exe.new, downloaded before, is removed too.
        as_before(&d);
    }

    #[test]
    fn each_failure_says_why_in_few_words() {
        let f = |error: Failure| -> Result<Vec<Asset>, Failed<Failure>> { Err(error.into()) };
        let o = |r| outcome_of(&r, "F");
        let why = |w| Outcome::Failed {
            why: w,
            left: vec![],
        };
        assert_eq!(o(Ok(vec![Asset::Rztray])), Outcome::Done);
        assert_eq!(
            o(f(Failure::Download(Asset::Sums, DownloadError::NotFound))),
            why(Why::NotFound)
        );
        for e in [
            DownloadError::Status(500),
            DownloadError::TooLarge,
            DownloadError::Short,
            DownloadError::TimedOut,
            DownloadError::Network,
            DownloadError::Refused,
        ] {
            assert_eq!(
                o(f(Failure::Download(Asset::Rztray, e.clone()))),
                why(Why::Download),
                "{e:?}"
            );
        }
        let folder = why(Why::Folder("F".into()));
        for e in [
            Failure::Download(
                Asset::Rztray,
                DownloadError::File(std::io::ErrorKind::PermissionDenied),
            ),
            Failure::NotInstalled,
            Failure::Leftover(Asset::Rzctl),
            Failure::Swap(Swapped::RolledBack(vec![])),
            Failure::Swap(Swapped::Refused(swap::Refusal::BadSet)),
        ] {
            assert_eq!(o(f(e.clone())), folder, "{e:?}");
        }
        assert_eq!(o(f(Failure::Mismatch(Asset::Rzctl))), why(Why::Checksum));
        assert_eq!(
            o(f(Failure::Sums(Asset::Rztray, SumsError::Missing))),
            why(Why::Checksum)
        );
        assert_eq!(
            o(f(Failure::Swap(Swapped::Broken(vec![])))),
            why(Why::Broken("F".into()))
        );
        let left = Err(Failed {
            error: Failure::Mismatch(Asset::Rztray),
            left: vec![PathBuf::from("F").join("rztray.exe.new")],
        });
        assert_eq!(
            outcome_of(&left, "F"),
            Outcome::Failed {
                why: Why::Checksum,
                left: vec![PathBuf::from("F")
                    .join("rztray.exe.new")
                    .display()
                    .to_string()],
            }
        );
    }

    #[test]
    fn a_new_file_that_cannot_be_removed_is_named() {
        // A digest mismatch: rzctl.exe.new is rejected, its removal fails.
        let d = installed(true);
        let mut fs = Faulty {
            fail: vec![swap::faulty::Op::Remove("rzctl.exe.new".into())],
            ..Faulty::default()
        };
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        f.put(Asset::Rzctl, b"ctl 2, altered");
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut fs),
            Err(Failed {
                error: Failure::Mismatch(Asset::Rzctl),
                left: vec![d.0.join("rzctl.exe.new")],
            })
        );
        // The other one is removed, the installed exes untouched.
        assert_eq!(d.names(), ["rzctl.exe", "rzctl.exe.new", "rztray.exe"]);
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 1"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 1"));
        // Both stay: both named, in order.
        let d = installed(true);
        let mut fs = Faulty {
            fail: vec![
                swap::faulty::Op::Remove("rztray.exe.new".into()),
                swap::faulty::Op::Remove("rzctl.exe.new".into()),
            ],
            ..Faulty::default()
        };
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        f.put(Asset::Rzctl, b"ctl 2, altered");
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut fs).map_err(|e| e.left),
            Err(vec![d.0.join("rztray.exe.new"), d.0.join("rzctl.exe.new")])
        );
    }

    /// A `.new` file that someone else removes just before this removal:
    /// the removal fails, but the file is gone, so it is not named and a
    /// stale one does not stop the install.
    #[test]
    fn a_new_file_removed_by_someone_else_is_not_left() {
        /// [`RealFs`], except that removing a `.new` file finds it gone:
        /// the file is removed and the removal still reports not found.
        struct Raced;
        impl Fs for Raced {
            fn kind(&self, p: &Path) -> Kind {
                swap::RealFs.kind(p)
            }
            fn sha256(&self, p: &Path) -> std::io::Result<Digest> {
                swap::RealFs.sha256(p)
            }
            fn rename(&mut self, from: &Path, to: &Path) -> std::io::Result<()> {
                swap::RealFs.rename(from, to)
            }
            fn remove_file(&mut self, p: &Path) -> std::io::Result<()> {
                swap::RealFs.remove_file(p)?;
                if p.extension().is_some_and(|e| e == "new") {
                    return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
                }
                Ok(())
            }
        }
        // After a digest mismatch: both `.new` files are gone, none named.
        let d = installed(true);
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        f.put(Asset::Rzctl, b"ctl 2, altered");
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut Raced),
            Err(Failed {
                error: Failure::Mismatch(Asset::Rzctl),
                left: vec![],
            })
        );
        assert_eq!(d.names(), ["rzctl.exe", "rztray.exe"]);
        // Before the install: a stale `.new` that goes the same way does
        // not make it a `Leftover`; the install goes through.
        let d = installed(false);
        d.write("rztray.exe.new", "stale");
        let mut f = Fake::release(&[(Asset::Rztray, "tray 2")]);
        assert_eq!(
            install(&v(), &d.0, &mut f, &mut Raced),
            Ok(vec![Asset::Rztray])
        );
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
    }

    #[test]
    fn a_download_that_left_its_file_is_cleaned_up_or_named() {
        /// Writes part of rzctl.exe.new, fails, and cannot remove it.
        struct Leaves(Fake);
        impl Downloader for Leaves {
            fn bytes(&mut self, path: &str, max: u64) -> Result<Vec<u8>, DownloadError> {
                self.0.bytes(path, max)
            }
            fn file(
                &mut self,
                path: &str,
                dest: &Path,
                max: u64,
            ) -> Result<Downloaded, Failed<DownloadError>> {
                if path.ends_with(RZCTL) {
                    std::fs::write(dest, "half").unwrap();
                    return Err(Failed {
                        error: DownloadError::Short,
                        left: vec![dest.to_path_buf()],
                    });
                }
                self.0.file(path, dest, max)
            }
        }
        let release = || Fake::release(&[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")]);
        // The install's own clean-up removes it.
        let d = installed(true);
        assert_eq!(
            install(&v(), &d.0, &mut Leaves(release()), &mut RealFs),
            Err(Failure::Download(Asset::Rzctl, DownloadError::Short).into())
        );
        as_before(&d);
        // Unless that fails too: then it is named.
        let d = installed(true);
        let mut fs = Faulty {
            fail: vec![swap::faulty::Op::Remove("rzctl.exe.new".into())],
            ..Faulty::default()
        };
        assert_eq!(
            install(&v(), &d.0, &mut Leaves(release()), &mut fs),
            Err(Failed {
                error: Failure::Download(Asset::Rzctl, DownloadError::Short),
                left: vec![d.0.join("rzctl.exe.new")],
            })
        );
        assert_eq!(d.read("rzctl.exe.new").as_deref(), Some("half"));
    }
}
