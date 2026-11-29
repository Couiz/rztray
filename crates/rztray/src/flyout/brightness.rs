//! The flyout's brightness steps (`Lighting`): the brightness of the
//! device's main region ([`crate::model::lighting::quick_region`]), stored
//! by the device or applied by dimming its effect's colours.

#[cfg(windows)]
use super::redraw;
use super::{Hit, LINE, PAD, WIDTH};
use crate::devices::View;
#[cfg(windows)]
use crate::devices::{self, Bound};
use crate::gfx::{rect, text, Colors, Painter, Rect};
use crate::i18n::t;
use crate::model::lighting;

/// The flyout's brightness steps, in percent.
pub const BRIGHTNESS_STEPS: [u8; 5] = [0, 25, 50, 75, 100];

pub struct Layout {
    label: Rect,
    bar: Rect,
    pub steps: Vec<Rect>,
}

/// One segment per step in `row`.
pub fn layout(label: Rect, row: i32) -> Layout {
    let n = BRIGHTNESS_STEPS.len() as i32;
    let seg = (WIDTH - 2 * PAD) / n;
    Layout {
        label,
        bar: rect(PAD, row, PAD + seg * n, row + 32),
        steps: (0..n)
            .map(|i| rect(PAD + i * seg, row, PAD + (i + 1) * seg, row + 32))
            .collect(),
    }
}

/// The step that is the device's brightness: none when it was set to
/// something between them elsewhere (the slider of the settings window).
pub(super) fn step_of(brightness: u8) -> Option<usize> {
    BRIGHTNESS_STEPS.iter().position(|s| *s == brightness)
}

/// "Brightness · Logo · 70%": on a device with several LED regions which
/// one, and the brightness it has, a step or not.
pub(super) fn label(v: &View, brightness: u8) -> String {
    let text = t();
    match v.info.and_then(|i| lighting::quick_named(i.caps)) {
        Some(r) => format!(
            "{} · {} · {brightness}%",
            text.brightness,
            crate::i18n::region_name(&r)
        ),
        None => format!("{} · {brightness}%", text.brightness),
    }
}

/// The brightness steps and their label.
pub fn draw(p: &Painter, v: &View, l: &Layout, c: &Colors, hover: Option<Hit>) {
    let text = t();
    let Some(brightness) = v.snapshot.brightness else {
        return;
    };
    p.text(&label(v, brightness), l.label, 12, 400, c.muted, LINE);
    p.round(l.bar, c.control, c.border);
    let selected = step_of(brightness);
    for (i, r) in l.steps.iter().enumerate() {
        let label = if BRIGHTNESS_STEPS[i] == 0 {
            text.off.to_string()
        } else {
            format!("{}%", BRIGHTNESS_STEPS[i])
        };
        if selected == Some(i) {
            p.button(&label, *r, c, true, false);
        } else {
            let over = hover == Some(Hit::Brightness(v.bound(), i));
            let inner = rect(r.left + 2, r.top + 2, r.right - 2, r.bottom - 2);
            if over {
                p.round(inner, c.hover, c.hover);
            }
            p.text(
                &label,
                *r,
                12,
                400,
                c.text,
                text::CENTER | text::VCENTER | text::SINGLE_LINE,
            );
        }
    }
    if let Some(marker) = marker(l, brightness) {
        p.fill(marker, c.accent);
    }
}

/// Sets the brightness to step `i`.
#[cfg(windows)]
pub fn click(on: Bound, i: usize) {
    let Some(region) = devices::view_at(on).and_then(|v| v.quick.brightness) else {
        return;
    };
    let b = BRIGHTNESS_STEPS[i];
    devices::update_snapshot(on, |s| {
        s.brightness = Some(b);
        s.problem = None;
    });
    redraw();
    devices::change(on, move |s| lighting::set_brightness(s, region, b));
}

/// A visible marker centred at the actual value, only between steps.
pub(super) fn marker(l: &Layout, brightness: u8) -> Option<Rect> {
    if step_of(brightness).is_some() {
        return None;
    }
    let value = brightness.clamp(BRIGHTNESS_STEPS[0], *BRIGHTNESS_STEPS.last()?);
    let i = BRIGHTNESS_STEPS
        .windows(2)
        .position(|pair| value > pair[0] && value < pair[1])?;
    let center_of = |r: Rect| (r.left + r.right) / 2;
    let start = center_of(l.steps[i]);
    let end = center_of(l.steps[i + 1]);
    let center = start
        + (end - start) * i32::from(value - BRIGHTNESS_STEPS[i])
            / i32::from(BRIGHTNESS_STEPS[i + 1] - BRIGHTNESS_STEPS[i]);
    let left = (center - 6).clamp(l.bar.left, l.bar.right - 12);
    Some(rect(left, l.bar.bottom + 2, left + 12, l.bar.bottom + 5))
}
