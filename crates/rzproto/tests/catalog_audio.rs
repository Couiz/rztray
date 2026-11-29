//! The generated audio table (`catalog/gen/audio.rs`).
//!
//! Spot checks of a few PIDs, each value read by hand from the device
//! catalog the table is generated from (with each product's own Synapse
//! app), and the rules every generated audio entry follows.

use rzproto::catalog::gen::audio::DEVICES;
use rzproto::catalog::*;

fn entry(pid: u16) -> &'static DeviceInfo {
    DEVICES
        .iter()
        .find(|d| d.pid == pid)
        .unwrap_or_else(|| panic!("{pid:04x} not in the audio table"))
}

fn channel(d: &DeviceInfo) -> HidChannel {
    match d.transport {
        TransportSpec::Hid { channel, .. } => channel,
        t => panic!("{:04x}: not HID: {t:?}", d.pid),
    }
}

fn audio(d: &DeviceInfo) -> (AudioMask, Vec<(u8, &'static str)>) {
    match d.caps.iter().find(|c| matches!(c, Cap::Audio { .. })) {
        Some(Cap::Audio { ops, eq_presets }) => {
            (*ops, eq_presets.iter().map(|p| (p.id, p.name)).collect())
        }
        _ => panic!("{:04x}: no audio cap", d.pid),
    }
}

const P25_ROLLING: TidPolicy = TidPolicy::Rolling { or: 0, wrap: 31 };

#[test]
fn kraken_v4_pro() {
    // 0x0567 on the cable (MI_05), 0x0568 its dongle (MI_04), 0x0572
    // Bluetooth. Routed audio output report 2 carrying the audio
    // opcodes, the fixed transaction id 0x60, routing byte 0x80 through the
    // dongle; hardware EQ presets 0/7/8/9 and custom 255.
    let w = entry(0x0567);
    let d = entry(0x0568);
    let b = entry(0x0572);
    assert_eq!(
        (w.link, d.link, b.link),
        (Link::Wired, Link::Dongle, Link::Bluetooth)
    );
    assert!([w, d, b].iter().all(|e| e.product == 0x0567
        && e.name == "Razer Kraken V4 Pro"
        && e.category == Category::Headset));
    assert_eq!((w.iface(), d.iface()), (Some(5), Some(4)));
    for (e, route) in [(w, 0x00), (d, 0x80)] {
        let HidChannel::AudioOp {
            framing,
            route: r,
            tid,
            ..
        } = channel(e)
        else {
            panic!("not the audio opcode channel");
        };
        assert_eq!(framing, OpFraming::P40Out);
        assert_eq!(r, Some(route));
        assert_eq!(tid, Some(TidPolicy::Fixed(0x60)));
        assert!(e.has(|c| *c
            == Cap::Battery {
                charge: ChargeEnc::Bool
            }));
        let (ops, presets) = audio(e);
        assert!(ops.contains(
            AudioMask::SIDETONE
                .with(AudioMask::EQ_PRESET)
                .with(AudioMask::CUSTOM_EQ)
        ));
        assert!(
            !ops.contains(AudioMask::MIC_MUTE),
            "Synapse mutes the Windows endpoint"
        );
        assert_eq!(
            presets,
            [
                (0, "default"),
                (7, "game"),
                (8, "music"),
                (9, "movie"),
                (255, "custom")
            ]
        );
    }
    assert!(matches!(b.transport, TransportSpec::Unsupported(_)));
    assert!(b.caps.is_empty());
}

#[test]
fn leviathan_v2() {
    // 0x0532: the 90-byte report in feature report 8, 64 bytes after the id, the
    // checksum stored at 62; MI_02; Bluetooth 0x054C.
    let e = entry(0x0532);
    assert_eq!(
        (e.category, e.link, e.iface()),
        (Category::Speaker, Link::Wired, Some(2))
    );
    let (frame, tid, timing) = e.p25().unwrap();
    assert_eq!(
        frame,
        P25Frame {
            report_id: 8,
            len: 64,
            crc: CrcSpec {
                start: 2,
                end: 62,
                at: 62
            },
            io: ReportIo::Feature
        }
    );
    assert!(frame.check().is_ok());
    assert_eq!((tid, timing), (P25_ROLLING, Timing::WIRED));
    assert!(e.has(|c| *c == Cap::DeviceMode));
    assert_eq!(audio(e).0, AudioMask::VOLUME);
    let b = entry(0x054c);
    assert_eq!((b.link, b.product), (Link::Bluetooth, 0x0532));
}

#[test]
fn kraken_kitty_v3() {
    // 0x05B6: the 90-byte report in feature report 7, 63 bytes, checksum at 61;
    // EQ presets game 1, music 2, movie 3, custom 31; sidetone through the
    // Windows endpoint.
    let e = entry(0x05b6);
    let (frame, _, _) = e.p25().unwrap();
    assert_eq!((frame.report_id, frame.len), (7, 63));
    assert_eq!(
        frame.crc,
        CrcSpec {
            start: 2,
            end: 61,
            at: 61
        }
    );
    let (ops, presets) = audio(e);
    assert!(!ops.contains(AudioMask::SIDETONE));
    assert!(ops.contains(AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ)));
    assert_eq!(
        presets,
        [(1, "game"), (2, "music"), (3, "movie"), (31, "custom")]
    );
}

