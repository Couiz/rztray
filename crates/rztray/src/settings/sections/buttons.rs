//! Mouse buttons ([`rzproto::catalog::Cap::Buttons`]): a picture of the
//! mouse and the editor for the selected button.
//!
//! The picture has the eight buttons of [`BUTTONS`]; a device's other
//! buttons are chips under it, named after the catalog's names for them
//! ([`i18n::button_name`]). Buttons whose read failed are left out. Every
//! chip says what its button does, in the same words; one that does
//! something else than out of the box says it in the accent colour, with
//! a dot in its corner. A line goes from each chip beside the picture to
//! its button on it.
//!
//! A controller has the capability too, for its extra buttons: no mouse
//! to draw and other things to assign, so its page is
//! [`super::pad_buttons`].

use rzproto::catalog::Category;
use rzproto::{keys, Action, Button, DpiAction, Layer};

#[cfg(windows)]
use super::editor::value_menu;
use super::editor::{dpi_action_index, draw_editor, media_name, title_room};
#[cfg(windows)]
use super::Ctx;
use crate::editor::{self, BUTTONS};
use crate::gfx::{colors, mix, rect, Rect, Seg};
use crate::i18n::{self, t};
use crate::model::buttons::LAYERS;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::capture::start_capture;
use crate::settings::widgets::{Ui, CENTER};
#[cfg(windows)]
use crate::settings::{invalidate, set_button, with};
use crate::settings::{right, Hit, Pane, State, L};

/// What a button does, short, under its name on the picture of the mouse.
pub(super) fn short_action(a: &Action) -> String {
    let text = t();
    match a {
        Action::Mouse(b) => i18n::mouse_action(*b).into(),
        Action::Key { modifiers, usage } => keys::format_combo(*modifiers, *usage),
        Action::Media(u) => media_name(*u),
        Action::Dpi(DpiAction::Clutch { x, y }) if x == y => i18n::clutch(&x.to_string()),
        Action::Dpi(DpiAction::Clutch { x, y }) => i18n::clutch(&format!("{x}x{y}")),
        Action::Dpi(d) => dpi_action_index(d)
            .map_or("?", |i| text.dpi_actions_short[i])
            .into(),
        Action::DoubleClick => text.double_click_action.into(),
        Action::MouseTurbo { button, rate } => i18n::turbo(i18n::mouse_button(*button), *rate),
        Action::KeyTurbo {
            modifiers,
            usage,
            rate,
        } => i18n::turbo(&keys::format_combo(*modifiers, *usage), *rate),
        Action::Disabled => text.disabled_action.into(),
        Action::Profile(p) => i18n::profile_action(*p),
        Action::Power(p) => i18n::power_action(*p).into(),
        Action::Hypershift => "Hypershift".into(),
        Action::Raw { .. } => text.other_action.into(),
    }
}

