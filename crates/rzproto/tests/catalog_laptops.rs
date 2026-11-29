//! The generated laptops table (`catalog/gen/laptops.rs`).
//!
//! Spot checks of a few PIDs, each value read by hand from the device
//! catalog the table is generated from (enriched from each product's
//! Synapse app), and the rules every generated laptop entry follows.

use rzproto::catalog::gen::laptops::DEVICES;
use rzproto::catalog::*;

fn entry(pid: u16) -> &'static DeviceInfo {
    DEVICES
        .iter()
        .find(|d| d.pid == pid)
        .unwrap_or_else(|| panic!("{pid:04x} not in the laptops table"))
}

fn cap(d: &DeviceInfo, f: impl Fn(&Cap) -> bool) -> Option<&'static Cap> {
    d.caps.iter().find(|c| f(c))
}

struct Light {
    family: LightFamily,
    regions: Vec<u8>,
    effects: EffectMask,
    matrix: Option<(u8, u8)>,
}

fn lighting(d: &DeviceInfo) -> Light {
    match cap(d, |c| matches!(c, Cap::Lighting { .. })) {
        Some(&Cap::Lighting {
            family,
            regions,
            effects,
            brightness,
            matrix,
        }) => {
            assert_eq!(brightness, BrightnessKind::Hw, "{:04x}", d.pid);
            Light {
                family,
                regions: regions.iter().map(|r| r.id).collect(),
                effects,
                matrix,
            }
        }
        _ => panic!("{:04x}: no lighting", d.pid),
    }
}

struct Thermal {
    fans: u8,
    modes: Vec<(u8, &'static str)>,
    rpm: (u16, u16),
    custom_levels: bool,
    gpu_mode: bool,
}

fn thermal(d: &DeviceInfo) -> Thermal {
    match cap(d, |c| matches!(c, Cap::Thermal { .. })) {
        Some(&Cap::Thermal {
            fans,
            modes,
            rpm,
            custom_levels,
            gpu_mode,
        }) => Thermal {
            fans,
            modes: modes.iter().map(|m| (m.id, m.name)).collect(),
            rpm: (rpm.min, rpm.max),
            custom_levels,
            gpu_mode,
        },
        _ => panic!("{:04x}: no thermal", d.pid),
    }
}

fn misc(d: &DeviceInfo) -> LaptopMask {
    match cap(d, |c| matches!(c, Cap::LaptopMisc { .. })) {
        Some(&Cap::LaptopMisc { features }) => features,
        _ => LaptopMask::NONE,
    }
}

fn power_bits(d: &DeviceInfo) -> Option<u32> {
    match cap(d, |c| matches!(c, Cap::PowerBits { .. })) {
        Some(&Cap::PowerBits { mask }) => Some(mask),
        _ => None,
    }
}

const ROLLING: TidPolicy = TidPolicy::Rolling { or: 0, wrap: 31 };
const GAME_MODE: Cap = Cap::GameMode {
    cmd: GameModeCmd::Laptop08,
};
const CHARGE_LIMIT: Cap = Cap::ChargeLimit {
    range: Span::new(50, 80),
};

#[test]
fn blade_18_2026() {
    // 0x02E1, series 12: BatchSender lighting, custom frames on MI_03, a
    // linear 1x114 frame; six modes; every function light; 07/0f charge
    // override (4) and local dimming (8).
    let e = entry(0x02e1);
    assert_eq!(e.name, "Razer Blade 18");
    assert_eq!(e.provenance, Provenance::ProductApp);
    assert_eq!(
        e.transport,
        TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: ROLLING,
                timing: Timing::WIRED
            },
            aux: Some(AuxChannel {
                iface: Some(3),
                report_id: 0,
                len: 90,
                io: ReportIo::Feature
            }),
        }
    );
    let l = lighting(e);
    assert_eq!(l.family, LightFamily::Laptop03Batch);
    assert_eq!(l.regions, [4, 5]);
    assert_eq!(l.matrix, Some((1, 114)));
    assert!(l
        .effects
        .contains(EffectMask::STATIC | EffectMask::WAVE | EffectMask::CUSTOM));
    let t = thermal(e);
    assert_eq!(t.fans, 2);
    assert_eq!(
        t.modes,
        [
            (0, "balanced"),
            (5, "silent"),
            (2, "performance"),
            (1, "turbo"),
            (4, "custom"),
            (3, "battery-saver")
        ]
    );
    assert_eq!(t.rpm, (3300, 5400));
    assert!(t.custom_levels && t.gpu_mode);
    assert!(e.has(|c| *c == GAME_MODE));
    assert!(e.has(|c| *c == CHARGE_LIMIT));
    assert_eq!(power_bits(e), Some(4 | 8));
    assert_eq!(
        misc(e),
        LaptopMask::FN_KEY
            | LaptopMask::TOUCHPAD_LED
            | LaptopMask::MUTE_LEDS
            | LaptopMask::BOOT_ANIMATION
            | LaptopMask::MINI_LED
    );
}

