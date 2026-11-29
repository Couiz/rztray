//! The Battery card ([`rzproto::catalog::Cap::Battery`]): first on Power
//! & device for a device whose battery rztray reads. A chart of the
//! level over the last day, week or month from the battery history
//! ([`crate::history`]), then the last charge and what was used since.
//! Under the pointer the chart says the time and the level there.
//!
//! Not read by the window: the history is what the tray's own battery
//! reads recorded. The card only looks at what is in memory; it follows
//! the page's width. What it works out of the history it keeps
//! ([`Kept`]) until the history, the range, the chart's place or the
//! minute changes: a paint in between works nothing out and does not
//! wait for the history.

use std::rc::Rc;

use super::super::widgets::Ui;
use super::super::{right, Hit, State, L};
use crate::devices;
use crate::gfx::{mix, rect, text, Rect};
use crate::history::{self, Run};
use crate::i18n::{self, t};
use crate::model::battery::{self, Charge, Line, Range, Use};

/// The title and the range choice.
const HEAD: i32 = 58;
/// The chart's own height.
const PLOT: i32 = 140;
/// The time labels under it.
const AXIS: i32 = 24;
/// What the lines mean.
const LEGEND: i32 = 26;
/// Last charge, and what was used since.
const ROW: i32 = 44;

/// The card's height.
pub const HEIGHT: i32 = HEAD + PLOT + AXIS + LEGEND + 2 * ROW + 6;

/// The local clock's time for `utc`, both in seconds since 1970.
pub(super) fn local(utc: i64) -> i64 {
    #[cfg(windows)]
    return utc + i64::from(crate::platform::utc_offset(utc));
    #[cfg(not(windows))]
    utc
}

/// What the card shows of a history, worked out while the history is
/// held and drawn after.
struct Shown {
    lines: Vec<Line>,
    /// The runs the lines are of ([`battery::from`]): what the pointer
    /// is told of a moment.
    runs: Vec<Run>,
    /// Whether the range has any read.
    any: bool,
    charge: Option<Charge>,
    usage: Option<Use>,
}

/// What the card last worked out, and what from. Kept with the window's
/// state while the window is open.
pub struct Kept {
    /// Whose history, at which [`history::revision`].
    unit: Option<history::Id>,
    revision: u64,
    range: Range,
    plot: Rect,
    /// The time it was worked out for: the card shows that moment.
    now: i64,
    /// `None`: no history in memory then.
    shown: Option<Rc<Shown>>,
}

impl Kept {
    /// Whether it is what the card would work out at `now` for the same
    /// history, range and rectangle: the history did not change, and it
    /// is the minute it was worked out in. Never before the time it was
    /// worked out for: the clock went back, and what it shows may be
    /// after the present.
    fn holds(
        &self,
        unit: Option<history::Id>,
        revision: u64,
        range: Range,
        plot: Rect,
        now: i64,
    ) -> bool {
        (self.unit, self.revision, self.range, self.plot) == (unit, revision, range, plot)
            && now >= self.now
            && now.div_euclid(60) == self.now.div_euclid(60)
    }
}

