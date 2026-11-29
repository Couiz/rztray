//! Negative type checks are compiled by Windows all-targets Clippy too.
use super::{
    icons::Icon,
    keyboard::KeyboardHook,
    window::{Hwnd, Msg, PostOffice, PostTarget, RunningInstance, Subclass},
};

macro_rules! assert_not_impl {
    ($ty:ty: $bound:path) => {
        const _: fn() = || {
            trait AmbiguousIfImpl<Marker> {
                fn check() {}
            }
            impl<T: ?Sized> AmbiguousIfImpl<()> for T {}
            struct IfImpl;
            impl<T: ?Sized + $bound> AmbiguousIfImpl<IfImpl> for T {}
            let _ = <$ty as AmbiguousIfImpl<_>>::check;
        };
    };
}
assert_not_impl!(Hwnd: From<windows_sys::Win32::Foundation::HWND>);
assert_not_impl!(Hwnd: From<usize>);
assert_not_impl!(Hwnd: From<isize>);
assert_not_impl!(Hwnd: Send);
assert_not_impl!(Icon: From<windows_sys::Win32::UI::WindowsAndMessaging::HICON>);
assert_not_impl!(Subclass: Send);
assert_not_impl!(Subclass: Sync);
assert_not_impl!(Subclass: Copy);
assert_not_impl!(KeyboardHook: Send);
assert_not_impl!(KeyboardHook: Sync);
assert_not_impl!(KeyboardHook: Copy);
assert_not_impl!(Msg: Send);
assert_not_impl!(Msg: Sync);
assert_not_impl!(PostTarget: From<usize>);
assert_not_impl!(PostTarget: From<isize>);
assert_not_impl!(PostTarget: From<Hwnd>);
assert_not_impl!(PostTarget: From<RunningInstance>);
assert_not_impl!(Hwnd: From<RunningInstance>);
assert_not_impl!(RunningInstance: Into<Hwnd>);
assert_not_impl!(RunningInstance: Into<PostTarget>);
const _: fn() = || {
    fn send_sync_copy<T: Send + Sync + Copy>() {}
    fn send_sync<T: Send + Sync>() {}
    send_sync_copy::<PostTarget>();
    send_sync::<PostOffice>();
};
const _: fn(&Msg) -> isize = super::window::forward_subclass;
const _: fn(Hwnd) -> Option<PostTarget> = Hwnd::post_target;
const _: fn(&[u16]) -> Option<RunningInstance> = super::window::find;
const _: fn(PostTarget, u32, usize, isize) = super::window::post;
const _: fn(RunningInstance, u16) = RunningInstance::activate;
const _: fn(PostTarget) = super::post_hook_done;
const _: fn(PostTarget, u8, u8) = super::post_key_captured;
const _: fn(PostTarget, u32, Icon, &str, u32) -> bool = super::shell::notify_icon;
const _: fn(Option<Hwnd>, &str, &str, u32) -> i32 = crate::os::message_box;
