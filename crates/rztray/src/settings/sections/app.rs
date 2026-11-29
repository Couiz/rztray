//! The app's own settings, on their own page: start with Windows, the
//! update check, the language, the tray icon and removing rztray from the
//! PC.

use crate::gfx::{rect, Rect};
use crate::i18n::{self, t, Choice};
use crate::settings::widgets::{Ui, CONTROL_END, SWITCH_END};
use crate::settings::{right, Hit, State, L};
use crate::update::{self, Shown};

/// How tall [`draw_app_settings`] draws while no text of a row takes more
/// lines than its row was made for: five rows, the update check's with
/// its status line while it is on, the language's and the icon's with a
/// choice beside their text, the last with a button beside it. The card
/// ends where the rows do ([`Ui::card_end`]).
pub fn app_height(s: &State) -> i32 {
    72 + update_height(&s.update) + 96 + 96 + REMOVE_HEIGHT
}

/// The update check's row while its description takes two lines at most
/// (more move what is under them down, [`draw_update`]): as "Start with
/// Windows" while it is off, its status line and buttons under the text
/// while it is on, with the install's details under the line and two
/// buttons on a line of their own.
pub fn update_height(shown: &Shown) -> i32 {
    if *shown == Shown::Off {
        return 72;
    }
    let mut h = UPDATE_HEIGHT;
    if update_detail(shown).is_some() {
        h += DETAIL_HEIGHT;
    }
    if buttons_below(shown) {
        h += BUTTONS_BELOW;
    }
    h
}

/// The update check's row with its status line.
pub const UPDATE_HEIGHT: i32 = 116;

/// The install's details under the status line: up to [`DETAIL_LINES`].
pub const DETAIL_LINES: i32 = 4;
pub const DETAIL_HEIGHT: i32 = DETAIL_LINES * 16 + 4;

/// Two buttons (Install and Release notes) do not fit beside the status
/// line at the narrowest width in Polish: they get a line of their own.
pub const BUTTONS_BELOW: i32 = 36;

/// The removal's row: its title and up to three lines of description.
pub const REMOVE_HEIGHT: i32 = 96;

/// Start with Windows, the language, whose battery the tray icon shows and
/// the removal, from `y`; returns where they end.
/// `first` when they start the card.
pub fn draw_app_settings(ui: &mut Ui, s: &State, y: i32, first: bool) -> i32 {
    let text = t();
    // Only a toggle on the right: the title may take the room.
    let (title, desc) = (text.start_with_windows, text.autostart_desc);
    ui.switch_item(y, title, desc, first, s.autostart, Hit::Autostart, true);

    let y = draw_update(ui, &s.update, y + ui.row(SWITCH_END));

    let x = ui.responsive_item(y, text.language, text.language_desc, false);
    let cy = ui.control_top(y);
    let picked = Choice::ALL.iter().position(|c| *c == s.language);
    let more = ui.segmented(
        rect(x, cy + 16, right() - 20, cy + 48),
        &text.language_modes,
        picked,
        Hit::Language,
    );

    let y = y + ui.row(CONTROL_END + more);
    let x = ui.responsive_item(y, text.icon_shows, text.icon_shows_desc, false);
    let cy = ui.control_top(y);
    // Before anything is picked: the device the icon shows.
    let views: Vec<_> = s.panes.iter().map(|p| p.dev.clone()).collect();
    ui.dropdown(
        rect(x, cy + 16, right() - 20, cy + 48),
        &s.icon_shows.resolved(&views).label(),
        Hit::IconShows,
        true,
    );

    let y = y + ui.row(CONTROL_END);
    let button = remove_button(ui, text.remove_button, y);
    ui.item_beside(y, text.remove_app, text.remove_app_desc, false, button.left);
    ui.destructive_button(text.remove_button, button, Hit::RemoveApp);
    y + ui.row(button.bottom - y)
}

/// "Check for updates" at `y`, its toggle and, while on, its status line
/// with its buttons; returns where it ends.
pub fn draw_update(ui: &mut Ui, shown: &Shown, y: i32) -> i32 {
    let text = t();
    let on = *shown != Shown::Off;
    let (title, desc) = (text.update_check, text.update_check_desc);
    ui.switch_item(y, title, desc, false, on, Hit::UpdateCheck, true);
    let head = ui.row(SWITCH_END);
    if !on {
        return y + head;
    }
    // The status line, its buttons and the details are placed from the
    // row's top as under a description of two lines (a row of 88 by its
    // text alone): under a longer one they all move down by what it
    // takes more.
    let y = y + (head - 88).max(0);
    let (buttons, line) = update_line(ui, shown, y);
    for (label, r, hit) in buttons {
        ui.button(label, r, hit);
    }
    let left = L + 20;
    let end = update_buttons_left(ui, shown, y) - 16;
    let r = rect(left, y + 72, end, y + 100);
    match shown {
        Shown::Available(_) | Shown::Installed(_) => ui.text(&line, r, 13, 600, ui.c.accent),
        Shown::InstallFailed { .. } => ui.text(&line, r, 13, 600, ui.c.text),
        _ => ui.text(&line, r, 13, 400, ui.c.muted),
    }
    if let Some(detail) = update_detail(shown) {
        ui.muted(
            &detail,
            rect(left, y + 102, right() - 20, y + 102 + DETAIL_HEIGHT - 4),
        );
    }
    y + update_height(shown)
}

