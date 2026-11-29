//! The generated mice table (`catalog/gen/mice.rs`).
//!
//! Spot checks of a few PIDs, each value read by hand from the device
//! catalog the table is generated from (from each product's Synapse app),
//! and the rules every generated mouse entry follows.

use rzproto::catalog::gen::mice::DEVICES;
use rzproto::catalog::*;

fn entry(pid: u16) -> &'static DeviceInfo {
    DEVICES
        .iter()
        .find(|d| d.pid == pid)
        .unwrap_or_else(|| panic!("{pid:04x} not in the mice table"))
}

fn cap(d: &DeviceInfo, f: impl Fn(&Cap) -> bool) -> Option<&'static Cap> {
    d.caps.iter().find(|c| f(c))
}

fn dpi(d: &DeviceInfo) -> (u16, u16, u16, bool, u8, DpiCmd) {
    match cap(d, |c| matches!(c, Cap::Dpi { .. })) {
        Some(&Cap::Dpi {
            min,
            max,
            step,
            xy,
            stages,
            cmd,
        }) => (min, max, step, xy, stages, cmd),
        _ => panic!("{:04x}: no DPI", d.pid),
    }
}

fn polling(d: &DeviceInfo) -> (PollingCmd, &'static [u16]) {
    match cap(d, |c| matches!(c, Cap::Polling { .. })) {
        Some(&Cap::Polling { cmd, rates }) => (cmd, rates),
        _ => panic!("{:04x}: no polling", d.pid),
    }
}

fn button_ids(d: &DeviceInfo) -> Vec<u8> {
    match cap(d, |c| matches!(c, Cap::Buttons { .. })) {
        Some(Cap::Buttons { ids, .. }) => ids.iter().map(|b| b.id).collect(),
        _ => Vec::new(),
    }
}

const ROLLING: TidPolicy = TidPolicy::Rolling { or: 0, wrap: 31 };
/// Bluetooth links: the 8-byte-header GATT framing over its GATT service.
const P30: TransportSpec = TransportSpec::Ble {
    service: rzproto::proto::p30::SERVICE,
    framing: BleFraming::P30,
};
const HYPER: [u16; 6] = [125, 500, 1000, 2000, 4000, 8000];

#[test]
fn viper_v3_pro() {
    // 0x00C0 wired, 0x00C1 HyperSpeed dongle (DualLink); 100..35000 by 50,
    // 00/0e on the cable and HyperPolling 00/40 on the dongle, three
    // indicator LEDs on the dongle, Synapse waits 25 ms.
    let w = entry(0x00c0);
    let d = entry(0x00c1);
    for e in [w, d] {
        assert_eq!(e.name, "Razer Viper V3 Pro");
        assert_eq!(e.product, 0x00c0);
        assert_eq!(e.status, Status::FromSynapse);
        assert_eq!(e.provenance, Provenance::ProductApp);
        assert_eq!(e.iface(), Some(0));
        assert_eq!(dpi(e), (100, 35000, 50, true, 5, DpiCmd::Stages0406));
        assert!(e.has(|c| *c
            == Cap::Battery {
                charge: ChargeEnc::Enum
            }));
        assert!(e.has(|c| *c
            == Cap::Tracking {
                engine: TrackingEngine::AsymmetricLift
            }));
        assert_eq!(button_ids(e), [1, 2, 3, 4, 5, 9, 10, 96]);
    }
    assert_eq!(w.link, Link::Wired);
    assert_eq!(d.link, Link::Dongle);
    assert_eq!(
        w.p25(),
        Some((
            P25Frame::STANDARD,
            ROLLING,
            Timing {
                first_ms: 25,
                step_ms: 25,
                attempts: 100
            }
        ))
    );
    assert_eq!(
        d.p25(),
        Some((P25Frame::STANDARD, ROLLING, Timing::DUALLINK))
    );
    assert_eq!(polling(w), (PollingCmd::Profile0e, &[125, 500, 1000][..]));
    assert_eq!(polling(d), (PollingCmd::Hyper40, &HYPER[..]));
    assert!(!w.has(|c| matches!(c, Cap::DongleLeds { .. } | Cap::LinkQuality)));
    assert!(d.has(|c| *c
        == Cap::DongleLeds {
            kind: DongleLedKind::Three0715
        }));
    assert!(d.has(|c| *c == Cap::LinkQuality));
    assert!(!w.has(|c| matches!(c, Cap::Lighting { .. })));
}

