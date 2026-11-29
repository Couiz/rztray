//! Untested devices (docs/devices.md, "Untested devices"): on Power & device a
//! Save diagnostics button that writes the report `rzctl dump` prints for
//! the device to a file the user picks. The report only reads: rzproto
//! puts its sessions in read-only mode.
//!
//! Like all work on a device, it is bound to the link generation the
//! pane had when it was asked for (see the module `devices`' "Link
//! generations"): each link is opened only while that is still the
//! device's. Once collected, the device's worker writes the report only
//! while that is still the device's generation, and the window shows how
//! it went only on a pane of the same generation. Otherwise nothing is
//! saved, and the card says the device changed.
//!
//! The file is written by the device's worker, never on the window's
//! thread, through a temporary file beside it: an existing file is
//! replaced only by a complete report. A report runs to its end once it
//! started (see the worker's `Job::Diagnostics`).

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use rzproto::cap::camera::CameraSession;
#[cfg(windows)]
use rzproto::catalog::Category;
use rzproto::catalog::{DeviceInfo, TransportSpec};
use rzproto::dump::{self, DumpOptions};
#[cfg(windows)]
use rzproto::Error;
use rzproto::{BleSession, Found, Session};

#[cfg(windows)]
use crate::devices;
use crate::devices::{Dev, Gen, Holds, Refused};
use crate::gfx::rect;
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::platform::{self, Window};
use crate::settings::widgets::Ui;
#[cfg(windows)]
use crate::settings::Job;
#[cfg(windows)]
use crate::settings::{invalidate, stale, with};
use crate::settings::{right, Hit, Pane, L};

/// Where a Save diagnostics of a device is.
pub enum Saving {
    /// Queued or being read.
    Running,
    /// Written to that file, or why not.
    Done(Result<String, String>),
}

/// Whether the device's entry comes from Synapse's data rather than from
/// testing.
fn untested(info: &DeviceInfo) -> bool {
    !info.is_verified()
}

/// The Save diagnostics card of an untested device, from `top`; returns
/// its bottom (`top` for a tested device, or one rztray cannot read).
pub fn draw(ui: &mut Ui, p: &Pane, top: i32) -> i32 {
    if !p.info().is_some_and(untested) || p.jobs.is_none() {
        return top;
    }
    let text = t();
    let status = match &p.diagnostics {
        None => None,
        Some(Saving::Running) => Some((text.saving_diagnostics.to_string(), ui.c.muted)),
        Some(Saving::Done(Ok(path))) => Some((i18n::diagnostics_saved(path), ui.c.good)),
        Some(Saving::Done(Err(e))) => Some((i18n::not_saved_because(e), ui.c.bad)),
    };
    let h = 96 + if status.is_some() { 24 } else { 0 };
    ui.card(rect(L, top, right(), top + h));
    let w = (ui.p.text_width(text.save_diagnostics, 13, 400) + 32).max(120);
    let x = right() - 20 - w;
    ui.item_beside(top, text.diagnostics, text.diagnostics_desc, true, x);
    ui.button(
        text.save_diagnostics,
        rect(x, top + 18, right() - 20, top + 50),
        Hit::SaveDiagnostics,
    );
    // How the last save went: a line under the description, however
    // many lines that takes.
    let mut end = top + ui.row(50);
    if let Some((line, color)) = status {
        ui.text(
            &line,
            rect(L + 20, end - 8, right() - 20, end + 12),
            12,
            400,
            color,
        );
        end += 24;
    }
    ui.card_end(end)
}

/// Save diagnostics: asks where, then reads and writes on the device's
/// worker.
#[cfg(windows)]
pub fn save() {
    let Some(Some((owner, name))) = with(|s| {
        let p = s.pane()?;
        if matches!(p.diagnostics, Some(Saving::Running)) || p.jobs.is_none() {
            return None;
        }
        let pid = p.info().map_or(p.key.product, |i| i.pid);
        Some((s.hwnd, format!("rztray-dump-{pid:04x}.txt")))
    }) else {
        return;
    };
    // The dialog runs its own loop: the device may go meanwhile.
    let Some(path) = ask_path(owner, &name) else {
        return;
    };
    with(|s| {
        if stale(s) {
            return;
        }
        let Some(p) = s.pane_mut() else { return };
        if p.submit(Job::Diagnostics(path)) {
            p.diagnostics = Some(Saving::Running);
        }
    });
    invalidate();
}

