//! The scroll wheel ([`rzproto::catalog::Cap::Scroll`]): its mode, the
//! modes its mode button switches between (HaptiCore wheels), scroll
//! acceleration and smart reel, in one card on the Scroll page. Each
//! shows once read. The acceleration and smart reel levels are in the
//! Information card under it, shown but not set: their ranges are not
//! known.

use rzproto::cap::scroll::WheelMode;

use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::t;
use crate::model::scroll::ScrollView;
#[cfg(windows)]
use crate::model::scroll::{toggled, ScrollEdit};
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::{Ui, CONTROL_END, SWITCH_END};
use crate::settings::{right, Hit, State, L};

/// A control of the scroll card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollHit {
    /// A wheel mode, by index in [`ScrollView::modes`].
    Mode(usize),
    /// A mode the mode button switches to, by index in
    /// [`ScrollView::button_modes`].
    Enabled(usize),
    Acceleration,
    SmartReel,
}

/// The name of a wheel mode.
fn mode_name(m: WheelMode) -> &'static str {
    WheelMode::NAMES
        .iter()
        .position(|&(_, n)| n == m)
        .map_or("–", |i| t().wheel_modes[i])
}

/// Which rows show: mode, mode button, acceleration, smart reel.
fn rows(v: &ScrollView) -> [bool; 4] {
    [
        v.mode.is_some() && !v.modes().is_empty(),
        v.enabled.is_some() && !v.button_modes().is_empty(),
        v.acceleration.is_some(),
        v.smart_reel.is_some(),
    ]
}

/// What the wheel only reports: the levels of its acceleration and
/// smart reel, which the window does not set (their ranges are not
/// known).
fn reports(sv: &ScrollView) -> Vec<info::Row> {
    let text = t();
    [
        (text.info_scroll_acceleration, sv.acceleration_level),
        (text.info_smart_reel, sv.smart_reel_level),
    ]
    .into_iter()
    .filter_map(|(label, level)| Some((label.to_string(), level?.to_string())))
    .collect()
}

/// The scroll card from `top`, then the Information card; returns the
/// bottom of the last (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let sv = &v.scroll;
    let end = draw_settings(ui, sv, top);
    info::below(ui, s, top, end, &reports(sv))
}

fn draw_settings(ui: &mut Ui, sv: &ScrollView, top: i32) -> i32 {
    let shown = rows(sv);
    if !shown.contains(&true) {
        return top;
    }
    let text = t();
    // The mode button's modes are check boxes, on more rows when their
    // names are long: its row grows with them.
    let button_names: Vec<&str> = sv.button_modes().iter().map(|&m| mode_name(m)).collect();
    let card = ui.card(rect(L, top, right(), top));
    let button_rows = ui.checks_rows(card.controls_width(), &button_names);
    let (mut y, mut first) = (top, true);

    if let (true, Some(mode)) = (shown[0], sv.mode) {
        let modes = sv.modes();
        let names: Vec<&str> = modes.iter().map(|&m| mode_name(m)).collect();
        let x = ui.responsive_item(y, text.scroll_mode, text.scroll_mode_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &names,
            modes.iter().position(|&m| m == mode),
            |i| Hit::Scroll(ScrollHit::Mode(i)),
        );
        y += ui.row(CONTROL_END + more);
        first = false;
    }

    if let (true, Some(enabled)) = (shown[1], sv.enabled) {
        let modes = sv.button_modes();
        let on: Vec<bool> = modes.iter().map(|&m| enabled.contains(m)).collect();
        // The only one on cannot be turned off.
        let last = (on.iter().filter(|o| **o).count() == 1)
            .then(|| on.iter().position(|o| *o))
            .flatten();
        let x = ui.responsive_item(y, text.mode_button, text.mode_button_desc, first);
        let cy = ui.control_top(y);
        ui.checks(
            rect(
                x,
                cy + 16,
                right() - 20,
                cy + 16 + Ui::checks_height(button_rows),
            ),
            button_rows,
            &button_names,
            |i| on[i],
            last,
            |i| Hit::Scroll(ScrollHit::Enabled(i)),
        );
        y += ui.row(16 + Ui::checks_height(button_rows));
        first = false;
    }

    let switches = [
        (
            sv.acceleration,
            text.scroll_acceleration,
            text.scroll_acceleration_desc,
            ScrollHit::Acceleration,
        ),
        (
            sv.smart_reel,
            text.smart_reel,
            text.smart_reel_desc,
            ScrollHit::SmartReel,
        ),
    ];
    for (on, title, desc, hit) in switches {
        let Some(on) = on else { continue };
        ui.switch_item(y, title, desc, first, on, Hit::Scroll(hit), true);
        y += ui.row(SWITCH_END);
        first = false;
    }
    ui.card_end(y)
}

/// Clicks on the scroll card.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Scroll(hit) = hit else { return };
    let sv = &c.view.scroll;
    let edit = match hit {
        ScrollHit::Mode(i) => sv.modes().get(i).map(|&m| ScrollEdit::Mode(m)),
        ScrollHit::Enabled(i) => match (sv.button_modes().get(i), sv.enabled) {
            (Some(&m), Some(e)) => toggled(e, m).map(ScrollEdit::Enabled),
            _ => None,
        },
        ScrollHit::Acceleration => sv.acceleration.map(|on| ScrollEdit::Acceleration(!on)),
        ScrollHit::SmartReel => sv.smart_reel.map(|on| ScrollEdit::SmartReel(!on)),
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
