//! Docks and chargers (mouse docks, the charging pad, and the receiver
//! family: docks and dongles with a receiver inside, which list the
//! devices paired with them). The [`DockMask`]
//! features:
//!
//! - `CHARGE_STATUS`: the charging state of the device on the dock
//!   (`00/bb`, read only).
//! - `LED_SYNC`: the dock's LED follows the docked device (`03/0f`,
//!   read with `03/8f`).
//! - `CHARGING_EFFECT`: the charging lighting effect on or off (`03/10`,
//!   read with `03/90`). openrazer calls this the dock's "charge type".
//! - `PAIRED`: the devices paired with the receiver inside (`00/bf`,
//!   read only).
//!
//! Layouts: docs/protocol.md section 3.17. None of this has been
//! tried on a dock yet. Known gaps:
//!
//! - The codes of the charging state are not decoded anywhere in Synapse;
//!   we show the raw byte.
//! - No product app calls the LED sync, so its LED class and LED id are
//!   not known. We use LED class 1 (the persistent store, as every other
//!   class 03 LED command Synapse sends) and the entry's lighting region
//!   (15, "dock", on the receiver docks), else 0 ("all").
//! - The status byte of each paired slot is not decoded by Synapse
//!   either; the wireless-change event uses 3 for "powered on".
//!
//! Pairing (`00/41` pairing mode, `00/42` unpair, `00/46` scan) is left
//! out on purpose: rzproto does not pair new receivers. On the receiver
//! family those are also the commands whose transaction id drops the
//! `0xE0` bits; the catalog's [`crate::catalog::TidPolicy::PerGroup`]
//! entry says so, and every command here goes out with `0xE0 | counter`.
//!
//! The battery-level and charging lighting effects Synapse paints on a
//! dock are computed on the host and are not settings of the dock: not
//! here (docs/devices.md, "Not done, by design").

use super::{CapKind, Readings, SettingKey};
use crate::catalog::{Cap, DockMask};
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const CHARGE_STATUS_GET: Command = Command::new(0x00, 0xbb, 1);
    pub const PAIRED_GET: Command = Command::new(0x00, 0xbf, 80);
    pub const LED_SYNC_SET: Command = Command::new(0x03, 0x0f, 3);
    pub const LED_SYNC_GET: Command = Command::new(0x03, 0x8f, 3);
    pub const CHARGING_EFFECT_SET: Command = Command::new(0x03, 0x10, 1);
    pub const CHARGING_EFFECT_GET: Command = Command::new(0x03, 0x90, 1);
}

/// The LED class of the LED sync commands: the persistent store.
const LED_CLASS: u8 = 0x01;

/// A slot of the paired list with no device in it.
pub const EMPTY_SLOT: u16 = 0xffff;

// ---- values ---------------------------------------------------------------------

/// One slot of the receiver's paired list (`00/bf`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedSlot {
    /// The slot's status byte, undecoded.
    pub status: u8,
    /// The paired device's product id, [`EMPTY_SLOT`] when there is none.
    pub pid: u16,
}

impl PairedSlot {
    pub fn is_empty(self) -> bool {
        self.pid == EMPTY_SLOT
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// The reply is `[status]`.
pub(crate) fn charge_status_bb(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::CHARGE_STATUS_GET, &[], 1)?[0])
}

/// The reply is `[count, (status, pid_hi, pid_lo) x count]`.
pub(crate) fn paired_bf(s: &mut Session) -> Result<Vec<PairedSlot>> {
    let d = s.query(cmd::PAIRED_GET, &[], 1)?;
    decode_paired(&d)
}

fn decode_paired(d: &[u8]) -> Result<Vec<PairedSlot>> {
    let count = d[0] as usize;
    if 1 + 3 * count > d.len() {
        return Err(Error::Unexpected {
            cmd: cmd::PAIRED_GET,
            data: d.to_vec(),
        });
    }
    let (slots, _) = d[1..1 + 3 * count].as_chunks::<3>();
    Ok(slots
        .iter()
        .map(|&[status, hi, lo]| PairedSlot {
            status,
            pid: u16::from_be_bytes([hi, lo]),
        })
        .collect())
}

