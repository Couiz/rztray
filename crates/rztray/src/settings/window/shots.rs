//! The demo's screenshots (feature `demo`): the settings window, opened
//! hidden, steps through every device and each of its pages as clicks
//! would, waits for the device's reads like the window does, and draws
//! each page with the window's own painter into a bitmap in memory. The
//! page is drawn as tall as it is, so nothing is cut off by scrolling,
//! and as wide as the window's default or as `--width` says. Power &
//! device of a device with a battery is drawn once more for each of the
//! Battery card's other ranges, and a page that looks otherwise after a
//! click or a write once more for that ([`Shown`]). Each device's flyout
//! is drawn the same way. Nothing is shown on screen. A segmented choice
//! with a label wider than its cell on any page fails the run, once the
//! pictures are written.
//!
//! One painter draws them all, as one window's painter draws all its
//! paints: what it keeps from a paint (fonts, shapes, text widths) is
//! used by the next, and each page is drawn twice (once to find its
//! end), so the pictures also show what a window's later paints show.
//!
//! With `--bench` it measures instead: every page is painted that many
//! times the way `WM_PAINT` paints the window, into a bitmap in memory
//! in place of the screen, the pointer on and off a control in turn:
//! once repainting what the window invalidates for that, once repainting
//! all of it, as after any other change.
//!
//! With `--check-hover` it checks what the window invalidates when the
//! pointer moves: for every page (and every flyout) the pointer goes
//! onto and off every control, from each to the next, and onto what
//! shows only under it; after each move the part invalidated is painted
//! as `WM_PAINT` would, and the picture must be the one a paint of the
//! whole window gives. A window painted piece by piece must be that
//! picture too.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rzsys::ui::gdi::{self as sysgdi, Dc};

use super::super::widgets::{take_cut_labels, Ui};
use super::super::{draw, side, Hit, Page, State, HEIGHT, SIDE, WIDTH};
use super::{
    close, commit, draw_window, hover_to, max_scroll, open_page, open_window, reload, send, undo,
    want_view, with,
};
use crate::devices;
use crate::gfx::{self, colors, rect, scale, Buffer, Painter, Rect, Theme};
use crate::i18n::t;
use crate::model::battery::Range;
use crate::model::buttons::ButtonEdit;
use crate::model::camera::CameraEdit;
use crate::model::dpi::DpiEdit;
use crate::model::{Change, Edit, Write};
use crate::{demo, flyout, platform};

/// How long one device may take to read before its page is drawn as it
/// is.
const READ_LIMIT: Duration = Duration::from_secs(30);

