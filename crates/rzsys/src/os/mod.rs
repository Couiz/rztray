//! Safe system services used by rztray and rzctl.

mod dialogs;
pub mod http;
mod image;
pub mod registry;

use crate::wide;
pub use dialogs::{choose_color, message_box, popup_menu, save_file};

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};

pub fn display_language() -> u16 {
    // SAFETY: this query has no pointer arguments or preconditions.
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() }
}

pub fn module_file_name(buf: &mut [u16]) -> usize {
    if buf.is_empty() {
        return 0;
    }
    let Ok(len) = u32::try_from(buf.len()) else {
        return 0;
    };
    // SAFETY: the writable buffer has exactly `len` UTF-16 elements; null selects this module.
    (unsafe {
        windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(
            null_mut(),
            buf.as_mut_ptr(),
            len,
        ) as usize
    })
    .min(buf.len())
}

pub fn open_url(url: &str) {
    let verb = wide("open");
    let url = wide(url);
    // SAFETY: both strings are terminated and live for the call; null handles are allowed.
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            null(),
            null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
}

pub fn local_date(secs: u64) -> Option<(i32, u32, u32)> {
    // 100 ns ticks since 1601.
    let ticks = secs.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: all pointers refer to initialized values or writable output structs; null uses current timezone.
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0
        {
            return None;
        }
    }
    Some((
        i32::from(local.wYear),
        u32::from(local.wMonth),
        u32::from(local.wDay),
    ))
}

pub fn utc_offset(secs: i64) -> i32 {
    // 100 ns ticks since 1601.
    let ticks = u64::try_from(secs)
        .ok()
        .and_then(|s| s.checked_add(11_644_473_600))
        .and_then(|s| s.checked_mul(10_000_000));
    let Some(ticks) = ticks.filter(|t| *t <= i64::MAX as u64) else {
        return 0;
    };
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local, mut back) = (
        SYSTEMTIME::default(),
        SYSTEMTIME::default(),
        FILETIME::default(),
    );
    // SAFETY: all pointers refer to initialized values or writable output structs; null uses current timezone.
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0
            || SystemTimeToFileTime(&local, &mut back) == 0
        {
            return 0;
        }
    }
    let local = u64::from(back.dwHighDateTime) << 32 | u64::from(back.dwLowDateTime);
    let ahead = (local as i64 - ticks as i64) / 10_000_000;
    // No time zone is a day from UTC.
    i32::try_from(ahead).map_or(0, |a| a.clamp(-86_400, 86_400))
}

pub fn tick_count() -> u64 {
    // SAFETY: no arguments or preconditions.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

pub fn current_thread_id() -> u32 {
    // SAFETY: no arguments or preconditions.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}
