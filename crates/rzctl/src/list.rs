//! `rzctl list`: the connected Razer devices, numbered for selectors. A
//! product connected through several links has one number and a line per
//! link, the one commands prefer first.

use rzproto::catalog::{HidChannel, Provenance, Status, TransportSpec};
use rzproto::io::ble;
use rzproto::proto::{kitty, p30};
use rzproto::CapKind;
use rzproto::{Found, Link};

use crate::select::{self, Row};
use crate::{outln, CliResult, Host, Io};

/// The link, and on a DualLink dongle that carries two devices, which one
/// the dongle calls primary.
fn link_name(f: &Found) -> String {
    let link = match f.link {
        Link::Wired => "wired",
        Link::Dongle => "dongle",
        Link::Bluetooth => "Bluetooth",
    };
    match f.shared.map(|s| s.primary) {
        None => link.into(),
        Some(Some(true)) => format!("{link} (DualLink primary)"),
        Some(Some(false)) => format!("{link} (DualLink secondary)"),
        Some(None) => format!("{link} (DualLink)"),
    }
}

fn status(f: &Found) -> String {
    match f.info {
        None => "unknown".into(),
        Some(i) if matches!(i.transport, TransportSpec::Unsupported(_)) => "not supported".into(),
        Some(i) => match (i.status, i.provenance) {
            (Status::Verified, _) => "verified".into(),
            (Status::FromSynapse, Provenance::ProductApp) => "untested".into(),
            (Status::FromSynapse, _) => "untested (inferred)".into(),
        },
    }
}

/// The collection commands go through, or why there is none.
fn channel(f: &Found) -> String {
    if let Some(TransportSpec::Unsupported(why)) = f.info.map(|i| i.transport) {
        return why.into();
    }
    if f.info.is_some_and(|i| i.transport == TransportSpec::Uvc) {
        return match rzproto::cap::camera::video_interface(f) {
            Some(c) => {
                c.mi.map_or_else(|| "UVC".into(), |mi| format!("UVC MI_{mi:02}"))
            }
            None => "no video interface".into(),
        };
    }
    if let Some(TransportSpec::Ble { framing, .. }) = f.info.map(|i| i.transport) {
        // The 8-byte-header GATT framing, else the Kitty headsets' audio opcodes.
        let name = p30::framing(framing).map_or(kitty::NAME, |p| p.name);
        return match ble::service_of(f) {
            Some(_) => format!("GATT, {name}"),
            None => "no GATT service (is it paired and connected?)".into(),
        };
    }
    if f.info.is_some_and(rzproto::cap::capture::is_ripsaw) {
        return match rzproto::cap::capture::collection(f) {
            Some(c) => match c.mi {
                Some(mi) => format!("MI_{mi:02} report 5A"),
                None => "HID report 5A".into(),
            },
            None => "no report 5A collection".into(),
        };
    }
    if f.info
        .is_some_and(|i| matches!(i.transport, TransportSpec::Serial { .. }))
    {
        use rzproto::io::serial;
        return match serial::port_of(f).and_then(|c| serial::port_name(&c.path)) {
            Some(name) => format!("serial {name}"),
            None => "no COM port".into(),
        };
    }
    if let Some(TransportSpec::Hid {
        channel: channel @ HidChannel::Kraken37,
        iface,
        ..
    }) = f.info.map(|i| i.transport)
    {
        // The collection the session would take: on the entry's
        // interface, else the best fit.
        let Some(fam) = rzproto::proto::family_channel(&channel) else {
            return "not supported yet".into();
        };
        let fits = f.candidates(&fam.shape);
        let c = fits
            .iter()
            .find(|c| iface.is_some() && c.mi == iface)
            .or(fits.first());
        return match c {
            Some(c) => match c.mi {
                Some(mi) => format!("MI_{mi:02} (Kraken reports)"),
                None => "HID (Kraken reports)".into(),
            },
            None => "no collection for the Kraken reports".into(),
        };
    }
    let chosen = match f.info.filter(|i| i.p25().is_none()) {
        Some(info) => {
            // Another wire family: the collections of its shape, the one
            // on the entry's interface first.
            let fam = match info.transport {
                TransportSpec::Hid { channel, .. } if select::talks(info, Some(CapKind::Audio)) => {
                    rzproto::proto::family_channel(&channel)
                }
                _ => None,
            };
            let Some(fam) = fam else {
                return "not the 90-byte report; not supported yet".into();
            };
            let fits = f.candidates(&fam.shape);
            fits.iter()
                .find(|c| info.iface().is_some_and(|i| c.mi == Some(i)))
                .or(fits.first())
                .copied()
        }
        None => f.channel(),
    };
    match chosen {
        Some(c) => {
            let mut s = match c.mi {
                Some(mi) => format!("MI_{mi:02}"),
                None => "HID".into(),
            };
            if let Some(col) = c.col {
                s.push_str(&format!(" COL{col:02}"));
            }
            // A guest talks through another device's dongle.
            if f.is_guest() {
                s.push_str(&format!(" of {:04X}", f.usb_pid()));
            }
            s
        }
        None => "no configuration collection".into(),
    }
}

/// The table, one line per link.
pub fn table(rows: &[Row]) -> Vec<[String; 6]> {
    let mut out = vec![[
        "#".to_string(),
        "device".into(),
        "PID".into(),
        "link".into(),
        "status".into(),
        "channel".into(),
    ]];
    for (i, row) in rows.iter().enumerate() {
        for (n, f) in row.links.iter().enumerate() {
            let (num, name) = if n == 0 {
                (format!("{}", i + 1), row.name())
            } else {
                (String::new(), String::new())
            };
            out.push([
                num,
                name,
                format!("{:04X}", f.pid),
                link_name(f),
                status(f),
                channel(f),
            ]);
        }
    }
    out
}

pub fn run(host: &mut dyn Host, io: &mut Io) -> CliResult {
    let rows = select::rows(host.devices()?);
    if rows.is_empty() {
        outln!(io, "no Razer device is connected");
        return Ok(());
    }
    let table = table(&rows);
    let mut width = [0usize; 6];
    for r in &table {
        for (w, c) in width.iter_mut().zip(r) {
            *w = (*w).max(c.chars().count());
        }
    }
    for r in &table {
        let mut line = format!("{:>w$}", r[0], w = width[0]);
        for (c, w) in r[1..].iter().zip(&width[1..]) {
            line.push_str("  ");
            line.push_str(&format!("{c:<w$}"));
        }
        outln!(io, "{}", line.trim_end());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rzproto::catalog::{by_pid, Guid};
    use rzproto::Collection;

    #[test]
    fn a_kraken_shows_the_collection_of_its_reports() {
        let col = |mi: u8, page: u16, output_len: u16, input_len: u16| Collection {
            path: format!("p{mi}"),
            mi: Some(mi),
            col: None,
            usage_page: page,
            usage: 1,
            input_len,
            output_len,
            feature_len: 0,
        };
        let f = Found {
            info: by_pid(0x0549),
            pid: 0x0549,
            link: Link::Wired,
            container: Some(Guid(1)),
            collections: vec![col(0, 0x000c, 0, 3), col(3, 0xff00, 37, 33)],
            shared: None,
        };
        assert_eq!(channel(&f), "MI_03 (Kraken reports)");
        let f = Found {
            collections: vec![col(0, 0x000c, 0, 3)],
            ..f
        };
        assert_eq!(channel(&f), "no collection for the Kraken reports");
    }
}
