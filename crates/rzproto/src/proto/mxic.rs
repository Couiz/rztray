//! Macronix "PA" framing of the audio opcode set ([`super::audio_op`]):
//! the BlackShark V2 Pro (2023), Barracuda Pro and Barracuda dongles
//! (docs/protocol.md section 4.3).
//!
//! A command goes out in a 64-byte output report, report id first:
//!
//! ```text
//! PA:  [02, 80, n+5, 00, 00, 'P', 'A', type, 00, n, command...]
//! T1:  [01, 80, n+5, 'P', 'A', type, 08, n, command...]
//! ```
//!
//! `n` is the command's length (header and arguments) and `type` is 0x08
//! for a command of the set, 0x0e for the remote-mode commands. T1 is the
//! first Barracuda dongles' variant: report
//! 1 and a shorter header.
//!
//! After a write, the PA framing asks for input report 2
//! (`HidD_GetInputReport`); its first byte after the report id is 'O'
//! when the dongle took the command ('F' when it failed), and the write is
//! sent again otherwise. T1 has no such check. Replies come in input
//! reports (`ReadFile`) holding "PI" sub-frames:
//!
//! ```text
//! PA:  [02, len, sub-frames...]
//! T1:  [01, ?, len, sub-frame]       (then [01, ?, k, k more bytes]...)
//! sub-frame: ['P', 'I', type, control, 4 bytes, data_len (LE16), data...]
//! ```
//!
//! The reply is the sub-frame whose data starts with the command's reply
//! header (`[op, 1, len]`); the value follows it. A T1 sub-frame longer
//! than its report continues in the next reports. There is no checksum
//! and no transaction id.
//!
//! **Remote mode.** Before every command but the remote-mode ones, Synapse
//! sends "Set Remote Mode" (`[e1]` with the argument 1, type 0x0e, no
//! reply waited for), up to three times until the dongle takes it. It
//! puts the dongle under the host's control, which changes the dongle's
//! state, so it is a write: a read-only session (a dump) never sends it,
//! and the reads that need it fail there with [`Error::ReadOnly`]. Only
//! the remote-mode read ("Get Remote Mode") works in read-only mode.
//!
//! Outside read-only mode it is the one write that goes out before a
//! read, and it is neither read first nor read back, although every
//! entry of this family is untested: an exception to the
//! write-after-read rule, listed as [`Unreadable::RemoteMode`]
//! (docs/protocol.md, section 5). rzproto does not ask "Get Remote Mode"
//! first to skip it: Synapse never sends that command, and the layout of
//! its answer is not known.
//!
//! Synapse's input-report read hands back the report without its id
//! (its plain reads keep it, and the Audio Mixer asks to keep it), so
//! the status byte is the one after the id here.
//!
//! From Synapse's code, not checked on hardware.

use std::io;
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::audio_op::{Framing, Request, OP_REMOTE_GET, OP_REMOTE_SET};
use super::FamilyChannel;
use crate::catalog::{HidChannel, Timing, TransportSpec};
use crate::io::Shape;
use crate::session::{Port, SendAs, Session, Unreadable};
use crate::{Error, Result};

/// Output report 2 (1 on the first Barracuda dongles) of 64 bytes, with
/// a status input report and answers in input reports. From Synapse's code, not checked on hardware.
pub(crate) const CHANNEL: FamilyChannel = FamilyChannel {
    name: "Macronix PA reports",
    shape: Shape::output_input(64, 64),
    probe: None,
};

/// Every report, report id included.
pub const REPORT_LEN: usize = 64;
/// The sync word of a command.
pub const SYNC_OUT: [u8; 2] = *b"PA";
/// The sync word of a reply's sub-frame.
pub const SYNC_IN: [u8; 2] = *b"PI";
/// The type of a command of the opcode set.
pub const TYPE_RAZER: u8 = 0x08;
/// The type of the remote-mode commands.
pub const TYPE_REMOTE: u8 = 0x0e;
/// The status input report's flag: the dongle took the command.
pub const STATUS_OK: u8 = b'O';
/// The flag when it did not.
pub const STATUS_FAIL: u8 = b'F';
/// The second byte of the first report of a command (Synapse's constant).
const MARK: u8 = 0x80;
/// A sub-frame's header, before its data.
const SUB_HEADER: usize = 10;
/// Writes of one command at most (Synapse caps its retries at three).
const ATTEMPTS: u32 = 3;

