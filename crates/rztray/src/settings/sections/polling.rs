//! Polling rate ([`rzproto::catalog::Cap::Polling`]): one tile per rate
//! the entry offers, three to a row, in whichever encoding the device
//! takes (`00/05`, `00/0e` per profile, `00/40` up to 8000 Hz on mice and
//! keyboards alike).

use rzproto::catalog::Category;

#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, rect, text_on};
use crate::i18n::t;
#[cfg(windows)]
use crate::model::polling::PollingEdit;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::Ui;
use crate::settings::{right, Hit, State, L};

/// The polling card from `top`; returns its bottom (`top` when the rate
/// was not read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let Some(now) = v.polling.hz else {
        return top;
    };
    let c = colors(s.theme);
    let text = t();
    let rates = v.polling.rates;
    let rows = rates.len().div_ceil(3).max(1) as i32;
    let desc = match v.info.category {
        Category::Mouse => text.polling_desc,
        Category::Keyboard | Category::Keypad => text.polling_desc_keyboard,
        _ => text.polling_desc_device,
    };
    let controls = ui.description_start(desc, top);
    let hint_y = controls + rows * 46 - 4;
    let bottom = hint_y + 28;
    ui.card(rect(L, top, right(), bottom));
    ui.text(
        text.polling_rate,
        rect(L + 20, top + 14, right() - 20, top + 34),
        14,
        600,
        c.text,
    );
    ui.describe(desc, top);
    let inner = right() - 20 - (L + 20);
    let w = (inner - 16) / 3;
    for (i, hz) in rates.iter().enumerate() {
        let x = L + 20 + (i as i32 % 3) * (w + 8);
        let y = controls + (i as i32 / 3) * 46;
        let r = rect(x, y, x + w, y + 38);
        let on = now == *hz;
        let hit = Hit::Poll(i);
        let fill = if on || ui.hovered(hit) {
            c.hover
        } else {
            c.control
        };
        ui.p.round(r, fill, if on { c.accent } else { c.border });
        let dot = rect(r.left + 14, y + 12, r.left + 28, y + 26);
        if on {
            ui.p.ellipse(dot, Some(c.accent), None);
            ui.p.ellipse(
                rect(dot.left + 4, dot.top + 4, dot.right - 4, dot.bottom - 4),
                Some(text_on(c.accent)),
                None,
            );
        } else {
            ui.p.ellipse(dot, None, Some(c.muted));
        }
        ui.text(
            &format!("{hz} Hz"),
            rect(r.left + 38, r.top, r.right - 8, r.bottom),
            13,
            if on { 600 } else { 400 },
            c.text,
        );
        ui.hit(r, hit);
    }
    let hint = if now >= 4000 {
        (c.warn, text.polling_high)
    } else {
        (c.muted, text.polling_safe)
    };
    ui.text(
        hint.1,
        rect(L + 20, hint_y, right() - 20, hint_y + 18),
        12,
        400,
        hint.0,
    );
    bottom
}

/// Clicks on the rates.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    if let Hit::Poll(i) = hit {
        if let Some(&hz) = c.view.polling.rates.get(i) {
            commit(PollingEdit(hz).into());
        }
    }
}
