//! A scripted fake 90-byte report device for tests (feature `fake`; always on
//! in rzproto's own tests).
//!
//! It answers each request from canned data per command, else echoes the
//! request with status OK, the way the device answers commands that only
//! acknowledge. It can answer busy first, return any status, answer with
//! another transaction id, fail the I/O, and remember writes so the
//! matching read returns them. Every frame is logged.
//!
//! Clones share one device, so a test keeps a clone to inspect the log
//! while a session owns another.
//!
//! [`FakeHid`] is the fake for the other families: raw feature reports
//! of any id and length, output and input reports, answered by a script.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::{FeatureIo, ReportIo, Transport};
use crate::catalog::{Link, P25Frame};
use crate::proto::p25::{Report, Status, ARGS_LEN, REPORT_LEN};
use crate::session::{Dir, Frame, Via};

#[derive(Debug)]
struct State {
    frame: P25Frame,
    link: Link,
    answers: HashMap<(u8, u8), Vec<u8>>,
    /// Answers whose size is their data's length, not the request's.
    exact: Vec<(u8, u8)>,
    /// How many of the request's first argument bytes an answer keeps.
    echo: HashMap<(u8, u8), usize>,
    statuses: HashMap<(u8, u8), u8>,
    /// Busy answers before the real one, for the next request.
    busy_next: u32,
    /// Busy answers before the real one, for every request of a command.
    busy_cmd: HashMap<(u8, u8), u32>,
    /// What is left of the busy answers of the request in progress.
    busy_left: u32,
    tid: Option<u8>,
    fail_io: bool,
    remember: bool,
    pending: Option<Report>,
    frames: Vec<Frame>,
    sent: Vec<Report>,
}

/// A fake device. See the module documentation.
#[derive(Clone, Debug)]
pub struct FakeDevice {
    state: Arc<Mutex<State>>,
}

impl Default for FakeDevice {
    fn default() -> Self {
        FakeDevice::new(P25Frame::STANDARD)
    }
}

impl FakeDevice {
    /// A device speaking `frame`, on a cable.
    pub fn new(frame: P25Frame) -> FakeDevice {
        FakeDevice {
            state: Arc::new(Mutex::new(State {
                frame,
                link: Link::Wired,
                answers: HashMap::new(),
                exact: Vec::new(),
                echo: HashMap::new(),
                statuses: HashMap::new(),
                busy_next: 0,
                busy_cmd: HashMap::new(),
                busy_left: 0,
                tid: None,
                fail_io: false,
                remember: false,
                pending: None,
                frames: Vec::new(),
                sent: Vec::new(),
            })),
        }
    }

