//! How early a connected device answers a 90-byte report request, measured
//! on the device itself: the numbers in docs/protocol.md, section 2.5,
//! and why the answer is not read sooner than the entry's timing says.
//!
//! Reads only: every request is one `rzctl dump` sends too, byte for
//! byte (the session's own engine encodes them), and nothing is written
//! to the device. It holds the device's lock in short batches, so rztray
//! gets the device in between. `answers_arrive` and `unread_answer` read
//! the answer back to back, some ten thousand reads in all, and some of
//! those fail (the dongle stalls a read now and then when they come that
//! fast); the others read as an exchange does.
//!
//! Not run by `cargo test`: build it with
//! `cargo test -p rzproto --target x86_64-pc-windows-gnu --release --no-run`,
//! copy the `live_timing-*.exe` out and run it on Windows with
//! `--ignored --nocapture`. Environment:
//!
//! - `RZ_LIVE_PID`: the product id to measure, hex (default `00E6`, the
//!   Viper V4 Pro's dongle);
//! - `RZ_LIVE_N`: exchanges per mode (default 300);
//! - `RZ_LIVE_OUT`: where one line per poll goes, a file per test:
//!   `<RZ_LIVE_OUT>-<test>.csv`.
#![cfg(windows)]

use std::fmt::Write as _;
use std::thread::sleep;
use std::time::{Duration, Instant};

use rzproto::session::{Dir, SendAs};
use rzproto::{Command, Found, Session, Status};

/// The reads of the tray's pass and of the settings window, as `dump`
/// sends them: battery, charging, firmware, serial, DPI stages, polling
/// rate, sleep.
const READS: [(Command, &[u8]); 7] = [
    (Command::new(0x07, 0x80, 2), &[]),
    (Command::new(0x07, 0x84, 2), &[]),
    (Command::new(0x00, 0x81, 2), &[]),
    (Command::new(0x00, 0x82, 0x16), &[]),
    (Command::new(0x04, 0x86, 0x50), &[1]),
    (Command::new(0x00, 0xc0, 2), &[1]),
    (Command::new(0x07, 0x83, 2), &[]),
];

/// Exchanges per hold of the device's lock.
const BATCH: usize = 25;

/// One read of the answer.
#[derive(Clone, Copy)]
struct Poll {
    /// When the read was asked and when it returned, in microseconds
    /// after the request was sent.
    asked: u64,
    got: u64,
    /// The answer's status byte; [`FAILED`] when the read itself failed.
    status: u8,
    /// Whether it echoes the request's class and id.
    ours: bool,
    /// The system's error code of a read that failed.
    error: i32,
}

/// The status of a read that failed (`HidD_GetFeature` returned an error).
const FAILED: u8 = 0xff;

/// One exchange: how long the send took, and every read of its answer.
struct Exchange {
    cmd: Command,
    /// Whether the exchange before it was the same request.
    repeat: bool,
    send: u64,
    polls: Vec<Poll>,
}

impl Exchange {
    /// The first read that returned the answer: OK and ours.
    fn answer(&self) -> Option<&Poll> {
        self.polls.iter().find(|p| p.ours && p.status == 2)
    }

    /// Reads that would end today's exchange with an error: another
    /// command's answer, which is what is left of the exchange before.
    fn foreign(&self) -> usize {
        self.polls
            .iter()
            .filter(|p| !p.ours && p.status != FAILED)
            .count()
    }

    /// Reads that failed, which end today's exchange with that error.
    fn failed(&self) -> usize {
        self.polls.iter().filter(|p| p.status == FAILED).count()
    }

    /// How many reads returned the answer. The dongle hands it out once
    /// and is busy again after: a second one would be an answer that can
    /// be read again by the next request.
    fn answers(&self) -> usize {
        self.polls
            .iter()
            .filter(|p| p.ours && p.status == 2)
            .count()
    }

    /// The last read that returned another command's answer: what is
    /// left of the exchange before, until the dongle takes the request.
    fn last_foreign(&self) -> Option<&Poll> {
        self.polls.iter().rfind(|p| !p.ours && p.status != FAILED)
    }
}

fn micros(since: Instant) -> u64 {
    since.elapsed().as_micros() as u64
}

fn device() -> Found {
    let pid = std::env::var("RZ_LIVE_PID").ok();
    let pid = u16::from_str_radix(pid.as_deref().unwrap_or("00E6"), 16).expect("RZ_LIVE_PID");
    rzproto::enumerate()
        .expect("enumeration")
        .into_iter()
        .find(|f| f.pid == pid)
        .unwrap_or_else(|| panic!("{pid:04X} is not connected"))
}

