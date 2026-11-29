//! Power (class 07): battery and charging, sleep, low-battery threshold,
//! backlight dimming, smart dimming (`07/13`), the low-power state
//! (`07/95` with one byte), and the two attachments Synapse reads to know
//! the hardware: a Naga's side plate (`00/b9`) and a keyboard's wrist rest
//! (`00/b9` attached, `00/b7` external power). The last three are read
//! only.
//!
//! Layouts: docs/protocol.md section 3.2.

use super::{from_percent, from_percent_ceil, invalid, to_percent, CapKind, Readings, SettingKey};
use crate::catalog::{
    ByteOrder, Cap, ChargeEnc, HidChannel, Rounding, SerialFraming, Span, TimeUnit, TransportSpec,
};
use crate::session::Session;
use crate::Result;

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const LOW_BATTERY_SET: Command = Command::new(0x07, 0x01, 1);
    pub const SLEEP_SET: Command = Command::new(0x07, 0x03, 2);
    pub const AUTO_SLEEP_SET: Command = Command::new(0x07, 0x08, 2);
    pub const DIM_SET: Command = Command::new(0x07, 0x0b, 5);
    pub const BATTERY_GET: Command = Command::new(0x07, 0x80, 2);
    pub const LOW_BATTERY_GET: Command = Command::new(0x07, 0x81, 1);
    pub const SLEEP_GET: Command = Command::new(0x07, 0x83, 2);
    pub const CHARGING_GET: Command = Command::new(0x07, 0x84, 2);
    pub const AUTO_SLEEP_GET: Command = Command::new(0x07, 0x88, 2);
    pub const DIM_GET: Command = Command::new(0x07, 0x8b, 5);
    pub const SMART_DIM_SET: Command = Command::new(0x07, 0x13, 3);
    pub const SMART_DIM_GET: Command = Command::new(0x07, 0x93, 3);
    /// The same id as the three dongle LEDs' read (`07/95` with three
    /// bytes); the entry's capability says which one a device has.
    pub const LOW_POWER_GET: Command = Command::new(0x07, 0x95, 1);
    pub const EXT_POWER_GET: Command = Command::new(0x00, 0xb7, 1);
    pub const SIDE_PAD_GET: Command = Command::new(0x00, 0xb9, 1);
}

/// The profile smart dimming is read from and written to: Synapse writes
/// profile 1 (the live settings) first, then copies the value into each
/// onboard profile that differs.
const PROFILE: u8 = 0x01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// How far smart dimming lowers the lighting: the mode byte of `07/13`.
/// Synapse's slider maps 50 to half, 25 to quarter and 0 to off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DimLevel {
    Half,
    Quarter,
    Off,
    Other(u8),
}

impl DimLevel {
    pub const NAMES: [(&'static str, DimLevel); 3] = [
        ("half", DimLevel::Half),
        ("quarter", DimLevel::Quarter),
        ("off", DimLevel::Off),
    ];

    pub(crate) fn code(self) -> u8 {
        match self {
            DimLevel::Half => 0,
            DimLevel::Quarter => 1,
            DimLevel::Off => 2,
            DimLevel::Other(c) => c,
        }
    }

    pub(crate) fn from_code(c: u8) -> DimLevel {
        match c {
            0 => DimLevel::Half,
            1 => DimLevel::Quarter,
            2 => DimLevel::Off,
            c => DimLevel::Other(c),
        }
    }

    pub fn name(self) -> String {
        match DimLevel::NAMES.iter().find(|(_, l)| *l == self) {
            Some((n, _)) => n.to_string(),
            None => format!("0x{:02x}", self.code()),
        }
    }
}

/// Smart dimming (`07/13`, `07/93`): lowers the lighting while the device
/// is idle. The switch and the level are separate bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmartDimming {
    pub enabled: bool,
    pub level: DimLevel,
}

/// The side plate attached to a Naga (`00/b9`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidePlate {
    None,
    TwoButtons,
    SevenButtons,
    TwelveButtons,
    SixButtons,
    Other(u8),
}

