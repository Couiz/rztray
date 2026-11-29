//! Keyboard and keypad keys ([`rzproto::catalog::Cap::Keys`]): a picture
//! of the board and the editor for the selected key.
//!
//! The BlackWidow V3 Pro keeps its hand-drawn picture ([`kbdmap`]). Other
//! boards draw the keys of their generated picture ([`crate::kbdpics`])
//! for the edition and layout they report, placed by our layout templates
//! ([`crate::kbdpics::templates`]); a board without a picture draws the
//! hand-drawn layout with only its keys. Keys the board has but the
//! picture does not place (a keypad's Hypershift, profile and thumbstick
//! keys, keys of another layout's shape, codes no template knows) get a
//! row of their own under it, so every key of the board shows once. Keys
//! not read are greyed out, like keys that cannot be remapped. A key that
//! was changed says what it does now, in the accent colour. The
//! picture is scaled to the width it is given, however narrow. The Analog
//! page draws the same picture ([`layout_caps`]). Laid out once
//! ([`kept_caps`]), and again only for another board, place, width or
//! language.

use std::collections::HashSet;
use std::rc::Rc;

use rzproto::{keys, Action, KbdLayout, Key};

use super::buttons::short_action;
use super::editor::draw_editor;
#[cfg(windows)]
use super::editor::value_menu;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, mix, rect, Color, Rect};
use crate::i18n::{self, t};
use crate::kbdpics::{self, templates, Input, Picture};
use crate::model::keys::{hand_drawn, home, key_at, picture, picture_key_index, present_keys};
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::capture::start_capture;
use crate::settings::widgets::{Ui, CENTER};
#[cfg(windows)]
use crate::settings::{invalidate, set_button, with};
use crate::settings::{right, Hit, Pane, State, L};
use crate::{editor, kbdmap};

/// One key on the picture: where, its label, which key it is (by
/// [`key_at`] index; `None` for keys that cannot be remapped) and, on a
/// generated picture, what it sends.
pub struct Cap {
    pub r: Rect,
    pub label: String,
    pub index: Option<usize>,
    /// Read by the tests, which check that every input shows once.
    #[cfg_attr(not(test), allow(dead_code))]
    pub input: Option<Input>,
}

/// Draws a cap's label in `r` at the largest size from 10 px down to 7
/// that fits its width; a label that fits none is left out.
pub fn cap_label(ui: &Ui, label: &str, r: Rect, weight: i32, color: Color) {
    if let Some(px) = label_px(ui, label, r, weight) {
        ui.p.text(label, r, px, weight, color, CENTER);
    }
}

/// The size [`cap_label`] draws `label` at in `r`.
fn label_px(ui: &Ui, label: &str, r: Rect, weight: i32) -> Option<i32> {
    let room = r.right - r.left - 2;
    (7..=10)
        .rev()
        .find(|&px| ui.p.text_width(label, px, weight) <= room)
}

/// What a key that was changed does, short, for its cap: the label of the
/// key it types instead, else what a mouse button's chip would say.
fn cap_action(a: &Action) -> String {
    if let Action::Key {
        modifiers: 0,
        usage,
    } = a
    {
        let typed = Key::ALL.iter().position(|k| k.usage == *usage).map(label);
        if let Some(l) = typed.filter(|l| !l.is_empty()) {
            return l;
        }
    }
    match a {
        Action::Disabled => t().disabled_cap.to_string(),
        _ => short_action(a),
    }
}

/// How [`changed_label`] draws a label.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fit<'a> {
    /// On one line, at this size.
    Line(i32),
    /// On two, at this size.
    Lines(i32, &'a str, &'a str),
    /// On one line at the smallest size, cut off with an ellipsis.
    Cut,
}

/// The two lines `label` breaks into after a `+` or at a space, the pair
/// whose longer line is the shortest; `None` for one word.
fn two_lines(label: &str) -> Option<(&str, &str)> {
    label
        .char_indices()
        .filter_map(|(at, c)| match c {
            '+' => Some(label.split_at(at + 1)),
            ' ' => Some((&label[..at], &label[at + 1..])),
            _ => None,
        })
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .min_by_key(|(a, b)| a.chars().count().max(b.chars().count()))
}

/// How what a changed key does fits its cap `r`: on one line from 10 px
/// down to 8, else on two from 9 px down to 7 where the cap is high
/// enough, else on one at 7 px, cut off when that is too wide as well.
fn fit<'a>(ui: &Ui, label: &'a str, r: Rect, weight: i32) -> Fit<'a> {
    let room = r.right - r.left - 2;
    let fits = |s: &str, px: i32| ui.p.text_width(s, px, weight) <= room;
    if let Some(px) = (8..=10).rev().find(|&px| fits(label, px)) {
        return Fit::Line(px);
    }
    if let Some((a, b)) = two_lines(label) {
        let high = |px: i32| 2 * (px + 2) <= r.bottom - r.top - 2;
        if let Some(px) = (7..=9)
            .rev()
            .find(|&px| high(px) && fits(a, px) && fits(b, px))
        {
            return Fit::Lines(px, a, b);
        }
    }
    if fits(label, 7) {
        Fit::Line(7)
    } else {
        Fit::Cut
    }
}

