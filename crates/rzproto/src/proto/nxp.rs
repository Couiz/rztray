//! The Kraken V3 Pro's serial protocol (NXP Bluetooth chip;
//! docs/protocol.md section 4.6).
//!
//! The headset's dongle and cable show up as a virtual COM port
//! ([`crate::io::serial`]). Requests and answers look like Bluetooth HCI
//! packets over a UART (the "H4" framing): a packet type byte, then the
//! packet.
//!
//! A request is a vendor HCI command of 28 bytes:
//!
//! ```text
//! 01 f3 ff 18 DEST DIR CMD ARGS[7..27] SUM
//! ```
//!
//! type 1 (command), opcode `0xfff3` little-endian, 24 bytes of
//! parameters; `DEST` 2 for the headset, 4 for the dock; `DIR` `0x20` to
//! get, `0x21` to set; then the command and its arguments. The last byte
//! makes bytes 7..28 sum to 0 (Synapse computes `256 - sum(7..27)`; where
//! it goes is not confirmed, the last byte is the only free one).
//!
//! An answer is an HCI event (type 4) whose bytes 7, 8 and 9 repeat the
//! destination, direction and command, data from byte 10. Synapse reads
//! only those bytes; the layout matches a "command complete" event (`04
//! 0e LEN 01 f3 ff STATUS ...`), which this module does not rely on.
//!
//! Commands, all `DIR` `0x20` to read, `0x21` to write:
//!
//! | cmd | what | answer data |
//! |---|---|---|
//! | `20` | firmware | `major minor patch` |
//! | `21` | serial | ASCII, zero-terminated |
//! | `22` | edition | one byte |
//! | `23` | hardware id | one byte |
//! | `24` | battery | `state`, voltage big-endian, level |
//! | `25` | sidetone | `on`, level step 0..4; set: `[7] on [8] step` |
//! | `26` | silence detection (auto off) | `on`, seconds little-endian; set: `[7] on [8..10] seconds` |
//! | `40` | the lighting MCU, a sub-command in `[7]` | not used here |
//!
//! The link state of the headset is a plain HCI vendor command, `01 9a
//! fc 00`, answered with the state in byte 7 ([`link_state`]).
//!
//! Nothing here was checked on hardware.

use crate::io::serial::Split;

/// HCI packet types (the first byte of each packet).
pub const PACKET_COMMAND: u8 = 0x01;
pub const PACKET_ACL: u8 = 0x02;
pub const PACKET_EVENT: u8 = 0x04;

/// A request's length.
pub const FRAME_LEN: usize = 28;
/// Bytes 1..4 of every request: opcode `0xfff3` and 24 parameter bytes.
const HEADER: [u8; 3] = [0xf3, 0xff, 0x18];
/// The first argument byte; arguments run up to the checksum.
pub const ARGS: usize = 7;
const SUM: usize = FRAME_LEN - 1;

/// Destinations.
pub const DEST_HEADSET: u8 = 0x02;
pub const DEST_DOCK: u8 = 0x04;

/// Directions.
pub const DIR_GET: u8 = 0x20;
pub const DIR_SET: u8 = 0x21;

/// Commands.
pub mod cmd {
    pub const FIRMWARE: u8 = 0x20;
    pub const SERIAL: u8 = 0x21;
    pub const EDITION: u8 = 0x22;
    pub const HARDWARE_ID: u8 = 0x23;
    pub const BATTERY: u8 = 0x24;
    pub const SIDETONE: u8 = 0x25;
    pub const SILENCE: u8 = 0x26;
    pub const MCU: u8 = 0x40;
}

/// Where an answer's data starts.
pub const DATA: usize = 10;

/// The link state request: HCI vendor command `0xfc9a`, no parameters.
pub const LINK_STATE: [u8; 4] = [PACKET_COMMAND, 0x9a, 0xfc, 0x00];

/// The checksum of a request: what makes bytes 7..28 sum to 0.
pub fn checksum(frame: &[u8; FRAME_LEN]) -> u8 {
    let sum = frame[ARGS..SUM]
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b));
    0u8.wrapping_sub(sum)
}