/// The two variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mxic {
    /// Report 2, with the status check (the later dongles).
    Pa,
    /// Report 1, a shorter header, no status check (the first dongles).
    T1,
}

/// One "PI" sub-frame of a reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubFrame {
    /// 0x08 for the opcode set, 0x0e for remote mode.
    pub kind: u8,
    pub control: u8,
    /// The data's length, as the sub-frame declares it.
    pub len: u16,
    /// The data in this report.
    pub data: Vec<u8>,
    /// T1: the data bytes still to come in the next reports.
    pub left: usize,
}

impl Mxic {
    pub fn report_id(self) -> u8 {
        match self {
            Mxic::Pa => 2,
            Mxic::T1 => 1,
        }
    }

    /// The bytes before the command.
    fn header_len(self) -> usize {
        match self {
            Mxic::Pa => 10,
            Mxic::T1 => 8,
        }
    }

    /// The most a report carries of a command.
    pub fn max_command(self) -> usize {
        REPORT_LEN - self.header_len()
    }

    /// Whether `head` is a remote-mode command, sent with
    /// [`TYPE_REMOTE`]. Synapse's PA framing compares the whole header with
    /// the bare opcodes; T1 looks at the first byte only.
    pub fn is_remote(self, head: &[u8]) -> bool {
        match self {
            Mxic::Pa => head == [OP_REMOTE_GET] || head == [OP_REMOTE_SET],
            Mxic::T1 => matches!(head.first(), Some(&(OP_REMOTE_GET | OP_REMOTE_SET))),
        }
    }

    /// The output report that carries `head` and `args`.
    pub fn frame(self, head: &[u8], args: &[u8]) -> Result<[u8; REPORT_LEN]> {
        let n = head.len() + args.len();
        if n > self.max_command() {
            return Err(Error::InvalidArgument(format!(
                "a Macronix command of {n} bytes does not fit a report ({} at most)",
                self.max_command()
            )));
        }
        let kind = if self.is_remote(head) {
            TYPE_REMOTE
        } else {
            TYPE_RAZER
        };
        let mut f = [0u8; REPORT_LEN];
        f[0] = self.report_id();
        f[1] = MARK;
        f[2] = (n + 5) as u8;
        let at = match self {
            Mxic::Pa => {
                f[5..7].copy_from_slice(&SYNC_OUT);
                f[7] = kind;
                f[9] = n as u8;
                10
            }
            Mxic::T1 => {
                f[3..5].copy_from_slice(&SYNC_OUT);
                f[5] = kind;
                f[6] = TYPE_RAZER;
                f[7] = n as u8;
                8
            }
        };
        f[at..at + head.len()].copy_from_slice(head);
        f[at + head.len()..at + n].copy_from_slice(args);
        Ok(f)
    }

    /// The sub-frames of an input report; `None` when it is not a reply
    /// report of this variant.
    pub fn parse(self, report: &[u8]) -> Option<Vec<SubFrame>> {
        if report.len() < 3 || report[0] != self.report_id() {
            return None;
        }
        // PA: [id, len, sub-frames]. T1: [id, ?, len, sub-frame], `len`
        // counting the sub-frame's header and the data in this report.
        let (len, start) = match self {
            Mxic::Pa => (usize::from(report[1]), 2),
            Mxic::T1 => (usize::from(report[2]), 3),
        };
        if len + start > report.len() {
            return None;
        }
        // Only the `len` bytes the report declares: the rest is padding,
        // never data.
        let mut rest = &report[start..start + len];
        let mut subs = Vec::new();
        while rest.len() >= SUB_HEADER {
            if rest[..2] != SYNC_IN {
                break;
            }
            let declared = u16::from_le_bytes([rest[8], rest[9]]);
            let here = match self {
                Mxic::Pa => usize::from(declared),
                // The data in this report, at most what the sub-frame
                // declares; the rest comes in continuation reports.
                Mxic::T1 => len.saturating_sub(SUB_HEADER).min(usize::from(declared)),
            };
            let end = SUB_HEADER + here;
            if end > rest.len() {
                // PA: a sub-frame cut short by the report's length is not
                // a reply (PA has no continuation).
                break;
            }
            subs.push(SubFrame {
                kind: rest[2],
                control: rest[3],
                len: declared,
                data: rest[SUB_HEADER..end].to_vec(),
                left: match self {
                    Mxic::Pa => 0,
                    Mxic::T1 => usize::from(declared).saturating_sub(here),
                },
            });
            rest = &rest[end..];
        }
        Some(subs)
    }