/// The words under the status line: why an install failed and what it
/// left, or when the version installed runs.
pub fn update_detail(shown: &Shown) -> Option<String> {
    match shown {
        Shown::InstallFailed { why, left, .. } => Some(i18n::install_failed_detail(why, left)),
        Shown::Installed(_) => Some(i18n::installed_detail().to_string()),
        _ => None,
    }
}

/// The status line's buttons, by label: Install beside "Release notes"
/// while a newer version can be installed; "Release notes" alone once it
/// is installed; none after a broken swap; else "Check now", but while a
/// check or an install runs.
fn update_labels(shown: &Shown) -> Vec<(&'static str, Hit)> {
    let text = t();
    let notes = (text.release_notes, Hit::ReleaseNotes);
    if update::installable(shown).is_some() {
        return vec![(text.install, Hit::Install), notes];
    }
    if update::release_notes(shown).is_some() {
        return vec![notes];
    }
    match shown {
        // A broken swap: its details say what to do by hand.
        Shown::Off
        | Shown::Checking
        | Shown::Installing(_)
        | Shown::InstallFailed { .. }
        | Shown::Available(_)
        | Shown::Installed(_) => Vec::new(),
        Shown::Unknown | Shown::UpToDate(_) | Shown::Failed | Shown::Updated(_) => {
            vec![(text.check_now, Hit::CheckNow)]
        }
    }
}

/// Whether the buttons are on a line of their own ([`BUTTONS_BELOW`]).
pub fn buttons_below(shown: &Shown) -> bool {
    update_labels(shown).len() > 1
}

/// The status line's button (label, where, what), if any, and its text.
pub fn update_line(ui: &Ui, shown: &Shown, y: i32) -> (Vec<(&'static str, Rect, Hit)>, String) {
    let text = t();
    let line = match shown {
        Shown::Off | Shown::Unknown => String::new(),
        Shown::Checking => text.update_checking.to_string(),
        Shown::Available(v) => i18n::update_available(&v.to_string()),
        Shown::UpToDate(when) => i18n::up_to_date(&update::date(*when)),
        Shown::Failed => text.update_failed.to_string(),
        Shown::Installing(v) => i18n::installing(&v.to_string()),
        Shown::InstallFailed { version, why, .. } => {
            i18n::install_failed(&version.to_string(), why)
        }
        Shown::Installed(v) => i18n::installed(&v.to_string()),
        Shown::Updated(v) => i18n::updated(&v.to_string()),
    };
    // Beside the line, or under it and the details.
    let top = if buttons_below(shown) {
        let detail = if update_detail(shown).is_some() {
            DETAIL_HEIGHT
        } else {
            0
        };
        y + 106 + detail
    } else {
        y + 70
    };
    let mut x = right() - 20;
    let mut buttons = Vec::new();
    for (label, hit) in update_labels(shown).into_iter().rev() {
        let w = (ui.p.text_width(label, 13, 400) + 32).max(100);
        buttons.push((label, rect(x - w, top, x, top + 32), hit));
        x -= w + 8;
    }
    buttons.reverse();
    (buttons, line)
}

/// Where the buttons beside the status line begin; the right edge without
/// any there.
pub fn update_buttons_left(ui: &Ui, shown: &Shown, y: i32) -> i32 {
    if buttons_below(shown) {
        return right() - 4;
    }
    let (buttons, _) = update_line(ui, shown, y);
    buttons.first().map_or(right() - 4, |(_, r, _)| r.left)
}

/// The removal's button, labelled `label`, in the row at `y`: as wide as
/// its label needs.
pub fn remove_button(ui: &Ui, label: &str, y: i32) -> Rect {
    let w = (ui.p.text_width(label, 13, 400) + 32).max(120);
    rect(right() - 20 - w, y + 18, right() - 20, y + 50)
}

/// The Remove button: the demo says it has nothing to remove; rztray asks
/// (Cancel by default), then exits removing what it left
/// ([`crate::tray::remove_app`]).
#[cfg(windows)]
pub fn remove_clicked() {
    use crate::platform::{self, Window};
    use crate::removal::{click, Prompt};

    struct Asker(Window);

    impl Prompt for Asker {
        fn confirm(&mut self) -> bool {
            let folder = crate::crashlog::data_dir().map_or_else(
                || r"%LOCALAPPDATA%\rztray".to_string(),
                |d| d.display().to_string(),
            );
            platform::confirm_cancel(self.0, &crate::i18n::removal_confirm(&folder))
        }
        fn demo_notice(&mut self) {
            platform::notice(self.0, t().demo_nothing_to_remove, false);
        }
        fn begin(&mut self) {
            #[cfg(not(feature = "demo"))]
            crate::tray::remove_app();
        }
    }

    let owner = crate::settings::with(|s| s.hwnd).unwrap_or(Window::NONE);
    click(cfg!(feature = "demo"), &mut Asker(owner));
}
