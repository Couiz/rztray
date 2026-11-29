//! The 8-byte-header GATT framing: Razer's configuration protocol over Bluetooth LE GATT
//! (docs/protocol.md, section 4.9).
//!
//! A device that is connected over Bluetooth has no 90-byte feature
//! report. Synapse talks to it through a vendor GATT service instead:
//! requests are written to one characteristic, answers come back as
//! notifications of another. This file is the wire format only, so it is
//! tested on any host; [`crate::io::ble`] carries the bytes and
//! [`crate::ble`] is the session.
//!
//! A request is an 8-byte header and its data, with no checksum:
//!
//! | Byte | Field |
//! |---|---|
//! | 0 | transaction id; the answer echoes it |
//! | 1..3 | length of the data, 24 bits, little-endian |
//! | 4 | command class |
//! | 5 | command id; bit 7 set on reads |
//! | 6, 7 | two arguments (profile, battery or region id) |
//! | 8.. | data |
//!
//! An answer has the same header with the status in byte 7 (2 is OK) and
//! the length of its data in bytes 1..3; bytes 4..6 carry nothing we use.
//! The class numbers are not the 90-byte report's: 0x00 firmware, 0x01 device,
//! 0x05 power, 0x10 lighting...
//!
//! Two ways the data travels:
//!
//! - The first firmware generation takes the header in one write and the
//!   data in writes of 20 bytes, and answers with a notification that
//!   holds only the header, then notifications with the data.
//! - Newer firmware answers with the header and all its data in one
//!   notification.
//!
//! [`Pending`] takes either. The big-endian variant (the Wireless Control Pod)
//! has its own service, sends a request in one write, answers in one
//! notification, and writes the length big-endian.

use std::fmt;
use std::time::Duration;

use crate::catalog::{BleFraming, ByteOrder, Guid, Uuid};

/// Header bytes before the data, in requests and answers.
pub const HEADER_LEN: usize = 8;

/// The data of a request goes out in writes of this many bytes after the
/// header (first-generation firmware).
pub const CHUNK_LEN: usize = 20;

/// The longest data length a header can carry.
pub const MAX_DATA: usize = 0xff_ffff;

/// The GATT service and characteristics of the 8-byte-header framing.
pub const SERVICE: Uuid = Guid(0x52401523_f97c_7f90_0e7f_6c6f4e36db1c);
pub const WRITE: Uuid = Guid(0x52401524_f97c_7f90_0e7f_6c6f4e36db1c);
pub const NOTIFY: Uuid = Guid(0x52401525_f97c_7f90_0e7f_6c6f4e36db1c);

/// The Wireless Control Pod's service (16-bit UUID 0xFD65) and
/// characteristics.
pub const CONTROL_POD_SERVICE: Uuid = Guid(0x0000fd65_0000_1000_8000_00805f9b34fb);
pub const CONTROL_POD_WRITE: Uuid = Guid(0x416d0000_2d52_617a_6572_424c4501f40a);
pub const CONTROL_POD_NOTIFY: Uuid = Guid(0x416d0001_2d52_617a_6572_424c4501f40a);

/// How long to wait between a failed attempt and the next.
pub const RETRY_GAP: Duration = Duration::from_millis(30);

/// How many times a request is sent before giving up: a timeout, a busy
/// device or a failure status are tried once more, as Synapse does.
pub const ATTEMPTS: u32 = 2;

/// The transaction ids: 0, 1, ..., 30, then 0 again.
pub const TID_WRAP: u8 = 31;

/// How one variant of the protocol travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framing {
    pub name: &'static str,
    pub write: Uuid,
    pub notify: Uuid,
    /// The byte order of the 24-bit length.
    pub order: ByteOrder,
    /// Requests go out as the header, then the data in writes of
    /// [`CHUNK_LEN`] bytes. Otherwise in one write.
    pub split: bool,
    /// How long one attempt waits for its whole answer.
    pub timeout: Duration,
}

/// The 8-byte-header GATT framing.
pub const P30: Framing = Framing {
    name: "8-byte header",
    write: WRITE,
    notify: NOTIFY,
    order: ByteOrder::Little,
    split: true,
    timeout: Duration::from_millis(500),
};

/// The Wireless Control Pod's variant.
pub const P30_BE: Framing = Framing {
    name: "8-byte header (big-endian lengths)",
    write: CONTROL_POD_WRITE,
    notify: CONTROL_POD_NOTIFY,
    order: ByteOrder::Big,
    split: false,
    timeout: Duration::from_millis(1500),
};