impl SidePlate {
    pub(crate) fn from_code(c: u8) -> SidePlate {
        match c {
            0 => SidePlate::None,
            1 => SidePlate::TwoButtons,
            2 => SidePlate::SevenButtons,
            3 => SidePlate::TwelveButtons,
            4 => SidePlate::SixButtons,
            c => SidePlate::Other(c),
        }
    }

    /// The number of buttons on the plate, when known.
    pub fn buttons(self) -> Option<u8> {
        match self {
            SidePlate::None => Some(0),
            SidePlate::TwoButtons => Some(2),
            SidePlate::SevenButtons => Some(7),
            SidePlate::TwelveButtons => Some(12),
            SidePlate::SixButtons => Some(6),
            SidePlate::Other(_) => None,
        }
    }

    pub fn name(self) -> String {
        match (self, self.buttons()) {
            (SidePlate::None, _) => "none".into(),
            (_, Some(n)) => format!("{n} buttons"),
            (_, None) => format!("unknown (0x{:02x})", self.code()),
        }
    }

    fn code(self) -> u8 {
        match self {
            SidePlate::None => 0,
            SidePlate::TwoButtons => 1,
            SidePlate::SevenButtons => 2,
            SidePlate::TwelveButtons => 3,
            SidePlate::SixButtons => 4,
            SidePlate::Other(c) => c,
        }
    }
}

/// A keyboard's wrist rest: whether it is attached (`00/b9` answers 1)
/// and whether it has external power (`00/b7` answers 1). Synapse reads
/// them only to grey out the wrist rest's lighting. `powered` is `None`
/// when the keyboard does not answer `00/b7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WristRest {
    pub attached: bool,
    pub powered: Option<bool>,
}

/// How the sleep time is stored and shown: the entry's [`Cap::Sleep`]
/// parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SleepSpec {
    pub unit: TimeUnit,
    pub toggle: bool,
    pub order: ByteOrder,
}

impl SleepSpec {
    /// The mouse: seconds, big-endian, always on.
    pub const MOUSE: SleepSpec = SleepSpec {
        unit: TimeUnit::Seconds,
        toggle: false,
        order: ByteOrder::Big,
    };
    /// The keyboard: minutes, big-endian, with the auto-sleep switch.
    pub const KEYBOARD: SleepSpec = SleepSpec {
        unit: TimeUnit::Minutes,
        toggle: true,
        order: ByteOrder::Big,
    };
}

fn u16_from(order: ByteOrder, b: [u8; 2]) -> u16 {
    match order {
        ByteOrder::Big => u16::from_be_bytes(b),
        ByteOrder::Little => u16::from_le_bytes(b),
    }
}

fn u16_to(order: ByteOrder, v: u16) -> [u8; 2] {
    match order {
        ByteOrder::Big => v.to_be_bytes(),
        ByteOrder::Little => v.to_le_bytes(),
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// Battery level (`07/80`) and charging (`07/84`). With `ChargeEnc::Bool`
/// the charging read must succeed; with the status enum (1 charging, 4
/// fast charging) a failed status read only loses the charging mark.
pub(crate) fn battery_80(s: &mut Session, charge: ChargeEnc) -> Result<Battery> {
    let level = s.query(cmd::BATTERY_GET, &[], 2)?[1];
    let charging = match charge {
        ChargeEnc::Bool => s.query(cmd::CHARGING_GET, &[], 2)?[1] != 0,
        ChargeEnc::Enum => matches!(
            s.query(cmd::CHARGING_GET, &[], 2).map_or(0, |d| d[1]),
            1 | 4
        ),
    };
    Ok(Battery {
        percent: to_percent(level),
        charging,
    })
}

/// The sleep time in the [`SleepSpec`]'s unit; `None` when auto sleep is off.
pub(crate) fn sleep_83(s: &mut Session, spec: SleepSpec) -> Result<Option<u16>> {
    if spec.toggle && s.query(cmd::AUTO_SLEEP_GET, &[0], 2)?[1] == 0 {
        return Ok(None);
    }
    let d = s.query(cmd::SLEEP_GET, &[], 2)?;
    let seconds = u16_from(spec.order, [d[0], d[1]]);
    Ok(Some(match spec.unit {
        TimeUnit::Seconds => seconds,
        TimeUnit::Minutes => seconds.div_ceil(60),
    }))
}

/// Sets the sleep time (in the [`SleepSpec`]'s unit), or turns auto sleep off with
/// `None`. Like Synapse: the auto-sleep switch first, then the time.
pub(crate) fn set_sleep_03(s: &mut Session, spec: SleepSpec, value: Option<u16>) -> Result<()> {
    let Some(value) = value else {
        if !spec.toggle {
            return invalid("this device cannot turn sleep off");
        }
        return s.command(cmd::AUTO_SLEEP_SET, &[0, 0]).map(drop);
    };
    let seconds = match spec.unit {
        TimeUnit::Seconds => Some(value),
        TimeUnit::Minutes => value.checked_mul(60),
    }
    .ok_or_else(|| crate::Error::InvalidArgument("sleep time too long".into()))?;
    if spec.toggle {
        s.command(cmd::AUTO_SLEEP_SET, &[0, 1])?;
    }
    s.command(cmd::SLEEP_SET, &u16_to(spec.order, seconds))
        .map(drop)
}

pub(crate) fn low_battery_81(s: &mut Session) -> Result<u8> {
    Ok(to_percent(low_battery_raw(s)?))
}

fn low_battery_raw(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::LOW_BATTERY_GET, &[], 1)?[0])
}

