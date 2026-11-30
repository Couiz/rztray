//! The 64-byte class/id reports (Barracuda V2 Pro, Hammerhead V3, Mako, Kraken V4 X
//! Sensa).
//!
//! A sibling of the 90-byte report in 64-byte reports (report id included). After
//! the report id:
//!
//! ```text
//! [0] status  [1] tid  [2..3] remaining  [4..5] size (big-endian)
//! [6] class   [7] id   [8..61] arguments  [61] XOR of 2..=60  [62] 0
//! ```
//!
//! - Hammerhead V3, Kraken V4 X Sensa: feature report 2.
//! - Mako, Mako X: feature report 7.
//! - Barracuda V2 Pro: the same frame as
//!   output report 2 (`WriteFile`), answered with input report 2, where
//!   status 10 marks a notification rather than an answer.
//!
//! The transaction id is `(device type << 5) | n`, `n` counting 1..=31,
//! unless the entry has its own policy (the Airoha headset sends 0x60).
//! Answers echo the transaction id, class and id; status 1 (busy) and 0
//! (new) mean the answer is not there yet. The size field is 16 bits;
//! Synapse sets `remaining` only when it passes an explicit length (the
//! Mako's EQ bands), and then to that length.
//!
//! Layouts: docs/protocol.md section 4.1. From Synapse's code, not checked on
//! hardware. Synapse does not check the answer's checksum, so neither do
//! we.

use std::cell::RefCell;

use super::p25::{Command, Status, TidCounter};
use super::FamilyChannel;
use crate::catalog::{DeviceInfo, HidChannel, ReportIo, TidPolicy, Timing, TransportSpec};
use crate::io::Shape;
use crate::session::{ReplyAs, Request, SendAs, Session, Verdict};
use crate::{Error, Result};

/// The report length, report id included.
pub const REPORT_LEN: usize = 64;
/// The bytes before the arguments, after the report id.
const HEADER_LEN: usize = 8;
/// Where the checksum goes, after the report id.
const CRC_AT: usize = 61;
/// The arguments' room: bytes 8..61 after the report id.
pub const ARGS_LEN: usize = CRC_AT - HEADER_LEN;
/// The status the Airoha headset gives its notifications (input report
/// 2 also carries events).
const STATUS_NOTIFICATION: u8 = 10;

/// Feature report 2 (7 on the Mako) of 64 bytes, report id included; the
/// headset variant sends the same frame as output report 2 and answers
/// with input report 2. From Synapse's code,
/// not checked on hardware.
pub(crate) const fn channel(io: ReportIo) -> FamilyChannel {
    FamilyChannel {
        name: "64-byte class/id reports",
        shape: match io {
            ReportIo::Feature => Shape::feature(64),
            ReportIo::OutputInput => Shape::output_input(64, 64),
        },
        probe: None,
    }
}

// ---- the frame -------------------------------------------------------------------

/// One 64-byte class/id report request or answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub status: Status,
    pub tid: u8,
    pub remaining: u16,
    pub size: u16,
    pub class: u8,
    pub id: u8,
    /// Up to [`ARGS_LEN`] bytes; the rest of the report is zeros.
    pub args: Vec<u8>,
}

impl Packet {
    /// A request of `cmd` (status new, `remaining` 0): `cmd.size` in the
    /// size field and `args` after the header.
    pub fn request(tid: u8, cmd: Command, args: &[u8]) -> Packet {
        Packet {
            status: Status::New,
            tid,
            remaining: 0,
            size: cmd.size.into(),
            class: cmd.class,
            id: cmd.id,
            args: args.to_vec(),
        }
    }

    /// The answer a device gives to this request: its header with
    /// `status`, and `data` as the arguments and their size.
    pub fn answer(&self, status: Status, data: &[u8]) -> Packet {
        Packet {
            status,
            remaining: 0,
            size: data.len() as u16,
            args: data.to_vec(),
            ..self.clone()
        }
    }

    /// The report, `report_id` first, with the checksum. Fails when the
    /// arguments do not fit.
    pub fn encode(&self, report_id: u8) -> Result<Vec<u8>> {
        if self.args.len() > ARGS_LEN {
            return Err(Error::InvalidArgument(format!(
                "{:02x}/{:02x}: {} bytes of arguments, a 64-byte class/id report has room for {ARGS_LEN}",
                self.class,
                self.id,
                self.args.len()
            )));
        }
        let mut b = vec![0u8; REPORT_LEN];
        b[0] = report_id;
        let r = &mut b[1..];
        r[0] = status_code(self.status);
        r[1] = self.tid;
        r[2..4].copy_from_slice(&self.remaining.to_be_bytes());
        r[4..6].copy_from_slice(&self.size.to_be_bytes());
        r[6] = self.class;
        r[7] = self.id;
        r[HEADER_LEN..HEADER_LEN + self.args.len()].copy_from_slice(&self.args);
        r[CRC_AT] = crc(r);
        Ok(b)
    }

