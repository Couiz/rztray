//! The settings window on Windows: the window and its state, the device
//! workers, the text box over a field, clicks and input. The state's types
//! and drawing a page are in the portable [`super`].

use rzsys::ui::icons::Icon as HICON;
use rzsys::ui::window::Hwnd as HWND;
use rzsys::ui::{gdi as sysgdi, window as win};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use rzproto::catalog::Category;
use rzproto::{Action, CapKind, DpiAction, Key, Rotation, Tracking};

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};

use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_CONTROL, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, EN_KILLFOCUS, ES_AUTOHSCROLL, ES_NUMBER, ES_RIGHT,
    HTCLIENT, SIZE_MINIMIZED, SM_CXICON, SM_CXSMICON, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE,
    SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_THICKFRAME, WS_VISIBLE,
};

use super::capture::{key_captured, set_typed_keys, start_capture, stop_capture, sync_capture};
use super::sections::editor::{combo_of, key_kind_of};
use super::sections::{self, Ctx};
use super::widgets::{slider_ends, Ui, KNOB_RADIUS};
use super::{
    bottom, dpi_limits, draw, io, scale_of, selected, side, typed_number, value_of, Acting, Done,
    DoneQueue, Editing, Hit, Job, Kept, Page, Pane, State, Value, BOTTOM, CLIP_TOP, HEIGHT, SIDE,
    WIDTH,
};
use crate::devices::{self, Bound, DevId, DevKey, Gen, QuickRead};
use crate::editor::{self, BUTTONS};
use crate::gfx::{self, colors, contains, rect, rgb, Theme};
use crate::i18n::{self, t, Choice, Quantity};
use crate::model::buttons::{ButtonEdit, LAYERS};
use crate::model::dpi::{self as dpi_model, DpiEdit};
use crate::model::keys::{present_keys, KeyEdit};
use crate::model::laptop::LaptopEdit;
use crate::model::lighting::LightingEdit;
use crate::model::power::PowerEdit;
use crate::model::sensor::{landing_below, LiftMemory, SensorEdit};
use crate::model::{self, apply_once, Change, Drag, History, Shortcut, Write};
use crate::platform::{self, Window};
use crate::tray;
use crate::ui::{self, wide};

/// The demo's screenshots, drawn by this window's state and painter.
#[cfg(feature = "demo")]
mod shots;
#[cfg(feature = "demo")]
pub use shots::take as take_shots;

const CLASS_NAME: &str = "rztray.settings";
/// Smallest client size; tiling window managers may make it smaller still.
const MIN_WIDTH: i32 = 860;
const MIN_HEIGHT: i32 = 600;
/// Clips children so a repaint never draws over the open text box.
const WINDOW_STYLE: u32 = WS_OVERLAPPED
    | WS_CAPTION
    | WS_SYSMENU
    | WS_THICKFRAME
    | WS_MINIMIZEBOX
    | WS_MAXIMIZEBOX
    | WS_CLIPCHILDREN;

/// A worker put results in the queue.
const WM_JOB_DONE: u32 = WM_APP + 20;
const WM_EDIT_END: u32 = WM_APP + 21;
/// The key hook caught a key: `wparam` is its HID usage (0 when it cannot be
/// assigned), `lparam` the modifiers held with it.
pub(super) const WM_KEY_CAPTURED: u32 = rzsys::ui::WM_KEY_CAPTURED;
/// The key hook saw the last swallowed key released and can go.
pub(super) const WM_HOOK_DONE: u32 = rzsys::ui::WM_HOOK_DONE;

/// The text box shown over a field while it is edited.
struct EditBox {
    hwnd: HWND,
    value: Value,
    /// The device it was opened for, under the generation it was opened
    /// under: what was typed goes to that device only, never to one
    /// selected after it was unplugged, to another unit that took its
    /// key, or after its links changed.
    device: Option<Acting>,
    /// For typed keys: the action type they become (key or key turbo).
    key_kind: usize,
    /// The text it opened with. Leaving it unchanged writes nothing: the
    /// shown number may be rounded (90 s of sleep shows as 2 min) or stand
    /// for more than one value (a clutch with different X and Y).
    initial: String,
    brush: sysgdi::GdiObject,
    font: sysgdi::Font,
    /// Owns the edit procedure; native destruction invalidates it before Drop.
    _subclass: Option<win::Subclass>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    /// The device a click or a text box acts for, while it runs: see
    /// [`acting_for`].
    static ACTING_FOR: Cell<Option<Option<Acting>>> = const { Cell::new(None) };
    /// The open text box; [`State::edit`] says what it edits.
    static EDIT: RefCell<Option<EditBox>> = const { RefCell::new(None) };
    /// The title bar and taskbar icons, while the window is open.
    static ICONS: Cell<[HICON; 2]> = const { Cell::new([HICON::NONE; 2]) };
    /// The back buffer, with the fonts and shapes its painter keeps,
    /// while the window is open and not minimized.
    static BACK: RefCell<Option<gfx::Buffer>> = const { RefCell::new(None) };
}

/// Frees the back buffer and all its painter keeps.
fn drop_back() {
    BACK.with(|b| {
        if let Ok(mut b) = b.try_borrow_mut() {
            *b = None;
        }
    });
}

/// Whether the window is open, for the tray's workers ([`is_open`]).
static OPEN: AtomicBool = AtomicBool::new(false);

/// Whether the window is open. A battery read that changed nothing the
/// tray shows is still passed on to an open window: its Battery card
/// shows the history the read went into.
pub fn is_open() -> bool {
    OPEN.load(Ordering::Acquire)
}

/// Runs `f` acting for the device `key` (the one selected when the click
/// or the text box began, under its link generation then). A click may
/// run a modal loop (a menu, the colour dialog, a message box) that also
/// handles the device list changing: if `key` was unplugged meanwhile,
/// another device is selected, or its links changed (an identical unit
/// plugged in by cable may be the one reached now), what `f` then changes
/// is dropped instead of going to that one.
fn acting_for<T>(key: Option<Acting>, f: impl FnOnce() -> T) -> T {
    let old = ACTING_FOR.with(|a| a.replace(Some(key)));
    let result = f();
    ACTING_FOR.with(|a| a.set(old));
    result
}

/// Whether the device being acted for is no longer the selected one under
/// the same link generation.
pub(super) fn stale(s: &State) -> bool {
    ACTING_FOR
        .with(Cell::get)
        .is_some_and(|key| key != s.target())
}

/// Runs `f` on the window state. `None` when the window is closed, or when
/// called again from inside another `with` (a message sent while the state is
/// borrowed); such messages fall back to the default handling.
pub(super) fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

pub(super) fn invalidate() {
    if let Some(hwnd) = with(|s| s.hwnd.raw()) {
        win::invalidate(hwnd, None);
    }
}

/// Brings the window forward if it is open.
pub fn focus() -> bool {
    let Some(hwnd) = with(|s| s.hwnd.raw()) else {
        return false;
    };
    {
        if win::iconic(hwnd) != 0 {
            win::show(hwnd, SW_RESTORE);
        }
        win::foreground(hwnd);
    }
    true
}

/// The tray read device `id` again: pick up changes made elsewhere (the
/// flyout, the device's own buttons, Synapse). Only that device's: the
/// others' snapshots may be older than what the window shows.
pub fn device_refreshed(id: DevId) {
    // Closed: nothing is asked of the registry.
    if !is_open() {
        return;
    }
    let Some(key) = devices::key_of(id) else {
        return;
    };
    let Some(view) = devices::view(id) else {
        return;
    };
    let snap = view.snapshot;
    let open = with(|s| {
        if let Some(p) = s.pane_of(key, id) {
            // The unit behind the links the pane acts under, once a read
            // told: its Battery card shows that unit's history.
            if p.dev.gen == view.gen {
                p.dev.unit = view.unit;
            }
            super::snapshot::snapshot_changed(p, &snap);
        }
    });
    if open.is_some() {
        invalidate();
    }
}

/// Devices came or went: one card per connected device.
pub fn devices_changed() {
    if with(sync_panes).is_some() {
        invalidate();
    }
}

/// Takes the registry's list: keeps the panes of devices still there (a
/// device whose link changed is read again when idle), adds the new ones
/// and drops the gone ones, ending their workers. Only the selected
/// device is read here if it was not yet: the others when they are shown
/// ([`want_view`]).
fn sync_panes(s: &mut State) {
    if !devices::enumerated() {
        return;
    }
    s.listed = true;
    let mut panes = Vec::new();
    let mut replaced = false;
    for v in devices::views() {
        // Another unit under the key of the one shown (two identical
        // mice, the first unplugged) is another device: its own pane,
        // read anew; the old pane's work never reaches it.
        match s
            .panes
            .iter()
            .position(|p| p.key == v.key && p.dev.id == v.id)
        {
            Some(i) => {
                let mut p = s.panes.remove(i);
                // Its links changed (a cable plugged in or pulled):
                // enumeration cannot tell whether it is the same mouse, so
                // what was read, typed or can be undone may be another
                // unit's. The pane drops its view and reads the device
                // again; work queued under the old generation is refused
                // by the device, and its results dropped.
                let relinked = p.relink(v);
                replaced |= relinked && s.selected == Some(p.key);
                // A device first seen without a usable link (the BlackWidow
                // V3 Pro on Bluetooth only) has no worker. When it gains one
                // (its cable or dongle), it gets one and opens on its first
                // page, as a device that just came: read once it is shown.
                if p.jobs.is_none() && p.dev.usable {
                    let (jobs, idle) = channel();
                    p.jobs = Some(jobs);
                    p.idle = Some(idle);
                    p.select_first();
                }
                panes.push(p);
            }
            None => {
                replaced |= s.selected == Some(v.key);
                panes.push(new_pane(v));
            }
        }
    }
    for gone in s.panes.drain(..) {
        gone.stop.store(true, Ordering::Relaxed);
    }
    s.panes = panes;
    // `replaced`: the selected key names another unit, or links that may
    // be another unit's, now; it stays selected, and what was begun for
    // the old one is dropped as for a device that left.
    if s.pane().is_none() || replaced {
        if s.pane().is_none() {
            s.selected = s.panes.first().map(|p| p.key);
        }
        s.scroll = 0;
        s.capture = None;
        // What was begun for the gone device must not land on this one:
        // close its text box unapplied and drop a drag of a slider or of
        // the scroll bar (its button-up lets the mouse go).
        if let Some(edit) = EDIT.with(|e| e.borrow().as_ref().map(|e| e.hwnd)) {
            s.hwnd
                .raw()
                .post(WM_EDIT_END, 0, edit.message_value() as LPARAM);
        }
        s.dragging = None;
        s.bar_drag = None;
        s.pressed = None;
    }
    // The list changed under the selected device's card.
    s.side_scroll = side::reveal_selected(s, bottom());
    want_view(s);
}