/// Draws what a changed key does in its cap `r`, as [`fit`] says.
fn changed_label(ui: &Ui, label: &str, r: Rect, weight: i32, color: Color) {
    match fit(ui, label, r, weight) {
        Fit::Line(px) => ui.p.text(label, r, px, weight, color, CENTER),
        Fit::Lines(px, a, b) => {
            let (mid, line) = ((r.top + r.bottom) / 2, px + 2);
            let upper = rect(r.left, mid - line, r.right, mid);
            let lower = rect(r.left, mid, r.right, mid + line);
            ui.p.text(a, upper, px, weight, color, CENTER);
            ui.p.text(b, lower, px, weight, color, CENTER);
        }
        Fit::Cut => ui.text(
            label,
            rect(r.left + 2, r.top, r.right - 1, r.bottom),
            7,
            weight,
            color,
        ),
    }
}

/// The Keys page from `top`; returns where it ends (`top` when the
/// board's layout, which says which keys exist, was not read).
pub fn draw(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView, top: i32) -> i32 {
    let Some(layout) = v.identity.layout else {
        return top;
    };
    let c = colors(s.theme);
    let text = t();
    let l = if v.keys.layers > 1 { p.layer.min(1) } else { 0 };
    let desc = if l == 0 {
        i18n::keys_desc(v.keys.profile)
    } else {
        text.kbd_hypershift_desc.to_string()
    };
    if v.keys.layers > 1 {
        // Two short names in a box that keeps its width: one row.
        ui.segmented_rows(
            rect(L, top, L + 220, top + 32),
            1,
            &text.layers,
            Some(l),
            Hit::Layer,
        );
        ui.text(
            &desc,
            rect(L + 236, top, right(), top + 32),
            12,
            400,
            c.muted,
        );
    } else {
        ui.text(&desc, rect(L, top, right(), top + 32), 12, 400, c.muted);
    }

    let top = top + 44;
    let Some(map) = v.keys.map.as_ref() else {
        ui.card(rect(L, top, right(), top + 120));
        match &p.keys_error {
            Some(e) => {
                ui.muted(
                    &i18n::cannot_read_keys(e),
                    rect(L + 20, top + 16, right() - 20, top + 70),
                );
                let w = (ui.p.text_width(text.try_again, 13, 400) + 32).max(120);
                ui.button(
                    text.try_again,
                    rect(L + 20, top + 76, L + 20 + w, top + 108),
                    Hit::Refresh,
                );
            }
            None => ui.muted(
                text.reading_keys,
                rect(L + 20, top + 16, right() - 20, top + 70),
            ),
        }
        return top + 120;
    };

    let width = right() - L - 40;
    let kept = kept_caps(s, v, layout, L + 20, top + 20, width);
    let (caps, height) = (&kept.0, kept.1);
    let hero = rect(L, top, right(), top + 20 + height + 20);
    ui.card(hero);
    let actions = &map[l];
    for cap in caps {
        let r = cap.r;
        let read = cap.index.and_then(|i| Some((i, actions.get(i)?.as_ref()?)));
        let Some((i, action)) = read else {
            // Not remappable, or not read: greyed out.
            ui.p.round_r(r, 4, c.card, c.border);
            cap_label(ui, &cap.label, r, 400, c.border);
            continue;
        };
        let hit = Hit::Key(i);
        let on = p.kbd_key == i;
        let changed = home(i).is_some_and(|h| *action != h);
        let fill = if ui.hovered(hit) {
            c.hover
        } else if changed {
            mix(c.control, c.accent, 0.25)
        } else {
            c.control
        };
        ui.p.round_r(r, 4, fill, if on { c.accent } else { c.border });
        if on {
            ui.p.round_r(
                rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
                3,
                fill,
                c.accent,
            );
        }
        let weight = if on { 600 } else { 400 };
        // A cap too small for a label (`Scale::labelled`) says nothing
        // either way; the space bar, which has none, says what it does.
        if changed && r.right - r.left >= 10 {
            changed_label(ui, &cap_action(action), r, 600, c.accent);
        } else {
            let color = if changed { c.accent } else { c.text };
            cap_label(ui, &cap.label, r, weight, color);
        }
        ui.hit(r, hit);
    }

    let Some(action) = actions.get(p.kbd_key).and_then(Option::as_ref) else {
        return hero.bottom;
    };
    let present = present_keys(v.info, v.identity.edition, layout);
    let title = i18n::key_on_layer(&header(p.kbd_key, &present), l);
    draw_editor(
        ui,
        s,
        hero.bottom + 12,
        &title,
        action,
        &editor::KEYBOARD_TYPES,
        home(p.kbd_key).map(|_| text.reset_key),
    )
}