/// The mouse outline, in the coordinates of a 120 × 210 box.
const BODY: [Seg; 7] = [
    Seg::Curve([30.0, 6.0, 14.0, 32.0, 14.0, 72.0]),
    Seg::Line(14.0, 142.0),
    Seg::Curve([14.0, 178.0, 34.0, 200.0, 60.0, 200.0]),
    Seg::Curve([86.0, 200.0, 106.0, 178.0, 106.0, 142.0]),
    Seg::Line(106.0, 72.0),
    Seg::Curve([106.0, 32.0, 90.0, 6.0, 60.0, 6.0]),
    Seg::Line(60.0, 6.0),
];
const LEFT_KEY: [Seg; 4] = [
    Seg::Curve([32.0, 9.0, 16.0, 34.0, 16.0, 72.0]),
    Seg::Line(16.0, 75.0),
    Seg::Curve([30.0, 79.0, 44.0, 80.0, 58.0, 80.0]),
    Seg::Line(58.0, 8.0),
];
const RIGHT_KEY: [Seg; 4] = [
    Seg::Curve([88.0, 9.0, 104.0, 34.0, 104.0, 72.0]),
    Seg::Line(104.0, 75.0),
    Seg::Curve([90.0, 79.0, 76.0, 80.0, 62.0, 80.0]),
    Seg::Line(62.0, 8.0),
];
/// Hot spots in the 120 × 210 box, by index in [`BUTTONS`]. The wheel
/// overlaps the main buttons and must win there; it is split in three, top
/// to bottom: wheel up, middle click, wheel down.
const SPOTS: [(usize, [i32; 4]); 8] = [
    (5, [54, 18, 66, 30]),
    (2, [54, 30, 66, 41]),
    (6, [54, 41, 66, 53]),
    (0, [16, 8, 58, 80]),
    (1, [62, 8, 104, 80]),
    (4, [4, 82, 18, 106]),
    (3, [4, 106, 18, 130]),
    (7, [46, 154, 74, 182]),
];
/// Where the name chips of [`BUTTONS`] sit, left and right of the mouse:
/// index and height on the card.
const LEFT_CHIPS: [(usize, i32); 4] = [(0, 28), (4, 112), (3, 164), (7, 236)];
const RIGHT_CHIPS: [(usize, i32); 4] = [(1, 28), (5, 88), (2, 136), (6, 184)];
/// The height of a wrapped line of 12 px text.
const DESC_LINE: i32 = 16;
/// A chip's height.
const CHIP: i32 = 40;
/// How far from the middle of the picture the chips beside it begin.
const CHIP_GAP: i32 = 100;
/// Where the picture's 120 × 210 box begins on the card, left of the
/// card's middle and under its top, and how many times its size it is
/// drawn.
const PICTURE: (i32, i32, f32) = (75, 22, 1.25);

/// A button's name: the window's own for the eight on the picture, one
/// made from the catalog's for the others.
fn name_of(v: &DeviceView, i: usize) -> String {
    let Some(def) = v.buttons.defs.get(i) else {
        return String::new();
    };
    match BUTTONS.iter().position(|b| b.0 == def.id) {
        Some(b) => t().buttons[b].to_string(),
        None => i18n::button_name(def.name),
    }
}

/// What the chip of button `i`, which does `a`, says under its name, and
/// whether that is a change from the usual; with no usual known it is no
/// change as far as anybody knows.
fn under(v: &DeviceView, i: usize, a: &Action) -> (String, bool) {
    let changed = home(v, i).is_some_and(|usual| usual != *a);
    (short_action(a), changed)
}

/// Where the line from the chip of each of [`BUTTONS`] ends on the
/// picture, in the 120 × 210 box: on the button, towards the side its
/// chip is on. Down each side they come in the order of the chips there
/// ([`LEFT_CHIPS`], [`RIGHT_CHIPS`]), so no two lines cross.
const ANCHORS: [(f32, f32); 8] = [
    (38.0, 20.8),
    (82.0, 20.8),
    (66.0, 36.0),
    (10.0, 118.0),
    (10.0, 94.0),
    (66.0, 24.0),
    (66.0, 48.0),
    (51.0, 168.0),
];
/// How far a line runs level before it ends: the three that end on the
/// wheel come in side by side, not to one point.
const LEVEL: f32 = 6.0;

/// The line to button `b` of [`BUTTONS`] from the chip whose edge towards
/// the picture has its middle at `from`, `left` of the picture or right
/// of it, in the 120 × 210 box: to where it turns, then level to its end
/// on the button.
fn lead(b: usize, left: bool, from: (f32, f32)) -> [(f32, f32); 3] {
    let (x, y) = ANCHORS[b];
    let turn = if left { x - LEVEL } else { x + LEVEL };
    [from, (turn, y), (x, y)]
}

/// The middle of the edge towards the picture of a chip beside it, `y`
/// under the card's top, in the 120 × 210 box.
fn chip_edge(y: i32, left: bool) -> (f32, f32) {
    let (ox, oy, k) = PICTURE;
    let x = if left { -CHIP_GAP } else { CHIP_GAP };
    ((x + ox) as f32 / k, (y + CHIP / 2 - oy) as f32 / k)
}

/// How wide a chip is for its name and what it says under it.
pub(super) fn chip_width(ui: &Ui, name: &str, short: &str) -> i32 {
    let short = ui.p.text_width(short, 11, 400) + 16;
    ui.p.text_width(name, 12, 600).max(short) + 28
}

fn chip_height(name: &str, short: &str, changed: bool) -> i32 {
    if !changed && name.to_lowercase() == short.to_lowercase() {
        28
    } else {
        CHIP
    }
}

