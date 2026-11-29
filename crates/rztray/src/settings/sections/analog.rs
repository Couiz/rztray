//! Analog and Hall-effect keys ([`rzproto::catalog::Cap::Analog`]): the
//! Analog page. Only what the entry has, and each control once read:
//!
//! - a keyboard map retaining each exception's actuation point;
//! - one editor, switched between all keys and a selected key;
//! - explicit confirmation before overwriting individual settings;
//! - Snap Tap pairs and dual-key priority, with their keys picked from
//!   menus.
//!
//! Distances are millimetre sliders over the entry's travel, in steps of
//! 0.1 mm.

use rzproto::cap::analog::{format_mm, SnapMode, MAX_PAIRS};
#[cfg(windows)]
use rzproto::cap::analog::{DualKey, SnapTap};

use super::keys::{cap_label, kept_caps, title};
#[cfg(windows)]
use super::Ctx;
use crate::gfx::{mix, rect};
use crate::i18n::{self, t};
use crate::model::analog::AnalogEdit as PendingEdit;
#[cfg(windows)]
use crate::model::analog::{
    board_ids, dual_with_key, dual_without, snap_ids, snap_toggled, snap_with_pair, snap_without,
    AnalogEdit,
};
use crate::model::analog::{to_mm, AnalogView, PerKey, Rapid, Slider};
#[cfg(windows)]
use crate::model::keys::present_keys;
use crate::model::keys::{index_of_id, is_keypad};
use crate::model::{DeviceView, Scale};
#[cfg(windows)]
use crate::settings::pages::Page;
use crate::settings::widgets::{Ui, CENTER, CONTROL_END, SWITCH_END};
#[cfg(windows)]
use crate::settings::Job;
#[cfg(windows)]
use crate::settings::{commit, invalidate, menu, stale, with};
use crate::settings::{right, Hit, Pane, State, Value, L};

const GLYPH_REMOVE: char = '\u{E711}';
/// A setting row's height.
const ROW: i32 = 96;
const MAP_WIDTH: i32 = 632;
/// A row of a list (Snap Tap pairs, dual-key priority keys).
const LINE: i32 = 44;

/// A control of the page other than its sliders and the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalogHit {
    /// Rapid trigger on every key.
    RapidAll,
    /// Switch between all keys and the selected key.
    Scope(bool),
    /// Scroll the keyboard map horizontally.
    Scroll(bool),
    /// Accept the held bulk edit.
    Replace,
    /// Discard the held bulk edit.
    Cancel,
    /// Rapid trigger on the selected key.
    RapidKey,
    Continuous,
    /// A dead zone level, by index.
    DeadZone(usize),
    SnapTap,
    /// A key of a Snap Tap pair: the pair, and whether its second key.
    SnapKey(usize, bool),
    SnapMode(usize),
    SnapRemove(usize),
    SnapAdd,
    Dual,
    /// A key of dual-key priority, by index in its list.
    DualKey(usize),
    DualRemove(usize),
    DualAdd,
}

// ---- reading each key ---------------------------------------------------------

/// Whether the page reads each key's settings: the board sets them, and
/// its layout (which says which keys exist) was read.
pub fn reads_keys(v: &DeviceView) -> bool {
    v.analog.per_key() && v.identity.layout.is_some()
}

/// Reads each key's settings if the Analog page is open and they are not
/// there yet, as `want_keys` does for the Keys page.
#[cfg(windows)]
pub(in crate::settings) fn want(p: &mut Pane) {
    if p.page != Page::Analog || p.analog_loading || p.loading {
        return;
    }
    let Some(v) = p.view.as_ref().filter(|v| v.analog.keys.is_none()) else {
        return;
    };
    let Some(layout) = v.identity.layout.filter(|_| v.analog.per_key()) else {
        return;
    };
    let job = Job::Analog {
        profile: v.analog.profile,
        present: present_keys(v.info, v.identity.edition, layout),
        per_hold: crate::settings::io::analog_per_hold(&v.analog),
    };
    if p.submit(job) {
        p.analog_loading = true;
        p.analog_error = None;
    }
}

/// Each key's settings came, read from `profile`.
#[cfg(windows)]
pub(in crate::settings) fn done(
    p: &mut Pane,
    profile: u8,
    result: Result<crate::model::analog::PerKey, String>,
) {
    p.analog_loading = false;
    #[cfg(feature = "demo")]
    let result = result.map(demo_own_keys);
    match result {
        // Writes still queued would be undone by it: read again after.
        Ok(_) if p.pending > 0 => {}
        Ok(keys) => {
            if let Some(v) = p.view.as_mut().filter(|v| v.analog.profile == profile) {
                v.analog.keys = Some(keys);
            }
            // Read for another profile: read this one's.
            want(p);
        }
        Err(e) => p.analog_error = Some(e),
    }
}

