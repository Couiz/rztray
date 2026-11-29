//! Command verbs: each names the capability it needs and runs over a
//! [`Session`] through rzproto's capability modules.
//!
//! One file per capability family holds that family's verbs (`dpi.rs`:
//! `dpi`, `stages`, `stage`), so a new family adds its file and one line in
//! [`verbs`]. A verb's `help` describes it with the ranges of the device's
//! entry, for `rzctl SELECTOR help`.
//!
//! On untested entries a write needs a successful read of the same
//! setting first (rzproto's write-after-read rule); the verbs read before
//! they write and print the old value ([`was`]). Verified devices get
//! exactly the requests they always got.

use rzproto::catalog::Cap;
use rzproto::{CapKind, Link, Session};

use crate::select::{self, entry};
use crate::{outln, usage, CliError, CliResult, Host, Io};

mod aio;
mod analog;
mod argb;
mod audio;
pub mod ble;
mod buttons;
pub mod camera;
mod capture;
mod controller;
mod dock;
mod dongle;
mod dpi;
mod fans;
mod gamemode;
mod haptics;
mod identity;
mod keys;
mod laptop;
mod lighting;
mod oled;
mod polling;
mod power;
mod profiles;
mod raw;
mod scroll;
mod sensor;
mod status;
mod thermal;

/// Runs a verb on an open device with its arguments.
pub type Run = fn(&mut Session, &[&str], &mut Io) -> CliResult;

/// One command verb.
pub struct Verb {
    pub name: &'static str,
    /// The capability the device needs; `None`: any device rzctl can
    /// open.
    pub cap: Option<CapKind>,
    /// The arguments, for help.
    pub args: &'static str,
    /// What the verb does, with the capability's ranges when it has one.
    /// Empty: the device's capability lacks the verb's feature, so device
    /// help leaves the verb out.
    pub help: fn(Option<&Cap>) -> String,
    pub run: Run,
}

/// Every verb, in the order `help` lists them.
pub fn verbs() -> impl Iterator<Item = &'static Verb> {
    [
        status::VERBS,
        power::BATTERY,
        dpi::VERBS,
        polling::VERBS,
        lighting::VERBS,
        gamemode::VERBS,
        power::VERBS,
        sensor::VERBS,
        scroll::VERBS,
        buttons::VERBS,
        dongle::VERBS,
        profiles::VERBS,
        keys::VERBS,
        analog::VERBS,
        oled::VERBS,
        laptop::VERBS,
        thermal::VERBS,
        audio::VERBS,
        fans::VERBS,
        haptics::VERBS,
        aio::VERBS,
        controller::VERBS,
        dock::VERBS,
        argb::VERBS,
        camera::VERBS,
        capture::VERBS,
        identity::VERBS,
        raw::VERBS,
    ]
    .into_iter()
    .flatten()
}

pub fn find(name: &str) -> Option<&'static Verb> {
    verbs().find(|v| v.name == name)
}

/// Errors that mean "try the device's next link".
fn try_next(e: &rzproto::Error) -> bool {
    matches!(e, rzproto::Error::NotFound | rzproto::Error::Unsupported(_))
}

/// Opens the first of `links` that opens; an error that is not about the
/// link (a lock timeout) stops there.
pub fn open(host: &mut dyn Host, links: &[&rzproto::Found]) -> CliResult<Session> {
    let mut last = None;
    for f in links {
        let Some(info) = entry(f) else {
            last = Some(rzproto::Error::Unsupported(format!(
                "{} has no collection rzctl can talk to",
                f.name()
            )));
            continue;
        };
        match host.open(f, info) {
            Ok(s) => return Ok(s),
            Err(e) if try_next(&e) => last = Some(e),
            Err(e) => return Err(e.into()),
        }
    }
    Err(last.map_or_else(|| CliError::Failed("nothing to open".into()), Into::into))
}

/// Runs `verb` on the device `selector` names, else on the first one with
/// its capability.
pub fn run(
    host: &mut dyn Host,
    io: &mut Io,
    verb: &Verb,
    selector: Option<&str>,
    link: Option<Link>,
    args: &[&str],
) -> CliResult {
    let rows = select::rows(host.devices()?);
    if verb.name == "status" && selector.is_none() {
        return status::default(host, io, &rows, link, args);
    }
    let t = select::target(&rows, selector, link, verb.cap)?;
    // A camera has no 90-byte report session: its verb opens the camera.
    if verb.cap == Some(CapKind::Camera) {
        return camera::run(host, io, &t.links, args);
    }
    // Nor has a device that is connected only over Bluetooth.
    if t.links.iter().all(|f| ble::is_ble(f)) {
        return ble::run(host, io, verb, &t.links, args);
    }
    let mut s = open(host, &t.links)?;
    (verb.run)(&mut s, args, io)
}

