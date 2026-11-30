//! Read-only diagnostics: the text `rzctl dump` writes and rztray's "Save
//! diagnostics" saves, for owners of untested devices to send us
//! (docs/devices.md, "Checking a device and reporting it").
//!
//! The report lists every Razer HID collection (paths and container ids
//! hashed), then for each device it can talk to: the channel, the
//! identity reads, every capability of its entry with the decoded value
//! and the raw frames (or the error), and with `probe` every known read
//! command of the family. A camera gets its UVC controls read through its
//! video interface instead, a Kraken of the 37-byte report family the
//! reads of its own module (`cap::audio::kraken37`), a device on Bluetooth
//! LE its basics through its GATT service (8-byte-header framing), and a Kitty
//! Bluetooth headset its identity, settings and lighting through its
//! (`cap::audio::kitty`). Sessions are read-only: nothing is written.
//! Serial numbers are masked but for their last four characters unless
//! `full_serial`, in the raw frames too. Synapse's profile names are
//! always masked, value and frames: only a name's length is shown.

use std::fmt::Write as _;

use crate::ble::{self, BleSession};
use crate::cap::camera::CameraSession;
use crate::cap::{self, identity, profiles, Readings};
use crate::catalog::{
    DeviceInfo, HidChannel, P25Frame, Status as EntryStatus, TidPolicy, TransportSpec,
};
use crate::io::{Collection, Found};
use crate::proto::p25::{Command, ARGS_LEN};
use crate::session::{Dir, Frame, Session, UNKNOWN_P25};
use crate::Result;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DumpOptions {
    /// Also send every read command the catalog knows for the family.
    pub probe: bool,
    /// Do not mask serial numbers.
    pub full_serial: bool,
}

/// Every 90-byte report read command the catalog knows for mice, keyboards and
/// their dongles, with the arguments a read needs (profile 1, region 0,
/// sensor 4...). Only reads: each id has bit 7 set.
pub const PROBE_READS: &[(Command, &[u8])] = &[
    (Command::new(0x00, 0x81, 2), &[]),
    (Command::new(0x00, 0x82, 22), &[]),
    (Command::new(0x00, 0x84, 2), &[]),
    (Command::new(0x00, 0x85, 1), &[]),
    (Command::new(0x00, 0x86, 3), &[]),
    (Command::new(0x00, 0x87, 4), &[]),
    (Command::new(0x00, 0x8e, 2), &[1]),
    (Command::new(0x00, 0x91, 2), &[]),
    (Command::new(0x00, 0x92, 22), &[]),
    (Command::new(0x00, 0x93, 4), &[]),
    (Command::new(0x00, 0xb3, 1), &[]),
    (Command::new(0x00, 0xb7, 1), &[]),
    (Command::new(0x00, 0xb9, 1), &[]),
    (Command::new(0x00, 0xbf, 80), &[]),
    (Command::new(0x00, 0xc0, 2), &[1]),
    (Command::new(0x00, 0xc5, 3), &[]),
    (Command::new(0x02, 0x8c, 10), &[1, 1, 0]),
    (Command::new(0x02, 0x8d, 10), &[1, 1, 0]),
    (Command::new(0x02, 0x94, 2), &[1]),
    (Command::new(0x02, 0x96, 2), &[1]),
    (Command::new(0x02, 0x97, 80), &[1]),
    (Command::new(0x02, 0xa2, 2), &[1]),
    (Command::new(0x02, 0xa3, 2), &[1]),
    (Command::new(0x02, 0xb0, 2), &[1]),
    (Command::new(0x03, 0x80, 3), &[0, 8]),
    (Command::new(0x03, 0x83, 3), &[1, 0]),
    (Command::new(0x04, 0x85, 7), &[1]),
    (Command::new(0x04, 0x86, 80), &[1]),
    (Command::new(0x05, 0x80, 1), &[]),
    (Command::new(0x05, 0x81, 80), &[]),
    (Command::new(0x05, 0x84, 1), &[]),
    (Command::new(0x05, 0x8a, 1), &[]),
    (Command::new(0x07, 0x80, 2), &[]),
    (Command::new(0x07, 0x81, 1), &[]),
    (Command::new(0x07, 0x83, 2), &[]),
    (Command::new(0x07, 0x84, 2), &[]),
    (Command::new(0x07, 0x88, 2), &[0]),
    (Command::new(0x07, 0x8b, 5), &[0]),
    (Command::new(0x07, 0x90, 1), &[]),
    (Command::new(0x07, 0x92, 1), &[]),
    (Command::new(0x07, 0x93, 3), &[1]),
    (Command::new(0x07, 0x95, 3), &[]),
    (Command::new(0x07, 0x96, 1), &[]),
    (Command::new(0x0b, 0x83, 3), &[0, 4]),
    (Command::new(0x0b, 0x85, 10), &[0, 4]),
    (Command::new(0x0b, 0x8b, 4), &[0, 4]),
    (Command::new(0x0b, 0x90, 2), &[1]),
    (Command::new(0x0b, 0x91, 2), &[1]),
    (Command::new(0x0b, 0x94, 3), &[1]),
    (Command::new(0x0f, 0x80, 80), &[]),
    (Command::new(0x0f, 0x81, 80), &[0]),
    (Command::new(0x0f, 0x82, 80), &[1, 0]),
    (Command::new(0x0f, 0x84, 3), &[1, 0]),
    (Command::new(0x15, 0x8b, 2), &[1]),
];

