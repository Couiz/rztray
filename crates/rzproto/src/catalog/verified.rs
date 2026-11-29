//! Hand-written entries for the devices we own and checked on hardware:
//! the Viper V4 Pro and the BlackWidow V3 Pro (docs/devices.md, "Verified
//! devices"). They describe exactly what `Device` and `Keyboard` do, and
//! the generator skips their PIDs.

use super::*;
use crate::device::{
    DPI_MAX, DPI_MIN, LOW_BATTERY_RANGE, MAX_DPI_STAGES, POLLING_RATES, ROTATION_RANGE, SLEEP_RANGE,
};
use crate::keyboard::{
    KBD_DIM_MINUTES, KBD_LOW_BATTERY_RANGE, KBD_PROFILES, KBD_SLEEP_MINUTES, KBD_TID_WIRED,
    KBD_TID_WIRELESS,
};
use crate::proto::p25::TRANSACTION_ID;

/// The standard 90-byte report channel with a fixed transaction id.
const fn p25(iface: u8, tid: u8, timing: Timing) -> TransportSpec {
    TransportSpec::Hid {
        iface: Some(iface),
        channel: HidChannel::P25 {
            frame: P25Frame::STANDARD,
            tid: TidPolicy::Fixed(tid),
            timing,
        },
        aux: None,
    }
}

const MOUSE: &str = "Razer Viper V4 Pro";
const MOUSE_PRODUCT: u16 = 0x00e5;
const MOUSE_LOCK: &str = "viper-v4-pro";
/// The configuration collection: interface MI_03.
const MOUSE_IFACE: u8 = 3;

static MOUSE_BUTTONS: [ButtonDef; 8] = [
    ButtonDef {
        id: 0x01,
        name: "left",
    },
    ButtonDef {
        id: 0x02,
        name: "right",
    },
    ButtonDef {
        id: 0x03,
        name: "middle",
    },
    ButtonDef {
        id: 0x04,
        name: "back",
    },
    ButtonDef {
        id: 0x05,
        name: "forward",
    },
    ButtonDef {
        id: 0x09,
        name: "wheel-up",
    },
    ButtonDef {
        id: 0x0a,
        name: "wheel-down",
    },
    ButtonDef {
        id: 0x60,
        name: "bottom",
    },
];

/// What both links of the mouse have.
macro_rules! mouse_caps {
    ($($extra:expr),* $(,)?) => {
        &[
            Cap::Battery {
                charge: ChargeEnc::Bool,
            },
            Cap::Sleep {
                unit: TimeUnit::Seconds,
                range: Span::new(*SLEEP_RANGE.start(), *SLEEP_RANGE.end()),
                toggle: false,
                order: ByteOrder::Big,
            },
            Cap::LowBattery {
                range: Span::new(*LOW_BATTERY_RANGE.start(), *LOW_BATTERY_RANGE.end()),
                round: Rounding::HalfUp,
            },
            Cap::Dpi {
                min: DPI_MIN,
                max: DPI_MAX,
                step: 1,
                xy: true,
                stages: MAX_DPI_STAGES as u8,
                cmd: DpiCmd::Stages0406,
            },
            Cap::Polling {
                cmd: PollingCmd::Hyper40,
                rates: &POLLING_RATES,
            },
            Cap::Tracking {
                engine: TrackingEngine::AsymmetricLift,
            },
            Cap::Rotation {
                range: Span::new(*ROTATION_RANGE.start(), *ROTATION_RANGE.end()),
            },
            Cap::DynamicSensitivity,
            Cap::Buttons {
                ids: &MOUSE_BUTTONS,
                hypershift: true,
                side_plate: false,
            },
            Cap::DeviceMode,
            $($extra),*
        ]
    };
}

const KBD: &str = "Razer BlackWidow V3 Pro";
const KBD_PRODUCT: u16 = 0x025a;
const KBD_LOCK: &str = "blackwidow-v3-pro";
/// The configuration collection: interface MI_02.
const KBD_IFACE: u8 = 2;

static KBD_REGIONS: [Region; 1] = [Region {
    id: 0,
    name: "backlight",
}];

static KBD_CAPS: &[Cap] = &[
    Cap::Battery {
        charge: ChargeEnc::Enum,
    },
    Cap::Sleep {
        unit: TimeUnit::Minutes,
        range: Span::new(*KBD_SLEEP_MINUTES.start(), *KBD_SLEEP_MINUTES.end()),
        toggle: true,
        order: ByteOrder::Big,
    },
    Cap::LowBattery {
        range: Span::new(*KBD_LOW_BATTERY_RANGE.start(), *KBD_LOW_BATTERY_RANGE.end()),
        round: Rounding::HalfUp,
    },
    Cap::Dim {
        minutes: Span::new(*KBD_DIM_MINUTES.start(), *KBD_DIM_MINUTES.end()),
        level: 0x14,
    },
    Cap::Lighting {
        family: LightFamily::L0f,
        regions: &KBD_REGIONS,
        effects: EffectMask::OFF
            .with(EffectMask::STATIC)
            .with(EffectMask::BREATHING)
            .with(EffectMask::SPECTRUM)
            .with(EffectMask::WAVE)
            .with(EffectMask::REACTIVE)
            .with(EffectMask::RIPPLE)
            .with(EffectMask::STARLIGHT)
            .with(EffectMask::WHEEL),
        brightness: BrightnessKind::Hw,
        matrix: Some((6, 22)),
    },
    Cap::GameMode {
        cmd: GameModeCmd::Led0300,
    },
    Cap::Profiles {
        slots: *KBD_PROFILES.end(),
    },
    Cap::Keys {
        read: KeysRead::Single8d,
        write: KeysWrite::Assign0d,
        layers: 2,
        keypad: false,
    },
    Cap::DeviceMode,
];

