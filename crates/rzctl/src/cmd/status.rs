//! `status`: every setting of a device at once. Without a selector it
//! shows the mouse, or every device when no mouse is connected.

use rzproto::cap::audio::kitty;
use rzproto::cap::{identity, polling, power, profiles, sensor};
use rzproto::{CapKind, Category, Link, Session};

use super::{dpi, gamemode, lighting, line, Verb};
use crate::select::{self, Row};
use crate::{failed, outln, CliResult, Host, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "status",
    cap: None,
    args: "",
    help: |_| "everything below at once".into(),
    run,
}];

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return super::wrong("status", args);
    }
    show(s, io);
    Ok(())
}

/// The keyboard layout of `00/86` byte 0 (Synapse's enum, `0x80 |` the
/// same for Mac): the same grouping as rzproto's `KbdLayout`.
fn layout_name(code: u8) -> &'static str {
    match code & 0x7f {
        0 | 1 | 2 | 5 | 8 | 11 | 19 | 21 => "ansi",
        9 => "korean",
        12 => "japanese",
        _ => "iso",
    }
}

/// Prints every setting the device's entry has, one line each, in the
/// order the mouse and keyboard statuses always had.
pub fn show(s: &mut Session, io: &mut Io) {
    let info = s.info();
    let has = |k: CapKind| info.caps.iter().any(|c| c.kind() == k);
    outln!(io, "{:<15}{}", "connection", s.link());
    // The AIO cooler answers only its own 64-byte commands.
    if has(CapKind::Aio) {
        return super::aio::status(s, io);
    }
    // The Kitty Bluetooth headsets name themselves with their own
    // commands.
    if kitty::is_kitty(info) {
        line(io, "firmware", kitty::firmware(s), |f| f.to_string());
        line(io, "serial", kitty::serial(s), |v| v);
    } else {
        line(io, "firmware", identity::firmware(s), |f| f.to_string());
        // The HyperSpeed dongles that have settings of their own answer
        // with their own firmware too.
        if s.link() == Link::Dongle && (has(CapKind::DongleLeds) || has(CapKind::LinkQuality)) {
            line(io, "dongle fw", identity::dongle_firmware(s), |f| {
                f.to_string()
            });
        }
        line(io, "serial", identity::serial(s), |v| v);
    }
    if info.category == Category::Keyboard {
        line(io, "layout", identity::edition(s), |(l, _)| {
            layout_name(l).into()
        });
    }
    if has(CapKind::Battery) {
        line(
            io,
            "battery",
            power::battery(s),
            super::power::format_battery,
        );
    }
    if has(CapKind::Dpi) {
        line(io, "dpi stages", rzproto::cap::dpi::stages(s), |t| {
            dpi::format_stages(&t)
        });
    }
    if has(CapKind::Polling) {
        line(io, "polling", polling::rate(s), |hz| format!("{hz} Hz"));
    }
    if has(CapKind::Lighting) {
        lighting::status(s, io);
    }
    if has(CapKind::GameMode) {
        line(io, "game mode", rzproto::cap::gamemode::game_mode(s), |g| {
            gamemode::show(g)
        });
    }
    if let Some(&rzproto::catalog::Cap::Sleep { unit, .. }) = s.has(CapKind::Sleep) {
        line(io, "sleep", power::sleep(s), |v| {
            super::power::format_sleep(v, unit)
        });
    }
    if has(CapKind::Dim) {
        line(io, "dim", power::dim(s), super::power::format_minutes);
    }
    if has(CapKind::LowBattery) {
        line(io, "low battery", power::low_battery(s), |p| {
            format!("{p}%")
        });
    }
    super::power::status(s, io);
    if has(CapKind::Tracking) {
        line(
            io,
            "tracking",
            sensor::tracking(s),
            super::sensor::format_tracking,
        );
    }
    if has(CapKind::Rotation) {
        line(
            io,
            "rotation",
            sensor::rotation(s),
            super::sensor::format_rotation,
        );
    }
    if has(CapKind::DynamicSensitivity) {
        line(
            io,
            "dynamic sens.",
            sensor::dynamic_sensitivity(s),
            super::sensor::format_dynamic,
        );
    }
    if has(CapKind::Profiles) {
        line(io, "profile", profiles::active(s), |p| p.to_string());
        line(io, "profiles", profiles::list(s), |p| {
            p.iter().map(u8::to_string).collect::<Vec<_>>().join(" ")
        });
    }
    super::dongle::status(s, io);
    if has(CapKind::ChargeLimit) || has(CapKind::PowerBits) || has(CapKind::LaptopMisc) {
        super::laptop::status(s, io);
    }
    super::dock::status(s, io);
    if has(CapKind::Argb) {
        super::argb::status(s, io);
    }
    if has(CapKind::DeviceMode) {
        line(io, "device mode", identity::device_mode(s), |m| {
            super::identity::format_mode(m)
        });
    }
}

/// `rzctl` and `rzctl status` without a selector: the mouse, else every
/// device.
pub fn default(
    host: &mut dyn Host,
    io: &mut Io,
    rows: &[Row],
    link: Option<Link>,
    args: &[&str],
) -> CliResult {
    if !args.is_empty() {
        return super::wrong("status", args);
    }
    let on_link: Vec<(usize, &Row, Vec<&rzproto::Found>)> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r, select::on_link(r, link)))
        .filter(|(_, _, l)| !l.is_empty())
        .collect();
    if on_link.is_empty() {
        // target() says what is missing.
        select::target(rows, None, link, None)?;
        return failed("no Razer device to show");
    }
    if let Some((_, _, links)) = on_link
        .iter()
        .find(|(_, r, _)| r.category() == Some(Category::Mouse))
    {
        if links.iter().all(|f| super::ble::is_ble(f)) {
            let mut s = super::ble::open(host, links)?;
            super::ble::show(&mut s, io);
            return Ok(());
        }
        let mut s = super::open(host, links)?;
        show(&mut s, io);
        return Ok(());
    }
    for (n, (i, row, links)) in on_link.iter().enumerate() {
        if n > 0 {
            outln!(io);
        }
        outln!(io, "== #{} {} ==", i + 1, row.name());
        if links.iter().any(|f| super::camera::is_camera(f)) {
            match super::camera::open(host, links) {
                Ok(mut c) => super::camera::show_all(&mut c, io),
                Err(crate::CliError::Device(e)) => outln!(io, "{e}"),
                Err(e) => return Err(e),
            }
            continue;
        }
        if links.iter().all(|f| super::ble::is_ble(f)) {
            match super::ble::open(host, links) {
                Ok(mut s) => super::ble::show(&mut s, io),
                Err(crate::CliError::Device(e)) => outln!(io, "{e}"),
                Err(e) => return Err(e),
            }
            continue;
        }
        match super::open(host, links) {
            Ok(mut s) => show(&mut s, io),
            Err(crate::CliError::Device(e)) => outln!(io, "{e}"),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
