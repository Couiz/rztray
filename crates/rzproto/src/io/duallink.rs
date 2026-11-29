//! DualLink dongles: one receiver, one channel collection, two devices
//! (docs/protocol.md, section 1.8).
//!
//! A HyperSpeed DualLink receiver can carry a mouse and a keyboard at
//! once. Windows then sees one USB device, the PID of the dongle both are
//! paired to (the master), and both devices answer on its configuration
//! collection. The dongle forwards a request by its transaction id: bit 7
//! set goes to the keyboard (Synapse's `0x80 | n`), clear to the mouse
//! (`n`). Each logical device keeps the entry of its own dongle PID,
//! which already carries that id policy and the DualLink timing (25 ms,
//! five times the wired wait).
//!
//! Which devices a HyperSpeed receiver carries is only known by asking
//! it: 00/bf lists the paired PIDs and 00/c5 names the primary one. So
//! [`super::enumerate`] stays silent and [`discover`] asks, with reads
//! only. A Turret receiver (`0x0904`, `0x0A21`) always carries its mouse
//! and one keyboard, whose ids are `0xF0 | n`; [`turret`] adds that
//! keyboard during enumeration without any traffic.
//!
//! A device reached through another device's dongle (a guest, see
//! [`Shared`]) shares the dongle's channel collection and lock, and is
//! treated as untested whatever its own entry says.

use std::sync::Mutex;

use super::{Found, Shared};
use crate::catalog::{
    self, Category, DeviceInfo, DualLink, HidChannel, Link, P25Frame, Provenance, Status,
    TidPolicy, Timing, TransportSpec,
};
use crate::proto::p25::Command;
use crate::session::Session;
use crate::Result;

/// Multi-device wireless connection status v2: `[count, {status, PID
/// BE16} x count]`.
pub const DEVICES: Command = Command::new(0x00, 0xbf, 80);
/// The primary device: `[kind (1 mouse, 2 keyboard), PID BE16]`.
pub const PRIMARY: Command = Command::new(0x00, 0xc5, 3);

/// The transaction ids of the keyboard on a Turret receiver.
pub const TURRET_KEYBOARD_TID: TidPolicy = TidPolicy::Rolling { or: 0xf0, wrap: 31 };

/// No device: a PID a dongle may list in an empty slot.
const NO_PID: [u16; 2] = [0x0000, 0xffff];

/// One device a HyperSpeed dongle names in its 00/bf answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paired {
    pub pid: u16,
    /// The connection status byte, as the dongle sends it.
    pub status: u8,
}

/// The 00/c5 answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Primary {
    /// 1 a mouse, 2 a keyboard.
    pub kind: u8,
    pub pid: u16,
}

/// What a HyperSpeed dongle said about the devices it carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pairing {
    pub devices: Vec<Paired>,
    /// `None` when the dongle did not answer 00/c5.
    pub primary: Option<Primary>,
}

/// Parses the arguments of a 00/bf answer. A count beyond the frame is cut
/// to what fits.
pub fn parse_devices(data: &[u8]) -> Vec<Paired> {
    let Some((&count, rest)) = data.split_first() else {
        return Vec::new();
    };
    rest.as_chunks::<3>()
        .0
        .iter()
        .take(count as usize)
        .map(|&[status, hi, lo]| Paired {
            status,
            pid: u16::from_be_bytes([hi, lo]),
        })
        .collect()
}

/// Parses the arguments of a 00/c5 answer.
pub fn parse_primary(data: &[u8]) -> Option<Primary> {
    match *data {
        [kind, hi, lo, ..] => Some(Primary {
            kind,
            pid: u16::from_be_bytes([hi, lo]),
        }),
        _ => None,
    }
}

/// Asks the dongle behind `s` which devices it carries: 00/bf, then
/// 00/c5. Both are reads. A dongle that answers the first but not the
/// second has no primary.
pub fn query(s: &mut Session) -> Result<Pairing> {
    let devices = parse_devices(&s.query(DEVICES, &[], 1)?);
    let primary = s
        .query(PRIMARY, &[], 3)
        .ok()
        .and_then(|d| parse_primary(&d));
    Ok(Pairing { devices, primary })
}

