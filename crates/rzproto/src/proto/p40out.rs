//! Routed audio output framing of the audio opcode set
//! ([`super::audio_op`]): the Kraken V4 and V4 Pro, Kraken Kitty V3 Pro,
//! Barracuda X Chroma, BlackShark V2 HyperSpeed and BlackShark V3 / V3
//! Pro (docs/protocol.md section 4.2), wired and through their dongles.
//!
//! A command goes out in output report 2 of 64 bytes, report id first,
//! with a header shaped like that of the 64-byte class/id reports:
//!
//! ```text
//! [0] 02 report id  [1] 00 status  [2] tid  [3..6] 0
//! [6] size          [7] class      [8] id   [9] route
//! [10..] payload    [62] XOR of 0..=61       [63] 0
//! ```
//!
//! - In the "general" mode, which carries the opcode set, class and id
//!   are 0, the payload is the command (`[op, dir, len, args...]`) and
//!   the size is its length plus one (the route byte).
//! - The route is 0x80 for a command the dongle forwards to the headset,
//!   0 on the cable and for the dongle's own commands (wireless status,
//!   dongle firmware and LED, none of which rzproto sends). It comes from
//!   the catalog entry. Synapse keeps the route (on the BlackShark V3) in a
//!   flag that its dongle commands leave cleared, so after one of those
//!   it sends 0x80 on the cable too; we keep the entry's.
//! - The transaction id is 0x60 (the 64-byte class/id report device type
//!   for a headset with speaker and mic, 3 << 5) on most models. The BlackShark
//!   V2 HyperSpeed adds a counter: Synapse's transaction counter counts
//!   1..=31, so its ids are 0x61..=0x7f. The catalog writes that as
//!   `Rolling { or: 0x60, wrap: 32 }`; here a rolling id counts
//!   `1..wrap`, never 0, as Synapse does.
//! - The checksum covers the report id, unlike in the 64-byte class/id reports.
//!
//! The answer is input report 2 of 64 bytes with the same header: the
//! status at `[1]` (2 OK; anything else makes Synapse send the command
//! again, three writes at most), the transaction id echoed at `[2]`, and
//! the reply's `[op, 1]` at `[10..12]`. Synapse does not check the reply's
//! length byte or checksum; the value is the `len` bytes after the
//! reply's header, `len` being the one Synapse expects. We do the same:
//! the length byte is not enforced, because Synapse ignores it and no
//! capture shows what real firmware puts there, so a device that works
//! with Synapse could declare less than it sends. What does not depend
//! on that byte is checked: the report is a whole 64-byte input report
//! 2, its status is OK, it echoes the transaction id and `[op, 1]`, and
//! the value stops before the checksum (a value that would run past it
//! comes out short and fails the read). Other reports
//! (events, another command's answer) are skipped; the BlackShark V2
//! HyperSpeed stops reading at an answer to another command and writes again, the
//! later models keep reading, as we do.
//!
//! The Kraken V4 Pro has four more modes, all on the
//! same report but the last:
//!
//! - class and id: a 90-byte report command (`00/84` device mode, `0f/10`
//!   lighting control) at `[7..9]`, its arguments at `[10]`, size
//!   `args + 1`; the answer echoes class and id.
//! - haptics: class `16`, id `5f`, size 37, a 36-byte payload at `[10]`
//!   whose last byte (`[45]`) is `(256 - sum) & 0xff` of `[10..36]`
//!   (bytes 10..36: 26 of the 36, copied as is), and
//!   no XOR. The answer's `[10]` echoes the payload's first byte and its
//!   `[11]` is 1 when it worked.
//! - OLED settings: class `17` at `[7]`, the command from `[8]` with no
//!   route, the size the arguments' length, no checksum; the answer's
//!   `[8]` echoes the command's first byte, its data from `[9]`.
//! - OLED images: report 10, the command from `[1]`, no header and no
//!   checksum; the answer is report 10 with the command's first byte at
//!   `[1]`, the status at `[2]` and the data from `[3]`.
//!
//! The Kraken V4 Pro also waits 10 ms after a command before it sends
//! the next; this framing does that for every class.
//!
//! The Kraken V4 and the Barracuda X Chroma send their lighting frames
//! (`0f/03`) without a checksum. Lighting is not in this file.
//!
//! From Synapse's code, not checked on hardware.

use std::cell::{Cell, RefCell};
use std::io;
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::audio_op::{Framing, Request};
use super::p25::Status;
use super::FamilyChannel;
use crate::catalog::{DeviceInfo, HidChannel, OpFraming, TidPolicy, Timing, TransportSpec};
use crate::io::Shape;
use crate::session::{ReplyAs, SendAs, Session, Verdict};
use crate::{Error, Result};

/// Output report 2 of 64 bytes, answered with input report 2. From Synapse's code, not checked on hardware.
pub(crate) const CHANNEL: FamilyChannel = FamilyChannel {
    name: "routed audio output reports",
    shape: Shape::output_input(64, 64),
    probe: None,
};

/// Every report, report id included.
pub const REPORT_LEN: usize = 64;
/// The report of every mode but OLED images.
pub const REPORT_ID: u8 = 2;
/// The Kraken V4 Pro's OLED image report.
pub const OLED_IMAGE_REPORT_ID: u8 = 10;
/// The transaction id: the 64-byte class/id report device type
/// of a headset with speaker and mic (3) in the top three bits.
pub const TID_BASE: u8 = 0x60;
/// The route of a command the dongle forwards to the headset.
pub const ROUTE_HEADSET: u8 = 0x80;
/// The status of an answer that worked.
pub const STATUS_OK: u8 = 2;
/// The status of a command that failed.
pub const STATUS_FAILED: u8 = 3;
/// Where the payload starts.
pub const PAYLOAD_AT: usize = 10;
/// Where the checksum goes.
pub const CRC_AT: usize = REPORT_LEN - 2;
/// The haptics mode's class and id.
pub const HAPTICS_CLASS: u8 = 0x16;
pub const HAPTICS_ID: u8 = 0x5f;
/// The haptics payload, its checksum (the last byte) included.
pub const HAPTICS_LEN: usize = 36;
/// The OLED settings mode's class.
pub const OLED_CLASS: u8 = 0x17;
/// Writes of one command at most, as Synapse.
const ATTEMPTS: usize = 3;
/// The Kraken V4 Pro's least time between two commands.
const GAP: Duration = Duration::from_millis(10);