/// Renders every page of every device into `dir`, then each device's
/// flyout; the files written, also listed in `dir/index.txt`. Or, as
/// the command line asked, measures or checks their painting instead.
pub fn take(dir: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut written = Vec::new();

    // Enumerate and read what the tray and the flyout show.
    devices::refresh();
    pump_until(READ_LIMIT, || {
        devices::enumerated()
            && devices::views()
                .iter()
                .all(|v| !v.reads() || v.snapshot.answered || v.snapshot.problem.is_some())
    });

    if !open_window(false, None) {
        return Err(t().cannot_open_window.to_string());
    }
    let bench = demo::bench();
    // The labels of segmented choices that did not fit their cells, by
    // picture: there must be none.
    let mut cut: Vec<String> = Vec::new();
    let mut timed: Vec<(String, f64, f64)> = Vec::new();
    let mut check = demo::check_hover().then(Check::default);
    // One painter for every picture.
    let mut painter = Painter::new(Dc::null(), demo::shot_dpi());
    let count = with(|s| s.panes.len()).unwrap_or(0);
    // Every device is read first, as after a click on each: the window
    // reads a device when it is shown, and the sidebar's cards say what
    // was read, whichever device a picture is of.
    for d in 0..count {
        with(|s| {
            s.selected = Some(s.panes[d].key);
            want_view(s);
        });
    }
    pump_until(READ_LIMIT, || {
        with(|s| s.panes.iter().all(|p| !p.loading)).unwrap_or(true)
    });
    for d in 0..count {
        let pages = with(|s| {
            let key = s.panes[d].key;
            s.selected = Some(key);
            s.panes[d].pages()
        })
        .unwrap_or_default();
        // A device rztray cannot read still gets its card and message.
        let pages = if pages.is_empty() {
            vec![Page::App]
        } else {
            pages
        };
        for page in pages {
            with(|s| open_page(s, page));
            pump_until(READ_LIMIT, idle);
            let (info, what) = with(|s| {
                let p = s.pane();
                (p.and_then(|p| p.info()), format!("{page:?}"))
            })
            .unwrap_or((None, String::new()));
            let name = demo::shot_name(info, &what);
            if let Some(n) = bench {
                timed.extend(bench_page(n).map(|(part, all)| (name, part, all)));
                continue;
            }
            if let Some(check) = check.as_mut() {
                check_page(&name, check);
                if page == Page::Analog {
                    for (tag, state) in states(page) {
                        if enter(state) {
                            check_page(&format!("{name}-{tag}"), check);
                            leave(state);
                        }
                    }
                }
                continue;
            }
            let path = dir.join(format!("{name}.bmp"));
            if let Some(img) = render_page(&mut painter) {
                img.save(&path)?;
                written.push(path);
            }
            if page == Page::App {
                let path = dir.join(format!("{name}-remove-hover.bmp"));
                if let Some(img) = render_page_hover(&mut painter, Some(Hit::RemoveApp)) {
                    img.save(&path)?;
                    written.push(path);
                }
            }
            // What a page shows only after a click or a write, which no
            // page shows at rest.
            for (tag, state) in states(page) {
                if !enter(state) {
                    continue;
                }
                let path = dir.join(format!("{name}-{tag}.bmp"));
                if let Some(img) = render_page(&mut painter) {
                    img.save(&path)?;
                    written.push(path);
                }
                leave(state);
            }
            // The Battery card's other ranges.
            let battery = page == Page::Power
                && with(|s| s.pane().is_some_and(|p| p.dev.has_battery())).unwrap_or(false);
            if battery {
                // The pointer on the chart: the time and the level there.
                let path = dir.join(format!("{name}-chart-hover.bmp"));
                if let Some(img) = render_page_hover(&mut painter, Some(Hit::BatteryChart)) {
                    img.save(&path)?;
                    written.push(path);
                }
                let shown = with(|s| s.battery_range).unwrap_or_default();
                for (range, tag) in [(Range::Day, "24h"), (Range::Month, "30d")] {
                    with(|s| s.battery_range = range);
                    let path = dir.join(format!("{name}-{tag}.bmp"));
                    if let Some(img) = render_page(&mut painter) {
                        img.save(&path)?;
                        written.push(path);
                    }
                }
                with(|s| s.battery_range = shown);
            }
            cut.extend(take_cut_labels().iter().map(|l| format!("{name}: {l}")));
        }
    }
    let views = devices::views();
    let theme = with(|s| s.theme).unwrap_or_else(platform::theme);
    if let Some(hwnd) = with(|s| s.hwnd.raw()) {
        close(hwnd);
    }
    if bench.is_some() {
        let pages = timed.len().max(1) as f64;
        let mean = |f: fn(&(String, f64, f64)) -> f64| timed.iter().map(f).sum::<f64>() / pages;
        let mut lines = vec!["    hover       all  microseconds a paint".to_string()];
        lines.extend(
            timed
                .iter()
                .map(|(name, part, all)| format!("{part:9.1} {all:9.1}  {name}")),
        );
        let (part, all) = (mean(|t| t.1), mean(|t| t.2));
        lines.push(format!(
            "{part:9.1} {all:9.1}  mean of {} pages",
            timed.len()
        ));
        let path = dir.join("bench.txt");
        std::fs::write(&path, lines.join("\r\n") + "\r\n")
            .map_err(|e| format!("{}: {e}", path.display()))?;
        return Ok(vec![path]);
    }
    if let Some(mut check) = check {
        for v in &views {
            let one = std::slice::from_ref(v);
            let name = demo::shot_name(v.info, "flyout");
            check_flyout(&name, one, theme, None, &mut check);
        }
        for (name, v) in flyout_states(&views) {
            check_flyout(&name, &[v], theme, None, &mut check);
        }
        check_flyout("flyout-all", &views, theme, None, &mut check);
        for (name, fit) in FOLDED {
            check_flyout(name, &views, theme, Some(fit), &mut check);
        }
        let path = dir.join("check.txt");
        let summary = format!(
            "{} pictures compared after a pointer move or a paint in parts, {} differ\r\n",
            check.compared,
            check.wrong.len()
        );
        std::fs::write(&path, &summary).map_err(|e| format!("{}: {e}", path.display()))?;
        if !check.wrong.is_empty() {
            return Err(format!("{summary}{}", check.wrong.join("\r\n")));
        }
        return Ok(vec![path]);
    }

    for v in &views {
        let one = std::slice::from_ref(v);
        let (w, h) = flyout::demo_size(one, None);
        let img = paint(&mut painter, w, h, |p| {
            flyout::demo_draw(p, one, theme, None, None)
        });
        let path = dir.join(format!("{}.bmp", demo::shot_name(v.info, "flyout")));
        img.save(&path)?;
        written.push(path);
    }
    for (name, v) in flyout_states(&views) {
        let one = std::slice::from_ref(&v);
        let (w, h) = flyout::demo_size(one, None);
        let overs =
            std::iter::once(None).chain(flyout::demo_button_hovers(one).into_iter().map(Some));
        for over in overs {
            let img = paint(&mut painter, w, h, |p| {
                flyout::demo_draw(p, one, theme, over, None)
            });
            let path = dir.join(format!(
                "{name}-{}.bmp",
                over.map_or("rest".to_string(), |i| format!("hover-{i}"))
            ));
            img.save(&path)?;
            written.push(path);
        }
    }
    // The flyout with its first three devices in full and the line to the
    // others, as it is when nothing fit.
    let (w, h) = flyout::demo_size(&views, None);
    let img = paint(&mut painter, w, h, |p| {
        flyout::demo_draw(p, &views, theme, None, None)
    });
    let path = dir.join("flyout-all.bmp");
    img.save(&path)?;
    written.push(path);
    // The same with the pointer on the first device's name, then on the
    // line to the other devices: what says that they are links. Their
    // places among the targets: after "Open settings", the line, then
    // the first section's header.
    let (targets, _) = flyout::demo_hover(&views, None, None, None);
    for (name, over) in [("flyout-all-hover-name", 2), ("flyout-all-hover-more", 1)] {
        if over < targets {
            let img = paint(&mut painter, w, h, |p| {
                flyout::demo_draw(p, &views, theme, Some(over), None)
            });
            let path = dir.join(format!("{name}.bmp"));
            img.save(&path)?;
            written.push(path);
        }
    }
    // As the tray shows them.
    for (name, fit) in FOLDED {
        let (w, h) = flyout::demo_size(&views, Some(fit));
        let img = paint(&mut painter, w, h, |p| {
            flyout::demo_draw(p, &views, theme, None, Some(fit))
        });
        let path = dir.join(format!("{name}.bmp"));
        img.save(&path)?;
        written.push(path);
    }

    let index: Vec<String> = written.iter().map(|p| p.display().to_string()).collect();
    std::fs::write(dir.join("index.txt"), index.join("\r\n") + "\r\n")
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if !cut.is_empty() {
        // The pictures are written: they show where.
        return Err(format!(
            "{} labels of segmented choices are cut off\r\n{}",
            cut.len(),
            cut.join("\r\n")
        ));
    }
    Ok(written)
}