/// The logical devices of the HyperSpeed dongle `dongle`, given what it
/// said: the dongle's own device first, then one guest per other PID it
/// names, each with its own entry (when the catalog has the PID) and the
/// dongle's collections. Without another device, `dongle` comes back
/// unchanged.
pub fn split(dongle: &Found, pairing: &Pairing) -> Vec<Found> {
    let usb = dongle.usb_pid();
    let primary = |pid: u16| pairing.primary.map(|p| p.pid == pid);
    let mut guests: Vec<Found> = Vec::new();
    for d in &pairing.devices {
        if NO_PID.contains(&d.pid) || d.pid == usb || guests.iter().any(|g| g.pid == d.pid) {
            continue;
        }
        guests.push(Found {
            info: catalog::by_pid(d.pid),
            pid: d.pid,
            link: Link::Dongle,
            container: dongle.container,
            collections: dongle.collections.clone(),
            shared: Some(Shared {
                dongle: usb,
                guest: true,
                primary: primary(d.pid),
            }),
        });
    }
    let mut host = dongle.clone();
    if !guests.is_empty() {
        host.shared = Some(Shared {
            dongle: usb,
            guest: false,
            primary: primary(usb),
        });
    }
    std::iter::once(host).chain(guests).collect()
}

/// Whether `found` is a HyperSpeed DualLink dongle not asked yet.
fn askable(found: &Found) -> bool {
    found.shared.is_none()
        && found.link == Link::Dongle
        && found.info.is_some_and(|i| i.pid == found.pid)
        && catalog::dual_link(found.pid) == Some(DualLink::HyperSpeed)
}

/// Asks every HyperSpeed DualLink dongle in `found` which devices it
/// carries ([`query`], read-only), opening it with `open`, and adds the
/// second device of each ([`split`]). A dongle that cannot be opened or
/// does not answer stays as it was. Every other device is left alone.
pub fn discover(found: Vec<Found>, open: &mut dyn FnMut(&Found) -> Result<Session>) -> Vec<Found> {
    let mut out = Vec::with_capacity(found.len());
    for f in found {
        if askable(&f) {
            let pairing = open(&f).and_then(|mut s| {
                s.set_read_only(true);
                query(&mut s)
            });
            if let Ok(p) = pairing {
                out.extend(split(&f, &p));
                continue;
            }
        }
        out.push(f);
    }
    out
}

/// Adds the keyboard of every Turret receiver in `found` after it. Needs
/// no traffic: the catalog says which keyboard the receiver carries.
pub fn turret(found: Vec<Found>) -> Vec<Found> {
    let mut out = Vec::with_capacity(found.len());
    for mut f in found {
        let keyboard = match (catalog::dual_link(f.pid), f.info, f.shared) {
            (Some(DualLink::Turret { keyboard }), Some(dongle), None) if dongle.pid == f.pid => {
                turret_keyboard(dongle, keyboard)
            }
            _ => None,
        };
        let Some(kbd) = keyboard else {
            out.push(f);
            continue;
        };
        f.shared = Some(Shared {
            dongle: f.pid,
            guest: false,
            primary: None,
        });
        let guest = Found {
            info: Some(kbd),
            shared: Some(Shared {
                dongle: f.pid,
                guest: true,
                primary: None,
            }),
            ..f.clone()
        };
        out.push(f);
        out.push(guest);
    }
    out
}

/// The entry of the keyboard of product `keyboard` on the Turret receiver
/// `dongle`: the keyboard's settings, the receiver's PID and interface,
/// ids `0xF0 | n` and the DualLink timing. Built once per receiver.
pub fn turret_keyboard(dongle: &DeviceInfo, keyboard: u16) -> Option<&'static DeviceInfo> {
    static BUILT: Mutex<Vec<&'static DeviceInfo>> = Mutex::new(Vec::new());
    let kbd = catalog::links(keyboard).find(|d| d.p25().is_some())?;
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = built
        .iter()
        .find(|d| d.pid == dongle.pid && d.product == kbd.product)
    {
        return Some(d);
    }
    let entry: &'static DeviceInfo = Box::leak(Box::new(DeviceInfo {
        pid: dongle.pid,
        name: kbd.name,
        product: kbd.product,
        category: kbd.category,
        link: Link::Dongle,
        status: Status::FromSynapse,
        // The channel comes from the receiver's family, not the keyboard's
        // own app.
        provenance: Provenance::Family,
        transport: TransportSpec::Hid {
            iface: dongle.iface(),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TURRET_KEYBOARD_TID,
                timing: Timing::DUALLINK,
            },
            aux: None,
        },
        caps: kbd.caps,
        lock: None,
    }));
    built.push(entry);
    Some(entry)
}

