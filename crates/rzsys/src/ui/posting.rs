//! Application messages are numeric only for our own ordinary window classes.
//! A native control (including a subclassed EDIT) is not such a receiver.
//!
//! Process exit/abort ends all posters. Forced termination of an individual
//! Rust/UI thread that bypasses TLS cleanup is unsupported external interference.
//! Orderly thread revocation requires enrollment before the guard's TLS
//! destructor can be skipped. In particular, Windows GNU std limits key-based
//! TLS cleanup to five passes: first enrollment in the last pass can leave a
//! guard that never runs. That case is also unsupported. rztray cannot reach it:
//! it creates all windows on its main thread and none in TLS destructors.
use super::window::Hwnd;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::Threading::{
    TlsAlloc, TlsGetValue, TlsSetValue, TLS_OUT_OF_INDEXES,
};
use windows_sys::Win32::UI::WindowsAndMessaging as W;

/// A posting capability for one ordinary rzsys-trampoline window lifetime.
/// The identity is process-unique, never a reusable HWND. Copies all stop
/// working when WM_NCDESTROY or the creating thread's teardown removes the
/// registration. No allocation, native
/// query, or callback indirection is added to posting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PostTarget(usize);

/// Publication only: clearing this slot does not revoke existing copies.
/// They remain valid only until WM_NCDESTROY or thread teardown, independently
/// of publication. In particular, a later HWND reuse cannot revive them.
pub struct PostOffice(AtomicUsize);
impl PostOffice {
    pub const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }
    pub fn get(&self) -> Option<PostTarget> {
        let value = self.0.load(Ordering::Acquire);
        (value != 0).then_some(PostTarget(value))
    }
    pub fn set(&self, target: Option<PostTarget>) {
        self.0
            .store(target.map_or(0, |target| target.0), Ordering::Release);
    }
}
impl Default for PostOffice {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ThreadKey(usize);
struct Entry {
    target: PostTarget,
    hwnd: usize,
    thread: ThreadKey,
    tray_icon: bool,
    icon_epoch: usize,
}
struct Windows {
    next: usize,
    next_thread: usize,
    live: Vec<Entry>,
    late_deletes: Vec<usize>,
}
impl Windows {
    const fn new() -> Self {
        Self {
            next: 0,
            next_thread: 0,
            live: Vec::new(),
            late_deletes: Vec::new(),
        }
    }
    fn new_thread(&mut self) -> ThreadKey {
        self.next_thread = self
            .next_thread
            .checked_add(1)
            .expect("thread identity exhausted");
        ThreadKey(self.next_thread)
    }
    fn created(&mut self, hwnd: usize, thread: ThreadKey) -> Option<PostTarget> {
        if self.late_deletes.contains(&hwnd) {
            return None;
        }
        self.next = self.next.checked_add(1).expect("window identity exhausted");
        let target = PostTarget(self.next);
        self.live.push(Entry {
            target,
            hwnd,
            thread,
            tray_icon: false,
            icon_epoch: 0,
        });
        Some(target)
    }
    fn target(&self, hwnd: usize) -> Option<PostTarget> {
        self.live.iter().find(|e| e.hwnd == hwnd).map(|e| e.target)
    }
    fn remove(&mut self, target: PostTarget) -> Option<Entry> {
        if let Some(i) = self.live.iter().position(|e| e.target == target) {
            Some(self.live.swap_remove(i))
        } else {
            None
        }
    }
    fn with_target<R>(&self, target: PostTarget, post: impl FnOnce(usize) -> R) -> Option<R> {
        self.live
            .iter()
            .find(|e| e.target == target)
            .map(|e| post(e.hwnd))
    }
    fn remove_thread(&mut self, thread: ThreadKey) -> Vec<usize> {
        let mut icons = Vec::new();
        self.live.retain(|entry| {
            if entry.thread == thread {
                if entry.tray_icon {
                    icons.push(entry.hwnd);
                }
                false
            } else {
                true
            }
        });
        icons
    }
}
static WINDOWS: Mutex<Windows> = Mutex::new(Windows::new());
#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlDllShutdownInProgress() -> u8;
}
pub(super) fn process_shutdown() -> bool {
    // SAFETY: This parameter-free ntdll query reads process shutdown state;
    // ntdll remains loaded throughout DLL/TLS teardown. BOOLEAN is one byte.
    unsafe { RtlDllShutdownInProgress() != 0 }
}
fn windows() -> MutexGuard<'static, Windows> {
    WINDOWS.lock().unwrap_or_else(|e| e.into_inner())
}

