//! Power: `battery`, `sleep`, `dim`, `low-battery`, `smart-dim`, and the
//! read-only `low-power`, `side-plate` and `wrist-rest`.
//!
//! Times are in the entry's unit (seconds on the mouse, minutes on the
//! keyboard) and also take one: `5m`, `5min`, `300s`.

use rzproto::cap::power::{self, Battery, DimLevel, SidePlate, SmartDimming};
use rzproto::catalog::{Cap, Span, TimeUnit};
use rzproto::{CapKind, Session};

use super::{invalid, line, on_off, parse_percent, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const BATTERY: &[Verb] = &[Verb {
    name: "battery",
    cap: Some(CapKind::Battery),
    args: "",
    help: |_| "charge level and charging state".into(),
    run: battery,
}];

pub const VERBS: &[Verb] = &[
    Verb {
        name: "sleep",
        cap: Some(CapKind::Sleep),
        args: "[TIME]",
        help: sleep_help,
        run: sleep,
    },
    Verb {
        name: "dim",
        cap: Some(CapKind::Dim),
        args: "[MINUTES | off]",
        help: |c| match c {
            Some(Cap::Dim { minutes, .. }) => format!(
                "dim the backlight on battery after {}..{} minutes",
                minutes.min, minutes.max
            ),
            _ => "dim the backlight on battery".into(),
        },
        run: dim,
    },
    Verb {
        name: "low-battery",
        cap: Some(CapKind::LowBattery),
        args: "[PERCENT]",
        help: |c| match c {
            Some(Cap::LowBattery { range, .. }) => {
                format!("low-power threshold, {}..{}", range.min, range.max)
            }
            _ => "low-power threshold".into(),
        },
        run: low_battery,
    },
    Verb {
        name: "smart-dim",
        cap: Some(CapKind::SmartDimming),
        args: "[on | off | half | quarter]",
        help: |_| "dim the lighting while idle: on, off, or on to half or a quarter".into(),
        run: smart_dim,
    },
    Verb {
        name: "low-power",
        cap: Some(CapKind::LowPowerState),
        args: "",
        help: |_| "whether the device is in its low-power mode (read only)".into(),
        run: low_power,
    },
    Verb {
        name: "side-plate",
        cap: Some(CapKind::SidePlate),
        args: "",
        help: |_| "the side plate attached (read only)".into(),
        run: side_plate,
    },
    Verb {
        name: "wrist-rest",
        cap: Some(CapKind::WristRest),
        args: "",
        help: |_| "whether the wrist rest is attached and powered (read only)".into(),
        run: wrist_rest,
    },
];

pub fn format_battery(b: Battery) -> String {
    format!(
        "{}%{}",
        b.percent,
        if b.charging { " (charging)" } else { "" }
    )
}

pub fn format_minutes(m: Option<u16>) -> String {
    m.map_or_else(|| "off".into(), |m| format!("{m} min"))
}

/// A sleep time in the entry's unit: `300 s` or `15 min`, or `off`.
pub fn format_sleep(v: Option<u16>, unit: TimeUnit) -> String {
    match (v, unit) {
        (Some(v), TimeUnit::Seconds) => format!("{v} s"),
        (m, TimeUnit::Minutes) => format_minutes(m),
        (None, _) => "off".into(),
    }
}

fn unit_word(unit: TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Seconds => "seconds",
        TimeUnit::Minutes => "minutes",
    }
}

