//! The painter helpers the pages draw with: cards, rows, buttons,
//! toggles, segmented choices, check boxes, sliders, fields and drop-downs.

use std::cell::RefCell;

use super::{right, scale_of, value_of, value_text, Hit, State, Value, L};
use crate::gfx::{mix, rect, text, text_on, Color, Colors, Painter, Rect};
use crate::i18n::t;
use crate::model::Scale;

/// A slider knob's radius: a press this close to its centre grabs it.
pub const KNOB_RADIUS: i32 = 9;
const GLYPH_DOWN: char = '\u{E70D}';
const GLYPH_CHECK: char = '\u{E73E}';
/// A check box of [`Ui::checks`]: its height, the gap to the next, the
/// side of its check square, the gap from that to the label and the room
/// around the two.
const CHECK_H: i32 = 32;
const CHECK_GAP: i32 = 4;
const CHECK_MARK: i32 = 12;
const CHECK_LABEL: i32 = 5;
const CHECK_PAD: i32 = 5;

/// Draws and records click targets in one pass, in 96-DPI units.
pub struct Ui<'a> {
    pub p: &'a Painter,
    pub c: Colors,
    pub hover: Option<Hit>,
    pub targets: Vec<(Rect, Hit)>,
    /// The text fields drawn, uncut.
    pub fields: Vec<(Rect, Value)>,
    /// Targets above this are cut off (the page scrolled under the header).
    pub clip_top: i32,
    /// The lowest card drawn.
    pub page_end: i32,
}

const LINE: u32 = text::LEFT | text::VCENTER | text::SINGLE_LINE | text::ELLIPSIS;
pub const CENTER: u32 = text::CENTER | text::VCENTER | text::SINGLE_LINE;

/// The widest the controls of a setting row get, and the narrowest.
const CONTROLS_MAX: i32 = 300;
const CONTROLS_MIN: i32 = 200;
/// The height of a line of a row's title (14 px) and of its description
/// (12 px), as GDI wraps them.
const TITLE_LINE: i32 = 20;
const DESC_LINE: i32 = 16;
/// The room under a row's text and under its controls.
const ROW_PAD: i32 = 16;

/// What a paint of a page keeps about its layout: a page is laid out
/// twice, first without drawing ([`measure`]), so that a card can be
/// drawn as tall as its rows turn out to be.
#[derive(Default)]
struct Flow {
    discovering: bool,
    stacked: Vec<bool>,
    /// The pass that only measures.
    measuring: bool,
    /// Where each card ends, in the order they are drawn: `None` for a
    /// card whose section did not say ([`Ui::card_end`]).
    ends: Vec<Option<i32>>,
    #[cfg(test)]
    measured_bottoms: Vec<i32>,
    /// How many cards this pass has drawn.
    cards: usize,
    /// The height the text of the row drawn last needs.
    need: i32,
    /// Extra room above the controls of a vertical row.
    offset: i32,
}

thread_local! {
    #[cfg(test)]
    static ROW_LAYOUTS: RefCell<Vec<RowLayout>> = const { RefCell::new(Vec::new()) };
    static FLOW: RefCell<Flow> = RefCell::new(Flow::default());
}

#[cfg(test)]
type RowLayout = (bool, usize, bool, String, String);