/// The commands whose answers carry a serial number: the device's and
/// the dock's.
const SERIALS: [(u8, u8); 2] = [(0x00, 0x82), (0x00, 0x92)];

/// A short, stable stand-in for a path or an id: FNV-1a, 32 bits.
pub fn hash(s: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.to_ascii_lowercase().bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("#{h:08x}")
}

/// Today's date (UTC) as `YYYY-MM-DD`.
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil(secs / 86_400)
}

/// Days since 1970-01-01 to a date (Howard Hinnant's algorithm).
fn civil(days: u64) -> String {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn opt(v: Option<u8>, what: &str) -> String {
    v.map_or_else(|| format!("{what}--"), |n| format!("{what}{n:02}"))
}

fn status_name(info: &DeviceInfo) -> &'static str {
    match info.status {
        EntryStatus::Verified => "verified",
        EntryStatus::FromSynapse => "untested (from Synapse)",
    }
}

fn collection_line(c: &Collection) -> String {
    format!(
        "{} {}  usage {:04x}:{:04x}  input {} output {} feature {}  path {}",
        opt(c.mi, "MI_"),
        opt(c.col, "COL"),
        c.usage_page,
        c.usage,
        c.input_len,
        c.output_len,
        c.feature_len,
        hash(&c.path)
    )
}

/// The list of enumerated devices and their collections.
pub fn collections(found: &[Found]) -> String {
    let mut out = String::new();
    for (i, f) in found.iter().enumerate() {
        let entry = match f.info {
            Some(info) => format!("{}, {:?} facts", status_name(info), info.provenance),
            None => "not in the catalog".into(),
        };
        let container = f
            .container
            .map_or_else(|| "none".into(), |g| hash(&g.to_string()));
        let _ = writeln!(
            out,
            "#{} 1532:{:04X} {} ({}), {entry}, container {container}",
            i + 1,
            f.pid,
            f.name(),
            f.link,
        );
        for c in &f.collections {
            let _ = writeln!(out, "    {}", collection_line(c));
        }
    }
    out
}

/// Formats a frame as `> report id | header | arguments | trailer`, the
/// arguments without their trailing zeros. With `mask`, a serial number
/// in an answer is masked but for its last four characters. A profile's
/// name block in an answer is masked whole, with or without `mask`
/// ([`profiles::mask_block`]).
fn frame_line(frame: &P25Frame, f: &Frame, mask: bool) -> String {
    let b = &f.bytes;
    let head = 1 + 8;
    let args = frame.args_len().min(ARGS_LEN);
    if b.len() < head + args {
        return f.to_string();
    }
    let mut bytes = b.clone();
    if f.dir == Dir::In && (b[7], b[8]) == profiles::NAME_CMD {
        let block = &mut bytes[head..head + args];
        profiles::mask_block(block.get_mut(profiles::NAME_DATA_AT..).unwrap_or_default());
    }
    if mask && f.dir == Dir::In && SERIALS.contains(&(b[7], b[8])) {
        let arg = &mut bytes[head..head + args];
        let n = arg.iter().position(|&c| c == 0).unwrap_or(arg.len());
        for c in &mut arg[..n.saturating_sub(4)] {
            *c = b'*';
        }
    }
    let hex = |s: &[u8]| s.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let a = &bytes[head..head + args];
    let used = a.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
    format!(
        "{} {}|{}|{}|{}",
        match f.dir {
            Dir::Out => '>',
            Dir::In => '<',
        },
        hex(&bytes[..1]),
        hex(&bytes[1..head]),
        hex(&a[..used]),
        hex(&bytes[head + args..])
    )
}

fn readings_text(out: &mut String, frame: &P25Frame, r: &Readings, mask: bool) {
    for item in &r.items {
        let value = match &item.value {
            Ok(v) => v.clone(),
            Err(e) => format!("error: {e}"),
        };
        let _ = writeln!(out, "  {}: {value}", item.name);
        for f in &item.frames {
            let _ = writeln!(out, "      {}", frame_line(frame, f, mask));
        }
    }
}

