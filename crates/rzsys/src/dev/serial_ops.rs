//! COM port setup and timeouts.

use std::io;
use std::mem::size_of;

use windows_sys::Win32::Devices::Communication::{
    GetCommState, PurgeComm, SetCommState, SetCommTimeouts, SetupComm, COMMTIMEOUTS, DCB, NOPARITY,
    ONESTOPBIT,
};

use super::Handle;

/// The line settings. A USB virtual COM port ignores the rate, but
/// the driver wants one.
const BAUD: u32 = 115_200;
// DCB bit fields.
const F_BINARY: u32 = 1;
const DTR_CONTROL_ENABLE: u32 = 1 << 4;
const RTS_CONTROL_ENABLE: u32 = 1 << 12;

impl Handle {
    pub fn configure_serial(&self) -> io::Result<()> {
        let mut dcb = DCB {
            DCBlength: size_of::<DCB>() as u32,
            ..Default::default()
        };
        // SAFETY: The live handle and writable DCB are valid through the call.
        if unsafe { GetCommState(self.raw(), &mut dcb) } == 0 {
            return Err(io::Error::last_os_error());
        }
        dcb.BaudRate = BAUD;
        dcb.ByteSize = 8;
        dcb.Parity = NOPARITY;
        dcb.StopBits = ONESTOPBIT;
        // Binary, no flow control, DTR and RTS on: what a terminal
        // program sets, and what some USB serial functions wait for
        // before they send.
        dcb._bitfield = F_BINARY | DTR_CONTROL_ENABLE | RTS_CONTROL_ENABLE;
        // SAFETY: The live handle and initialized DCB are valid through the call.
        if unsafe { SetCommState(self.raw(), &dcb) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Scalar sizes and a live COM handle.
        unsafe { SetupComm(self.raw(), 4096, 4096) };
        Ok(())
    }

    pub fn serial_timeouts(&self, ms: u32, write_ms: u32) -> io::Result<()> {
        let t = COMMTIMEOUTS {
            ReadIntervalTimeout: u32::MAX,
            ReadTotalTimeoutMultiplier: u32::MAX,
            // MAXDWORD here would mean "never wait".
            ReadTotalTimeoutConstant: ms.clamp(1, u32::MAX - 1),
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: write_ms,
        };
        // SAFETY: The initialized timeout struct and handle are live.
        if unsafe { SetCommTimeouts(self.raw(), &t) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn purge_serial(&self, flags: u32) -> io::Result<()> {
        // SAFETY: The handle is live; arbitrary flags either work or fail.
        if unsafe { PurgeComm(self.raw(), flags) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}
