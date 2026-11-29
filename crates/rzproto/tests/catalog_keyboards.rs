//! The generated keyboards and keypads table (`catalog/gen/keyboards.rs`).
//!
//! Spot checks of a few PIDs, each value read by hand from the device
//! catalog the table is generated from (from each product's Synapse app),
//! and the rules every generated keyboard entry follows.

use rzproto::catalog::gen::keyboards::DEVICES;
use rzproto::catalog::*;

fn entry(pid: u16) -> &'static DeviceInfo {
    DEVICES
        .iter()
        .find(|d| d.pid == pid)
        .unwrap_or_else(|| panic!("{pid:04x} not in the keyboards table"))
}

fn cap(d: &DeviceInfo, f: impl Fn(&Cap) -> bool) -> Option<&'static Cap> {
    d.caps.iter().find(|c| f(c))
}

fn polling(d: &DeviceInfo) -> Option<(PollingCmd, &'static [u16])> {
    match cap(d, |c| matches!(c, Cap::Polling { .. })) {
        Some(&Cap::Polling { cmd, rates }) => Some((cmd, rates)),
        _ => None,
    }
}

fn lighting(d: &DeviceInfo) -> (LightFamily, Vec<u8>, EffectMask, Option<(u8, u8)>) {
    match cap(d, |c| matches!(c, Cap::Lighting { .. })) {
        Some(&Cap::Lighting {
            family,
            regions,
            effects,
            brightness,
            matrix,
        }) => {
            assert_eq!(brightness, BrightnessKind::Hw);
            (
                family,
                regions.iter().map(|r| r.id).collect(),
                effects,
                matrix,
            )
        }
        _ => panic!("{:04x}: no lighting", d.pid),
    }
}

fn keys(d: &DeviceInfo) -> Option<(KeysRead, KeysWrite, bool)> {
    match cap(d, |c| matches!(c, Cap::Keys { .. })) {
        Some(&Cap::Keys {
            read,
            write,
            layers,
            keypad,
        }) => {
            assert_eq!(layers, 2);
            Some((read, write, keypad))
        }
        _ => None,
    }
}

fn analog(d: &DeviceInfo) -> Option<(AnalogUnits, AnalogMask)> {
    match cap(d, |c| matches!(c, Cap::Analog { .. })) {
        Some(&Cap::Analog {
            units, features, ..
        }) => Some((units, features)),
        _ => None,
    }
}

fn game_mode(d: &DeviceInfo) -> Option<GameModeCmd> {
    match cap(d, |c| matches!(c, Cap::GameMode { .. })) {
        Some(&Cap::GameMode { cmd }) => Some(cmd),
        _ => None,
    }
}

