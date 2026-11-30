//! Ripsaw HD capture card: HID feature report 0x5A of 17 bytes
//! (docs/protocol.md section 4.7).
//!
//! A request is the report id, the command byte at [1] and its arguments
//! from byte 7, zeros elsewhere: `5a 0c 00 00 00 00 00 50 ...`. There is
//! no checksum and no transaction id. Every request, read or write, is
//! followed by a get of the same report, as Synapse does, and the first
//! answer is taken: Synapse does not check that it echoes the command, so
//! nothing here does either. An answer's data starts at byte 6 of the
//! report as `HidD_GetFeature` returns it (report id at [0]), one byte
//! before where requests put their arguments; that is how Synapse reads
//! and writes them; not checked on hardware.
//!
//! When it opens the card, Synapse first sends a "custom command init"
//! report: the report id, then the chip vendor's name in ASCII
//! ([`INIT`]). The capability code sends it once per device before its
//! first request (`cap::capture`), in read-only sessions too: it is a
//! handshake, not a read, and is sent as one because it carries no
//! setting.
//!
//! From Synapse's code, not checked on hardware.

use super::FamilyChannel;
use crate::catalog::Timing;
use crate::io::Shape;
use crate::session::{Port, ReplyAs, Request, SendAs, Verdict};
use crate::{Error, Result};

/// Feature report 0x5A of 17 bytes. From
/// Synapse's code, not checked on hardware.
pub(crate) const CHANNEL: FamilyChannel = FamilyChannel {
    name: "Ripsaw feature report 0x5A",
    shape: Shape::feature(LEN as u16),
    probe: None,
};

/// The report id.
pub const REPORT_ID: u8 = 0x5a;
/// The report's length, report id included.
pub const LEN: usize = 17;
/// Where a request's arguments start.
pub const ARGS_AT: usize = 7;
/// Where an answer's data starts.
pub const DATA_AT: usize = 6;

/// The command bytes.
pub mod cmd {
    /// Volumes: data `[mic, speaker, HDMI, PC, PC mic]`.
    pub const VOLUMES: u8 = 0x0b;
    /// Set one volume: the value in byte 7.
    pub const SPEAKER_VOLUME: u8 = 0x0c;
    pub const MIC_VOLUME: u8 = 0x0d;
    pub const HDMI_VOLUME: u8 = 0x0e;
    pub const PC_VOLUME: u8 = 0x0f;
    pub const PC_MIC_VOLUME: u8 = 0x10;
    /// Firmware: data `[major, minor, internal, reserved]`.
    pub const FIRMWARE: u8 = 0x16;
    /// The serial number's first 7 characters, then its last 8.
    pub const SERIAL_HIGH: u8 = 0x18;
    pub const SERIAL_LOW: u8 = 0x1a;
    /// Edition: data `[a, b]`.
    pub const EDITION: u8 = 0x1c;
    /// Mutes: data `[mic, speaker, HDMI, PC, PC mic]`, 0 or 1.
    pub const MUTES: u8 = 0x26;
    /// Set the five mutes at once, bytes 7..=11 in the order of
    /// [`MUTES`].
    pub const SET_MUTES: u8 = 0x27;
    /// HDMI input: data `[connected, width (2, LE), height (2, LE), fps]`.
    pub const HDMI_STATUS: u8 = 0x2d;
}

/// The "custom command init" report Synapse sends when it opens the
/// card: the report id, then "ITE Tech. Inc." in ASCII, zero-padded.
pub const INIT: [u8; LEN] = *b"\x5aITE Tech. Inc.\0\0";

/// The card answers at once; Synapse's own waits are not known.
const TIMING: Timing = Timing::WIRED;

/// The request for `cmd` with `args` from byte 7.
pub fn request(cmd: u8, args: &[u8]) -> Result<[u8; LEN]> {
    if args.len() > LEN - ARGS_AT {
        return Err(Error::InvalidArgument(format!(
            "a Ripsaw request takes at most {} argument bytes",
            LEN - ARGS_AT
        )));
    }
    let mut r = [0u8; LEN];
    r[0] = REPORT_ID;
    r[1] = cmd;
    r[ARGS_AT..ARGS_AT + args.len()].copy_from_slice(args);
    Ok(r)
}

