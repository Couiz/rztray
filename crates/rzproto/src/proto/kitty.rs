//! The Kitty Bluetooth headsets' framing of the audio opcode set
//! ([`super::audio_op`]): Kraken BT Kitty Edition, the Sanrio and Hello
//! Kitty editions and Kraken Kitty V2 BT (docs/protocol.md section 4.3).
//!
//! The headsets have no USB link. Synapse reaches them over Bluetooth LE
//! GATT:
//!
//! - the service `416d656c-2d52-617a-6572-424c4501f40a` (ASCII
//!   "Amel-RazerBLE") on every PID the catalog has; other headsets of
//!   the class would offer the 16-bit service 0xFD65 instead;
//! - requests are written to the characteristic `416d0000-...`, without
//!   response; answers come as notifications of `416d0001-...`.
//!
//! A request is the command itself, `[op, 0, len, args...]`, in one
//! write: no report id, checksum or transaction id. Its answer is one
//! notification, `[op, 1, len, data...]`. The headset also sends
//! notifications of its own (battery, charging, a lighting change),
//! `[record, 2, len, data...]`; they are not answers and are skipped. A
//! request that gets no answer in time is sent once more, 30 ms later,
//! as Synapse does.
//!
//! The session carries the bytes through its GATT service as output and
//! input reports ([`crate::io::ble::GattReports`]): a write is an output
//! report without report id, a notification an input report. Each
//! request listens from its write until its answer came (or did not),
//! then stops: nothing listens between requests.
//!
//! The commands are the shared set's numbers, with exceptions in this
//! class ([`cmd`]): charging is `29` (not `2a`); auto off is `27`/`a7`
//! (the shared table's do-not-disturb numbers) and holds a step, 0 off
//! and 1..=5 for 5, 15, 30, 45 and 60 minutes; the custom EQ bands are
//! the level plus 5 (0..=10 for -5..=+5); the firmware is four bytes;
//! the edition is `04`; and the lighting effects have their own numbers,
//! with their colours in commands `42`, `43` and `45`.
//!
//! A write's answer carries a status in its first byte: 0 done, 1 not
//! supported, 255 failed. Synapse checks it after the EQ and auto-off
//! writes ([`check`]).
//!
//! From Synapse's code, not checked on hardware.

use std::io;
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::audio_op::{Framing, Request, HEADER_LEN, REPLY};
use crate::catalog::{Guid, Uuid};
use crate::session::{Port, SendAs, Session};
use crate::{Error, Result};

/// The framing, in messages.
pub const NAME: &str = "Kitty audio opcodes";

/// The headsets' GATT service and characteristics.
pub const SERVICE: Uuid = Guid(0x416d656c_2d52_617a_6572_424c4501f40a);
pub const WRITE: Uuid = Guid(0x416d0000_2d52_617a_6572_424c4501f40a);
pub const NOTIFY: Uuid = Guid(0x416d0001_2d52_617a_6572_424c4501f40a);

/// `dir` in a notification the headset sends by itself.
pub const EVENT: u8 = 2;

/// The longest write: a write without response carries at most the
/// default ATT payload. Every command Synapse sends to these headsets
/// fits (the EQ bands, 13 bytes, are the longest).
pub const MAX_WRITE: usize = 20;

/// How long one attempt waits for its answer.
pub const TIMEOUT: Duration = Duration::from_millis(1000);

/// Attempts per request: no answer is tried once more.
pub const ATTEMPTS: u32 = 2;

/// The wait before the second attempt.
pub const RETRY_GAP: Duration = Duration::from_millis(30);

/// Notifications read while waiting for one answer, at most.
const MAX_READS: usize = 16;

/// The commands of this class that differ from the shared set's
/// ([`super::audio_op::cmd`]), or that only it has. The EQ preset
/// (`13`/`93`), the EQ bands (`15`/`95`), the battery (`21`) and the
/// lighting brightness (`41`/`c1`) are the shared set's.
pub mod cmd {
    use super::super::audio_op::{Cmd, ANY_LEN};

