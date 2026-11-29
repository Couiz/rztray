//! The editor for the selected button or key, shared by the Buttons and
//! Keys pages.

use rzproto::keys;
#[cfg(windows)]
use rzproto::keys::MEDIA;
use rzproto::{Action, DpiAction, ProfileAction};
#[cfg(windows)]
use rzproto::{MouseButton, PowerAction};

use crate::editor;
use crate::gfx::{colors, rect, text_on};
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::settings::selected;
use crate::settings::widgets::{Ui, CENTER};
#[cfg(windows)]
use crate::settings::{menu, set_button, with};
use crate::settings::{right, value_of, value_text, Hit, State, Value, L};

/// Their names are `i18n::Strings::dpi_actions`.
const DPI_ACTIONS: [DpiAction; 5] = [
    DpiAction::CycleUp,
    DpiAction::CycleDown,
    DpiAction::Up,
    DpiAction::Down,
    DpiAction::Clutch { x: 400, y: 400 },
];

/// Profile key actions; their names are `i18n::Strings::profile_actions`.
const PROFILE_ACTIONS: [ProfileAction; 8] = [
    ProfileAction::CycleUp,
    ProfileAction::CycleDown,
    ProfileAction::Next,
    ProfileAction::Previous,
    ProfileAction::Select(1),
    ProfileAction::Select(2),
    ProfileAction::Select(3),
    ProfileAction::Select(4),
];

/// Where `d` is in [`DPI_ACTIONS`], whatever its clutch DPI.
pub fn dpi_action_index(d: &DpiAction) -> Option<usize> {
    DPI_ACTIONS
        .iter()
        .position(|a| std::mem::discriminant(a) == std::mem::discriminant(d))
}

/// A media key's name, or its usage for one rztray does not know.
pub fn media_name(usage: u16) -> String {
    i18n::media(usage).map_or_else(|| format!("0x{usage:04x}"), i18n::sentence)
}

/// The height of a line of the hint (12 px), as GDI wraps it.
const HINT_LINE: i32 = 16;

/// How wide the reset button is for its label.
fn reset_width(ui: &Ui, label: &str) -> i32 {
    (ui.p.text_width(label, 13, 400) + 28).max(96)
}

/// The width the editor's title (14 px, bold) has: the card's, less the
/// reset button labelled `reset` and a gap. A longer title is cut off
/// with an ellipsis.
pub fn title_room(ui: &Ui, reset: Option<&str>) -> i32 {
    let card = right() - 20 - (L + 20);
    match reset {
        Some(label) => card - reset_width(ui, label) - 12,
        None => card,
    }
}

