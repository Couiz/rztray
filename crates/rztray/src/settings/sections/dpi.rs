//! DPI ([`rzproto::catalog::Cap::Dpi`]): the stage tiles and the active
//! stage's DPI, or on a mouse with one DPI value (`04/05`) just that
//! value. Ranges and steps come from the entry.

#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, mix, rect, text, text_on};
use crate::i18n::{self, t};
use crate::model::dpi::active_index;
#[cfg(windows)]
use crate::model::dpi::{add_stage, DpiEdit};
use crate::model::DeviceView;
use crate::settings::widgets::{Ui, CENTER};
#[cfg(windows)]
use crate::settings::{commit, invalidate, with};
use crate::settings::{right, Hit, Pane, State, Value, L};

const GLYPH_ADD: char = '\u{E710}';

fn cross(ui: &Ui, r: crate::gfx::Rect, color: crate::gfx::Color) {
    let x = (r.left + r.right) as f32 / 2.0;
    let y = (r.top + r.bottom) as f32 / 2.0;
    ui.p.line(x - 3.0, y - 3.0, x + 3.0, y + 3.0, color);
    ui.p.line(x - 3.0, y + 3.0, x + 3.0, y - 3.0, color);
}

/// The stage table's card from `top`; returns its bottom (`top` when the
/// table was not read).
pub fn draw(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView, top: i32) -> i32 {
    let (Some(limits), Some(table)) = (v.dpi.limits, v.dpi.stages.as_ref()) else {
        return top;
    };
    if limits.single {
        return draw_single(ui, s, p, limits.xy, top);
    }
    let c = colors(s.theme);
    let text = t();
    let t = table;
    let n = t.stages.len();
    let max = limits.stages as usize;
    let can_add = n < max;
    // At the limit the corner count is enough; keep room for stage names.
    let add_tile = can_add && max > 1;
    // As tall as its rows turn out ([`Ui::card_end`]): this is its
    // height with a description of one line.
    let rows = if p.separate_xy { 2 } else { 1 };
    ui.card(rect(L, top, right(), top + 168 + rows * 40 + 36));
    ui.text(
        text.dpi_stages,
        rect(L + 20, top + 14, right() - 120, top + 34),
        14,
        600,
        c.text,
    );
    ui.p.text(
        &i18n::count_of(n, max),
        rect(right() - 120, top + 14, right() - 20, top + 34),
        12,
        400,
        c.muted,
        text::RIGHT | text::VCENTER | text::SINGLE_LINE,
    );
    // Stage tiles; the add tile is narrower.
    let y = ui.describe(text.dpi_stages_desc, top);
    let inner = right() - 20 - (L + 20);
    let gap = 8;
    let slots = n as i32 + add_tile as i32;
    let unit = (inner - gap * (slots - 1)) as f32 / (n as f32 + if add_tile { 0.55 } else { 0.0 });
    let mut x = L + 20;
    for (i, d) in t.stages.iter().enumerate() {
        let w = unit.round() as i32;
        let r = rect(x, y, x + w, y + 76);
        let active = i + 1 == t.active as usize;
        let hit = Hit::Stage(i);
        // Not lit under a pointer on its cross: a click there removes the
        // stage, and the cross is what lights.
        let hover = ui.hovered(hit);
        let removable = n > 1;
        ui.p.round_r(
            r,
            6,
            if hover && !active { c.hover } else { c.control },
            if active { c.accent } else { c.border },
        );
        if active {
            ui.p.round_r(
                rect(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
                5,
                c.control,
                c.accent,
            );
        }
        let label_color = if active { c.accent } else { c.muted };
        let label_weight = if active { 600 } else { 400 };
        // The label ends before the cross; where "Stage 2" has no room
        // there, its number alone.
        let x_r = rect(r.right - 26, r.top + 4, r.right - 4, r.top + 26);
        let label_r = rect(
            r.left + 12,
            r.top + 8,
            if removable { x_r.left - 2 } else { r.right - 8 },
            r.top + 24,
        );
        let mut label = i18n::stage(i + 1);
        if ui.p.text_width(&label, 11, label_weight) > label_r.right - label_r.left {
            label = (i + 1).to_string();
        }
        ui.text(&label, label_r, 11, label_weight, label_color);
        ui.text(
            &d.x.to_string(),
            rect(r.left + 12, r.top + 24, r.right - 8, r.top + 52),
            20,
            600,
            c.text,
        );
        // The other axis only where it differs: one number is both.
        let sub = if d.x == d.y {
            String::new()
        } else {
            format!("Y {}", d.y)
        };
        // The active badge, as wide as its word (at least the English 46).
        // In a tile too narrow for both, a separate Y wins over the badge
        // (the outline still marks the active stage).
        let badge_w = (ui.p.text_width(text.active, 10, 600) + 14).max(46);
        let badge = rect(
            r.right - 8 - badge_w,
            r.bottom - 24,
            r.right - 8,
            r.bottom - 8,
        );
        let fits = r.left + 12 + ui.p.text_width(&sub, 11, 400) + 4 <= badge.left;
        let show_badge = active && (fits || d.x == d.y);
        // After a click on the cross the tile's last line asks instead,
        // across the tile: the stage's name and DPI stay as they were.
        let asked = removable && p.remove_asked == Some(i);
        if !asked && (!active || fits || d.x != d.y) {
            ui.text(
                &sub,
                rect(r.left + 12, r.top + 52, r.right - 8, r.top + 68),
                11,
                400,
                c.muted,
            );
        }
        if !asked && show_badge {
            ui.p.round_r(badge, 8, c.accent, c.accent);
            ui.p.text(text.active, badge, 10, 600, text_on(c.accent), CENTER);
        }
        ui.hit(r, hit);
        // The cross, on every tile while a stage can go: muted until the
        // pointer is on it. Once clicked it is red, with the question
        // under it; a click on either removes the stage.
        if removable {
            let on = ui.hovered(Hit::RemoveStage(i));
            if asked {
                let fill = if on { mix(c.bad, c.text, 0.15) } else { c.bad };
                let ask = rect(r.left + 6, r.bottom - 27, r.right - 6, r.bottom - 6);
                ui.p.round(x_r, fill, fill);
                cross(ui, x_r, text_on(c.bad));
                ui.p.round_r(ask, 10, fill, fill);
                ui.p.text(
                    text.dpi_remove_confirm,
                    ask,
                    11,
                    600,
                    text_on(c.bad),
                    CENTER,
                );
                ui.hit(ask, Hit::RemoveStage(i));
            } else {
                if on {
                    ui.p.round(x_r, c.hover, c.border);
                }
                cross(ui, x_r, if on { c.text } else { c.muted });
            }
            ui.hit(x_r, Hit::RemoveStage(i));
        }
        x += w + gap;
    }
    if add_tile {
        let r = rect(x, y, right() - 20, y + 76);
        if can_add {
            let hover = ui.hovered(Hit::AddStage);
            ui.p.round_r(r, 6, if hover { c.hover } else { c.control }, c.border);
            ui.p.icon(
                GLYPH_ADD,
                rect(r.left, r.top + 8, r.right, r.top + 42),
                16,
                c.muted,
            );
            ui.p.text(
                text.add_stage,
                rect(r.left, r.top + 42, r.right, r.bottom - 8),
                11,
                400,
                c.muted,
                CENTER,
            );
            ui.hit(r, Hit::AddStage);
        }
    }

    // The active stage's DPI.
    let mut y = y + 92;
    let stage = active_index(t) + 1;
    let name = i18n::stage(stage);
    let rows: &[(Value, String)] = if p.separate_xy {
        &[
            (Value::DpiX, format!("{name} X")),
            (Value::DpiY, format!("{name} Y")),
        ]
    } else {
        &[(Value::DpiX, format!("{name} DPI"))]
    };
    for (id, label) in rows {
        ui.text(label, rect(L + 20, y, L + 140, y + 32), 12, 400, c.muted);
        ui.slider_row(s, L + 140, right() - 20, y, *id, true);
        y += 40;
    }
    // A device with one DPI for both axes has no separate Y.
    if limits.xy {
        ui.toggle(L + 20, y + 8, p.separate_xy, Hit::SeparateXY, true);
        ui.text(
            text.separate_xy,
            rect(L + 70, y + 4, right() - 20, y + 32),
            13,
            400,
            c.text,
        );
    }
    ui.card_end(y + 48)
}

/// One DPI value: its slider, or X and Y when they are set apart.
fn draw_single(ui: &mut Ui, s: &State, p: &Pane, xy: bool, top: i32) -> i32 {
    let c = colors(s.theme);
    let text = t();
    let rows = if p.separate_xy { 2 } else { 1 };
    let toggle = if xy { 36 } else { 0 };
    ui.card(rect(L, top, right(), top + 64 + rows * 40 + toggle + 8));
    ui.text(
        text.dpi,
        rect(L + 20, top + 14, right() - 20, top + 34),
        14,
        600,
        c.text,
    );
    let mut y = ui.describe(text.dpi_single_desc, top);
    let rows: &[(Value, &str)] = if p.separate_xy {
        &[(Value::DpiX, "X"), (Value::DpiY, "Y")]
    } else {
        &[(Value::DpiX, "DPI")]
    };
    for (id, label) in rows {
        ui.text(label, rect(L + 20, y, L + 140, y + 32), 12, 400, c.muted);
        ui.slider_row(s, L + 140, right() - 20, y, *id, true);
        y += 40;
    }
    if xy {
        ui.toggle(L + 20, y + 8, p.separate_xy, Hit::SeparateXY, true);
        ui.text(
            text.separate_xy,
            rect(L + 70, y + 4, right() - 20, y + 32),
            13,
            400,
            c.text,
        );
    }
    ui.card_end(y + toggle + 8)
}

/// Clicks on the stage table.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let (Some(limits), Some(t)) = (c.view.dpi.limits, c.view.dpi.stages.as_ref()) else {
        return;
    };
    let edit = |t| commit(DpiEdit::Stages(t).into());
    match hit {
        Hit::Stage(i) => {
            let mut t = t.clone();
            t.active = i as u8 + 1;
            edit(t);
        }
        // The first click on a cross asks, the second removes.
        Hit::RemoveStage(i) => {
            match with(|s| s.pane_mut().and_then(|p| p.cross_clicked(i))).flatten() {
                Some(t) => edit(t),
                None => invalidate(),
            }
        }
        Hit::AddStage => {
            if let Some(t) = add_stage(t, &limits) {
                edit(t);
            }
        }
        Hit::SeparateXY => {
            if c.separate_xy {
                let mut t = t.clone();
                for d in &mut t.stages {
                    d.y = d.x;
                }
                with(|s| {
                    if let Some(p) = s.pane_mut() {
                        p.separate_xy = false;
                    }
                });
                edit(t);
            } else {
                with(|s| {
                    if let Some(p) = s.pane_mut() {
                        p.separate_xy = true;
                    }
                });
                invalidate();
            }
        }
        _ => {}
    }
}