fn encode_percent(round: Rounding, percent: u8) -> u8 {
    match round {
        Rounding::HalfUp => from_percent(percent),
        Rounding::Ceil => from_percent_ceil(percent),
    }
}

pub(crate) fn set_low_battery_01(s: &mut Session, round: Rounding, percent: u8) -> Result<()> {
    s.command(cmd::LOW_BATTERY_SET, &[encode_percent(round, percent)])
        .map(drop)
}

/// Minutes before the backlight dims on battery; `None` when off.
pub(crate) fn dim_8b(s: &mut Session) -> Result<Option<u16>> {
    let d = s.query(cmd::DIM_GET, &[0], 4)?;
    if d[1] == 0 {
        return Ok(None);
    }
    Ok(Some(u16::from_be_bytes([d[2], d[3]]).div_ceil(60)))
}

/// Sets dimming after `minutes`, to `level`; `None` turns it off and
/// sends `off_minutes` as the time.
pub(crate) fn set_dim_0b(
    s: &mut Session,
    minutes: Option<u16>,
    off_minutes: u16,
    level: u8,
) -> Result<()> {
    let (on, minutes) = match minutes {
        None => (0, off_minutes),
        Some(m) => (1, m),
    };
    let seconds = minutes
        .checked_mul(60)
        .ok_or_else(|| crate::Error::InvalidArgument("dimming time too long".into()))?;
    let [hi, lo] = seconds.to_be_bytes();
    s.command(cmd::DIM_SET, &[0, on, hi, lo, level]).map(drop)
}

/// Smart dimming of profile 1 (`07/93`: `[profile, enabled, mode]`).
pub(crate) fn smart_dim_93(s: &mut Session) -> Result<SmartDimming> {
    let d = s.query(cmd::SMART_DIM_GET, &[PROFILE], 3)?;
    Ok(SmartDimming {
        enabled: d[1] != 0,
        level: DimLevel::from_code(d[2]),
    })
}

pub(crate) fn set_smart_dim_13(s: &mut Session, v: SmartDimming) -> Result<()> {
    s.command(
        cmd::SMART_DIM_SET,
        &[PROFILE, v.enabled as u8, v.level.code()],
    )
    .map(drop)
}

/// Whether the device is in its low-power mode (`07/95` with one byte).
pub(crate) fn low_power_95(s: &mut Session) -> Result<bool> {
    Ok(s.query(cmd::LOW_POWER_GET, &[], 1)?[0] != 0)
}

/// The side pad status byte (`00/b9`).
fn side_pad_b9(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::SIDE_PAD_GET, &[], 1)?[0])
}

pub(crate) fn side_plate_b9(s: &mut Session) -> Result<SidePlate> {
    side_pad_b9(s).map(SidePlate::from_code)
}