/// The editor for the selected button or key: its type chips, its value,
/// and a hint. `kinds` are the types offered, in order; `reset` is the
/// label of the button that goes back to the default, which says what it
/// resets, when the button or key has a known default. The hint is shown
/// whole, on as many lines as it takes, and the card grows with them
/// ([`Ui::card_end`]). Returns the card's bottom.
pub fn draw_editor(
    ui: &mut Ui,
    s: &State,
    top: i32,
    title: &str,
    action: &Action,
    kinds: &[usize],
    reset: Option<&str>,
) -> i32 {
    let c = colors(s.theme);
    let text = t();
    // Type chips, wrapped to the card width.
    let mut chips = Vec::new();
    let (mut x, mut y) = (L + 20, top + 50);
    for &k in kinds {
        let label = text.types[k];
        let w = ui.p.text_width(label, 12, 600) + 24;
        if x + w > right() - 20 && x > L + 20 {
            (x, y) = (L + 20, y + 34);
        }
        chips.push((k, label, rect(x, y, x + w, y + 28)));
        x += w + 6;
    }
    let rows_end = y + 28;
    ui.card(rect(L, top, right(), rows_end + 120));
    // The reset button is as wide as its label; the title has the rest
    // ([`title_room`]).
    if let Some(label) = reset {
        let w = reset_width(ui, label);
        let r = rect(right() - 20 - w, top + 10, right() - 20, top + 40);
        ui.button(label, r, Hit::Default);
    }
    let title_end = L + 20 + title_room(ui, reset);
    ui.text(
        title,
        rect(L + 20, top + 14, title_end, top + 34),
        14,
        600,
        c.text,
    );

    let (kind, _) = editor::split(action);
    let pending = keys_pending(s);
    let shown_kind = pending.or(kind);
    for (k, label, r) in chips {
        let hit = Hit::Kind(k);
        if shown_kind == Some(k) {
            ui.p.round_r(r, 14, c.accent, c.accent);
            ui.p.text(label, r, 12, 600, text_on(c.accent), CENTER);
        } else {
            ui.p.round_r(
                r,
                14,
                if ui.hovered(hit) { c.hover } else { c.control },
                c.border,
            );
            ui.p.text(label, r, 12, 400, c.text, CENTER);
        }
        ui.hit(r, hit);
    }

    let y = rows_end + 14;
    let label = |ui: &Ui, t: &str| ui.text(t, rect(L + 20, y, L + 110, y + 32), 12, 400, c.muted);
    let capture_box = |ui: &mut Ui, x1: i32, combo: Option<String>| {
        let r = rect(L + 110, y, x1, y + 32);
        let active = s.capture.is_some();
        let hover = ui.hovered(Hit::Capture);
        ui.p.round(
            r,
            if hover && !active { c.hover } else { c.control },
            if active { c.accent } else { c.border },
        );
        let (shown, color) = match (active, combo) {
            (true, _) => (text.press_keys.to_string(), c.accent),
            (false, Some(k)) => (k, c.text),
            (false, None) => ("—".to_string(), c.muted),
        };
        // At rest the box ends with what a click on it does: a dot and
        // "Record". The keys have the room before it.
        let mut keys_end = r.right - 10;
        if !active {
            let cue = if hover { c.text } else { c.muted };
            let w = ui.p.text_width(text.record, 11, 400);
            let x = r.right - 10 - w;
            let mid = (r.top + r.bottom) / 2;
            ui.text(
                text.record,
                rect(x, r.top, r.right - 4, r.bottom),
                11,
                400,
                cue,
            );
            ui.p.ellipse(rect(x - 12, mid - 3, x - 5, mid + 4), Some(cue), None);
            keys_end = x - 20;
        }
        ui.text(
            &shown,
            rect(r.left + 10, r.top, keys_end, r.bottom),
            13,
            400,
            color,
        );
        ui.hit(r, Hit::Capture);
    };
    let editing = |id| s.edit.as_ref().is_some_and(|e| e.value == id);
    // Keys, one value with two ways in: the box that shows them and waits
    // for a key press, "or", and a field to type keys the keyboard lacks
    // (F13 to F24); for key turbo the rate below them.
    let key_row = |ui: &mut Ui, kind: usize| {
        label(ui, text.keys);
        let combo = combo_of(action).filter(|_| key_kind_of(action) == Some(kind));
        // About 210 and 190 wide, both narrower when the card is.
        let end = (L + 542).min(right() - 20);
        let or = ui.p.text_width(text.or, 12, 400) + 16;
        let split = L + 110 + (end - (L + 110) - or) * 11 / 21;
        capture_box(ui, split, combo);
        let between = rect(split, y, split + or, y + 32);
        ui.p.text(text.or, between, 12, 400, c.muted, CENTER);
        ui.combo_field(rect(split + or, y, end, y + 32), editing(Value::Combo));
        if kind == editor::KEY_TURBO {
            let y = y + 40;
            ui.text(
                text.rate,
                rect(L + 20, y, L + 110, y + 32),
                12,
                400,
                c.muted,
            );
            ui.field(
                rect(L + 110, y, L + 194, y + 32),
                &value_text(Value::Rate, value_of(Value::Rate, s)),
                Value::Rate,
                matches!(action, Action::KeyTurbo { .. }),
                editing(Value::Rate),
            );
        }
    };
    // The key turbo rate takes a second row.
    let hint_y = if shown_kind == Some(editor::KEY_TURBO) {
        y + 80
    } else {
        y + 40
    };
    let hint = match (pending, action) {
        (Some(k), _) => {
            key_row(ui, k);
            if s.capture.is_some() {
                text.hint_capturing
            } else {
                text.hint_typing
            }
        }
        (None, Action::Mouse(b)) => {
            label(ui, text.button);
            ui.dropdown(
                rect(L + 110, y, L + 330, y + 32),
                i18n::mouse_action(*b),
                Hit::ValueMenu,
                true,
            );
            ""
        }
        (None, Action::Key { .. }) => {
            key_row(ui, editor::KEY);
            ""
        }
        (None, Action::Media(u)) => {
            label(ui, text.media_key);
            ui.dropdown(
                rect(L + 110, y, L + 330, y + 32),
                &media_name(*u),
                Hit::ValueMenu,
                true,
            );
            ""
        }
        (None, Action::Dpi(d)) => {
            label(ui, text.action);
            let name = dpi_action_index(d).map_or("?", |i| text.dpi_actions[i]);
            // Sized for the clutch field, so it keeps its width when
            // switching to and from clutch.
            let row = labelled_field(label_width(ui, text.dpi_while_held, 102), 100);
            ui.dropdown(rect(L + 110, y, row.0, y + 32), name, Hit::ValueMenu, true);
            if matches!(d, DpiAction::Clutch { .. }) {
                ui.text(
                    text.dpi_while_held,
                    rect(row.1, y, row.2, y + 32),
                    12,
                    400,
                    c.muted,
                );
                let n = value_of(Value::Clutch, s);
                ui.field(
                    rect(row.2, y, row.3, y + 32),
                    &n.to_string(),
                    Value::Clutch,
                    true,
                    editing(Value::Clutch),
                );
            }
            text.hint_dpi
        }
        (None, Action::MouseTurbo { button, rate }) => {
            label(ui, text.button);
            let row = labelled_field(label_width(ui, text.clicks_per_second, 118), 84);
            ui.dropdown(
                rect(L + 110, y, row.0, y + 32),
                i18n::mouse_action(*button),
                Hit::ValueMenu,
                true,
            );
            ui.text(
                text.clicks_per_second,
                rect(row.1, y, row.2, y + 32),
                12,
                400,
                c.muted,
            );
            ui.field(
                rect(row.2, y, row.3, y + 32),
                &value_text(Value::Rate, *rate as i32),
                Value::Rate,
                true,
                editing(Value::Rate),
            );
            text.hint_mouse_turbo
        }
        (None, Action::KeyTurbo { .. }) => {
            key_row(ui, editor::KEY_TURBO);
            text.hint_key_turbo
        }
        (None, Action::Profile(p)) => {
            label(ui, text.action);
            ui.dropdown(
                rect(L + 110, y, L + 330, y + 32),
                &i18n::profile_action(*p),
                Hit::ValueMenu,
                true,
            );
            text.hint_profile
        }
        (None, Action::Power(p)) => {
            label(ui, text.action);
            ui.dropdown(
                rect(L + 110, y, L + 330, y + 32),
                i18n::power_action(*p),
                Hit::ValueMenu,
                true,
            );
            text.hint_power
        }
        (None, Action::Hypershift) => text.hint_hypershift,
        (None, Action::DoubleClick) => text.hint_double_click,
        (None, Action::Disabled) => text.hint_disabled,
        (None, Action::Raw { .. }) => {
            ui.text(
                &i18n::set_by_other(&action.to_string()),
                rect(L + 20, y, right() - 20, y + 32),
                12,
                400,
                c.muted,
            );
            text.hint_raw
        }
    };
    let lines = ui.wrapped_lines(hint, 12, 400, right() - L - 40 - 2);
    ui.muted(
        hint,
        rect(
            L + 20,
            hint_y + 1,
            right() - 20,
            hint_y + 3 + HINT_LINE * lines,
        ),
    );
    // Room for the second row of a key turbo whatever the type, so the
    // card is as tall for every type whose hint is one line.
    let end = (rows_end + 120).max(hint_y + HINT_LINE * lines + 14);
    ui.card_end(end)
}

