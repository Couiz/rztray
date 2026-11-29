//! Laptop fans and performance modes: `perf`, `fan`.
//!
//! Only the modes the firmware keeps; no fan curves. Every laptop is
//! untested, so each setting is read (and printed) before it is written,
//! and read back after.

use rzproto::cap::thermal::{self, CustomLevels, FanControl, FanSpeed, GpuMode, Level, Params};
use rzproto::catalog::Cap;
use rzproto::{CapKind, Session};

use super::{line, parse_num, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "perf",
        cap: Some(CapKind::Thermal),
        args: "[MODE [CPU GPU] | gpu [MODE]]",
        help: perf_help,
        run: perf,
    },
    Verb {
        name: "fan",
        cap: Some(CapKind::Thermal),
        args: "[auto | RPM]",
        help: |c| match c.and_then(Params::of) {
            Some(p) => format!(
                "fan control: auto, or a fixed speed of {}..{} rpm in steps of {}. \
                 Fixed speeds are untested: check on the laptop that the fans follow",
                p.rpm.min,
                p.rpm.max,
                thermal::RPM_STEP
            ),
            None => "fan control: auto or a fixed speed".into(),
        },
        run: fan,
    },
];

const LEVELS: &str = "low medium high extreme";

fn perf_help(c: Option<&Cap>) -> String {
    let Some(p) = c.and_then(Params::of) else {
        return "performance mode".into();
    };
    let names: Vec<&str> = p.modes.iter().map(|m| m.name).collect();
    let mut text = format!(
        "performance mode: {} (sets the fans to auto)",
        names.join(" ")
    );
    if p.custom_levels && p.modes.iter().any(|m| m.id == thermal::mode::CUSTOM) {
        text.push_str(&format!("; custom takes CPU and GPU levels: {LEVELS}"));
    }
    if p.gpu_mode {
        text.push_str("; gpu optimus or dgpu switches the GPU (may need a restart)");
    }
    text
}