fn tid_text(t: &TidPolicy) -> String {
    match t {
        TidPolicy::Fixed(t) => format!("fixed {t:#04x}"),
        TidPolicy::Rolling { or, wrap } => format!("rolling (or {or:#04x}, wrap {wrap})"),
        TidPolicy::PerGroup(..) => "per command group".into(),
    }
}

/// The report of one open session. Puts the session in read-only mode.
pub fn session(s: &mut Session, opts: &DumpOptions) -> String {
    s.set_read_only(true);
    let mut out = String::new();
    let info = s.info();
    let _ = writeln!(
        out,
        "== 1532:{:04X} {} ({}), {} ==",
        s.pid(),
        info.name,
        s.link(),
        status_name(info)
    );
    let engine = s.p25_engine().cloned();
    if let Some(c) = s.channel() {
        let _ = writeln!(out, "channel: {}", collection_line(c));
    }
    let Some(engine) = engine else {
        if is_kraken37(info) {
            kraken37_session(s, opts, &mut out);
            s.trace(false);
        } else if crate::cap::audio::kitty::is_kitty(info) {
            kitty_session(s, opts, &mut out);
            s.trace(false);
        } else {
            let _ = writeln!(out, "not the 90-byte report: its family has no dump yet");
        }
        return out;
    };
    let _ = writeln!(
        out,
        "frame: report {}, {} bytes; transaction id {}; timing {}/{}/{} ms",
        engine.frame.report_id,
        engine.frame.len,
        tid_text(&engine.tid),
        engine.timing.first_ms,
        engine.timing.step_ms,
        engine.timing.attempts
    );
    let mask = !opts.full_serial;

    let mut r = Readings::default();
    identity::dump(s, &mut r, opts.full_serial);
    let _ = writeln!(out, "identity:");
    readings_text(&mut out, &engine.frame, &r, mask);

    if !info.caps.is_empty() {
        let mut r = Readings::default();
        cap::dump_all(s, &mut r);
        let _ = writeln!(out, "capabilities:");
        readings_text(&mut out, &engine.frame, &r, mask);
    }

    if opts.probe {
        let mut r = Readings::default();
        for &(cmd, args) in PROBE_READS {
            r.read(s, format!("probe {cmd}"), |s| {
                let resp = s.p25()?.exchange(cmd, args)?;
                let d = resp.data();
                let used = d.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
                let mut data: String = d[..used].iter().map(|x| format!("{x:02x}")).collect();
                if mask && SERIALS.contains(&(cmd.class, cmd.id)) {
                    data = "(serial, see the frames)".into();
                }
                Ok(format!("{}, data {data}", resp.status))
            });
        }
        let _ = writeln!(out, "probe:");
        readings_text(&mut out, &engine.frame, &r, mask);
    }
    s.trace(false);
    out
}

/// Whether the entry talks the Kraken 37-byte reports, which have a dump
/// of their own.
fn is_kraken37(info: &DeviceInfo) -> bool {
    matches!(
        info.transport,
        TransportSpec::Hid {
            channel: HidChannel::Kraken37,
            ..
        }
    )
}

/// The rest of [`session`] for the Kraken 37-byte reports: the identity
/// from memory, the entry's capabilities with the lighting and haptics,
/// and with `probe` every read of the model's classes and the memory they
/// read. Their frames are shorter than a 90-byte report frame, so they print
/// whole.
fn kraken37_session(s: &mut Session, opts: &DumpOptions, out: &mut String) {
    use crate::cap::audio::kraken37;
    use crate::proto::kraken37::{IN_LEN, OUT_LEN};
    let frame = P25Frame::STANDARD;
    let _ = writeln!(
        out,
        "frame: output reports of {OUT_LEN} bytes, input reports of {IN_LEN}; no transaction id"
    );
    let mut r = Readings::default();
    kraken37::dump_identity(s, &mut r, opts.full_serial);
    let _ = writeln!(out, "identity:");
    readings_text(out, &frame, &r, false);

    let mut r = Readings::default();
    cap::dump_all(s, &mut r);
    kraken37::dump_extras(s, &mut r);
    if !r.items.is_empty() {
        let _ = writeln!(out, "capabilities:");
        readings_text(out, &frame, &r, false);
    }

    if opts.probe {
        let mut r = Readings::default();
        kraken37::dump_probe(s, &mut r, opts.full_serial);
        let _ = writeln!(out, "probe:");
        readings_text(out, &frame, &r, false);
    }
}