/// What [`layout_caps`] takes, and the language its labels are in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct CapsFor {
    /// The catalog's entry, by where it is: there is one per device.
    info: usize,
    edition: Option<(u8, u8)>,
    layout: KbdLayout,
    origin: (i32, i32),
    width: i32,
    /// The language's texts, by where they are.
    language: usize,
}

impl CapsFor {
    fn new(v: &DeviceView, layout: KbdLayout, origin: (i32, i32), width: i32) -> CapsFor {
        CapsFor {
            info: std::ptr::from_ref(v.info) as usize,
            edition: v.identity.edition,
            layout,
            origin,
            width,
            language: std::ptr::from_ref(t()) as usize,
        }
    }
}

/// The caps last laid out and their picture's height, and what for.
/// Kept with the window's state while the window is open.
pub struct KeptCaps {
    made_for: CapsFor,
    caps: Rc<(Vec<Cap>, i32)>,
}

/// [`layout_caps`], laid out again only when what it takes or the
/// language changed since the last paint: nothing else goes into it.
pub fn kept_caps(
    s: &State,
    v: &DeviceView,
    layout: KbdLayout,
    ox: i32,
    oy: i32,
    width: i32,
) -> Rc<(Vec<Cap>, i32)> {
    let made_for = CapsFor::new(v, layout, (ox, oy), width);
    let mut kept = s.kept.caps.borrow_mut();
    match kept.as_ref().filter(|k| k.made_for == made_for) {
        Some(k) => k.caps.clone(),
        None => {
            let caps = Rc::new(layout_caps(v, layout, ox, oy, width));
            *kept = Some(KeptCaps {
                made_for,
                caps: caps.clone(),
            });
            caps
        }
    }
}

/// The caps of the board's picture from `(ox, oy)`, at most `width`
/// wide, and the picture's height: the hand-drawn picture, the generated
/// one, or the hand-drawn layout with only the board's keys; then, but on
/// the BlackWidow V3 Pro, a row with the keys the board has that the
/// picture lacks.
pub fn layout_caps(
    v: &DeviceView,
    layout: KbdLayout,
    ox: i32,
    oy: i32,
    width: i32,
) -> (Vec<Cap>, i32) {
    let width = width.max(0);
    let pic = v.identity.edition.and_then(|e| picture(v.info, e));
    let present = present_keys(v.info, v.identity.edition, layout);
    if let Some(pic) = pic {
        return picture_caps(v.info.product, pic, &present, ox, oy, width);
    }
    let (caps, height) = drawn_caps(v, &present, layout, ox, oy, width);
    if hand_drawn(v.info.product) {
        return (caps, height);
    }
    let drawn: HashSet<usize> = caps.iter().filter_map(|c| c.index).collect();
    let below = present
        .into_iter()
        .filter(|i| !drawn.contains(i))
        .map(|i| (label(i), Some(i), None))
        .collect();
    row_under(caps, height, below, ox, oy, width)
}

/// A cap under the picture: its label, key and input.
type Below = (String, Option<usize>, Option<Input>);

/// Adds the caps of `below` in rows under a picture `height` high, from
/// `ox` and within `width` (the picture's whole area, not where a centred
/// picture starts), wrapping onto as many lines as they need; returns the
/// caps and the new height.
fn row_under(
    mut caps: Vec<Cap>,
    height: i32,
    below: Vec<Below>,
    ox: i32,
    oy: i32,
    width: i32,
) -> (Vec<Cap>, i32) {
    if below.is_empty() {
        return (caps, height);
    }
    // Caps wide enough for their labels, narrower when the width is (none
    // wide at width 0).
    let width = width.max(0);
    let (w, h, gap) = (72.min(width), 28, 6);
    let per_row = (width.saturating_add(gap) / (w + gap)).max(1) as usize;
    let top = oy.saturating_add(height).saturating_add(12);
    let rows = i32::try_from(below.len().div_ceil(per_row)).unwrap_or(i32::MAX);
    for (n, (label, index, input)) in below.into_iter().enumerate() {
        let (col, row) = ((n % per_row) as i32, (n / per_row) as i32);
        let x = ox.saturating_add(col.saturating_mul(w + gap));
        let y = top.saturating_add(row.saturating_mul(h + gap));
        caps.push(Cap {
            r: rect(x, y, x.saturating_add(w), y.saturating_add(h)),
            label,
            index,
            input,
        });
    }
    let below_height = rows.saturating_mul(h + gap) - gap;
    (caps, height.saturating_add(12).saturating_add(below_height))
}

/// Pixels per quarter of a key: a whole number up to 9 where the picture
/// fits at one or more, else exactly `width / units`.
#[derive(Clone, Copy, Debug)]
struct Scale {
    num: i32,
    den: i32,
}