#[cfg(test)]
pub fn take_row_layouts() -> Vec<RowLayout> {
    ROW_LAYOUTS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

#[cfg(any(test, feature = "demo"))]
thread_local! {
    /// The labels of segmented choices drawn wider than their cells
    /// since [`take_cut_labels`] was last asked.
    static CUT_LABELS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The labels of segmented choices that were drawn cut off (wider, in
/// the weight of the selected one, than the cell they are in) since
/// this was last asked, each once: the tests and the demo's screenshots
/// ask after laying pages out, and expect none.
#[cfg(any(test, feature = "demo"))]
pub fn take_cut_labels() -> Vec<String> {
    let mut cut = CUT_LABELS.with(|c| std::mem::take(&mut *c.borrow_mut()));
    cut.sort();
    cut.dedup();
    cut
}

/// Discovers card layout needs side by side, then lays the page out twice:
/// once without drawing, to learn where
/// its cards end, then for good. What the first pass recorded (click
/// targets, fields, the page's end) is dropped.
pub fn measure(ui: &mut Ui, mut page: impl FnMut(&mut Ui)) {
    let (targets, fields, end) = (ui.targets.len(), ui.fields.len(), ui.page_end);
    FLOW.with(|f| {
        *f.borrow_mut() = Flow {
            measuring: true,
            discovering: true,
            ..Flow::default()
        };
    });
    ui.p.set_dry(true);
    page(ui);
    ui.targets.truncate(targets);
    ui.fields.truncate(fields);
    ui.page_end = end;
    FLOW.with(|f| {
        let mut f = f.borrow_mut();
        f.discovering = false;
        f.cards = 0;
        f.ends.clear();
        #[cfg(test)]
        f.measured_bottoms.clear();
    });
    page(ui);
    ui.p.set_dry(false);
    ui.targets.truncate(targets);
    ui.fields.truncate(fields);
    ui.page_end = end;
    FLOW.with(|f| {
        let mut f = f.borrow_mut();
        f.measuring = false;
        f.cards = 0;
    });
    page(ui);
    #[cfg(test)]
    FLOW.with(|f| {
        let expected = f
            .borrow()
            .measured_bottoms
            .iter()
            .copied()
            .max()
            .unwrap_or(end)
            .max(end);
        assert_eq!(
            ui.page_end, expected,
            "measuring and paint page heights differ"
        );
    });
    FLOW.with(|f| *f.borrow_mut() = Flow::default());
}

/// The width of a setting row's controls: [`CONTROLS_MAX`], less in a
/// window too narrow to leave the text beside them a readable line.
pub fn controls_width() -> i32 {
    let inner = right() - L - 40;
    (inner * 52 / 100).clamp(CONTROLS_MIN, CONTROLS_MAX)
}

/// Use the card's width, independent of the window and sidebar.
pub fn vertical_rows() -> bool {
    right() - L < 612
        && FLOW.with(|f| {
            let f = f.borrow();
            !f.discovering
                && f.cards
                    .checked_sub(1)
                    .and_then(|i| f.stacked.get(i))
                    .copied()
                    .unwrap_or(false)
        })
}

/// Layout of the card just begun. Width queries cannot precede `Ui::card`.
pub struct Card {
    controls_width: i32,
}

impl Card {
    pub fn controls_width(&self) -> i32 {
        self.controls_width
    }
}

/// The left edge of a setting row's controls, as [`Ui::item`] returns it.
pub fn controls_left() -> i32 {
    right() - 20 - controls_width()
}

impl Ui<'_> {
    pub fn hit(&mut self, mut r: Rect, h: Hit) {
        r.top = r.top.max(self.clip_top);
        if r.bottom > r.top {
            self.targets.push((r, h));
        }
    }

    pub fn hovered(&self, h: Hit) -> bool {
        self.hover == Some(h)
    }

    pub fn text(&self, s: &str, r: Rect, px: i32, weight: i32, color: Color) {
        self.p.text(s, r, px, weight, color, LINE);
    }

    pub fn muted(&self, s: &str, r: Rect) {
        self.p
            .text(s, r, 12, 400, self.c.muted, text::LEFT | text::WORD_BREAK);
    }

    /// A card's description under its title, on as many lines as it takes;
    /// returns where the card's controls start: 64 under `top` for one line.
    pub fn describe(&self, desc: &str, top: i32) -> i32 {
        let controls = self.description_start(desc, top);
        self.muted(desc, rect(L + 20, top + 36, right() - 20, controls - 10));
        controls
    }

    /// Measures the controls' start before the card is painted.
    pub fn description_start(&self, desc: &str, top: i32) -> i32 {
        top + 48 + 16 * self.wrapped_lines(desc, 12, 400, right() - L - 42)
    }

    /// The lines `s` takes when its words are wrapped to `width`, as
    /// [`text::WORD_BREAK`] wraps them: the painter says, which asks
    /// what draws them ([`Painter::text_lines`]). At least one.
    pub fn wrapped_lines(&self, s: &str, px: i32, weight: i32, width: i32) -> i32 {
        let lines = self.p.text_lines(s, rect(0, 0, width, 0), px, weight);
        lines.max(1)
    }

    /// A card. It ends where its section said it ends when the page was
    /// measured ([`Self::card_end`]); at `r.bottom` when the section did
    /// not say, or the page is laid out without [`measure`].
    pub fn card(&mut self, mut r: Rect) -> Card {
        let measured = FLOW.with(|f| {
            let mut f = f.borrow_mut();
            let i = f.cards;
            f.cards += 1;
            if f.measuring {
                if f.discovering {
                    f.stacked.push(false);
                }
                f.ends.push(None);
                #[cfg(test)]
                f.measured_bottoms.push(r.bottom);
                None
            } else {
                f.ends.get(i).copied().flatten()
            }
        });
        if let Some(bottom) = measured {
            r.bottom = bottom;
        }
        self.page_end = self.page_end.max(r.bottom);
        self.p.round_r(r, 8, self.c.card, self.c.border);
        Card {
            controls_width: if vertical_rows() {
                right() - L - 40
            } else {
                controls_width()
            },
        }
    }

    /// Says where the card drawn last ends: `y`, under its last row,
    /// whose height was only known once it was drawn ([`Self::row`]).
    /// Returns `y`.
    pub fn card_end(&mut self, y: i32) -> i32 {
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            if f.measuring {
                if let Some(end) = f.ends.last_mut() {
                    *end = Some(y);
                    #[cfg(test)]
                    if let Some(bottom) = f.measured_bottoms.last_mut() {
                        *bottom = y;
                    }
                }
            }
        });
        #[cfg(test)]
        FLOW.with(|f| {
            let f = f.borrow();
            if !f.measuring {
                if let Some(Some(expected)) = f.cards.checked_sub(1).and_then(|i| f.ends.get(i)) {
                    assert_eq!(y, *expected, "measuring and paint card ends differ");
                }
            }
        });
        y
    }

    /// The height of the row [`Self::item`] drew last: what its title
    /// and description take, or what its controls take when that is
    /// more. `controls` is where the controls end, from the row's top.
    pub fn row(&self, controls: i32) -> i32 {
        FLOW.with(|f| {
            let f = f.borrow();
            f.need.max(controls + f.offset + ROW_PAD)
        })
    }

    pub fn separator(&self, y: i32) {
        self.p
            .fill(rect(L + 20, y, right() - 20, y + 1), self.c.border);
    }

    /// A small square button with an icon.
    pub fn icon_button(&mut self, glyph: char, r: Rect, hit: Hit, enabled: bool) {
        let c = self.c;
        let fill = if enabled && self.hovered(hit) {
            c.hover
        } else {
            c.control
        };
        self.p.round(r, fill, c.border);
        let color = if enabled {
            c.text
        } else {
            mix(c.control, c.muted, 0.5)
        };
        self.p.icon(glyph, r, 14, color);
        if enabled {
            self.hit(r, hit);
        }
    }

    pub fn button(&mut self, label: &str, r: Rect, hit: Hit) {
        let hover = self.hovered(hit);
        self.p.button(label, r, &self.c, false, hover);
        self.hit(r, hit);
    }

    pub fn destructive_button(&mut self, label: &str, r: Rect, hit: Hit) {
        let fill = if self.hovered(hit) {
            mix(self.c.control, self.c.bad, 0.16)
        } else {
            self.c.control
        };
        self.p.round(r, fill, self.c.bad);
        self.p.text(label, r, 13, 400, self.c.bad, CENTER);
        self.hit(r, hit);
    }

    /// A row of options with one selected; `None` selects nothing. `r`
    /// is the control with its options on one row. When a label does not
    /// fit its cell there, the options take more rows ([`Self::rows_for`])
    /// and the control grows down: returns by how much, which the row it
    /// is in adds to where its controls end ([`Self::row`]) and to where
    /// it puts what comes under the choice.
    #[must_use = "a choice whose labels wrap is taller than its box"]
    pub fn segmented(
        &mut self,
        r: Rect,
        items: &[&str],
        selected: Option<usize>,
        hit: impl Fn(usize) -> Hit,
    ) -> i32 {
        self.segmented_if(r, items, selected, true, hit)
    }

    /// [`Self::segmented`] for a choice that depends on a switch: while
    /// not `enabled` (the switch is off) what is selected shows flat and
    /// grey, not in the accent, and nothing of it can be clicked.
    #[must_use = "a choice whose labels wrap is taller than its box"]
    pub fn segmented_if(
        &mut self,
        mut r: Rect,
        items: &[&str],
        selected: Option<usize>,
        enabled: bool,
        hit: impl Fn(usize) -> Hit,
    ) -> i32 {
        if vertical_rows() && r.left < controls_left() {
            let width = controls_width();
            r.right = r.right.min(L + 20 + width);
        }
        let rows = self.segment_rows(r.right - r.left, items);
        let more = Self::segmented_height(rows) - Self::segmented_height(1);
        r.bottom += more;
        self.segments(r, rows, items, selected, enabled, hit);
        more
    }

    /// Whether every label of `items` fits a cell `width` wide at `px`,
    /// in the weight of the selected one, the widest.
    fn labels_fit(&self, items: &[&str], width: i32, px: i32) -> bool {
        items
            .iter()
            .all(|s| self.p.text_width(s, px, 600) + 4 <= width)
    }

    /// The size of a segmented choice's labels: 12, or 11 when one of
    /// them is too long for a cell `width` wide (narrow controls).
    fn segment_px(&self, items: &[&str], width: i32) -> i32 {
        if self.labels_fit(items, width, 12) {
            12
        } else {
            11
        }
    }

    /// The rows a segmented choice of `items` takes in `width`: one while
    /// every label fits its cell, in smaller letters if it must
    /// ([`Self::segment_px`]); else as many as show every label whole
    /// ([`Self::rows_for`]).
    fn segment_rows(&self, width: i32, items: &[&str]) -> i32 {
        let n = items.len().max(1) as i32;
        if self.labels_fit(items, (width - 4) / n, 11) {
            1
        } else {
            self.rows_for(width, items).max(2).min(n)
        }
    }

    /// A row with only a switch: the title and the description, which
    /// take the room up to it, and the switch at the card's right edge,
    /// where every switch that stands alone is.
    #[allow(clippy::too_many_arguments)]
    pub fn switch_item(
        &mut self,
        y: i32,
        title: &str,
        desc: &str,
        first: bool,
        on: bool,
        hit: Hit,
        enabled: bool,
    ) {
        let x = right() - 20 - 40;
        self.item_beside_color(
            y,
            title,
            desc,
            first,
            x,
            if enabled { self.c.text } else { self.c.muted },
        );
        self.toggle(x, y + SWITCH_TOP, on, hit, enabled);
    }

    /// The rows a segmented choice of `items` needs to show every label
    /// whole in `width`: one while each fits its equal share of it, else
    /// the fewest that do (one option per row at most).
    pub fn rows_for(&self, width: i32, items: &[&str]) -> i32 {
        let n = items.len().max(1) as i32;
        let widest = items
            .iter()
            .map(|s| self.p.text_width(s, 12, 600))
            .max()
            .unwrap_or(0)
            + 12;
        (1..=n)
            .find(|rows| (width - 4) / ((n + rows - 1) / rows) >= widest)
            .unwrap_or(n)
    }

    /// The height of a segmented choice of `rows` rows.
    pub fn segmented_height(rows: i32) -> i32 {
        4 + 28 * rows
    }

    /// [`Self::segmented`] wrapped onto `rows` rows (see [`Self::rows_for`]),
    /// for choices too many or too long for one: `r` is the whole control,
    /// [`Self::segmented_height`] tall. Each row shares its width between
    /// its options.
    pub fn segmented_rows(
        &mut self,
        r: Rect,
        rows: i32,
        items: &[&str],
        selected: Option<usize>,
        hit: impl Fn(usize) -> Hit,
    ) {
        self.segments(r, rows, items, selected, true, hit);
    }

    /// The options of a segmented choice on `rows` rows in `r`, the
    /// whole control. Not `enabled`: flat and grey, and no click targets.
    fn segments(
        &mut self,
        r: Rect,
        rows: i32,
        items: &[&str],
        selected: Option<usize>,
        enabled: bool,
        hit: impl Fn(usize) -> Hit,
    ) {
        let c = self.c;
        self.p.round(r, c.control, c.border);
        let n = items.len() as i32;
        let rows = rows.clamp(1, n.max(1));
        let per_row = ((n + rows - 1) / rows).max(1);
        let row_h = (r.bottom - r.top - 4) / rows;
        let px = self.segment_px(items, (r.right - r.left - 4) / per_row);
        let off = off_color(&c);
        for (i, label) in items.iter().enumerate() {
            let (row, col) = (i as i32 / per_row, i as i32 % per_row);
            // The last row may have fewer options, each wider.
            let in_row = per_row.min(n - row * per_row);
            let w = (r.right - r.left - 4) / in_row;
            let x = r.left + 2 + col * w;
            let top = r.top + 2 + row * row_h;
            let cell = rect(x, top, x + w, top + row_h);
            #[cfg(any(test, feature = "demo"))]
            {
                let wide = self.p.text_width(label, px, 600);
                if wide > w {
                    let cut = format!("{label:?}: {wide} wide in a cell of {w}");
                    CUT_LABELS.with(|c| c.borrow_mut().push(cut));
                }
            }
            if !enabled {
                if selected == Some(i) {
                    self.p.round(cell, off, off);
                }
                self.p.text(label, cell, px, 400, c.muted, CENTER);
                continue;
            }
            let h = hit(i);
            if selected == Some(i) {
                self.p.round(cell, c.accent, c.accent);
                self.p.text(label, cell, px, 600, text_on(c.accent), CENTER);
            } else {
                if self.hovered(h) {
                    self.p.round(cell, c.hover, c.hover);
                }
                self.p.text(label, cell, px, 400, c.text, CENTER);
                self.hit(cell, h);
            }
        }
    }

    /// The rows [`Self::checks`] needs to show every label of `items`
    /// whole in `width`: one while each box fits its equal share of it,
    /// else the fewest that do (one box per row at most).
    pub fn checks_rows(&self, width: i32, items: &[&str]) -> i32 {
        let n = items.len().max(1) as i32;
        let widest = items
            .iter()
            .map(|s| self.p.text_width(s, 12, 400))
            .max()
            .unwrap_or(0)
            + CHECK_MARK
            + CHECK_LABEL
            + 2 * CHECK_PAD;
        (1..=n)
            .find(|rows| {
                let per_row = (n + rows - 1) / rows;
                (width - CHECK_GAP * (per_row - 1)) / per_row >= widest
            })
            .unwrap_or(n)
    }

    /// The height of [`Self::checks`] of `rows` rows.
    pub fn checks_height(rows: i32) -> i32 {
        CHECK_H * rows + CHECK_GAP * (rows - 1).max(0)
    }

    /// Options any number of which can be on: separate boxes with a gap
    /// between them, each with a check square that is ticked when `on`,
    /// so it cannot be taken for a segmented choice of one. `r` is the
    /// whole control, [`Self::checks_height`] of `rows` tall (see
    /// [`Self::checks_rows`]); every box is as wide as the others. The
    /// box `locked` shows as on but cannot be clicked (the last one on,
    /// where one must stay).
    pub fn checks(
        &mut self,
        r: Rect,
        rows: i32,
        items: &[&str],
        on: impl Fn(usize) -> bool,
        locked: Option<usize>,
        hit: impl Fn(usize) -> Hit,
    ) {
        let c = self.c;
        let n = items.len() as i32;
        let rows = rows.clamp(1, n.max(1));
        let per_row = ((n + rows - 1) / rows).max(1);
        // The boxes of a row share its width to the pixel: the last ends
        // at the control's right edge.
        let span = r.right - r.left + CHECK_GAP;
        for (i, label) in items.iter().enumerate() {
            let (row, col) = (i as i32 / per_row, i as i32 % per_row);
            let x = r.left + col * span / per_row;
            let w = r.left + (col + 1) * span / per_row - CHECK_GAP - x;
            let top = r.top + row * (CHECK_H + CHECK_GAP);
            let cell = rect(x, top, x + w, top + CHECK_H);
            let h = hit(i);
            let (lit, fixed) = (on(i), locked == Some(i));
            let hover = !fixed && self.hovered(h);
            self.p
                .round(cell, if hover { c.hover } else { c.control }, c.border);
            // The square and the label, centred together in the box.
            let label_w = self.p.text_width(label, 12, 400);
            let room = w - 2 * CHECK_PAD;
            let content = (CHECK_MARK + CHECK_LABEL + label_w).min(room);
            let left = x + CHECK_PAD + (room - content) / 2;
            let mid = top + CHECK_H / 2;
            let square = rect(
                left,
                mid - CHECK_MARK / 2,
                left + CHECK_MARK,
                mid + CHECK_MARK / 2,
            );
            if lit {
                // One that cannot be turned off is paler.
                let fill = if fixed {
                    mix(c.control, c.accent, 0.55)
                } else {
                    c.accent
                };
                self.p.round_r(square, 3, fill, fill);
                self.p.icon(GLYPH_CHECK, square, 10, text_on(c.accent));
            } else {
                self.p.round_r(square, 3, c.card, c.muted);
            }
            self.text(
                label,
                rect(
                    left + CHECK_MARK + CHECK_LABEL,
                    top,
                    x + w - CHECK_PAD,
                    top + CHECK_H,
                ),
                12,
                400,
                c.text,
            );
            if !fixed {
                self.hit(cell, h);
            }
        }
    }

    pub fn toggle(&mut self, x: i32, y: i32, on: bool, hit: Hit, enabled: bool) -> Rect {
        let c = self.c;
        let r = rect(x, y, x + 40, y + 20);
        let off_color = if enabled {
            c.muted
        } else {
            mix(c.card, c.muted, 0.45)
        };
        if on && enabled {
            self.p.round_r(r, 10, c.accent, c.accent);
            self.p.ellipse(
                rect(x + 24, y + 4, x + 36, y + 16),
                Some(text_on(c.accent)),
                None,
            );
        } else {
            let fill = if enabled && self.hovered(hit) {
                c.hover
            } else if enabled {
                c.control
            } else {
                c.card
            };
            self.p.round_r(r, 10, fill, off_color);
            let knob = if on {
                rect(x + 24, y + 5, x + 34, y + 15)
            } else {
                rect(x + 5, y + 5, x + 15, y + 15)
            };
            self.p.ellipse(knob, Some(off_color), None);
        }
        if enabled {
            self.hit(rect(x - 4, y - 6, x + 44, y + 26), hit);
        }
        r
    }

    /// A horizontal slider over `track` (a line; the knob may stick out).
    /// One that is not `enabled` (the switch beside it is off) is flat:
    /// its track unfilled and its knob the track's colour, so nothing of
    /// it is in the accent or near it.
    pub fn slider(&mut self, track: Rect, scale: Scale, value: i32, id: Value, enabled: bool) {
        let c = self.c;
        let y = (track.top + track.bottom) / 2;
        let (x0, x1) = slider_ends(track);
        let kx = scale.knob(x0, x1, value);
        let on = if enabled { c.accent } else { off_color(&c) };
        self.p
            .round_r(rect(x0, y - 2, x1, y + 2), 2, c.border, c.border);
        if enabled {
            self.p
                .round_r(rect(x0, y - 2, kx.max(x0 + 1), y + 2), 2, on, on);
        }
        let r = KNOB_RADIUS;
        let knob = rect(kx - r, y - r, kx + r, y + r);
        self.p.ellipse(knob, Some(c.control), Some(c.border));
        let inner = if enabled && (self.hovered(Hit::Slider(id))) {
            6
        } else {
            5
        };
        self.p.ellipse(
            rect(kx - inner, y - inner, kx + inner, y + inner),
            Some(on),
            None,
        );
        if enabled {
            self.hit(
                rect(track.left, y - 12, track.right, y + 12),
                Hit::Slider(id),
            );
        }
    }

    pub fn field(&mut self, r: Rect, text: &str, id: Value, enabled: bool, editing: bool) {
        let c = self.c;
        let hover = enabled && self.hovered(Hit::Field(id));
        self.p
            .round(r, if hover { c.hover } else { c.control }, c.border);
        if enabled {
            self.p.fill(
                rect(r.left + 2, r.bottom - 2, r.right - 2, r.bottom),
                c.accent,
            );
        }
        if !editing {
            let color = if enabled { c.text } else { c.muted };
            self.p.text(
                text,
                rect(r.left + 8, r.top, r.right - 8, r.bottom),
                13,
                400,
                color,
                text::RIGHT | text::VCENTER | text::SINGLE_LINE,
            );
        }
        if enabled {
            self.hit(r, Hit::Field(id));
            self.fields.push((r, id));
        }
    }

    /// The field keys are typed into. Empty until clicked: the keys
    /// themselves show in the capture box next to it.
    pub fn combo_field(&mut self, r: Rect, editing: bool) {
        let c = self.c;
        let hit = Hit::Field(Value::Combo);
        let fill = if self.hovered(hit) {
            c.hover
        } else {
            c.control
        };
        self.p.round(r, fill, c.border);
        self.p.fill(
            rect(r.left + 2, r.bottom - 2, r.right - 2, r.bottom),
            c.accent,
        );
        if !editing {
            self.text(
                t().or_type_keys,
                rect(r.left + 10, r.top, r.right - 8, r.bottom),
                13,
                400,
                c.muted,
            );
        }
        self.hit(r, hit);
        self.fields.push((r, Value::Combo));
    }

    pub fn dropdown(&mut self, mut r: Rect, text: &str, hit: Hit, enabled: bool) {
        let c = self.c;
        if vertical_rows() && r.left < controls_left() {
            r.right = r.right.min(L + 20 + controls_width());
        }
        let hover = enabled && self.hovered(hit);
        self.p
            .round(r, if hover { c.hover } else { c.control }, c.border);
        let color = if enabled { c.text } else { c.muted };
        self.text(
            text,
            rect(r.left + 10, r.top, r.right - 28, r.bottom),
            13,
            400,
            color,
        );
        self.p.icon(
            GLYPH_DOWN,
            rect(r.right - 28, r.top, r.right - 6, r.bottom),
            10,
            c.muted,
        );
        if enabled {
            self.hit(r, hit);
        }
    }

    /// A slider with its number field on the right.
    pub fn slider_row(&mut self, s: &State, x0: i32, x1: i32, y: i32, id: Value, enabled: bool) {
        let n = match s.dragging {
            Some((d, drag)) if d == id => drag.value,
            _ => value_of(id, s),
        };
        let field = rect(x1 - 84, y, x1, y + 32);
        self.slider(
            rect(x0, y, field.left - 12, y + 32),
            scale_of(id, s),
            n,
            id,
            enabled,
        );
        let editing = s.edit.as_ref().is_some_and(|e| e.value == id);
        self.field(field, &value_text(id, n), id, enabled, editing);
    }

    /// One setting row in a list: title and description left, controls
    /// right. Returns the left edge of the control column.
    pub fn item(&self, y: i32, title: &str, desc: &str, first: bool) -> i32 {
        let x = controls_left();
        self.item_beside(y, title, desc, first, x);
        x
    }

    /// Below 612 logical pixels, a card stacks all its wide controls if
    /// any side-by-side description needs more than two lines.
    /// Call `control_top` for the control coordinates; `row` includes the
    /// same offset in both the measuring and painting pass.
    pub fn responsive_item(&self, y: i32, title: &str, desc: &str, first: bool) -> i32 {
        self.discover_description(desc);
        #[cfg(test)]
        FLOW.with(|f| {
            let f = f.borrow();
            if !f.discovering {
                ROW_LAYOUTS.with(|r| {
                    r.borrow_mut().push((
                        f.measuring,
                        f.cards,
                        vertical_rows(),
                        title.to_owned(),
                        desc.to_owned(),
                    ))
                });
            }
        });
        if !vertical_rows() {
            return self.item(y, title, desc, first);
        }
        self.item_beside(y, title, desc, first, right() + 4);
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.offset = (f.need - 16).max(36);
        });
        L + 20
    }

    /// Include a custom row description in its card discovery.
    pub fn discover_description(&self, desc: &str) {
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            if f.discovering
                && right() - L < 612
                && self
                    .p
                    .text_lines(desc, rect(L + 20, 0, controls_left() - 24, 0), 12, 400)
                    > 2
            {
                if let Some(i) = f.cards.checked_sub(1) {
                    f.stacked[i] = true;
                }
            }
        });
    }

    /// Reserve space after the row text for a badge before stacked controls.
    pub fn reserve_note(&self, text_end: i32) {
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.need = text_end + 20;
            if f.offset > 0 {
                f.offset = text_end + 4;
            }
        });
    }

    /// The row's control origin, before its usual 16-pixel inset.
    pub fn control_top(&self, y: i32) -> i32 {
        y + FLOW.with(|f| f.borrow().offset)
    }

    /// [`Self::item`] with the controls from `x` on. The title and the
    /// description are shown whole, on as many lines as they take beside
    /// the controls: [`Self::row`] then says how tall that makes the row.
    pub fn item_beside(&self, y: i32, title: &str, desc: &str, first: bool, x: i32) {
        self.item_beside_color(y, title, desc, first, x, self.c.text);
    }

    fn item_beside_color(
        &self,
        y: i32,
        title: &str,
        desc: &str,
        first: bool,
        x: i32,
        color: Color,
    ) {
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.offset = 0;
        });
        if !first {
            self.separator(y);
        }
        // Each text is measured in the box it is then drawn in, by what
        // draws it: the row is as tall as its lines, never one more or
        // one less.
        let (left, end) = (L + 20, x - 24);
        let title_box = rect(left, y + 14, end, y + 34);
        let title_lines = self.p.text_lines(title, title_box, 14, 600).max(1);
        if title_lines == 1 {
            self.text(title, title_box, 14, 600, color);
        } else {
            self.p.text(
                title,
                rect(left, y + 14, end, y + 16 + TITLE_LINE * title_lines),
                14,
                600,
                color,
                text::LEFT | text::WORD_BREAK,
            );
        }
        let top = y + 36 + TITLE_LINE * (title_lines - 1);
        let desc_lines = self.p.text_lines(desc, rect(left, top, end, top), 12, 400);
        self.muted(desc, rect(left, top, end, top + DESC_LINE * desc_lines + 4));
        let need = top - y + DESC_LINE * desc_lines + if desc_lines > 0 { 20 } else { ROW_PAD - 2 };
        FLOW.with(|f| f.borrow_mut().need = need);
    }
}