/// The demo's boards answer the same for every key: a few get an
/// actuation point of their own, so the picture shows how keys set on
/// their own look.
#[cfg(all(windows, feature = "demo"))]
fn demo_own_keys(mut keys: crate::model::analog::PerKey) -> crate::model::analog::PerKey {
    let read = keys.actuation.iter_mut().flatten();
    for (n, own) in read.skip(17).step_by(13).take(3).enumerate() {
        *own = [80, 250, 120][n];
    }
    keys
}

// ---- values -------------------------------------------------------------------

/// The open device's view and selected key.
fn open(s: &State) -> Option<(&DeviceView, usize)> {
    let p = s.pane()?;
    Some((p.view.as_ref()?, p.kbd_key))
}

/// A slider's range: the entry's travel, in steps of 0.1 mm.
pub fn scale(v: Option<&DeviceView>) -> Scale {
    v.map_or(Scale::linear(0, 0), |v| v.analog.scale())
}

/// A slider's value in hundredths of a millimetre.
pub fn value(slider: Slider, s: &State) -> i32 {
    let preview = s
        .pane()
        .filter(|p| owns(p, Hit::Slider(Value::Analog(slider))))
        .and_then(preview);
    let v = preview
        .as_ref()
        .map(|v| (v, s.pane().unwrap().kbd_key))
        .or_else(|| open(s));
    let min = scale(v.map(|v| v.0)).min;
    v.and_then(|(v, key)| v.analog.slider(key, slider))
        .map_or(min, i32::from)
}

/// Sets a slider to `n` hundredths of a millimetre.
#[cfg(windows)]
pub fn set(slider: Slider, n: i32) {
    let edit = with(|s| if stale(s) { None } else { set_in(s, slider, n) }).flatten();
    if let Some(e) = edit {
        dispatch_proposal(e, Hit::Slider(Value::Analog(slider)));
    }
}

/// Fields and sliders edit their own preview; another control starts from real values.
pub(in crate::settings) fn set_in(s: &mut State, slider: Slider, n: i32) -> Option<PendingEdit> {
    let preview = s
        .pane()
        .filter(|p| owns(p, Hit::Slider(Value::Analog(slider))))
        .and_then(preview);
    if preview.is_none() {
        s.unask();
    }
    let (real, key) = open(s)?;
    let a = &real.analog;
    let rapid = match slider {
        Slider::RapidPressAll | Slider::RapidReleaseAll => a.rapid,
        Slider::RapidPressKey | Slider::RapidReleaseKey => {
            a.keys.as_ref().and_then(|k| k.rapid(key))
        }
        _ => None,
    };
    if rapid.is_some_and(|r| !r.on) {
        return None;
    }
    let e =
        preview
            .as_ref()
            .unwrap_or(real)
            .analog
            .slider_edit(key, slider, u16::try_from(n).ok()?)?;
    s.pane_mut()?.analog_owner = slider_row(slider);
    Some(e)
}

// ---- drawing ------------------------------------------------------------------

/// The number painted on a key in the analog diagram.
pub(in crate::settings) fn key_number(n: u16) -> String {
    i18n::decimal(&format_mm(to_mm(n)))
}

/// A millimetre slider from `x` to the card's right edge, with its
/// number field, as every other slider of the window has.
fn mm_slider(ui: &mut Ui, s: &State, x: i32, y: i32, slider: Slider, enabled: bool) {
    ui.slider_row(
        s,
        x,
        right() - 20,
        ui.control_top(y),
        Value::Analog(slider),
        enabled,
    );
}

/// A rapid-trigger switch and its two sensitivities, from `y`: three
/// rows. Returns where they end.
#[allow(clippy::too_many_arguments)]
fn rapid_rows(
    ui: &mut Ui,
    s: &State,
    y: i32,
    first: bool,
    r: Rapid,
    desc: &str,
    hit: AnalogHit,
    sliders: [Slider; 2],
    enabled: bool,
) -> i32 {
    let text = t();
    ui.switch_item(
        y,
        text.rapid_trigger,
        desc,
        first,
        s.pane()
            .and_then(preview)
            .and_then(|v| v.analog.rapid)
            .filter(|_| hit == AnalogHit::RapidAll)
            .map_or(r.on, |r| r.on),
        Hit::Analog(hit),
        enabled,
    );
    let y = question(
        ui,
        s.pane().unwrap(),
        y + ui.row(SWITCH_END),
        QuestionRow::Switch,
    );
    let x = ui.responsive_item(y, text.rapid_press, text.rapid_press_desc, false);
    mm_slider(ui, s, x, y + 16, sliders[0], r.on && enabled);
    let y = question(
        ui,
        s.pane().unwrap(),
        y + ui.row(CONTROL_END),
        QuestionRow::Press,
    );
    let x = ui.responsive_item(y, text.rapid_release, text.rapid_release_desc, false);
    mm_slider(ui, s, x, y + 16, sliders[1], r.on && enabled);
    question(
        ui,
        s.pane().unwrap(),
        y + ui.row(CONTROL_END),
        QuestionRow::Release,
    )
}

