//! Window handles, OS-issued message tokens, and static callback trampolines.
use super::posting;
pub use super::posting::{post, PostOffice, PostTarget};
use crate::wide;
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::{Dwm, Gdi};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::{
    HiDpi, Input::KeyboardAndMouse as Input, Shell, WindowsAndMessaging as W,
};

/// HWNDs are OS-validated handles. Invalid or stale values fail Win32 calls;
/// they are never dereferenced as Rust pointers by this module.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Hwnd(HWND);
impl Hwnd {
    pub const NONE: Self = Self(null_mut());
    pub(crate) fn raw(self) -> HWND {
        self.0
    }
    pub fn is_null(self) -> bool {
        self.0.is_null()
    }
    /// Numeric identity for pointer-free application message payloads only.
    pub fn message_value(self) -> usize {
        self.0 as usize
    }
    /// Native/foreign handles (including focus/parent results and EDIT
    /// controls) yield None unless they currently name an enrolled ordinary
    /// rzsys window. No caller can assert that eligibility for itself.
    pub fn post_target(self) -> Option<PostTarget> {
        posting::target(self)
    }
    /// The direct-window form has the same live-receiver check as post().
    /// A native or foreign receiver is refused, including after HWND reuse.
    pub fn post(self, id: u32, wp: WPARAM, lp: LPARAM) {
        posting::post_window(self, id, wp, lp);
    }
}

#[derive(Clone, Copy)]
pub enum ZOrder {
    Unchanged,
    Topmost,
}
impl ZOrder {
    fn raw(self) -> HWND {
        match self {
            Self::Unchanged => null_mut(),
            Self::Topmost => W::HWND_TOPMOST,
        }
    }
}

/// Only a trampoline constructs this token. It cannot be cloned or retained
/// beyond the synchronous handler call, so pointer payloads remain OS-owned.
pub struct Msg {
    hwnd: Hwnd,
    subclass: Option<u64>,
    forwarded: Cell<bool>,
    id: u32,
    wp: WPARAM,
    lp: LPARAM,
    _thread: PhantomData<Rc<()>>,
}
impl Msg {
    pub fn window(&self) -> Hwnd {
        self.hwnd
    }
    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn wparam(&self) -> WPARAM {
        self.wp
    }
    pub fn lparam(&self) -> LPARAM {
        self.lp
    }
    pub fn dpi_rect(&self) -> Option<RECT> {
        if self.id != W::WM_DPICHANGED || self.lp == 0 {
            return None;
        }
        // SAFETY: WM_DPICHANGED supplies a RECT valid during this callback.
        Some(unsafe { *(self.lp as *const RECT) })
    }
    pub fn set_min_track(&self, x: i32, y: i32) {
        if self.id == W::WM_GETMINMAXINFO && self.lp != 0 {
            // SAFETY: Only the OS-issued WM_GETMINMAXINFO token reaches here.
            // No reference escapes or spans user code/re-entrant dispatch.
            unsafe {
                (*(self.lp as *mut W::MINMAXINFO)).ptMinTrackSize = POINT { x, y };
            }
        }
    }
    pub fn edit_colors(&self, text: u32, background: u32) {
        if self.id == W::WM_CTLCOLOREDIT {
            // SAFETY: WM_CTLCOLOREDIT supplies a GDI DC; these calls take
            // numeric colors and retain no Rust pointers.
            unsafe {
                Gdi::SetTextColor(self.wp as Gdi::HDC, text);
                Gdi::SetBkColor(self.wp as Gdi::HDC, background);
            }
        }
    }
    pub fn setting_area(&self) -> Option<String> {
        if self.id != W::WM_SETTINGCHANGE || self.lp == 0 {
            return None;
        }
        let name = self.lp as *const u16;
        let mut units = Vec::new();
        for i in 0..64 {
            // SAFETY: WM_SETTINGCHANGE supplies a NUL-terminated string;
            // reading stops at NUL, and the token cannot outlive the call.
            let unit = unsafe { *name.add(i) };
            if unit == 0 {
                break;
            }
            units.push(unit);
        }
        Some(String::from_utf16_lossy(&units))
    }

    pub fn device_change(&self) -> DeviceChange {
        if self.id != W::WM_DEVICECHANGE
            || !matches!(
                self.wp as u32,
                W::DBT_DEVICEARRIVAL | W::DBT_DEVICEREMOVECOMPLETE
            )
            || self.lp == 0
        {
            return DeviceChange::Other;
        }
        // SAFETY: For these OS-issued WM_DEVICECHANGE events lparam points
        // to a sized DEV_BROADCAST_HDR and its type-specific trailing data.
        unsafe {
            let header = &*(self.lp as *const W::DEV_BROADCAST_HDR);
            if header.dbch_size < size_of::<W::DEV_BROADCAST_HDR>() as u32 {
                return DeviceChange::Other;
            }
            match header.dbch_devicetype {
                W::DBT_DEVTYP_DEVICEINTERFACE => {
                    let fixed = std::mem::offset_of!(W::DEV_BROADCAST_DEVICEINTERFACE_W, dbcc_name);
                    if (header.dbch_size as usize) < fixed {
                        return DeviceChange::Other;
                    }
                    let room = (header.dbch_size as usize - fixed) / 2;
                    let interface = self.lp as *const W::DEV_BROADCAST_DEVICEINTERFACE_W;
                    let name = std::ptr::addr_of!((*interface).dbcc_name).cast::<u16>();
                    let units = std::slice::from_raw_parts(name, room);
                    let end = units.iter().position(|&u| u == 0).unwrap_or(room);
                    DeviceChange::Interface(String::from_utf16_lossy(&units[..end]))
                }
                W::DBT_DEVTYP_VOLUME => DeviceChange::Volume,
                _ => DeviceChange::Other,
            }
        }
    }
}

pub enum DeviceChange {
    Interface(String),
    Volume,
    Other,
}

