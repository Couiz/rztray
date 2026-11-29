//! Lighting ([`rzproto::catalog::Cap::Lighting`], the families in
//! [`crate::model::lighting::Driver`]) and game mode
//! ([`rzproto::catalog::Cap::GameMode`]): the brightness of an LED region
//! and game mode in one card, then the region's effect.
//!
//! A device with one region (the BlackWidow V3 Pro's backlight) shows no
//! region names. With more, a zone picker comes first and the cards below
//! are for the zone picked. Regions and settings whose read failed are
//! left out, and so is the brightness of a device whose host dims its
//! colours while its effect has none.
//!
//! Class 03's effect of every LED cannot be read back: its card picks no
//! effect and says so until one is set, then shows the one set here. When
//! it covers every LED it stays under whichever zone is picked. The lid
//! logo of a laptop takes off, static and breathing in its own colour, and
//! one LED (Cynosa Pro) breathes in one colour.

use std::cell::Cell;

use rzproto::catalog::{BrightnessKind, Status};
use rzproto::{Category, Colors as EffectColors, Direction, Effect, Rgb, Speed, EFFECT_NAMES};

#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, rect, rgb, text_on, Rect};
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::model::gamemode::GameModeEdit;
#[cfg(windows)]
use crate::model::lighting::LightingEdit;
use crate::model::lighting::{EffectScope, LightingView, RegionView};
use crate::model::DeviceView;
#[cfg(windows)]
use crate::platform;
use crate::settings::widgets::{Ui, CENTER, CONTROL_END, SWITCH_END};
#[cfg(windows)]
use crate::settings::{commit, invalidate, with};
use crate::settings::{right, Hit, State, Value, L};

thread_local! {
    /// The zone picked on the Lighting page: the product and region id.
    static PICKED: Cell<Option<(u16, u8)>> = const { Cell::new(None) };
}

/// The zone picked for this device's product, if any.
fn picked(v: &DeviceView) -> Option<u8> {
    PICKED
        .with(Cell::get)
        .filter(|(product, _)| *product == v.info.product)
        .map(|(_, id)| id)
}

/// A title with the region's name when the device has several and no
/// zone picker names it.
fn titled(title: &str, l: &LightingView, r: &RegionView) -> String {
    if l.regions.len() > 1 && !l.picker() {
        format!("{title} · {}", i18n::region_name(&r.region))
    } else {
        title.to_string()
    }
}

/// What the brightness row says. The BlackWidow V3 Pro keeps its text.
fn brightness_desc(v: &DeviceView) -> &'static str {
    let text = t();
    match v.lighting.brightness {
        BrightnessKind::Software => text.brightness_soft_desc,
        _ if v.info.status == Status::Verified && v.info.category == Category::Keyboard => {
            text.brightness_desc
        }
        _ => text.brightness_device_desc,
    }
}

/// What the effect card says. Keyboards keep their text.
fn effect_desc(v: &DeviceView, r: &RegionView, custom: bool) -> &'static str {
    let text = t();
    if r.unreadable {
        return if r.effect.is_some() {
            text.effect_unread_set_desc
        } else {
            text.effect_unread_desc
        };
    }
    if r.scope == EffectScope::Logo {
        return text.effect_logo_desc;
    }
    match (v.info.category == Category::Keyboard, custom) {
        (true, false) => text.effect_desc,
        (true, true) => text.effect_custom_desc,
        (false, false) => text.effect_device_desc,
        (false, true) => text.effect_device_custom_desc,
    }
}

/// A chip: its label, whether it is the one set, and its click.
type Chip<'a> = (&'a str, bool, Hit);

/// A card with a title, a description, chips in rows that wrap at its
/// edge, and `extra` height under them. Returns where the chips end and
/// the card's bottom.
fn chip_card(
    ui: &mut Ui,
    s: &State,
    top: i32,
    title: &str,
    desc: &str,
    chips: &[Chip],
    extra: i32,
) -> (i32, i32) {
    let c = colors(s.theme);
    let (mut x, mut y) = (L + 20, ui.description_start(desc, top));
    let mut boxes: Vec<Rect> = Vec::new();
    for (label, ..) in chips {
        let w = ui.p.text_width(label, 12, 600) + 24;
        if x + w > right() - 20 && x > L + 20 {
            (x, y) = (L + 20, y + 34);
        }
        boxes.push(rect(x, y, x + w, y + 28));
        x += w + 6;
    }
    let rows_end = y + 28;
    let bottom = rows_end + 20 + extra;
    ui.card(rect(L, top, right(), bottom));
    ui.text(
        title,
        rect(L + 20, top + 14, right() - 20, top + 34),
        14,
        600,
        c.text,
    );
    ui.describe(desc, top);
    for (&(label, on, hit), r) in chips.iter().zip(boxes) {
        if on {
            ui.p.round_r(r, 14, c.accent, c.accent);
            ui.p.text(label, r, 12, 600, text_on(c.accent), CENTER);
        } else {
            let fill = if ui.hovered(hit) { c.hover } else { c.control };
            ui.p.round_r(r, 14, fill, c.border);
            ui.p.text(label, r, 12, 400, c.text, CENTER);
            ui.hit(r, hit);
        }
    }
    (rows_end, bottom)
}