/// The row whose proposed setting needs confirmation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::settings) enum QuestionRow {
    Actuation,
    Switch,
    Press,
    Release,
}

fn control_row(hit: Hit) -> Option<QuestionRow> {
    match hit {
        Hit::Analog(AnalogHit::RapidAll) => Some(QuestionRow::Switch),
        Hit::Slider(Value::Analog(s)) | Hit::Field(Value::Analog(s)) => slider_row(s),
        _ => None,
    }
}
fn slider_row(s: Slider) -> Option<QuestionRow> {
    match s {
        Slider::All => Some(QuestionRow::Actuation),
        Slider::RapidPressAll => Some(QuestionRow::Press),
        Slider::RapidReleaseAll => Some(QuestionRow::Release),
        _ => None,
    }
}
pub(in crate::settings) fn owns(p: &Pane, hit: Hit) -> bool {
    p.analog_asked.is_some() && p.analog_owner.is_some() && p.analog_owner == control_row(hit)
}

/// Extend the owning row; discovery, measurement and paint use the same row code.
fn question(ui: &mut Ui, p: &Pane, y: i32, row: QuestionRow) -> i32 {
    if p.analog_owner.filter(|_| p.analog_asked.is_some()) != Some(row) {
        return y;
    }
    let n = exception_count(
        &p.view.as_ref().unwrap().analog,
        p.analog_asked.as_ref().unwrap(),
    );
    let sentence = i18n::analog_replace_count(n);
    let height =
        ui.p.text_lines(&sentence, rect(L + 20, y, right() - 20, y + 1000), 12, 400) * 16;
    ui.muted(&sentence, rect(L + 20, y, right() - 20, y + height));
    let buttons = y + height + 8;
    ui.button(
        t().analog_replace,
        rect(L + 20, buttons, L + 160, buttons + 32),
        Hit::Analog(AnalogHit::Replace),
    );
    ui.button(
        t().analog_cancel,
        rect(L + 172, buttons, L + 312, buttons + 32),
        Hit::Analog(AnalogHit::Cancel),
    );
    buttons + 48
}

/// Clamp the Analog page against the end measured in this paint.
pub(in crate::settings) fn clamp_scroll(s: &mut State, page_end: i32, height: i32) -> bool {
    if !s
        .pane()
        .is_some_and(|p| p.page == crate::settings::pages::Page::Analog)
    {
        return false;
    }
    let scroll = s.scroll.min((page_end + s.scroll + 20 - height).max(0));
    let changed = scroll != s.scroll;
    s.scroll = scroll;
    changed
}

/// Bring the confirmation buttons into the viewport using the page scroll.
pub(in crate::settings) fn finish_scroll(
    s: &mut State,
    page_end: i32,
    targets: &[(crate::gfx::Rect, Hit)],
    height: i32,
) -> bool {
    let old = s.scroll;
    let clamped = clamp_scroll(s, page_end, height);
    // Targets were measured before the clamp. Translate them to its scroll.
    let shifted;
    let targets = if clamped {
        shifted = targets
            .iter()
            .map(|(r, hit)| {
                let mut r = *r;
                r.top += old - s.scroll;
                r.bottom += old - s.scroll;
                (r, *hit)
            })
            .collect::<Vec<_>>();
        &shifted
    } else {
        targets
    };
    let revealed = reveal(s, targets, height);
    clamped || revealed
}

/// Bring the confirmation buttons into the viewport using the page scroll.
pub(in crate::settings) fn reveal(
    s: &mut State,
    targets: &[(crate::gfx::Rect, Hit)],
    height: i32,
) -> bool {
    let Some(p) = s.pane_mut() else { return false };
    if p.analog_asked.is_none() || !std::mem::take(&mut p.analog_reveal) {
        return false;
    }
    let bottom = targets
        .iter()
        .find(|(_, h)| *h == Hit::Analog(AnalogHit::Replace))
        .map(|(r, _)| r.bottom);
    if let Some(bottom) = bottom.filter(|b| *b > height - 8) {
        s.scroll += bottom - height + 8;
        true
    } else {
        false
    }
}

/// The Analog page from `top`; returns its bottom (`top` when nothing was
/// read).
pub fn draw(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView, top: i32) -> i32 {
    let mut y = top;
    for card in [each_key, snap_tap, dual_key] {
        let end = card(ui, s, p, v, y);
        if end > y {
            y = end + 12;
        }
    }
    if y > top {
        y - 12
    } else {
        top
    }
}

