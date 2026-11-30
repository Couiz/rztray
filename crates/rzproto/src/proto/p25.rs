//! The 90-byte command report, usually carried in HID feature
//! report 0.
//!
//! Layout: `[status, transaction_id, remaining(2), protocol, size, class,
//! id, args(80), crc, reserved]`. The CRC is the XOR of bytes 2..=87. Some
//! families use another report id, a shorter report or another CRC range;
//! [`P25Frame`] describes those, and [`P25`] runs the request and answer
//! exchange over any of them.

use std::fmt;
use std::io;
use std::thread::sleep;
use std::time::Duration;

use crate::catalog::{CmdMatch, CrcSpec, P25Frame, ReportIo, TidPolicy, Timing};
use crate::io::FeatureIo;
use crate::{Error, Result};

pub const REPORT_LEN: usize = 90;
pub const ARGS_LEN: usize = 80;
/// The bytes before the arguments: status, tid, remaining (2), protocol,
/// size, class, id.
const HEADER_LEN: usize = 8;
/// The bytes after the arguments in the standard frame: CRC and reserved.
const TRAILER_LEN: usize = 2;

/// The transaction id openrazer uses for this mouse family. Synapse uses a
/// rolling 0..=30 counter instead; the firmware accepts either.
pub const TRANSACTION_ID: u8 = 0x1f;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    New,
    Busy,
    Ok,
    Failed,
    /// Seen over the dongle when the mouse is off or asleep.
    Timeout,
    NotSupported,
    Other(u8),
}

impl From<u8> for Status {
    fn from(b: u8) -> Self {
        match b {
            0 => Status::New,
            1 => Status::Busy,
            2 => Status::Ok,
            3 => Status::Failed,
            4 => Status::Timeout,
            5 => Status::NotSupported,
            b => Status::Other(b),
        }
    }
}

impl Status {
    fn code(self) -> u8 {
        match self {
            Status::New => 0,
            Status::Busy => 1,
            Status::Ok => 2,
            Status::Failed => 3,
            Status::Timeout => 4,
            Status::NotSupported => 5,
            Status::Other(s) => s,
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Status::New => f.write_str("new"),
            Status::Busy => f.write_str("busy"),
            Status::Ok => f.write_str("ok"),
            Status::Failed => f.write_str("failed"),
            Status::Timeout => f.write_str("timeout (mouse off or asleep?)"),
            Status::NotSupported => f.write_str("not supported"),
            Status::Other(b) => write!(f, "status 0x{b:02x}"),
        }
    }
}

/// A command's class, id and data size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub class: u8,
    pub id: u8,
    pub size: u8,
}

impl Command {
    pub const fn new(class: u8, id: u8, size: u8) -> Self {
        Command { class, id, size }
    }

    /// Whether the command only reads: 90-byte report GETs have bit 7 of the
    /// id set.
    pub const fn is_read(self) -> bool {
        self.id & 0x80 != 0
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02x}/{:02x}", self.class, self.id)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Report {
    pub status: Status,
    pub transaction_id: u8,
    pub size: u8,
    pub class: u8,
    pub id: u8,
    pub args: [u8; ARGS_LEN],
}

impl Report {
    /// A request. More than [`ARGS_LEN`] arguments is a bug in the
    /// caller; arguments from outside go through [`Report::try_request`].
    pub fn request(cmd: Command, args: &[u8]) -> Report {
        assert!(args.len() <= ARGS_LEN, "too many arguments for {cmd}");
        let mut a = [0u8; ARGS_LEN];
        a[..args.len()].copy_from_slice(args);
        Report {
            status: Status::New,
            transaction_id: TRANSACTION_ID,
            size: cmd.size,
            class: cmd.class,
            id: cmd.id,
            args: a,
        }
    }

    /// A request, or [`Error::InvalidArgument`] when `args` does not fit
    /// in a report.
    pub fn try_request(cmd: Command, args: &[u8]) -> Result<Report> {
        if args.len() > ARGS_LEN {
            return Err(Error::InvalidArgument(format!(
                "{cmd} takes at most {ARGS_LEN} argument bytes, not {}",
                args.len()
            )));
        }
        Ok(Report::request(cmd, args))
    }

    /// The standard 90-byte report.
    pub fn to_bytes(&self) -> [u8; REPORT_LEN] {
        let mut b = [0u8; REPORT_LEN];
        self.put(&mut b, ARGS_LEN);
        b[88] = crc(&b);
        b
    }