/// Where a switch that stands alone in its row begins, from the row's
/// top, and where it ends ([`Ui::row`]).
pub const SWITCH_TOP: i32 = 18;
pub const SWITCH_END: i32 = SWITCH_TOP + 20;
/// Where a row's 32-pixel control ends, from the row's top.
pub const CONTROL_END: i32 = 48;

/// What is on in a control that is switched off: between the border and
/// the muted text, nowhere near the accent.
fn off_color(c: &Colors) -> Color {
    mix(c.border, c.muted, 0.35)
}

/// The ends of a slider's track (the knob's centre at either end) within
/// its click target.
pub fn slider_ends(track: Rect) -> (i32, i32) {
    (track.left + 8, track.right - 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{colors, test_painter, Theme};
    use crate::i18n::{self, Lang};
    use crate::settings::{LAYOUT_MIN_WIDTH, RIGHT, WIDTH};

    fn ui(p: &Painter) -> Ui<'_> {
        Ui {
            p,
            c: colors(Theme {
                dark: true,
                accent: Color(0xd77800),
            }),
            hover: None,
            targets: Vec::new(),
            fields: Vec::new(),
            clip_top: 0,
            page_end: 0,
        }
    }

    /// Lays out as a window `width` wide does.
    fn window(width: i32) {
        RIGHT.with(|r| r.set(width - 24));
    }

    /// The room a row's text has beside its controls.
    fn text_width() -> i32 {
        controls_left() - 24 - (L + 20)
    }

    /// `words` words of five letters.
    fn words(words: usize) -> String {
        vec!["lorem"; words].join(" ")
    }

    /// The lines `s` takes in `width` when a word that does not fit the
    /// rest of a line starts the next, by the widths of its words: what
    /// wrapping between words comes to, worked out apart from the
    /// painter's own count.
    fn lines_by_words(p: &Painter, s: &str, px: i32, weight: i32, width: i32) -> i32 {
        let space = p.text_width(" ", px, weight);
        let (mut lines, mut used) = (1, 0);
        for word in s.split_whitespace() {
            let w = p.text_width(word, px, weight);
            if used > 0 && used + space + w > width {
                lines += 1;
                used = w;
            } else {
                used += if used > 0 { space } else { 0 } + w;
            }
        }
        lines
    }

    /// `n` labels, each the longest that fits a cell `cell` wide in the
    /// small letters of a narrow choice, and `extra` letters longer.
    fn labels_filling(p: &Painter, cell: i32, n: usize, extra: usize) -> Vec<String> {
        let fits = |len: &usize| p.text_width(&"n".repeat(*len), 11, 600) + 4 <= cell;
        let len = (1..200).take_while(fits).last().unwrap_or(1);
        vec!["n".repeat(len + extra); n]
    }

    #[test]
    fn card_width_belongs_to_the_card_in_either_order() {
        window(800);
        let p = test_painter(96);
        let mut ui = ui(&p);
        for order in [[false, true], [true, false]] {
            let mut pass = 0;
            measure(&mut ui, |ui| {
                for (i, long) in order.into_iter().enumerate() {
                    let top = 100 + i as i32 * 400;
                    let card = ui.card(rect(L, top, right(), top));
                    ui.responsive_item(
                        top,
                        "Title",
                        &if long { words(70) } else { "Short.".into() },
                        true,
                    );
                    if pass > 0 {
                        assert_eq!(card.controls_width(), if long { 472 } else { 245 });
                    }
                    ui.card_end(top + ui.row(CONTROL_END));
                }
                pass += 1;
            });
        }
    }

    #[test]
    fn boxed_controls_share_gaps_and_slider_switch_centres() {
        let p = test_painter(96);
        let info = rzproto::catalog::by_pid(0x00e2).unwrap();
        let state = crate::settings::tests::state_of(
            crate::settings::tests::pane_of(
                crate::settings::tests::dev_of(info, 1),
                None,
                crate::settings::Page::Sensor,
            ),
            Theme {
                dark: true,
                accent: Color(0xd77800),
            },
        );
        for width in [800, WIDTH] {
            window(width);
            let mut ui = ui(&p);
            measure(&mut ui, |ui| {
                ui.card(rect(L, 100, right(), 200));
                let x = ui.responsive_item(100, "Title", &words(70), true);
                let cy = ui.control_top(100);
                ui.dropdown(
                    rect(x, cy + 16, right() - 20, cy + 48),
                    "Choice",
                    Hit::Undo,
                    true,
                );
                let dropdown = ui.targets.last().unwrap().0;
                let more = ui.segmented(
                    rect(x, cy + 16, right() - 20, cy + 48),
                    &["A", "B"],
                    Some(0),
                    |_| Hit::Redo,
                );
                assert_eq!(more, 0);
                let segments = ui.targets.last().unwrap().0;
                ui.toggle(x, cy + 22, true, Hit::AngleOn, true);
                let switch = ui.targets.last().unwrap().0;
                ui.slider_row(&state, x + 52, right() - 20, cy + 16, Value::Sleep, true);
                let field = ui.fields.last().unwrap().0;
                let track = ui
                    .targets
                    .iter()
                    .rev()
                    .find(|(_, h)| *h == Hit::Slider(Value::Sleep))
                    .unwrap()
                    .0;
                assert_eq!(
                    (switch.top + switch.bottom) / 2,
                    (track.top + track.bottom) / 2
                );
                assert_eq!((dropdown.top, dropdown.bottom), (field.top, field.bottom));
                assert_eq!(
                    (segments.top, segments.bottom),
                    (field.top + 2, field.bottom - 2)
                );
                let end = 100 + ui.row(CONTROL_END);
                if vertical_rows() {
                    let text_end = FLOW.with(|f| 100 + f.borrow().need - 20);
                    for box_rect in [dropdown, field] {
                        assert_eq!(box_rect.top - text_end, 20);
                        assert_eq!(end - box_rect.bottom, 16);
                    }
                }
                ui.card_end(end);
            });
        }
    }

    #[test]
    fn card_need_controls_badges_and_short_choices() {
        use crate::settings::sections::info;
        window(800);
        let p = test_painter(96);
        let mut ui = ui(&p);
        let long = words(70);
        measure(&mut ui, |ui| {
            ui.card(rect(L, 100, right(), 400));
            let x = ui.responsive_item(100, "Title", &long, true);
            let cy = ui.control_top(100);
            ui.dropdown(
                rect(x, cy + 16, right() - 20, cy + 48),
                "Choice",
                Hit::Undo,
                true,
            );
            if vertical_rows() {
                assert_eq!(ui.targets.last().unwrap().0.right - x, controls_width());
            }
            let more = ui.segmented(
                rect(x, cy + 16, right() - 20, cy + 48),
                &["UHD", "FHD"],
                Some(0),
                |_| Hit::Redo,
            );
            assert_eq!(more, 0);
            if vertical_rows() {
                assert_eq!(ui.targets.last().unwrap().0.right, 526);
                let info = rzproto::catalog::by_pid(0x00e2).unwrap();
                let dev = crate::settings::tests::dev_of(info, 1);
                let state = crate::settings::tests::state_of(
                    crate::settings::tests::pane_of(dev, None, crate::settings::Page::Sensor),
                    Theme {
                        dark: true,
                        accent: Color(0xd77800),
                    },
                );
                ui.slider_row(&state, x, right() - 20, cy + 16, Value::Sleep, true);
                let _track = ui
                    .targets
                    .iter()
                    .rev()
                    .find(|(_, h)| *h == Hit::Slider(Value::Sleep))
                    .unwrap()
                    .0;
                let lines =
                    ui.p.text_lines(&long, rect(L + 20, 0, right() - 20, 0), 12, 400);
                let description_bottom = 100 + 36 + 16 * lines;
                assert_eq!(
                    ui.fields.last().unwrap().0.top - description_bottom,
                    20,
                    "number field has the same visible gap as the dropdown"
                );
                assert_eq!(ui.fields.last().unwrap().0.right, right() - 20);
            }
            let y = 100 + ui.row(CONTROL_END);
            let width = right() - L - 40;
            for lines in [1, 2] {
                let desc = (1..100)
                    .map(words)
                    .find(|d| ui.wrapped_lines(d, 12, 400, width) == lines)
                    .unwrap();
                let (x, badge) = info::untested_item(ui, y, "Title", &desc, false, true);
                let cy = ui.control_top(y);
                ui.dropdown(
                    rect(x, cy + 16, right() - 20, cy + 48),
                    "Choice",
                    Hit::Undo,
                    true,
                );
                if vertical_rows() {
                    let control = ui.targets.last().unwrap().0;
                    let text_end = y + 36 + lines * 16;
                    assert_eq!(control.top - text_end, 20);
                    let height = ui.row(CONTROL_END.max(badge));
                    assert_eq!(y + height - control.bottom, 16);
                    assert_eq!(height, 36 + lines * 16 + 20 + 32 + 16);
                }
            }
            ui.card_end(y + ui.row(CONTROL_END));
        });
        measure(&mut ui, |ui| {
            ui.card(rect(L, 100, right(), 200));
            let x = ui.responsive_item(100, "Title", "Short.", true);
            assert_eq!(x, controls_left());
            assert_eq!(ui.control_top(100), 100);
            ui.card_end(100 + ui.row(CONTROL_END));
        });
    }

    #[test]
    fn stacked_receiver_dropdowns_end_at_the_shared_edge() {
        window(800);
        let p = test_painter(96);
        let mut ui = ui(&p);
        let info = rzproto::catalog::by_pid(rzproto::PID_DONGLE).unwrap();
        let mut view = crate::model::DeviceView::new(info);
        view.dongle_leds = Some([rzproto::LedMode::Battery; 3]);
        let state = crate::settings::tests::state_of(
            crate::settings::tests::pane_of(
                crate::settings::tests::dev_of(info, 1),
                None,
                crate::settings::Page::Power,
            ),
            Theme {
                dark: true,
                accent: Color(0xd77800),
            },
        );
        measure(&mut ui, |ui| {
            ui.card(rect(L, 100, right(), 100));
            ui.responsive_item(100, "Title", &words(70), true);
            let y = 100 + ui.row(CONTROL_END);
            let (bottom, _) = crate::settings::sections::dongle::draw(ui, &state, &view, y, false);
            if vertical_rows() {
                let leds: Vec<_> = ui
                    .targets
                    .iter()
                    .filter(|(_, h)| matches!(h, Hit::Led(_)))
                    .collect();
                assert_eq!(leds.len(), 3);
                for (r, _) in leds {
                    assert_eq!(r.left, L + 20 + 70);
                    assert_eq!(r.right, L + 20 + controls_width());
                }
            }
            ui.card_end(bottom);
        });
    }

    #[test]
    fn a_row_is_as_tall_as_its_text_or_its_controls() {
        let p = test_painter(96);
        let ui = ui(&p);
        window(WIDTH);
        // A line of description: the row every switch had.
        ui.item(100, "Title", "One line.", true);
        assert_eq!(ui.row(SWITCH_END), 72);
        assert_eq!(ui.row(CONTROL_END), 72);
        // Taller controls: they decide, with the room under them.
        assert_eq!(ui.row(88), 88 + ROW_PAD);
        // A description of several lines: every one of them counts.
        let long = words(60);
        let lines = ui.wrapped_lines(&long, 12, 400, text_width());
        assert!(lines >= 4, "{lines} lines");
        ui.item(100, "Title", &long, true);
        assert_eq!(ui.row(CONTROL_END), 36 + DESC_LINE * lines + 20);
        // A title too long for a line wraps, and moves the description
        // down by its other lines.
        let title = words(12);
        let title_lines = ui.wrapped_lines(&title, 14, 600, text_width());
        assert!(title_lines >= 2, "{title_lines} lines");
        ui.item(100, &title, "One line.", true);
        assert_eq!(
            ui.row(0),
            36 + TITLE_LINE * (title_lines - 1) + DESC_LINE + 20
        );
        // No description: the title alone.
        ui.item(100, "Title", "", true);
        assert_eq!(ui.row(0), 36 + ROW_PAD - 2);
    }

    /// The lines a text is measured to take are the lines it is drawn
    /// on: to the pixel of its box's width, not two short of it, which
    /// made a row a line taller than its description.
    #[test]
    fn text_is_measured_as_it_is_drawn() {
        let p = test_painter(96);
        let ui = ui(&p);
        let text = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do";
        // Two words fill the first line to the pixel: the third starts
        // the second, and nothing before it does.
        let two = p.text_width("lorem ipsum", 12, 400);
        let lines = |width: i32| p.text_lines(text, rect(10, 0, 10 + width, 0), 12, 400);
        assert_eq!(lines(two), lines_by_words(&p, text, 12, 400, two));
        let pair = |width: i32| p.text_lines("lorem ipsum", rect(0, 0, width, 0), 12, 400);
        assert_eq!((pair(two), pair(two - 1)), (1, 2), "a pixel less breaks");
        for width in (40..400).step_by(7) {
            assert_eq!(
                lines(width),
                lines_by_words(&p, text, 12, 400, width),
                "{width} wide"
            );
        }
        assert_eq!(p.text_lines("", rect(0, 0, 100, 0), 12, 400), 0);
        // The rows reported a line too tall, in a narrow window: each is
        // as tall as the lines its description is drawn on.
        let _lang = i18n::lock_lang();
        for lang in [Lang::En, Lang::Pl] {
            i18n::set(lang);
            let t = t();
            for width in [LAYOUT_MIN_WIDTH, 960, WIDTH] {
                window(width);
                for (title, desc) in [
                    (t.gpu_mode, t.gpu_mode_desc),
                    (t.panel_mode, t.panel_mode_desc),
                    (t.fn_key, t.fn_key_desc),
                ] {
                    let by_words = lines_by_words(&p, desc, 12, 400, text_width());
                    let drawn = ui.wrapped_lines(desc, 12, 400, text_width());
                    // Never more than its words take, wrapped only
                    // between them; the same without a hyphen, where a
                    // line may also end.
                    assert!(drawn <= by_words, "{lang:?} {width}: {desc}");
                    assert!(desc.contains('-') || drawn == by_words, "{desc}");
                    ui.item(100, title, desc, true);
                    assert_eq!(
                        ui.row(0),
                        36 + DESC_LINE * drawn + 20,
                        "{lang:?} {width}: {title}"
                    );
                }
            }
        }
    }

    /// A choice whose labels do not fit one row, even in small letters,
    /// takes more rows: the control grows down by them, and the row with
    /// it. No label is cut off.
    #[test]
    fn a_choice_too_long_for_a_row_takes_more_rows() {
        let p = test_painter(96);
        let mut ui = ui(&p);
        let _ = take_cut_labels();
        for width in [LAYOUT_MIN_WIDTH, WIDTH] {
            window(width);
            let x = controls_left();
            let bar = rect(x, 116, right() - 20, 148);
            let cell = (bar.right - bar.left - 4) / 4;
            // Labels that just fit: one row, as tall as it was drawn.
            let fit = labels_filling(&p, cell, 4, 0);
            let fit: Vec<&str> = fit.iter().map(String::as_str).collect();
            ui.targets.clear();
            assert_eq!(ui.segmented(bar, &fit, Some(0), Hit::Poll), 0, "{width}");
            assert!(ui.targets.iter().all(|(r, _)| r.bottom <= bar.bottom));
            // A letter more: two rows of two, 28 more.
            let long = labels_filling(&p, cell, 4, 1);
            let long: Vec<&str> = long.iter().map(String::as_str).collect();
            ui.targets.clear();
            let more = ui.segmented(bar, &long, Some(0), Hit::Poll);
            assert_eq!(more, Ui::segmented_height(2) - 32, "{width}");
            let lowest = ui.targets.iter().map(|(r, _)| r.bottom).max();
            assert_eq!(lowest, Some(bar.bottom + more - 2));
            assert_eq!(ui.targets.len(), 3);
            // Its row ends under it.
            ui.item(100, "Title", "One line.", true);
            assert_eq!(ui.row(CONTROL_END + more), CONTROL_END + more + ROW_PAD);
            // Switched off it is as tall, and takes no click.
            ui.targets.clear();
            assert_eq!(ui.segmented_if(bar, &long, Some(0), false, Hit::Poll), more);
            assert!(ui.targets.is_empty());
            // Behind a switch the choice is narrower: it wraps sooner.
            let narrow = rect(x + 52, 116, right() - 20, 148);
            assert!(ui.segmented(narrow, &fit, None, Hit::Poll) > 0);
            assert_eq!(take_cut_labels(), Vec::<String>::new(), "{width}");
        }
        // One longer than the whole control cannot be shown whole: it
        // is told, so that a test of the pages sees it.
        window(WIDTH);
        let bar = rect(controls_left(), 116, right() - 20, 148);
        let endless = "n".repeat(120);
        let more = ui.segmented(bar, &[&endless, "b"], None, Hit::Poll);
        assert_eq!(more, 28);
        assert_eq!(take_cut_labels().len(), 1);
    }

    #[test]
    fn a_narrow_window_narrows_the_controls_not_only_the_text() {
        window(WIDTH);
        assert_eq!(controls_width(), CONTROLS_MAX);
        let wide = text_width();
        window(LAYOUT_MIN_WIDTH);
        assert!((CONTROLS_MIN..CONTROLS_MAX).contains(&controls_width()));
        // The text keeps most of a line: more than the 148 a fixed
        // column of controls left it.
        assert!(text_width() >= 200, "{} for the text", text_width());
        assert!(text_width() < wide);
        // A description takes more lines there, and its row grows.
        let p = test_painter(96);
        let ui = ui(&p);
        let desc = words(30);
        ui.item(100, "Title", &desc, true);
        let narrow = ui.row(CONTROL_END);
        window(WIDTH);
        ui.item(100, "Title", &desc, true);
        assert!(narrow > ui.row(CONTROL_END));
    }

    #[test]
    fn a_measured_card_ends_where_its_rows_do() {
        let p = test_painter(96);
        let mut ui = ui(&p);
        window(WIDTH);
        let long = words(60);
        let mut ends = Vec::new();
        measure(&mut ui, |ui| {
            // Drawn for the 96 a row once had.
            ui.card(rect(L, 100, right(), 196));
            let x = ui.item(100, "Title", &long, true);
            ui.hit(rect(x, 116, right() - 20, 148), Hit::Undo);
            let end = 100 + ui.row(CONTROL_END);
            ends.push(ui.card_end(end));
            // A card whose section says nothing keeps its own end.
            ui.card(rect(L, end + 12, right(), end + 112));
            ends.push(end + 112);
        });
        // Discovery, measurement and paint agree; only paint keeps targets.
        assert_eq!(ends.len(), 6);
        assert_eq!(ends[..2], ends[2..4]);
        assert_eq!(ends[..2], ends[4..]);
        assert!(ends[0] > 196, "the card grew with its text: {}", ends[0]);
        assert_eq!(ui.page_end, ends[1]);
        assert_eq!(ui.targets.len(), 1);
        // Nothing of it is left for the next page: a card drawn without
        // measuring ends where it says.
        ui.page_end = 0;
        ui.card(rect(L, 100, right(), 150));
        assert_eq!(ui.page_end, 150);
    }

    #[test]
    fn what_is_switched_off_takes_no_click() {
        let p = test_painter(96);
        let mut ui = ui(&p);
        window(WIDTH);
        let x = controls_left();
        let bar = rect(x, 16, right() - 20, 48);
        // On: every option but the selected one can be clicked.
        let more = ui.segmented_if(bar, &["1", "2", "3"], Some(0), true, Hit::Poll);
        assert_eq!((more, ui.targets.len()), (0, 2));
        ui.targets.clear();
        // Off: none, selected or not.
        let off = ui.segmented_if(bar, &["1", "2", "3"], Some(0), false, Hit::Poll);
        let none = ui.segmented_if(bar, &["1", "2", "3"], None, false, Hit::Poll);
        assert_eq!((off, none), (0, 0));
        assert!(ui.targets.is_empty());
        let scale = Scale::linear(0, 100);
        ui.slider(bar, scale, 50, Value::Angle, false);
        assert!(ui.targets.is_empty());
        ui.slider(bar, scale, 50, Value::Angle, true);
        assert_eq!(
            ui.targets,
            [(rect(x, 20, right() - 20, 44), Hit::Slider(Value::Angle))]
        );
        // What shows as on in one that is off is not the accent, nor the
        // text's grey.
        let off = off_color(&ui.c);
        assert!(off != ui.c.accent && off != ui.c.muted && off != ui.c.control);
    }

    #[test]
    fn a_switch_alone_is_at_the_cards_right_edge() {
        let p = test_painter(96);
        let mut ui = ui(&p);
        for width in [LAYOUT_MIN_WIDTH, WIDTH] {
            window(width);
            ui.targets.clear();
            ui.switch_item(100, "Title", "One line.", true, true, Hit::Autostart, true);
            let (r, hit) = ui.targets[0];
            assert_eq!(hit, Hit::Autostart);
            // The switch is 40 wide, its target 4 more on either side.
            assert_eq!((r.left, r.right), (right() - 64, right() - 16), "{width}");
            assert_eq!(ui.row(SWITCH_END), 72);
        }
    }
}
