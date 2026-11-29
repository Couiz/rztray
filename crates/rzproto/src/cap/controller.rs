//! Controllers (class 0c, 00/53): the sticks' sensitivity, dead zones and
//! circularity, the triggers, the d-pad's SOCD cleaning and diagonals,
//! vibration, the safe / standard switch and the USB mode.
//!
//! The Wolverine, Raiju and Kitsune controllers carry the 90-byte report frame
//! in feature report 4, or 10 on the Wolverine V4 and V3 Pro PC, on
//! interface 1 (2 on the Kitsune). The session's frame comes from the
//! entry, so nothing here depends on it. Which of these settings a
//! controller has is the entry's [`ControllerMask`].
//!
//! Every setting is per onboard profile. The controllers keep one
//! profile, which Synapse addresses as slot 1 ([`PROFILE`]). Sticks and
//! triggers are 1 left, 2 right ([`Side`]). Requests carry `[profile,
//! side]`; the answer repeats them and adds the value:
//!
//! | setting | read | write | value |
//! |---|---|---|---|
//! | sensitivity | 0c/82 | 0c/02 | `u8` |
//! | dead zone | 0c/85 | 0c/05 | `u16` BE, soft bumper `u16`, delta `u16`, prevent double dead zone `u8` |
//! | vibration | 0c/86 | 0c/06 | per motor (5..=8 in place of the side), 0..=100 |
//! | circularity | 0c/92 | 0c/12 | 0 standard, 1 circular |
//! | analog trigger range | 0c/93 | 0c/13 | start `u8`, end `u8` |
//! | trigger mode | 0c/95 | 0c/15 | 0 analog, 1 digital |
//! | digital trigger | 0c/96 | 0c/16 | actuation point `u8`, rapid trigger 0/1 |
//! | ignore d-pad diagonals | 0c/97 | 0c/17 | `[profile]`, then 0/1 |
//! | SOCD cleaning | 0c/9b | 0c/1b | `[profile]`, then the mode 0..=4 |
//! | safe / standard | 0c/9c | 0c/1c | `[profile]`, then 0 safe, 1 standard |
//! | USB mode | 00/d3 | 00/53 | `[mode]`: 0 HID, 1 Xbox, 2 XInput |
//!
//! The way Synapse writes them, which we follow: an analog trigger range
//! after setting the trigger mode to analog, a digital trigger after
//! setting it to digital; circularity on both sticks at once; the dead
//! zone with the soft bumper and delta threshold 0; vibration as one
//! percentage written to all four motors (5 right high, 6 left high, 7
//! right low, 8 left low). The command carries a percentage per motor,
//! so we take any 0..=100 ([`MAX_VIBRATION`]) and show what each motor
//! reports.
//!
//! The value ranges are not in Synapse's device code (its UI passes them
//! through). Its defaults are a dead zone of 7, a sensitivity of 50 and a
//! trigger range of 0..100, so every value here is refused above 100.
//!
//! Every controller is untested: a write needs a successful read first and
//! is read back afterwards (docs/protocol.md, section 5), except the USB mode,
//! after which the controller enumerates again under another PID.
//!
//! The stick and trigger calibration (0c/99) is read only: writing it
//! without the hardware to check the result could leave a controller
//! unusable.
//!
//! Layouts: docs/protocol.md section 3.18. [`SettingKey`] selector: the setting
//! ([`Setting`]) times 256, plus the side or 0.

use std::fmt;

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, ControllerMask};
use crate::session::{Session, Unreadable};
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const SENSITIVITY_SET: Command = Command::new(0x0c, 0x02, 3);
    pub const SENSITIVITY_GET: Command = Command::new(0x0c, 0x82, 3);
    pub const DEADZONE_SET: Command = Command::new(0x0c, 0x05, 9);
    pub const DEADZONE_GET: Command = Command::new(0x0c, 0x85, 9);
    pub const VIBRATION_SET: Command = Command::new(0x0c, 0x06, 3);
    pub const VIBRATION_GET: Command = Command::new(0x0c, 0x86, 3);
    pub const CIRCULARITY_SET: Command = Command::new(0x0c, 0x12, 3);
    pub const CIRCULARITY_GET: Command = Command::new(0x0c, 0x92, 3);
    pub const RANGE_SET: Command = Command::new(0x0c, 0x13, 4);
    pub const RANGE_GET: Command = Command::new(0x0c, 0x93, 4);
    pub const TRIGGER_MODE_SET: Command = Command::new(0x0c, 0x15, 3);
    pub const TRIGGER_MODE_GET: Command = Command::new(0x0c, 0x95, 3);
    pub const DIGITAL_SET: Command = Command::new(0x0c, 0x16, 4);
    pub const DIGITAL_GET: Command = Command::new(0x0c, 0x96, 4);
    pub const DIAGONALS_SET: Command = Command::new(0x0c, 0x17, 2);
    pub const DIAGONALS_GET: Command = Command::new(0x0c, 0x97, 2);
    pub const CALIBRATION_GET: Command = Command::new(0x0c, 0x99, 51);
    pub const SOCD_SET: Command = Command::new(0x0c, 0x1b, 2);
    pub const SOCD_GET: Command = Command::new(0x0c, 0x9b, 2);
    pub const SAFE_SET: Command = Command::new(0x0c, 0x1c, 2);
    pub const SAFE_GET: Command = Command::new(0x0c, 0x9c, 2);
    pub const USB_MODE_SET: Command = Command::new(0x00, 0x53, 1);
    pub const USB_MODE_GET: Command = Command::new(0x00, 0xd3, 1);
}

/// The onboard profile slot the settings are read from and written to.
pub const PROFILE: u8 = 1;

