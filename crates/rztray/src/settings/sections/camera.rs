//! A webcam's controls ([`rzproto::catalog::Cap::Camera`]), the Camera
//! page: a note on what the camera keeps, one row per control the camera
//! answered for (a slider in its range and steps, with an automatic
//! switch where the camera has one; a switch for two-value controls; the
//! anti-flicker choices), and a reset to the camera's defaults.

use rzproto::cap::camera::Control;
#[cfg(windows)]
use rzproto::cap::camera::Setting;

#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t};
use crate::model::camera::{ControlView, Shape};
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::{Ui, CONTROL_END, SWITCH_END};
use crate::settings::{right, Hit, State, Value, L};

/// A control on the page; the sliders are [`Value::Camera`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraHit {
    /// The automatic mode of a control.
    Auto(Control),
    /// A two-value control.
    Switch(Control),
    /// A choice of a control, by index in [`ControlView::choices`].
    Choice(Control, usize),
    /// Every control back to the camera's default.
    Reset,
}

/// The note's height above the cards.
const NOTE: i32 = 56;

fn row_height(cv: &ControlView) -> i32 {
    match cv.shape() {
        Shape::Slider if cv.state.can_auto => 104,
        _ => 96,
    }
}

/// The page from `top`; returns its bottom (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let cam = &v.camera;
    if !cam.any_read() {
        return top;
    }
    let text = t();
    let c = ui.c;
    ui.p.icon('\u{E946}', rect(L, top, L + 16, top + 20), 12, c.muted);
    ui.muted(
        text.camera_note,
        rect(L + 22, top + 2, right(), top + NOTE - 4),
    );

    let top = top + NOTE;
    let h: i32 = cam.controls.iter().map(row_height).sum();
    ui.card(rect(L, top, right(), top + h));
    let (mut y, mut first) = (top, true);
    for cv in &cam.controls {
        let ctl = cv.control;
        let (name, desc) = i18n::camera_control(ctl);
        let desc = if !cv.settable() {
            format!("{} {}", desc, text.camera_readonly)
        } else if cv.state.auto {
            format!("{} {}", desc, text.camera_manual_required)
        } else {
            desc.to_string()
        };
        let mut end = CONTROL_END;
        // A switch alone is at the card's edge, as everywhere.
        let x = match cv.shape() {
            Shape::Switch => {
                let on = cv.state.value == cv.range.max;
                let hit = Hit::Camera(CameraHit::Switch(ctl));
                ui.switch_item(y, name, &desc, first, on, hit, cv.manual());
                end = SWITCH_END;
                0
            }
            _ => ui.responsive_item(y, name, &desc, first),
        };
        let cy = ui.control_top(y);
        match cv.shape() {
            Shape::Slider => {
                let id = Value::Camera(ctl);
                ui.slider_row(s, x, right() - 20, cy + 16, id, cv.manual());
                if cv.state.can_auto {
                    end = 88;
                    let hit = Hit::Camera(CameraHit::Auto(ctl));
                    ui.toggle(x, cy + 62, cv.state.auto, hit, cv.settable());
                    ui.text(
                        text.camera_auto,
                        rect(x + 52, cy + 56, right() - 20, cy + 88),
                        13,
                        400,
                        if cv.settable() { c.text } else { c.muted },
                    );
                }
            }
            Shape::Switch => {}
            Shape::Choice => {
                let values = cv.choices();
                let labels: Vec<String> = values.iter().map(|&n| i18n::flicker_choice(n)).collect();
                let now = values.iter().position(|&n| n == cv.state.value);
                let r = rect(x, cy + 16, right() - 20, cy + 48);
                if cv.manual() {
                    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let hit = |i| Hit::Camera(CameraHit::Choice(ctl, i));
                    end += ui.segmented(r, &labels, now, hit);
                } else {
                    // Read only: what it is set to.
                    let label =
                        now.map_or_else(|| cv.state.value.to_string(), |i| labels[i].clone());
                    ui.text(&label, r, 13, 400, c.muted);
                }
            }
        }
        y += ui.row(end);
        first = false;
    }
    ui.card_end(y);

    let top = y + 12;
    let w = (ui.p.text_width(text.camera_reset_button, 13, 400) + 32).max(120);
    let x = right() - 20 - w;
    ui.card(rect(L, top, right(), top + 96));
    ui.item_beside(top, text.camera_reset, text.camera_reset_desc, true, x);
    ui.button(
        text.camera_reset_button,
        rect(x, top + 16, x + w, top + 48),
        Hit::Camera(CameraHit::Reset),
    );
    let end = top + ui.row(50);
    ui.card_end(end)
}

/// Clicks on the page's switches, choices and reset (its sliders and
/// fields go through [`Value::Camera`]).
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Camera(h) = hit else { return };
    let cam = &c.view.camera;
    let edit = match h {
        CameraHit::Auto(ctl) => cam.toggle_auto(ctl),
        CameraHit::Switch(ctl) => cam.get(ctl).and_then(|cv| {
            let to = if cv.state.value == cv.range.max {
                cv.range.min
            } else {
                cv.range.max
            };
            cam.set(ctl, Setting::Manual(to))
        }),
        CameraHit::Choice(ctl, i) => cam
            .get(ctl)
            .and_then(|cv| cv.choices().get(i).copied())
            .and_then(|n| cam.set(ctl, Setting::Manual(n))),
        CameraHit::Reset => cam.reset(),
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