/// A request to `dest`: `dir`, `cmd` and up to 20 argument bytes, with
/// its checksum.
pub fn request(dest: u8, dir: u8, cmd: u8, args: &[u8]) -> [u8; FRAME_LEN] {
    assert!(args.len() <= SUM - ARGS, "too many arguments");
    let mut f = [0u8; FRAME_LEN];
    f[0] = PACKET_COMMAND;
    f[1..4].copy_from_slice(&HEADER);
    f[4] = dest;
    f[5] = dir;
    f[6] = cmd;
    f[ARGS..ARGS + args.len()].copy_from_slice(args);
    f[SUM] = checksum(&f);
    f
}

/// An answer, as Synapse reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply<'a> {
    pub dest: u8,
    pub dir: u8,
    pub cmd: u8,
    pub data: &'a [u8],
}

/// Reads an event packet as an answer: `None` when it is not an event or
/// too short to be one.
pub fn reply(packet: &[u8]) -> Option<Reply<'_>> {
    if packet.first() != Some(&PACKET_EVENT) || packet.len() < DATA {
        return None;
    }
    Some(Reply {
        dest: packet[7],
        dir: packet[8],
        cmd: packet[9],
        data: &packet[DATA..],
    })
}

/// Whether `packet` answers `req`: an event with the request's
/// destination and command, and a set's direction exactly when the
/// request was a set (Synapse tells "get" answers from "set" answers by
/// that byte alone).
pub fn answers(req: &[u8; FRAME_LEN], packet: &[u8]) -> bool {
    reply(packet).is_some_and(|r| {
        r.dest == req[4] && r.cmd == req[6] && (r.dir == DIR_SET) == (req[5] == DIR_SET)
    })
}

/// The headset's link state in an answer to [`LINK_STATE`]: 0 not
/// connected, 1 connected, 2 streaming. `None` for other packets.
pub fn link_state(packet: &[u8]) -> Option<u8> {
    if packet.first() != Some(&PACKET_EVENT) || packet.len() < 8 || packet[4] != LINK_STATE[1] {
        return None;
    }
    Some(packet[7])
}