/// Parses a time for a setting kept in `unit`: a bare number is in that
/// unit, `5m`/`5min` and `300s` say theirs; `off` when the setting can be
/// turned off.
pub fn parse_time(s: &str, unit: TimeUnit, can_off: bool) -> CliResult<Option<u16>> {
    if s == "off" && can_off {
        return Ok(None);
    }
    let lower = s.to_ascii_lowercase();
    let (num, given) = if let Some(n) = lower
        .strip_suffix("min")
        .or_else(|| lower.strip_suffix('m'))
    {
        (n, TimeUnit::Minutes)
    } else if let Some(n) = lower
        .strip_suffix("sec")
        .or_else(|| lower.strip_suffix('s'))
    {
        (n, TimeUnit::Seconds)
    } else {
        (lower.as_str(), unit)
    };
    let v: u16 = num
        .trim()
        .parse()
        .or_else(|_| usage(format!("invalid {}: {s}", unit_word(unit))))?;
    match (given, unit) {
        (TimeUnit::Minutes, TimeUnit::Seconds) => match v.checked_mul(60) {
            Some(secs) => Ok(Some(secs)),
            None => usage(format!("{s} is too long")),
        },
        (TimeUnit::Seconds, TimeUnit::Minutes) if !v.is_multiple_of(60) => usage(format!(
            "{s} is not whole minutes; this device counts in minutes"
        )),
        (TimeUnit::Seconds, TimeUnit::Minutes) => Ok(Some(v / 60)),
        _ => Ok(Some(v)),
    }
}

fn battery(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("battery", args);
    }
    outln!(io, "{}", format_battery(power::battery(s)?));
    Ok(())
}

fn sleep_help(c: Option<&Cap>) -> String {
    match c {
        Some(Cap::Sleep {
            unit,
            range,
            toggle,
            ..
        }) => format!(
            "idle time before sleep, {}..{} {} (also 5m, 300s){}",
            range.min,
            range.max,
            unit_word(*unit),
            if *toggle { "; off turns it off" } else { "" }
        ),
        _ => "idle time before sleep".into(),
    }
}

fn sleep_cap(s: &Session) -> (TimeUnit, Span<u16>, bool) {
    match s.has(CapKind::Sleep) {
        Some(&Cap::Sleep {
            unit,
            range,
            toggle,
            ..
        }) => (unit, range, toggle),
        _ => (TimeUnit::Seconds, Span::new(0, u16::MAX), false),
    }
}

fn sleep(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (unit, range, toggle) = sleep_cap(s);
    match args {
        [] => outln!(io, "{}", format_sleep(power::sleep(s)?, unit)),
        [v] => {
            let value = parse_time(v, unit, toggle)?;
            if value.is_some_and(|v| !range.contains(v)) {
                // The mouse's message has always said "sleep timeout".
                let what = match unit {
                    TimeUnit::Seconds => "sleep timeout",
                    TimeUnit::Minutes => "sleep",
                };
                return invalid(format!(
                    "{what} must be {}..={} {}",
                    range.min,
                    range.max,
                    unit_word(unit)
                ));
            }
            was(s, io, power::sleep, |v| format_sleep(v, unit))?;
            power::set_sleep(s, value)?;
        }
        _ => return wrong("sleep", args),
    }
    Ok(())
}

fn dim(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", format_minutes(power::dim(s)?)),
        [m] => {
            let minutes = parse_time(m, TimeUnit::Minutes, true)?;
            was(s, io, power::dim, format_minutes)?;
            power::set_dim(s, minutes)?;
        }
        _ => return wrong("dim", args),
    }
    Ok(())
}

fn low_battery(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}%", power::low_battery(s)?),
        [p] => {
            let p = parse_percent(p)?;
            was(s, io, power::low_battery, |v| format!("{v}%"))?;
            power::set_low_battery(s, p)?;
        }
        _ => return wrong("low-battery", args),
    }
    Ok(())
}

/// The value `smart-dim WORD` asks for, given the current one: `on` keeps
/// a half or quarter level and otherwise takes a quarter (Synapse's
/// default), `off` keeps the level.
pub fn smart_dim_value(word: &str, old: SmartDimming) -> CliResult<SmartDimming> {
    let level = match word {
        "on" => match old.level {
            DimLevel::Half | DimLevel::Quarter => old.level,
            _ => DimLevel::Quarter,
        },
        "off" => {
            return Ok(SmartDimming {
                enabled: false,
                ..old
            })
        }
        "half" => DimLevel::Half,
        "quarter" => DimLevel::Quarter,
        _ => return usage(format!("smart-dim takes on, off, half or quarter: {word}")),
    };
    Ok(SmartDimming {
        enabled: true,
        level,
    })
}