    /// ASCII.
    pub const SERIAL_GET: Cmd = Cmd::get(0x00, ANY_LEN, "serial number");
    /// `[major, minor, internal, reserved]`.
    pub const FIRMWARE_GET: Cmd = Cmd::get(0x02, ANY_LEN, "firmware");
    /// `[product type, product model]`.
    pub const PRODUCT_GET: Cmd = Cmd::get(0x03, 2, "product type and model");
    /// The colour edition.
    pub const EDITION_GET: Cmd = Cmd::get(0x04, 1, "edition");
    /// 0 not charging, 1 charging, 2 charging failed.
    pub const CHARGING_GET: Cmd = Cmd::get(0x29, 1, "charging");
    /// A step: 0 off, 1..=5 ([`super::AUTO_OFF_STEPS`]).
    pub const AUTO_OFF_GET: Cmd = Cmd::get(0x27, 1, "auto off read");
    pub const AUTO_OFF_SET: Cmd = Cmd::set(0xa7, 1, "auto off write");
    /// `[effect, ...]` ([`super::effect`]).
    pub const EFFECT_GET: Cmd = Cmd::get(0x40, ANY_LEN, "lighting effect read");
    /// `[effect]`, for the effects without colours (off, spectrum, on).
    pub const EFFECT_SET: Cmd = Cmd::set(0xc0, 1, "lighting effect write");
    /// Two colours, `[r, g, b, r, g, b]`. Writing them shows breathing.
    pub const BREATHING_GET: Cmd = Cmd::get(0x42, 6, "breathing colours read");
    pub const BREATHING_SET: Cmd = Cmd::set(0xc2, 6, "breathing colours write");
    /// `[r, g, b]`. Writing it shows the colour.
    pub const STATIC_GET: Cmd = Cmd::get(0x43, 3, "static colour read");
    pub const STATIC_SET: Cmd = Cmd::set(0xc3, 3, "static colour write");
    /// `[r, g, b]`. Writing it shows the audio meter.
    pub const AUDIO_METER_GET: Cmd = Cmd::get(0x45, 3, "audio meter colour read");
    pub const AUDIO_METER_SET: Cmd = Cmd::set(0xc5, 3, "audio meter colour write");
}

/// The lighting effects' numbers in this class (not the shared set's).
pub mod effect {
    pub const OFF: u8 = 0;
    pub const SPECTRUM: u8 = 1;
    pub const BREATHING: u8 = 2;
    pub const STATIC: u8 = 3;
    pub const AUDIO_METER: u8 = 4;
    /// Frames sent by a program (Synapse's lighting engine, `c4`).
    pub const STREAMING: u8 = 5;
    pub const ON: u8 = 255;
}

/// The auto-off times of steps 1..=5, in minutes.
pub const AUTO_OFF_STEPS: [u16; 5] = [5, 15, 30, 45, 60];

/// The minutes of an auto-off step: 0 off; `None` for a step this crate
/// does not know.
pub fn auto_off_minutes(step: u8) -> Option<u16> {
    match step {
        0 => Some(0),
        1..=5 => Some(AUTO_OFF_STEPS[usize::from(step) - 1]),
        _ => None,
    }
}

/// The step Synapse writes for `minutes` (0 off): up to 10 minutes step
/// 1, up to 20 step 2, up to 40 step 3, up to 50 step 4, else step 5.
pub fn auto_off_step(minutes: u16) -> u8 {
    match minutes {
        0 => 0,
        1..=10 => 1,
        11..=20 => 2,
        21..=40 => 3,
        41..=50 => 4,
        _ => 5,
    }
}

/// The custom EQ bands' range in dB.
pub const BAND_MIN: i8 = -5;
pub const BAND_MAX: i8 = 5;

/// A custom EQ band as the headset carries it: the level plus 5.
pub fn band_byte(db: i8) -> u8 {
    (db.clamp(BAND_MIN, BAND_MAX) - BAND_MIN) as u8
}

pub fn band_db(b: u8) -> i8 {
    (b.min(u8::MAX >> 1) as i8) + BAND_MIN
}

/// The product whose editions 134 and 137 have a brightness scale of
/// their own in Synapse: the Kraken Kitty V2 BT.
const SCALED_PID: u16 = 0x0562;

/// Whether the brightness scale of `pid` depends on its edition, which
/// must be read first.
pub fn edition_scales_brightness(pid: u16) -> bool {
    pid == SCALED_PID
}

/// The brightness in percent of the device's scale that Synapse shows as
/// 100 %: 60 % on the Kraken Kitty V2 BT of editions 134 and 137, else
/// 100 %.
pub fn brightness_max(pid: u16, edition: u8) -> u8 {
    match (pid, edition) {
        (SCALED_PID, 134 | 137) => 60,
        _ => 100,
    }
}

