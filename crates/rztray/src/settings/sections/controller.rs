//! A controller ([`rzproto::catalog::Cap::Controller`]), on the
//! Controller page: the sticks (sensitivity, dead zone, circularity) in
//! one card, the triggers (analog range, or digital with its actuation
//! point and rapid trigger) in another, then the d-pad, vibration and
//! modes. Each row shows once read. The calibration is not offered.

use rzproto::cap::controller::{Side, Socd, Trigger, UsbMode};

#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t};
use crate::model::controller::{ControllerEdit, ControllerView, Knob};
use crate::model::DeviceView;
#[cfg(windows)]
use crate::platform;
use crate::settings::widgets::{Ui, CONTROL_END, SWITCH_END};
#[cfg(windows)]
use crate::settings::{commit, with};
use crate::settings::{right, Hit, State, Value, L};

/// A control of the Controller page (the sliders are [`Value`]s).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerHit {
    PreventDouble(Side),
    /// Standard (false) or circular (true), for both sticks.
    Circular(bool),
    /// Analog (false) or digital (true).
    TriggerMode(Side, bool),
    Rapid(Side),
    Diagonals,
    /// By index in [`Socd::ALL`].
    Socd(usize),
    /// Safe (false) or standard (true).
    Standard(bool),
    /// By index in [`UsbMode::ALL`].
    UsbMode(usize),
}

const ROW: i32 = 96;
/// A trigger's row: its mode, then two rows of controls.
const TRIGGER_ROW: i32 = 140;

/// The rows the sticks' card shows: sensitivity left and right, dead zone
/// left and right, circularity.
fn stick_rows(c: &ControllerView) -> i32 {
    let n = c.sensitivity.iter().filter(|s| s.is_some()).count()
        + c.deadzone.iter().filter(|d| d.is_some()).count()
        + c.circularity().is_some() as usize;
    ROW * n as i32
}

fn trigger_rows(c: &ControllerView) -> i32 {
    TRIGGER_ROW * c.trigger.iter().filter(|t| t.is_some()).count() as i32
}

fn other_rows(c: &ControllerView) -> i32 {
    let n = [
        c.diagonals.is_some(),
        c.socd.is_some(),
        c.vibration.is_some(),
        c.safe.is_some(),
        c.usb_mode.is_some(),
    ]
    .into_iter()
    .filter(|r| *r)
    .count();
    ROW * n as i32
}

fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

/// The page's cards from `top`; returns the bottom of the last one (`top`
/// when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let c = &v.controller;
    let mut y = top;
    for (height, card) in [
        (
            stick_rows(c),
            sticks as fn(&mut Ui, &State, &ControllerView, i32) -> i32,
        ),
        (trigger_rows(c), triggers),
        (other_rows(c), others),
    ] {
        if height == 0 {
            continue;
        }
        if y > top {
            y += 12;
        }
        ui.card(rect(L, y, right(), y + height));
        y = card(ui, s, c, y);
        ui.card_end(y);
    }
    y
}

fn sticks(ui: &mut Ui, s: &State, c: &ControllerView, top: i32) -> i32 {
    let text = t();
    let (mut y, mut first) = (top, true);
    for side in Side::BOTH {
        if c.sensitivity(side).is_none() {
            continue;
        }
        let i = index(side);
        let x = ui.responsive_item(
            y,
            text.stick_sensitivity[i],
            text.stick_sensitivity_desc,
            first,
        );
        let cy = ui.control_top(y);
        let id = Value::Controller(Knob::Sensitivity(side));
        ui.slider_row(s, x, right() - 20, cy + 16, id, true);
        y += ui.row(CONTROL_END);
        first = false;
    }
    for side in Side::BOTH {
        let Some(d) = c.deadzone(side) else { continue };
        let i = index(side);
        let x = ui.responsive_item(y, text.stick_deadzone[i], text.stick_deadzone_desc, first);
        let cy = ui.control_top(y);
        let id = Value::Controller(Knob::Deadzone(side));
        ui.slider_row(s, x, right() - 20, cy + 16, id, true);
        let hit = Hit::Controller(ControllerHit::PreventDouble(side));
        ui.toggle(x, cy + 62, d.prevent_double, hit, true);
        // Beside narrower controls the label is smaller, and on two
        // lines when it still does not fit: whole either way.
        let label = text.prevent_double_deadzone;
        let room = right() - 20 - (x + 52);
        let line = rect(x + 52, cy + 56, right() - 20, cy + 88);
        if ui.p.text_width(label, 13, 400) <= room {
            ui.text(label, line, 13, 400, ui.c.text);
        } else if ui.p.text_width(label, 12, 400) <= room {
            ui.text(label, line, 12, 400, ui.c.text);
        } else {
            ui.p.text(
                label,
                rect(x + 52, cy + 55, right() - 20, cy + 91),
                12,
                400,
                ui.c.text,
                crate::gfx::text::LEFT | crate::gfx::text::WORD_BREAK,
            );
        }
        y += ui.row(88);
        first = false;
    }
    if let Some(shape) = c.circularity() {
        let x = ui.responsive_item(y, text.stick_shape, text.stick_shape_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.stick_shapes,
            shape.map(usize::from),
            |i| Hit::Controller(ControllerHit::Circular(i == 1)),
        );
        y += ui.row(CONTROL_END + more);
    }
    y
}