    fn s(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The link [`Transport::link`] reports.
    pub fn set_link(&self, link: Link) {
        self.s().link = link;
    }

    /// Answers `class/id` with `data` (the argument bytes).
    pub fn answer(&self, class: u8, id: u8, data: &[u8]) {
        self.s().answers.insert((class, id), data.to_vec());
    }

    /// Answers `class/id` with `data`, its size the data's length (a
    /// device that declares a shorter answer than the request's size).
    pub fn answer_exact(&self, class: u8, id: u8, data: &[u8]) {
        let mut s = self.s();
        s.answers.insert((class, id), data.to_vec());
        s.exact.push((class, id));
    }

    /// The answers to `class/id` start with the request's first `n`
    /// argument bytes instead of their own: a device that names what it
    /// was asked for (a profile, a key), whichever one that is.
    pub fn echo(&self, class: u8, id: u8, n: usize) {
        self.s().echo.insert((class, id), n.min(ARGS_LEN));
    }

    /// Answers `class/id` with this status instead of OK.
    pub fn status(&self, class: u8, id: u8, status: u8) {
        self.s().statuses.insert((class, id), status);
    }

    pub fn clear_statuses(&self) {
        self.s().statuses.clear();
    }

    /// The next request is answered busy `n` times first.
    pub fn busy(&self, n: u32) {
        self.s().busy_next = n;
    }

    /// Every request of `class/id` is answered busy `n` times first.
    pub fn busy_for(&self, class: u8, id: u8, n: u32) {
        self.s().busy_cmd.insert((class, id), n);
    }

    /// Answers with this transaction id instead of echoing the request's.
    pub fn answer_tid(&self, tid: Option<u8>) {
        self.s().tid = tid;
    }

    /// Fails every read of an answer, like a collection that does not
    /// speak the protocol.
    pub fn fail_io(&self, on: bool) {
        self.s().fail_io = on;
    }

    /// Remembers each write's arguments as the answer to the matching
    /// read (`class/id` with bit 7 set). Fits the settings whose read and
    /// write layouts are the same.
    pub fn remember_writes(&self, on: bool) {
        self.s().remember = on;
    }

    /// Every buffer sent and read, in order.
    pub fn frames(&self) -> Vec<Frame> {
        self.s().frames.clone()
    }

    /// Every request, decoded.
    pub fn sent(&self) -> Vec<Report> {
        self.s().sent.clone()
    }

    /// The requests as `class/id [status] n=size data`, the format of
    /// [`Report`]'s `Debug`.
    pub fn sent_lines(&self) -> Vec<String> {
        self.sent().iter().map(|r| format!("{r:?}")).collect()
    }

    pub fn clear_log(&self) {
        let mut s = self.s();
        s.frames.clear();
        s.sent.clear();
    }
}

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

impl FeatureIo for FakeDevice {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        let mut s = self.s();
        s.frames.push(Frame {
            dir: Dir::Out,
            via: Via::Feature,
            bytes: buf.to_vec(),
        });
        let req = s
            .frame
            .decode(buf)
            .map_err(|e| invalid(format!("bad request: {e}")))?;
        let cmd = (req.class, req.id);
        if s.remember && req.id & 0x80 == 0 {
            let data = req.data().to_vec();
            s.answers.insert((req.class, req.id | 0x80), data);
        }
        s.busy_left = s.busy_next + s.busy_cmd.get(&cmd).copied().unwrap_or(0);
        s.busy_next = 0;
        s.sent.push(req.clone());
        s.pending = Some(req);
        Ok(())
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        let mut s = self.s();
        if s.fail_io {
            return Err(io::Error::other("the fake device does not answer"));
        }
        let mut r = s
            .pending
            .clone()
            .ok_or_else(|| invalid("read without a request".into()))?;
        if let Some(t) = s.tid {
            r.transaction_id = t;
        }
        if s.busy_left > 0 {
            s.busy_left -= 1;
            r.status = Status::Busy;
        } else {
            let cmd = (r.class, r.id);
            r.status = Status::from(s.statuses.get(&cmd).copied().unwrap_or(2));
            if let Some(a) = s.answers.get(&cmd) {
                let asked = r.args;
                r.args = [0; ARGS_LEN];
                let n = a.len().min(s.frame.args_len());
                r.args[..n].copy_from_slice(&a[..n]);
                let keep = s.echo.get(&cmd).copied().unwrap_or(0);
                r.args[..keep].copy_from_slice(&asked[..keep]);
                if s.exact.contains(&cmd) {
                    r.size = n as u8;
                }
            }
        }
        let out = s
            .frame
            .encode(&r)
            .map_err(|e| invalid(format!("bad answer: {e}")))?;
        if buf.len() != out.len() {
            return Err(invalid(format!(
                "read of {} bytes, the report has {}",
                buf.len(),
                out.len()
            )));
        }
        buf.copy_from_slice(&out);
        s.frames.push(Frame {
            dir: Dir::In,
            via: Via::Feature,
            bytes: out,
        });
        Ok(())
    }
}

/// The legacy interface, for `Device` and `Keyboard`: the standard frame.
impl Transport for FakeDevice {
    fn set_feature(&mut self, report: &[u8; REPORT_LEN]) -> io::Result<()> {
        let mut buf = vec![0u8; REPORT_LEN + 1];
        buf[1..].copy_from_slice(report);
        FeatureIo::set_feature(self, &buf)
    }