/// What a report carries: the Kraken V4 Pro's modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A command of the audio opcode set: what every class sends.
    General,
    /// A 90-byte report command, class and id.
    ClassId { class: u8, id: u8 },
    /// Class 16, id 5f, with its own checksum.
    Haptics,
    /// Class 17, the command after it.
    OledSettings,
    /// Report 10, the command after the report id.
    OledImage,
}

impl Mode {
    /// The report id.
    pub fn report_id(self) -> u8 {
        match self {
            Mode::OledImage => OLED_IMAGE_REPORT_ID,
            _ => REPORT_ID,
        }
    }

    /// Where the command (head and arguments) starts.
    fn command_at(self) -> usize {
        match self {
            Mode::General | Mode::ClassId { .. } | Mode::Haptics => PAYLOAD_AT,
            Mode::OledSettings => 8,
            Mode::OledImage => 1,
        }
    }

    /// The most bytes a report carries of a command.
    pub fn max_command(self) -> usize {
        match self {
            Mode::General | Mode::ClassId { .. } => CRC_AT - PAYLOAD_AT,
            // The last payload byte is the checksum.
            Mode::Haptics => HAPTICS_LEN - 1,
            Mode::OledSettings | Mode::OledImage => REPORT_LEN - 1 - self.command_at(),
        }
    }

    /// The report that carries `head` and `args` with transaction id
    /// `tid` and route `route`. In the class-and-id mode `head` is empty:
    /// the mode names the command.
    pub fn frame(self, tid: u8, route: u8, head: &[u8], args: &[u8]) -> Result<[u8; REPORT_LEN]> {
        let n = head.len() + args.len();
        if n > self.max_command() {
            return Err(Error::InvalidArgument(format!(
                "a command of {n} bytes does not fit a report ({} at most)",
                self.max_command()
            )));
        }
        let mut f = [0u8; REPORT_LEN];
        f[0] = self.report_id();
        let at = self.command_at();
        f[at..at + head.len()].copy_from_slice(head);
        f[at + head.len()..at + n].copy_from_slice(args);
        if self == Mode::OledImage {
            return Ok(f);
        }
        f[2] = tid;
        match self {
            Mode::General | Mode::ClassId { .. } => {
                f[6] = (n + 1) as u8;
                if let Mode::ClassId { class, id } = self {
                    f[7] = class;
                    f[8] = id;
                }
                f[9] = route;
                f[CRC_AT] = xor(&f[..CRC_AT]);
            }
            Mode::Haptics => {
                f[6] = (HAPTICS_LEN + 1) as u8;
                f[7] = HAPTICS_CLASS;
                f[8] = HAPTICS_ID;
                f[9] = route;
                f[PAYLOAD_AT + HAPTICS_LEN - 1] = haptics_sum(&f[PAYLOAD_AT..HAPTICS_LEN]);
            }
            Mode::OledSettings => {
                f[6] = args.len() as u8;
                f[7] = OLED_CLASS;
            }
            Mode::OledImage => unreachable!("returned above"),
        }
        Ok(f)
    }

    /// Whether `r` answers a request of this mode with id `tid` and head
    /// `head` (the expected reply's start, or the class and id).
    fn answers(self, r: &[u8], tid: u8, head: &[u8]) -> bool {
        if r.len() != REPORT_LEN || r[0] != self.report_id() {
            return false;
        }
        if self == Mode::OledImage {
            return head.first() == Some(&r[1]);
        }
        if r[2] != tid {
            return false;
        }
        match self {
            // Synapse compares the opcode and the dir, not the length.
            Mode::General => head.len() >= 2 && r[PAYLOAD_AT..PAYLOAD_AT + 2] == head[..2],
            Mode::ClassId { class, id } => (r[7], r[8]) == (class, id),
            Mode::Haptics => head.first() == Some(&r[PAYLOAD_AT]),
            Mode::OledSettings => head.first() == Some(&r[8]),
            Mode::OledImage => unreachable!("returned above"),
        }
    }

    /// The answer's status byte.
    fn status(self, r: &[u8]) -> u8 {
        match self {
            Mode::OledImage => r[2],
            // Haptics worked only when the payload's second byte says so.
            Mode::Haptics if r[PAYLOAD_AT + 1] != 1 => STATUS_FAILED,
            _ => r[1],
        }
    }

    /// The answer's data, as Synapse slices it for each mode.
    fn data(self, r: &[u8], head: &[u8]) -> Vec<u8> {
        match self {
            // The `len` bytes Synapse expects after `[op, 1, len]`. The
            // reply's own length byte is not read (see the module
            // documentation).
            Mode::General => {
                let start = PAYLOAD_AT + head.len();
                let len = head.get(2).map_or(0, |&l| usize::from(l));
                r[start.min(CRC_AT)..(start + len).min(CRC_AT)].to_vec()
            }
            // Synapse's getters read the arguments' room at different
            // places (the device mode at [10], lighting control at [12]):
            // all of it.
            Mode::ClassId { .. } => r[PAYLOAD_AT..CRC_AT].to_vec(),
            Mode::Haptics => r[PAYLOAD_AT..HAPTICS_LEN].to_vec(),
            Mode::OledSettings => r[9..].to_vec(),
            Mode::OledImage => {
                let len = head.get(2).map_or(REPORT_LEN, |&l| usize::from(l));
                r[3..(3 + len).min(REPORT_LEN)].to_vec()
            }
        }
    }
}

