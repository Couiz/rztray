//! The Hanbo AIO cooler's 64-byte reports (docs/protocol.md, section 4.8).
//!
//! A request is an output report, report id 0 and 64 bytes: the command,
//! `1`, and up to 62 bytes of payload, zero padded. Its answer is an input
//! report: the command plus one, `2`, and the answer's data. There is no
//! checksum and no transaction id: the echoed command tells the answer
//! from other input reports (the cooler also sends hardware events, which
//! are skipped). Most writes answer with a status in the first data byte,
//! 1 meaning done. The LED writes get no answer: Synapse writes them and
//! does not wait.
//!
//! Requests go through the session's [`Port`]: the input queue is flushed
//! before each request and input reports are read only while one waits,
//! so nothing reads in the background.
//!
//! Layouts: docs/protocol.md section 4.8, from Synapse's
//! code. Nothing here was checked on hardware: neither the descriptor's
//! report lengths (Synapse names 65 bytes with the id; whether Windows
//! wants 65 or 66 is open) nor the usage page.

use std::io;

use super::FamilyChannel;
use crate::catalog::Timing;
use crate::io::Shape;
use crate::session::{Port, ReplyAs, Request, SendAs, Session, Verdict};
use crate::{Error, Result};

/// Output reports of 65 bytes (report id and 64), answered with input
/// reports. From Synapse's code, not checked on
/// hardware: whether Windows wants 65 or 66 bytes is open.
pub(crate) const CHANNEL: FamilyChannel = FamilyChannel {
    name: "Hanbo AIO 64-byte reports",
    shape: Shape::output_input(REPORT_LEN as u16 + 1, REPORT_LEN as u16 + 1),
    probe: None,
};

/// Every report's id, 0.
pub const REPORT_ID: u8 = 0;
/// A report's length after its id.
pub const REPORT_LEN: usize = 64;
/// A request's payload, after the command and its `1`.
pub const PAYLOAD_LEN: usize = REPORT_LEN - 2;
/// The marker after the command in a request.
pub const REQUEST: u8 = 1;
/// The marker after the command in an answer.
pub const ANSWER: u8 = 2;
/// The status of a write that was done.
pub const DONE: u8 = 1;

/// How long an answer may take: the cable's timing, which the manifest
/// does not raise (it names no waits for the cooler).
pub const TIMING: Timing = Timing::WIRED;

/// The commands. An answer echoes its
/// command plus one.
pub mod cmd {
    /// Device id (15 ASCII bytes), edition, mode, firmware and hardware
    /// versions.
    pub const INFO: u8 = 0x01;
    /// Writes the device id: a factory command, never sent.
    pub const SET_ID: u8 = 0x03;
    /// The firmware version of the pump controller's maker.
    pub const MAKER_FIRMWARE: u8 = 0x07;
    /// The pump controller's versions.
    pub const PUMP_INFO: u8 = 0x10;
    /// Pump: connected, set and actual mode, liquid temperature, speed,
    /// set and actual duty.
    pub const PUMP_STATE: u8 = 0x12;
    /// Pump mode and duty: `[mode, duty]`.
    pub const PUMP_SET: u8 = 0x14;
    pub const PUMP_CURVE_GET: u8 = 0x16;
    pub const PUMP_CURVE_SET: u8 = 0x18;
    /// Fans: count, detected, set and actual mode, speed, set and actual
    /// duty.
    pub const FAN_STATE: u8 = 0x20;
    /// Fan mode and duty: `[mode, duty]`.
    pub const FAN_SET: u8 = 0x22;
    pub const FAN_CURVE_GET: u8 = 0x24;
    pub const FAN_CURVE_SET: u8 = 0x26;
    /// Fan power `[on]`.
    pub const FAN_POWER: u8 = 0x28;
    /// Pump-cap LEDs: `[mode, 0, 0, direction, colours, 0, GRB...]`; no
    /// answer.
    pub const PUMP_LEDS: u8 = 0x32;
    pub const PUMP_LEDS_GET: u8 = 0x34;
    /// Fan LEDs: `[mode, 0, 0, direction, colours, strip, GRB...]`; no
    /// answer.
    pub const FAN_LEDS: u8 = 0x40;
    pub const FAN_LEDS_GET: u8 = 0x42;
    /// Pump cap and fans in sync `[on]`.
    pub const SYNC: u8 = 0x50;
    /// LED brightness `[target, value]`, answered with both values.
    pub const BRIGHTNESS_SET: u8 = 0x70;
    pub const BRIGHTNESS_GET: u8 = 0x72;
    /// Host-driven LED frames `[target, on]`.
    pub const CUSTOM_SET: u8 = 0x80;
    pub const CUSTOM_GET: u8 = 0x82;
    /// Error bits.
    pub const ERRORS: u8 = 0xa0;
    pub const FACTORY_RESET: u8 = 0xb0;
    /// The host's CPU and GPU temperatures, for the curves keyed to them.
    pub const HOST_TEMPERATURE: u8 = 0xc0;
    pub const PUMP_HOST_CURVE_GET: u8 = 0xc2;
    pub const PUMP_HOST_CURVE_SET: u8 = 0xc4;
    pub const FAN_HOST_CURVE_GET: u8 = 0xc6;
    pub const FAN_HOST_CURVE_SET: u8 = 0xc8;
}

