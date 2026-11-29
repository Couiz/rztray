//! Sensor (class 0b): smart tracking, rotation and dynamic sensitivity.
//! Only the asymmetric-lift tracking engine is implemented (the Viper V4 Pro's);
//! the others need hardware.
//!
//! Layouts: docs/protocol.md section 3.5.

use super::dpi::STORE;
use super::{invalid, unsupported, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, Span, TrackingEngine};
use crate::session::Session;
use crate::Result;

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const SENSOR_STATE_SET: Command = Command::new(0x0b, 0x03, 3);
    pub const SENSOR_CONFIG_SET: Command = Command::new(0x0b, 0x05, 10);
    pub const LIFT_SETTING_SET: Command = Command::new(0x0b, 0x0b, 4);
    pub const ACCEL_STATE_SET: Command = Command::new(0x0b, 0x10, 2);
    pub const ACCEL_MODE_SET: Command = Command::new(0x0b, 0x11, 2);
    pub const ANGLE_SET: Command = Command::new(0x0b, 0x14, 3);
    pub const SENSOR_STATE_GET: Command = Command::new(0x0b, 0x83, 3);
    pub const SENSOR_CONFIG_GET: Command = Command::new(0x0b, 0x85, 10);
    pub const LIFT_SETTING_GET: Command = Command::new(0x0b, 0x8b, 4);
    pub const ACCEL_STATE_GET: Command = Command::new(0x0b, 0x90, 2);
    pub const ACCEL_MODE_GET: Command = Command::new(0x0b, 0x91, 2);
    pub const ANGLE_GET: Command = Command::new(0x0b, 0x94, 3);
}

/// Smart tracking distance, asymmetric-lift engine (Synapse's slider).
pub const TRACKING_RANGE: std::ops::RangeInclusive<u8> = 1..=3;
/// Asymmetric lift-off distance, asymmetric-lift engine.
pub const LIFT_OFF_RANGE: std::ops::RangeInclusive<u8> = 2..=26;
/// Asymmetric landing distance, asymmetric-lift engine.
pub const LANDING_RANGE: std::ops::RangeInclusive<u8> = 1..=25;

/// First argument bytes of the sensor ("proximity sensor") commands:
/// surface-calibration class 0, sensor id 4 (the proximity sensor).
const SENSOR: [u8; 2] = [0x00, 0x04];

