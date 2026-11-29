//! The flyout's volume row (`Audio`): a speaker's own volume, a step down
//! or up at a time, and a clickable bar with its current level. The
//! finer slider is on the Audio page of the settings.

#[cfg(windows)]
use rzproto::cap::audio::{self, Level};
use rzproto::catalog::Span;

#[cfg(windows)]
use super::redraw;
use super::{Hit, LINE, PAD, WIDTH};
use crate::devices::View;
#[cfg(windows)]
use crate::devices::{self, Bound};
use crate::gfx::{rect, text, Colors, Painter, Rect};
use crate::i18n::t;

/// The steps from the lowest volume to the highest.
const STEPS: u16 = 10;

pub struct Layout {
    label: Rect,
    track: Rect,
    pub steps: Vec<Rect>,
    pub down: Rect,
    pub up: Rect,
}

/// "−", the level and "+" in `row`.
pub fn layout(label: Rect, row: i32) -> Layout {
    let right = WIDTH - PAD;
    Layout {
        steps: (0..=10)
            .map(|i| {
                let left = PAD + 52;
                let width = right - 52 - left;
                // Halfway between adjacent handle positions, rounded up.
                let start = if i == 0 {
                    -4
                } else {
                    ((2 * i - 1) * width + 19) / 20
                };
                let end = if i == 10 {
                    width + 4
                } else {
                    ((2 * i + 1) * width + 19) / 20
                };
                rect(left + start, row, left + end, row + 32)
            })
            .collect(),
        label,
        track: rect(PAD + 52, row + 13, right - 52, row + 19),
        down: rect(PAD, row, PAD + 40, row + 32),
        up: rect(right - 40, row, right, row + 32),
    }
}

/// The volume a step down or `up` from `now`: the nearest of the steps
/// of `range` in that direction, also from one between two, and never
/// past its ends. It is `now` only at an end.
pub(super) fn stepped(now: u8, range: Span<u8>, up: bool) -> u8 {
    let (min, max) = (u16::from(range.min), u16::from(range.max));
    if max <= min {
        return range.min;
    }
    // The volume of each step, rounded to the nearest the device takes:
    // a short range has the same one for several.
    let value = |step: u16| u16::from(at_step(range, usize::from(step)));
    let at = u16::from(now).clamp(min, max);
    let next = if up {
        (0..=STEPS).map(value).find(|v| *v > at)
    } else {
        (0..=STEPS).rev().map(value).find(|v| *v < at)
    };
    // Within `range`, so it fits.
    u8::try_from(next.unwrap_or(at)).unwrap_or(range.max)
}

/// The volume in percent of its range.
pub(super) fn percent(now: u8, range: Span<u8>) -> i32 {
    let span = i32::from(range.max) - i32::from(range.min);
    if span <= 0 {
        return 0;
    }
    ((i32::from(now) - i32::from(range.min)).clamp(0, span) * 100 + span / 2) / span
}

/// The volume `v` has in percent, once it was read.
fn level(v: &View) -> Option<i32> {
    Some(percent(v.snapshot.volume?, v.quick.volume?))
}

/// "Volume · 40%".
pub(super) fn label(v: &View) -> Option<String> {
    level(v).map(|pct| format!("{} · {pct}%", t().volume))
}

/// Whether a step in this direction can change the volume.
pub(super) fn can_step(v: &View, up: bool) -> bool {
    match (v.snapshot.volume, v.quick.volume) {
        (Some(now), Some(range)) => {
            if up {
                now < range.max
            } else {
                now > range.min
            }
        }
        _ => false,
    }
}

/// The volume row and its label.
pub fn draw(p: &Painter, v: &View, l: &Layout, c: &Colors, hover: Option<Hit>) {
    let (Some(pct), Some(label)) = (level(v), label(v)) else {
        return;
    };
    p.text(&label, l.label, 12, 400, c.muted, LINE);
    let b = v.bound();
    for (label, rect, up) in [("−", l.down, false), ("+", l.up, true)] {
        if can_step(v, up) {
            p.button(label, rect, c, false, hover == Some(Hit::Volume(b, up)));
        } else {
            p.round(rect, c.control, c.border);
            p.text(
                label,
                rect,
                13,
                400,
                c.muted,
                text::CENTER | text::VCENTER | text::SINGLE_LINE,
            );
        }
    }
    // The level: the track, and the accent as far as the volume goes,
    // from where that is as wide as the track is tall: its ends are round.
    let preview = match hover {
        Some(Hit::VolumeStep(on, step)) if on == b => v
            .quick
            .volume
            .map(|range| percent(at_step(range, step), range)),
        _ => None,
    };
    p.round(
        l.track,
        if preview.is_some() {
            c.hover
        } else {
            c.control
        },
        c.border,
    );
    let width = (l.track.right - l.track.left) * pct / 100;
    if width >= l.track.bottom - l.track.top {
        let filled = rect(
            l.track.left,
            l.track.top,
            l.track.left + width,
            l.track.bottom,
        );
        p.round(filled, c.accent, c.accent);
    }
    let x = l.track.left + (l.track.right - l.track.left) * pct / 100;
    p.round(
        rect(x - 4, l.track.top - 6, x + 4, l.track.bottom + 6),
        c.accent,
        c.accent,
    );
    if let Some(pct) = preview {
        let x = l.track.left + (l.track.right - l.track.left) * pct / 100;
        p.fill(
            rect(x - 1, l.track.top - 6, x + 2, l.track.bottom + 6),
            c.text,
        );
    }
}

/// A tenth of the device range, rounded to its integer units.
pub(super) fn at_step(range: Span<u8>, step: usize) -> u8 {
    let span = u16::from(range.max.saturating_sub(range.min));
    (u16::from(range.min) + (step.min(10) as u16 * span + STEPS / 2) / STEPS) as u8
}

/// Chooses a tenth of the advertised range, only for a current, read device.
#[cfg(windows)]
pub fn click_step(on: Bound, step: usize) {
    let Some(v) = devices::view_at(on) else {
        return;
    };
    let (Some(now), Some(range)) = (v.snapshot.volume, v.quick.volume) else {
        return;
    };
    set(on, now, at_step(range, step));
}

/// Turns the volume a step down or `up`.
#[cfg(windows)]
pub fn click(on: Bound, up: bool) {
    let Some(v) = devices::view_at(on) else {
        return;
    };
    if !can_step(&v, up) {
        return;
    }
    let (Some(now), Some(range)) = (v.snapshot.volume, v.quick.volume) else {
        return;
    };
    let level = stepped(now, range, up);
    set(on, now, level);
}

/// Updates the preview and queues the existing write; an unchanged level does nothing.
#[cfg(windows)]
fn set(on: Bound, now: u8, level: u8) {
    if level == now {
        return;
    }
    devices::update_snapshot(on, |s| {
        s.volume = Some(level);
        s.problem = None;
    });
    redraw();
    devices::change(on, move |s| audio::set_level(s, Level::Volume, level));
}