fn count() -> usize {
    std::env::var("RZ_LIVE_N")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(300)
}

/// How the answer of each exchange is read.
#[derive(Clone, Copy)]
struct Plan {
    /// The first read, after the send.
    first: Duration,
    /// Between two reads.
    gap: Duration,
    /// Reads go on this long after the send whatever they return (so
    /// what follows the answer shows), and at least until the answer.
    window: Duration,
    /// Each request is sent twice in a row.
    same: bool,
    /// Before each exchange the same request is sent and its answer left
    /// unread for 40 ms: an exchange that was given up.
    unread: bool,
}

impl Plan {
    fn new(first: u64, gap: u64, window: u64) -> Plan {
        Plan {
            first: ms(first),
            gap: ms(gap),
            window: ms(window),
            same: false,
            unread: false,
        }
    }
}

/// Runs `n` exchanges as `plan` says.
fn run(found: &Found, n: usize, plan: Plan) -> Vec<Exchange> {
    let mut out = Vec::with_capacity(n);
    let mut last: Option<Command> = None;
    while out.len() < n {
        let mut s = Session::open(found).expect("open");
        s.set_read_only(true);
        let mut engine = s.p25_engine().expect("a 90-byte report device").clone();
        let len = engine.frame.buf_len();
        for _ in 0..BATCH.min(n - out.len()) {
            let i = if plan.same { out.len() / 2 } else { out.len() };
            let (cmd, args) = READS[i % READS.len()];
            let req = engine.request(cmd, args).expect("request");
            let mut port = s.port();
            if plan.unread {
                port.send(SendAs::Feature, &req, true).expect("send");
                sleep(ms(40));
                last = Some(cmd);
            }
            let t = Instant::now();
            port.send(SendAs::Feature, &req, true).expect("send");
            let send = micros(t);
            let sent = Instant::now();
            let mut polls = Vec::new();
            sleep(plan.first);
            loop {
                let asked = micros(sent);
                let read = port.get_feature(req[0], len);
                let got = micros(sent);
                polls.push(match read {
                    Ok(buf) => Poll {
                        asked,
                        got,
                        status: buf[1],
                        ours: (buf[7], buf[8]) == (cmd.class, cmd.id),
                        error: 0,
                    },
                    Err(rzproto::Error::Io(e)) => Poll {
                        asked,
                        got,
                        status: FAILED,
                        ours: false,
                        error: e.raw_os_error().unwrap_or(-1),
                    },
                    Err(e) => panic!("get: {e}"),
                });
                let answered = polls.iter().any(|p| p.ours && p.status >= 2);
                let over = sent.elapsed() >= plan.window;
                if (answered && over) || sent.elapsed() >= ms(1600) {
                    break;
                }
                sleep(plan.gap);
            }
            out.push(Exchange {
                cmd,
                repeat: last == Some(cmd),
                send,
                polls,
            });
            last = Some(cmd);
        }
        // rztray's battery read gets the device.
        drop(s);
        sleep(ms(20));
    }
    out
}

fn percentile(sorted: &[u64], p: usize) -> u64 {
    sorted[((sorted.len() - 1) * p).div_ceil(100)]
}

fn spread(name: &str, mut v: Vec<u64>, text: &mut String) {
    if v.is_empty() {
        writeln!(text, "  {name}: none").unwrap();
        return;
    }
    v.sort_unstable();
    writeln!(
        text,
        "  {name}: n {} min {} median {} p95 {} p99 {} max {} us",
        v.len(),
        v[0],
        percentile(&v, 50),
        percentile(&v, 95),
        percentile(&v, 99),
        v[v.len() - 1]
    )
    .unwrap();
}