/// Attached from `00/b9`, which must answer; power from `00/b7`, whose
/// failure only loses the power mark.
pub(crate) fn wrist_rest_b9(s: &mut Session) -> Result<WristRest> {
    let attached = side_pad_b9(s)? == 1;
    let powered = s.query(cmd::EXT_POWER_GET, &[], 1).ok().map(|d| d[0] == 1);
    Ok(WristRest { attached, powered })
}

// ---- the session API ------------------------------------------------------------

const BATTERY: SettingKey = SettingKey::of(CapKind::Battery);
const SLEEP: SettingKey = SettingKey::of(CapKind::Sleep);
const LOW_BATTERY: SettingKey = SettingKey::of(CapKind::LowBattery);
const DIM: SettingKey = SettingKey::of(CapKind::Dim);
/// Selector: the profile.
const SMART_DIM: SettingKey = SettingKey::new(CapKind::SmartDimming, PROFILE as u32);
const LOW_POWER: SettingKey = SettingKey::of(CapKind::LowPowerState);
const SIDE_PLATE: SettingKey = SettingKey::of(CapKind::SidePlate);
const WRIST_REST: SettingKey = SettingKey::of(CapKind::WristRest);

pub fn battery(s: &mut Session) -> Result<Battery> {
    let Cap::Battery { charge } = *s.need(CapKind::Battery)? else {
        unreachable!()
    };
    s.reading(BATTERY, |s| match s.info().transport {
        // The audio opcode set has its own battery and charging reads
        // (the Kitty headsets' are their family's, below).
        TransportSpec::Hid {
            channel: HidChannel::AudioOp { .. },
            ..
        } => super::audio::op::battery(s),
        // The Kraken V3 Pro answers over its serial port.
        TransportSpec::Serial {
            framing: SerialFraming::Nxp,
        } => super::audio::nxp::battery(s),
        // The other families encode it their own way.
        _ if s.p25_engine().is_none() => super::audio::battery(s, charge),
        _ => battery_80(s, charge),
    })
}

/// The sleep parameters: the [`SleepSpec`] and the range, in the entry's unit.
fn sleep_cap(s: &Session) -> Result<(SleepSpec, Span<u16>)> {
    let Cap::Sleep {
        unit,
        range,
        toggle,
        order,
    } = *s.need(CapKind::Sleep)?
    else {
        unreachable!()
    };
    Ok((
        SleepSpec {
            unit,
            toggle,
            order,
        },
        range,
    ))
}

/// The idle time before the device sleeps, in the entry's unit
/// ([`Cap::Sleep`]); `None` when auto sleep is off.
pub fn sleep(s: &mut Session) -> Result<Option<u16>> {
    let (spec, _) = sleep_cap(s)?;
    s.reading(SLEEP, |s| sleep_83(s, spec))
}

pub fn set_sleep(s: &mut Session, value: Option<u16>) -> Result<()> {
    let (spec, range) = sleep_cap(s)?;
    if let Some(v) = value {
        if !range.contains(v) {
            return invalid(format!(
                "sleep must be {}..={} {}",
                range.min,
                range.max,
                unit_name(spec.unit)
            ));
        }
    } else if !spec.toggle {
        return invalid("this device cannot turn sleep off");
    }
    s.may_write(SLEEP)?;
    set_sleep_03(s, spec, value)?;
    s.kept(SLEEP, value, |s| sleep_83(s, spec))
}

fn unit_name(unit: TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Seconds => "seconds",
        TimeUnit::Minutes => "minutes",
    }
}

/// The battery percentage at which the device enters low-power mode.
pub fn low_battery(s: &mut Session) -> Result<u8> {
    s.need(CapKind::LowBattery)?;
    s.reading(LOW_BATTERY, low_battery_81)
}

pub fn set_low_battery(s: &mut Session, percent: u8) -> Result<()> {
    let Cap::LowBattery { range, round } = *s.need(CapKind::LowBattery)? else {
        unreachable!()
    };
    if !range.contains(percent) {
        return invalid(format!(
            "low-battery threshold must be {}..={} %",
            range.min, range.max
        ));
    }
    s.may_write(LOW_BATTERY)?;
    set_low_battery_01(s, round, percent)?;
    s.kept(LOW_BATTERY, encode_percent(round, percent), low_battery_raw)
}

