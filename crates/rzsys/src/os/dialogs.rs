//! Native dialogs and popup menus with unforgeable window-owner tokens.
//! Their nested message loops produce standard OS-generated activation,
//! dialog and menu messages. No private-message ID, hook or callback pointer
//! comes from callers; any system-message pointer payload is owned by the
//! native dialog and valid during its synchronous dispatch. TPM_RETURNCMD
//! returns the menu command numerically instead of posting a custom payload.

use crate::ui::window::Hwnd;
use crate::wide;
use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::null;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Controls::Dialogs::{
    ChooseColorW, GetSaveFileNameW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, OFN_EXPLORER,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, MessageBoxW, TrackPopupMenu, MF_CHECKED, MF_STRING,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN,
};

pub fn message_box(owner: Option<Hwnd>, text: &str, title: &str, style: u32) -> i32 {
    let (text, title) = (wide(text), wide(title));
    // SAFETY: owner is an opaque window identifier validated by Windows; both strings are terminated.
    unsafe {
        MessageBoxW(
            owner.map_or(std::ptr::null_mut(), Hwnd::raw),
            text.as_ptr(),
            title.as_ptr(),
            style,
        )
    }
}

pub fn popup_menu(
    owner: Option<Hwnd>,
    (x, y): (i32, i32),
    items: &[&str],
    checked: Option<usize>,
) -> Option<usize> {
    let hwnd = owner.map_or(std::ptr::null_mut(), Hwnd::raw);
    // SAFETY: Windows validates the window identifier. The menu handle is created here, each string lives
    // through AppendMenuW, and POINT is writable. The menu is destroyed before returning.
    unsafe {
        let m = CreatePopupMenu();
        for (i, item) in items.iter().enumerate() {
            let flags = MF_STRING | if checked == Some(i) { MF_CHECKED } else { 0 };
            let w = wide(*item);
            AppendMenuW(m, flags, i + 1, w.as_ptr());
        }
        let mut pt = POINT { x, y };
        ClientToScreen(hwnd, &mut pt);
        let picked = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(m);
        (picked > 0).then(|| picked as usize - 1)
    }
}

pub fn choose_color(owner: Option<Hwnd>, initial: u32, custom: &mut [u32; 16]) -> Option<u32> {
    let mut cc = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner.map_or(std::ptr::null_mut(), Hwnd::raw),
        rgbResult: initial,
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    // SAFETY: cc points to a valid struct, its custom-color array is writable for 16 entries,
    // and owner is an opaque identifier validated by Windows.
    let picked = unsafe { ChooseColorW(&mut cc) } != 0;
    picked.then_some(cc.rgbResult)
}

pub fn save_file(
    owner: Option<Hwnd>,
    title: &str,
    name: &str,
    filters: &[(&str, &str)],
    ext: &str,
) -> Option<PathBuf> {
    let mut file = [0u16; 1024];
    let initial: Vec<u16> = name.encode_utf16().take(file.len() - 1).collect();
    file[..initial.len()].copy_from_slice(&initial);
    file[initial.len()] = 0;
    // Pairs of name and pattern, each NUL-terminated, then the NUL that ends
    // the list. One more NUL after it: a NUL inside a label or pattern shifts
    // the pairs by one, and the dialog must still find an empty name inside
    // the buffer.
    let filter: Vec<u16> = filters
        .iter()
        .map(|(label, pattern)| format!("{label}\0{pattern}\0"))
        .collect::<String>()
        .encode_utf16()
        .chain([0, 0])
        .collect();
    let ext = wide(ext);
    let title = wide(title);
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.map_or(std::ptr::null_mut(), Hwnd::raw),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrDefExt: ext.as_ptr(),
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: all pointers reference live terminated strings or a writable 1024-unit buffer;
    // owner is an opaque identifier validated by Windows.
    if unsafe { GetSaveFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let n = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(OsString::from_wide(&file[..n])))
}
