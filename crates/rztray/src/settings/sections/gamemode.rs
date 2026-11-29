//! A keyboard's game mode ([`rzproto::catalog::Cap::GameMode`]) in a card
//! of its own: under the keys on a keyboard with a Keys page, else on
//! Lighting. Where the firmware stores what game mode locks
//! (`Selection5a`), the card has the game mode switch, the Win key
//! (always locked) and a switch for each lock the keyboard holds:
//! Alt+Tab, Alt+F4 and the custom combos that have keys. The locks are
//! those of the active onboard profile. The keyboards with only the
//! game-mode LED (the BlackWidow V3 Pro) get the switch alone.
//!
//! A keyboard with neither a Keys page nor the selection keeps its game
//! mode as a row of the lighting card ([`in_lighting_card`]). Nothing
//! shows until read, as on every device we have not tested.

use rzproto::CapKind;

#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::model::gamemode::GameModeEdit;
use crate::model::gamemode::Lock;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::pages::{self, Section};
use crate::settings::widgets::{Ui, SWITCH_END};
use crate::settings::{right, Hit, L};

/// A lock's row.
const ROW: i32 = 44;

/// Game mode as the lighting card shows it: on keyboards with neither a
/// Keys page nor the firmware selection, once read. Laptop game mode is
/// on the Laptop page.
pub fn in_lighting_card(v: &DeviceView) -> Option<bool> {
    if pages::has_selection(v.info) || !pages::draws(v.info, Section::Lighting, CapKind::GameMode) {
        None
    } else {
        v.game_mode
    }
}

/// The label of a lock's switch.
fn label(v: &DeviceView, lock: Lock) -> String {
    let text = t();
    match lock {
        Lock::AltTab => text.game_lock_alt_tab.to_string(),
        Lock::AltF4 => text.game_lock_alt_f4.to_string(),
        Lock::Combo(i) => {
            let keys = v
                .game_locks
                .combo(i)
                .map(|c| c.to_string())
                .unwrap_or_default();
            i18n::game_lock_combo(i + 1, &keys)
        }
    }
}

/// The game mode card from `top`; returns its bottom (`top` when neither
/// game mode nor its locks were read).
pub fn draw(ui: &mut Ui, v: &DeviceView, top: i32) -> i32 {
    if !pages::has_selection(v.info) {
        // Only the switch: the keyboard holds no selection of locks.
        let Some(on) = v.game_mode else { return top };
        let text = t();
        // A switch's row: the card ends where it does.
        ui.card(rect(L, top, right(), top + 72));
        let (title, desc) = (text.game_mode, text.game_mode_desc);
        ui.switch_item(top, title, desc, true, on, Hit::GameMode, true);
        return ui.card_end(top + ui.row(SWITCH_END));
    }
    let locks = &v.game_locks;
    if v.game_mode.is_none() && locks.selection.is_none() {
        return top;
    }
    let text = t();
    let options = locks.options();
    let rows = if locks.selection.is_some() {
        1 + options.len() as i32
    } else {
        0
    };
    let footer = if locks.selection.is_some() { 32 } else { 0 };
    // Where the card ends while its texts take the lines they were given
    // room for; it ends where its rows do.
    ui.card(rect(L, top, right(), top + 96 + rows * ROW + footer));

    let toggle_x = right() - 20 - 40;
    ui.item_beside(top, text.game_mode, text.game_locks_desc, true, toggle_x);
    if let Some(on) = v.game_mode {
        ui.toggle(toggle_x, top + 18, on, Hit::GameMode, true);
    }
    let head = top + ui.row(SWITCH_END);
    if locks.selection.is_none() {
        return ui.card_end(head);
    }

    let mut y = head;
    let mut row = |ui: &mut Ui, label: &str, on: bool, hit: Option<Hit>| {
        ui.separator(y);
        ui.text(
            label,
            rect(L + 20, y, toggle_x - 24, y + ROW),
            13,
            400,
            ui.c.text,
        );
        ui.toggle(
            toggle_x,
            y + (ROW - 20) / 2,
            on,
            hit.unwrap_or(Hit::GameMode),
            hit.is_some(),
        );
        y += ROW;
    };
    // The Win key: always locked, nothing to switch.
    row(ui, text.game_lock_win, true, None);
    for &(lock, on) in &options {
        row(ui, &label(v, lock), on, Some(Hit::GameLock(lock)));
    }
    let slot = if v.has(CapKind::Profiles) {
        locks.slot
    } else {
        None
    };
    // Where the locks are saved: a line, or as many as it wraps onto.
    let saved = i18n::game_locks_saved(slot);
    let lines = ui.wrapped_lines(&saved, 12, 400, right() - L - 40);
    ui.separator(y);
    ui.muted(
        &saved,
        rect(L + 20, y + 8, right() - 20, y + 12 + 16 * lines),
    );
    ui.card_end(y + 16 + 16 * lines)
}

/// Clicks on the game mode switch and the locks.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let v = &c.view;
    // The lighting card's own switch is the lighting card's to handle.
    if in_lighting_card(v).is_some() {
        return;
    }
    match hit {
        Hit::GameMode => {
            if let Some(on) = v.game_mode {
                commit(GameModeEdit(!on).into());
            }
        }
        Hit::GameLock(lock) => {
            if let Some(e) = v.game_locks.toggle(lock) {
                commit(e.into());
            }
        }
        _ => {}
    }
}
