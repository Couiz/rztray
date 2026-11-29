//! The flyout's polling rate choice (`Polling`), in whichever encoding
//! the device takes (`00/05`, `00/0e`, `00/40`): the rates come from the
//! entry, up to 8000 Hz on mice and keyboards alike.

#[cfg(windows)]
use rzproto::cap;

#[cfg(windows)]
use super::redraw;
use super::{Hit, LINE, PAD, WIDTH};
use crate::devices::View;
#[cfg(windows)]
use crate::devices::{self, Bound};
use crate::gfx::{rect, text, Colors, Painter, Rect};
use crate::i18n::t;

pub struct Layout {
    label: Rect,
    bar: Rect,
    pub segments: Vec<Rect>,
    rates: &'static [u16],
}

/// One segment per rate in `row`.
pub fn layout(label: Rect, row: i32, rates: &'static [u16]) -> Layout {
    let n = rates.len() as i32;
    let seg = (WIDTH - 2 * PAD) / n;
    Layout {
        label,
        bar: rect(PAD, row, PAD + seg * n, row + 32),
        segments: (0..n)
            .map(|i| rect(PAD + i * seg, row, PAD + (i + 1) * seg, row + 32))
            .collect(),
        rates,
    }
}

/// The polling rates and their label.
pub fn draw(p: &Painter, v: &View, l: &Layout, c: &Colors, hover: Option<Hit>) {
    let text = t();
    p.text(text.polling_rate_hz, l.label, 12, 400, c.muted, LINE);
    p.round(l.bar, c.control, c.border);
    for (i, r) in l.segments.iter().enumerate() {
        let hz = l.rates[i];
        let label = hz.to_string();
        if v.snapshot.polling == Some(hz) {
            p.button(&label, *r, c, true, false);
        } else {
            if hover == Some(Hit::Poll(v.bound(), i)) {
                let inner = rect(r.left + 2, r.top + 2, r.right - 2, r.bottom - 2);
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
}

/// Sets the device's polling rate `i`.
#[cfg(windows)]
pub fn click(b: Bound, i: usize) {
    let Some(v) = devices::view_at(b) else { return };
    let Some(&hz) = v.quick.polling.and_then(|rates| rates.get(i)) else {
        return;
    };
    if v.snapshot.polling == Some(hz) {
        return;
    }
    devices::update_snapshot(b, |s| {
        s.polling = Some(hz);
        s.problem = None;
    });
    redraw();
    devices::change(b, move |s| cap::polling::set_rate(s, hz));
}
