//! The system half of [`crate::io`]: everything that asks the operating
//! system for devices or opens them. One implementation is compiled in,
//! picked by target; the rest of the crate calls it through the same
//! modules on every target, with no `cfg` of its own.
//!
//! - [`hid`]: HID collections (`collections`) and opening one as a
//!   session's channel (`open_channel`).
//! - [`events`]: waiting for a device's input reports (`Listener`).
//! - [`lock`]: the named mutex per device (`DeviceLock`).
//! - [`ble`]: GATT services of paired Bluetooth LE devices (`services`)
//!   and opening one (`open`, `GattService`).
//! - [`serial`]: COM ports (`ports`) and opening one (`open`, `SerialIo`).
//! - [`ks`]: camera video interfaces (`interfaces`) and their properties
//!   (`open`, `KsIo`).
//!
//! `windows/` is the Win32 implementation. `unsupported.rs` stands in on
//! every other target: it lists nothing and fails to open with
//! [`crate::Error::Unsupported`]. A new system is one more directory here.
//!
//! With the `demo` feature, `demo.rs` goes in front of the system's: once
//! [`crate::demo::start`] has run it lists and opens simulated devices
//! only, and until then passes everything through.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as system;

#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
use self::unsupported as system;

#[cfg(not(feature = "demo"))]
pub use self::system::{ble, events, hid, ks, lock, serial};

#[cfg(feature = "demo")]
mod demo;
#[cfg(feature = "demo")]
pub use self::demo::{ble, events, hid, ks, lock, serial};