/// A write's status, the first byte of its answer: 0 done, 1 not
/// supported, 255 failed (Synapse's "Appendix A").
pub fn check(what: impl std::fmt::Display, answer: &[u8]) -> Result<()> {
    match answer.first() {
        Some(0) => Ok(()),
        Some(1) => Err(Error::Unsupported(format!(
            "the headset does not take {what}"
        ))),
        Some(&b) => Err(Error::Io(io::Error::other(format!(
            "the headset refused {what} (status {b:#04x})"
        )))),
        None => Err(Error::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{what}: an answer without a status"),
        ))),
    }
}

/// The framing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kitty;

pub static KITTY: Kitty = Kitty;

/// The data of a notification that answers `expect` (`[op, 1, ...]`):
/// everything after its header, as Synapse takes it. `None` for anything
/// else (another command's answer, an event).
///
/// The header's length byte is not enforced: Synapse's parser ignores
/// it, and no capture shows what the headsets put there, so a headset
/// that works with Synapse could declare less than it sends. The data is
/// only the bytes the notification really holds (a notification carries
/// no padding), and [`super::audio_op::send`] fails a read with fewer
/// than the command's value, so no value comes from a default.
pub fn reply(notification: &[u8], expect: &[u8]) -> Option<Vec<u8>> {
    let op = *expect.first()?;
    if notification.len() < HEADER_LEN || notification[0] != op || notification[1] != REPLY {
        return None;
    }
    Some(notification[HEADER_LEN..].to_vec())
}

/// `command 21 00 00`, for messages.
fn describe(bytes: &[u8]) -> String {
    let mut s = String::from("command");
    for b in bytes.iter().take(8) {
        s.push_str(&format!(" {b:02x}"));
    }
    s
}

impl Kitty {
    /// One attempt: stops listening, writes (which starts listening),
    /// waits for the answer and stops listening again.
    fn once(self, s: &mut Session, bytes: &[u8], req: &Request<'_>) -> Result<Vec<u8>> {
        let mut port = s.port();
        port.flush()?;
        let r = self.wait(&mut port, bytes, req);
        // Stop listening whatever happened; the request's error matters
        // more than this one's.
        let stopped = port.flush();
        let v = r?;
        stopped?;
        Ok(v)
    }

    fn wait(self, port: &mut Port<'_>, bytes: &[u8], req: &Request<'_>) -> Result<Vec<u8>> {
        port.send(SendAs::Output, bytes, req.read)?;
        let Some(expect) = req.expect else {
            return Ok(Vec::new());
        };
        let deadline = Instant::now() + TIMEOUT;
        for _ in 0..MAX_READS {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let Some(n) = port.read_input(left)? else {
                break;
            };
            if let Some(v) = reply(&n, expect) {
                return Ok(v);
            }
        }
        Err(Error::Io(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("no answer to {} over Bluetooth LE", describe(bytes)),
        )))
    }
}

impl Framing for Kitty {
    fn name(&self) -> &'static str {
        NAME
    }

    fn exchange(&self, s: &mut Session, req: &Request<'_>) -> Result<Vec<u8>> {
        let mut bytes = req.head.to_vec();
        bytes.extend_from_slice(req.args);
        if bytes.len() > MAX_WRITE {
            return Err(Error::InvalidArgument(format!(
                "a Kitty command of {} bytes does not fit a write ({MAX_WRITE} at most)",
                bytes.len()
            )));
        }
        if bytes.is_empty() {
            return Err(Error::InvalidArgument("an empty command".into()));
        }
        let mut last = None;
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                sleep(RETRY_GAP);
            }
            match self.once(s, &bytes, req) {
                Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut => last = Some(e),
                r => return r,
            }
        }
        Err(Error::Io(
            last.unwrap_or_else(|| io::Error::other("no attempt")),
        ))
    }
}

// ---- a scripted headset for tests ---------------------------------------------------

/// A Kitty headset behind [`crate::io::ble::GattIo`], for tests (here and
/// in rzctl).
#[cfg(any(test, feature = "fake"))]
pub mod fake {
    use std::collections::{HashMap, VecDeque};
    use std::io;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::{cmd, effect, EVENT};
    use crate::io::ble::GattIo;
    use crate::proto::audio_op::REPLY;

