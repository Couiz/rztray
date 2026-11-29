//! The AIO cooler ([`rzproto::catalog::Cap::Aio`]) on the Accessory page:
//! a cooling card (the pump's and the fans' modes, each with a duty that
//! may be fixed, then its errors), the Information card (what the cooler
//! measured and its versions, read with the page and never polled), then
//! a lighting card for the pump cap and one for the fans (the effect the
//! cooler stores, its brightness, colour and direction). Each row shows
//! once read.

use rzproto::cap::aio::{Direction, LedMode, Part};
use rzproto::Rgb;

#[cfg(windows)]
use super::argb::choose_color;
use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::{rect, rgb, text, text_on, Rect};
use crate::i18n::{self, t};
use crate::model::accessory::AccValue;
use crate::model::aio::AioView;
#[cfg(windows)]
use crate::model::aio::{ModeRefusal, DEFAULT_COLOR};
use crate::model::DeviceView;
use crate::settings::widgets::{Ui, CENTER};
#[cfg(windows)]
use crate::settings::{commit, with};
use crate::settings::{right, Hit, State, Value, L};

/// A control of the cooler's cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AioHit {
    /// One of the entry's modes, by index.
    Mode(Part, usize),
    /// An effect, by index in [`LedMode::SETTABLE`].
    Effect(Part, usize),
    /// One colour or random, for breathing.
    ColorMode(Part, usize),
    Color(Part),
    /// Clockwise or anticlockwise.
    Direction(Part, usize),
}

const COOLING_ROW: i32 = 112;
const ROW: i32 = 96;
const LINE: i32 = 44;

/// The rows of the cooling card that were read, with their heights.
fn cooling_height(a: &AioView) -> i32 {
    let parts = [a.pump.is_some(), a.fans.is_some()]
        .into_iter()
        .filter(|r| *r)
        .count() as i32;
    let errors = if a.errors.is_some_and(|e| e.0 != 0) {
        ROW
    } else {
        0
    };
    parts * COOLING_ROW + errors
}

/// What the cooler only reports: the liquid temperature and the speeds
/// of the parts connected, measured when the page was read, then its
/// radiator and firmware.
fn reports(a: &AioView) -> Vec<info::Row> {
    let text = t();
    let mut list = Vec::new();
    if let Some(p) = a.pump.filter(|p| p.connected) {
        list.push((
            text.info_liquid.to_string(),
            i18n::liquid_temperature(p.liquid),
        ));
        list.push((text.info_pump_speed.to_string(), i18n::fan_speed(p.rpm)));
    }
    if let Some(f) = a.fans.filter(|f| f.detected) {
        list.push((text.info_fan_speed.to_string(), i18n::fan_speed(f.rpm)));
    }
    if let Some(i) = a.info.as_ref() {
        list.push((text.aio_cooler.to_string(), i18n::aio_info_line(i)));
    }
    list
}

/// The cards from `top`; returns the bottom of the last (`top` when
/// nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let a = &v.accessory.aio;
    if !a.any_read() {
        return top;
    }
    let mut bottom = top;
    let h = cooling_height(a);
    if h > 0 {
        bottom = draw_cooling(ui, s, a, top, h);
    }
    bottom = info::below(ui, s, top, bottom, &reports(a));
    for part in Part::ALL {
        if a.led(part).is_some() {
            let at = if bottom > top { bottom + 12 } else { top };
            bottom = draw_leds(ui, s, a, part, at);
        }
    }
    bottom
}