    /// Parses a standard 90-byte response. A bad CRC is an error; the
    /// device always sets it.
    pub fn from_bytes(b: &[u8; REPORT_LEN]) -> Result<Report> {
        if b[88] != crc(b) {
            return Err(Error::Crc);
        }
        Ok(Report::take(b, ARGS_LEN))
    }

    /// The argument bytes covered by `size`.
    pub fn data(&self) -> &[u8] {
        &self.args[..(self.size as usize).min(ARGS_LEN)]
    }

    /// Writes the header and `args_len` argument bytes into `b`.
    fn put(&self, b: &mut [u8], args_len: usize) {
        b[0] = self.status.code();
        b[1] = self.transaction_id;
        b[5] = self.size;
        b[6] = self.class;
        b[7] = self.id;
        b[HEADER_LEN..HEADER_LEN + args_len].copy_from_slice(&self.args[..args_len]);
    }

    /// Reads the header and `args_len` argument bytes from `b`.
    fn take(b: &[u8], args_len: usize) -> Report {
        let mut args = [0u8; ARGS_LEN];
        args[..args_len].copy_from_slice(&b[HEADER_LEN..HEADER_LEN + args_len]);
        Report {
            status: Status::from(b[0]),
            transaction_id: b[1],
            size: b[5],
            class: b[6],
            id: b[7],
            args,
        }
    }
}

