//! The load configuration linked into every exe that uses rzsys: where
//! Windows looks for the DLLs the exe imports.
//!
//! rztray.exe and rzctl.exe import from system libraries that are not on
//! Windows' list of known DLLs (hid.dll, winhttp.dll, bluetoothapis.dll,
//! dwmapi.dll among them). For those the loader searches the exe's own
//! folder first, so a file of that name beside the exe (in Downloads,
//! say) would be loaded in place of the system's, before any of our code
//! runs. Nothing called at startup can change that: `SetDefaultDllDirectories`
//! comes after the imports are resolved.
//!
//! What can is the image itself. The PE load configuration has a field,
//! `DependentLoadFlags`, "the default load flags used when the operating
//! system resolves the statically linked imports of a module" (Microsoft's
//! PE format documentation; the MSVC linker sets it with
//! `/DEPENDENTLOADFLAG`). With `LOAD_LIBRARY_SEARCH_SYSTEM32` there, the
//! exe's imports come from System32 only. Windows 10 1607 and later read
//! it; older versions ignore it and search as before.
//!
//! GNU ld puts the symbol `_load_config_used` into the image's load
//! configuration directory since binutils 2.45. An older ld links the exe
//! without it, silently: `tools/release.sh package` refuses such an exe.
//!
//! Tried on Windows 11 with a stand-in hid.dll beside the exe: without the
//! structure it is loaded; with this one the system's is. A structure cut
//! at 112 bytes, though it holds the field, is ignored, and one of 148
//! bytes is honoured, so the whole structure is given, as windows-sys
//! declares it.
//!
//! This covers the exe's own imports. What Windows' libraries load later
//! by themselves is searched as Windows decides.

use std::mem::{offset_of, size_of};

use windows_sys::Win32::System::Diagnostics::Debug::IMAGE_LOAD_CONFIG_DIRECTORY64;
use windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32;

// The loader reads the field at this offset of a 64-bit image.
const _: () = assert!(offset_of!(IMAGE_LOAD_CONFIG_DIRECTORY64, DependentLoadFlags) == 78);
const _: () = assert!(size_of::<IMAGE_LOAD_CONFIG_DIRECTORY64>() >= 148);

/// The image's load configuration: its size and `DependentLoadFlags`,
/// everything else zero, which is "not used" for every other field (no
/// security cookie, no Control Flow Guard tables: the GNU toolchain makes
/// neither). Nothing refers to it by name; the linker finds the symbol.
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
#[no_mangle]
#[used]
#[allow(non_upper_case_globals)]
pub static _load_config_used: IMAGE_LOAD_CONFIG_DIRECTORY64 = {
    // SAFETY: the structure holds only integers, for which all zeros is a
    // valid value.
    let mut config: IMAGE_LOAD_CONFIG_DIRECTORY64 = unsafe { std::mem::zeroed() };
    config.Size = size_of::<IMAGE_LOAD_CONFIG_DIRECTORY64>() as u32;
    config.DependentLoadFlags = LOAD_LIBRARY_SEARCH_SYSTEM32 as u16;
    config
};
