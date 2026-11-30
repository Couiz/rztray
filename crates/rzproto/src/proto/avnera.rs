//! Avnera feature report 0xFF (Nari, Nari Ultimate, Nari Essential,
//! BlackShark V2 Pro 2020): register-style requests in one 65-byte
//! feature report, with no checksum and no transaction id
//! (docs/protocol.md section 4.5).
//!
//! A request is `[0xFF, 0x0A, 0x00, command..., args...]`, zero-padded to
//! the report's length; `0xFF` is the report id. A command starts with
//! [`READ`] (`0xFD`) or [`WRITE`] (`0xFF`). The answer to a read is got as
//! feature report 0xFF, every 100 ms, until bytes 3.. hold the header the
//! read expects (it starts with [`REPLY`], `0xFE`); its data follows the
//! header, `header[4] - (header.len() - 4)` bytes. Writes have no
//! answer: Synapse sends them and reads nothing back.
//!
//! The capability code is in `cap/audio_avnera.rs`. From Synapse's code,
//! not checked on hardware.

use super::FamilyChannel;
use crate::catalog::Timing;
use crate::io::Shape;
use crate::session::{Port, ReplyAs, Request, SendAs, Verdict};
use crate::{Error, Result};

/// The feature report every request and answer goes in.
pub const REPORT_ID: u8 = 0xff;
/// Its length, report id included.
pub const REPORT_LEN: usize = 65;
/// What comes before the command in a request.
const PREFIX: [u8; 3] = [REPORT_ID, 0x0a, 0x00];
/// Where the expected header starts in an answer.
const HEADER_AT: usize = 3;

/// The first byte of a read request.
pub const READ: u8 = 0xfd;
/// The first byte of a write request.
pub const WRITE: u8 = 0xff;
/// The first byte of an answer's header.
pub const REPLY: u8 = 0xfe;

/// Feature report 0xFF of 65 bytes, report id included. From Synapse's code, not checked on hardware.
pub(crate) const CHANNEL: FamilyChannel = FamilyChannel {
    name: "Avnera feature report 0xFF",
    shape: Shape::feature(REPORT_LEN as u16),
    probe: None,
};

/// Synapse's polling: 100 ms before each get, ten gets at most (its
/// default). Tests do not wait.
pub const TIMING: Timing = if cfg!(test) {
    Timing {
        first_ms: 0,
        step_ms: 0,
        attempts: 10,
    }
} else {
    Timing {
        first_ms: 100,
        step_ms: 100,
        attempts: 10,
    }
};

/// A read: the request's command and the header its answer starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read {
    pub cmd: &'static [u8],
    pub reply: &'static [u8],
}

impl Read {
    pub const fn new(cmd: &'static [u8], reply: &'static [u8]) -> Read {
        Read { cmd, reply }
    }

    /// The length of the answer's data: `reply[4]` counts the header's
    /// bytes after it as well, as Synapse computes it.
    pub fn data_len(&self) -> usize {
        let h = self.reply;
        h.get(4)
            .map_or(0, |&n| usize::from(n).saturating_sub(h.len() - 4))
    }
}

/// The request for `cmd` with `args` after it, zero-padded to
/// [`REPORT_LEN`].
pub fn request(cmd: &[u8], args: &[u8]) -> Result<Vec<u8>> {
    let mut r = PREFIX.to_vec();
    r.extend_from_slice(cmd);
    r.extend_from_slice(args);
    if cmd.is_empty() || r.len() > REPORT_LEN {
        return Err(Error::InvalidArgument(format!(
            "an Avnera request of {} command and {} argument bytes",
            cmd.len(),
            args.len()
        )));
    }
    r.resize(REPORT_LEN, 0);
    Ok(r)
}

/// The data of `answer` (report id first) when it is the answer whose
/// header is `read.reply`.
pub fn data<'a>(answer: &'a [u8], read: &Read) -> Option<&'a [u8]> {
    let start = HEADER_AT + read.reply.len();
    if answer.get(HEADER_AT..start)? != read.reply {
        return None;
    }
    answer.get(start..start + read.data_len())
}

/// Sends a read and returns its answer's data. Answers with another
/// header (the answer to an earlier request, still in the report) are
/// skipped until the timing runs out.
pub(crate) fn read(port: &mut Port<'_>, r: &Read) -> Result<Vec<u8>> {
    let bytes = request(r.cmd, &[])?;
    let answer = port.request(
        &Request {
            bytes: &bytes,
            send: SendAs::Feature,
            reply: ReplyAs::Feature {
                id: REPORT_ID,
                len: REPORT_LEN,
            },
            read: r.cmd[0] == READ,
            timing: TIMING,
        },
        |a| {
            Ok(match data(a, r) {
                Some(_) => Verdict::Take,
                None => Verdict::Skip,
            })
        },
    )?;
    Ok(data(&answer, r).unwrap_or_default().to_vec())
}

