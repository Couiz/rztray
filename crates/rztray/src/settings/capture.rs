//! Waiting for a key press for the key editor, through a low-level
//! keyboard hook, and keys typed as text.

use std::cell::RefCell;

use rzproto::Action;
use rzsys::ui::window::PostTarget;
use rzsys::ui::{self, KeyboardEvent, KeyboardHook};
use windows_sys::Win32::UI::WindowsAndMessaging::{LLKHF_EXTENDED, LLKHF_UP};

use super::selected;
use super::window::{invalidate, set_button, with};
use crate::editor;
use crate::i18n::{self, t};
use crate::model::{self, Held};

/// A low-level keyboard hook, installed only while a key is captured. The
/// window's own key messages never see the combinations Windows keeps for
/// itself (Win+D, Alt+Tab, Ctrl+Esc, Print Screen); the hook sees them
/// first and swallows them, so nothing else reacts while the user picks a
/// key. It hands the key to the window with a posted message and does no UI
/// work itself.
struct KeyHook {
    _handle: KeyboardHook,
    window: PostTarget,
    /// Waiting for a key. Once one is caught (or capture ends) the hook only
    /// waits for the swallowed keys to be released.
    capturing: bool,
    /// Modifiers held, followed from the hook's own events: keys it swallows
    /// never reach `GetKeyState`.
    modifiers: u8,
    /// Keys whose press was swallowed. Their release is swallowed too, so
    /// Windows never sees half a key press (a lone Win release would open
    /// Start).
    held: Vec<Held>,
}

/// Once capture is over, a swallowed key silent this long (no repeat, no
/// release) is taken as released: its release went where the hook could
/// not see it (the Ctrl+Alt+Del screen, a UAC prompt). Swallowed keys never
/// reach `GetAsyncKeyState`, so Windows cannot be asked instead.
const HELD_TIMEOUT_MS: u32 = 5000;

thread_local! {
    /// The keyboard hook, while it is installed.
    static HOOK: RefCell<Option<KeyHook>> = const { RefCell::new(None) };
}

impl KeyHook {
    /// Handles one key event; returns whether to swallow it.
    fn key(&mut self, k: &KeyboardEvent) -> bool {
        let up = k.flags & LLKHF_UP != 0;
        // The fake Left Ctrl that AltGr layouts send with Right Alt
        // (scan code 0x21D): part of AltGr, not a key or a Ctrl of its own.
        let fake = k.scan_code > 0xff;
        let scan = u8::try_from(k.scan_code).unwrap_or(0);
        let extended = k.flags & LLKHF_EXTENDED != 0;
        let bit = model::modifier_bit(scan, extended).filter(|_| !fake);
        if let Some(bit) = bit {
            if up {
                self.modifiers &= !bit;
            } else {
                self.modifiers |= bit;
            }
        }
        if !self.capturing {
            // Let go of keys whose release was missed, or the hook would
            // stay and swallow their next press.
            let before = self.held.len();
            self.modifiers &=
                !model::drop_stale(&mut self.held, k.time, HELD_TIMEOUT_MS, Some(k.vk_code));
            if self.held.len() < before && self.held.is_empty() {
                ui::post_hook_done(self.window);
            }
        }
        let held = self.held.iter().position(|h| h.vk == k.vk_code);
        if let Some(i) = held {
            self.held[i].time = k.time;
        }
        if up {
            let Some(i) = held else { return false };
            self.held.swap_remove(i);
            if !self.capturing && self.held.is_empty() {
                ui::post_hook_done(self.window);
            }
            return true;
        }
        if !self.capturing {
            // Repeats of a key still held from the capture.
            return held.is_some();
        }
        // A key Windows already saw go down (held before capture started)
        // is only repeating; its release must reach Windows. The hook runs
        // before the key's own state changes, so this is the state before.
        let repeat = held.is_some() || ui::async_key_down(k.vk_code as i32);
        if !repeat {
            self.held.push(Held {
                vk: k.vk_code,
                time: k.time,
                bit: bit.unwrap_or(0),
            });
        }
        if bit.is_some() || fake || repeat {
            return true;
        }
        let usage = model::scan_to_usage(scan, extended);
        if usage.is_some() {
            self.capturing = false;
        }
        ui::post_key_captured(self.window, usage.unwrap_or(0), self.modifiers);
        true
    }
}