/// The card from `y`; returns its bottom. `dev` is the registry's view
/// of the open device: its history is its unit's, once a read of the
/// device's links as they are told which unit that is.
pub fn draw(ui: &mut Ui, s: &State, dev: &devices::View, y: i32) -> i32 {
    let text = t();
    let c = ui.c;
    let bottom = y + HEIGHT;
    ui.card(rect(L, y, right(), bottom));
    let (left, edge) = (L + 20, right() - 20);

    ui.text(
        text.battery_title,
        rect(left, y + 14, left + 200, y + 40),
        14,
        600,
        c.text,
    );
    let widest = text
        .battery_ranges
        .iter()
        .map(|r| ui.p.text_width(r, 12, 600))
        .max()
        .unwrap_or(0);
    let choice = rect(edge - 3 * (widest + 24) - 4, y + 12, edge, y + 44);
    let range = s.battery_range;
    // As wide as its names take: one row.
    ui.segmented_rows(
        choice,
        1,
        &text.battery_ranges,
        Some(range.index()),
        Hit::BatteryRange,
    );

    // The chart: the levels' labels left of it, the times under it.
    let label_w = ui.p.text_width("100%", 11, 400) + 8;
    let plot = rect(left + label_w, y + HEAD, edge, y + HEAD + PLOT);
    // Before the history is looked at: a change meanwhile is seen at
    // the next paint.
    let revision = history::revision();
    let clock = history::now();
    let (now, shown) = {
        let mut kept = s.kept.battery.borrow_mut();
        let held = kept
            .as_ref()
            .filter(|k| k.holds(dev.unit, revision, range, plot, clock))
            .map(|k| (k.now, k.shown.clone()));
        held.unwrap_or_else(|| {
            s.kept.renewed.set(true);
            let (now, from) = (clock, clock - range.seconds());
            let shown = dev.unit.and_then(|key| {
                history::view(key, |runs| {
                    let runs = &battery::by(runs, now);
                    let charge = battery::charges(runs).pop();
                    Rc::new(Shown {
                        lines: battery::lines(runs, from, now, plot),
                        runs: battery::from(runs, from).to_vec(),
                        any: battery::any_in(runs, from, now),
                        charge,
                        usage: battery::usage_since(runs, charge, now),
                    })
                })
            });
            *kept = Some(Kept {
                unit: dev.unit,
                revision,
                range,
                plot,
                now,
                shown: shown.clone(),
            });
            (now, shown)
        })
    };
    let from = now - range.seconds();

    let faint = mix(c.card, c.border, 0.55);
    for percent in [0, 25, 50, 75, 100] {
        let gy = plot.bottom - percent * PLOT / 100;
        let line = if percent == 0 { c.border } else { faint };
        ui.p.fill(rect(plot.left, gy, plot.right, gy + 1), line);
        if percent % 50 == 0 {
            ui.p.text(
                &format!("{percent}%"),
                rect(left, gy - 8, plot.left - 8, gy + 8),
                11,
                400,
                c.muted,
                text::RIGHT | text::VCENTER | text::SINGLE_LINE,
            );
        }
    }
    let label = |at: i64| match range {
        Range::Day => i18n::clock_text(local(at)),
        Range::Week | Range::Month => i18n::day_text(local(at)),
    };
    // Room for the widest label of the range, and air between two.
    let apart = ui.p.text_width(&label(now), 11, 400) + 24;
    let offset = (local(now) - now) as i32;
    for tick in battery::ticks(range, from, now, plot, apart, offset) {
        let x = tick.x.round() as i32;
        if x > plot.left && x < plot.right {
            ui.p.fill(rect(x, plot.top, x + 1, plot.bottom), faint);
        }
        let label = label(tick.at);
        let half = ui.p.text_width(&label, 11, 400) / 2 + 2;
        // A label that would stick out of the card is left out.
        if x - half >= left && x + half <= edge {
            ui.p.text(
                &label,
                rect(x - half, plot.bottom + 5, x + half, plot.bottom + 21),
                11,
                400,
                c.muted,
                text::CENTER | text::VCENTER | text::SINGLE_LINE,
            );
        }
    }

    let gap = mix(c.card, c.muted, 0.8);
    match shown.as_deref() {
        Some(shown) if shown.any => {
            for l in &shown.lines {
                let color = if l.charging { c.good } else { c.accent };
                if l.dashed {
                    let color = if l.charging { color } else { gap };
                    ui.p.dashed(&l.points, 2, color, 4.0, 4.0);
                } else {
                    ui.p.plot(&l.points, 2, color);
                }
            }
            // Under the pointer: the time there and the level then. The
            // dot (4 around a point of the plot) and the box stay inside
            // the target.
            let target = rect(plot.left - 5, plot.top - 5, plot.right + 5, plot.bottom + 5);
            ui.hit(target, Hit::BatteryChart);
            if ui.hovered(Hit::BatteryChart) {
                // A pointer nobody placed (a picture of the demo) is in
                // the middle.
                let x = s.pointer_x.unwrap_or((plot.left + plot.right) / 2);
                readout(ui, shown, range, plot, (from, now), x);
            }
        }
        // A history with nothing in this range, or none yet.
        other => {
            let line = match other {
                Some(_) => text.battery_no_data,
                None => text.battery_collecting,
            };
            ui.p.text(
                line,
                plot,
                13,
                400,
                c.muted,
                text::CENTER | text::VCENTER | text::SINGLE_LINE,
            );
        }
    }

    legend(ui, plot.left, y + HEAD + PLOT + AXIS, edge);

    let mut row = y + HEAD + PLOT + AXIS + LEGEND;
    let charge = shown.as_ref().and_then(|s| s.charge);
    let value = match &charge {
        Some(c) => i18n::charge_text(c, local),
        None => text.charge_none.to_string(),
    };
    item(ui, row, text.last_charge, &value, charge.is_some());
    row += ROW;
    let usage = shown.as_ref().and_then(|s| s.usage);
    let title = match usage {
        Some(Use::Since { charged: false, .. }) => text.since_records,
        _ => text.since_charge,
    };
    let value = match &usage {
        Some(u) => i18n::use_text(u, now),
        None => text.charge_none.to_string(),
    };
    item(ui, row, title, &value, usage.is_some());
    bottom
}