fn report(title: &str, runs: &[Exchange], text: &mut String, lines: &mut String) {
    writeln!(text, "{title}: {} exchanges", runs.len()).unwrap();
    spread("send", runs.iter().map(|e| e.send).collect(), text);
    spread(
        "one read",
        runs.iter()
            .flat_map(|e| e.polls.iter().map(|p| p.got - p.asked))
            .collect(),
        text,
    );
    spread(
        "answer there by (the read returned)",
        runs.iter()
            .filter_map(|e| e.answer().map(|p| p.got))
            .collect(),
        text,
    );
    spread(
        "answer there by (the read was asked)",
        runs.iter()
            .filter_map(|e| e.answer().map(|p| p.asked))
            .collect(),
        text,
    );
    spread(
        "last read without the answer (asked)",
        runs.iter()
            .filter_map(|e| {
                let i = e.polls.iter().position(|p| p.ours && p.status == 2)?;
                Some(e.polls[..i].last()?.asked)
            })
            .collect(),
        text,
    );
    spread(
        "last read of another command's answer (asked)",
        runs.iter()
            .filter_map(|e| e.last_foreign().map(|p| p.asked))
            .collect(),
        text,
    );
    spread(
        "last read of another command's answer (returned)",
        runs.iter()
            .filter_map(|e| e.last_foreign().map(|p| p.got))
            .collect(),
        text,
    );
    let mut firsts = [0usize; 8];
    for e in runs {
        let p = e.polls[0];
        let at = match p {
            Poll { status: FAILED, .. } => 7,
            Poll { ours: false, .. } => 6,
            p => (p.status as usize).min(5),
        };
        firsts[at] += 1;
    }
    writeln!(
        text,
        "  first read: new {} busy {} ok {} failed {} timeout {} unsupported {} another command's {} read error {}",
        firsts[0], firsts[1], firsts[2], firsts[3], firsts[4], firsts[5], firsts[6], firsts[7]
    )
    .unwrap();
    let errors: Vec<String> = runs
        .iter()
        .flat_map(|e| e.polls.iter().filter(|p| p.status == FAILED))
        .map(|p| format!("{} at {}..{} us", p.error, p.asked, p.got))
        .collect();
    writeln!(
        text,
        "  no answer {}, reads that failed {} [{}], reads of another command's answer {} (with status OK: {}), exchanges whose answer was read twice {} ({} repeated requests)",
        runs.iter().filter(|e| e.answer().is_none()).count(),
        runs.iter().map(Exchange::failed).sum::<usize>(),
        errors.join(", "),
        runs.iter().map(Exchange::foreign).sum::<usize>(),
        runs.iter()
            .flat_map(|e| e.polls.iter().filter(|p| !p.ours && p.status == 2))
            .count(),
        runs.iter().filter(|e| e.answers() > 1).count(),
        runs.iter().filter(|e| e.repeat).count(),
    )
    .unwrap();
    for (i, e) in runs.iter().enumerate() {
        for p in &e.polls {
            writeln!(
                lines,
                "{title};{i};{:02x}/{:02x};{};{};{};{};{};{};{}",
                e.cmd.class,
                e.cmd.id,
                e.repeat as u8,
                e.send,
                p.asked,
                p.got,
                p.status,
                p.ours as u8,
                p.error
            )
            .unwrap();
        }
    }
}

