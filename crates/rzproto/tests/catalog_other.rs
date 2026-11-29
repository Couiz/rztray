//! The generated table of the other group (`catalog/gen/other.rs`):
//! controllers, webcams, the capture card, stream controllers, the
//! Bluetooth control pod, Wi-Fi lights and Hue.
//!
//! Spot checks of a few PIDs, each value read by hand from the device
//! catalog the table is generated from (re-read from each product's
//! Synapse main bundle), and the rules every entry of the table follows.

use rzproto::catalog::gen::other::DEVICES;
use rzproto::catalog::*;

fn entry(pid: u16) -> &'static DeviceInfo {
    DEVICES
        .iter()
        .find(|d| d.pid == pid)
        .unwrap_or_else(|| panic!("{pid:04x} not in the other table"))
}

fn cap(d: &DeviceInfo, f: impl Fn(&Cap) -> bool) -> Option<&'static Cap> {
    d.caps.iter().find(|c| f(c))
}

fn controller(d: &DeviceInfo) -> ControllerMask {
    match cap(d, |c| matches!(c, Cap::Controller { .. })) {
        Some(&Cap::Controller { features }) => features,
        _ => panic!("{:04x}: no controller cap", d.pid),
    }
}

fn camera(d: &DeviceInfo) -> CameraMask {
    match cap(d, |c| matches!(c, Cap::Camera { .. })) {
        Some(&Cap::Camera { controls }) => controls,
        _ => panic!("{:04x}: no camera cap", d.pid),
    }
}

fn button_ids(d: &DeviceInfo) -> Vec<u8> {
    match cap(d, |c| matches!(c, Cap::Buttons { .. })) {
        Some(Cap::Buttons { ids, .. }) => ids.iter().map(|b| b.id).collect(),
        _ => Vec::new(),
    }
}

fn unsupported(d: &DeviceInfo) -> &'static str {
    match d.transport {
        TransportSpec::Unsupported(why) => why,
        t => panic!("{:04x}: supported transport {t:?}", d.pid),
    }
}

fn frame(report_id: u8) -> P25Frame {
    P25Frame {
        report_id,
        len: 90,
        crc: CrcSpec {
            start: 2,
            end: 88,
            at: 88,
        },
        io: ReportIo::Feature,
    }
}

const ROLLING: TidPolicy = TidPolicy::Rolling { or: 0, wrap: 31 };
const M1_M6: [u8; 6] = [16, 17, 18, 19, 20, 21];

#[test]
fn wolverine_v4_pro() {
    // 0x0A74 wired and 0x0A75 its HID-PC mode, 0x0A78 and 0x0A79 the
    // dongle, all on interface 1 with the frame in feature report 10 and
    // 30 ms waits; 0x0A72 and 0x0A76 are its Xbox mode.
    let full = ControllerMask::DEADZONE
        | ControllerMask::SENSITIVITY
        | ControllerMask::TRIGGERS
        | ControllerMask::SOCD
        | ControllerMask::DPAD
        | ControllerMask::VIBRATION
        | ControllerMask::CIRCULARITY
        | ControllerMask::USB_MODE;
    for (pid, link) in [
        (0x0a74, Link::Wired),
        (0x0a75, Link::Wired),
        (0x0a78, Link::Dongle),
        (0x0a79, Link::Dongle),
    ] {
        let e = entry(pid);
        assert_eq!(e.name, "Razer Wolverine V4 Pro");
        assert_eq!(e.product, 0x0a74);
        assert_eq!(e.category, Category::Controller);
        assert_eq!(e.link, link);
        assert_eq!(e.status, Status::FromSynapse);
        assert_eq!(e.provenance, Provenance::ProductApp);
        assert_eq!(e.iface(), Some(1));
        let timing = match link {
            Link::Wired => Timing {
                first_ms: 30,
                step_ms: 30,
                attempts: 100,
            },
            _ => Timing::DONGLE,
        };
        assert_eq!(e.p25(), Some((frame(10), ROLLING, timing)));
        assert!(e.has(|c| *c
            == Cap::Battery {
                charge: ChargeEnc::Enum
            }));
        let mut ids = M1_M6.to_vec();
        ids.push(61);
        assert_eq!(button_ids(e), ids);
        assert_eq!(controller(e), full);
        assert!(!e.has(|c| matches!(c, Cap::Lighting { .. })));
        assert!(e.has(|c| *c == Cap::DeviceMode));
    }
    for pid in [0x0a72, 0x0a76] {
        let e = entry(pid);
        assert_eq!(e.product, 0x0a74);
        assert!(unsupported(e).starts_with("Xbox mode"));
        assert!(e.caps.is_empty());
    }
}

