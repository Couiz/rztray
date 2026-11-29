//! The generated accessories table (`catalog/gen/accessories.rs`).
//!
//! Spot checks of a few PIDs, each value read by hand from the device
//! catalog the table is generated from (each product's Synapse app and the
//! shared class chunks), and the rules every generated accessory entry
//! follows.

use rzproto::catalog::gen::accessories::DEVICES;
use rzproto::catalog::*;

fn entry(pid: u16) -> &'static DeviceInfo {
    DEVICES
        .iter()
        .find(|d| d.pid == pid)
        .unwrap_or_else(|| panic!("{pid:04x} not in the accessories table"))
}

fn cap(d: &DeviceInfo, f: impl Fn(&Cap) -> bool) -> Option<&'static Cap> {
    d.caps.iter().find(|c| f(c))
}

fn lighting(d: &DeviceInfo) -> (LightFamily, &'static [Region], EffectMask, Option<(u8, u8)>) {
    match cap(d, |c| matches!(c, Cap::Lighting { .. })) {
        Some(&Cap::Lighting {
            family,
            regions,
            effects,
            brightness,
            matrix,
        }) => {
            assert_eq!(brightness, BrightnessKind::Hw, "{:04x}", d.pid);
            (family, regions, effects, matrix)
        }
        _ => panic!("{:04x}: no lighting", d.pid),
    }
}

fn aux(d: &DeviceInfo) -> Option<AuxChannel> {
    match d.transport {
        TransportSpec::Hid { aux, .. } => aux,
        _ => None,
    }
}

fn region_ids(regions: &[Region]) -> Vec<u8> {
    regions.iter().map(|r| r.id).collect()
}

const ROLLING: TidPolicy = TidPolicy::Rolling { or: 0, wrap: 31 };

/// A Bluetooth link that talks the 8-byte-header GATT framing over its GATT service.
fn is_p30(d: &DeviceInfo) -> bool {
    d.transport
        == TransportSpec::Ble {
            service: rzproto::proto::p30::SERVICE,
            framing: BleFraming::P30,
        }
}
/// Every 0f effect the class sends (docs/protocol.md section 3.9).
const ALL_0F: EffectMask = EffectMask(
    EffectMask::OFF.0
        | EffectMask::STATIC.0
        | EffectMask::BREATHING.0
        | EffectMask::SPECTRUM.0
        | EffectMask::WAVE.0
        | EffectMask::REACTIVE.0
        | EffectMask::RIPPLE.0
        | EffectMask::STARLIGHT.0
        | EffectMask::CUSTOM.0,
);

#[test]
fn goliathus_chroma() {
    // 0x0C01: a mat with one zone, class 0f on MI_00, Synapse waits 5 ms.
    let e = entry(0x0c01);
    assert_eq!(e.name, "Razer Goliathus Chroma");
    assert_eq!((e.category, e.link), (Category::Mousemat, Link::Wired));
    assert_eq!(
        (e.status, e.provenance),
        (Status::FromSynapse, Provenance::ProductApp)
    );
    assert_eq!(e.iface(), Some(0));
    assert_eq!(e.p25(), Some((P25Frame::STANDARD, ROLLING, Timing::WIRED)));
    let (family, regions, effects, matrix) = lighting(e);
    assert_eq!(family, LightFamily::L0f);
    assert!(regions.is_empty(), "LED id 0, resolved with 0f/80");
    assert_eq!(effects, ALL_0F);
    assert_eq!(matrix, Some((1, 1)));
    assert_eq!(e.caps.last(), Some(&Cap::DeviceMode));
}

#[test]
fn firefly_hard_edition() {
    // 0x0C00: legacy class 03 lighting, 1 x 15, brightness on LED id 5.
    let e = entry(0x0c00);
    let (family, regions, effects, matrix) = lighting(e);
    assert_eq!(family, LightFamily::L03);
    assert_eq!(region_ids(regions), [5]);
    assert_eq!(matrix, Some((1, 15)));
    assert!(effects.contains(EffectMask::WAVE.with(EffectMask::STARLIGHT)));
}