fn speeds(v: Vec<FanSpeed>) -> String {
    v.iter()
        .map(|f| format!("{} rpm (fan {})", f.rpm, f.fan))
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_level(s: &str) -> CliResult<Level> {
    Level::parse(s).map_or_else(
        || usage(format!("invalid level: {s} (one of {LEVELS})")),
        Ok,
    )
}

fn perf(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let p = thermal::params(s)?;
    match args {
        [] => {
            match thermal::perf(s) {
                Ok(v) => {
                    outln!(io, "{:<15}{}", "mode", v.describe_mode(p.modes));
                    outln!(io, "{:<15}{}", "fans", v.describe_control());
                }
                Err(e) => line(io, "mode", Err::<(), _>(e), |_| String::new()),
            }
            line(io, "fan speed", thermal::fan_speeds(s), speeds);
            if p.custom_levels {
                line(io, "custom levels", thermal::custom_levels(s), |l| {
                    l.to_string()
                });
            }
            if p.gpu_mode {
                line(io, "gpu", thermal::gpu_mode(s), |m| m.to_string());
            }
            Ok(())
        }
        ["gpu"] => {
            outln!(io, "{}", thermal::gpu_mode(s)?);
            Ok(())
        }
        ["gpu", m] => {
            let Some(m) = GpuMode::parse(m) else {
                return usage(format!("invalid GPU mode: {m} (optimus or dgpu)"));
            };
            was(s, io, thermal::gpu_mode, |m| m.to_string())?;
            thermal::set_gpu_mode(s, m)?;
            Ok(())
        }
        [name, levels @ ..] => {
            let Some(m) = thermal::find_mode(p.modes, name) else {
                let names: Vec<&str> = p.modes.iter().map(|m| m.name).collect();
                return usage(format!(
                    "unknown performance mode: {name} (this laptop has {})",
                    names.join(" ")
                ));
            };
            let levels = match levels {
                [] => None,
                [cpu, gpu] if m.id == thermal::mode::CUSTOM && p.custom_levels => {
                    Some(CustomLevels {
                        cpu: parse_level(cpu)?,
                        gpu: parse_level(gpu)?,
                    })
                }
                _ => return wrong("perf", args),
            };
            // Both reads before any write, so a failed one stops it all.
            was(s, io, thermal::perf, |v| {
                format!(
                    "{}, fans {}",
                    v.describe_mode(p.modes),
                    v.describe_control()
                )
            })?;
            if levels.is_some() {
                was(s, io, thermal::custom_levels, |l| l.to_string())?;
            }
            thermal::set_perf(s, m.id)?;
            if let Some(l) = levels {
                thermal::set_custom_levels(s, l)?;
            }
            Ok(())
        }
    }
}

fn fan(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let c = match args {
        [] => {
            line(io, "fans", thermal::perf(s), |v| v.describe_control());
            line(io, "fan speed", thermal::fan_speeds(s), speeds);
            return Ok(());
        }
        ["auto"] => FanControl::Auto,
        [rpm] => {
            let rpm: u16 = parse_num(rpm.trim_end_matches("rpm"), "fan speed")?;
            thermal::check_rpm(&thermal::params(s)?, rpm)?;
            FanControl::Manual(rpm)
        }
        _ => return wrong("fan", args),
    };
    was(s, io, thermal::perf, |v| v.describe_control())?;
    if let FanControl::Manual(_) = c {
        was(s, io, thermal::fan_targets, |v| {
            format!("fixed {}", speeds(v))
        })?;
    }
    thermal::set_fan(s, c)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::catalog::{all, Cap};
    use rzproto::io::fake::FakeDevice;
    use rzproto::DeviceInfo;

    /// A laptop of the catalog with custom levels and a GPU switch.
    fn laptop() -> &'static DeviceInfo {
        all()
            .find(|d| {
                d.has(|c| {
                    matches!(
                        c,
                        Cap::Thermal {
                            custom_levels: true,
                            gpu_mode: true,
                            ..
                        }
                    )
                })
            })
            .expect("the catalog has a laptop with custom levels and a GPU switch")
    }

    /// Two fans, balanced, automatic, 3900 rpm, levels medium, optimus.
    fn fake() -> FakeDevice {
        let f = FakeDevice::default();
        f.answer(0x0d, 0x80, &[2, 1, 2]);
        f.answer(0x0d, 0x82, &[1, 1, 0, 0]);
        f.answer(0x0d, 0x81, &[1, 1, 45]);
        f.answer(0x0d, 0x88, &[1, 1, 39]);
        f.answer(0x0d, 0x87, &[1, 1, 1]);
        f.answer(0x0d, 0x89, &[1, 0]);
        f
    }

    fn thermal_cap(info: &DeviceInfo) -> Option<&Cap> {
        info.caps.iter().find(|c| matches!(c, Cap::Thermal { .. }))
    }

    fn ids(f: &FakeDevice) -> Vec<(u8, u8)> {
        f.sent().iter().map(|r| (r.class, r.id)).collect()
    }

    #[test]
    fn shows_and_sets_the_performance_mode() {
        let info = laptop();
        let f = fake();
        let mut host = FakeHost::new(vec![(found(info.pid, 1), f.clone())]);
        let r = run(&mut host, "perf");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "mode           balanced\n\
             fans           auto\n\
             fan speed      3900 rpm (fan 1), 3900 rpm (fan 2)\n\
             custom levels  cpu medium, gpu medium\n\
             gpu            optimus\n"
        );

        f.clear_log();
        f.remember_writes(true);
        let r = run(&mut host, "perf custom high high");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "was: balanced, fans auto\nwas: cpu medium, gpu medium\n"
        );
        let w: Vec<String> = f
            .sent_lines()
            .into_iter()
            .filter(|l| !l.starts_with("0d/8"))
            .collect();
        assert_eq!(
            w,
            [
                "0d/02 [new] n=4 01010400",
                "0d/02 [new] n=4 01020400",
                "0d/07 [new] n=3 010102",
                "0d/07 [new] n=3 010202"
            ]
        );

        // Mode names the laptop does not have, levels on another mode.
        let Some(Cap::Thermal { modes, .. }) = thermal_cap(info) else {
            unreachable!()
        };
        let lacks = ["silent", "gaming", "creator", "hyperboost"]
            .into_iter()
            .find(|w| rzproto::cap::thermal::find_mode(modes, w).is_none())
            .unwrap();
        f.clear_log();
        for line in [format!("perf {lacks}"), "perf fast".into()] {
            let r = run(&mut host, &line);
            assert!(
                matches!(r.result, Err(CliError::Usage(_))),
                "{:?}",
                r.result
            );
        }
        assert!(f.sent().is_empty());
        let r = run(&mut host, "perf balanced high high");
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
    }

    #[test]
    fn fan_speed_is_checked_against_the_range() {
        let info = laptop();
        let Some(Cap::Thermal { rpm, .. }) = thermal_cap(info) else {
            unreachable!()
        };
        let f = fake();
        let mut host = FakeHost::new(vec![(found(info.pid, 1), f.clone())]);
        let r = run(&mut host, &format!("fan {}", rpm.max + 100));
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
        assert!(f.sent().is_empty());

        // The fixed speeds do not read: nothing is written.
        f.status(0x0d, 0x81, 5);
        let r = run(&mut host, &format!("fan {}", rpm.min));
        assert!(r.result.is_err(), "{:?}", r.result);
        assert!(
            ids(&f).iter().all(|(_, id)| id & 0x80 != 0),
            "{:?}",
            ids(&f)
        );
        f.clear_statuses();
        f.clear_log();

        f.remember_writes(true);
        let r = run(&mut host, &format!("fan {}", rpm.min));
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "was: auto\nwas: fixed 4500 rpm (fan 1), 4500 rpm (fan 2)\n"
        );
        let sent = ids(&f);
        assert_eq!(
            sent.iter().filter(|c| **c == (0x0d, 0x01)).count(),
            2,
            "{sent:?}"
        );

        f.clear_log();
        let r = run(&mut host, "fan auto");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: manual\n");
        assert!(!ids(&f).contains(&(0x0d, 0x01)));
    }

    #[test]
    fn help_names_the_modes_range_and_risk() {
        let info = laptop();
        let Some(Cap::Thermal { rpm, .. }) = thermal_cap(info) else {
            unreachable!()
        };
        let f = fake();
        let mut host = FakeHost::new(vec![(found(info.pid, 1), f.clone())]);
        let r = run(&mut host, "1 help");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(
            r.out.contains("perf [MODE [CPU GPU] | gpu [MODE]]"),
            "{}",
            r.out
        );
        assert!(
            r.out.contains("custom takes CPU and GPU levels"),
            "{}",
            r.out
        );
        assert!(
            r.out
                .contains(&format!("{}..{} rpm in steps of 100", rpm.min, rpm.max)),
            "{}",
            r.out
        );
        assert!(r.out.contains("Fixed speeds are untested"), "{}", r.out);
        assert!(f.sent().is_empty());
    }

    #[test]
    fn gpu_mode_switch() {
        let info = laptop();
        let f = fake();
        let mut host = FakeHost::new(vec![(found(info.pid, 1), f.clone())]);
        f.remember_writes(true);
        let r = run(&mut host, "perf gpu dgpu");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: optimus\n");
        assert_eq!(ids(&f), [(0x0d, 0x89), (0x0d, 0x09), (0x0d, 0x89)]);
        let r = run(&mut host, "perf gpu");
        assert_eq!(r.out, "dgpu\n");
        let r = run(&mut host, "perf gpu igpu");
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
    }
}
