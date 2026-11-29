//! The OLED screen and command dial ([`rzproto::catalog::Cap::Oled`]), on
//! the keyboard's Screen & dial page: a card with the home screen, the
//! animation and picture slots it may show, brightness, the time back to
//! the home screen, dimming, the battery warning, the screensaver and the
//! roller direction; then the Information card with the screen language,
//! low-power mode and the dial's modes. Each row shows once read.

#[cfg(windows)]
use rzproto::cap::oled::Screensaver;
use rzproto::cap::oled::{Slots, HOME_TIMES};

use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t};
use crate::model::accessory::AccValue;
#[cfg(windows)]
use crate::model::oled::{home_choices, toggled_slot, OledEdit};
use crate::model::oled::{home_time_index, OledView, ROLLERS, SCREENSAVER_ITEMS};
use crate::model::DeviceView;
use crate::settings::widgets::{Ui, CONTROL_END};
#[cfg(windows)]
use crate::settings::{commit, menu, with};
use crate::settings::{right, Hit, State, Value, L};

/// A control of the OLED card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OledHit {
    /// The home screen menu.
    Home,
    /// An animation slot, from 1.
    Animation(u8),
    /// A picture slot, from 1.
    Image(u8),
    /// A time back to the home screen, by index in [`HOME_TIMES`].
    HomeTime(usize),
    ScreensaverOn,
    /// A screensaver item, 0..2.
    ScreensaverItem(u8),
    /// A roller direction, by index in [`ROLLERS`].
    Roller(usize),
}

/// The rows that show, in order: what was read.
fn rows(o: &OledView) -> usize {
    [
        o.home.is_some(),
        o.animations.is_some(),
        o.images.is_some(),
        o.brightness.is_some(),
        o.home_time.is_some(),
        o.dim.is_some(),
        o.low_battery.is_some(),
        o.screensaver.is_some(),
        o.roller.is_some(),
    ]
    .into_iter()
    .filter(|r| *r)
    .count()
}

/// What the keyboard only reports: the screen language, low-power mode,
/// the dial's mode and the modes it switches between.
fn reports(o: &OledView) -> Vec<info::Row> {
    let text = t();
    let mut list = Vec::new();
    let mut add = |label: &str, value: String| list.push((label.to_string(), value));
    if let Some(c) = o.language {
        add(text.oled_language, i18n::oled_language_name(c));
    }
    if let Some(on) = o.low_power {
        let state = if on {
            text.low_power_on
        } else {
            text.low_power_off
        };
        add(text.low_power_state, state.to_string());
    }
    if let Some(d) = o.dial_active {
        add(text.oled_dial, i18n::dial_mode(d.mode));
    }
    list
}

/// The settings' card from `top`, then the Information card of what the
/// keyboard only reports; returns the bottom of the last (`top` when
/// nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let o = &v.accessory.oled;
    let end = draw_settings(ui, s, o, top);
    info::below(ui, s, top, end, &reports(o))
}

