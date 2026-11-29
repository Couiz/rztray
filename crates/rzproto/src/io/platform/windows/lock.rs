//! The Win32 half of [`crate::io::lock`]: the named mutex.

use rzsys::dev::NamedMutex;

use crate::Result;

const LOCK_WAIT_MS: u32 = 5000;

/// Exclusive use of a device, held while a transport is open.
pub struct DeviceLock {
    _mutex: NamedMutex,
}

impl DeviceLock {
    /// Waits up to 5 s for the mutex `name`.
    pub fn acquire(name: &str) -> Result<DeviceLock> {
        Ok(DeviceLock {
            _mutex: NamedMutex::acquire(name, LOCK_WAIT_MS)?,
        })
    }
}