// A Rust TLS Cell is not sufficient: Windows GNU's TLS backend can reset
// a destroyed key and let a later destructor initialize it again. This one
// process-owned native slot has no Rust destructor, so closing stays latched
// until Windows releases the native thread. Never free/reuse the slot: one
// bounded process-lifetime index prevents index ABA and needs no dead-thread
// map or heap allocation per closing marker.
static CLOSING_SLOT: OnceLock<u32> = OnceLock::new();
fn closing_slot() -> Option<u32> {
    let slot = *CLOSING_SLOT.get_or_init(|| {
        // SAFETY: Allocates a process-owned TLS index with no caller pointer.
        unsafe { TlsAlloc() }
    });
    (slot != TLS_OUT_OF_INDEXES).then_some(slot)
}
thread_local! {
    static THREAD: ThreadGuard = ThreadGuard(windows().new_thread());
}
struct ThreadGuard(ThreadKey);
impl Drop for ThreadGuard {
    fn drop(&mut self) {
        close_thread(self.0);
    }
}
fn close_thread(thread: ThreadKey) {
    // ExitProcess terminates other threads before running this thread's TLS
    // destructors. A killed poster may own WINDOWS forever; there are no
    // surviving posters or future HWND uses to protect, so do not lock at all.
    if process_shutdown() {
        return;
    }
    latch_closing();
    // The same exclusion as posting: no post can pass removal and then
    // reach a window Windows recycles during its implicit exit cleanup.
    // No dead-thread record is retained. Never access another Drop TLS.
    let icons = windows().remove_thread(thread);
    // Do not DestroyWindow here. The app already destroys its windows
    // explicitly; Windows reclaims a leaked window after orderly TLS
    // teardown, possibly without calling its procedure. Cancel remaining
    // shell registrations before that; no lock or user handler spans IPC.
    for hwnd in icons {
        super::shell::delete_icon_on_destroy(hwnd as HWND);
    }
}
pub(super) fn closing() -> bool {
    let Some(slot) = closing_slot() else {
        return true;
    };
    // SAFETY: The private process-owned slot is never freed. Its value is
    // only an opaque zero/one marker, never dereferenced as a Rust pointer.
    // TlsGetValue clears last-error. Audited rzsys callers capture GetLastError
    // immediately after the checked operation, with no intervening UI/message
    // dispatch call; window callbacks do not depend on an incoming last-error.
    !unsafe { TlsGetValue(slot) }.is_null()
}
fn latch_closing() {
    if let Some(slot) = closing_slot() {
        // SAFETY: Enrollment pre-warms this thread's slot, so setting the
        // marker during Drop needs no TLS expansion allocation. Index and
        // per-thread storage remain valid through native thread teardown.
        if unsafe { TlsSetValue(slot, std::ptr::without_provenance_mut(1)) } == 0 {
            // Losing the latch could resurrect registrations. Fail closed
            // without unwinding a TLS destructor on an unexpected OS failure.
            std::process::abort();
        }
    }
}
pub(super) fn thread_key() -> Option<ThreadKey> {
    if process_shutdown() || closing() {
        return None;
    }
    let slot = closing_slot()?;
    // SAFETY: Initialize any native TLS expansion storage before enrollment,
    // while failure can simply refuse the window/hook. This cannot reset a
    // closing marker: the preceding check and this call do not pump messages.
    if unsafe { TlsSetValue(slot, std::ptr::null_mut()) } == 0 {
        return None;
    }
    THREAD.try_with(|guard| guard.0).ok()
}

// SAFETY boundary for thread death: Rust return/unwinding runs this guard
// before Windows can recycle the thread's windows. New windows during/after
// its Drop are refused, using try_with rather than resurrecting destroyed TLS.
// As documented above, first enrollment during GNU std's final TLS destructor
// pass is excluded: the guard itself can then miss destruction. rztray never
// enrolls during TLS destruction, so its guard is already registered in time.
// Process exit/abort kills all Rust posters as well as this process's windows,
// so skipped destructors cannot produce a later post from this process.
// TerminateThread or foreign exit paths that bypass Rust cleanup may also
// abandon WINDOWS while locked. rzsys exposes neither; invoking them on a Rust/UI
// thread is unsupported external interference (or an unsafe bug elsewhere),
// not something a caller can do through these safe APIs.