    /// T1: the `left` bytes of a sub-frame that continue in `report`,
    /// `[id, ?, left, data...]`. Synapse takes a report only when it holds
    /// exactly what is left.
    pub fn continuation(self, report: &[u8], left: usize) -> Option<Vec<u8>> {
        if report.len() < 3 || usize::from(report[2]) != left || report.len() < 3 + left {
            return None;
        }
        Some(report[3..3 + left].to_vec())
    }

    /// Input reports read while waiting for a reply, at most.
    fn max_reads(self) -> usize {
        match self {
            Mxic::Pa => 64,
            Mxic::T1 => 14,
        }
    }

    /// Sends one request, retrying as Synapse does: a status other than OK
    /// (PA), or no matching reply, sends the write again.
    fn send_once(self, s: &mut Session, req: &Request<'_>) -> Result<Vec<u8>> {
        let t = timing(s);
        let frame = self.frame(req.head, req.args)?;
        let id = self.report_id();
        let mut port = s.port();
        let mut busy = false;
        for attempt in 0..ATTEMPTS {
            port.flush()?;
            port.send(SendAs::Output, &frame, req.read)?;
            if self == Mxic::Pa {
                sleep_ms(t.first_ms);
                let status = port.get_input(id, REPORT_LEN)?;
                if status.get(1).is_some_and(|&b| b != STATUS_OK) {
                    busy = true;
                    sleep(retry_delay(attempt));
                    continue;
                }
                busy = false;
            }
            let Some(expect) = req.expect else {
                return Ok(Vec::new());
            };
            sleep_ms(t.first_ms);
            if let Some(v) = self.reply(&mut port, t, expect)? {
                return Ok(v);
            }
        }
        Err(Error::Io(io::Error::new(
            io::ErrorKind::TimedOut,
            if busy {
                format!("the Macronix dongle did not take {}", describe(req))
            } else {
                format!("no answer to {}", describe(req))
            },
        )))
    }

    /// Reads input reports until one holds the sub-frame that starts with
    /// `expect`, and returns its data after `expect`. `None` when none
    /// came in time.
    fn reply(self, port: &mut Port<'_>, t: Timing, expect: &[u8]) -> Result<Option<Vec<u8>>> {
        let wait = u64::from(t.first_ms) + u64::from(t.step_ms) * u64::from(t.attempts.max(1));
        let deadline = Instant::now() + Duration::from_millis(wait);
        for _ in 0..self.max_reads() {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(r) = port.read_input(left)? else {
                break;
            };
            let Some(subs) = self.parse(&r) else {
                continue;
            };
            let Some(mut sub) = subs.into_iter().find(|f| f.data.starts_with(expect)) else {
                continue;
            };
            // T1: the rest of a long sub-frame, from the next reports.
            for _ in 0..5 {
                if sub.left == 0 {
                    break;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                let Some(r) = port.read_input(left)? else {
                    break;
                };
                if let Some(more) = self.continuation(&r, sub.left) {
                    sub.left -= more.len();
                    sub.data.extend(more);
                }
            }
            if sub.left > 0 {
                return Ok(None);
            }
            return Ok(Some(sub.data.split_off(expect.len())));
        }
        Ok(None)
    }

    /// Puts the dongle in remote mode: "Set Remote Mode" with 1, up to
    /// three times until the dongle takes it, a short wait after each.
    fn remote_mode(self, s: &mut Session) -> Result<()> {
        // No read first and no read back (the module documentation says
        // why): the listed exception, still refused in read-only mode.
        s.may_write_unreadable(Unreadable::RemoteMode, None)?;
        let req = Request {
            head: &[OP_REMOTE_SET],
            args: &[1],
            expect: None,
            // It changes the dongle's mode.
            read: false,
        };
        let mut last = None;
        for attempt in 0..ATTEMPTS {
            let r = self.send_once(s, &req);
            sleep(retry_delay(attempt));
            match r {
                Ok(_) => return Ok(()),
                Err(e) => last = Some(e),
            }
        }
        Err(last.expect("three attempts were made"))
    }
}

impl Framing for Mxic {
    fn name(&self) -> &'static str {
        match self {
            Mxic::Pa => "Macronix PA",
            Mxic::T1 => "Macronix PA (report 1)",
        }
    }

