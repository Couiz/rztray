//! Rows of the Power & device card after the power settings: smart
//! dimming ([`rzproto::catalog::Cap::SmartDimming`]), a keyboard's
//! indicator light ([`rzproto::catalog::Cap::IndicatorLed`]), and what
//! the device only reports: its low-power state, a Naga's side plate and
//! a keyboard's wrist rest. Each shows once read.

#[cfg(windows)]
use rzproto::cap::power::SmartDimming;

#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t};
use crate::model::power_extras::{dim_index, indicator_index, ExtrasView};
#[cfg(windows)]
use crate::model::power_extras::{ExtrasEdit, DIM_LEVELS, INDICATOR_MODES};
use crate::model::DeviceView;
use crate::settings::widgets::{Ui, CONTROL_END};
#[cfg(windows)]
use crate::settings::{commit, menu, with};
use crate::settings::{right, Hit};

/// A control of these rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtrasHit {
    SmartDimOn,
    /// A smart dimming level, by index in [`DIM_LEVELS`].
    SmartDimLevel(usize),
    Indicator,
}

fn rows(e: &ExtrasView) -> i32 {
    [
        e.smart_dimming.is_some(),
        e.indicator.is_some(),
        e.low_power.is_some(),
        e.side_plate.is_some(),
        e.wrist_rest.is_some(),
    ]
    .into_iter()
    .filter(|r| *r)
    .count() as i32
}

/// How tall the rows are: 96 for each setting read.
pub fn height(v: &DeviceView) -> i32 {
    96 * rows(&v.extras)
}

/// The rows from `y`; `first` when they start the card. Returns where
/// they end, and whether the card is still empty.
pub fn draw(ui: &mut Ui, v: &DeviceView, y: i32, first: bool) -> (i32, bool) {
    let text = t();
    let e = &v.extras;
    let (mut y, mut first) = (y, first);

    if let Some(d) = e.smart_dimming {
        let x = ui.responsive_item(y, text.smart_dimming, text.smart_dimming_desc, first);
        let cy = ui.control_top(y);
        ui.toggle(
            x,
            cy + 22,
            d.enabled,
            Hit::Extras(ExtrasHit::SmartDimOn),
            true,
        );
        // The level only matters while smart dimming is on.
        let more = ui.segmented_if(
            rect(x + 52, cy + 16, right() - 20, cy + 48),
            &text.smart_dim_levels,
            dim_index(d.level),
            d.enabled,
            |i| Hit::Extras(ExtrasHit::SmartDimLevel(i)),
        );
        y += ui.row(CONTROL_END + more);
        first = false;
    }

    if let Some(mode) = e.indicator {
        let x = ui.responsive_item(y, text.indicator_led, text.indicator_led_desc, first);
        let cy = ui.control_top(y);
        let name = indicator_index(mode).map_or(text.unknown_mode, |i| text.indicator_modes[i]);
        ui.dropdown(
            rect(x, cy + 16, right() - 20, cy + 48),
            name,
            Hit::Extras(ExtrasHit::Indicator),
            true,
        );
        y += ui.row(CONTROL_END);
        first = false;
    }

    // What the device reports: a line of text where a control would be.
    let reports = [
        e.low_power.map(|on| {
            (
                text.low_power_state,
                text.low_power_state_desc,
                if on {
                    text.low_power_on
                } else {
                    text.low_power_off
                }
                .to_string(),
            )
        }),
        e.side_plate.map(|p| {
            (
                text.side_plate,
                text.side_plate_desc,
                i18n::side_plate_name(p),
            )
        }),
        e.wrist_rest.map(|w| {
            (
                text.wrist_rest,
                text.wrist_rest_desc,
                i18n::wrist_rest_state(w).to_string(),
            )
        }),
    ];
    for (title, desc, value) in reports.into_iter().flatten() {
        let x = ui.responsive_item(y, title, desc, first);
        let cy = ui.control_top(y);
        ui.text(
            &value,
            rect(x, cy + 16, right() - 20, cy + 48),
            13,
            400,
            ui.c.text,
        );
        y += ui.row(CONTROL_END);
        first = false;
    }
    (y, first)
}

/// Clicks on the smart dimming switch and levels and the indicator menu.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Extras(hit) = hit else { return };
    let e = &c.view.extras;
    match hit {
        ExtrasHit::SmartDimOn => {
            if let Some(d) = e.smart_dimming {
                commit(
                    ExtrasEdit::SmartDimming(SmartDimming {
                        enabled: !d.enabled,
                        ..d
                    })
                    .into(),
                );
            }
        }
        ExtrasHit::SmartDimLevel(i) => {
            if let (Some(d), Some(&level)) = (e.smart_dimming, DIM_LEVELS.get(i)) {
                commit(ExtrasEdit::SmartDimming(SmartDimming { level, ..d }).into());
            }
        }
        ExtrasHit::Indicator => {
            let Some(mode) = e.indicator else { return };
            let picked = menu(
                Hit::Extras(ExtrasHit::Indicator),
                &t().indicator_modes,
                indicator_index(mode),
            );
            // The view may have changed while the menu was open.
            let still = with(|s| s.pane()?.view.as_ref()?.extras.indicator).flatten();
            if let (Some(i), Some(_)) = (picked, still) {
                commit(ExtrasEdit::Indicator(INDICATOR_MODES[i]).into());
            }
        }
    }
}