/// The highest value of a sensitivity, dead zone, trigger range or
/// actuation point we send.
pub const MAX_VALUE: u8 = 100;

/// The strongest vibration we send: the command's value is a percentage
/// of full strength, so 0 (off) ..= 100 is all it can express.
pub const MAX_VIBRATION: u8 = 100;

/// The vibration motors: right high, left high, right low, left low.
pub const MOTORS: [u8; 4] = [5, 6, 7, 8];

/// A stick or a trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left = 1,
    Right = 2,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Left, Side::Right];

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }

    pub fn from_name(name: &str) -> Option<Side> {
        match name {
            "left" | "l" => Some(Side::Left),
            "right" | "r" => Some(Side::Right),
            _ => None,
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The settings, for their [`SettingKey`]s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Sensitivity = 1,
    Deadzone = 2,
    Circularity = 3,
    Trigger = 4,
    Diagonals = 5,
    Socd = 6,
    Vibration = 7,
    SafeMode = 8,
    UsbMode = 9,
}

/// The key of `setting` on `side` (0 for settings without one).
pub fn key(setting: Setting, side: u8) -> SettingKey {
    SettingKey::new(CapKind::Controller, (setting as u32) << 8 | side as u32)
}

/// The entry's [`Cap::Controller`] parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub features: ControllerMask,
}

impl Params {
    pub fn of(cap: &Cap) -> Option<Params> {
        match *cap {
            Cap::Controller { features } => Some(Params { features }),
            _ => None,
        }
    }

    pub fn has(&self, f: ControllerMask) -> bool {
        self.features.contains(f)
    }
}

pub fn params(s: &Session) -> Result<Params> {
    Ok(Params::of(s.need(CapKind::Controller)?).expect("a controller capability"))
}

/// The entry's parameters, when it has the feature `f`.
fn need(s: &Session, f: ControllerMask, what: &str) -> Result<Params> {
    let p = params(s)?;
    if !p.has(f) {
        return Err(Error::Unsupported(format!(
            "{} has no {what} setting",
            s.info().name
        )));
    }
    Ok(p)
}

fn check_value(v: u8, what: &str) -> Result<()> {
    if v > MAX_VALUE {
        return invalid(format!("{what} must be 0..{MAX_VALUE}"));
    }
    Ok(())
}

// ---- sticks ------------------------------------------------------------------------

/// `0c/82 [profile, stick]`: `[profile, stick, sensitivity]`.
fn sensitivity_82(s: &mut Session, side: Side) -> Result<u8> {
    let d = s.query(cmd::SENSITIVITY_GET, &[PROFILE, side as u8], 3)?;
    Ok(d[2])
}

/// The sensitivity of a stick.
pub fn sensitivity(s: &mut Session, side: Side) -> Result<u8> {
    need(s, ControllerMask::SENSITIVITY, "stick sensitivity")?;
    s.reading(key(Setting::Sensitivity, side as u8), |s| {
        sensitivity_82(s, side)
    })
}

/// Sets the sensitivity of a stick, 0..=[`MAX_VALUE`].
pub fn set_sensitivity(s: &mut Session, side: Side, value: u8) -> Result<()> {
    need(s, ControllerMask::SENSITIVITY, "stick sensitivity")?;
    check_value(value, "stick sensitivity")?;
    let k = key(Setting::Sensitivity, side as u8);
    s.may_write(k)?;
    s.command(cmd::SENSITIVITY_SET, &[PROFILE, side as u8, value])?;
    s.kept(k, value, |s| sensitivity_82(s, side))
}

/// A stick's dead zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deadzone {
    pub value: u16,
    /// Synapse's "prevent double dead zone" (on by default).
    pub prevent_double: bool,
    /// Read only: Synapse writes 0.
    pub soft_bumper: u16,
    /// Read only: Synapse writes 0.
    pub delta: u16,
}

impl fmt::Display for Deadzone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.value)?;
        if !self.prevent_double {
            f.write_str(", double dead zone allowed")?;
        }
        if self.soft_bumper != 0 || self.delta != 0 {
            write!(
                f,
                " (soft bumper {}, delta {})",
                self.soft_bumper, self.delta
            )?;
        }
        Ok(())
    }
}

/// `0c/85 [profile, stick]`.
fn deadzone_85(s: &mut Session, side: Side) -> Result<Deadzone> {
    let d = s.query(cmd::DEADZONE_GET, &[PROFILE, side as u8], 9)?;
    Ok(Deadzone {
        value: u16::from_be_bytes([d[2], d[3]]),
        soft_bumper: u16::from_be_bytes([d[4], d[5]]),
        delta: u16::from_be_bytes([d[6], d[7]]),
        prevent_double: d[8] != 0,
    })
}

/// The dead zone of a stick.
pub fn deadzone(s: &mut Session, side: Side) -> Result<Deadzone> {
    need(s, ControllerMask::DEADZONE, "dead zone")?;
    s.reading(key(Setting::Deadzone, side as u8), |s| deadzone_85(s, side))
}

/// Sets the dead zone of a stick, 0..=[`MAX_VALUE`], with the soft bumper
/// and delta threshold 0 as Synapse writes them.
pub fn set_deadzone(s: &mut Session, side: Side, value: u16, prevent_double: bool) -> Result<()> {
    need(s, ControllerMask::DEADZONE, "dead zone")?;
    if value > MAX_VALUE as u16 {
        return invalid(format!("dead zone must be 0..{MAX_VALUE}"));
    }
    let k = key(Setting::Deadzone, side as u8);
    s.may_write(k)?;
    let [hi, lo] = value.to_be_bytes();
    // Soft bumper and delta threshold (u16 each): 0.
    let args = [
        PROFILE,
        side as u8,
        hi,
        lo,
        0,
        0,
        0,
        0,
        prevent_double as u8,
    ];
    s.command(cmd::DEADZONE_SET, &args)?;
    s.kept(k, (value, prevent_double), |s| {
        deadzone_85(s, side).map(|d| (d.value, d.prevent_double))
    })
}

