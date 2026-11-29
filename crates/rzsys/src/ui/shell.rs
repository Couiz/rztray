//! Session ownership, notification icons, device notifications and popup menus.
use super::window::Hwnd;
use super::{posting, window::PostTarget};
use std::mem::{size_of, zeroed};
use std::ptr::null;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, RECT};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::{Shell as S, WindowsAndMessaging as W};

pub struct InstanceMutex(HANDLE);
impl InstanceMutex {
    pub fn first(name: &[u16]) -> Option<Self> {
        let name = crate::wide(name);
        // SAFETY: The mutex name is terminated and live. The returned handle
        // is owned; ERROR_ALREADY_EXISTS follows the original last-error check.
        unsafe {
            let mutex = CreateMutexW(null(), 0, name.as_ptr());
            if crate::last_error() == ERROR_ALREADY_EXISTS {
                if !mutex.is_null() {
                    CloseHandle(mutex);
                }
                None
            } else {
                Some(Self(mutex))
            }
        }
    }
}
impl Drop for InstanceMutex {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Only CreateMutexW constructs this owned handle.
            unsafe { CloseHandle(self.0) };
        }
    }
}

pub struct Notification(W::HDEVNOTIFY);
// Only the native subscription handle survives registration: Windows copies
// the filter and supplies live standard WM_DEVICECHANGE structures. A late
// notification, even to a recycled HWND, follows that system-message contract
// rather than an arbitrary private pointer protocol. No Rust borrow/callback
// is retained. Drop unregisters the subscription, independently of app TLS.
impl Notification {
    /// The OS generates standard WM_DEVICECHANGE with OS-owned, sized
    /// DEV_BROADCAST payloads, not a caller-selected private message/pointer.
    /// Those buffers are valid during dispatch and are decoded inside Msg.
    pub fn register(hwnd: impl Into<Hwnd>, class: GUID) -> Self {
        // SAFETY: The fully initialized filter has its exact size and the OS
        // copies it during registration. Window callbacks are OS messages.
        unsafe {
            let mut filter: W::DEV_BROADCAST_DEVICEINTERFACE_W = zeroed();
            filter.dbcc_size = size_of::<W::DEV_BROADCAST_DEVICEINTERFACE_W>() as u32;
            filter.dbcc_devicetype = W::DBT_DEVTYP_DEVICEINTERFACE;
            filter.dbcc_classguid = class;
            Self(W::RegisterDeviceNotificationW(
                hwnd.into().raw(),
                (&filter as *const W::DEV_BROADCAST_DEVICEINTERFACE_W).cast(),
                W::DEVICE_NOTIFY_WINDOW_HANDLE,
            ))
        }
    }
}
impl Drop for Notification {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Only RegisterDeviceNotificationW constructs this handle.
            unsafe { W::UnregisterDeviceNotification(self.0) };
        }
    }
}

