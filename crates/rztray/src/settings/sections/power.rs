//! Power settings ([`rzproto::catalog::Cap::Sleep`],
//! [`rzproto::catalog::Cap::Dim`], [`rzproto::catalog::Cap::LowBattery`]):
//! rows of the Power & device card. Each shows once read; sleep and
//! dimming have an on/off toggle when the device can turn them off.

use rzproto::catalog::Category;

#[cfg(windows)]
use super::Ctx;
use crate::i18n::t;
#[cfg(windows)]
use crate::model::power::PowerEdit;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::{Ui, CONTROL_END};
use crate::settings::{right, Hit, State, Value};

/// How tall the rows are: 96 for each setting read.
pub fn height(v: &DeviceView) -> i32 {
    let p = &v.power;
    let rows = [p.sleep.is_some(), p.dim.is_some(), p.low_battery.is_some()]
        .into_iter()
        .filter(|r| *r)
        .count() as i32;
    96 * rows
}

/// The rows from `y`; `first` when they start the card. Returns where
/// they end, and whether the card is still empty.
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, y: i32, first: bool) -> (i32, bool) {
    let text = t();
    let (mut y, mut first) = (y, first);
    let category = v.info.category;
    let (sleep_desc, low_battery_desc) = match category {
        Category::Mouse => (text.sleep_desc, text.low_battery_desc),
        Category::Keyboard | Category::Keypad => (text.kbd_sleep_desc, text.kbd_low_battery_desc),
        _ => (text.device_sleep_desc, text.device_low_battery_desc),
    };
    let p = &v.power;

    if let (Some(sleep), Some(spec)) = (p.sleep, p.sleep_spec) {
        let x = ui.responsive_item(y, text.sleep, sleep_desc, first);
        let cy = ui.control_top(y);
        if spec.toggle {
            ui.toggle(x, cy + 22, sleep.is_some(), Hit::SleepOn, true);
            ui.slider_row(
                s,
                x + 52,
                right() - 20,
                cy + 16,
                Value::Sleep,
                sleep.is_some(),
            );
        } else {
            ui.slider_row(s, x, right() - 20, cy + 16, Value::Sleep, true);
        }
        y += ui.row(CONTROL_END);
        first = false;
    }

    if let Some(dim) = p.dim {
        let x = ui.responsive_item(y, text.dim, text.dim_desc, first);
        let cy = ui.control_top(y);
        ui.toggle(x, cy + 22, dim.is_some(), Hit::DimOn, true);
        ui.slider_row(s, x + 52, right() - 20, cy + 16, Value::Dim, dim.is_some());
        y += ui.row(CONTROL_END);
        first = false;
    }

    if p.low_battery.is_some() {
        let x = ui.responsive_item(y, text.low_battery, low_battery_desc, first);
        let cy = ui.control_top(y);
        ui.slider_row(s, x, right() - 20, cy + 16, Value::LowBattery, true);
        y += ui.row(CONTROL_END);
        first = false;
    }
    (y, first)
}

/// Clicks on the toggles.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let p = &c.view.power;
    match hit {
        Hit::SleepOn => {
            if let (Some(now), Some(spec)) = (p.sleep, p.sleep_spec) {
                commit(
                    PowerEdit::Sleep(match now {
                        Some(_) => None,
                        None => Some(spec.range.min),
                    })
                    .into(),
                );
            }
        }
        Hit::DimOn => {
            if let (Some(now), Some(range)) = (p.dim, p.dim_range) {
                commit(
                    PowerEdit::Dim(match now {
                        Some(_) => None,
                        None => Some(range.min),
                    })
                    .into(),
                );
            }
        }
        _ => {}
    }
}