impl Scale {
    fn fit(width: i32, units: i32) -> Scale {
        let (width, units) = (width.max(0), units.max(1));
        match width / units {
            q if q >= 1 => Scale {
                num: q.min(9),
                den: 1,
            },
            _ => Scale {
                num: width.max(0),
                den: units,
            },
        }
    }

    /// Quarters to pixels.
    fn at(self, x: i32) -> i32 {
        x * self.num / self.den
    }

    /// The rectangle of quarters `(x, y, w, h)` from `(ox, oy)`, a pixel
    /// in on each side when it is big enough to show the gap.
    fn cap(self, (ox, oy): (i32, i32), x: i32, y: i32, w: i32, h: i32) -> Rect {
        let (l, t) = (ox + self.at(x), oy + self.at(y));
        let (r, b) = (ox + self.at(x + w), oy + self.at(y + h));
        let inset = i32::from(r - l > 4 && b - t > 4);
        rect(l + inset, t + inset, r - inset, b - inset)
    }

    /// Whether a key one unit wide is big enough for a label.
    fn labelled(self) -> bool {
        self.at(4) >= 12
    }
}

/// The hand-drawn picture, with only the keys of `present` (all of them
/// on the BlackWidow V3 Pro); returns the caps and the height.
fn drawn_caps(
    v: &DeviceView,
    present: &[usize],
    layout: KbdLayout,
    ox: i32,
    oy: i32,
    width: i32,
) -> (Vec<Cap>, i32) {
    let sc = Scale::fit(width, kbdmap::WIDTH);
    let ox = ox.saturating_add((width.max(0) - sc.at(kbdmap::WIDTH)) / 2);
    let every = hand_drawn(v.info.product);
    let caps = kbdmap::caps(layout)
        .map(|cap| Cap {
            r: sc.cap((ox, oy), cap.x, cap.y, cap.w, cap.h),
            label: if sc.labelled() {
                cap.label.to_string()
            } else {
                String::new()
            },
            index: kbdmap::key_index(&cap),
            input: None,
        })
        .filter(|cap| match cap.index {
            Some(i) => every || present.contains(&i),
            None => true,
        })
        .collect();
    (caps, sc.at(kbdmap::HEIGHT))
}

/// A key's label on a generated picture: our name for it, else its key's
/// label, else what it sends (a scan code in hex, a Razer code, a mouse
/// button).
fn input_label(product: u16, input: Input, index: Option<usize>) -> String {
    if let Some(name) = kbdpics::name(input) {
        return name.to_string();
    }
    if let Input::Razer(c) = input {
        if let Some(name) = i18n::razer_key(product, c) {
            return name.to_string();
        }
    }
    if let Some(i) = index {
        return label(i);
    }
    match input {
        Input::Scan(c) if c > 0xff => format!("{:02X} {:02X}", c >> 8, c & 0xff),
        Input::Scan(c) => format!("{c:02X}"),
        Input::Razer(c) => format!("R{c}"),
        Input::Mouse(c) => format!("B{c}"),
    }
}

/// The two keys scan code 0x2B can be: the backslash above Enter (firmware
/// id 29) and the key left of Enter (id 42).
fn hash_pair() -> [usize; 2] {
    let by_name = |name: &str| Key::ALL.iter().position(|k| k.name == name);
    [by_name("backslash"), by_name("non-us-hash")].map(|i| i.expect("a key of Key::ALL"))
}

/// Whether key `i` is one of the two 0x2B keys on a board whose key set
/// has both. Nothing says they are one physical key, so each is a cap of
/// its own, named with its firmware id to tell them apart.
fn needs_id(i: usize, present: &[usize]) -> bool {
    let pair = hash_pair();
    pair.contains(&i) && pair.iter().all(|k| present.contains(k))
}

/// [`label`], with the firmware id where [`needs_id`].
fn label_in(i: usize, present: &[usize]) -> String {
    let l = label(i);
    match key_at(i) {
        Some(k) if needs_id(i, present) => format!("{l} {}", k.id),
        _ => l,
    }
}

/// The selected key's name above its editor: [`title`], with the firmware
/// id where [`needs_id`].
fn header(i: usize, present: &[usize]) -> String {
    match key_at(i) {
        Some(k) if needs_id(i, present) => i18n::key_with_id(&title(i), k.id),
        _ => title(i),
    }
}

