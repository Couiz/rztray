//! Sensor: `tracking`, `rotation`, `dynamic`.

use rzproto::cap::sensor::{self, LANDING_RANGE, LIFT_OFF_RANGE, TRACKING_RANGE};
use rzproto::catalog::Cap;
use rzproto::{CapKind, DynamicSensitivity, Rotation, Session, Tracking};

use super::{parse_num, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "tracking",
        cap: Some(CapKind::Tracking),
        args: "[off|N|LIFT/LAND]",
        help: |_| {
            format!(
                "smart tracking {}..{}, asymmetric e.g. 3/2 (lift-off {}..{}, landing {}..{}), or off",
                TRACKING_RANGE.start(),
                TRACKING_RANGE.end(),
                LIFT_OFF_RANGE.start(),
                LIFT_OFF_RANGE.end(),
                LANDING_RANGE.start(),
                LANDING_RANGE.end()
            )
        },
        run: tracking,
    },
    Verb {
        name: "rotation",
        cap: Some(CapKind::Rotation),
        args: "[DEGREES | off]",
        help: |c| match c {
            Some(Cap::Rotation { range }) => {
                format!("sensor angle, {}..{}", range.min, range.max)
            }
            _ => "sensor angle".into(),
        },
        run: rotation,
    },
    Verb {
        name: "dynamic",
        cap: Some(CapKind::DynamicSensitivity),
        args: "[off|classic|natural|jump]",
        help: |_| "dynamic sensitivity (acceleration)".into(),
        run: dynamic,
    },
];

pub fn format_tracking(t: Tracking) -> String {
    match t {
        Tracking::Symmetric { distance } => format!("{distance} (symmetric)"),
        Tracking::Asymmetric { lift_off, landing } => {
            format!("{lift_off}/{landing} (lift-off/landing)")
        }
        Tracking::Disabled => "off".into(),
        Tracking::Other { mode, value } => format!("lift mode {mode}, value {value}"),
    }
}

pub fn format_rotation(r: Rotation) -> String {
    if r.enabled {
        format!("{}°", r.degrees)
    } else {
        "off".into()
    }
}

pub fn format_dynamic(d: DynamicSensitivity) -> String {
    match d {
        DynamicSensitivity::Custom => "custom".into(),
        DynamicSensitivity::Other(m) => format!("mode {m}"),
        d => DynamicSensitivity::NAMES
            .iter()
            .find(|(_, x)| *x == d)
            .map_or("?", |(n, _)| n)
            .into(),
    }
}

fn tracking(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", format_tracking(sensor::tracking(s)?)),
        [v] => {
            let t = match v.split_once('/') {
                None if *v == "off" => Tracking::Disabled,
                Some((l, d)) => Tracking::Asymmetric {
                    lift_off: parse_num(l, "lift-off")?,
                    landing: parse_num(d, "landing")?,
                },
                None => Tracking::Symmetric {
                    distance: parse_num(v, "distance")?,
                },
            };
            was(s, io, sensor::tracking, format_tracking)?;
            sensor::set_tracking(s, t)?;
        }
        _ => return wrong("tracking", args),
    }
    Ok(())
}

fn rotation(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let r = match args {
        [] => {
            outln!(io, "{}", format_rotation(sensor::rotation(s)?));
            return Ok(());
        }
        ["off"] => Rotation {
            enabled: false,
            degrees: 0,
        },
        [d] => Rotation {
            enabled: true,
            degrees: parse_num(d.trim_end_matches('°'), "degrees")?,
        },
        _ => return wrong("rotation", args),
    };
    was(s, io, sensor::rotation, format_rotation)?;
    sensor::set_rotation(s, r)?;
    Ok(())
}

fn dynamic(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", format_dynamic(sensor::dynamic_sensitivity(s)?)),
        [m] => {
            let Some(&(_, mode)) = DynamicSensitivity::NAMES.iter().find(|(n, _)| n == m) else {
                return usage(format!("unknown mode: {m}"));
            };
            was(s, io, sensor::dynamic_sensitivity, format_dynamic)?;
            sensor::set_dynamic_sensitivity(s, mode)?;
        }
        _ => return wrong("dynamic", args),
    }
    Ok(())
}