/// The framing of a catalog entry's BLE transport; `None` for the audio
/// opcode set, which is not the 8-byte-header GATT framing.
pub fn framing(f: BleFraming) -> Option<Framing> {
    match f {
        BleFraming::P30 => Some(P30),
        BleFraming::P30Be => Some(P30_BE),
        BleFraming::AudioOp => None,
    }
}

/// A command: class and id. Reads have bit 7 of the id set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Command {
    pub class: u8,
    pub id: u8,
}

impl Command {
    pub const fn new(class: u8, id: u8) -> Command {
        Command { class, id }
    }

    pub const fn is_read(self) -> bool {
        self.id & 0x80 != 0
    }
}

/// `05/81`.
impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02x}/{:02x}", self.class, self.id)
    }
}

/// The commands this crate sends.
pub mod cmd {
    use super::Command;

    /// `[major, minor, internal, reserved]`.
    pub const FIRMWARE: Command = Command::new(0x00, 0x81);
    /// Device mode `[mode, param]`.
    pub const DEVICE_MODE: Command = Command::new(0x01, 0x82);
    /// The serial number, ASCII.
    pub const SERIAL: Command = Command::new(0x01, 0x83);
    /// Polling rate code.
    pub const POLLING: Command = Command::new(0x01, 0x84);
    /// `[layout, edition, firmware id]`.
    pub const EDITION: Command = Command::new(0x01, 0x86);
    /// The device's battery ids, one byte each; argument 1 is 1.
    pub const BATTERY_LIST: Command = Command::new(0x05, 0x80);
    /// `[level]`, 0..=255; argument 1 is the battery id.
    pub const BATTERY: Command = Command::new(0x05, 0x81);
    /// The low-battery threshold.
    pub const LOW_BATTERY: Command = Command::new(0x05, 0x82);
    /// The sleep time, seconds, 16 bits little-endian.
    pub const SLEEP: Command = Command::new(0x05, 0x84);
    /// `[status]`: 0 not charging (or full), 1 charging, 2 charging
    /// failed, 6 stopped at the charge limit; argument 1 is the battery
    /// id.
    pub const CHARGING: Command = Command::new(0x05, 0x85);
}

/// The reads `dump --probe` sends, with their two arguments. Only reads.
pub const PROBE_READS: &[(Command, u8, u8)] = &[
    (cmd::FIRMWARE, 0, 0),
    (cmd::DEVICE_MODE, 0, 0),
    (cmd::SERIAL, 0, 0),
    (cmd::POLLING, 0, 0),
    (cmd::EDITION, 0, 0),
    (cmd::BATTERY_LIST, 0, 1),
    (cmd::BATTERY, 0, 1),
    (cmd::LOW_BATTERY, 0, 0),
    (cmd::SLEEP, 0, 0),
    (cmd::CHARGING, 0, 1),
];

/// One request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub tid: u8,
    pub cmd: Command,
    pub arg0: u8,
    pub arg1: u8,
    pub data: Vec<u8>,
}

fn put_len(order: ByteOrder, len: usize) -> [u8; 3] {
    let b = (len as u32).to_le_bytes();
    match order {
        ByteOrder::Little => [b[0], b[1], b[2]],
        ByteOrder::Big => [b[2], b[1], b[0]],
    }
}

/// The 24-bit length of a header. The Control Pod's is big-endian, but some of its
/// answers are little-endian: a big-endian value over 0xFFFF is read the
/// other way, as Synapse does.
pub fn data_len(order: ByteOrder, header: &[u8]) -> usize {
    let [a, b, c] = [header[1], header[2], header[3]].map(usize::from);
    let le = a | b << 8 | c << 16;
    match order {
        ByteOrder::Little => le,
        ByteOrder::Big => {
            let be = a << 16 | b << 8 | c;
            if be > 0xffff {
                le
            } else {
                be
            }
        }
    }
}

impl Request {
    /// Header and data, as one buffer.
    pub fn encode(&self, order: ByteOrder) -> Vec<u8> {
        let mut b = Vec::with_capacity(HEADER_LEN + self.data.len());
        b.push(self.tid);
        b.extend_from_slice(&put_len(order, self.data.len()));
        b.extend_from_slice(&[self.cmd.class, self.cmd.id, self.arg0, self.arg1]);
        b.extend_from_slice(&self.data);
        b
    }

