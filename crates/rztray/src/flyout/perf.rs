//! The flyout's laptop performance mode choice (`Thermal`):
//! one segment per mode the laptop offers, on as many
//! rows as their names need. Picking one runs the fans automatically in
//! it, as Synapse does.

#[cfg(windows)]
use rzproto::cap;
use rzproto::catalog::PerfMode;

#[cfg(windows)]
use super::redraw;
use super::{Hit, LINE, PAD, WIDTH};
use crate::devices::View;
#[cfg(windows)]
use crate::devices::{self, Bound};
use crate::gfx::{rect, text, Colors, Painter, Rect};
use crate::i18n::{self, t};

pub struct Layout {
    label: Rect,
    bar: Rect,
    pub segments: Vec<Rect>,
    modes: &'static [PerfMode],
}

/// The rows the modes need: one while every name fits its equal share
/// of the flyout's width, else the fewest that do. The layout has no
/// painter to measure with (it also sizes the window), so a name's width
/// is estimated from its length: 8 px a character, what the selected
/// mode's bold wide letters take ("Zrównoważony"), and 12 around it. A
/// name that is wider still ends in an ellipsis.
fn rows(modes: &[PerfMode]) -> i32 {
    let n = modes.len().max(1) as i32;
    let widest = modes
        .iter()
        .map(|m| i18n::perf_mode_name(m.name).chars().count() as i32)
        .max()
        .unwrap_or(0)
        * 8
        + 12;
    (1..=n)
        .find(|rows| (WIDTH - 2 * PAD) / ((n + rows - 1) / rows) >= widest)
        .unwrap_or(n)
}

/// One segment per mode from `row` down, 32 px a row; each row shares
/// the width between its modes.
pub fn layout(label: Rect, row: i32, modes: &'static [PerfMode]) -> Layout {
    let n = modes.len() as i32;
    let rows = rows(modes);
    let per_row = (n.max(1) + rows - 1) / rows;
    let segments = (0..n)
        .map(|i| {
            let (r, col) = (i / per_row, i % per_row);
            // The last row may have fewer modes, each wider.
            let seg = (WIDTH - 2 * PAD) / per_row.min(n - r * per_row);
            let top = row + r * 32;
            rect(PAD + col * seg, top, PAD + (col + 1) * seg, top + 32)
        })
        .collect();
    Layout {
        label,
        bar: rect(PAD, row, WIDTH - PAD, row + 32 * rows),
        segments,
        modes,
    }
}

impl Layout {
    /// Where the control ends.
    pub fn bottom(&self) -> i32 {
        self.bar.bottom
    }
}

/// The modes and their label. None is selected while the fans are in a
/// mode the laptop does not list here, or in different modes.
pub fn draw(p: &Painter, v: &View, l: &Layout, c: &Colors, hover: Option<Hit>) {
    p.text(t().perf_mode, l.label, 12, 400, c.muted, LINE);
    p.round(l.bar, c.control, c.border);
    let now = v.snapshot.perf_mode.flatten();
    for (i, r) in l.segments.iter().enumerate() {
        let m = l.modes[i];
        let label = i18n::perf_mode_name(m.name);
        if now == Some(m.id) {
            p.button(&label, *r, c, true, false);
        } else {
            if hover == Some(Hit::Perf(v.bound(), i)) {
                let inner = rect(r.left + 2, r.top + 2, r.right - 2, r.bottom - 2);
                p.round(inner, c.hover, c.hover);
            }
            let inner = rect(r.left + 4, r.top, r.right - 4, r.bottom);
            p.text(
                &label,
                inner,
                12,
                400,
                c.text,
                text::CENTER | text::VCENTER | text::SINGLE_LINE | text::ELLIPSIS,
            );
        }
    }
}

/// Sets the laptop's performance mode `i`.
#[cfg(windows)]
pub fn click(b: Bound, i: usize) {
    let Some(v) = devices::view_at(b) else { return };
    let Some(m) = v.quick.perf.and_then(|modes| modes.get(i)).copied() else {
        return;
    };
    if v.snapshot.perf_mode == Some(Some(m.id)) {
        return;
    }
    devices::update_snapshot(b, |s| {
        s.perf_mode = Some(Some(m.id));
        s.problem = None;
    });
    redraw();
    devices::change(b, move |s| cap::thermal::set_perf(s, m.id));
}