fn key_hook(k: KeyboardEvent) -> bool {
    HOOK.with(|h| {
        h.try_borrow_mut()
            .ok()
            .and_then(|mut h| h.as_mut().map(|h| h.key(&k)))
    }) == Some(true)
}

/// Starts waiting for a key with a freshly installed hook. A hook still
/// there from the last capture (waiting for releases) is replaced, not
/// trusted: Windows removes a hook without telling when it once takes too
/// long (`LowLevelHooksTimeout`), and its handle would then catch nothing.
/// What it knew of held keys is kept, except keys silent too long: their
/// release was missed (the lock screen), and a modifier among them would
/// otherwise be added to the next key caught.
pub fn start_capture() {
    let Some(hwnd) = with(|s| s.capture.and_then(|_| s.hwnd.raw().post_target())).flatten() else {
        return;
    };
    let installed = HOOK.with(|h| {
        let Ok(mut h) = h.try_borrow_mut() else {
            return false;
        };
        // Moving the owner does not unhook it. replace() installs first and
        // removes the old hook second, under the same app-state borrow that
        // kept re-entrant callbacks inactive on origin/main.
        let old = h.take();
        let (handle, mut modifiers, mut held) = match old {
            Some(old) => (old._handle.replace(key_hook), old.modifiers, old.held),
            None => (KeyboardHook::install(key_hook), 0, Vec::new()),
        };
        let Some(handle) = handle else {
            return false;
        };
        let now = ui::tick_count();
        modifiers &= !model::drop_stale(&mut held, now, HELD_TIMEOUT_MS, None);
        *h = Some(KeyHook {
            _handle: handle,
            window: hwnd,
            capturing: true,
            modifiers,
            held,
        });
        true
    });
    if !installed {
        with(|s| {
            s.capture = None;
            *s.error_mut() = Some(t().cannot_hook_keyboard.into());
        });
        invalidate();
    }
}

/// Stops waiting for a key. The hook stays until the keys it swallowed are
/// released, unless `now` (the window is closing).
pub fn stop_capture(now: bool) {
    let hook = HOOK.with(|h| {
        let mut h = h.try_borrow_mut().ok()?;
        let k = h.as_mut()?;
        k.capturing = false;
        if now || k.held.is_empty() {
            h.take()
        } else {
            None
        }
    });
    drop(hook);
}

/// Ends the hook's capture once the window stopped capturing. Runs after
/// every message, so no way of leaving capture (a click elsewhere, another
/// page, a key assigned) leaves the hook behind.
pub fn sync_capture() {
    if with(|s| s.capture.is_none()) == Some(true) {
        stop_capture(false);
    }
}

/// The hook caught a key: `usage` 0 when it cannot be assigned.
pub fn key_captured(usage: u8, modifiers: u8) {
    let Some((kind, current)) = with(|s| Some((s.capture?, selected(s)?.clone()))).flatten() else {
        return;
    };
    if usage == 0 {
        with(|s| *s.error_mut() = Some(t().key_unassignable.into()));
        invalidate();
        return;
    }
    if model::cancels_capture(usage, modifiers) {
        with(|s| s.capture = None);
        invalidate();
        return;
    }
    let action = if kind == editor::KEY_TURBO {
        Action::KeyTurbo {
            modifiers,
            usage,
            rate: turbo_rate(&current),
        }
    } else {
        Action::Key { modifiers, usage }
    };
    with(|s| s.capture = None);
    invalidate();
    set_button(action);
}

/// Assigns keys typed into the key field; a bad combination shows why.
pub fn set_typed_keys(kind: usize, text: &str) {
    let Some(current) = with(|s| selected(s).cloned()).flatten() else {
        return;
    };
    match editor::typed_key(kind, text, turbo_rate(&current)) {
        Ok(action) => set_button(action),
        Err(e) => {
            with(|s| *s.error_mut() = Some(i18n::bad_keys(text.trim(), &e)));
            invalidate();
        }
    }
}

/// The rate a key turbo keeps when its keys change.
fn turbo_rate(current: &Action) -> u16 {
    match current {
        Action::KeyTurbo { rate, .. } => *rate,
        _ => editor::KEY_TURBO_RATE,
    }
}