    /// The GATT writes that carry the request.
    pub fn writes(&self, framing: &Framing) -> Vec<Vec<u8>> {
        let all = self.encode(framing.order);
        if !framing.split || all.len() <= HEADER_LEN {
            return vec![all];
        }
        let mut out = vec![all[..HEADER_LEN].to_vec()];
        out.extend(all[HEADER_LEN..].chunks(CHUNK_LEN).map(<[u8]>::to_vec));
        out
    }
}

/// The status byte of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Busy,
    Ok,
    Failed,
    /// The device itself waited in vain (for a dongle or a sub-device).
    NoResponse,
    NotSupported,
    ProfileNotSupported,
    TargetNotSupported,
    Other(u8),
}

impl Status {
    pub fn from_code(c: u8) -> Status {
        match c {
            1 => Status::Busy,
            2 => Status::Ok,
            3 => Status::Failed,
            4 => Status::NoResponse,
            5 => Status::NotSupported,
            6 => Status::ProfileNotSupported,
            7 => Status::TargetNotSupported,
            c => Status::Other(c),
        }
    }

    /// Worth sending the request again.
    pub fn retry(self) -> bool {
        matches!(self, Status::Busy | Status::Failed)
    }

    /// The device does not have the command (or not for that argument).
    pub fn unsupported(self) -> bool {
        matches!(
            self,
            Status::NotSupported | Status::ProfileNotSupported | Status::TargetNotSupported
        )
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Status::Busy => f.write_str("busy"),
            Status::Ok => f.write_str("ok"),
            Status::Failed => f.write_str("failed"),
            Status::NoResponse => f.write_str("no response"),
            Status::NotSupported => f.write_str("not supported"),
            Status::ProfileNotSupported => f.write_str("profile not supported"),
            Status::TargetNotSupported => f.write_str("target not supported"),
            Status::Other(c) => write!(f, "status {c:#04x}"),
        }
    }
}

/// An answer: its status, and its data when the status is OK.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub tid: u8,
    pub status: Status,
    pub data: Vec<u8>,
}

/// What one notification did to a [`Pending`] answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feed {
    /// Not ours (another transaction id), or data nobody waits for.
    Ignored,
    /// Ours; more is to come.
    More,
    Done(Reply),
}

/// An answer being put together from notifications.
#[derive(Clone, Debug)]
pub struct Pending {
    tid: u8,
    order: ByteOrder,
    /// The first notification (the header), once it came.
    first: Option<Vec<u8>>,
    want: usize,
    data: Vec<u8>,
}

/// The length of a first-generation header notification padded to the
/// notification size: its data may still follow in other notifications.
const PADDED_HEADER: usize = 20;

impl Pending {
    pub fn new(tid: u8, order: ByteOrder) -> Pending {
        Pending {
            tid,
            order,
            first: None,
            want: 0,
            data: Vec::new(),
        }
    }

    /// Takes one notification.
    pub fn feed(&mut self, packet: &[u8]) -> Feed {
        if self.first.is_none() {
            if packet.len() < HEADER_LEN || packet[0] != self.tid {
                return Feed::Ignored;
            }
            let status = Status::from_code(packet[7]);
            if status != Status::Ok {
                return Feed::Done(Reply {
                    tid: self.tid,
                    status,
                    data: Vec::new(),
                });
            }
            let want = data_len(self.order, packet);
            let have = packet.len() - HEADER_LEN;
            // No data, or the header and all the data in one notification
            // (newer firmware, the Control Pod); a first-generation header padded to
            // 20 bytes is told apart by waiting for what follows.
            if want == 0 || have == want || (have > want && packet.len() != PADDED_HEADER) {
                return Feed::Done(self.reply(packet[HEADER_LEN..HEADER_LEN + want].to_vec()));
            }
            self.first = Some(packet.to_vec());
            self.want = want;
            return Feed::More;
        }
        if self.want == 0 {
            return Feed::Ignored;
        }
        let take = (self.want - self.data.len()).min(packet.len());
        self.data.extend_from_slice(&packet[..take]);
        if self.data.len() == self.want {
            let data = std::mem::take(&mut self.data);
            return Feed::Done(self.reply(data));
        }
        Feed::More
    }

    /// When no more notifications come: the answer, if the header
    /// notification itself held enough data.
    pub fn give_up(&self) -> Option<Reply> {
        let first = self.first.as_ref()?;
        let end = HEADER_LEN + self.want;
        (first.len() >= end).then(|| self.reply(first[HEADER_LEN..end].to_vec()))
    }