/// The zone picker: one chip per region read. Returns its bottom.
fn draw_zones(ui: &mut Ui, s: &State, l: &LightingView, at: u8, top: i32) -> i32 {
    let text = t();
    let names: Vec<(String, u8)> = l
        .shown()
        .iter()
        .map(|r| (i18n::region_name(&r.region), r.region.id))
        .collect();
    let chips: Vec<Chip> = names
        .iter()
        .map(|(n, id)| (n.as_str(), *id == at, Hit::LightRegion(*id)))
        .collect();
    chip_card(ui, s, top, text.zone, text.zone_desc, &chips, 0).1
}

/// The lighting cards from `top`; returns where they end (`top` when
/// nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let text = t();
    let l = &v.lighting;
    let focus = l.focus(picked(v));
    let lit: Vec<&RegionView> = focus
        .iter()
        .copied()
        .filter(|r| l.brightness_shown(r))
        .collect();
    let game_mode = super::gamemode::in_lighting_card(v);
    let game_mode_h = if game_mode.is_some() { 72 } else { 0 };
    let mut top = top;
    let mut end = top;

    if let (true, Some(r)) = (l.picker(), focus.first()) {
        end = draw_zones(ui, s, l, r.region.id, top);
        top = end + 12;
    }

    // Brightness and game mode; settings the device did not answer for are
    // left out.
    let card_h = 96 * lit.len() as i32 + game_mode_h;
    if card_h > 0 {
        ui.card(rect(L, top, right(), top + card_h));
        let mut y = top;
        for (n, r) in lit.iter().enumerate() {
            let x = ui.responsive_item(
                y,
                &titled(text.brightness, l, r),
                brightness_desc(v),
                n == 0,
            );
            let cy = ui.control_top(y);
            let id = Value::Brightness(r.region.id);
            ui.slider_row(s, x, right() - 20, cy + 16, id, true);
            y += ui.row(CONTROL_END);
        }
        if let Some(on) = game_mode {
            let (title, desc) = (text.game_mode, text.game_mode_desc);
            ui.switch_item(y, title, desc, lit.is_empty(), on, Hit::GameMode, true);
            y += ui.row(SWITCH_END);
        }
        end = ui.card_end(y);
        top = end + 12;
    }

    for r in l.effect_cards(picked(v)) {
        end = draw_effect(ui, s, v, r, r.effect.as_ref(), top);
        top = end + 12;
    }
    end
}

/// The effect card's title. An effect of every LED says so on a device
/// with several regions; its region's brightness stays its own.
fn effect_title(l: &LightingView, r: &RegionView) -> String {
    let title = t().effect;
    if l.regions.len() > 1 && l.covers_all(r) {
        format!(
            "{title} · {}",
            i18n::region_name(&rzproto::cap::light0f::ALL)
        )
    } else {
        titled(title, l, r)
    }
}