/// One editor for all keys or the selected key, with a question in its row.
fn every_key(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView, top: i32) -> i32 {
    let a = &v.analog;
    let text = t();
    let levels = a.levels.filter(|_| a.dead_zone.is_some());
    let selected = (p.analog_selected && a.keys.is_some()) || !a.sets_all();
    let rows = a
        .slider(p.kbd_key, if selected { Slider::Key } else { Slider::All })
        .is_some() as i32
        + 3 * a.rapid.is_some() as i32
        + a.continuous.is_some() as i32
        + levels.is_some() as i32;
    if rows == 0 {
        return top;
    }
    ui.card(rect(L, top, right(), top + rows * ROW));
    let (mut y, mut first) = (top, true);
    if a.slider(p.kbd_key, if selected { Slider::Key } else { Slider::All })
        .is_some()
    {
        let x = ui.responsive_item(
            y,
            text.actuation,
            if selected {
                text.actuation_key_desc
            } else {
                text.actuation_all_desc
            },
            first,
        );
        mm_slider(
            ui,
            s,
            x,
            y + 16,
            if selected { Slider::Key } else { Slider::All },
            true,
        );
        (y, first) = (
            question(ui, p, y + ui.row(CONTROL_END), QuestionRow::Actuation),
            false,
        );
    }
    if let Some(r) = if selected {
        a.keys.as_ref().and_then(|k| k.rapid(p.kbd_key))
    } else {
        a.rapid
    } {
        let sliders = if selected {
            [Slider::RapidPressKey, Slider::RapidReleaseKey]
        } else {
            [Slider::RapidPressAll, Slider::RapidReleaseAll]
        };
        y = rapid_rows(
            ui,
            s,
            y,
            first,
            r,
            if selected {
                text.rapid_key_desc
            } else {
                text.rapid_all_desc
            },
            if selected {
                AnalogHit::RapidKey
            } else {
                AnalogHit::RapidAll
            },
            sliders,
            true,
        );
        first = false;
    }
    if let Some(on) = a.continuous.filter(|_| !selected) {
        let hit = Hit::Analog(AnalogHit::Continuous);
        let (title, desc) = (text.continuous_rapid, text.continuous_rapid_desc);
        ui.switch_item(y, title, desc, first, on, hit, true);
        (y, first) = (y + ui.row(SWITCH_END), false);
    }
    if let (Some(levels), Some(_)) = (levels.filter(|_| !selected), a.dead_zone) {
        let x = ui.responsive_item(y, text.dead_zone, text.dead_zone_desc, first);
        // The raw levels the board takes, shallow to deep.
        let names: Vec<String> = levels.iter().map(u8::to_string).collect();
        let items: Vec<&str> = names.iter().map(String::as_str).collect();
        let more = ui.segmented(
            rect(
                x,
                ui.control_top(y) + 16,
                right() - 20,
                ui.control_top(y) + 48,
            ),
            &items,
            a.dead_zone_index(),
            |i| Hit::Analog(AnalogHit::DeadZone(i)),
        );
        y += ui.row(CONTROL_END + more);
    }
    if p.analog_asked.is_none() && !selected && a.per_key() && (!reads_keys(v) || a.keys.is_none())
    {
        ui.muted(
            text.all_keys_desc,
            rect(L + 20, y + 8, right() - 20, y + 48),
        );
        y += 60;
    }
    ui.card_end(y)
}