fn triggers(ui: &mut Ui, s: &State, c: &ControllerView, top: i32) -> i32 {
    let text = t();
    let (mut y, mut first) = (top, true);
    // The labels before the sliders: as wide as the longest, at least 40.
    let w = [text.trigger_start, text.trigger_end, text.trigger_actuation]
        .iter()
        .map(|l| ui.p.text_width(l, 12, 400))
        .max()
        .unwrap_or(0)
        .max(30)
        + 10;
    for side in Side::BOTH {
        let Some(trigger) = c.trigger(side) else {
            continue;
        };
        let x = ui.responsive_item(
            y,
            text.trigger_titles[index(side)],
            text.trigger_desc,
            first,
        );
        let cy = ui.control_top(y);
        let digital = matches!(trigger, Trigger::Digital { .. });
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.trigger_modes,
            Some(digital as usize),
            |i| Hit::Controller(ControllerHit::TriggerMode(side, i == 1)),
        );
        // What the mode takes, under the choice however tall it is.
        let under = cy + more;
        let label = |ui: &mut Ui, s: &str, top: i32| {
            ui.text(s, rect(x, top, x + w, top + 32), 12, 400, ui.c.muted);
        };
        match trigger {
            Trigger::Analog { .. } => {
                label(ui, text.trigger_start, under + 56);
                let id = Value::Controller(Knob::Start(side));
                ui.slider_row(s, x + w, right() - 20, under + 56, id, true);
                label(ui, text.trigger_end, under + 96);
                let id = Value::Controller(Knob::End(side));
                ui.slider_row(s, x + w, right() - 20, under + 96, id, true);
            }
            Trigger::Digital { rapid, .. } => {
                label(ui, text.trigger_actuation, under + 56);
                let id = Value::Controller(Knob::Actuation(side));
                ui.slider_row(s, x + w, right() - 20, under + 56, id, true);
                let hit = Hit::Controller(ControllerHit::Rapid(side));
                ui.toggle(x, under + 102, rapid, hit, true);
                ui.text(
                    text.trigger_rapid,
                    rect(x + 52, under + 96, right() - 20, under + 128),
                    13,
                    400,
                    ui.c.text,
                );
            }
        }
        y += ui.row(128 + more);
        first = false;
    }
    y
}

fn others(ui: &mut Ui, s: &State, c: &ControllerView, top: i32) -> i32 {
    let text = t();
    let (mut y, mut first) = (top, true);
    let hit = Hit::Controller;
    if let Some(on) = c.diagonals {
        let (title, desc) = (text.ignore_diagonals, text.ignore_diagonals_desc);
        ui.switch_item(
            y,
            title,
            desc,
            first,
            on,
            hit(ControllerHit::Diagonals),
            true,
        );
        y += ui.row(SWITCH_END);
        first = false;
    }
    if let Some(m) = c.socd {
        let x = ui.responsive_item(y, text.socd, text.socd_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.socd_modes,
            Socd::ALL.iter().position(|&s| s == m),
            |i| hit(ControllerHit::Socd(i)),
        );
        y += ui.row(CONTROL_END + more);
        first = false;
    }
    if let Some(vib) = c.vibration {
        let x = ui.responsive_item(y, text.vibration, text.vibration_desc, first);
        let cy = ui.control_top(y);
        let id = Value::Controller(Knob::Vibration);
        ui.slider_row(s, x, right() - 20, cy + 16, id, true);
        let mut end = CONTROL_END;
        if vib.uniform().is_none() {
            // As read: each motor's own strength.
            let each: Vec<String> = vib.0.iter().map(u8::to_string).collect();
            ui.muted(
                &format!("{} {} %", text.vibration_motors, each.join(" / ")),
                rect(x, cy + 56, right() - 20, cy + 88),
            );
            end = 76;
        }
        y += ui.row(end);
        first = false;
    }
    if let Some(safe) = c.safe {
        let x = ui.responsive_item(y, text.safe_mode, text.safe_mode_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.safe_modes,
            Some(!safe as usize),
            |i| hit(ControllerHit::Standard(i == 1)),
        );
        y += ui.row(CONTROL_END + more);
        first = false;
    }
    if let Some(m) = c.usb_mode {
        let x = ui.responsive_item(y, text.usb_mode, text.usb_mode_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &i18n::USB_MODES,
            UsbMode::ALL.iter().position(|&u| u == m),
            |i| hit(ControllerHit::UsbMode(i)),
        );
        y += ui.row(CONTROL_END + more);
    }
    y
}

/// Asks before switching the USB mode: the controller leaves, and in
/// Xbox or XInput mode rztray cannot reach it.
#[cfg(windows)]
fn confirm_usb_mode() -> bool {
    let Some(hwnd) = with(|s| s.hwnd) else {
        return false;
    };
    platform::confirm(hwnd, t().usb_mode_confirm)
}

/// The change a click makes; `None` when it changes nothing.
fn edit(c: &ControllerView, hit: ControllerHit) -> Option<ControllerEdit> {
    use ControllerEdit as E;
    match hit {
        ControllerHit::PreventDouble(side) => c.toggle_prevent_double(side),
        ControllerHit::Circular(on) => c.set_circular(on),
        ControllerHit::TriggerMode(side, digital) => c.trigger_mode(side, digital),
        ControllerHit::Rapid(side) => c.toggle_rapid(side),
        ControllerHit::Diagonals => c.diagonals.map(|on| E::Diagonals(!on)),
        ControllerHit::Socd(i) => Some(E::Socd(*Socd::ALL.get(i)?)),
        ControllerHit::Standard(standard) => Some(E::Safe(!standard)),
        ControllerHit::UsbMode(i) => Some(E::UsbMode(*UsbMode::ALL.get(i)?)),
    }
}

/// Clicks on the page.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Controller(h) = hit else { return };
    let cv = &c.view.controller;
    let Some(e) = edit(cv, h) else { return };
    if let ControllerEdit::UsbMode(m) = e {
        if cv.usb_mode == Some(m) || !confirm_usb_mode() {
            return;
        }
    }
    commit(e.into());
}