#[test]
fn receiver_docks_and_dongles() {
    // Mouse Dock Pro 0x00A4, HyperPolling dongle 0x00B3, HyperFlux V2
    // 0x00CF, Mouse Dock V2 Pro 0x00F1: their own dongle in the product app,
    // tid 0xE0 | counter except on 00/41 and 00/46, 00/bf paired list.
    for pid in [0x00a4, 0x00b3, 0x00cf, 0x00f1] {
        let e = entry(pid);
        assert_eq!((e.link, e.product), (Link::Dongle, pid), "{pid:04x}");
        let (frame, tid, timing) = e.p25().unwrap();
        assert_eq!((frame, timing), (P25Frame::STANDARD, Timing::DUALLINK));
        let TidPolicy::PerGroup(groups, default) = tid else {
            panic!("{pid:04x}: {tid:?}");
        };
        assert_eq!(*default, TidPolicy::Rolling { or: 0xe0, wrap: 31 });
        assert_eq!(
            groups,
            [
                (CmdMatch::Command(0x00, 0x41), ROLLING),
                (CmdMatch::Command(0x00, 0x46), ROLLING)
            ]
        );
        let Some(&Cap::Dock { features }) = cap(e, |c| matches!(c, Cap::Dock { .. })) else {
            panic!("{pid:04x}: no dock");
        };
        assert!(features.contains(DockMask::PAIRED));
    }
    assert_eq!(entry(0x00f1).iface(), Some(3));
    assert_eq!(entry(0x00b3).category, Category::Dongle);
    assert_eq!(entry(0x00cf).category, Category::Mousemat);
    // The dongle fakes device mode: Synapse never sends 00/04 to it.
    assert!(!entry(0x00b3).has(|c| *c == Cap::DeviceMode));
    // The docks set brightness on LED id 15, 1 x 8 LEDs.
    for pid in [0x00a4, 0x00f1] {
        let (_, regions, _, matrix) = lighting(entry(pid));
        assert_eq!((region_ids(regions), matrix), (vec![15], Some((1, 8))));
    }
}

#[test]
fn mouse_dock() {
    // 0x007E: no receiver; charging status, LED sync, charging effect.
    let e = entry(0x007e);
    assert_eq!((e.category, e.link), (Category::Dock, Link::Wired));
    assert_eq!(e.p25().unwrap().1, ROLLING);
    assert!(e.has(|c| *c
        == Cap::Dock {
            features: DockMask::CHARGE_STATUS
                .with(DockMask::LED_SYNC)
                .with(DockMask::CHARGING_EFFECT)
        }));
}

#[test]
fn interfaces_from_the_manifest() {
    // Interface 2: Chroma HDK, the cases, Core X Chroma, Base Station V3.
    for pid in [0x0f09, 0x0f13, 0x0f17, 0x0f1a, 0x0f6a] {
        assert_eq!(entry(pid).iface(), Some(2), "{pid:04x}");
    }
    assert_eq!(entry(0x0f09).category, Category::LightingKit);
    assert_eq!(entry(0x0f13).name, "Lian Li O11 Dynamic");
    assert_eq!(entry(0x0f13).category, Category::Case);
    assert_eq!(entry(0x0f6a).category, Category::Stand);
}

#[test]
fn argb_controllers() {
    // 0x0F1F: 6 ports x 80 LEDs on MI_00, raw 320-byte frames on MI_01.
    let w = entry(0x0f1f);
    assert_eq!(w.name, "Razer Chroma Addressable RGB Controller");
    assert_eq!((w.category, w.link), (Category::LightingKit, Link::Wired));
    assert!(w.has(|c| *c
        == Cap::Argb {
            ports: 6,
            frame_len: 320
        }));
    assert_eq!(
        aux(w),
        Some(AuxChannel {
            iface: Some(1),
            report_id: 0,
            len: 320,
            io: ReportIo::Feature
        })
    );
    let (_, regions, _, matrix) = lighting(w);
    assert_eq!(region_ids(regions), [26, 27, 28, 29, 30, 31]);
    assert_eq!(matrix, Some((6, 80)));
    // 0x0F2C: wireless, 3 ports x 120, 380-byte frames; Bluetooth 0x0F2D.
    let d = entry(0x0f2c);
    assert_eq!(d.link, Link::Dongle);
    assert_eq!(d.p25().unwrap().2, Timing::DONGLE);
    assert!(d.has(|c| *c
        == Cap::Argb {
            ports: 3,
            frame_len: 380
        }));
    assert_eq!(aux(d).map(|a| a.len), Some(380));
    let b = entry(0x0f2d);
    assert_eq!((b.link, b.product), (Link::Bluetooth, 0x0f2c));
    assert!(is_p30(b) && b.caps.is_empty());
}