/// Sends `report` and returns the answer, the whole report (id at [0],
/// data from [`DATA_AT`]). `read` marks a request that changes nothing:
/// read-only sessions send only those.
pub(crate) fn exchange(port: &mut Port<'_>, report: &[u8; LEN], read: bool) -> Result<[u8; LEN]> {
    let r = port.request(
        &Request {
            bytes: report,
            send: SendAs::Feature,
            reply: ReplyAs::Feature {
                id: REPORT_ID,
                len: LEN,
            },
            read,
            timing: TIMING,
        },
        |r| {
            Ok(if r.first() == Some(&REPORT_ID) {
                Verdict::Take
            } else {
                Verdict::Skip
            })
        },
    )?;
    let mut out = [0u8; LEN];
    out.copy_from_slice(&r[..LEN]);
    Ok(out)
}

/// The data of an answer: the bytes from [`DATA_AT`].
pub fn data(answer: &[u8; LEN]) -> &[u8] {
    &answer[DATA_AT..]
}

/// `[connected, width, height, fps]` from an answer to
/// [`cmd::HDMI_STATUS`].
pub fn hdmi_status(answer: &[u8; LEN]) -> (bool, u16, u16, u8) {
    let d = data(answer);
    (
        d[0] != 0,
        u16::from_le_bytes([d[1], d[2]]),
        u16::from_le_bytes([d[3], d[4]]),
        d[5],
    )
}

/// The printable ASCII characters of the two serial answers: the first 7
/// data bytes of [`cmd::SERIAL_HIGH`]'s, then the first 8 of
/// [`cmd::SERIAL_LOW`]'s, as Synapse puts them together.
pub fn serial(high: &[u8; LEN], low: &[u8; LEN]) -> String {
    data(high)[..7]
        .iter()
        .chain(&data(low)[..8])
        .filter(|b| (32..127).contains(*b))
        .map(|&b| b as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{by_pid, Link};
    use crate::io::fake::{Answer, FakeHid};
    use crate::session::{Session, Via};

    #[test]
    fn requests_put_their_arguments_at_byte_7() {
        assert_eq!(
            request(cmd::SPEAKER_VOLUME, &[80]).unwrap(),
            [0x5a, 0x0c, 0, 0, 0, 0, 0, 80, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(request(cmd::VOLUMES, &[]).unwrap()[..2], [0x5a, 0x0b]);
        assert!(request(cmd::SET_MUTES, &[0; 10]).is_ok());
        assert!(matches!(
            request(cmd::SET_MUTES, &[0; 11]),
            Err(Error::InvalidArgument(_))
        ));
        assert_eq!(INIT[0], REPORT_ID);
        assert_eq!(&INIT[1..15], b"ITE Tech. Inc.");
        assert_eq!(INIT[15..], [0, 0]);
    }

    #[test]
    fn answers_are_read_from_byte_6() {
        let mut a = [0u8; LEN];
        a[0] = REPORT_ID;
        a[1] = cmd::HDMI_STATUS;
        a[6..12].copy_from_slice(&[1, 0x80, 0x07, 0x38, 0x04, 60]);
        assert_eq!(hdmi_status(&a), (true, 1920, 1080, 60));
        assert_eq!(data(&a)[..2], [1, 0x80]);

        let mut high = [0u8; LEN];
        high[6..14].copy_from_slice(b"RZ12345X");
        let mut low = [0u8; LEN];
        low[6..15].copy_from_slice(b"67890ABCY");
        // Not printable: dropped.
        low[8] = 0x01;
        // 7 bytes of the first, 8 of the second: X and Y are left out.
        assert_eq!(serial(&high, &low), "RZ123456790ABC");
    }

    #[test]
    fn a_request_is_a_set_then_a_get_of_report_5a() {
        let info = by_pid(0x0d03).expect("the Ripsaw HD");
        let fake = FakeHid::features_only();
        fake.respond(|_, b| {
            let mut a = b.to_vec();
            a[6] = 0x42;
            vec![Answer::Feature(a)]
        });
        let mut s = Session::with_io(info, Link::Wired, Box::new(fake.clone())).unwrap();
        let req = request(cmd::VOLUMES, &[]).unwrap();
        let a = exchange(&mut s.port(), &req, true).unwrap();
        assert_eq!(a[..2], [0x5a, 0x0b]);
        assert_eq!(a[6], 0x42);
        let frames = fake.frames();
        assert_eq!(frames.len(), 2);
        assert_eq!(
            (frames[0].via, &frames[0].bytes[..]),
            (Via::Feature, &req[..])
        );
        assert_eq!(frames[1].bytes[0], REPORT_ID);
        // Read-only sessions send reads, not writes.
        s.set_read_only(true);
        let set = request(cmd::PC_VOLUME, &[10]).unwrap();
        assert!(matches!(
            exchange(&mut s.port(), &set, false),
            Err(Error::ReadOnly(_))
        ));
        assert!(exchange(&mut s.port(), &req, true).is_ok());
    }
}
