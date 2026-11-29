//! The pages of the settings window and the sections on each.
//!
//! The pages are fixed; a device shows those for which it has at least one
//! capability with a section. Each [`Section`] draws one capability (or a
//! few that share a card) in `sections/<file>.rs`. Only capabilities whose
//! rzproto code is implemented get a section: a family still stubbed in
//! rzproto ([`supported`] is false) shows no page.
//!
//! Plain data, tested on any host.

use rzproto::catalog::{
    self, Cap, DeviceInfo, DongleLedKind, GameModeCmd, KeysRead, KeysWrite, TrackingEngine,
    TransportSpec,
};
use rzproto::CapKind;

/// A page, in the order the sidebar lists them. Their names are
/// `i18n::Strings::pages`, by [`Page::index`]. Lighting comes before Keys,
/// as on the BlackWidow V3 Pro so far: a keyboard opens on Lighting, and
/// its keys (hundreds of reads) are only read once Keys is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Page {
    Performance,
    Sensor,
    Buttons,
    Lighting,
    /// A keyboard's OLED screen and command dial.
    Screen,
    Keys,
    Scroll,
    Analog,
    Laptop,
    Audio,
    Controller,
    Camera,
    Accessory,
    Power,
    /// rztray's own settings: the same on every device, apart from the
    /// device's pages in the sidebar.
    App,
}

impl Page {
    pub const ALL: [Page; 15] = [
        Page::Performance,
        Page::Sensor,
        Page::Buttons,
        Page::Lighting,
        Page::Screen,
        Page::Keys,
        Page::Scroll,
        Page::Analog,
        Page::Laptop,
        Page::Audio,
        Page::Controller,
        Page::Camera,
        Page::Accessory,
        Page::Power,
        Page::App,
    ];

    /// Where it is in [`Page::ALL`] and in the names.
    pub fn index(self) -> usize {
        self as usize
    }

    /// Its icon in the sidebar (Segoe MDL2 Assets).
    pub fn glyph(self) -> char {
        match self {
            Page::Performance => '\u{EC4A}',
            Page::Sensor => '\u{E890}',
            Page::Buttons => '\u{E962}',
            Page::Keys => '\u{E765}',
            Page::Lighting => '\u{E781}',
            Page::Screen => '\u{E7F4}',
            Page::Scroll => '\u{E8CB}',
            Page::Analog => '\u{E9E9}',
            Page::Laptop => '\u{E7F8}',
            Page::Audio => '\u{E767}',
            Page::Controller => '\u{E7FC}',
            Page::Camera => '\u{E714}',
            Page::Accessory => '\u{E772}',
            Page::Power => '\u{E945}',
            Page::App => '\u{E713}',
        }
    }
}

/// The page a capability's controls go on; `None` for one the window has
/// no control for (the battery, which the sidebar shows).
pub fn page_of(kind: CapKind) -> Option<Page> {
    use CapKind as K;
    Some(match kind {
        K::Dpi | K::Polling | K::Profiles => Page::Performance,
        K::Tracking | K::Rotation | K::DynamicSensitivity => Page::Sensor,
        K::Buttons => Page::Buttons,
        K::Keys => Page::Keys,
        K::Lighting | K::GameMode | K::DeviceMode => Page::Lighting,
        K::Oled => Page::Screen,
        K::Scroll => Page::Scroll,
        K::Analog => Page::Analog,
        K::Thermal | K::ChargeLimit | K::PowerBits | K::LaptopMisc => Page::Laptop,
        K::Audio => Page::Audio,
        K::Controller => Page::Controller,
        K::Camera | K::Capture => Page::Camera,
        K::Dock | K::Argb | K::Fans | K::Haptics | K::Aio => Page::Accessory,
        K::Sleep
        | K::LowBattery
        | K::Dim
        | K::SmartDimming
        | K::LowPowerState
        | K::DongleLeds
        | K::IndicatorLed
        | K::LinkQuality
        | K::SidePlate
        | K::WristRest => Page::Power,
        K::Battery => return None,
    })
}

/// The page the entry's capability `cap` goes on: [`page_of`] its kind,
/// but laptop game mode (00/08) goes with the laptop's other settings.
pub fn page_of_cap(cap: &Cap) -> Option<Page> {
    match cap {
        Cap::GameMode {
            cmd: GameModeCmd::Laptop08,
        } => Some(Page::Laptop),
        c => page_of(c.kind()),
    }
}

/// The page `info` shows its capability of `kind` on: a keyboard's game
/// mode goes with its keys, which it locks, when the device has a Keys
/// page (else it stays with the lighting, whose LED signals it).
pub fn page_in(info: &DeviceInfo, kind: CapKind) -> Option<Page> {
    let page = match info.caps.iter().find(|c| c.kind() == kind) {
        Some(c) => page_of_cap(c),
        None => page_of(kind),
    };
    if kind == CapKind::GameMode && page == Some(Page::Lighting) && has(info, CapKind::Keys) {
        return Some(Page::Keys);
    }
    page
}