    fn exchange(&self, s: &mut Session, req: &Request<'_>) -> Result<Vec<u8>> {
        // A write in a read-only session fails before remote mode goes
        // out.
        if s.is_read_only() && !req.read {
            return Err(Error::ReadOnly(describe(req)));
        }
        if !self.is_remote(req.head) {
            // Remote mode is a write: a read-only session does not put
            // the dongle in it, so it cannot send the command either.
            if s.is_read_only() {
                return Err(Error::ReadOnly(format!(
                    "{} (it needs Set Remote Mode first, which changes the dongle's mode)",
                    describe(req)
                )));
            }
            self.remote_mode(s)?;
        }
        self.send_once(s, req)
    }
}

/// Synapse's wait before sending a command again: 10, 20 then 40 ms.
fn retry_delay(attempt: u32) -> Duration {
    let ms = if attempt == 0 { 10 } else { 20 * attempt };
    Duration::from_millis(ms.into())
}

fn sleep_ms(ms: u16) {
    if ms > 0 {
        sleep(Duration::from_millis(ms.into()));
    }
}

/// The session's timing: its entry's, the dongle's when it names none.
fn timing(s: &Session) -> Timing {
    match s.info().transport {
        TransportSpec::Hid {
            channel: HidChannel::AudioOp { timing, .. },
            ..
        } => timing,
        _ => Timing::DONGLE,
    }
}

/// `command 21 00 00`, for messages.
fn describe(req: &Request<'_>) -> String {
    let mut s = String::from("command");
    for b in req.head.iter().chain(req.args).take(8) {
        s.push_str(&format!(" {b:02x}"));
    }
    s
}

/// A Macronix headset on a fake collection, for tests (here and in
/// rzctl).
#[cfg(any(test, feature = "fake"))]
pub mod fake {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::{Mxic, REPORT_LEN, STATUS_FAIL, STATUS_OK, SUB_HEADER, SYNC_IN, TYPE_REMOTE};
    use crate::io::fake::{Answer, FakeHid};
    use crate::proto::audio_op::OP_REMOTE_SET;
    use crate::session::Via;

    #[derive(Default)]
    struct State {
        /// The value each read answers with, by opcode.
        values: HashMap<u8, Vec<u8>>,
        /// Opcodes that get no reply.
        silent: Vec<u8>,
        /// Status answers 'F' before an 'O', for the next commands.
        busy: u32,
        /// Every command received, as `"21 00 00"`.
        commands: Vec<String>,
        remote: bool,
    }

    /// A headset that answers each read with the value set for its
    /// opcode, and stores each write's arguments as the value of its
    /// read (the opcode without bit 7; `e9` is `55`'s write). The PA
    /// variant answers the status get with 'O' (or 'F' while busy). It
    /// remembers whether remote mode was set.
    #[derive(Clone)]
    pub struct Headset {
        hid: FakeHid,
        state: Arc<Mutex<State>>,
    }

    impl Headset {
        pub fn new(v: Mxic) -> Headset {
            let hid = FakeHid::new();
            let state = Arc::new(Mutex::new(State::default()));
            let st = state.clone();
            hid.respond(move |via, buf| {
                if via != Via::Report {
                    return Vec::new();
                }
                respond(v, &mut st.lock().unwrap(), buf)
            });
            Headset { hid, state }
        }

        /// The collection, to open a session on.
        pub fn hid(&self) -> FakeHid {
            self.hid.clone()
        }

        /// What the read `op` answers with.
        pub fn value(&self, op: u8, v: &[u8]) {
            self.state.lock().unwrap().values.insert(op, v.to_vec());
        }

        /// The value of the read `op`, if any.
        pub fn get(&self, op: u8) -> Option<Vec<u8>> {
            self.state.lock().unwrap().values.get(&op).cloned()
        }

        /// The command `op` gets no reply.
        pub fn silence(&self, op: u8) {
            self.state.lock().unwrap().silent.push(op);
        }

        /// The next `n` status gets answer 'F'.
        pub fn busy(&self, n: u32) {
            self.state.lock().unwrap().busy = n;
        }

        /// Every command received since the last call, `"21 00 00"`.
        pub fn commands(&self) -> Vec<String> {
            std::mem::take(&mut self.state.lock().unwrap().commands)
        }

        /// Whether remote mode was set.
        pub fn remote(&self) -> bool {
            self.state.lock().unwrap().remote
        }
    }