pub trait WindowProc {
    fn handle(hwnd: Hwnd, message: &Msg) -> LRESULT;
}
unsafe extern "system" fn trampoline<P: WindowProc>(
    hwnd: HWND,
    id: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let message = Msg {
        hwnd: Hwnd(hwnd),
        subclass: None,
        forwarded: Cell::new(false),
        id,
        wp,
        lp,
        _thread: PhantomData,
    };
    // Destruction must revoke even if another TLS registry latched closing
    // before the thread guard's destructor has run.
    if id == W::WM_NCDESTROY && posting::destroyed(hwnd) {
        super::shell::delete_icon_on_destroy(hwnd);
    }
    if posting::closing() {
        // Native IPC can re-enter after app TLS is gone. Refuse creation
        // and never invoke an application handler during teardown.
        return if id == W::WM_NCCREATE {
            0
        } else {
            def_proc(&message)
        };
    }
    // Enrollment and removal are cold; painting takes no registry lock.
    let creation = if id == W::WM_NCCREATE {
        let Some(target) = posting::created(hwnd) else {
            return 0;
        };
        Some(target)
    } else {
        None
    };
    // No borrow or lock spans a handler or re-entrant dispatch.
    let result = P::handle(Hwnd(hwnd), &message);
    if let Some(creation) = creation.filter(|_| result == 0) {
        // A rejected WM_NCCREATE need not be followed by WM_NCDESTROY.
        // Match the identity, so nested destruction/recreation is harmless.
        if let Some(hwnd) = posting::failed_create(creation) {
            super::shell::delete_icon_on_destroy(hwnd);
        }
    }
    result
}

pub fn def_proc(msg: &Msg) -> LRESULT {
    // SAFETY: The original OS-issued parameters are valid through this call.
    unsafe { W::DefWindowProcW(msg.hwnd.0, msg.id, msg.wp, msg.lp) }
}

#[derive(Clone, Copy)]
pub struct Module(windows_sys::Win32::Foundation::HMODULE);
pub fn module() -> Module {
    // SAFETY: A null module name requests the current process image.
    Module(unsafe { GetModuleHandleW(null()) })
}
#[derive(Clone, Copy)]
pub struct Cursor(W::HCURSOR);
pub fn cursor(hand: bool) -> Cursor {
    // SAFETY: These are predefined resource IDs, not string pointers.
    Cursor(unsafe { W::LoadCursorW(null_mut(), if hand { W::IDC_HAND } else { W::IDC_ARROW }) })
}
pub fn set_cursor(cursor: Cursor) {
    // SAFETY: The cursor came from LoadCursorW; Windows validates the handle.
    unsafe { W::SetCursor(cursor.0) };
}
pub fn register<P: WindowProc>(name: &[u16], instance: Module, style: u32, cursor: Option<Cursor>) {
    // The typed edit-creation path below relies on the built-in EDIT class,
    // not a user class publishing its HWND before subclass installation.
    let len = name.iter().position(|&u| u == 0).unwrap_or(name.len());
    assert!(
        len != 4
            || !name[..4]
                .iter()
                .zip([69, 68, 73, 84])
                .all(|(&unit, upper)| unit == upper || unit == upper + 32)
    );
    let name = wide(name);
    // SAFETY: WNDCLASSW is POD; pointers refer to live strings/module and a
    // static monomorphized trampoline. RegisterClass copies the class name.
    unsafe {
        let mut wc: W::WNDCLASSW = zeroed();
        wc.style = style;
        wc.lpfnWndProc = Some(trampoline::<P>);
        wc.hInstance = instance.0;
        wc.hCursor = cursor.map_or(null_mut(), |c| c.0);
        wc.lpszClassName = name.as_ptr();
        W::RegisterClassW(&wc);
    }
}
#[allow(clippy::too_many_arguments)]
pub fn create(
    ex: u32,
    class: &[u16],
    title: &[u16],
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: impl Into<Hwnd>,
    instance: Module,
) -> Hwnd {
    let class = wide(class);
    let title = wide(title);
    // SAFETY: Both strings are live and NUL-terminated; no user data pointer
    // is passed, and Windows validates the parent/module handles.
    Hwnd(unsafe {
        W::CreateWindowExW(
            ex,
            class.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            parent.into().0,
            null_mut(),
            instance.0,
            null(),
        )
    })
}

#[derive(Clone, Copy)]
struct SubclassEntry {
    id: u64,
    hwnd: Hwnd,
    original: isize,
}
#[derive(Default)]
struct Subclasses {
    next: u64,
    entries: Vec<SubclassEntry>,
}
thread_local! {
    static SUBCLASSES: RefCell<Subclasses> = {
        let _ = posting::thread_key();
        RefCell::new(Subclasses::default())
    };
}
impl Drop for Subclasses {
    fn drop(&mut self) {
        if posting::process_shutdown() {
            return;
        }
        // GNU TLS keys can be initialized again after their destructor.
        // Latch teardown before discarding IDs, so an old owner cannot meet
        // a new installation with a restarted counter in a resurrected TLS.
        posting::mark_closing();
        // An owner in another TLS slot can outlive this registry. Restore
        // each still-live native control before discarding its metadata;
        // later owner drops use try_with and cannot restore a recycled HWND.
        // An unrelated DLL changing the native subclass chain behind this
        // owner must restore it first; rzsys exposes no such raw setter.
        for entry in &self.entries {
            if entry.original != 0 {
                // SAFETY: Registrations are thread-bound and invalidated on
                // native destruction. These live originals belong only to
                // these controls; SetWindowLongPtr does not pump a handler.
                unsafe { W::SetWindowLongPtrW(entry.hwnd.0, W::GWLP_WNDPROC, entry.original) };
            }
        }
    }
}

/// Owns exactly one subclass installation on the installing thread.
/// Dropping a live registration restores its original procedure. Native
/// WM_NCDESTROY invalidates the registration, so Drop never restores a stale
/// HWND or forwards into a new window that reused its numeric handle.
pub struct Subclass {
    hwnd: Hwnd,
    id: u64,
    active: bool,
    _thread: PhantomData<Rc<()>>,
}

fn subclass<P: WindowProc>(hwnd: Hwnd) -> Option<Subclass> {
    subclass_with(hwnd, |raw| {
        // SAFETY: The static trampoline has the required ABI. SetWindowLongPtrW
        // returns the prior procedure (possibly an opaque system thunk), usable
        // only by CallWindowProcW. It is never callable directly from safe code.
        unsafe {
            W::SetWindowLongPtrW(
                raw,
                W::GWLP_WNDPROC,
                subclass_trampoline::<P> as *const () as isize,
            )
        }
    })
}