/// One block of controls on a page, drawn by its file in `sections/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// The DPI stage table.
    Dpi,
    Polling,
    /// The onboard profile slots and the one in use.
    Profiles,
    /// Lift-off distance, sensor angle and dynamic sensitivity.
    Sensor,
    Buttons,
    Keys,
    /// The device waits in Synapse's driver mode: hand it back. Only with
    /// lighting, which the driver mode holds.
    DeviceMode,
    /// Brightness and game mode, then the effect of each LED region.
    Lighting,
    /// Game mode with what it locks: under the keys on a keyboard with a
    /// Keys page, else on Lighting when the firmware holds the selection
    /// (the others' game mode is then a row of the lighting card).
    GameMode,
    /// The OLED screen's settings and what its command dial reports, on
    /// a page of their own.
    Oled,
    /// Wheel mode, mode button, scroll acceleration and smart reel.
    Scroll,
    /// Actuation, rapid trigger, Snap Tap, the dead zone and dual-key
    /// priority of analog keys.
    Analog,
    /// Sleep, dimming and the low-battery threshold.
    Power,
    /// Smart dimming, the indicator light, and the low-power state, side
    /// plate and wrist rest the device reports.
    PowerExtras,
    /// What the dongle's lights show.
    Dongle,
    /// Laptop fans and performance modes: the mode, the fan speed, the
    /// custom mode's levels and the GPU mode.
    Thermal,
    /// The charge limit, power bits, keys, lights and game mode of a
    /// laptop.
    Laptop,
    /// A dock's LED sync and charging effect, the charging state and the
    /// paired devices it reports.
    Dock,
    /// Fan modes and fixed speeds, and the speeds measured on load.
    Fans,
    /// A chair's haptics and their intensity.
    Haptics,
    /// An ARGB controller's ports: LED counts, a static colour each, and
    /// what the controller detects and reports.
    Argb,
    /// The AIO cooler: pump and fan modes and speeds, what it measured,
    /// and the LED effects of the pump cap and the fans.
    Aio,
    /// The capture card's audio mixer and its HDMI input.
    CaptureCard,
    /// A controller's sticks, triggers, d-pad, vibration and modes.
    Controller,
    /// A webcam's UVC controls, through its video interface.
    Camera,
    /// Volume, EQ, sidetone, do not disturb, voice prompts and auto off:
    /// whichever the device's audio family has.
    Audio,
    /// Firmware, serial and link, last on Power & device.
    Identity,
    /// Start with Windows, the update check, the language, the tray icon
    /// and the removal: the app's own settings, on a page of their own.
    App,
}

struct Entry {
    section: Section,
    page: Page,
    /// The capabilities it draws.
    kinds: &'static [CapKind],
    /// Whether it makes its page appear on its own.
    opens_page: bool,
}

const fn entry(section: Section, page: Page, kinds: &'static [CapKind]) -> Entry {
    Entry {
        section,
        page,
        kinds,
        opens_page: true,
    }
}

/// Every section, in page order and in their order on the page.
const SECTIONS: [Entry; 29] = [
    entry(Section::Dpi, Page::Performance, &[CapKind::Dpi]),
    entry(Section::Polling, Page::Performance, &[CapKind::Polling]),
    entry(Section::Profiles, Page::Performance, &[CapKind::Profiles]),
    entry(
        Section::Sensor,
        Page::Sensor,
        &[
            CapKind::Tracking,
            CapKind::Rotation,
            CapKind::DynamicSensitivity,
        ],
    ),
    entry(Section::Buttons, Page::Buttons, &[CapKind::Buttons]),
    Entry {
        opens_page: false,
        ..entry(Section::DeviceMode, Page::Lighting, &[CapKind::DeviceMode])
    },
    entry(
        Section::Lighting,
        Page::Lighting,
        &[CapKind::Lighting, CapKind::GameMode],
    ),
    entry(Section::GameMode, Page::Lighting, &[CapKind::GameMode]),
    entry(Section::Oled, Page::Screen, &[CapKind::Oled]),
    entry(Section::Keys, Page::Keys, &[CapKind::Keys]),
    Entry {
        opens_page: false,
        ..entry(Section::GameMode, Page::Keys, &[CapKind::GameMode])
    },
    entry(Section::Scroll, Page::Scroll, &[CapKind::Scroll]),
    entry(Section::Analog, Page::Analog, &[CapKind::Analog]),
    entry(Section::Thermal, Page::Laptop, &[CapKind::Thermal]),
    entry(
        Section::Laptop,
        Page::Laptop,
        &[
            CapKind::ChargeLimit,
            CapKind::PowerBits,
            CapKind::LaptopMisc,
            CapKind::GameMode,
        ],
    ),
    entry(Section::Audio, Page::Audio, &[CapKind::Audio]),
    entry(
        Section::Controller,
        Page::Controller,
        &[CapKind::Controller],
    ),
    entry(Section::Camera, Page::Camera, &[CapKind::Camera]),
    entry(Section::CaptureCard, Page::Camera, &[CapKind::Capture]),
    entry(Section::Dock, Page::Accessory, &[CapKind::Dock]),
    entry(Section::Fans, Page::Accessory, &[CapKind::Fans]),
    entry(Section::Haptics, Page::Accessory, &[CapKind::Haptics]),
    entry(Section::Argb, Page::Accessory, &[CapKind::Argb]),
    entry(Section::Aio, Page::Accessory, &[CapKind::Aio]),
    entry(
        Section::Power,
        Page::Power,
        &[CapKind::Sleep, CapKind::Dim, CapKind::LowBattery],
    ),
    entry(
        Section::PowerExtras,
        Page::Power,
        &[
            CapKind::SmartDimming,
            CapKind::IndicatorLed,
            CapKind::LowPowerState,
            CapKind::SidePlate,
            CapKind::WristRest,
        ],
    ),
    entry(Section::Dongle, Page::Power, &[CapKind::DongleLeds]),
    entry(Section::Identity, Page::Power, &[]),
    entry(Section::App, Page::App, &[]),
];