    fn respond(v: Mxic, st: &mut State, buf: &[u8]) -> Vec<Answer> {
        let id = v.report_id();
        if buf.first() != Some(&id) {
            return Vec::new();
        }
        let (kind, n, at) = match v {
            Mxic::Pa => (buf[7], usize::from(buf[9]), 10),
            Mxic::T1 => (buf[5], usize::from(buf[7]), 8),
        };
        let cmd = &buf[at..at + n];
        st.commands.push(
            cmd.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
        let mut out = Vec::new();
        if v == Mxic::Pa {
            let flag = if st.busy > 0 {
                st.busy -= 1;
                STATUS_FAIL
            } else {
                STATUS_OK
            };
            let mut status = vec![0u8; REPORT_LEN];
            status[0] = id;
            status[1] = flag;
            out.push(Answer::GetInput(status));
            if flag != STATUS_OK {
                return out;
            }
        }
        if kind == TYPE_REMOTE {
            if cmd == [OP_REMOTE_SET, 1] {
                st.remote = true;
            }
            return out;
        }
        let op = cmd[0];
        if st.silent.contains(&op) || cmd.len() < 3 {
            return out;
        }
        let data = if op & 0x80 != 0 && cmd[1] == 0 && n > 3 {
            // A write: store it as its read's value; reply with one byte
            // (two for the ANC and level write).
            let get = if op == 0xe9 { 0x55 } else { op & 0x7f };
            st.values.insert(get, cmd[3..].to_vec());
            if op == 0x92 && cmd[2] == 2 {
                vec![op, 1, 2, 0, 0]
            } else {
                vec![op, 1, 1, 0]
            }
        } else {
            let Some(val) = st.values.get(&op) else {
                return out;
            };
            let mut d = vec![op, 1, val.len() as u8];
            d.extend_from_slice(val);
            d
        };
        out.push(Answer::Input(reply(v, &data)));
        out
    }

    /// An input report with one sub-frame holding `data`.
    pub fn reply(v: Mxic, data: &[u8]) -> Vec<u8> {
        let mut sub = SYNC_IN.to_vec();
        sub.extend_from_slice(&[0x08, 0, 0, 0, 0, 0]);
        sub.extend_from_slice(&(data.len() as u16).to_le_bytes());
        sub.extend_from_slice(data);
        let mut r = vec![v.report_id()];
        match v {
            Mxic::Pa => r.push(sub.len() as u8),
            Mxic::T1 => r.extend_from_slice(&[0, (SUB_HEADER + data.len()) as u8]),
        }
        r.extend(sub);
        r.resize(REPORT_LEN, 0);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{reply, Headset};
    use super::*;
    use crate::catalog::{by_pid, DeviceInfo, OpFraming};
    use crate::io::fake::{Answer, FakeHid};
    use crate::proto::audio_op::{self, cmd};
    use crate::session::{Dir, Via};

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// A catalog entry with no waiting.
    fn fast(pid: u16) -> &'static DeviceInfo {
        let info = by_pid(pid).unwrap();
        let TransportSpec::Hid {
            iface,
            channel:
                HidChannel::AudioOp {
                    framing,
                    route,
                    tid,
                    ..
                },
            aux,
        } = info.transport
        else {
            panic!("{} is not an opcode device", info.name)
        };
        Box::leak(Box::new(DeviceInfo {
            transport: TransportSpec::Hid {
                iface,
                channel: HidChannel::AudioOp {
                    framing,
                    route,
                    tid,
                    timing: crate::cap::testing::FAST,
                },
                aux,
            },
            ..*info
        }))
    }

    fn session(pid: u16, hid: FakeHid) -> Session {
        let info = fast(pid);
        Session::with_io(info, info.link, Box::new(hid)).unwrap()
    }

    #[test]
    fn frames() {
        let f = Mxic::Pa.frame(&[0x21, 0, 0], &[]).unwrap();
        assert_eq!(hex(&f[..13]), "02800800005041080003210000");
        assert!(f[13..].iter().all(|&b| b == 0));
        let f = Mxic::Pa.frame(&[0x99, 0, 1], &[9]).unwrap();
        assert_eq!(hex(&f[..14]), "0280090000504108000499000109");
        // Remote mode: the bare opcode and type 0x0e.
        let f = Mxic::Pa.frame(&[0xe1], &[1]).unwrap();
        assert_eq!(hex(&f[..12]), "028007000050410e0002e101");
        // T1: report 1, no zero pair, 08 after the type.
        let f = Mxic::T1.frame(&[0x21, 0, 0], &[]).unwrap();
        assert_eq!(hex(&f[..11]), "0180085041080803210000");
        let f = Mxic::T1.frame(&[0xe1], &[1]).unwrap();
        assert_eq!(hex(&f[..10]), "01800750410e0802e101");
        // The PA check is on the bare opcode; T1's on the first byte.
        assert!(!Mxic::Pa.is_remote(&cmd::EQ_ORDER_UPDATE.head()));
        assert!(Mxic::T1.is_remote(&cmd::EQ_ORDER_UPDATE.head()));
        assert!(Mxic::Pa.frame(&[0; 3], &[0; 51]).is_ok());
        assert!(Mxic::Pa.frame(&[0; 3], &[0; 52]).is_err());
        assert!(Mxic::T1.frame(&[0; 3], &[0; 53]).is_ok());
    }

    #[test]
    fn sub_frames() {
        let r = reply(Mxic::Pa, &[0x21, 1, 1, 77]);
        assert_eq!(hex(&r[..16]), "020e504908000000000004002101014d");
        let subs = Mxic::Pa.parse(&r).unwrap();
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].data, [0x21, 1, 1, 77]);
        assert_eq!((subs[0].kind, subs[0].len, subs[0].left), (8, 4, 0));
        // Two sub-frames in one report.
        let mut two = vec![2, 28];
        for d in [[0x18u8, 1, 1, 1], [0x19, 1, 1, 9]] {
            two.extend_from_slice(b"PI\x08\x00\x00\x00\x00\x00\x04\x00");
            two.extend_from_slice(&d);
        }
        two.resize(64, 0);
        let subs = Mxic::Pa.parse(&two).unwrap();
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[1].data, [0x19, 1, 1, 9]);
        // Another report id, or a length past the report.
        assert!(Mxic::Pa.parse(&reply(Mxic::T1, &[1])).is_none());
        let mut bad = r.clone();
        bad[1] = 63;
        assert!(Mxic::Pa.parse(&bad).is_none());
        // A sub-frame longer than the report's length: its data would
        // run into the padding, so it is no sub-frame.
        let mut cut = vec![2, 0x0d, b'P', b'I', 8, 0, 0, 0, 0, 0, 4, 0, 0x18, 1, 1];
        cut.resize(64, 0);
        assert!(Mxic::Pa.parse(&cut).unwrap().is_empty());
        // The length bounds the sub-frames: one past it is not read.
        let mut short = two.clone();
        short[1] = 14;
        assert_eq!(Mxic::Pa.parse(&short).unwrap().len(), 1);
        // Not a "PI" sub-frame: nothing.
        let mut other = r.clone();
        other[3] = b'X';
        assert!(Mxic::Pa.parse(&other).unwrap().is_empty());

        // T1: the length byte at [2]; a long sub-frame continues.
        let r = reply(Mxic::T1, &[0x02, 1, 24, 1, 2]);
        assert_eq!(hex(&r[..18]), "01000f504908000000000005000201180102");
        let mut long = vec![1, 0, 64 - 3];
        long.extend_from_slice(b"PI\x08\x00\x00\x00\x00\x00");
        long.extend_from_slice(&60u16.to_le_bytes());
        long.extend((0..51).map(|i| i as u8));
        let subs = Mxic::T1.parse(&long).unwrap();
        assert_eq!((subs[0].data.len(), subs[0].left), (51, 9));
        let mut next = vec![1, 0, 9];
        next.extend(51..60u8);
        next.resize(64, 0);
        assert_eq!(
            Mxic::T1.continuation(&next, 9).unwrap(),
            (51..60).collect::<Vec<u8>>()
        );
        assert!(Mxic::T1.continuation(&next, 8).is_none());
    }

    #[test]
    fn a_read_sets_remote_mode_first_and_checks_the_status() {
        let hs = Headset::new(Mxic::Pa);
        hs.value(0x21, &[77]);
        let mut s = session(0x0555, hs.hid());
        // The exception to the write-after-read rule: the entry is
        // untested and nothing was read, and remote mode goes out anyway.
        assert!(!s.is_verified());
        let v = audio_op::get(&Mxic::Pa, &mut s, cmd::BATTERY_GET).unwrap();
        assert_eq!(v, [77]);
        assert!(hs.remote());
        assert_eq!(hs.commands(), ["e1 01", "21 00 00"]);
        // Exact frames: remote mode, its status; the read, its status
        // and the reply.
        let frames = hs.hid().frames();
        let lines: Vec<String> = frames
            .iter()
            .map(|f| format!("{:?} {:?} {}", f.dir, f.via, hex(&f.bytes[..16])))
            .collect();
        assert_eq!(
            lines,
            [
                "Out Report 028007000050410e0002e10100000000",
                "In Control 024f0000000000000000000000000000",
                "Out Report 02800800005041080003210000000000",
                "In Control 024f0000000000000000000000000000",
                "In Report 020e504908000000000004002101014d",
            ]
        );
        assert!(frames.iter().all(|f| f.bytes.len() == 64));
        // The input queue is flushed before each write.
        assert_eq!(hs.hid().flushes(), 2);
    }

    #[test]
    fn busy_sends_again_and_gives_up_after_three() {
        let hs = Headset::new(Mxic::Pa);
        hs.value(0x21, &[50]);
        let mut s = session(0x0555, hs.hid());
        // Remote mode is refused twice, then taken; the read goes through.
        hs.busy(2);
        assert_eq!(
            audio_op::get_byte(&Mxic::Pa, &mut s, cmd::BATTERY_GET).unwrap(),
            50
        );
        assert_eq!(hs.commands(), ["e1 01", "e1 01", "e1 01", "21 00 00"]);
        // Always busy: three rounds of three writes of remote mode, and
        // the read is not sent.
        hs.busy(100);
        let e = audio_op::get(&Mxic::Pa, &mut s, cmd::BATTERY_GET).unwrap_err();
        assert!(
            matches!(&e, Error::Io(e) if e.kind() == io::ErrorKind::TimedOut),
            "{e}"
        );
        assert_eq!(hs.commands().len(), 9);
        assert!(e.to_string().contains("did not take command e1 01"), "{e}");
    }

    #[test]
    fn no_reply_sends_again_then_times_out() {
        let hs = Headset::new(Mxic::Pa);
        hs.silence(0x2a);
        let mut s = session(0x0555, hs.hid());
        let e = audio_op::get(&Mxic::Pa, &mut s, cmd::CHARGING_GET).unwrap_err();
        assert!(
            e.to_string().contains("no answer to command 2a 00 00"),
            "{e}"
        );
        assert_eq!(hs.commands(), ["e1 01", "2a 00 00", "2a 00 00", "2a 00 00"]);
    }

    #[test]
    fn other_reports_are_skipped() {
        // An event report and another command's reply come first.
        let hid = FakeHid::new();
        hid.respond(|via, buf| {
            if via != Via::Report {
                return Vec::new();
            }
            let mut ok = vec![0u8; 64];
            ok[0] = 2;
            ok[1] = b'O';
            let mut out = vec![Answer::GetInput(ok)];
            if buf[10] == 0x18 {
                out.push(Answer::Input(vec![2, 0x55, 1]));
                out.push(Answer::Input(reply(Mxic::Pa, &[0x21, 1, 1, 9])));
                out.push(Answer::Input(reply(Mxic::Pa, &[0x18, 1, 1, 1])));
            }
            out
        });
        let mut s = session(0x0555, hid.clone());
        assert_eq!(
            audio_op::get_byte(&Mxic::Pa, &mut s, cmd::SIDETONE_GET).unwrap(),
            1
        );
        let reads = hid
            .frames()
            .iter()
            .filter(|f| f.dir == Dir::In && f.via == Via::Report)
            .count();
        assert_eq!(reads, 3);
    }

    #[test]
    fn the_anc_and_level_write_waits_for_a_two_byte_reply() {
        let hs = Headset::new(Mxic::Pa);
        let mut s = session(0x0555, hs.hid());
        audio_op::set(&Mxic::Pa, &mut s, cmd::ANC_LEVEL_SET, &[1, 4]).unwrap();
        assert_eq!(hs.commands(), ["e1 01", "92 00 02 01 04"]);
        assert_eq!(hs.get(0x12).unwrap(), [1, 4]);
        let answer = hs
            .hid()
            .frames()
            .into_iter()
            .rfind(|f| f.dir == Dir::In && f.via == Via::Report)
            .unwrap();
        assert_eq!(hex(&answer.bytes[..15]), "020f50490800000000000500920102");
        // The ANC write (one byte) keeps its one-byte reply.
        audio_op::set(&Mxic::Pa, &mut s, cmd::ANC_SET, &[0]).unwrap();
        assert_eq!(hs.commands(), ["e1 01", "92 00 01 00"]);
    }

    #[test]
    fn the_lighting_effect_read_takes_any_length() {
        // Synapse waits for [40 01 ff]; the effect's bytes follow.
        let hid = FakeHid::new();
        hid.respond(|via, buf| {
            if via != Via::Report {
                return Vec::new();
            }
            let mut ok = vec![0u8; 64];
            ok[0] = 2;
            ok[1] = b'O';
            let mut out = vec![Answer::GetInput(ok)];
            if buf[10] == 0x40 {
                out.push(Answer::Input(reply(
                    Mxic::Pa,
                    &[0x40, 1, 0xff, 1, 0x00, 0xff, 0x00],
                )));
            }
            out
        });
        let mut s = session(0x0555, hid.clone());
        let v = audio_op::get(&Mxic::Pa, &mut s, cmd::CHROMA_EFFECT_GET).unwrap();
        assert_eq!(v, [1, 0x00, 0xff, 0x00]);
        let sent: Vec<String> = hid
            .frames()
            .iter()
            .filter(|f| f.dir == Dir::Out)
            .map(|f| hex(&f.bytes[..13]))
            .collect();
        assert_eq!(sent.last().unwrap(), "02800800005041080003400000");
    }

    #[test]
    fn t1_has_no_status_check() {
        let hs = Headset::new(Mxic::T1);
        hs.value(0x18, &[1]);
        let mut s = session(0x0539, hs.hid());
        assert!(matches!(
            s.info().transport,
            TransportSpec::Hid {
                channel: HidChannel::AudioOp {
                    framing: OpFraming::MxicT1,
                    ..
                },
                ..
            }
        ));
        assert_eq!(
            audio_op::get_byte(&Mxic::T1, &mut s, cmd::SIDETONE_GET).unwrap(),
            1
        );
        assert_eq!(hs.commands(), ["e1 01", "18 00 00"]);
        let lines: Vec<String> = hs
            .hid()
            .frames()
            .iter()
            .map(|f| format!("{:?} {:?} {}", f.dir, f.via, hex(&f.bytes[..14])))
            .collect();
        assert_eq!(
            lines,
            [
                "Out Report 01800750410e0802e10100000000",
                "Out Report 0180085041080803180000000000",
                "In Report 01000e5049080000000000040018",
            ]
        );
    }

    #[test]
    fn t1_long_replies_continue() {
        // A read whose 60 bytes of data (header included) take the first
        // report's 51 and 9 of the next.
        let long = audio_op::Cmd::get(0x70, 57, "test");
        let hid = FakeHid::new();
        hid.respond(|via, buf| {
            if via != Via::Report || buf[8] != 0x70 {
                return Vec::new();
            }
            let mut data = vec![0x70, 1, 57];
            data.extend(1..=57u8);
            let mut first = vec![1, 0, 61];
            first.extend_from_slice(b"PI\x08\x00\x00\x00\x00\x00");
            first.extend_from_slice(&(data.len() as u16).to_le_bytes());
            first.extend_from_slice(&data[..51]);
            let mut next = vec![1, 0, 9];
            next.extend_from_slice(&data[51..]);
            next.resize(64, 0);
            vec![Answer::Input(first), Answer::Input(next)]
        });
        let mut s = session(0x053b, hid);
        let v = audio_op::get(&Mxic::T1, &mut s, long).unwrap();
        assert_eq!(v, (1..=57).collect::<Vec<u8>>());
    }

    #[test]
    fn read_only_sessions_never_set_remote_mode() {
        let hs = Headset::new(Mxic::Pa);
        hs.value(0x18, &[0]);
        let mut s = session(0x0555, hs.hid());
        s.set_read_only(true);
        // A read needs remote mode, which is a write: refused, nothing sent.
        match audio_op::get_byte(&Mxic::Pa, &mut s, cmd::SIDETONE_GET) {
            Err(Error::ReadOnly(m)) => assert!(m.contains("Set Remote Mode"), "{m}"),
            r => panic!("{r:?}"),
        }
        assert!(matches!(
            audio_op::set(&Mxic::Pa, &mut s, cmd::SIDETONE_SET, &[1]),
            Err(Error::ReadOnly(_))
        ));
        assert!(hs.commands().is_empty());
        assert_eq!(hs.get(0x18), Some(vec![0]));
        // The same read in a session that may write sets remote mode first.
        s.set_read_only(false);
        assert_eq!(
            audio_op::get_byte(&Mxic::Pa, &mut s, cmd::SIDETONE_GET).unwrap(),
            0
        );
        assert_eq!(hs.commands(), ["e1 01", "18 00 00"]);
    }
}