/// Minutes before the backlight dims on battery; `None` when off.
pub fn dim(s: &mut Session) -> Result<Option<u16>> {
    s.need(CapKind::Dim)?;
    s.reading(DIM, dim_8b)
}

pub fn set_dim(s: &mut Session, minutes: Option<u16>) -> Result<()> {
    let Cap::Dim {
        minutes: range,
        level,
    } = *s.need(CapKind::Dim)?
    else {
        unreachable!()
    };
    if let Some(m) = minutes {
        if !range.contains(m) {
            return invalid(format!(
                "dimming must be {}..={} minutes",
                range.min, range.max
            ));
        }
    }
    s.may_write(DIM)?;
    set_dim_0b(s, minutes, range.min, level)?;
    s.kept(DIM, minutes, dim_8b)
}

/// Smart dimming of the live profile.
pub fn smart_dimming(s: &mut Session) -> Result<SmartDimming> {
    s.need(CapKind::SmartDimming)?;
    s.reading(SMART_DIM, smart_dim_93)
}

/// Sets smart dimming of the live profile. Only the three levels Synapse
/// knows are written.
pub fn set_smart_dimming(s: &mut Session, v: SmartDimming) -> Result<()> {
    s.need(CapKind::SmartDimming)?;
    if let DimLevel::Other(c) = v.level {
        return invalid(format!("unknown smart dimming level 0x{c:02x}"));
    }
    s.may_write(SMART_DIM)?;
    set_smart_dim_13(s, v)?;
    s.kept(SMART_DIM, v, smart_dim_93)
}

/// Whether the device is in its low-power mode. Read only: the device
/// enters it on its own (a key on some keyboards toggles it).
pub fn low_power_state(s: &mut Session) -> Result<bool> {
    s.need(CapKind::LowPowerState)?;
    s.reading(LOW_POWER, low_power_95)
}

/// The side plate attached to the mouse. Read only.
pub fn side_plate(s: &mut Session) -> Result<SidePlate> {
    s.need(CapKind::SidePlate)?;
    s.reading(SIDE_PLATE, side_plate_b9)
}

/// The keyboard's wrist rest. Read only.
pub fn wrist_rest(s: &mut Session) -> Result<WristRest> {
    s.need(CapKind::WristRest)?;
    s.reading(WRIST_REST, wrist_rest_b9)
}

/// `on, quarter` or `off, half`: the switch, then the level.
pub fn show_smart_dimming(v: SmartDimming) -> String {
    format!(
        "{}, {}",
        if v.enabled { "on" } else { "off" },
        v.level.name()
    )
}

/// `attached, powered`, `attached, not powered`, `attached` (power
/// unknown) or `not attached`.
pub fn show_wrist_rest(w: WristRest) -> String {
    match (w.attached, w.powered) {
        (false, _) => "not attached".into(),
        (true, Some(true)) => "attached, powered".into(),
        (true, Some(false)) => "attached, not powered".into(),
        (true, None) => "attached".into(),
    }
}