/// Create and subclass a native edit on this thread before its handle is
/// published to safe callers. This avoids accepting stale/foreign windows
/// for subclass installation and preserves CreateWindowExW, WM_SETFONT,
/// SetWindowLongPtrW in precisely the editor's previous order.
#[allow(clippy::too_many_arguments)]
pub fn create_edit<P: WindowProc>(
    text: &[u16],
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: Hwnd,
    instance: Module,
    font: &super::gdi::Font,
) -> (Hwnd, Option<Subclass>) {
    assert!(style & W::WS_CHILD != 0);
    let hwnd = create(
        0,
        &[69, 68, 73, 84, 0],
        text,
        style,
        x,
        y,
        width,
        height,
        parent,
        instance,
    );
    if hwnd.is_null() {
        return (hwnd, None);
    }
    set_font(hwnd, font);
    let registration = subclass::<P>(hwnd);
    (hwnd, registration)
}
fn subclass_with(hwnd: Hwnd, install: impl FnOnce(HWND) -> isize) -> Option<Subclass> {
    posting::thread_key()?;
    let id = SUBCLASSES
        .try_with(|s| {
            let mut s = s.borrow_mut();
            if hwnd.is_null() || s.entries.iter().any(|e| e.hwnd == hwnd) {
                return None;
            }
            s.next = s.next.checked_add(1)?;
            let id = s.next;
            // Reserve before the OS call so re-entrant installation is refused.
            s.entries.push(SubclassEntry {
                id,
                hwnd,
                original: 0,
            });
            Some(id)
        })
        .ok()
        .flatten()?;
    let old = install(hwnd.0);
    let _ = SUBCLASSES.try_with(|s| {
        if let Some(entry) = s.borrow_mut().entries.iter_mut().find(|e| e.id == id) {
            entry.original = old;
        }
    });
    Some(Subclass {
        hwnd,
        id,
        active: true,
        _thread: PhantomData,
    })
}
impl Subclass {
    fn remove_with(&mut self, restore: impl FnOnce(HWND, isize)) {
        if !std::mem::replace(&mut self.active, false) {
            return;
        }
        let old = invalidate_subclass(self.id);
        if let Some(old) = old.filter(|old| *old != 0) {
            restore(self.hwnd.0, old);
        }
    }
}
impl Drop for Subclass {
    fn drop(&mut self) {
        if posting::process_shutdown() {
            return;
        }
        self.remove_with(|hwnd, old| {
            // SAFETY: This installation is still live on this thread, and
            // only its own original procedure is restored on its own HWND.
            unsafe { W::SetWindowLongPtrW(hwnd, W::GWLP_WNDPROC, old) };
        });
    }
}
fn invalidate_subclass(id: u64) -> Option<isize> {
    SUBCLASSES
        .try_with(|s| {
            let mut s = s.borrow_mut();
            let i = s.entries.iter().position(|e| e.id == id)?;
            Some(s.entries.remove(i).original)
        })
        .ok()
        .flatten()
}
unsafe extern "system" fn subclass_trampoline<P: WindowProc>(
    hwnd: HWND,
    id: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let installation = SUBCLASSES
        .try_with(|s| {
            s.borrow()
                .entries
                .iter()
                .find(|e| e.hwnd.0 == hwnd)
                .map(|e| e.id)
        })
        .ok()
        .flatten();
    let message = Msg {
        hwnd: Hwnd(hwnd),
        subclass: installation,
        forwarded: Cell::new(false),
        id,
        wp,
        lp,
        _thread: PhantomData,
    };
    if installation.is_none() {
        return def_proc(&message);
    }
    if posting::closing() {
        // Skip app TLS, but still let the native EDIT process destruction
        // and invalidate its installation before its HWND can be recycled.
        return forward_subclass(&message);
    }
    // No registry borrow is held while the handler or original control proc
    // runs. Each nested message receives its own window/installation token.
    let result = P::handle(Hwnd(hwnd), &message);
    if id == W::WM_NCDESTROY {
        if let Some(installation) = installation {
            invalidate_subclass(installation);
        }
    }
    result
}
fn original_for(msg: &Msg) -> Option<isize> {
    if msg.forwarded.get() {
        return None;
    }
    let id = msg.subclass?;
    SUBCLASSES
        .try_with(|s| {
            s.borrow()
                .entries
                .iter()
                .find(|e| e.id == id && e.hwnd == msg.hwnd && e.original != 0)
                .map(|e| e.original)
        })
        .ok()
        .flatten()
}
/// Forward only the window and installation named by this OS-issued token.
/// Removal, destruction, another window, or another thread cannot select an
/// original procedure. There is no independently supplied HWND/procedure.
pub fn forward_subclass(msg: &Msg) -> LRESULT {
    forward_subclass_with(msg, |old| {
        // SAFETY: old belongs to this exact still-installed window on this
        // thread. The original OS message arguments are live for this call.
        unsafe {
            W::CallWindowProcW(
                std::mem::transmute::<isize, W::WNDPROC>(old),
                msg.hwnd.0,
                msg.id,
                msg.wp,
                msg.lp,
            )
        }
    })
    .unwrap_or(0)
}
fn forward_subclass_with(msg: &Msg, forward: impl FnOnce(isize) -> LRESULT) -> Option<LRESULT> {
    let old = original_for(msg)?;
    // A stateful native procedure must not process (for example) the same
    // destruction message twice merely because a safe handler forwards twice.
    msg.forwarded.set(true);
    let result = forward(old);
    if msg.id == W::WM_NCDESTROY {
        // The original procedure has released its state. Invalidate before
        // returning to the safe handler, which may itself dispatch messages.
        invalidate_subclass(msg.subclass?);
    }
    Some(result)
}