pub static DEVICES: &[DeviceInfo] = &[
    DeviceInfo {
        pid: 0x00e5,
        name: MOUSE,
        product: MOUSE_PRODUCT,
        category: Category::Mouse,
        link: Link::Wired,
        status: Status::Verified,
        provenance: Provenance::Hardware,
        transport: p25(MOUSE_IFACE, TRANSACTION_ID, Timing::WIRED),
        caps: mouse_caps!(),
        lock: Some(MOUSE_LOCK),
    },
    DeviceInfo {
        pid: 0x00e6,
        name: MOUSE,
        product: MOUSE_PRODUCT,
        category: Category::Mouse,
        link: Link::Dongle,
        status: Status::Verified,
        provenance: Provenance::Hardware,
        transport: p25(MOUSE_IFACE, TRANSACTION_ID, Timing::DONGLE),
        caps: mouse_caps!(
            Cap::DongleLeds {
                kind: DongleLedKind::Three0715,
            },
            Cap::LinkQuality,
        ),
        lock: Some(MOUSE_LOCK),
    },
    DeviceInfo {
        pid: 0x025a,
        name: KBD,
        product: KBD_PRODUCT,
        category: Category::Keyboard,
        link: Link::Wired,
        status: Status::Verified,
        provenance: Provenance::Hardware,
        transport: p25(KBD_IFACE, KBD_TID_WIRED, Timing::WIRED),
        caps: KBD_CAPS,
        lock: Some(KBD_LOCK),
    },
    DeviceInfo {
        pid: 0x025c,
        name: KBD,
        product: KBD_PRODUCT,
        category: Category::Keyboard,
        link: Link::Dongle,
        status: Status::Verified,
        provenance: Provenance::Hardware,
        transport: p25(KBD_IFACE, KBD_TID_WIRELESS, Timing::DONGLE),
        caps: KBD_CAPS,
        lock: Some(KBD_LOCK),
    },
    // The keyboard over Bluetooth carries no feature reports: Synapse
    // talks the 8-byte-header GATT framing to its GATT service
    // (docs/protocol.md, section 4.9). Not
    // tried on the keyboard yet, so untested, with the battery only.
    DeviceInfo {
        pid: 0x025b,
        name: KBD,
        product: KBD_PRODUCT,
        category: Category::Keyboard,
        link: Link::Bluetooth,
        status: Status::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble {
            service: crate::proto::p30::SERVICE,
            framing: BleFraming::P30,
        },
        caps: &[Cap::Battery {
            charge: ChargeEnc::Enum,
        }],
        lock: None,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Button;

    fn entry(pid: u16) -> &'static DeviceInfo {
        DEVICES.iter().find(|d| d.pid == pid).unwrap()
    }

    #[test]
    fn verified_entries_match_the_legacy_code() {
        // The values Device::new and Keyboard::new pick from the link.
        for (pid, iface, tid, timing) in [
            (crate::PID_WIRED, 3, 0x1f, Timing::WIRED),
            (crate::PID_DONGLE, 3, 0x1f, Timing::DONGLE),
            (crate::KBD_PID_WIRED, 2, 0x1f, Timing::WIRED),
            (crate::KBD_PID_DONGLE, 2, 0x9f, Timing::DONGLE),
        ] {
            let d = entry(pid);
            assert!(d.is_verified());
            assert_eq!(d.iface(), Some(iface));
            assert_eq!(
                d.p25(),
                Some((P25Frame::STANDARD, TidPolicy::Fixed(tid), timing))
            );
            assert_eq!(timing, Timing::for_link(d.link));
        }
        assert_eq!(entry(0x00e5).lock, Some("viper-v4-pro"));
        assert_eq!(entry(0x00e6).lock, Some("viper-v4-pro"));
        assert_eq!(entry(0x025a).lock, Some("blackwidow-v3-pro"));
        assert_eq!(entry(0x025c).lock, Some("blackwidow-v3-pro"));
        let bt = entry(0x025b);
        assert!(!bt.is_verified());
        assert!(matches!(
            bt.transport,
            TransportSpec::Ble {
                framing: BleFraming::P30,
                ..
            }
        ));
    }

    #[test]
    fn mouse_buttons_match_the_button_list() {
        let Some(Cap::Buttons { ids, .. }) = entry(0x00e5)
            .caps
            .iter()
            .find(|c| matches!(c, Cap::Buttons { .. }))
        else {
            panic!("no buttons");
        };
        let names: Vec<(&str, u8)> = ids.iter().map(|b| (b.name, b.id)).collect();
        let legacy: Vec<(&str, u8)> = Button::ALL.iter().map(|(n, b)| (*n, b.0)).collect();
        assert_eq!(names, legacy);
    }

    #[test]
    fn only_the_dongle_has_dongle_caps() {
        let wired = entry(0x00e5);
        let dongle = entry(0x00e6);
        let leds = |c: &Cap| matches!(c, Cap::DongleLeds { .. });
        assert!(!wired.has(leds) && dongle.has(leds));
        assert!(!wired.has(|c| *c == Cap::LinkQuality));
        assert_eq!(dongle.caps.len(), wired.caps.len() + 2);
    }
}