/// The board's picture with each key's actuation, and the selected key's
/// settings.
fn each_key(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView, top: i32) -> i32 {
    if !reads_keys(v) {
        return every_key(ui, s, p, v, top);
    }
    let Some(layout) = v.identity.layout else {
        return top;
    };
    let a = &v.analog;
    let text = t();
    let c = ui.c;
    let head = top + 64;
    let Some(keys) = a.keys.as_ref() else {
        let desc = p.analog_error.as_ref().map_or_else(
            || text.reading_analog.to_string(),
            |e| i18n::cannot_read_keys(e),
        );
        let warning_top = ui.description_start(&desc, top);
        let controls = warning_top;
        let end = controls + if p.analog_error.is_some() { 48 } else { 12 };
        ui.card(rect(L, top, right(), end));
        ui.text(
            text.each_key,
            rect(L + 20, top + 14, right() - 20, top + 34),
            14,
            600,
            c.text,
        );
        ui.describe(&desc, top);
        if p.analog_error.is_some() {
            let w = (ui.p.text_width(text.try_again, 13, 400) + 32).max(120);
            ui.button(
                text.try_again,
                rect(L + 20, controls, L + 20 + w, controls + 32),
                Hit::Refresh,
            );
        }
        let end = ui.card_end(end);
        return every_key(ui, s, p, v, end + 12);
    };

    let width = right() - L - 40;
    let map_width = if is_keypad(v.info) {
        width
    } else {
        width.max(MAP_WIDTH)
    };
    let offset = p.analog_scroll.clamp(0, (map_width - width).max(0));
    let kept = kept_caps(s, v, layout, L + 20 - offset, head, map_width);
    let caps = &kept.0;
    let height = kept
        .1
        .max(caps.iter().map(|c| c.r.bottom - head).max().unwrap_or(0));
    let key = p.kbd_key;
    let pic_end = head + height + 20;
    let bottom = pic_end + 48;
    ui.card(rect(L, top, right(), bottom));
    ui.text(
        text.each_key,
        rect(L + 20, top + 14, right() - 20, top + 34),
        14,
        600,
        c.text,
    );
    ui.muted(
        if a.sets_all() {
            text.each_key_desc
        } else {
            text.analog_select_key
        },
        rect(L + 20, top + 36, right() - 20, head - 4),
    );
    let old_clip = ui.p.clip_rect();
    ui.p.clip(Some(rect(
        L + 20,
        head.max(ui.clip_top),
        right() - 20,
        head + height,
    )));
    for cap in caps {
        let r = cap.r;
        let index = cap
            .index
            .filter(|&i| keys.actuation(i).is_some() || keys.rapid(i).is_some());
        let Some(i) = index else {
            ui.p.round_r(r, 4, c.card, c.border);
            cap_label(ui, &cap.label, r, 400, c.border);
            continue;
        };
        let hit = Hit::Key(i);
        let on = (p.analog_has_key || !a.sets_all()) && key == i;
        // Only a key set differently from all keys is tinted and shows
        // its actuation, so it stands out among the rest.
        let own = differs(a, keys, i);
        let fill = if ui.hovered(hit) {
            c.hover
        } else if own {
            mix(c.control, c.accent, 0.25)
        } else {
            c.control
        };
        ui.p.round_r(r, 4, fill, if on { c.accent } else { c.border });
        let value = keys.actuation(i).filter(|_| own).map(key_number);
        let weight = if on { 600 } else { 400 };
        match value {
            // Room for the key and its value.
            Some(val) => {
                let mid = (r.top + r.bottom) / 2;
                ui.p.text(
                    &cap.label,
                    rect(r.left, r.top + 1, r.right, mid + 1),
                    9,
                    weight,
                    c.muted,
                    CENTER,
                );
                ui.p.text(
                    &val,
                    rect(r.left, mid - 1, r.right, r.bottom - 1),
                    10,
                    600,
                    c.accent,
                    CENTER,
                );
            }
            None => cap_label(ui, &cap.label, r, weight, c.text),
        }
        let clipped = rect(
            r.left.max(L + 20),
            r.top,
            r.right.min(right() - 20),
            r.bottom,
        );
        if clipped.right > clipped.left {
            ui.hit(clipped, hit);
        }
    }
    ui.p.clip(old_clip);
    if width < map_width {
        ui.icon_button(
            '\u{E76B}',
            rect(right() - 84, top + 8, right() - 52, top + 40),
            Hit::Analog(AnalogHit::Scroll(false)),
            offset > 0,
        );
        ui.icon_button(
            '\u{E76C}',
            rect(right() - 48, top + 8, right() - 16, top + 40),
            Hit::Analog(AnalogHit::Scroll(true)),
            offset < MAP_WIDTH - width,
        );
    }
    if !a.sets_all() {
        let end = ui.card_end(pic_end);
        return every_key(ui, s, p, v, end + 12);
    }
    let names = [
        text.all_keys.to_string(),
        if p.analog_has_key {
            i18n::key_own_settings(&title(key))
        } else {
            text.analog_selected_key.into()
        },
    ];
    let mid = (L + right()) / 2;
    let more = ui.segmented(
        rect(L + 20, pic_end, mid, pic_end + 32),
        &[&names[0]],
        (!p.analog_selected).then_some(0),
        |_| Hit::Analog(AnalogHit::Scope(false)),
    );
    let more_key = ui.segmented_if(
        rect(mid, pic_end, right() - 20, pic_end + 32),
        &[&names[1]],
        p.analog_selected.then_some(0),
        p.analog_has_key,
        |_| Hit::Analog(AnalogHit::Scope(true)),
    );
    let more = more.max(more_key);
    let end = ui.card_end(bottom + more);
    every_key(ui, s, p, v, end + 12)
}

/// Whether key `i` is set differently from all keys: its actuation point
/// or its rapid trigger is not theirs. What all keys have that was not
/// read is not compared.
pub(in crate::settings) fn differs(a: &AnalogView, keys: &PerKey, i: usize) -> bool {
    let (act, rapid) = differences(a, keys, i);
    act || rapid
}