/// System-message send/post allowlist (valid for ANY receiver):
/// - WM_NULL: exactly (0, 0); carries nothing.
/// - WM_COMMAND: handover menu ID in LOWORD(wparam), HIWORD == 0 and
///   lparam == 0; neither a control HWND nor an application pointer.
/// - EM_SETSEL: exactly (0, -1), two numeric selection indices.
/// - WM_SETFONT: an rzsys font handle and TRUE redraw flag.
/// - WM_SETICON: ICON_SMALL/BIG and an rzsys icon handle.
/// - WM_TIMER: SetTimer always uses a null TIMERPROC, so lparam is zero
///   and wparam is a numeric timer ID, never executable caller data.
/// - WM_QUIT: PostQuitMessage(0), current-thread queue only.
///
/// GetWindowTextW may also send standard WM_GETTEXT synchronously: its
/// writable slice and internally computed count give that system message
/// a valid, call-bound output buffer, never an arbitrary pointer payload.
/// Other native window/dialog/menu APIs generate their own standard
/// messages and OS-owned structures, not caller-selected private protocols.
///
/// WM_CLOSE and arbitrary system messages are not admitted by posting APIs.
/// WM_APP goes exclusively through posting's live ordinary-rzsys registry;
/// genuine OS messages forwarded by def_proc/forward_subclass are immutable
/// Msg tokens. There is no SendNotifyMessage, PostThreadMessage or WM_COPYDATA
/// input API. The message pumps dispatch only original OS queue records.
pub fn post_null(hwnd: Hwnd) {
    // SAFETY: WM_NULL with zero arguments has no pointer payload for any
    // receiver, including a foreign or recycled HWND.
    unsafe { W::PostMessageW(hwnd.0, W::WM_NULL, 0, 0) };
}

macro_rules! handle_call {
    ($name:ident, $ffi:path, $ret:ty) => {
        pub fn $name(hwnd: impl Into<Hwnd>) -> $ret {
            // SAFETY: Windows validates the HWND; this operation has no
            // caller data pointer and retains no Rust memory.
            unsafe { $ffi(hwnd.into().0) }
        }
    };
}
handle_call!(destroy, W::DestroyWindow, i32);
handle_call!(foreground, W::SetForegroundWindow, i32);
handle_call!(visible, W::IsWindowVisible, i32);
handle_call!(iconic, W::IsIconic, i32);
pub fn focus(hwnd: Hwnd) -> Hwnd {
    // SAFETY: Only rzsys constructs the HWND, and the returned handle is OS-issued.
    Hwnd(unsafe { Input::SetFocus(hwnd.0) })
}
pub fn capture(hwnd: Hwnd) -> Hwnd {
    // SAFETY: Only rzsys constructs the HWND; the returned handle is OS-issued.
    Hwnd(unsafe { Input::SetCapture(hwnd.0) })
}
pub fn parent(hwnd: Hwnd) -> Hwnd {
    // SAFETY: Only rzsys constructs the HWND; GetParent returns an OS handle.
    Hwnd(unsafe { W::GetParent(hwnd.0) })
}
handle_call!(update, Gdi::UpdateWindow, i32);