/// One lift-off distance.
const LIFT_MODE_SYMMETRIC: u8 = 1;
/// Separate lift-off and landing distances.
const LIFT_MODE_ASYMMETRIC: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tracking {
    /// Smart tracking with one distance, 1 (low) to 3 (high).
    Symmetric { distance: u8 },
    /// Separate lift-off (2..=26) and landing (1..=25) distances, landing below lift-off.
    Asymmetric { lift_off: u8, landing: u8 },
    /// The sensor's smart tracking is switched off.
    Disabled,
    /// A lift mode Synapse does not use for this mouse.
    Other { mode: u8, value: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rotation {
    pub enabled: bool,
    /// -44..=44 degrees on the Viper V4 Pro; the entry gives the range.
    pub degrees: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicSensitivity {
    Off,
    Classic,
    Natural,
    Jump,
    /// A user curve. Reading is supported; writing one is not implemented.
    Custom,
    Other(u8),
}

impl DynamicSensitivity {
    pub const NAMES: [(&'static str, DynamicSensitivity); 4] = [
        ("off", DynamicSensitivity::Off),
        ("classic", DynamicSensitivity::Classic),
        ("natural", DynamicSensitivity::Natural),
        ("jump", DynamicSensitivity::Jump),
    ];
}

// ---- encodings (no capability check) --------------------------------------------

pub(crate) fn tracking_asym(s: &mut Session) -> Result<Tracking> {
    let state = s.query(cmd::SENSOR_STATE_GET, &SENSOR, 3)?[2];
    if state == 0 {
        return Ok(Tracking::Disabled);
    }
    let lift = s.query(cmd::LIFT_SETTING_GET, &SENSOR, 4)?;
    let (mode, value) = (lift[2], lift[3]);
    // The device stores a distance less one: 255 has no distance.
    let plus_one = |cmd, d: &[u8], v: u8| {
        v.checked_add(1).ok_or_else(|| crate::Error::Unexpected {
            cmd,
            data: d.to_vec(),
        })
    };
    match mode {
        LIFT_MODE_SYMMETRIC => Ok(Tracking::Symmetric {
            distance: plus_one(cmd::LIFT_SETTING_GET, &lift, value)?,
        }),
        LIFT_MODE_ASYMMETRIC => {
            // GET has one more byte before the values than SET does.
            let c = s.query(cmd::SENSOR_CONFIG_GET, &SENSOR, 5)?;
            Ok(Tracking::Asymmetric {
                lift_off: plus_one(cmd::SENSOR_CONFIG_GET, &c, c[3])?,
                landing: plus_one(cmd::SENSOR_CONFIG_GET, &c, c[4])?,
            })
        }
        _ => Ok(Tracking::Other { mode, value }),
    }
}

/// Applies smart tracking the way Synapse does on this engine.
pub(crate) fn set_tracking_asym(s: &mut Session, tracking: Tracking) -> Result<()> {
    check_tracking(tracking)?;
    let [class, sensor] = SENSOR;
    match tracking {
        Tracking::Symmetric { distance } => {
            s.command(cmd::SENSOR_STATE_SET, &[class, sensor, 1])?;
            s.command(
                cmd::LIFT_SETTING_SET,
                &[class, sensor, LIFT_MODE_SYMMETRIC, distance - 1],
            )?;
        }
        Tracking::Asymmetric { lift_off, landing } => {
            s.command(cmd::SENSOR_STATE_SET, &[class, sensor, 1])?;
            s.command(
                cmd::LIFT_SETTING_SET,
                &[class, sensor, LIFT_MODE_ASYMMETRIC, 0],
            )?;
            s.command(
                cmd::SENSOR_CONFIG_SET,
                &[class, sensor, lift_off - 1, landing - 1],
            )?;
        }
        // Synapse never sends this, but it is the state the GET reports
        // and the inverse of the "on" command it does send.
        Tracking::Disabled => {
            s.command(cmd::SENSOR_STATE_SET, &[class, sensor, 0])?;
        }
        Tracking::Other { .. } => unreachable!("refused by check_tracking"),
    }
    Ok(())
}

fn check_tracking(tracking: Tracking) -> Result<()> {
    match tracking {
        Tracking::Symmetric { distance } if !TRACKING_RANGE.contains(&distance) => {
            invalid("tracking distance must be 1..=3")
        }
        Tracking::Asymmetric { lift_off, landing }
            if !LIFT_OFF_RANGE.contains(&lift_off)
                || !LANDING_RANGE.contains(&landing)
                || landing >= lift_off =>
        {
            invalid("need lift-off 2..=26, landing 1..=25, landing below lift-off")
        }
        Tracking::Other { .. } => invalid("only off, symmetric and asymmetric tracking can be set"),
        _ => Ok(()),
    }
}

pub(crate) fn rotation_94(s: &mut Session) -> Result<Rotation> {
    let d = s.query(cmd::ANGLE_GET, &[STORE], 3)?;
    Ok(Rotation {
        enabled: d[1] != 0,
        degrees: d[2] as i8,
    })
}

pub(crate) fn set_rotation_14(s: &mut Session, range: Span<i8>, r: Rotation) -> Result<()> {
    if !range.contains(r.degrees) {
        return invalid(format!(
            "rotation must be {}..={} degrees",
            range.min, range.max
        ));
    }
    s.command(cmd::ANGLE_SET, &[STORE, r.enabled as u8, r.degrees as u8])
        .map(drop)
}

pub(crate) fn dynamic_90(s: &mut Session) -> Result<DynamicSensitivity> {
    if s.query(cmd::ACCEL_STATE_GET, &[STORE], 2)?[1] == 0 {
        return Ok(DynamicSensitivity::Off);
    }
    Ok(match s.query(cmd::ACCEL_MODE_GET, &[STORE], 2)?[1] {
        0 => DynamicSensitivity::Classic,
        1 => DynamicSensitivity::Natural,
        2 => DynamicSensitivity::Jump,
        3 => DynamicSensitivity::Custom,
        m => DynamicSensitivity::Other(m),
    })
}

pub(crate) fn set_dynamic_10(s: &mut Session, mode: DynamicSensitivity) -> Result<()> {
    let code = match mode {
        DynamicSensitivity::Off => {
            return s.command(cmd::ACCEL_STATE_SET, &[STORE, 0]).map(drop);
        }
        DynamicSensitivity::Classic => 0,
        DynamicSensitivity::Natural => 1,
        DynamicSensitivity::Jump => 2,
        DynamicSensitivity::Custom | DynamicSensitivity::Other(_) => {
            return invalid("custom acceleration curves are not supported");
        }
    };
    s.command(cmd::ACCEL_STATE_SET, &[STORE, 1])?;
    s.command(cmd::ACCEL_MODE_SET, &[STORE, code]).map(drop)
}

// ---- the session API ------------------------------------------------------------

const TRACKING: SettingKey = SettingKey::of(CapKind::Tracking);
const ROTATION: SettingKey = SettingKey::of(CapKind::Rotation);
const DYNAMIC: SettingKey = SettingKey::of(CapKind::DynamicSensitivity);

fn asym_engine(s: &Session) -> Result<()> {
    let Cap::Tracking { engine } = *s.need(CapKind::Tracking)? else {
        unreachable!()
    };
    match engine {
        TrackingEngine::AsymmetricLift => Ok(()),
        e => unsupported(format!("smart tracking with the {e:?} engine")),
    }
}

pub fn tracking(s: &mut Session) -> Result<Tracking> {
    asym_engine(s)?;
    s.reading(TRACKING, tracking_asym)
}

pub fn set_tracking(s: &mut Session, t: Tracking) -> Result<()> {
    asym_engine(s)?;
    check_tracking(t)?;
    s.may_write(TRACKING)?;
    set_tracking_asym(s, t)?;
    s.kept(TRACKING, t, tracking_asym)
}

fn rotation_range(s: &Session) -> Result<Span<i8>> {
    let Cap::Rotation { range } = *s.need(CapKind::Rotation)? else {
        unreachable!()
    };
    Ok(range)
}

pub fn rotation(s: &mut Session) -> Result<Rotation> {
    rotation_range(s)?;
    s.reading(ROTATION, rotation_94)
}

pub fn set_rotation(s: &mut Session, r: Rotation) -> Result<()> {
    let range = rotation_range(s)?;
    if !range.contains(r.degrees) {
        return invalid(format!(
            "rotation must be {}..={} degrees",
            range.min, range.max
        ));
    }
    s.may_write(ROTATION)?;
    set_rotation_14(s, range, r)?;
    s.kept(ROTATION, r, rotation_94)
}

pub fn dynamic_sensitivity(s: &mut Session) -> Result<DynamicSensitivity> {
    s.need(CapKind::DynamicSensitivity)?;
    s.reading(DYNAMIC, dynamic_90)
}

pub fn set_dynamic_sensitivity(s: &mut Session, mode: DynamicSensitivity) -> Result<()> {
    s.need(CapKind::DynamicSensitivity)?;
    if matches!(
        mode,
        DynamicSensitivity::Custom | DynamicSensitivity::Other(_)
    ) {
        return invalid("custom acceleration curves are not supported");
    }
    s.may_write(DYNAMIC)?;
    set_dynamic_10(s, mode)?;
    s.kept(DYNAMIC, mode, dynamic_90)
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    match cap {
        Cap::Tracking { .. } => out.read(s, "tracking", |s| tracking(s).map(|t| format!("{t:?}"))),
        Cap::Rotation { .. } => out.read(s, "rotation", |s| rotation(s).map(|r| format!("{r:?}"))),
        _ => out.read(s, "dynamic sensitivity", |s| {
            dynamic_sensitivity(s).map(|m| format!("{m:?}"))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::Error;

    #[test]
    fn tracking_reads_back_through_three_commands() {
        let fake = testing::fake();
        fake.answer(0x0b, 0x83, &[0, 4, 1]);
        fake.answer(0x0b, 0x8b, &[0, 4, 1, 1]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(
            tracking(&mut s).unwrap(),
            Tracking::Symmetric { distance: 2 }
        );
        fake.answer(0x0b, 0x8b, &[0, 4, 1, 2]);
        set_tracking(&mut s, Tracking::Symmetric { distance: 3 }).unwrap();
        assert_eq!(
            fake.sent_lines()[2..],
            [
                "0b/03 [new] n=3 000401",
                "0b/0b [new] n=4 00040102",
                "0b/83 [new] n=3 000400",
                "0b/8b [new] n=4 00040000",
            ]
        );
        assert!(matches!(
            set_tracking(&mut s, Tracking::Other { mode: 2, value: 0 }),
            Err(Error::InvalidArgument(_))
        ));
        // A stored 255 has no distance: an unexpected answer, not an
        // overflow.
        fake.answer(0x0b, 0x8b, &[0, 4, 1, 0xff]);
        assert!(matches!(tracking(&mut s), Err(Error::Unexpected { .. })));
        fake.answer(0x0b, 0x8b, &[0, 4, 4, 0]);
        fake.answer(0x0b, 0x85, &[0, 4, 0, 0xff, 1]);
        assert!(matches!(tracking(&mut s), Err(Error::Unexpected { .. })));
    }

    #[test]
    fn rotation_uses_the_entry_range() {
        let fake = testing::fake();
        fake.answer(0x0b, 0x94, &[1, 1, 0xfb]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(
            rotation(&mut s).unwrap(),
            Rotation {
                enabled: true,
                degrees: -5
            }
        );
        let r = |degrees| Rotation {
            enabled: true,
            degrees,
        };
        // TEST_MOUSE allows -30..=30.
        assert!(matches!(
            set_rotation(&mut s, r(-31)),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_rotation(&mut s, r(30)).unwrap();
        assert_eq!(fake.sent_lines()[1], "0b/14 [new] n=3 01011e");
    }

    #[test]
    fn dynamic_sensitivity_modes() {
        let fake = testing::fake();
        fake.answer(0x0b, 0x90, &[1, 1]);
        fake.answer(0x0b, 0x91, &[1, 2]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(
            dynamic_sensitivity(&mut s).unwrap(),
            DynamicSensitivity::Jump
        );
        assert!(set_dynamic_sensitivity(&mut s, DynamicSensitivity::Custom).is_err());
        set_dynamic_sensitivity(&mut s, DynamicSensitivity::Jump).unwrap();
        assert_eq!(
            fake.sent_lines()[2..4],
            ["0b/10 [new] n=2 0101", "0b/11 [new] n=2 0102"]
        );
    }
}
