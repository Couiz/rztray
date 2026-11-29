//! Indicator LEDs and link quality (class 07): the three LEDs of the
//! HyperSpeed dongles (`07/15`, `07/95` with three bytes), the single LED
//! of the HyperPolling dongle and the indicator LED of some wireless
//! keyboards (both `07/10`, `07/90`), and the dongle's link quality.
//!
//! The single LED is [`Cap::DongleLeds`] with [`DongleLedKind::Single0710`]
//! on a dongle and [`Cap::IndicatorLed`] on a keyboard; the encoding is
//! the same, the setting keys differ.
//!
//! Layouts: docs/protocol.md section 3.12.

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, DongleLedKind};
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const INDICATOR_SET: Command = Command::new(0x07, 0x10, 1);
    pub const DONGLE_LEDS_SET: Command = Command::new(0x07, 0x15, 3);
    pub const INDICATOR_GET: Command = Command::new(0x07, 0x90, 1);
    pub const DONGLE_LEDS_GET: Command = Command::new(0x07, 0x95, 3);
    pub const LINK_QUALITY_GET: Command = Command::new(0x07, 0x96, 1);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedMode {
    Off,
    Battery,
    LinkQuality,
    PollingRate,
    DpiStage,
    Other(u8),
}

impl LedMode {
    pub const NAMES: [(&'static str, LedMode); 5] = [
        ("off", LedMode::Off),
        ("battery", LedMode::Battery),
        ("link", LedMode::LinkQuality),
        ("polling", LedMode::PollingRate),
        ("dpi", LedMode::DpiStage),
    ];

    pub(crate) fn code(self) -> u8 {
        match self {
            LedMode::Off => 0,
            LedMode::Battery => 1,
            LedMode::LinkQuality => 2,
            LedMode::PollingRate => 3,
            LedMode::DpiStage => 4,
            LedMode::Other(c) => c,
        }
    }

    pub(crate) fn from_code(c: u8) -> LedMode {
        match c {
            0 => LedMode::Off,
            1 => LedMode::Battery,
            2 => LedMode::LinkQuality,
            3 => LedMode::PollingRate,
            4 => LedMode::DpiStage,
            c => LedMode::Other(c),
        }
    }

    pub fn name(self) -> String {
        match LedMode::NAMES.iter().find(|(_, m)| *m == self) {
            Some((n, _)) => n.to_string(),
            None => format!("0x{:02x}", self.code()),
        }
    }
}

/// What a single indicator LED (`07/10`) shows. There is no "off": the
/// firmware knows these three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorMode {
    /// The connection state.
    Connection,
    /// The battery level.
    BatteryLevel,
    /// Lit only when the battery runs low.
    BatteryWarning,
    Other(u8),
}