/// `0c/92 [profile, stick]`: 1 circular, 0 standard.
fn circularity_92(s: &mut Session, side: Side) -> Result<bool> {
    let d = s.query(cmd::CIRCULARITY_GET, &[PROFILE, side as u8], 3)?;
    Ok(d[2] != 0)
}

/// Whether a stick's range is circular (else standard, square).
pub fn circular(s: &mut Session, side: Side) -> Result<bool> {
    need(s, ControllerMask::CIRCULARITY, "stick circularity")?;
    s.reading(key(Setting::Circularity, side as u8), |s| {
        circularity_92(s, side)
    })
}

/// Sets both sticks circular or standard, left then right, as Synapse
/// does. Both must have been read on an untested entry.
pub fn set_circular(s: &mut Session, on: bool) -> Result<()> {
    need(s, ControllerMask::CIRCULARITY, "stick circularity")?;
    for side in Side::BOTH {
        s.may_write(key(Setting::Circularity, side as u8))?;
    }
    for side in Side::BOTH {
        s.command(cmd::CIRCULARITY_SET, &[PROFILE, side as u8, on as u8])?;
    }
    for side in Side::BOTH {
        s.kept(key(Setting::Circularity, side as u8), on, |s| {
            circularity_92(s, side)
        })?;
    }
    Ok(())
}

/// The calibration block of a stick or trigger (0c/99), read only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Calibrated {
    LeftStick = 1,
    RightStick = 2,
    LeftTrigger = 4,
    RightTrigger = 8,
}

impl Calibrated {
    pub const ALL: [Calibrated; 4] = [
        Calibrated::LeftStick,
        Calibrated::RightStick,
        Calibrated::LeftTrigger,
        Calibrated::RightTrigger,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Calibrated::LeftStick => "left stick",
            Calibrated::RightStick => "right stick",
            Calibrated::LeftTrigger => "left trigger",
            Calibrated::RightTrigger => "right trigger",
        }
    }

    /// Where its values are in the 16 of the answer, and their names.
    fn fields(self) -> (usize, &'static [&'static str]) {
        const STICK: &[&str] = &["x mid", "x min", "x max", "y mid", "y min", "y max"];
        const TRIGGER: &[&str] = &["min", "max"];
        match self {
            Calibrated::LeftStick => (0, STICK),
            Calibrated::RightStick => (6, STICK),
            Calibrated::LeftTrigger => (12, TRIGGER),
            Calibrated::RightTrigger => (14, TRIGGER),
        }
    }

    fn feature(self) -> ControllerMask {
        match self {
            Calibrated::LeftStick | Calibrated::RightStick => ControllerMask::DEADZONE,
            _ => ControllerMask::TRIGGERS,
        }
    }
}

/// A calibration block: the named values of one stick or trigger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Calibration {
    pub part: Calibrated,
    pub values: Vec<(&'static str, u16)>,
}

impl fmt::Display for Calibration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v: Vec<String> = self
            .values
            .iter()
            .map(|(n, v)| format!("{n} {v}"))
            .collect();
        f.write_str(&v.join(", "))
    }
}

/// The calibration of a stick or trigger: `0c/99 [selector, 0...]`,
/// answered with the selector and 16 `u16` values, of which the selected
/// part's are filled. Sticks need an entry with dead zones, triggers one
/// with trigger settings: both mean the controller has them.
pub fn calibration(s: &mut Session, part: Calibrated) -> Result<Calibration> {
    need(s, part.feature(), part.name())?;
    let d = s.query(cmd::CALIBRATION_GET, &[part as u8], 33)?;
    let (at, names) = part.fields();
    let values = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let o = 1 + 2 * (at + i);
            (*n, u16::from_be_bytes([d[o], d[o + 1]]))
        })
        .collect();
    Ok(Calibration { part, values })
}

// ---- triggers ----------------------------------------------------------------------

/// What a trigger does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// The analog range between `start` and `end`.
    Analog { start: u8, end: u8 },
    /// A button pressed at `actuation`, released and pressed again on any
    /// movement with rapid trigger.
    Digital { actuation: u8, rapid: bool },
}

impl fmt::Display for Trigger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Trigger::Analog { start, end } => write!(f, "analog {start}..{end}"),
            Trigger::Digital { actuation, rapid } => {
                write!(f, "digital at {actuation}")?;
                if rapid {
                    f.write_str(", rapid trigger")?;
                }
                Ok(())
            }
        }
    }
}

/// `0c/95`, then `0c/93` or `0c/96` as the mode says.
fn trigger_95(s: &mut Session, side: Side) -> Result<Trigger> {
    let args = [PROFILE, side as u8];
    let d = s.query(cmd::TRIGGER_MODE_GET, &args, 3)?;
    match d[2] {
        0 => {
            let r = s.query(cmd::RANGE_GET, &args, 4)?;
            Ok(Trigger::Analog {
                start: r[2],
                end: r[3],
            })
        }
        1 => {
            let r = s.query(cmd::DIGITAL_GET, &args, 4)?;
            Ok(Trigger::Digital {
                actuation: r[2],
                rapid: r[3] != 0,
            })
        }
        _ => Err(Error::Unexpected {
            cmd: cmd::TRIGGER_MODE_GET,
            data: d,
        }),
    }
}