fn show_time(v: Option<u16>, unit: TimeUnit) -> String {
    match v {
        Some(v) => format!("{v} {}", unit_name(unit)),
        None => "off".into(),
    }
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    match *cap {
        Cap::Battery { .. } => out.read(s, "battery", |s| {
            battery(s).map(|b| {
                format!(
                    "{} %{}",
                    b.percent,
                    if b.charging { ", charging" } else { "" }
                )
            })
        }),
        Cap::Sleep { unit, .. } => out.read(s, "sleep", |s| sleep(s).map(|v| show_time(v, unit))),
        Cap::LowBattery { .. } => out.read(s, "low battery", |s| {
            low_battery(s).map(|p| format!("{p} %"))
        }),
        Cap::Dim { .. } => out.read(s, "dimming", |s| {
            dim(s).map(|v| show_time(v, TimeUnit::Minutes))
        }),
        Cap::SmartDimming => out.read(s, "smart dimming", |s| {
            smart_dimming(s).map(show_smart_dimming)
        }),
        Cap::LowPowerState => out.read(s, "low-power state", |s| {
            low_power_state(s).map(|on| if on { "on" } else { "off" }.to_string())
        }),
        Cap::SidePlate => out.read(s, "side plate", |s| side_plate(s).map(SidePlate::name)),
        Cap::WristRest => out.read(s, "wrist rest", |s| wrist_rest(s).map(show_wrist_rest)),
        _ => out.not_implemented(cap),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_KBD, TEST_MOUSE, TEST_MOUSE_VERIFIED};
    use crate::catalog::{DeviceInfo, Status};
    use crate::Error;

    #[test]
    fn sleep_in_minutes_little_endian() {
        // TEST_MOUSE: minutes, little-endian, no switch.
        let fake = testing::fake();
        fake.answer(0x07, 0x83, &[0x2c, 0x01]); // 300 s
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(sleep(&mut s).unwrap(), Some(5));
        fake.remember_writes(true);
        set_sleep(&mut s, Some(10)).unwrap();
        assert!(matches!(
            set_sleep(&mut s, None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_sleep(&mut s, Some(16)),
            Err(Error::InvalidArgument(_))
        ));
        assert_eq!(
            fake.sent_lines(),
            [
                "07/83 [new] n=2 0000",
                "07/03 [new] n=2 5802",
                "07/83 [new] n=2 0000",
            ]
        );
    }

    #[test]
    fn sleep_switch_and_dimming_on_the_keyboard() {
        let fake = testing::fake();
        fake.answer(0x07, 0x88, &[0, 1]);
        fake.answer(0x07, 0x83, &[0x03, 0x84]);
        fake.answer(0x07, 0x8b, &[0, 1, 0x00, 0x3c, 0x20]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(sleep(&mut s).unwrap(), Some(15));
        assert_eq!(dim(&mut s).unwrap(), Some(1));
        fake.clear_log();
        fake.remember_writes(true);
        set_sleep(&mut s, None).unwrap();
        set_dim(&mut s, None).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "07/08 [new] n=2 0000",
                "07/88 [new] n=2 0000",
                // Off: the time is the range's minimum, the level the
                // entry's.
                "07/0b [new] n=5 0000003c20",
                "07/8b [new] n=5 0000000000",
            ]
        );
    }

    #[test]
    fn low_battery_rounds_up_and_is_read_back() {
        let fake = testing::fake();
        fake.answer(0x07, 0x81, &[0x4d]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(low_battery(&mut s).unwrap(), 30);
        // The device keeps its old value: the write is not kept.
        assert!(matches!(set_low_battery(&mut s, 7), Err(Error::NotKept(_))));
        assert_eq!(
            fake.sent_lines()[1..],
            ["07/01 [new] n=1 12", "07/81 [new] n=1 00"]
        );
        // The read-back succeeded, so the setting stays readable.
        fake.remember_writes(true);
        set_low_battery(&mut s, 7).unwrap();
        assert!(matches!(
            set_low_battery(&mut s, 60),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn writes_need_a_read_first_on_untested_devices() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(
            set_low_battery(&mut s, 30),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(set_sleep(&mut s, Some(5)), Err(Error::NotRead(_))));
        assert!(fake.sent().is_empty());

        // A failed read takes a successful one back.
        fake.remember_writes(true);
        low_battery(&mut s).unwrap();
        fake.status(0x07, 0x81, 5);
        assert!(low_battery(&mut s).is_err());
        fake.clear_log();
        assert!(matches!(
            set_low_battery(&mut s, 30),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn verified_devices_write_without_reading_or_reading_back() {
        let fake = testing::fake();
        fake.answer(0x07, 0x81, &[0x4d]);
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        set_low_battery(&mut s, 7).unwrap();
        assert_eq!(fake.sent_lines(), ["07/01 [new] n=1 12"]);
    }

    #[test]
    fn read_only_refuses_writes() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        s.set_read_only(true);
        assert!(matches!(
            set_low_battery(&mut s, 7),
            Err(Error::ReadOnly(_))
        ));
        assert!(matches!(
            set_sleep(&mut s, Some(5)),
            Err(Error::ReadOnly(_))
        ));
        assert!(fake.sent().is_empty());
        assert!(low_battery(&mut s).is_ok());
    }

    /// An untested mouse with the power extras, and the same verified.
    static EXTRAS: DeviceInfo = DeviceInfo {
        caps: &[Cap::SmartDimming, Cap::LowPowerState, Cap::SidePlate],
        ..TEST_MOUSE
    };
    static EXTRAS_VERIFIED: DeviceInfo = DeviceInfo {
        status: Status::Verified,
        lock: Some("test-extras"),
        ..EXTRAS
    };
    /// An untested keyboard with a wrist rest.
    static WRIST_KBD: DeviceInfo = DeviceInfo {
        caps: &[Cap::WristRest],
        ..TEST_KBD
    };

    #[test]
    fn smart_dimming_of_the_live_profile() {
        // 07/93 [profile] -> [profile, enabled, mode],
        // 07/13 [profile, enabled, mode]; mode 0 half, 1 quarter, 2 off.
        let fake = testing::fake();
        fake.answer(0x07, 0x93, &[1, 1, 1]);
        let mut s = testing::session(&EXTRAS, &fake);
        assert_eq!(
            smart_dimming(&mut s).unwrap(),
            SmartDimming {
                enabled: true,
                level: DimLevel::Quarter
            }
        );
        fake.remember_writes(true);
        let half = SmartDimming {
            enabled: true,
            level: DimLevel::Half,
        };
        set_smart_dimming(&mut s, half).unwrap();
        let off = SmartDimming {
            enabled: false,
            level: DimLevel::Off,
        };
        set_smart_dimming(&mut s, off).unwrap();
        assert_eq!(smart_dimming(&mut s).unwrap(), off);
        assert_eq!(
            fake.sent_lines(),
            [
                "07/93 [new] n=3 010000",
                "07/13 [new] n=3 010100",
                "07/93 [new] n=3 010000",
                "07/13 [new] n=3 010002",
                "07/93 [new] n=3 010000",
                "07/93 [new] n=3 010000",
            ]
        );
        // Levels Synapse does not know are refused before any I/O.
        fake.clear_log();
        let odd = SmartDimming {
            enabled: true,
            level: DimLevel::Other(7),
        };
        assert!(matches!(
            set_smart_dimming(&mut s, odd),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        assert_eq!(show_smart_dimming(half), "on, half");
        assert_eq!(show_smart_dimming(off), "off, off");
        assert_eq!(DimLevel::from_code(9).name(), "0x09");
    }

    #[test]
    fn smart_dimming_follows_the_rules() {
        let fake = testing::fake();
        let on = SmartDimming {
            enabled: true,
            level: DimLevel::Quarter,
        };
        // Untested: no write before a read.
        let mut s = testing::session(&EXTRAS, &fake);
        assert!(matches!(
            set_smart_dimming(&mut s, on),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        // The device keeps its old value: the write is not kept.
        fake.answer(0x07, 0x93, &[1, 0, 0]);
        smart_dimming(&mut s).unwrap();
        assert!(matches!(
            set_smart_dimming(&mut s, on),
            Err(Error::NotKept(_))
        ));
        // Verified: the write alone.
        let fake = testing::fake();
        let mut s = testing::session(&EXTRAS_VERIFIED, &fake);
        set_smart_dimming(&mut s, on).unwrap();
        assert_eq!(fake.sent_lines(), ["07/13 [new] n=3 010101"]);
        s.set_read_only(true);
        assert!(matches!(
            set_smart_dimming(&mut s, on),
            Err(Error::ReadOnly(_))
        ));
        // Devices without it.
        let mut k = testing::session(&TEST_KBD, &testing::fake());
        assert!(matches!(smart_dimming(&mut k), Err(Error::Unsupported(_))));
    }

    #[test]
    fn low_power_state_is_one_byte_of_07_95() {
        // Mice and keyboards: 07/95 with n=1.
        let fake = testing::fake();
        fake.answer(0x07, 0x95, &[1]);
        let mut s = testing::session(&EXTRAS, &fake);
        assert!(low_power_state(&mut s).unwrap());
        fake.answer(0x07, 0x95, &[0]);
        assert!(!low_power_state(&mut s).unwrap());
        assert_eq!(fake.sent_lines(), ["07/95 [new] n=1 00"; 2]);
        // The three-LED dongle's 07/95 is not the low-power state.
        let mut m = testing::session(&TEST_MOUSE, &testing::fake());
        assert!(matches!(
            low_power_state(&mut m),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn side_plates() {
        // A Naga: 00/b9 -> 0 none, 1 two, 2 seven, 3 twelve, 4 six.
        let fake = testing::fake();
        let mut s = testing::session(&EXTRAS, &fake);
        for (code, plate, name) in [
            (0, SidePlate::None, "none"),
            (1, SidePlate::TwoButtons, "2 buttons"),
            (2, SidePlate::SevenButtons, "7 buttons"),
            (3, SidePlate::TwelveButtons, "12 buttons"),
            (4, SidePlate::SixButtons, "6 buttons"),
            (9, SidePlate::Other(9), "unknown (0x09)"),
        ] {
            fake.answer(0x00, 0xb9, &[code]);
            let p = side_plate(&mut s).unwrap();
            assert_eq!(p, plate);
            assert_eq!(p.name(), name);
        }
        assert_eq!(fake.sent_lines()[0], "00/b9 [new] n=1 00");
        let mut k = testing::session(&TEST_KBD, &testing::fake());
        assert!(matches!(side_plate(&mut k), Err(Error::Unsupported(_))));
    }

    #[test]
    fn wrist_rest_attached_and_powered() {
        // A keyboard: 00/b9 -> 1 attached, 00/b7 -> 1 external power.
        let fake = testing::fake();
        fake.answer(0x00, 0xb9, &[1]);
        fake.answer(0x00, 0xb7, &[1]);
        let mut s = testing::session(&WRIST_KBD, &fake);
        let w = wrist_rest(&mut s).unwrap();
        assert_eq!(
            w,
            WristRest {
                attached: true,
                powered: Some(true)
            }
        );
        assert_eq!(show_wrist_rest(w), "attached, powered");
        assert_eq!(
            fake.sent_lines(),
            ["00/b9 [new] n=1 00", "00/b7 [new] n=1 00"]
        );
        fake.answer(0x00, 0xb7, &[0]);
        assert_eq!(
            show_wrist_rest(wrist_rest(&mut s).unwrap()),
            "attached, not powered"
        );
        // A keyboard that does not answer 00/b7 only loses the power mark.
        fake.status(0x00, 0xb7, 5);
        assert_eq!(show_wrist_rest(wrist_rest(&mut s).unwrap()), "attached");
        fake.answer(0x00, 0xb9, &[0]);
        assert_eq!(show_wrist_rest(wrist_rest(&mut s).unwrap()), "not attached");
        // 00/b9 has to answer.
        fake.status(0x00, 0xb9, 5);
        assert!(wrist_rest(&mut s).is_err());
    }

    #[test]
    fn dump_reads_the_extras() {
        let fake = testing::fake();
        fake.answer(0x07, 0x93, &[1, 1, 0]);
        fake.answer(0x07, 0x95, &[0]);
        fake.answer(0x00, 0xb9, &[3]);
        let mut s = testing::session(&EXTRAS, &fake);
        let mut out = Readings::default();
        crate::cap::dump_all(&mut s, &mut out);
        let got: Vec<(String, String)> = out
            .items
            .iter()
            .map(|r| (r.name.clone(), r.value.as_ref().unwrap().clone()))
            .collect();
        let want = [
            ("smart dimming", "on, half"),
            ("low-power state", "off"),
            ("side plate", "12 buttons"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(got, want);
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    #[test]
    fn charging_status_enum() {
        let fake = testing::fake();
        fake.answer(0x07, 0x80, &[0, 0xff]);
        fake.answer(0x07, 0x84, &[0, 4]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(
            battery(&mut s).unwrap(),
            Battery {
                percent: 100,
                charging: true
            }
        );
        fake.status(0x07, 0x84, 5);
        assert!(!battery(&mut s).unwrap().charging);
        // The keyboard entry has no battery.
        let mut k = testing::session(&TEST_KBD, &testing::fake());
        assert!(matches!(battery(&mut k), Err(Error::Unsupported(_))));
    }
}
