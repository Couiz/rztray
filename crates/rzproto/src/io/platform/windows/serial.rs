//! The Win32 half of [`crate::io::serial`]: listing COM ports through
//! SetupDi and the registry, and opening one.

use std::io;
use std::time::{Duration, Instant};

use windows_sys::Win32::Devices::Communication::{
    PURGE_RXABORT, PURGE_RXCLEAR, PURGE_TXABORT, PURGE_TXCLEAR,
};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE};

use crate::catalog::{Guid, SerialFraming};
use crate::io::serial::{
    is_port_name, parse_instance_id, port_in_friendly_name, port_name, splitter,
};
use crate::io::serial::{Framer, RawPort};
use crate::io::{FeatureIo, ReportIo};
use crate::{Error, Result, VENDOR_ID};

/// How long a write may take.
const WRITE_TIMEOUT_MS: u32 = 1000;
/// How much is read at a time.
const CHUNK: usize = 256;

/// An open COM port. Holds no lock: a [`crate::Session`] holds its
/// device's.
pub struct SerialIo {
    handle: rzsys::dev::Handle,
    name: String,
    framer: Framer,
}

/// Opens the port at `path` (`\\.\COM5`) for a framing.
pub fn open(path: &str, framing: SerialFraming) -> Result<Box<dyn FeatureIo>> {
    let name = port_name(path)
        .ok_or_else(|| Error::InvalidArgument(format!("{path} is not a COM port")))?
        .to_string();
    let handle = match rzsys::dev::Handle::open(path, GENERIC_READ | GENERIC_WRITE, 0, 0) {
        Ok(handle) => handle,
        Err(e) => {
            if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("{name} is open in another program (Synapse?); close it and try again"),
                )
                .into());
            }
            return Err(e.into());
        }
    };
    let mut port = SerialIo {
        handle,
        name,
        framer: Framer::new(splitter(framing)),
    };
    port.configure()?;
    Ok(Box::new(port))
}

impl SerialIo {
    fn configure(&mut self) -> io::Result<()> {
        self.handle.configure_serial()?;
        self.timeouts(1)?;
        let all = PURGE_RXABORT | PURGE_RXCLEAR | PURGE_TXABORT | PURGE_TXCLEAR;
        self.handle.purge_serial(all)?;
        Ok(())
    }

    /// A read returns as soon as any byte is there, else after `ms`.
    fn timeouts(&self, ms: u32) -> io::Result<()> {
        self.handle.serial_timeouts(ms, WRITE_TIMEOUT_MS)
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        let done = self.handle.write(buf)?;
        if done < buf.len() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("{} did not take the request", self.name),
            ));
        }
        Ok(())
    }
}

fn no_reports() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "a serial port has no feature or input reports to get",
    )
}

impl FeatureIo for SerialIo {
    fn set_feature(&mut self, _buf: &[u8]) -> io::Result<()> {
        Err(no_reports())
    }

    fn get_feature(&mut self, _buf: &mut [u8]) -> io::Result<()> {
        Err(no_reports())
    }

    fn reports(&mut self) -> Option<&mut dyn ReportIo> {
        Some(self)
    }
}

impl ReportIo for SerialIo {
    fn write_output(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write_all(buf)
    }

    fn set_output(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write_all(buf)
    }

    fn read_input(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(p) = self.framer.next_packet() {
                return Ok(Some(p));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.timeouts(left.as_millis().min(u32::MAX as u128) as u32)?;
            let mut buf = [0u8; CHUNK];
            let n = self.handle.read(&mut buf)?;
            self.framer.push(&buf[..n]);
        }
    }

    fn get_input(&mut self, _buf: &mut [u8]) -> io::Result<()> {
        Err(no_reports())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.framer.clear();
        self.handle.purge_serial(PURGE_RXABORT | PURGE_RXCLEAR)?;
        Ok(())
    }
}

// ---- enumeration ------------------------------------------------------------

/// The COM ports of present Razer USB devices, and whether every port
/// was read. Opens nothing: SetupDi and the registry only.
pub fn ports() -> (Vec<RawPort>, bool) {
    let (found, complete) = rzsys::dev::setup::ports(
        |id| parse_instance_id(id).is_some_and(|p| p.vid == VENDOR_ID),
        is_port_name,
        |friendly| port_in_friendly_name(friendly).map(str::to_string),
    );
    (
        found
            .into_iter()
            .map(|p| RawPort {
                parsed: parse_instance_id(&p.instance_id).expect("accepted COM device"),
                name: p.port_name,
                container: p.container.map(Guid),
            })
            .collect(),
        complete,
    )
}
