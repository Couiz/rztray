//! Test entries and helpers: an untested mouse and keyboard whose
//! parameters differ from the verified devices where the catalog allows
//! it (rolling ids, minutes with little-endian order, rounding up, DPI
//! steps), and sessions over a fake device.

use crate::catalog::*;
use crate::io::fake::FakeDevice;
use crate::session::Session;

/// No waiting, so tests run fast.
pub const FAST: Timing = Timing {
    first_ms: 0,
    step_ms: 0,
    attempts: 5,
};

const fn rolling(iface: u8) -> TransportSpec {
    TransportSpec::Hid {
        iface: Some(iface),
        channel: HidChannel::P25 {
            frame: P25Frame::STANDARD,
            tid: TidPolicy::Rolling { or: 0, wrap: 31 },
            timing: FAST,
        },
        aux: None,
    }
}

static BUTTONS: [ButtonDef; 3] = [
    ButtonDef {
        id: 0x01,
        name: "left",
    },
    ButtonDef {
        id: 0x02,
        name: "right",
    },
    ButtonDef {
        id: 0x60,
        name: "bottom",
    },
];

static REGIONS: [Region; 2] = [
    Region {
        id: 1,
        name: "scroll wheel",
    },
    Region {
        id: 4,
        name: "logo",
    },
];

/// An untested wireless mouse.
pub static TEST_MOUSE: DeviceInfo = DeviceInfo {
    pid: 0xfff0,
    name: "Test Mouse",
    product: 0xfff0,
    category: Category::Mouse,
    link: Link::Dongle,
    status: Status::FromSynapse,
    provenance: Provenance::ProductApp,
    transport: rolling(3),
    caps: &[
        Cap::Battery {
            charge: ChargeEnc::Enum,
        },
        Cap::Sleep {
            unit: TimeUnit::Minutes,
            range: Span::new(1, 15),
            toggle: false,
            order: ByteOrder::Little,
        },
        Cap::LowBattery {
            range: Span::new(5, 50),
            round: Rounding::Ceil,
        },
        Cap::Dpi {
            min: 100,
            max: 30000,
            step: 50,
            xy: false,
            stages: 3,
            cmd: DpiCmd::Stages0406,
        },
        Cap::Polling {
            cmd: PollingCmd::Hyper40,
            rates: &[125, 1000, 4000],
        },
        Cap::Tracking {
            engine: TrackingEngine::AsymmetricLift,
        },
        Cap::Rotation {
            range: Span::new(-30, 30),
        },
        Cap::DynamicSensitivity,
        Cap::Buttons {
            ids: &BUTTONS,
            hypershift: false,
            side_plate: false,
        },
        Cap::Lighting {
            family: LightFamily::L0f,
            regions: &REGIONS,
            effects: EffectMask::OFF.with(EffectMask::STATIC),
            brightness: BrightnessKind::Hw,
            matrix: None,
        },
        Cap::DongleLeds {
            kind: DongleLedKind::Three0715,
        },
        Cap::LinkQuality,
        Cap::Scroll {
            features: ScrollMask::MODE,
        },
        Cap::DeviceMode,
    ],
    lock: None,
};

/// The same mouse, verified.
pub static TEST_MOUSE_VERIFIED: DeviceInfo = DeviceInfo {
    status: Status::Verified,
    lock: Some("test-mouse"),
    ..TEST_MOUSE
};

static KBD_REGIONS: [Region; 1] = [Region {
    id: 0,
    name: "backlight",
}];

/// An untested keyboard.
pub static TEST_KBD: DeviceInfo = DeviceInfo {
    pid: 0xfff1,
    name: "Test Keyboard",
    product: 0xfff1,
    category: Category::Keyboard,
    link: Link::Wired,
    status: Status::FromSynapse,
    provenance: Provenance::Family,
    transport: rolling(2),
    caps: &[
        Cap::Sleep {
            unit: TimeUnit::Minutes,
            range: Span::new(15, 60),
            toggle: true,
            order: ByteOrder::Big,
        },
        Cap::Dim {
            minutes: Span::new(1, 15),
            level: 0x20,
        },
        Cap::Lighting {
            family: LightFamily::L0f,
            regions: &KBD_REGIONS,
            effects: EffectMask::OFF
                .with(EffectMask::STATIC)
                .with(EffectMask::SPECTRUM),
            brightness: BrightnessKind::Hw,
            matrix: Some((6, 22)),
        },
        Cap::GameMode {
            cmd: GameModeCmd::Led0300,
        },
        Cap::Profiles { slots: 3 },
        Cap::Keys {
            read: KeysRead::Single8d,
            write: KeysWrite::Assign0d,
            layers: 1,
            keypad: false,
        },
    ],
    lock: None,
};

/// A fake device on the standard frame.
pub fn fake() -> FakeDevice {
    FakeDevice::default()
}

/// A session of `info` over `fake`.
pub fn session(info: &'static DeviceInfo, fake: &FakeDevice) -> Session {
    fake.set_link(info.link);
    Session::with_io(info, info.link, Box::new(fake.clone())).unwrap()
}
