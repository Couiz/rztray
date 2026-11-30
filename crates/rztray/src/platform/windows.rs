//! The system services on Windows: the registry, the common dialogs,
//! message boxes and popup menus, and what removing rztray deletes.

use std::path::PathBuf;

use rzsys::os::{
    self,
    registry::{self, Root},
};
use windows_sys::Win32::System::Registry::{RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDOK, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_OKCANCEL,
    MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_STYLE,
};

use super::Window;
use crate::gfx::{rgb, Color, Theme};
use crate::i18n::Lang;
use crate::ui::app_name;

// ---- the registry ----------------------------------------------------------------

fn reg_value(root: Root, key: &str, name: &str, flags: u32, buf: &mut [u8]) -> Option<usize> {
    registry::get_value(root, key, name, flags, buf).ok()
}

fn reg_dword(root: Root, key: &str, name: &str) -> Option<u32> {
    let mut buf = [0u8; 4];
    reg_value(root, key, name, RRF_RT_REG_DWORD, &mut buf).map(|_| u32::from_le_bytes(buf))
}

/// A `REG_SZ` read into a buffer of `N` bytes.
fn reg_string<const N: usize>(root: Root, key: &str, name: &str) -> Option<String> {
    let mut buf = [0u8; N];
    let n = reg_value(root, key, name, RRF_RT_REG_SZ, &mut buf)?;
    let units: Vec<u16> = buf[..n]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn os_error(status: u32) -> String {
    std::io::Error::from_raw_os_error(status as i32).to_string()
}

// ---- theme -----------------------------------------------------------------------

/// Follows the taskbar's light/dark mode and the user's accent colour.
pub fn theme() -> Theme {
    let dark = reg_dword(
        Root::CurrentUser,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    ) != Some(1);
    // The demo's --theme.
    #[cfg(feature = "demo")]
    let dark = crate::demo::dark_theme().unwrap_or(dark);
    // AccentPalette: 8 RGBA entries from lightest to darkest. Windows 11 uses
    // "light 2" on dark backgrounds and "dark 1" on light ones.
    let mut palette = [0u8; 32];
    let shade = reg_value(
        Root::CurrentUser,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "AccentPalette",
        RRF_RT_REG_BINARY,
        &mut palette,
    )
    .filter(|&n| n >= 32)
    .map(|_| {
        let i = if dark { 1 } else { 4 } * 4;
        rgb(palette[i], palette[i + 1], palette[i + 2])
    });
    let accent = shade.unwrap_or(if dark {
        rgb(0x4c, 0xc2, 0xff)
    } else {
        rgb(0x00, 0x5f, 0xb8)
    });
    Theme { dark, accent }
}

// ---- display language --------------------------------------------------------------

/// The language Windows shows its own UI in, as far as rztray has it.
pub fn display_language() -> Lang {
    Lang::from_langid(os::display_language())
}

// ---- autostart -------------------------------------------------------------------

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "rztray";

/// The folder of the running exe, which rztray cannot delete itself.
#[cfg(not(feature = "demo"))]
pub fn exe_dir() -> String {
    let path = PathBuf::from(exe_path());
    path.parent()
        .map_or(path.clone(), |p| p.to_path_buf())
        .display()
        .to_string()
}

fn exe_path() -> String {
    let mut buf = [0u16; 1024];
    let n = os::module_file_name(&mut buf);
    String::from_utf16_lossy(&buf[..n])
}

/// Whether rztray starts with Windows.
pub fn autostart_enabled() -> bool {
    #[cfg(feature = "demo")]
    if crate::demo::running() {
        return crate::demo::autostart();
    }
    let mut buf = [0u8; 2048];
    reg_value(
        Root::CurrentUser,
        RUN_KEY,
        RUN_VALUE,
        RRF_RT_REG_SZ,
        &mut buf,
    )
    .is_some()
}

/// At startup: an autostart value that names an exe that is gone is
/// written again for the running one ([`super::autostart_is_stale`]).
/// The value is otherwise only written when "Start with Windows" is
/// switched, so after rztray's folder was moved it kept the old path.
/// Nothing is shown; a write that fails leaves the value as it was.
pub fn refresh_autostart() {
    // The demo never touches the Run key.
    #[cfg(feature = "demo")]
    if crate::demo::running() {
        return;
    }
    if super::may_save().is_err() {
        return;
    }
    let Some(value) = reg_string::<2048>(Root::CurrentUser, RUN_KEY, RUN_VALUE) else {
        return;
    };
    let exe = exe_path();
    let exists = |p: &str| !matches!(std::path::Path::new(p).try_exists(), Ok(false));
    if super::autostart_is_stale(&value, &exe, exists) {
        let _ = registry::set_string(
            Root::CurrentUser,
            RUN_KEY,
            RUN_VALUE,
            &format!("\"{exe}\""),
            false,
        );
    }
}

pub fn set_autostart(enable: bool) -> Result<(), String> {
    super::may_save()?;
    // The demo never touches the Run key.
    #[cfg(feature = "demo")]
    if crate::demo::running() {
        crate::demo::set_autostart(enable);
        return Ok(());
    }
    if enable {
        registry::set_string(
            Root::CurrentUser,
            RUN_KEY,
            RUN_VALUE,
            &format!("\"{}\"", exe_path()),
            false,
        )
        .map_err(os_error)
    } else {
        // Unlike removing the app, an absent Run key is an error here.
        registry::delete_value(Root::CurrentUser, RUN_KEY, RUN_VALUE)
            .and_then(|found| if found { Ok(()) } else { Err(2) })
            .map_err(os_error)
    }
}

// ---- rztray's own settings -------------------------------------------------------

/// rztray's own key, under `HKEY_CURRENT_USER`.
const APP_KEY: &str = r"Software\rztray";

/// One of rztray's stored settings, `None` when there is none.
pub fn setting(name: &str) -> Option<String> {
    #[cfg(feature = "demo")]
    if crate::demo::running() {
        return crate::demo::setting(name);
    }
    reg_string::<64>(Root::CurrentUser, APP_KEY, name)
}

/// Stores one of rztray's settings; `None` removes it. Only a value set
/// creates the key: a default with no key is already saved.
pub fn save_setting(name: &str, value: Option<&str>) -> Result<(), String> {
    super::may_save()?;
    // The demo keeps rztray's settings in memory.
    #[cfg(feature = "demo")]
    if crate::demo::running() {
        crate::demo::save_setting(name, value);
        return Ok(());
    }
    match value {
        Some(v) => {
            registry::set_string(Root::CurrentUser, APP_KEY, name, v, true).map_err(os_error)
        }
        None => registry::delete_value(Root::CurrentUser, APP_KEY, name)
            .map(|_| ())
            .map_err(os_error),
    }
}

// ---- removing rztray ----------------------------------------------------------------

/// What [`crate::removal`] deletes, on this machine: the Run value, the
/// settings key and the data folder. Not in the demo build, which has
/// nothing to remove: there the button only says so.
#[cfg(not(feature = "demo"))]
pub struct RemovalSystem {
    /// `%LOCALAPPDATA%\rztray`; `None` when `%LOCALAPPDATA%` is not a
    /// full path ([`crate::crashlog::data_dir`]).
    dir: Option<PathBuf>,
}

#[cfg(not(feature = "demo"))]
impl RemovalSystem {
    pub fn new() -> RemovalSystem {
        RemovalSystem {
            dir: crate::crashlog::data_dir(),
        }
    }
}

/// `FILE_ATTRIBUTE_REPARSE_POINT`: a symbolic link, a junction or another
/// reparse point.
#[cfg(not(feature = "demo"))]
const REPARSE_POINT: u32 = 0x400;

#[cfg(not(feature = "demo"))]
fn kind_of(m: &std::fs::Metadata) -> crate::removal::Kind {
    use crate::removal::Kind;
    use std::os::windows::fs::MetadataExt;
    if m.file_attributes() & REPARSE_POINT != 0 || m.file_type().is_symlink() {
        Kind::Link
    } else if m.is_dir() {
        Kind::Folder
    } else {
        Kind::File
    }
}

#[cfg(not(feature = "demo"))]
impl crate::removal::System for RemovalSystem {
    fn remove_autostart(&mut self) -> Result<bool, String> {
        registry::delete_value(Root::CurrentUser, RUN_KEY, RUN_VALUE).map_err(os_error)
    }

    fn remove_settings(&mut self) -> Result<bool, String> {
        // The key and everything under it.
        registry::delete_tree(Root::CurrentUser, APP_KEY).map_err(os_error)
    }

    fn data_folder(&mut self) -> Result<crate::removal::Folder, String> {
        use crate::removal::{Folder, Kind};
        let Some(dir) = &self.dir else {
            return Ok(Folder::Unknown);
        };
        // Not followed: a link in the folder's place is left alone.
        let m = match std::fs::symlink_metadata(dir) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Folder::Missing),
            Err(e) => return Err(e.to_string()),
        };
        match kind_of(&m) {
            Kind::Link => return Ok(Folder::Link),
            Kind::File => return Err(format!("{} is not a folder", dir.display())),
            Kind::Folder => {}
        }
        let mut entries = Vec::new();
        for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            // `DirEntry::metadata` does not follow links on Windows.
            let kind = e.metadata().map_or(Kind::Link, |m| kind_of(&m));
            entries.push((e.file_name().to_string_lossy().into_owned(), kind));
        }
        Ok(Folder::Entries(entries))
    }

    fn remove_file(&mut self, name: &str) -> Result<(), String> {
        let dir = self.dir.as_ref().ok_or("no data folder")?;
        // `DeleteFileW`: a link would go itself, never its target.
        std::fs::remove_file(dir.join(name)).map_err(|e| e.to_string())
    }

    fn remove_folder(&mut self) -> Result<(), String> {
        let dir = self.dir.as_ref().ok_or("no data folder")?;
        // `RemoveDirectoryW`: only an empty folder.
        std::fs::remove_dir(dir).map_err(|e| e.to_string())
    }
}