/// Whether rzproto implements this capability with these parameters, so
/// the window can read and write it. Families still stubbed in rzproto
/// (and command variants that come with later PRs) are not.
pub fn supported(cap: &Cap) -> bool {
    match *cap {
        Cap::Dpi { .. } => true,
        Cap::Polling { rates, .. } => !rates.is_empty(),
        Cap::Profiles { slots } => slots > 1,
        Cap::Tracking { engine } => engine == TrackingEngine::AsymmetricLift,
        Cap::Rotation { .. } | Cap::DynamicSensitivity => true,
        Cap::Buttons { ids, .. } => !ids.is_empty(),
        Cap::Keys { read, write, .. } => matches!(
            (read, write),
            (KeysRead::Single8d | KeysRead::Batch9e, KeysWrite::Assign0d)
                | (KeysRead::Single92, KeysWrite::Analog12)
        ),
        Cap::Analog { .. } => true,
        Cap::Lighting { family, .. } => crate::model::lighting::Driver::of(family).is_some(),
        Cap::GameMode { cmd } => matches!(
            cmd,
            GameModeCmd::Led0300 | GameModeCmd::Selection5a | GameModeCmd::Laptop08
        ),
        Cap::DongleLeds { kind } => kind == DongleLedKind::Three0715,
        Cap::Sleep { .. } | Cap::LowBattery { .. } | Cap::Dim { .. } | Cap::DeviceMode => true,
        Cap::Thermal { .. }
        | Cap::ChargeLimit { .. }
        | Cap::PowerBits { .. }
        | Cap::LaptopMisc { .. } => true,
        Cap::Scroll { .. }
        | Cap::SmartDimming
        | Cap::IndicatorLed
        | Cap::LowPowerState
        | Cap::SidePlate
        | Cap::WristRest => true,
        Cap::Oled { .. } | Cap::Dock { .. } => true,
        Cap::Fans { fans, .. } => !fans.is_empty(),
        Cap::Haptics { levels } => levels.min >= 1 && levels.min <= levels.max,
        Cap::Controller { features } => features.0 != 0,
        Cap::Camera { .. } => true,
        Cap::Argb { ports, .. } => ports > 0,
        Cap::Aio { modes, .. } => !modes.is_empty(),
        Cap::Capture => true,
        // rzproto's family dispatch decides per entry: see `has`.
        Cap::Audio { .. } => true,
        _ => false,
    }
}

/// Whether `info` has a capability of `kind` the window can use: on a
/// 90-byte report link, a camera's controls through its video interface, the
/// AIO cooler and the capture card on their own report families (the
/// other transports come with their own PRs), and audio on any family
/// rzproto implements ([`crate::model::audio::usable`]).
pub fn has(info: &DeviceInfo, kind: CapKind) -> bool {
    use crate::model::accessory::{aio_reachable, capture_reachable};
    if kind == CapKind::Audio {
        return crate::model::audio::usable(info);
    }
    let reachable = match kind {
        CapKind::Camera => info.transport == TransportSpec::Uvc,
        CapKind::Aio => aio_reachable(info),
        CapKind::Capture => capture_reachable(info),
        _ => info.p25().is_some(),
    };
    reachable && info.caps.iter().any(|c| c.kind() == kind && supported(c))
}

/// Whether the device's game mode has the firmware selection (`00/5a`):
/// its own card ([`Section::GameMode`]) instead of a row in the lighting
/// card.
pub fn has_selection(info: &DeviceInfo) -> bool {
    has(info, CapKind::GameMode)
        && info.has(|c| {
            matches!(
                c,
                Cap::GameMode {
                    cmd: GameModeCmd::Selection5a
                }
            )
        })
}

/// Whether another link of the device's product has a capability of
/// `kind` the window can use: the dongle's lights, shown (and disabled)
/// while the mouse is on its cable.
fn other_link_has(info: &DeviceInfo, kind: CapKind) -> bool {
    catalog::links(info.product).any(|l| l.pid != info.pid && has(l, kind))
}

/// Whether `info` has a capability of `kind` the window can use, on
/// `page`.
fn has_on(info: &DeviceInfo, kind: CapKind, page: Page) -> bool {
    has(info, kind) && page_in(info, kind) == Some(page)
}

/// Whether `section` draws `info`'s capability of `kind`: it lists the
/// kind, and the device shows that capability on the section's page
/// (laptop game mode is on Laptop, not Lighting).
pub fn draws(info: &DeviceInfo, section: Section, kind: CapKind) -> bool {
    SECTIONS
        .iter()
        .any(|e| e.section == section && e.kinds.contains(&kind) && has_on(info, kind, e.page))
}

fn shows(info: &DeviceInfo, e: &Entry) -> bool {
    match e.section {
        Section::App | Section::Identity => true,
        Section::DeviceMode => has(info, CapKind::DeviceMode) && has(info, CapKind::Lighting),
        Section::Dongle => {
            has(info, CapKind::DongleLeds) || other_link_has(info, CapKind::DongleLeds)
        }
        Section::GameMode => {
            has_on(info, CapKind::GameMode, e.page) && (e.page == Page::Keys || has_selection(info))
        }
        // The verified BlackWidow V3 Pro keeps its pages: its profile only
        // picks the keys shown, as before.
        Section::Profiles => has(info, CapKind::Profiles) && !info.is_verified(),
        _ => e.kinds.iter().any(|&k| has_on(info, k, e.page)),
    }
}