#[test]
fn wolverine_v3_pro_pc() {
    // The product app sets report 10 and 30 ms waits, like the V4 (the
    // catalog had inferred report 4); dongle 0x0A59; no vibration setting.
    let w = entry(0x0a57);
    let d = entry(0x0a59);
    assert_eq!(d.product, 0x0a57);
    assert_eq!(d.link, Link::Dongle);
    assert_eq!(w.p25().unwrap().0, frame(10));
    assert_eq!(d.p25().unwrap().0, frame(10));
    assert_eq!(
        controller(w),
        ControllerMask::DEADZONE
            | ControllerMask::SENSITIVITY
            | ControllerMask::TRIGGERS
            | ControllerMask::DPAD
            | ControllerMask::CIRCULARITY
    );
}

#[test]
fn wolverine_v3_pro_playstation() {
    // Report 4 on interface 1, 10 ms waits; dongle 0x1027, Bluetooth
    // 0x1028, PlayStation modes 0x1024 and 0x1026; M1 to M6 only.
    let w = entry(0x1025);
    assert_eq!(w.name, "Razer Wolverine V3 Pro Playstation");
    assert_eq!(
        w.p25(),
        Some((
            frame(4),
            ROLLING,
            Timing {
                first_ms: 10,
                step_ms: 10,
                attempts: 100
            }
        ))
    );
    assert_eq!(button_ids(w), M1_M6);
    assert!(controller(w).contains(ControllerMask::SOCD));
    assert!(!controller(w).contains(ControllerMask::VIBRATION));
    let d = entry(0x1027);
    assert_eq!(d.link, Link::Dongle);
    assert_eq!(d.p25(), Some((frame(4), ROLLING, Timing::DONGLE)));
    let b = entry(0x1028);
    assert_eq!(b.link, Link::Bluetooth);
    assert!(unsupported(b).starts_with("Bluetooth"));
    for pid in [0x1024, 0x1026] {
        assert!(unsupported(entry(pid)).starts_with("PlayStation mode"));
    }
}

#[test]
fn wolverine_v3_tournament_edition() {
    // Wired only, with the default wired timing (5 ms waits).
    let e = entry(0x0a45);
    assert_eq!(e.p25(), Some((frame(4), ROLLING, Timing::WIRED)));
    assert!(!e.has(|c| matches!(c, Cap::Battery { .. })));
    assert!(controller(e).contains(ControllerMask::VIBRATION));
    assert!(unsupported(entry(0x0a43)).starts_with("Xbox mode"));
}

#[test]
fn kitsune() {
    // The arcade controller: interface 2, class 0f lighting on region 0,
    // SOCD and the safe/standard mode switch; no sticks, no battery.
    let e = entry(0x1013);
    assert_eq!(e.iface(), Some(2));
    assert_eq!(e.p25().unwrap().0, frame(4));
    assert_eq!(
        controller(e),
        ControllerMask::SOCD | ControllerMask::MODE_SWITCH
    );
    assert!(!e.has(|c| matches!(c, Cap::Battery { .. } | Cap::Buttons { .. })));
    let Some(&Cap::Lighting {
        family,
        regions,
        effects,
        brightness,
        matrix,
    }) = cap(e, |c| matches!(c, Cap::Lighting { .. }))
    else {
        panic!("no lighting");
    };
    assert_eq!(family, LightFamily::L0f);
    assert_eq!(regions.iter().map(|r| r.id).collect::<Vec<_>>(), [0]);
    assert_eq!(effects, EffectMask::OFF | EffectMask::SPECTRUM);
    assert_eq!(brightness, BrightnessKind::Hw);
    assert_eq!(matrix, None);
    assert!(unsupported(entry(0x1012)).starts_with("PlayStation mode"));
}