#[test]
fn seiren_v3_chroma_checksum_covers_the_header() {
    // 0x056F: feature report 7, 64 bytes, XOR of bytes 0..62 at 62.
    let (frame, _, _) = entry(0x056f).p25().unwrap();
    assert_eq!(
        (frame.report_id, frame.len, frame.crc),
        (
            7,
            64,
            CrcSpec {
                start: 0,
                end: 62,
                at: 62
            }
        )
    );
}

#[test]
fn barracuda_v2_pro() {
    // 0x0593 on the cable, 0x0592 its dongle: the 64-byte class/id reports over output and
    // input report 2, Synapse waits 100 ms then 30 ms. The Airoha class
    // sends the fixed transaction id 0x60, not the 64-byte class/id report default
    // (device type 0, the class default, does not reach the wire).
    for pid in [0x0593, 0x0592] {
        let e = entry(pid);
        assert_eq!(e.product, 0x0593);
        assert_eq!(e.iface(), Some(3));
        let HidChannel::P40 {
            io,
            report_id,
            tid,
            timing,
            ..
        } = channel(e)
        else {
            panic!("not the 64-byte class/id reports");
        };
        assert_eq!((io, report_id), (ReportIo::OutputInput, 2));
        assert_eq!(tid, Some(TidPolicy::Fixed(0x60)));
        assert_eq!((timing.first_ms, timing.step_ms), (100, 30));
        assert!(e.has(|c| *c
            == Cap::Battery {
                charge: ChargeEnc::Enum
            }));
        assert!(audio(e).0.contains(AudioMask::ANC));
    }
    assert_eq!(
        (entry(0x0593).link, entry(0x0592).link),
        (Link::Wired, Link::Dongle)
    );
}

#[test]
fn hammerhead_v3_x_hyperspeed_earbuds() {
    // 0x0A68 (for Xbox): its own PID is the dongle; the 64-byte class/id reports feature
    // report 2 with device type 3 (headset with speaker and mic). Both its app and
    // the 0x0A64 app name 0x0A65 as their Bluetooth PID: it stays with 0x0A64.
    let e = entry(0x0a68);
    assert_eq!((e.category, e.link), (Category::Earbuds, Link::Dongle));
    let HidChannel::P40 {
        io,
        report_id,
        dev_type,
        tid,
        ..
    } = channel(e)
    else {
        panic!("not the 64-byte class/id reports");
    };
    assert_eq!((io, report_id, dev_type), (ReportIo::Feature, 2, 3));
    // the 64-byte class/id report default, 0x61..=0x7F
    assert_eq!(tid, None);
    assert_eq!(entry(0x0a65).product, 0x0a64);
    assert!(DEVICES.iter().filter(|d| d.product == 0x0a68).count() == 1);
}

#[test]
fn mako_x() {
    // 0x05AD: the 64-byte class/id reports in feature report 7, device type 3; presets
    // default 0, game 1, music 2, movie 3, custom 16.
    let e = entry(0x05ad);
    assert_eq!(e.category, Category::Speaker);
    assert!(matches!(
        channel(e),
        HidChannel::P40 {
            io: ReportIo::Feature,
            report_id: 7,
            dev_type: 3,
            tid: None,
            ..
        }
    ));
    assert_eq!(
        audio(e).1,
        [
            (0, "default"),
            (1, "game"),
            (2, "music"),
            (3, "movie"),
            (16, "custom")
        ]
    );
}