/// A state of a page that a click or a write leads to. Each is reached
/// the way the window reaches it: the click's own handler, or a write
/// the device's worker makes and the simulated device answers.
#[derive(Clone, Copy)]
enum Shown {
    Analog(AnalogShown),
    /// The third DPI stage's cross was clicked once.
    RemoveAsked,
    Error,
    Validation,
    EarlierRead,
    FourStages,
    /// The device confirmed a write.
    Saved,
    /// Some buttons do something else than out of the box.
    ButtonsChanged,
    /// The displayed values were updated by an outside change.
    Outside,
}

/// The states of `page` to draw besides the page at rest, and what their
/// files are called after the page's.
fn states(page: Page) -> Vec<(&'static str, Shown)> {
    match page {
        Page::Performance => vec![
            ("remove-asked", Shown::RemoveAsked),
            ("saved", Shown::Saved),
            ("outside", Shown::Outside),
            ("error", Shown::Error),
            ("validation", Shown::Validation),
            ("four-stages", Shown::FourStages),
            ("earlier-read", Shown::EarlierRead),
        ],
        Page::Analog => vec![
            ("question", Shown::Analog(AnalogShown::Question)),
            (
                "question-switch",
                Shown::Analog(AnalogShown::QuestionSwitch),
            ),
            (
                "question-switch-off",
                Shown::Analog(AnalogShown::QuestionSwitchOff),
            ),
            ("question-press", Shown::Analog(AnalogShown::QuestionPress)),
            (
                "question-release",
                Shown::Analog(AnalogShown::QuestionRelease),
            ),
            (
                "without-exceptions",
                Shown::Analog(AnalogShown::WithoutExceptions),
            ),
            ("selected", Shown::Analog(AnalogShown::Selected)),
            ("scrolled", Shown::Analog(AnalogShown::Scrolled)),
            ("reading", Shown::Analog(AnalogShown::Reading)),
            ("read-failed", Shown::Analog(AnalogShown::ReadFailed)),
        ],
        Page::Camera => vec![("saved", Shown::Saved)],
        Page::Buttons => vec![("changed", Shown::ButtonsChanged)],
        _ => Vec::new(),
    }
}

/// The changes [`Shown::ButtonsChanged`] makes to the selected device:
/// to the buttons of a mouse or to the extra buttons of a controller, as
/// many of them as the device has.
fn button_changes(s: &State) -> Vec<Change> {
    use rzproto::{Action, Button, Layer, PadInput};
    let Some(v) = s.pane().and_then(|p| p.view.as_ref()) else {
        return Vec::new();
    };
    let pad = v.info.category == rzproto::catalog::Category::Controller;
    let wanted: Vec<(&str, Action)> = if pad {
        vec![
            ("m2", Action::pad(PadInput::ALL[0].1)),
            ("m5", Action::pad(PadInput::ALL[3].1)),
        ]
    } else {
        vec![
            ("forward", Action::Media(rzproto::keys::MEDIA[0].1)),
            ("side-3", Action::DoubleClick),
            ("wheel-left", Action::Disabled),
        ]
    };
    wanted
        .into_iter()
        .filter_map(|(name, action)| {
            let button = Button(v.buttons.defs.iter().find(|d| d.name == name)?.id);
            v.buttons.get(Layer::Normal, button)?;
            Some(Change::Button(ButtonEdit {
                layer: Layer::Normal,
                button,
                action,
            }))
        })
        .collect()
}