impl fmt::Debug for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02x}/{:02x} [{}] n={} ",
            self.class, self.id, self.status, self.size
        )?;
        for b in self.data() {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// The checksum of a standard report.
pub fn crc(b: &[u8; REPORT_LEN]) -> u8 {
    CrcSpec::STANDARD.compute(b)
}

fn bad_frame(msg: String) -> Error {
    Error::Io(io::Error::new(io::ErrorKind::InvalidData, msg))
}

impl CrcSpec {
    /// XOR of bytes 2..88, stored at 88.
    pub const STANDARD: CrcSpec = CrcSpec {
        start: 2,
        end: 88,
        at: 88,
    };

    /// The checksum of `report` (the bytes after the report id).
    pub fn compute(&self, report: &[u8]) -> u8 {
        report[self.start as usize..self.end as usize]
            .iter()
            .fold(0, |acc, x| acc ^ x)
    }
}

impl P25Frame {
    /// Report id 0, 90 bytes, the standard CRC, feature reports: what the
    /// mouse and the keyboard use.
    pub const STANDARD: P25Frame = P25Frame {
        report_id: 0,
        len: REPORT_LEN as u8,
        crc: CrcSpec::STANDARD,
        io: ReportIo::Feature,
    };

    /// The HID buffer length: the report id plus the report.
    pub const fn buf_len(&self) -> usize {
        1 + self.len as usize
    }

    /// How many argument bytes fit: 80 in the standard frame, fewer in the
    /// short ones.
    pub const fn args_len(&self) -> usize {
        let room = (self.len as usize).saturating_sub(HEADER_LEN + TRAILER_LEN);
        if room < ARGS_LEN {
            room
        } else {
            ARGS_LEN
        }
    }

    /// Checks that the CRC range and position fit in the report.
    pub fn check(&self) -> Result<()> {
        let (len, c) = (self.len, self.crc);
        if (self.len as usize) < HEADER_LEN + TRAILER_LEN
            || c.start > c.end
            || c.end > len
            || c.at >= len
            || (c.start..c.end).contains(&c.at)
        {
            return Err(Error::InvalidArgument(format!(
                "bad 90-byte report frame: {len} bytes, CRC {}..{} at {}",
                c.start, c.end, c.at
            )));
        }
        Ok(())
    }

    /// The HID buffer for a request: `[report_id, report...]`.
    pub fn encode(&self, r: &Report) -> Result<Vec<u8>> {
        self.check()?;
        let n = self.args_len();
        if r.args[n..].iter().any(|&b| b != 0) {
            return Err(Error::InvalidArgument(format!(
                "{:02x}/{:02x}: too many arguments for a {}-byte report",
                r.class, r.id, self.len
            )));
        }
        let mut buf = vec![0u8; self.buf_len()];
        buf[0] = self.report_id;
        let report = &mut buf[1..];
        r.put(report, n);
        report[self.crc.at as usize] = self.crc.compute(report);
        Ok(buf)
    }

    /// Parses an answer read into a buffer of [`buf_len`](Self::buf_len)
    /// bytes.
    pub fn decode(&self, buf: &[u8]) -> Result<Report> {
        self.check()?;
        if buf.len() != self.buf_len() {
            return Err(bad_frame(format!(
                "answer is {} bytes, expected {}",
                buf.len(),
                self.buf_len()
            )));
        }
        if buf[0] != self.report_id {
            return Err(bad_frame(format!(
                "answer has report id {}, expected {}",
                buf[0], self.report_id
            )));
        }
        let report = &buf[1..];
        if report[self.crc.at as usize] != self.crc.compute(report) {
            return Err(Error::Crc);
        }
        Ok(Report::take(report, self.args_len()))
    }
}

impl CmdMatch {
    pub fn matches(self, cmd: Command) -> bool {
        match self {
            CmdMatch::Class(c) => cmd.class == c,
            CmdMatch::Command(c, i) => cmd.class == c && cmd.id == i,
        }
    }
}

/// How many separate counters a [`TidPolicy::PerGroup`] can have: the
/// default and seven groups.
const TID_SLOTS: usize = 8;

impl TidPolicy {
    /// The policy for `cmd` and the counter it uses: groups count from 1,
    /// the default and plain policies use 0. Nested groups share the
    /// counter of their outer group.
    fn resolve(&self, cmd: Command) -> (usize, TidPolicy) {
        self.resolve_in(cmd, 0)
    }

    fn resolve_in(&self, cmd: Command, slot: usize) -> (usize, TidPolicy) {
        match *self {
            TidPolicy::PerGroup(groups, default) => {
                match groups.iter().position(|(m, _)| m.matches(cmd)) {
                    Some(i) => {
                        let slot = if slot == 0 { i + 1 } else { slot };
                        groups[i].1.resolve_in(cmd, slot.min(TID_SLOTS - 1))
                    }
                    None => default.resolve_in(cmd, slot),
                }
            }
            p => (slot, p),
        }
    }

    /// Whether answers to `cmd` must echo its transaction id. Fixed ids
    /// keep the behaviour from before the catalog: not checked.
    pub fn checks_echo(&self, cmd: Command) -> bool {
        matches!(self.resolve(cmd).1, TidPolicy::Rolling { .. })
    }
}

/// The counters of a device's [`TidPolicy`].
#[derive(Clone, Debug, Default)]
pub struct TidCounter {
    next: [u8; TID_SLOTS],
}

impl TidCounter {
    /// The transaction id for the next request of `cmd`.
    pub fn next(&mut self, policy: &TidPolicy, cmd: Command) -> u8 {
        match policy.resolve(cmd) {
            (_, TidPolicy::Fixed(tid)) => tid,
            (slot, TidPolicy::Rolling { or, wrap }) => {
                let c = &mut self.next[slot];
                if wrap != 0 && *c >= wrap {
                    *c = 0;
                }
                let tid = *c | or;
                *c = if wrap == 0 {
                    c.wrapping_add(1)
                } else {
                    (*c + 1) % wrap
                };
                tid
            }
            // resolve() never returns a group.
            (_, TidPolicy::PerGroup(..)) => unreachable!(),
        }
    }
}

/// A 90-byte report channel: its frame, transaction ids and timing.
#[derive(Clone, Debug)]
pub struct P25 {
    pub frame: P25Frame,
    pub tid: TidPolicy,
    pub timing: Timing,
    counter: TidCounter,
}

impl P25 {
    pub fn new(frame: P25Frame, tid: TidPolicy, timing: Timing) -> P25 {
        P25 {
            frame,
            tid,
            timing,
            counter: TidCounter::default(),
        }
    }

    /// The channel the verified devices used before the catalog: the
    /// standard frame, one fixed id, the link's timing.
    pub fn fixed(tid: u8, timing: Timing) -> P25 {
        P25::new(P25Frame::STANDARD, TidPolicy::Fixed(tid), timing)
    }

    /// The HID buffer of a request with the next transaction id, for a
    /// request that is sent without waiting for an answer.
    pub fn request(&mut self, cmd: Command, args: &[u8]) -> Result<Vec<u8>> {
        let mut req = Report::try_request(cmd, args)?;
        req.transaction_id = self.counter.next(&self.tid, cmd);
        self.frame.encode(&req)
    }

    /// Sends a request and waits for the matching response, whatever its
    /// status.
    pub(crate) fn exchange<F: FeatureIo + ?Sized>(
        &mut self,
        io: &mut F,
        cmd: Command,
        args: &[u8],
    ) -> Result<Report> {
        let mut req = Report::try_request(cmd, args)?;
        let tid = self.counter.next(&self.tid, cmd);
        req.transaction_id = tid;
        let echo = self.tid.checks_echo(cmd);
        io.set_feature(&self.frame.encode(&req)?)?;
        // A dongle relays over the radio and answers `busy` until the
        // device replies; a polling-rate change can take several hundred ms.
        let Timing {
            first_ms,
            step_ms,
            attempts,
        } = self.timing;
        sleep(Duration::from_millis(first_ms.into()));
        let mut buf = vec![0u8; self.frame.buf_len()];
        for _ in 0..attempts {
            buf.fill(0);
            buf[0] = self.frame.report_id;
            io.get_feature(&mut buf)?;
            let resp = self.frame.decode(&buf)?;
            if (resp.class, resp.id) != (cmd.class, cmd.id) {
                return Err(Error::Mismatch {
                    sent: cmd,
                    got: (resp.class, resp.id),
                });
            }
            if echo && resp.transaction_id != tid {
                return Err(Error::TidMismatch {
                    sent: cmd,
                    tid,
                    got: resp.transaction_id,
                });
            }
            match resp.status {
                Status::Busy | Status::New => sleep(Duration::from_millis(step_ms.into())),
                _ => return Ok(resp),
            }
        }
        Err(Error::Status {
            cmd,
            status: Status::Busy,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn encodes_like_synapse() {
        // GET firmware version as sent by Synapse (tid 0 in its capture).
        let mut r = Report::request(Command::new(0x00, 0x81, 2), &[]);
        r.transaction_id = 0;
        let b = r.to_bytes();
        assert_eq!(&b[..8], &[0, 0, 0, 0, 0, 2, 0x00, 0x81]);
        assert_eq!(b[88], 2 ^ 0x81);
    }

    #[test]
    fn too_many_arguments_are_refused() {
        let cmd = Command::new(0x00, 0x02, 80);
        assert!(Report::try_request(cmd, &[1; 80]).is_ok());
        assert!(matches!(
            Report::try_request(cmd, &[1; 81]),
            Err(Error::InvalidArgument(_))
        ));
        let mut p = P25::fixed(0x1f, Timing::WIRED);
        assert!(matches!(
            p.request(cmd, &[1; 81]),
            Err(Error::InvalidArgument(_))
        ));
        let fake = crate::io::fake::FakeDevice::new(P25Frame::STANDARD);
        let mut io = fake.clone();
        assert!(matches!(
            p.exchange(&mut io, cmd, &[1; 81]),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty(), "nothing goes out");
    }

    #[test]
    fn round_trips() {
        let r = Report::request(
            Command::new(0x04, 0x06, 10),
            &[1, 1, 1, 0, 0x06, 0x40, 0x06, 0x40],
        );
        let back = Report::from_bytes(&r.to_bytes()).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.data(), &[1, 1, 1, 0, 0x06, 0x40, 0x06, 0x40, 0, 0]);
    }

    #[test]
    fn rejects_bad_crc() {
        let mut b = Report::request(Command::new(0x07, 0x80, 2), &[]).to_bytes();
        b[88] ^= 1;
        assert!(matches!(Report::from_bytes(&b), Err(crate::Error::Crc)));
    }

    #[test]
    fn standard_frame_is_report_id_0_and_the_report() {
        let r = Report::request(Command::new(0x0f, 0x04, 3), &[1, 0, 0x4c]);
        let buf = P25Frame::STANDARD.encode(&r).unwrap();
        assert_eq!(buf.len(), 91);
        assert_eq!(buf[0], 0);
        assert_eq!(&buf[1..], &r.to_bytes());
        assert_eq!(P25Frame::STANDARD.decode(&buf).unwrap(), r);
    }

    #[test]
    fn other_report_ids_and_lengths() {
        // A short audio-style frame: report 7, 64 bytes, CRC over 2..62 at 62.
        let frame = P25Frame {
            report_id: 7,
            len: 64,
            crc: CrcSpec {
                start: 2,
                end: 62,
                at: 62,
            },
            io: ReportIo::Feature,
        };
        assert_eq!(frame.args_len(), 54);
        let mut r = Report::request(Command::new(0x08, 0x81, 2), &[1, 2]);
        r.transaction_id = 0x05;
        let buf = frame.encode(&r).unwrap();
        assert_eq!(buf.len(), 65);
        assert_eq!(&buf[..9], &[7, 0, 5, 0, 0, 0, 2, 0x08, 0x81]);
        assert_eq!(&buf[9..11], &[1, 2]);
        assert_eq!(buf[63], 2 ^ 0x08 ^ 0x81 ^ 1 ^ 2);
        assert_eq!(frame.decode(&buf).unwrap(), r);

        // Arguments past the short frame's room are refused, not cut.
        let long = Report::request(Command::new(0x08, 0x01, 60), &[1; 60]);
        assert!(frame.encode(&long).is_err());

        // A wrong report id, length or checksum in an answer.
        let mut wrong = buf.clone();
        wrong[0] = 8;
        assert!(frame.decode(&wrong).is_err());
        assert!(frame.decode(&buf[..64]).is_err());
        let mut bad = buf.clone();
        bad[10] ^= 0xff;
        assert!(matches!(frame.decode(&bad), Err(Error::Crc)));
    }

    #[test]
    fn crc_position_follows_the_spec() {
        // Report id 4 with the CRC over 1..88 at 89 (made-up layout).
        let frame = P25Frame {
            report_id: 4,
            len: 90,
            crc: CrcSpec {
                start: 1,
                end: 88,
                at: 89,
            },
            io: ReportIo::Feature,
        };
        let mut r = Report::request(Command::new(0x0c, 0x01, 1), &[9]);
        r.transaction_id = 0x10;
        let buf = frame.encode(&r).unwrap();
        assert_eq!(buf[90], 0x10 ^ 1 ^ 0x0c ^ 0x01 ^ 9);
        assert_eq!(buf[89], 0);
        assert_eq!(frame.decode(&buf).unwrap(), r);
    }

    #[test]
    fn rejects_frames_that_do_not_fit() {
        let mut frame = P25Frame::STANDARD;
        frame.crc.at = 90;
        assert!(frame.check().is_err());
        frame = P25Frame::STANDARD;
        frame.crc.end = 91;
        assert!(frame.check().is_err());
        frame = P25Frame::STANDARD;
        frame.len = 9;
        assert!(frame.check().is_err());
        frame = P25Frame::STANDARD;
        frame.crc.at = 40;
        assert!(frame.check().is_err());
        assert!(P25Frame::STANDARD.check().is_ok());
    }

    fn tids(policy: TidPolicy, cmds: &[Command]) -> Vec<u8> {
        let mut c = TidCounter::default();
        cmds.iter().map(|cmd| c.next(&policy, *cmd)).collect()
    }

    const GET: Command = Command::new(0x00, 0x87, 4);

    #[test]
    fn fixed_tid_never_changes() {
        assert_eq!(tids(TidPolicy::Fixed(0x9f), &[GET; 40]), [0x9f; 40]);
        assert!(!TidPolicy::Fixed(0x1f).checks_echo(GET));
    }

    #[test]
    fn rolling_tid_counts_and_wraps() {
        let policy = TidPolicy::Rolling { or: 0, wrap: 31 };
        let got = tids(policy, &[GET; 33]);
        let want: Vec<u8> = (0..31).chain(0..2).collect();
        assert_eq!(got, want);
        assert!(policy.checks_echo(GET));

        let got = tids(TidPolicy::Rolling { or: 0x80, wrap: 31 }, &[GET; 32]);
        assert_eq!(got[0], 0x80);
        assert_eq!(got[30], 0x80 | 30);
        assert_eq!(got[31], 0x80);

        // wrap 0 counts through the whole byte.
        let got = tids(TidPolicy::Rolling { or: 0, wrap: 0 }, &[GET; 257]);
        assert_eq!((got[255], got[256]), (255, 0));
    }

    #[test]
    fn per_group_tids_have_their_own_counters() {
        // Like the dock family: 0xE0 on most commands, plain on scanning.
        static GROUPS: [(CmdMatch, TidPolicy); 2] = [
            (
                CmdMatch::Command(0x00, 0xb5),
                TidPolicy::Rolling { or: 0, wrap: 31 },
            ),
            (CmdMatch::Class(0x0f), TidPolicy::Fixed(0x3f)),
        ];
        static DEFAULT: TidPolicy = TidPolicy::Rolling { or: 0xe0, wrap: 31 };
        let policy = TidPolicy::PerGroup(&GROUPS, &DEFAULT);
        let scan = Command::new(0x00, 0xb5, 1);
        let light = Command::new(0x0f, 0x02, 9);
        let got = tids(policy, &[GET, GET, scan, light, GET, scan]);
        assert_eq!(got, [0xe0, 0xe1, 0, 0x3f, 0xe2, 1]);
        assert!(policy.checks_echo(GET));
        assert!(policy.checks_echo(scan));
        assert!(!policy.checks_echo(light));
    }

    /// One scripted answer: status, and the tid and class/id to put in
    /// place of the request's.
    type Answer = (u8, Option<u8>, Option<(u8, u8)>);

    /// Answers each request from a script, then with OK.
    struct Scripted {
        frame: P25Frame,
        sent: Vec<Vec<u8>>,
        answers: VecDeque<Answer>,
    }

    impl FeatureIo for Scripted {
        fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
            self.sent.push(buf.to_vec());
            Ok(())
        }

        fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
            let mut r = self.frame.decode(self.sent.last().unwrap()).unwrap();
            let (status, tid, cmd) = self.answers.pop_front().unwrap_or((2, None, None));
            r.status = Status::from(status);
            if let Some(t) = tid {
                r.transaction_id = t;
            }
            if let Some((c, i)) = cmd {
                (r.class, r.id) = (c, i);
            }
            buf.copy_from_slice(&self.frame.encode(&r).unwrap());
            Ok(())
        }
    }

    const FAST: Timing = Timing {
        first_ms: 0,
        step_ms: 0,
        attempts: 3,
    };

    fn scripted(answers: &[Answer]) -> Scripted {
        Scripted {
            frame: P25Frame::STANDARD,
            sent: vec![],
            answers: answers.iter().copied().collect(),
        }
    }

    #[test]
    fn exchange_waits_out_busy_and_gives_up() {
        let mut p = P25::fixed(0x1f, FAST);
        let mut io = scripted(&[(1, None, None), (0, None, None), (2, None, None)]);
        let r = p.exchange(&mut io, GET, &[]).unwrap();
        assert_eq!(r.status, Status::Ok);
        assert_eq!(io.sent[0][2], 0x1f);

        let mut io = scripted(&[(1, None, None); 3]);
        assert!(matches!(
            p.exchange(&mut io, GET, &[]),
            Err(Error::Status {
                status: Status::Busy,
                ..
            })
        ));
    }

    #[test]
    fn exchange_checks_the_command_echo() {
        let mut p = P25::fixed(0x1f, FAST);
        let mut io = scripted(&[(2, None, Some((0x07, 0x80)))]);
        assert!(matches!(
            p.exchange(&mut io, GET, &[]),
            Err(Error::Mismatch {
                got: (0x07, 0x80),
                ..
            })
        ));
    }

    #[test]
    fn rolling_tids_must_echo_but_fixed_ones_need_not() {
        let rolling = TidPolicy::Rolling { or: 0x80, wrap: 31 };
        let mut p = P25::new(P25Frame::STANDARD, rolling, FAST);
        let mut io = scripted(&[(2, None, None), (2, Some(0x42), None)]);
        p.exchange(&mut io, GET, &[]).unwrap();
        assert!(matches!(
            p.exchange(&mut io, GET, &[]),
            Err(Error::TidMismatch {
                tid: 0x81,
                got: 0x42,
                ..
            })
        ));
        assert_eq!((io.sent[0][2], io.sent[1][2]), (0x80, 0x81));

        // Today's behaviour for the verified devices: the id is not checked.
        let mut p = P25::fixed(0x1f, FAST);
        let mut io = scripted(&[(2, Some(0x42), None)]);
        assert!(p.exchange(&mut io, GET, &[]).is_ok());
    }

    #[test]
    fn exchange_uses_the_frame() {
        let frame = P25Frame {
            report_id: 10,
            ..P25Frame::STANDARD
        };
        let mut p = P25::new(frame, TidPolicy::Fixed(0x3f), FAST);
        let mut io = Scripted {
            frame,
            sent: vec![],
            answers: VecDeque::new(),
        };
        p.exchange(&mut io, GET, &[]).unwrap();
        assert_eq!(io.sent[0][0], 10);
        assert_eq!(io.sent[0].len(), 91);
    }
}
