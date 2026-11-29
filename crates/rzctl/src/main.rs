//! rzctl: configure Razer devices without Synapse.
//!
//! The command line is `rzctl [SELECTOR] COMMAND [ARGS]`.
//! [`select`] turns the connected devices into the numbered
//! rows of `rzctl list` and finds the one a selector names; [`cmd`] maps
//! each command verb to the capability it needs and runs it over a
//! [`Session`]; [`list`], [`dump`] and [`help`] are the commands that are
//! not about one setting.
//!
//! Every invocation of the two-device rzctl still works: `rzctl` shows
//! the mouse, `rzctl kbd ...` is the `keyboard` selector, `--wired` and
//! `--wireless` pick the link, and a verb without a selector goes to the
//! first device that has its capability (the mouse, then the keyboard,
//! then the rest).

use std::io::Write;
use std::process::ExitCode;

use rzproto::cap::camera::CameraSession;
use rzproto::{BleSession, DeviceInfo, Found, Link, Session};

mod cmd;
mod dump;
mod help;
mod list;
mod platform;
mod select;
#[cfg(test)]
mod testing;

#[derive(Debug)]
pub enum CliError {
    /// Wrong arguments: printed with the usage text, exit code 2.
    Usage(String),
    /// The device said no, or could not be reached.
    Device(rzproto::Error),
    /// Anything else that stops the command (no such device...).
    Failed(String),
}

impl From<rzproto::Error> for CliError {
    fn from(e: rzproto::Error) -> Self {
        CliError::Device(e)
    }
}

pub type CliResult<T = ()> = Result<T, CliError>;

pub fn usage<T>(msg: impl Into<String>) -> CliResult<T> {
    Err(CliError::Usage(msg.into()))
}

pub fn failed<T>(msg: impl Into<String>) -> CliResult<T> {
    Err(CliError::Failed(msg.into()))
}

/// Where rzctl finds and opens devices: Windows HID, or fakes in tests.
pub trait Host {
    /// Every Razer device that is plugged in.
    fn enumerate(&mut self) -> rzproto::Result<Vec<Found>>;
    /// Opens `found` as the catalog entry `info`, holding its lock.
    fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session>;

    /// Opens a camera's video interface for its UVC controls, holding its
    /// lock.
    fn open_camera(&mut self, found: &Found) -> rzproto::Result<CameraSession> {
        Err(rzproto::Error::Unsupported(format!(
            "{} cannot be opened here",
            found.name()
        )))
    }

    /// Opens a device's Bluetooth LE GATT service for the 8-byte-header GATT framing, holding
    /// its lock.
    fn open_ble(&mut self, found: &Found) -> rzproto::Result<BleSession> {
        Err(rzproto::Error::Unsupported(format!(
            "{} cannot be opened over Bluetooth here",
            found.name()
        )))
    }

    /// Every Razer device, with the second device of each HyperSpeed
    /// DualLink dongle after it: each such dongle is asked which devices
    /// it carries (00/bf and 00/c5, reads only).
    fn devices(&mut self) -> rzproto::Result<Vec<Found>> {
        let found = self.enumerate()?;
        Ok(rzproto::io::duallink::discover(
            found,
            &mut |f| match f.info {
                Some(info) => self.open(f, info),
                None => Err(rzproto::Error::NotFound),
            },
        ))
    }
}

/// The devices on this computer.
struct Hid;

impl Host for Hid {
    fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
        rzproto::enumerate()
    }

    fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
        Session::open_as(found, info)
    }

    fn open_camera(&mut self, found: &Found) -> rzproto::Result<CameraSession> {
        CameraSession::open(found)
    }

    fn open_ble(&mut self, found: &Found) -> rzproto::Result<BleSession> {
        BleSession::open(found)
    }
}

/// Where a command writes: its results to `out`, warnings to `err`.
pub struct Io<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

/// `writeln!` to an [`Io`]'s output, ignoring write errors (a closed
/// pipe).
#[macro_export]
macro_rules! outln {
    ($io:expr) => {{
        let _ = writeln!($io.out);
    }};
    ($io:expr, $($arg:tt)*) => {{
        let _ = writeln!($io.out, $($arg)*);
    }};
}

/// `writeln!` to an [`Io`]'s error stream.
#[macro_export]
macro_rules! errln {
    ($io:expr, $($arg:tt)*) => {{
        let _ = writeln!($io.err, $($arg)*);
    }};
}

/// The command line, split up.
#[derive(Debug, PartialEq, Eq)]
struct Args<'a> {
    /// The device asked for, if any.
    selector: Option<&'a str>,
    /// `--wired` or `--wireless`.
    link: Option<Link>,
    /// The command and its arguments; empty for the status.
    words: Vec<&'a str>,
}

/// The first words that are commands, not selectors.
fn is_command(w: &str) -> bool {
    matches!(w, "list" | "dump" | "help") || cmd::find(w).is_some()
}

fn parse<'a>(argv: &[&'a str]) -> CliResult<Args<'a>> {
    let mut words: Vec<&str> = argv.to_vec();
    let mut link = None;
    for (flag, l) in [("--wired", Link::Wired), ("--wireless", Link::Dongle)] {
        if let Some(i) = words.iter().position(|a| *a == flag) {
            if link.is_some() {
                return usage("--wired and --wireless cannot go together");
            }
            words.remove(i);
            link = Some(l);
        }
    }
    let selector = match words.first().copied() {
        Some("-d" | "--device") => {
            let Some(&sel) = words.get(1) else {
                return usage(
                    "-d needs a device: a number from rzctl list, a PID, a category or a name",
                );
            };
            words.drain(..2);
            Some(sel)
        }
        Some(w) if is_command(w) => None,
        Some(w) if w.starts_with('-') => return usage(format!("unknown option: {w}")),
        Some(w) => {
            words.remove(0);
            Some(w)
        }
        None => None,
    };
    Ok(Args {
        selector,
        link,
        words,
    })
}

