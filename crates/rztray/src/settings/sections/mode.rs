//! The device mode ([`rzproto::catalog::Cap::DeviceMode`]): a device that
//! Synapse left in its driver mode waits for a program to draw its
//! lighting. Shown on the Lighting page, with a button to hand it back.

#[cfg(windows)]
use rzproto::DeviceMode;

use crate::gfx::rect;
use crate::i18n::t;
use crate::model::identity::in_driver_mode;
#[cfg(windows)]
use crate::model::identity::ModeEdit;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::Ui;
use crate::settings::{right, Hit, L};

/// The "Held by Synapse" card from `top` while the device is in driver
/// mode; returns its bottom (`top` otherwise).
pub fn draw(ui: &mut Ui, v: &DeviceView, top: i32) -> i32 {
    if !in_driver_mode(v.mode) {
        return top;
    }
    let text = t();
    ui.card(rect(L, top, right(), top + 96));
    let x = ui.responsive_item(top, text.driver_mode, text.driver_mode_desc, true);
    let cy = ui.control_top(top);
    let w = (ui.p.text_width(text.give_back, 13, 400) + 32).max(120);
    ui.button(
        text.give_back,
        rect(x, cy + 18, (x + w).min(right() - 20), cy + 50),
        Hit::NormalMode,
    );
    let end = top + ui.row(50);
    ui.card_end(end)
}

#[cfg(windows)]
pub fn click(hit: Hit) {
    if hit == Hit::NormalMode {
        commit(ModeEdit(DeviceMode::Normal).into());
    }
}
