//! What the pages share for the things a device only reports: the
//! Information card (label and value rows, with the time the page was
//! read), the head of a table card (its title and one description for
//! every row), and the note beside a setting no unit of the model has
//! confirmed. Nothing here reads a device: the time is that of the read
//! the window made when the page was opened or refreshed.

use crate::gfx::{mix, rect, text};
use crate::i18n::{self, t};
use crate::settings::widgets::{Ui, CENTER};
use crate::settings::{right, State, L};

/// A label and what the device reported for it.
pub type Row = (String, String);

/// A row of one line; a wrapped value adds [`LINE`] for each more.
const ROW: i32 = 28;
const LINE: i32 = 18;
/// The Information card's head and the room under its last row.
const HEAD: i32 = 64;
const FOOT: i32 = 10;
const RIGHT: u32 = text::RIGHT | text::VCENTER | text::SINGLE_LINE;

/// The width of the labels' column of `rows`: two fifths of the card,
/// 250 at most; wider, up to half the card, for a label that needs it
/// (in a narrow window).
fn label_width(ui: &Ui, rows: &[Row]) -> i32 {
    let inner = right() - L - 40;
    let widest = rows
        .iter()
        .map(|(label, _)| ui.p.text_width(label, 13, 400))
        .max()
        .unwrap_or(0);
    (inner * 2 / 5).min(250).max(widest + 16).min(inner / 2)
}

/// The height of a row whose value has `width` to wrap in.
fn row_height(ui: &Ui, value: &str, width: i32) -> i32 {
    ROW + (ui.wrapped_lines(value, 13, 400, width) - 1) * LINE
}

/// The height of [`rows`].
pub fn rows_height(ui: &Ui, rows: &[Row]) -> i32 {
    let width = right() - L - 40 - label_width(ui, rows);
    rows.iter().map(|(_, v)| row_height(ui, v, width)).sum()
}

/// Label and value rows from `y`, without a card; returns their bottom.
pub fn rows(ui: &Ui, mut y: i32, rows: &[Row]) -> i32 {
    let c = ui.c;
    let x = L + 20 + label_width(ui, rows);
    for (label, value) in rows {
        let h = row_height(ui, value, right() - 20 - x);
        ui.text(label, rect(L + 20, y, x - 12, y + ROW), 13, 400, c.muted);
        if h == ROW {
            ui.text(value, rect(x, y, right() - 20, y + ROW), 13, 400, c.text);
        } else {
            ui.p.text(
                value,
                rect(x, y + 5, right() - 20, y + h),
                13,
                400,
                c.text,
                text::LEFT | text::WORD_BREAK,
            );
        }
        y += h;
    }
    y
}

/// The time of day the open device's page was last read, on the local
/// clock; `None` before a read.
pub fn clock(s: &State) -> Option<String> {
    let at = s.pane().map(|p| p.read_at).filter(|&at| at > 0)?;
    Some(i18n::read_time(
        super::battery::local(at),
        super::battery::local(crate::history::now()),
    ))
}

/// The Information card from `top`: what the device reports and the
/// window does not set, and when it was read. Returns its bottom (`top`
/// without rows).
pub fn card(ui: &mut Ui, s: &State, top: i32, list: &[Row]) -> i32 {
    if list.is_empty() {
        return top;
    }
    let bottom = top + HEAD + rows_height(ui, list) + FOOT;
    ui.card(rect(L, top, right(), bottom));
    let c = ui.c;
    let x1 = right() - 20;
    let note = clock(s).map(|at| i18n::read_at(&at));
    let note_w = note.as_ref().map_or(0, |n| ui.p.text_width(n, 12, 400));
    ui.text(
        t().information,
        rect(L + 20, top + 10, x1 - note_w - 12, top + 34),
        14,
        600,
        c.text,
    );
    if let Some(n) = &note {
        ui.p.text(
            n,
            rect(x1 - note_w, top + 10, x1, top + 34),
            12,
            400,
            c.muted,
            RIGHT,
        );
    }
    ui.muted(
        t().readonly_note,
        rect(L + 20, top + 36, right() - 20, top + 58),
    );
    rows(ui, top + HEAD, list);
    bottom
}

/// The Information card of a section whose own cards go from `top` to
/// `end` (`end == top` when it drew none): under them, 12 apart. Returns
/// the section's new bottom.
pub fn below(ui: &mut Ui, s: &State, top: i32, end: i32, list: &[Row]) -> i32 {
    if list.is_empty() {
        return end;
    }
    card(ui, s, if end > top { end + 12 } else { top }, list)
}

/// The head of a table card at `top`: its title, the one description
/// that goes for every row, across the card, and a `note` on the right
/// of the title. Laid out as a setting row without controls
/// ([`Ui::item_beside`]); returns its height.
pub fn head(ui: &Ui, top: i32, title: &str, desc: &str, note: Option<&str>) -> i32 {
    let x1 = right() - 20;
    // The row's text ends 24 before its controls: none here.
    ui.item_beside(top, title, desc, true, x1 + 24);
    if let Some(n) = note {
        let w = ui.p.text_width(n, 12, 400);
        ui.p.text(
            n,
            rect(x1 - w, top + 14, x1, top + 34),
            12,
            400,
            ui.c.muted,
            RIGHT,
        );
    }
    ui.row(0)
}

/// A local variant for the two laptop rows with an unverified badge.
/// The badge precedes the description in either language.
pub fn untested_item(
    ui: &Ui,
    y: i32,
    title: &str,
    desc: &str,
    first: bool,
    badge: bool,
) -> (i32, i32) {
    if !badge {
        return (ui.responsive_item(y, title, desc, first), 0);
    }
    ui.discover_description(desc);
    let x = ui.responsive_item(y, title, "", first);
    let left = L + 20;
    let end = if crate::settings::widgets::vertical_rows() {
        right() - 20
    } else {
        x - 24
    };
    let title_h = ui.wrapped_lines(title, 14, 600, end - left - 2) * 20;
    let label = t().untested_badge;
    let w = ui.p.text_width(label, 11, 600) + 18;
    let title_w = ui.p.text_width(title, 14, 600);
    let beside = title_w + 10 + w <= end - left;
    let by = if beside { y + 15 } else { y + 16 + title_h };
    let bx = if beside { left + title_w + 10 } else { left };
    let r = rect(bx, by, bx + w, by + 18);
    let c = ui.c;
    ui.p.round_r(r, 9, mix(c.card, c.warn, 0.16), mix(c.card, c.warn, 0.5));
    ui.p.text(label, r, 11, 600, mix(c.text, c.warn, 0.7), CENTER);
    let dy = if beside { y + 36 } else { by + 24 };
    let mut description = rect(left, dy, end, dy);
    let dh = ui.p.text_lines(desc, description, 12, 400) * 16;
    description.bottom = dy + dh + 4;
    ui.muted(desc, description);
    if crate::settings::widgets::vertical_rows() {
        ui.reserve_note(dy + dh - y);
    }
    (
        x,
        if crate::settings::widgets::vertical_rows() {
            0
        } else {
            dy + dh - y + 6
        },
    )
}
