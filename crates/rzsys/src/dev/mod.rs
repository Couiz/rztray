//! Owned Windows device handles and synchronization used by rzproto.

use crate::wide;
use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, ReleaseMutex, SetEvent, WaitForSingleObject,
};

mod gatt_ops;
mod hid_ops;
mod io_ops;
mod ks_ops;
mod serial_ops;
pub mod setup;
pub use gatt_ops::{
    GattCharacteristic, GattDescriptor, GattFile, GattNotifications, GattServiceInfo,
};
pub use io_ops::{OverlappedFile, ReadPort};

#[cfg(test)]
mod compile_checks;

/// An owned kernel handle. Its raw value cannot be supplied by safe callers.
/// It cannot be shared to run concurrent file operations. The Windows
/// all-targets clippy build checks this in `compile_checks`.
pub struct Handle {
    raw: HANDLE,
    overlapped: bool,
}

// SAFETY: Win32 kernel handles are process-wide values; closing is owned by
// this type. No operation may remain pending when a bare Handle is moved.
unsafe impl Send for Handle {}

impl Handle {
    pub fn open(path: &str, access: u32, share: u32, flags: u32) -> io::Result<Self> {
        let path = wide(path);
        // SAFETY: The UTF-16 path is terminated and lives through the call;
        // all remaining arguments are scalar flags or null optional pointers.
        let raw = unsafe {
            CreateFileW(
                path.as_ptr(),
                access,
                share,
                null(),
                OPEN_EXISTING,
                flags,
                null_mut(),
            )
        };
        if raw == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self {
                raw,
                overlapped: flags & windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED
                    != 0,
            })
        }
    }

    pub fn open_shared(path: &str, access: u32, flags: u32) -> io::Result<Self> {
        Self::open(path, access, FILE_SHARE_READ | FILE_SHARE_WRITE, flags)
    }

    fn raw(&self) -> HANDLE {
        self.raw
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: This type owns a valid handle and drops it exactly once.
        unsafe { CloseHandle(self.raw) };
    }
}

/// A manual-reset event, initially unsignaled.
pub struct Event(Handle);

// SAFETY: Event handles can be moved between threads; this type owns the handle.
unsafe impl Send for Event {}
// SAFETY: Event operations are thread safe and never borrow caller buffers.
// The completion events of device operations are private to their owners.
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> io::Result<Self> {
        // SAFETY: Null optional security and name pointers; other arguments
        // request an unsignaled manual-reset event.
        let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(Handle {
                raw,
                overlapped: false,
            }))
        }
    }

    pub fn set(&self) {
        // SAFETY: The owned event is live for this borrowed call.
        unsafe { SetEvent(self.0.raw()) };
    }

    pub fn wait(&self, ms: u32) -> u32 {
        // SAFETY: The owned event is live for this borrowed call.
        unsafe { WaitForSingleObject(self.0.raw(), ms) }
    }

    fn reset(&self) {
        // SAFETY: The owned event is live for this borrowed call.
        unsafe { windows_sys::Win32::System::Threading::ResetEvent(self.0.raw()) };
    }
}

/// A named mutex held by this thread until drop.
pub struct NamedMutex(Handle, std::marker::PhantomData<std::rc::Rc<()>>);

impl NamedMutex {
    pub fn acquire(name: &str, ms: u32) -> io::Result<Self> {
        let name = wide(name);
        // SAFETY: The terminated UTF-16 name lives through the call.
        let raw = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let handle = Handle {
            raw,
            overlapped: false,
        };
        // SAFETY: This thread owns the live handle while waiting.
        match unsafe { WaitForSingleObject(handle.raw(), ms) } {
            // Abandoned: the previous owner exited mid-exchange; ours now.
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(handle, std::marker::PhantomData)),
            _ => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "another program has been using the device for too long",
            )),
        }
    }
}

impl Drop for NamedMutex {
    fn drop(&mut self) {
        // SAFETY: This guard is constructed only after this thread acquired
        // ownership; its drop runs on the owner thread in current callers.
        unsafe { ReleaseMutex(self.0.raw()) };
    }
}