/// Prints `text`, and writes `lines` to the file of the test `test`.
fn finish(test: &str, text: String, lines: String) {
    print!("{text}");
    if let Ok(path) = std::env::var("RZ_LIVE_OUT") {
        let head = "mode;exchange;command;repeat;send_us;asked_us;got_us;status;ours;error\n";
        let path = format!("{path}-{test}.csv");
        std::fs::write(path, format!("{head}{lines}")).expect("RZ_LIVE_OUT");
    }
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Reads the answer as fast as the system allows, and every 1 ms, for
/// 15 ms after each request and until it is there: when it arrives, and
/// what is there before and after it.
#[test]
#[ignore = "talks to a connected device (reads only)"]
fn answers_arrive() {
    let found = device();
    let n = count();
    let (mut text, mut lines) = (String::new(), String::new());
    let runs = run(&found, n, Plan::new(0, 0, 15));
    report(
        "back to back, rotating requests",
        &runs,
        &mut text,
        &mut lines,
    );
    let same = Plan {
        same: true,
        ..Plan::new(0, 0, 15)
    };
    let runs = run(&found, n, same);
    report(
        "back to back, each request twice",
        &runs,
        &mut text,
        &mut lines,
    );
    let runs = run(&found, n, Plan::new(0, 1, 15));
    report(
        "every 1 ms, rotating requests",
        &runs,
        &mut text,
        &mut lines,
    );
    finish("answers_arrive", text, lines);
}

/// The same request again after one whose answer was never read: what
/// the reads return until the dongle takes the new request, and whether
/// the old answer can still be read then (two reads with the answer).
#[test]
#[ignore = "talks to a connected device (reads only)"]
fn unread_answer() {
    let found = device();
    let n = count();
    let (mut text, mut lines) = (String::new(), String::new());
    for gap in [0, 1] {
        let plan = Plan {
            unread: true,
            ..Plan::new(0, gap, 15)
        };
        let runs = run(&found, n, plan);
        let title = format!("after an unread answer, reads {gap} ms apart");
        report(&title, &runs, &mut text, &mut lines);
        // The reads that returned an answer, in the exchanges with two.
        let twice: Vec<String> = runs
            .iter()
            .filter(|e| e.answers() > 1)
            .map(|e| {
                let at: Vec<String> = e
                    .polls
                    .iter()
                    .filter(|p| p.ours && p.status == 2)
                    .map(|p| format!("{}..{}", p.asked, p.got))
                    .collect();
                at.join(" and ")
            })
            .collect();
        writeln!(text, "  answers read twice at (us): [{}]", twice.join(", ")).unwrap();
    }
    finish("unread_answer", text, lines);
}

/// The same request again after one whose answer was never read, with
/// the first read only after a wait (`RZ_LIVE_FIRST`, in ms; default
/// well before any answer can be there, then 15 ms): what
/// that read finds when no read before it took the old answer away. An
/// OK there, sooner than an answer arrives, is the old one.
#[test]
#[ignore = "talks to a connected device (reads only)"]
fn unread_answer_first_read_after() {
    let found = device();
    let n = count();
    let waits = std::env::var("RZ_LIVE_FIRST").unwrap_or("1,2,3,5,7,15".into());
    let (mut text, mut lines) = (String::new(), String::new());
    for first in waits.split(',').map(|w| w.parse().expect("RZ_LIVE_FIRST")) {
        let plan = Plan {
            unread: true,
            ..Plan::new(first, 1, 20)
        };
        let runs = run(&found, n, plan);
        let title = format!("after an unread answer, first read after {first} ms");
        report(&title, &runs, &mut text, &mut lines);
        let twice = runs.iter().filter(|e| e.answers() > 1).count();
        writeln!(text, "  exchanges with two answers: {twice}").unwrap();
    }
    finish("unread_answer_first_read_after", text, lines);
}

/// Reads the answer first after a fixed wait, then every 30 ms as an
/// exchange does: what the first read finds. `RZ_LIVE_FIRST` lists the
/// waits in ms.
#[test]
#[ignore = "talks to a connected device (reads only)"]
fn first_read_after() {
    let found = device();
    let n = count();
    let waits = std::env::var("RZ_LIVE_FIRST").unwrap_or("2,5,8,10,12,15,20,30".into());
    let (mut text, mut lines) = (String::new(), String::new());
    for first in waits.split(',').map(|w| w.parse().expect("RZ_LIVE_FIRST")) {
        let runs = run(&found, n, Plan::new(first, 30, 0));
        let title = format!("first read after {first} ms");
        report(&title, &runs, &mut text, &mut lines);
    }
    finish("first_read_after", text, lines);
}

/// The exchange as sessions run it, with the entry's timing: how long
/// each read takes, how many reads of the answer it needs, and whether
/// every answer is the request's own and OK.
#[test]
#[ignore = "talks to a connected device (reads only)"]
fn exchanges_take() {
    let found = device();
    let n = count();
    let (mut took, mut reads, mut done) = (Vec::new(), [0usize; 4], 0);
    while done < n {
        let mut s = Session::open(&found).expect("open");
        s.set_read_only(true);
        s.trace(true);
        for _ in 0..BATCH.min(n - done) {
            let (cmd, args) = READS[done % READS.len()];
            let t = Instant::now();
            let answer = s
                .p25()
                .expect("a 90-byte report device")
                .exchange(cmd, args);
            took.push(micros(t));
            let answer = answer.expect("exchange");
            assert_eq!(answer.status, Status::Ok, "{cmd}");
            assert_eq!((answer.class, answer.id), (cmd.class, cmd.id));
            let frames = s.trace(true);
            let got = frames.iter().filter(|f| f.dir == Dir::In).count();
            reads[got.min(3)] += 1;
            done += 1;
        }
        drop(s);
        sleep(ms(20));
    }
    let engine = Session::open(&found).expect("open");
    let engine = engine
        .p25_engine()
        .expect("a 90-byte report device")
        .clone();
    let mut text = String::new();
    writeln!(text, "timing {:?}: {n} exchanges", engine.timing).unwrap();
    spread("one exchange", took, &mut text);
    writeln!(
        text,
        "  answered by the first read {}, the second {}, a later one {}",
        reads[1], reads[2], reads[3]
    )
    .unwrap();
    print!("{text}");
}

/// How long opening a session takes (the lock, the collection, no
/// request), and one closed again.
#[test]
#[ignore = "opens a connected device (sends nothing)"]
fn open_takes() {
    let found = device();
    let mut v = Vec::new();
    for _ in 0..count() {
        let t = Instant::now();
        let s = Session::open(&found).expect("open");
        v.push(micros(t));
        drop(s);
    }
    let mut text = String::new();
    spread("Session::open", v, &mut text);
    print!("{text}");
}