#[test]
fn fans() {
    // PWM controller 0x0F3C: Fan1..Fan8 are thermal ids 5..12, performance
    // modes quiet 5, normal 6, performance 7 (0d/02).
    let Some(&Cap::Fans {
        kind,
        fans,
        presets,
    }) = cap(entry(0x0f3c), |c| matches!(c, Cap::Fans { .. }))
    else {
        panic!("no fans");
    };
    assert_eq!(kind, FanKind::Pwm);
    assert_eq!(fans, [5, 6, 7, 8, 9, 10, 11, 12]);
    assert_eq!(
        presets.iter().map(|p| (p.id, p.name)).collect::<Vec<_>>(),
        [(5, "quiet"), (6, "normal"), (7, "performance")]
    );
    assert_eq!(entry(0x0f3c).category, Category::FanController);
    // Cooling pad 0x0F43: Fan1, a fixed speed sent as rpm / 50, no
    // presets; its hardware effects are 1, 2, 3, 4, 7, 8.
    let pad = entry(0x0f43);
    assert_eq!(pad.category, Category::Cooler);
    let Some(&Cap::Fans {
        kind,
        fans,
        presets,
    }) = cap(pad, |c| matches!(c, Cap::Fans { .. }))
    else {
        panic!("no fans");
    };
    assert_eq!((kind, fans), (FanKind::CoolingPad, &[5u8][..]));
    assert!(presets.is_empty());
    let (_, _, effects, matrix) = lighting(pad);
    assert_eq!(matrix, Some((1, 18)));
    assert!(!effects.contains(EffectMask::REACTIVE) && !effects.contains(EffectMask::RIPPLE));
    assert!(effects.contains(EffectMask::STARLIGHT.with(EffectMask::CUSTOM)));
    // Core X V2 0x0F51: firmware auto mode; no lighting until its LED id
    // (read from 03/89) has a place in the table.
    let x = entry(0x0f51);
    assert!(x.has(|c| matches!(
        c,
        Cap::Fans {
            kind: FanKind::CoreX,
            ..
        }
    )));
    assert!(!x.has(|c| matches!(c, Cap::Lighting { .. })));
}

#[test]
fn hanbo_aio() {
    // 0x0F35: 64-byte output and input reports on MI_00. Its
    // modes are ids 1..3, sent with a duty cycle of 20..100 %; the pump
    // cap has 16 LEDs, the frame's other three rows are fan strips of 18.
    let e = entry(0x0f35);
    assert_eq!(e.category, Category::Cooler);
    assert!(matches!(
        e.transport,
        TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::Aio64,
            aux: None
        }
    ));
    assert!(e.p25().is_none());
    assert_eq!(
        e.caps,
        &[Cap::Aio {
            modes: &[
                AioMode {
                    id: 1,
                    name: "quiet"
                },
                AioMode {
                    id: 2,
                    name: "normal"
                },
                AioMode {
                    id: 3,
                    name: "performance"
                },
            ],
            pump_leds: 16,
            fan_strips: 3,
            fan_leds: 18,
        }]
    );
}

#[test]
fn chairs() {
    // Soma Pro 0x0F66: report id 16 on MI_02, waits 40 ms, a 176-LED
    // frame on output report 0x17 (780 bytes) of the same interface,
    // firmware haptic intensity in seven levels.
    let p = entry(0x0f66);
    assert_eq!(p.name, "Razer Soma Pro");
    assert_eq!((p.category, p.link), (Category::Chair, Link::Dongle));
    assert_eq!(p.iface(), Some(2));
    let (frame, tid, timing) = p.p25().unwrap();
    assert_eq!(
        frame,
        P25Frame {
            report_id: 16,
            ..P25Frame::STANDARD
        }
    );
    assert_eq!(tid, ROLLING);
    assert_eq!(
        timing,
        Timing {
            first_ms: 40,
            step_ms: 30,
            attempts: 50
        }
    );
    assert_eq!(
        aux(p),
        Some(AuxChannel {
            iface: Some(2),
            report_id: 0x17,
            len: 780,
            io: ReportIo::OutputInput
        })
    );
    // Haptic intensity: level numbers 1..6, no strengths.
    let levels = Span::new(1, 6);
    assert!(p.has(|c| *c == Cap::Haptics { levels }));
    assert_eq!(lighting(p).3, Some((1, 176)));
    // Soma Sensa HD Haptics 0x0F6D (Bluetooth 0x0F6E): haptics, no lighting.
    let s = entry(0x0f6d);
    assert_eq!(s.name, "Razer Soma Sensa HD Haptics");
    assert!(s.has(|c| *c == Cap::Haptics { levels }));
    assert!(!s.has(|c| matches!(c, Cap::Lighting { .. })));
    assert_eq!(entry(0x0f6e).product, 0x0f6d);
    // Freyja 0x0F45: its app streams haptics from the host only.
    let f = entry(0x0f45);
    assert_eq!(f.name, "Razer Freyja");
    assert!(!f.has(|c| matches!(c, Cap::Haptics { .. })));
    // Soma Chroma 0x0F64: two ARGB ports, hardware effects 1, 2, 3, 4, 7.
    let c = entry(0x0f64);
    assert!(c.has(|c| *c
        == Cap::Argb {
            ports: 2,
            frame_len: 380
        }));
    let (_, _, effects, _) = lighting(c);
    assert!(!effects.contains(EffectMask::CUSTOM));
    // Head Cushion 0x0F36: Bluetooth only.
    let h = entry(0x0f36);
    assert_eq!((h.link, h.product), (Link::Bluetooth, 0x0f36));
    assert!(is_p30(h) && h.caps.is_empty());
}