    #[derive(Default)]
    struct State {
        /// The value each read answers with, by opcode.
        values: HashMap<u8, Vec<u8>>,
        /// Opcodes that get no answer.
        silent: Vec<u8>,
        /// Requests left to leave unanswered, whatever their opcode.
        drop_next: u32,
        /// The status byte a write's answer carries, by write opcode (0
        /// when not set).
        statuses: HashMap<u8, u8>,
        /// Notifications sent before the next answer.
        events: Vec<Vec<u8>>,
        /// The length byte an answer declares, by opcode, when it is not
        /// its data's length.
        declared: HashMap<u8, u8>,
        /// Every write, as `"21 00 00"`.
        commands: Vec<String>,
        listening: bool,
        listens: u32,
        queue: VecDeque<Vec<u8>>,
    }

    /// A headset that answers each read with the value set for its
    /// opcode and stores each write's arguments as its read's value (the
    /// opcode without bit 7). A colour write also sets the effect it
    /// shows, as the headset does. It answers only while listened to.
    #[derive(Clone, Default)]
    pub struct Headset(Arc<Mutex<State>>);

    impl Headset {
        fn st(&self) -> std::sync::MutexGuard<'_, State> {
            self.0.lock().unwrap_or_else(|e| e.into_inner())
        }

        /// What the read `op` answers with.
        pub fn value(&self, op: u8, v: &[u8]) {
            self.st().values.insert(op, v.to_vec());
        }

        /// The value of the read `op`, if any.
        pub fn get(&self, op: u8) -> Option<Vec<u8>> {
            self.st().values.get(&op).cloned()
        }

        /// The answer to `op` declares `len` bytes, whatever it carries.
        pub fn declare(&self, op: u8, len: u8) {
            self.st().declared.insert(op, len);
        }

        /// The command `op` gets no answer.
        pub fn silence(&self, op: u8) {
            self.st().silent.push(op);
        }

        /// The next `n` requests get no answer.
        pub fn drop_next(&self, n: u32) {
            self.st().drop_next = n;
        }

        /// The write `op` is answered with `status`.
        pub fn status(&self, op: u8, status: u8) {
            self.st().statuses.insert(op, status);
        }

        /// The headset sends `n` before its next answer.
        pub fn event(&self, n: &[u8]) {
            self.st().events.push(n.to_vec());
        }

        /// Every command received since the last call, `"21 00 00"`.
        pub fn commands(&self) -> Vec<String> {
            std::mem::take(&mut self.st().commands)
        }

        pub fn is_listening(&self) -> bool {
            self.st().listening
        }

