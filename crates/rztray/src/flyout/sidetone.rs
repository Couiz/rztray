//! The flyout's sidetone button (`Audio`): a
//! headset's sidetone on or off, on every audio family rzproto
//! implements. ANC would go here too; no family encodes it yet.

#[cfg(windows)]
use rzproto::cap::audio::{self, Switch};

#[cfg(windows)]
use super::redraw;
use super::Hit;
use crate::devices::View;
#[cfg(windows)]
use crate::devices::{self, Bound};
use crate::gfx::{Colors, Painter, Rect};
use crate::i18n::t;

/// The sidetone button, when the headset answered its read.
pub fn draw(p: &Painter, v: &View, r: Rect, c: &Colors, hover: Option<Hit>) {
    let Some(on) = v.snapshot.sidetone else {
        return;
    };
    let over = hover == Some(Hit::Sidetone(v.bound()));
    p.button(label(on, over), r, c, on, over);
}

/// Turns sidetone on or off.
#[cfg(windows)]
pub fn click(b: Bound) {
    let Some(v) = devices::view_at(b) else { return };
    let Some(now) = v.snapshot.sidetone else {
        return;
    };
    let on = !now;
    devices::update_snapshot(b, |s| {
        s.sidetone = Some(on);
        s.problem = None;
    });
    redraw();
    devices::change(b, move |s| audio::set_switch(s, Switch::Sidetone, on));
}

/// At rest, the state; under the pointer, the action of the click.
pub(super) fn label(on: bool, over: bool) -> &'static str {
    let text = t();
    match (on, over) {
        (true, false) => text.sidetone_on,
        (false, false) => text.sidetone_off,
        (true, true) => text.sidetone_disable,
        (false, true) => text.sidetone_enable,
    }
}