// ---- shared by the verb files ---------------------------------------------------

/// The wrong-arguments error of a verb.
pub fn wrong(verb: &str, args: &[&str]) -> CliResult {
    let mut words = vec![verb];
    words.extend_from_slice(args);
    usage(format!(
        "unknown command or wrong arguments: {}",
        words.join(" ")
    ))
}

/// A value the device would refuse, refused before sending (exit code 1,
/// as when rzproto refuses it).
pub fn invalid<T>(msg: impl Into<String>) -> CliResult<T> {
    Err(CliError::Device(rzproto::Error::InvalidArgument(
        msg.into(),
    )))
}

pub fn parse_num<T: std::str::FromStr>(s: &str, what: &str) -> CliResult<T> {
    s.parse().or_else(|_| usage(format!("invalid {what}: {s}")))
}

/// A percentage: `40` or `40%`.
pub fn parse_percent(s: &str) -> CliResult<u8> {
    parse_num(s.trim_end_matches('%'), "percent")
}

pub fn parse_hex(s: &str) -> CliResult<u8> {
    u8::from_str_radix(s.trim_start_matches("0x"), 16)
        .or_else(|_| usage(format!("invalid hex byte: {s}")))
}

pub fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// Before a write to an untested device: reads the setting (the
/// write-after-read rule needs it) and prints the value it had. Does
/// nothing on verified devices, so their traffic is unchanged.
pub fn was<T>(
    s: &mut Session,
    io: &mut Io,
    read: impl FnOnce(&mut Session) -> rzproto::Result<T>,
    show: impl FnOnce(T) -> String,
) -> CliResult {
    if !s.is_verified() {
        let old = read(s)?;
        outln!(io, "was: {}", show(old));
    }
    Ok(())
}

/// Prints `label: value`, or the error in its place, so one unsupported
/// query does not hide the rest of a status.
pub fn line<T>(io: &mut Io, label: &str, r: rzproto::Result<T>, f: impl FnOnce(T) -> String) {
    match r {
        Ok(v) => outln!(io, "{label:<15}{}", f(v)),
        Err(e) => outln!(io, "{label:<15}? ({e})"),
    }
}

/// The capability of `kind` in an entry.
pub fn cap_of(info: &rzproto::DeviceInfo, kind: CapKind) -> Option<&'static Cap> {
    info.caps.iter().find(|c| c.kind() == kind)
}

/// A verb's help for one device entry and its capability of the verb's
/// kind. Audio verbs ask with the entry: models of one family may share
/// a capability but not their settings; so does `frame`, which needs the
/// entry's frame collection. Empty: the entry lacks the verb's feature.
pub fn entry_help(v: &Verb, info: &'static rzproto::DeviceInfo, cap: &'static Cap) -> String {
    if v.cap == Some(CapKind::Audio) {
        audio::entry_help(v.name, info).unwrap_or_default()
    } else if v.name == "frame" {
        lighting::frame_help(info)
    } else {
        (v.help)(Some(cap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verb_names_are_unique_and_not_selectors() {
        let names: Vec<&str> = verbs().map(|v| v.name).collect();
        for (i, n) in names.iter().enumerate() {
            assert!(!names[i + 1..].contains(n), "{n} twice");
            // `camera` is both; the verb wins, and it goes to a camera
            // anyway.
            if *n != "camera" {
                assert!(select::category_word(n).is_none(), "{n} is also a category");
            }
            assert!(!matches!(*n, "list" | "dump" | "help"));
        }
        // Every verb of the two-device rzctl is still there.
        for v in [
            "status",
            "battery",
            "dpi",
            "stages",
            "stage",
            "poll",
            "sleep",
            "low-battery",
            "tracking",
            "rotation",
            "dynamic",
            "button",
            "leds",
            "mode",
            "raw",
            "brightness",
            "effect",
            "game-mode",
            "dim",
            "profile",
            "key",
            "keys",
        ] {
            assert!(find(v).is_some(), "{v}");
        }
    }
}