#[test]
fn other_families() {
    // Nari Ultimate: Avnera feature report 0xFF on MI_05, the PID is the
    // base station.
    let n = entry(0x051a);
    assert_eq!(
        (channel(n), n.iface(), n.link),
        (HidChannel::Avnera, Some(5), Link::Dongle)
    );
    // Kraken V3 X: Kraken 37-byte output reports on MI_03.
    assert_eq!(channel(entry(0x0537)), HidChannel::Kraken37);
    // Kraken V3 Pro and its dongle 0x052C: a virtual COM port.
    for pid in [0x052d, 0x052c] {
        assert_eq!(
            entry(pid).transport,
            TransportSpec::Serial {
                framing: SerialFraming::Nxp
            }
        );
    }
    // Barracuda Pro: Macronix framing in output report 1, no routing byte
    // and no transaction id; BlackShark V2 Pro: report 2.
    for (pid, framing) in [(0x0539, OpFraming::MxicT1), (0x0555, OpFraming::Mxic)] {
        let HidChannel::AudioOp {
            framing: f,
            route,
            tid,
            ..
        } = channel(entry(pid))
        else {
            panic!("{pid:04x}: not the audio opcode channel");
        };
        assert_eq!((f, route, tid), (framing, None, None));
    }
    // Kraken BT Kitty Edition: Bluetooth LE GATT, Razer's 128-bit service.
    assert_eq!(
        entry(0x0530).transport,
        TransportSpec::Ble {
            service: Guid(0x416d656c_2d52_617a_6572_424c4501f40a),
            framing: BleFraming::AudioOp
        }
    );
    // Audio Mixer: its own report set on MI_06.
    let m = entry(0x053e);
    assert_eq!(
        (m.category, channel(m), m.iface()),
        (Category::Mixer, HidChannel::Mixer, Some(6))
    );
    // Seiren V2 Pro: only through Razer's DLL.
    let s = entry(0x0542);
    assert!(matches!(s.transport, TransportSpec::Unsupported(_)));
    assert!(s.caps.is_empty());
}

/// Rules of the generator that every generated audio entry follows.
#[test]
fn every_audio_entry() {
    assert!(DEVICES.len() > 100);
    assert!(
        DEVICES.windows(2).all(|w| w[0].pid < w[1].pid),
        "sorted by PID, each once"
    );
    for d in DEVICES {
        let who = format!("{:04x} {}", d.pid, d.name);
        assert!(
            matches!(
                d.category,
                Category::Headset
                    | Category::Earbuds
                    | Category::Speaker
                    | Category::Microphone
                    | Category::Mixer
            ),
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
            (product.name, product.category),
            (d.name, d.category),
            "{who}"
        );
        match d.transport {
            TransportSpec::Unsupported(_) => assert!(d.caps.is_empty(), "{who}"),
            TransportSpec::Hid { channel, .. } => {
                assert_ne!(d.link, Link::Bluetooth, "{who}");
                if let Some((frame, tid, timing)) = d.p25() {
                    assert!(frame.check().is_ok(), "{who}");
                    assert_eq!((frame.io, tid), (ReportIo::Feature, P25_ROLLING), "{who}");
                    let base = Timing::for_link(d.link);
                    assert_eq!(timing, base, "{who}");
                    assert!(d.has(|c| *c == Cap::DeviceMode), "{who}");
                } else {
                    assert!(!d.has(|c| *c == Cap::DeviceMode), "{who}");
                }
                if let HidChannel::AudioOp {
                    framing,
                    route,
                    tid,
                    ..
                } = channel
                {
                    let p40 = framing == OpFraming::P40Out;
                    assert_eq!(route.is_some(), p40, "{who}");
                    assert_eq!(tid.is_some(), p40, "{who}");
                    if p40 {
                        let want = if d.link == Link::Wired { 0x00 } else { 0x80 };
                        assert_eq!(route, Some(want), "{who}");
                    }
                }
                if let HidChannel::P40 { tid, .. } = channel {
                    // only the Barracuda V2 Pro's Airoha class has its own ids
                    assert_eq!(tid.is_some(), d.product == 0x0593, "{who}");
                }
            }
            TransportSpec::Ble { .. } => assert_eq!(d.link, Link::Bluetooth, "{who}"),
            TransportSpec::Serial { .. } => {}
            TransportSpec::Uvc => panic!("{who}: a camera"),
        }
        for c in d.caps {
            if let Cap::Audio { ops, eq_presets } = c {
                assert_ne!(*ops, AudioMask::NONE, "{who}: an empty audio cap");
                assert_eq!(
                    !eq_presets.is_empty(),
                    ops.contains(AudioMask::EQ_PRESET),
                    "{who}"
                );
                let mut ids: Vec<u8> = eq_presets.iter().map(|p| p.id).collect();
                ids.dedup();
                assert_eq!(ids.len(), eq_presets.len(), "{who}: a preset twice");
            }
        }
    }
}
