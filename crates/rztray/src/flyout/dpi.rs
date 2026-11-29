//! The flyout's DPI stage chips (`Dpi`): devices with a stage table
//! (`04/06`) only; a mouse with one DPI value (`04/05`) has no chips.
//! While the table has room, a "+" after them opens the settings window on
//! the stage table, where stages are added, set and removed: the flyout
//! itself only picks a stage.

#[cfg(windows)]
use rzproto::cap;

#[cfg(windows)]
use super::redraw;
use super::{Hit, LINE, PAD, WIDTH};
use crate::devices::View;
#[cfg(windows)]
use crate::devices::{self, Bound};
use crate::gfx::{rect, Colors, Painter, Rect};
use crate::i18n::t;
use crate::model::dpi::DpiLimits;

const GLYPH_ADD: char = '\u{E710}';
/// The "+" chip's width.
const ADD: i32 = 32;

pub struct Layout {
    label: Rect,
    pub chips: Vec<Rect>,
    /// The "+" after the chips; `None` when the table is full.
    pub add: Option<Rect>,
}

/// Whether the device's table has room for another stage.
pub fn can_add(v: &View) -> bool {
    let max = v
        .info
        .and_then(|i| i.caps.iter().find_map(DpiLimits::of))
        .map_or(0, |l| l.stages as usize);
    v.snapshot
        .stages
        .as_ref()
        .is_some_and(|t| t.stages.len() < max)
}

/// `n` chips in `row`, at most 72 pixels wide each, and the "+" after them
/// when `add`.
pub fn layout(label: Rect, row: i32, n: usize, add: bool) -> Layout {
    let n = n as i32;
    let gap = 6;
    let inner = WIDTH - 2 * PAD - if add { ADD + gap } else { 0 };
    let chip = ((inner - gap * (n - 1)) / n).min(72);
    let chips = (0..n)
        .map(|i| {
            let x = PAD + i * (chip + gap);
            rect(x, row, x + chip, row + 32)
        })
        .collect();
    let add = add.then(|| {
        let x = PAD + n * (chip + gap);
        rect(x, row, x + ADD, row + 32)
    });
    Layout { label, chips, add }
}

/// The DPI stage chips and their label.
pub fn draw(p: &Painter, v: &View, l: &Layout, c: &Colors, hover: Option<Hit>) {
    let text = t();
    let Some(t) = v.snapshot.stages.as_ref() else {
        return;
    };
    p.text(text.dpi_stage, l.label, 12, 400, c.muted, LINE);
    for (i, r) in l.chips.iter().enumerate() {
        let selected = i + 1 == t.active as usize;
        let label = t.stages[i].to_string();
        p.button(
            &label,
            *r,
            c,
            selected,
            hover == Some(Hit::Stage(v.bound(), i)),
        );
    }
    if let Some(r) = l.add {
        p.button("", r, c, false, hover == Some(Hit::AddStage(v.bound())));
        p.icon(GLYPH_ADD, r, 12, c.muted);
    }
}

/// Opens the settings window on the device's stage table.
#[cfg(windows)]
pub fn add(b: Bound) {
    let Some(v) = devices::view_at(b) else {
        return;
    };
    super::close();
    crate::settings::open_dpi(v.key);
}

/// Makes stage `i` (from 0) the active one.
#[cfg(windows)]
pub fn click(b: Bound, i: usize) {
    let Some(mut t) = devices::view_at(b).and_then(|v| v.snapshot.stages) else {
        return;
    };
    if t.active as usize == i + 1 || i >= t.stages.len() {
        return;
    }
    t.active = i as u8 + 1;
    let shown = t.clone();
    devices::update_snapshot(b, |s| {
        s.stages = Some(shown);
        s.problem = None;
    });
    redraw();
    devices::change(b, move |s| cap::dpi::set_stages(s, &t));
}