/// The layer shown, by index in [`LAYERS`]; the Normal one on a device
/// without Hypershift.
fn layer(p: &Pane, v: &DeviceView) -> usize {
    if v.buttons.layers().len() > 1 {
        p.layer.min(1)
    } else {
        0
    }
}

/// Explains the accent dot used on changed button tiles on either Buttons page.
pub(super) fn changed_legend(ui: &mut Ui, bottom: i32) {
    ui.p.ellipse(
        rect(L + 20, bottom - 16, L + 26, bottom - 10),
        Some(ui.c.accent),
        None,
    );
    ui.text(
        t().changed_legend,
        rect(L + 32, bottom - 22, right() - 20, bottom - 4),
        11,
        400,
        ui.c.muted,
    );
}

/// A button's chip `r`: its name, and under it what it does (`short`);
/// in the accent colour, with a dot in the chip's corner, when `changed`
/// from what it does out of the box. Clicking selects it; `on` when it
/// is the selected one.
pub(super) fn chip(
    ui: &mut Ui,
    mut r: Rect,
    name: &str,
    short: &str,
    on: bool,
    changed: bool,
    hit: Hit,
) {
    let height = chip_height(name, short, changed);
    let middle = (r.top + r.bottom) / 2;
    r.top = middle - height / 2;
    r.bottom = r.top + height;
    let c = ui.c;
    let fill = if ui.hovered(hit) { c.hover } else { c.control };
    ui.p.round_r(r, 6, fill, if on { c.accent } else { c.border });
    if on {
        ui.p.round_r(
            rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
            5,
            fill,
            c.accent,
        );
    }
    ui.hit(r, hit);
    // Not what the button does out of the box: a dot in the corner.
    if changed {
        ui.p.ellipse(changed_dot(r), Some(c.accent), None);
    }
    let short = if changed {
        format!("→ {short}")
    } else if name.to_lowercase() == short.to_lowercase() {
        String::new()
    } else {
        short.to_string()
    };
    ui.text(
        name,
        rect(
            r.left + 11,
            r.top + 4,
            r.right - 6,
            if short.is_empty() {
                r.bottom - 4
            } else {
                r.top + 21
            },
        ),
        12,
        600,
        c.text,
    );
    if !short.is_empty() {
        ui.text(
            &short,
            rect(r.left + 11, r.top + 20, r.right - 6, r.top + 36),
            11,
            400,
            if changed { c.accent } else { c.muted },
        );
    }
}