    fn get_feature(&mut self) -> io::Result<[u8; REPORT_LEN]> {
        let mut buf = [0u8; REPORT_LEN + 1];
        FeatureIo::get_feature(self, &mut buf)?;
        let mut out = [0u8; REPORT_LEN];
        out.copy_from_slice(&buf[1..]);
        Ok(out)
    }

    fn link(&self) -> Link {
        self.s().link
    }

    fn feature_io(&mut self) -> Option<&mut dyn FeatureIo> {
        Some(self)
    }
}

// ---- raw feature reports, output and input reports ----------------------------------

/// What a [`FakeHid`] answers to a report sent to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Queues an input report, for `ReadFile`.
    Input(Vec<u8>),
    /// The next answer to a get of the feature report of its id (`[0]`).
    Feature(Vec<u8>),
    /// The next answer to `HidD_GetInputReport` of its id (`[0]`).
    GetInput(Vec<u8>),
}

/// The script of a [`FakeHid`]: the answers to one report sent.
type Responder = Box<dyn FnMut(Via, &[u8]) -> Vec<Answer> + Send>;

struct HidState {
    reports: bool,
    responder: Option<Responder>,
    queue: VecDeque<Vec<u8>>,
    features: HashMap<u8, Gets>,
    inputs: HashMap<u8, Gets>,
    fail_io: bool,
    /// The collection's feature and input report lengths, when set.
    feature_len: Option<usize>,
    input_len: Option<usize>,
    flushes: u32,
    frames: Vec<Frame>,
}

/// A fake collection for the families other than the 90-byte report: feature
/// reports of any id and length, and (unless made with
/// [`features_only`](Self::features_only)) output and input reports.
///
/// A script ([`respond`](Self::respond)) answers each report sent. Without
/// one, a feature report sent becomes the answer to the get of its id,
/// and output reports get no answer. The answers to gets of one id are
/// used in order, and the last one stays until a new one comes, like a
/// device's state. `ReadFile` takes the queued
/// input reports in order and times out at once when there are none;
/// `HidD_FlushQueue` empties the queue. Every frame is logged.
///
/// Clones share one device, like [`FakeDevice`]'s.
#[derive(Clone)]
pub struct FakeHid {
    state: Arc<Mutex<HidState>>,
}

impl Default for FakeHid {
    fn default() -> Self {
        FakeHid::new()
    }
}

impl FakeHid {
    /// A collection opened for feature, output and input reports.
    pub fn new() -> FakeHid {
        FakeHid {
            state: Arc::new(Mutex::new(HidState {
                reports: true,
                responder: None,
                queue: VecDeque::new(),
                features: HashMap::new(),
                inputs: HashMap::new(),
                fail_io: false,
                feature_len: None,
                input_len: None,
                flushes: 0,
                frames: Vec::new(),
            })),
        }
    }

    /// A collection opened for feature reports only, like a 90-byte report
    /// channel.
    pub fn features_only() -> FakeHid {
        let f = FakeHid::new();
        f.s().reports = false;
        f
    }

    fn s(&self) -> MutexGuard<'_, HidState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Answers each report sent with what `f` returns. `f` gets how the
    /// report went and its bytes, report id first; it runs with the
    /// fake locked, so it must not call the fake.
    pub fn respond(&self, f: impl FnMut(Via, &[u8]) -> Vec<Answer> + Send + 'static) {
        self.s().responder = Some(Box::new(f));
    }

    /// Adds an answer now: an input report that came in unasked, or the
    /// answer to a get.
    pub fn answer(&self, a: Answer) {
        self.s().apply(a);
    }

    /// Fails every send, get and read.
    pub fn fail_io(&self, on: bool) {
        self.s().fail_io = on;
    }

    /// Gives the collection these feature and input report lengths
    /// (report id included; 0 for none). As on Windows, a feature report
    /// set or got, or an input report got, through a shorter buffer then
    /// fails.
    pub fn lens(&self, feature: usize, input: usize) {
        let mut s = self.s();
        s.feature_len = Some(feature);
        s.input_len = Some(input);
    }

    /// Every buffer sent and read, in order.
    pub fn frames(&self) -> Vec<Frame> {
        self.s().frames.clone()
    }