/// Whether a command only reads. Unknown commands count as writes, so a
/// read-only session never sends them.
pub fn is_read(c: u8) -> bool {
    use cmd::*;
    matches!(
        c,
        INFO | MAKER_FIRMWARE
            | PUMP_INFO
            | PUMP_STATE
            | PUMP_CURVE_GET
            | FAN_STATE
            | FAN_CURVE_GET
            | PUMP_LEDS_GET
            | FAN_LEDS_GET
            | BRIGHTNESS_GET
            | CUSTOM_GET
            | ERRORS
            | PUMP_HOST_CURVE_GET
            | FAN_HOST_CURVE_GET
    )
}

/// Whether the cooler answers a command. Synapse waits for an answer to
/// every command but the LED writes.
pub fn answers(c: u8) -> bool {
    !matches!(c, cmd::PUMP_LEDS | cmd::FAN_LEDS)
}

/// The output report of a request: id, command, `1`, the payload, zeros.
pub fn request(c: u8, payload: &[u8]) -> Result<Vec<u8>> {
    if payload.len() > PAYLOAD_LEN {
        return Err(Error::InvalidArgument(format!(
            "an AIO command carries at most {PAYLOAD_LEN} bytes, not {}",
            payload.len()
        )));
    }
    let mut r = vec![0u8; REPORT_LEN + 1];
    r[0] = REPORT_ID;
    r[1] = c;
    r[2] = REQUEST;
    r[3..3 + payload.len()].copy_from_slice(payload);
    Ok(r)
}

/// Whether an input report (id first) answers command `c`.
pub fn is_answer(c: u8, report: &[u8]) -> bool {
    matches!(report, [REPORT_ID, a, ANSWER, ..] if *a == c.wrapping_add(1))
}

/// An answer: the 64 bytes after the report id, the way Synapse indexes
/// them. Byte 0 is the command plus one, byte 1 is `2`, the data starts at
/// byte 2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The 64 bytes, a short report padded with zeros.
    bytes: Vec<u8>,
    /// How many of them the report carried.
    len: usize,
}

impl Answer {
    /// The answer in an input report (id first). A short report is padded
    /// with zeros to 64 bytes, but [`Answer::need`] knows how long it was:
    /// decoders check it before they read the padding as data.
    pub fn from_report(report: &[u8]) -> Answer {
        let mut bytes = report.get(1..).unwrap_or_default().to_vec();
        let len = bytes.len().min(REPORT_LEN);
        bytes.resize(REPORT_LEN, 0);
        Answer { bytes, len }
    }

