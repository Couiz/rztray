//! Kraken 37-byte reports (docs/protocol.md section 4.4).
//!
//! Every request is an output report of 37 bytes, report id first; the id
//! picks the function:
//!
//! - `04` memory access: `[04, op, len, addr_hi, addr_lo, data...]`, op
//!   `20` reads the EEPROM, `00` reads RAM, `40` writes RAM. The answer is
//!   input report `05` with the bytes read from `[1]` on.
//! - `40` lighting: `[40, sub, ...]`, sub `01` effect, `02` brightness,
//!   `03` frame, `04` on/off; reads are the sub with bit 7 set and are
//!   answered by input report `41` that echoes the sub.
//! - `70` sidetone (answer `71`), `60` haptics (answer `61`), `31`/`32`
//!   mic noise cancellation (answer `30`), `50` the surround LED.
//!
//! Answers are input reports of 33 bytes, report id first, matched on the
//! id and, for lighting, sidetone and haptics, the echoed sub. There is no
//! transaction id and no checksum but on haptics: byte 36 makes the sum of
//! bytes 1..=36 zero.
//!
//! Only reads and the RAM writes Synapse sends are built here: there is no
//! EEPROM write, and RAM writes are crate-private so that only the
//! settings in `cap::audio`'s Kraken family go out.
//!
//! From Synapse's code (and openrazer's `razerkraken_driver`, which agrees
//! on the memory reports), not checked on hardware.

use std::io;

use super::FamilyChannel;
use crate::catalog::Timing;
use crate::io::Shape;
use crate::session::{Port, Probe, ReplyAs, Request, SendAs, Verdict};
use crate::{Error, Result};

/// The output report, report id included.
pub const OUT_LEN: usize = 37;
/// The input report, report id included.
pub const IN_LEN: usize = 33;
/// The most bytes one memory read answers: the input report after its id.
pub const MAX_READ: usize = IN_LEN - 1;
/// The most bytes one RAM write carries: the output report after its
/// five-byte header.
pub const MAX_WRITE: usize = OUT_LEN - 5;

/// Report ids.
pub mod id {
    pub const MEMORY: u8 = 0x04;
    pub const MEMORY_REPLY: u8 = 0x05;
    pub const ANC_REPLY: u8 = 0x30;
    pub const ANC_SET: u8 = 0x31;
    pub const ANC_GET: u8 = 0x32;
    pub const LIGHTING: u8 = 0x40;
    pub const LIGHTING_REPLY: u8 = 0x41;
    pub const SURROUND_LED: u8 = 0x50;
    pub const HAPTICS: u8 = 0x60;
    pub const HAPTICS_REPLY: u8 = 0x61;
    pub const SIDETONE: u8 = 0x70;
    pub const SIDETONE_REPLY: u8 = 0x71;
}

/// Sub-ids (byte 1). A read is the write's sub with bit 7 set.
pub mod sub {
    pub const EFFECT: u8 = 0x01;
    pub const BRIGHTNESS: u8 = 0x02;
    pub const FRAME: u8 = 0x03;
    pub const CHROMA: u8 = 0x04;
    pub const SIDETONE: u8 = 0x01;
    pub const HAPTICS_SET: u8 = 0x8a;
    pub const HAPTICS_GET: u8 = 0x8b;
    /// Mic noise cancellation, in both `31` and `32`.
    pub const ANC: u8 = 0x03;
    /// The read of a sub.
    pub const fn get(sub: u8) -> u8 {
        sub | 0x80
    }
}

/// Memory-access ops (byte 1 of report `04`).
mod op {
    pub const EEPROM_READ: u8 = 0x20;
    pub const RAM_READ: u8 = 0x00;
    pub const RAM_WRITE: u8 = 0x40;
}

/// Which memory a read goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    Eeprom,
    Ram,
}

impl Memory {
    pub fn name(self) -> &'static str {
        match self {
            Memory::Eeprom => "EEPROM",
            Memory::Ram => "RAM",
        }
    }

    const fn read_op(self) -> u8 {
        match self {
            Memory::Eeprom => op::EEPROM_READ,
            Memory::Ram => op::RAM_READ,
        }
    }
}