/// The two comparisons used by the map and overwrite count.
fn differences(a: &AnalogView, keys: &PerKey, i: usize) -> (bool, bool) {
    let act = keys
        .actuation(i)
        .zip(a.actuation)
        .is_some_and(|(k, all)| k != all);
    let rapid = keys.rapid(i).zip(a.rapid).is_some_and(|(k, all)| k != all);
    (act, rapid)
}

/// A key's name, by its firmware id.
fn key_name(v: &DeviceView, id: u8) -> String {
    match index_of_id(id, is_keypad(v.info)) {
        Some(i) => title(i),
        None => i18n::key_number(id),
    }
}

/// A Snap Tap mode's name.
fn mode_name(m: SnapMode) -> String {
    SnapMode::NAMES
        .iter()
        .position(|&(_, x)| x == m)
        .map_or_else(
            || i18n::snap_mode_other(m.code()),
            |i| t().snap_modes[i].to_string(),
        )
}

/// A small square button that removes a row.
fn remove(ui: &mut Ui, x: i32, y: i32, hit: AnalogHit) {
    ui.icon_button(
        GLYPH_REMOVE,
        rect(x, y, x + 32, y + 32),
        Hit::Analog(hit),
        true,
    );
}

/// A button to add a row, as wide as its label.
fn add(ui: &mut Ui, label: &str, y: i32, hit: AnalogHit) {
    let w = (ui.p.text_width(label, 13, 400) + 32).max(120);
    ui.button(label, rect(L + 20, y, L + 20 + w, y + 32), Hit::Analog(hit));
}

/// Snap Tap: its switch, its pairs and a button to add one.
fn snap_tap(ui: &mut Ui, _: &State, _: &Pane, v: &DeviceView, top: i32) -> i32 {
    let Some(st) = v.analog.snap_tap.as_ref() else {
        return top;
    };
    let text = t();
    let more = st.pairs.len() < MAX_PAIRS;
    let bottom = top + ROW + st.pairs.len() as i32 * LINE + if more { LINE + 4 } else { 8 };
    ui.card(rect(L, top, right(), bottom));
    // On without pairs is not a setting rzproto writes.
    let can = st.on || !st.pairs.is_empty();
    let hit = Hit::Analog(AnalogHit::SnapTap);
    ui.switch_item(
        top,
        text.snap_tap,
        &if can {
            text.snap_tap_desc.to_string()
        } else {
            format!("{} {}", text.snap_tap_desc, text.snap_pair_required)
        },
        true,
        st.on,
        hit,
        can,
    );
    let mut y = top + ui.row(SWITCH_END);
    let key_w = 130;
    for (n, pair) in st.pairs.iter().enumerate() {
        let x0 = L + 20;
        ui.dropdown(
            rect(x0, y, x0 + key_w, y + 32),
            &key_name(v, pair.first),
            Hit::Analog(AnalogHit::SnapKey(n, false)),
            true,
        );
        ui.p.text(
            "+",
            rect(x0 + key_w, y, x0 + key_w + 24, y + 32),
            14,
            400,
            ui.c.muted,
            CENTER,
        );
        let x1 = x0 + key_w + 24;
        ui.dropdown(
            rect(x1, y, x1 + key_w, y + 32),
            &key_name(v, pair.second),
            Hit::Analog(AnalogHit::SnapKey(n, true)),
            true,
        );
        let x2 = x1 + key_w + 12;
        let x3 = right() - 20 - 32;
        ui.dropdown(
            rect(x2, y, x3 - 12, y + 32),
            &mode_name(pair.mode),
            Hit::Analog(AnalogHit::SnapMode(n)),
            true,
        );
        remove(ui, x3, y, AnalogHit::SnapRemove(n));
        y += LINE;
    }
    if more {
        add(ui, text.add_pair, y, AnalogHit::SnapAdd);
        y += LINE;
    }
    ui.card_end(y + 8)
}

/// Dual-key priority: its switch, its keys and a button to add one.
fn dual_key(ui: &mut Ui, _: &State, _: &Pane, v: &DeviceView, top: i32) -> i32 {
    let Some(d) = v.analog.dual_key.as_ref() else {
        return top;
    };
    let text = t();
    let more = d.keys.len() < MAX_PAIRS;
    let bottom = top + ROW + d.keys.len() as i32 * LINE + if more { LINE + 4 } else { 8 };
    ui.card(rect(L, top, right(), bottom));
    let hit = Hit::Analog(AnalogHit::Dual);
    ui.switch_item(
        top,
        text.dual_key,
        text.dual_key_desc,
        true,
        d.on,
        hit,
        true,
    );
    let mut y = top + ui.row(SWITCH_END);
    for (n, &id) in d.keys.iter().enumerate() {
        let x0 = L + 20;
        ui.dropdown(
            rect(x0, y, x0 + 160, y + 32),
            &key_name(v, id),
            Hit::Analog(AnalogHit::DualKey(n)),
            true,
        );
        remove(ui, x0 + 172, y, AnalogHit::DualRemove(n));
        y += LINE;
    }
    if more {
        add(ui, text.add_key, y, AnalogHit::DualAdd);
        y += LINE;
    }
    ui.card_end(y + 8)
}

