//! The flyout's window on Windows: showing it against the taskbar,
//! painting, input and clicks. The layout and drawing are in the portable
//! [`super`].

use rzsys::ui::window as win;
use std::cell::RefCell;
use win::Hwnd as HWND;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_TOP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, WA_INACTIVE,
    WM_ACTIVATE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_PAINT, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::{
    brightness, current, dpi, draw, game_mode, layout, perf, polling, position, room, sidetone,
    targets, volume, Edge, Fold, Hit, Layout, WIDTH,
};
use crate::devices::{self, DevId, View};
use crate::gfx::{self, colors, rect, scale, Color, Rect, Theme};
use crate::platform;
use crate::tray;
use crate::ui::{self, wide};

const CLASS_NAME: &str = "rztray.flyout";
struct Flyout {
    /// The window while it is open; it is destroyed when it closes, and
    /// `WM_NCDESTROY` clears this.
    hwnd: HWND,
    /// Screen point the open flyout is placed against.
    anchor: POINT,
    theme: Theme,
    hover: Option<Hit>,
    pointer: super::Pointer,
    tracking_mouse: bool,
    /// Set while it is being destroyed: losing the focus on the way closes
    /// it again otherwise.
    closing: bool,
    /// When it last closed, to ignore the tray click that closed it.
    hidden_at: u32,
    targets: Vec<(Rect, Hit)>,
    /// The devices it shows ([`current`]), taken when it opens and each
    /// time it is told to redraw: it is sized and painted from the same
    /// ones, and the registry is asked once for both.
    shown: (Option<Vec<View>>, bool),
    /// Of the devices folded to a line each, the one that is not: the
    /// one the user unfolded last, kept while rztray runs. The first is
    /// in full while this one is not connected.
    open: Option<DevId>,
    /// How tall the flyout may be where it was last placed, in 96-DPI
    /// pixels: the devices fold to fit ([`Fold::Fit`]).
    room: i32,
}

impl Flyout {
    /// The layout of what it shows, as it is sized and painted.
    fn layout(&self) -> Layout {
        let fold = Fold::Fit {
            open: self.open,
            room: self.room,
        };
        layout(self.shown.0.as_deref(), fold)
    }
}

thread_local! {
    static FLYOUT: RefCell<Flyout> = const { RefCell::new(Flyout {
        hwnd: HWND::NONE,
        anchor: POINT { x: 0, y: 0 },
        theme: Theme { dark: true, accent: Color(0) },
        hover: None,
        pointer: super::Pointer { hover: None, clicked: None },
        tracking_mouse: false,
        closing: false,
        hidden_at: 0,
        targets: Vec::new(),
        shown: (None, false),
        open: None,
        room: i32::MAX,
    }) };
}

thread_local! {
    /// The back buffer, with the fonts and shapes its painter keeps,
    /// while the flyout is open.
    static BACK: RefCell<Option<gfx::Buffer>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Flyout) -> R) -> R {
    FLYOUT.with(|fl| f(&mut fl.borrow_mut()))
}

fn visible(hwnd: HWND) -> bool {
    !hwnd.is_null() && { win::visible(hwnd) } != 0
}

/// Opens the flyout, or closes it if it is open.
pub fn toggle() {
    let (hwnd, hidden_at) = with(|f| (f.hwnd, f.hidden_at));
    if visible(hwnd) {
        close();
        return;
    }
    // Clicking the icon while the flyout is open first deactivates (closes) it.
    if rzsys::ui::tick_count().wrapping_sub(hidden_at) < 300 {
        return;
    }
    let hwnd = if hwnd.is_null() { create() } else { hwnd };
    let shown = current();
    with(|f| {
        f.theme = platform::theme();
        f.hover = None;
        f.pointer = super::Pointer::default();
        f.shown = shown;
    });
    place(hwnd, true);
    win::foreground(hwnd);
    tray::refresh();
}

/// Repaints after new data arrived; resizes if the content changed.
pub fn redraw() {
    let hwnd = with(|f| f.hwnd);
    if visible(hwnd) {
        let shown = current();
        with(|f| f.shown = shown);
        place(hwnd, false);
        win::invalidate(hwnd, None);
    }
}

/// Closes the flyout: its window is destroyed, as every rztray window is
/// when it closes. Safe to call again while it is being destroyed.
pub fn close() {
    let hwnd = with(|f| {
        if f.closing || f.hwnd.is_null() {
            return HWND::NONE;
        }
        f.closing = true;
        f.hwnd
    });
    if !hwnd.is_null() {
        win::destroy(hwnd);
    }
}

/// The window is gone, however it was destroyed: forget it.
fn destroyed() {
    with(|f| {
        f.hwnd = HWND::NONE;
        f.closing = false;
        f.hidden_at = rzsys::ui::tick_count();
        f.hover = None;
        f.pointer = super::Pointer::default();
        f.tracking_mouse = false;
        f.targets.clear();
        f.shown = (None, false);
    });
    BACK.with(|b| {
        if let Ok(mut b) = b.try_borrow_mut() {
            *b = None;
        }
    });
}

