//! The dongle's lights ([`rzproto::catalog::Cap::DongleLeds`]): what each
//! of the HyperSpeed dongle's three lights shows, a row of the Power &
//! device card. On the cable the row stays, disabled, saying to connect
//! through the dongle.

use rzproto::{CapKind, LedMode};

#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, rect};
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::model::dongle::DongleEdit;
use crate::model::DeviceView;
use crate::settings::pages;
use crate::settings::widgets::Ui;
#[cfg(windows)]
use crate::settings::{commit, menu, with};
use crate::settings::{right, Hit, State};

/// Whether the row shows: the lights were read, or this link has none
/// (another link of the device has them).
fn shown(v: &DeviceView) -> bool {
    v.dongle_leds.is_some() || !pages::has(v.info, CapKind::DongleLeds)
}

pub fn height(v: &DeviceView) -> i32 {
    if shown(v) {
        156
    } else {
        0
    }
}

/// The row from `y`; returns where it ends, and whether the card is
/// still empty.
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, y: i32, first: bool) -> (i32, bool) {
    if !shown(v) {
        return (y, first);
    }
    let c = colors(s.theme);
    let text = t();
    let leds = v.dongle_leds;
    let desc = if leds.is_none() {
        text.dongle_lights_wired
    } else {
        text.dongle_lights_desc
    };
    let x = ui.responsive_item(y, text.dongle_lights, desc, first);
    let cy = ui.control_top(y);
    for k in 0..3 {
        let ry = cy + 16 + k as i32 * 42;
        ui.text(
            &i18n::light(k + 1),
            rect(x, ry, x + 70, ry + 32),
            12,
            400,
            c.muted,
        );
        let name = leds
            .and_then(|l| LedMode::NAMES.iter().position(|(_, m)| *m == l[k]))
            .map_or("–", |i| text.led_modes[i]);
        ui.dropdown(
            rect(x + 70, ry, right() - 20, ry + 32),
            name,
            Hit::Led(k),
            leds.is_some(),
        );
    }
    (y + ui.row(16 + 2 * 42 + 32), false)
}

/// Clicks on the lights' drop-downs.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Led(k) = hit else { return };
    let Some(leds) = c.view.dongle_leds else {
        return;
    };
    let current = LedMode::NAMES.iter().position(|(_, m)| *m == leds[k]);
    if let Some(i) = menu(Hit::Led(k), &t().led_modes, current) {
        // Read again: results that came in while the menu was open may
        // have changed the other lights.
        let now = with(|s| s.pane()?.view.as_ref()?.dongle_leds).flatten();
        let Some(mut leds) = now else { return };
        leds[k] = LedMode::NAMES[i].1;
        commit(DongleEdit(leds).into());
    }
}