/// The sections a device shows, in page order.
pub fn sections(info: &DeviceInfo) -> Vec<(Page, Section)> {
    SECTIONS
        .iter()
        .filter(|e| shows(info, e))
        .map(|e| (e.page, e.section))
        .collect()
}

/// What the Accessory page of `info` holds, as an index into
/// `i18n::Strings::accessory_pages` (a dock, fans, haptics, ARGB ports,
/// a cooler): the page is called after it. `None` without the page.
pub fn accessory_name(info: &DeviceInfo) -> Option<usize> {
    sections_on(info, Page::Accessory)
        .first()
        .and_then(|s| match s {
            Section::Dock => Some(0),
            Section::Fans => Some(1),
            Section::Haptics => Some(2),
            Section::Argb => Some(3),
            Section::Aio => Some(4),
            _ => None,
        })
}

/// Whether Power & device has nothing but what the device is: no power
/// setting, no dongle lights. Without a battery it is then called Device.
pub fn only_identity(info: &DeviceInfo) -> bool {
    sections_on(info, Page::Power) == [Section::Identity]
}

/// The sections of one page, in order.
pub fn sections_on(info: &DeviceInfo, page: Page) -> Vec<Section> {
    sections(info)
        .into_iter()
        .filter(|(p, _)| *p == page)
        .map(|(_, s)| s)
        .collect()
}

/// The pages a device shows: those with a section that opens one, then
/// Power & device (what the device is) and the app's settings, which every
/// device has.
pub fn pages(info: &DeviceInfo) -> Vec<Page> {
    let mut pages: Vec<Page> = SECTIONS
        .iter()
        .filter(|e| e.opens_page && shows(info, e))
        .map(|e| e.page)
        .collect();
    pages.dedup();
    pages
}