#[test]
fn naga_chroma() {
    // 0x0053: DPI set as one value (04/05), 1..16000 by 1, legacy polling
    // 500/1000, class 03 lighting with brightness scaled in the colours,
    // swappable side plate, Philips sensor engine.
    let e = entry(0x0053);
    assert_eq!(e.link, Link::Wired);
    assert_eq!(dpi(e), (100, 16000, 1, true, 1, DpiCmd::Single0405));
    assert_eq!(polling(e), (PollingCmd::Legacy05, &[500, 1000][..]));
    let Some(Cap::Lighting {
        family,
        regions,
        brightness,
        effects,
        matrix,
    }) = cap(e, |c| matches!(c, Cap::Lighting { .. }))
    else {
        panic!("no lighting");
    };
    assert_eq!(*family, LightFamily::L03);
    assert_eq!(*brightness, BrightnessKind::Software);
    assert_eq!(regions.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 4, 10]);
    assert_eq!(*matrix, Some((1, 3)));
    assert!(effects.contains(EffectMask::STATIC.with(EffectMask::SPECTRUM)));
    assert!(!effects.contains(EffectMask::WAVE));
    assert!(e.has(|c| *c == Cap::SidePlate));
    assert!(e.has(|c| matches!(
        c,
        Cap::Buttons {
            side_plate: true,
            ..
        }
    )));
    let ids = button_ids(e);
    assert!((0x40..=0x4b).all(|id| ids.contains(&id)), "12-button plate");
    assert!(e.has(|c| *c
        == Cap::Tracking {
            engine: TrackingEngine::Philips
        }));
    assert!(!e.has(|c| matches!(c, Cap::Battery { .. })));
}

#[test]
fn basilisk_v4_pro() {
    // 0x00E2 wired, 0x00E3 dongle (DualLink), 0x00E4 Bluetooth; MI_03,
    // 100..50000 by 1, HyperPolling on both USB links, four onboard
    // profiles, ScrollModeV2 wheel, smart dimming.
    let w = entry(0x00e2);
    let d = entry(0x00e3);
    let b = entry(0x00e4);
    assert_eq!(
        (w.link, d.link, b.link),
        (Link::Wired, Link::Dongle, Link::Bluetooth)
    );
    assert!([w, d, b].iter().all(|e| e.product == 0x00e2));
    for e in [w, d] {
        assert_eq!(e.iface(), Some(3));
        assert_eq!(dpi(e), (100, 50000, 1, true, 5, DpiCmd::Stages0406));
        assert_eq!(polling(e), (PollingCmd::Hyper40, &HYPER[..]));
        assert!(e.has(|c| *c == Cap::Profiles { slots: 4 }));
        assert!(e.has(|c| *c == Cap::SmartDimming));
        let Some(&Cap::Scroll { features }) = cap(e, |c| matches!(c, Cap::Scroll { .. })) else {
            panic!("no scroll");
        };
        assert!(features.contains(ScrollMask::TACTILE_V2.with(ScrollMask::MICRO_V2)));
        assert!(!features.contains(ScrollMask::MODE));
    }
    assert_eq!(d.p25().unwrap().2, Timing::DUALLINK);
    assert_eq!(b.transport, P30);
    assert_eq!(
        b.caps,
        [Cap::Battery {
            charge: ChargeEnc::Enum
        }]
    );
}