    /// How many bytes the report carried after its id.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the report carried nothing after its id.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The answer, if the report carried bytes `0..n` (Synapse's
    /// numbering, so the data a decoder reads up to byte `n - 1`); else an
    /// error, since the padding is not the device's data.
    pub fn need(self, n: usize) -> Result<Answer> {
        if self.len < n {
            return Err(Error::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "the AIO's answer to command {:02x} is {} bytes long, not {n}",
                    self.command(),
                    self.len
                ),
            )));
        }
        Ok(self)
    }

    /// The command it answers.
    pub fn command(&self) -> u8 {
        self.bytes[0].wrapping_sub(1)
    }

    /// Byte `i`, in Synapse's numbering (data from 2).
    pub fn at(&self, i: usize) -> u8 {
        self.bytes.get(i).copied().unwrap_or(0)
    }

    /// A big-endian value at `i` and `i + 1`.
    pub fn be16(&self, i: usize) -> u16 {
        u16::from_be_bytes([self.at(i), self.at(i + 1)])
    }

    /// Bytes `range`, in Synapse's numbering.
    pub fn bytes(&self, range: std::ops::Range<usize>) -> &[u8] {
        &self.bytes[range.start.min(REPORT_LEN)..range.end.min(REPORT_LEN)]
    }

    /// The status of a write (byte 2).
    pub fn status(&self) -> u8 {
        self.at(2)
    }

    /// Fails unless the status says done.
    pub fn done(self) -> Result<Answer> {
        let a = self.need(3)?;
        if a.status() != DONE {
            return Err(refused(a.command(), a.status()));
        }
        Ok(a)
    }
}

/// A write the cooler refused.
fn refused(c: u8, status: u8) -> Error {
    Error::Io(io::Error::other(format!(
        "the AIO refused command {c:02x} (status {status:02x})"
    )))
}

/// Sends command `c` with `payload` through `port` and waits for its
/// answer, or only sends it when the cooler does not answer it
/// ([`answers`]; `None` then). Read-only ports send only reads.
pub(crate) fn exchange(port: &mut Port<'_>, c: u8, payload: &[u8]) -> Result<Option<Answer>> {
    let bytes = request(c, payload)?;
    let reply = if answers(c) {
        ReplyAs::Input
    } else {
        ReplyAs::None
    };
    let r = port.request(
        &Request {
            bytes: &bytes,
            send: SendAs::Output,
            reply,
            read: is_read(c),
            timing: TIMING,
        },
        |r| {
            Ok(if is_answer(c, r) {
                Verdict::Take
            } else {
                Verdict::Skip
            })
        },
    )?;
    Ok(answers(c).then(|| Answer::from_report(&r)))
}

/// A command the cooler answers, over the session's channel.
pub(crate) fn query(s: &mut Session, c: u8, payload: &[u8]) -> Result<Answer> {
    match exchange(&mut s.port(), c, payload)? {
        Some(a) => Ok(a),
        None => Err(Error::InvalidArgument(format!(
            "AIO command {c:02x} has no answer"
        ))),
    }
}

/// A write the cooler answers with a status, which must say done.
pub(crate) fn command(s: &mut Session, c: u8, payload: &[u8]) -> Result<Answer> {
    query(s, c, payload)?.done()
}

/// A write the cooler does not answer.
pub(crate) fn send(s: &mut Session, c: u8, payload: &[u8]) -> Result<()> {
    exchange(&mut s.port(), c, payload)?;
    Ok(())
}