#[derive(Clone, Copy)]
enum AnalogShown {
    Question,
    WithoutExceptions,
    Selected,
    Scrolled,
    Reading,
    ReadFailed,
    QuestionSwitch,
    QuestionSwitchOff,
    QuestionPress,
    QuestionRelease,
}

thread_local! { static ANALOG_SAVED: std::cell::RefCell<Option<crate::model::analog::AnalogView>> = const { std::cell::RefCell::new(None) }; }

/// Puts the selected device's page into `state`; false when the device
/// has no such state.
fn enter(state: Shown) -> bool {
    match state {
        Shown::Analog(n) => with(|s| {
            let p = s.pane_mut()?;
            let v = p.view.as_mut()?;
            let keys = v.analog.keys.as_ref()?;
            ANALOG_SAVED.with(|a| *a.borrow_mut() = Some(v.analog.clone()));
            use AnalogShown::*;
            match n {
                Question => {
                    let e = crate::model::analog::AnalogEdit::Actuation {
                        profile: v.analog.profile,
                        all: Some(200),
                        keys: Vec::new(),
                    };
                    if !p.ask_analog(
                        &e,
                        Some(super::super::sections::analog::QuestionRow::Actuation),
                    ) {
                        return None;
                    }
                }
                QuestionSwitch | QuestionSwitchOff | QuestionPress | QuestionRelease => {
                    let a = &mut v.analog;
                    if matches!(n, QuestionSwitchOff) {
                        a.rapid.as_mut()?.on = false;
                    }
                    let old = a.rapid?;
                    let k = a.keys.as_mut()?.rapid.iter_mut().flatten().next()?;
                    k.press = if old.press == 80 { 100 } else { 80 };
                    let mut new = old;
                    match n {
                        QuestionSwitch | QuestionSwitchOff => new.on = !old.on,
                        QuestionPress => new.press = if old.press == 200 { 150 } else { 200 },
                        _ => new.release = if old.release == 200 { 150 } else { 200 },
                    }
                    let e = crate::model::analog::AnalogEdit::Rapid {
                        profile: a.profile,
                        all: Some(new),
                        keys: vec![],
                    };
                    let row = match n {
                        QuestionSwitch | QuestionSwitchOff => {
                            super::super::sections::analog::QuestionRow::Switch
                        }
                        QuestionPress => super::super::sections::analog::QuestionRow::Press,
                        _ => super::super::sections::analog::QuestionRow::Release,
                    };
                    if !p.ask_analog(&e, Some(row)) {
                        return None;
                    }
                }
                WithoutExceptions => {
                    let a = &mut v.analog;
                    if let Some(k) = &mut a.keys {
                        for x in k.actuation.iter_mut().flatten() {
                            *x = a.actuation?;
                        }
                        for x in k.rapid.iter_mut().flatten() {
                            *x = a.rapid?;
                        }
                    }
                }
                Selected => {
                    p.kbd_key = (0..keys.actuation.len())
                        .find(|&i| super::super::sections::analog::differs(&v.analog, keys, i))?;
                    p.analog_has_key = true;
                    p.analog_selected = true;
                }
                Scrolled => p.analog_scroll = 160,
                Reading => {
                    v.analog.keys = None;
                    p.analog_loading = true;
                }
                ReadFailed => {
                    v.analog.keys = None;
                    p.analog_error = Some(t().no_answer_lower.into());
                }
            }
            Some(())
        })
        .flatten()
        .is_some(),
        Shown::Validation => with(|s| {
            crate::settings::typed_number(s, "abc");
            s.error().is_some()
        })
        .unwrap_or(false),
        Shown::Error => with(|s| {
            let p = s.pane_mut()?;
            p.view.as_ref()?;
            p.load_done(
                p.dev.gen,
                Some(p.dev.gen),
                Err(crate::i18n::demo_read_error().to_string()),
            );
            Some(())
        })
        .flatten()
        .is_some(),
        Shown::FourStages => {
            let table = with(|s| {
                let mut t = s.pane()?.view.as_ref()?.dpi.stages.clone()?;
                if t.stages.len() != 5 {
                    return None;
                }
                t.stages.pop();
                t.active = t.active.min(4);
                Some(t)
            })
            .flatten();
            if let Some(table) = table {
                commit(Change::Dpi(DpiEdit::Stages(table)));
                pump_until(READ_LIMIT, idle);
                true
            } else {
                false
            }
        }
        Shown::EarlierRead => with(|s| {
            let p = s.pane_mut()?;
            p.read_at -= 86_400;
            Some(())
        })
        .flatten()
        .is_some(),
        Shown::Outside => with(|s| {
            let p = s.pane_mut()?;
            p.view.as_ref()?;
            p.outside = true;
            Some(())
        })
        .flatten()
        .is_some(),
        Shown::RemoveAsked => with(|s| {
            let p = s.pane_mut()?;
            let n = p.view.as_ref()?.dpi.stages.as_ref()?.stages.len();
            // The first click on the cross: it asks.
            (n > 1 && p.cross_clicked(2.min(n - 1)).is_none()).then_some(())
        })
        .flatten()
        .is_some(),
        // What the device holds is written to it again: nothing changes
        // but that a write was answered.
        Shown::Saved => {
            let sent = with(|s| {
                let p = s.pane_mut()?;
                let v = p.view.as_ref()?;
                let any = match (v.dpi.stages.as_ref(), v.camera.controls.first()) {
                    (Some(t), _) => Change::Dpi(DpiEdit::Stages(t.clone())),
                    (None, Some(c)) => Change::Camera(CameraEdit(vec![(c.control, c.setting())])),
                    (None, None) => return None,
                };
                let held = any.current(v);
                send(
                    p,
                    Write {
                        change: held.clone(),
                        before: held,
                    },
                );
                Some(())
            })
            .flatten()
            .is_some();
            pump_until(READ_LIMIT, idle);
            sent
        }
        Shown::ButtonsChanged => {
            let changes = with(|s| button_changes(s)).unwrap_or_default();
            let any = !changes.is_empty();
            for change in changes {
                commit(change);
            }
            pump_until(READ_LIMIT, idle);
            any
        }
    }
}