/// A generated picture of `product` with the keys `present`, each key
/// where the templates put it, then a row with every key not placed: its
/// keys the templates have no place for (greyed out when they cannot be
/// remapped) and the keys of `present` it lacks. Each key shows once.
/// Returns the caps and the height.
fn picture_caps(
    product: u16,
    pic: &Picture,
    present: &[usize],
    ox: i32,
    oy: i32,
    width: i32,
) -> (Vec<Cap>, i32) {
    let width = width.max(0);
    let d = templates::draw(pic);
    let sc = Scale::fit(width, d.width);
    // The picture is centred; the row under it uses the whole width.
    let px = ox.saturating_add((width - sc.at(d.width)) / 2);
    // A key is remappable here when the board's key set has it.
    let index =
        |input: Input| picture_key_index(pic, present, input).filter(|i| present.contains(i));
    let caps: Vec<Cap> = d
        .caps
        .iter()
        .map(|c| {
            let index = index(c.key.input);
            Cap {
                r: sc.cap((px, oy), c.x, c.y, c.w, c.h),
                label: if sc.labelled() {
                    match index {
                        Some(i) if needs_id(i, present) => label_in(i, present),
                        _ => input_label(product, c.key.input, index),
                    }
                } else {
                    String::new()
                },
                index,
                input: Some(c.key.input),
            }
        })
        .collect();
    // Under the picture: its keys not placed (one whose key is already
    // shown is greyed out), then the board's keys it does not have. Where
    // the key set has both firmware ids of scan code 0x2B, the picture
    // draws one and the other is here: both stay selectable.
    let mut shown: HashSet<usize> = caps.iter().filter_map(|c| c.index).collect();
    let mut below: Vec<Below> = Vec::new();
    for k in &d.unplaced {
        let i = index(k.input).filter(|&i| shown.insert(i));
        let l = match i {
            Some(i) if needs_id(i, present) => label_in(i, present),
            _ => input_label(product, k.input, i),
        };
        below.push((l, i, Some(k.input)));
    }
    for &i in present {
        if shown.insert(i) {
            below.push((label_in(i, present), Some(i), None));
        }
    }
    row_under(caps, sc.at(d.height), below, ox, oy, width)
}

/// A keypad's own key's name, for its index.
fn keypad_name(i: usize) -> Option<&'static str> {
    let n = i.checked_sub(Key::ALL.len())?;
    t().keypad_keys.get(n).copied()
}

/// A key's label on the picture: the hand-drawn picture's, else its name.
pub fn label(i: usize) -> String {
    if let Some(name) = keypad_name(i) {
        return name.to_string();
    }
    let Some(key) = key_at(i) else {
        return String::new();
    };
    kbdmap::caps(KbdLayout::Iso)
        .chain(kbdmap::caps(KbdLayout::Ansi))
        .find(|c| c.name == key.name)
        .map_or_else(|| key.name.to_uppercase(), |c| c.label.to_string())
}

/// A key's name for titles and menus: what it types, like `Caps Lock`.
pub fn title(i: usize) -> String {
    if let Some(name) = keypad_name(i) {
        return name.to_string();
    }
    let Some(key) = key_at(i) else {
        return String::new();
    };
    let label = kbdmap::caps(KbdLayout::Iso)
        .chain(kbdmap::caps(KbdLayout::Ansi))
        .find(|c| c.name == key.name)
        .map(|c| c.label)
        .filter(|l| !l.is_empty() && l.chars().count() > 1);
    match label {
        Some(l) => l.to_string(),
        None => keys::key_name(key.usage).to_uppercase(),
    }
}

