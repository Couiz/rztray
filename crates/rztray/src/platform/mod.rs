//! The system services rztray uses, behind one portable API: its stored
//! settings, start with the system, the theme and accent colour, the
//! display language, the colour picker, message boxes, popup menus, the
//! save-file dialog and the OS description; and, for "Remove rztray from
//! this PC", the end of saving ([`stop_saving`]) and the removal itself
//! (`RemovalSystem`, a [`crate::removal::System`]); for the update check,
//! its one HTTPS request (`head`), the release page in the browser
//! (`open_url`) and the local date (`local_date`); for installing one, the
//! release's download (`Release`).
//!
//! The API takes and returns our own types (`gfx::Color`, strings, enums).
//! Dialogs take their parent as a [`Window`]. Only Windows is implemented
//! (`windows.rs`); elsewhere the module has only [`Window`], which the
//! settings window's portable state holds.

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
mod http;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use http::head;
#[cfg(all(windows, not(feature = "demo")))]
pub use http::Release;
#[cfg(windows)]
pub use windows::*;

/// A dialog owner. On Windows it can only wrap a window created or found
/// by rzsys; the portable state needs only the no-owner value.
#[cfg(windows)]
#[derive(Clone, Copy)]
pub struct Window(Option<rzsys::ui::window::Hwnd>);
#[cfg(not(windows))]
#[derive(Clone, Copy)]
pub struct Window;
impl Window {
    #[cfg(windows)]
    pub const NONE: Self = Self(None);
    #[cfg(not(windows))]
    pub const NONE: Self = Self;
    #[cfg(windows)]
    pub fn from_window(hwnd: rzsys::ui::window::Hwnd) -> Self {
        Self(Some(hwnd))
    }
    #[cfg(windows)]
    pub(crate) fn raw(self) -> rzsys::ui::window::Hwnd {
        self.0.unwrap_or(rzsys::ui::window::Hwnd::NONE)
    }
    #[cfg(windows)]
    pub(crate) fn owner(self) -> Option<rzsys::ui::window::Hwnd> {
        self.0
    }
}

/// Whether rztray may still store its settings and its autostart value:
/// once it is being removed, nothing may write them again.
pub struct SaveGate(AtomicBool);

impl SaveGate {
    pub const fn new() -> SaveGate {
        SaveGate(AtomicBool::new(true))
    }

    pub fn stop(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    /// `Err` once stopped, with what to show for the refused save.
    pub fn check(&self) -> Result<(), String> {
        if self.0.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err("rztray is being removed".into())
        }
    }
}

/// rztray's own gate, which the registry writes check.
static SAVING: SaveGate = SaveGate::new();

/// No setting or autostart value is written from now on.
pub fn stop_saving() {
    SAVING.stop();
}

/// Whether a save may go ahead ([`SaveGate::check`]).
#[cfg_attr(not(windows), allow(dead_code))]
fn may_save() -> Result<(), String> {
    SAVING.check()
}

/// Whether the autostart value should be written again for `exe`, the
/// running exe's path: `value` has the form rztray writes (`"<path>"`),
/// names another path, and no file is there any more (`exists`). rztray
/// was moved since "Start with Windows" was turned on, and Windows would
/// start nothing, or whatever is put where it was. A value in another
/// form, or one that names a file still there (another copy of rztray),
/// is left as it is.
#[cfg_attr(not(windows), allow(dead_code))]
fn autostart_is_stale(value: &str, exe: &str, exists: impl Fn(&str) -> bool) -> bool {
    let named = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .filter(|p| !p.is_empty() && !p.contains('"'));
    named.is_some_and(|p| !p.eq_ignore_ascii_case(exe) && !exists(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_is_rewritten_only_when_its_exe_is_gone() {
        let exe = r"C:\Apps\rztray\rztray.exe";
        let gone = |_: &str| false;
        let there = |_: &str| true;
        // Moved: the old path holds nothing.
        assert!(autostart_is_stale(r#""C:\Old\rztray.exe""#, exe, gone));
        // Another copy that is still there keeps the entry.
        assert!(!autostart_is_stale(r#""C:\Old\rztray.exe""#, exe, there));
        // Already this exe, whatever the case; never asked of the disk.
        let unasked = |_: &str| -> bool { panic!("asked") };
        assert!(!autostart_is_stale(&format!("\"{exe}\""), exe, unasked));
        assert!(!autostart_is_stale(
            r#""c:\apps\RZTRAY\rztray.EXE""#,
            exe,
            unasked
        ));
        // Not the form rztray writes: someone else's, left alone.
        for other in [
            "",
            "\"",
            "\"\"",
            r"C:\Old\rztray.exe",
            r#""C:\Old\rztray.exe" --flag"#,
            r#""C:\Old\rztray.exe" "x""#,
            r"%LOCALAPPDATA%\Programs\rztray\rztray.exe",
        ] {
            assert!(!autostart_is_stale(other, exe, gone), "{other:?}");
        }
    }

    #[test]
    fn a_stopped_gate_refuses_every_save_after() {
        let g = SaveGate::new();
        assert!(g.check().is_ok());
        g.stop();
        assert!(g.check().is_err());
        assert!(g.check().is_err(), "it does not open again");
    }
}