/// A pane for a device that came. Nothing is read from it, and no worker
/// runs for it, before it is shown ([`want_view`]): when rztray can talk
/// to it, its jobs wait in the channel until then.
fn new_pane(dev: devices::View) -> Pane {
    let (jobs, idle) = dev.in_window().then(channel).unzip();
    let mut p = Pane {
        key: dev.key,
        dev,
        jobs,
        idle,
        stop: Arc::new(AtomicBool::new(false)),
        view: None,
        load_error: None,
        loading: false,
        read_at: 0,
        refreshed: false,
        pending: 0,
        key_writes: 0,
        history: History::default(),
        keys_loading: false,
        keys_error: None,
        analog_loading: false,
        analog_error: None,
        device_error: None,
        error: None,
        page: Page::Power,
        layer: 0,
        button: 0,
        analog_scroll: 0,
        analog_selected: false,
        analog_has_key: false,
        analog_asked: None,
        analog_owner: None,
        analog_reveal: false,
        analog_revision: 0,
        kbd_key: Key::ALL
            .iter()
            .position(|k| k.name == "capslock")
            .unwrap_or(0),
        separate_xy: false,
        lift: LiftMemory::default(),
        diagnostics: None,
        remove_asked: None,
        saved: false,
        outside: false,
    };
    p.select_first();
    p
}

/// Starts the worker of the device `id` (of `key`), which takes its jobs
/// from `rx`; a `camera` is read and written through its video interface.
/// It talks to that device only: once it leaves, its reads and writes
/// fail, even if another unit takes its key.
#[allow(clippy::too_many_arguments)]
fn spawn_device_worker(
    rx: Receiver<(Gen, Job)>,
    hwnd: HWND,
    done: &DoneQueue,
    key: DevKey,
    id: DevId,
    category: Option<Category>,
    camera: bool,
    stop: Arc<AtomicBool>,
) {
    // Every job runs under the link generation it was made under, and the
    // device refuses it under another: a write never goes to a unit the
    // device gained since (a cable plugged in beside the dongle may be
    // another mouse). See the module `devices`' "Link generations".
    let write = move |gen: Gen, w: &mut Write| {
        let b = Bound { id, gen };
        if camera {
            devices::with_camera(b, None, category, |s| {
                model::camera::write_change(s, &w.change)
            })
            .map(|()| None)
        } else {
            devices::with_device(b, None, category, |s| io::write_pending(s, w))
        }
    };
    let stopped = {
        let stop = stop.clone();
        move || stop.load(Ordering::Relaxed)
    };
    spawn_worker(rx, hwnd, id, done.clone(), move |(gen, job), worker| {
        let b = Bound { id, gen };
        let done = match job {
            // Nothing would show it: leave the device alone.
            Job::Load | Job::Keys { .. } | Job::Analog { .. } | Job::Diagnostics(_)
                if stop.load(Ordering::Relaxed) =>
            {
                return None
            }
            // Stops between the camera's controls once the pane goes.
            Job::Load if camera => Done::Loaded(
                key,
                devices::with_camera(b, Some(&stopped), category, |s| {
                    model::camera::load_view(s, &stopped)
                })
                .map(Box::new),
                None,
            ),
            // Stops between the device's settings once the pane goes.
            Job::Load => {
                // Taken with the device held, before its first request:
                // whatever changes the tray's snapshot from here on may be
                // newer than what this reads.
                let mut at = None;
                let read = devices::with_device(b, Some(&stopped), category, |s| {
                    at = devices::stamp(id);
                    io::load_until(s, &stop)
                });
                Done::Loaded(key, read.map(Box::new), at)
            }
            // Stopped part way when the pane goes. Writes sent meanwhile run
            // between its holds of the device, and the keys they change are
            // patched in (one already read would be stale); other jobs wait
            // for it.
            Job::Keys {
                profile,
                present,
                layers,
            } => io::read_keys(
                (key, b),
                category,
                profile,
                &present,
                layers,
                &stop,
                |map| {
                    while let Ok((wgen, job)) = worker.jobs.try_recv() {
                        let Job::Write(mut w, _accepted) = job else {
                            worker.later.push_back((wgen, job));
                            continue;
                        };
                        let r = write(wgen, &mut w);
                        // Into the keys read only when of their generation.
                        if let (Ok(_), Change::Key(k), true) = (&r, &w.change, wgen == gen) {
                            k.patch(map, profile);
                        }
                        worker.post(wgen, Done::Written(key, w, r));
                    }
                },
            )
            .map(|r| Done::Keys(key, profile, r))?,
            // As the keys: writes sent meanwhile run between its holds.
            Job::Analog {
                profile,
                present,
                per_hold,
            } => io::read_analog(
                (key, b),
                category,
                profile,
                &present,
                per_hold,
                &stop,
                |map| {
                    while let Ok((wgen, job)) = worker.jobs.try_recv() {
                        let Job::Write(mut w, _accepted) = job else {
                            worker.later.push_back((wgen, job));
                            continue;
                        };
                        let r = write(wgen, &mut w);
                        if let (Ok(_), Change::Analog(e), true) = (&r, &w.change, wgen == gen) {
                            e.patch(map, profile);
                        }
                        worker.post(wgen, Done::Written(key, w, r));
                    }
                },
            )
            .map(|r| Done::Analog(key, profile, r))?,
            Job::Write(mut w, _accepted) => {
                let r = write(gen, &mut w);
                Done::Written(key, w, r)
            }
            // Not started once rztray closes (nor, above, once the pane went).
            Job::Diagnostics(_) if devices::closing() => return None,
            // Read under the job's generation, then written here if that is
            // still the device's; the window only shows how it went.
            //
            // Once started, the report runs to its end: there is no stop
            // between its requests. Accepted trade-off: a report already
            // running when the user exits or closes the settings window
            // finishes its device reads, and a setting change queued behind
            // it on this device may then miss the drain (3 s on Exit and
            // WM_CLOSE, 1 s at session end) and not be sent. The drain stays
            // bounded, so shutdown is never delayed beyond those limits.
            Job::Diagnostics(path) => Done::Diagnostics(
                key,
                sections::diagnostics::save_on_worker(b, category, &path),
            ),
        };
        Some((gen, done))
    });
}

/// Opens the window (or brings it forward); a window that opens checks
/// for updates if a check is due.
pub fn open() {
    open_on(None);
}

/// As [`open`]. A window that opens does so on the device `first` while
/// it is connected: that one is read, not the first in the list.
fn open_on(first: Option<DevKey>) {
    if focus() {
        return;
    }
    if open_window(true, first) {
        crate::update::check(false);
    }
}

/// Whether the connected device `key` has `page`, as its pane will say
/// ([`Pane::pages`]).
fn has_page(key: DevKey, page: Page) -> bool {
    devices::views().iter().any(|v| {
        v.key == key
            && v.in_window()
            && v.info
                .is_some_and(|i| super::pages::pages(i).contains(&page))
    })
}

/// Opens the window on the app's settings page, where the update check
/// is (the tray menu's "rztray X.Y.Z is available").
pub fn open_update() {
    open();
    with(|s| open_page(s, Page::App));
    invalidate();
}

/// Opens the window on the device `key` (its row in the tray's menu): on
/// its first page, or as it was left when it is the selected one already;
/// as [`open`] when the device left. `id` is the unit the row was for:
/// another unit that took its key since (the menu was open meanwhile) is
/// not that device.
pub fn open_device(key: DevKey, id: DevId) {
    open_on((devices::key_of(id) == Some(key)).then_some(key));
    with(|s| {
        if s.selected == Some(key) || !s.panes.iter().any(|p| p.key == key && p.dev.id == id) {
            return;
        }
        s.selected = Some(key);
        let first = s.pane().and_then(|p| p.pages().first().copied());
        open_page(s, first.unwrap_or(Page::Power));
        s.side_scroll = side::reveal_selected(s, bottom());
    });
    invalidate();
}

/// Opens the window on the page with the DPI stages of the device `key`
/// (the flyout's "+"); as [`open`] when the device left or has no such page.
pub fn open_dpi(key: DevKey) {
    let page = super::pages::page_of(rzproto::CapKind::Dpi);
    open_on(Some(key).filter(|&k| page.is_some_and(|p| has_page(k, p))));
    with(|s| {
        let Some(page) = page else {
            return;
        };
        if !s
            .panes
            .iter()
            .any(|p| p.key == key && p.pages().contains(&page))
        {
            return;
        }
        if s.selected != Some(key) {
            s.selected = Some(key);
            s.side_scroll = side::reveal_selected(s, bottom());
        }
        open_page(s, page);
    });
    invalidate();
}

/// The update check started, answered or was turned on or off.
pub fn update_changed() {
    let shown = crate::update::status();
    if with(|s| std::mem::replace(&mut s.update, shown.clone()) != shown) == Some(true) {
        invalidate();
    }
}