/// The request is `[class, led]`, the reply `[class, led, enabled]`.
pub(crate) fn led_sync_8f(s: &mut Session, led: u8) -> Result<bool> {
    Ok(s.query(cmd::LED_SYNC_GET, &[LED_CLASS, led, 0], 3)?[2] != 0)
}

pub(crate) fn set_led_sync_0f(s: &mut Session, led: u8, on: bool) -> Result<()> {
    s.command(cmd::LED_SYNC_SET, &[LED_CLASS, led, on as u8])
        .map(drop)
}

/// The reply is `[enabled]`.
pub(crate) fn charging_effect_90(s: &mut Session) -> Result<bool> {
    Ok(s.query(cmd::CHARGING_EFFECT_GET, &[], 1)?[0] != 0)
}

pub(crate) fn set_charging_effect_10(s: &mut Session, on: bool) -> Result<()> {
    s.command(cmd::CHARGING_EFFECT_SET, &[on as u8]).map(drop)
}

// ---- the session API ------------------------------------------------------------

/// The setting of one [`DockMask`] feature: the feature's bit.
const fn key(f: DockMask) -> SettingKey {
    SettingKey::new(CapKind::Dock, f.0)
}

/// The entry's dock features.
pub fn features(s: &Session) -> Result<DockMask> {
    let Cap::Dock { features } = *s.need(CapKind::Dock)? else {
        unreachable!()
    };
    Ok(features)
}

/// Whether the entry has the dock feature `f`.
pub fn has_feature(s: &Session, f: DockMask) -> bool {
    matches!(s.has(CapKind::Dock), Some(Cap::Dock { features }) if features.contains(f))
}

/// Checks that the entry has the dock feature `f`.
fn need(s: &Session, f: DockMask, what: &str) -> Result<()> {
    if features(s)?.contains(f) {
        Ok(())
    } else {
        Err(Error::Unsupported(format!(
            "{} has no {what} setting",
            s.info().name
        )))
    }
}

/// The LED the LED sync commands address: the entry's first lighting
/// region (the dock's LED id), else 0 ("all"). Not confirmed on hardware.
pub fn sync_led(s: &Session) -> u8 {
    match s.has(CapKind::Lighting) {
        Some(Cap::Lighting { regions, .. }) => regions.first().map_or(0, |r| r.id),
        _ => 0,
    }
}

/// The charging state of the device on the dock, as the dock reports it
/// (undecoded). Read only.
pub fn charge_status(s: &mut Session) -> Result<u8> {
    need(s, DockMask::CHARGE_STATUS, "charging status")?;
    s.reading(key(DockMask::CHARGE_STATUS), charge_status_bb)
}

/// The receiver's paired list, empty slots included. Read only: pairing
/// is out of scope.
pub fn paired(s: &mut Session) -> Result<Vec<PairedSlot>> {
    need(s, DockMask::PAIRED, "paired devices")?;
    s.reading(key(DockMask::PAIRED), paired_bf)
}

pub fn led_sync(s: &mut Session) -> Result<bool> {
    need(s, DockMask::LED_SYNC, "LED sync")?;
    let led = sync_led(s);
    s.reading(key(DockMask::LED_SYNC), |s| led_sync_8f(s, led))
}

pub fn set_led_sync(s: &mut Session, on: bool) -> Result<()> {
    need(s, DockMask::LED_SYNC, "LED sync")?;
    let k = key(DockMask::LED_SYNC);
    s.may_write(k)?;
    let led = sync_led(s);
    set_led_sync_0f(s, led, on)?;
    s.kept(k, on, |s| led_sync_8f(s, led))
}

pub fn charging_effect(s: &mut Session) -> Result<bool> {
    need(s, DockMask::CHARGING_EFFECT, "charging effect")?;
    s.reading(key(DockMask::CHARGING_EFFECT), charging_effect_90)
}

pub fn set_charging_effect(s: &mut Session, on: bool) -> Result<()> {
    need(s, DockMask::CHARGING_EFFECT, "charging effect")?;
    let k = key(DockMask::CHARGING_EFFECT);
    s.may_write(k)?;
    set_charging_effect_10(s, on)?;
    s.kept(k, on, charging_effect_90)
}

