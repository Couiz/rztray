use std::fmt;
use std::io;

use crate::proto::p25::{Command, Status};

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    NotFound,
    KeyboardNotFound,
    Crc,
    /// The response belongs to another command (another program is talking
    /// to the device at the same time, e.g. Synapse).
    Mismatch {
        sent: Command,
        got: (u8, u8),
    },
    /// The response does not echo the request's rolling transaction id:
    /// like [`Error::Mismatch`], another program is talking to the device.
    TidMismatch {
        sent: Command,
        tid: u8,
        got: u8,
    },
    Status {
        cmd: Command,
        status: Status,
    },
    /// The device answered with something this crate does not understand.
    Unexpected {
        cmd: Command,
        data: Vec<u8>,
    },
    InvalidArgument(String),
    /// A write to an untested device whose setting was not read
    /// successfully first (the write-after-read rule, docs/protocol.md section 5).
    /// Names the setting.
    NotRead(String),
    /// The device, or its catalog entry, does not have this feature or
    /// transport. Says what is missing.
    Unsupported(String),
    /// A read-only session refused a request that is not a read. Names the
    /// request.
    ReadOnly(String),
    /// After a write, the device reported another value than the one
    /// written. Names the setting.
    NotKept(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "HID I/O error: {e}"),
            Error::NotFound => f.write_str("no Razer Viper V4 Pro found (cable 1532:00E5 or dongle 1532:00E6)"),
            Error::KeyboardNotFound => f.write_str(
                "no Razer BlackWidow V3 Pro found (cable 1532:025A or dongle 1532:025C)",
            ),
            Error::Crc => f.write_str("response has a bad checksum"),
            Error::Mismatch { sent, got } => write!(
                f,
                "sent {sent} but got a response for {:02x}/{:02x}; is another program (Synapse?) using the device?",
                got.0, got.1
            ),
            Error::TidMismatch { sent, tid, got } => write!(
                f,
                "sent {sent} with transaction id {tid:02x} but the response has {got:02x}; is another program (Synapse?) using the device?"
            ),
            Error::Status { cmd, status } => write!(f, "{cmd}: {status}"),
            Error::Unexpected { cmd, data } => write!(f, "{cmd}: unexpected response {data:02x?}"),
            Error::InvalidArgument(msg) => f.write_str(msg),
            Error::NotRead(setting) => write!(
                f,
                "{setting} was not read from this untested device, so it is not written"
            ),
            Error::Unsupported(what) => write!(f, "not supported: {what}"),
            Error::ReadOnly(request) => write!(f, "read-only session: {request} not sent"),
            Error::NotKept(setting) => write!(
                f,
                "the device did not keep {setting}: it reads back another value"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