        /// How many times a session started listening.
        pub fn listens(&self) -> u32 {
            self.st().listens
        }
    }

    impl State {
        fn respond(&mut self, req: &[u8]) {
            if req.len() < 3 {
                return;
            }
            let op = req[0];
            if self.drop_next > 0 {
                self.drop_next -= 1;
                return;
            }
            if self.silent.contains(&op) {
                return;
            }
            let events = std::mem::take(&mut self.events);
            self.queue.extend(events);
            let args = &req[3..];
            let answer = if op & 0x80 != 0 {
                let get = op & 0x7f;
                self.values.insert(get, args.to_vec());
                let shows = match op {
                    o if o == cmd::BREATHING_SET.op => Some(effect::BREATHING),
                    o if o == cmd::STATIC_SET.op => Some(effect::STATIC),
                    o if o == cmd::AUDIO_METER_SET.op => Some(effect::AUDIO_METER),
                    _ => None,
                };
                if let Some(e) = shows {
                    self.values.insert(cmd::EFFECT_GET.op, vec![e]);
                }
                vec![self.statuses.get(&op).copied().unwrap_or(0)]
            } else {
                match self.values.get(&op) {
                    Some(v) => v.clone(),
                    None => return,
                }
            };
            let len = self.declared.get(&op).copied();
            let mut n = vec![op, REPLY, len.unwrap_or(answer.len() as u8)];
            n.extend_from_slice(&answer);
            self.queue.push_back(n);
        }
    }

    impl GattIo for Headset {
        fn listen(&mut self) -> io::Result<()> {
            let mut s = self.st();
            s.listening = true;
            s.listens += 1;
            s.queue.clear();
            Ok(())
        }

        fn unlisten(&mut self) {
            self.st().listening = false;
        }

        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            let mut s = self.st();
            s.commands.push(
                bytes
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            if s.listening {
                s.respond(bytes);
            }
            Ok(())
        }

        fn next(&mut self, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
            let mut s = self.st();
            if !s.listening {
                return Ok(None);
            }
            Ok(s.queue.pop_front())
        }
    }

    /// A notification the headset sends by itself: `[record, 2, len,
    /// data...]`.
    pub fn event(record: u8, data: &[u8]) -> Vec<u8> {
        let mut n = vec![record, EVENT, data.len() as u8];
        n.extend_from_slice(data);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_off_steps() {
        let minutes: Vec<Option<u16>> = (0..=6).map(auto_off_minutes).collect();
        assert_eq!(
            minutes,
            [
                Some(0),
                Some(5),
                Some(15),
                Some(30),
                Some(45),
                Some(60),
                None
            ]
        );
        // Synapse's thresholds; each step's own time maps to itself.
        for (m, step) in [
            (0, 0),
            (5, 1),
            (10, 1),
            (11, 2),
            (20, 2),
            (40, 3),
            (50, 4),
            (51, 5),
        ] {
            assert_eq!(auto_off_step(m), step, "{m} min");
        }
        for (i, m) in AUTO_OFF_STEPS.into_iter().enumerate() {
            assert_eq!(auto_off_step(m), i as u8 + 1);
        }
    }

    #[test]
    fn bands_are_the_level_plus_5() {
        for (db, b) in [(-5, 0), (0, 5), (5, 10), (-1, 4)] {
            assert_eq!(band_byte(db), b);
            assert_eq!(band_db(b), db);
        }
        assert_eq!(band_byte(-9), 0);
        assert_eq!(band_byte(9), 10);
    }

    #[test]
    fn replies_echo_the_opcode_with_dir_1() {
        let expect = [0x21, 1, 1];
        assert_eq!(reply(&[0x21, 1, 1, 64], &expect), Some(vec![64]));
        // An event with the same number, another command's answer, a
        // short notification.
        assert_eq!(reply(&[0x21, 2, 1, 64], &expect), None);
        assert_eq!(reply(&[0x13, 1, 1, 0], &expect), None);
        assert_eq!(reply(&[0x21, 1], &expect), None);
        // The data is everything after the header, as Synapse takes it.
        assert_eq!(
            reply(&[0x02, 1, 4, 1, 2, 3, 0], &[0x02, 1, 0xff]),
            Some(vec![1, 2, 3, 0])
        );
    }

    #[test]
    fn write_statuses() {
        assert!(check("x", &[0]).is_ok());
        assert!(matches!(check("x", &[1]), Err(Error::Unsupported(_))));
        assert!(matches!(check("x", &[0xff]), Err(Error::Io(_))));
        assert!(matches!(check("x", &[]), Err(Error::Io(_))));
    }

    #[test]
    fn brightness_scale() {
        assert_eq!(brightness_max(0x0562, 134), 60);
        assert_eq!(brightness_max(0x0562, 137), 60);
        assert_eq!(brightness_max(0x0562, 0), 100);
        assert_eq!(brightness_max(0x057e, 134), 100);
        assert!(edition_scales_brightness(0x0562) && !edition_scales_brightness(0x0530));
    }

    #[test]
    fn commands_of_this_class() {
        assert_eq!(cmd::CHARGING_GET.expect(), [0x29, 1, 1]);
        assert_eq!(cmd::AUTO_OFF_SET.request(&[2]).unwrap(), [0xa7, 0, 1, 2]);
        assert_eq!(
            cmd::STATIC_SET.request(&[1, 2, 3]).unwrap(),
            [0xc3, 0, 3, 1, 2, 3]
        );
        assert_eq!(
            cmd::EFFECT_SET.request(&[effect::SPECTRUM]).unwrap(),
            [0xc0, 0, 1, 1]
        );
        for (g, s) in [
            (cmd::AUTO_OFF_GET, cmd::AUTO_OFF_SET),
            (cmd::BREATHING_GET, cmd::BREATHING_SET),
            (cmd::STATIC_GET, cmd::STATIC_SET),
            (cmd::AUDIO_METER_GET, cmd::AUDIO_METER_SET),
        ] {
            assert_eq!(s.op, g.op | 0x80, "{g}");
            assert_eq!(s.args, g.reply, "{s}");
        }
    }
}
