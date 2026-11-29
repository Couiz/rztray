//! The Win32 implementation of [`crate::io::platform`]: SetupAPI,
//! `hid.dll`, the Bluetooth LE GATT API, COM ports, kernel streaming and
//! named mutexes.

pub mod ble;
pub mod events;
pub mod hid;
pub mod ks;
pub mod lock;
pub mod serial;