/// The capabilities a device shows controls for: what the window reads.
pub fn kinds(info: &DeviceInfo) -> Vec<CapKind> {
    let mut kinds: Vec<CapKind> = SECTIONS
        .iter()
        .filter(|e| shows(info, e))
        .flat_map(|e| {
            e.kinds
                .iter()
                .copied()
                .filter(move |&k| has_on(info, k, e.page))
        })
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

#[cfg(test)]
mod tests {
    use super::*;
    use rzproto::catalog::LightFamily;

    fn entry(pid: u16) -> &'static DeviceInfo {
        catalog::by_pid(pid).unwrap()
    }

    #[test]
    fn the_mouse_keeps_its_pages() {
        for pid in [rzproto::PID_WIRED, rzproto::PID_DONGLE] {
            let info = entry(pid);
            assert_eq!(
                pages(info),
                [
                    Page::Performance,
                    Page::Sensor,
                    Page::Buttons,
                    Page::Power,
                    Page::App
                ],
                "{pid:04x}"
            );
            assert_eq!(
                sections_on(info, Page::Power),
                [Section::Power, Section::Dongle, Section::Identity],
                "the dongle's lights also on the cable, {pid:04x}"
            );
            assert_eq!(
                sections_on(info, Page::Performance),
                [Section::Dpi, Section::Polling]
            );
            assert!(!kinds(info).contains(&CapKind::DeviceMode), "not read");
            assert!(!kinds(info).contains(&CapKind::Battery));
        }
        assert!(kinds(entry(rzproto::PID_DONGLE)).contains(&CapKind::DongleLeds));
        assert!(!kinds(entry(rzproto::PID_WIRED)).contains(&CapKind::DongleLeds));
    }

    #[test]
    fn the_keyboard_keeps_its_pages() {
        for pid in [rzproto::KBD_PID_WIRED, rzproto::KBD_PID_DONGLE] {
            let info = entry(pid);
            assert_eq!(
                pages(info),
                [Page::Lighting, Page::Keys, Page::Power, Page::App],
                "{pid:04x}"
            );
            assert_eq!(
                sections_on(info, Page::Lighting),
                [Section::DeviceMode, Section::Lighting]
            );
            assert_eq!(
                sections_on(info, Page::Power),
                [Section::Power, Section::Identity]
            );
            assert_eq!(sections_on(info, Page::App), [Section::App]);
            let k = kinds(info);
            for kind in [
                CapKind::Keys,
                CapKind::Lighting,
                CapKind::GameMode,
                CapKind::DeviceMode,
                CapKind::Sleep,
                CapKind::Dim,
                CapKind::LowBattery,
            ] {
                assert!(k.contains(&kind), "{kind}");
            }
        }
        // Bluetooth: no feature reports, nothing to show but what it is
        // and the app.
        let bt = entry(0x025b);
        assert_eq!(pages(bt), [Page::Power, Page::App]);
    }

    #[test]
    fn stubbed_families_show_no_page() {
        for info in catalog::all() {
            let p = pages(info);
            assert_eq!(p.last(), Some(&Page::App), "{}", info.name);
            assert!(p.contains(&Page::Power), "{}", info.name);
            assert!(p.windows(2).all(|w| w[0] < w[1]), "{}", info.name);
            for page in &p {
                if matches!(page, Page::Power | Page::App) {
                    continue;
                }
                assert!(
                    info.caps
                        .iter()
                        .any(|c| supported(c) && page_of_cap(c) == Some(*page)),
                    "{} shows {page:?} without a capability for it",
                    info.name
                );
            }
            for kind in kinds(info) {
                assert!(has(info, kind));
            }
        }
        let class03 = Cap::Lighting {
            family: LightFamily::L03,
            regions: &[],
            effects: catalog::EffectMask::NONE,
            brightness: catalog::BrightnessKind::Hw,
            matrix: None,
        };
        assert!(supported(&class03), "rztray drives class 03 too");
        // Class 0f without regions in the entry (mouse mats, docks): region 0.
        let mat = Cap::Lighting {
            family: LightFamily::L0f,
            regions: &[],
            effects: catalog::EffectMask::STATIC,
            brightness: catalog::BrightnessKind::Hw,
            matrix: None,
        };
        assert!(supported(&mat));
        assert!(!supported(&Cap::LinkQuality));
        assert!(supported(&Cap::Dpi {
            min: 100,
            max: 6400,
            step: 100,
            xy: false,
            stages: 1,
            cmd: rzproto::catalog::DpiCmd::Single0405,
        }));
        assert!(!supported(&Cap::Profiles { slots: 1 }), "nothing to switch");
    }

    #[test]
    fn performance_on_untested_devices() {
        // Razer Mamba Elite: one DPI value (04/05), polling 00/05, no
        // onboard profiles.
        let elite = entry(0x0046);
        assert_eq!(
            sections_on(elite, Page::Performance),
            [Section::Dpi, Section::Polling]
        );
        // Razer Lancehead: stages, 00/05 and four profiles.
        let lancehead = entry(0x0059);
        assert_eq!(
            sections_on(lancehead, Page::Performance),
            [Section::Dpi, Section::Polling, Section::Profiles]
        );
        assert!(kinds(lancehead).contains(&CapKind::Profiles));
        // Razer Lancehead Wireless: polling per profile (00/0e).
        let wireless = entry(0x006f);
        assert!(kinds(wireless).contains(&CapKind::Polling));
        // Razer Huntsman V2 Tenkeyless: a keyboard at up to 8000 Hz
        // (00/40), with profiles; it opens on Performance.
        let huntsman = entry(0x026b);
        assert_eq!(pages(huntsman).first(), Some(&Page::Performance));
        assert_eq!(
            sections_on(huntsman, Page::Performance),
            [Section::Polling, Section::Profiles]
        );
        // Every entry with DPI, polling or profiles shows them.
        for info in catalog::all().filter(|i| i.p25().is_some()) {
            for c in info.caps {
                let k = c.kind();
                if matches!(k, CapKind::Dpi | CapKind::Polling | CapKind::Profiles)
                    && supported(c)
                    && !info.is_verified()
                {
                    assert!(kinds(info).contains(&k), "{} {k}", info.name);
                    assert!(pages(info).contains(&Page::Performance), "{}", info.name);
                }
            }
        }
    }

    #[test]
    fn verified_devices_show_no_profiles() {
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            let info = entry(pid);
            assert!(!kinds(info).contains(&CapKind::Profiles), "{pid:04x}");
            assert!(!sections(info).iter().any(|(_, s)| *s == Section::Profiles));
        }
    }

    #[test]
    fn laptops_show_the_laptop_page() {
        for info in catalog::all().filter(|i| i.category == catalog::Category::Laptop) {
            let p = pages(info);
            assert!(p.contains(&Page::Laptop), "{}", info.name);
            assert!(!p.contains(&Page::Performance), "{}", info.name);
            let on = sections_on(info, Page::Laptop);
            assert_eq!(on.first(), Some(&Section::Thermal), "{}", info.name);
            let k = kinds(info);
            assert!(k.contains(&CapKind::Thermal), "{}", info.name);
            for kind in [
                CapKind::ChargeLimit,
                CapKind::PowerBits,
                CapKind::LaptopMisc,
            ] {
                assert_eq!(k.contains(&kind), has(info, kind), "{} {kind}", info.name);
            }
            if has(info, CapKind::GameMode) {
                assert_eq!(on, [Section::Thermal, Section::Laptop]);
                assert!(k.contains(&CapKind::GameMode));
                assert_eq!(page_in(info, CapKind::GameMode), Some(Page::Laptop));
                assert!(draws(info, Section::Laptop, CapKind::GameMode));
                assert!(!draws(info, Section::Lighting, CapKind::GameMode));
            }
        }
        // Keyboards with a Keys page have game mode under their keys.
        let kbd = entry(rzproto::KBD_PID_WIRED);
        assert!(draws(kbd, Section::GameMode, CapKind::GameMode));
        assert!(!draws(kbd, Section::Lighting, CapKind::GameMode));
        assert!(!draws(kbd, Section::Laptop, CapKind::GameMode));
        assert_eq!(page_in(kbd, CapKind::GameMode), Some(Page::Keys));
        assert_eq!(
            sections_on(kbd, Page::Keys),
            [Section::Keys, Section::GameMode]
        );
        let laptop08 = catalog::all()
            .filter(|i| {
                i.caps.iter().any(|c| {
                    matches!(
                        c,
                        Cap::GameMode {
                            cmd: GameModeCmd::Laptop08
                        }
                    )
                })
            })
            .count();
        assert!(laptop08 > 0, "the catalog has laptop game mode");
    }

    #[test]
    fn every_section_is_on_the_page_of_its_capabilities() {
        assert_eq!(Page::ALL.len(), Page::App.index() + 1);
        assert_eq!(crate::i18n::EN.pages.len(), Page::ALL.len());
        assert_eq!(crate::i18n::EN.pages[Page::Keys.index()], "Keys");
        assert_eq!(crate::i18n::EN.pages[Page::Power.index()], "Power & device");
        assert_eq!(crate::i18n::EN.pages[Page::App.index()], "rztray settings");
        for (i, p) in Page::ALL.iter().enumerate() {
            assert_eq!(p.index(), i);
        }
        for e in &SECTIONS {
            for &k in e.kinds {
                // Game mode is the one capability on other pages: with a
                // laptop's settings, and under a keyboard's keys.
                let game_mode =
                    matches!(e.page, Page::Laptop | Page::Keys) && k == CapKind::GameMode;
                assert!(page_of(k) == Some(e.page) || game_mode, "{k}");
            }
        }
        // In page order.
        assert!(SECTIONS.windows(2).all(|w| w[0].page <= w[1].page));
        assert_eq!(page_of(CapKind::Battery), None);
    }

    #[test]
    fn selection_keyboards_get_a_game_mode_card() {
        // The Huntsman V3 Pro Mini 8KHz: 00/5a selection.
        let info = entry(0x02d1);
        assert!(has_selection(info));
        assert_eq!(
            sections_on(info, Page::Lighting),
            [Section::DeviceMode, Section::Lighting]
        );
        assert_eq!(
            sections_on(info, Page::Keys),
            [Section::Keys, Section::GameMode]
        );
        assert!(kinds(info).contains(&CapKind::GameMode));
        for pid in [rzproto::KBD_PID_WIRED, rzproto::KBD_PID_DONGLE] {
            assert!(!has_selection(entry(pid)), "{pid:04x}: the LED only");
        }
        for info in catalog::all() {
            let sel = info.has(|c| {
                matches!(
                    c,
                    Cap::GameMode {
                        cmd: GameModeCmd::Selection5a
                    }
                )
            });
            assert_eq!(
                has_selection(info),
                sel && info.p25().is_some(),
                "{}",
                info.name
            );
            // The card is on Lighting only where there is no Keys page;
            // with one, it is under the keys, selection or not.
            let on = |page| sections(info).contains(&(page, Section::GameMode));
            let keys = page_in(info, CapKind::GameMode) == Some(Page::Keys);
            assert_eq!(
                on(Page::Lighting),
                has_selection(info) && !keys,
                "{}",
                info.name
            );
            assert_eq!(on(Page::Keys), keys && has(info, CapKind::GameMode));
        }
    }

    #[test]
    fn audio_devices_show_the_audio_page() {
        use crate::model::audio::usable;
        for info in catalog::all() {
            let audio = pages(info).contains(&Page::Audio);
            assert_eq!(audio, usable(info), "{}", info.name);
            assert_eq!(kinds(info).contains(&CapKind::Audio), audio);
            if audio {
                assert_eq!(sections_on(info, Page::Audio), [Section::Audio]);
                assert_eq!(page_in(info, CapKind::Audio), Some(Page::Audio));
            }
        }
        // Nommo Chroma (volume), BlackShark V3 X (class 18).
        for pid in [0x0517, 0x057c] {
            assert!(pages(entry(pid)).contains(&Page::Audio), "{pid:04x}");
        }
        // The verified devices gain nothing.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            assert!(!pages(entry(pid)).contains(&Page::Audio), "{pid:04x}");
            assert!(!kinds(entry(pid)).contains(&CapKind::Audio));
        }
    }

    #[test]
    fn scroll_and_power_extras_follow_the_entry() {
        let is_new = |s: &Section| matches!(s, Section::Scroll | Section::PowerExtras);
        // The verified devices gain nothing.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            assert!(
                !sections(entry(pid)).iter().any(|(_, s)| is_new(s)),
                "{pid:04x}"
            );
        }
        // Basilisk V4 Pro: a ScrollModeV2 wheel and smart dimming.
        let b = entry(0x00e2);
        assert!(pages(b).contains(&Page::Scroll));
        assert_eq!(sections_on(b, Page::Scroll), [Section::Scroll]);
        let power = sections_on(b, Page::Power);
        let at = |s| power.iter().position(|x| *x == s);
        assert!(at(Section::PowerExtras) > at(Section::Power));
        assert!(at(Section::PowerExtras) < at(Section::Identity));
        let k = kinds(b);
        assert!(k.contains(&CapKind::Scroll) && k.contains(&CapKind::SmartDimming));
        // A Naga's side plate, a keyboard's wrist rest and indicator light.
        for (pid, kind) in [
            (0x0067, CapKind::SidePlate),
            (0x028d, CapKind::WristRest),
            (0x02b3, CapKind::IndicatorLed),
        ] {
            let info = entry(pid);
            assert!(
                sections_on(info, Page::Power).contains(&Section::PowerExtras),
                "{pid:04x}"
            );
            assert!(kinds(info).contains(&kind), "{pid:04x}");
        }
        assert_eq!(page_of(CapKind::SidePlate), Some(Page::Power));
    }

    #[test]
    fn every_keyboard_and_keypad_has_keys() {
        for info in catalog::all().filter(|i| i.p25().is_some()) {
            if info.caps.iter().any(|c| c.kind() == CapKind::Keys) {
                assert!(pages(info).contains(&Page::Keys), "{}", info.name);
                assert!(kinds(info).contains(&CapKind::Keys), "{}", info.name);
            }
            if info.caps.iter().any(|c| c.kind() == CapKind::Analog) {
                assert_eq!(sections_on(info, Page::Analog), [Section::Analog]);
                assert!(kinds(info).contains(&CapKind::Analog), "{}", info.name);
            }
        }
        // The Huntsman V3 Pro (02/9e and the third analog generation),
        // the Huntsman V2 Analog (02/92, 02/12), the Tartarus V2 Pro (a
        // keypad) and the Tartarus Pro (analog keys, no key mapping).
        let has = |pid, page| pages(entry(pid)).contains(&page);
        assert!(has(0x02a6, Page::Keys) && has(0x02a6, Page::Analog));
        assert!(has(0x0266, Page::Keys) && has(0x0266, Page::Analog));
        assert!(has(0x02eb, Page::Keys) && has(0x02eb, Page::Analog));
        assert!(!has(0x0244, Page::Keys) && has(0x0244, Page::Analog));
        // Keys come before Scroll and Analog.
        let p = pages(entry(0x02a6));
        let at = |x| p.iter().position(|y| *y == x);
        assert!(at(Page::Keys) < at(Page::Analog));
        // The verified devices gain no Analog page.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            assert!(!pages(entry(pid)).contains(&Page::Analog), "{pid:04x}");
        }
    }

    #[test]
    fn oled_docks_fans_and_haptics_follow_the_entry() {
        let is_new = |s: &Section| {
            matches!(
                s,
                Section::Oled | Section::Dock | Section::Fans | Section::Haptics
            )
        };
        // The verified devices gain nothing.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            let info = entry(pid);
            assert!(!sections(info).iter().any(|(_, s)| is_new(s)), "{pid:04x}");
            assert!(!pages(info).contains(&Page::Accessory), "{pid:04x}");
        }
        // BlackWidow V4 Pro 75%: the OLED on its own page, on both links.
        for pid in [0x02b3, 0x02b4] {
            let info = entry(pid);
            let on = sections_on(info, Page::Screen);
            assert_eq!(on, [Section::Oled], "{pid:04x}");
            assert!(!sections_on(info, Page::Lighting).contains(&Section::Oled));
            assert!(kinds(info).contains(&CapKind::Oled));
            assert!(!pages(info).contains(&Page::Accessory));
        }
        // Mouse Dock Pro: lighting on Lighting, the dock on Accessory.
        let dock = entry(0x00a4);
        assert_eq!(sections_on(dock, Page::Accessory), [Section::Dock]);
        assert!(pages(dock).contains(&Page::Lighting));
        // The HyperPolling dongle: only its paired devices.
        assert_eq!(
            pages(entry(0x00b3)),
            [Page::Accessory, Page::Power, Page::App],
            "a page of its own"
        );
        for (pid, section, kind) in [
            (0x0f3c, Section::Fans, CapKind::Fans),
            (0x0f43, Section::Fans, CapKind::Fans),
            (0x0f51, Section::Fans, CapKind::Fans),
            (0x0f66, Section::Haptics, CapKind::Haptics),
            (0x0f6d, Section::Haptics, CapKind::Haptics),
        ] {
            let info = entry(pid);
            assert_eq!(sections_on(info, Page::Accessory), [section], "{pid:04x}");
            assert!(kinds(info).contains(&kind), "{pid:04x}");
        }
        // The Bluetooth Sensa HD has no transport yet.
        assert!(!pages(entry(0x0f6e)).contains(&Page::Accessory));
        // Every entry with these capabilities on a 90-byte report link shows
        // them.
        for info in catalog::all().filter(|i| i.p25().is_some()) {
            for c in info.caps {
                let k = c.kind();
                if matches!(
                    k,
                    CapKind::Oled | CapKind::Dock | CapKind::Fans | CapKind::Haptics
                ) {
                    assert!(supported(c), "{} {k}", info.name);
                    assert!(kinds(info).contains(&k), "{} {k}", info.name);
                }
            }
        }
    }

    #[test]
    fn controllers_get_the_controller_page() {
        // The verified devices gain nothing.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            assert!(!pages(entry(pid)).contains(&Page::Controller), "{pid:04x}");
            assert!(!kinds(entry(pid)).contains(&CapKind::Controller));
        }
        // Wolverine V4 Pro (report 10 frames), Kitsune (SOCD and the
        // safe / standard switch only), Wolverine V3 Pro.
        for pid in [0x0a74, 0x1013, 0x0a4c] {
            let info = entry(pid);
            assert!(pages(info).contains(&Page::Controller), "{pid:04x}");
            assert_eq!(sections_on(info, Page::Controller), [Section::Controller]);
            assert!(kinds(info).contains(&CapKind::Controller), "{pid:04x}");
        }
        // Xbox and PlayStation modes have no channel: no page.
        for pid in [0x0a72, 0x1024] {
            assert!(!pages(entry(pid)).contains(&Page::Controller), "{pid:04x}");
        }
        assert!(!supported(&Cap::Controller {
            features: rzproto::catalog::ControllerMask::NONE
        }));
    }

    #[test]
    fn cameras_show_the_camera_page() {
        let cameras: Vec<_> = catalog::all()
            .filter(|i| i.transport == TransportSpec::Uvc)
            .collect();
        assert!(cameras.len() >= 5, "the catalog has the Kiyo family");
        for info in cameras {
            assert_eq!(
                pages(info),
                [Page::Camera, Page::Power, Page::App],
                "{}",
                info.name
            );
            assert_eq!(sections_on(info, Page::Camera), [Section::Camera]);
            assert_eq!(
                sections_on(info, Page::Power),
                [Section::Identity],
                "{}",
                info.name
            );
            assert_eq!(kinds(info), [CapKind::Camera], "{}", info.name);
        }
        // Only through a video interface: no other device gains the page
        // but the capture card, which has its own section on it.
        for info in catalog::all().filter(|i| i.transport != TransportSpec::Uvc) {
            let card = crate::model::accessory::capture_reachable(info);
            assert_eq!(pages(info).contains(&Page::Camera), card, "{}", info.name);
            assert!(!has(info, CapKind::Camera), "{}", info.name);
        }
        // The verified devices keep their pages.
        assert_eq!(
            pages(entry(rzproto::PID_WIRED)),
            [
                Page::Performance,
                Page::Sensor,
                Page::Buttons,
                Page::Power,
                Page::App
            ]
        );
    }

    #[test]
    fn argb_controllers_the_cooler_and_the_capture_card() {
        // The verified devices gain nothing.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            let info = entry(pid);
            for s in [Section::Argb, Section::Aio, Section::CaptureCard] {
                assert!(!sections(info).iter().any(|(_, x)| *x == s), "{pid:04x}");
            }
            for k in [CapKind::Argb, CapKind::Aio, CapKind::Capture] {
                assert!(!kinds(info).contains(&k), "{pid:04x}");
            }
        }
        // The ARGB controllers (wired, wireless, the Soma Chroma): their
        // ports' effects on Lighting, the ports on Accessory.
        for pid in [0x0f1f, 0x0f2c, 0x0f64] {
            let info = entry(pid);
            assert_eq!(
                pages(info),
                [Page::Lighting, Page::Accessory, Page::Power, Page::App],
                "{pid:04x}"
            );
            assert_eq!(sections_on(info, Page::Accessory), [Section::Argb]);
            let k = kinds(info);
            assert!(k.contains(&CapKind::Argb) && k.contains(&CapKind::Lighting));
        }
        // The Bluetooth link of the wireless controller has no channel.
        assert!(!has(entry(0x0f2d), CapKind::Argb));
        // The Hanbo AIO: its own page of cooling and LEDs, nothing else.
        let aio = entry(0x0f35);
        assert_eq!(pages(aio), [Page::Accessory, Page::Power, Page::App]);
        assert_eq!(sections_on(aio, Page::Accessory), [Section::Aio]);
        assert_eq!(kinds(aio), [CapKind::Aio]);
        // The Ripsaw HD: its mixer on the Camera page.
        let ripsaw = entry(0x0d03);
        assert_eq!(pages(ripsaw), [Page::Camera, Page::Power, Page::App]);
        assert_eq!(sections_on(ripsaw, Page::Camera), [Section::CaptureCard]);
        assert_eq!(kinds(ripsaw), [CapKind::Capture]);
        // Every entry with these capabilities on a channel rztray talks
        // shows them.
        for info in catalog::all() {
            for c in info.caps {
                let k = c.kind();
                if matches!(k, CapKind::Argb | CapKind::Aio | CapKind::Capture) && has(info, k) {
                    assert!(kinds(info).contains(&k), "{} {k}", info.name);
                }
            }
        }
        assert!(!supported(&Cap::Argb {
            ports: 0,
            frame_len: 320
        }));
    }

    #[test]
    fn the_accessory_page_is_named_after_what_it_holds() {
        // A dock, a fan controller, a chair, an ARGB controller, a cooler.
        for (pid, name) in [
            (0x00a4, 0),
            (0x0f3c, 1),
            (0x0f66, 2),
            (0x0f1f, 3),
            (0x0f35, 4),
        ] {
            assert_eq!(accessory_name(entry(pid)), Some(name), "{pid:04x}");
        }
        // Every device with the page has a name for it; none without.
        for info in catalog::all() {
            assert_eq!(
                accessory_name(info).is_some(),
                pages(info).contains(&Page::Accessory),
                "{}",
                info.name
            );
        }
    }

    #[test]
    fn power_and_device_may_hold_only_what_the_device_is() {
        // A camera, a speaker and a wired keyboard: nothing to set there.
        for pid in [0x0e05, 0x0532, 0x02cf] {
            assert!(only_identity(entry(pid)), "{pid:04x}");
        }
        // A wireless mouse's power settings; the Viper's dongle lights,
        // shown on its cable too.
        for pid in [0x00e2, rzproto::PID_WIRED, rzproto::PID_DONGLE] {
            assert!(!only_identity(entry(pid)), "{pid:04x}");
        }
        // Every device has the page, whatever it is called.
        for info in catalog::all() {
            assert_eq!(
                sections_on(info, Page::Power).last(),
                Some(&Section::Identity),
                "{}",
                info.name
            );
        }
    }

    #[test]
    fn game_mode_is_drawn_once_with_the_keys_where_there_are_any() {
        let mut with_keys = 0;
        for info in catalog::all().filter(|i| i.category != catalog::Category::Laptop) {
            if !has(info, CapKind::GameMode) {
                continue;
            }
            let keys = has(info, CapKind::Keys);
            let want = if keys { Page::Keys } else { Page::Lighting };
            assert_eq!(
                page_in(info, CapKind::GameMode),
                Some(want),
                "{}",
                info.name
            );
            // One place draws it: its card, or the lighting card's row.
            let card = sections(info)
                .iter()
                .filter(|(_, s)| *s == Section::GameMode)
                .count();
            let row = draws(info, Section::Lighting, CapKind::GameMode) && !has_selection(info);
            assert_eq!(card + row as usize, 1, "{}", info.name);
            with_keys += keys as usize;
        }
        assert!(with_keys > 0, "no keyboard with game mode and a Keys page");
    }
}