#[test]
fn webcams() {
    let basic = CameraMask::BRIGHTNESS
        | CameraMask::CONTRAST
        | CameraMask::SATURATION
        | CameraMask::WHITE_BALANCE
        | CameraMask::FOCUS
        | CameraMask::ZOOM;
    let advanced = basic | CameraMask::EXPOSURE | CameraMask::PAN_TILT;
    for pid in [0x0e03, 0x0e05, 0x0e06, 0x0e08, 0x0e0a, 0x0e0b, 0x0e0c] {
        let e = entry(pid);
        assert_eq!(e.category, Category::Camera);
        assert_eq!(e.link, Link::Wired);
        assert_eq!(e.transport, TransportSpec::Uvc);
        assert_eq!(e.caps.len(), 1);
    }
    assert_eq!(camera(entry(0x0e03)), basic);
    assert_eq!(camera(entry(0x0e05)), basic);
    // Kiyo X: its class ships no chunk; it takes the Kiyo's controls.
    assert_eq!(camera(entry(0x0e06)), basic);
    assert_eq!(entry(0x0e06).provenance, Provenance::Family);
    assert_eq!(camera(entry(0x0e08)), advanced);
    // Kiyo V2 Pro: sharpness and gain are on in its camera config.
    assert_eq!(
        camera(entry(0x0e0a)),
        advanced | CameraMask::SHARPNESS | CameraMask::GAIN
    );
    assert_eq!(camera(entry(0x0e0b)), advanced);
    assert_eq!(camera(entry(0x0e0c)), advanced);
}

#[test]
fn ripsaw_hd() {
    let e = entry(0x0d03);
    assert_eq!(e.category, Category::CaptureCard);
    assert_eq!(
        e.transport,
        TransportSpec::Hid {
            iface: None,
            channel: HidChannel::Ripsaw,
            aux: None
        }
    );
    assert_eq!(e.caps, &[Cap::Capture]);
}

#[test]
fn wireless_control_pod() {
    // Bluetooth only, GATT service 0xFD65, the 8-byte-header GATT framing with a big-endian
    // length.
    let e = entry(0x0566);
    assert_eq!(e.link, Link::Bluetooth);
    assert_eq!(e.product, 0x0566);
    let TransportSpec::Ble { service, framing } = e.transport else {
        panic!("not BLE: {:?}", e.transport);
    };
    assert_eq!(
        service.to_string(),
        "{0000fd65-0000-1000-8000-00805f9b34fb}"
    );
    assert_eq!(framing, BleFraming::P30Be);
    assert!(e.caps.is_empty());
}

#[test]
fn unsupported_products() {
    for pid in [0x0d06, 0x0d09] {
        assert!(unsupported(entry(pid)).contains("Loupedeck"));
    }
    for pid in [0x030c, 0x030d, 0x030e, 0x030f, 0x0310, 0x0316, 0x0317] {
        assert!(unsupported(entry(pid)).starts_with("Wi-Fi light"));
    }
    assert_eq!(entry(0x0301).name, "Razer Philips Hue");
    assert!(unsupported(entry(0x0301)).starts_with("Philips Hue"));
    // Synapse lists 0x02A8 with no name and no app.
    assert!(DEVICES.iter().all(|d| d.pid != 0x02a8));
}

/// Rules every entry of the table follows.
#[test]
fn every_entry() {
    for d in DEVICES {
        let who = format!("{:04x} {}", d.pid, d.name);
        assert!(
            DEVICES
                .iter()
                .any(|p| p.pid == d.product && p.product == d.product),
            "{who}: no product entry"
        );
        assert_eq!(d.status, Status::FromSynapse, "{who}");
        if let Some((frame, tid, timing)) = d.p25() {
            assert_eq!(d.category, Category::Controller, "{who}");
            assert!(matches!(frame.report_id, 4 | 10), "{who}: report id");
            assert_eq!((frame.len, frame.io), (90, ReportIo::Feature), "{who}");
            assert!(frame.check().is_ok(), "{who}: bad frame");
            assert_eq!(tid, ROLLING, "{who}");
            assert!(
                timing.first_ms >= Timing::for_link(d.link).first_ms,
                "{who}"
            );
            assert!(d.has(|c| matches!(c, Cap::Controller { .. })), "{who}");
            assert!(d.has(|c| *c == Cap::DeviceMode), "{who}");
        }
        for c in d.caps {
            match c {
                Cap::Controller { .. } => assert!(d.p25().is_some(), "{who}"),
                Cap::Camera { .. } => assert_eq!(d.transport, TransportSpec::Uvc, "{who}"),
                Cap::Capture => assert!(
                    matches!(
                        d.transport,
                        TransportSpec::Hid {
                            channel: HidChannel::Ripsaw,
                            ..
                        }
                    ),
                    "{who}"
                ),
                _ => assert!(d.p25().is_some(), "{who}: {c:?} without the 90-byte report"),
            }
        }
        if d.link == Link::Bluetooth {
            assert!(
                !matches!(d.transport, TransportSpec::Hid { .. }),
                "{who}: Bluetooth over HID"
            );
        }
        if matches!(d.transport, TransportSpec::Unsupported(_)) {
            assert!(d.caps.is_empty(), "{who}");
        }
    }
}