    /// Reads a report of `report_id`, id first. `None` for another
    /// report id or a short report.
    pub fn decode(report_id: u8, buf: &[u8]) -> Option<Packet> {
        if buf.len() < REPORT_LEN || buf[0] != report_id {
            return None;
        }
        let r = &buf[1..];
        Some(Packet {
            status: Status::from(r[0]),
            tid: r[1],
            remaining: u16::from_be_bytes([r[2], r[3]]),
            size: u16::from_be_bytes([r[4], r[5]]),
            class: r[6],
            id: r[7],
            args: r[HEADER_LEN..CRC_AT].to_vec(),
        })
    }

    /// The arguments the size field covers.
    pub fn data(&self) -> &[u8] {
        let n = usize::from(self.size).min(self.args.len());
        &self.args[..n]
    }
}

fn status_code(s: Status) -> u8 {
    match s {
        Status::New => 0,
        Status::Busy => 1,
        Status::Ok => 2,
        Status::Failed => 3,
        Status::Timeout => 4,
        Status::NotSupported => 5,
        Status::Other(b) => b,
    }
}

/// XOR of bytes 2..=60 after the report id (Synapse XORs from 2 over
/// the whole buffer while 61 and 62 are still 0).
fn crc(r: &[u8]) -> u8 {
    r[2..CRC_AT].iter().fold(0, |a, b| a ^ b)
}

// ---- the channel -----------------------------------------------------------------

/// An entry's 64-byte class/id report channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    pub io: ReportIo,
    pub report_id: u8,
    pub dev_type: u8,
    pub tid: Option<TidPolicy>,
    pub timing: Timing,
}

impl Channel {
    /// The entry's channel, when it talks the 64-byte class/id reports.
    pub fn of(info: &DeviceInfo) -> Option<Channel> {
        match info.transport {
            TransportSpec::Hid {
                channel:
                    HidChannel::P40 {
                        io,
                        report_id,
                        dev_type,
                        tid,
                        timing,
                    },
                ..
            } => Some(Channel {
                io,
                report_id,
                dev_type,
                tid,
                timing,
            }),
            _ => None,
        }
    }

    /// The Mako speakers: report 7.
    pub fn is_mako(&self) -> bool {
        self.report_id == 7
    }

    /// The Airoha headset: output and input reports.
    pub fn is_headset(&self) -> bool {
        self.io == ReportIo::OutputInput
    }
}

thread_local! {
    /// The transaction id counters. Synapse keeps one per device; the
    /// device only echoes the id, so one per thread does the same job.
    static TIDS: RefCell<(u8, TidCounter)> = RefCell::new((0, TidCounter::default()));
}

/// The next transaction id for `cmd` with device type `dev_type`.
fn next_tid(policy: Option<TidPolicy>, dev_type: u8, cmd: Command) -> u8 {
    TIDS.with(|t| {
        let mut t = t.borrow_mut();
        match policy {
            Some(p) => t.1.next(&p, cmd),
            None => {
                // `n` counts 1..=31.
                t.0 = t.0 % 31 + 1;
                (dev_type << 5) | t.0
            }
        }
    })
}

/// Starts the counters over, so tests see the same ids every run.
#[cfg(test)]
pub(crate) fn reset_tids() {
    TIDS.with(|t| *t.borrow_mut() = (0, TidCounter::default()));
}

/// How one request goes out, beyond its command and arguments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The device type the transaction id carries, when it is not the
    /// entry's (Synapse reads the battery as device type 0).
    pub dev_type: Option<u8>,
    /// The `remaining` field (0 but for the Mako's EQ bands).
    pub remaining: u16,
}