/// The save dialog, with `name` filled in; `None` when cancelled.
#[cfg(windows)]
fn ask_path(owner: Window, name: &str) -> Option<PathBuf> {
    let text = t();
    platform::save_file(
        owner,
        text.save_diagnostics,
        name,
        &[
            (&format!("{} (*.txt)", text.text_files), "*.txt"),
            (&format!("{} (*.*)", text.all_files), "*.*"),
        ],
        "txt",
    )
}

/// Whether `report` opens a link itself rather than through its `open`:
/// a camera's video interface, a Bluetooth LE GATT service.
fn opened_apart(f: &Found) -> bool {
    f.info
        .is_some_and(|i| i.transport == TransportSpec::Uvc || rzproto::ble::talks(i))
}

/// What a link not opened says, as rzproto's report words it.
fn not_opened(f: &Found, e: &rzproto::Error) -> String {
    format!("== 1532:{:04X} {} ==\nnot opened: {e}\n", f.pid, f.name())
}

/// How [`report`] opens a session: with the link, and what to ask once
/// the named device mutex is held.
pub type Open<'a> = dyn FnMut(&Found, &dyn Fn() -> bool) -> rzproto::Result<Session> + 'a;

/// The report `rzctl dump` prints, of every link the device has under
/// generation `gen`. Each link is opened holding the device ([`Holds`]),
/// with `open` for a session (the caller's [`Session::open_unless`]), and
/// only while `gen` is the device's generation: checked when the device
/// is taken and again once the named device mutex is held. Refused as
/// soon as it is not, or the device left, with nothing more opened.
pub fn report(dev: &Dev, gen: Gen, open: &mut Open) -> Result<String, Refused> {
    let links = dev.links_at(gen)?;
    let (apart, direct): (Vec<Found>, Vec<Found>) = links.iter().cloned().partition(opened_apart);
    let mut holds = Holds::new(dev, gen);
    let mut refused = None;
    let called_off = || {
        rzproto::Error::Io(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "the device changed",
        ))
    };
    let mut text = dump::report(&direct, &DumpOptions::default(), &mut |f, info| {
        if refused.is_some() {
            return Err(called_off());
        }
        if let Err(r) = holds.next() {
            refused = Some(r);
            return Err(called_off());
        }
        let off = || holds.stale();
        // A device with a pane is reached through links of its own entry;
        // a stand-in entry has no check at the device mutex.
        if f.info.is_some_and(|own| std::ptr::eq(own, info)) {
            open(f, &off)
        } else {
            Session::open_as(f, info)
        }
    });
    for f in &apart {
        if refused.is_none() {
            if let Err(r) = holds.next() {
                refused = Some(r);
            }
        }
        if refused.is_some() {
            break;
        }
        let off = || holds.stale();
        let part = if f.info.is_some_and(|i| i.transport == TransportSpec::Uvc) {
            CameraSession::open_unless(f, &off).map(|mut s| dump::camera(&mut s))
        } else {
            BleSession::open_unless(f, &off)
                .map(|mut s| dump::bluetooth(&mut s, &DumpOptions::default()))
        };
        text.push('\n');
        text.push_str(&part.unwrap_or_else(|e| not_opened(f, &e)));
    }
    let stale = holds.stale();
    drop(holds);
    if let Some(r) = refused {
        return Err(r);
    }
    if stale {
        return Err(if dev.gone() {
            Refused::Gone
        } else {
            Refused::Stale
        });
    }
    // The links opened apart are listed with the others, as rzctl lists
    // them.
    if !apart.is_empty() {
        let head = "== Razer HID collections ==\n";
        text = text.replacen(
            &format!("{head}{}", dump::collections(&direct)),
            &format!("{head}{}", dump::collections(&links)),
            1,
        );
    }
    Ok(text)
}

/// On the device's worker: collects the report of the device of `b`
/// (every link of it under `b`'s generation; see [`report`]), with the
/// header `rzctl dump` starts it with, and writes it to `path`
/// ([`write_at`]). Returns the path written, or why not: the window only
/// shows that (`Pane::diagnostics_done`).
#[cfg(windows)]
pub fn save_on_worker(
    b: devices::Bound,
    category: Option<Category>,
    path: &Path,
) -> Result<String, String> {
    let not_found = || devices::friendly(category, &Error::NotFound);
    let Some(dev) = devices::device(b.id) else {
        return Err(not_found());
    };
    let text = match report(&dev, b.gen, &mut |f, off| Session::open_unless(f, off)) {
        Ok(r) => format!("{}{r}", header()),
        Err(Refused::Stale) => return Err(t().device_changed_not_saved.into()),
        Err(Refused::Gone) => return Err(not_found()),
    };
    write_at(&dev, b.gen, path, &text)
}