/// Sends a write: `cmd` (it starts with [`WRITE`]) with `args` after it.
pub(crate) fn write(port: &mut Port<'_>, cmd: &[u8], args: &[u8]) -> Result<()> {
    let bytes = request(cmd, args)?;
    port.send(SendAs::Feature, &bytes, cmd[0] == READ)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::by_pid;
    use crate::io::fake::{Answer, FakeHid};
    use crate::{Link, Session};

    const BATTERY: Read = Read::new(
        &[0xfd, 0x04, 0x12, 0xf1, 0x02, 0x05],
        &[0xfe, 0x12, 0x04, 0x1f, 0x08, 0x05],
    );

    fn session(fake: &FakeHid) -> Session {
        let info = by_pid(0x051a).unwrap();
        Session::with_io(info, Link::Dongle, Box::new(fake.clone())).unwrap()
    }

    fn answer(read: &Read, data: &[u8]) -> Vec<u8> {
        let mut a = vec![REPORT_ID, 0x0a, 0x00];
        a.extend_from_slice(read.reply);
        a.extend_from_slice(data);
        a.resize(REPORT_LEN, 0);
        a
    }

    #[test]
    fn requests_are_the_prefix_the_command_and_zeros() {
        let r = request(BATTERY.cmd, &[]).unwrap();
        assert_eq!(r.len(), 65);
        assert_eq!(
            r[..9],
            [0xff, 0x0a, 0x00, 0xfd, 0x04, 0x12, 0xf1, 0x02, 0x05]
        );
        assert!(r[9..].iter().all(|&b| b == 0));
        let w = request(&[0xff, 0x04, 0x12, 0xf1, 0x05, 0x41], &[1, 0x84, 0x03]).unwrap();
        assert_eq!(
            w[3..12],
            [0xff, 0x04, 0x12, 0xf1, 0x05, 0x41, 1, 0x84, 0x03]
        );
        assert!(request(&[], &[]).is_err());
        assert!(request(&[0xfd; 60], &[1, 2, 3]).is_err());
    }

    #[test]
    fn answers_are_found_by_their_header() {
        // Battery: 8 - (6 - 4) = 6 bytes of data.
        assert_eq!(BATTERY.data_len(), 6);
        let a = answer(&BATTERY, &[5, 1, 2, 3, 4, 80]);
        assert_eq!(data(&a, &BATTERY), Some(&[5, 1, 2, 3, 4, 80][..]));
        // Another read's answer, and a report too short.
        let other = Read::new(&[0xfd], &[0xfe, 0x12, 0x04, 0x1f, 0x05, 0x41]);
        assert_eq!(data(&a, &other), None);
        assert_eq!(data(&a[..10], &BATTERY), None);
    }

    #[test]
    fn a_read_skips_stale_answers_and_times_out() {
        let fake = FakeHid::features_only();
        fake.lens(65, 0);
        let stale = answer(&Read::new(&[0xfd], &[0xfe, 0x00, 0x04, 0x1f]), &[1]);
        let good = answer(&BATTERY, &[0, 0, 0, 0, 0, 57]);
        let (s1, g1) = (stale.clone(), good.clone());
        fake.respond(move |_, _| vec![Answer::Feature(s1.clone()), Answer::Feature(g1.clone())]);
        let mut s = session(&fake);
        let d = read(&mut s.port(), &BATTERY).unwrap();
        assert_eq!(d, [0, 0, 0, 0, 0, 57]);
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1, request(BATTERY.cmd, &[]).unwrap());
        // Two gets: the stale answer, then the battery's.
        assert_eq!(fake.frames().len(), 3);

        // Nothing but the stale answer: ten gets, then a time-out.
        let fake = FakeHid::features_only();
        fake.lens(65, 0);
        fake.respond(move |_, _| vec![Answer::Feature(stale.clone())]);
        let mut s = session(&fake);
        match read(&mut s.port(), &BATTERY) {
            Err(Error::Io(e)) => assert_eq!(e.kind(), std::io::ErrorKind::TimedOut),
            r => panic!("{r:?}"),
        }
        assert_eq!(fake.frames().len(), 11);
    }

    #[test]
    fn read_only_sessions_send_reads_only() {
        let fake = FakeHid::features_only();
        fake.lens(65, 0);
        let mut s = session(&fake);
        s.set_read_only(true);
        assert!(matches!(
            write(
                &mut s.port(),
                &[0xff, 0x04, 0x12, 0xf1, 0x03, 0x71],
                &[0x80]
            ),
            Err(Error::ReadOnly(_))
        ));
        assert!(fake.sent().is_empty());
    }
}