/// Called only by the ordinary class trampoline for native WM_NCCREATE.
/// Subclass trampolines and arbitrary native-class creation never enroll.
pub(super) fn created(hwnd: HWND) -> Option<PostTarget> {
    let thread = thread_key()?;
    windows().created(hwnd as usize, thread)
}
pub(super) fn failed_create(target: PostTarget) -> Option<HWND> {
    windows()
        .remove(target)
        .filter(|e| e.tray_icon)
        .map(|e| e.hwnd as HWND)
}
/// Remove before invoking the safe WM_NCDESTROY handler. A posting thread
/// either completes PostMessageW before this removal or observes it missing;
/// the native HWND cannot be freed/reused before its WM_NCDESTROY returns.
pub(super) fn destroyed(hwnd: HWND) -> bool {
    let mut windows = windows();
    if let Some(target) = windows.target(hwnd as usize) {
        return windows.remove(target).is_some_and(|e| e.tray_icon);
    }
    false
}
pub(super) fn target(hwnd: Hwnd) -> Option<PostTarget> {
    windows().target(hwnd.raw() as usize)
}

// Shell notifications keep their own asynchronous registration. Only the
// owning UI thread may change it; remember it before entering Shell_NotifyIcon
// (which may pump messages), so WM_NCDESTROY can cancel it before HWND reuse.
// No registry lock spans the shell call or the destruction handler.
pub(super) struct IconCall {
    target: PostTarget,
    pub(super) hwnd: HWND,
    epoch: usize,
}
pub(super) fn begin_icon(target: PostTarget, installing: bool) -> Option<IconCall> {
    let thread = thread_key()?;
    let mut windows = windows();
    let entry = windows.live.iter_mut().find(|e| e.target == target)?;
    if entry.thread != thread {
        return None;
    }
    if installing {
        entry.tray_icon = true;
    }
    entry.icon_epoch = entry
        .icon_epoch
        .checked_add(1)
        .expect("icon operation identity exhausted");
    Some(IconCall {
        target,
        hwnd: entry.hwnd as HWND,
        epoch: entry.icon_epoch,
    })
}
pub(super) fn finished_icon(call: IconCall, deleting: bool, success: bool) {
    if let Some(entry) = windows().live.iter_mut().find(|e| e.target == call.target) {
        // A shell call can pump a nested operation. Completion order does
        // not prove which icon the shell has: keep possible registrations
        // conservatively, and clear only an unchanged successful deletion.
        if !deleting {
            entry.tray_icon = true;
        } else if success && entry.icon_epoch == call.epoch {
            entry.tray_icon = false;
        }
    }
}
#[cfg(test)]
pub(super) fn alive(target: PostTarget) -> bool {
    windows().with_target(target, |_| ()).is_some()
}

// A failed lifetime must never delete a replacement's (HWND, uID=1) icon.
// Reserve an otherwise-unclaimed value across the pumping native call, not
// the mutex itself. An ordinary window created at exactly that recycled value
// during cleanup is refused at WM_NCCREATE, before it can register an icon.
// Reservations are bounded by in-flight calls and removed on return/unwind.
// Other native code changing the same shell registration behind rzsys's back
// violates its ownership; safe callers cannot do that through these APIs.
pub(super) struct LateIconDelete(usize);
impl Drop for LateIconDelete {
    fn drop(&mut self) {
        if process_shutdown() {
            return;
        }
        windows().late_deletes.retain(|&hwnd| hwnd != self.0);
    }
}
pub(super) fn late_icon_delete(target: PostTarget, hwnd: HWND) -> Option<LateIconDelete> {
    let mut windows = windows();
    if windows.with_target(target, |_| ()).is_some()
        || windows.target(hwnd as usize).is_some()
        || windows.late_deletes.contains(&(hwnd as usize))
    {
        return None;
    }
    windows.late_deletes.push(hwnd as usize);
    Some(LateIconDelete(hwnd as usize))
}