/// What a trigger does: its mode, and the range or actuation point of
/// that mode.
pub fn trigger(s: &mut Session, side: Side) -> Result<Trigger> {
    need(s, ControllerMask::TRIGGERS, "trigger")?;
    s.reading(key(Setting::Trigger, side as u8), |s| trigger_95(s, side))
}

/// Sets a trigger: the mode, then its range or actuation point.
pub fn set_trigger(s: &mut Session, side: Side, t: Trigger) -> Result<()> {
    need(s, ControllerMask::TRIGGERS, "trigger")?;
    match t {
        Trigger::Analog { start, end } => {
            check_value(start, "trigger start")?;
            check_value(end, "trigger end")?;
            if start >= end {
                return invalid("the trigger range must start below its end");
            }
        }
        Trigger::Digital { actuation, .. } => check_value(actuation, "actuation point")?,
    }
    let k = key(Setting::Trigger, side as u8);
    s.may_write(k)?;
    let sd = side as u8;
    match t {
        Trigger::Analog { start, end } => {
            s.command(cmd::TRIGGER_MODE_SET, &[PROFILE, sd, 0])?;
            s.command(cmd::RANGE_SET, &[PROFILE, sd, start, end])?;
        }
        Trigger::Digital { actuation, rapid } => {
            s.command(cmd::TRIGGER_MODE_SET, &[PROFILE, sd, 1])?;
            s.command(cmd::DIGITAL_SET, &[PROFILE, sd, actuation, rapid as u8])?;
        }
    }
    s.kept(k, t, |s| trigger_95(s, side))
}

// ---- d-pad -------------------------------------------------------------------------

/// `0c/97 [profile]`: `[profile, ignore]`.
fn diagonals_97(s: &mut Session) -> Result<bool> {
    let d = s.query(cmd::DIAGONALS_GET, &[PROFILE], 2)?;
    Ok(d[1] != 0)
}

/// Whether the d-pad ignores its diagonals.
pub fn ignore_diagonals(s: &mut Session) -> Result<bool> {
    need(s, ControllerMask::DPAD, "d-pad diagonals")?;
    s.reading(key(Setting::Diagonals, 0), diagonals_97)
}

pub fn set_ignore_diagonals(s: &mut Session, on: bool) -> Result<()> {
    need(s, ControllerMask::DPAD, "d-pad diagonals")?;
    let k = key(Setting::Diagonals, 0);
    s.may_write(k)?;
    s.command(cmd::DIAGONALS_SET, &[PROFILE, on as u8])?;
    s.kept(k, on, diagonals_97)
}

/// What the d-pad does when two opposite directions are pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Socd {
    /// Neither direction.
    Neutral = 0,
    /// The last pressed wins.
    Last = 1,
    /// The first pressed wins.
    First = 2,
    /// No cleaning: both are reported.
    Off = 3,
    /// Up wins over down; left and right cancel.
    AbsoluteUp = 4,
}

impl Socd {
    pub const ALL: [Socd; 5] = [
        Socd::Neutral,
        Socd::Last,
        Socd::First,
        Socd::Off,
        Socd::AbsoluteUp,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Socd::Neutral => "neutral",
            Socd::Last => "last",
            Socd::First => "first",
            Socd::Off => "off",
            Socd::AbsoluteUp => "up",
        }
    }

    pub fn from_name(name: &str) -> Option<Socd> {
        Socd::ALL.into_iter().find(|m| m.name() == name)
    }

    pub fn from_code(code: u8) -> Option<Socd> {
        Socd::ALL.into_iter().find(|m| *m as u8 == code)
    }
}

impl fmt::Display for Socd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// `0c/9b [profile]`: `[profile, mode]`.
fn socd_9b(s: &mut Session) -> Result<Socd> {
    let d = s.query(cmd::SOCD_GET, &[PROFILE], 2)?;
    Socd::from_code(d[1]).ok_or(Error::Unexpected {
        cmd: cmd::SOCD_GET,
        data: d,
    })
}

/// The d-pad's SOCD cleaning.
pub fn socd(s: &mut Session) -> Result<Socd> {
    need(s, ControllerMask::SOCD, "SOCD")?;
    s.reading(key(Setting::Socd, 0), socd_9b)
}

pub fn set_socd(s: &mut Session, mode: Socd) -> Result<()> {
    need(s, ControllerMask::SOCD, "SOCD")?;
    let k = key(Setting::Socd, 0);
    s.may_write(k)?;
    s.command(cmd::SOCD_SET, &[PROFILE, mode as u8])?;
    s.kept(k, mode, socd_9b)
}

// ---- vibration ---------------------------------------------------------------------

/// The strength of the four motors ([`MOTORS`]), in percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vibration(pub [u8; 4]);

impl Vibration {
    /// All motors at `percent`; `None` above [`MAX_VIBRATION`].
    pub fn all(percent: u8) -> Option<Vibration> {
        (percent <= MAX_VIBRATION).then_some(Vibration([percent; 4]))
    }

    /// The percentage, when every motor reports the same one.
    pub fn uniform(&self) -> Option<u8> {
        let p = self.0[0];
        self.0.iter().all(|&m| m == p).then_some(p)
    }

    /// The strongest motor's percentage.
    pub fn max(&self) -> u8 {
        self.0.into_iter().max().unwrap_or(0)
    }
}

impl fmt::Display for Vibration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.uniform() {
            Some(0) => f.write_str("off"),
            Some(p) => write!(f, "{p} %"),
            None => {
                let m: Vec<String> = self.0.iter().map(|p| p.to_string()).collect();
                write!(f, "motors {} %", m.join("/"))
            }
        }
    }
}

