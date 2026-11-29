//! A controller's Buttons page ([`rzproto::catalog::Cap::Buttons`] on a
//! controller): its remappable buttons (M1 to M6, Share) as chips, and
//! for the selected one the controller input it acts as.
//!
//! Controllers map their buttons with the mouse's command, but to
//! controller inputs ([`rzproto::PadInput`], function 16): the only
//! assignments Synapse's data shows for them. So that is all this page
//! sets. Whatever else a button holds is shown as it is and can only be
//! replaced by an input; there is no "default", which nobody recorded.

#[cfg(windows)]
use rzproto::PadInput;
use rzproto::{Action, Button, Layer};

use super::buttons::{chip, chip_width, short_action};
#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, rect};
use crate::i18n::{self, t};
use crate::model::DeviceView;
use crate::settings::widgets::Ui;
#[cfg(windows)]
use crate::settings::{menu, set_button};
use crate::settings::{right, Hit, Pane, State, L};

/// A button's name as printed on the controller: the catalog's `m1` is
/// "M1", `share` is "Share". Names, the same in every language.
pub fn button_name(name: &str) -> String {
    let mut chars = name.chars();
    match (chars.next(), name.len()) {
        (Some(_), ..=2) => name.to_uppercase(),
        (Some(first), _) => first.to_uppercase().chain(chars).collect(),
        (None, _) => String::new(),
    }
}

/// What a button does, short, under its name ("Acts as A"), and whether
/// that is another input than its own (M1 as M1 is none).
fn short(name: &str, a: &Action) -> (String, bool) {
    match a.pad_input() {
        Some(input) => {
            let input = i18n::pad_input(input);
            let other = input.to_lowercase() != name.to_lowercase();
            (
                if other {
                    input
                } else {
                    t().default_assignment.to_string()
                },
                other,
            )
        }
        None => (short_action(a), true),
    }
}

/// The height of a wrapped line of 12 px text.
const WRAPPED_LINE: i32 = 16;

/// The page from `top`; returns where it ends (`top` when no button was
/// read).
pub fn draw(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView, top: i32) -> i32 {
    if !v.buttons.any_read() {
        return top;
    }
    let c = colors(s.theme);
    let text = t();
    // Wrapped: one line does not fit a narrow window.
    let desc = text.pad_buttons_desc;
    let desc_height = ui.wrapped_lines(desc, 12, 400, right() - L) * WRAPPED_LINE;
    ui.muted(desc, rect(L, top + 8, right(), top + 8 + desc_height));
    let top = top + 28 + desc_height;
    // Controllers have no Hypershift layer.
    let action = |i: usize| -> Option<&Action> {
        let def = v.buttons.defs.get(i)?;
        v.buttons.get(Layer::Normal, Button(def.id))
    };
    let name = |i: usize| {
        v.buttons
            .defs
            .get(i)
            .map_or(String::new(), |d| button_name(d.name))
    };

    // The buttons that were read, as chips wrapped to the card's width.
    let mut chips = Vec::new();
    let (mut x, mut y) = (L + 20, top + 20);
    for i in 0..v.buttons.defs.len() {
        let Some(a) = action(i) else { continue };
        let name = name(i);
        let short = short(&name, a);
        let w = chip_width(ui, &name, &short.0).max(72);
        if x + w > right() - 20 && x > L + 20 {
            (x, y) = (L + 20, y + 48);
        }
        chips.push((
            i,
            name,
            short,
            rect(x, y, (x + w).min(right() - 20), y + 40),
        ));
        x += w + 8;
    }
    let card = rect(L, top, right(), y + 84);
    ui.card(card);
    ui.card_end(card.bottom);
    for (i, name, (short, changed), r) in chips {
        // Acting as another input is the change there is to show: nobody
        // recorded a default.
        chip(ui, r, &name, &short, p.button == i, changed, Hit::Button(i));
    }

    if (0..v.buttons.defs.len()).any(|i| action(i).is_some_and(|a| short(&name(i), a).1)) {
        super::buttons::changed_legend(ui, card.bottom);
    }
    // The selected button, once it was read: the input it acts as.
    let Some(a) = action(p.button) else {
        return card.bottom;
    };
    let (shown, hint) = match a.pad_input() {
        Some(input) => (i18n::pad_input(input), text.hint_pad),
        None => (a.to_string(), text.hint_pad_other),
    };
    // The hint is wrapped, and the card grows with its lines.
    let hint_height = ui.wrapped_lines(hint, 12, 400, right() - L - 40) * WRAPPED_LINE;
    let top = card.bottom + 12;
    let bottom = top + 116 + hint_height;
    ui.card(rect(L, top, right(), bottom));
    ui.text(
        &name(p.button),
        rect(L + 20, top + 14, right() - 20, top + 34),
        14,
        600,
        c.text,
    );
    let y = top + 50;
    let label = text.pad_acts_as;
    let x = L + 20 + (ui.p.text_width(label, 12, 400) + 16).max(90);
    ui.text(label, rect(L + 20, y, x - 8, y + 32), 12, 400, c.muted);
    ui.dropdown(
        rect(x, y, (x + 260).min(right() - 20), y + 32),
        &shown,
        Hit::ValueMenu,
        true,
    );
    ui.muted(
        hint,
        rect(L + 20, y + 45, right() - 20, y + 45 + hint_height),
    );
    ui.card_end(bottom)
}

/// Clicks on the selected button's input: a menu of the inputs.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    if hit != Hit::ValueMenu {
        return;
    }
    let Some(action) = c.action.as_ref() else {
        return;
    };
    let current = action
        .pad_input()
        .and_then(|now| PadInput::ALL.iter().position(|(_, input)| *input == now));
    let names = i18n::pad_input_names();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let picked = menu(Hit::ValueMenu, &names, current);
    if let Some(i) = picked.filter(|&i| Some(i) != current) {
        set_button(Action::pad(PadInput::ALL[i].1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_buttons() {
        assert_eq!(button_name("m1"), "M1");
        assert_eq!(button_name("share"), "Share");
        assert_eq!(button_name(""), "");
    }
}