fn smart_dim(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(
            io,
            "{}",
            power::show_smart_dimming(power::smart_dimming(s)?)
        ),
        [w] => {
            // Check the word before any I/O.
            let none = SmartDimming {
                enabled: false,
                level: DimLevel::Off,
            };
            smart_dim_value(w, none)?;
            // The new value depends on the old one, so it is read on every
            // device; only untested ones print it.
            let old = power::smart_dimming(s)?;
            if !s.is_verified() {
                outln!(io, "was: {}", power::show_smart_dimming(old));
            }
            power::set_smart_dimming(s, smart_dim_value(w, old)?)?;
        }
        _ => return wrong("smart-dim", args),
    }
    Ok(())
}

fn read_only(verb: &str, args: &[&str]) -> CliResult {
    if args.is_empty() {
        Ok(())
    } else {
        usage(format!("{verb} is read only: {}", args.join(" ")))
    }
}

fn low_power(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    read_only("low-power", args)?;
    outln!(io, "{}", on_off(power::low_power_state(s)?));
    Ok(())
}

fn side_plate(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    read_only("side-plate", args)?;
    outln!(io, "{}", power::side_plate(s)?.name());
    Ok(())
}

fn wrist_rest(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    read_only("wrist-rest", args)?;
    outln!(io, "{}", power::show_wrist_rest(power::wrist_rest(s)?));
    Ok(())
}

