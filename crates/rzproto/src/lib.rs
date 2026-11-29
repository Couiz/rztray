//! Razer HID protocol over feature reports.
//!
//! [`catalog`] describes every device by product id: what it is, how to
//! talk to it and which settings it has (docs/devices.md). [`io`] finds connected
//! devices and carries reports; [`proto`] holds the wire protocols. A
//! [`Session`] is an open device, and [`cap`] reads and writes its
//! settings under the write-after-read rule ([`ledger`]); [`dump`] writes
//! the read-only diagnostics report. A device connected over Bluetooth LE
//! has no HID channel: a [`BleSession`] talks the 8-byte-header GATT framing to its GATT
//! service.
//!
//! The Viper V4 Pro mouse ([`Device`]) and the BlackWidow V3 Pro keyboard
//! ([`Keyboard`]) are the two verified devices, each talked to through one
//! HID collection (the mouse's interface MI_03, the keyboard's MI_02;
//! 91-byte feature report). No Razer driver is involved. See
//! docs/protocol.md.

mod action;
pub mod ble;
pub mod cap;
pub mod catalog;
#[cfg(feature = "demo")]
pub mod demo;
mod device;
pub mod dump;
mod effect;
mod error;
pub mod io;
mod keyboard;
pub mod keys;
pub mod ledger;
pub mod proto;
pub mod session;

/// The old path of the Windows HID transport.
pub use io::hid;

pub use action::{
    Action, Button, DpiAction, Layer, MouseButton, PadInput, PowerAction, ProfileAction,
};
pub use ble::BleSession;
pub use cap::{CapKind, SettingKey};
pub use catalog::{Category, DeviceInfo, Link};
pub use device::*;
pub use effect::{Colors, Direction, Effect, Rgb, Speed, EFFECT_NAMES};
pub use error::{Error, Result};
pub use io::{enumerate, enumeration, Collection, Enumeration, FeatureIo, Found, Transport};
pub use keyboard::*;
pub use proto::p25::{Command, Report, Status, REPORT_LEN};
pub use session::{Frame, Session, Unreadable};

pub const VENDOR_ID: u16 = 0x1532;
/// The mouse on a USB cable.
pub const PID_WIRED: u16 = 0x00E5;
/// The HyperSpeed dongle.
pub const PID_DONGLE: u16 = 0x00E6;
/// The BlackWidow V3 Pro on a USB cable.
pub const KBD_PID_WIRED: u16 = 0x025A;
/// The BlackWidow V3 Pro's HyperSpeed dongle. (`0x025B` is its Bluetooth
/// link, which carries no feature reports.)
pub const KBD_PID_DONGLE: u16 = 0x025C;