fn draw_cooling(ui: &mut Ui, s: &State, a: &AioView, top: i32, h: i32) -> i32 {
    let text = t();
    ui.card(rect(L, top, right(), top + h));
    let (mut y, mut first) = (top, true);
    let x1 = right() - 20;
    let modes: Vec<String> = a
        .params
        .map(|p| {
            p.modes
                .iter()
                .map(|m| i18n::fan_preset_name(m.name))
                .collect()
        })
        .unwrap_or_default();
    let modes: Vec<&str> = modes.iter().map(String::as_str).collect();

    for part in Part::ALL {
        let (title, desc, off, running) = match part {
            Part::Pump => (
                text.aio_pump,
                text.aio_pump_desc,
                text.aio_pump_off,
                a.pump.map(|p| p.connected),
            ),
            Part::Fans => (
                text.aio_fans,
                text.aio_fans_desc,
                text.aio_no_fans,
                a.fans.map(|f| f.detected),
            ),
        };
        let Some(running) = running else { continue };
        let x = ui.responsive_item(y, title, desc, first);
        let cy = ui.control_top(y);
        if running {
            let more = ui.segmented(
                rect(x, cy + 16, x1, cy + 48),
                &modes,
                a.mode_index(part),
                |i| Hit::Aio(AioHit::Mode(part, i)),
            );
            let id = Value::Acc(AccValue::AioDuty(part));
            ui.slider_row(s, x, x1, cy + 60 + more, id, a.duty_live(part));
            y += ui.row(92 + more);
        } else {
            ui.text(off, rect(x, cy + 16, x1, cy + 48), 13, 400, ui.c.muted);
            y += ui.row(48);
        }
        first = false;
    }

    let errors = a.errors.filter(|e| e.0 != 0).map(i18n::aio_error_names);
    let reports = [errors.map(|e| (text.aio_errors, text.aio_errors_desc, e))];
    for (title, desc, value) in reports.into_iter().flatten() {
        let x = ui.responsive_item(y, title, desc, first);
        let cy = ui.control_top(y);
        let n = ui.wrapped_lines(&value, 13, 400, x1 - x);
        ui.p.text(
            &value,
            rect(x, cy + 23, x1, cy + 27 + n * 18),
            13,
            400,
            ui.c.text,
            text::LEFT | text::WORD_BREAK,
        );
        y += ui.row(23 + n * 18);
        first = false;
    }
    ui.card_end(y)
}

/// Chips in rows from `(x0, y)` that wrap at `x1`.
fn chip_boxes(ui: &Ui, labels: &[&str], x0: i32, x1: i32, y: i32) -> Vec<Rect> {
    let (mut x, mut y) = (x0, y);
    let mut boxes = Vec::new();
    for label in labels {
        let w = ui.p.text_width(label, 12, 600) + 24;
        if x + w > x1 && x > x0 {
            (x, y) = (x0, y + 34);
        }
        boxes.push(rect(x, y, x + w, y + 28));
        x += w + 6;
    }
    boxes
}

