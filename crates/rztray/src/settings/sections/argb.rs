//! ARGB controllers ([`rzproto::catalog::Cap::Argb`]) on the Accessory
//! page: a table with, per port, the effect the port stores and what the
//! controller detects on it, the LED count of its strip and a static
//! colour for it; then the auto-detection switch, and the Information
//! card with the power state the controller reported when the page was
//! read (nothing polls it). Each row shows once read. A port's colour is its class 0f lighting region,
//! the same one the Lighting page edits, where its other effects are.

use rzproto::{Effect, Rgb, EFFECT_NAMES};

use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::{rect, rgb};
use crate::i18n::{self, t};
use crate::model::accessory::AccValue;
use crate::model::argb::ArgbView;
#[cfg(windows)]
use crate::model::lighting::LightingEdit;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::platform;
use crate::settings::widgets::{controls_width, Ui, SWITCH_END};
#[cfg(windows)]
use crate::settings::{commit, with};
use crate::settings::{right, Hit, State, Value, L};

/// A control of the ARGB card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgbHit {
    /// The static colour of a port (1-based).
    Color(u8),
    AutoDetect,
}

/// A port's row in the table: its name and what it holds on two lines,
/// 32-pixel controls beside them.
const PORT_ROW: i32 = 56;
/// The static colour's button, and the room between it and the slider.
const BUTTON: i32 = 100;
const GAP: i32 = 8;

/// The effect port `port` stores, when its lighting was read.
fn effect(v: &DeviceView, port: u8) -> Option<&Effect> {
    v.lighting.region(ArgbView::region(port))?.effect.as_ref()
}

/// Whether the port's region takes a static colour.
fn takes_static(v: &DeviceView, port: u8) -> bool {
    v.lighting
        .region(ArgbView::region(port))
        .is_some_and(|r| v.lighting.offers_in(r, &Effect::Static(Rgb(0, 0, 0))))
}

/// An effect's name as the Lighting page shows it.
fn effect_name(e: &Effect) -> String {
    let text = t();
    e.name()
        .and_then(|n| EFFECT_NAMES.iter().position(|x| *x == n))
        .and_then(|i| text.effects.get(i))
        .map_or(text.argb_other_effect, |s| *s)
        .to_string()
}

/// The ports' table from `top` (one description for all, then a row for
/// each port: its effect and the LEDs detected under its name, the LED
/// count and the static colour), the detection switch, then the
/// Information card with the power state. Returns the bottom of the last
/// (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let a = &v.accessory.argb;
    if !a.any_read() {
        return top;
    }
    let text = t();
    let ports = a.counts.is_some();
    if !ports && a.auto_detect.is_none() {
        return info::below(ui, s, top, top, &power(a));
    }
    // Where the card ends while its texts take the lines they were given
    // room for; it ends where its rows do.
    let table = if ports {
        72 + a.ports as i32 * PORT_ROW
    } else {
        0
    };
    let switch = if a.auto_detect.is_some() { 72 } else { 0 };
    ui.card(rect(L, top, right(), top + table + switch));
    let x1 = right() - 20;
    let mut y = top;
    if ports {
        y += info::head(ui, top, text.argb_table, text.argb_table_desc, None);
        // The count's slider, as wide as a row's controls less what the
        // colour beside it takes of them, and the colour.
        let slider = controls_width() - BUTTON / 2;
        let x = x1 - BUTTON - GAP - slider;
        for port in a.port_numbers() {
            ui.separator(y);
            let e = effect(v, port);
            ui.text(
                &i18n::argb_port(port),
                rect(L + 20, y + 9, x - 12, y + 29),
                13,
                600,
                ui.c.text,
            );
            let line = i18n::argb_port_line(e.map(effect_name).as_deref(), a.detected(port));
            ui.text(
                &line,
                rect(L + 20, y + 28, x - 12, y + 46),
                12,
                400,
                ui.c.muted,
            );
            let id = Value::Acc(AccValue::ArgbLeds(port));
            ui.slider_row(s, x, x + slider, y + 12, id, true);
            if let Some(e) = e.filter(|_| takes_static(v, port)) {
                let swatch = rect(x1 - BUTTON, y + 12, x1, y + 44);
                let hit = Hit::Argb(ArgbHit::Color(port));
                match e {
                    Effect::Static(Rgb(r, g, b)) => {
                        let border = if ui.hovered(hit) {
                            ui.c.accent
                        } else {
                            ui.c.border
                        };
                        ui.p.round_r(swatch, 6, rgb(*r, *g, *b), border);
                        ui.hit(swatch, hit);
                    }
                    _ => ui.button(text.argb_static, swatch, hit),
                }
            }
            y += PORT_ROW;
        }
    }

    if let Some(on) = a.auto_detect {
        let (title, desc) = (text.argb_auto_detect, text.argb_auto_detect_desc);
        let hit = Hit::Argb(ArgbHit::AutoDetect);
        ui.switch_item(y, title, desc, !ports, on, hit, true);
        y += ui.row(SWITCH_END);
    }
    let end = ui.card_end(y);
    info::below(ui, s, top, end, &power(a))
}

/// What the controller only reports: its power state.
fn power(a: &ArgbView) -> Vec<info::Row> {
    (a.power.is_some() || a.external_power.is_some())
        .then(|| {
            (
                t().argb_power.to_string(),
                i18n::argb_power_text(a.external_power, a.power),
            )
        })
        .into_iter()
        .collect()
}

/// Windows' colour dialog, starting at `initial`; `None` when cancelled.
/// It remembers custom colours while the window is open, as the Lighting
/// page's does.
#[cfg(windows)]
pub(super) fn choose_color(initial: Rgb) -> Option<Rgb> {
    let (hwnd, mut custom) = with(|s| (s.hwnd, s.custom_colors))?;
    let Rgb(r, g, b) = initial;
    let picked = platform::choose_color(hwnd, rgb(r, g, b), &mut custom);
    with(|s| s.custom_colors = custom);
    let c = picked?;
    Some(Rgb(c.r(), c.g(), c.b()))
}

/// Clicks on the colours and the switch.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Argb(hit) = hit else { return };
    match hit {
        ArgbHit::Color(port) => {
            let Some(now) = effect(&c.view, port) else {
                return;
            };
            let initial = match now {
                Effect::Static(c) => *c,
                _ => Rgb(255, 255, 255),
            };
            let Some(new) = choose_color(initial) else {
                return;
            };
            commit(
                LightingEdit::Effect {
                    region: ArgbView::region(port),
                    effect: Effect::Static(new),
                }
                .into(),
            );
        }
        ArgbHit::AutoDetect => {
            if let Some(e) = c.view.accessory.argb.toggle_auto_detect() {
                commit(e.into());
            }
        }
    }
}
