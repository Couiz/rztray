//! Safe window and input primitives for the tray application.

#[cfg(test)]
mod compile_checks;
pub mod gdi;
pub mod icons;
mod keyboard;
mod posting;
pub mod shell;
pub mod window;

/// Dispatch all messages already in the installing thread's queue. The OS
/// supplies the message tokens; safe callers cannot forge a pointer payload.
pub fn pump_pending() -> bool {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    // SAFETY: MSG is a POD output structure and PeekMessage initializes it.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut any = false;
    // SAFETY: The queue fills msg; its original arguments are forwarded only
    // while the OS-issued message remains live. No borrow spans dispatch.
    unsafe {
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            any = true;
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    any
}
pub use keyboard::{
    async_key_down, post_hook_done, post_key_captured, tick_count, KeyboardEvent, KeyboardHook,
    WM_HOOK_DONE, WM_KEY_CAPTURED,
};
