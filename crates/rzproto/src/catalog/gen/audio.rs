//! Generated file: do not edit by hand. The generator is not part of this
//! repository.

use crate::catalog::*;

#[rustfmt::skip]
pub static DEVICES: &[DeviceInfo] = &[
    DeviceInfo {
        pid: 0x0309, name: "Razer Kraken BT Sanrio Limited Edition", product: 0x0309,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble { service: Guid(0x416d656c2d52617a6572424c4501f40a), framing: BleFraming::AudioOp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "amplified" }, EqPreset { id: 0x02, name: "vocals" },
                    EqPreset { id: 0x03, name: "bass-boost" }, EqPreset { id: 0x04, name: "enhanced-clarity" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0517, name: "Razer Nommo Chroma", product: 0x0517,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0518, name: "Razer Nommo Pro", product: 0x0518,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x051a, name: "Razer Nari Ultimate", product: 0x051a,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::Avnera,
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF), eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x051c, name: "Razer Nari", product: 0x051c,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::Avnera,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF), eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x051e, name: "Razer Nari Essential", product: 0x051e,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Avnera,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF), eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0520, name: "Razer USB Audio Controller", product: 0x0520,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0521, name: "Razer Kraken Kitty Edition", product: 0x0521,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0526, name: "Razer Kraken X USB", product: 0x0526,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0527, name: "Razer Kraken Ultimate", product: 0x0527,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0528, name: "Razer BlackShark V2 Pro", product: 0x0528,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: None,
            channel: HidChannel::Avnera,
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF), eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0529, name: "Razer USB Sound Card", product: 0x0529,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x052c, name: "Razer Kraken V3 Pro", product: 0x052d,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Serial { framing: SerialFraming::Nxp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF), eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x052d, name: "Razer Kraken V3 Pro", product: 0x052d,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Serial { framing: SerialFraming::Nxp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF), eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0530, name: "Razer Kraken BT Kitty Edition", product: 0x0530,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble { service: Guid(0x416d656c2d52617a6572424c4501f40a), framing: BleFraming::AudioOp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "amplified" }, EqPreset { id: 0x02, name: "vocals" },
                    EqPreset { id: 0x03, name: "bass-boost" }, EqPreset { id: 0x04, name: "enhanced-clarity" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0532, name: "Razer Leviathan V2", product: 0x0532,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x08, len: 64, crc: CrcSpec { start: 2, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0533, name: "Razer Kraken V3 HyperSense", product: 0x0533,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0534, name: "Razer Kraken BT - Hello Kitty and Friends Edition", product: 0x0534,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble { service: Guid(0x416d656c2d52617a6572424c4501f40a), framing: BleFraming::AudioOp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "amplified" }, EqPreset { id: 0x02, name: "vocals" },
                    EqPreset { id: 0x03, name: "bass-boost" }, EqPreset { id: 0x04, name: "enhanced-clarity" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0537, name: "Razer Kraken V3 X", product: 0x0537,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0539, name: "Razer Barracuda Pro", product: 0x0539,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::MxicT1, route: None, tid: None, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x053a, name: "Razer Barracuda Pro", product: 0x0539,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::MxicT1, route: None, tid: None, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x053b, name: "Razer Barracuda", product: 0x053b,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::MxicT1, route: None, tid: None, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x053c, name: "Razer Barracuda", product: 0x053b,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::MxicT1, route: None, tid: None, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x053e, name: "Razer Audio Mixer", product: 0x053e,
        category: Category::Mixer, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(6),
            channel: HidChannel::Mixer,
            aux: None,
        },
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0542, name: "Razer Seiren V2 Pro", product: 0x0542,
        category: Category::Microphone, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Synapse sets it only through Razer's native DLL, not over HID"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0543, name: "Razer Seiren V2 X", product: 0x0543,
        category: Category::Microphone, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Synapse sets it only through Razer's native DLL, not over HID"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0548, name: "Razer Leviathan V2 Pro", product: 0x0548,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(4),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x08, len: 64, crc: CrcSpec { start: 2, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0549, name: "Razer Kraken V3", product: 0x0549,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x054a, name: "Razer Leviathan V2 X", product: 0x054a,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x054c, name: "Razer Leviathan V2", product: 0x0532,
        category: Category::Speaker, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0554, name: "Razer Kraken Kitty V2 Pro", product: 0x0554,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0555, name: "Razer BlackShark V2 Pro", product: 0x0555,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::Mxic, route: None, tid: None, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xfa, name: "apex-legends" }, EqPreset { id: 0xfb, name: "cs-go" },
                    EqPreset { id: 0xfc, name: "valorant" }, EqPreset { id: 0xfd, name: "fortnite" }, EqPreset { id: 0xfe, name: "call-of-duty" },
                    EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0558, name: "Razer Leviathan V2 Pro", product: 0x0548,
        category: Category::Speaker, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0559, name: "Razer Leviathan V2 X", product: 0x054a,
        category: Category::Speaker, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x055a, name: "Razer Nommo V2 Pro", product: 0x055a,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x055b, name: "Razer Nommo V2 Pro", product: 0x055a,
        category: Category::Speaker, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x055c, name: "Razer Nommo V2", product: 0x055c,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x055d, name: "Razer Nommo V2", product: 0x055c,
        category: Category::Speaker, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x055e, name: "Razer Nommo V2 X", product: 0x055e,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 90, crc: CrcSpec { start: 2, end: 88, at: 88 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0560, name: "Razer Kraken Kitty V2", product: 0x0560,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0562, name: "Razer Kraken Kitty V2 BT Quartz Edition", product: 0x0562,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble { service: Guid(0x416d656c2d52617a6572424c4501f40a), framing: BleFraming::AudioOp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "amplified" }, EqPreset { id: 0x02, name: "vocals" },
                    EqPreset { id: 0x03, name: "bass-boost" }, EqPreset { id: 0x04, name: "enhanced-clarity" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0565, name: "Razer BlackShark V2 Hyperspeed", product: 0x056e,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Rolling { or: 0x60, wrap: 32 }), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0567, name: "Razer Kraken V4 Pro", product: 0x0567,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0568, name: "Razer Kraken V4 Pro", product: 0x0567,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(4),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x056a, name: "Razer Seiren V3 Mini", product: 0x056a,
        category: Category::Microphone, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 64, crc: CrcSpec { start: 0, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x056b, name: "Razer Kraken V4", product: 0x056b,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x056c, name: "Razer Kraken V4", product: 0x056b,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x056d, name: "Razer Kraken V4 X", product: 0x056d,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x056e, name: "Razer BlackShark V2 Hyperspeed", product: 0x056e,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Rolling { or: 0x60, wrap: 32 }), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x056f, name: "Razer Seiren V3 Chroma", product: 0x056f,
        category: Category::Microphone, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 64, crc: CrcSpec { start: 0, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0570, name: "Razer Clio", product: 0x0570,
        category: Category::Speaker, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: None,
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 64, crc: CrcSpec { start: 0, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio { ops: AudioMask::VOLUME.with(AudioMask::AUTO_OFF), eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0572, name: "Razer Kraken V4 Pro", product: 0x0567,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0574, name: "Razer Barracuda X Chroma", product: 0x0574,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x07, name: "game" }, EqPreset { id: 0x08, name: "music" },
                    EqPreset { id: 0x09, name: "movie" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0575, name: "Razer BlackShark V3 Pro", product: 0x0576,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0576, name: "Razer BlackShark V3 Pro", product: 0x0576,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::ANC).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0577, name: "Razer BlackShark V3 Pro", product: 0x0576,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::ANC).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0578, name: "Razer BlackShark V3", product: 0x0579,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0579, name: "Razer BlackShark V3", product: 0x0579,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x057a, name: "Razer BlackShark V3", product: 0x0579,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x057b, name: "Razer BlackShark V3 X Hyperspeed", product: 0x057c,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x057c, name: "Razer BlackShark V3 X Hyperspeed", product: 0x057c,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x057d, name: "Razer BlackShark V3 X Hyperspeed", product: 0x057c,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x057e, name: "Razer Kraken V2 BT Hello Kitty and Friends Edition", product: 0x057e,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble { service: Guid(0x416d656c2d52617a6572424c4501f40a), framing: BleFraming::AudioOp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "amplified" }, EqPreset { id: 0x02, name: "vocals" },
                    EqPreset { id: 0x03, name: "bass-boost" }, EqPreset { id: 0x04, name: "enhanced-clarity" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x057f, name: "Razer | Sanrio Characters Limited Edition Wireless Headset", product: 0x057f,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Ble { service: Guid(0x416d656c2d52617a6572424c4501f40a), framing: BleFraming::AudioOp },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "amplified" }, EqPreset { id: 0x02, name: "vocals" },
                    EqPreset { id: 0x03, name: "bass-boost" }, EqPreset { id: 0x04, name: "enhanced-clarity" }, EqPreset { id: 0xff, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0583, name: "Razer Barracuda Pro", product: 0x0583,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::Mxic, route: None, tid: None, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0584, name: "Razer Barracuda", product: 0x0584,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::AudioOp { framing: OpFraming::Mxic, route: None, tid: None, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0587, name: "Razer Kraken Kitty V3 Pro", product: 0x0587,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0588, name: "Razer Kraken Kitty V3 Pro", product: 0x0587,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio { ops: AudioMask::SIDETONE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0589, name: "Razer Kraken Kitty V3 Pro", product: 0x0587,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x058c, name: "Razer Hammerhead V3", product: 0x058c,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 64, crc: CrcSpec { start: 0, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x058e, name: "Razer Seiren V3 Pro", product: 0x058e,
        category: Category::Microphone, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 64, crc: CrcSpec { start: 0, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0592, name: "Razer Barracuda V2 Pro", product: 0x0593,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P40 { io: ReportIo::OutputInput, report_id: 0x02, dev_type: 0x00, tid: Some(TidPolicy::Fixed(0x60)), timing: Timing { first_ms: 100, step_ms: 30, attempts: 50 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::ANC.with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0593, name: "Razer Barracuda V2 Pro", product: 0x0593,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P40 { io: ReportIo::OutputInput, report_id: 0x02, dev_type: 0x00, tid: Some(TidPolicy::Fixed(0x60)), timing: Timing { first_ms: 100, step_ms: 30, attempts: 100 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::ANC.with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x059f, name: "Razer Kraken V4 X Sensa HD Haptics", product: 0x059f,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x02, dev_type: 0x00, tid: None, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::MIC_MUTE, eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05a2, name: "Razer Clio X", product: 0x05a2,
        category: Category::Speaker, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: None,
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 64, crc: CrcSpec { start: 0, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio { ops: AudioMask::VOLUME.with(AudioMask::AUTO_OFF), eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05a3, name: "Razer Leviathan V2", product: 0x05a3,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x08, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::VOLUME, eq_presets: &[] },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05a6, name: "Razer Seiren V3 Chroma 32-Bit DSP", product: 0x05a6,
        category: Category::Microphone, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 64, crc: CrcSpec { start: 0, end: 62, at: 62 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05ab, name: "Razer Mako", product: 0x05ab,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x07, dev_type: 0x03, tid: None, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" }, EqPreset { id: 0x10, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05ad, name: "Razer Mako X", product: 0x05ad,
        category: Category::Speaker, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x07, dev_type: 0x03, tid: None, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" }, EqPreset { id: 0x10, name: "custom" },
                ],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05b2, name: "Razer Barracuda V2 X", product: 0x05b3,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05b3, name: "Razer Barracuda V2 X", product: 0x05b3,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05b6, name: "Razer Kraken Kitty V3", product: 0x05b6,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio {
                ops: AudioMask::EQ_PRESET.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF),
                eq_presets: &[
                    EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" }, EqPreset { id: 0x03, name: "movie" },
                    EqPreset { id: 0x1f, name: "custom" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x05b9, name: "Razer Hammerhead V3 Chroma", product: 0x05b9,
        category: Category::Earbuds, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x02, dev_type: 0x00, tid: None, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Audio { ops: AudioMask::ANC.with(AudioMask::CUSTOM_EQ), eq_presets: &[] },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a4e, name: "Razer BlackShark V3 Pro For Xbox", product: 0x0a4e,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::ANC).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a4f, name: "Razer BlackShark V3 Pro For Xbox", product: 0x0a4e,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a51, name: "Razer BlackShark V3 For Xbox", product: 0x0a51,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a52, name: "Razer BlackShark V3 For Xbox", product: 0x0a51,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a54, name: "Razer BlackShark V3 X Hyperspeed For Xbox", product: 0x0a54,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a55, name: "Razer BlackShark V3 Pro For Xbox", product: 0x0a4e,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::ANC).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a56, name: "Razer BlackShark V3 X Hyperspeed For Xbox", product: 0x0a54,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a58, name: "Razer BlackShark V3 For Xbox", product: 0x0a51,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a5b, name: "Razer BlackShark V3 X Hyperspeed For Xbox", product: 0x0a54,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a61, name: "Razer Hammerhead V3 HyperSpeed", product: 0x0a61,
        category: Category::Earbuds, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x02, dev_type: 0x03, tid: None, timing: Timing { first_ms: 100, step_ms: 50, attempts: 50 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::ANC).with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a62, name: "Razer Hammerhead V3 HyperSpeed", product: 0x0a61,
        category: Category::Earbuds, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a64, name: "Razer Hammerhead V3 X Hyperspeed", product: 0x0a64,
        category: Category::Earbuds, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x02, dev_type: 0x03, tid: None, timing: Timing { first_ms: 100, step_ms: 50, attempts: 50 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a65, name: "Razer Hammerhead V3 X Hyperspeed", product: 0x0a64,
        category: Category::Earbuds, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a68, name: "Razer Hammerhead V3 X HyperSpeed for Xbox", product: 0x0a68,
        category: Category::Earbuds, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x02, dev_type: 0x03, tid: None, timing: Timing { first_ms: 100, step_ms: 50, attempts: 50 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a6c, name: "Razer Hammerhead V3 X HyperSpeed For PlayStation", product: 0x0a6c,
        category: Category::Earbuds, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x02, dev_type: 0x03, tid: None, timing: Timing { first_ms: 100, step_ms: 50, attempts: 50 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a6d, name: "Razer Hammerhead V3 X HyperSpeed For PlayStation", product: 0x0a6c,
        category: Category::Earbuds, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a81, name: "Razer Hammerhead V3 X Hyperspeed Kuromi Edition", product: 0x0a81,
        category: Category::Earbuds, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P40 { io: ReportIo::Feature, report_id: 0x02, dev_type: 0x03, tid: None, timing: Timing { first_ms: 100, step_ms: 50, attempts: 50 } },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::CUSTOM_EQ).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0a82, name: "Razer Hammerhead V3 X Hyperspeed Kuromi Edition", product: 0x0a81,
        category: Category::Earbuds, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0f1b, name: "Razer Seiren Emote", product: 0x0f1b,
        category: Category::Microphone, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x101b, name: "Razer BlackShark V3 Pro For Playstation", product: 0x101c,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::ANC).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x101c, name: "Razer BlackShark V3 Pro For Playstation", product: 0x101c,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x00), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::ANC).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x101d, name: "Razer BlackShark V3 Pro For Playstation", product: 0x101c,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x101e, name: "Razer BlackShark V3 For Playstation", product: 0x101e,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(5),
            channel: HidChannel::AudioOp { framing: OpFraming::P40Out, route: Some(0x80), tid: Some(TidPolicy::Fixed(0x60)), timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Bool },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[],
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1020, name: "Razer BlackShark V3 For Playstation", product: 0x101e,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1021, name: "Razer BlackShark V3 X Hyperspeed For Playstation", product: 0x1022,
        category: Category::Headset, link: Link::Dongle,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::DONGLE },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1022, name: "Razer BlackShark V3 X Hyperspeed For Playstation", product: 0x1022,
        category: Category::Headset, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 { frame: P25Frame { report_id: 0x07, len: 63, crc: CrcSpec { start: 2, end: 61, at: 61 }, io: ReportIo::Feature }, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Battery { charge: ChargeEnc::Enum },
            Cap::Audio {
                ops: AudioMask::SIDETONE.with(AudioMask::EQ_PRESET).with(AudioMask::AUTO_OFF).with(AudioMask::VOICE_PROMPTS),
                eq_presets: &[
                    EqPreset { id: 0x00, name: "default" }, EqPreset { id: 0x01, name: "game" }, EqPreset { id: 0x02, name: "music" },
                    EqPreset { id: 0x03, name: "movie" },
                ],
            },
            Cap::DeviceMode,
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x1023, name: "Razer BlackShark V3 X Hyperspeed For Playstation", product: 0x1022,
        category: Category::Headset, link: Link::Bluetooth,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Unsupported("Bluetooth: no protocol is known for this link yet"),
        caps: &[],
        lock: None,
    },
];