/// Synapse's timing: a pause between write and read (30 ms on most models) plus
/// 20 ms before the first read, then up to 65 input reports until the
/// answer. Here the reads wait for reports as they come, within the
/// whole budget.
pub const TIMING: Timing = Timing {
    first_ms: 50,
    step_ms: 10,
    attempts: 65,
};

/// The firmware read Synapse connects with: two EEPROM bytes at 0x0030.
pub const FIRMWARE: [u8; 5] = [id::MEMORY, op::EEPROM_READ, 2, 0x00, 0x30];

/// Output reports of 37 bytes, answered with input reports of 33. Several collections can fit those lengths; the
/// one that answers the firmware read is taken.
pub(crate) const CHANNEL: FamilyChannel = FamilyChannel {
    name: "Kraken 37-byte reports",
    shape: Shape::output_input(OUT_LEN as u16, IN_LEN as u16),
    probe: Some(Probe {
        bytes: &FIRMWARE,
        send: SendAs::Output,
        reply: ReplyAs::Input,
        timing: TIMING,
        accept: |r| r.first() == Some(&id::MEMORY_REPLY),
    }),
};

/// `head` zero-padded to a whole output report.
pub fn frame(head: &[u8]) -> [u8; OUT_LEN] {
    let mut f = [0u8; OUT_LEN];
    let n = head.len().min(OUT_LEN);
    f[..n].copy_from_slice(&head[..n]);
    f
}

/// The haptics checksum: byte 36 such that bytes 1..=36 sum to zero
/// (`n[36] = 256 - sum & 255`).
pub fn with_checksum(mut f: [u8; OUT_LEN]) -> [u8; OUT_LEN] {
    let sum = f[1..OUT_LEN - 1]
        .iter()
        .fold(0u8, |a, &b| a.wrapping_add(b));
    f[OUT_LEN - 1] = sum.wrapping_neg();
    f
}

/// A read of `len` bytes at `addr`: `[04, op, len, addr_hi, addr_lo]`.
pub fn read_frame(mem: Memory, addr: u16, len: usize) -> Result<[u8; OUT_LEN]> {
    if !(1..=MAX_READ).contains(&len) {
        return Err(Error::InvalidArgument(format!(
            "a memory read takes 1..={MAX_READ} bytes"
        )));
    }
    let [hi, lo] = addr.to_be_bytes();
    Ok(frame(&[id::MEMORY, mem.read_op(), len as u8, hi, lo]))
}

/// A RAM write of `data` at `addr`. Crate-private: only the settings
/// Synapse writes this way go out (`cap::audio`'s Kraken family).
pub(crate) fn ram_write_frame(addr: u16, data: &[u8]) -> Result<[u8; OUT_LEN]> {
    if !(1..=MAX_WRITE).contains(&data.len()) {
        return Err(Error::InvalidArgument(format!(
            "a RAM write takes 1..={MAX_WRITE} bytes"
        )));
    }
    let [hi, lo] = addr.to_be_bytes();
    let mut f = frame(&[id::MEMORY, op::RAM_WRITE, data.len() as u8, hi, lo]);
    f[5..5 + data.len()].copy_from_slice(data);
    Ok(f)
}

/// What answers a read: input report `id`, echoing `sub` in byte 1 when
/// there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    pub id: u8,
    pub sub: Option<u8>,
}

impl Reply {
    pub const fn id(id: u8) -> Reply {
        Reply { id, sub: None }
    }

    pub const fn sub(id: u8, sub: u8) -> Reply {
        Reply { id, sub: Some(sub) }
    }

    /// Whether `r` (report id first) is this answer.
    pub fn matches(&self, r: &[u8]) -> bool {
        r.first() == Some(&self.id) && self.sub.is_none_or(|s| r.get(1) == Some(&s))
    }
}

/// An answer too short for what the caller reads from it.
pub fn short(r: &[u8]) -> Error {
    Error::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("short answer: {r:02x?}"),
    ))
}

/// Sends a read and returns the input report that answers it, report id
/// first. Reports that come in between (button events, volume) are
/// skipped.
pub(crate) fn read(port: &mut Port<'_>, f: &[u8; OUT_LEN], reply: Reply) -> Result<Vec<u8>> {
    let req = Request {
        bytes: f,
        send: SendAs::Output,
        reply: ReplyAs::Input,
        read: true,
        timing: TIMING,
    };
    port.request(&req, |r| {
        Ok(if reply.matches(r) {
            Verdict::Take
        } else {
            Verdict::Skip
        })
    })
}

