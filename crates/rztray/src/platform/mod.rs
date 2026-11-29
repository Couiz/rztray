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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_gate_refuses_every_save_after() {
        let g = SaveGate::new();
        assert!(g.check().is_ok());
        g.stop();
        assert!(g.check().is_err());
        assert!(g.check().is_err(), "it does not open again");
    }
}