/// Puts the selected device's page back as it was before [`enter`]: what
/// was changed is undone, and the device read again as after Refresh,
/// which leaves nothing to undo and nothing saved.
fn leave(state: Shown) {
    match state {
        Shown::Analog(_) => {
            with(|s| {
                s.scroll = 0;
                if let Some(p) = s.pane_mut() {
                    if let Some(v) = p.view.as_mut() {
                        ANALOG_SAVED.with(|a| {
                            if let Some(saved) = a.borrow_mut().take() {
                                v.analog = saved;
                            }
                        });
                    }
                    p.analog_asked = None;
                    p.analog_scroll = 0;
                    p.analog_has_key = false;
                    p.analog_selected = false;
                    p.analog_loading = false;
                    p.analog_error = None;
                }
            });
        }

        Shown::Outside => {
            with(|s| {
                if let Some(p) = s.pane_mut() {
                    p.outside = false;
                }
            });
        }
        Shown::RemoveAsked => {
            with(|s| s.unask());
        }
        Shown::Saved
        | Shown::ButtonsChanged
        | Shown::Error
        | Shown::Validation
        | Shown::FourStages
        | Shown::EarlierRead => {
            while with(|s| s.pane().is_some_and(|p| p.history.can_undo())) == Some(true) {
                undo(false);
            }
            pump_until(READ_LIMIT, idle);
            reload();
            pump_until(READ_LIMIT, idle);
        }
    }
}

/// The flyout as the tray shows more than three devices, by the device
/// that is unfolded and the height the screen has for it (96-DPI pixels):
/// each folded to a line but one, the first, then the third; then on a
/// screen with no room for one in full, where each is a line to its
/// pages, and on one with room for a few of those lines only.
const FOLDED: [(&str, (usize, i32)); 5] = [
    ("flyout-folded", (0, i32::MAX)),
    ("flyout-folded-3", (2, i32::MAX)),
    ("flyout-lines", (0, 400)),
    ("flyout-lines-short", (0, 240)),
    ("flyout-footer-only", (0, 92)),
];

/// Whether the selected device has nothing on its way: read (or failed),
/// its keys and analog keys read, no write pending.
fn idle() -> bool {
    with(|s| {
        s.pane().is_none_or(|p| {
            !p.loading
                && !p.keys_loading
                && !p.analog_loading
                && p.pending == 0
                && (p.jobs.is_none() || p.view.is_some() || p.load_error.is_some())
        })
    })
    .unwrap_or(true)
}