/// XOR of `b`.
fn xor(b: &[u8]) -> u8 {
    b.iter().fold(0, |a, x| a ^ x)
}

/// `(256 - sum) & 0xff`.
fn haptics_sum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_sub(x))
}

// ---- the channel -------------------------------------------------------------------

/// An entry's routed audio output channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    /// [`ROUTE_HEADSET`] through a dongle, 0 on the cable.
    pub route: u8,
    /// `None`: [`TID_BASE`].
    pub tid: Option<TidPolicy>,
    pub timing: Timing,
}

impl Channel {
    /// The entry's channel, when it talks this framing.
    pub fn of(info: &DeviceInfo) -> Option<Channel> {
        match info.transport {
            TransportSpec::Hid {
                channel:
                    HidChannel::AudioOp {
                        framing: OpFraming::P40Out,
                        route,
                        tid,
                        timing,
                    },
                ..
            } => Some(Channel {
                route: route.unwrap_or(0),
                tid,
                timing,
            }),
            _ => None,
        }
    }
}

thread_local! {
    /// The rolling transaction id's counter. Synapse keeps one per
    /// device; the device only echoes the id, so one per thread does the
    /// same job.
    static COUNTER: Cell<u8> = const { Cell::new(0) };
    /// When the last command was done, for [`GAP`].
    static LAST: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

/// The next transaction id. A rolling id counts `1..wrap` (1..=255 for
/// `wrap` 0), as Synapse's transaction counter does.
fn next_tid(policy: Option<TidPolicy>) -> u8 {
    match policy {
        None => TID_BASE,
        Some(TidPolicy::Fixed(t)) => t,
        Some(TidPolicy::Rolling { or, wrap }) => COUNTER.with(|c| {
            let span = if wrap < 2 { 255 } else { u16::from(wrap) - 1 };
            let n = (u16::from(c.get()) % span + 1) as u8;
            c.set(n);
            or | n
        }),
        Some(TidPolicy::PerGroup(_, default)) => next_tid(Some(*default)),
    }
}

/// Starts the counter over, so tests see the same ids every run.
#[cfg(test)]
pub(crate) fn reset_tids() {
    COUNTER.with(|c| c.set(0));
    LAST.with(|l| *l.borrow_mut() = None);
}

/// Waits until [`GAP`] has passed since the last command.
fn keep_gap() {
    let since = LAST.with(|l| l.borrow().map(|t| t.elapsed()));
    if let Some(since) = since {
        if since < GAP {
            sleep(GAP - since);
        }
    }
}

/// Sends a command in `mode` and returns its answer's data (see
/// [`Mode`]). `expect` is what the answer starts with: the opcode set's
/// `[op, 1, len]` in the general mode, the command's first byte in the
/// haptics and OLED modes (with its length third for OLED images);
/// ignored in the class-and-id mode. `None` sends without waiting, and
/// returns nothing. `read` marks a request that only reads.
///
/// Three writes at most: when no answer comes, or one with a status
/// other than OK, the command is written again. No answer is an
/// [`io::ErrorKind::TimedOut`] error, a status other than OK after the
/// last write an [`io::ErrorKind::Other`] one.
pub(crate) fn exchange(
    s: &mut Session,
    mode: Mode,
    head: &[u8],
    args: &[u8],
    expect: Option<&[u8]>,
    read: bool,
) -> Result<Vec<u8>> {
    let Some(ch) = Channel::of(s.info()) else {
        return Err(Error::Unsupported(format!(
            "{} does not talk the routed audio output reports",
            s.info().name
        )));
    };
    if s.is_read_only() && !read {
        return Err(Error::ReadOnly(describe(head, args)));
    }
    let tid = next_tid(ch.tid);
    let frame = mode.frame(tid, ch.route, head, args)?;
    keep_gap();
    let r = send(s, &ch, mode, &frame, tid, expect, read);
    LAST.with(|l| *l.borrow_mut() = Some(Instant::now()));
    r.map_err(|e| match e {
        Error::Io(e) => Error::Io(io::Error::new(
            e.kind(),
            format!("{e} ({})", describe(head, args)),
        )),
        e => e,
    })
}

/// The writes and reads of one command.
fn send(
    s: &mut Session,
    ch: &Channel,
    mode: Mode,
    frame: &[u8],
    tid: u8,
    expect: Option<&[u8]>,
    read: bool,
) -> Result<Vec<u8>> {
    let mut port = s.port();
    let Some(expect) = expect else {
        port.send(SendAs::Output, frame, read)?;
        return Ok(Vec::new());
    };
    let req = crate::session::Request {
        bytes: frame,
        send: SendAs::Output,
        reply: ReplyAs::Input,
        read,
        timing: ch.timing,
    };
    let mut last = None;
    for _ in 0..ATTEMPTS {
        let r = match port.request(&req, |r| {
            Ok(if mode.answers(r, tid, expect) {
                Verdict::Take
            } else {
                Verdict::Skip
            })
        }) {
            Ok(r) => r,
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut => {
                last = Some(Error::Io(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "no answer",
                )));
                continue;
            }
            Err(e) => return Err(e),
        };
        let status = mode.status(&r);
        if status == STATUS_OK {
            return Ok(mode.data(&r, expect));
        }
        last = Some(Error::Io(io::Error::other(format!(
            "the device answered {}",
            Status::from(status)
        ))));
    }
    Err(last.expect("three writes were made"))
}

/// `command 21 00 00`, for messages.
fn describe(head: &[u8], args: &[u8]) -> String {
    let mut s = String::from("command");
    for b in head.iter().chain(args).take(8) {
        s.push_str(&format!(" {b:02x}"));
    }
    s
}