/// Creates the window and reads the device it opens on: `first` while
/// it is connected, else the first in the list. `show` false keeps it
/// hidden (the demo's screenshots). False when the window could not be
/// created: said in a message box, but for a hidden window, whose caller
/// reports it.
fn open_window(show: bool, first: Option<DevKey>) -> bool {
    {
        let class = wide(CLASS_NAME);
        let instance = win::module();
        win::register::<SettingsProc>(&class, instance, CS_HREDRAW | CS_VREDRAW, None);

        // Size for the monitor under the cursor, centred in its work area.
        let pt = win::cursor_pos();
        let monitor = win::monitor_at(pt);
        let (info, _) = win::monitor_info(monitor);
        let (dpi, _, _) = win::monitor_dpi(monitor);
        let style = WINDOW_STYLE;
        let mut r: RECT = rect(0, 0, gfx::scale(WIDTH, dpi), gfx::scale(HEIGHT, dpi)).into();
        win::adjust_rect(&mut r, style, WS_EX_APPWINDOW, dpi);
        let (mut w, mut h) = (r.right - r.left, r.bottom - r.top);
        let work = info.rcWork;
        let (x, y) = if work.right > work.left {
            // Never larger than the work area (high scaling on a small
            // display); WM_GETMINMAXINFO lets the window be that small.
            w = w.min(work.right - work.left);
            h = h.min(work.bottom - work.top);
            (
                work.left + ((work.right - work.left - w) / 2).max(0),
                work.top + ((work.bottom - work.top - h) / 2).max(0),
            )
        } else {
            (CW_USEDEFAULT, CW_USEDEFAULT)
        };

        let title = wide(ui::app_name());
        let hwnd = win::create(
            WS_EX_APPWINDOW,
            &class,
            &title,
            style,
            x,
            y,
            w,
            h,
            HWND::NONE,
            instance,
        );
        if hwnd.is_null() {
            if show {
                platform::warn(Window::NONE, t().cannot_open_window);
            }
            return false;
        }

        let icons = make_icons(gfx::window_dpi(hwnd));
        show_icons(hwnd, icons);
        ICONS.with(|i| i.set(icons));

        let theme = platform::theme();
        let mut state = State {
            hwnd: Window::from_window(hwnd),
            theme,
            done: DoneQueue::default(),
            autostart: platform::autostart_enabled(),
            language: ui::language_choice(),
            icon_shows: ui::icon_choice(),
            update: crate::update::status(),
            panes: Vec::new(),
            listed: false,
            selected: first,
            error: None,
            capture: None,
            hover: None,
            pointer_x: None,
            pressed: None,
            dragging: None,
            bar_drag: None,
            tracking_mouse: false,
            analog_question_press: false,
            targets: Vec::new(),
            fields: Vec::new(),
            edit: None,
            scroll: 0,
            page_end: 0,
            side_scroll: 0,
            custom_colors: [rgb(0xff, 0xff, 0xff); 16],
            battery_range: crate::model::battery::Range::default(),
            kept: Kept::default(),
        };
        // The device it opens on is read now, on its worker; the others
        // when they are shown.
        sync_panes(&mut state);
        STATE.with(|s| *s.borrow_mut() = Some(state));
        OPEN.store(true, Ordering::Release);
        apply_theme(hwnd, theme);
        if show {
            win::show(hwnd, SW_SHOW);
            win::foreground(hwnd);
        }
    }
    true
}

/// A worker's end of its channel, and where its results go.
struct Worker<J> {
    jobs: Receiver<J>,
    /// The device its results are for.
    id: DevId,
    /// Jobs taken early (a key read looks for writes) and left for after
    /// the one running, in order.
    later: VecDeque<J>,
    queue: DoneQueue,
    target: Option<win::PostTarget>,
}

impl<J> Worker<J> {
    fn next(&mut self) -> Option<J> {
        self.later.pop_front().or_else(|| self.jobs.recv().ok())
    }

    /// Hands a result of a job made under `gen` to the window.
    fn post(&self, gen: Gen, d: Done) {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back((self.id, gen, d));
        if let Some(target) = self.target {
            win::post(target, WM_JOB_DONE, 0, 0);
        }
    }
}

/// Runs `jobs` on a thread of its own until its device's pane goes (its end
/// of the channel closes only then). Results go in `queue` and the window
/// is only nudged, so no pointer travels in a message and nothing leaks if
/// the window is gone. `run` returns `None` for a job it skips; it may also
/// take later jobs early through the [`Worker`].
fn spawn_worker<J: Send + 'static>(
    jobs: Receiver<J>,
    hwnd: HWND,
    id: DevId,
    queue: DoneQueue,
    run: impl Fn(J, &mut Worker<J>) -> Option<(Gen, Done)> + Send + 'static,
) {
    let target = hwnd.post_target();
    let refresh_tray = tray::refresh_request();
    std::thread::spawn(move || {
        let mut worker = Worker {
            jobs,
            id,
            later: VecDeque::new(),
            queue,
            target,
        };
        while let Some(job) = worker.next() {
            if let Some((gen, d)) = run(job, &mut worker) {
                worker.post(gen, d);
            }
        }
        // The window is gone and drains no more. A write it never saw
        // finish (DPI, polling, brightness, game mode) would leave the tray
        // showing the old value. Any worker may see another's too: a second
        // refresh is harmless.
        let missed = worker
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|(id, _, d)| matches!(d, Done::Written(_, w, _) if w.change.in_snapshot(devices::view(*id).and_then(|v| v.info))));
        if missed {
            refresh_tray();
        }
    });
}

/// Dark or light title bar, coloured like the window on Windows 11.
fn apply_theme(hwnd: HWND, theme: Theme) {
    let c = colors(theme);
    win::attribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        theme.dark as u32,
    );
    win::attribute(hwnd, DWMWA_CAPTION_COLOR as u32, c.window.0);
    win::attribute(hwnd, DWMWA_TEXT_COLOR as u32, c.text.0);
}

/// The title bar and taskbar icons, sized for `dpi`: the exe's own icon
/// (res/rztray.ico), else the same mark drawn here.
fn make_icons(dpi: u32) -> [HICON; 2] {
    let pink = rgb(0xdb, 0x27, 0x77);
    let white = rgb(0xff, 0xff, 0xff);
    let icon = |metric| {
        let size = win::dpi_metrics(metric, dpi);
        // Resource 1 (res/winres.rs); not shared, so DestroyIcon frees it.
        let loaded = win::load_icon_resource(win::module(), size);
        if loaded.is_null() {
            tray::badge("rz", pink, white, size)
        } else {
            loaded
        }
    };
    [icon(SM_CXSMICON), icon(SM_CXICON)]
}

fn show_icons(hwnd: HWND, icons: [HICON; 2]) {
    win::set_icon(hwnd, true, icons[0]);
    win::set_icon(hwnd, false, icons[1]);
}

/// The window moved to a monitor with another DPI: icons drawn for it.
fn dpi_icons(hwnd: HWND, dpi: u32) {
    let icons = make_icons(dpi);
    match with(|_| ICONS.with(|i| i.replace(icons))) {
        Some(old) => {
            show_icons(hwnd, icons);
            for icon in old {
                win::destroy_icon(icon);
            }
        }
        None => {
            for icon in icons {
                win::destroy_icon(icon);
            }
        }
    }
}

/// Start with Windows may have changed (here, in the tray menu, or in
/// another program while the window was in the background): read it again.
pub fn autostart_changed() {
    let on = platform::autostart_enabled();
    if with(|s| std::mem::replace(&mut s.autostart, on) != on) == Some(true) {
        invalidate();
    }
}

/// Closes the window, keeping a number or keys still being typed.
fn close(hwnd: HWND) {
    end_edit(true);
    win::destroy(hwnd);
}

/// Closes the window if it is open (rztray exits): what is being typed
/// is kept, the writes already sent still run, the reads stop.
pub fn close_window() {
    if let Some(hwnd) = with(|s| s.hwnd.raw()) {
        close(hwnd);
    }
}

// ---- changes ----------------------------------------------------------------------

/// Applies a change to the open device's view and queues it for the
/// device. Leaving driver mode is not undone: it would hand the device
/// back to a program that is not there.
pub(super) fn commit(change: Change) {
    with(|s| {
        if stale(s) {
            return;
        }
        let Some(p) = s.pane_mut() else { return };
        let Some(view) = p.view.as_mut() else { return };
        if let Change::Sensor(SensorEdit::Tracking(t)) = &change {
            p.lift.remember(t);
        }
        let w = if change.undoable() {
            p.history.apply(view, change)
        } else {
            apply_once(view, change)
        };
        if let Some(w) = w {
            p.error = None;
            p.device_error = None;
            send(p, w);
        }
    });
    invalidate();
}

fn send(p: &mut Pane, w: Write) {
    let key = w.change.kind() == CapKind::Keys;
    // rztray is exiting: no new writes.
    let Some(accepted) = devices::accept_write() else {
        return;
    };
    // Under the pane's generation, which its view was read under.
    if p.submit(Job::Write(w, accepted)) {
        p.pending += 1;
        p.key_writes += key as usize;
    }
}

/// Reads the device again (without its keys: [`want_keys`] fetches them
/// once the read is in): see [`Pane::load`].
fn load(p: &mut Pane) {
    p.load();
}

/// Reads the selected device when it is shown without a view: the first
/// time (nothing is read from a device before, and its worker starts
/// here), and a camera or a device never read after its links changed. A
/// load that failed waits for Try again.
fn want_view(s: &mut State) {
    let hwnd = s.hwnd.raw();
    let done = s.done.clone();
    let Some(p) = s.pane_mut() else { return };
    if p.view.is_some() || p.load_error.is_some() {
        return;
    }
    if let Some(rx) = p.idle.take() {
        let (id, camera) = (p.dev.id, p.dev.is_camera());
        let (category, stop) = (p.dev.category(), p.stop.clone());
        spawn_device_worker(rx, hwnd, &done, p.key, id, category, camera, stop);
    }
    load(p);
}

/// Reads the keys if the Keys page is open and they are not there yet.
fn want_keys(p: &mut Pane) {
    if p.page != Page::Keys || p.keys_loading || p.loading {
        return;
    }
    let Some(v) = p.view.as_ref().filter(|v| !v.keys.read()) else {
        return;
    };
    // Which keys exist depends on the layout: unknown, nothing is read.
    let Some(layout) = v.identity.layout else {
        return;
    };
    let job = Job::Keys {
        profile: v.keys.profile,
        present: present_keys(v.info, v.identity.edition, layout),
        layers: v.keys.layers,
    };
    if p.submit(job) {
        p.keys_loading = true;
        p.keys_error = None;
    }
}

