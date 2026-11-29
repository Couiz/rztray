//! [`crate::io::platform`] on a system rzproto does not talk to devices
//! on yet: nothing is listed, and opening fails with
//! [`Error::Unsupported`]. The library, its catalog and protocols still
//! build and run their tests here.

use crate::Error;

const WHY: &str = "talking to devices needs Windows";

fn unsupported() -> Error {
    Error::Unsupported(WHY.into())
}

fn io_unsupported() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Unsupported, WHY)
}

pub mod hid {
    //! No HID transport: enumerating fails, so [`crate::io::enumerate`]
    //! does.

    use crate::io::{FeatureIo, Raw, Shape};
    use crate::{Error, Result};

    pub(crate) fn collections() -> Result<(Vec<Raw>, bool)> {
        Err(Error::Unsupported("HID enumeration needs Windows".into()))
    }

    /// Opens one collection as a session's channel: never, here.
    pub fn open_channel(_path: &str, _shape: &Shape) -> Result<Box<dyn FeatureIo>> {
        Err(super::unsupported())
    }
}

pub mod lock {
    use crate::Result;

    /// Exclusive use of a device. Never held here: no device opens.
    pub struct DeviceLock(());

    impl DeviceLock {
        pub fn acquire(_name: &str) -> Result<DeviceLock> {
            Err(super::unsupported())
        }
    }
}

pub mod ble {
    use std::io;
    use std::time::Duration;

    use crate::catalog::Guid;
    use crate::io::ble::{GattIo, RawService};

    /// An open GATT service. None opens here.
    pub enum GattService {}

    pub fn open(
        _path: &str,
        _service: Guid,
        _write: Guid,
        _notify: Guid,
    ) -> io::Result<GattService> {
        Err(super::io_unsupported())
    }

    pub fn services() -> (Vec<RawService>, bool) {
        (Vec::new(), true)
    }

    impl GattIo for GattService {
        fn listen(&mut self) -> io::Result<()> {
            match *self {}
        }
        fn unlisten(&mut self) {
            match *self {}
        }
        fn write(&mut self, _bytes: &[u8]) -> io::Result<()> {
            match *self {}
        }
        fn next(&mut self, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
            match *self {}
        }
    }
}

pub mod serial {
    use crate::catalog::SerialFraming;
    use crate::io::serial::RawPort;
    use crate::io::FeatureIo;
    use crate::Result;

    /// An open COM port. None opens here.
    pub enum SerialIo {}

    pub fn open(_path: &str, _framing: SerialFraming) -> Result<Box<dyn FeatureIo>> {
        Err(super::unsupported())
    }

    pub fn ports() -> (Vec<RawPort>, bool) {
        (Vec::new(), true)
    }
}

pub mod ks {
    use std::io;

    use crate::io::ks::{PropertyIo, RawCamera};

    /// An open video interface. None opens here.
    pub enum KsIo {}

    pub fn open(_path: &str) -> io::Result<KsIo> {
        Err(super::io_unsupported())
    }

    pub fn interfaces() -> (Vec<RawCamera>, bool) {
        (Vec::new(), true)
    }

    impl PropertyIo for KsIo {
        fn property(&mut self, _request: &[u8], _data: &mut [u8]) -> io::Result<usize> {
            match *self {}
        }
    }
}

pub mod events {
    use std::io;

    /// Ends a listener's wait. None waits here.
    #[derive(Clone)]
    pub struct Stopper(());

    impl Stopper {
        pub fn new() -> io::Result<Stopper> {
            Ok(Stopper(()))
        }

        pub fn stop(&self) {}
    }

    /// Collections waited on for their input reports. None opens here.
    pub enum Listener {}

    impl Listener {
        pub fn open(_paths: &[String], _stop: &Stopper) -> io::Result<Listener> {
            Err(super::io_unsupported())
        }

        pub fn wait(&mut self) -> io::Result<Option<Vec<u8>>> {
            match *self {}
        }
    }
}