/// The framing of the opcode set: the general mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct P40Out;

impl Framing for P40Out {
    fn name(&self) -> &'static str {
        "routed audio output reports"
    }

    fn exchange(&self, s: &mut Session, req: &Request<'_>) -> Result<Vec<u8>> {
        exchange(s, Mode::General, req.head, req.args, req.expect, req.read)
    }
}

/// A headset of this framing on a fake collection, for tests (here and
/// in rzctl).
#[cfg(any(test, feature = "fake"))]
pub mod fake {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::{xor, CRC_AT, PAYLOAD_AT, REPORT_ID, REPORT_LEN, STATUS_OK};
    use crate::io::fake::{Answer, FakeHid};
    use crate::session::Via;

    #[derive(Default)]
    struct State {
        /// The value each read answers with, by opcode.
        values: HashMap<u8, Vec<u8>>,
        /// Opcodes that get no answer.
        silent: Vec<u8>,
        /// The status of the next answers, by opcode, and how many.
        status: HashMap<u8, (u8, u32)>,
        /// Every command received, as `"21 00 00"`.
        commands: Vec<String>,
        /// Commands whose checksum was wrong.
        bad: u32,
    }

    /// A headset that answers each general-mode read with the value set
    /// for its opcode, and stores each write's arguments as the value of
    /// its read (the opcode without bit 7; `e9` is `55`'s write). Answers
    /// echo the transaction id and the route.
    #[derive(Clone)]
    pub struct Headset {
        hid: FakeHid,
        state: Arc<Mutex<State>>,
    }

    impl Default for Headset {
        fn default() -> Self {
            Headset::new()
        }
    }

