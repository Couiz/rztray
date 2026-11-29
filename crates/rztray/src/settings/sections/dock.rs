//! Docks and chargers ([`rzproto::catalog::Cap::Dock`]) on the Accessory
//! page: a card with the LED sync and charging effect switches, then the
//! Information card with the paired devices the dock reports when the
//! page is read (nothing polls them). Each row shows once read. The
//! dock's own lighting and brightness are on the Lighting page.

use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::model::dock::DockEdit;
use crate::model::dock::DockView;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::{Ui, SWITCH_END};
use crate::settings::{right, Hit, State, L};

/// A control of the dock card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockHit {
    LedSync,
    ChargingEffect,
}

fn rows(d: &DockView) -> i32 {
    [d.led_sync.is_some(), d.charging_effect.is_some()]
        .into_iter()
        .filter(|r| *r)
        .count() as i32
}

/// What the dock only reports: the devices paired with it. Its charging
/// state is read with the page but not shown: its codes are not known,
/// and a bare number says nothing.
fn reports(d: &DockView) -> Vec<info::Row> {
    let text = t();
    if d.paired.is_none() {
        return Vec::new();
    }
    let names: Vec<String> = d
        .paired_devices()
        .iter()
        .map(|s| i18n::paired_device(s.pid))
        .collect();
    let value = if names.is_empty() {
        text.dock_none_paired.to_string()
    } else {
        names.join(", ")
    };
    vec![(text.dock_paired.to_string(), value)]
}

/// The switches' card from `top`, then the Information card; returns the
/// bottom of the last (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let d = &v.accessory.dock;
    let end = draw_settings(ui, d, top);
    info::below(ui, s, top, end, &reports(d))
}

fn draw_settings(ui: &mut Ui, d: &DockView, top: i32) -> i32 {
    let height = 96 * rows(d);
    if height == 0 {
        return top;
    }
    let text = t();
    ui.card(rect(L, top, right(), top + height));
    let (mut y, mut first) = (top, true);

    let switches = [
        (
            d.led_sync,
            text.dock_led_sync,
            text.dock_led_sync_desc,
            DockHit::LedSync,
        ),
        (
            d.charging_effect,
            text.dock_charging_effect,
            text.dock_charging_effect_desc,
            DockHit::ChargingEffect,
        ),
    ];
    for (on, title, desc, hit) in switches {
        let Some(on) = on else { continue };
        ui.switch_item(y, title, desc, first, on, Hit::Dock(hit), true);
        y += ui.row(SWITCH_END);
        first = false;
    }
    ui.card_end(y)
}

/// Clicks on the switches.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Dock(hit) = hit else { return };
    let d = &c.view.accessory.dock;
    let edit = match hit {
        DockHit::LedSync => d.led_sync.map(|on| DockEdit::LedSync(!on)),
        DockHit::ChargingEffect => d.charging_effect.map(|on| DockEdit::ChargingEffect(!on)),
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