fn undo(redo: bool) {
    with(|s| {
        if stale(s) {
            return;
        }
        let Some(p) = s.pane_mut() else { return };
        let Some(view) = p.view.as_mut() else { return };
        let w = if redo {
            p.history.redo(view)
        } else {
            p.history.undo(view)
        };
        if let Some(w) = w {
            // Undoing "Separate X and Y" off brings back a Y of its own; show it.
            if let Some(t) = &view.dpi.stages {
                p.separate_xy |= dpi_model::xy_differ(t);
            }
            p.error = None;
            p.device_error = None;
            send(p, w);
        }
    });
    invalidate();
}

/// Reads the open device again ([`Pane::refresh`]). The tray then reads
/// the device as well.
fn reload() {
    with(|s| {
        if let Some(p) = s.pane_mut() {
            p.refresh();
        }
    });
    invalidate();
}

/// A worker's result for device `id`, of a job made under link
/// generation `gen`. One of another generation than the pane's and the
/// device's is dropped (see [`Pane::load_done`]): it may be another
/// unit's, and the pane reads the device again.
fn job_done(id: DevId, gen: Gen, done: Done) {
    // The device the tray should read again.
    let mut snapshot = None;
    // What a read that was taken says of what the tray shows.
    let mut loaded = None;
    let now = devices::gen_of(id);
    with(|s| match done {
        Done::Written(key, w, result) => {
            let Some(p) = s.pane_of(key, id) else { return };
            p.pending = p.pending.saturating_sub(1);
            if w.change.kind() == CapKind::Keys {
                p.key_writes = p.key_writes.saturating_sub(1);
            }
            // Refused for its generation, or written before the links
            // changed: the view it was for is gone, and the read after the
            // change shows what the device holds.
            if !p.current(gen, now) {
                return;
            }
            if p.written(&w, result) {
                snapshot = Some(key);
            }
            // A key read dropped for coming before key writes: read again.
            if p.key_writes == 0 {
                want_keys(p);
            }
            if p.pending == 0 {
                sections::analog::want(p);
            }
        }
        Done::Loaded(key, result, at) => {
            let Some(p) = s.pane_of(key, id) else { return };
            if p.load_done(gen, now, result) {
                if std::mem::take(&mut p.refreshed) {
                    // Refresh is for all the window shows: the battery
                    // too, which only the tray reads.
                    snapshot = Some(key);
                } else {
                    loaded = Some((at, p.view.as_ref().and_then(QuickRead::of)));
                }
            }
            // The Keys page of a new view, or of an old one whose keys
            // were never read, reads them now: never stuck on "Reading".
            want_keys(p);
            sections::analog::want(p);
        }
        Done::Keys(key, profile, result) => {
            let Some(p) = s.pane_of(key, id) else { return };
            p.keys_loading = false;
            if !p.current(gen, now) {
                return;
            }
            match result {
                // Read before key writes still queued (an undo while the
                // keys were not shown): stale. Read again after them.
                Ok(_) if p.key_writes > 0 => {}
                Ok(map) => {
                    if let Some(v) = p.view.as_mut().filter(|v| v.keys.profile == profile) {
                        v.keys.map = Some(map);
                    }
                    // Read for another profile: read this one's.
                    want_keys(p);
                }
                Err(e) => p.keys_error = Some(e),
            }
        }
        Done::Analog(key, profile, result) => {
            if let Some(p) = s.pane_of(key, id) {
                if p.current(gen, now) {
                    sections::analog::done(p, profile, result);
                } else {
                    p.analog_loading = false;
                }
            }
        }
        Done::Diagnostics(key, saved) => {
            if let Some(p) = s.pane_of(key, id) {
                p.diagnostics_done(gen, now, saved);
            }
        }
    });
    // The tray takes what was just read, not a second read of it.
    if let Some((at, read)) = loaded {
        devices::settings_read(Bound { id, gen }, at, read);
    }
    if let Some(key) = snapshot {
        devices::refresh_key(key);
    }
    invalidate();
}

/// The workers finished something: handle everything they queued.
fn jobs_done() {
    let Some(done) = with(|s| {
        let mut q = s.done.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect::<Vec<_>>()
    }) else {
        return;
    };
    for (id, gen, d) in done {
        job_done(id, gen, d);
    }
}

/// What the selected button or key does out of the box; `None` for a
/// button rztray does not know the default of.
fn home_action(s: &State) -> Option<Action> {
    let p = s.pane()?;
    if p.page == Page::Keys {
        return model::keys::home(p.kbd_key);
    }
    let b = p.button_id()?;
    BUTTONS.contains(&b).then(|| editor::default_action(b))
}

pub(super) fn set_button(action: Action) {
    enum Target {
        Key(KeyEdit),
        Button(Window, ButtonEdit, Option<editor::ClickWarning>),
    }
    let Some(target) = with(|s| {
        if stale(s) {
            return None;
        }
        let hwnd = s.hwnd;
        let p = s.pane()?;
        let v = p.view.as_ref()?;
        let layer = LAYERS[p.layer.min(1)];
        if p.page == Page::Keys {
            return Some(Target::Key(KeyEdit {
                profile: v.keys.profile,
                layer,
                index: p.kbd_key,
                action,
            }));
        }
        let button = p.button_id()?;
        // The Hypershift layer only works while its button is held, and a
        // controller's buttons never clicked.
        let warning = (p.layer == 0 && p.category() != Some(Category::Controller))
            .then(|| {
                let (normal, index) = v.buttons.click_list(p.button);
                editor::click_warning(&normal, index, &action)
            })
            .flatten();
        Some(Target::Button(
            hwnd,
            ButtonEdit {
                layer,
                button,
                action,
            },
            warning,
        ))
    })
    .flatten() else {
        return;
    };
    let (hwnd, edit, warning) = match target {
        Target::Key(k) => {
            commit(k.into());
            return;
        }
        Target::Button(hwnd, edit, warning) => (hwnd, edit, warning),
    };
    if let Some(warning) = warning {
        let warning = match warning {
            editor::ClickWarning::NoClick => t().warn_no_click,
            editor::ClickWarning::LeftButton => t().warn_left_button,
        };
        let text = format!("{warning}\n\n{}", t().change_anyway);
        if !platform::confirm(hwnd, &text) {
            return;
        }
    }
    commit(edit.into());
}

/// What a number becomes: a change, or a new action for the selected button
/// (which goes through the left-button check).
enum ButtonOrChange {
    Change(Change),
    Button(Action),
}

/// Sets a number from a slider or a field.
fn set_value(value: Value, n: i32) {
    if let Value::Analog(a) = value {
        sections::analog::set(a, n);
        return;
    }
    let result = with(|s| {
        if value == Value::Combo || stale(s) {
            return None;
        }
        let range = scale_of(value, s);
        let p = s.pane()?;
        let v = p.view.as_ref();
        // A camera takes any value in its range, put on its steps.
        if let Value::Camera(c) = value {
            let cv = v?.camera.get(c)?;
            if !(range.min..=range.max).contains(&n) {
                return Some(Err(i18n::enter_camera_value(range.min, range.max)));
            }
            let e = v?
                .camera
                .set(c, rzproto::cap::camera::Setting::Manual(cv.snap(n)))?;
            return Some(Ok(ButtonOrChange::Change(e.into())));
        }
        let dpi = matches!(value, Value::DpiX | Value::DpiY | Value::Clutch);
        // Fields take any DPI the device takes, sliders snap to steps.
        let typed_range = if dpi {
            let l = dpi_limits(v);
            (l.min as i32, l.max as i32)
        } else {
            (range.min, range.max)
        };
        let fits = (typed_range.0..=typed_range.1).contains(&n)
            && (!dpi || dpi_limits(v).allows(n as u16));
        if !fits {
            // A DPI the device takes only in steps: say which.
            let l = dpi_limits(v);
            if dpi && l.step > 1 {
                return Some(Err(i18n::enter_dpi_steps(l.min, l.max, l.step)));
            }
            let what = match value {
                Value::DpiX | Value::DpiY | Value::Clutch => Quantity::Dpi,
                Value::Lift => Quantity::LiftOff,
                Value::Land => Quantity::Landing,
                Value::Angle => Quantity::Angle,
                Value::Sleep | Value::Dim => Quantity::Minutes,
                Value::LowBattery | Value::Brightness(_) | Value::ChargeLimit => Quantity::Percent,
                Value::Rate => Quantity::Rate,
                Value::Combo => Quantity::Keys,
                Value::FanRpm => Quantity::Rpm,
                Value::Analog(_) => return None,
                Value::Acc(a) => sections::accessory::quantity(a),
                Value::Controller(_) => Quantity::Percent,
                Value::Camera(_) => return None,
                Value::Audio(a) => {
                    let what = sections::audio::quantity(a);
                    return Some(Err(i18n::audio_enter_range(
                        what,
                        typed_range.0,
                        typed_range.1,
                    )));
                }
            };
            return Some(Err(i18n::enter_range(what, typed_range.0, typed_range.1)));
        }
        if value == Value::Rate {
            let action = match selected(s)?.clone() {
                Action::MouseTurbo { button, .. } => Action::MouseTurbo {
                    button,
                    rate: n as u16,
                },
                Action::KeyTurbo {
                    modifiers, usage, ..
                } => Action::KeyTurbo {
                    modifiers,
                    usage,
                    rate: n as u16,
                },
                _ => return None,
            };
            return Some(Ok(ButtonOrChange::Button(action)));
        }
        if value == Value::Clutch {
            // The field edits X; a Y of its own stays.
            let (x, y) = match selected(s) {
                Some(Action::Dpi(DpiAction::Clutch { x, y })) => {
                    dpi_model::clutch_x(*x, *y, n as u16)
                }
                _ => (n as u16, n as u16),
            };
            return Some(Ok(ButtonOrChange::Button(Action::Dpi(DpiAction::Clutch {
                x,
                y,
            }))));
        }
        let v = v?;
        let change: Change = match value {
            Value::DpiX | Value::DpiY => {
                let mut t = v.dpi.stages.clone()?;
                let i = dpi_model::active_index(&t);
                let d = t.stages.get_mut(i)?;
                if value == Value::DpiX {
                    d.x = n as u16;
                    if !p.separate_xy {
                        d.y = n as u16;
                    }
                } else {
                    d.y = n as u16;
                }
                DpiEdit::Stages(t).into()
            }
            Value::Lift => SensorEdit::Tracking(Tracking::Asymmetric {
                lift_off: n as u8,
                landing: landing_below(n as u8, value_of(Value::Land, s) as u8),
            })
            .into(),
            Value::Land => {
                let lift = value_of(Value::Lift, s) as u8;
                SensorEdit::Tracking(Tracking::Asymmetric {
                    lift_off: lift,
                    landing: landing_below(lift, n as u8),
                })
                .into()
            }
            Value::Angle => SensorEdit::Rotation(Rotation {
                enabled: true,
                degrees: n as i8,
            })
            .into(),
            Value::Sleep => PowerEdit::Sleep(Some(v.power.sleep_spec?.value(n))).into(),
            Value::Dim => PowerEdit::Dim(Some(n as u16)).into(),
            Value::LowBattery => PowerEdit::LowBattery(n as u8).into(),
            Value::Brightness(region) => LightingEdit::Brightness {
                region,
                percent: n as u8,
            }
            .into(),
            // Typed speeds go to the nearest step.
            Value::FanRpm => {
                let rpm = v.thermal.round_rpm(n)?;
                v.thermal
                    .set_control(rzproto::cap::thermal::FanControl::Manual(rpm))?
                    .into()
            }
            Value::ChargeLimit => LaptopEdit::ChargeLimit(rzproto::cap::laptop::ChargeLimit {
                enabled: true,
                percent: n as u8,
            })
            .into(),
            Value::Acc(a) => v.accessory.edit(a, n)?.into(),
            Value::Controller(k) => v.controller.edit(k, n)?.into(),
            Value::Audio(a) => sections::audio::change(a, n, v)?,
            _ => return None,
        };
        Some(Ok(ButtonOrChange::Change(change)))
    })
    .flatten();
    match result {
        Some(Ok(ButtonOrChange::Change(c))) => commit(c),
        Some(Ok(ButtonOrChange::Button(a))) => set_button(a),
        Some(Err(e)) => {
            with(|s| *s.error_mut() = Some(e));
            invalidate();
        }
        None => {}
    }
}