/// An editor row with a drop-down, then a label `label_w` wide and a field
/// `field_w` wide ending at `L + 552`, or at the card's edge when the card
/// is narrower; the drop-down gives up the room. Returns the drop-down's
/// right edge, the label's left edge, and the field's left and right edges.
fn labelled_field(label_w: i32, field_w: i32) -> (i32, i32, i32, i32) {
    let end = (L + 552).min(right() - 20);
    let field = end - field_w;
    let label = field - label_w;
    ((L + 330).min(label - 20), label, field, end)
}

/// Room for a label before a field: the text and a gap, at least `min`
/// (what the English label had).
fn label_width(ui: &Ui, label: &str, min: i32) -> i32 {
    (ui.p.text_width(label, 12, 400) + 12).max(min)
}

/// The drop-down for the selected button's value. The new action is built
/// from the button as it is once the menu closes: results that came in
/// while it was open may have changed it.
#[cfg(windows)]
pub fn value_menu(action: &Action) {
    let picked = match action {
        Action::Mouse(b) | Action::MouseTurbo { button: b, .. } => {
            let current = MouseButton::ALL.iter().position(|(_, m)| m == b);
            menu(Hit::ValueMenu, &t().mouse_actions, current)
        }
        Action::Media(u) => {
            let current = MEDIA.iter().position(|(_, m)| m == u);
            let names: Vec<String> = t().media.iter().map(|m| i18n::sentence(m)).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            menu(Hit::ValueMenu, &names, current)
        }
        Action::Dpi(d) => menu(Hit::ValueMenu, &t().dpi_actions, dpi_action_index(d)),
        Action::Profile(p) => menu(
            Hit::ValueMenu,
            &t().profile_actions,
            PROFILE_ACTIONS.iter().position(|a| a == p),
        ),
        Action::Power(p) => menu(
            Hit::ValueMenu,
            &t().power_actions,
            PowerAction::ALL.iter().position(|(_, a)| a == p),
        ),
        _ => None,
    };
    let Some(i) = picked else { return };
    let Some(Some(now)) = with(|s| selected(s).cloned()) else {
        return;
    };
    // `None` when the button is no longer the type the menu was for.
    let action = match (action, &now) {
        (Action::Mouse(_) | Action::MouseTurbo { .. }, Action::MouseTurbo { rate, .. }) => {
            Some(Action::MouseTurbo {
                button: MouseButton::ALL[i].1,
                rate: *rate,
            })
        }
        (Action::Mouse(_) | Action::MouseTurbo { .. }, Action::Mouse(_)) => {
            Some(Action::Mouse(MouseButton::ALL[i].1))
        }
        (Action::Media(_), Action::Media(_)) => Some(Action::Media(MEDIA[i].1)),
        (Action::Profile(_), Action::Profile(_)) => Some(Action::Profile(PROFILE_ACTIONS[i])),
        (Action::Power(_), Action::Power(_)) => Some(Action::Power(PowerAction::ALL[i].1)),
        (Action::Dpi(_), Action::Dpi(d)) => Some(Action::Dpi(match (DPI_ACTIONS[i], d) {
            (DpiAction::Clutch { .. }, DpiAction::Clutch { x, y }) => {
                DpiAction::Clutch { x: *x, y: *y }
            }
            (a, _) => a,
        })),
        _ => None,
    };
    if let Some(a) = action {
        set_button(a);
    }
}

/// `Some(KEY)` or `Some(KEY_TURBO)` for actions that send keys.
pub fn key_kind_of(a: &Action) -> Option<usize> {
    match a {
        Action::Key { .. } => Some(editor::KEY),
        Action::KeyTurbo { .. } => Some(editor::KEY_TURBO),
        _ => None,
    }
}

/// The keys an action sends, as text.
pub fn combo_of(a: &Action) -> Option<String> {
    match a {
        Action::Key { modifiers, usage }
        | Action::KeyTurbo {
            modifiers, usage, ..
        } => Some(keys::format_combo(*modifiers, *usage)),
        _ => None,
    }
}

/// The key type the key row is open for while the button is not that type
/// yet: waiting for a key press, or keys being typed.
fn keys_pending(s: &State) -> Option<usize> {
    s.capture.or_else(|| {
        s.edit
            .as_ref()
            .filter(|e| e.value == Value::Combo)
            .map(|e| e.key_kind)
    })
}