/// Writes the report `text`, collected under `gen`, to `path` while `gen`
/// is still the device's generation: otherwise the report may describe
/// another unit than the one the pane shows (a cable plugged in after the
/// last link was read), nothing is written and it says the device
/// changed. The check takes only the device's links, and lets go of them
/// before the file is touched: no lock is held during file I/O.
pub fn write_at(dev: &Dev, gen: Gen, path: &Path, text: &str) -> Result<String, String> {
    if dev.stale(gen) {
        return Err(t().device_changed_not_saved.into());
    }
    replace(path, |f| f.write_all(text.as_bytes()))
        .map(|()| path.display().to_string())
        .map_err(|e| e.to_string())
}

/// Replaces `path` with what `fill` writes: into a temporary file beside
/// it first, renamed over `path` only once that was written and flushed
/// to disk. On failure the temporary file is removed and `path`, if it
/// existed, is left as it was: never empty or half written.
///
/// The temporary file is this save's own: it is created new, under a
/// name no other save has (two devices' workers may save to one `path`
/// at once, and each must write, rename and clean up its own file only),
/// and a file already there under that name is never opened or removed.
fn replace(
    path: &Path,
    fill: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let (tmp, mut f) = create_beside(path)?;
    let written = fill(&mut f).and_then(|()| f.sync_all());
    drop(f);
    let r = written.and_then(|()| std::fs::rename(&tmp, path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// How many names [`create_beside`] tries before it gives up.
const TEMP_TRIES: u32 = 16;

/// The counter in the next temporary file's name.
static NEXT_TEMP: AtomicU32 = AtomicU32::new(0);

/// Creates the temporary file [`replace`] writes `path` to first: in the
/// same folder (a rename does not cross volumes), named after this
/// process and a counter. A name that is taken (a leftover of a crash,
/// another program's file) is skipped, not reused.
fn create_beside(path: &Path) -> std::io::Result<(PathBuf, File)> {
    let mut last = None;
    for _ in 0..TEMP_TRIES {
        let tmp = temp_beside(path, NEXT_TEMP.fetch_add(1, Ordering::Relaxed));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no temporary file name is free")))
}

/// The `n`th temporary name beside `path`. It is short and does not
/// carry `path`'s own name, so a destination whose name is as long as
/// the file system allows can still be saved.
fn temp_beside(path: &Path, n: u32) -> PathBuf {
    path.with_file_name(format!("rztray-{}-{n}.tmp", std::process::id()))
}

/// The lines before rzproto's report, as `rzctl dump` starts it: which
/// program wrote it and on which Windows.
#[cfg(windows)]
fn header() -> String {
    format!(
        "rztray {}\n{}\n",
        env!("CARGO_PKG_VERSION"),
        platform::os_description()
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::devices::tests::found;
    use crate::devices::{group, Registry};

    /// Mouse A on its dongle; Save diagnostics is asked for. Before the
    /// busy worker gets to it, an identical mouse B is plugged in by
    /// cable, and the entry is reached over B's cable. Once the report
    /// dumped the device's links of then, B's among them, and was saved
    /// as A's.
    #[test]
    fn a_report_reads_only_links_of_its_generation() {
        let (dongle_a, cable_b) = (found(0x00e6, 10), found(0x00e5, 20));
        let mut r = Registry::new();
        r.update(group(vec![dongle_a.clone()]));
        let dev = r.devices()[0].clone();
        let asked = dev.gen();
        r.update(group(vec![cable_b.clone(), dongle_a.clone()]));
        let opened = RefCell::new(Vec::new());
        let mut open = |f: &Found, _: &dyn Fn() -> bool| {
            opened.borrow_mut().push(f.pid);
            Err(rzproto::Error::NotFound)
        };
        // Refused before anything is opened.
        assert_eq!(report(&dev, asked, &mut open), Err(Refused::Stale));
        assert!(opened.borrow().is_empty());

        // Under the device's generation: every link it has.
        let text = report(&dev, dev.gen(), &mut open).unwrap();
        assert_eq!(*opened.borrow(), [0x00e5, 0x00e6]);
        assert!(text.contains("1532:00E5") && text.contains("1532:00E6"));

        // The cable is pulled while the first link is opened: that open is
        // called off at the device mutex, nothing more is opened and the
        // report is refused.
        opened.borrow_mut().clear();
        let now = dev.gen();
        let r = RefCell::new(r);
        let mut open = |f: &Found, off: &dyn Fn() -> bool| {
            opened.borrow_mut().push(f.pid);
            assert!(!off());
            r.borrow_mut().update(group(vec![dongle_a.clone()]));
            assert!(off(), "called off once the device mutex is held");
            Err(rzproto::Error::NotFound)
        };
        assert_eq!(report(&dev, now, &mut open), Err(Refused::Stale));
        assert_eq!(*opened.borrow(), [0x00e5]);
    }

    /// A folder of its own for one test, empty.
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rztray-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The names in `d`.
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// The report of mouse A on its dongle is collected; before the
    /// worker writes it, a cable is plugged in (maybe mouse B). Nothing is
    /// written, an older file is left as it was, and it says the device
    /// changed. Under the device's generation it is written.
    #[test]
    fn a_report_of_a_stale_generation_is_not_written() {
        let d = dir("diag-stale");
        let file = d.join("report.txt");
        std::fs::write(&file, "older").unwrap();
        let dongle_a = found(0x00e6, 10);
        let mut r = Registry::new();
        r.update(group(vec![dongle_a.clone()]));
        let dev = r.devices()[0].clone();
        let asked = dev.gen();
        r.update(group(vec![found(0x00e5, 20), dongle_a]));

        let changed = Err(t().device_changed_not_saved.to_string());
        assert_eq!(write_at(&dev, asked, &file, "report"), changed);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "older");
        assert_eq!(names(&d), ["report.txt"]);

        assert_eq!(
            write_at(&dev, dev.gen(), &file, "report"),
            Ok(file.display().to_string())
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "report");

        // Unplugged: not written either.
        let gen = dev.gen();
        r.update(group(vec![]));
        assert_eq!(write_at(&dev, gen, &file, "later"), changed);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "report");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A write that fails part way (a full disk, a share gone) leaves the
    /// file there was as it was, and no temporary file; one that succeeds
    /// replaces it with the whole report.
    #[test]
    fn a_failed_write_leaves_the_file_there_was() {
        let d = dir("diag-replace");
        let file = d.join("report.txt");
        std::fs::write(&file, "older report").unwrap();

        let r = replace(&file, |f| {
            f.write_all(b"half")?;
            Err(std::io::Error::other("disk full"))
        });
        assert_eq!(r.unwrap_err().to_string(), "disk full");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "older report");
        assert_eq!(names(&d), ["report.txt"]);

        // Into a folder that is not there: an error, nothing left behind.
        assert!(replace(&d.join("gone").join("r.txt"), |_| Ok(())).is_err());
        assert_eq!(names(&d), ["report.txt"]);

        let text = "rztray\n".repeat(10_000);
        let mut r = Registry::new();
        r.update(group(vec![found(0x00e5, 20)]));
        let dev = r.devices()[0].clone();
        assert_eq!(
            write_at(&dev, dev.gen(), &file, &text),
            Ok(file.display().to_string())
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        assert_eq!(names(&d), ["report.txt"]);
        // Two saves to one file at once each write their own temporary
        // file: the one that fails does not touch what the other saved.
        let both = d.join("both.txt");
        let r = replace(&both, |a| {
            a.write_all(b"AAAA")?;
            replace(&both, |b| b.write_all(b"BBBBBBBB"))?;
            a.write_all(b"PARTIAL")?;
            Err(std::io::Error::other("disk full"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&both).unwrap(), "BBBBBBBB");
        assert_eq!(names(&d), ["both.txt", "report.txt"]);
        std::fs::remove_file(&both).unwrap();
        // A file already there under a temporary name is someone else's:
        // it is neither written to nor removed.
        let n = NEXT_TEMP.load(Ordering::Relaxed);
        let taken: Vec<PathBuf> = (n..n + 8).map(|i| temp_beside(&file, i)).collect();
        for t in &taken {
            std::fs::write(t, "not ours").unwrap();
        }
        assert!(replace(&file, |f| f.write_all(text.as_bytes())).is_ok());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        for t in &taken {
            assert_eq!(std::fs::read_to_string(t).unwrap(), "not ours");
            std::fs::remove_file(t).unwrap();
        }
        // A name as long as a file name may be: the temporary file's name
        // does not grow with it.
        let long = d.join(format!("{}.txt", "r".repeat(236)));
        assert!(replace(&long, |f| f.write_all(b"long")).is_ok());
        assert_eq!(std::fs::read_to_string(&long).unwrap(), "long");
        std::fs::remove_file(&long).unwrap();
        assert_eq!(names(&d), ["report.txt"]);
        // And a new file is created the same way.
        let new = d.join("new.txt");
        assert!(write_at(&dev, dev.gen(), &new, "new").is_ok());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "new");
        assert_eq!(names(&d), ["new.txt", "report.txt"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