#[test]
fn links_from_the_product_app() {
    // Naga V2 HyperSpeed: the product PID 0x00B4 is its dongle, 0x00B5 its
    // Bluetooth link (the catalog listed 0x00B5 as both).
    let n = entry(0x00b4);
    assert_eq!((n.link, n.product), (Link::Dongle, 0x00b4));
    assert_eq!(
        (entry(0x00b5).link, entry(0x00b5).product),
        (Link::Bluetooth, 0x00b4)
    );
    // Mamba HyperFlux: 0x0069 is the dongle of 0x0068, not a product.
    let h = entry(0x0069);
    assert_eq!((h.link, h.product), (Link::Dongle, 0x0068));
    // Turret mouse (Xbox One): the receiver 0x0904 it shares with its
    // keyboard is the mouse's entry, with DualLink timing.
    let t = entry(0x0904);
    assert_eq!((t.link, t.product), (Link::Dongle, 0x0075));
    assert_eq!(t.p25().unwrap().2, Timing::DUALLINK);
}

#[test]
fn verified_mice_stay_hand_written() {
    assert!(DEVICES.iter().all(|d| d.pid != 0x00e5 && d.pid != 0x00e6));
    for pid in [0x00e5, 0x00e6] {
        let d = by_pid(pid).unwrap();
        assert!(d.is_verified());
        assert!(verified::DEVICES.iter().any(|v| std::ptr::eq(v, d)));
    }
}

/// Rules of the generator that every generated mouse entry follows.
#[test]
fn every_mouse_entry() {
    assert!(DEVICES.len() > 100);
    assert!(
        DEVICES.windows(2).all(|w| w[0].pid < w[1].pid),
        "sorted by PID, each once"
    );
    let legacy: &[u16] = &[100, 125, 200, 250, 333, 500, 1000];
    let hyper: &[u16] = &[125, 250, 500, 1000, 2000, 4000, 8000];
    for d in DEVICES {
        let who = format!("{:04x} {}", d.pid, d.name);
        assert_eq!(d.category, Category::Mouse, "{who}");
        assert_eq!(d.status, Status::FromSynapse, "{who}");
        assert_eq!(d.lock, None, "{who}");
        assert!(
            by_pid(d.pid).is_some_and(|e| std::ptr::eq(e, d)),
            "{who}: shadowed"
        );
        let product = by_pid(d.product).unwrap();
        assert_eq!(
            (product.name, product.link == Link::Bluetooth),
            (d.name, false),
            "{who}"
        );
        let dongle_caps = d.has(|c| matches!(c, Cap::DongleLeds { .. } | Cap::LinkQuality));
        assert!(!dongle_caps || d.link == Link::Dongle, "{who}: dongle caps");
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
        assert_eq!((frame, tid), (P25Frame::STANDARD, ROLLING), "{who}");
        let floor = |t: Timing, b: Timing| {
            t.first_ms >= b.first_ms && t.step_ms >= b.step_ms && t.attempts >= b.attempts
        };
        let ok = match d.link {
            Link::Wired => floor(timing, Timing::WIRED),
            _ => floor(timing, Timing::DONGLE) || floor(timing, Timing::DUALLINK),
        };
        assert!(ok, "{who}: timing below the default");
        assert!(d.has(|c| *c == Cap::DeviceMode), "{who}");
        let (min, max, step, _, stages, cmd) = dpi(d);
        assert!(
            min > 0 && min <= max && step > 0 && (max - min) % step == 0,
            "{who}"
        );
        assert_eq!(stages == 1, cmd == DpiCmd::Single0405, "{who}");
        let (cmd, rates) = polling(d);
        let can = if cmd == PollingCmd::Hyper40 {
            hyper
        } else {
            legacy
        };
        assert!(
            rates.iter().all(|r| can.contains(r)),
            "{who}: {cmd:?} {rates:?}"
        );
        if let Some(Cap::Buttons { ids, .. }) = cap(d, |c| matches!(c, Cap::Buttons { .. })) {
            let mut seen: Vec<u8> = ids.iter().map(|b| b.id).collect();
            seen.dedup();
            assert_eq!(seen.len(), ids.len(), "{who}: a button twice");
        }
    }
}