/// Sends a write that is not answered, as Synapse sends every setting but
/// haptics.
pub(crate) fn write(port: &mut Port<'_>, f: &[u8; OUT_LEN]) -> Result<()> {
    let req = Request {
        bytes: f,
        send: SendAs::Output,
        reply: ReplyAs::None,
        read: false,
        timing: TIMING,
    };
    port.request(&req, |_| Ok(Verdict::Take)).map(drop)
}

/// Reads `len` bytes of memory at `addr`.
pub(crate) fn read_memory(
    port: &mut Port<'_>,
    mem: Memory,
    addr: u16,
    len: usize,
) -> Result<Vec<u8>> {
    let r = read(
        port,
        &read_frame(mem, addr, len)?,
        Reply::id(id::MEMORY_REPLY),
    )?;
    match r.get(1..1 + len) {
        Some(d) => Ok(d.to_vec()),
        None => Err(short(&r)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn memory_frames() {
        let f = read_frame(Memory::Eeprom, 0x0030, 2).unwrap();
        assert_eq!(f.len(), 37);
        assert_eq!(hex(&f[..6]), "042002003000");
        assert_eq!(f[..5], FIRMWARE);
        assert!(f[5..].iter().all(|&b| b == 0));
        let f = read_frame(Memory::Ram, 0x1277, 1).unwrap();
        assert_eq!(hex(&f[..5]), "0400011277");
        assert_eq!(
            hex(&read_frame(Memory::Eeprom, 0x7f00, 22).unwrap()[..5]),
            "0420167f00"
        );
        assert!(read_frame(Memory::Eeprom, 0, 0).is_err());
        assert!(read_frame(Memory::Eeprom, 0, 33).is_err());
        read_frame(Memory::Eeprom, 0, 32).unwrap();

        let f = ram_write_frame(0x1277, &[8]).unwrap();
        assert_eq!(hex(&f[..7]), "04400112770800");
        assert!(ram_write_frame(0, &[]).is_err());
        assert!(ram_write_frame(0, &[0; 33]).is_err());
        let f = ram_write_frame(0x0102, &[0xaa; 32]).unwrap();
        assert_eq!(f[36], 0xaa);
    }

    #[test]
    fn haptics_checksum_zeroes_the_sum() {
        // Synapse's haptics read: 60 8b, then 256 - (0x8b) at 36.
        let f = with_checksum(frame(&[0x60, 0x8b]));
        assert_eq!(f[36], 0x75);
        let f = with_checksum(frame(&[0x60, 0x8a, 0x01, 0x01, 0x64]));
        let sum: u32 = f[1..].iter().map(|&b| b as u32).sum();
        assert_eq!(sum % 256, 0);
        // 0x8a + 1 + 1 + 0x64 = 0xf0.
        assert_eq!(f[36], 0x10);
        // A sum of zero keeps a zero checksum.
        assert_eq!(with_checksum(frame(&[0x60]))[36], 0);
    }

    #[test]
    fn replies_match_on_id_and_sub() {
        let r = Reply::sub(id::LIGHTING_REPLY, 0x81);
        assert!(r.matches(&[0x41, 0x81, 0, 0]));
        assert!(!r.matches(&[0x41, 0x82]));
        assert!(!r.matches(&[0x05, 0x81]));
        assert!(!r.matches(&[0x41]));
        assert!(!r.matches(&[]));
        let r = Reply::id(id::MEMORY_REPLY);
        assert!(r.matches(&[0x05]));
        assert!(r.matches(&[0x05, 0x12]));
        assert!(!r.matches(&[0x08, 0x01]));
        assert_eq!(sub::get(sub::EFFECT), 0x81);
    }

    #[test]
    fn the_channel_probes_with_the_firmware_read() {
        let p = CHANNEL.probe.unwrap();
        assert_eq!(p.bytes, FIRMWARE);
        assert_eq!(p.send, SendAs::Output);
        assert!((p.accept)(&[0x05, 0x10, 0x02]));
        assert!(!(p.accept)(&[0x08, 0x00]));
        assert_eq!(CHANNEL.shape, Shape::output_input(37, 33));
    }
}
