//! The only crate of this workspace that may hold `unsafe`.
//!
//! rzproto, rztray and rzctl forbid `unsafe` code; every Win32 call they need
//! is made here, behind a function or type that is safe to use: no caller can
//! cause undefined behaviour through it, whatever it passes. Each `unsafe`
//! block says why it is sound in a `// SAFETY:` comment.
#![cfg(windows)]

pub(crate) enum WideInput<'a> {
    Text(&'a str),
    Units(&'a [u16]),
}
impl<'a> From<&'a str> for WideInput<'a> {
    fn from(value: &'a str) -> Self {
        Self::Text(value)
    }
}
impl<'a> From<&'a [u16]> for WideInput<'a> {
    fn from(value: &'a [u16]) -> Self {
        Self::Units(value)
    }
}
/// Encode text or validate and borrow an already terminated UTF-16 string.
/// The borrowed case adds no allocation to window registration/creation.
pub(crate) fn wide<'a>(value: impl Into<WideInput<'a>>) -> std::borrow::Cow<'a, [u16]> {
    match value.into() {
        WideInput::Text(text) => {
            std::borrow::Cow::Owned(text.encode_utf16().chain(Some(0)).collect())
        }
        WideInput::Units(units) => {
            assert!(units.last() == Some(&0), "Win32 string must end in NUL");
            std::borrow::Cow::Borrowed(units)
        }
    }
}

pub(crate) fn last_error() -> u32 {
    // SAFETY: GetLastError has no pointer arguments or preconditions.
    unsafe { windows_sys::Win32::Foundation::GetLastError() }
}

/// Device I/O for rzproto: handles, overlapped I/O, HID, SetupAPI, Bluetooth
/// GATT, kernel streaming, serial ports, named mutexes.
pub mod dev;
/// The rest of the system for rztray and rzctl: the registry, WinHTTP, the
/// common dialogs, the process and the clock.
pub mod os;
/// Windows for rztray: window classes and messages, GDI, the tray icon, the
/// keyboard hook.
pub mod ui;

#[cfg(test)]
mod tests {
    use super::wide;
    #[test]
    fn wide_encodes_text_and_borrows_validated_utf16_without_allocation() {
        assert_eq!(&*wide("a\u{1f680}"), &[97, 0xd83d, 0xde80, 0]);
        let units = [65, 0];
        let borrowed = wide(units.as_slice());
        assert!(matches!(borrowed, std::borrow::Cow::Borrowed(_)));
        assert_eq!(borrowed.as_ptr(), units.as_ptr());
    }
    #[test]
    #[should_panic(expected = "Win32 string must end in NUL")]
    fn wide_rejects_unterminated_borrowed_input() {
        let _ = wide([65u16].as_slice());
    }
}