/// `0c/86 [profile, motor]` for each motor: `[profile, motor, percent]`.
fn vibration_86(s: &mut Session) -> Result<Vibration> {
    let mut v = [0; 4];
    for (i, m) in MOTORS.into_iter().enumerate() {
        v[i] = s.query(cmd::VIBRATION_GET, &[PROFILE, m], 3)?[2];
    }
    Ok(Vibration(v))
}

/// The vibration strength of the four motors.
pub fn vibration(s: &mut Session) -> Result<Vibration> {
    need(s, ControllerMask::VIBRATION, "vibration")?;
    s.reading(key(Setting::Vibration, 0), vibration_86)
}

/// Sets the vibration to `percent` (0 off ..= [`MAX_VIBRATION`]) on all
/// four motors.
pub fn set_vibration(s: &mut Session, percent: u8) -> Result<()> {
    need(s, ControllerMask::VIBRATION, "vibration")?;
    let Some(v) = Vibration::all(percent) else {
        return invalid(format!("vibration must be 0..{MAX_VIBRATION} %"));
    };
    let k = key(Setting::Vibration, 0);
    s.may_write(k)?;
    for (m, p) in MOTORS.into_iter().zip(v.0) {
        s.command(cmd::VIBRATION_SET, &[PROFILE, m, p])?;
    }
    s.kept(k, v, vibration_86)
}

// ---- modes -------------------------------------------------------------------------

/// `0c/9c [profile]`: `[profile, mode]`, 0 safe, 1 standard.
fn safe_9c(s: &mut Session) -> Result<bool> {
    let d = s.query(cmd::SAFE_GET, &[PROFILE], 2)?;
    Ok(d[1] == 0)
}

/// Whether the controller is in its safe mode (else standard).
pub fn safe_mode(s: &mut Session) -> Result<bool> {
    need(s, ControllerMask::MODE_SWITCH, "safe mode")?;
    s.reading(key(Setting::SafeMode, 0), safe_9c)
}

pub fn set_safe_mode(s: &mut Session, safe: bool) -> Result<()> {
    need(s, ControllerMask::MODE_SWITCH, "safe mode")?;
    let k = key(Setting::SafeMode, 0);
    s.may_write(k)?;
    s.command(cmd::SAFE_SET, &[PROFILE, !safe as u8])?;
    s.kept(k, safe, safe_9c)
}

/// How the controller enumerates on USB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbMode {
    /// A HID gamepad: the PC mode Synapse configures.
    Hid = 0,
    Xbox = 1,
    XInput = 2,
}

impl UsbMode {
    pub const ALL: [UsbMode; 3] = [UsbMode::Hid, UsbMode::Xbox, UsbMode::XInput];

    pub fn name(self) -> &'static str {
        match self {
            UsbMode::Hid => "hid",
            UsbMode::Xbox => "xbox",
            UsbMode::XInput => "xinput",
        }
    }

    pub fn from_name(name: &str) -> Option<UsbMode> {
        UsbMode::ALL.into_iter().find(|m| m.name() == name)
    }

    pub fn from_code(code: u8) -> Option<UsbMode> {
        UsbMode::ALL.into_iter().find(|m| *m as u8 == code)
    }
}

impl fmt::Display for UsbMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// `00/d3`: `[mode]`.
fn usb_mode_d3(s: &mut Session) -> Result<UsbMode> {
    let d = s.query(cmd::USB_MODE_GET, &[], 1)?;
    UsbMode::from_code(d[0]).ok_or(Error::Unexpected {
        cmd: cmd::USB_MODE_GET,
        data: d,
    })
}

/// How the controller enumerates.
pub fn usb_mode(s: &mut Session) -> Result<UsbMode> {
    need(s, ControllerMask::USB_MODE, "USB mode")?;
    s.reading(key(Setting::UsbMode, 0), usb_mode_d3)
}

/// Switches how the controller enumerates (`00/53 [mode]`). It then
/// leaves the bus and comes back under another PID, so the setting is not
/// read back ([`Unreadable::UsbMode`]); in Xbox and XInput mode the
/// catalog has no channel to it.
pub fn set_usb_mode(s: &mut Session, mode: UsbMode) -> Result<()> {
    need(s, ControllerMask::USB_MODE, "USB mode")?;
    s.may_write_unreadable(Unreadable::UsbMode, Some(key(Setting::UsbMode, 0)))?;
    s.command(cmd::USB_MODE_SET, &[mode as u8]).map(drop)
}