#[test]
fn blade_15_base_2020() {
    // 0x0255: LedMatrix lighting (03/0a after the frame), one 1x16 row,
    // the lid logo; balanced, creator and gaming; nothing else.
    let e = entry(0x0255);
    assert_eq!(e.name, "Razer Blade 15 Base Model");
    assert_eq!(e.iface(), Some(2));
    let l = lighting(e);
    assert_eq!(l.family, LightFamily::Laptop03);
    assert_eq!(l.regions, [4, 5]);
    assert_eq!(l.matrix, Some((1, 16)));
    let t = thermal(e);
    assert_eq!(t.modes, [(0, "balanced"), (2, "creator"), (1, "gaming")]);
    assert_eq!(t.rpm, (4200, 5500));
    assert!(!t.custom_levels && !t.gpu_mode);
    assert_eq!(e.caps.len(), 2, "lighting and thermal only");
}

#[test]
fn razer_book_13() {
    // 0x026A: frames shown as their rows arrive (no 03/0a), per key 6x16,
    // no lid logo; balanced, battery saver and performance (byte 2).
    let e = entry(0x026a);
    assert_eq!(e.name, "Razer Book 13");
    let l = lighting(e);
    assert_eq!(l.family, LightFamily::Laptop03Direct);
    assert_eq!(l.regions, [5]);
    assert_eq!(l.matrix, Some((6, 16)));
    assert_eq!(e.transport, entry(0x0233).transport);
    let t = thermal(e);
    assert_eq!(
        t.modes,
        [(0, "balanced"), (3, "battery-saver"), (2, "performance")]
    );
    assert_eq!(t.rpm, (2700, 5500));
}

#[test]
fn blade_18_2025() {
    // 0x02C7: a 7x19 matrix, the VC LED (38) next to the logo and the
    // backlight; performance (2) and turbo (1) are separate modes.
    let e = entry(0x02c7);
    let l = lighting(e);
    assert_eq!(l.family, LightFamily::Laptop03Direct);
    assert_eq!(l.matrix, Some((7, 19)));
    assert_eq!(l.regions, [4, 5, 38]);
    let ids: Vec<u8> = thermal(e).modes.iter().map(|m| m.0).collect();
    assert_eq!(ids, [0, 5, 2, 1, 4, 3]);
    assert!(e.has(|c| *c == GAME_MODE));
    assert_eq!(power_bits(e), Some(4));
}

#[test]
fn blade_16_2025() {
    // 0x02C6: LedMatrix lighting on a per-key board whose editions have
    // 6x16 or 6x17: the larger one. Hyperboost is mode 7.
    let e = entry(0x02c6);
    let l = lighting(e);
    assert_eq!(l.family, LightFamily::Laptop03);
    assert_eq!(l.matrix, Some((6, 17)));
    assert!(thermal(e).modes.contains(&(7, "hyperboost")));
    assert_eq!(
        misc(e),
        LaptopMask::FN_KEY
            | LaptopMask::MUTE_LEDS
            | LaptopMask::BOOT_ANIMATION
            | LaptopMask::MINI_LED
    );
}