/// Handles the window's messages (the workers' results) until `done`, at
/// most `limit`.
fn pump_until(limit: Duration, done: impl Fn() -> bool) {
    let start = Instant::now();
    // Let a just-sent job start before asking.
    let mut settled = 0;
    while start.elapsed() < limit {
        let any = rzsys::ui::pump_pending();
        if !any && done() {
            settled += 1;
            if settled >= 3 {
                return;
            }
        } else {
            settled = 0;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The window's client size the measuring and the check paint, in device
/// pixels, and the DPI of its screen.
fn window_size() -> ((i32, i32), u32) {
    let dpi = demo::shot_dpi();
    let width = demo::shot_width().unwrap_or(WIDTH);
    ((scale(width, dpi), scale(HEIGHT, dpi)), dpi)
}

/// One `WM_PAINT` of the settings window with `part` (device pixels)
/// invalidated: drawn through `back` and copied to `dc`, and once more in
/// full when only a part was drawn and the drawing moved something, as
/// the window then invalidates itself.
fn repaint(s: &mut State, views: &[devices::View], dc: Dc, back: &mut Option<Buffer>, part: Rect) {
    let (size, dpi) = window_size();
    let mut moved = false;
    let whole = gfx::paint_through(dc, back, size, dpi, part, |p, w, h| {
        moved = draw_window(s, views, p, w, h);
    });
    if !whole && moved {
        gfx::paint_through(
            dc,
            back,
            size,
            dpi,
            rect(0, 0, size.0, size.1),
            |p, w, h| {
                draw_window(s, views, p, w, h);
            },
        );
    }
    sysgdi::flush();
}

/// Paints the selected page `n` times as the window paints itself, the
/// pointer on a control of the page and off it in turn. The mean time of
/// a paint, in microseconds: of what the window invalidates when the
/// pointer moves so, and of the whole window (what any other change
/// invalidates).
fn bench_page(n: u32) -> Option<(f64, f64)> {
    let views = devices::views();
    let (size, _) = window_size();
    let all = rect(0, 0, size.0, size.1);
    with(|s| {
        s.scroll = 0;
        // In place of the screen: a bitmap like the screen's.
        let screen = Dc::screen();
        let dc = Dc::compatible(Some(screen));
        let mut bitmap = sysgdi::Bitmap::compatible(screen, size.0, size.1);
        screen.release_screen();
        let old = sysgdi::select_bitmap(dc, &bitmap);
        let mut back = None;
        // Once before the clock starts: the targets, and what a first
        // paint alone pays for.
        s.hover = None;
        repaint(s, &views, dc, &mut back, all);
        let over = s
            .targets
            .iter()
            .find(|(r, _)| r.left >= SIDE)
            .or(s.targets.first())
            .map(|(_, h)| *h);
        let mut time = |s: &mut State, whole: bool| {
            let start = Instant::now();
            for i in 0..n {
                let (_, dpi) = window_size();
                let part = hover_to(s, over.filter(|_| i % 2 == 0), dpi).flatten();
                repaint(
                    s,
                    &views,
                    dc,
                    &mut back,
                    part.filter(|_| !whole).unwrap_or(all),
                );
            }
            start.elapsed().as_secs_f64() * 1e6 / f64::from(n)
        };
        let part = time(s, false);
        let whole = time(s, true);
        s.hover = None;
        drop(back);
        sysgdi::restore_object(dc, old);
        bitmap.delete_now();
        dc.delete();
        (part, whole)
    })
}

/// What `--check-hover` found.
#[derive(Default)]
struct Check {
    compared: usize,
    /// Which pictures were not the ones a paint of everything gives.
    wrong: Vec<String>,
}

impl Check {
    /// `screen` should show `want` after `what`.
    fn expect(&mut self, screen: &Screen, want: u64, what: impl FnOnce() -> String) -> bool {
        self.compared += 1;
        let same = screen.digest() == want;
        if !same {
            self.wrong.push(what());
        }
        same
    }
}

/// Checks the selected page: see the module's text. At the top of the
/// page and, where it scrolls, a little down (controls then lie partly
/// under the header).
fn check_page(name: &str, check: &mut Check) {
    let views = devices::views();
    let (size, dpi) = window_size();
    let all = rect(0, 0, size.0, size.1);
    with(|s| {
        s.scroll = 0;
        s.hover = None;
        repaint(s, &views, Screen::new(size).dc, &mut None, all);
        let down = max_scroll(s.page_end).min(57);
        let scrolls = if down > 0 { vec![0, down] } else { vec![0] };
        for scroll in scrolls {
            s.scroll = scroll;
            // What a paint of the whole window shows with the pointer on
            // `hit`, and its click targets; the window's own state is
            // left as it was.
            let fresh = |s: &mut State, hit: Option<Hit>| {
                let screen = Screen::new(size);
                let was = (s.hover, s.targets.clone(), s.fields.clone(), s.page_end);
                s.hover = hit;
                repaint(s, &views, screen.dc, &mut None, all);
                let targets = std::mem::replace(&mut s.targets, was.1);
                (s.hover, s.fields, s.page_end) = (was.0, was.2, was.3);
                (screen.digest(), targets)
            };
            let hits = |targets: &[(Rect, Hit)]| {
                let mut hits: Vec<Hit> = Vec::new();
                for (_, h) in targets {
                    if !hits.contains(h) {
                        hits.push(*h);
                    }
                }
                hits
            };
            let (plain, targets) = fresh(s, None);
            let plain_hits = hits(&targets);
            // The window: one screen and one buffer through every move.
            let screen = Screen::new(size);
            let mut back = None;
            s.hover = None;
            repaint(s, &views, screen.dc, &mut back, all);
            let at = |what: String| format!("{name} (scrolled {scroll}): {what}");
            check.expect(&screen, plain, || at("the first paint".into()));
            // The pointer goes to `to`: the window repaints what it
            // invalidates for that.
            let mut go = |s: &mut State, check: &mut Check, to: Option<Hit>, want: u64| {
                let from = s.hover;
                if let Some(part) = hover_to(s, to, dpi) {
                    repaint(s, &views, screen.dc, &mut back, part.unwrap_or(all));
                }
                if !check.expect(&screen, want, || at(format!("from {from:?} to {to:?}"))) {
                    // On from the right picture.
                    repaint(s, &views, screen.dc, &mut back, all);
                }
            };
            let mut lit = Vec::new();
            for &h in &plain_hits {
                let (want, under) = fresh(s, Some(h));
                lit.push(want);
                go(s, check, Some(h), want);
                // What shows only while the pointer is on `h`.
                for x in hits(&under) {
                    if plain_hits.contains(&x) {
                        continue;
                    }
                    let (on_x, _) = fresh(s, Some(x));
                    go(s, check, Some(x), on_x);
                    go(s, check, Some(h), want);
                    go(s, check, Some(x), on_x);
                    go(s, check, None, plain);
                    go(s, check, Some(h), want);
                }
                go(s, check, None, plain);
            }
            // From each control to the next.
            for (&h, &want) in plain_hits.iter().zip(&lit) {
                go(s, check, Some(h), want);
            }
            go(s, check, None, plain);
            // Drawn anew piece by piece, with the pointer elsewhere than
            // when the buffer was last drawn.
            if let (Some(&h), Some(&want)) = (plain_hits.first(), lit.first()) {
                s.hover = Some(h);
                for part in pieces(size) {
                    repaint(s, &views, screen.dc, &mut back, part);
                }
                check.expect(&screen, want, || at(format!("in pieces, on {h:?}")));
                s.hover = None;
            }
        }
        s.scroll = 0;
    });
}

/// A surface of `size` cut into three by three pieces.
fn pieces((w, h): (i32, i32)) -> Vec<Rect> {
    let (xs, ys) = ([0, w / 3, 2 * w / 3, w], [0, h / 3, 2 * h / 3, h]);
    let mut out = Vec::new();
    for y in ys.windows(2) {
        for x in xs.windows(2) {
            out.push(rect(x[0], y[0], x[1], y[1]));
        }
    }
    out
}

/// [`check_page`] for the flyout of `views`.
fn check_flyout(
    name: &str,
    views: &[devices::View],
    theme: Theme,
    fit: Option<(usize, i32)>,
    check: &mut Check,
) {
    let dpi = demo::shot_dpi();
    let (w, h) = flyout::demo_size(views, fit);
    let size = (scale(w, dpi), scale(h, dpi));
    let all = rect(0, 0, size.0, size.1);
    // The flyout's `WM_PAINT`, the pointer on its `over`-th target.
    let repaint = |dc: Dc, back: &mut Option<Buffer>, part: Rect, over: Option<usize>| {
        gfx::paint_through(dc, back, size, dpi, part, |p, w, h| {
            let c = colors(theme);
            p.fill(rect(0, 0, w, h), c.bg);
            flyout::demo_draw(p, views, theme, over, fit);
            p.frame(c.border);
        });
        sysgdi::flush();
    };
    let fresh = |over: Option<usize>| {
        let screen = Screen::new(size);
        repaint(screen.dc, &mut None, all, over);
        screen.digest()
    };
    let (count, _) = flyout::demo_hover(views, None, None, fit);
    let lit: Vec<u64> = (0..count).map(|i| fresh(Some(i))).collect();
    let plain = fresh(None);
    let screen = Screen::new(size);
    let mut back = None;
    repaint(screen.dc, &mut back, all, None);
    let mut on = None;
    let mut go = |check: &mut Check, to: Option<usize>| {
        let part = match flyout::demo_hover(views, on, to, fit).1 {
            gfx::Damage::All => all,
            gfx::Damage::Part(r) => rect(
                scale(r.left, dpi),
                scale(r.top, dpi),
                scale(r.right, dpi) + 1,
                scale(r.bottom, dpi) + 1,
            ),
        };
        let from = std::mem::replace(&mut on, to);
        repaint(screen.dc, &mut back, part, to);
        let want = to.map_or(plain, |i| lit[i]);
        if !check.expect(&screen, want, || format!("{name}: from {from:?} to {to:?}")) {
            repaint(screen.dc, &mut back, all, to);
        }
    };
    for i in 0..count {
        go(check, Some(i));
        go(check, None);
    }
    for i in 0..count {
        go(check, Some(i));
    }
    go(check, None);
}

/// The selected page, drawn as tall as it is.
fn render_page(painter: &mut Painter) -> Option<Image> {
    render_page_hover(painter, None)
}

fn render_page_hover(painter: &mut Painter, hover: Option<Hit>) -> Option<Image> {
    let views = devices::views();
    let width = demo::shot_width().unwrap_or(WIDTH);
    with(|s| {
        s.scroll = 0;
        // A first pass finds where the page ends.
        let mut end = 0;
        paint(painter, width, HEIGHT, |p| {
            let mut ui = new_ui(p, s);
            ui.hover = hover;
            draw(&mut ui, s, &views, width, HEIGHT);
            end = ui.page_end;
        });
        let height = HEIGHT.max(end + 24);
        // The sidebar as a click on the device leaves it: its card in
        // view among the others.
        s.side_scroll = 0;
        s.side_scroll = side::reveal_selected(s, height);
        paint(painter, width, height, |p| {
            let mut ui = new_ui(p, s);
            ui.hover = hover;
            draw(&mut ui, s, &views, width, height);
        })
    })
}

fn new_ui<'a>(p: &'a Painter, s: &State) -> Ui<'a> {
    Ui {
        p,
        c: colors(s.theme),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    }
}

/// A 32-bit bitmap in memory whose pixels can be read: where a picture
/// is drawn, or what stands in for the screen.
struct Screen {
    dc: Dc,
    dib: sysgdi::ReadbackDib,
}

impl Screen {
    /// `size` in device pixels.
    fn new(size: (i32, i32)) -> Screen {
        let dib =
            sysgdi::ReadbackDib::new(size.0, size.1).expect("positive bounded demo dimensions");
        Screen { dc: dib.dc(), dib }
    }

    /// A number that differs between two pictures that differ in a colour
    /// (FNV-1a over what shows; the unused bytes are left out).
    fn digest(&self) -> u64 {
        self.dib.digest()
    }
}

/// A 32-bit picture, top row first, blue-green-red-unused.
struct Image {
    width: i32,
    height: i32,
    bgrx: Vec<u8>,
}

/// Draws `w` by `h` 96-DPI pixels with `painter` into a bitmap in memory,
/// for a screen of the DPI the command line asked for (the painter's).
fn paint(painter: &mut Painter, w: i32, h: i32, f: impl FnOnce(&Painter)) -> Image {
    let (w, h) = (scale(w, painter.dpi), scale(h, painter.dpi));
    let screen = Screen::new((w, h));
    painter.target(screen.dc, (w, h));
    f(painter);
    // As after a window's paint of all of it.
    painter.rest(true);
    let len = (w * h * 4) as usize;
    let mut bgrx = screen.dib.snapshot();
    bgrx.resize(len, 0);
    Image {
        width: w,
        height: h,
        bgrx,
    }
}

impl Image {
    /// Writes a 24-bit BMP.
    fn save(&self, path: &Path) -> Result<(), String> {
        let row = (self.width as usize * 3).div_ceil(4) * 4;
        let data = row * self.height as usize;
        let mut out = Vec::with_capacity(54 + data);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&((54 + data) as u32).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(data as u32).to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        // Bottom row first.
        for y in (0..self.height as usize).rev() {
            let start = out.len();
            let src = &self.bgrx[y * self.width as usize * 4..][..self.width as usize * 4];
            for px in src.as_chunks::<4>().0 {
                out.extend_from_slice(&px[..3]);
            }
            out.resize(start + row, 0);
        }
        std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Representative extra states for the flyout's paint and hover checks.
fn flyout_states(views: &[crate::devices::View]) -> Vec<(String, crate::devices::View)> {
    let mut states = Vec::new();
    if let Some(v) = views.iter().find(|v| v.snapshot.brightness.is_some()) {
        for n in [0, 25, 70, 75, 100] {
            let mut v = v.clone();
            v.snapshot.brightness = Some(n);
            states.push((format!("flyout-brightness-{n}"), v));
        }
    }
    for game in [true, false] {
        if let Some(v) = views.iter().find(|v| {
            if game {
                v.snapshot.game_mode.is_some()
            } else {
                v.snapshot.sidetone.is_some()
            }
        }) {
            for on in [false, true] {
                let mut v = v.clone();
                if game {
                    v.snapshot.game_mode = Some(on);
                } else {
                    v.snapshot.sidetone = Some(on);
                }
                states.push((
                    format!(
                        "flyout-{}-{on}",
                        if game { "game-mode" } else { "sidetone" }
                    ),
                    v,
                ));
            }
        }
    }
    if let Some(v) = views
        .iter()
        .find(|v| v.snapshot.volume.is_some() && v.quick.volume.is_some())
    {
        let range = v.quick.volume.unwrap();
        for n in [
            range.min,
            range.min + (range.max - range.min) / 2,
            range.max,
        ] {
            let mut v = v.clone();
            v.snapshot.volume = Some(n);
            states.push((format!("flyout-volume-{n}"), v));
        }
    }
    states
}