/// Runs one command line.
pub fn run(host: &mut dyn Host, io: &mut Io, argv: &[&str]) -> CliResult {
    if matches!(argv, ["-h" | "--help" | "help"]) {
        let _ = io.out.write_all(help::USAGE.as_bytes());
        return Ok(());
    }
    // Before anything that looks for devices.
    if matches!(argv, ["-V" | "--version"]) {
        outln!(io, "rzctl {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let args = parse(argv)?;
    let (verb, rest) = match args.words.split_first() {
        Some((v, r)) => (*v, r),
        None => ("status", &[][..]),
    };
    match verb {
        "list" => {
            if args.selector.is_some() || !rest.is_empty() {
                return usage("list takes no arguments");
            }
            list::run(host, io)
        }
        "dump" => dump::run(host, io, args.selector, args.link, rest),
        // `rzctl SELECTOR help`, or `rzctl help SELECTOR`.
        "help" => match (args.selector, rest) {
            (None, []) => {
                let _ = io.out.write_all(help::USAGE.as_bytes());
                Ok(())
            }
            (Some(sel), []) | (None, &[sel]) => help::device(host, io, sel, args.link),
            _ => usage("help takes one device"),
        },
        _ => {
            let Some(v) = cmd::find(verb) else {
                // A word that is neither a command nor a device.
                return usage(format!(
                    "unknown command or wrong arguments: {}",
                    argv.join(" ")
                ));
            };
            cmd::run(host, io, v, args.selector, args.link, rest)
        }
    }
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let (mut out, mut err) = (std::io::stdout().lock(), std::io::stderr());
    let mut io = Io {
        out: &mut out,
        err: &mut err,
    };
    let result = run(&mut Hid, &mut io, &argv);
    let _ = io.out.flush();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(msg)) => {
            eprintln!("rzctl: {msg}\n\n{}", help::USAGE);
            ExitCode::from(2)
        }
        Err(CliError::Device(e)) => {
            eprintln!("rzctl: {e}");
            ExitCode::FAILURE
        }
        Err(CliError::Failed(msg)) => {
            eprintln!("rzctl: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_selectors_and_links() {
        let a = parse(&["dpi", "1600"]).unwrap();
        assert_eq!((a.selector, a.link), (None, None));
        assert_eq!(a.words, ["dpi", "1600"]);

        let a = parse(&["kbd", "--wireless", "brightness", "40"]).unwrap();
        assert_eq!(a.selector, Some("kbd"));
        assert_eq!(a.link, Some(Link::Dongle));
        assert_eq!(a.words, ["brightness", "40"]);

        let a = parse(&["--wired"]).unwrap();
        assert_eq!((a.selector, a.link), (None, Some(Link::Wired)));
        assert!(a.words.is_empty());

        let a = parse(&["-d", "dpi", "status"]).unwrap();
        assert_eq!(a.selector, Some("dpi"));
        assert_eq!(a.words, ["status"]);

        let a = parse(&["#2", "help"]).unwrap();
        assert_eq!(a.selector, Some("#2"));
        assert_eq!(a.words, ["help"]);

        // A command first is always a command.
        let a = parse(&["dump", "all", "--probe"]).unwrap();
        assert_eq!(a.selector, None);
        assert_eq!(a.words, ["dump", "all", "--probe"]);

        // Flags after the command stay with it.
        let a = parse(&["kbd", "key", "f9", "--hypershift"]).unwrap();
        assert_eq!(a.words, ["key", "f9", "--hypershift"]);

        assert!(matches!(parse(&["-x"]), Err(CliError::Usage(_))));
        assert!(matches!(parse(&["-d"]), Err(CliError::Usage(_))));
        assert!(matches!(
            parse(&["--wired", "--wireless"]),
            Err(CliError::Usage(_))
        ));
    }

    /// A host that fails the test if anything asks for a device.
    struct NoDevices;

    impl Host for NoDevices {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            panic!("enumerated devices")
        }
        fn open(&mut self, _: &Found, _: &'static DeviceInfo) -> rzproto::Result<Session> {
            panic!("opened a device")
        }
    }

    fn run_line(host: &mut dyn Host, argv: &[&str]) -> (CliResult, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = run(
            host,
            &mut Io {
                out: &mut out,
                err: &mut err,
            },
            argv,
        );
        let s = |v: Vec<u8>| String::from_utf8(v).unwrap();
        (result, s(out), s(err))
    }

    #[test]
    fn prints_the_version_without_devices() {
        let want = format!("rzctl {}\n", env!("CARGO_PKG_VERSION"));
        for flag in ["--version", "-V"] {
            let (result, out, err) = run_line(&mut NoDevices, &[flag]);
            assert!(result.is_ok(), "{flag}: {result:?}");
            assert_eq!(out, want);
            assert_eq!(err, "");
        }
        // Only on its own: elsewhere it is an unknown option, as before.
        assert!(matches!(
            run_line(&mut NoDevices, &["-V", "dpi"]).0,
            Err(CliError::Usage(_))
        ));
        assert!(matches!(parse(&["-v"]), Err(CliError::Usage(_))));
    }
}