// ---- clicks -----------------------------------------------------------------------

/// What a section's click handler needs: the open device as it is now.
fn ctx(s: &State) -> Option<Ctx> {
    let p = s.pane()?;
    Some(Ctx {
        view: p.view.clone()?,
        page: p.page,
        separate_xy: p.separate_xy,
        lift: p.lift,
        action: selected(s).cloned(),
        home: home_action(s),
    })
}

/// Opens the page of the open device; reads its keys when it is Keys.
fn open_page(s: &mut State, page: Page) {
    s.scroll = 0;
    s.capture = None;
    s.unask();
    if let Some(p) = s.pane_mut() {
        p.page = page;
        want_keys(p);
        sections::analog::want(p);
    }
    want_view(s);
}

fn click(hit: Hit) {
    let device = with(|s| s.target()).flatten();
    acting_for(device, || click_for(hit));
}

fn click_for(hit: Hit) {
    // Everything here reads the state, then acts with no borrow held: the
    // actions may open message boxes or menus that run their own loops.
    let select = |f: &dyn Fn(&mut State)| {
        with(|s| f(s));
        invalidate();
    };
    // A stage's tile asked whether to remove it: any click but one on a
    // cross takes that back.
    let Some((hit, cancelled, relayout)) = with(|s| s.prepare_click(hit)) else {
        return;
    };
    if cancelled {
        invalidate();
    }
    if relayout {
        // Preserve the old hit; only its rectangle comes from the new paint.
        if let Some(hwnd) = with(|s| s.hwnd) {
            win::update(hwnd.raw());
        }
    }
    match hit {
        Hit::Nav(i) => select(&|s| open_page(s, Page::ALL[i])),
        Hit::Device(d) => select(&|s| {
            let Some(key) = s.panes.get(d).map(|p| p.key) else {
                return;
            };
            // Another device opens on its first page.
            if s.selected != Some(key) {
                s.selected = Some(key);
                let first = s.pane().and_then(|p| p.pages().first().copied());
                open_page(s, first.unwrap_or(Page::App));
                // Its card grew and its pages took room from the cards.
                s.side_scroll = side::reveal_selected(s, bottom());
            }
        }),
        Hit::Undo => undo(false),
        Hit::Redo => undo(true),
        Hit::Refresh => reload(),
        Hit::Layer(i) => select(&|s| {
            if let Some(p) = s.pane_mut() {
                p.layer = i;
            }
            s.capture = None;
        }),
        Hit::Key(i) => select(&|s| {
            if let Some(p) = s.pane_mut() {
                p.kbd_key = i;
                if p.page == Page::Analog {
                    p.analog_has_key = true;
                    p.analog_selected = true;
                }
            }
            s.capture = None;
        }),
        Hit::Button(i) => select(&|s| {
            if let Some(p) = s.pane_mut() {
                p.button = i;
            }
            s.capture = None;
        }),
        Hit::Capture => {
            select(&|s| {
                if s.capture.is_none() {
                    let kind = selected(s).and_then(|a| editor::split(a).0);
                    s.capture = Some(if kind == Some(editor::KEY_TURBO) {
                        editor::KEY_TURBO
                    } else {
                        editor::KEY
                    });
                }
            });
            start_capture();
        }
        Hit::Autostart => {
            let on = !platform::autostart_enabled();
            let set = platform::set_autostart(on);
            with(|s| *s.error_mut() = set.err().map(|e| i18n::autostart_failed(&e)));
            autostart_changed();
            invalidate();
        }
        Hit::Language(i) => {
            let choice = Choice::ALL[i];
            ui::apply_language(choice);
            let saved = ui::save_language(choice);
            with(|s| {
                s.language = choice;
                // An old message would stay in the old language.
                s.error = None;
                for p in &mut s.panes {
                    p.error = None;
                    p.device_error = None;
                }
                *s.error_mut() = saved.err().map(|e| i18n::language_failed(&e));
            });
            tray::language_changed();
            invalidate();
        }
        Hit::IconShows => {
            let Some(current) = with(|s| s.icon_shows) else {
                return;
            };
            let views = devices::views();
            let choices = devices::icon_choices(&views, current);
            let labels: Vec<String> = choices.iter().map(|c| c.label()).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            // Before anything is picked: the device the icon shows.
            let shown = current.resolved(&views);
            let checked = choices.iter().position(|c| *c == shown);
            let picked = menu(Hit::IconShows, &labels, checked);
            let Some(choice) = picked.and_then(|i| choices.get(i).copied()) else {
                return;
            };
            let saved = ui::save_icon_choice(choice);
            with(|s| {
                s.icon_shows = choice;
                *s.error_mut() = saved.err().map(|e| i18n::icon_choice_failed(&e));
            });
            tray::icon_choice_changed(choice);
            invalidate();
        }
        Hit::Field(value) => begin_edit(value),
        // Looked at, not clicked.
        Hit::BatteryChart => {}
        Hit::BatteryRange(i) => select(&|s| {
            if let Some(range) = crate::model::battery::Range::ALL.get(i) {
                s.battery_range = *range;
            }
        }),
        Hit::SaveDiagnostics => sections::diagnostics::save(),
        Hit::RemoveApp => sections::app::remove_clicked(),
        Hit::UpdateCheck => {
            let on = !crate::update::is_on();
            let saved = crate::update::turn_on(on);
            with(|s| *s.error_mut() = saved.err().map(|e| i18n::update_choice_failed(&e)));
            update_changed();
            if on {
                crate::update::check(false);
            }
            invalidate();
        }
        Hit::ReleaseNotes => {
            if let Some(v) = crate::update::release_notes(&crate::update::status()) {
                crate::update::open_release(v);
            }
        }
        Hit::CheckNow => crate::update::check(true),
        Hit::Install => {
            let owner = with(|s| s.hwnd).unwrap_or(crate::platform::Window::NONE);
            crate::update::install_clicked(owner);
        }
        _ => {}
    }
    // The pages' own controls: each hit belongs to one section.
    if let Some(Some(c)) = with(|s| ctx(s)) {
        sections::click(hit, &c);
    }
}

/// Shows a menu under the control `at`; returns the picked index.
pub(super) fn menu(at: Hit, items: &[&str], checked: Option<usize>) -> Option<usize> {
    let (hwnd, r, dpi) = with(|s| {
        let r = s.targets.iter().find(|(_, h)| *h == at).map(|(r, _)| *r)?;
        Some((s.hwnd, r, gfx::window_dpi(s.hwnd.raw())))
    })
    .flatten()?;
    let at = (gfx::scale(r.left, dpi), gfx::scale(r.bottom, dpi));
    platform::popup_menu(hwnd, at, items, checked)
}

// ---- text fields ------------------------------------------------------------------

struct EditProc;
impl win::WindowProc for EditProc {
    fn handle(hwnd: win::Hwnd, message: &win::Msg) -> LRESULT {
        edit_proc(hwnd, message)
    }
}
fn edit_proc(hwnd: HWND, message: &win::Msg) -> LRESULT {
    let (msg, wparam) = (message.id(), message.wparam());
    let parent = win::parent(hwnd);
    match msg {
        WM_KEYDOWN if wparam == VK_RETURN as usize || wparam == VK_TAB as usize => {
            parent.post(WM_EDIT_END, 1, hwnd.message_value() as LPARAM);
            return 0;
        }
        WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
            parent.post(WM_EDIT_END, 0, hwnd.message_value() as LPARAM);
            return 0;
        }
        // No beep for the keys handled above.
        WM_CHAR if matches!(wparam, 0x0d | 0x09 | 0x1b) => return 0,
        _ => {}
    }
    win::forward_subclass(message)
}