// ---- formatting -----------------------------------------------------------------

pub fn format_charge_status(code: u8) -> String {
    format!("code {code} (not decoded)")
}

/// One slot: the device's name when the catalog knows its PID.
pub fn format_slot(slot: PairedSlot) -> String {
    if slot.is_empty() {
        return "empty".into();
    }
    match crate::catalog::by_pid(slot.pid) {
        Some(d) => format!("{} ({:04x}, status {})", d.name, slot.pid, slot.status),
        None => format!("{:04x} (status {})", slot.pid, slot.status),
    }
}

pub fn format_paired(slots: &[PairedSlot]) -> String {
    if slots.is_empty() {
        return "none".into();
    }
    slots
        .iter()
        .map(|s| format_slot(*s))
        .collect::<Vec<_>>()
        .join(", ")
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.to_string()
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Cap::Dock { features: f } = *cap else {
        return out.not_implemented(cap);
    };
    if f.contains(DockMask::CHARGE_STATUS) {
        out.read(s, "docked charging", |s| {
            charge_status(s).map(format_charge_status)
        });
    }
    if f.contains(DockMask::LED_SYNC) {
        out.read(s, "LED sync", |s| led_sync(s).map(on_off));
    }
    if f.contains(DockMask::CHARGING_EFFECT) {
        out.read(s, "charging effect", |s| charging_effect(s).map(on_off));
    }
    if f.contains(DockMask::PAIRED) {
        out.read(s, "paired devices", |s| {
            paired(s).map(|p| format_paired(&p))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, FAST, TEST_MOUSE};
    use crate::catalog::{self, *};
    use crate::proto::p25::{Command, TidCounter};

    /// The receiver family's transaction ids, as the generator writes them.
    static RECEIVER_GROUPS: [(CmdMatch, TidPolicy); 2] = [
        (
            CmdMatch::Command(0x00, 0x41),
            TidPolicy::Rolling { or: 0, wrap: 31 },
        ),
        (
            CmdMatch::Command(0x00, 0x46),
            TidPolicy::Rolling { or: 0, wrap: 31 },
        ),
    ];
    static RECEIVER_DEFAULT: TidPolicy = TidPolicy::Rolling { or: 0xe0, wrap: 31 };

    static DOCK_REGIONS: [Region; 1] = [Region {
        id: 0x0f,
        name: "dock",
    }];

    /// An untested receiver dock with every feature, like the Mouse Dock
    /// Pro but without its slow timing.
    static TEST_DOCK: DeviceInfo = DeviceInfo {
        pid: 0xfff3,
        name: "Test Dock",
        product: 0xfff3,
        category: Category::Dock,
        link: Link::Dongle,
        status: Status::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TidPolicy::PerGroup(&RECEIVER_GROUPS, &RECEIVER_DEFAULT),
                timing: FAST,
            },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::L0f,
                regions: &DOCK_REGIONS,
                effects: EffectMask::OFF.with(EffectMask::STATIC),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 8)),
            },
            Cap::Dock {
                features: DockMask::CHARGE_STATUS
                    .with(DockMask::LED_SYNC)
                    .with(DockMask::CHARGING_EFFECT)
                    .with(DockMask::PAIRED),
            },
        ],
        lock: None,
    };

    /// A charging pad: the charging effect only, no regions, plain ids.
    static TEST_PAD: DeviceInfo = DeviceInfo {
        pid: 0xfff4,
        name: "Test Pad",
        product: 0xfff4,
        link: Link::Wired,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                timing: FAST,
            },
            aux: None,
        },
        caps: &[Cap::Dock {
            features: DockMask::CHARGING_EFFECT,
        }],
        ..TEST_DOCK
    };

    fn session(fake: &crate::io::fake::FakeDevice) -> Session {
        testing::session(&TEST_DOCK, fake)
    }

    #[test]
    fn charge_status_frames() {
        let fake = testing::fake();
        fake.answer(0x00, 0xbb, &[1]);
        let mut s = session(&fake);
        assert_eq!(charge_status(&mut s).unwrap(), 1);
        assert_eq!(fake.sent_lines(), ["00/bb [new] n=1 00"]);
        assert_eq!(format_charge_status(1), "code 1 (not decoded)");
    }

    #[test]
    fn paired_list_decodes_slots() {
        let fake = testing::fake();
        // Two slots: the Viper V4 Pro's dongle PID, then an empty one.
        fake.answer(0x00, 0xbf, &[2, 3, 0x00, 0xe6, 0, 0xff, 0xff]);
        let mut s = session(&fake);
        let p = paired(&mut s).unwrap();
        assert_eq!(fake.sent().len(), 1);
        assert_eq!(fake.sent()[0].size, 80);
        assert_eq!(
            p,
            [
                PairedSlot {
                    status: 3,
                    pid: 0x00e6
                },
                PairedSlot {
                    status: 0,
                    pid: EMPTY_SLOT
                }
            ]
        );
        assert!(p[1].is_empty());
        assert_eq!(
            format_paired(&p),
            "Razer Viper V4 Pro (00e6, status 3), empty"
        );
        assert_eq!(format_paired(&[]), "none");
        assert_eq!(
            format_slot(PairedSlot {
                status: 1,
                pid: 0xabcd
            }),
            "abcd (status 1)"
        );

        // A count the reply cannot hold.
        let mut d = vec![0u8; 80];
        d[0] = 27;
        assert!(matches!(decode_paired(&d), Err(Error::Unexpected { .. })));
        d[0] = 26;
        assert_eq!(decode_paired(&d).unwrap().len(), 26);
    }

    #[test]
    fn led_sync_frames() {
        let fake = testing::fake();
        fake.answer(0x03, 0x8f, &[1, 0x0f, 0]);
        let mut s = session(&fake);
        assert!(!led_sync(&mut s).unwrap());
        fake.answer(0x03, 0x8f, &[1, 0x0f, 1]);
        set_led_sync(&mut s, true).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/8f [new] n=3 010f00",
                "03/0f [new] n=3 010f01",
                "03/8f [new] n=3 010f00"
            ]
        );
        // The device keeps it off: the read-back says so.
        fake.answer(0x03, 0x8f, &[1, 0x0f, 0]);
        assert!(matches!(set_led_sync(&mut s, true), Err(Error::NotKept(_))));
    }

    #[test]
    fn charging_effect_frames() {
        let fake = testing::fake();
        fake.answer(0x03, 0x90, &[1]);
        let mut s = session(&fake);
        assert!(charging_effect(&mut s).unwrap());
        fake.remember_writes(true);
        set_charging_effect(&mut s, false).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/90 [new] n=1 00",
                "03/10 [new] n=1 00",
                "03/90 [new] n=1 00"
            ]
        );
        assert!(!charging_effect(&mut s).unwrap());
    }

    #[test]
    fn writes_need_a_read_first_and_no_read_only() {
        let fake = testing::fake();
        let mut s = session(&fake);
        assert!(matches!(set_led_sync(&mut s, true), Err(Error::NotRead(_))));
        assert!(matches!(
            set_charging_effect(&mut s, true),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());

        // A read-only session reads but never writes.
        s.set_read_only(true);
        charging_effect(&mut s).unwrap();
        charge_status(&mut s).unwrap();
        paired(&mut s).unwrap();
        led_sync(&mut s).unwrap();
        fake.clear_log();
        assert!(matches!(
            set_charging_effect(&mut s, true),
            Err(Error::ReadOnly(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn features_follow_the_entry() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_PAD, &fake);
        assert!(has_feature(&s, DockMask::CHARGING_EFFECT));
        assert!(!has_feature(&s, DockMask::PAIRED));
        assert_eq!(sync_led(&s), 0);
        assert!(matches!(paired(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(led_sync(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(charge_status(&mut s), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());

        let mut m = testing::session(&TEST_MOUSE, &testing::fake());
        assert!(!has_feature(&m, DockMask::PAIRED));
        assert!(matches!(paired(&mut m), Err(Error::Unsupported(_))));

        // The pad's dump reads only what it has.
        let mut out = Readings::default();
        crate::cap::dump_all(&mut s, &mut out);
        let names: Vec<&str> = out.items.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["charging effect"]);
    }

    #[test]
    fn dump_reads_every_feature() {
        let fake = testing::fake();
        fake.answer(0x00, 0xbb, &[0]);
        fake.answer(0x03, 0x8f, &[1, 0x0f, 1]);
        fake.answer(0x03, 0x90, &[0]);
        fake.answer(0x00, 0xbf, &[1, 3, 0x00, 0xe6]);
        let mut s = session(&fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump(&mut s, &TEST_DOCK.caps[1], &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| format!("{}: {}", r.name, r.value.as_ref().unwrap()))
            .collect();
        assert_eq!(
            lines,
            [
                "docked charging: code 0 (not decoded)",
                "LED sync: on",
                "charging effect: off",
                "paired devices: Razer Viper V4 Pro (00e6, status 3)"
            ]
        );
        assert!(out.items.iter().all(|r| r.frames.len() == 2));
    }

    #[test]
    fn receiver_requests_carry_the_dock_bits() {
        let fake = testing::fake();
        let mut s = session(&fake);
        charge_status(&mut s).unwrap();
        paired(&mut s).unwrap();
        led_sync(&mut s).unwrap();
        charging_effect(&mut s).unwrap();
        let tids: Vec<u8> = fake.sent().iter().map(|r| r.transaction_id).collect();
        assert_eq!(tids, [0xe0, 0xe1, 0xe2, 0xe3]);
    }

    /// The catalog gives every receiver-family device (the ones with a paired list)
    /// Synapse's ids: `0xE0 | counter` with the counter at 0..=30, and the
    /// bare counter on pairing mode 00/41 and scan 00/46 only.
    #[test]
    fn catalog_receiver_tid_policy() {
        let receivers: Vec<&DeviceInfo> = catalog::all()
            .filter(|d| {
                d.has(
                    |c| matches!(c, Cap::Dock { features } if features.contains(DockMask::PAIRED)),
                )
            })
            .collect();
        let pids: Vec<u16> = receivers.iter().map(|d| d.pid).collect();
        for pid in [0x00a4, 0x00b3, 0x00cf, 0x00f1] {
            assert!(pids.contains(&pid), "{pid:04x}");
        }
        for d in receivers {
            let TransportSpec::Hid {
                channel: HidChannel::P25 { tid, .. },
                ..
            } = d.transport
            else {
                panic!("{:04x} does not talk the 90-byte report", d.pid);
            };
            let mut c = TidCounter::default();
            for cmd in [cmd::CHARGE_STATUS_GET, cmd::PAIRED_GET, cmd::LED_SYNC_GET] {
                assert_eq!(c.next(&tid, cmd) & 0xe0, 0xe0, "{:04x} {cmd}", d.pid);
            }
            let ids: Vec<u8> = (0..32)
                .map(|_| c.next(&tid, cmd::CHARGE_STATUS_GET))
                .collect();
            assert!(ids.iter().all(|t| t & 0x1f <= 30));
            for pairing in [Command::new(0x00, 0x41, 3), Command::new(0x00, 0x46, 1)] {
                assert!(c.next(&tid, pairing) < 0x20, "{:04x} {pairing}", d.pid);
            }
            assert!(tid.checks_echo(cmd::PAIRED_GET));
        }
    }

    #[test]
    fn catalog_mouse_dock_pro_session() {
        // The real entry: its LED sync goes to LED 15, with the dock bits.
        let info = catalog::by_pid(0x00a4).unwrap();
        let fake = testing::fake();
        fake.answer(0x03, 0x8f, &[1, 0x0f, 1]);
        let mut s = testing::session(info, &fake);
        assert_eq!(sync_led(&s), 0x0f);
        assert!(led_sync(&mut s).unwrap());
        let sent = fake.sent();
        assert_eq!(format!("{:?}", sent[0]), "03/8f [new] n=3 010f00");
        assert_eq!(sent[0].transaction_id, 0xe0);
    }
}