/// Sends a request and waits for its answer, whatever its status but
/// busy. Fails on sessions that do not talk the 64-byte class/id reports.
pub(crate) fn exchange(s: &mut Session, cmd: Command, args: &[u8], opt: Options) -> Result<Packet> {
    let Some(ch) = Channel::of(s.info()) else {
        return Err(Error::Unsupported(format!(
            "{} does not talk the 64-byte class/id reports",
            s.info().name
        )));
    };
    let tid = next_tid(ch.tid, opt.dev_type.unwrap_or(ch.dev_type), cmd);
    let mut req = Packet::request(tid, cmd, args);
    req.remaining = opt.remaining;
    let bytes = req.encode(ch.report_id)?;
    let (send, reply) = match ch.io {
        ReportIo::Feature => (
            SendAs::Feature,
            ReplyAs::Feature {
                id: ch.report_id,
                len: REPORT_LEN,
            },
        ),
        ReportIo::OutputInput => (SendAs::Output, ReplyAs::Input),
    };
    let request = Request {
        bytes: &bytes,
        send,
        reply,
        read: cmd.is_read(),
        timing: ch.timing,
    };
    let polled = ch.io == ReportIo::Feature;
    let r = s.port().request(&request, |r| {
        let Some(a) = Packet::decode(ch.report_id, r) else {
            return Ok(Verdict::Skip);
        };
        // Another request's answer, or a notification.
        if a.tid != tid || a.status == Status::Other(STATUS_NOTIFICATION) {
            return Ok(Verdict::Skip);
        }
        if (a.class, a.id) != (cmd.class, cmd.id) {
            // A polled feature report keeps the last answer: another
            // program's. Input reports may carry anything, so keep
            // reading.
            if polled {
                return Err(Error::Mismatch {
                    sent: cmd,
                    got: (a.class, a.id),
                });
            }
            return Ok(Verdict::Skip);
        }
        Ok(match a.status {
            Status::Busy | Status::New => Verdict::Skip,
            _ => Verdict::Take,
        })
    })?;
    Packet::decode(ch.report_id, &r).ok_or(Error::Unexpected { cmd, data: r })
}

/// Sends a request and returns the answer's data, failing on any status
/// but OK or when the data is shorter than `len`.
pub(crate) fn query(s: &mut Session, cmd: Command, args: &[u8], len: usize) -> Result<Vec<u8>> {
    query_with(s, cmd, args, len, Options::default())
}

/// [`query`] with [`Options`].
pub(crate) fn query_with(
    s: &mut Session,
    cmd: Command,
    args: &[u8],
    len: usize,
    opt: Options,
) -> Result<Vec<u8>> {
    let a = exchange(s, cmd, args, opt)?;
    if a.status != Status::Ok {
        return Err(Error::Status {
            cmd,
            status: a.status,
        });
    }
    let data = a.data().to_vec();
    if data.len() < len {
        return Err(Error::Unexpected { cmd, data });
    }
    Ok(data)
}

/// Sends a write, failing on any status but OK.
pub(crate) fn command(s: &mut Session, cmd: Command, args: &[u8]) -> Result<()> {
    command_with(s, cmd, args, Options::default())
}

/// [`command`] with [`Options`].
pub(crate) fn command_with(s: &mut Session, cmd: Command, args: &[u8], opt: Options) -> Result<()> {
    query_with(s, cmd, args, 0, opt).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn frame_layout() {
        // 18/85 [1], tid 0x61, feature report 2.
        let p = Packet::request(0x61, Command::new(0x18, 0x85, 1), &[1]);
        let b = p.encode(2).unwrap();
        assert_eq!(b.len(), 64);
        assert_eq!(hex(&b[..10]), "02006100000001188501");
        assert_eq!(b[1 + 61], 0x01 ^ 0x18 ^ 0x85 ^ 0x01);
        assert_eq!(b[1 + 62], 0);
        let back = Packet::decode(2, &b).unwrap();
        assert_eq!(back.data(), [1]);
        assert_eq!(back.args.len(), ARGS_LEN);
        assert_eq!(
            Packet {
                args: vec![1],
                ..back
            },
            p
        );
        assert_eq!(Packet::decode(7, &b), None);
        assert_eq!(Packet::decode(2, &b[..63]), None);
        // A 16-bit size, and `remaining`.
        let mut big = Packet::request(0x20, Command::new(0x0f, 0x03, 0), &[]);
        big.size = 0x0123;
        big.remaining = 14;
        let b = big.encode(7).unwrap();
        assert_eq!(hex(&b[..9]), "07002000 0e01230f03".replace(' ', ""));
        // The answer's data is what its size covers.
        let a = p.answer(Status::Ok, &[1, 0]);
        let d = Packet::decode(2, &a.encode(2).unwrap()).unwrap();
        assert_eq!(d.status, Status::Ok);
        assert_eq!((d.tid, d.class, d.id), (0x61, 0x18, 0x85));
        assert_eq!(d.data(), [1, 0]);
        // Too many arguments.
        assert!(
            Packet::request(0, Command::new(0, 0, 0), &[0; ARGS_LEN + 1])
                .encode(2)
                .is_err()
        );
    }

    #[test]
    fn transaction_ids() {
        reset_tids();
        let cmd = Command::new(0x18, 0x85, 1);
        let ids: Vec<u8> = (0..33).map(|_| next_tid(None, 3, cmd)).collect();
        assert_eq!(ids[0], 0x61);
        assert_eq!(ids[30], 0x7f);
        assert_eq!(ids[31], 0x61);
        assert_eq!(next_tid(None, 0, cmd), 0x03);
        assert_eq!(next_tid(Some(TidPolicy::Fixed(0x60)), 3, cmd), 0x60);
        assert_eq!(next_tid(Some(TidPolicy::Fixed(0x60)), 0, cmd), 0x60);
    }
}
