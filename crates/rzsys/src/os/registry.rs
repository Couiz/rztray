//! Registry values and keys, with handles scoped to each operation.

use crate::wide;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE,
    REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

pub const BINARY: u32 = RRF_RT_REG_BINARY;
pub const DWORD: u32 = RRF_RT_REG_DWORD;
pub const STRING: u32 = RRF_RT_REG_SZ;

#[derive(Clone, Copy)]
pub enum Root {
    CurrentUser,
    LocalMachine,
}
impl Root {
    fn raw(self) -> HKEY {
        match self {
            Self::CurrentUser => HKEY_CURRENT_USER,
            Self::LocalMachine => HKEY_LOCAL_MACHINE,
        }
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: this handle came from a successful open or create call and is owned here.
        unsafe { RegCloseKey(self.0) };
    }
}

/// Read a registry value into the caller's buffer. Returns the actual byte count.
pub fn get_value(
    root: Root,
    key: &str,
    name: &str,
    flags: u32,
    buf: &mut [u8],
) -> Result<usize, u32> {
    if buf.is_empty() {
        return Err(87);
    }
    let len = u32::try_from(buf.len()).map_err(|_| 87u32)?;
    let (key, name) = (wide(key), wide(name));
    let mut written = len;
    // SAFETY: strings are terminated, buffer is writable for `len` bytes, and the length output is valid.
    // No value of `flags` makes the call write past `len` bytes: unknown bits fail with
    // ERROR_INVALID_PARAMETER.
    let status = unsafe {
        RegGetValueW(
            root.raw(),
            key.as_ptr(),
            name.as_ptr(),
            flags,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut written,
        )
    };
    if status == 0 && written <= len {
        Ok(written as usize)
    } else {
        Err(if status == 0 { 87 } else { status })
    }
}

fn open(root: Root, path: &str, create: bool) -> Result<Key, u32> {
    let path = wide(path);
    let mut key: HKEY = null_mut();
    // SAFETY: path is terminated and the handle output points to writable storage.
    let status = unsafe {
        if create {
            RegCreateKeyExW(
                root.raw(),
                path.as_ptr(),
                0,
                null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                null_mut(),
                &mut key,
                null_mut(),
            )
        } else {
            RegOpenKeyExW(root.raw(), path.as_ptr(), 0, KEY_SET_VALUE, &mut key)
        }
    };
    if status == 0 {
        Ok(Key(key))
    } else {
        Err(status)
    }
}

/// Open or create a key and set one UTF-16 string value.
pub fn set_string(
    root: Root,
    path: &str,
    name: &str,
    value: &str,
    create: bool,
) -> Result<(), u32> {
    let key = open(root, path, create)?;
    let (name, value) = (wide(name), wide(value));
    let bytes = u32::try_from(value.len().checked_mul(2).ok_or(87u32)?).map_err(|_| 87u32)?;
    // SAFETY: key is owned, name is terminated, and `bytes` is the live value's byte length.
    let status = unsafe {
        RegSetValueExW(
            key.0,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            bytes,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(status)
    }
}

/// Delete a value. Returns false for a missing value or key.
pub fn delete_value(root: Root, path: &str, name: &str) -> Result<bool, u32> {
    let key = match open(root, path, false) {
        Ok(k) => k,
        Err(ERROR_FILE_NOT_FOUND) => return Ok(false),
        Err(e) => return Err(e),
    };
    let name = wide(name);
    // SAFETY: key is owned and name is terminated.
    let status = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
    match status {
        0 => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        e => Err(e),
    }
}

/// Delete a key and everything beneath it. Returns false when missing.
pub fn delete_tree(root: Root, path: &str) -> Result<bool, u32> {
    let path = wide(path);
    // SAFETY: root is a predefined registry handle and path is terminated.
    let status = unsafe { RegDeleteTreeW(root.raw(), path.as_ptr()) };
    match status {
        0 => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        e => Err(e),
    }
}
