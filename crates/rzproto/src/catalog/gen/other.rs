//! Generated file: do not edit by hand. The generator is not part of this
//! repository.

use crate::catalog::*;

#[rustfmt::skip]
pub static DEVICES: &[DeviceInfo] = &[
    DeviceInfo {
        pid: 0x0301, name: "Razer Philips Hue", product: 0x0301,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Philips Hue: lights behind a Hue bridge on the network, driven through a native DLL"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x030c, name: "Razer Key Light Chroma", product: 0x030c,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Wi-Fi light: Synapse drives it through a native DLL; its network protocol is not known"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x030d, name: "Razer Aether Lamp Pro", product: 0x030d,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Wi-Fi light: Synapse drives it through a native DLL; its network protocol is not known"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x030e, name: "Razer Aether Lamp", product: 0x030e,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Wi-Fi light: Synapse drives it through a native DLL; its network protocol is not known"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x030f, name: "Razer Aether Light Bulb", product: 0x030f,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Wi-Fi light: Synapse drives it through a native DLL; its network protocol is not known"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0310, name: "Razer Aether Light Strip", product: 0x0310,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Wi-Fi light: Synapse drives it through a native DLL; its network protocol is not known"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0316, name: "Razer Aether Monitor Light Bar", product: 0x0316,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Wi-Fi light: Synapse drives it through a native DLL; its network protocol is not known"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0317, name: "Razer Aether Standing Light Bars", product: 0x0317,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Wi-Fi light: Synapse drives it through a native DLL; its network protocol is not known"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0566, name: "Razer Wireless Control Pod", product: 0x0566,
        category: Category::Other, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble { service: Guid(0x0000fd6500001000800000805f9b34fb), framing: BleFraming::P30Be },
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a3f, name: "Razer Wolverine V3 Pro", product: 0x0a4c,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Xbox mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a43, name: "Razer Wolverine V3 Tournament Edition", product: 0x0a45,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Xbox mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a45, name: "Razer Wolverine V3 Tournament Edition", product: 0x0a45,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a4c, name: "Razer Wolverine V3 Pro", product: 0x0a4c,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 10, step_ms: 10, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Lighting {
                family: LightFamily::L0f,
                regions: &[
                    Region { id: 0x00, name: "all" },
                ],
                effects: EffectMask::OFF.with(EffectMask::SPECTRUM),
                brightness: BrightnessKind::Hw,
                matrix: None,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a57, name: "Razer Wolverine V3 Pro PC", product: 0x0a57,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 30, step_ms: 30, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::DPAD).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a59, name: "Razer Wolverine V3 Pro PC", product: 0x0a57,
        category: Category::Controller, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::DPAD).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a5a, name: "Razer Wolverine V3 TE PC", product: 0x0a5a,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::DPAD).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a72, name: "Razer Wolverine V4 Pro", product: 0x0a74,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Xbox mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a74, name: "Razer Wolverine V4 Pro", product: 0x0a74,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 30, step_ms: 30, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY).with(ControllerMask::USB_MODE),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a75, name: "Razer Wolverine V4 Pro", product: 0x0a74,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 30, step_ms: 30, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY).with(ControllerMask::USB_MODE),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a76, name: "Razer Wolverine V4 Pro", product: 0x0a74,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Xbox mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a78, name: "Razer Wolverine V4 Pro", product: 0x0a74,
        category: Category::Controller, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY).with(ControllerMask::USB_MODE),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a79, name: "Razer Wolverine V4 Pro", product: 0x0a74,
        category: Category::Controller, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY).with(ControllerMask::USB_MODE),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a7a, name: "Razer Wolverine V4 Tournament Edition", product: 0x0a7c,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Xbox mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a7c, name: "Razer Wolverine V4 Tournament Edition", product: 0x0a7c,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 30, step_ms: 30, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY).with(ControllerMask::USB_MODE),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a7d, name: "Razer Wolverine V4 Tournament Edition", product: 0x0a7c,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x0a, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 30, step_ms: 30, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                    ButtonDef { id: 0x3d, name: "share" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::VIBRATION).with(ControllerMask::CIRCULARITY).with(ControllerMask::USB_MODE),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0d03, name: "Razer Ripsaw HD", product: 0x0d03,
        category: Category::CaptureCard, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: None,
            channel: HidChannel::Ripsaw,
            aux: None,
        },
        caps: &[
            Cap::Capture,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0d06, name: "Razer Stream Controller", product: 0x0d06,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Loupedeck-based stream controller: its keys, dials and screens belong to the Loupedeck software"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0d09, name: "Razer Stream Controller X", product: 0x0d09,
        category: Category::Other, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Loupedeck-based stream controller: its keys, dials and screens belong to the Loupedeck software"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0e03, name: "Razer Kiyo", product: 0x0e03,
        category: Category::Camera, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Uvc,
        caps: &[
            Cap::Camera {
                controls: CameraMask::BRIGHTNESS.with(CameraMask::CONTRAST).with(CameraMask::SATURATION).with(CameraMask::WHITE_BALANCE).with(CameraMask::FOCUS).with(CameraMask::ZOOM),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0e05, name: "Razer Kiyo Pro", product: 0x0e05,
        category: Category::Camera, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Uvc,
        caps: &[
            Cap::Camera {
                controls: CameraMask::BRIGHTNESS.with(CameraMask::CONTRAST).with(CameraMask::SATURATION).with(CameraMask::WHITE_BALANCE).with(CameraMask::FOCUS).with(CameraMask::ZOOM),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0e06, name: "Razer Kiyo X", product: 0x0e06,
        category: Category::Camera, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::Family,
        transport: TransportSpec::Uvc,
        caps: &[
            Cap::Camera {
                controls: CameraMask::BRIGHTNESS.with(CameraMask::CONTRAST).with(CameraMask::SATURATION).with(CameraMask::WHITE_BALANCE).with(CameraMask::FOCUS).with(CameraMask::ZOOM),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0e08, name: "Razer Kiyo Pro Ultra", product: 0x0e08,
        category: Category::Camera, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Uvc,
        caps: &[
            Cap::Camera {
                controls: CameraMask::BRIGHTNESS.with(CameraMask::CONTRAST).with(CameraMask::SATURATION).with(CameraMask::WHITE_BALANCE).with(CameraMask::EXPOSURE).with(CameraMask::FOCUS).with(CameraMask::ZOOM).with(CameraMask::PAN_TILT),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0e0a, name: "Razer Kiyo V2 Pro", product: 0x0e0a,
        category: Category::Camera, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Uvc,
        caps: &[
            Cap::Camera {
                controls: CameraMask::BRIGHTNESS.with(CameraMask::CONTRAST).with(CameraMask::SATURATION).with(CameraMask::SHARPNESS).with(CameraMask::GAIN).with(CameraMask::WHITE_BALANCE).with(CameraMask::EXPOSURE).with(CameraMask::FOCUS).with(CameraMask::ZOOM).with(CameraMask::PAN_TILT),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0e0b, name: "Razer Kiyo V2", product: 0x0e0b,
        category: Category::Camera, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Uvc,
        caps: &[
            Cap::Camera {
                controls: CameraMask::BRIGHTNESS.with(CameraMask::CONTRAST).with(CameraMask::SATURATION).with(CameraMask::WHITE_BALANCE).with(CameraMask::EXPOSURE).with(CameraMask::FOCUS).with(CameraMask::ZOOM).with(CameraMask::PAN_TILT),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0e0c, name: "Razer Kiyo V2 X", product: 0x0e0c,
        category: Category::Camera, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Uvc,
        caps: &[
            Cap::Camera {
                controls: CameraMask::BRIGHTNESS.with(CameraMask::CONTRAST).with(CameraMask::SATURATION).with(CameraMask::WHITE_BALANCE).with(CameraMask::EXPOSURE).with(CameraMask::FOCUS).with(CameraMask::ZOOM).with(CameraMask::PAN_TILT),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1012, name: "Razer Kitsune", product: 0x1013,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("PlayStation mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1013, name: "Razer Kitsune", product: 0x1013,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 10, step_ms: 10, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::L0f,
                regions: &[
                    Region { id: 0x00, name: "all" },
                ],
                effects: EffectMask::OFF.with(EffectMask::SPECTRUM),
                brightness: BrightnessKind::Hw,
                matrix: None,
            },
            Cap::Controller { features: ControllerMask::SOCD.with(ControllerMask::MODE_SWITCH) },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1024, name: "Razer Wolverine V3 Pro Playstation", product: 0x1025,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("PlayStation mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1025, name: "Razer Wolverine V3 Pro Playstation", product: 0x1025,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 10, step_ms: 10, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1026, name: "Razer Wolverine V3 Pro Playstation", product: 0x1025,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("PlayStation mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1027, name: "Razer Wolverine V3 Pro Playstation", product: 0x1025,
        category: Category::Controller, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1028, name: "Razer Wolverine V3 Pro Playstation", product: 0x1025,
        category: Category::Controller, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x102f, name: "Razer Raiju V3 Pro Signature Edition", product: 0x1030,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("PlayStation mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1030, name: "Razer Raiju V3 Pro Signature Edition", product: 0x1030,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing { first_ms: 10, step_ms: 10, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1031, name: "Razer Raiju V3 Pro Signature Edition", product: 0x1030,
        category: Category::Controller, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("PlayStation mode: Synapse configures the controller in its PC mode only"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1032, name: "Razer Raiju V3 Pro Signature Edition", product: 0x1030,
        category: Category::Controller, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x04, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Buttons {
                ids: &[
                    ButtonDef { id: 0x10, name: "m1" }, ButtonDef { id: 0x11, name: "m2" }, ButtonDef { id: 0x12, name: "m3" },
                    ButtonDef { id: 0x13, name: "m4" }, ButtonDef { id: 0x14, name: "m5" }, ButtonDef { id: 0x15, name: "m6" },
                ],
                hypershift: false,
                side_plate: false,
            },
            Cap::Controller {
                features: ControllerMask::DEADZONE.with(ControllerMask::SENSITIVITY).with(ControllerMask::TRIGGERS).with(ControllerMask::SOCD).with(ControllerMask::DPAD).with(ControllerMask::CIRCULARITY),
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1033, name: "Razer Raiju V3 Pro Signature Edition", product: 0x1030,
        category: Category::Controller, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
];