/// The lighting card of `part` from `top`; returns its bottom.
fn draw_leds(ui: &mut Ui, s: &State, a: &AioView, part: Part, top: i32) -> i32 {
    let text = t();
    let Some(e) = a.led(part) else { return top };
    let x1 = right() - 20;
    let labels: Vec<&str> = text.aio_effects.to_vec();
    let selected = LedMode::SETTABLE.iter().position(|m| *m == e.mode);
    let desc = if selected.is_some() {
        text.aio_leds_desc
    } else {
        text.aio_host_frames
    };
    let controls = ui.description_start(desc, top);
    let boxes = chip_boxes(ui, &labels, L + 20, x1, controls);
    let chips_end = boxes.last().map_or(controls, |b| b.bottom);
    let brightness = a.brightness_of(part).is_some();
    let lines = [brightness, e.mode.has_color(), e.mode.has_direction()]
        .into_iter()
        .filter(|l| *l)
        .count() as i32;
    let bottom = chips_end + 16 + lines * LINE + 4;
    ui.card(rect(L, top, right(), bottom));

    let title = match part {
        Part::Pump => text.aio_pump_leds,
        Part::Fans => text.aio_fan_leds,
    };
    let c = ui.c;
    ui.text(title, rect(L + 20, top + 14, x1, top + 34), 14, 600, c.text);
    ui.describe(desc, top);
    for (i, (label, r)) in labels.iter().zip(boxes).enumerate() {
        let hit = Hit::Aio(AioHit::Effect(part, i));
        if selected == Some(i) {
            ui.p.round_r(r, 14, c.accent, c.accent);
            ui.p.text(label, r, 12, 600, text_on(c.accent), CENTER);
        } else {
            let fill = if ui.hovered(hit) { c.hover } else { c.control };
            ui.p.round_r(r, 14, fill, c.border);
            ui.p.text(label, r, 12, 400, c.text, CENTER);
            ui.hit(r, hit);
        }
    }

    let mut y = chips_end + 16;
    let label = |ui: &Ui, s: &str, y: i32| {
        ui.text(s, rect(L + 20, y, L + 130, y + 32), 12, 400, ui.c.muted)
    };
    let x0 = L + 130;
    if brightness {
        label(ui, text.brightness, y);
        let id = Value::Acc(AccValue::AioBrightness(part));
        ui.slider_row(s, x0, x1, y, id, true);
        y += LINE;
    }
    if e.mode.has_color() {
        label(ui, text.color, y);
        let mut x = x0;
        if e.mode == LedMode::Breathing {
            let end = (x0 + 240).min(x1 - 72);
            // Two short names in a box that keeps its width: one row.
            ui.segmented_rows(
                rect(x0, y, end, y + 32),
                1,
                &text.aio_color_modes,
                Some(e.color.is_none() as usize),
                |i| Hit::Aio(AioHit::ColorMode(part, i)),
            );
            x = end + 8;
        }
        if let Some(Rgb(r, g, b)) = e.color {
            let sw = rect(x, y, x + 64, y + 32);
            let hit = Hit::Aio(AioHit::Color(part));
            let border = if ui.hovered(hit) { c.accent } else { c.border };
            ui.p.round_r(sw, 6, rgb(r, g, b), border);
            ui.hit(sw, hit);
        }
        y += LINE;
    }
    if e.mode.has_direction() {
        label(ui, text.direction, y);
        let selected = match e.direction {
            Direction::Clockwise => Some(0),
            Direction::Anticlockwise => Some(1),
            Direction::None => None,
        };
        let end = (x0 + 330).min(x1);
        ui.segmented_rows(
            rect(x0, y, end, y + 32),
            1,
            &text.aio_directions,
            selected,
            |i| Hit::Aio(AioHit::Direction(part, i)),
        );
    }
    bottom
}

/// Clicks on the modes, effects, colours and directions.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Aio(hit) = hit else { return };
    let a = &c.view.accessory.aio;
    let edit = match hit {
        AioHit::Mode(part, i) => {
            let why = match a.mode_refusal(c.view.info.pid, part, i) {
                None => None,
                Some(ModeRefusal::UseSlider { duty }) => Some(i18n::aio_bad_duty(duty)),
                Some(ModeRefusal::UseRzctl { duty, command }) => {
                    let p = a.params.expect("a refusal comes with params");
                    Some(i18n::aio_set_with_rzctl(
                        duty,
                        &command,
                        p.min_duty(),
                        p.max_duty(),
                    ))
                }
            };
            if let Some(why) = why {
                with(|s| *s.error_mut() = Some(why));
                return;
            }
            a.pick_mode(part, i)
        }
        AioHit::Effect(part, i) => LedMode::SETTABLE
            .get(i)
            .and_then(|&m| a.pick_effect(part, m)),
        AioHit::ColorMode(part, i) => a.pick_random(part, i == 1, None),
        AioHit::Direction(part, i) => {
            let d = if i == 0 {
                Direction::Clockwise
            } else {
                Direction::Anticlockwise
            };
            a.pick_direction(part, d)
        }
        AioHit::Color(part) => {
            let initial = a.led(part).and_then(|e| e.color).unwrap_or(DEFAULT_COLOR);
            let Some(new) = choose_color(initial) else {
                return;
            };
            // Built from the effect as it is now: a reread may have come
            // in while the dialog was open.
            with(|s| s.pane()?.view.as_ref()?.accessory.aio.pick_color(part, new)).flatten()
        }
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