/// A simulated cooler for tests (feature `fake`; always on in rzproto's
/// own tests), over [`FakeHid`](crate::io::fake::FakeHid).
#[cfg(any(test, feature = "fake"))]
pub mod fake {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, MutexGuard};

    use super::{cmd, ANSWER, DONE, REPORT_ID, REPORT_LEN};
    use crate::catalog::{self, DeviceInfo, Link};
    use crate::io::fake::{Answer, FakeHid};
    use crate::io::FeatureIo;
    use crate::session::{Session, Via};

    struct State {
        /// The data of each read's answer (from byte 2).
        data: HashMap<u8, Vec<u8>>,
        /// Commands answered with this status instead of done.
        refuse: HashMap<u8, u8>,
        /// Whether writes change what the reads answer.
        keep: bool,
        /// Commands whose answers are cut to this many bytes (id first).
        cut: HashMap<u8, usize>,
    }

    /// A cooler that answers its reads from its state and changes the
    /// state on writes, as the firmware would: the pump and fan modes,
    /// the LEDs, brightness and host frames. Its first state: pump on
    /// normal at 50 %, 2 412 rpm, 31.5 °C; two fans on quiet at 20 %,
    /// 840 rpm; static green LEDs; brightness 80 and 60; no host frames,
    /// no errors. Clones share one cooler.
    #[derive(Clone)]
    pub struct FakeAio {
        pub hid: FakeHid,
        state: Arc<Mutex<State>>,
    }

    impl Default for FakeAio {
        fn default() -> Self {
            FakeAio::new()
        }
    }

    fn led_data(mode: u8, colours: usize) -> Vec<u8> {
        // [mode, 0, 0, direction, colours, strip, GRB...]
        let mut d = vec![mode, 0, 0, 0, 1, 0];
        for _ in 0..colours {
            d.extend_from_slice(&[0xff, 0x00, 0x00]);
        }
        d
    }

    impl FakeAio {
        pub fn new() -> FakeAio {
            let mut data = HashMap::new();
            let mut info = vec![0u8; 62];
            info[..15].copy_from_slice(b"XX0000A00000004");
            info[24] = 0x80; // edition 0x0080, little-endian at 26
            info[26] = 1; // application mode
            info[27] = 1; // firmware 1.2.3
            info[28] = 0x23;
            info[30] = 2; // hardware 2.0.1
            info[31] = 0x01;
            data.insert(cmd::INFO, info);
            // connected, set normal, actual normal, 31.5 °C, 2412 rpm, 50 %, 49 %
            data.insert(cmd::PUMP_STATE, vec![1, 2, 2, 31, 5, 0x09, 0x6c, 50, 49]);
            // two fans, detected, set quiet, actual quiet, 840 rpm, 20 %, 21 %
            data.insert(cmd::FAN_STATE, vec![2, 1, 1, 1, 0x03, 0x48, 20, 21]);
            data.insert(cmd::ERRORS, vec![0]);
            data.insert(cmd::BRIGHTNESS_GET, vec![80, 60]);
            data.insert(cmd::CUSTOM_GET, vec![0, 0]);
            data.insert(cmd::PUMP_LEDS_GET, led_data(4, 16));
            data.insert(cmd::FAN_LEDS_GET, led_data(4, 18));
            let state = Arc::new(Mutex::new(State {
                data,
                refuse: HashMap::new(),
                keep: true,
                cut: HashMap::new(),
            }));
            let hid = FakeHid::new();
            let st = state.clone();
            hid.respond(move |via, b| {
                let mut s = st.lock().unwrap_or_else(|e| e.into_inner());
                let mut answers = respond(&mut s, via, b);
                if let Some(&n) = b.get(1).and_then(|c| s.cut.get(c)) {
                    for a in &mut answers {
                        if let Answer::Input(r) = a {
                            r.truncate(n);
                        }
                    }
                }
                answers
            });
            FakeAio { hid, state }
        }

        fn s(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(|e| e.into_inner())
        }

        /// Sets the data a read answers with (from byte 2).
        pub fn set(&self, c: u8, data: &[u8]) {
            self.s().data.insert(c, data.to_vec());
        }

        /// The data a read answers with now.
        pub fn get(&self, c: u8) -> Vec<u8> {
            self.s().data.get(&c).cloned().unwrap_or_default()
        }

        /// Answers command `c` with this status instead of done.
        pub fn refuse(&self, c: u8, status: u8) {
            self.s().refuse.insert(c, status);
        }

        /// Cuts the answers to command `c` to `len` bytes, report id
        /// first: a truncated report.
        pub fn cut(&self, c: u8, len: usize) {
            self.s().cut.insert(c, len);
        }

        /// Whether writes change the state (a cooler that ignores them
        /// when off).
        pub fn keep_writes(&self, on: bool) {
            self.s().keep = on;
        }

        /// The commands sent, with their payloads (zeros trimmed).
        pub fn sent(&self) -> Vec<(u8, Vec<u8>)> {
            self.hid
                .sent()
                .into_iter()
                .filter(|(via, _)| *via == Via::Report)
                .map(|(_, b)| {
                    let p = &b[3..];
                    let n = p.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
                    (b[1], p[..n].to_vec())
                })
                .collect()
        }

        /// The commands sent, as `14 0232` (command, payload).
        pub fn sent_lines(&self) -> Vec<String> {
            self.sent()
                .into_iter()
                .map(|(c, p)| {
                    let hex: String = p.iter().map(|x| format!("{x:02x}")).collect();
                    format!("{c:02x} {hex}").trim_end().to_string()
                })
                .collect()
        }

        pub fn clear_log(&self) {
            self.hid.clear_log();
        }

        /// A session over this cooler as the catalog's Hanbo AIO.
        pub fn session(&self) -> Session {
            Session::with_io(
                hanbo(),
                Link::Wired,
                Box::new(self.hid.clone()) as Box<dyn FeatureIo>,
            )
            .expect("the Hanbo AIO opens")
        }
    }

    /// The catalog's Hanbo AIO.
    pub fn hanbo() -> &'static DeviceInfo {
        catalog::by_pid(0x0f35).expect("the Hanbo AIO is in the catalog")
    }

    fn answer(c: u8, data: &[u8]) -> Vec<Answer> {
        let mut r = vec![0u8; REPORT_LEN + 1];
        r[0] = REPORT_ID;
        r[1] = c.wrapping_add(1);
        r[2] = ANSWER;
        let n = data.len().min(REPORT_LEN - 2);
        r[3..3 + n].copy_from_slice(&data[..n]);
        vec![Answer::Input(r)]
    }

    fn respond(s: &mut State, via: Via, b: &[u8]) -> Vec<Answer> {
        if via != Via::Report || b.len() < 3 || b[0] != REPORT_ID || b[2] != super::REQUEST {
            return Vec::new();
        }
        let (c, p) = (b[1], &b[3..]);
        if let Some(&status) = s.refuse.get(&c) {
            return answer(c, &[status]);
        }
        if super::is_read(c) {
            return match s.data.get(&c) {
                Some(d) => answer(c, d),
                None => Vec::new(),
            };
        }
        let keep = s.keep;
        let mut edit = |at: u8, f: &dyn Fn(&mut Vec<u8>)| {
            if keep {
                if let Some(d) = s.data.get_mut(&at) {
                    f(d);
                }
            }
        };
        match c {
            cmd::PUMP_SET => {
                edit(cmd::PUMP_STATE, &|d| {
                    d[1] = p[0];
                    d[7] = p[1];
                });
                answer(c, &[DONE])
            }
            cmd::FAN_SET => {
                edit(cmd::FAN_STATE, &|d| {
                    d[2] = p[0];
                    d[6] = p[1];
                });
                answer(c, &[DONE])
            }
            cmd::PUMP_LEDS => {
                edit(cmd::PUMP_LEDS_GET, &|d| *d = p[..6 + 3 * 16].to_vec());
                Vec::new()
            }
            cmd::FAN_LEDS => {
                edit(cmd::FAN_LEDS_GET, &|d| *d = p[..6 + 3 * 18].to_vec());
                Vec::new()
            }
            cmd::BRIGHTNESS_SET => {
                edit(cmd::BRIGHTNESS_GET, &|d| d[p[0].min(1) as usize] = p[1]);
                let now = s
                    .data
                    .get(&cmd::BRIGHTNESS_GET)
                    .cloned()
                    .unwrap_or_default();
                answer(c, &now)
            }
            cmd::CUSTOM_SET => {
                edit(cmd::CUSTOM_GET, &|d| d[p[0].min(1) as usize] = p[1]);
                answer(c, &[DONE])
            }
            _ => answer(c, &[DONE]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeAio;
    use super::*;
    use crate::io::fake::{Answer as Input, FakeHid};
    use crate::session::Via;

    #[test]
    fn requests_and_answers() {
        let r = request(0x14, &[2, 50]).unwrap();
        assert_eq!(r.len(), 65);
        assert_eq!(&r[..5], &[0, 0x14, 1, 2, 50]);
        assert!(r[5..].iter().all(|&b| b == 0));
        assert!(request(0x40, &[0; 62]).is_ok());
        assert!(matches!(
            request(0x40, &[0; 63]),
            Err(Error::InvalidArgument(_))
        ));

        assert!(is_answer(0x12, &[0, 0x13, 2, 1]));
        assert!(
            !is_answer(0x12, &[0, 0x13, 1, 1]),
            "a request, not an answer"
        );
        assert!(!is_answer(0x12, &[0, 0x15, 2, 1]));
        assert!(!is_answer(0x12, &[5, 0x13, 2, 1]), "another report id");
        assert!(!is_answer(0x12, &[0, 0x13]));

        let a = Answer::from_report(&[0, 0x13, 2, 1, 2, 3, 31, 5, 0x09, 0x6c]);
        assert_eq!(a.command(), 0x12);
        assert_eq!((a.at(2), a.at(5), a.be16(7)), (1, 31, 2412));
        assert_eq!(a.at(63), 0);
        assert_eq!(a.bytes(2..5), &[1, 2, 3]);
        assert!(a.clone().done().is_ok());
        let no = Answer::from_report(&[0, 0x15, 2, 0]);
        assert!(matches!(no.done(), Err(Error::Io(_))));

        // A short report: the padding is not data.
        let short = Answer::from_report(&[0, 0x73, 2]);
        assert_eq!(short.len(), 2);
        assert!(short.clone().need(2).is_ok());
        match short.clone().need(4) {
            Err(Error::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::InvalidData),
            r => panic!("{r:?}"),
        }
        assert!(matches!(
            Answer::from_report(&[0, 0x15, 2]).done(),
            Err(Error::Io(_))
        ));
        assert_eq!(a.len(), 9);
    }

    #[test]
    fn reads_and_writes_are_marked() {
        for c in [0x01, 0x12, 0x20, 0x34, 0x42, 0x72, 0x82, 0xa0] {
            assert!(is_read(c), "{c:02x}");
        }
        for c in [
            0x03, 0x14, 0x22, 0x28, 0x32, 0x40, 0x70, 0x80, 0xb0, 0xc0, 0x99,
        ] {
            assert!(!is_read(c), "{c:02x}");
        }
        assert!(!answers(cmd::PUMP_LEDS) && !answers(cmd::FAN_LEDS));
        assert!(answers(cmd::PUMP_SET));
    }

    #[test]
    fn exchanges_over_output_and_input_reports() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        // A hardware event before the answer is skipped.
        aio.hid.answer(Input::Input(vec![0, 0xa1, 2, 0x80]));
        let a = query(&mut s, cmd::PUMP_STATE, &[]).unwrap();
        assert_eq!(a.be16(7), 2412);
        let sent = aio.hid.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Via::Report);
        assert_eq!(sent[0].1.len(), 65);
        assert_eq!(&sent[0].1[..3], &[0, 0x12, 1]);
        assert!(aio.hid.flushes() >= 1, "stale reports are dropped first");

        // The LED writes go out without waiting.
        aio.clear_log();
        send(&mut s, cmd::PUMP_LEDS, &[4]).unwrap();
        assert_eq!(aio.hid.queued(), 0);
        assert_eq!(aio.sent_lines(), ["32 04"]);

        // A refused write.
        aio.refuse(cmd::FAN_SET, 3);
        assert!(matches!(
            command(&mut s, cmd::FAN_SET, &[1, 20]),
            Err(Error::Io(_))
        ));
    }

    #[test]
    fn no_answer_times_out() {
        let hid = FakeHid::new();
        let mut s =
            crate::Session::with_io(fake::hanbo(), crate::Link::Wired, Box::new(hid.clone()))
                .unwrap();
        match query(&mut s, cmd::INFO, &[]) {
            Err(Error::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::TimedOut),
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn read_only_sends_only_reads() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        s.set_read_only(true);
        assert!(query(&mut s, cmd::ERRORS, &[]).is_ok());
        assert!(matches!(
            command(&mut s, cmd::PUMP_SET, &[3, 80]),
            Err(Error::ReadOnly(_))
        ));
        assert!(matches!(
            send(&mut s, cmd::PUMP_LEDS, &[0]),
            Err(Error::ReadOnly(_))
        ));
        assert_eq!(aio.sent_lines(), ["a0"]);
    }
}