// ---- clicks -------------------------------------------------------------------

/// Lets the user pick a key for the control `at`, out of the board's keys
/// but `taken`; `now` is checked.
#[cfg(windows)]
fn pick_key(at: AnalogHit, v: &DeviceView, taken: &[u8], now: Option<u8>) -> Option<u8> {
    let board = board_ids(v.info, v.identity.edition, v.identity.layout);
    let ids: Vec<u8> = board
        .into_iter()
        .filter(|id| Some(*id) == now || !taken.contains(id))
        .collect();
    let names: Vec<String> = ids.iter().map(|&id| key_name(v, id)).collect();
    let items: Vec<&str> = names.iter().map(String::as_str).collect();
    let checked = now.and_then(|n| ids.iter().position(|&id| id == n));
    let i = menu(Hit::Analog(at), &items, checked)?;
    ids.get(i).copied()
}

/// The Snap Tap setting a click makes.
#[cfg(windows)]
fn snap_click(hit: AnalogHit, v: &DeviceView) -> Option<SnapTap> {
    let st = v.analog.snap_tap.as_ref()?;
    let board = || board_ids(v.info, v.identity.edition, v.identity.layout);
    match hit {
        AnalogHit::SnapTap => snap_toggled(st),
        AnalogHit::SnapKey(n, second) => {
            let pair = st.pairs.get(n)?;
            let now = if second { pair.second } else { pair.first };
            let id = pick_key(hit, v, &snap_ids(st, Some((n, second))), Some(now))?;
            let mut new = st.clone();
            let p = &mut new.pairs[n];
            if second {
                p.second = id;
            } else {
                p.first = id;
            }
            Some(new)
        }
        AnalogHit::SnapMode(n) => {
            let now = st.pairs.get(n)?.mode;
            let names: Vec<String> = SnapMode::NAMES.iter().map(|&(_, m)| mode_name(m)).collect();
            let items: Vec<&str> = names.iter().map(String::as_str).collect();
            let checked = SnapMode::NAMES.iter().position(|&(_, m)| m == now);
            let i = menu(Hit::Analog(hit), &items, checked)?;
            let mut new = st.clone();
            new.pairs[n].mode = SnapMode::NAMES.get(i)?.1;
            Some(new)
        }
        AnalogHit::SnapRemove(n) => snap_without(st, n),
        AnalogHit::SnapAdd => snap_with_pair(st, &board()),
        _ => None,
    }
}

/// The dual-key priority setting a click makes.
#[cfg(windows)]
fn dual_click(hit: AnalogHit, v: &DeviceView) -> Option<DualKey> {
    let d = v.analog.dual_key.as_ref()?;
    match hit {
        AnalogHit::Dual => Some(DualKey {
            on: !d.on,
            ..d.clone()
        }),
        AnalogHit::DualKey(n) => {
            let now = *d.keys.get(n)?;
            let mut taken = d.keys.clone();
            taken.remove(n);
            let mut new = d.clone();
            new.keys[n] = pick_key(hit, v, &taken, Some(now))?;
            Some(new)
        }
        AnalogHit::DualRemove(n) => dual_without(d, n),
        AnalogHit::DualAdd => {
            dual_with_key(d, &board_ids(v.info, v.identity.edition, v.identity.layout))
        }
        _ => None,
    }
}

/// Toggle from the value the owner displays, or real values after another control.
pub(in crate::settings) fn toggle_all(s: &mut State) -> Option<PendingEdit> {
    let shown = s
        .pane()
        .filter(|p| owns(p, Hit::Analog(AnalogHit::RapidAll)))
        .and_then(preview);
    if shown.is_none() {
        s.unask();
    }
    let a = &shown.as_ref().or_else(|| s.pane()?.view.as_ref())?.analog;
    Some(PendingEdit::Rapid {
        profile: a.profile,
        all: Some(a.rapid_toggled(a.rapid?)),
        keys: vec![],
    })
}

