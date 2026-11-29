//! Low-level keyboard capture. Hooks and callbacks stay on their installing thread.

use std::cell::Cell;
use std::marker::PhantomData;
use std::ptr::null_mut;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT,
    WH_KEYBOARD_LL,
};

/// A copy of the fields Windows supplies for a low-level key event.
#[derive(Clone, Copy)]
pub struct KeyboardEvent {
    pub vk_code: u32,
    pub scan_code: u32,
    pub flags: u32,
    pub time: u32,
}

type KeyCallback = fn(KeyboardEvent) -> bool;
#[derive(Clone, Copy)]
enum Slot {
    Empty,
    Installing,
    Active { bank: usize, callback: KeyCallback },
}
struct CallbackSlot(Cell<Slot>);
impl CallbackSlot {
    fn get(&self) -> Slot {
        self.0.get()
    }
    fn set(&self, slot: Slot) {
        self.0.set(slot);
    }
}
impl Drop for CallbackSlot {
    fn drop(&mut self) {
        // A GNU TLS key may be initialized again after this destructor.
        // Latch teardown first: an empty resurrected slot must not permit
        // another hook while an owner in different TLS still holds the old one.
        super::posting::mark_closing();
    }
}
thread_local! {
    static CALLBACK: CallbackSlot = {
        let _ = super::posting::thread_key();
        CallbackSlot(Cell::new(Slot::Empty))
    };
}

/// The single owned keyboard-hook installation on this thread. A separate
/// install is refused until this owner is removed; explicit replacement
/// preserves the application's SetWindowsHookExW-then-UnhookWindowsHookEx order.
/// Windows can remove a low-level hook early on timeout and removes it at
/// thread exit. The native trampoline is static, retains no Rust pointer, and
/// refuses application callbacks once orderly TLS teardown has started. An
/// already-running callback holds only a copied fn pointer/event, not a TLS
/// borrow. Forced thread termination is the unsupported interference described
/// at posting's thread guard; it is not exposed by rzsys.
pub struct KeyboardHook {
    handle: HHOOK,
    bank: usize,
    _thread: PhantomData<Rc<()>>,
}

impl KeyboardHook {
    pub fn install(callback: KeyCallback) -> Option<Self> {
        Self::install_with(callback, install_native)
    }
    fn install_with(callback: KeyCallback, install: impl FnOnce(usize) -> HHOOK) -> Option<Self> {
        super::posting::thread_key()?;
        let reserved = CALLBACK.with(|slot| {
            if !matches!(slot.get(), Slot::Empty) {
                return false;
            }
            slot.set(Slot::Installing);
            true
        });
        if !reserved {
            return None;
        }
        let handle = install(0);
        if handle.is_null() {
            CALLBACK.with(|slot| slot.set(Slot::Empty));
            return None;
        }
        // Publish only after successful installation. No TLS borrow spans
        // user callbacks or a potentially re-entrant native call.
        CALLBACK.with(|slot| slot.set(Slot::Active { bank: 0, callback }));
        Some(Self {
            handle,
            bank: 0,
            _thread: PhantomData,
        })
    }

    pub fn replace(self, callback: KeyCallback) -> Option<Self> {
        self.replace_with(callback, install_native, unhook_native)
    }
    fn replace_with(
        mut self,
        callback: KeyCallback,
        install: impl FnOnce(usize) -> HHOOK,
        unhook: impl FnOnce(HHOOK),
    ) -> Option<Self> {
        super::posting::thread_key()?;
        let bank = 1 - self.bank;
        // As on origin/main: install the new hook, then remove the old hook
        // even if installation failed. Different trampoline banks ensure the
        // unpublished new hook cannot dispatch the old callback a second time.
        let handle = install(bank);
        self.remove_with(unhook);
        if handle.is_null() {
            return None;
        }
        CALLBACK.with(|slot| slot.set(Slot::Active { bank, callback }));
        Some(Self {
            handle,
            bank,
            _thread: PhantomData,
        })
    }
    fn remove_with(&mut self, unhook: impl FnOnce(HHOOK)) {
        if !self.handle.is_null() {
            unhook(self.handle);
            self.handle = null_mut();
            let _ = CALLBACK.try_with(|slot| slot.set(Slot::Empty));
        }
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        if super::posting::process_shutdown() {
            return;
        }
        self.remove_with(unhook_native);
    }
}
fn install_native(bank: usize) -> HHOOK {
    let procedure = if bank == 0 {
        trampoline::<0>
    } else {
        trampoline::<1>
    };
    // SAFETY: Both static trampolines have the required ABI and are invoked
    // on the installing thread. The owner removes the returned native hook.
    unsafe {
        SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(procedure),
            GetModuleHandleW(null_mut()),
            0,
        )
    }
}
fn unhook_native(handle: HHOOK) {
    // SAFETY: Only successful hook installation constructs the owned handle;
    // Windows tolerates a hook already removed by LowLevelHooksTimeout.
    unsafe { UnhookWindowsHookEx(handle) };
}
fn dispatch(bank: usize, event: KeyboardEvent) -> bool {
    if super::posting::closing() {
        return false;
    }
    let callback = CALLBACK
        .try_with(|slot| match slot.get() {
            Slot::Active {
                bank: active,
                callback,
            } if bank == active => Some(callback),
            _ => None,
        })
        .ok()
        .flatten();
    callback.is_some_and(|callback| callback(event))
}
unsafe extern "system" fn trampoline<const BANK: usize>(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        // SAFETY: WH_KEYBOARD_LL supplies a live KBDLLHOOKSTRUCT for HC_ACTION.
        let key = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let event = KeyboardEvent {
            vk_code: key.vkCode,
            scan_code: key.scanCode,
            flags: key.flags,
            time: key.time,
        };
        if dispatch(BANK, event) {
            return 1;
        }
    }
    // SAFETY: Forward the original OS hook arguments; no Rust borrow is held.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

