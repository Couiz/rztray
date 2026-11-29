//! Laptop fans and performance modes ([`rzproto::catalog::Cap::Thermal`]),
//! the first card of the Laptop page: the performance mode, a fixed fan
//! speed, the custom mode's CPU and GPU levels (in that mode) and the GPU
//! mode; then the Information card with the fan speed measured when the
//! page was read, and those levels while another mode is on. Each row
//! shows once read.

use rzproto::cap::thermal::{mode_name, GpuMode};
#[cfg(windows)]
use rzproto::cap::thermal::{CustomLevels, FanControl, Level};

use super::info;
#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, rect};
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::model::thermal::ThermalEdit;
use crate::model::thermal::ThermalView;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::platform;
use crate::settings::widgets::{Ui, CONTROL_END};
#[cfg(windows)]
use crate::settings::{commit, with};
use crate::settings::{right, Hit, State, Value, L};

/// A control on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalHit {
    /// A performance mode, by index in the entry's modes.
    Mode(usize),
    /// The fixed fan speed's toggle.
    Manual,
    /// A CPU level, by index in [`Level::ALL`].
    Cpu(usize),
    /// A GPU level, by index in [`Level::ALL`].
    Gpu(usize),
    /// Hybrid or discrete graphics.
    GpuMode(usize),
}

/// The GPU modes in the order of `Strings::gpu_modes`.
const GPU_MODES: [GpuMode; 2] = [GpuMode::Optimus, GpuMode::Dgpu];

/// The rows that show: what was read.
struct Rows {
    mode: bool,
    fan: bool,
    /// The custom mode's levels, as controls: in the Custom mode only
    /// (in another they are in the Information card).
    levels: bool,
    gpu: bool,
}

fn rows(t: &ThermalView) -> Rows {
    let modes = t.params.is_some_and(|p| !p.modes.is_empty());
    Rows {
        mode: modes && t.perf.is_some(),
        fan: t.params.is_some() && t.perf.is_some() && t.targets.is_some(),
        levels: t.levels.is_some() && t.custom(),
        gpu: t.gpu.is_some(),
    }
}

/// The card's height while every row's text takes the lines it was
/// given room for (the card ends where its rows do); `mode` is the mode
/// row's.
fn height(r: &Rows, mode: i32) -> i32 {
    [(r.mode, mode), (r.fan, 112), (r.levels, 192), (r.gpu, 96)]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, h)| h)
        .sum()
}

/// What the laptop only reports: the fans' speed measured when the page
/// was read, and the custom mode's levels while another mode is on.
fn reports(th: &ThermalView) -> Vec<info::Row> {
    let text = t();
    let mut list = Vec::new();
    if let Some(speeds) = th.speeds.as_ref().filter(|s| !s.is_empty()) {
        let rpm: Vec<u16> = speeds.iter().map(|f| f.rpm).collect();
        list.push((text.fan_now.to_string(), i18n::fan_speeds(&rpm)));
    }
    if let Some(l) = th.levels.filter(|_| !th.custom()) {
        for (label, level) in [(text.cpu_level, l.cpu), (text.gpu_level, l.gpu)] {
            let name = text.levels[(level.byte() as usize).min(3)];
            list.push((label.to_string(), format!("{name} · {}", text.custom_only)));
        }
    }
    list
}

/// The settings' card from `top`, then the Information card; returns the
/// bottom of the last (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let end = draw_settings(ui, s, v, top);
    info::below(ui, s, top, end, &reports(&v.thermal))
}