// ---- dump --------------------------------------------------------------------------

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// `circular` or `standard`.
pub fn circularity_name(circular: bool) -> &'static str {
    if circular {
        "circular"
    } else {
        "standard"
    }
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Some(p) = Params::of(cap) else {
        return out.not_implemented(cap);
    };
    if p.has(ControllerMask::SENSITIVITY) {
        for side in Side::BOTH {
            out.read(s, format!("{side} stick sensitivity"), |s| {
                sensitivity(s, side).map(|v| v.to_string())
            });
        }
    }
    if p.has(ControllerMask::DEADZONE) {
        for side in Side::BOTH {
            out.read(s, format!("{side} stick dead zone"), |s| {
                deadzone(s, side).map(|d| d.to_string())
            });
        }
    }
    if p.has(ControllerMask::CIRCULARITY) {
        for side in Side::BOTH {
            out.read(s, format!("{side} stick circularity"), |s| {
                circular(s, side).map(|c| circularity_name(c).into())
            });
        }
    }
    if p.has(ControllerMask::TRIGGERS) {
        for side in Side::BOTH {
            out.read(s, format!("{side} trigger"), |s| {
                trigger(s, side).map(|t| t.to_string())
            });
        }
    }
    if p.has(ControllerMask::DPAD) {
        out.read(s, "ignore d-pad diagonals", |s| {
            ignore_diagonals(s).map(|on| on_off(on).into())
        });
    }
    if p.has(ControllerMask::SOCD) {
        out.read(s, "SOCD", |s| socd(s).map(|m| m.to_string()));
    }
    if p.has(ControllerMask::VIBRATION) {
        out.read(s, "vibration", |s| vibration(s).map(|v| v.to_string()));
    }
    if p.has(ControllerMask::MODE_SWITCH) {
        out.read(s, "safe mode", |s| safe_mode(s).map(|on| on_off(on).into()));
    }
    if p.has(ControllerMask::USB_MODE) {
        out.read(s, "USB mode", |s| usb_mode(s).map(|m| m.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, FAST, TEST_MOUSE};
    use crate::catalog::*;
    use crate::io::fake::FakeDevice;
    use crate::io::{Collection, FeatureIo, Found};

    const FRAME_10: P25Frame = P25Frame {
        report_id: 10,
        ..P25Frame::STANDARD
    };

    /// An untested controller with every feature, on report id 10.
    static TEST_PAD: DeviceInfo = DeviceInfo {
        pid: 0xfff2,
        name: "Test Controller",
        product: 0xfff2,
        category: Category::Controller,
        link: Link::Wired,
        status: Status::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(1),
            channel: HidChannel::P25 {
                frame: FRAME_10,
                tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                timing: FAST,
            },
            aux: None,
        },
        caps: &[Cap::Controller {
            features: ControllerMask(0x1ff),
        }],
        lock: None,
    };

    /// The same controller with only SOCD and the mode switch (a Kitsune).
    static TEST_ARCADE: DeviceInfo = DeviceInfo {
        pid: 0xfff3,
        caps: &[Cap::Controller {
            features: ControllerMask::SOCD.with(ControllerMask::MODE_SWITCH),
        }],
        ..TEST_PAD
    };

    fn pad() -> (FakeDevice, Session) {
        pad_of(&TEST_PAD)
    }

    fn pad_of(info: &'static DeviceInfo) -> (FakeDevice, Session) {
        let fake = FakeDevice::new(FRAME_10);
        let s = Session::with_io(info, Link::Wired, Box::new(fake.clone())).unwrap();
        (fake, s)
    }

    #[test]
    fn requests_go_out_in_report_10() {
        let (fake, mut s) = pad();
        fake.answer(0x0c, 0x82, &[1, 1, 50]);
        assert_eq!(sensitivity(&mut s, Side::Left).unwrap(), 50);
        let f = fake.frames();
        assert_eq!(f.len(), 2);
        assert!(f.iter().all(|f| f.bytes.len() == 91 && f.bytes[0] == 10));
        // [status, tid, 0, 0, 0, size, class, id, profile, stick]
        assert_eq!(&f[0].bytes[1..11], &[0, 0, 0, 0, 0, 3, 0x0c, 0x82, 1, 1]);
        // XOR of report bytes 2..88, at 88.
        assert_eq!(f[0].bytes[89], 3 ^ 0x0c ^ 0x82 ^ 1 ^ 1);
    }

    /// A device with an input-only collection on MI_00 and the
    /// configuration collection on `mi`.
    fn found(info: &'static DeviceInfo, mi: u8) -> Found {
        let col = |mi: u8, feature_len| Collection {
            path: format!("mi{mi}"),
            mi: Some(mi),
            col: None,
            usage_page: 1,
            usage: 5,
            input_len: 16,
            output_len: 0,
            feature_len,
        };
        Found {
            info: Some(info),
            pid: info.pid,
            link: info.link,
            container: Some(Guid(9)),
            collections: vec![col(0, 0), col(mi, 91)],
            shared: None,
        }
    }

    #[test]
    fn catalog_controllers_open_with_their_report_id_and_interface() {
        for (pid, rid, mi) in [(0x0a74, 10, 1), (0x1025, 4, 1), (0x1013, 4, 2)] {
            let info = by_pid(pid).unwrap();
            let Some((frame, _, _)) = info.p25() else {
                panic!("{pid:04x} talks the 90-byte report");
            };
            assert_eq!(
                (frame.report_id, frame.len, info.iface()),
                (rid, 90, Some(mi))
            );
            let fake = FakeDevice::new(frame);
            fake.answer(0x0c, 0x9b, &[1, 2]);
            let mut opened = vec![];
            let mut s = Session::open_with(&found(info, mi), info, &mut |c| {
                opened.push(c.path.clone());
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })
            .unwrap();
            assert_eq!(opened, [format!("mi{mi}")]);
            assert_eq!(socd(&mut s).unwrap(), Socd::First, "{pid:04x}");
            let f = fake.frames();
            assert!(
                f.iter().all(|f| f.bytes.len() == 91 && f.bytes[0] == rid),
                "{pid:04x}"
            );
        }
    }

    #[test]
    fn every_catalog_controller_has_a_p25_channel_in_report_4_or_10() {
        for d in crate::catalog::all() {
            if !d.caps.iter().any(|c| Params::of(c).is_some()) {
                continue;
            }
            let (frame, _, _) = d.p25().expect("a 90-byte report channel");
            assert!(matches!(frame.report_id, 4 | 10), "{}", d.name);
            assert_eq!(frame.buf_len(), 91, "{}", d.name);
            assert_eq!(d.category, Category::Controller, "{}", d.name);
        }
        // The V4's USB mode; circularity wherever the sticks are.
        let v4 = by_pid(0x0a74).unwrap();
        let p = v4.caps.iter().find_map(Params::of).unwrap();
        assert!(p.has(ControllerMask::USB_MODE.with(ControllerMask::CIRCULARITY)));
    }

    #[test]
    fn sensitivity_after_a_read_within_range() {
        let (fake, mut s) = pad();
        assert!(matches!(
            set_sensitivity(&mut s, Side::Right, 40),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        fake.answer(0x0c, 0x82, &[1, 2, 50]);
        sensitivity(&mut s, Side::Right).unwrap();
        // Reading the right stick does not allow writing the left one.
        assert!(matches!(
            set_sensitivity(&mut s, Side::Left, 40),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_sensitivity(&mut s, Side::Right, 101),
            Err(Error::InvalidArgument(_))
        ));
        fake.clear_log();
        fake.remember_writes(true);
        set_sensitivity(&mut s, Side::Right, 40).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["0c/02 [new] n=3 010228", "0c/82 [new] n=3 010200"]
        );
    }

    #[test]
    fn deadzone_reads_every_field_and_writes_synapses_zeros() {
        let (fake, mut s) = pad();
        fake.answer(0x0c, 0x85, &[1, 1, 0, 7, 0, 2, 0, 3, 1]);
        let d = deadzone(&mut s, Side::Left).unwrap();
        assert_eq!(
            d,
            Deadzone {
                value: 7,
                prevent_double: true,
                soft_bumper: 2,
                delta: 3
            }
        );
        assert_eq!(d.to_string(), "7 (soft bumper 2, delta 3)");
        fake.clear_log();
        fake.remember_writes(true);
        set_deadzone(&mut s, Side::Left, 12, false).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0c/05 [new] n=9 0101000c0000000000",
                "0c/85 [new] n=9 010100000000000000"
            ]
        );
        assert!(matches!(
            set_deadzone(&mut s, Side::Left, 101, true),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn circularity_is_set_on_both_sticks() {
        let (fake, mut s) = pad();
        fake.answer(0x0c, 0x92, &[1, 1, 0]);
        assert!(!circular(&mut s, Side::Left).unwrap());
        // The right stick was not read yet.
        assert!(matches!(set_circular(&mut s, true), Err(Error::NotRead(_))));
        circular(&mut s, Side::Right).unwrap();
        fake.clear_log();
        fake.answer(0x0c, 0x92, &[1, 0, 1]);
        set_circular(&mut s, true).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0c/12 [new] n=3 010101",
                "0c/12 [new] n=3 010201",
                "0c/92 [new] n=3 010100",
                "0c/92 [new] n=3 010200"
            ]
        );
    }

    #[test]
    fn triggers_set_the_mode_first() {
        let (fake, mut s) = pad();
        fake.answer(0x0c, 0x95, &[1, 2, 0]);
        fake.answer(0x0c, 0x93, &[1, 2, 0, 100]);
        assert_eq!(
            trigger(&mut s, Side::Right).unwrap(),
            Trigger::Analog { start: 0, end: 100 }
        );
        assert_eq!(
            fake.sent_lines(),
            ["0c/95 [new] n=3 010200", "0c/93 [new] n=4 01020000"]
        );
        fake.clear_log();
        let digital = Trigger::Digital {
            actuation: 30,
            rapid: true,
        };
        fake.answer(0x0c, 0x95, &[1, 2, 1]);
        fake.answer(0x0c, 0x96, &[1, 2, 30, 1]);
        set_trigger(&mut s, Side::Right, digital).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0c/15 [new] n=3 010201",
                "0c/16 [new] n=4 01021e01",
                "0c/95 [new] n=3 010200",
                "0c/96 [new] n=4 01020000"
            ]
        );
        assert_eq!(digital.to_string(), "digital at 30, rapid trigger");
        fake.clear_log();
        let analog = Trigger::Analog { start: 10, end: 90 };
        fake.answer(0x0c, 0x95, &[1, 2, 0]);
        fake.answer(0x0c, 0x93, &[1, 2, 10, 90]);
        set_trigger(&mut s, Side::Right, analog).unwrap();
        assert_eq!(
            fake.sent_lines()[..2],
            ["0c/15 [new] n=3 010200", "0c/13 [new] n=4 01020a5a"]
        );
        for bad in [
            Trigger::Analog { start: 50, end: 50 },
            Trigger::Analog { start: 0, end: 101 },
            Trigger::Digital {
                actuation: 101,
                rapid: false,
            },
        ] {
            assert!(matches!(
                set_trigger(&mut s, Side::Right, bad),
                Err(Error::InvalidArgument(_))
            ));
        }
        // A mode we do not know.
        fake.answer(0x0c, 0x95, &[1, 2, 7]);
        assert!(matches!(
            trigger(&mut s, Side::Right),
            Err(Error::Unexpected { .. })
        ));
    }

    #[test]
    fn dpad_socd_and_safe_mode() {
        let (fake, mut s) = pad();
        fake.remember_writes(true);
        fake.answer(0x0c, 0x97, &[1, 0]);
        fake.answer(0x0c, 0x9b, &[1, 0]);
        fake.answer(0x0c, 0x9c, &[1, 1]);
        assert!(!ignore_diagonals(&mut s).unwrap());
        assert_eq!(socd(&mut s).unwrap(), Socd::Neutral);
        assert!(!safe_mode(&mut s).unwrap());
        set_ignore_diagonals(&mut s, true).unwrap();
        set_socd(&mut s, Socd::AbsoluteUp).unwrap();
        set_safe_mode(&mut s, true).unwrap();
        assert_eq!(
            fake.sent_lines()[3..],
            [
                "0c/17 [new] n=2 0101",
                "0c/97 [new] n=2 0100",
                "0c/1b [new] n=2 0104",
                "0c/9b [new] n=2 0100",
                "0c/1c [new] n=2 0100",
                "0c/9c [new] n=2 0100"
            ]
        );
        fake.answer(0x0c, 0x9b, &[1, 9]);
        assert!(matches!(socd(&mut s), Err(Error::Unexpected { .. })));
        for m in Socd::ALL {
            assert_eq!(Socd::from_name(m.name()), Some(m));
        }
    }

    #[test]
    fn vibration_percent_goes_to_all_four_motors() {
        let (fake, mut s) = pad();
        fake.answer(0x0c, 0x86, &[1, 5, 50]);
        let v = vibration(&mut s).unwrap();
        assert_eq!(v, Vibration([50; 4]));
        assert_eq!(v.to_string(), "50 %");
        assert_eq!(
            fake.sent_lines(),
            [
                "0c/86 [new] n=3 010500",
                "0c/86 [new] n=3 010600",
                "0c/86 [new] n=3 010700",
                "0c/86 [new] n=3 010800"
            ]
        );
        fake.clear_log();
        // Any percentage, not only the ones a slider of steps would pick.
        fake.answer(0x0c, 0x86, &[1, 5, 42]);
        set_vibration(&mut s, 42).unwrap();
        assert_eq!(
            fake.sent_lines()[..4],
            [
                "0c/06 [new] n=3 01052a",
                "0c/06 [new] n=3 01062a",
                "0c/06 [new] n=3 01072a",
                "0c/06 [new] n=3 01082a"
            ]
        );
        assert_eq!(fake.sent_lines().len(), 8, "read back after");
        fake.clear_log();
        assert!(matches!(
            set_vibration(&mut s, MAX_VIBRATION + 1),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        // Shown as read: 20 % stays 20 %.
        assert_eq!(Vibration([20; 4]).to_string(), "20 %");
        assert_eq!(Vibration([0; 4]).to_string(), "off");
        assert_eq!(
            Vibration([50, 50, 40, 50]).to_string(),
            "motors 50/50/40/50 %"
        );
        assert_eq!(Vibration([50, 50, 40, 50]).uniform(), None);
        assert_eq!(Vibration([50, 50, 40, 50]).max(), 50);
        assert_eq!(Vibration::all(101), None);
    }

    #[test]
    fn usb_mode_is_not_read_back() {
        let (fake, mut s) = pad();
        fake.answer(0x00, 0xd3, &[0]);
        assert!(matches!(
            set_usb_mode(&mut s, UsbMode::XInput),
            Err(Error::NotRead(_))
        ));
        assert_eq!(usb_mode(&mut s).unwrap(), UsbMode::Hid);
        set_usb_mode(&mut s, UsbMode::XInput).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["00/d3 [new] n=1 00", "00/53 [new] n=1 02"]
        );
        fake.answer(0x00, 0xd3, &[5]);
        assert!(matches!(usb_mode(&mut s), Err(Error::Unexpected { .. })));
    }

    #[test]
    fn calibration_is_read_per_part() {
        let (fake, mut s) = pad();
        let mut a = vec![4u8];
        for v in 0u16..16 {
            a.extend_from_slice(&(v * 100).to_be_bytes());
        }
        fake.answer(0x0c, 0x99, &a);
        let c = calibration(&mut s, Calibrated::LeftTrigger).unwrap();
        assert_eq!(c.values, [("min", 1200), ("max", 1300)]);
        assert_eq!(c.to_string(), "min 1200, max 1300");
        let line = &fake.sent_lines()[0];
        assert!(line.starts_with("0c/99 [new] n=51 040000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000"), "{line}");
        let c = calibration(&mut s, Calibrated::RightStick).unwrap();
        assert_eq!(c.values[0], ("x mid", 600));
        assert_eq!(c.values[5], ("y max", 1100));
    }

    #[test]
    fn features_the_entry_lacks_are_refused_before_io() {
        let (fake, mut s) = pad_of(&TEST_ARCADE);
        assert!(matches!(
            sensitivity(&mut s, Side::Left),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(vibration(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(
            calibration(&mut s, Calibrated::LeftStick),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(usb_mode(&mut s), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
        let fake = testing::fake();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(socd(&mut m), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn dump_reads_only() {
        let (fake, mut s) = pad();
        s.set_read_only(true);
        fake.answer(0x0c, 0x82, &[1, 1, 50]);
        fake.answer(0x0c, 0x85, &[1, 1, 0, 7, 0, 0, 0, 0, 1]);
        fake.answer(0x0c, 0x92, &[1, 1, 0]);
        fake.answer(0x0c, 0x95, &[1, 1, 0]);
        fake.answer(0x0c, 0x93, &[1, 1, 0, 100]);
        fake.answer(0x0c, 0x97, &[1, 0]);
        fake.answer(0x0c, 0x9b, &[1, 0]);
        fake.answer(0x0c, 0x86, &[1, 5, 67]);
        fake.answer(0x0c, 0x9c, &[1, 1]);
        fake.answer(0x00, 0xd3, &[0]);
        let mut out = Readings::default();
        super::dump(&mut s, &TEST_PAD.caps[0], &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| format!("{}: {}", r.name, r.value.as_ref().unwrap()))
            .collect();
        assert_eq!(
            lines,
            [
                "left stick sensitivity: 50",
                "right stick sensitivity: 50",
                "left stick dead zone: 7",
                "right stick dead zone: 7",
                "left stick circularity: standard",
                "right stick circularity: standard",
                "left trigger: analog 0..100",
                "right trigger: analog 0..100",
                "ignore d-pad diagonals: off",
                "SOCD: neutral",
                "vibration: 67 %",
                "safe mode: off",
                "USB mode: hid"
            ]
        );
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }
}