#[test]
fn power_bits_and_charge_limit() {
    // 0x029D Blade 14 (2023): CPU boost (1) and max fan speed (2).
    let b14 = entry(0x029d);
    assert_eq!(power_bits(b14), Some(1 | 2));
    assert!(b14.has(|c| *c == CHARGE_LIMIT));
    assert!(!b14.has(|c| *c == GAME_MODE));
    // 0x028B Blade 17 (2022): the battery optimizer, no 07/0f bit, no
    // function lights.
    let b17 = entry(0x028b);
    assert!(b17.has(|c| *c == CHARGE_LIMIT));
    assert_eq!(power_bits(b17), None);
    assert_eq!(misc(b17), LaptopMask::NONE);
    let t = thermal(b17);
    assert_eq!(t.modes, [(0, "balanced"), (5, "silent"), (4, "custom")]);
    assert_eq!(t.rpm, (2200, 5300));
    // 0x0233 Blade 15 Advanced (2018): neither.
    let old = entry(0x0233);
    assert!(!old.has(|c| matches!(c, Cap::ChargeLimit { .. } | Cap::PowerBits { .. })));
}

/// Rules of the generator that every generated laptop entry follows.
#[test]
fn every_laptop_entry() {
    assert_eq!(DEVICES.len(), 41);
    assert!(
        DEVICES.windows(2).all(|w| w[0].pid < w[1].pid),
        "sorted by PID, each once"
    );
    for d in DEVICES {
        let who = format!("{:04x} {}", d.pid, d.name);
        assert_eq!(d.category, Category::Laptop, "{who}");
        assert_eq!((d.link, d.product), (Link::Wired, d.pid), "{who}");
        assert_eq!(d.status, Status::FromSynapse, "{who}");
        assert_eq!(d.lock, None, "{who}");
        assert!(
            by_pid(d.pid).is_some_and(|e| std::ptr::eq(e, d)),
            "{who}: shadowed"
        );
        assert_eq!(d.iface(), Some(2), "{who}");
        assert_eq!(
            d.p25(),
            Some((P25Frame::STANDARD, ROLLING, Timing::WIRED)),
            "{who}"
        );
        let l = lighting(d);
        let TransportSpec::Hid { aux, .. } = d.transport else {
            panic!("{who}: not HID");
        };
        match l.family {
            LightFamily::Laptop03 | LightFamily::Laptop03Direct => assert_eq!(aux, None, "{who}"),
            LightFamily::Laptop03Batch => assert_eq!(aux.and_then(|a| a.iface), Some(3), "{who}"),
            f => panic!("{who}: lighting family {f:?}"),
        }
        assert!(l.regions.contains(&5), "{who}: backlight");
        assert!(
            l.effects.contains(EffectMask::OFF | EffectMask::STATIC),
            "{who}"
        );
        assert!(l.matrix.is_some(), "{who}");
        let t = thermal(d);
        assert_eq!(t.fans, 2, "{who}");
        assert!(t.rpm.0 > 0 && t.rpm.0 < t.rpm.1, "{who}");
        let mut ids: Vec<u8> = t.modes.iter().map(|m| m.0).collect();
        assert_eq!(ids[0], 0, "{who}: balanced first");
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), t.modes.len(), "{who}: a mode twice");
        assert_eq!(
            t.custom_levels,
            t.modes.iter().any(|m| m.0 == 4),
            "{who}: custom levels with the custom mode"
        );
        if let Some(&Cap::ChargeLimit { range }) = cap(d, |c| matches!(c, Cap::ChargeLimit { .. }))
        {
            assert!(range.min <= range.max && range.max <= 100, "{who}");
        }
        if let Some(mask) = power_bits(d) {
            assert!(mask != 0 && mask & !0x0f == 0, "{who}: {mask:#x}");
        }
        // Not on laptops: battery (Windows reads it), device mode (no laptop
        // code path sends it), the peripherals' families.
        assert!(
            !d.has(|c| matches!(
                c,
                Cap::Battery { .. } | Cap::DeviceMode | Cap::Dpi { .. } | Cap::Polling { .. }
            )),
            "{who}"
        );
    }
}
