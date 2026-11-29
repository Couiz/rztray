//! Accessory fans ([`rzproto::catalog::Cap::Fans`]), a table on the
//! Accessory page: per fan, the speed measured when the page was read,
//! its firmware mode or a fixed speed (a duty cycle on the PWM
//! controller, the slot's speed on the cooling pad, a speed within the
//! reported range on the Core X), whose slider shows under the fan that
//! has one. Nothing polls the speeds: Refresh reads them again. Each fan
//! shows once read.

use rzproto::cap::fans::FanSetting;
use rzproto::catalog::FanKind;

use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t};
use crate::model::accessory::AccValue;
use crate::model::fans::{FanChoice, FansView};
use crate::model::DeviceView;
#[cfg(windows)]
use crate::platform;
use crate::settings::widgets::{controls_left, Ui};
#[cfg(windows)]
use crate::settings::{commit, with};
use crate::settings::{right, Hit, State, Value, L};

/// A control of the fans card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FansHit {
    /// A fan (by id) and one of [`FansView::choices`], by index.
    Choice(u8, usize),
}

/// A fan's row in the table: a 32-pixel control with 8 over and under
/// it. A fixed speed's slider and a note add [`SLIDER`] and [`NOTE`]
/// under it.
const ROW: i32 = 48;
const SLIDER: i32 = 40;
const NOTE: i32 = 22;

/// The label of a mode choice.
fn label(f: &FansView, c: FanChoice) -> String {
    let text = t();
    match c {
        FanChoice::Preset(id) => f
            .params
            .and_then(|p| p.presets.iter().find(|q| q.id == id))
            .map_or_else(|| id.to_string(), |q| i18n::fan_preset_name(q.name)),
        FanChoice::Manual => text.fan_fixed.to_string(),
        FanChoice::Off => text.fan_pad_choices[0].to_string(),
        FanChoice::Slot(i) => text
            .fan_pad_choices
            .get(i as usize + 1)
            .map_or_else(|| i.to_string(), |s| s.to_string()),
    }
}

/// The fans' table from `top`: one description for all, then a row for
/// each fan with its measured speed beside its name and its modes; a
/// fixed speed's slider shows under the fan that has one. Returns its
/// bottom (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let f = &v.accessory.fans;
    let Some(kind) = f.kind() else { return top };
    let strings = t();
    let single = f.rows.len() == 1;
    let shown: Vec<(u8, FanSetting)> = f
        .rows
        .iter()
        .filter_map(|r| Some((r.fan, r.setting?)))
        .collect();
    // The speed of a fan whose setting was not read has no row to be in.
    let loose: Vec<info::Row> = f
        .speeds
        .iter()
        .flatten()
        .filter(|sp| !shown.iter().any(|(fan, _)| *fan == sp.fan))
        .map(|sp| (i18n::fan_title(sp.fan, single), i18n::fan_speed(sp.rpm)))
        .collect();
    if shown.is_empty() {
        return info::below(ui, s, top, top, &loose);
    }
    let desc = match kind {
        FanKind::Pwm => strings.fans_pwm_desc,
        FanKind::CoolingPad => strings.fans_pad_desc,
        FanKind::CoreX => strings.fans_corex_desc,
    };
    let measured = shown.iter().any(|(fan, _)| f.speed(*fan).is_some());
    let note = measured
        .then(|| info::clock(s))
        .flatten()
        .map(|at| i18n::measured_at(&at));
    // Where the card ends while its head takes two lines; it ends where
    // its rows do.
    ui.card(rect(L, top, right(), top + 72 + shown.len() as i32 * ROW));
    let head = info::head(ui, top, strings.fans_table, desc, note.as_deref());

    let choices = f.choices();
    let labels: Vec<String> = choices.iter().map(|&c| label(f, c)).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let titles: Vec<String> = shown
        .iter()
        .map(|&(fan, _)| i18n::fan_title(fan, single))
        .collect();
    let name_w = titles
        .iter()
        .map(|title| ui.p.text_width(title, 13, 600))
        .max()
        .unwrap_or(0)
        + 14;
    let (x, x1) = (controls_left(), right() - 20);
    let mut y = top + head;
    for (&(fan, setting), title) in shown.iter().zip(&titles) {
        ui.separator(y);
        let name = rect(L + 20, y, L + 20 + name_w, y + ROW);
        ui.text(title, name, 13, 600, ui.c.text);
        if let Some(rpm) = f.speed(fan) {
            ui.text(
                &i18n::fan_speed(rpm),
                rect(name.right, y, x - 12, y + ROW),
                13,
                400,
                ui.c.muted,
            );
        }
        let more = ui.segmented(
            rect(x, y + 8, x1, y + 40),
            &labels,
            f.selected(setting),
            |i| Hit::Fans(FansHit::Choice(fan, i)),
        );
        y += ROW + more;
        if let FanSetting::Other(b) = setting {
            // A mode the window does not set: say which.
            ui.text(
                &i18n::fan_other_mode(b, kind == FanKind::CoolingPad),
                rect(x, y - 6, x1, y + NOTE - 8),
                12,
                400,
                ui.c.muted,
            );
            y += NOTE;
        } else if f.slider_live(fan) {
            let id = Value::Acc(match kind {
                FanKind::Pwm => AccValue::FanDuty(fan),
                _ => AccValue::FanRpm(fan),
            });
            ui.slider_row(s, x, x1, y - 4, id, true);
            y += SLIDER;
            if f.speed_unverified(fan) {
                // The Core X has no read of the speed it was given.
                ui.text(
                    strings.fan_speed_unverified,
                    rect(x, y - 8, x1, y + NOTE - 10),
                    12,
                    400,
                    ui.c.muted,
                );
                y += NOTE;
            }
        }
    }
    let end = ui.card_end(y);
    info::below(ui, s, top, end, &loose)
}

/// Asks before a fixed speed: untested on every one of these devices.
#[cfg(windows)]
fn confirm_fixed() -> bool {
    let Some(hwnd) = with(|s| s.hwnd) else {
        return false;
    };
    platform::confirm(hwnd, t().fan_fixed_confirm)
}

/// Clicks on the mode choices.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Fans(FansHit::Choice(fan, i)) = hit else {
        return;
    };
    let f = &c.view.accessory.fans;
    let Some(&choice) = f.choices().get(i) else {
        return;
    };
    let Some(edit) = f.choose(fan, choice) else {
        return;
    };
    if choice == FanChoice::Manual && !confirm_fixed() {
        return;
    }
    commit(edit.into());
}