/// The effect card of one region from `top`; returns its bottom. Without
/// an effect (one that cannot be read back and was not set here), the
/// chips alone, none of them picked.
fn draw_effect(
    ui: &mut Ui,
    s: &State,
    v: &DeviceView,
    region: &RegionView,
    effect: Option<&Effect>,
    top: i32,
) -> i32 {
    let c = colors(s.theme);
    let text = t();
    let l = &v.lighting;
    let id = region.region.id;
    let like = effect.unwrap_or(&Effect::Off);
    let shown = effect.and_then(Effect::name);
    // Only the effects the device offers.
    let chips: Vec<Chip> = text
        .effects
        .iter()
        .enumerate()
        .filter(|&(i, _)| {
            Effect::named(EFFECT_NAMES[i], like).is_some_and(|e| l.offers_in(region, &e))
        })
        .map(|(i, label)| (*label, shown == Some(EFFECT_NAMES[i]), Hit::Effect(id, i)))
        .collect();
    let (rows_end, bottom) = chip_card(
        ui,
        s,
        top,
        &effect_title(l, region),
        effect_desc(v, region, effect.is_some() && shown.is_none()),
        &chips,
        effect.map_or(0, |e| effect_rows(e, region)) * 44,
    );
    let Some(effect) = effect else {
        return bottom;
    };

    let mut y = rows_end + 16;
    let label =
        |ui: &Ui, t: &str, y: i32| ui.text(t, rect(L + 20, y, L + 130, y + 32), 12, 400, c.muted);
    let (first, second) = effect_colors(effect);
    let swatch = |ui: &mut Ui, x: i32, y: i32, color: Rgb, i: usize| {
        let r = rect(x, y, x + 64, y + 32);
        let hit = Hit::Color(id, i);
        let border = if ui.hovered(hit) { c.accent } else { c.border };
        ui.p.round_r(r, 6, rgb(color.0, color.1, color.2), border);
        ui.hit(r, hit);
    };
    let multi = match effect {
        Effect::Breathing(m) | Effect::Starlight { colors: m, .. } if region.multicolor() => {
            Some(*m)
        }
        _ => None,
    };
    if !region.colored() {
        // The lid logo shines in its own colour.
    } else if let Some(m) = multi {
        label(ui, text.colors, y);
        let picked = match m {
            EffectColors::One(_) => 0,
            EffectColors::Two(..) => 1,
            EffectColors::Random => 2,
        };
        let end = (L + 130 + 330).min(right() - 20);
        // The choices of an effect are in boxes that keep their width,
        // their names short: one row each.
        ui.segmented_rows(
            rect(L + 130, y, end, y + 32),
            1,
            &text.color_modes,
            Some(picked),
            |i| Hit::ColorMode(id, i),
        );
        y += 44;
        if picked < 2 {
            label(ui, text.color, y);
            swatch(ui, L + 130, y, first, 0);
            if let (1, Some(b)) = (picked, second) {
                swatch(ui, L + 130 + 76, y, b, 1);
            }
            y += 44;
        }
    } else if matches!(
        effect,
        Effect::Static(_) | Effect::Ripple(_) | Effect::Reactive { .. } | Effect::Breathing(_)
    ) {
        label(ui, text.color, y);
        swatch(ui, L + 130, y, first, 0);
        y += 44;
    }
    if let Effect::Wave { direction, .. } | Effect::Wheel(direction) = *effect {
        label(ui, text.direction, y);
        let end = (L + 130 + 220).min(right() - 20);
        ui.segmented_rows(
            rect(L + 130, y, end, y + 32),
            1,
            &text.directions,
            Some(if direction == Direction::Left { 0 } else { 1 }),
            |i| Hit::Direction(id, i),
        );
        y += 44;
    }
    let speed = match *effect {
        Effect::Wave { speed, .. } if region.wave_speed() => Some(speed),
        Effect::Reactive { speed, .. } | Effect::Starlight { speed, .. } => Some(speed),
        _ => None,
    };
    if let Some(sp) = speed {
        label(ui, text.speed, y);
        let end = (L + 130 + 330).min(right() - 20);
        ui.segmented_rows(
            rect(L + 130, y, end, y + 32),
            1,
            &text.speeds,
            Speed::ALL.iter().position(|(_, x)| *x == sp),
            |i| Hit::Speed(id, i),
        );
    }
    bottom
}

/// How many rows of settings an effect has under its chips, in `r`.
fn effect_rows(e: &Effect, r: &RegionView) -> i32 {
    if !r.colored() {
        return 0;
    }
    if !r.multicolor() && matches!(e, Effect::Breathing(_)) {
        return 1;
    }
    match e {
        Effect::Static(_) | Effect::Ripple(_) | Effect::Wheel(_) => 1,
        Effect::Wave { .. } if !r.wave_speed() => 1,
        Effect::Reactive { .. } | Effect::Wave { .. } => 2,
        Effect::Breathing(EffectColors::Random) => 1,
        Effect::Breathing(_) => 2,
        Effect::Starlight {
            colors: EffectColors::Random,
            ..
        } => 2,
        Effect::Starlight { .. } => 3,
        _ => 0,
    }
}

/// The name of a lighting effect, as the Lighting page shows it.
pub fn effect_name(e: &Effect) -> String {
    match e.name() {
        Some(n) => EFFECT_NAMES
            .iter()
            .position(|x| *x == n)
            .map_or_else(|| n.to_string(), |i| t().effects[i].to_string()),
        None => t().effect_custom.to_string(),
    }
}

/// An effect's first and second colours.
fn effect_colors(e: &Effect) -> (Rgb, Option<Rgb>) {
    const GREEN: Rgb = Rgb(0, 255, 0);
    let pair = |c: &EffectColors| match *c {
        EffectColors::One(a) => (a, None),
        EffectColors::Two(a, b) => (a, Some(b)),
        EffectColors::Random => (GREEN, None),
    };
    match e {
        Effect::Static(c) | Effect::Ripple(c) | Effect::Reactive { color: c, .. } => (*c, None),
        Effect::Breathing(c) | Effect::Starlight { colors: c, .. } => pair(c),
        _ => (GREEN, None),
    }
}