/// The Buttons page from `top`; returns where it ends (`top` when no
/// button was read).
pub fn draw(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView, top: i32) -> i32 {
    if v.info.category == Category::Controller {
        return super::pad_buttons::draw(ui, s, p, v, top);
    }
    if !v.buttons.any_read() {
        return top;
    }
    let c = colors(s.theme);
    let text = t();
    let l = layer(p, v);
    let on_layer: Layer = LAYERS[l];
    let desc = if l == 0 {
        text.buttons_desc
    } else {
        text.hypershift_desc
    };
    // What the layer is, beside the choice of it: on a line level with
    // the choice, or wrapped where a line does not fit (a narrow window).
    let left = if v.buttons.layers().len() > 1 {
        // Two short names in a box that keeps its width: one row.
        ui.segmented_rows(
            rect(L, top, L + 220, top + 32),
            1,
            &text.layers,
            Some(l),
            Hit::Layer,
        );
        L + 236
    } else {
        L
    };
    let n = restore_changes(v, on_layer).len();
    let label = i18n::restore_all(n);
    let w = ui.p.text_width(&label, 13, 400) + 28;
    let r = rect(right() - w, top, right(), top + 32);
    let hint_end = r.left - 16;
    let inline = ui.p.text_width(desc, 12, 400) <= hint_end - left;
    let hint_y = if inline { top } else { top + 40 };
    let hint_right = if inline { hint_end } else { right() };
    let left = if inline { left } else { L };
    let h = (ui.wrapped_lines(desc, 12, 400, hint_right - left - 2) * DESC_LINE).max(32);
    ui.muted(desc, rect(left, hint_y, hint_right, hint_y + h + 2));
    if n == 0 {
        ui.p.round(r, c.card, c.border);
        ui.p.text(&label, r, 13, 400, c.muted, CENTER);
    } else {
        ui.button(&label, r, Hit::RestoreButtons);
    }
    let top = hint_y + h + 12;
    // The buttons that were read, by index in the device's list.
    let action = |i: usize| -> Option<&Action> {
        let def = v.buttons.defs.get(i)?;
        v.buttons.get(on_layer, Button(def.id))
    };
    let on_picture = |b: usize| v.buttons.index(BUTTONS[b]).filter(|&i| action(i).is_some());
    let extras: Vec<usize> = (0..v.buttons.defs.len())
        .filter(|&i| !BUTTONS.iter().any(|b| b.0 == v.buttons.defs[i].id))
        .filter(|&i| action(i).is_some())
        .collect();

    // What a chip calls button `i`: its name without what it adds in
    // brackets, unless two chips would then be called alike.
    let chip_name = |i: usize| -> String {
        let full = name_of(v, i);
        let short = |full: &str| full.split(" (").next().unwrap_or(full).to_string();
        let name = short(&full);
        let twice = (0..v.buttons.defs.len()).any(|j| j != i && short(&name_of(v, j)) == name);
        if twice {
            full
        } else {
            name
        }
    };
    // Chips of the buttons not on the picture, wrapped under it, under a
    // line that says why they are there.
    let off_lines = if extras.is_empty() {
        0
    } else {
        ui.wrapped_lines(text.buttons_off_picture, 12, 400, right() - L - 40)
    };
    let off_top = top + 296;
    let mut extra_chips = Vec::new();
    let (mut x, mut y) = (L + 20, off_top + off_lines * DESC_LINE + 8);
    for &i in &extras {
        let name = chip_name(i);
        let Some(a) = action(i) else { continue };
        let w = chip_width(ui, &name, &under(v, i, a).0);
        if x + w > right() - 20 && x > L + 20 {
            (x, y) = (L + 20, y + 48);
        }
        extra_chips.push((i, rect(x, y, (x + w).min(right() - 20), y + 40)));
        x += w + 8;
    }
    let hero_bottom = if extra_chips.is_empty() {
        top + 324
    } else {
        y + 76
    };
    let hero = rect(L, top, right(), hero_bottom);
    ui.card(hero);
    ui.card_end(hero.bottom);
    if off_lines > 0 {
        ui.p.fill(
            rect(L + 20, off_top - 8, right() - 20, off_top - 7),
            c.border,
        );
        ui.muted(
            text.buttons_off_picture,
            rect(
                L + 20,
                off_top,
                right() - 20,
                off_top + off_lines * DESC_LINE,
            ),
        );
    }

    // The mouse, in its 120 × 210 box.
    let cx = (L + right()) / 2;
    let (ox, oy, k) = ((cx - PICTURE.0) as f32, (top + PICTURE.1) as f32, PICTURE.2);
    let map = |segs: &[Seg]| -> Vec<Seg> {
        segs.iter()
            .map(|s| match *s {
                Seg::Line(x, y) => Seg::Line(ox + x * k, oy + y * k),
                Seg::Curve(p) => Seg::Curve([
                    ox + p[0] * k,
                    oy + p[1] * k,
                    ox + p[2] * k,
                    oy + p[3] * k,
                    ox + p[4] * k,
                    oy + p[5] * k,
                ]),
            })
            .collect()
    };
    let at = |x: f32, y: f32| (ox + x * k, oy + y * k);
    let box_r = |b: [i32; 4]| {
        rect(
            (ox + b[0] as f32 * k) as i32,
            (oy + b[1] as f32 * k) as i32,
            (ox + b[2] as f32 * k) as i32,
            (oy + b[3] as f32 * k) as i32,
        )
    };
    ui.p.path(at(60.0, 6.0), &map(&BODY), Some(c.control), Some(c.muted));
    let lit = mix(c.control, c.accent, 0.35);
    let spot_on =
        |b: usize| on_picture(b).is_some_and(|i| p.button == i || ui.hovered(Hit::Button(i)));
    let lit_on: Vec<bool> = (0..BUTTONS.len()).map(spot_on).collect();
    if spot_on(0) {
        ui.p.path(at(58.0, 8.0), &map(&LEFT_KEY), Some(lit), Some(c.accent));
    }
    if spot_on(1) {
        ui.p.path(at(62.0, 8.0), &map(&RIGHT_KEY), Some(lit), Some(c.accent));
    }
    let (a, b) = (at(60.0, 6.0), at(60.0, 78.0));
    ui.p.line(a.0, a.1, b.0, b.1, c.muted);
    ui.p.path(
        at(15.0, 76.0),
        &map(&[Seg::Curve([40.0, 82.0, 80.0, 82.0, 105.0, 76.0])]),
        None,
        Some(c.muted),
    );
    ui.p.round_r(box_r([54, 22, 66, 50]), 7, c.border, c.muted);
    ui.p.round_r(box_r([9, 84, 16, 104]), 3, c.border, c.muted);
    ui.p.round_r(box_r([9, 108, 16, 128]), 3, c.border, c.muted);
    ui.p.ellipse(box_r([51, 159, 69, 177]), None, Some(c.muted));
    for (b, r) in SPOTS {
        if b > 1 && spot_on(b) {
            ui.p.round(box_r(r), lit, c.accent);
        }
    }
    let (bx, by) = at(60.0, 186.0);
    ui.p.text(
        text.bottom_lower,
        rect(bx as i32 - 40, by as i32, bx as i32 + 40, by as i32 + 14),
        10,
        400,
        c.muted,
        CENTER,
    );
    // Reversed: the window hit-tests the targets last to first (later ones
    // are drawn on top), so the wheel's, first in `SPOTS`, win over the
    // main buttons they lie over.
    for (b, r) in SPOTS.into_iter().rev() {
        if let Some(i) = on_picture(b) {
            ui.hit(box_r(r), Hit::Button(i));
        }
    }

    // Name chips: around the mouse, then the others under it.
    let chip = |ui: &mut Ui, i: usize, r: Rect| {
        let Some(a) = action(i) else { return };
        let (short, changed) = under(v, i, a);
        let hit = Hit::Button(i);
        chip(ui, r, &chip_name(i), &short, p.button == i, changed, hit);
    };
    let around = LEFT_CHIPS
        .iter()
        .map(|&(b, y)| (b, y, true))
        .chain(RIGHT_CHIPS.iter().map(|&(b, y)| (b, y, false)));
    let mut placed = Vec::new();
    for (b, y, left) in around {
        let Some(i) = on_picture(b) else { continue };
        let Some(a) = action(i) else { continue };
        let w = chip_width(ui, &chip_name(i), &under(v, i, a).0);
        // Kept inside the card; a long action is cut off with an ellipsis.
        let r = if left {
            rect(
                (cx - CHIP_GAP - w).max(L + 20),
                top + y,
                cx - CHIP_GAP,
                top + y + CHIP,
            )
        } else {
            rect(
                cx + CHIP_GAP,
                top + y,
                (cx + CHIP_GAP + w).min(right() - 20),
                top + y + CHIP,
            )
        };
        placed.push((b, i, r, y, left));
    }
    // A line from each chip to its button on the picture, under the
    // chips: lit with the button.
    let line = mix(c.control, c.muted, 0.7);
    for &(b, _, _, y, left) in &placed {
        let color = if lit_on[b] { c.accent } else { line };
        let [from, turn, end] = lead(b, left, chip_edge(y, left)).map(|(x, y)| at(x, y));
        ui.p.line(from.0, from.1, turn.0, turn.1, color);
        ui.p.line(turn.0, turn.1, end.0, end.1, color);
        let (x, y) = (end.0.round() as i32, end.1.round() as i32);
        ui.p.ellipse(rect(x - 2, y - 2, x + 3, y + 3), Some(color), None);
    }
    for (_, i, r, _, _) in placed {
        chip(ui, i, r);
    }
    for (i, r) in extra_chips {
        chip(ui, i, r);
    }

    if (0..v.buttons.defs.len()).any(|i| action(i).is_some_and(|a| under(v, i, a).1)) {
        changed_legend(ui, hero.bottom);
    }
    // The editor for the selected button, once it was read.
    let Some(a) = action(p.button) else {
        return hero.bottom;
    };
    let reset = home(v, p.button).map(|_| text.reset_button);
    let title = title(ui, &name_of(v, p.button), l, reset);
    draw_editor(
        ui,
        s,
        hero.bottom + 12,
        &title,
        a,
        &editor::MOUSE_TYPES,
        reset,
    )
}