/// The card of what can be set, from `top`; returns its bottom (`top`
/// when none of it was read).
fn draw_settings(ui: &mut Ui, s: &State, o: &OledView, top: i32) -> i32 {
    if rows(o) == 0 {
        return top;
    }
    let text = t();
    let card = ui.card(rect(L, top, right(), top));
    let slot_rows =
        |ui: &Ui, slots: Slots| ui.checks_rows(card.controls_width(), slot_labels(slots));
    let (mut y, mut first) = (top, true);
    let controls = |x: i32, y: i32| rect(x, y + 16, right() - 20, y + 48);

    if let Some(h) = o.home {
        let x = ui.responsive_item(y, text.oled_home, text.oled_home_desc, first);
        let cy = ui.control_top(y);
        ui.dropdown(
            controls(x, cy),
            &i18n::home_screen_name(h),
            Hit::Oled(OledHit::Home),
            true,
        );
        y += ui.row(CONTROL_END);
        first = false;
    }

    let slots = [
        (
            o.animations,
            text.oled_animations,
            text.oled_animations_desc,
            OledHit::Animation as fn(u8) -> OledHit,
        ),
        (
            o.images,
            text.oled_images,
            text.oled_images_desc,
            OledHit::Image,
        ),
    ];
    for (now, title, desc, hit) in slots {
        let Some(now) = now else { continue };
        let x = ui.responsive_item(y, title, desc, first);
        let cy = ui.control_top(y);
        let rows = slot_rows(ui, now);
        ui.checks(
            rect(x, cy + 16, right() - 20, cy + 16 + Ui::checks_height(rows)),
            rows,
            slot_labels(now),
            |i| now.contains(i as u8 + 1),
            None,
            |i| Hit::Oled(hit(i as u8 + 1)),
        );
        y += ui.row(16 + Ui::checks_height(rows));
        first = false;
    }

    if o.brightness.is_some() {
        let x = ui.responsive_item(y, text.oled_brightness, text.oled_brightness_desc, first);
        let cy = ui.control_top(y);
        let id = Value::Acc(AccValue::OledBrightness);
        ui.slider_row(s, x, right() - 20, cy + 16, id, true);
        y += ui.row(CONTROL_END);
        first = false;
    }

    if let Some(now) = o.home_time {
        let x = ui.responsive_item(y, text.oled_home_time, text.oled_home_time_desc, first);
        let cy = ui.control_top(y);
        let labels: Vec<String> = HOME_TIMES
            .iter()
            .map(|&t| i18n::home_time_label(t))
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let more = ui.segmented(controls(x, cy), &labels, home_time_index(now), |i| {
            Hit::Oled(OledHit::HomeTime(i))
        });
        y += ui.row(CONTROL_END + more);
        first = false;
    }

    let sliders = [
        (
            o.dim.is_some(),
            text.oled_dim,
            text.oled_dim_desc,
            AccValue::OledDim,
        ),
        (
            o.low_battery.is_some(),
            text.oled_low_battery,
            text.oled_low_battery_desc,
            AccValue::OledLowBattery,
        ),
    ];
    for (read, title, desc, a) in sliders {
        if !read {
            continue;
        }
        let x = ui.responsive_item(y, title, desc, first);
        let cy = ui.control_top(y);
        ui.slider_row(s, x, right() - 20, cy + 16, Value::Acc(a), true);
        y += ui.row(CONTROL_END);
        first = false;
    }

    if let Some(sv) = o.screensaver {
        let x = ui.responsive_item(y, text.oled_screensaver, text.oled_screensaver_desc, first);
        let cy = ui.control_top(y);
        ui.toggle(x, cy + 22, sv.on, Hit::Oled(OledHit::ScreensaverOn), true);
        let labels: Vec<String> = (1..=SCREENSAVER_ITEMS).map(|n| n.to_string()).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let item = (sv.item < SCREENSAVER_ITEMS).then_some(sv.item as usize);
        // Which screensaver only matters while it is on.
        let more = ui.segmented_if(
            rect(x + 52, cy + 16, right() - 20, cy + 48),
            &labels,
            item,
            sv.on,
            |i| Hit::Oled(OledHit::ScreensaverItem(i as u8)),
        );
        y += ui.row(CONTROL_END + more);
        first = false;
    }

    if let Some(r) = o.roller {
        let x = ui.responsive_item(y, text.oled_roller, text.oled_roller_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            controls(x, cy),
            &text.oled_rollers,
            ROLLERS.iter().position(|&x| x == r),
            |i| Hit::Oled(OledHit::Roller(i)),
        );
        y += ui.row(CONTROL_END + more);
    }
    ui.card_end(y)
}

/// The numbers of `slots`, from 1: the labels of their check boxes.
fn slot_labels(slots: Slots) -> &'static [&'static str] {
    const NUMBERS: [&str; 16] = [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
    ];
    &NUMBERS[..(slots.count as usize).min(NUMBERS.len())]
}

/// Clicks on the card.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Oled(hit) = hit else { return };
    let o = &c.view.accessory.oled;
    let edit = match hit {
        OledHit::Home => {
            let Some(now) = o.home else { return };
            let choices = home_choices();
            let names: Vec<String> = choices.iter().map(|&h| i18n::home_screen_name(h)).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let picked = menu(
                Hit::Oled(OledHit::Home),
                &names,
                choices.iter().position(|&h| h == now),
            );
            // The view may have changed while the menu was open.
            let still = with(|s| s.pane()?.view.as_ref()?.accessory.oled.home).flatten();
            match (picked, still) {
                (Some(i), Some(_)) => Some(OledEdit::Home(choices[i])),
                _ => None,
            }
        }
        OledHit::Animation(n) => o
            .animations
            .map(|s| OledEdit::Animations(toggled_slot(s, n))),
        OledHit::Image(n) => o.images.map(|s| OledEdit::Images(toggled_slot(s, n))),
        OledHit::HomeTime(i) => HOME_TIMES.get(i).map(|&t| OledEdit::HomeTime(t)),
        OledHit::ScreensaverOn => o
            .screensaver
            .map(|sv| OledEdit::Screensaver(Screensaver { on: !sv.on, ..sv })),
        OledHit::ScreensaverItem(item) => o
            .screensaver
            .map(|sv| OledEdit::Screensaver(Screensaver { item, ..sv })),
        OledHit::Roller(i) => ROLLERS.get(i).map(|&r| OledEdit::Roller(r)),
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
