//! The flyout's game mode button (`GameMode`), on every keyboard: the
//! game-mode LED, which also switches the firmware locks of the keyboards
//! that have them; on laptops, laptop game mode (`00/08`).

#[cfg(windows)]
use rzproto::cap;

#[cfg(windows)]
use super::redraw;
use super::Hit;
use crate::devices::View;
#[cfg(windows)]
use crate::devices::{self, Bound};
use crate::gfx::{Colors, Painter, Rect};
use crate::i18n::t;

/// The game mode button, when the device answered its read.
pub fn draw(p: &Painter, v: &View, r: Rect, c: &Colors, hover: Option<Hit>) {
    let Some(on) = v.snapshot.game_mode else {
        return;
    };
    let over = hover == Some(Hit::GameMode(v.bound()));
    p.button(label(on, over), r, c, on, over);
}

/// Turns game mode on or off.
#[cfg(windows)]
pub fn click(b: Bound) {
    let Some(v) = devices::view_at(b) else { return };
    let on = !v.snapshot.game_mode.unwrap_or(false);
    devices::update_snapshot(b, |s| {
        s.game_mode = Some(on);
        s.problem = None;
    });
    redraw();
    devices::change(b, move |s| cap::gamemode::set_game_mode(s, on));
}

/// At rest, the state; under the pointer, the action of the click.
pub(super) fn label(on: bool, over: bool) -> &'static str {
    let text = t();
    match (on, over) {
        (true, false) => text.game_mode_on,
        (false, false) => text.game_mode_off,
        (true, true) => text.game_mode_disable,
        (false, true) => text.game_mode_enable,
    }
}