/// Keyboard capture messages owned by the settings window.
pub const WM_KEY_CAPTURED: u32 = 0x8000 + 22;
pub const WM_HOOK_DONE: u32 = 0x8000 + 23;

/// These numeric WM_APP notifications use the same live ordinary-window
/// capability as worker posts. A native control cannot supply the target.
pub fn post_hook_done(target: super::window::PostTarget) {
    super::window::post(target, WM_HOOK_DONE, 0, 0);
}

pub fn post_key_captured(target: super::window::PostTarget, usage: u8, modifiers: u8) {
    super::window::post(target, WM_KEY_CAPTURED, usage as usize, modifiers as isize);
}

pub fn async_key_down(vk: i32) -> bool {
    // SAFETY: GetAsyncKeyState takes a numeric virtual-key code.
    unsafe { GetAsyncKeyState(vk) < 0 }
}

pub fn tick_count() -> u32 {
    // SAFETY: GetTickCount has no pointer arguments or ownership requirements.
    unsafe { GetTickCount() }
}

#[cfg(test)]
mod tests {
    use super::*;
    thread_local! {
        static A: Cell<usize> = const { Cell::new(0) };
        static B: Cell<usize> = const { Cell::new(0) };
    }
    fn a(_: KeyboardEvent) -> bool {
        A.with(|n| n.set(n.get() + 1));
        true
    }
    fn b(_: KeyboardEvent) -> bool {
        B.with(|n| n.set(n.get() + 1));
        true
    }
    fn event() -> KeyboardEvent {
        KeyboardEvent {
            vk_code: 65,
            scan_code: 30,
            flags: 0,
            time: 1,
        }
    }
    fn reset() {
        CALLBACK.with(|slot| slot.set(Slot::Empty));
        A.with(|n| n.set(0));
        B.with(|n| n.set(0));
    }
    fn handle(value: usize) -> HHOOK {
        std::ptr::without_provenance_mut(value)
    }

    #[test]
    fn independent_install_cannot_replace_an_existing_callback() {
        reset();
        let mut hook = KeyboardHook::install_with(a, |_| {
            assert!(!dispatch(0, event()), "callback published before success");
            handle(1)
        })
        .unwrap();
        let second = KeyboardHook::install_with(b, |_| panic!("second install reached Win32"));
        assert!(second.is_none());
        assert!(dispatch(0, event()));
        assert_eq!(A.with(Cell::get), 1);
        assert_eq!(B.with(Cell::get), 0);
        hook.remove_with(|h| assert_eq!(h, handle(1)));
        assert!(!dispatch(0, event()));
        assert!(KeyboardHook::install_with(b, |_| null_mut()).is_none());
        assert!(!dispatch(0, event()));
    }
    #[test]
    fn teardown_refuses_installation_and_does_not_call_app_tls() {
        std::thread::spawn(|| {
            reset();
            let mut hook = KeyboardHook::install_with(a, |_| handle(1)).unwrap();
            assert!(dispatch(0, event()));
            // The metadata's Drop can precede its owner and the thread guard.
            drop(CallbackSlot(Cell::new(Slot::Empty)));
            assert!(!dispatch(0, event()));
            assert!(
                KeyboardHook::install_with(b, |_| panic!("installed during teardown")).is_none()
            );
            hook.remove_with(|h| assert_eq!(h, handle(1)));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn explicit_replacement_keeps_install_then_unhook_and_dispatches_once() {
        reset();
        let hook = KeyboardHook::install_with(a, |_| handle(1)).unwrap();
        let calls = std::cell::RefCell::new(Vec::new());
        let hook = hook
            .replace_with(
                b,
                |bank| {
                    calls.borrow_mut().push("install");
                    assert_eq!(bank, 1);
                    assert!(dispatch(0, event()));
                    assert!(
                        !dispatch(1, event()),
                        "unpublished new hook dispatched twice"
                    );
                    handle(2)
                },
                |old| {
                    calls.borrow_mut().push("unhook");
                    assert_eq!(old, handle(1));
                },
            )
            .unwrap();
        assert_eq!(*calls.borrow(), ["install", "unhook"]);
        assert!(!dispatch(0, event()));
        assert!(dispatch(1, event()));
        assert_eq!(A.with(Cell::get), 1);
        assert_eq!(B.with(Cell::get), 1);
        // origin/main removed the old hook even when the replacement failed.
        let failed = hook.replace_with(
            a,
            |_| {
                calls.borrow_mut().push("failed install");
                null_mut()
            },
            |old| {
                calls.borrow_mut().push("unhook");
                assert_eq!(old, handle(2));
            },
        );
        assert!(failed.is_none());
        assert_eq!(
            *calls.borrow(),
            ["install", "unhook", "failed install", "unhook"]
        );
        assert!(!dispatch(1, event()));
        let mut fresh = KeyboardHook::install_with(a, |_| handle(3)).unwrap();
        fresh.remove_with(|_| {});
    }
}