/// The editor's title for the button named `name` on layer `l`: the name
/// with what it adds in brackets ("Middle (wheel click)") where that fits
/// beside the reset button, else without.
pub(in crate::settings) fn title(ui: &Ui, name: &str, l: usize, reset: Option<&str>) -> String {
    let full = i18n::button_on_layer(name, l);
    if ui.p.text_width(&full, 14, 600) <= title_room(ui, reset) {
        return full;
    }
    let short = name.split(" (").next().unwrap_or(name);
    i18n::button_on_layer(short, l)
}

/// What button `i` does out of the box, for the eight on the picture.
fn home(v: &DeviceView, i: usize) -> Option<Action> {
    let id = v.buttons.defs.get(i)?.id;
    BUTTONS
        .iter()
        .find(|b| b.0 == id)
        .map(|&b| editor::default_action(b))
}

/// Known defaults only: the same ButtonEdit path as the single-button reset.
fn restore_changes(v: &DeviceView, layer: Layer) -> Vec<crate::model::buttons::ButtonEdit> {
    v.buttons
        .defs
        .iter()
        .enumerate()
        .filter_map(|(i, def)| {
            let action = home(v, i)?;
            let button = Button(def.id);
            (v.buttons.get(layer, button)? != &action).then_some(
                crate::model::buttons::ButtonEdit {
                    layer,
                    button,
                    action,
                },
            )
        })
        .collect()
}