    /// Whether the header notification came.
    pub fn started(&self) -> bool {
        self.first.is_some()
    }

    fn reply(&self, data: Vec<u8>) -> Reply {
        Reply {
            tid: self.tid,
            status: Status::Ok,
            data,
        }
    }
}

// ---- answers ------------------------------------------------------------------

/// The battery level byte as a percentage, rounded down as Synapse shows
/// it.
pub fn battery_percent(level: u8) -> u8 {
    (level as u32 * 100 / 255) as u8
}

/// Whether a charging status (`05/85`) means the battery is charging.
pub fn is_charging(status: u8) -> bool {
    status == 1
}

/// The serial number: the printable ASCII of the answer.
pub fn serial(data: &[u8]) -> String {
    data.iter()
        .filter(|&&b| (32..127).contains(&b))
        .map(|&b| b as char)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(tid: u8, cmd: Command, arg1: u8, data: &[u8]) -> Request {
        Request {
            tid,
            cmd,
            arg0: 0,
            arg1,
            data: data.to_vec(),
        }
    }

    #[test]
    fn requests_have_an_eight_byte_header() {
        // The firmware read: no data.
        let r = req(0, cmd::FIRMWARE, 0, &[]);
        assert_eq!(r.encode(ByteOrder::Little), [0, 0, 0, 0, 0x00, 0x81, 0, 0]);
        assert_eq!(r.writes(&P30), [vec![0, 0, 0, 0, 0x00, 0x81, 0, 0]]);
        // The battery of battery 1, transaction 5.
        let r = req(5, cmd::BATTERY, 1, &[]);
        assert_eq!(r.encode(ByteOrder::Little), [5, 0, 0, 0, 0x05, 0x81, 0, 1]);
        // A set with two bytes of data: the device mode.
        let r = req(0, Command::new(0x01, 0x02), 0, &[3, 0]);
        assert_eq!(
            r.encode(ByteOrder::Little),
            [0, 2, 0, 0, 0x01, 0x02, 0, 0, 3, 0]
        );
        assert!(!r.cmd.is_read() && cmd::SERIAL.is_read());
        assert_eq!(cmd::BATTERY.to_string(), "05/81");
    }

    #[test]
    fn lengths_are_24_bits() {
        let r = req(1, Command::new(0x10, 0x04), 0, &vec![0xaa; 0x1_0203]);
        let b = r.encode(ByteOrder::Little);
        assert_eq!(&b[1..4], [0x03, 0x02, 0x01]);
        assert_eq!(data_len(ByteOrder::Little, &b), 0x1_0203);
        let b = r.encode(ByteOrder::Big);
        assert_eq!(&b[1..4], [0x01, 0x02, 0x03]);
        // Over 0xFFFF big-endian: Synapse reads it little-endian then.
        assert_eq!(data_len(ByteOrder::Big, &b), 0x03_0201);
        assert_eq!(data_len(ByteOrder::Big, &[0, 0x00, 0x01, 0x02]), 0x0102);
    }

    #[test]
    fn header_framing_splits_data_into_twenty_byte_writes() {
        let data: Vec<u8> = (0..45).collect();
        let w = req(2, Command::new(0x10, 0x03), 0, &data).writes(&P30);
        assert_eq!(w.len(), 4);
        assert_eq!(w[0], [2, 45, 0, 0, 0x10, 0x03, 0, 0]);
        assert_eq!(w[1], data[..20]);
        assert_eq!(w[2], data[20..40]);
        assert_eq!(w[3], data[40..]);
        // The Control Pod: one write, the length big-endian.
        let w = req(2, Command::new(0x10, 0x03), 0, &data).writes(&P30_BE);
        assert_eq!(w.len(), 1);
        assert_eq!(&w[0][..8], [2, 0, 0, 45, 0x10, 0x03, 0, 0]);
        assert_eq!(w[0].len(), 8 + 45);
    }

    #[test]
    fn answers_in_one_notification() {
        // The firmware answer of the newer firmware: v0.0.5.4.
        let mut p = Pending::new(0, ByteOrder::Little);
        let r = p.feed(&[0, 4, 0, 0, 0, 0, 0, 2, 0, 0, 5, 4]);
        assert_eq!(
            r,
            Feed::Done(Reply {
                tid: 0,
                status: Status::Ok,
                data: vec![0, 0, 5, 4]
            })
        );
        // An OK without data.
        let mut p = Pending::new(3, ByteOrder::Little);
        assert!(matches!(p.feed(&[3, 0, 0, 0, 0, 0, 0, 2]), Feed::Done(r) if r.data.is_empty()));
    }

    #[test]
    fn answers_in_several_notifications() {
        // First generation: the header alone, then the data.
        let mut p = Pending::new(0, ByteOrder::Little);
        assert_eq!(p.feed(&[0, 3, 0, 0, 0, 0, 0, 2]), Feed::More);
        assert!(p.started());
        assert_eq!(
            p.feed(&[1, 0, 0]),
            Feed::Done(Reply {
                tid: 0,
                status: Status::Ok,
                data: vec![1, 0, 0]
            })
        );
        // Data over two notifications; extra bytes of the last are not
        // data.
        let mut p = Pending::new(9, ByteOrder::Little);
        assert_eq!(p.feed(&[9, 25, 0, 0, 0, 0, 0, 2]), Feed::More);
        assert_eq!(p.feed(&[7; 20]), Feed::More);
        let Feed::Done(r) = p.feed(&[8; 20]) else {
            panic!()
        };
        assert_eq!(r.data.len(), 25);
        assert_eq!(&r.data[18..], [7, 7, 8, 8, 8, 8, 8]);
    }

    #[test]
    fn a_padded_header_waits_for_its_data() {
        // A header padded to 20 bytes, its two data bytes still to come.
        let mut first = vec![4, 2, 0, 0, 0, 0, 0, 2];
        first.resize(20, 0);
        let mut p = Pending::new(4, ByteOrder::Little);
        assert_eq!(p.feed(&first), Feed::More);
        assert_eq!(
            p.feed(&[0x30, 0x31]),
            Feed::Done(Reply {
                tid: 4,
                status: Status::Ok,
                data: vec![0x30, 0x31],
            })
        );
        // A padded header without data is the whole answer.
        let mut empty = vec![4, 0, 0, 0, 0, 0, 0, 2];
        empty.resize(20, 0);
        let mut p = Pending::new(4, ByteOrder::Little);
        assert!(matches!(p.feed(&empty), Feed::Done(r) if r.data.is_empty()));
        // When nothing follows, the padding is the data.
        let mut p = Pending::new(4, ByteOrder::Little);
        assert_eq!(p.feed(&first), Feed::More);
        assert_eq!(p.give_up().unwrap().data, [0, 0]);
        // A header alone that never gets its data has no answer.
        let mut p = Pending::new(4, ByteOrder::Little);
        assert_eq!(p.feed(&[4, 2, 0, 0, 0, 0, 0, 2]), Feed::More);
        assert_eq!(p.give_up(), None);
    }

    #[test]
    fn other_transactions_and_statuses() {
        let mut p = Pending::new(1, ByteOrder::Little);
        // Another program's answer, and noise.
        assert_eq!(p.feed(&[2, 0, 0, 0, 0, 0, 0, 2]), Feed::Ignored);
        assert_eq!(p.feed(&[1, 0]), Feed::Ignored);
        // Ours, busy.
        let Feed::Done(r) = p.feed(&[1, 0, 0, 0, 0, 0, 0, 1]) else {
            panic!()
        };
        assert_eq!(r.status, Status::Busy);
        assert!(r.status.retry());
        assert!(Status::from_code(5).unsupported());
        assert!(!Status::from_code(4).retry());
        assert_eq!(Status::from_code(9).to_string(), "status 0x09");
    }

    #[test]
    fn big_endian_variant_answers() {
        let mut p = Pending::new(7, ByteOrder::Big);
        let Feed::Done(r) = p.feed(&[7, 0, 0, 2, 0, 0, 0, 2, 1, 2]) else {
            panic!()
        };
        assert_eq!(r.data, [1, 2]);
    }

    #[test]
    fn decodes_answers() {
        assert_eq!(battery_percent(255), 100);
        assert_eq!(battery_percent(0x92), 57);
        assert_eq!(battery_percent(254), 99);
        assert!(is_charging(1) && !is_charging(0) && !is_charging(6));
        assert_eq!(serial(b"XX0000T00001234\0\0"), "XX0000T00001234");
        assert_eq!(framing(BleFraming::P30), Some(P30));
        assert_eq!(framing(BleFraming::AudioOp), None);
        assert_eq!(
            SERVICE.to_string(),
            "{52401523-f97c-7f90-0e7f-6c6f4e36db1c}"
        );
        assert_eq!(
            CONTROL_POD_SERVICE.to_string(),
            "{0000fd65-0000-1000-8000-00805f9b34fb}"
        );
    }
}