impl IndicatorMode {
    pub const NAMES: [(&'static str, IndicatorMode); 3] = [
        ("connection", IndicatorMode::Connection),
        ("battery", IndicatorMode::BatteryLevel),
        ("warning", IndicatorMode::BatteryWarning),
    ];

    pub(crate) fn code(self) -> u8 {
        match self {
            IndicatorMode::Connection => 1,
            IndicatorMode::BatteryLevel => 2,
            IndicatorMode::BatteryWarning => 3,
            IndicatorMode::Other(c) => c,
        }
    }

    pub(crate) fn from_code(c: u8) -> IndicatorMode {
        match c {
            1 => IndicatorMode::Connection,
            2 => IndicatorMode::BatteryLevel,
            3 => IndicatorMode::BatteryWarning,
            c => IndicatorMode::Other(c),
        }
    }

    pub fn name(self) -> String {
        match IndicatorMode::NAMES.iter().find(|(_, m)| *m == self) {
            Some((n, _)) => n.to_string(),
            None => format!("0x{:02x}", self.code()),
        }
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// The three indicator LEDs on the dongle.
pub(crate) fn leds_95(s: &mut Session) -> Result<[LedMode; 3]> {
    let d = s.query(cmd::DONGLE_LEDS_GET, &[], 3)?;
    Ok([
        LedMode::from_code(d[0]),
        LedMode::from_code(d[1]),
        LedMode::from_code(d[2]),
    ])
}

pub(crate) fn set_leds_15(s: &mut Session, leds: [LedMode; 3]) -> Result<()> {
    s.command(cmd::DONGLE_LEDS_SET, &leds.map(LedMode::code))
        .map(drop)
}

/// The single indicator LED (`07/90`).
pub(crate) fn indicator_90(s: &mut Session) -> Result<IndicatorMode> {
    Ok(IndicatorMode::from_code(
        s.query(cmd::INDICATOR_GET, &[], 1)?[0],
    ))
}

pub(crate) fn set_indicator_10(s: &mut Session, mode: IndicatorMode) -> Result<()> {
    s.command(cmd::INDICATOR_SET, &[mode.code()]).map(drop)
}

/// Radio link quality as reported by the dongle: 1 red, 2 orange, 3
/// yellow, 4 green.
pub(crate) fn link_quality_96(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::LINK_QUALITY_GET, &[], 1)?[0])
}

// ---- the session API ------------------------------------------------------------

const LEDS: SettingKey = SettingKey::of(CapKind::DongleLeds);
const INDICATOR: SettingKey = SettingKey::of(CapKind::IndicatorLed);
const LINK: SettingKey = SettingKey::of(CapKind::LinkQuality);

/// The kind of the entry's dongle LEDs.
pub fn kind(s: &Session) -> Result<DongleLedKind> {
    let Cap::DongleLeds { kind } = *s.need(CapKind::DongleLeds)? else {
        unreachable!()
    };
    Ok(kind)
}

fn needs(s: &Session, want: DongleLedKind) -> Result<()> {
    let kind = kind(s)?;
    if kind == want {
        return Ok(());
    }
    Err(Error::Unsupported(
        match kind {
            DongleLedKind::Three0715 => "this dongle has three LEDs (07/15)",
            DongleLedKind::Single0710 => "this dongle has a single LED (07/10)",
        }
        .into(),
    ))
}

/// The three LEDs of a HyperSpeed dongle.
pub fn leds(s: &mut Session) -> Result<[LedMode; 3]> {
    needs(s, DongleLedKind::Three0715)?;
    s.reading(LEDS, leds_95)
}

pub fn set_leds(s: &mut Session, leds: [LedMode; 3]) -> Result<()> {
    needs(s, DongleLedKind::Three0715)?;
    s.may_write(LEDS)?;
    set_leds_15(s, leds)?;
    s.kept(LEDS, leds, leds_95)
}

fn known(mode: IndicatorMode) -> Result<()> {
    match mode {
        IndicatorMode::Other(c) => invalid(format!("unknown indicator LED mode 0x{c:02x}")),
        _ => Ok(()),
    }
}

/// The single LED of a dongle ([`DongleLedKind::Single0710`]).
pub fn led(s: &mut Session) -> Result<IndicatorMode> {
    needs(s, DongleLedKind::Single0710)?;
    s.reading(LEDS, indicator_90)
}

pub fn set_led(s: &mut Session, mode: IndicatorMode) -> Result<()> {
    needs(s, DongleLedKind::Single0710)?;
    known(mode)?;
    s.may_write(LEDS)?;
    set_indicator_10(s, mode)?;
    s.kept(LEDS, mode, indicator_90)
}

/// A keyboard's indicator LED ([`Cap::IndicatorLed`]).
pub fn indicator(s: &mut Session) -> Result<IndicatorMode> {
    s.need(CapKind::IndicatorLed)?;
    s.reading(INDICATOR, indicator_90)
}

pub fn set_indicator(s: &mut Session, mode: IndicatorMode) -> Result<()> {
    s.need(CapKind::IndicatorLed)?;
    known(mode)?;
    s.may_write(INDICATOR)?;
    set_indicator_10(s, mode)?;
    s.kept(INDICATOR, mode, indicator_90)
}

pub fn link_quality(s: &mut Session) -> Result<u8> {
    s.need(CapKind::LinkQuality)?;
    s.reading(LINK, link_quality_96)
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    match cap {
        Cap::DongleLeds {
            kind: DongleLedKind::Three0715,
        } => out.read(s, "dongle LEDs", |s| {
            leds(s).map(|l| l.map(LedMode::name).join(", "))
        }),
        Cap::DongleLeds {
            kind: DongleLedKind::Single0710,
        } => out.read(s, "dongle LED", |s| led(s).map(IndicatorMode::name)),
        Cap::IndicatorLed => out.read(s, "indicator LED", |s| {
            indicator(s).map(IndicatorMode::name)
        }),
        Cap::LinkQuality => out.read(s, "link quality", |s| {
            link_quality(s).map(|q| q.to_string())
        }),
        _ => out.not_implemented(cap),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_KBD, TEST_MOUSE};
    use crate::catalog::{DeviceInfo, Status};

    #[test]
    fn three_leds() {
        let fake = testing::fake();
        fake.answer(0x07, 0x95, &[2, 1, 3]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(
            leds(&mut s).unwrap(),
            [LedMode::LinkQuality, LedMode::Battery, LedMode::PollingRate]
        );
        fake.remember_writes(true);
        set_leds(&mut s, [LedMode::Off, LedMode::DpiStage, LedMode::Battery]).unwrap();
        assert_eq!(fake.sent_lines()[1], "07/15 [new] n=3 000401");
        assert_eq!(leds(&mut s).unwrap()[1], LedMode::DpiStage);
        // Not the single LED.
        assert!(matches!(led(&mut s), Err(Error::Unsupported(_))));
    }

    /// An untested HyperPolling dongle with its single LED.
    static SINGLE: DeviceInfo = DeviceInfo {
        caps: &[Cap::DongleLeds {
            kind: DongleLedKind::Single0710,
        }],
        ..TEST_MOUSE
    };
    /// An untested keyboard with an indicator LED, and the same verified.
    static INDICATOR_KBD: DeviceInfo = DeviceInfo {
        caps: &[Cap::IndicatorLed],
        ..TEST_KBD
    };
    static INDICATOR_KBD_VERIFIED: DeviceInfo = DeviceInfo {
        status: Status::Verified,
        lock: Some("test-indicator"),
        ..INDICATOR_KBD
    };

    #[test]
    fn single_dongle_led() {
        // Mice: 07/10 set, 07/90 get, n=1; 1 connection, 2
        // battery level, 3 battery warning.
        let fake = testing::fake();
        fake.answer(0x07, 0x90, &[2]);
        let mut s = testing::session(&SINGLE, &fake);
        assert_eq!(led(&mut s).unwrap(), IndicatorMode::BatteryLevel);
        fake.remember_writes(true);
        set_led(&mut s, IndicatorMode::BatteryWarning).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "07/90 [new] n=1 00",
                "07/10 [new] n=1 03",
                "07/90 [new] n=1 00",
            ]
        );
        // The three-LED commands are not this dongle's.
        assert!(matches!(leds(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_leds(&mut s, [LedMode::Off; 3]),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(indicator(&mut s), Err(Error::Unsupported(_))));
        assert_eq!(fake.sent().len(), 3);
    }

    #[test]
    fn keyboard_indicator_led() {
        // Keyboards: 07/10 / 07/90, one byte, the same modes.
        let fake = testing::fake();
        let mut s = testing::session(&INDICATOR_KBD, &fake);
        // Untested: a write needs a read first.
        assert!(matches!(
            set_indicator(&mut s, IndicatorMode::Connection),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        fake.answer(0x07, 0x90, &[1]);
        assert_eq!(indicator(&mut s).unwrap(), IndicatorMode::Connection);
        // The keyboard keeps its old mode: the write is not kept.
        assert!(matches!(
            set_indicator(&mut s, IndicatorMode::BatteryLevel),
            Err(Error::NotKept(_))
        ));
        assert_eq!(
            fake.sent_lines(),
            [
                "07/90 [new] n=1 00",
                "07/10 [new] n=1 02",
                "07/90 [new] n=1 00",
            ]
        );
        // Unknown modes are refused before any I/O.
        fake.clear_log();
        assert!(matches!(
            set_indicator(&mut s, IndicatorMode::Other(0)),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        // The three dongle LEDs are not the keyboard's.
        assert!(matches!(leds(&mut s), Err(Error::Unsupported(_))));

        // Verified: the write alone.
        let fake = testing::fake();
        let mut v = testing::session(&INDICATOR_KBD_VERIFIED, &fake);
        set_indicator(&mut v, IndicatorMode::BatteryWarning).unwrap();
        assert_eq!(fake.sent_lines(), ["07/10 [new] n=1 03"]);
    }

    #[test]
    fn names_and_dumps() {
        assert_eq!(IndicatorMode::from_code(3).name(), "warning");
        assert_eq!(IndicatorMode::from_code(0).name(), "0x00");
        let fake = testing::fake();
        fake.answer(0x07, 0x90, &[1]);
        let mut s = testing::session(&SINGLE, &fake);
        let mut out = Readings::default();
        crate::cap::dump_all(&mut s, &mut out);
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].name, "dongle LED");
        assert_eq!(out.items[0].value.as_ref().unwrap(), "connection");
        let mut k = testing::session(&INDICATOR_KBD, &fake);
        let mut out = Readings::default();
        crate::cap::dump_all(&mut k, &mut out);
        assert_eq!(out.items[0].name, "indicator LED");
        assert_eq!(out.items[0].value.as_ref().unwrap(), "connection");
    }
}