const ROLLING: TidPolicy = TidPolicy::Rolling { or: 0, wrap: 31 };
/// Bluetooth links: the 8-byte-header GATT framing over its GATT service.
const P30: TransportSpec = TransportSpec::Ble {
    service: rzproto::proto::p30::SERVICE,
    framing: BleFraming::P30,
};
const DUAL_LINK: TidPolicy = TidPolicy::Rolling { or: 0x80, wrap: 31 };
const HYPER: [u16; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
const ALL_ANALOG: AnalogMask = AnalogMask::ACTUATION
    .with(AnalogMask::RAPID_TRIGGER)
    .with(AnalogMask::CONTINUOUS_RAPID_TRIGGER)
    .with(AnalogMask::SNAP_TAP)
    .with(AnalogMask::DEAD_ZONE)
    .with(AnalogMask::DUAL_KEY_PRIORITY);

#[test]
fn huntsman_v3_he_magnetic_mini() {
    // 0x02E4, wired only: MI_03, HyperPolling to 8 kHz, firmware game mode
    // 00/5a, five onboard profiles, keys read 8 at a time (02/9e), Hall
    // effect keys with two-byte actuation and every analog feature.
    let e = entry(0x02e4);
    assert_eq!(e.name, "Razer Huntsman V3 HE Magnetic Mini 65% 8KHz");
    assert_eq!(
        (e.category, e.link, e.product),
        (Category::Keyboard, Link::Wired, 0x02e4)
    );
    assert_eq!(e.provenance, Provenance::ProductApp);
    assert_eq!(e.iface(), Some(3));
    assert_eq!(e.p25(), Some((P25Frame::STANDARD, ROLLING, Timing::WIRED)));
    assert_eq!(polling(e), Some((PollingCmd::Hyper40, &HYPER[..])));
    assert_eq!(game_mode(e), Some(GameModeCmd::Selection5a));
    assert!(e.has(|c| *c == Cap::Profiles { slots: 5 }));
    assert_eq!(
        keys(e),
        Some((KeysRead::Batch9e, KeysWrite::Assign0d, false))
    );
    assert_eq!(analog(e), Some((AnalogUnits::TwoByte, ALL_ANALOG)));
    let (family, regions, effects, matrix) = lighting(e);
    assert_eq!(
        (family, regions, matrix),
        (LightFamily::L0f, vec![0], Some((5, 16)))
    );
    assert!(effects.contains(EffectMask::WHEEL.with(EffectMask::STARLIGHT)));
    assert!(!e.has(|c| matches!(c, Cap::Battery { .. })));
}

#[test]
fn blackwidow_v4_pro_75() {
    // 0x02B3 wired (MI_03), 0x02B4 dongle (MI_02), 0x02B5 Bluetooth. The
    // cable polls up to 1 kHz and the dongle up to 4 kHz; OLED, indicator
    // LED, sleep after 15..60 minutes.
    let w = entry(0x02b3);
    let d = entry(0x02b4);
    let b = entry(0x02b5);
    assert_eq!(
        (w.link, d.link, b.link),
        (Link::Wired, Link::Dongle, Link::Bluetooth)
    );
    assert!([w, d, b].iter().all(|e| e.product == 0x02b3));
    assert_eq!(w.name, "Razer BlackWidow V4 Pro 75%");
    assert_eq!((w.iface(), d.iface()), (Some(3), Some(2)));
    assert_eq!(d.p25(), Some((P25Frame::STANDARD, ROLLING, Timing::DONGLE)));
    assert_eq!(
        polling(w),
        Some((PollingCmd::Hyper40, &[125, 250, 500, 1000][..]))
    );
    assert_eq!(
        polling(d),
        Some((PollingCmd::Hyper40, &[125, 250, 500, 1000, 2000, 4000][..]))
    );
    for e in [w, d] {
        assert!(e.has(|c| *c
            == Cap::Battery {
                charge: ChargeEnc::Enum
            }));
        assert!(e.has(|c| *c
            == Cap::Sleep {
                unit: TimeUnit::Minutes,
                range: Span::new(15, 60),
                toggle: true,
                order: ByteOrder::Big,
            }));
        assert!(e.has(|c| *c
            == Cap::Oled {
                features: OledMask::NONE
            }));
        assert!(e.has(|c| *c == Cap::IndicatorLed));
        assert_eq!(
            keys(e),
            Some((KeysRead::Single8d, KeysWrite::Assign0d, false))
        );
    }
    assert_eq!(b.transport, P30);
    assert_eq!(
        b.caps,
        [Cap::Battery {
            charge: ChargeEnc::Enum
        }]
    );
}

#[test]
fn deathstalker_v2_pro() {
    // 0x0292 wired (MI_03); its dongle 0x0290 (MI_02) is a DualLink
    // keyboard dongle, so Synapse sets bit 7 of the transaction id and
    // waits five times longer.
    let w = entry(0x0292);
    let d = entry(0x0290);
    assert_eq!(d.product, 0x0292);
    assert_eq!((w.iface(), d.iface()), (Some(3), Some(2)));
    assert_eq!(w.p25(), Some((P25Frame::STANDARD, ROLLING, Timing::WIRED)));
    assert_eq!(
        d.p25(),
        Some((P25Frame::STANDARD, DUAL_LINK, Timing::DUALLINK))
    );
    assert_eq!(dual_link(0x0290), Some(DualLink::HyperSpeed));
    assert_eq!(dual_link(0x0292), None);
    assert_eq!(entry(0x0291).link, Link::Bluetooth);
    assert_eq!(polling(w), None);
}

#[test]
fn huntsman_v2_analog() {
    // 0x0266: the first analog generation, actuation carried by the key
    // assignment (02/12, read back with 02/92), one byte per threshold;
    // wrist rest with underglow (region 10).
    let e = entry(0x0266);
    assert_eq!(
        keys(e),
        Some((KeysRead::Single92, KeysWrite::Analog12, false))
    );
    assert_eq!(
        analog(e),
        Some((AnalogUnits::OneByte, AnalogMask::ACTUATION))
    );
    assert!(e.has(|c| *c == Cap::WristRest));
    let (_, regions, _, matrix) = lighting(e);
    assert_eq!((regions, matrix), (vec![0, 10], Some((8, 23))));
    assert_eq!(game_mode(e), Some(GameModeCmd::Led0300));
}

#[test]
fn older_boards() {
    // BlackWidow Chroma (0x0203): class 03 matrix effects on the backlight
    // LED (5) and the logo (4); keys are remapped by Synapse in software, so
    // there is no key cap.
    let e = entry(0x0203);
    let (family, regions, effects, matrix) = lighting(e);
    assert_eq!(
        (family, regions, matrix),
        (LightFamily::L03, vec![5, 4], Some((6, 22)))
    );
    assert!(!effects.contains(EffectMask::WHEEL));
    assert_eq!(keys(e), None);
    assert!(!e.has(|c| matches!(c, Cap::Profiles { .. })));
    // Cynosa Pro (0x028E): one LED, class 03 effects, no matrix.
    let (family, _, effects, matrix) = lighting(entry(0x028e));
    assert_eq!((family, matrix), (LightFamily::L03Single, None));
    assert_eq!(
        effects,
        EffectMask::OFF
            .with(EffectMask::STATIC)
            .with(EffectMask::BREATHING)
            .with(EffectMask::SPECTRUM)
    );
    // BlackWidow Lite (0x0235): hardware effects only, static and
    // breathing.
    let (_, _, effects, matrix) = lighting(entry(0x0235));
    assert_eq!(matrix, None);
    assert_eq!(
        effects,
        EffectMask::OFF
            .with(EffectMask::STATIC)
            .with(EffectMask::BREATHING)
    );
}

#[test]
fn keypads() {
    // Tartarus V2 Pro (0x02EB): Hall-effect keypad, three profiles, keys
    // read 8 at a time, no game mode.
    let e = entry(0x02eb);
    assert_eq!(
        (e.category, e.name),
        (Category::Keypad, "Razer Tartarus V2 Pro")
    );
    assert_eq!(
        keys(e),
        Some((KeysRead::Batch9e, KeysWrite::Assign0d, true))
    );
    assert!(e.has(|c| *c == Cap::Profiles { slots: 3 }));
    assert_eq!(analog(e), Some((AnalogUnits::TwoByte, ALL_ANALOG)));
    assert_eq!(game_mode(e), None);
    // Tartarus Pro (0x0244): analog keys of the first generation.
    let p = entry(0x0244);
    assert_eq!(p.category, Category::Keypad);
    assert_eq!(
        analog(p),
        Some((AnalogUnits::OneByte, AnalogMask::ACTUATION))
    );
    assert_eq!(entry(0x022b).category, Category::Keypad);
}

#[test]
fn links_from_the_product_app() {
    // Pro Type Ergo: one profile only (no profiles cap, keys on profile 1),
    // sleep after 1..15 minutes, dongle 0x02C2 on MI_02.
    let e = entry(0x02c4);
    assert!(!e.has(|c| matches!(c, Cap::Profiles { .. })));
    assert!(keys(e).is_some());
    assert!(e.has(|c| matches!(c, Cap::Sleep { range, .. } if *range == Span::new(1, 15))));
    assert_eq!(entry(0x02c2).iface(), Some(2));
    // The Turret keyboard's receiver (0x0904) also carries the Turret
    // mouse: it is the mouse table's entry.
    assert_eq!(entry(0x023e).link, Link::Wired);
    assert!(DEVICES.iter().all(|d| d.pid != 0x0904 && d.pid != 0x0a21));
    assert_eq!(by_pid(0x0904).unwrap().category, Category::Mouse);
}

#[test]
fn verified_keyboard_stays_hand_written() {
    for pid in [0x025a, 0x025b, 0x025c] {
        assert!(DEVICES.iter().all(|d| d.pid != pid));
        let d = by_pid(pid).unwrap();
        assert!(verified::DEVICES.iter().any(|v| std::ptr::eq(v, d)));
    }
}

/// Rules of the generator that every generated keyboard entry follows.
#[test]
fn every_keyboard_entry() {
    assert!(DEVICES.len() > 90);
    assert!(
        DEVICES.windows(2).all(|w| w[0].pid < w[1].pid),
        "sorted by PID, each once"
    );
    for d in DEVICES {
        let who = format!("{:04x} {}", d.pid, d.name);
        assert!(
            matches!(d.category, Category::Keyboard | Category::Keypad),
            "{who}"
        );
        assert_eq!(
            (d.status, d.provenance, d.lock),
            (Status::FromSynapse, Provenance::ProductApp, None),
            "{who}"
        );
        assert!(
            by_pid(d.pid).is_some_and(|e| std::ptr::eq(e, d)),
            "{who}: shadowed"
        );
        let product = by_pid(d.product).unwrap();
        assert_eq!(
            (product.name, product.category, product.link),
            (d.name, d.category, Link::Wired),
            "{who}"
        );
        // Bluetooth links talk the 8-byte-header GATT framing: the battery at most.
        if d.link == Link::Bluetooth {
            assert_eq!(d.transport, P30, "{who}");
            assert!(
                d.caps.iter().all(|c| matches!(c, Cap::Battery { .. })),
                "{who}"
            );
            continue;
        }
        let (frame, tid, timing) = d
            .p25()
            .unwrap_or_else(|| panic!("{who}: not the 90-byte report"));
        assert_eq!(frame, P25Frame::STANDARD, "{who}");
        match d.link {
            Link::Wired => assert_eq!((tid, timing), (ROLLING, Timing::WIRED), "{who}"),
            _ => {
                // A DualLink keyboard dongle: bit 7 and 25 ms.
                let dual = dual_link(d.pid).is_some();
                assert_eq!(dual, tid == DUAL_LINK, "{who}");
                assert!(tid == ROLLING || dual, "{who}");
                let want = if dual {
                    Timing::DUALLINK
                } else {
                    Timing::DONGLE
                };
                assert_eq!(timing, want, "{who}");
            }
        }
        assert!(d.has(|c| *c == Cap::DeviceMode), "{who}");
        let (_, regions, effects, matrix) = lighting(d);
        assert!(
            !regions.is_empty() && effects.contains(EffectMask::OFF),
            "{who}"
        );
        assert!(!matches!(matrix, Some((0, _)) | Some((_, 0))), "{who}");
        if let Some((cmd, rates)) = polling(d) {
            assert_eq!(cmd, PollingCmd::Hyper40, "{who}");
            assert!(rates.iter().all(|r| HYPER.contains(r)), "{who}");
        }
        if let Some((read, write, keypad)) = keys(d) {
            assert_eq!(
                read == KeysRead::Single92,
                write == KeysWrite::Analog12,
                "{who}"
            );
            assert_eq!(keypad, d.category == Category::Keypad, "{who}");
        }
        let wireless = d.has(|c| matches!(c, Cap::Battery { .. }));
        assert_eq!(
            wireless,
            d.has(|c| matches!(c, Cap::Sleep { .. })),
            "{who}: battery and sleep go together"
        );
        assert!(
            !d.has(|c| matches!(c, Cap::DongleLeds { .. } | Cap::LinkQuality)),
            "{who}"
        );
    }
}