struct FlyoutProc;
impl win::WindowProc for FlyoutProc {
    fn handle(hwnd: win::Hwnd, message: &win::Msg) -> LRESULT {
        wndproc(hwnd, message)
    }
}

fn create() -> HWND {
    let class = wide(CLASS_NAME);
    let instance = win::module();
    win::register::<FlyoutProc>(&class, instance, CS_DROPSHADOW, Some(win::cursor(false)));
    let title = wide(ui::app_name());
    let hwnd = win::create(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        &class,
        &title,
        WS_POPUP,
        0,
        0,
        0,
        0,
        HWND::NONE,
        instance,
    );
    // Rounded corners on Windows 11; ignored on Windows 10.
    win::attribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        DWMWCP_ROUND as u32,
    );
    with(|f| f.hwnd = hwnd);
    hwnd
}

/// Where the click came from: the icon when the cursor is on it, else the
/// cursor (the icon may sit in the hidden-icons overflow).
fn anchor() -> POINT {
    let pt = win::cursor_pos();
    match tray::icon_rect() {
        Some(r) if (r.left..r.right).contains(&pt.x) && (r.top..r.bottom).contains(&pt.y) => {
            POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            }
        }
        _ => pt,
    }
}

/// Sizes the window to its content and puts it against the taskbar edge of
/// the anchor's monitor, as close to the anchor as the work area allows.
fn place(hwnd: HWND, show: bool) {
    let center = if show {
        let a = anchor();
        with(|f| f.anchor = a);
        a
    } else {
        with(|f| f.anchor)
    };
    {
        let monitor = win::monitor_at(center);
        let (info, monitor_ok) = win::monitor_info(monitor);
        let (screen, work): (Rect, Rect) = if monitor_ok {
            (info.rcMonitor.into(), info.rcWork.into())
        } else {
            // No monitor information: the primary screen.
            let r = rect(0, 0, win::metrics(SM_CXSCREEN), win::metrics(SM_CYSCREEN));
            (r, r)
        };
        let (mut dpi, _, result) = win::monitor_dpi(monitor);
        if result < 0 || dpi == 0 {
            dpi = 96;
        }

        let gap = scale(12, dpi);
        let taskbar = taskbar();
        let w = scale(WIDTH, dpi);
        // Laid out for the height this monitor has for it.
        let room = room(gap, dpi, screen, work, taskbar);
        let h = with(|f| {
            f.room = room;
            scale(f.layout().height, dpi)
        });
        // Clears both the taskbar (shown while the user clicks it, even when
        // auto-hidden) and any app bar that shrinks the work area on that side.
        let r = position((center.x, center.y), (w, h), gap, screen, work, taskbar);
        let flags = if show { SWP_SHOWWINDOW } else { SWP_NOACTIVATE };
        win::position(
            hwnd,
            win::ZOrder::Topmost,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            flags,
        );
    }
}

/// The taskbar's screen edge and thickness, from the shell. The work area
/// alone can't tell: an auto-hidden taskbar doesn't shrink it, while other app
/// bars (YASB and the like) do.
fn taskbar() -> Option<(Edge, i32)> {
    {
        let (edge, r) = win::taskbar()?;
        let thick = match edge {
            ABE_TOP | ABE_BOTTOM => r.bottom - r.top,
            _ => r.right - r.left,
        };
        let edge = match edge {
            ABE_BOTTOM => Edge::Bottom,
            ABE_TOP => Edge::Top,
            ABE_LEFT => Edge::Left,
            _ => Edge::Right,
        };
        Some((edge, thick))
    }
}

fn paint(hwnd: HWND) {
    // Opened before the first enumeration ended: nothing tells the flyout
    // of its end when it found no device, so it asks until it has. What
    // it then shows may be new all over.
    let asked = with(|f| !f.shown.1);
    if asked {
        let shown = current();
        with(|f| f.shown = shown);
    }
    let (l, enumerated, theme, hover) = with(|f| (f.layout(), f.shown.1, f.theme, f.hover));
    let whole = BACK.with(|back| {
        // A paint never begins inside another.
        let mut back = back.try_borrow_mut().ok()?;
        Some(gfx::paint_buffered(hwnd, &mut back, |p, w, h| {
            let c = colors(theme);
            // Fill below the layout too, in case the window is taller for a moment.
            p.fill(rect(0, 0, w, h), c.bg);
            draw(p, &l, enumerated, theme, hover);
            // A 1-pixel frame; Windows 11 draws its own over the rounded corners.
            p.frame(c.border);
        }))
    });
    let targets = targets(&l);
    let moved = with(|f| std::mem::replace(&mut f.targets, targets.clone()) != targets);
    match whole {
        // Only a part was drawn, of a layout that is not the one the
        // paint before drew, or of devices asked for anew: all of it,
        // then.
        Some(false) if moved || asked => {
            win::invalidate(hwnd, None);
        }
        Some(_) => {}
        None => {
            win::validate(hwnd);
        }
    }
}

