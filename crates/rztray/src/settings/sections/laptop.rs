//! The laptop's other settings, the second card of the Laptop page: the
//! battery charge limit ([`rzproto::catalog::Cap::ChargeLimit`]), the
//! power bits ([`rzproto::catalog::Cap::PowerBits`]), the Fn key mode,
//! touchpad light, boot animation and display mode
//! ([`rzproto::catalog::Cap::LaptopMisc`]) and laptop game mode
//! ([`rzproto::catalog::Cap::GameMode`], 00/08). Each row shows once read.
//!
//! The mute LEDs have no row: they cannot be read and hold no setting
//! (see [`crate::model::laptop`]).

use rzproto::cap::laptop::{FnKeyMode, PanelMode, PowerBit};
use rzproto::CapKind;

use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::t;
#[cfg(windows)]
use crate::model::gamemode::GameModeEdit;
#[cfg(windows)]
use crate::model::laptop::LaptopEdit;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::pages::{self, Section};
use crate::settings::widgets::{Ui, CONTROL_END, SWITCH_END};
use crate::settings::{right, Hit, State, Value, L};

/// A control on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaptopHit {
    /// The charge limit's toggle.
    ChargeOn,
    /// A power bit's toggle, by index in [`PowerBit::ALL`].
    PowerBit(usize),
    /// A Fn key mode, by index in [`FN_MODES`].
    FnKey(usize),
    Touchpad,
    Boot,
    /// A display mode, by index in [`PANEL_MODES`].
    Panel(usize),
}

/// The Fn key modes in the order of `Strings::fn_modes`.
const FN_MODES: [FnKeyMode; 2] = [FnKeyMode::FunctionKeys, FnKeyMode::MediaKeys];
/// The display modes, as their names show them.
const PANEL_MODES: [PanelMode; 2] = [PanelMode::Uhd, PanelMode::Fhd];

/// The laptop's game mode, when this card shows it and it was read.
fn game_mode(v: &DeviceView) -> Option<bool> {
    v.game_mode
        .filter(|_| pages::draws(v.info, Section::Laptop, CapKind::GameMode))
}

/// The power bits read, in bit order.
fn power(v: &DeviceView) -> &[(PowerBit, bool)] {
    v.laptop.power.as_deref().unwrap_or_default()
}

/// The card's height while every row's text takes the lines it was
/// given room for; the card ends where its rows do.
fn height(v: &DeviceView) -> i32 {
    let l = &v.laptop;
    let row = |read: bool, h: i32| if read { h } else { 0 };
    row(l.charge.is_some() && l.charge_range.is_some(), 112)
        + 72 * power(v).len() as i32
        + row(l.fn_key.is_some(), 96)
        + row(l.touchpad_led.is_some(), 72)
        + row(l.boot_animation.is_some(), 72)
        + row(l.panel.is_some(), 96)
        + row(game_mode(v).is_some(), 72)
}

/// A row with a title, a description and a toggle on the right; returns
/// its height.
fn toggle_row(
    ui: &mut Ui,
    y: i32,
    title: &str,
    desc: &str,
    on: bool,
    hit: Hit,
    first: bool,
) -> i32 {
    ui.switch_item(y, title, desc, first, on, hit, true);
    ui.row(SWITCH_END)
}

/// The card from `top`; returns its bottom (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let text = t();
    let h = height(v);
    if h == 0 {
        return top;
    }
    let l = &v.laptop;
    ui.card(rect(L, top, right(), top + h));
    let (mut y, mut first) = (top, true);

    if let (Some(limit), Some(_)) = (l.charge, l.charge_range) {
        let (x, plate) = info::untested_item(
            ui,
            y,
            text.charge_limit,
            text.charge_limit_desc,
            first,
            !v.info.is_verified(),
        );
        let cy = ui.control_top(y);
        let hit = Hit::Laptop(LaptopHit::ChargeOn);
        ui.toggle(x, cy + 22, limit.enabled, hit, true);
        let id = Value::ChargeLimit;
        ui.slider_row(s, x + 52, right() - 20, cy + 16, id, limit.enabled);
        y += ui.row(CONTROL_END.max(plate));
        first = false;
    }

    for &(bit, on) in power(v) {
        let i = PowerBit::ALL.iter().position(|b| *b == bit).unwrap_or(0);
        let hit = Hit::Laptop(LaptopHit::PowerBit(i));
        let (title, desc) = (text.power_bits[i], text.power_bits_desc[i]);
        y += toggle_row(ui, y, title, desc, on, hit, first);
        first = false;
    }

    if let Some(m) = l.fn_key {
        let x = ui.responsive_item(y, text.fn_key, text.fn_key_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.fn_modes,
            FN_MODES.iter().position(|f| *f == m),
            |i| Hit::Laptop(LaptopHit::FnKey(i)),
        );
        y += ui.row(CONTROL_END + more);
        first = false;
    }

    if let Some(on) = l.touchpad_led {
        let hit = Hit::Laptop(LaptopHit::Touchpad);
        let (title, desc) = (text.touchpad_led, text.touchpad_led_desc);
        y += toggle_row(ui, y, title, desc, on, hit, first);
        first = false;
    }

    if let Some(on) = l.boot_animation {
        let hit = Hit::Laptop(LaptopHit::Boot);
        let (title, desc) = (text.boot_animation, text.boot_animation_desc);
        y += toggle_row(ui, y, title, desc, on, hit, first);
        first = false;
    }

    if let Some(m) = l.panel {
        let x = ui.responsive_item(y, text.panel_mode, text.panel_mode_desc, first);
        let cy = ui.control_top(y);
        let names: Vec<String> = PANEL_MODES
            .iter()
            .map(|p| p.name().to_uppercase())
            .collect();
        let labels: Vec<&str> = names.iter().map(String::as_str).collect();
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &labels,
            PANEL_MODES.iter().position(|p| *p == m),
            |i| Hit::Laptop(LaptopHit::Panel(i)),
        );
        y += ui.row(CONTROL_END + more);
        first = false;
    }

    if let Some(on) = game_mode(v) {
        let (title, desc) = (text.game_mode, text.laptop_game_mode_desc);
        y += toggle_row(ui, y, title, desc, on, Hit::GameMode, first);
    }
    ui.card_end(y)
}

/// Clicks on the card.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let v = &c.view;
    let l = &v.laptop;
    let edit = match hit {
        Hit::GameMode => {
            if let Some(on) = game_mode(v) {
                commit(GameModeEdit(!on).into());
            }
            return;
        }
        Hit::Laptop(h) => match h {
            LaptopHit::ChargeOn => l.toggle_charge(),
            LaptopHit::PowerBit(i) => PowerBit::ALL.get(i).and_then(|b| l.toggle_power(*b)),
            LaptopHit::FnKey(i) => FN_MODES.get(i).map(|m| LaptopEdit::FnKey(*m)),
            LaptopHit::Touchpad => l.touchpad_led.map(|on| LaptopEdit::TouchpadLed(!on)),
            LaptopHit::Boot => l.boot_animation.map(|on| LaptopEdit::BootAnimation(!on)),
            LaptopHit::Panel(i) => PANEL_MODES.get(i).map(|m| LaptopEdit::Panel(*m)),
        },
        _ => None,
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