/// What the chart of `from` to `now` in `plot` says of the moment at
/// `x`: a mark down the chart, a dot on the line and the time with the
/// level, or that nobody read it then.
fn readout(ui: &Ui, shown: &Shown, range: Range, plot: Rect, (from, now): (i64, i64), x: i32) {
    let c = ui.c;
    let text = t();
    let x = x.clamp(plot.left, plot.right);
    let width = i64::from((plot.right - plot.left).max(1));
    let at = from + i64::from(x - plot.left) * (now - from) / width;
    ui.p.fill(
        rect(x, plot.top, x + 1, plot.bottom),
        mix(c.card, c.muted, 0.6),
    );
    let time = match range {
        Range::Day => i18n::clock_text(local(at)),
        Range::Week | Range::Month => i18n::day_time_text(local(at)),
    };
    // The box: beside the mark, right of it over the dot and left of it
    // under the dot (where the chart's top is too near), off a line
    // that goes down; in the middle and at the top without a level.
    let (label, top, side) = match battery::at(&shown.runs, at) {
        Some((level, charging)) => {
            let y = plot.bottom - i32::from(level) * PLOT / 100;
            let color = if charging { c.good } else { c.accent };
            ui.p.ellipse(rect(x - 4, y - 4, x + 4, y + 4), Some(color), Some(c.card));
            let label = if charging {
                format!("{time} \u{b7} {level}% \u{b7} {}", text.battery_legend[1])
            } else {
                format!("{time} \u{b7} {level}%")
            };
            if y - 32 >= plot.top {
                (label, y - 32, Some(true))
            } else {
                (label, y + 8, Some(false))
            }
        }
        None => (
            format!("{time} \u{b7} {}", text.battery_legend[2]),
            plot.top + 4,
            None,
        ),
    };
    let w = (ui.p.text_width(&label, 12, 400) + 18).min(plot.right - plot.left);
    let (after, before) = (x + 8, x - 8 - w);
    let left = match side {
        Some(true) if after + w <= plot.right => after,
        Some(true) => before,
        Some(false) if before >= plot.left => before,
        Some(false) => after,
        None => x - w / 2,
    }
    .clamp(plot.left, plot.right - w);
    let tip = rect(left, top, left + w, top + 24);
    ui.p.round(tip, c.control, c.border);
    ui.text(
        &label,
        rect(tip.left + 8, tip.top, tip.right - 6, tip.bottom),
        12,
        400,
        c.text,
    );
}

/// What the three kinds of line mean, from `x` on; as many as fit
/// before `edge`.
fn legend(ui: &Ui, x: i32, y: i32, edge: i32) {
    let c = ui.c;
    let names = t().battery_legend;
    let colors = [c.accent, c.good, mix(c.card, c.muted, 0.8)];
    let mut x = x;
    for (i, name) in names.iter().enumerate() {
        let w = ui.p.text_width(name, 11, 400);
        if x + 22 + w > edge {
            break;
        }
        let mid = (y + 9) as f32;
        let mark = [(x as f32, mid), ((x + 16) as f32, mid)];
        if i == 2 {
            ui.p.dashed(&mark, 2, colors[i], 4.0, 4.0);
        } else {
            ui.p.plot(&mark, 2, colors[i]);
        }
        ui.p.text(
            name,
            rect(x + 22, y, x + 22 + w + 4, y + 18),
            11,
            400,
            c.muted,
            text::LEFT | text::VCENTER | text::SINGLE_LINE,
        );
        x += 22 + w + 18;
    }
}

/// A row under the chart: its name left, what it says right.
fn item(ui: &Ui, y: i32, title: &str, value: &str, known: bool) {
    let c = ui.c;
    ui.separator(y);
    let (left, edge) = (L + 20, right() - 20);
    let title_w = ui.p.text_width(title, 13, 600) + 4;
    ui.text(
        title,
        rect(left, y, (left + title_w).min(edge), y + ROW),
        13,
        600,
        c.text,
    );
    let value_box: Rect = rect((left + title_w + 16).min(edge), y, edge, y + ROW);
    ui.p.text(
        value,
        value_box,
        13,
        400,
        if known { c.text } else { c.muted },
        text::RIGHT | text::VCENTER | text::SINGLE_LINE | text::ELLIPSIS,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_card_worked_out_holds_until_something_it_came_from_changes() {
        let unit = Some(history::Id::Session(history::Source { dev: 1, gen: 1 }));
        let other = Some(history::Id::Session(history::Source { dev: 2, gen: 1 }));
        let plot = rect(300, 100, 900, 240);
        // Worked out 20 s into a minute.
        let now = 1_800_000_020;
        let kept = Kept {
            unit,
            revision: 7,
            range: Range::Week,
            plot,
            now,
            shown: None,
        };
        let holds = |unit, revision, range, plot, now| kept.holds(unit, revision, range, plot, now);
        // The same paint again, and one later in the minute.
        assert!(holds(unit, 7, Range::Week, plot, now));
        assert!(holds(unit, 7, Range::Week, plot, now + 39));
        // The next minute, and a clock that went back, even by a second.
        assert!(!holds(unit, 7, Range::Week, plot, now + 40));
        assert!(!holds(unit, 7, Range::Week, plot, now - 1));
        // The history changed, or it is another's (or none's).
        assert!(!holds(unit, 8, Range::Week, plot, now));
        assert!(!holds(other, 7, Range::Week, plot, now));
        assert!(!holds(None, 7, Range::Week, plot, now));
        // Another range, and the chart somewhere else (the page
        // scrolled, the window another width).
        assert!(!holds(unit, 7, Range::Day, plot, now));
        assert!(!holds(unit, 7, Range::Week, rect(300, 52, 900, 192), now));
        assert!(!holds(unit, 7, Range::Week, rect(300, 100, 1200, 240), now));
    }
}