/// The effect of region `id` as the window shows it now.
#[cfg(windows)]
fn effect_now(id: u8) -> Option<Effect> {
    with(|s| {
        let v = s.pane()?.view.as_ref()?;
        v.lighting.region(id)?.effect.clone()
    })
    .flatten()
}

/// Sets region `region`'s effect, as the region can show it.
#[cfg(windows)]
fn set_effect(region: u8, effect: Effect) {
    let fit = with(|s| {
        let v = s.pane()?.view.as_ref()?;
        Some(v.lighting.region(region)?.fit(effect.clone()))
    })
    .flatten()
    .unwrap_or(effect);
    commit(
        LightingEdit::Effect {
            region,
            effect: fit,
        }
        .into(),
    );
}

/// The colour dialog for colour `i` of region `id`'s effect. Windows' own
/// dialog: nothing to draw, and it remembers custom colours while the
/// window is open.
#[cfg(windows)]
fn pick_color(id: u8, effect: &Effect, i: usize) {
    let (first, second) = effect_colors(effect);
    let Rgb(r, g, b) = if i == 0 {
        first
    } else {
        second.unwrap_or(first)
    };
    let Some((hwnd, mut custom)) = with(|s| (s.hwnd, s.custom_colors)) else {
        return;
    };
    let picked = platform::choose_color(hwnd, rgb(r, g, b), &mut custom);
    with(|s| s.custom_colors = custom);
    let Some(c) = picked else {
        return;
    };
    let new = Rgb(c.r(), c.g(), c.b());
    // Built from the effect as it is now: a reread may have come in while
    // the dialog was open.
    let Some(now) = effect_now(id) else {
        return;
    };
    let e = match now {
        Effect::Static(_) => Effect::Static(new),
        Effect::Ripple(_) => Effect::Ripple(new),
        Effect::Reactive { speed, .. } => Effect::Reactive { color: new, speed },
        Effect::Breathing(c) => Effect::Breathing(with_color(c, i, new)),
        Effect::Starlight { colors, speed } => Effect::Starlight {
            colors: with_color(colors, i, new),
            speed,
        },
        _ => return,
    };
    set_effect(id, e);
}

fn with_color(c: EffectColors, i: usize, new: Rgb) -> EffectColors {
    match (c, i) {
        (EffectColors::Two(_, b), 0) => EffectColors::Two(new, b),
        (EffectColors::Two(a, _), _) => EffectColors::Two(a, new),
        _ => EffectColors::One(new),
    }
}

/// Clicks on the lighting cards.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let effect = |id: u8| c.view.lighting.region(id).and_then(|r| r.effect.clone());
    match hit {
        Hit::LightRegion(id) => {
            PICKED.with(|p| p.set(Some((c.view.info.product, id))));
            invalidate();
        }
        Hit::Effect(id, i) => {
            // An effect that cannot be read back and was not set yet: the
            // defaults.
            let Some(r) = c.view.lighting.region(id) else {
                return;
            };
            let like = match &r.effect {
                Some(now) => now.clone(),
                None if r.unreadable => Effect::Off,
                None => return,
            };
            if let Some(e) = Effect::named(EFFECT_NAMES[i], &like) {
                set_effect(id, e);
            }
        }
        Hit::ColorMode(id, i) => {
            let Some(effect) = effect(id) else { return };
            let (first, second) = effect_colors(&effect);
            let colors = match i {
                0 => EffectColors::One(first),
                1 => EffectColors::Two(first, second.unwrap_or(Rgb(0, 0, 255))),
                _ => EffectColors::Random,
            };
            let e = match effect {
                Effect::Breathing(_) => Effect::Breathing(colors),
                Effect::Starlight { speed, .. } => Effect::Starlight { colors, speed },
                _ => return,
            };
            set_effect(id, e);
        }
        Hit::Color(id, i) => {
            if let Some(effect) = effect(id) {
                pick_color(id, &effect, i);
            }
        }
        Hit::Direction(id, i) => {
            let direction = if i == 0 {
                Direction::Left
            } else {
                Direction::Right
            };
            let e = match effect(id) {
                Some(Effect::Wave { speed, .. }) => Effect::Wave { direction, speed },
                Some(Effect::Wheel(_)) => Effect::Wheel(direction),
                _ => return,
            };
            set_effect(id, e);
        }
        Hit::Speed(id, i) => {
            let speed = Speed::ALL[i].1;
            let e = match effect(id) {
                Some(Effect::Wave { direction, .. }) => Effect::Wave { direction, speed },
                Some(Effect::Reactive { color, .. }) => Effect::Reactive { color, speed },
                Some(Effect::Starlight { colors, .. }) => Effect::Starlight { colors, speed },
                _ => return,
            };
            set_effect(id, e);
        }
        Hit::GameMode => {
            if let Some(on) = super::gamemode::in_lighting_card(&c.view) {
                commit(GameModeEdit(!on).into());
            }
        }
        _ => {}
    }
}