pub fn fullscreen() -> bool {
    let mut state = 0;
    // SAFETY: state is writable for the synchronous shell query.
    unsafe {
        S::SHQueryUserNotificationState(&mut state) >= 0
            && matches!(
                state,
                S::QUNS_BUSY | S::QUNS_RUNNING_D3D_FULL_SCREEN | S::QUNS_PRESENTATION_MODE
            )
    }
}
pub fn icon_rect(hwnd: impl Into<Hwnd>) -> Option<RECT> {
    // SAFETY: Both structs are initialized with exact sizes; output is local.
    unsafe {
        let mut id: S::NOTIFYICONIDENTIFIER = zeroed();
        id.cbSize = size_of::<S::NOTIFYICONIDENTIFIER>() as u32;
        id.hWnd = hwnd.into().raw();
        id.uID = 1;
        let mut rect: RECT = zeroed();
        (S::Shell_NotifyIconGetRect(&id, &mut rect) >= 0).then_some(rect)
    }
}
/// Register numeric WM_APP shell callbacks only on a live ordinary rzsys
/// receiver, on its owning thread. The trampoline cancels any remaining icon
/// registration at WM_NCDESTROY, before its HWND can be reused. Explicit
/// NIM_DELETE remains in rztray's original WM_DESTROY position. The shell
/// supplies only the numeric icon ID and mouse notification code; these are
/// decoded as integers by the rzsys receiver, not by a native control.
pub fn notify_icon(
    target: PostTarget,
    action: u32,
    icon: super::icons::Icon,
    tip: &str,
    callback: u32,
) -> bool {
    assert!(matches!(action, S::NIM_ADD | S::NIM_MODIFY | S::NIM_DELETE));
    assert!((W::WM_APP..W::WM_APP + 256).contains(&callback));
    let Some(call) = posting::begin_icon(target, action != S::NIM_DELETE) else {
        return false;
    };
    let hwnd = call.hwnd;
    let result = notify_icon_native(hwnd, action, icon, tip, callback);
    posting::finished_icon(call, action == S::NIM_DELETE, result);
    if action != S::NIM_DELETE {
        if let Some(_reservation) = posting::late_icon_delete(target, hwnd) {
            // Never address a replacement's (HWND, 1) icon. The reservation
            // also prevents enrollment at that value during this pumping
            // call, without holding the registry mutex across shell IPC.
            notify_icon_native(hwnd, S::NIM_DELETE, super::icons::Icon::NONE, "", callback);
        }
    }
    result
}
fn notify_icon_native(
    hwnd: windows_sys::Win32::Foundation::HWND,
    action: u32,
    icon: super::icons::Icon,
    tip: &str,
    callback: u32,
) -> bool {
    // SAFETY: The sized notification struct contains only initialized fields,
    // an OS icon handle and an inline terminated tooltip. The shell copies it.
    unsafe {
        let mut data: S::NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<S::NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        if action != S::NIM_DELETE {
            data.uFlags = S::NIF_ICON | S::NIF_TIP | S::NIF_MESSAGE;
            data.uCallbackMessage = callback;
            data.hIcon = icon.raw();
            for (out, unit) in data.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
                *out = unit;
            }
        }
        S::Shell_NotifyIconW(action, &data) != 0
    }
}
pub(super) fn delete_icon_on_destroy(hwnd: windows_sys::Win32::Foundation::HWND) {
    // The destroying callback or orderly thread guard still owns this native
    // window; its value cannot yet have been recycled. No mutex spans IPC.
    notify_icon_native(hwnd, S::NIM_DELETE, super::icons::Icon::NONE, "", 0);
}

pub struct Menu(W::HMENU);
impl Menu {
    pub fn popup() -> Self {
        // SAFETY: Creates an owned popup-menu handle without pointer input.
        Self(unsafe { W::CreatePopupMenu() })
    }
    pub fn append(&self, flags: u32, id: usize, text: &str) {
        assert!(flags & !(W::MF_STRING | W::MF_GRAYED | W::MF_CHECKED | W::MF_SEPARATOR) == 0);
        let wide = crate::wide(text);
        // SAFETY: Only string/separator flags are admitted; the menu copies
        // the live terminated string. Owner-draw and bitmap pointers cannot
        // be supplied through this API.
        unsafe { W::AppendMenuW(self.0, flags, id, wide.as_ptr()) };
    }
    pub fn track(&self, hwnd: impl Into<Hwnd>, x: i32, y: i32) -> usize {
        // TrackPopupMenu produces standard menu messages with native menu
        // handles / OS-owned payloads. TPM_RETURNCMD returns the command as
        // an integer instead of sending a caller-selected command payload.
        // SAFETY: No user pointer is passed. The menu remains alive through
        // its nested message loop; this wrapper holds no app borrow or lock.
        unsafe {
            W::TrackPopupMenu(
                self.0,
                W::TPM_RETURNCMD | W::TPM_RIGHTBUTTON,
                x,
                y,
                0,
                hwnd.into().raw(),
                null(),
            ) as usize
        }
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: Only CreatePopupMenu constructs this owned menu handle.
        unsafe { W::DestroyMenu(self.0) };
    }
}