/// Clicks on the editor of the selected key. Keys without a known
/// default (some keypad keys) switch types from "disabled".
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let home = c.home.clone();
    match hit {
        Hit::Kind(k) => {
            let Some(action) = c.action.clone() else {
                return;
            };
            let fallback = home.unwrap_or(rzproto::Action::Disabled);
            let current = editor::split(&action).0;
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
        Hit::ValueMenu => {
            if let Some(action) = &c.action {
                value_menu(action);
            }
        }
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
    use crate::gfx::{test_painter, Theme};

    /// Every generated picture's entry: product, edition, layout, the
    /// keys the board has and its picture. The BlackWidow V3 Pro keeps its
    /// hand-drawn one.
    fn entries() -> impl Iterator<Item = (u16, u8, u8, Vec<usize>, &'static Picture)> {
        kbdpics::entries()
            .filter(|e| !hand_drawn(e.0))
            .map(|(product, ed, lay)| {
                let info = rzproto::catalog::by_pid(product).expect("a catalog entry");
                let present = present_keys(info, Some((lay, ed)), KbdLayout::Ansi);
                let pic = picture(info, (lay, ed)).expect("its picture");
                (product, ed, lay, present, pic)
            })
    }

    fn index(name: &str) -> usize {
        Key::ALL.iter().position(|k| k.name == name).unwrap()
    }

    #[test]
    fn every_input_shows_once() {
        // Counted before anything is filtered by remappability: every
        // input of every entry is a cap, on the picture or under it, and
        // no key is two caps.
        for (product, ed, lay, present, pic) in entries() {
            let (caps, _) = picture_caps(product, pic, &present, 0, 0, 900);
            let mut inputs: Vec<Input> = pic.keys.iter().map(|k| k.input).collect();
            inputs.dedup();
            for i in inputs {
                let n = caps.iter().filter(|c| c.input == Some(i)).count();
                assert_eq!(n, 1, "{product:04x} {ed}/{lay}: {i:x?}");
            }
            let mut keys: Vec<usize> = caps.iter().filter_map(|c| c.index).collect();
            let all = keys.len();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), all, "{product:04x} {ed}/{lay}: a key twice");
            // And every firmware id of the entry's key set is a cap of
            // its own, both ids of 0x2B included.
            let info = rzproto::catalog::by_pid(product).unwrap();
            let keypad = crate::model::keys::is_keypad(info);
            let ids = crate::model::keys::key_set(info, Some((lay, ed))).unwrap_or(&[]);
            for &id in ids {
                let i = crate::model::keys::index_of_id(id, keypad);
                let i = i.unwrap_or_else(|| panic!("{product:04x} {ed}/{lay}: id {id}"));
                assert!(keys.contains(&i), "{product:04x} {ed}/{lay}: id {id}");
            }
            assert!(
                present.iter().all(|i| keys.contains(i)),
                "{product:04x} {ed}/{lay}"
            );
        }
    }

    #[test]
    fn keys_drawn_are_the_keys_the_board_has() {
        // Each cap's key is one the entry's key set has; 0x2B is the
        // backslash or the key left of Enter as the key set says, not as
        // the template's shape would guess.
        let (bs, nh) = (index("backslash"), index("non-us-hash"));
        let mut checked = 0;
        for (product, ed, lay, present, pic) in entries() {
            let (caps, _) = picture_caps(product, pic, &present, 0, 0, 900);
            for c in &caps {
                if let Some(i) = c.index {
                    assert!(
                        present.contains(&i),
                        "{product:04x} {ed}/{lay}: {:x?}",
                        c.input
                    );
                }
            }
            let Some(c) = caps.iter().find(|c| c.input == Some(Input::Scan(0x2b))) else {
                continue;
            };
            let want = match (present.contains(&bs), present.contains(&nh)) {
                (true, false) => bs,
                (false, true) => nh,
                _ => continue,
            };
            assert_eq!(c.index, Some(want), "{product:04x} {ed}/{lay}");
            checked += 1;
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn a_us_board_with_japanese_keys_in_its_list() {
        // BlackWidow V4 Low-profile (02CC), US: drawn ANSI, the backslash
        // above Enter on the picture, the Japanese keys under it.
        let (_, _, _, present, pic) = entries()
            .find(|e| (e.0, e.1, e.2) == (0x02cc, 0, 1))
            .unwrap();
        let (caps, height) = picture_caps(0x02cc, pic, &present, 0, 0, 900);
        let d = templates::draw(pic);
        let bottom = Scale::fit(900, d.width).at(d.height);
        let cap = |i: Input| caps.iter().find(|c| c.input == Some(i)).unwrap();
        let backslash = cap(Input::Scan(0x2b));
        assert_eq!(backslash.index, Some(index("backslash")));
        assert!(backslash.r.bottom <= bottom, "on the picture");
        let enter = cap(Input::Scan(0x1c));
        assert!(backslash.r.bottom <= enter.r.top, "above Enter");
        assert!(cap(Input::Scan(0x7d)).r.top > bottom, "Yen under it");
        assert!(height > bottom);
    }

    #[test]
    fn both_hash_ids_on_a_uk_board() {
        // BlackWidow V4 Pro (028D), UK: its key set has both firmware ids
        // of scan code 0x2B, the backslash (29) and the key left of Enter
        // (42). The picture draws 0x2B as its ISO shape has it (42); id 29
        // is a cap of its own under the picture. Both are labelled with
        // their id, in the cap and above the editor.
        let (_, _, _, present, pic) = entries()
            .find(|e| (e.0, e.1, e.2) == (0x028d, 0, 6))
            .unwrap();
        let (bs, nh) = (index("backslash"), index("non-us-hash"));
        assert!(present.contains(&bs) && present.contains(&nh));
        assert_eq!((Key::ALL[bs].id, Key::ALL[nh].id), (29, 42));
        let (caps, _) = picture_caps(0x028d, pic, &present, 0, 0, 900);
        let cap = |i: usize| {
            let found: Vec<&Cap> = caps.iter().filter(|c| c.index == Some(i)).collect();
            assert_eq!(found.len(), 1);
            found[0]
        };
        let (bs_cap, nh_cap) = (cap(bs), cap(nh));
        assert_eq!(nh_cap.input, Some(Input::Scan(0x2b)));
        assert_eq!(nh_cap.label, "# 42");
        assert_eq!(bs_cap.input, None, "under the picture");
        assert_eq!(bs_cap.label, r"\ 29");
        let d = templates::draw(pic);
        assert!(bs_cap.r.top > Scale::fit(900, d.width).at(d.height));
        let iso = caps
            .iter()
            .find(|c| c.input == Some(Input::Scan(0x56)))
            .unwrap();
        assert_eq!(iso.index, Some(index("non-us-backslash")));
        assert_eq!(iso.label, "\\");
        // The editor's title names the id (i18n::key_with_id), only for
        // these two keys and only where both are on the board.
        assert!(header(bs, &present).starts_with(&title(bs)));
        assert!(header(bs, &present).ends_with(" 29)"));
        assert!(header(nh, &present).ends_with(" 42)"));
        assert_eq!(header(index("a"), &present), title(index("a")));
        assert_eq!(header(bs, &[bs]), title(bs));
    }

    /// Checks that every cap lies inside `width` from `(10, 20)` and inside
    /// the height returned, and that no two overlap.
    fn inside(what: &str, caps: &[Cap], width: i32, height: i32) {
        let (left, top) = (10, 20);
        for (n, c) in caps.iter().enumerate() {
            let r = c.r;
            assert!(
                r.left >= left && r.right <= left + width.max(0) && r.left <= r.right,
                "{what}: {:?} {:?}",
                c.label,
                (r.left, r.right)
            );
            assert!(
                r.top >= top && r.bottom <= top + height && r.top <= r.bottom,
                "{what}: {:?} {:?}",
                c.label,
                (r.top, r.bottom)
            );
            for o in &caps[n + 1..] {
                let o = o.r;
                let apart = r.right <= o.left
                    || o.right <= r.left
                    || r.bottom <= o.top
                    || o.bottom <= r.top;
                assert!(apart, "{what}: {:?} and {:?}", r, o);
            }
        }
    }

    #[test]
    fn every_entry_fits_any_width() {
        // Every entry, keypads and boards with many keys under the picture
        // among them, at widths from none to wide: every cap of the
        // picture and of the row under it inside the area given.
        let (mut entries_seen, mut with_row) = (0, 0);
        for (product, ed, lay, present, pic) in entries() {
            entries_seen += 1;
            for width in [-5, 0, 1, 20, 60, 100, 200, 300, 359, 500, 900, 1400] {
                let (caps, height) = picture_caps(product, pic, &present, 10, 20, width);
                let what = format!("{product:04x} {ed}/{lay} at {width}");
                inside(&what, &caps, width, height);
                if width == 900 && caps.iter().any(|c| c.input.is_none()) {
                    with_row += 1;
                }
            }
        }
        assert!(
            entries_seen > 1000 && with_row > 100,
            "{entries_seen} {with_row}"
        );
        // The Tartarus V2 Pro (02EB): the stick (firmware id 219) and the
        // other keypad keys under the picture stay within 900 px.
        let t = entries()
            .find(|e| (e.0, e.1, e.2) == (0x02eb, 0, 0))
            .unwrap();
        let (caps, _) = picture_caps(t.0, t.4, &t.3, 10, 20, 900);
        let stick = caps
            .iter()
            .find(|c| c.index.and_then(key_at).is_some_and(|k| k.id == 219))
            .unwrap();
        assert!(stick.r.right <= 910, "{:?}", stick.r);
        // Extreme widths do not overflow.
        let (caps, _) = picture_caps(t.0, t.4, &t.3, 10, 20, i32::MAX);
        assert!(!caps.is_empty());
    }

    #[test]
    fn hit_targets_are_the_caps_drawn() {
        // The Keys page, drawn for every entry: each key's click target is
        // exactly its cap.
        use crate::model::keys::{unread_map, KEY_COUNT};
        use crate::model::DeviceView;
        use crate::settings::pages::Page;
        use crate::settings::tests::{dev_of, pane_of, state_of};
        let p = test_painter(96);
        let theme = Theme {
            dark: true,
            accent: Color(0xd77800),
        };
        let mut checked = 0;
        for (product, ed, lay, _, _) in entries() {
            let info = rzproto::catalog::by_pid(product).unwrap();
            let mut v = DeviceView::new(info);
            v.identity.layout = Some(KbdLayout::Ansi);
            v.identity.edition = Some((lay, ed));
            let mut map = unread_map();
            for layer in &mut map {
                *layer = vec![Some(rzproto::Action::Disabled); KEY_COUNT];
            }
            v.keys.map = Some(map);
            let s = state_of(pane_of(dev_of(info, 1), None, Page::Keys), theme);
            let mut ui = Ui {
                p: &p,
                c: colors(theme),
                hover: None,
                targets: Vec::new(),
                fields: Vec::new(),
                clip_top: 0,
                page_end: 0,
            };
            let top = 100;
            draw(&mut ui, &s, &s.panes[0], &v, top);
            let mut hits: Vec<(Rect, usize)> = ui
                .targets
                .iter()
                .filter_map(|&(r, h)| match h {
                    Hit::Key(i) => Some((r, i)),
                    _ => None,
                })
                .collect();
            let (caps, _) = layout_caps(&v, KbdLayout::Ansi, L + 20, top + 64, right() - L - 40);
            let mut want: Vec<(Rect, usize)> =
                caps.iter().filter_map(|c| Some((c.r, c.index?))).collect();
            let key = |e: &(Rect, usize)| (e.1, e.0.left, e.0.top);
            hits.sort_by_key(key);
            want.sort_by_key(key);
            assert_eq!(hits, want, "{product:04x} {ed}/{lay}");
            checked += 1;
        }
        assert!(checked > 1000);
    }

    #[test]
    fn labels_fit_their_caps() {
        // The BlackWidow V4 Pro (028D), UK, in a narrow settings window:
        // PrtSc, ScrLk and Pause, too wide at 10 px, are drawn smaller;
        // the media keys and the dial have labels.
        let p = test_painter(96);
        let ui = Ui {
            p: &p,
            c: colors(Theme {
                dark: true,
                accent: Color(0xd77800),
            }),
            hover: None,
            targets: Vec::new(),
            fields: Vec::new(),
            clip_top: 0,
            page_end: 0,
        };
        let (_, _, _, present, pic) = entries()
            .find(|e| (e.0, e.1, e.2) == (0x028d, 0, 6))
            .unwrap();
        let (caps, _) = picture_caps(0x028d, pic, &present, 0, 0, 600);
        for c in &caps {
            if let Some(px) = label_px(&ui, &c.label, c.r, 400) {
                assert!(p.text_width(&c.label, px, 400) <= c.r.right - c.r.left - 2);
            }
        }
        for code in [0xe037, 0x46, 0xe11d] {
            let c = caps
                .iter()
                .find(|c| c.input == Some(Input::Scan(code)))
                .unwrap();
            let room = c.r.right - c.r.left - 2;
            assert!(p.text_width(&c.label, 10, 400) > room, "{}", c.label);
            assert!(label_px(&ui, &c.label, c.r, 400).is_some(), "{}", c.label);
        }
        for code in [82, 83, 84, 85] {
            let c = caps
                .iter()
                .find(|c| c.input == Some(Input::Razer(code)))
                .unwrap();
            assert!(c.label.chars().count() >= 3, "{code}: {:?}", c.label);
        }
    }

    #[test]
    fn a_changed_key_says_what_it_does() {
        // The key it types instead by that key's label, anything else
        // like a mouse button's chip, "disabled" shorter.
        let key = |modifiers, usage| Action::Key { modifiers, usage };
        assert_eq!(cap_action(&key(0, 0x29)), "Esc");
        assert_eq!(cap_action(&key(1, 0x68)), "ctrl+f13");
        assert_eq!(cap_action(&key(0, 0x68)), "f13", "no key of the board");
        assert_eq!(cap_action(&Action::Disabled), "off");
        assert_eq!(cap_action(&Action::Hypershift), "Hypershift");
        // Broken where the longer line is the shortest.
        assert_eq!(two_lines("ctrl+shift+f13"), Some(("ctrl+", "shift+f13")));
        assert_eq!(two_lines("volume up"), Some(("volume", "up")));
        assert_eq!(two_lines("mute"), None);
        assert_eq!(two_lines("+"), None);
        // In a cap one key wide: one line where it fits, two for keys
        // held together, cut off when nothing fits; a flat cap has no
        // room for two lines.
        let p = test_painter(96);
        let ui = Ui {
            p: &p,
            c: colors(Theme {
                dark: true,
                accent: Color(0xd77800),
            }),
            hover: None,
            targets: Vec::new(),
            fields: Vec::new(),
            clip_top: 0,
            page_end: 0,
        };
        let cap = rect(0, 0, 40, 40);
        assert_eq!(fit(&ui, "Esc", cap, 600), Fit::Line(10));
        let combo = "ctrl+shift+f13";
        let Fit::Lines(px, a, b) = fit(&ui, combo, cap, 600) else {
            panic!("{:?}", fit(&ui, combo, cap, 600));
        };
        assert_eq!((a, b), ("ctrl+", "shift+f13"));
        assert!(p.text_width(b, px, 600) <= 38 && 2 * (px + 2) <= 38);
        assert_eq!(fit(&ui, combo, rect(0, 0, 40, 14), 600), Fit::Cut);
        let long = "turbo ctrl+shift+alt+f13 20/s";
        assert_eq!(fit(&ui, long, cap, 600), Fit::Cut);
        assert_eq!(fit(&ui, long, rect(0, 0, 400, 34), 600), Fit::Line(10));
    }

    #[test]
    fn unknown_codes_are_labelled_by_what_they_send() {
        assert_eq!(input_label(0x0266, Input::Scan(0x64), None), "64");
        assert_eq!(input_label(0x02c4, Input::Scan(0xe039), None), "E0 39");
        assert_eq!(input_label(0x02c4, Input::Razer(251), None), "R251");
        assert_eq!(input_label(0x028d, Input::Razer(32), None), "M1");
    }
}