// ---- the OS ----------------------------------------------------------------------

/// The Windows edition, version and build, from the registry; the same
/// line as `rzctl dump`'s.
pub fn os_description() -> String {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name: &str| reg_string::<256>(Root::LocalMachine, KEY, name);
    let number = |name: &str| reg_dword(Root::LocalMachine, KEY, name);
    let build = text("CurrentBuildNumber").unwrap_or_else(|| "?".into());
    // Windows 11 still calls itself "Windows 10" in ProductName.
    let mut product = text("ProductName").unwrap_or_else(|| "Windows".into());
    if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        product = product.replace("Windows 10", "Windows 11");
    }
    let display = text("DisplayVersion").map_or_else(String::new, |d| format!(" {d}"));
    let major = number("CurrentMajorVersionNumber").unwrap_or(10);
    let minor = number("CurrentMinorVersionNumber").unwrap_or(0);
    let ubr = number("UBR").map_or_else(String::new, |u| format!(".{u}"));
    format!("{product}{display}, version {major}.{minor}.{build}{ubr}")
}

// ---- message boxes and menus -------------------------------------------------------

/// A warning with an OK button.
pub fn warn(owner: Window, text: &str) {
    warn_titled(owner, text, app_name());
}

/// [`warn`] with a caption of its own.
pub fn warn_titled(owner: Window, text: &str, title: &str) {
    os::message_box(owner.owner(), text, title, MB_OK | MB_ICONWARNING);
}

