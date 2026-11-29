//! Devices on Bluetooth LE: `status` and `battery` through the device's
//! GATT service (rzproto's `BleSession`, the 8-byte-header GATT framing).
//!
//! A device on Bluetooth has no 90-byte report channel, so these verbs open a
//! Bluetooth session instead of a [`rzproto::Session`] when the device is
//! connected only over Bluetooth ([`run`], called by `cmd::run`). With
//! its cable or dongle also connected, commands go through those as
//! before. The other settings are not reachable over Bluetooth yet.
//!
//! Every Bluetooth entry is untested.

use rzproto::{BleSession, Found};

use super::{line, wrong, Verb};
use crate::{failed, outln, CliError, CliResult, Host, Io};

/// The verbs that work over Bluetooth.
pub const NAMES: [&str; 2] = ["status", "battery"];

/// Whether a link is a device on Bluetooth rzctl can open.
pub fn is_ble(f: &Found) -> bool {
    f.info.is_some_and(rzproto::ble::talks)
}

/// Opens the first of `links` that is on Bluetooth and opens.
pub fn open(host: &mut dyn Host, links: &[&Found]) -> CliResult<BleSession> {
    let mut last = None;
    for f in links.iter().filter(|f| is_ble(f)) {
        match host.open_ble(f) {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    Err(last.map_or_else(
        || CliError::Failed("no Bluetooth device to open".into()),
        Into::into,
    ))
}

/// Everything rzctl reads over Bluetooth.
pub fn show(s: &mut BleSession, io: &mut Io) {
    outln!(io, "{:<15}{}", "connection", s.link());
    line(io, "firmware", s.firmware(), |f| f.to_string());
    line(io, "serial", s.serial(), |v| v);
    if s.has(rzproto::CapKind::Battery).is_some() {
        line(io, "battery", s.battery(), super::power::format_battery);
    }
}

/// A verb on a device connected only over Bluetooth.
pub fn run(
    host: &mut dyn Host,
    io: &mut Io,
    verb: &Verb,
    links: &[&Found],
    args: &[&str],
) -> CliResult {
    let name = links.first().map_or_else(String::new, |f| f.name());
    match verb.name {
        "status" | "battery" if !args.is_empty() => wrong(verb.name, args),
        "status" => {
            let mut s = open(host, links)?;
            show(&mut s, io);
            Ok(())
        }
        "battery" => {
            let mut s = open(host, links)?;
            outln!(io, "{}", super::power::format_battery(s.battery()?));
            Ok(())
        }
        v => failed(format!(
            "{v} is not available over Bluetooth yet; connect {name} with its cable or dongle \
             (over Bluetooth rzctl reads only {})",
            NAMES.join(" and ")
        )),
    }
}