#[test]
fn not_driven_over_hid() {
    // ASRock boards and the Raptor monitors' own PIDs (both set through
    // native libraries) are listed with a reason.
    let a = entry(0x030a);
    assert!(
        matches!(a.transport, TransportSpec::Unsupported(why) if why.contains("native Razer library"))
    );
    for (pid, product) in [
        (0x1400, 0x0f12),
        (0x1401, 0x0f12),
        (0x1402, 0x0f12),
        (0x1405, 0x0f28),
        (0x1406, 0x0f28),
        (0x1407, 0x0f28),
    ] {
        let m = entry(pid);
        assert_eq!(m.product, product);
        assert!(
            matches!(m.transport, TransportSpec::Unsupported(why) if why.starts_with("monitor settings")),
            "{pid:04x}"
        );
    }
    // The monitor's hub PID has class 0f lighting.
    assert_eq!(lighting(entry(0x0f12)).0, LightFamily::L0f);
}

/// Rules of the generator that every generated accessory entry follows.
#[test]
fn every_accessory_entry() {
    assert!(DEVICES.len() >= 42);
    assert!(
        DEVICES.windows(2).all(|w| w[0].pid < w[1].pid),
        "sorted by PID, each once"
    );
    for d in DEVICES {
        let who = format!("{:04x} {}", d.pid, d.name);
        assert_eq!(d.status, Status::FromSynapse, "{who}");
        assert_eq!(d.lock, None, "{who}");
        assert!(!d.name.contains("  ") && d.name == d.name.trim(), "{who}");
        assert!(
            by_pid(d.pid).is_some_and(|e| std::ptr::eq(e, d)),
            "{who}: shadowed"
        );
        let product = by_pid(d.product).unwrap();
        assert_eq!((product.name, product.category), (d.name, d.category));
        if let TransportSpec::Unsupported(why) = d.transport {
            assert!(!why.is_empty() && d.caps.is_empty(), "{who}");
            continue;
        }
        // Bluetooth links talk the 8-byte-header GATT framing, firmware and serial only.
        if d.link == Link::Bluetooth {
            assert!(is_p30(d) && d.caps.is_empty(), "{who}");
            continue;
        }
        if let Some((frame, _, timing)) = d.p25() {
            assert!(frame.check().is_ok(), "{who}");
            let floor = |t: Timing, b: Timing| {
                t.first_ms >= b.first_ms && t.step_ms >= b.step_ms && t.attempts >= b.attempts
            };
            let ok = match d.link {
                Link::Wired => floor(timing, Timing::WIRED),
                _ => floor(timing, Timing::DONGLE) || floor(timing, Timing::DUALLINK),
            };
            assert!(ok, "{who}: timing below the default");
        } else {
            // The Hanbo AIO's capability is its own family's.
            let aio64 = matches!(
                d.transport,
                TransportSpec::Hid {
                    channel: HidChannel::Aio64,
                    ..
                }
            );
            assert!(
                d.caps.iter().all(|c| aio64 && matches!(c, Cap::Aio { .. })),
                "{who}: caps without the 90-byte report"
            );
        }
        for c in d.caps {
            match *c {
                Cap::Lighting {
                    family,
                    regions,
                    effects,
                    ..
                } => {
                    assert!(effects.contains(EffectMask::OFF), "{who}");
                    assert!(family == LightFamily::L0f || !regions.is_empty(), "{who}");
                }
                Cap::Argb { ports, frame_len } => {
                    let a = aux(d).unwrap_or_else(|| panic!("{who}: ARGB without a frame channel"));
                    assert_eq!((a.len, a.io), (frame_len, ReportIo::Feature), "{who}");
                    assert!(ports > 0, "{who}");
                }
                Cap::Fans {
                    kind,
                    fans,
                    presets,
                } => {
                    assert!(
                        !fans.is_empty() && presets.is_empty() == (kind == FanKind::CoolingPad),
                        "{who}"
                    )
                }
                Cap::Haptics { levels } => {
                    assert!(levels.min >= 1 && levels.min <= levels.max, "{who}")
                }
                _ => {}
            }
        }
    }
}