/// The status lines of smart dimming, the low-power state, the side plate
/// and the wrist rest, for the devices that have them.
pub fn status(s: &mut Session, io: &mut Io) {
    if s.has(CapKind::SmartDimming).is_some() {
        line(
            io,
            "smart dimming",
            power::smart_dimming(s),
            power::show_smart_dimming,
        );
    }
    if s.has(CapKind::LowPowerState).is_some() {
        line(io, "low-power mode", power::low_power_state(s), |on| {
            on_off(on).into()
        });
    }
    if s.has(CapKind::SidePlate).is_some() {
        line(io, "side plate", power::side_plate(s), SidePlate::name);
    }
    if s.has(CapKind::WristRest).is_some() {
        line(
            io,
            "wrist rest",
            power::wrist_rest(s),
            power::show_wrist_rest,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_take_units() {
        let secs = |s| parse_time(s, TimeUnit::Seconds, false);
        let mins = |s| parse_time(s, TimeUnit::Minutes, true);
        assert_eq!(secs("300").unwrap(), Some(300));
        assert_eq!(secs("300s").unwrap(), Some(300));
        assert_eq!(secs("5m").unwrap(), Some(300));
        assert_eq!(secs("5min").unwrap(), Some(300));
        assert!(
            matches!(secs("off"), Err(crate::CliError::Usage(m)) if m == "invalid seconds: off")
        );
        assert!(matches!(secs("x"), Err(crate::CliError::Usage(m)) if m == "invalid seconds: x"));
        assert_eq!(mins("15").unwrap(), Some(15));
        assert_eq!(mins("15min").unwrap(), Some(15));
        assert_eq!(mins("15m").unwrap(), Some(15));
        assert_eq!(mins("900s").unwrap(), Some(15));
        assert_eq!(mins("off").unwrap(), None);
        assert!(matches!(mins("90s"), Err(crate::CliError::Usage(_))));
        assert!(matches!(mins("x"), Err(crate::CliError::Usage(m)) if m == "invalid minutes: x"));
        assert!(secs("2000m").is_err());
    }

    #[test]
    fn formats() {
        assert_eq!(format_sleep(Some(300), TimeUnit::Seconds), "300 s");
        assert_eq!(format_sleep(Some(15), TimeUnit::Minutes), "15 min");
        assert_eq!(format_sleep(None, TimeUnit::Minutes), "off");
        assert_eq!(
            format_battery(Battery {
                percent: 57,
                charging: true
            }),
            "57% (charging)"
        );
    }

    #[test]
    fn smart_dim_words() {
        let at = |enabled, level| SmartDimming { enabled, level };
        let half = at(true, DimLevel::Half);
        let off_quarter = at(false, DimLevel::Quarter);
        assert_eq!(
            smart_dim_value("on", off_quarter).unwrap(),
            at(true, DimLevel::Quarter)
        );
        assert_eq!(
            smart_dim_value("on", at(false, DimLevel::Off)).unwrap(),
            at(true, DimLevel::Quarter)
        );
        assert_eq!(
            smart_dim_value("off", half).unwrap(),
            at(false, DimLevel::Half)
        );
        assert_eq!(
            smart_dim_value("quarter", half).unwrap(),
            at(true, DimLevel::Quarter)
        );
        assert_eq!(smart_dim_value("half", off_quarter).unwrap(), half);
        assert!(matches!(
            smart_dim_value("50", half),
            Err(crate::CliError::Usage(_))
        ));
    }

    mod devices {
        use crate::testing::{found, run, FakeHost};
        use crate::CliError;
        use rzproto::io::fake::FakeDevice;

        fn host(pid: u16, fake: &FakeDevice) -> FakeHost {
            FakeHost::new(vec![(found(pid, 1), fake.clone())])
        }

        fn ok(host: &mut FakeHost, line: &str) -> String {
            let r = run(host, line);
            if let Err(e) = r.result {
                panic!("{line}: {e:?}");
            }
            r.out
        }

        #[test]
        fn smart_dim_reads_then_writes_the_live_profile() {
            // Basilisk V4 Pro (untested, smart dimming).
            let fake = FakeDevice::default();
            fake.answer(0x07, 0x93, &[1, 1, 1]);
            let mut h = host(0x00e2, &fake);
            assert_eq!(ok(&mut h, "smart-dim"), "on, quarter\n");
            fake.remember_writes(true);
            fake.clear_log();
            assert_eq!(ok(&mut h, "smart-dim half"), "was: on, quarter\n");
            assert_eq!(ok(&mut h, "smart-dim off"), "was: on, half\n");
            assert_eq!(
                fake.sent_lines(),
                [
                    "07/93 [new] n=3 010000",
                    "07/13 [new] n=3 010100",
                    "07/93 [new] n=3 010000",
                    "07/93 [new] n=3 010000",
                    "07/13 [new] n=3 010000",
                    "07/93 [new] n=3 010000",
                ]
            );
            let out = ok(&mut h, "status");
            assert!(out.contains("\nsmart dimming  off, half\n"), "{out}");
            // A wrong word sends nothing.
            fake.clear_log();
            let r = run(&mut h, "smart-dim 50");
            assert!(matches!(r.result, Err(CliError::Usage(_))));
            assert!(fake.sent().is_empty());
            // Devices without it are not chosen.
            let mut kbd = host(0x0226, &FakeDevice::default());
            assert!(run(&mut kbd, "smart-dim").result.is_err());
        }

        #[test]
        fn side_plate_and_wrist_rest_are_read_only() {
            // Naga Pro: 00/b9 2 is the seven-button plate.
            let fake = FakeDevice::default();
            fake.answer(0x00, 0xb9, &[2]);
            let mut h = host(0x008f, &fake);
            assert_eq!(ok(&mut h, "side-plate"), "7 buttons\n");
            assert_eq!(fake.sent_lines(), ["00/b9 [new] n=1 00"]);
            let out = ok(&mut h, "status");
            assert!(out.contains("\nside plate     7 buttons\n"), "{out}");
            fake.clear_log();
            let r = run(&mut h, "side-plate 1");
            assert!(matches!(r.result, Err(CliError::Usage(_))));
            assert!(fake.sent().is_empty());

            // Huntsman Elite: wrist rest attached, no external power.
            let fake = FakeDevice::default();
            fake.answer(0x00, 0xb9, &[1]);
            fake.answer(0x00, 0xb7, &[0]);
            let mut h = host(0x0226, &fake);
            assert_eq!(ok(&mut h, "wrist-rest"), "attached, not powered\n");
            assert_eq!(
                fake.sent_lines(),
                ["00/b9 [new] n=1 00", "00/b7 [new] n=1 00"]
            );
            let out = ok(&mut h, "status");
            assert!(
                out.contains("\nwrist rest     attached, not powered\n"),
                "{out}"
            );
            let out = ok(&mut h, "1 help");
            assert!(out.contains("wrist-rest"), "{out}");
            assert!(!out.contains("side-plate"), "{out}");
        }
    }
}