    impl Headset {
        pub fn new() -> Headset {
            let hid = FakeHid::new();
            let state = Arc::new(Mutex::new(State::default()));
            let st = state.clone();
            hid.respond(move |via, buf| {
                if via != Via::Report {
                    return Vec::new();
                }
                respond(&mut st.lock().unwrap(), buf)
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

        /// The command `op` gets no answer.
        pub fn silence(&self, op: u8) {
            self.state.lock().unwrap().silent.push(op);
        }

        /// The next `n` answers to `op` have status `status`.
        pub fn status(&self, op: u8, status: u8, n: u32) {
            self.state.lock().unwrap().status.insert(op, (status, n));
        }

        /// Every command received since the last call, `"21 00 00"`.
        pub fn commands(&self) -> Vec<String> {
            std::mem::take(&mut self.state.lock().unwrap().commands)
        }

        /// How many commands came with a wrong checksum.
        pub fn bad_checksums(&self) -> u32 {
            self.state.lock().unwrap().bad
        }
    }

    fn respond(st: &mut State, buf: &[u8]) -> Vec<Answer> {
        if buf.len() != REPORT_LEN || buf[0] != REPORT_ID || (buf[7], buf[8]) != (0, 0) {
            return Vec::new();
        }
        if buf[CRC_AT] != xor(&buf[..CRC_AT]) {
            st.bad += 1;
            return Vec::new();
        }
        let n = usize::from(buf[6]).saturating_sub(1);
        let cmd = &buf[PAYLOAD_AT..PAYLOAD_AT + n];
        st.commands.push(
            cmd.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
        if cmd.len() < 3 {
            return Vec::new();
        }
        let op = cmd[0];
        if st.silent.contains(&op) {
            return Vec::new();
        }
        let mut status = STATUS_OK;
        if let Some((s, left)) = st.status.get_mut(&op) {
            if *left > 0 {
                *left -= 1;
                status = *s;
            }
        }
        let data = if op & 0x80 != 0 && cmd[1] == 0 && cmd.len() > 3 {
            // A write: keep it as its read's value (unless it failed);
            // answer with one byte (two for the ANC and level write).
            let get = if op == 0xe9 { 0x55 } else { op & 0x7f };
            if status == STATUS_OK {
                st.values.insert(get, cmd[3..].to_vec());
            }
            if op == 0x92 && cmd[2] == 2 {
                vec![op, 1, 2, 0, 0]
            } else {
                vec![op, 1, 1, 0]
            }
        } else {
            let Some(val) = st.values.get(&op) else {
                return Vec::new();
            };
            let mut d = vec![op, 1, val.len() as u8];
            d.extend_from_slice(val);
            d
        };
        vec![Answer::Input(reply(buf, status, &data))]
    }

    /// The answer to request `req`: its header with `status`, `data` as
    /// the payload.
    pub fn reply(req: &[u8], status: u8, data: &[u8]) -> Vec<u8> {
        let mut r = req[..PAYLOAD_AT].to_vec();
        r[1] = status;
        r[6] = (data.len() + 1) as u8;
        r.extend_from_slice(data);
        r.resize(REPORT_LEN, 0);
        r[CRC_AT] = xor(&r[..CRC_AT]);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{reply, Headset};
    use super::*;
    use crate::cap::audio::{self, Level, Setting, Switch};
    use crate::cap::{power, Readings};
    use crate::catalog::{by_pid, AudioMask, Span};
    use crate::io::fake::{Answer, FakeHid};
    use crate::proto::audio_op::{self, cmd};
    use crate::session::{Dir, Via};

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// The catalog entry `pid` with no waiting.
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
        reset_tids();
        let info = fast(pid);
        Session::with_io(info, info.link, Box::new(hid)).unwrap()
    }

    /// The reports written, as hex, `n` bytes of each.
    fn written(hid: &FakeHid, n: usize) -> Vec<String> {
        hid.frames()
            .iter()
            .filter(|f| f.dir == Dir::Out)
            .map(|f| hex(&f.bytes[..n]))
            .collect()
    }

    #[test]
    fn general_frames() {
        // Battery through the dongle: tid 0x60, size 4, route 0x80.
        let f = Mode::General
            .frame(0x60, ROUTE_HEADSET, &[0x21, 0, 0], &[])
            .unwrap();
        assert_eq!(hex(&f[..13]), "02006000000004000080210000");
        assert!(f[13..CRC_AT].iter().all(|&b| b == 0));
        // XOR of 0..=61, the report id included.
        assert_eq!(f[CRC_AT], 0x02 ^ 0x60 ^ 0x04 ^ 0x80 ^ 0x21);
        assert_eq!(f[63], 0);
        // A sidetone level write on the cable.
        let f = Mode::General.frame(0x61, 0, &[0x99, 0, 1], &[9]).unwrap();
        assert_eq!(hex(&f[..14]), "0200610000000500000099000109");
        assert_eq!(f[CRC_AT], 0x02 ^ 0x61 ^ 0x05 ^ 0x99 ^ 0x01 ^ 0x09);
        // 52 bytes fit, 53 do not.
        assert!(Mode::General.frame(0x60, 0, &[0; 3], &[0; 49]).is_ok());
        assert!(Mode::General.frame(0x60, 0, &[0; 3], &[0; 50]).is_err());
    }

    #[test]
    fn the_other_modes_frames() {
        // Class and id: the device mode read, 00/84.
        let m = Mode::ClassId {
            class: 0x00,
            id: 0x84,
        };
        let f = m.frame(0x60, 0, &[], &[]).unwrap();
        assert_eq!(hex(&f[..10]), "02006000000001008400");
        assert_eq!(f[CRC_AT], 0x02 ^ 0x60 ^ 0x01 ^ 0x84);
        // Lighting control write, 0f/10 [1], through the dongle.
        let m = Mode::ClassId {
            class: 0x0f,
            id: 0x10,
        };
        let f = m.frame(0x60, ROUTE_HEADSET, &[], &[1]).unwrap();
        assert_eq!(hex(&f[..11]), "020060000000020f108001");
        // Haptics: size 37, 16/5f, the sum of [10..36] at [45], no XOR.
        let f = Mode::Haptics
            .frame(0x60, ROUTE_HEADSET, &[0x8a, 0x01], &[1, 5])
            .unwrap();
        assert_eq!(hex(&f[..14]), "02006000000025165f808a010105");
        let sum: u32 = f[10..36].iter().map(|&b| u32::from(b)).sum();
        assert_eq!(f[45], ((256 - sum % 256) & 0xff) as u8);
        assert_eq!(f[45], 0u8.wrapping_sub(0x8a + 1 + 1 + 5));
        assert_eq!(f[CRC_AT], 0);
        assert!(Mode::Haptics.frame(0, 0, &[0; 35], &[]).is_ok());
        assert!(Mode::Haptics.frame(0, 0, &[0; 36], &[]).is_err());
        // OLED settings: size = arguments, class 17, the command at [8].
        let f = Mode::OledSettings
            .frame(0x60, ROUTE_HEADSET, &[0x05, 0x00], &[0x40])
            .unwrap();
        assert_eq!(hex(&f[..11]), "0200600000000117050040");
        assert_eq!((f[CRC_AT], f[63]), (0, 0));
        // OLED images: report 10, the command right after the id.
        let f = Mode::OledImage
            .frame(0x60, ROUTE_HEADSET, &[0x03, 0x00, 0x04], &[1, 2, 3, 4])
            .unwrap();
        assert_eq!(hex(&f[..9]), "0a0300040102030400");
        assert!(f[8..].iter().all(|&b| b == 0));
        assert!(Mode::OledImage.frame(0, 0, &[0; 62], &[]).is_ok());
        assert!(Mode::OledImage.frame(0, 0, &[0; 63], &[]).is_err());
    }

    #[test]
    fn answers_and_their_data() {
        let req = Mode::General
            .frame(0x60, ROUTE_HEADSET, &[0x02, 0, 0], &[])
            .unwrap();
        let r = reply(&req, STATUS_OK, &[0x02, 1, 4, 1, 2, 3, 4, 5]);
        assert_eq!(hex(&r[..18]), "020260000000090000800201040102030405");
        let expect = [0x02, 1, 4];
        assert!(Mode::General.answers(&r, 0x60, &expect));
        // Only the length Synapse expects, whatever the answer says.
        assert_eq!(Mode::General.data(&r, &expect), [1, 2, 3, 4]);
        // The length byte is not compared; the opcode, dir and tid are.
        assert!(Mode::General.answers(&r, 0x60, &[0x02, 1, 9]));
        assert!(!Mode::General.answers(&r, 0x61, &expect));
        assert!(!Mode::General.answers(&r, 0x60, &[0x03, 1, 4]));
        assert!(!Mode::General.answers(&r, 0x60, &[0x02, 0, 4]));
        assert!(!Mode::General.answers(&r[..63], 0x60, &expect));
        let mut other = r.clone();
        other[0] = 1;
        assert!(!Mode::General.answers(&other, 0x60, &expect));
        // The reply's length byte is not read, as Synapse does not.
        let short = reply(&req, STATUS_OK, &[0x02, 1, 0, 7, 8, 9]);
        assert_eq!(Mode::General.data(&short, &expect), [7, 8, 9, 0]);
        // A value past the report's room stops before the checksum.
        assert_eq!(Mode::General.data(&r, &[0x02, 1, 0xff]).len(), 49);
        // Class and id: echoed at [7..9]; the arguments' room.
        let m = Mode::ClassId {
            class: 0x00,
            id: 0x84,
        };
        let req = m.frame(0x60, 0, &[], &[]).unwrap();
        let mut r = req.to_vec();
        r[1] = STATUS_OK;
        r[10] = 3;
        assert!(m.answers(&r, 0x60, &[]));
        assert_eq!(m.data(&r, &[])[0], 3);
        assert_eq!(m.data(&r, &[]).len(), CRC_AT - PAYLOAD_AT);
        // Haptics: OK only with 1 at [11].
        let req = Mode::Haptics.frame(0x60, 0, &[0x8b], &[]).unwrap();
        let mut r = req.to_vec();
        r[1] = STATUS_OK;
        assert!(Mode::Haptics.answers(&r, 0x60, &[0x8b]));
        assert_ne!(Mode::Haptics.status(&r), STATUS_OK);
        r[11] = 1;
        assert_eq!(Mode::Haptics.status(&r), STATUS_OK);
        // OLED images: the command echoed at [1], the status at [2].
        let mut r = vec![0u8; 64];
        r[0] = OLED_IMAGE_REPORT_ID;
        r[1] = 0x03;
        r[2] = STATUS_OK;
        r[3] = 9;
        assert!(Mode::OledImage.answers(&r, 0, &[0x03, 0, 1]));
        assert_eq!(Mode::OledImage.status(&r), STATUS_OK);
        assert_eq!(Mode::OledImage.data(&r, &[0x03, 0, 1]), [9]);
    }

    #[test]
    fn transaction_ids() {
        reset_tids();
        let hs = Some(TidPolicy::Rolling { or: 0x60, wrap: 32 });
        let ids: Vec<u8> = (0..33).map(|_| next_tid(hs)).collect();
        assert_eq!(ids[0], 0x61);
        assert_eq!(ids[30], 0x7f);
        assert_eq!(ids[31], 0x61);
        assert_eq!(next_tid(Some(TidPolicy::Fixed(0x60))), 0x60);
        assert_eq!(next_tid(None), TID_BASE);
    }

    #[test]
    fn a_read_through_the_dongle() {
        // Kraken V4's dongle: tid 0x60, route 0x80.
        let hs = Headset::new();
        hs.value(0x21, &[77]);
        let mut s = session(0x056c, hs.hid());
        let v = audio_op::get(&P40Out, &mut s, cmd::BATTERY_GET).unwrap();
        assert_eq!(v, [77]);
        assert_eq!(hs.commands(), ["21 00 00"]);
        let lines: Vec<String> = hs
            .hid()
            .frames()
            .iter()
            .map(|f| format!("{:?} {:?} {}", f.dir, f.via, hex(&f.bytes[..14])))
            .collect();
        assert_eq!(
            lines,
            [
                "Out Report 0200600000000400008021000000",
                "In Report 020260000000050000802101014d",
            ]
        );
        let out = &hs.hid().frames()[0].bytes;
        assert_eq!(out.len(), 64);
        assert_eq!(out[CRC_AT], 0x02 ^ 0x60 ^ 0x04 ^ 0x80 ^ 0x21);
        assert_eq!(hs.bad_checksums(), 0);
        assert_eq!(hs.hid().flushes(), 1);
    }

    #[test]
    fn the_blackshark_v2_hyperspeed_counts_its_ids() {
        // The cable: route 0, ids 0x61, 0x62...
        let hs = Headset::new();
        hs.value(0x18, &[1]);
        hs.value(0x19, &[4]);
        let mut s = session(0x056e, hs.hid());
        assert_eq!(
            audio_op::get_byte(&P40Out, &mut s, cmd::SIDETONE_GET).unwrap(),
            1
        );
        assert_eq!(
            audio_op::get_byte(&P40Out, &mut s, cmd::SIDETONE_LEVEL_GET).unwrap(),
            4
        );
        assert_eq!(
            written(&hs.hid(), 13),
            ["02006100000004000000180000", "02006200000004000000190000"]
        );
    }

    #[test]
    fn other_reports_are_skipped() {
        // An event, an answer with another tid and another command's
        // answer come first.
        let hid = FakeHid::new();
        hid.respond(|via, buf| {
            if via != Via::Report || buf[10] != 0x18 {
                return Vec::new();
            }
            let mut event = vec![0u8; 64];
            event[0] = 2;
            event[10] = 0x55;
            let mut stale = buf.to_vec();
            stale[2] = 0x7f;
            vec![
                Answer::Input(event),
                Answer::Input(reply(&stale, STATUS_OK, &[0x18, 1, 1, 0])),
                Answer::Input(reply(buf, STATUS_OK, &[0x21, 1, 1, 9])),
                Answer::Input(reply(buf, STATUS_OK, &[0x18, 1, 1, 1])),
            ]
        });
        let mut s = session(0x0567, hid.clone());
        assert_eq!(
            audio_op::get_byte(&P40Out, &mut s, cmd::SIDETONE_GET).unwrap(),
            1
        );
        let reads = hid
            .frames()
            .iter()
            .filter(|f| f.dir == Dir::In && f.via == Via::Report)
            .count();
        assert_eq!(reads, 4);
    }

    #[test]
    fn a_status_other_than_ok_writes_again() {
        let hs = Headset::new();
        hs.value(0x13, &[7]);
        let mut s = session(0x0567, hs.hid());
        // Busy, then failed, then OK: three writes.
        hs.status(0x13, 1, 1);
        assert_eq!(
            audio_op::get_byte(&P40Out, &mut s, cmd::EQ_PRESET_GET).unwrap(),
            7
        );
        hs.status(0x13, 3, 1);
        assert_eq!(
            audio_op::get_byte(&P40Out, &mut s, cmd::EQ_PRESET_GET).unwrap(),
            7
        );
        assert_eq!(hs.commands().len(), 4);
        // Not supported, three times: an error naming the status.
        hs.status(0x13, 5, 3);
        let e = audio_op::get(&P40Out, &mut s, cmd::EQ_PRESET_GET).unwrap_err();
        assert!(
            e.to_string().contains("not supported (command 13 00 00)"),
            "{e}"
        );
        assert_eq!(hs.commands().len(), 3);
    }

    #[test]
    fn no_answer_writes_again_then_times_out() {
        let hs = Headset::new();
        hs.silence(0x2a);
        let mut s = session(0x0567, hs.hid());
        let e = audio_op::get(&P40Out, &mut s, cmd::CHARGING_GET).unwrap_err();
        assert!(
            matches!(&e, Error::Io(e) if e.kind() == io::ErrorKind::TimedOut),
            "{e}"
        );
        assert!(e.to_string().contains("command 2a 00 00"), "{e}");
        assert_eq!(hs.commands(), ["2a 00 00", "2a 00 00", "2a 00 00"]);
    }

    #[test]
    fn read_only_sessions_send_reads_only() {
        let hs = Headset::new();
        hs.value(0x18, &[0]);
        let mut s = session(0x0567, hs.hid());
        s.set_read_only(true);
        assert_eq!(
            audio_op::get_byte(&P40Out, &mut s, cmd::SIDETONE_GET).unwrap(),
            0
        );
        assert!(matches!(
            audio_op::set(&P40Out, &mut s, cmd::SIDETONE_SET, &[1]),
            Err(Error::ReadOnly(_))
        ));
        assert_eq!(hs.commands(), ["18 00 00"]);
    }

    #[test]
    fn class_and_id_commands() {
        // The Kraken V4 Pro's device mode, 00/84, on the cable.
        let hid = FakeHid::new();
        hid.respond(|via, buf| {
            if via != Via::Report || (buf[7], buf[8]) != (0x00, 0x84) {
                return Vec::new();
            }
            let mut r = buf.to_vec();
            r[1] = STATUS_OK;
            r[10] = 3;
            vec![Answer::Input(r)]
        });
        let mut s = session(0x0567, hid.clone());
        let m = Mode::ClassId {
            class: 0x00,
            id: 0x84,
        };
        let d = exchange(&mut s, m, &[], &[], Some(&[]), true).unwrap();
        assert_eq!(d[0], 3);
        assert_eq!(written(&hid, 11), ["0200600000000100840000"]);
        // A write sent without waiting is refused in read-only sessions.
        s.set_read_only(true);
        let set = Mode::ClassId {
            class: 0x00,
            id: 0x04,
        };
        assert!(matches!(
            exchange(&mut s, set, &[], &[3], None, false),
            Err(Error::ReadOnly(_))
        ));
        s.set_read_only(false);
        assert!(exchange(&mut s, set, &[], &[3], None, false)
            .unwrap()
            .is_empty());
        assert_eq!(written(&hid, 11).len(), 2);
    }

    #[test]
    fn other_entries_are_refused() {
        let hid = FakeHid::new();
        let info = by_pid(0x0555).unwrap();
        let mut s = Session::with_io(info, info.link, Box::new(hid.clone())).unwrap();
        assert!(matches!(
            audio_op::get(&P40Out, &mut s, cmd::BATTERY_GET),
            Err(Error::Unsupported(_))
        ));
        assert!(hid.frames().is_empty());
    }

    // ---- the audio capability over this framing ---------------------------------

    /// Every entry of the framing has its audio settings and battery.
    #[test]
    fn every_entry_has_its_settings() {
        let mut n = 0;
        for info in crate::catalog::all() {
            if Channel::of(info).is_none() {
                continue;
            }
            n += 1;
            let ops = info
                .caps
                .iter()
                .find_map(|c| match *c {
                    crate::catalog::Cap::Audio { ops, .. } => Some(ops),
                    _ => None,
                })
                .unwrap();
            let list = audio::settings(info);
            assert!(!list.is_empty(), "{}", info.name);
            assert_eq!(
                list.contains(&Setting::Switch(Switch::Sidetone)),
                ops.contains(AudioMask::SIDETONE),
                "{}",
                info.name
            );
            assert_eq!(
                list.contains(&Setting::EqBands),
                ops.contains(AudioMask::CUSTOM_EQ),
                "{}",
                info.name
            );
            assert_eq!(
                list.contains(&Setting::AutoOff),
                ops.contains(AudioMask::AUTO_OFF),
                "{}",
                info.name
            );
        }
        assert!(n >= 20, "{n} entries");
        // Kraken V4 Pro: sidetone, EQ presets and bands.
        let k = by_pid(0x0567).unwrap();
        assert_eq!(
            audio::settings(k),
            [
                Setting::EqPreset,
                Setting::EqBands,
                Setting::Switch(Switch::Sidetone),
                Setting::Level(Level::Sidetone),
            ]
        );
        assert_eq!(
            audio::level_range(k, Level::Sidetone),
            Some(Span::new(0, 15))
        );
        // BlackShark V3 Pro: sidetone and auto off (ANC and voice prompts
        // are not encoded on this family yet).
        assert_eq!(
            audio::settings(by_pid(0x0577).unwrap()),
            [
                Setting::Switch(Switch::Sidetone),
                Setting::Level(Level::Sidetone),
                Setting::AutoOff,
            ]
        );
        // Kraken Kitty V3 Pro: sidetone.
        assert_eq!(
            audio::settings(by_pid(0x0588).unwrap()),
            [
                Setting::Switch(Switch::Sidetone),
                Setting::Level(Level::Sidetone)
            ]
        );
    }

    #[test]
    fn the_reply_length_byte_is_not_enforced() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        // The sidetone read answers "on"; after `cut` its reply declares
        // no value byte but still carries it. Synapse ignores that byte,
        // and so do we: it reads as "on". Writes are answered and
        // ignored.
        let cut = Arc::new(AtomicBool::new(false));
        let hid = FakeHid::new();
        let c = cut.clone();
        hid.respond(move |via, buf| {
            if via != Via::Report {
                return Vec::new();
            }
            let data: &[u8] = match buf[PAYLOAD_AT] {
                0x18 if c.load(Ordering::SeqCst) => &[0x18, 1, 0, 1],
                0x18 => &[0x18, 1, 1, 1],
                0x98 => &[0x98, 1, 1, 0],
                _ => return Vec::new(),
            };
            vec![Answer::Input(reply(buf, STATUS_OK, data))]
        });
        let mut s = session(0x0574, hid);
        cut.store(true, Ordering::SeqCst);
        assert!(audio::switch(&mut s, Switch::Sidetone).unwrap());
        cut.store(false, Ordering::SeqCst);
        assert!(audio::switch(&mut s, Switch::Sidetone).unwrap());
        // The write is ignored; the read-back still says "on".
        assert!(matches!(
            audio::set_switch(&mut s, Switch::Sidetone, false),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn settings_read_and_write_with_exact_frames() {
        // Barracuda X Chroma (its dongle is its primary PID).
        let hs = Headset::new();
        hs.value(0x13, &[0]);
        hs.value(0x15, &[0, 1, 2, 0xff, 0xfa, 6, 0, 0, 0, 3]);
        hs.value(0x18, &[0]);
        hs.value(0x19, &[7]);
        let mut s = session(0x0574, hs.hid());
        // Untested: no write before a read.
        assert!(matches!(
            audio::set_level(&mut s, Level::Sidetone, 9),
            Err(Error::NotRead(_))
        ));
        assert!(hs.commands().is_empty());
        assert_eq!(audio::level(&mut s, Level::Sidetone).unwrap(), 7);
        assert!(!audio::switch(&mut s, Switch::Sidetone).unwrap());
        assert_eq!(audio::show(&mut s, Setting::EqPreset).unwrap(), "default");
        assert_eq!(
            audio::eq_bands(&mut s).unwrap(),
            [0, 1, 2, -1, -6, 6, 0, 0, 0, 3]
        );
        hs.commands();
        hs.hid().clear_log();

        audio::set_level(&mut s, Level::Sidetone, 12).unwrap();
        audio::set_switch(&mut s, Switch::Sidetone, true).unwrap();
        audio::set_eq_preset(&mut s, 0x08).unwrap();
        audio::set_eq_bands(&mut s, &[-6, -5, 0, 0, 0, 0, 0, 0, 5, 6]).unwrap();
        // Each write is read back.
        assert_eq!(
            hs.commands(),
            [
                "99 00 01 0c",
                "19 00 00",
                "98 00 01 01",
                "18 00 00",
                "93 00 01 08",
                "13 00 00",
                "95 00 0a fa fb 00 00 00 00 00 00 05 06",
                "15 00 00"
            ]
        );
        // The level write's exact report: dongle route, tid 0x60.
        let w = &hs.hid().frames()[0].bytes;
        assert_eq!(hex(&w[..14]), "020060000000050000809900010c");
        assert_eq!(w[CRC_AT], 0x02 ^ 0x60 ^ 0x05 ^ 0x80 ^ 0x99 ^ 0x01 ^ 0x0c);
        // The bands write: 13 bytes of command, size 14.
        let w = &hs.hid().frames()[12].bytes;
        assert_eq!(
            hex(&w[..23]),
            "0200600000000e00008095000afafb0000000000000506"
        );
        assert_eq!(hs.bad_checksums(), 0);
        // The device's own steps and the entry's presets.
        assert!(matches!(
            audio::set_level(&mut s, Level::Sidetone, 16),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            audio::set_eq_preset(&mut s, 3),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            audio::level(&mut s, Level::Volume),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn auto_off_on_the_blackshark_v3() {
        let hs = Headset::new();
        hs.value(0x2c, &[30]);
        let mut s = session(0x0579, hs.hid());
        assert_eq!(
            audio::auto_off(&mut s).unwrap(),
            audio::AutoOff {
                on: true,
                minutes: 30
            }
        );
        audio::set_auto_off(
            &mut s,
            audio::AutoOff {
                on: false,
                minutes: 30,
            },
        )
        .unwrap();
        assert_eq!(hs.commands(), ["2c 00 00", "ac 00 01 00", "2c 00 00"]);
        // On the cable: route 0.
        assert!(written(&hs.hid(), 13).iter().all(|f| &f[18..20] == "00"));
    }

    #[test]
    fn battery_and_charging() {
        let hs = Headset::new();
        hs.value(0x21, &[64]);
        hs.value(0x2a, &[1]);
        let mut s = session(0x0588, hs.hid());
        assert_eq!(
            power::battery(&mut s).unwrap(),
            power::Battery {
                percent: 64,
                charging: true
            }
        );
        assert_eq!(hs.commands(), ["21 00 00", "2a 00 00"]);
        hs.value(0x2a, &[2]);
        assert!(!power::battery(&mut s).unwrap().charging);
    }

    #[test]
    fn dump_reads_everything_without_writing() {
        let hs = Headset::new();
        hs.value(0x21, &[80]);
        hs.value(0x2a, &[0]);
        hs.value(0x13, &[255]);
        hs.value(0x15, &[0; 10]);
        hs.value(0x18, &[1]);
        hs.value(0x19, &[15]);
        let mut s = session(0x056b, hs.hid());
        s.set_read_only(true);
        let mut out = Readings::default();
        for cap in s.info().caps {
            crate::cap::dump(&mut s, cap, &mut out);
        }
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| match &r.value {
                Ok(v) => format!("{}: {v}", r.name),
                Err(e) => format!("{}: ? ({e})", r.name),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "battery: 80 %",
                "EQ preset: custom",
                "EQ bands: 0 0 0 0 0 0 0 0 0 0",
                "sidetone: on",
                "sidetone level: 15",
            ]
        );
        assert!(hs.commands().iter().all(|c| c.ends_with("00 00")));
        assert!(out.items.iter().all(|r| !r.frames.is_empty()));
    }
}
