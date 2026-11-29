//! Chair haptics ([`rzproto::catalog::Cap::Haptics`]), a card on the
//! Accessory page: on or off, and the intensity level. Shows once read.

#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::t;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::{Ui, CONTROL_END};
use crate::settings::{right, Hit, L};

/// A control of the haptics card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HapticsHit {
    On,
    /// A level, by index in `HapticsView::levels`.
    Level(usize),
}

/// The card from `top`; returns its bottom (`top` when nothing was read).
pub fn draw(ui: &mut Ui, v: &DeviceView, top: i32) -> i32 {
    let hv = &v.accessory.haptics;
    let Some(h) = hv.value else { return top };
    let levels = hv.levels();
    if levels.is_empty() {
        return top;
    }
    let text = t();
    ui.card(rect(L, top, right(), top + 96));
    let x = ui.responsive_item(top, text.haptics, text.haptics_desc, true);
    let cy = ui.control_top(top);
    ui.toggle(x, cy + 22, h.on, Hit::Haptics(HapticsHit::On), true);
    let labels: Vec<String> = levels.iter().map(u8::to_string).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    // Off keeps its level: it shows flat, and takes no click, until
    // haptics are on.
    let selected = levels.iter().position(|&l| l == h.level);
    let more = ui.segmented_if(
        rect(x + 52, cy + 16, right() - 20, cy + 48),
        &labels,
        selected,
        h.on,
        |i| Hit::Haptics(HapticsHit::Level(i)),
    );
    let end = top + ui.row(CONTROL_END + more);
    ui.card_end(end)
}

/// Clicks on the switch and the levels.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Haptics(hit) = hit else { return };
    let hv = &c.view.accessory.haptics;
    let edit = match hit {
        HapticsHit::On => hv.toggle(),
        HapticsHit::Level(i) => hv.levels().get(i).and_then(|&l| hv.set_level(l)),
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
