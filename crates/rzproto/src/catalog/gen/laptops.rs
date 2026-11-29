//! Generated file: do not edit by hand. The generator is not part of this
//! repository.

use crate::catalog::*;

#[rustfmt::skip]
pub static DEVICES: &[DeviceInfo] = &[
    DeviceInfo {
        pid: 0x0233, name: "Razer Blade 15 Advanced Model", product: 0x0233,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" },
                ],
                rpm: Span::new(3500, 5700),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0234, name: "Razer Blade Pro 17", product: 0x0234,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3400, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0239, name: "Razer Blade Stealth 13 Base Model", product: 0x0239,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" }, PerfMode { id: 0x03, name: "low-power" },
                ],
                rpm: Span::new(2200, 5500),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x023a, name: "Razer Blade 15 Advanced Model", product: 0x023a,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(3700, 5300),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x023b, name: "Razer Blade 15 Base Model", product: 0x023b,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(3700, 5300),
                custom_levels: false,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0240, name: "Razer Blade 15 Mercury White", product: 0x0240,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" },
                ],
                rpm: Span::new(3500, 5700),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0245, name: "Razer Blade 15 Advanced Model", product: 0x0245,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3700, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0246, name: "Razer Blade 15 Base Model", product: 0x0246,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(3500, 5500),
                custom_levels: false,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x024a, name: "Razer Blade Stealth 13", product: 0x024a,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x03, name: "low-power" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(2500, 5500),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x024b, name: "Razer Blade 15 Advanced Model", product: 0x024b,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3700, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x024c, name: "Razer Blade Pro 17", product: 0x024c,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3400, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x024d, name: "Razer Blade 15 Studio Edition", product: 0x024d,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3700, 5300),
                custom_levels: true,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0252, name: "Razer Blade Stealth 13 Base Model", product: 0x0252,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x03, name: "battery-saver" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(2500, 5500),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0253, name: "Razer Blade 15 Advanced Model", product: 0x0253,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3700, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0255, name: "Razer Blade 15 Base Model", product: 0x0255,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(4200, 5500),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0256, name: "Razer Blade 15 Advanced Model", product: 0x0256,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(2300, 4300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0259, name: "Razer Blade Stealth 13", product: 0x0259,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x03, name: "battery-saver" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(2500, 5600),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0268, name: "Razer Blade 15 Base Model", product: 0x0268,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(3600, 5200),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x026a, name: "Razer Book 13", product: 0x026a,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x03, name: "battery-saver" }, PerfMode { id: 0x02, name: "performance" },
                ],
                rpm: Span::new(2700, 5500),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x026d, name: "Razer Blade 15 Advanced Model", product: 0x026d,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3700, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x026e, name: "Razer Blade Pro 17", product: 0x026e,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(2300, 4300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x026f, name: "Razer Blade 15 Base Model", product: 0x026f,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(4200, 5400),
                custom_levels: false,
                gpu_mode: false,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0270, name: "Razer Blade 14", product: 0x0270,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0276, name: "Razer Blade 15 Advanced Model", product: 0x0276,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3400, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x0279, name: "Razer Blade 17", product: 0x0279,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(2300, 4300),
                custom_levels: true,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x027a, name: "Razer Blade 15 Base Model", product: 0x027a,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x02, name: "creator" }, PerfMode { id: 0x01, name: "gaming" },
                ],
                rpm: Span::new(4200, 5400),
                custom_levels: false,
                gpu_mode: true,
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x028a, name: "Razer Blade 15 Advanced Model", product: 0x028a,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3400, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x028b, name: "Razer Blade 17", product: 0x028b,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(2200, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x028c, name: "Razer Blade 14", product: 0x028c,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 1 },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x029d, name: "Razer Blade 14", product: 0x029d,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(2000, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 3 },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x029e, name: "Razer Blade 15", product: 0x029e,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3400, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 2 },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x029f, name: "Razer Blade 16", product: 0x029f,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x04, name: "custom" },
                    PerfMode { id: 0x07, name: "hyperboost" },
                ],
                rpm: Span::new(3400, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 2 },
            Cap::LaptopMisc { features: LaptopMask::MINI_LED },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02a0, name: "Razer Blade 18", product: 0x02a0,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(1700, 5300),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 2 },
            Cap::LaptopMisc { features: LaptopMask::MINI_LED },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02b6, name: "Razer Blade 14", product: 0x02b6,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x01, name: "turbo" },
                    PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(2000, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 7 },
            Cap::LaptopMisc { features: LaptopMask::MINI_LED },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02b7, name: "Razer Blade 16", product: 0x02b7,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x01, name: "turbo" },
                    PerfMode { id: 0x04, name: "custom" }, PerfMode { id: 0x07, name: "hyperboost" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 12 },
            Cap::LaptopMisc { features: LaptopMask::MINI_LED },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02b8, name: "Razer Blade 18", product: 0x02b8,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x01, name: "turbo" },
                    PerfMode { id: 0x04, name: "custom" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 14 },
            Cap::LaptopMisc { features: LaptopMask::MINI_LED },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02c5, name: "Razer Blade 14", product: 0x02c5,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 16)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x02, name: "performance" },
                    PerfMode { id: 0x04, name: "custom" }, PerfMode { id: 0x03, name: "battery-saver" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 12 },
            Cap::LaptopMisc {
                features: LaptopMask::FN_KEY.with(LaptopMask::MUTE_LEDS).with(LaptopMask::BOOT_ANIMATION).with(LaptopMask::MINI_LED),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02c6, name: "Razer Blade 16", product: 0x02c6,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((6, 17)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x02, name: "performance" },
                    PerfMode { id: 0x04, name: "custom" }, PerfMode { id: 0x07, name: "hyperboost" }, PerfMode { id: 0x03, name: "battery-saver" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::GameMode { cmd: GameModeCmd::Laptop08 },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 12 },
            Cap::LaptopMisc {
                features: LaptopMask::FN_KEY.with(LaptopMask::MUTE_LEDS).with(LaptopMask::BOOT_ANIMATION).with(LaptopMask::MINI_LED),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02c7, name: "Razer Blade 18", product: 0x02c7,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: None,
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" }, Region { id: 0x26, name: "vc-led" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((7, 19)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x02, name: "performance" },
                    PerfMode { id: 0x01, name: "turbo" }, PerfMode { id: 0x04, name: "custom" }, PerfMode { id: 0x03, name: "battery-saver" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::GameMode { cmd: GameModeCmd::Laptop08 },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 4 },
            Cap::LaptopMisc {
                features: LaptopMask::FN_KEY.with(LaptopMask::TOUCHPAD_LED).with(LaptopMask::MUTE_LEDS).with(LaptopMask::BOOT_ANIMATION).with(LaptopMask::MINI_LED),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02e0, name: "Razer Blade 16", product: 0x02e0,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: Some(AuxChannel { iface: Some(3), report_id: 0x00, len: 90, io: ReportIo::Feature }),
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Batch,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 102)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x02, name: "performance" },
                    PerfMode { id: 0x04, name: "custom" }, PerfMode { id: 0x07, name: "hyperboost" }, PerfMode { id: 0x03, name: "battery-saver" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::GameMode { cmd: GameModeCmd::Laptop08 },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 12 },
            Cap::LaptopMisc {
                features: LaptopMask::FN_KEY.with(LaptopMask::MUTE_LEDS).with(LaptopMask::BOOT_ANIMATION).with(LaptopMask::MINI_LED),
            },
        ],
        lock: None,
    },
    DeviceInfo {
        pid: 0x02e1, name: "Razer Blade 18", product: 0x02e1,
        category: Category::Laptop, link: Link::Wired,
        status: Status::FromSynapse, provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 { frame: P25Frame::STANDARD, tid: TidPolicy::Rolling { or: 0x00, wrap: 31 }, timing: Timing::WIRED },
            aux: Some(AuxChannel { iface: Some(3), report_id: 0x00, len: 90, io: ReportIo::Feature }),
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::Laptop03Batch,
                regions: &[
                    Region { id: 0x04, name: "logo" }, Region { id: 0x05, name: "backlight" },
                ],
                effects: EffectMask::OFF.with(EffectMask::STATIC).with(EffectMask::BREATHING).with(EffectMask::SPECTRUM).with(EffectMask::WAVE).with(EffectMask::REACTIVE).with(EffectMask::RIPPLE).with(EffectMask::STARLIGHT).with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((1, 114)),
            },
            Cap::Thermal {
                fans: 2,
                modes: &[
                    PerfMode { id: 0x00, name: "balanced" }, PerfMode { id: 0x05, name: "silent" }, PerfMode { id: 0x02, name: "performance" },
                    PerfMode { id: 0x01, name: "turbo" }, PerfMode { id: 0x04, name: "custom" }, PerfMode { id: 0x03, name: "battery-saver" },
                ],
                rpm: Span::new(3300, 5400),
                custom_levels: true,
                gpu_mode: true,
            },
            Cap::GameMode { cmd: GameModeCmd::Laptop08 },
            Cap::ChargeLimit { range: Span::new(50, 80) },
            Cap::PowerBits { mask: 12 },
            Cap::LaptopMisc {
                features: LaptopMask::FN_KEY.with(LaptopMask::TOUCHPAD_LED).with(LaptopMask::MUTE_LEDS).with(LaptopMask::BOOT_ANIMATION).with(LaptopMask::MINI_LED),
            },
        ],
        lock: None,
    },
];