fn draw_settings(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let th = &v.thermal;
    let r = rows(th);
    // The modes' names, and the rows they need: a laptop with six modes
    // does not fit them in one.
    let names: Vec<String> = th.params.map_or(Vec::new(), |p| {
        p.modes
            .iter()
            .map(|m| i18n::perf_mode_name(m.name))
            .collect()
    });
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    if height(&r, 96) == 0 {
        return top;
    }
    let card = ui.card(rect(L, top, right(), top));
    let mode_rows = ui.rows_for(card.controls_width(), &labels);
    let now = th.mode();
    let selected = now.and_then(|m| th.params?.modes.iter().position(|x| x.id == m));

    let text = t();
    let c = colors(s.theme);
    let (mut y, mut first) = (top, true);

    if let (true, Some(p)) = (r.mode, th.params) {
        let x = ui.responsive_item(y, text.perf_mode, text.perf_mode_desc, first);
        let cy = ui.control_top(y);
        let bar = rect(
            x,
            cy + 16,
            right() - 20,
            cy + 16 + Ui::segmented_height(mode_rows),
        );
        ui.segmented_rows(bar, mode_rows, &labels, selected, |i| {
            Hit::Thermal(ThermalHit::Mode(i))
        });
        // In a mode it does not offer here (balanced on battery), or the
        // fans disagree: say what it is in.
        if selected.is_none() {
            let line = match now {
                Some(m) => i18n::perf_mode_now(&mode_name(p.modes, m)),
                None => th
                    .perf
                    .as_ref()
                    .map(|f| f.describe_mode(p.modes))
                    .unwrap_or_default(),
            };
            ui.text(
                &line,
                rect(x, bar.bottom + 8, right() - 20, bar.bottom + 28),
                12,
                400,
                c.muted,
            );
        }
        let note = if selected.is_none() { 28 } else { 0 };
        y += ui.row(bar.bottom - cy + note);
        first = false;
    }

    if r.fan {
        let (x, plate) = info::untested_item(
            ui,
            y,
            text.fixed_fan,
            text.fixed_fan_desc,
            first,
            !v.info.is_verified(),
        );
        let cy = ui.control_top(y);
        let manual = th.manual().unwrap_or(false);
        ui.toggle(x, cy + 22, manual, Hit::Thermal(ThermalHit::Manual), true);
        ui.slider_row(s, x + 52, right() - 20, cy + 16, Value::FanRpm, manual);
        y += ui.row(CONTROL_END.max(plate));
        first = false;
    }

    if let (true, Some(l)) = (r.levels, th.levels) {
        for (n, (title, desc, level)) in [
            (text.cpu_level, text.cpu_level_desc, l.cpu),
            (text.gpu_level, text.gpu_level_desc, l.gpu),
        ]
        .into_iter()
        .enumerate()
        {
            let x = ui.responsive_item(y, title, desc, first);
            let cy = ui.control_top(y);
            let more = ui.segmented(
                rect(x, cy + 16, right() - 20, cy + 48),
                &text.levels,
                Some(level.byte() as usize),
                |k| {
                    Hit::Thermal(if n == 0 {
                        ThermalHit::Cpu(k)
                    } else {
                        ThermalHit::Gpu(k)
                    })
                },
            );
            y += ui.row(CONTROL_END + more);
            first = false;
        }
    }

    if let Some(g) = th.gpu {
        let x = ui.responsive_item(y, text.gpu_mode, text.gpu_mode_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.gpu_modes,
            GPU_MODES.iter().position(|m| *m == g),
            |i| Hit::Thermal(ThermalHit::GpuMode(i)),
        );
        y += ui.row(CONTROL_END + more);
    }
    ui.card_end(y)
}

/// Asks before the first fixed fan speed: it is untested everywhere.
#[cfg(windows)]
fn confirm_manual() -> bool {
    let Some(hwnd) = with(|s| s.hwnd) else {
        return false;
    };
    platform::confirm(hwnd, t().fixed_fan_confirm)
}

/// Clicks on the card.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Thermal(h) = hit else { return };
    let th = &c.view.thermal;
    let level = |i: usize| Level::ALL.get(i).copied();
    let edit = match h {
        ThermalHit::Mode(i) => th
            .params
            .and_then(|p| p.modes.get(i).copied())
            .and_then(|m| th.set_mode(m.id)),
        ThermalHit::Manual => {
            let e = th.toggle_manual();
            let turning_on = matches!(
                e,
                Some(ThermalEdit::Fans {
                    control: FanControl::Manual(_),
                    ..
                })
            );
            if turning_on && !confirm_manual() {
                return;
            }
            e
        }
        ThermalHit::Cpu(i) => th
            .levels
            .zip(level(i))
            .map(|(l, cpu)| ThermalEdit::Levels(CustomLevels { cpu, ..l })),
        ThermalHit::Gpu(i) => th
            .levels
            .zip(level(i))
            .map(|(l, gpu)| ThermalEdit::Levels(CustomLevels { gpu, ..l })),
        ThermalHit::GpuMode(i) => GPU_MODES.get(i).map(|g| ThermalEdit::Gpu(*g)),
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}