fn begin_edit(value: Value) {
    end_edit(true);
    let Some((hwnd, r, text, key_kind, c, dpi)) = with(|s| {
        let mut r = s
            .fields
            .iter()
            .find(|(_, id)| *id == value)
            .map(|(r, _)| *r)?;
        if r.top < CLIP_TOP {
            // Partly under the header: scroll it into view, so the box
            // never covers the header.
            let old = s.scroll;
            s.scroll = (old - (CLIP_TOP - r.top)).max(0);
            r.top += old - s.scroll;
            r.bottom += old - s.scroll;
        } else if r.bottom > bottom() {
            // Partly below the window: scroll it up into view.
            let old = s.scroll;
            s.scroll = (old + r.bottom - bottom() + 8).min(max_scroll(s.page_end));
            r.top -= s.scroll - old;
            r.bottom -= s.scroll - old;
        }
        let action = selected(s).cloned().unwrap_or(Action::Disabled);
        let key_kind = s.capture.or(key_kind_of(&action)).unwrap_or(editor::KEY);
        let text = if value == Value::Combo {
            // The current keys, if the button already is of this type.
            combo_of(&action)
                .filter(|_| key_kind_of(&action) == Some(key_kind))
                .unwrap_or_default()
        } else if let Value::Analog(_) = value {
            // Millimetres, as the field shows them.
            let mm = model::analog::to_mm(value_of(value, s).max(0) as u16);
            i18n::decimal(&rzproto::cap::analog::format_mm(mm))
        } else {
            value_of(value, s).to_string()
        };
        Some((
            s.hwnd.raw(),
            r,
            text,
            key_kind,
            colors(s.theme),
            gfx::window_dpi(s.hwnd.raw()),
        ))
    })
    .flatten() else {
        return;
    };
    {
        let px = |v: i32| gfx::scale(v, dpi);
        let font_px = px(13);
        let mut font = gfx::make_font(font_px, 13, 400, true);
        let mut brush = sysgdi::brush(c.control.0);
        let mut style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32;
        if value != Value::Combo {
            style |= ES_RIGHT as u32;
        }
        // Angles, keys, camera values (exposure, pan) and some audio
        // values may be negative.
        let signed = matches!(value, Value::Audio(a) if sections::audio::signed(a));
        // Millimetres have a decimal point.
        let plain = matches!(
            value,
            Value::Angle | Value::Combo | Value::Camera(_) | Value::Analog(_)
        );
        if !plain && !signed {
            style |= ES_NUMBER as u32;
        }
        let w = wide(&text);
        let height = font_px + px(6);
        let top = px(r.top) + (px(r.bottom - r.top) - height) / 2;
        let (edit, old) = win::create_edit::<EditProc>(
            &w,
            style,
            px(r.left + 8),
            top,
            px(r.right - r.left - 16),
            height,
            hwnd,
            win::module(),
            &font,
        );
        if edit.is_null() {
            font.delete_now();
            brush.delete_now();
            return;
        }

        with(|s| {
            s.edit = Some(Editing { value, key_kind });
            let device = s.target();
            EDIT.with(|e| {
                *e.borrow_mut() = Some(EditBox {
                    hwnd: edit,
                    value,
                    device,
                    key_kind,
                    initial: text,
                    brush,
                    font,
                    _subclass: old,
                })
            });
            // Typing keys ends waiting for a key press, or the hook would
            // take the typed letters. The key row stays open for the box.
            if value == Value::Combo {
                s.capture = None;
            }
        });
        win::edit_select_all(edit);
        win::focus(edit);
    }
    invalidate();
}

/// Whether `hwnd` (from a message's `lparam`) is the open text box.
fn is_edit(hwnd: LPARAM) -> bool {
    with(|_| {
        EDIT.with(|e| {
            e.borrow()
                .as_ref()
                .is_some_and(|e| e.hwnd.message_value() as LPARAM == hwnd)
        })
    }) == Some(true)
}

/// Closes the text box (applying what was typed) once the current message
/// is done. Ending it right away would destroy it while its own window
/// procedure may still be running (the wheel goes to the focused box first).
fn post_end_edit(hwnd: HWND) {
    if let Some(Some(edit)) = with(|_| EDIT.with(|e| e.borrow().as_ref().map(|e| e.hwnd))) {
        hwnd.post(WM_EDIT_END, 1, edit.message_value() as LPARAM);
    }
}

/// Closes the text box, applying what was typed when `commit` is set.
fn end_edit(commit: bool) {
    let Some(mut edit) = with(|s| {
        s.edit = None;
        EDIT.with(|e| e.borrow_mut().take())
    })
    .flatten() else {
        return;
    };
    let mut buf = [0u16; 64];
    let n = { win::window_text(edit.hwnd, &mut buf) } as usize;
    let text = String::from_utf16_lossy(&buf[..n]);
    {
        // Only take the focus back from the box itself: if the user went
        // to another app, setting it would pull this window forward again.
        if win::get_focus() == edit.hwnd {
            if let Some(hwnd) = with(|s| s.hwnd.raw()) {
                win::focus(hwnd);
            }
        }
        win::destroy(edit.hwnd);
        edit.font.delete_now();
        edit.brush.delete_now();
    }
    // Its device was unplugged and another is selected: nothing to apply.
    let commit = commit && with(|s| s.target() == edit.device) == Some(true);
    if commit {
        acting_for(edit.device, || apply_typed(&edit, &text));
    }
    invalidate();
}

/// Applies what was typed into the text box `edit`.
fn apply_typed(edit: &EditBox, text: &str) {
    if edit.value == Value::Combo {
        if !text.trim().is_empty() && text.trim() != edit.initial.trim() {
            set_typed_keys(edit.key_kind, text);
        }
    } else if let Value::Analog(_) = edit.value {
        if text.trim() != edit.initial.trim() && !text.trim().is_empty() {
            let scale = with(|s| scale_of(edit.value, s));
            match scale.and_then(|sc| model::analog::typed_mm(text, sc)) {
                Some(n) => set_value(edit.value, n),
                None => {
                    with(|s| *s.error_mut() = Some(i18n::not_a_number(text.trim())));
                }
            }
        }
    } else if text.trim() != edit.initial.trim() {
        if let Some(n) = with(|s| typed_number(s, text)).flatten() {
            set_value(edit.value, n);
        }
    }
}

// ---- painting ---------------------------------------------------------------------

fn paint(hwnd: HWND) {
    let views = devices::views();
    let painted = with(|s| {
        // The window opened before the first enumeration ended.
        if !s.listed && devices::enumerated() {
            sync_panes(s);
        }
        // A check or an install on its way may have expired meanwhile:
        // looked at again.
        let mut renewed = false;
        if matches!(
            s.update,
            crate::update::Shown::Checking | crate::update::Shown::Installing(_)
        ) {
            let now = crate::update::status();
            renewed = std::mem::replace(&mut s.update, now.clone()) != now;
        }
        // A resize may leave the page scrolled past its end.
        s.scroll = s.scroll.min(max_scroll(s.page_end));
        BACK.with(|back| {
            // A paint never begins inside another.
            let mut back = back.try_borrow_mut().ok()?;
            let mut moved = renewed;
            let whole = gfx::paint_buffered(hwnd, &mut back, |p, w, h| {
                moved |= draw_window(s, &views, p, w, h);
            });
            Some((whole, moved))
        })
    });
    match painted.flatten() {
        // Only a part was drawn, and the drawing put something where
        // the paint before had not, or showed something the paint before
        // had not known: the rest of the window no longer shows what it
        // would now. All of it, then.
        Some((false, true)) => {
            win::invalidate(hwnd, None);
        }
        Some(_) => {}
        None => {
            // Nothing to draw (closing, or the state is busy); still mark
            // the window drawn, or Windows sends WM_PAINT again and again.
            // The buffer then no longer holds what the window should
            // show: its next paint draws everything.
            win::validate(hwnd);
            BACK.with(|b| {
                if let Ok(mut b) = b.try_borrow_mut() {
                    if let Some(b) = b.as_mut() {
                        b.forget();
                    }
                }
            });
        }
    }
}