/// Whether requests with `info`'s transaction ids reach a device of
/// `info`'s kind through a DualLink dongle: bit 7 set for a keyboard,
/// clear for a mouse. Anything else is not opened as a guest.
pub fn reachable(info: &DeviceInfo) -> bool {
    let Some((_, tid, _)) = info.p25() else {
        return false;
    };
    let bit7 = match tid {
        TidPolicy::Fixed(t) => t & 0x80 != 0,
        TidPolicy::Rolling { or, .. } => or & 0x80 != 0,
        TidPolicy::PerGroup(..) => return false,
    };
    match info.category {
        Category::Mouse => !bit7,
        Category::Keyboard | Category::Keypad => bit7,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{by_pid, Guid};
    use crate::io::fake::FakeDevice;
    use crate::io::{Collection, FeatureIo};
    use crate::Error;

    /// A Viper V3 Pro dongle (a mouse's DualLink dongle).
    const MOUSE_DONGLE: u16 = 0x00c1;
    /// A BlackWidow V4 Low-profile HyperSpeed dongle (a keyboard's).
    const KBD_DONGLE: u16 = 0x02c9;

    fn found(pid: u16) -> Found {
        let info = by_pid(pid);
        let mi = info.and_then(|i| i.iface()).unwrap_or(0);
        Found {
            info,
            pid,
            link: info.map_or(Link::Wired, |i| i.link),
            container: Some(Guid(5)),
            collections: vec![Collection {
                path: format!("dongle-{pid:04x}"),
                mi: Some(mi),
                col: None,
                usage_page: 1,
                usage: 2,
                input_len: 0,
                output_len: 0,
                feature_len: 91,
            }],
            shared: None,
        }
    }

    /// A dongle carrying the mouse (primary) and the keyboard.
    fn paired_fake() -> FakeDevice {
        let fake = FakeDevice::default();
        fake.answer(0x00, 0xbf, &[2, 1, 0x00, 0xc1, 1, 0x02, 0xc9]);
        fake.answer(0x00, 0xc5, &[1, 0x00, 0xc1]);
        fake
    }

    fn open_on(fake: &FakeDevice) -> impl FnMut(&Found) -> Result<Session> + '_ {
        move |f: &Found| {
            Session::open_with(f, f.info.unwrap(), &mut |_| {
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })
        }
    }

    #[test]
    fn the_catalog_marks_the_dongles() {
        assert_eq!(catalog::dual_link(MOUSE_DONGLE), Some(DualLink::HyperSpeed));
        assert_eq!(catalog::dual_link(KBD_DONGLE), Some(DualLink::HyperSpeed));
        assert_eq!(
            catalog::dual_link(0x0904),
            Some(DualLink::Turret { keyboard: 0x023e })
        );
        // The verified devices are not DualLink dongles.
        for pid in [0x00e5, 0x00e6, 0x025a, 0x025c] {
            assert_eq!(catalog::dual_link(pid), None);
        }
        // Every DualLink dongle is a dongle entry with the DualLink timing
        // (or longer) and ids that reach its own kind of device.
        for d in catalog::all().filter(|d| catalog::dual_link(d.pid).is_some()) {
            let who = format!("{:04x} {}", d.pid, d.name);
            assert_eq!(d.link, Link::Dongle, "{who}");
            assert!(!d.is_verified(), "{who}");
            let (_, _, t) = d.p25().unwrap();
            assert!(
                t.first_ms >= 25 && t.step_ms >= 25 && t.attempts >= 60,
                "{who}: {t:?}"
            );
            assert!(reachable(d), "{who}");
        }
        // Keyboard dongles set bit 7, mouse dongles do not.
        let kbd = by_pid(KBD_DONGLE).unwrap().p25().unwrap();
        assert_eq!(kbd.1, TidPolicy::Rolling { or: 0x80, wrap: 31 });
        assert_eq!(kbd.2, Timing::DUALLINK);
        let mouse = by_pid(MOUSE_DONGLE).unwrap().p25().unwrap();
        assert_eq!(mouse.1, TidPolicy::Rolling { or: 0, wrap: 31 });
        assert_eq!(mouse.2, Timing::DUALLINK);
    }

    #[test]
    fn parses_the_answers() {
        assert_eq!(
            parse_devices(&[2, 1, 0x00, 0xc1, 0, 0x02, 0xc9, 9, 9, 9]),
            [
                Paired {
                    pid: 0x00c1,
                    status: 1
                },
                Paired {
                    pid: 0x02c9,
                    status: 0
                }
            ]
        );
        // A count beyond the data is cut.
        assert_eq!(parse_devices(&[200, 1, 0x00, 0xc1]).len(), 1);
        assert!(parse_devices(&[]).is_empty());
        assert_eq!(
            parse_primary(&[2, 0x02, 0xc9]),
            Some(Primary {
                kind: 2,
                pid: 0x02c9
            })
        );
        assert_eq!(parse_primary(&[2]), None);
    }

    #[test]
    fn splits_one_dongle_into_two_devices() {
        let dongle = found(MOUSE_DONGLE);
        let pairing = Pairing {
            devices: vec![
                Paired {
                    pid: 0x00c1,
                    status: 1,
                },
                Paired {
                    pid: 0xffff,
                    status: 0,
                },
                Paired {
                    pid: 0x02c9,
                    status: 1,
                },
                Paired {
                    pid: 0x02c9,
                    status: 1,
                },
            ],
            primary: Some(Primary {
                kind: 1,
                pid: 0x00c1,
            }),
        };
        let both = split(&dongle, &pairing);
        assert_eq!(both.len(), 2);
        let (host, guest) = (&both[0], &both[1]);
        assert_eq!(host.pid, MOUSE_DONGLE);
        assert_eq!(
            host.shared,
            Some(Shared {
                dongle: MOUSE_DONGLE,
                guest: false,
                primary: Some(true)
            })
        );
        assert_eq!(guest.pid, KBD_DONGLE);
        assert_eq!(guest.usb_pid(), MOUSE_DONGLE);
        assert_eq!(guest.info.unwrap().category, Category::Keyboard);
        assert_eq!(guest.shared.unwrap().primary, Some(false));
        assert!(guest.is_guest() && !host.is_guest());
        assert_eq!(guest.container, host.container);
        // The guest goes through the dongle's collection, chosen with the
        // dongle's interface hint.
        assert_eq!(guest.channel(), host.channel());
        assert_eq!(guest.channel_entry().unwrap().pid, MOUSE_DONGLE);

        // A dongle alone stays as it was.
        let alone = Pairing {
            devices: vec![Paired {
                pid: 0x00c1,
                status: 1,
            }],
            primary: None,
        };
        assert_eq!(split(&dongle, &alone), [dongle]);
    }

    #[test]
    fn discovery_asks_with_reads_and_shares_the_collection() {
        let fake = paired_fake();
        let mut opened = Vec::new();
        let devices = vec![found(0x00e5), found(MOUSE_DONGLE)];
        let mut open = open_on(&fake);
        let out = discover(devices, &mut |f| {
            opened.push(f.pid);
            open(f)
        });
        // Only the DualLink dongle was opened and asked.
        assert_eq!(opened, [MOUSE_DONGLE]);
        assert_eq!(
            out.iter().map(|f| f.pid).collect::<Vec<_>>(),
            [0x00e5, MOUSE_DONGLE, KBD_DONGLE]
        );
        let sent = fake.sent();
        assert_eq!(
            sent.iter().map(|r| (r.class, r.id)).collect::<Vec<_>>(),
            [(0x00, 0xbf), (0x00, 0xc5)]
        );
        // The mouse dongle's own ids: bit 7 clear.
        assert_eq!(sent[0].transaction_id, 0);
        assert_eq!(sent[1].transaction_id, 1);
        fake.clear_log();

        // Both logical devices talk over the one collection; the dongle
        // tells them apart by bit 7 of the id.
        let mut open = open_on(&fake);
        let mut mouse = open(&out[1]).unwrap();
        let mut kbd = open(&out[2]).unwrap();
        assert_eq!(mouse.p25_engine().unwrap().timing, Timing::DUALLINK);
        assert_eq!(kbd.p25_engine().unwrap().timing, Timing::DUALLINK);
        let battery = Command::new(0x07, 0x80, 2);
        for _ in 0..2 {
            mouse.query(battery, &[], 2).unwrap();
            kbd.query(battery, &[], 2).unwrap();
        }
        let tids: Vec<u8> = fake.sent().iter().map(|r| r.transaction_id).collect();
        assert_eq!(tids, [0x00, 0x80, 0x01, 0x81]);
        assert_eq!(mouse.channel(), kbd.channel());
        assert_eq!(kbd.pid(), KBD_DONGLE);
        assert_eq!(kbd.shared().unwrap().dongle, MOUSE_DONGLE);
        // A guest is never treated as verified.
        assert!(!kbd.is_verified());
    }

    #[test]
    fn a_dongle_that_does_not_answer_stays_one_device() {
        let fake = FakeDevice::default();
        fake.status(0x00, 0xbf, 5);
        let out = discover(vec![found(MOUSE_DONGLE)], &mut open_on(&fake));
        assert_eq!(out, [found(MOUSE_DONGLE)]);

        let out = discover(vec![found(MOUSE_DONGLE)], &mut |_| Err(Error::NotFound));
        assert_eq!(out, [found(MOUSE_DONGLE)]);

        // No primary: both devices, the roles unknown.
        let fake = paired_fake();
        fake.status(0x00, 0xc5, 5);
        let out = discover(vec![found(MOUSE_DONGLE)], &mut open_on(&fake));
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].shared.unwrap().primary, None);
    }

    #[test]
    fn a_keyboard_dongle_carries_a_mouse() {
        // The keyboard's dongle is the master: it asks with bit 7 set, and
        // the mouse it carries talks without.
        let fake = FakeDevice::default();
        fake.answer(0x00, 0xbf, &[2, 1, 0x02, 0xc9, 1, 0x00, 0xc1]);
        fake.answer(0x00, 0xc5, &[2, 0x02, 0xc9]);
        let out = discover(vec![found(KBD_DONGLE)], &mut open_on(&fake));
        assert_eq!(
            out.iter().map(|f| f.pid).collect::<Vec<_>>(),
            [KBD_DONGLE, MOUSE_DONGLE]
        );
        assert_eq!(out[0].shared.unwrap().primary, Some(true));
        let asked: Vec<u8> = fake.sent().iter().map(|r| r.transaction_id).collect();
        assert_eq!(asked, [0x80, 0x81]);
        fake.clear_log();
        let mut mouse = open_on(&fake)(&out[1]).unwrap();
        mouse.query(Command::new(0x07, 0x80, 2), &[], 2).unwrap();
        assert_eq!(fake.sent()[0].transaction_id, 0x00);
        // The mouse goes through the keyboard dongle's interface.
        assert_eq!(out[1].channel(), out[0].channel());
    }

    #[test]
    fn guests_that_the_ids_cannot_reach_are_not_opened() {
        // A wired keyboard entry has bit 7 clear: its requests would go to
        // the mouse.
        let fake = paired_fake();
        let guest = split(
            &found(MOUSE_DONGLE),
            &Pairing {
                devices: vec![Paired {
                    pid: 0x023e,
                    status: 1,
                }],
                primary: None,
            },
        )
        .remove(1);
        assert!(guest.is_guest());
        assert!(matches!(open_on(&fake)(&guest), Err(Error::Unsupported(_))));
        // Nor is the stand-in for an unknown PID.
        assert!(!reachable(&crate::session::UNKNOWN_P25));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn a_turret_receiver_carries_its_keyboard() {
        let out = turret(vec![found(0x00c1), found(0x0904)]);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], found(0x00c1));
        let (mouse, kbd) = (&out[1], &out[2]);
        assert_eq!(mouse.info.unwrap().category, Category::Mouse);
        assert!(!mouse.is_guest() && kbd.is_guest());
        let k = kbd.info.unwrap();
        assert_eq!((kbd.pid, k.pid, k.product), (0x0904, 0x0904, 0x023e));
        assert_eq!(k.category, Category::Keyboard);
        assert_eq!(k.link, Link::Dongle);
        assert_eq!(k.name, by_pid(0x023e).unwrap().name);
        assert_eq!(k.caps, by_pid(0x023e).unwrap().caps);
        assert_eq!(k.iface(), by_pid(0x0904).unwrap().iface());
        assert_eq!(
            k.p25().unwrap(),
            (P25Frame::STANDARD, TURRET_KEYBOARD_TID, Timing::DUALLINK)
        );
        // Built once.
        assert!(std::ptr::eq(
            k,
            turret_keyboard(by_pid(0x0904).unwrap(), 0x023e).unwrap()
        ));
        // Asked again, nothing more is added.
        assert_eq!(turret(out.clone()), out);

        // Mouse ids n, keyboard ids 0xF0 | n, over one collection.
        let fake = FakeDevice::default();
        let mut open = open_on(&fake);
        let mut m = open(mouse).unwrap();
        let mut k = open(kbd).unwrap();
        let battery = Command::new(0x07, 0x80, 2);
        m.query(battery, &[], 2).unwrap();
        k.query(battery, &[], 2).unwrap();
        k.query(battery, &[], 2).unwrap();
        let tids: Vec<u8> = fake.sent().iter().map(|r| r.transaction_id).collect();
        assert_eq!(tids, [0x00, 0xf0, 0xf1]);
        assert_eq!(k.p25_engine().unwrap().timing, Timing::DUALLINK);
    }
}