    /// Every report sent, with how it went.
    pub fn sent(&self) -> Vec<(Via, Vec<u8>)> {
        self.s()
            .frames
            .iter()
            .filter(|f| f.dir == Dir::Out)
            .map(|f| (f.via, f.bytes.clone()))
            .collect()
    }

    /// How many times the input queue was flushed.
    pub fn flushes(&self) -> u32 {
        self.s().flushes
    }

    /// The input reports waiting in the queue.
    pub fn queued(&self) -> usize {
        self.s().queue.len()
    }

    pub fn clear_log(&self) {
        self.s().frames.clear();
    }

    fn send(&self, via: Via, buf: &[u8]) -> io::Result<()> {
        let mut s = self.s();
        if s.fail_io {
            return Err(io::Error::other("the fake collection does not answer"));
        }
        if buf.is_empty() {
            return Err(invalid("a report without its id".into()));
        }
        if via == Via::Feature {
            s.fits(buf.len(), s.feature_len)?;
        }
        s.frames.push(Frame {
            dir: Dir::Out,
            via,
            bytes: buf.to_vec(),
        });
        let answers = match s.responder.as_mut() {
            Some(f) => f(via, buf),
            None if via == Via::Feature => vec![Answer::Feature(buf.to_vec())],
            None => Vec::new(),
        };
        for a in answers {
            s.apply(a);
        }
        Ok(())
    }

    /// Answers a get of the report whose id is `buf[0]` from `pick`.
    fn get(
        &self,
        via: Via,
        buf: &mut [u8],
        pick: fn(&mut HidState) -> &mut HashMap<u8, Gets>,
    ) -> io::Result<()> {
        let mut s = self.s();
        if s.fail_io {
            return Err(io::Error::other("the fake collection does not answer"));
        }
        let id = *buf
            .first()
            .ok_or_else(|| invalid("a get without the report id".into()))?;
        s.fits(
            buf.len(),
            match via {
                Via::Feature => s.feature_len,
                _ => s.input_len,
            },
        )?;
        let r = take(pick(&mut s), id)
            .ok_or_else(|| io::Error::other(format!("no report {id:02x} to get")))?;
        let n = r.len().min(buf.len());
        buf[..n].copy_from_slice(&r[..n]);
        buf[n..].fill(0);
        s.frames.push(Frame {
            dir: Dir::In,
            via,
            bytes: buf.to_vec(),
        });
        Ok(())
    }
}

impl HidState {
    /// Windows' rule: a buffer as long as the collection's report.
    fn fits(&self, len: usize, want: Option<usize>) -> io::Result<()> {
        match want {
            Some(n) if len < n => Err(invalid(format!(
                "a buffer of {len} bytes, the collection's report has {n}"
            ))),
            _ => Ok(()),
        }
    }

    fn apply(&mut self, a: Answer) {
        match a {
            Answer::Input(r) => self.queue.push_back(r),
            Answer::Feature(r) if !r.is_empty() => self.features.entry(r[0]).or_default().push(r),
            Answer::GetInput(r) if !r.is_empty() => self.inputs.entry(r[0]).or_default().push(r),
            _ => {}
        }
    }
}

/// The answers to the gets of one report id.
#[derive(Default)]
struct Gets {
    queue: VecDeque<Vec<u8>>,
    /// The only answer left was read: a new one replaces it.
    read: bool,
}

impl Gets {
    fn push(&mut self, r: Vec<u8>) {
        if self.read {
            self.queue.clear();
            self.read = false;
        }
        self.queue.push_back(r);
    }
}

/// The next answer of report `id`: the first, or the last one, which
/// stays until a new one comes.
fn take(map: &mut HashMap<u8, Gets>, id: u8) -> Option<Vec<u8>> {
    let g = map.get_mut(&id)?;
    if g.queue.len() > 1 {
        g.queue.pop_front()
    } else {
        g.read = true;
        g.queue.front().cloned()
    }
}

impl FeatureIo for FakeHid {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        self.send(Via::Feature, buf)
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.get(Via::Feature, buf, |s| &mut s.features)
    }

    fn feature_len(&self) -> Option<usize> {
        self.s().feature_len
    }

    fn reports(&mut self) -> Option<&mut dyn ReportIo> {
        if self.s().reports {
            Some(self)
        } else {
            None
        }
    }
}