/// Clicks on the page's switches, choices and lists.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Analog(hit) = hit else { return };
    let shown = with(|s| {
        s.pane()
            .filter(|p| owns(p, Hit::Analog(hit)))
            .and_then(preview)
    })
    .flatten();
    let v = shown.as_ref().unwrap_or(&c.view);
    let a = &v.analog;
    let profile = a.profile;
    let key = with(|s| s.pane().map(|p| p.kbd_key)).flatten();
    let edit = match hit {
        AnalogHit::Scope(selected) => {
            with(|s| {
                if let Some(p) = s.pane_mut() {
                    if !selected || p.analog_has_key {
                        p.analog_selected = selected;
                    }
                }
            });
            invalidate();
            return;
        }
        AnalogHit::Scroll(forward) => {
            with(|s| {
                if let Some(p) = s.pane_mut() {
                    let max = (MAP_WIDTH - (right() - L - 40)).max(0);
                    p.analog_scroll =
                        (p.analog_scroll + if forward { 160 } else { -160 }).clamp(0, max);
                }
            });
            invalidate();
            return;
        }
        AnalogHit::Replace | AnalogHit::Cancel => {
            let edit = with(|s| answer(s.pane_mut()?, hit)).flatten();
            if let Some(e) = edit {
                commit(e.into());
            }
            invalidate();
            return;
        }
        AnalogHit::RapidAll => with(toggle_all).flatten(),
        AnalogHit::RapidKey => key.and_then(|k| {
            let r = a.keys.as_ref()?.rapid(k)?;
            Some(AnalogEdit::Rapid {
                profile,
                all: None,
                keys: vec![(k, a.rapid_toggled(r))],
            })
        }),
        AnalogHit::Continuous => a
            .continuous
            .map(|on| AnalogEdit::Continuous { profile, on: !on }),
        AnalogHit::DeadZone(i) => a.pick_dead_zone(i),
        AnalogHit::SnapTap
        | AnalogHit::SnapKey(..)
        | AnalogHit::SnapMode(_)
        | AnalogHit::SnapRemove(_)
        | AnalogHit::SnapAdd => snap_click(hit, v).map(|v| AnalogEdit::SnapTap { profile, v }),
        AnalogHit::Dual | AnalogHit::DualKey(_) | AnalogHit::DualRemove(_) | AnalogHit::DualAdd => {
            dual_click(hit, v).map(|v| AnalogEdit::DualKey { profile, v })
        }
    };
    if let Some(e) = edit {
        dispatch_proposal(e, Hit::Analog(hit));
    }
}

/// Count only the setting that this bulk edit replaces, using the map's comparisons.
pub(in crate::settings) fn exception_count(a: &AnalogView, e: &PendingEdit) -> usize {
    let Some(keys) = &a.keys else {
        return 0;
    };
    (0..keys.actuation.len().max(keys.rapid.len()))
        .filter(|&i| {
            let (act, rapid) = differences(a, keys, i);
            match e {
                PendingEdit::Actuation { all: Some(_), .. } => act,
                PendingEdit::Rapid { all: Some(_), .. } => rapid,
                _ => false,
            }
        })
        .count()
}

/// Paint the proposed value without applying it to the view or history.
pub(in crate::settings) fn preview(p: &Pane) -> Option<DeviceView> {
    let e = p.analog_asked.as_ref()?;
    let mut v = p.view.clone()?;
    match (p.analog_owner?, e) {
        (QuestionRow::Actuation, PendingEdit::Actuation { all: Some(n), .. }) => {
            v.analog.actuation = Some(*n)
        }
        (row, PendingEdit::Rapid { all: Some(n), .. }) => {
            let r = v.analog.rapid.as_mut()?;
            match row {
                QuestionRow::Switch => r.on = n.on,
                QuestionRow::Press => r.press = n.press,
                QuestionRow::Release => r.release = n.release,
                _ => return None,
            }
        }
        _ => return None,
    }
    Some(v)
}

/// Keep a bulk edit on the page until the user explicitly accepts it.
#[cfg(windows)]
fn dispatch_proposal(e: AnalogEdit, hit: Hit) {
    let edit = with(|s| propose(s.pane_mut()?, e, hit)).flatten();
    if let Some(e) = edit {
        commit(e.into());
    } else {
        invalidate();
    }
}

/// Product decision and row assignment for the control that made the proposal.
pub(in crate::settings) fn propose(p: &mut Pane, e: PendingEdit, hit: Hit) -> Option<PendingEdit> {
    let row = control_row(hit);
    let same = p.view.as_ref().is_some_and(|v| match &e {
        PendingEdit::Actuation { all: Some(n), .. } => v.analog.actuation == Some(*n),
        PendingEdit::Rapid { all: Some(n), .. } => v.analog.rapid.is_some_and(|r| match row {
            Some(QuestionRow::Switch) => r.on == n.on,
            Some(QuestionRow::Press) => r.press == n.press,
            Some(QuestionRow::Release) => r.release == n.release,
            _ => false,
        }),
        _ => false,
    });
    if same {
        p.analog_asked = None;
        return None;
    }
    if p.ask_analog(&e, row) {
        None
    } else {
        Some(e)
    }
}

/// Product handling of the question buttons, returning only accepted edits.
pub(in crate::settings) fn answer(p: &mut Pane, hit: AnalogHit) -> Option<PendingEdit> {
    let edit = p.analog_asked.take();
    if hit == AnalogHit::Replace {
        edit
    } else {
        None
    }
}