/// Finds the first packet in `buf` by its HCI header: an event is `04
/// CODE LEN` and `LEN` bytes, a command `01 OP OP LEN` and `LEN` bytes,
/// ACL data `02 HANDLE HANDLE LEN LEN` (little-endian) and that many. A
/// byte that starts none of them is skipped, so the reader finds the
/// next packet after noise.
pub fn split(buf: &[u8]) -> Split {
    let (head, len) = match buf.first() {
        None => return Split::Need,
        Some(&PACKET_EVENT) => (3, buf.get(2).map(|&n| n as usize)),
        Some(&PACKET_COMMAND) => (4, buf.get(3).map(|&n| n as usize)),
        Some(&PACKET_ACL) => (
            5,
            buf.get(3..5)
                .map(|n| u16::from_le_bytes([n[0], n[1]]) as usize),
        ),
        Some(_) => return Split::Skip(1),
    };
    match len {
        Some(n) if buf.len() >= head + n => Split::Packet(head + n),
        _ => Split::Need,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_follow_the_spec() {
        // Battery: a get to the headset, no arguments, checksum 0.
        let r = request(DEST_HEADSET, DIR_GET, cmd::BATTERY, &[]);
        let mut want = [0u8; FRAME_LEN];
        want[..7].copy_from_slice(&[0x01, 0xf3, 0xff, 0x18, 0x02, 0x20, 0x24]);
        assert_eq!(r, want);
        // Sidetone on at step 3: 256 - (1 + 3) = 0xfc.
        let r = request(DEST_HEADSET, DIR_SET, cmd::SIDETONE, &[1, 3]);
        assert_eq!(&r[..9], &[0x01, 0xf3, 0xff, 0x18, 0x02, 0x21, 0x25, 1, 3]);
        assert_eq!(r[27], 0xfc);
        assert!(r[9..27].iter().all(|&b| b == 0));
        let sum = r[7..].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(sum, 0);
        // Silence detection on, 900 s little-endian: 256 - (1 + 0x84 + 3).
        let r = request(DEST_HEADSET, DIR_SET, cmd::SILENCE, &[1, 0x84, 0x03]);
        assert_eq!(r[27], 0x78);
        // The dock's firmware.
        let r = request(DEST_DOCK, DIR_GET, cmd::FIRMWARE, &[]);
        assert_eq!(&r[4..7], &[0x04, 0x20, 0x20]);
    }

    #[test]
    fn checksum_wraps() {
        let r = request(DEST_HEADSET, DIR_SET, cmd::MCU, &[0x8e, 0, 0, 0xff]);
        // 0x8e + 0xff = 0x18d -> 0x8d; 256 - 0x8d = 0x73.
        assert_eq!(r[27], 0x73);
        assert_eq!(checksum(&r), 0x73);
    }

    /// An answer as the headset sends it: `04 0e LEN 01 f3 ff 00`, then
    /// destination, direction, command and data.
    fn event(dest: u8, dir: u8, cmd: u8, data: &[u8]) -> Vec<u8> {
        let mut p = vec![0x04, 0x0e, 0, 0x01, 0xf3, 0xff, 0x00, dest, dir, cmd];
        p.extend_from_slice(data);
        p[2] = (p.len() - 3) as u8;
        p
    }

    #[test]
    fn answers_match_destination_command_and_direction() {
        let get = request(DEST_HEADSET, DIR_GET, cmd::SIDETONE, &[]);
        let set = request(DEST_HEADSET, DIR_SET, cmd::SIDETONE, &[1, 2]);
        let a = event(DEST_HEADSET, DIR_GET, cmd::SIDETONE, &[1, 2]);
        assert_eq!(
            reply(&a),
            Some(Reply {
                dest: 2,
                dir: 0x20,
                cmd: 0x25,
                data: &[1, 2]
            })
        );
        assert!(answers(&get, &a));
        assert!(!answers(&set, &a));
        let s = event(DEST_HEADSET, DIR_SET, cmd::SIDETONE, &[1, 2]);
        assert!(answers(&set, &s));
        assert!(!answers(&get, &s));
        // Another command, the dock, a command packet, a short event.
        assert!(!answers(
            &get,
            &event(DEST_HEADSET, DIR_GET, cmd::BATTERY, &[])
        ));
        assert!(!answers(
            &get,
            &event(DEST_DOCK, DIR_GET, cmd::SIDETONE, &[])
        ));
        assert!(!answers(&get, &get));
        assert!(!answers(&get, &a[..9]));
    }

    #[test]
    fn link_state_answers() {
        assert_eq!(
            link_state(&[0x04, 0x0e, 0x05, 0x01, 0x9a, 0xfc, 0x00, 0x02]),
            Some(2)
        );
        assert_eq!(link_state(&event(2, 0x20, 0x24, &[1])), None);
        assert_eq!(
            link_state(&[0x04, 0x0e, 0x04, 0x01, 0x9a, 0xfc, 0x00]),
            None
        );
    }

    #[test]
    fn splits_packets() {
        assert_eq!(split(&[]), Split::Need);
        assert_eq!(split(&[0x04, 0x0e]), Split::Need);
        assert_eq!(split(&[0x04, 0x0e, 2, 1]), Split::Need);
        assert_eq!(split(&[0x04, 0x0e, 2, 1, 2, 0x04]), Split::Packet(5));
        assert_eq!(split(&LINK_STATE), Split::Packet(4));
        let r = request(DEST_HEADSET, DIR_GET, cmd::BATTERY, &[]);
        assert_eq!(split(&r), Split::Packet(FRAME_LEN));
        assert_eq!(split(&r[..20]), Split::Need);
        assert_eq!(split(&[0x02, 1, 0, 2, 0, 9, 9]), Split::Packet(7));
        assert_eq!(split(&[0x00, 0x04]), Split::Skip(1));
        assert_eq!(split(&[0xff]), Split::Skip(1));
    }
}