impl ReportIo for FakeHid {
    fn write_output(&mut self, buf: &[u8]) -> io::Result<()> {
        self.send(Via::Report, buf)
    }

    fn set_output(&mut self, buf: &[u8]) -> io::Result<()> {
        self.send(Via::Control, buf)
    }

    fn read_input(&mut self, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        let mut s = self.s();
        if s.fail_io {
            return Err(io::Error::other("the fake collection does not answer"));
        }
        let r = s.queue.pop_front();
        if let Some(r) = &r {
            s.frames.push(Frame {
                dir: Dir::In,
                via: Via::Report,
                bytes: r.clone(),
            });
        }
        Ok(r)
    }

    fn get_input(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.get(Via::Control, buf, |s| &mut s.inputs)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut s = self.s();
        s.queue.clear();
        s.flushes += 1;
        Ok(())
    }

    fn input_len(&self) -> Option<usize> {
        self.s().input_len
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{TidPolicy, Timing};
    use crate::proto::p25::{Command, P25};
    use crate::Error;

    const FAST: Timing = Timing {
        first_ms: 0,
        step_ms: 0,
        attempts: 5,
    };

    #[test]
    fn answers_echoes_and_logs() {
        let mut fake = FakeDevice::default();
        fake.answer(0x07, 0x80, &[0, 0x80]);
        let mut p = P25::fixed(0x1f, FAST);
        let r = p
            .exchange(&mut fake, Command::new(0x07, 0x80, 2), &[])
            .unwrap();
        assert_eq!(r.data(), &[0, 0x80]);
        // Unscripted: the request comes back with status OK.
        let r = p
            .exchange(&mut fake, Command::new(0x07, 0x03, 2), &[1, 0x2c])
            .unwrap();
        assert_eq!((r.status, r.data()), (Status::Ok, &[1u8, 0x2c][..]));
        assert_eq!(fake.frames().len(), 4);
        assert_eq!(
            fake.sent_lines(),
            ["07/80 [new] n=2 0000", "07/03 [new] n=2 012c"]
        );
    }

    #[test]
    fn busy_status_and_tid() {
        let mut fake = FakeDevice::default();
        let mut p = P25::fixed(0x1f, FAST);
        let get = Command::new(0x00, 0x87, 4);
        fake.busy(2);
        p.exchange(&mut fake, get, &[]).unwrap();
        assert_eq!(fake.frames().len(), 4); // one set, three gets
        fake.busy_for(0x00, 0x87, 9);
        assert!(matches!(
            p.exchange(&mut fake, get, &[]),
            Err(Error::Status {
                status: Status::Busy,
                ..
            })
        ));
        fake.busy_for(0x00, 0x87, 0);
        fake.status(0x00, 0x87, 5);
        let r = p.exchange(&mut fake, get, &[]).unwrap();
        assert_eq!(r.status, Status::NotSupported);
        fake.clear_statuses();

        let mut rolling = P25::new(
            P25Frame::STANDARD,
            TidPolicy::Rolling { or: 0, wrap: 31 },
            FAST,
        );
        rolling.exchange(&mut fake, get, &[]).unwrap();
        fake.answer_tid(Some(9));
        assert!(matches!(
            rolling.exchange(&mut fake, get, &[]),
            Err(Error::TidMismatch { got: 9, .. })
        ));
        fake.fail_io(true);
        assert!(matches!(p.exchange(&mut fake, get, &[]), Err(Error::Io(_))));
    }

    #[test]
    fn remembers_writes() {
        let mut fake = FakeDevice::default();
        fake.remember_writes(true);
        let mut p = P25::fixed(0x1f, FAST);
        p.exchange(&mut fake, Command::new(0x07, 0x01, 1), &[0x4d])
            .unwrap();
        let r = p
            .exchange(&mut fake, Command::new(0x07, 0x81, 1), &[])
            .unwrap();
        assert_eq!(r.data(), &[0x4d]);
    }
}