#[cfg(test)]
pub(super) fn thread_entry_count(thread: ThreadKey) -> usize {
    windows()
        .live
        .iter()
        .filter(|entry| entry.thread == thread)
        .count()
}
#[cfg(test)]
pub(super) fn posting_allowed(target: PostTarget) -> bool {
    post_with(&WINDOWS, Receiver::Identity(target), |_| ()).is_some()
}
#[cfg(test)]
pub(super) fn hold_post_for_process_exit(target: PostTarget, ready: std::sync::mpsc::Sender<()>) {
    post_with(&WINDOWS, Receiver::Identity(target), |_| {
        ready.send(()).unwrap();
        // The child exits while this poster owns the real posting mutex.
        // ExitProcess kills it without releasing the guard.
        loop {
            std::thread::park();
        }
    });
}
#[cfg(test)]
pub(super) fn retire_current_thread() {
    if let Ok(thread) = THREAD.try_with(|guard| guard.0) {
        close_thread(thread);
    }
}
pub(super) fn mark_closing() {
    if !process_shutdown() {
        latch_closing();
    }
}

fn app_message(id: u32) {
    assert!((W::WM_APP..W::WM_APP + 256).contains(&id));
}
/// Post only numeric WM_APP parameters to a still-live ordinary rzsys
/// receiver. It decodes through Msg, whose pointer accessors reject WM_APP.
/// The registry lock spans the check AND PostMessageW, closing destruction /
/// handle-reuse races. PostMessageW queues without invoking a window proc;
/// no user code, SendMessage, message pump or re-entrant handler runs under
/// this lock. Destroyed windows' queued messages are discarded by Windows.
pub fn post(target: PostTarget, id: u32, wp: WPARAM, lp: LPARAM) {
    app_message(id);
    post_with(&WINDOWS, Receiver::Identity(target), |hwnd| {
        native_post(hwnd, id, wp, lp);
    });
}
pub(super) fn post_window(hwnd: Hwnd, id: u32, wp: WPARAM, lp: LPARAM) {
    app_message(id);
    post_with(&WINDOWS, Receiver::Window(hwnd.raw() as usize), |hwnd| {
        native_post(hwnd, id, wp, lp);
    });
}
enum Receiver {
    Identity(PostTarget),
    Window(usize),
}
// Shared by the real posting path and the deterministic race test. The
// generic callback is monomorphized; there is no boxed/dynamic dispatch.
fn post_with<R>(
    registry: &Mutex<Windows>,
    receiver: Receiver,
    post: impl FnOnce(usize) -> R,
) -> Option<R> {
    let windows = registry.lock().unwrap_or_else(|e| e.into_inner());
    match receiver {
        Receiver::Identity(target) => windows.with_target(target, post),
        Receiver::Window(hwnd) => windows
            .live
            .iter()
            .find(|e| e.hwnd == hwnd)
            .map(|e| post(e.hwnd)),
    }
}
fn native_post(hwnd: usize, id: u32, wp: WPARAM, lp: LPARAM) {
    // SAFETY: Both callers admit only WM_APP and enter through post_with's
    // live ordinary-rzsys receiver check, holding its lock through this
    // queue-only call. WM_NCDESTROY takes the same lock before HWND reuse;
    // native/foreign receivers cannot pass even through focus/parent APIs.
    unsafe { W::PostMessageW(hwnd as HWND, id, wp, lp) };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_does_not_rebind_a_copy_after_destruction_or_handle_reuse() {
        let mut windows = Windows::new();
        let office = PostOffice::new();
        assert!(office.get().is_none());
        assert!(windows.target(4).is_none()); // native / foreign window
        let old = windows.created(4, ThreadKey(1)).unwrap();
        office.set(Some(old));
        let retained = office.get().unwrap();
        office.set(None);
        assert!(office.get().is_none());
        assert_eq!(windows.with_target(retained, |hwnd| hwnd), Some(4));
        windows.remove(old);
        assert_eq!(
            windows.with_target(retained, |_| panic!("posted after destruction")),
            None
        );
        let new = windows.created(4, ThreadKey(1)).unwrap();
        assert_ne!(old, new);
        assert_eq!(
            windows.with_target(retained, |_| panic!("posted to reused HWND")),
            None
        );
        assert_eq!(windows.with_target(new, |hwnd| hwnd), Some(4));
    }
    #[test]
    fn removal_cannot_pass_the_liveness_check_while_a_post_is_in_progress() {
        let windows = std::sync::Arc::new(Mutex::new(Windows::new()));
        let target = windows.lock().unwrap().created(5, ThreadKey(1)).unwrap();
        let (entered, wait_entered) = std::sync::mpsc::channel();
        let (release, wait_release) = std::sync::mpsc::channel();
        let other = windows.clone();
        let posting = std::thread::spawn(move || {
            post_with(&other, Receiver::Identity(target), |hwnd| {
                assert_eq!(hwnd, 5);
                entered.send(()).unwrap();
                wait_release.recv().unwrap();
            });
        });
        wait_entered.recv().unwrap();
        assert!(matches!(
            windows.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ));
        release.send(()).unwrap();
        posting.join().unwrap();
        let mut windows = windows.lock().unwrap();
        windows.remove(target);
        assert_eq!(
            windows.with_target(target, |_| panic!("posted after removal")),
            None
        );
    }
    #[test]
    fn only_the_application_range_is_admitted_for_capability_posts() {
        app_message(W::WM_APP);
        app_message(W::WM_APP + 255);
        for id in [
            W::WM_NULL,
            W::WM_COMMAND,
            W::WM_CLOSE,
            W::WM_USER,
            W::WM_APP + 256,
        ] {
            assert!(std::panic::catch_unwind(|| app_message(id)).is_err());
        }
    }
    #[test]
    fn shell_registration_is_thread_bound_and_cancelled_at_window_lifetime_end() {
        let hwnd = std::ptr::without_provenance_mut(0x200);
        let target = created(hwnd).unwrap();
        assert!(
            std::thread::spawn(move || begin_icon(target, true).is_none())
                .join()
                .unwrap()
        );
        assert_eq!(begin_icon(target, true).map(|call| call.hwnd), Some(hwnd));
        assert!(destroyed(hwnd));
        assert!(!alive(target));
        assert!(begin_icon(target, true).is_none());
        let new = created(hwnd).unwrap();
        assert_eq!(begin_icon(new, true).map(|call| call.hwnd), Some(hwnd));
        finished_icon(begin_icon(new, false).unwrap(), true, true);
        assert!(
            !destroyed(hwnd),
            "explicit deletion was repeated at destruction"
        );
        let rejected = created(hwnd).unwrap();
        assert_eq!(begin_icon(rejected, true).map(|call| call.hwnd), Some(hwnd));
        assert_eq!(failed_create(rejected), Some(hwnd));
        assert!(!alive(rejected));
        let reentrant = created(hwnd).unwrap();
        let old_delete = begin_icon(reentrant, false).unwrap();
        let _nested_add = begin_icon(reentrant, true).unwrap();
        finished_icon(old_delete, true, true);
        assert!(
            destroyed(hwnd),
            "older completion lost a re-entrant icon registration"
        );
        let reentrant = created(hwnd).unwrap();
        let old_add = begin_icon(reentrant, true).unwrap();
        finished_icon(begin_icon(reentrant, false).unwrap(), true, true);
        finished_icon(old_add, false, true);
        assert!(destroyed(hwnd), "pending add's completion lost its cleanup");
    }
    #[test]
    fn late_shell_cleanup_skips_replacement_and_reserves_an_unclaimed_value() {
        let hwnd = std::ptr::without_provenance_mut(0x300);
        let old = created(hwnd).unwrap();
        assert!(
            late_icon_delete(old, hwnd).is_none(),
            "deleted a live lifetime"
        );
        destroyed(hwnd);
        let replacement = created(hwnd).unwrap();
        let _icon = begin_icon(replacement, true).unwrap();
        assert!(
            late_icon_delete(old, hwnd).is_none(),
            "deleted replacement's icon"
        );
        assert!(alive(replacement));
        assert!(destroyed(hwnd));
        let reservation = late_icon_delete(old, hwnd).unwrap();
        assert!(
            created(hwnd).is_none(),
            "replacement enrolled during pumping delete"
        );
        assert!(late_icon_delete(old, hwnd).is_none());
        drop(reservation);
        let next = created(hwnd).unwrap();
        assert_ne!(next, old);
        destroyed(hwnd);
    }
}