/// The pointer is over `hit` now: when that changed, repaints the
/// controls it left and reached ([`gfx::hover_damage`]), where the last
/// paint put them. New data repaints the whole flyout ([`redraw`]).
fn hover_at(hwnd: HWND, hit: Option<Hit>) {
    let damage = with(|f| {
        let old = std::mem::replace(&mut f.hover, hit);
        (old != hit).then(|| super::hover_damage(&f.targets, old, hit))
    });
    match damage {
        Some(gfx::Damage::All) => {
            win::invalidate(hwnd, None);
        }
        Some(gfx::Damage::Part(r)) => {
            let dpi = gfx::window_dpi(hwnd);
            // The device pixels it touches.
            let r: RECT = rect(
                scale(r.left, dpi),
                scale(r.top, dpi),
                scale(r.right, dpi) + 1,
                scale(r.bottom, dpi) + 1,
            )
            .into();
            win::invalidate(hwnd, Some(&r));
        }
        None => {}
    }
}

// ---- input -------------------------------------------------------------------------

/// Translate the message's client pixels using the current client origin.
fn screen_point(hwnd: HWND, lparam: LPARAM) -> (i32, i32) {
    let mut origin = POINT { x: 0, y: 0 };
    win::screen_to_client(hwnd, &mut origin);
    (
        (lparam & 0xffff) as i16 as i32 - origin.x,
        ((lparam >> 16) & 0xffff) as i16 as i32 - origin.y,
    )
}

fn hit_test(hwnd: HWND, lparam: LPARAM) -> Option<Hit> {
    let dpi = gfx::window_dpi(hwnd) as i32;
    // Client coordinates are signed 16-bit values; convert to 96-DPI pixels.
    let x = (lparam & 0xffff) as i16 as i32 * 96 / dpi;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32 * 96 / dpi;
    with(|f| {
        f.targets
            .iter()
            .find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map(|(_, h)| *h)
    })
}

fn click(hit: Hit) {
    match hit {
        Hit::Stage(id, i) => dpi::click(id, i),
        Hit::AddStage(id) => dpi::add(id),
        Hit::Poll(id, i) => polling::click(id, i),
        Hit::Brightness(id, i) => brightness::click(id, i),
        Hit::GameMode(id) => game_mode::click(id),
        Hit::Perf(id, i) => perf::click(id, i),
        Hit::Sidetone(id) => sidetone::click(id),
        Hit::Volume(id, up) => volume::click(id, up),
        Hit::VolumeStep(id, step) => volume::click_step(id, step),
        // The device's pages; the window as it opens otherwise when the
        // device left meanwhile.
        Hit::Device(id) | Hit::More(id) => {
            let device = devices::view_at(id);
            close();
            match device {
                Some(v) => crate::settings::open_device(v.key, v.id),
                None => tray::open_settings(),
            }
        }
        Hit::Unfold(id) => {
            with(|f| f.open = Some(id.id));
            redraw();
        }
        Hit::Settings => {
            close();
            tray::open_settings();
        }
    }
}

fn wndproc(hwnd: HWND, message: &win::Msg) -> LRESULT {
    let (msg, wparam, lparam) = (message.id(), message.wparam(), message.lparam());
    match msg {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            if (wparam & 0xffff) as u32 == WA_INACTIVE {
                close();
            }
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as usize {
                close();
            }
            0
        }
        WM_MOUSEMOVE => {
            let hit = hit_test(hwnd, lparam);
            let track = with(|f| !std::mem::replace(&mut f.tracking_mouse, true));
            let hover = with(|f| {
                f.pointer
                    .message(super::PointerMessage::Move(hit, screen_point(hwnd, lparam)))
            });
            hover_at(hwnd, hover);
            if track {
                win::track_leave(hwnd);
            }
            0
        }
        WM_MOUSELEAVE => {
            with(|f| f.tracking_mouse = false);
            let hover = with(|f| f.pointer.message(super::PointerMessage::Leave));
            hover_at(hwnd, hover);
            0
        }
        WM_LBUTTONUP => {
            if let Some(hit) = hit_test(hwnd, lparam) {
                let hover = with(|f| {
                    f.pointer.message(super::PointerMessage::Click(
                        hit,
                        screen_point(hwnd, lparam),
                    ))
                });
                hover_at(hwnd, hover);
                click(hit);
            }
            0
        }
        // Alt+F4 closes it the same way.
        WM_CLOSE => {
            close();
            0
        }
        WM_NCDESTROY => {
            destroyed();
            win::def_proc(message)
        }
        _ => win::def_proc(message),
    }
}