pub fn show(hwnd: impl Into<Hwnd>, how: i32) {
    // SAFETY: Windows validates hwnd and the numeric show command.
    unsafe { W::ShowWindow(hwnd.into().0, how) };
}
pub fn invalidate(hwnd: impl Into<Hwnd>, rect: Option<&RECT>) {
    // SAFETY: The optional rectangle is live through the synchronous call.
    unsafe { Gdi::InvalidateRect(hwnd.into().0, rect.map_or(null(), |r| r), 0) };
}
pub fn validate(hwnd: impl Into<Hwnd>) {
    // SAFETY: A null rectangle validates all of the window; no Rust data.
    unsafe { Gdi::ValidateRect(hwnd.into().0, null()) };
}
#[allow(clippy::too_many_arguments)]
pub fn position(hwnd: impl Into<Hwnd>, after: ZOrder, x: i32, y: i32, w: i32, h: i32, flags: u32) {
    // SAFETY: Both handles are OS-validated; all other arguments are numeric.
    unsafe { W::SetWindowPos(hwnd.into().0, after.raw(), x, y, w, h, flags) };
}
pub fn cursor_pos() -> POINT {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: The point is writable for the synchronous call.
    unsafe { W::GetCursorPos(&mut point) };
    point
}
pub fn screen_to_client(hwnd: impl Into<Hwnd>, point: &mut POINT) {
    // SAFETY: The point is writable and Windows validates hwnd.
    unsafe { Gdi::ScreenToClient(hwnd.into().0, point) };
}
#[derive(Clone, Copy)]
pub struct Monitor(Gdi::HMONITOR);
pub fn monitor_at(point: POINT) -> Monitor {
    // SAFETY: Numeric coordinates and the documented nearest-monitor flag.
    Monitor(unsafe { Gdi::MonitorFromPoint(point, Gdi::MONITOR_DEFAULTTONEAREST) })
}
pub fn monitor_window(hwnd: impl Into<Hwnd>) -> Monitor {
    // SAFETY: Windows validates hwnd and returns the nearest monitor.
    Monitor(unsafe { Gdi::MonitorFromWindow(hwnd.into().0, Gdi::MONITOR_DEFAULTTONEAREST) })
}
pub fn monitor_info(monitor: Monitor) -> (Gdi::MONITORINFO, bool) {
    // SAFETY: MONITORINFO is POD, cbSize is set to the exact output size.
    unsafe {
        let mut info: Gdi::MONITORINFO = zeroed();
        info.cbSize = size_of::<Gdi::MONITORINFO>() as u32;
        let ok = Gdi::GetMonitorInfoW(monitor.0, &mut info) != 0;
        (info, ok)
    }
}
pub fn monitor_dpi(monitor: Monitor) -> (u32, u32, i32) {
    let (mut x, mut y) = (96, 96);
    // SAFETY: Both DPI outputs are writable; Windows validates the monitor.
    let result =
        unsafe { HiDpi::GetDpiForMonitor(monitor.0, HiDpi::MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    (x, y, result)
}
pub fn adjust_rect(rect: &mut RECT, style: u32, ex: u32, dpi: u32) {
    // SAFETY: The rectangle is live and writable; remaining arguments numeric.
    unsafe { HiDpi::AdjustWindowRectExForDpi(rect, style, 0, ex, dpi) };
}
pub fn metrics(metric: i32) -> i32 {
    // SAFETY: Unknown metric IDs return zero, never access Rust memory.
    unsafe { W::GetSystemMetrics(metric) }
}
pub fn dpi_metrics(metric: i32, dpi: u32) -> i32 {
    // SAFETY: Both arguments are numeric and OS-validated.
    unsafe { HiDpi::GetSystemMetricsForDpi(metric, dpi) }
}
pub fn attribute(hwnd: impl Into<Hwnd>, attribute: u32, value: u32) {
    // SAFETY: Only four-byte scalar attributes used by this application are
    // admitted. Other attributes may expect structures, so reject them.
    assert!(matches!(
        attribute as i32,
        Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE
            | Dwm::DWMWA_CAPTION_COLOR
            | Dwm::DWMWA_TEXT_COLOR
            | Dwm::DWMWA_WINDOW_CORNER_PREFERENCE
    ));
    // SAFETY: The admitted attributes all consume a four-byte scalar value.
    unsafe {
        Dwm::DwmSetWindowAttribute(hwnd.into().0, attribute, (&value as *const u32).cast(), 4)
    };
}
pub fn track_leave(hwnd: impl Into<Hwnd>) {
    let mut event = Input::TRACKMOUSEEVENT {
        cbSize: size_of::<Input::TRACKMOUSEEVENT>() as u32,
        dwFlags: Input::TME_LEAVE,
        hwndTrack: hwnd.into().0,
        dwHoverTime: 0,
    };
    // SAFETY: The event struct is fully initialized and live through the call.
    unsafe { Input::TrackMouseEvent(&mut event) };
}
pub fn get_focus() -> Hwnd {
    // SAFETY: GetFocus has no pointer input or lifetime requirement.
    Hwnd(unsafe { Input::GetFocus() })
}
pub fn get_capture() -> Hwnd {
    // SAFETY: GetCapture has no pointer input or lifetime requirement.
    Hwnd(unsafe { Input::GetCapture() })
}
pub fn release_capture() {
    // SAFETY: Releases the current thread's capture without pointer input.
    unsafe { Input::ReleaseCapture() };
}
pub fn key_state(vk: i32) -> i16 {
    // SAFETY: A numeric virtual key is validated by Windows.
    unsafe { Input::GetKeyState(vk) }
}
pub fn window_text(hwnd: impl Into<Hwnd>, units: &mut [u16]) -> usize {
    let Ok(len) = i32::try_from(units.len()) else {
        return 0;
    };
    // SAFETY: GetWindowTextW's possible WM_GETTEXT uses an output count
    // computed from the live writable slice. That system-message buffer
    // remains valid for the entire synchronous call, for any receiver.
    unsafe { W::GetWindowTextW(hwnd.into().0, units.as_mut_ptr(), len).max(0) as usize }
}
pub fn edit_select_all(hwnd: impl Into<Hwnd>) {
    // SAFETY: EM_SETSEL has two numeric indices, with -1 meaning the end.
    unsafe {
        W::SendMessageW(
            hwnd.into().0,
            windows_sys::Win32::UI::Controls::EM_SETSEL,
            0,
            -1,
        )
    };
}
pub fn set_font(hwnd: impl Into<Hwnd>, font: &super::gdi::Font) {
    // SAFETY: WM_SETFONT interprets this as an OS font handle, not a pointer.
    unsafe { W::SendMessageW(hwnd.into().0, W::WM_SETFONT, font.raw() as usize, 1) };
}
pub fn set_icon(hwnd: impl Into<Hwnd>, small: bool, icon: super::icons::Icon) {
    // SAFETY: WM_SETICON interprets lparam as an OS icon handle.
    unsafe {
        W::SendMessageW(
            hwnd.into().0,
            W::WM_SETICON,
            if small { W::ICON_SMALL } else { W::ICON_BIG } as usize,
            icon.raw() as isize,
        )
    };
}
#[allow(clippy::manual_dangling_ptr)] // MAKEINTRESOURCE(1), not a Rust pointer.
pub fn load_icon_resource(instance: Module, size: i32) -> super::icons::Icon {
    // SAFETY: MAKEINTRESOURCE(1) is a resource ID, not a string pointer;
    // LoadImage copies the icon resource and returns an owned handle.
    super::icons::Icon::from_native(unsafe {
        W::LoadImageW(
            instance.0,
            1usize as *const u16,
            W::IMAGE_ICON,
            size,
            size,
            0,
        ) as W::HICON
    })
}
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn destroy_icon(icon: super::icons::Icon) {
    // SAFETY: Windows validates an icon handle; it is never a Rust pointer.
    unsafe { W::DestroyIcon(icon.raw()) };
}
pub fn taskbar() -> Option<(u32, RECT)> {
    // SAFETY: APPBARDATA is POD, cbSize gives its exact initialized size.
    unsafe {
        let mut data: Shell::APPBARDATA = zeroed();
        data.cbSize = size_of::<Shell::APPBARDATA>() as u32;
        (Shell::SHAppBarMessage(Shell::ABM_GETTASKBARPOS, &mut data) != 0)
            .then_some((data.uEdge, data.rc))
    }
}

/// A possibly foreign running instance. It cannot be converted to Hwnd or
/// an application posting capability. Its sole operation preserves the
/// handover's AllowSetForegroundWindow -> WM_COMMAND(menu ID, 0) sequence.
pub struct RunningInstance(HWND);
impl RunningInstance {
    pub fn activate(self, menu_id: u16) {
        // SAFETY: The foreground permission is a process selector; the
        // fixed WM_COMMAND shape is pointer-free for any receiver. No
        // SetForegroundWindow was made on this handle in origin/main.
        unsafe {
            W::AllowSetForegroundWindow(W::ASFW_ANY);
            W::PostMessageW(self.0, W::WM_COMMAND, menu_id as usize, 0);
        }
    }
}
pub fn find(class: &[u16]) -> Option<RunningInstance> {
    let class = wide(class);
    // SAFETY: The class string is terminated and live; title is unrestricted.
    let hwnd = unsafe { W::FindWindowW(class.as_ptr(), null()) };
    (!hwnd.is_null()).then_some(RunningInstance(hwnd))
}
pub fn register_message(name: &[u16]) -> u32 {
    let name = wide(name);
    // SAFETY: The NUL-terminated name lives through registration.
    unsafe { W::RegisterWindowMessageW(name.as_ptr()) }
}
pub fn timer(hwnd: impl Into<Hwnd>, id: usize, interval: u32) {
    // SAFETY: The null callback produces only numeric WM_TIMER(timer ID, 0).
    // This is pointer-free for any receiver; no TIMERPROC can be forged.
    // Windows owns timer delivery/removal. Even a queued old timer message
    // contains no Rust data or executable callback if its HWND is recycled.
    unsafe { W::SetTimer(hwnd.into().0, id, interval, None) };
}
pub fn kill_timer(hwnd: impl Into<Hwnd>, id: usize) {
    // SAFETY: Both window and timer ID are validated by Windows.
    unsafe { W::KillTimer(hwnd.into().0, id) };
}
pub fn quit() {
    // SAFETY: Posts the current thread's pointer-free quit message.
    unsafe { W::PostQuitMessage(0) };
}
pub fn message_loop() {
    // SAFETY: MSG is POD and filled by GetMessage; only the original queue
    // message is dispatched. No borrow or lock spans re-entrant handlers.
    unsafe {
        let mut message: W::MSG = zeroed();
        while W::GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            W::TranslateMessage(&message);
            W::DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hwnd(value: usize) -> Hwnd {
        Hwnd(std::ptr::without_provenance_mut(value))
    }
    fn message(hwnd: Hwnd, id: u64) -> Msg {
        Msg {
            hwnd,
            subclass: Some(id),
            forwarded: Cell::new(false),
            id: W::WM_CHAR,
            wp: 65,
            lp: 0,
            _thread: PhantomData,
        }
    }
    #[test]
    fn forwarding_is_bound_to_window_installation_thread_and_single_message() {
        let a = hwnd(1);
        let mut owner = subclass_with(a, |_| 42).unwrap();
        let token = message(a, owner.id);
        assert_eq!(original_for(&token), Some(42));
        assert_eq!(original_for(&message(hwnd(2), owner.id)), None);
        assert_eq!(original_for(&message(a, owner.id + 1)), None);
        token.forwarded.set(true);
        assert_eq!(original_for(&token), None);
        assert!(subclass_with(a, |_| panic!("duplicate subclass reached Win32")).is_none());
        let id = owner.id;
        assert!(
            std::thread::spawn(move || original_for(&message(hwnd(1), id)))
                .join()
                .unwrap()
                .is_none()
        );
        owner.remove_with(|window, original| {
            assert_eq!(window, a.0);
            assert_eq!(original, 42);
        });
        assert_eq!(original_for(&message(a, id)), None);
    }
    struct Destroy;
    impl WindowProc for Destroy {
        fn handle(_: Hwnd, msg: &Msg) -> LRESULT {
            assert_eq!(original_for(msg), Some(42));
            assert_eq!(forward_subclass_with(msg, |_| 7), Some(7));
            assert_eq!(original_for(msg), None);
            assert_eq!(
                forward_subclass_with(msg, |_| panic!("forwarded destruction twice")),
                None
            );
            assert_eq!(
                original_for(&message(msg.hwnd, msg.subclass.unwrap())),
                None,
                "native destruction remained callable until the handler returned"
            );
            7
        }
    }
    #[test]
    fn native_destruction_invalidates_before_owner_drop_or_handle_reuse() {
        let a = hwnd(3);
        let mut owner = subclass_with(a, |_| 42).unwrap();
        // SAFETY: This private test token has no pointer payload and its safe
        // handler only checks registry state; no native window is created.
        let result = unsafe { subclass_trampoline::<Destroy>(a.0, W::WM_NCDESTROY, 0, 0) };
        assert_eq!(result, 7);
        assert_eq!(original_for(&message(a, owner.id)), None);
        owner.remove_with(|_, _| panic!("restored a destroyed window"));
        let mut reused = subclass_with(a, |_| 43).unwrap();
        assert_eq!(original_for(&message(a, owner.id)), None);
        assert_eq!(original_for(&message(a, reused.id)), Some(43));
        reused.remove_with(|_, _| {});
    }
    #[test]
    fn posting_tokens_cross_threads_without_reconstructing_a_window() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<PostTarget>();
        send_sync::<PostOffice>();
        let office = PostOffice::new();
        assert!(office.get().is_none());
        assert!(hwnd(4).post_target().is_none());
        let target = posting::created(hwnd(4).0).unwrap();
        office.set(Some(target));
        assert_eq!(office.get().unwrap(), target);
        office.set(None);
        assert!(office.get().is_none());
        posting::destroyed(hwnd(4).0);
    }

    thread_local! {
        static RECEIVED: RefCell<Vec<(u32, WPARAM, LPARAM)>> = const { RefCell::new(Vec::new()) };
    }
    struct PostingProc;
    impl WindowProc for PostingProc {
        fn handle(hwnd: Hwnd, msg: &Msg) -> LRESULT {
            if (W::WM_APP..W::WM_APP + 256).contains(&msg.id()) {
                RECEIVED.with(|r| r.borrow_mut().push((msg.id(), msg.wparam(), msg.lparam())));
                return 0;
            }
            if msg.id() == W::WM_NCDESTROY {
                // Removal happens before calling user code, which can post
                // or pump a nested message loop without retaining a lock.
                assert!(hwnd.post_target().is_none());
            }
            def_proc(msg)
        }
    }
    struct Hidden(Hwnd);
    impl Drop for Hidden {
        fn drop(&mut self) {
            destroy(self.0);
        }
    }
    fn message_window<P: WindowProc>() -> Hwnd {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "rzsys-post-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let name = wide(name.as_str());
        let instance = module();
        register::<P>(&name, instance, 0, None);
        // HWND_MESSAGE plus no WS_VISIBLE: this window has no desktop UI.
        create(
            0,
            &name,
            &[0],
            0,
            0,
            0,
            0,
            0,
            Hwnd(W::HWND_MESSAGE),
            instance,
        )
    }
    fn hidden_message_window() -> Hidden {
        let hwnd = message_window::<PostingProc>();
        assert!(!hwnd.is_null());
        Hidden(hwnd)
    }
    #[test]
    fn thread_exit_revokes_a_real_window_without_explicit_destruction() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (send, receive) = std::sync::mpsc::channel();
        let (release, wait_release) = std::sync::mpsc::channel();
        let creator = std::thread::spawn(move || {
            let window = hidden_message_window();
            let result = (
                window.0 .0 as usize,
                window.0.post_target().unwrap(),
                posting::thread_key().unwrap(),
            );
            send.send(result).unwrap();
            wait_release.recv().unwrap();
            std::mem::forget(window); // exercise Windows' implicit exit cleanup
        });
        let (raw, target, owner) = receive.recv().unwrap();
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let (ready, wait_ready) = std::sync::mpsc::channel();
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let done = done.clone();
                let ready = ready.clone();
                std::thread::spawn(move || {
                    post(target, W::WM_APP + 7, 17, 23);
                    ready.send(()).unwrap();
                    while !done.load(Ordering::Acquire) {
                        post(target, W::WM_APP + 7, 17, 23);
                    }
                })
            })
            .collect();
        for _ in 0..2 {
            wait_ready.recv().unwrap();
        }
        release.send(()).unwrap();
        creator.join().unwrap(); // normal teardown must revoke despite posters
        done.store(true, Ordering::Release);
        for worker in workers {
            worker.join().unwrap();
        }
        // SAFETY: IsWindow only queries an opaque numeric native handle.
        assert_eq!(unsafe { W::IsWindow(raw as HWND) }, 0);
        assert!(!posting::alive(target));
        assert!(!posting::posting_allowed(target));
        assert_eq!(posting::thread_entry_count(owner), 0);
        post(target, W::WM_APP + 7, 17, 23);
    }
    #[test]
    fn process_exit_does_not_wait_for_terminated_posters() {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        const CHILD: &str = "RZSYS_TEST_EXIT_POSTERS";
        if let Ok(mode) = std::env::var(CHILD) {
            let window = hidden_message_window();
            let target = window.0.post_target().unwrap();
            let (ready, receive) = std::sync::mpsc::channel();
            let count = if mode == "held" {
                std::thread::spawn(move || posting::hold_post_for_process_exit(target, ready));
                1
            } else {
                let count = mode.parse::<usize>().unwrap();
                for _ in 0..count {
                    let ready = ready.clone();
                    std::thread::spawn(move || {
                        post(target, W::WM_APP + 7, 17, 23);
                        ready.send(()).unwrap();
                        loop {
                            post(target, W::WM_APP + 7, 17, 23);
                        }
                    });
                }
                count
            };
            for _ in 0..count {
                receive.recv().unwrap();
            }
            if mode != "held" {
                drop(window);
            }
            // Exercise ExitProcess's ordering: other threads die first, then
            // this thread's TLS destructors run. No desktop window is shown.
            std::process::exit(0);
        }
        let mut failures = 0;
        for (mode, runs) in [("1", 40), ("2", 40), ("held", 1)] {
            let mut hangs = 0;
            for _ in 0..runs {
                let mut child = Command::new(std::env::current_exe().unwrap())
                    .arg("process_exit_does_not_wait_for_terminated_posters")
                    .env(CHILD, mode)
                    .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                let deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    if let Some(status) = child.try_wait().unwrap() {
                        failures += usize::from(!status.success());
                        break;
                    }
                    if Instant::now() >= deadline {
                        child.kill().unwrap();
                        child.wait().unwrap();
                        hangs += 1;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            println!("process exit ({mode}): {hangs}/{runs} hung");
            failures += hangs;
        }
        assert_eq!(failures, 0, "process-exit child failed or timed out");
    }
    struct NoLateHandler;
    impl WindowProc for NoLateHandler {
        fn handle(_: Hwnd, _: &Msg) -> LRESULT {
            panic!("application callback during thread teardown")
        }
    }
    struct CreateAtExit {
        rejected: bool,
        outcome: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }
    impl Drop for CreateAtExit {
        fn drop(&mut self) {
            if self.rejected {
                // Exercise the post-guard state regardless of this TLS
                // backend's destructor order (which need not be LIFO).
                posting::retire_current_thread();
            }
            let rejected = posting::closing();
            let hwnd = if rejected {
                message_window::<NoLateHandler>()
            } else {
                message_window::<PostingProc>()
            };
            self.outcome.store(
                hwnd.is_null() == rejected,
                std::sync::atomic::Ordering::Release,
            );
            // Deliberately no DestroyWindow: the thread guard must cover
            // a window enrolled by a destructor that runs before it, too.
        }
    }
    thread_local! {
        static CREATE_AT_EXIT: RefCell<Option<CreateAtExit>> = const { RefCell::new(None) };
    }
    #[test]
    fn teardown_creation_is_either_revoked_or_refused_without_resurrecting_tls() {
        use std::sync::atomic::{AtomicBool, Ordering};
        for rejected in [false, true] {
            let outcome = std::sync::Arc::new(AtomicBool::new(false));
            let result = outcome.clone();
            let owner = std::thread::spawn(move || {
                // Do not assume a TLS destructor order. Vary initialization
                // and explicitly cover the post-guard state as well.
                if rejected {
                    CREATE_AT_EXIT.with(|_| {});
                }
                let parent = hidden_message_window();
                if !rejected {
                    CREATE_AT_EXIT.with(|_| {});
                }
                CREATE_AT_EXIT
                    .with(|slot| *slot.borrow_mut() = Some(CreateAtExit { rejected, outcome }));
                std::mem::forget(parent);
                posting::thread_key().unwrap()
            })
            .join()
            .unwrap();
            assert!(result.load(Ordering::Acquire));
            assert_eq!(posting::thread_entry_count(owner), 0);
        }
    }
    struct FirstCreateAtExit(std::sync::mpsc::Sender<Option<(PostTarget, posting::ThreadKey)>>);
    impl Drop for FirstCreateAtExit {
        fn drop(&mut self) {
            let hwnd = message_window::<PostingProc>();
            let result = hwnd.post_target().zip(posting::thread_key());
            let _ = self.0.send(result);
        }
    }
    thread_local! {
        static FIRST_CREATE_AT_EXIT: RefCell<Option<FirstCreateAtExit>> = const { RefCell::new(None) };
    }
    #[test]
    fn first_enrollment_in_an_early_tls_destructor_also_gets_revoked() {
        // Earlier passes can register the guard for a later pass; the final
        // GNU TLS pass exclusion is documented beside posting's safety model.
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            FIRST_CREATE_AT_EXIT.with(|slot| *slot.borrow_mut() = Some(FirstCreateAtExit(send)));
        })
        .join()
        .unwrap();
        let (target, owner) = receive.recv().unwrap().expect("late first enrollment");
        assert!(!posting::posting_allowed(target));
        assert_eq!(posting::thread_entry_count(owner), 0);
    }
    #[test]
    fn native_destruction_still_revokes_when_teardown_flag_precedes_guard_drop() {
        std::thread::spawn(|| {
            let parent = hidden_message_window();
            let target = parent.0.post_target().unwrap();
            let font = super::super::gdi::create_font(12, 400, false, "Segoe UI");
            let (edit, owner) = create_edit::<ForwardEdit>(
                &[0],
                W::WS_CHILD,
                0,
                0,
                0,
                0,
                parent.0,
                module(),
                &font,
            );
            let mut owner = owner.unwrap();
            let thread = posting::thread_key().unwrap();
            posting::mark_closing();
            // Model a closing/unavailable flag before the guard gets its
            // turn in the TLS destructor list. Both paths must still revoke.
            destroy(edit);
            owner.remove_with(|_, _| panic!("restored an already destroyed edit"));
            drop(parent);
            assert!(!posting::posting_allowed(target));
            assert_eq!(posting::thread_entry_count(thread), 0);
        })
        .join()
        .unwrap();
    }
    struct ExitEdit {
        _subclass: Subclass,
        _font: super::super::gdi::Font,
    }
    thread_local! {
        static EXIT_EDIT: RefCell<Option<ExitEdit>> = const { RefCell::new(None) };
    }
    struct ForwardEdit;
    impl WindowProc for ForwardEdit {
        fn handle(_: Hwnd, msg: &Msg) -> LRESULT {
            forward_subclass(msg)
        }
    }
    #[test]
    fn discarded_subclass_metadata_cannot_restart_installation_ids() {
        std::thread::spawn(|| {
            let parent = hidden_message_window();
            let font = super::super::gdi::create_font(12, 400, false, "Segoe UI");
            let (edit, owner) = create_edit::<ForwardEdit>(
                &[0],
                W::WS_CHILD,
                0,
                0,
                0,
                0,
                parent.0,
                module(),
                &font,
            );
            let mut owner = owner.unwrap();
            // Model a backend resetting this key after dropping its value.
            let metadata = SUBCLASSES.with(|slot| std::mem::take(&mut *slot.borrow_mut()));
            drop(metadata);
            assert!(subclass_with(edit, |_| panic!("reinstalled after metadata Drop")).is_none());
            owner.remove_with(|_, _| panic!("stale owner restored a new installation"));
            destroy(edit);
        })
        .join()
        .unwrap();
    }
    #[test]
    fn subclass_owner_can_drop_after_its_registry_in_either_guard_order() {
        for owner_first in [false, true] {
            let owner = std::thread::spawn(move || {
                if owner_first {
                    EXIT_EDIT.with(|_| {});
                }
                let parent = hidden_message_window();
                if !owner_first {
                    EXIT_EDIT.with(|_| {});
                }
                let font = super::super::gdi::create_font(12, 400, false, "Segoe UI");
                let (edit, subclass) = create_edit::<ForwardEdit>(
                    &[0],
                    W::WS_CHILD,
                    0,
                    0,
                    0,
                    0,
                    parent.0,
                    module(),
                    &font,
                );
                assert!(!edit.is_null());
                EXIT_EDIT.with(|slot| {
                    *slot.borrow_mut() = Some(ExitEdit {
                        _subclass: subclass.unwrap(),
                        _font: font,
                    })
                });
                std::mem::forget(parent);
                posting::thread_key().unwrap()
            })
            .join()
            .unwrap();
            assert_eq!(posting::thread_entry_count(owner), 0);
        }
    }
    #[test]
    fn only_live_ordinary_windows_receive_application_posts_and_hook_notifications() {
        RECEIVED.with(|r| r.borrow_mut().clear());
        let window = hidden_message_window();
        let target = window.0.post_target().unwrap();
        // Native EDIT is created through the same create API, but its proc
        // is not our ordinary trampoline and cannot mint a capability.
        let edit = create(
            0,
            &[69, 68, 73, 84, 0],
            &[0],
            W::WS_CHILD,
            0,
            0,
            0,
            0,
            window.0,
            module(),
        );
        assert!(!edit.is_null());
        assert!(edit.post_target().is_none());
        assert_eq!(parent(edit).post_target(), Some(target));
        edit.post(W::WM_APP, usize::MAX, -1); // refused, not sent to EDIT
        std::thread::spawn(move || post(target, W::WM_APP + 255, 17, -23))
            .join()
            .unwrap();
        window.0.post(W::WM_APP + 1, 31, -47);
        super::super::post_hook_done(target);
        super::super::post_key_captured(target, 0x66, 7);
        super::super::pump_pending();
        RECEIVED.with(|r| {
            assert_eq!(
                *r.borrow(),
                [
                    (W::WM_APP + 255, 17, -23),
                    (W::WM_APP + 1, 31, -47),
                    (super::super::WM_HOOK_DONE, 0, 0),
                    (super::super::WM_KEY_CAPTURED, 0x66, 7),
                ]
            )
        });
        destroy(edit);
        drop(window);
        post(target, W::WM_APP + 2, 1, 2); // invalidated, never a thread post
        let replacement = hidden_message_window();
        assert_ne!(replacement.0.post_target(), Some(target));
        post(target, W::WM_APP + 2, 3, 4);
        super::super::pump_pending();
        RECEIVED.with(|r| assert_eq!(r.borrow().len(), 4));
    }

    struct RejectCreate;
    impl WindowProc for RejectCreate {
        fn handle(hwnd: Hwnd, _: &Msg) -> LRESULT {
            assert!(hwnd.post_target().is_some());
            0
        }
    }
    #[test]
    fn rejected_creation_cannot_leave_a_posting_capability_registered() {
        let window = hwnd(0x100);
        // SAFETY: The private safe handler reads no pointer payload or native
        // state. This synthetic callback only exercises registry lifetime.
        let result = unsafe { trampoline::<RejectCreate>(window.0, W::WM_NCCREATE, 0, 0) };
        assert_eq!(result, 0);
        assert!(window.post_target().is_none());
    }
}
