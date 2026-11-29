//! [`crate::io::platform`] with simulated devices in front of the
//! system's (feature `demo`). Until [`crate::demo::start`] runs, every
//! call goes to the system; after, only the simulated devices are listed
//! and opened, and nothing reaches real hardware: the legacy opening by
//! PID finds no device, and the device locks are this process's own, so
//! a real rztray or rzctl never waits on the demo.

use super::system;

pub mod hid {
    //! The system's HID transport, with the simulated collections listed
    //! and opened in its place.

    use crate::io::{FeatureIo, Raw, Shape};
    use crate::Result;

    // The rest of the system's transport, which only Windows has: its
    // types, and the legacy opening, which finds no device while the
    // demo runs.
    #[cfg(windows)]
    pub use super::system::hid::{HidIo, HidReportIo, HidTransport};
    #[cfg(windows)]
    pub use legacy::*;

    #[cfg(windows)]
    mod legacy {
        use super::super::system::hid as system;
        use super::{FeatureIo, Result};
        use crate::io::Found;
        use crate::proto::p25::P25;
        use crate::{Device, Error, Keyboard};

        fn not_found() -> Error {
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "the demo opens simulated devices only",
            ))
        }

        pub fn open_io(path: &str, feature_len: usize) -> Result<Box<dyn FeatureIo>> {
            if crate::demo::active() {
                return Err(not_found());
            }
            system::open_io(path, feature_len)
        }

        pub fn open() -> Result<Device<system::HidTransport>> {
            if crate::demo::active() {
                return Err(Error::NotFound);
            }
            system::open()
        }

        pub fn open_pid(pid: u16) -> Result<Device<system::HidTransport>> {
            if crate::demo::active() {
                return Err(Error::NotFound);
            }
            system::open_pid(pid)
        }

        pub fn open_keyboard() -> Result<Keyboard<system::HidTransport>> {
            if crate::demo::active() {
                return Err(Error::KeyboardNotFound);
            }
            system::open_keyboard()
        }

        pub fn open_keyboard_pid(pid: u16) -> Result<Keyboard<system::HidTransport>> {
            if crate::demo::active() {
                return Err(Error::KeyboardNotFound);
            }
            system::open_keyboard_pid(pid)
        }

        pub fn open_found(found: &Found) -> Result<(system::HidTransport, P25)> {
            if crate::demo::active() {
                return Err(Error::NotFound);
            }
            system::open_found(found)
        }
    }

    pub(crate) fn collections() -> Result<(Vec<Raw>, bool)> {
        match crate::demo::hid_collections() {
            Some(raw) => Ok((raw, true)),
            None => super::system::hid::collections(),
        }
    }

    /// Opens one collection as a session's channel.
    pub fn open_channel(path: &str, shape: &Shape) -> Result<Box<dyn FeatureIo>> {
        match crate::demo::open_hid(path) {
            Some(io) => io,
            None => super::system::hid::open_channel(path, shape),
        }
    }
}

pub mod lock {
    //! The named mutex, or while the demo runs a lock of this process
    //! only.

    use crate::Result;

    /// Exclusive use of a device, held while a transport is open.
    // Only held, never read.
    #[allow(dead_code)]
    pub struct DeviceLock(Held);

    #[allow(dead_code)]
    enum Held {
        System(super::system::lock::DeviceLock),
        Demo(crate::demo::DemoLock),
    }

    impl DeviceLock {
        pub fn acquire(name: &str) -> Result<DeviceLock> {
            if let Some(l) = crate::demo::lock(name) {
                return Ok(DeviceLock(Held::Demo(l)));
            }
            super::system::lock::DeviceLock::acquire(name).map(|l| DeviceLock(Held::System(l)))
        }
    }
}

pub mod ble {
    use std::io;
    use std::time::Duration;

    use crate::catalog::Guid;
    use crate::io::ble::{GattIo, RawService};

    /// An open GATT service: the system's, or a simulated one.
    pub enum GattService {
        System(super::system::ble::GattService),
        Demo(Box<dyn GattIo + Send>),
    }

    pub fn open(path: &str, service: Guid, write: Guid, notify: Guid) -> io::Result<GattService> {
        match crate::demo::open_gatt(path) {
            Some(io) => io.map(GattService::Demo),
            None => super::system::ble::open(path, service, write, notify).map(GattService::System),
        }
    }

    pub fn services() -> (Vec<RawService>, bool) {
        match crate::demo::ble_services() {
            Some(s) => (s, true),
            None => super::system::ble::services(),
        }
    }

    impl GattIo for GattService {
        fn listen(&mut self) -> io::Result<()> {
            match self {
                GattService::System(g) => g.listen(),
                GattService::Demo(g) => g.listen(),
            }
        }
        fn unlisten(&mut self) {
            match self {
                GattService::System(g) => g.unlisten(),
                GattService::Demo(g) => g.unlisten(),
            }
        }
        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            match self {
                GattService::System(g) => g.write(bytes),
                GattService::Demo(g) => g.write(bytes),
            }
        }
        fn next(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
            match self {
                GattService::System(g) => g.next(timeout),
                GattService::Demo(g) => g.next(timeout),
            }
        }
    }
}

pub mod serial {
    pub use super::system::serial::SerialIo;

    use crate::catalog::SerialFraming;
    use crate::io::serial::RawPort;
    use crate::io::FeatureIo;
    use crate::Result;

    pub fn open(path: &str, framing: SerialFraming) -> Result<Box<dyn FeatureIo>> {
        match crate::demo::open_serial(path) {
            Some(io) => io,
            None => super::system::serial::open(path, framing),
        }
    }

    pub fn ports() -> (Vec<RawPort>, bool) {
        match crate::demo::serial_ports() {
            Some(p) => (p, true),
            None => super::system::serial::ports(),
        }
    }
}

pub mod ks {
    use std::io;

    use crate::io::ks::{PropertyIo, RawCamera};

    /// An open video interface: the system's, or a simulated camera.
    pub enum KsIo {
        System(super::system::ks::KsIo),
        Demo(Box<dyn PropertyIo + Send>),
    }

    pub fn open(path: &str) -> io::Result<KsIo> {
        match crate::demo::open_camera(path) {
            Some(io) => io.map(KsIo::Demo),
            None => super::system::ks::open(path).map(KsIo::System),
        }
    }

    pub fn interfaces() -> (Vec<RawCamera>, bool) {
        match crate::demo::cameras() {
            Some(c) => (c, true),
            None => super::system::ks::interfaces(),
        }
    }

    impl PropertyIo for KsIo {
        fn property(&mut self, request: &[u8], data: &mut [u8]) -> io::Result<usize> {
            match self {
                KsIo::System(k) => k.property(request, data),
                KsIo::Demo(k) => k.property(request, data),
            }
        }
    }
}

pub mod events {
    //! The system's listener; while the demo runs none opens: the
    //! simulated devices report nothing on their own.

    use std::io;

    pub use super::system::events::Stopper;

    pub struct Listener(super::system::events::Listener);

    impl Listener {
        pub fn open(paths: &[String], stop: &Stopper) -> io::Result<Listener> {
            if crate::demo::active() {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "the demo's devices report no events",
                ));
            }
            super::system::events::Listener::open(paths, stop).map(Listener)
        }

        pub fn wait(&mut self) -> io::Result<Option<Vec<u8>>> {
            self.0.wait()
        }
    }
}