/// The rest of [`session`] for the Kitty Bluetooth headsets: the
/// identity, the entry's capabilities and the lighting. Their frames are
/// short, so they print whole. They have no probe list.
fn kitty_session(s: &mut Session, opts: &DumpOptions, out: &mut String) {
    use crate::cap::audio::kitty;
    use crate::proto::kitty as wire;
    let frame = P25Frame::STANDARD;
    let _ = writeln!(
        out,
        "framing: {}, write {}, notify {}; no transaction id, answer within {} ms",
        wire::NAME,
        wire::WRITE,
        wire::NOTIFY,
        wire::TIMEOUT.as_millis()
    );
    let mut r = Readings::default();
    kitty::dump_identity(s, &mut r, opts.full_serial);
    let _ = writeln!(out, "identity:");
    readings_text(out, &frame, &r, false);

    let mut r = Readings::default();
    cap::dump_all(s, &mut r);
    kitty::dump_extras(s, &mut r);
    let _ = writeln!(out, "capabilities:");
    readings_text(out, &frame, &r, false);
}

/// The whole report: the date, every collection, then each device that
/// talks the 90-byte report or the Kraken 37-byte reports, opened with `open` (a
/// known PID as its entry, an unknown one with a 91-byte feature
/// collection as [`UNKNOWN_P25`]). Devices that fail to open say why.
pub fn report(
    found: &[Found],
    opts: &DumpOptions,
    open: &mut dyn FnMut(&Found, &'static DeviceInfo) -> Result<Session>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "rzproto dump, {} (UTC)", today());
    let _ = writeln!(
        out,
        "Read-only: nothing was written to any device. Paths and container ids are hashed."
    );
    let _ = writeln!(out, "\n== Razer HID collections ==");
    out.push_str(&collections(found));
    for f in found {
        let info = match f.info {
            Some(info) => info,
            None if !f.p25_candidates(&P25Frame::STANDARD).is_empty() => &UNKNOWN_P25,
            None => continue,
        };
        out.push('\n');
        if info.transport == TransportSpec::Uvc {
            out.push_str(&camera_report(f));
            continue;
        }
        if ble::talks(info) {
            out.push_str(&ble_report(f, opts));
            continue;
        }
        let kitty = crate::cap::audio::kitty::is_kitty(info);
        if info.p25().is_none() && !is_kraken37(info) && !kitty {
            let why = match info.transport {
                crate::catalog::TransportSpec::Unsupported(why) => why,
                _ => "not the 90-byte report over HID; not supported yet",
            };
            let _ = writeln!(
                out,
                "== 1532:{:04X} {} ==\nnot opened: {why}",
                f.pid,
                f.name()
            );
            continue;
        }
        match open(f, info) {
            Ok(mut s) => out.push_str(&session(&mut s, opts)),
            Err(e) => {
                let _ = writeln!(
                    out,
                    "== 1532:{:04X} {} ==\nnot opened: {e}",
                    f.pid,
                    f.name()
                );
            }
        }
    }
    out
}

/// The report of one open camera: every control's state and range, or
/// the error. Puts the session in read-only mode.
pub fn camera(s: &mut CameraSession) -> String {
    s.set_read_only(true);
    let mut out = String::new();
    let info = s.info();
    let _ = writeln!(
        out,
        "== 1532:{:04X} {} ({}), {} ==",
        s.pid(),
        info.name,
        info.link,
        status_name(info)
    );
    if let Some(p) = s.path() {
        let _ = writeln!(out, "channel: UVC video interface, path {}", hash(p));
    }
    let mut r = Readings::default();
    cap::camera::readings(s, &mut r);
    let _ = writeln!(out, "camera controls:");
    readings_text(&mut out, &P25Frame::STANDARD, &r, true);
    out
}

/// Opens a camera and reports it, or says why it did not open.
fn camera_report(f: &Found) -> String {
    match CameraSession::open(f) {
        Ok(mut s) => camera(&mut s),
        Err(e) => format!("== 1532:{:04X} {} ==\nnot opened: {e}\n", f.pid, f.name()),
    }
}

/// The report of one open Bluetooth LE device: its firmware, serial and
/// battery with the GATT writes and notifications, and with `probe` every
/// read of the 8-byte-header GATT framing the catalog knows. Puts the session in read-only mode.
pub fn bluetooth(s: &mut BleSession, opts: &DumpOptions) -> String {
    use crate::proto::p30;

    s.set_read_only(true);
    let mut out = String::new();
    let info = s.info();
    let _ = writeln!(
        out,
        "== 1532:{:04X} {} ({}), {} ==",
        s.pid(),
        info.name,
        s.link(),
        status_name(info)
    );
    let path = s
        .path()
        .map_or_else(String::new, |p| format!(", path {}", hash(p)));
    let _ = writeln!(out, "channel: GATT service {}{path}", s.service());
    let f = *s.framing();
    let _ = writeln!(
        out,
        "framing: {}, transaction id rolling (wrap {}), answer within {} ms",
        f.name,
        p30::TID_WRAP,
        f.timeout.as_millis()
    );
    let mask = !opts.full_serial;
    // One reading: its value, then its frames (left out when they hold a
    // serial number that is masked).
    fn read(
        out: &mut String,
        s: &mut BleSession,
        name: &str,
        hide: bool,
        f: impl FnOnce(&mut BleSession) -> Result<String>,
    ) {
        s.trace(true);
        let value = f(s).unwrap_or_else(|e| format!("error: {e}"));
        let frames = s.trace(false);
        let _ = writeln!(out, "  {name}: {value}");
        if hide {
            let _ = writeln!(out, "      (frames left out: they hold the serial)");
            return;
        }
        for fr in frames {
            let _ = writeln!(out, "      {fr}");
        }
    }
    let _ = writeln!(out, "identity:");
    read(&mut out, s, "firmware", false, |s| {
        s.firmware().map(|f| f.to_string())
    });
    read(&mut out, s, "serial", mask, |s| {
        s.serial()
            .map(|v| if mask { identity::mask_serial(&v) } else { v })
    });
    if !info.caps.is_empty() {
        let _ = writeln!(out, "capabilities:");
        for cap in info.caps {
            match cap.kind() {
                crate::CapKind::Battery => read(&mut out, s, "battery", false, |s| {
                    s.battery().map(|b| {
                        format!(
                            "{}%{}",
                            b.percent,
                            if b.charging { " (charging)" } else { "" }
                        )
                    })
                }),
                k => {
                    let _ = writeln!(out, "  {k}: error: not read over Bluetooth yet");
                }
            }
        }
    }
    if opts.probe {
        let _ = writeln!(out, "probe:");
        for &(cmd, arg0, arg1) in p30::PROBE_READS {
            let secret = cmd == p30::cmd::SERIAL;
            read(&mut out, s, &format!("probe {cmd}"), secret && mask, |s| {
                let d = s.request(cmd, arg0, arg1, &[])?;
                Ok(if secret && mask {
                    "ok, data (serial, left out)".into()
                } else {
                    format!(
                        "ok, data {}",
                        d.iter().map(|x| format!("{x:02x}")).collect::<String>()
                    )
                })
            });
        }
    }
    out
}

/// Opens a Bluetooth LE device and reports it, or says why it did not
/// open.
fn ble_report(f: &Found, opts: &DumpOptions) -> String {
    match BleSession::open(f) {
        Ok(mut s) => bluetooth(&mut s, opts),
        Err(e) => format!(
            "== 1532:{:04X} {} ==
not opened: {e}
",
            f.pid,
            f.name()
        ),
    }
}

/// The report of every connected Razer device.
pub fn connected(opts: &DumpOptions) -> Result<String> {
    let found = crate::io::enumerate()?;
    Ok(report(&found, opts, &mut |f, info| {
        Session::open_as(f, info)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::catalog::{by_pid, Guid, Link};
    use crate::io::fake::FakeDevice;
    use crate::io::FeatureIo;

    fn col(path: &str, mi: u8, feature_len: u16) -> Collection {
        Collection {
            path: path.into(),
            mi: Some(mi),
            col: None,
            usage_page: 1,
            usage: 2,
            input_len: 8,
            output_len: 0,
            feature_len,
        }
    }

    fn mouse_fake() -> FakeDevice {
        let f = testing::fake();
        f.answer(0x00, 0x87, &[1, 3, 1, 0]);
        f.answer(0x00, 0x82, b"XX0000T00001234\0");
        f.answer(0x07, 0x80, &[0, 0x92]);
        f.answer(0x07, 0x84, &[0, 0]);
        f.answer(0x04, 0x86, &[1, 1, 1, 1, 0x06, 0x40, 0x06, 0x40, 0, 0]);
        f.answer(0x00, 0xc0, &[1, 2]);
        f.status(0x0b, 0x83, 5);
        f
    }

    /// Every request a dump sent is a read.
    fn only_reads(fake: &FakeDevice) {
        for r in fake.sent() {
            assert!(r.id & 0x80 != 0, "{r:?} is not a read");
        }
    }

    #[test]
    fn dumps_a_verified_mouse_read_only() {
        let fake = mouse_fake();
        let info = by_pid(0x00e6).unwrap();
        let mut s = testing::session(info, &fake);
        let text = session(&mut s, &DumpOptions::default());
        assert!(s.is_read_only());
        only_reads(&fake);
        assert!(text.contains("== 1532:00E6 Razer Viper V4 Pro"), "{text}");
        assert!(text.contains("transaction id fixed 0x1f"), "{text}");
        assert!(text.contains("firmware (00/87): 1.3.1.0"), "{text}");
        assert!(text.contains("serial: ***********1234"), "{text}");
        assert!(!text.contains("XX0000"), "{text}");
        // The serial is masked in the raw answer too: "*" is 0x2a.
        assert!(text.contains("2a2a2a2a2a2a2a2a2a2a2a31323334"), "{text}");
        assert!(text.contains("battery: 57 %"), "{text}");
        assert!(text.contains("DPI stages: active 1 of [1600]"), "{text}");
        assert!(text.contains("polling rate: 4000 Hz"), "{text}");
        assert!(
            text.contains("tracking: error: 0b/83: not supported"),
            "{text}"
        );
        // Raw frames: the battery request, then its answer.
        assert!(text.contains("      > 00|001f000000020780||"), "{text}");
        assert!(text.contains("dongle firmware (00/93)"), "{text}");
        assert!(text.contains("dongle LEDs"), "{text}");
        assert!(!text.contains("probe"), "{text}");
    }

    #[test]
    fn profile_names_are_masked_in_values_and_frames() {
        use crate::cap::testing::TEST_KBD;
        let fake = testing::fake();
        fake.answer(0x05, 0x81, &[2, 1, 2]);
        fake.answer(0x05, 0x84, &[2]);
        // The name block: Synapse's GUID, the name, the owner further on.
        let mut block = vec![2, 0, 0, 0, 64];
        block.extend_from_slice(&[0x11; 16]);
        block.extend_from_slice("Zażółć".as_bytes());
        block.resize(5 + 60, 0);
        block.extend_from_slice(b"Jan");
        fake.answer(0x05, 0x88, &block);
        // `full_serial` is about serial numbers only.
        for full_serial in [false, true] {
            let mut s = testing::session(&TEST_KBD, &fake);
            let opts = DumpOptions {
                probe: false,
                full_serial,
            };
            let text = session(&mut s, &opts);
            only_reads(&fake);
            assert!(text.contains("  profile 2 name: ******\n"), "{text}");
            assert!(!text.contains("Za"), "{text}");
            // The frames: the answer's header whole, the GUID, the name's
            // ten bytes and the owner's as "*" (0x2a), zeros kept.
            let masked = format!(
                "|0200000040{}{}{}|",
                "2a".repeat(16 + 10),
                "00".repeat(60 - 26),
                "2a".repeat(3)
            );
            assert!(text.contains(&masked), "{text}");
            for raw in ["11111111", "5a61c5bc", "4a616e"] {
                assert!(!text.contains(raw), "{raw} in {text}");
            }
            // The request, which holds no name, is as it was sent.
            assert!(text.contains("|020040|"), "{text}");
        }
    }

    #[test]
    fn full_serial_and_probe() {
        let fake = mouse_fake();
        let mut s = testing::session(&TEST_MOUSE, &fake);
        let text = session(
            &mut s,
            &DumpOptions {
                probe: true,
                full_serial: true,
            },
        );
        only_reads(&fake);
        assert!(text.contains("serial: XX0000T00001234"), "{text}");
        assert!(text.contains("transaction id rolling"), "{text}");
        assert!(text.contains("probe 07/96: ok, data"), "{text}");
        assert!(text.contains("probe 0b/83: not supported, data"), "{text}");
        assert!(text.contains("scroll mode: tactile"), "{text}");
        let probes = fake
            .sent()
            .iter()
            .filter(|r| {
                PROBE_READS
                    .iter()
                    .any(|(c, _)| (c.class, c.id) == (r.class, r.id))
            })
            .count();
        assert!(probes >= PROBE_READS.len());
    }

    #[test]
    fn probe_list_is_reads_only() {
        for (cmd, args) in PROBE_READS {
            assert!(cmd.is_read(), "{cmd}");
            assert!(args.len() <= cmd.size as usize, "{cmd}");
        }
    }

    #[test]
    fn report_lists_collections_and_opens_devices() {
        let found = vec![
            Found {
                info: by_pid(0x00e5),
                pid: 0x00e5,
                link: Link::Wired,
                container: Some(Guid(0x1234)),
                collections: vec![
                    col(r"\\?\hid#vid_1532&pid_00e5&mi_00#7&abc&0&0000#{x}", 0, 0),
                    col(r"\\?\hid#vid_1532&pid_00e5&mi_03#7&abc&0&0003#{x}", 3, 91),
                ],
                shared: None,
            },
            Found {
                info: by_pid(0x025b),
                pid: 0x025b,
                link: Link::Bluetooth,
                container: None,
                collections: vec![col("bt", 0, 0)],
                shared: None,
            },
            Found {
                info: None,
                pid: 0x0fff,
                link: Link::Wired,
                container: None,
                collections: vec![col("u", 2, 91)],
                shared: None,
            },
            Found {
                info: None,
                pid: 0x0ffe,
                link: Link::Wired,
                container: None,
                collections: vec![col("v", 0, 0)],
                shared: None,
            },
        ];
        let mut opened = vec![];
        let text = report(&found, &DumpOptions::default(), &mut |f, info| {
            opened.push((f.pid, info.name));
            let fake = mouse_fake();
            let mut s = Session::open_with(f, info, &mut |_| {
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })?;
            s.set_read_only(true);
            Ok(s)
        });
        assert_eq!(
            opened,
            [
                (0x00e5, "Razer Viper V4 Pro"),
                (0x0fff, "Unknown Razer device")
            ]
        );
        assert!(!text.contains("abc"), "paths are hashed: {text}");
        assert!(text.contains(&hash(r"\\?\hid#vid_1532&pid_00e5&mi_03#7&abc&0&0003#{x}")));
        assert!(text.contains("MI_03 COL--  usage 0001:0002  input 8 output 0 feature 91"));
        assert!(text.contains("#4 1532:0FFE Razer device 0FFE (wired), not in the catalog"));
        // The keyboard on Bluetooth goes through its GATT service, which
        // this one does not have (and the host has no Bluetooth).
        assert!(
            text.contains("== 1532:025B Razer BlackWidow V3 Pro ==\nnot opened: "),
            "{text}"
        );
        assert!(text.contains("== 1532:0FFF Unknown Razer device"), "{text}");
    }

    #[test]
    fn dumps_a_kraken_read_only() {
        use crate::io::fake::{Answer, FakeHid};
        let fake = FakeHid::new();
        fake.respond(|_, b| {
            let mut r = vec![0u8; 33];
            r[0] = b[0] + 1;
            r[1] = b[1];
            match (b[0], b[1], b[3], b[4]) {
                (0x04, 0x20, 0x00, 0x30) => r[1..3].copy_from_slice(&[0x10, 0x12]),
                (0x04, 0x20, 0x7f, 0x00) => r[1..16].copy_from_slice(b"XX0000K00000003"),
                (0x04, 0x20, ..) => r[1] = 0,
                (0x70, 0x81, ..) => r[3..5].copy_from_slice(&[1, 30]),
                (0x40, 0x81, ..) => r[4] = 3,
                (0x40, 0x82, ..) => r[4] = 255,
                _ => return vec![],
            }
            vec![Answer::Input(r)]
        });
        let info = by_pid(0x0549).unwrap();
        let found = vec![Found {
            info: Some(info),
            pid: 0x0549,
            link: Link::Wired,
            container: Some(Guid(9)),
            collections: vec![Collection {
                path: "kraken".into(),
                mi: Some(3),
                col: None,
                usage_page: 0xff00,
                usage: 1,
                input_len: 33,
                output_len: 37,
                feature_len: 0,
            }],
            shared: None,
        }];
        let text = report(&found, &DumpOptions::default(), &mut |f, info| {
            Session::open_shaped(f, info, &mut |_, _| {
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })
        });
        for want in [
            "== 1532:0549 Razer Kraken V3 (wired), untested (from Synapse) ==",
            "frame: output reports of 37 bytes, input reports of 33; no transaction id",
            "  model: Kraken V3, V3 HyperSense",
            "  firmware: 1.2.1.0",
            "      > out 0420020030",
            "      < in 051012",
            "  serial: ***********0003",
            "  hardware id: 0",
            "capabilities:",
            "  sidetone: on",
            "  sidetone level: 30",
            "  lighting effect: spectrum",
            "  lighting brightness: 100 %",
        ] {
            assert!(text.contains(want), "{want} in {text}");
        }
        assert!(!text.contains("XX0000"), "{text}");
        assert!(!text.contains("probe"), "{text}");
        assert!(!text.contains("haptics"), "{text}");
        // Reads only: memory reads and the read subs.
        for (_, b) in fake.sent() {
            assert!(
                matches!((b[0], b[1]), (0x04, 0x20) | (0x40 | 0x70, 0x80..)),
                "{b:02x?}"
            );
        }

        let mut s = Session::open_shaped(&found[0], info, &mut |_, _| {
            Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
        })
        .unwrap();
        let text = session(
            &mut s,
            &DumpOptions {
                probe: true,
                full_serial: true,
            },
        );
        assert!(text.contains("  serial: XX0000K00000003"), "{text}");
        assert!(
            text.contains(
                "probe:
  probe EEPROM 0030 +2: 1012
"
            ),
            "{text}"
        );
        assert!(text.contains("  probe sidetone: 8100011e"), "{text}");
        assert!(
            text.contains("  probe haptics: error: HID I/O error"),
            "{text}"
        );
    }

    #[test]
    fn dumps_a_camera_read_only() {
        use crate::io::ks::fake::{FakeCamera, FakeControl};
        use crate::io::ks::{procamp, PropSet};
        let f = FakeCamera::default();
        f.control(
            PropSet::VideoProcAmp,
            procamp::BRIGHTNESS,
            FakeControl::new(128, 0, 255),
        );
        let mut s = CameraSession::with_io(by_pid(0x0e03).unwrap(), Box::new(f.clone()));
        let text = camera(&mut s);
        assert!(s.is_read_only());
        assert!(
            text.starts_with("== 1532:0E03 Razer Kiyo (wired), untested (from Synapse) ==\n"),
            "{text}"
        );
        assert!(
            text.contains("  brightness: 128 (0..255, default 128)\n"),
            "{text}"
        );
        assert!(text.contains("  zoom: error: not supported"), "{text}");
        assert!(f.log().iter().all(|l| !l.starts_with("set")));
    }

    #[test]
    fn dumps_a_bluetooth_device_read_only() {
        use crate::io::ble::fake::FakeGatt;
        use crate::proto::p30::cmd;
        let g = FakeGatt::default();
        g.answer(cmd::FIRMWARE, 0, &[1, 2, 0, 0]);
        g.answer(cmd::SERIAL, 0, b"XX0000F00000002");
        g.answer(cmd::BATTERY_LIST, 1, &[1]);
        g.answer(cmd::BATTERY, 1, &[0x92]);
        g.answer(cmd::CHARGING, 1, &[0]);
        let mut s = BleSession::with_io(by_pid(0x025b).unwrap(), Box::new(g.clone())).unwrap();
        let text = bluetooth(&mut s, &DumpOptions::default());
        assert!(s.is_read_only());
        assert!(
            text.starts_with(
                "== 1532:025B Razer BlackWidow V3 Pro (Bluetooth), untested (from Synapse) ==\n\
                 channel: GATT service {52401523-f97c-7f90-0e7f-6c6f4e36db1c}\n\
                 framing: 8-byte header, transaction id rolling (wrap 31), answer within 500 ms\n\
                 identity:\n  \
                 firmware: 1.2.0.0\n      \
                 > write 0000000000810000\n      \
                 < notify 000400000000000201020000\n"
            ),
            "{text}"
        );
        assert!(text.contains("  serial: ***********0002\n"), "{text}");
        assert!(!text.contains("58583030"), "the serial is masked: {text}");
        assert!(text.contains("capabilities:\n  battery: 57%\n"), "{text}");
        assert!(!text.contains("probe:"));
        // With --probe and --full-serial: every known read, the serial whole.
        let opts = DumpOptions {
            probe: true,
            full_serial: true,
        };
        let text = bluetooth(&mut s, &opts);
        assert!(text.contains("  serial: XX0000F00000002\n"), "{text}");
        assert!(text.contains("  probe 05/81: ok, data 92\n"), "{text}");
        assert!(
            text.contains("  probe 01/82: error: not supported"),
            "{text}"
        );
        // Only reads went out.
        assert!(g
            .writes()
            .iter()
            .all(|w| u8::from_str_radix(&w[10..12], 16).unwrap() & 0x80 != 0));
    }

    #[test]
    fn dumps_a_kitty_headset_read_only() {
        use crate::io::ble::GattReports;
        use crate::proto::kitty::fake::Headset;
        let hs = Headset::default();
        hs.value(0x02, &[1, 4, 0, 0]);
        hs.value(0x00, b"KITTY0123456789");
        hs.value(0x21, &[72]);
        hs.value(0x29, &[1]);
        hs.value(0x13, &[1]);
        hs.value(0x40, &[0]);
        hs.value(0x41, &[0x80]);
        let io = GattReports::new(Box::new(hs.clone()));
        let mut s =
            Session::with_io(by_pid(0x0530).unwrap(), Link::Bluetooth, Box::new(io)).unwrap();
        let text = session(&mut s, &DumpOptions::default());
        assert!(s.is_read_only());
        assert!(
            text.starts_with(
                "== 1532:0530 Razer Kraken BT Kitty Edition (Bluetooth), untested (from Synapse) ==\n\
                 framing: Kitty audio opcodes, write {416d0000-2d52-617a-6572-424c4501f40a}, \
                 notify {416d0001-2d52-617a-6572-424c4501f40a}; no transaction id, \
                 answer within 1000 ms\n\
                 identity:\n  \
                 firmware: 1.4.0.0\n      \
                 > out 020000\n      \
                 < in 02010401040000\n"
            ),
            "{text}"
        );
        assert!(text.contains("  serial: ***********6789\n"), "{text}");
        assert!(!text.contains("4b495454"), "the serial is masked: {text}");
        assert!(
            text.contains("capabilities:\n  battery: 72 %, charging\n"),
            "{text}"
        );
        assert!(text.contains("  EQ preset: amplified\n"), "{text}");
        assert!(text.contains("  EQ bands: error: "), "{text}");
        assert!(text.contains("  lighting effect: off\n"), "{text}");
        assert!(text.contains("  lighting brightness: 50 %\n"), "{text}");
        // Only reads went out, and nothing listens.
        assert!(hs.commands().iter().all(|c| c.ends_with("00 00")));
        assert!(!hs.is_listening());
    }

    #[test]
    fn dates() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(20_766), "2026-11-09");
        assert_eq!(civil(11_016), "2000-02-29");
    }
}