fn changed_dot(r: Rect) -> Rect {
    rect(r.right - 11, r.top + 5, r.right - 5, r.top + 11)
}

fn restore_change(v: &DeviceView, layer: Layer) -> Option<crate::model::Change> {
    let edits = restore_changes(v, layer);
    (!edits.is_empty()).then_some(crate::model::Change::Buttons(edits))
}

/// Clicks on the editor of the selected button.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    if c.view.info.category == Category::Controller {
        return super::pad_buttons::click(hit, c);
    }
    if hit == Hit::RestoreButtons {
        if let Some(layer) = with(|s| s.pane().map(|p| LAYERS[layer(p, &c.view)])).flatten() {
            if let Some(change) = restore_change(&c.view, layer) {
                crate::settings::commit(change);
            }
        }
        return;
    }
    let Some(action) = c.action.clone() else {
        return;
    };
    let home = c.home.clone();
    match hit {
        Hit::Kind(k) => {
            let current = editor::split(&action).0;
            let fallback = home.clone().unwrap_or(Action::Disabled);
            if current == Some(k) {
                with(|s| s.capture = None);
            } else if let Some(a) = editor::switch_to(&action, k, &fallback) {
                with(|s| s.capture = None);
                set_button(a);
            } else if k == editor::KEY || k == editor::KEY_TURBO {
                with(|s| s.capture = Some(k));
                start_capture();
            }
            invalidate();
        }
        Hit::ValueMenu => value_menu(&action),
        Hit::Default => {
            if let Some(home) = home {
                with(|s| s.capture = None);
                set_button(home);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rzproto::MouseButton;

    #[test]
    fn changed_dots_fit_mouse_and_controller_tiles() {
        // Picture chips and controller grid tiles, at one- and two-line heights.
        for tile in [
            rect(100, 180, 240, 208),
            rect(100, 180, 240, 220),
            rect(320, 100, 460, 128),
            rect(320, 100, 460, 140),
        ] {
            let dot = changed_dot(tile);
            assert_eq!((dot.right - dot.left, dot.bottom - dot.top), (6, 6));
            assert!(dot.left >= tile.left && dot.top >= tile.top);
            assert!(dot.right <= tile.right && dot.bottom <= tile.bottom);
        }
    }

    #[test]
    fn restore_is_one_history_step() {
        let info = rzproto::catalog::by_pid(0x00e2).unwrap();
        let mut v = crate::settings::tests::view_of(info).unwrap();
        for i in 0..v.buttons.defs.len() {
            let button = Button(v.buttons.defs[i].id);
            if home(&v, i).is_some() {
                v.buttons
                    .set_read(Layer::Normal, button, Some(Action::Disabled));
            }
        }
        let before = v.clone();
        let change = restore_change(&v, Layer::Normal).unwrap();
        let crate::model::Change::Buttons(ref edits) = change else {
            panic!()
        };
        assert!(edits.len() >= 3);
        let mut history = crate::model::History::default();
        history.apply(&mut v, change).unwrap();
        let restored = v.clone();
        assert!(restore_change(&v, Layer::Normal).is_none());
        history.undo(&mut v).unwrap();
        assert_eq!(v, before);
        assert!(!history.can_undo());
        history.redo(&mut v).unwrap();
        assert_eq!(v, restored);
        assert!(!history.can_redo());
    }

    #[test]
    fn demo_marks_count_and_restore_agree_including_unknown_wheel_tilt() {
        let info = rzproto::catalog::by_pid(0x00e2).unwrap();
        let mut v = crate::settings::tests::view_of(info).unwrap();
        // The demo seeds the eight picture buttons with their factory actions,
        // except Forward, which changes volume; its extra wheel tilt is disabled.
        for (i, def) in v.buttons.defs.iter().enumerate() {
            if let Some(a) = home(&v, i) {
                v.buttons.set_read(Layer::Normal, Button(def.id), Some(a));
            }
        }
        v.buttons
            .set_read(Layer::Normal, Button::FORWARD, Some(Action::Media(0xe9)));
        let marked = |v: &DeviceView| {
            (0..v.buttons.defs.len())
                .filter(|&i| {
                    v.buttons
                        .get(Layer::Normal, Button(v.buttons.defs[i].id))
                        .is_some_and(|a| under(v, i, a).1)
                })
                .count()
        };
        let tilt = v
            .buttons
            .defs
            .iter()
            .position(|d| d.name == "wheel-left")
            .unwrap();
        assert_eq!(
            v.buttons
                .get(Layer::Normal, Button(v.buttons.defs[tilt].id)),
            Some(&Action::Disabled)
        );
        assert!(!under(&v, tilt, &Action::Disabled).1);
        assert_eq!(marked(&v), 1);
        let changes = restore_changes(&v, Layer::Normal);
        assert_eq!(changes.len(), 1);
        use crate::model::Edit;
        restore_change(&v, Layer::Normal).unwrap().apply(&mut v);
        assert_eq!(marked(&v), 0);
        assert!(restore_changes(&v, Layer::Normal).is_empty());
    }

    #[test]
    fn restore_only_known_changed_assignments_on_this_layer_and_undo() {
        let info = rzproto::catalog::all().find(|i| i.pid == 0x00e5).unwrap();
        let mut v = crate::settings::tests::view_of(info).unwrap();
        for (i, def) in v.buttons.defs.iter().enumerate() {
            if let Some(a) = home(&v, i) {
                v.buttons.set_read(Layer::Normal, Button(def.id), Some(a));
            }
        }
        assert!(restore_changes(&v, Layer::Normal).is_empty());
        let known = v
            .buttons
            .defs
            .iter()
            .enumerate()
            .find(|(i, _)| home(&v, *i).is_some())
            .unwrap()
            .1
            .id;
        // A catalog button with no factory assignment must survive restoration.
        static DEFS: [rzproto::catalog::ButtonDef; 2] = [
            rzproto::catalog::ButtonDef {
                id: 1,
                name: "left",
            },
            rzproto::catalog::ButtonDef {
                id: 250,
                name: "unknown",
            },
        ];
        assert_eq!(known, 1);
        v.buttons.defs = &DEFS;
        v.buttons.actions = [
            vec![Some(Action::Disabled), Some(Action::DoubleClick)],
            vec![Some(Action::Media(0xe9)), Some(Action::Disabled)],
        ];
        let before = v.buttons.clone();
        let changes = restore_changes(&v, Layer::Normal);
        assert_eq!(changes.len(), 1);
        let mut h = crate::model::History::default();
        for c in changes {
            assert!(h.apply(&mut v, crate::model::Change::Button(c)).is_some());
        }
        assert_eq!(
            v.buttons.get(Layer::Normal, Button(1)),
            Some(&Action::Mouse(MouseButton::Left))
        );
        assert_eq!(
            v.buttons.get(Layer::Normal, Button(250)),
            Some(&Action::DoubleClick)
        );
        assert_eq!(v.buttons.actions[1], before.actions[1]);
        assert!(restore_changes(&v, Layer::Normal).is_empty());
        assert!(h.undo(&mut v).is_some());
        assert_eq!(v.buttons, before);
    }

    #[test]
    fn compact_chip_is_centred_on_its_picture_leader() {
        let painter = crate::gfx::test_painter(96);
        let mut ui = Ui {
            p: &painter,
            c: crate::gfx::colors(crate::gfx::Theme {
                dark: false,
                accent: crate::gfx::Color(0),
            }),
            hover: None,
            targets: Vec::new(),
            fields: Vec::new(),
            clip_top: 0,
            page_end: 0,
        };
        for (name, short, changed, height) in
            [("Back", "Back", false, 28), ("Back", "Volume up", true, 40)]
        {
            chip(
                &mut ui,
                rect(100, 164, 180, 204),
                name,
                short,
                false,
                changed,
                Hit::Button(3),
            );
            let r = ui.targets.last().unwrap().0;
            assert_eq!(r.bottom - r.top, height);
            let from = lead(3, true, chip_edge(164, true))[0];
            let leader_y = from.1 * PICTURE.2 + PICTURE.1 as f32;
            assert!((leader_y - (r.top + r.bottom) as f32 / 2.0).abs() < 0.01);
        }
    }

    /// Whether the stretches `a` and `b` cross or touch.
    fn cross(a: [(f32, f32); 2], b: [(f32, f32); 2]) -> bool {
        let side = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
            (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
        };
        // An end of one on the other: on its line and between its ends.
        let on = |p: [(f32, f32); 2], r: (f32, f32)| {
            side(p[0], p[1], r) == 0.0
                && (p[0].0.min(p[1].0)..=p[0].0.max(p[1].0)).contains(&r.0)
                && (p[0].1.min(p[1].1)..=p[0].1.max(p[1].1)).contains(&r.1)
        };
        let split = |p: [(f32, f32); 2], q: [(f32, f32); 2]| {
            side(p[0], p[1], q[0]) * side(p[0], p[1], q[1]) < 0.0
        };
        (split(a, b) && split(b, a)) || on(a, b[0]) || on(a, b[1]) || on(b, a[0]) || on(b, a[1])
    }

    /// The lines from the chips to the buttons on the picture: each ends
    /// on its own button, no two cross, and no two end within reach of
    /// each other. Once the lines to the right button and to the wheel
    /// crossed beside the wheel.
    #[test]
    fn the_lines_to_the_picture_do_not_cross() {
        let chips = LEFT_CHIPS
            .iter()
            .map(|&(b, y)| (b, y, true))
            .chain(RIGHT_CHIPS.iter().map(|&(b, y)| (b, y, false)));
        let leads: Vec<(usize, [(f32, f32); 3])> = chips
            .map(|(b, y, left)| (b, lead(b, left, chip_edge(y, left))))
            .collect();
        assert_eq!(leads.len(), BUTTONS.len());
        for (b, l) in &leads {
            let (x, y) = l[2];
            // The spot the window lights for it: the first that holds
            // the point is the one a click there selects.
            let spot = SPOTS.iter().find(|(_, r)| {
                (r[0] as f32..=r[2] as f32).contains(&x) && (r[1] as f32..=r[3] as f32).contains(&y)
            });
            assert_eq!(spot.map(|s| s.0), Some(*b), "button {b} ends at {x}, {y}");
        }
        for (i, (a, la)) in leads.iter().enumerate() {
            for (b, lb) in &leads[i + 1..] {
                let (ea, eb) = (la[2], lb[2]);
                let apart = ((ea.0 - eb.0).powi(2) + (ea.1 - eb.1).powi(2)).sqrt();
                assert!(apart >= 10.0, "buttons {a} and {b} end {apart} apart");
                for sa in la.windows(2) {
                    for sb in lb.windows(2) {
                        assert!(
                            !cross([sa[0], sa[1]], [sb[0], sb[1]]),
                            "the lines to buttons {a} and {b} cross"
                        );
                    }
                }
            }
        }
    }
}