/// Draws the window, `w` by `h` 96-DPI units, and takes from the drawing
/// what the input needs: where the click targets and the fields are, and
/// where the page ends. True when any of them is not where the paint
/// before put it, or a page worked out anew what it shows
/// ([`Kept::renewed`]): a paint of a part is then not enough.
fn draw_window(s: &mut State, views: &[devices::View], p: &gfx::Painter, w: i32, h: i32) -> bool {
    // A resize or a device that left may leave the cards scrolled past
    // their end.
    s.side_scroll = s.side_scroll.clamp(0, side::layout(s, h).max_scroll);
    let mut ui = Ui {
        p,
        c: colors(s.theme),
        hover: s.hover,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    draw(&mut ui, s, views, w, h);
    // The Analog question can shorten the page since the previous paint.
    if sections::analog::finish_scroll(s, ui.page_end, &ui.targets, h) {
        ui.targets.clear();
        ui.fields.clear();
        ui.page_end = 0;
        draw(&mut ui, s, views, w, h);
    }
    let Ui {
        mut targets,
        fields,
        page_end,
        ..
    } = ui;
    // Later targets are drawn on top; hit-test them first.
    targets.reverse();
    let page_end = page_end + s.scroll;
    let moved = s.targets != targets || s.fields != fields || s.page_end != page_end;
    let moved = s.kept.renewed.take() || moved;
    s.targets = targets;
    s.fields = fields;
    s.page_end = page_end;
    moved
}

// ---- input ------------------------------------------------------------------------

/// How far a page that ends at `page_end` (unscrolled) can scroll.
fn max_scroll(page_end: i32) -> i32 {
    (page_end + 20 - bottom()).max(0)
}

/// The page's scroll bar as the last paint drew it.
fn page_bar(s: &State) -> Option<super::bar::Bar> {
    super::bar::bar(bottom(), max_scroll(s.page_end))
}

/// The page follows the scroll bar's thumb, held by `grab`, to `y`.
fn bar_to(y: i32, grab: i32) {
    with(|s| {
        if let Some(b) = page_bar(s) {
            s.scroll = b.drag_from(y, grab, s.scroll);
        }
    });
    invalidate();
}

/// Client coordinates from a mouse message, in 96-DPI units.
fn point(hwnd: HWND, lparam: LPARAM) -> (i32, i32) {
    let dpi = gfx::window_dpi(hwnd) as i32;
    let x = (lparam & 0xffff) as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
    (x * 96 / dpi, y * 96 / dpi)
}

fn hit_test(x: i32, y: i32) -> Option<Hit> {
    with(|s| {
        s.targets
            .iter()
            .find(|(r, _)| contains(r, x, y))
            .map(|(_, h)| *h)
    })
    .flatten()
}

/// What the cursor is over now: when it changed, repaints the controls
/// it left and reached ([`gfx::hover_damage`]), where the last paint put
/// them. Whatever else changed since that paint invalidated the whole
/// window already.
fn hover_at(hwnd: HWND, hit: Option<Hit>) {
    let dpi = gfx::window_dpi(hwnd);
    match with(|s| hover_to(s, hit, dpi)).flatten() {
        Some(None) => {
            win::invalidate(hwnd, None);
        }
        Some(Some(r)) => {
            let r: RECT = r.into();
            win::invalidate(hwnd, Some(&r));
        }
        None => {}
    }
}

/// The pointer is at `x` across the window, over `hit`. The Battery
/// card's chart says what is under it: moved along the chart, the chart
/// is drawn anew, where the last paint put it. A pointer that reached or
/// left the chart is `hover_at`'s.
fn pointer_at(hwnd: HWND, x: i32, hit: Option<Hit>) {
    let dpi = gfx::window_dpi(hwnd);
    let part = with(|s| {
        let moved = s.pointer_x.replace(x) != Some(x);
        let along = moved && hit == Some(Hit::BatteryChart) && s.hover == hit;
        let (r, _) = s.targets.iter().find(|(_, h)| along && Some(*h) == hit)?;
        Some(rect(
            gfx::scale(r.left, dpi),
            gfx::scale(r.top, dpi),
            gfx::scale(r.right, dpi) + 1,
            gfx::scale(r.bottom, dpi) + 1,
        ))
    })
    .flatten();
    if let Some(r) = part {
        let r: RECT = r.into();
        win::invalidate(hwnd, Some(&r));
    }
}

/// The pointer is over `hit` now. What that makes a window on a screen
/// of `dpi` draw anew, in device pixels: `None` when the pointer was
/// there already, `Some(None)` for all of the window.
fn hover_to(s: &mut State, hit: Option<Hit>, dpi: u32) -> Option<Option<gfx::Rect>> {
    let old = std::mem::replace(&mut s.hover, hit);
    // Off the tile that asked whether to remove its stage: the question
    // goes, and the tile is drawn without it.
    if s.pointer_unasks(hit) {
        return Some(None);
    }
    (old != hit).then(|| match gfx::hover_damage(&s.targets, old, hit) {
        gfx::Damage::All => None,
        gfx::Damage::Part(r) => {
            // A header button's tooltip shows outside its target.
            let tips = [old, hit]
                .into_iter()
                .flatten()
                .filter_map(super::tip_reach);
            let r = tips.fold(r, |r, tip| {
                rect(
                    r.left.min(tip.left),
                    r.top.min(tip.top),
                    r.right.max(tip.right),
                    r.bottom.max(tip.bottom),
                )
            });
            // The device pixels it touches.
            Some(rect(
                gfx::scale(r.left, dpi),
                gfx::scale(r.top, dpi),
                gfx::scale(r.right, dpi) + 1,
                gfx::scale(r.bottom, dpi) + 1,
            ))
        }
    })
}

/// The slider value at `x` while dragging.
fn drag_to(x: i32) {
    with(|s| {
        if let Some((_, drag)) = s.dragging.as_mut() {
            drag.move_to(x);
        }
    });
    invalidate();
}

/// Stops a slider drag without writing anything, or a drag of the page's
/// scroll bar where it is (the mouse capture was taken away, or the window
/// lost focus mid-drag). Returns whether one was going on.
fn cancel_drag(hwnd: HWND) -> bool {
    let dragging = with(|s| {
        s.pressed = None;
        let bar = s.bar_drag.take().is_some();
        s.dragging.take().is_some() || bar
    }) == Some(true);
    if dragging {
        win::invalidate(hwnd, None);
    }
    dragging
}

/// A mouse button went down over the window. `drag` (the left button)
/// grabs a slider or the page's scroll bar; the right button only clicks.
fn button_down(hwnd: HWND, lparam: LPARAM, drag: bool) {
    // Leaving the window must forget this press, even without a move first.
    track_leave(hwnd);
    let (x, y) = point(hwnd, lparam);
    let hit = hit_test(x, y);
    if hit == Some(Hit::Capture) {
        // From typing keys to pressing them: keep the key row open
        // for the same type once the text box is gone.
        with(|s| {
            if let Some(e) = s.edit.as_ref().filter(|e| e.value == Value::Combo) {
                s.capture = Some(e.key_kind);
            }
        });
    }
    let revision = with(|s| s.pane().map_or(0, |p| p.analog_revision)).unwrap_or(0);
    end_edit(true);
    if with(|s| s.question_opened_by_press(revision)) == Some(true) {
        win::invalidate(hwnd, None);
        return;
    }
    win::focus(hwnd);
    if drag
        && matches!(hit, Some(Hit::Slider(Value::Analog(_))))
        && with(|s| {
            s.pane().is_some_and(|p| {
                p.page == Page::Analog
                    && p.analog_asked.is_some()
                    && !sections::analog::owns(p, hit.unwrap())
            })
        }) == Some(true)
    {
        // Slider presses bypass click_for on release. Cancel before taking
        // the track and the real value, retaining the slider the user saw.
        click(hit.unwrap());
    }
    let cancel_capture = !matches!(
        hit,
        Some(Hit::Capture | Hit::Kind(_) | Hit::Field(Value::Combo))
    );
    let dragging = with(|s| {
        s.pressed = hit;
        if cancel_capture {
            s.capture = None;
        }
        if hit == Some(Hit::PageBar) && drag {
            // The thumb is held where it was pressed; pressed beside it,
            // it comes there first.
            let Some(b) = page_bar(s) else {
                return false;
            };
            let (grab, scroll) = b.press(y, s.scroll);
            s.scroll = scroll;
            s.bar_drag = Some(grab);
            return true;
        }
        let Some(Hit::Slider(id)) = hit.filter(|_| drag) else {
            return false;
        };
        let track = s
            .targets
            .iter()
            .find(|(_, h)| *h == Hit::Slider(id))
            .map(|(r, _)| *r);
        let Some(track) = track else {
            return false;
        };
        let (x0, x1) = slider_ends(track);
        let d = Drag::press(scale_of(id, s), x0, x1, value_of(id, s), x, KNOB_RADIUS);
        s.dragging = Some((id, d));
        true
    }) == Some(true);
    if dragging {
        win::capture(hwnd);
    }
    win::invalidate(hwnd, None);
}

/// Asks for `WM_MOUSELEAVE` once the pointer leaves the window, unless
/// already asked.
fn track_leave(hwnd: HWND) {
    if with(|s| !std::mem::replace(&mut s.tracking_mouse, true)) == Some(true) {
        win::track_leave(hwnd);
    }
}

/// A mouse button went up: a click if it is over what it went down on.
fn button_up(hwnd: HWND, lparam: LPARAM) {
    if with(|s| s.question_release()) == Some(true) {
        return;
    }
    let (x, y) = point(hwnd, lparam);
    let hit = hit_test(x, y);
    let pressed = with(|s| s.pressed.take()).flatten();
    if let Some(h) = hit.filter(|h| Some(*h) == pressed) {
        click(h);
    }
}

struct SettingsProc;
impl win::WindowProc for SettingsProc {
    fn handle(hwnd: win::Hwnd, message: &win::Msg) -> LRESULT {
        wndproc(hwnd, message)
    }
}
fn wndproc(hwnd: HWND, message: &win::Msg) -> LRESULT {
    let result = handle(hwnd, message);
    sync_capture();
    result
}

fn handle(hwnd: HWND, message: &win::Msg) -> LRESULT {
    let (msg, wparam, lparam) = (message.id(), message.wparam(), message.lparam());
    match msg {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_JOB_DONE => {
            jobs_done();
            0
        }
        WM_KEY_CAPTURED => {
            key_captured(wparam as u8, lparam as u8);
            0
        }
        // The hook is let go by `sync_capture` after this message.
        WM_HOOK_DONE => 0,
        WM_EDIT_END => {
            if is_edit(lparam) {
                end_edit(wparam != 0);
            }
            0
        }
        WM_COMMAND => {
            if ((wparam >> 16) & 0xffff) as u32 == EN_KILLFOCUS && is_edit(lparam) {
                hwnd.post(WM_EDIT_END, 1, lparam);
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let brush = with(|s| {
                let c = colors(s.theme);
                let brush = EDIT.with(|e| e.borrow().as_ref().map(|e| e.brush.handle()))?;
                message.edit_colors(c.text.0, c.control.0);
                Some(brush)
            })
            .flatten();
            match brush {
                Some(b) => b.message_result(),
                None => win::def_proc(message),
            }
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(hwnd, lparam);
            // A drag keeps the moves to itself, but where the pointer is
            // when it ends is where the chart is looked at next.
            if with(|s| s.dragging.is_some()) == Some(true) {
                with(|s| s.pointer_x = Some(x));
                drag_to(x);
                return 0;
            }
            if let Some(Some(grab)) = with(|s| s.bar_drag) {
                with(|s| s.pointer_x = Some(x));
                bar_to(y, grab);
                return 0;
            }
            let hit = hit_test(x, y);
            pointer_at(hwnd, x, hit);
            hover_at(hwnd, hit);
            track_leave(hwnd);
            0
        }
        // A button released outside the window never comes back as a
        // button-up; forget its press, or a later release here would click.
        WM_MOUSELEAVE => {
            // The press shows nowhere: only what the pointer was over is
            // drawn anew.
            with(|s| {
                s.question_pointer_left();
                s.tracking_mouse = false;
            });
            hover_at(hwnd, None);
            0
        }
        // Only over the window itself: the text box shows its own I-beam.
        WM_SETCURSOR
            if wparam == hwnd.message_value() as WPARAM && (lparam & 0xffff) as u32 == HTCLIENT =>
        {
            // The scroll bar keeps the arrow, as the system's bars do.
            let hand = with(|s| {
                s.dragging.is_some()
                    || (s.bar_drag.is_none()
                        && s.hover
                            .is_some_and(|h| !matches!(h, Hit::PageBar | Hit::BatteryChart)))
            }) == Some(true);
            win::set_cursor(win::cursor(hand));
            1
        }
        WM_LBUTTONDOWN => {
            button_down(hwnd, lparam, true);
            0
        }
        WM_LBUTTONUP => {
            // Taken before ReleaseCapture, whose WM_CAPTURECHANGED would
            // otherwise cancel the drag.
            if let Some(Some((id, drag))) = with(|s| s.dragging.take()) {
                win::release_capture();
                // Nothing to write when it ends where it started (a click
                // on the knob, or a value off the slider's steps).
                if let Some(n) = drag.result() {
                    set_value(id, n);
                } else {
                    win::invalidate(hwnd, None);
                }
                return 0;
            }
            // The scroll bar let go: the page stays where it was brought.
            if with(|s| s.bar_drag.take().is_some()) == Some(true) {
                with(|s| s.pressed = None);
                win::release_capture();
                win::invalidate(hwnd, None);
                // The moves went to the bar: what is under the pointer
                // now was not looked at since the press. Painted first,
                // for the targets to be where the page was brought.
                win::update(hwnd);
                let (x, y) = point(hwnd, lparam);
                hover_at(hwnd, hit_test(x, y));
                return 0;
            }
            // A drag dropped because its device was unplugged.
            if win::get_capture() == hwnd {
                win::release_capture();
            }
            button_up(hwnd, lparam);
            0
        }
        // The right button clicks the window's controls too (no slider
        // dragging), so a mouse whose left button was changed can still
        // press "Default" for it. Not while the left button drags a
        // slider or the scroll bar.
        WM_RBUTTONDOWN => {
            if with(|s| s.dragging.is_none() && s.bar_drag.is_none()) == Some(true) {
                button_down(hwnd, lparam, false);
            }
            0
        }
        WM_RBUTTONUP => {
            if with(|s| s.dragging.is_none() && s.bar_drag.is_none()) == Some(true) {
                button_up(hwnd, lparam);
            }
            0
        }
        // Lost the mouse capture mid-drag (another window took it, or
        // Windows cancelled it): drop the drag rather than write.
        WM_CAPTURECHANGED => {
            cancel_drag(hwnd);
            0
        }
        // Keys typed while capturing go to the hook, never here.
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let ctrl = win::key_state(VK_CONTROL as i32) < 0;
            let shift = win::key_state(VK_SHIFT as i32) < 0;
            let alt = win::key_state(VK_MENU as i32) < 0;
            // The app's page shows no undo, redo or refresh: their keys do
            // nothing there either.
            let device_page = with(|s| s.page() != Page::App) == Some(true);
            let shortcut = model::shortcut(wparam as u16, ctrl, shift, alt);
            // A stage's tile asked whether to remove it: Esc takes that
            // back and closes nothing; undo, redo and a read change the
            // stages under the question.
            if shortcut.is_some() && with(|s| s.unask()) == Some(true) {
                win::invalidate(hwnd, None);
                if shortcut == Some(Shortcut::Close) {
                    return 0;
                }
            }
            match shortcut {
                Some(Shortcut::Undo | Shortcut::Redo | Shortcut::Reload) if !device_page => {}
                Some(Shortcut::Undo) => undo(false),
                Some(Shortcut::Redo) => undo(true),
                Some(Shortcut::Reload) => reload(),
                Some(Shortcut::Close) => close(hwnd),
                None => return win::def_proc(message),
            }
            0
        }
        WM_ACTIVATE => {
            if (wparam & 0xffff) as u32 == WA_INACTIVE {
                if cancel_drag(hwnd) {
                    win::release_capture();
                }
                if with(|s| s.capture.take().is_some()) == Some(true) {
                    win::invalidate(hwnd, None);
                }
                // Keys swallowed for the capture may still be down (another
                // window took the focus mid-press); the hook stays to swallow
                // their release.
                stop_capture(false);
            } else {
                autostart_changed();
            }
            win::def_proc(message)
        }
        WM_MOUSEWHEEL => {
            // Closed before the page moves, so the box never sits over the
            // wrong field; the posted end runs before the next paint.
            post_end_edit(hwnd);
            let delta = ((wparam >> 16) & 0xffff) as i16 as i32;
            // The wheel's position is on the screen, unlike the buttons'.
            let mut at = POINT {
                x: (lparam & 0xffff) as i16 as i32,
                y: ((lparam >> 16) & 0xffff) as i16 as i32,
            };
            win::screen_to_client(hwnd, &mut at);
            // Over the window at all: the wheel also comes here, as the
            // focused window, with the cursor beside it.
            let client = sysgdi::client_rect(hwnd);
            let inside = at.x >= 0 && at.y >= 0 && at.x < client.right && at.y < client.bottom;
            let dpi = (gfx::window_dpi(hwnd) as i32).max(1);
            let (x, y) = (at.x * 96 / dpi, at.y * 96 / dpi);
            let over_side = inside && x < SIDE;
            let moved = with(|s| {
                // Over the sidebar its device cards scroll, when they do
                // not all fit; the page otherwise.
                let side_max = side::layout(s, bottom()).max_scroll;
                if over_side && side_max > 0 {
                    let old = s.side_scroll.clamp(0, side_max);
                    s.side_scroll = (old - delta * 48 / 120).clamp(0, side_max);
                    return s.side_scroll != old;
                }
                let old = s.scroll;
                s.scroll = (s.scroll - delta * 48 / 120).clamp(0, max_scroll(s.page_end));
                s.scroll != old
            });
            if moved == Some(true) {
                win::invalidate(hwnd, None);
                // What was under the cursor moved away: painted now, for
                // the targets to be where they show, the cursor is over
                // another (not while a slider is dragged, as when moved).
                if inside && with(|s| s.dragging.is_none()) == Some(true) {
                    win::update(hwnd);
                    hover_at(hwnd, hit_test(x, y));
                }
            }
            0
        }
        WM_GETMINMAXINFO => {
            let dpi = gfx::window_dpi(hwnd);
            let mut r: RECT = rect(
                0,
                0,
                gfx::scale(MIN_WIDTH, dpi),
                gfx::scale(MIN_HEIGHT, dpi),
            )
            .into();
            win::adjust_rect(&mut r, WINDOW_STYLE, WS_EX_APPWINDOW, dpi);
            let (mut w, mut h) = (r.right - r.left, r.bottom - r.top);
            // Never more than the work area (high scaling on a small
            // display): the page scrolls instead.
            let (mi, monitor_ok) = win::monitor_info(win::monitor_window(hwnd));
            if monitor_ok {
                let work = mi.rcWork;
                if work.right > work.left && work.bottom > work.top {
                    w = w.min(work.right - work.left);
                    h = h.min(work.bottom - work.top);
                }
            }
            message.set_min_track(w, h);
            0
        }
        WM_SIZE => {
            // The box is placed in pixels; after a resize it would float
            // over the wrong place.
            post_end_edit(hwnd);
            if wparam != SIZE_MINIMIZED as WPARAM {
                // Taller now (maximized): scroll back so the page ends at
                // the bottom, not above blank space.
                let dpi = gfx::window_dpi(hwnd) as i32;
                let height = ((lparam >> 16) & 0xffff) as i32 * 96 / dpi.max(1);
                let changed = BOTTOM.with(|b| b.replace(height)) != height;
                with(|s| {
                    s.scroll = s.scroll.min(max_scroll(s.page_end));
                    // Shorter (a tiling window manager): the strip of the
                    // cards shrank, maybe off the selected device's card.
                    if changed {
                        s.side_scroll = side::reveal_selected(s, height);
                    }
                });
            } else {
                // Nothing is painted while it is minimized: the buffer is
                // made again when the window is back.
                drop_back();
            }
            0
        }
        WM_DPICHANGED => {
            end_edit(true);
            dpi_icons(hwnd, (wparam & 0xffff) as u32);
            let Some(r) = message.dpi_rect() else {
                return 0;
            };
            win::position(
                hwnd,
                win::ZOrder::Unchanged,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            win::invalidate(hwnd, None);
            0
        }
        WM_SETTINGCHANGE => {
            // Other programs broadcast this too; only a new theme matters,
            // and only then is an open box (with old-colour brush) closed.
            let theme = platform::theme();
            let changed = with(|s| std::mem::replace(&mut s.theme, theme) != theme) == Some(true);
            if changed {
                post_end_edit(hwnd);
                apply_theme(hwnd, theme);
                win::invalidate(hwnd, None);
            }
            0
        }
        WM_CLOSE => {
            close(hwnd);
            0
        }
        WM_DESTROY => {
            end_edit(false);
            stop_capture(true);
            // Dropping the state ends the workers: their channels close.
            // They skip the reads still queued but run the writes (the user
            // made them), then ask the tray to reread the devices if one of
            // them changed what the tray shows.
            OPEN.store(false, Ordering::Release);
            if let Some(s) = STATE.with(|s| s.borrow_mut().take()) {
                for p in &s.panes {
                    p.stop.store(true, Ordering::Relaxed);
                }
                for icon in ICONS.with(|i| i.replace([HICON::NONE; 2])) {
                    win::destroy_icon(icon);
                }
            }
            drop_back();
            0
        }
        _ => win::def_proc(message),
    }
}