/// A message box captioned with the app's name; the button pressed.
fn message(owner: Window, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    os::message_box(owner.owner(), text, app_name(), style)
}

/// A warning asking yes or no, No by default; true for Yes.
pub fn confirm(owner: Window, text: &str) -> bool {
    message(owner, text, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES
}

/// A warning with OK and Cancel, Cancel by default; true for OK.
pub fn confirm_cancel(owner: Window, text: &str) -> bool {
    message(owner, text, MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) == IDOK
}

/// A notice with an OK button, a warning when `warning`. Brought to the
/// front: the removal's last one has no window left to own it.
pub fn notice(owner: Window, text: &str, warning: bool) {
    let icon = if warning {
        MB_ICONWARNING
    } else {
        MB_ICONINFORMATION
    };
    message(owner, text, MB_OK | icon | MB_SETFOREGROUND);
}

/// A menu of `items` at `(x, y)` (device pixels in `owner`'s client
/// area), `checked` ticked; returns the picked index. The right button
/// picks items too, as it clicks the controls.
pub fn popup_menu(
    owner: Window,
    (x, y): (i32, i32),
    items: &[&str],
    checked: Option<usize>,
) -> Option<usize> {
    os::popup_menu(owner.owner(), (x, y), items, checked)
}

// ---- the browser and the clock ----------------------------------------------------

/// Opens `url` in the default browser. Only ever a URL rztray built.
pub fn open_url(url: &str) {
    os::open_url(url);
}

/// The local date (year, month, day) of `secs` since 1970.
pub fn local_date(secs: u64) -> Option<(i32, u32, u32)> {
    os::local_date(secs)
}

/// How far the local clock is ahead of UTC at `secs` (seconds since
/// 1970, UTC), in seconds, with the daylight saving time of that day; 0
/// when Windows cannot say. For the battery chart's times.
pub fn utc_offset(secs: i64) -> i32 {
    os::utc_offset(secs)
}

// ---- common dialogs ----------------------------------------------------------------

/// Windows' colour dialog, starting at `initial`; `None` when cancelled.
/// `custom` holds the dialog's custom colours, in and out.
pub fn choose_color(owner: Window, initial: Color, custom: &mut [Color; 16]) -> Option<Color> {
    // `Color` is a transparent COLORREF.
    let mut colors = custom.map(|c| c.0);
    let result = os::choose_color(owner.owner(), initial.0, &mut colors).map(Color);
    for (slot, color) in custom.iter_mut().zip(colors) {
        *slot = Color(color);
    }
    result
}

/// Windows' save dialog, titled `title`, with `name` filled in. `filters`
/// are pairs of a label and a pattern (`"*.txt"`); `ext` is added to a name
/// typed without one. `None` when cancelled.
pub fn save_file(
    owner: Window,
    title: &str,
    name: &str,
    filters: &[(&str, &str)],
    ext: &str,
) -> Option<PathBuf> {
    os::save_file(owner.owner(), title, name, filters, ext)
}
