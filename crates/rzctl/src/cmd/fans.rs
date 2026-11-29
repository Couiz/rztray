//! Accessory fans: `fans` (PWM fan controller, laptop cooling pad, Core
//! X V2).
//!
//! Only the modes and fixed speeds the firmware keeps; no fan curves.
//! Every one of these devices is untested, so each fan is read (and
//! printed) before it is written, and read back after (the Core X's fixed
//! speed only in its mode: a note says so).

use rzproto::cap::fans::{self, FanSetting, Params, PAD_RPM, PAD_RPM_STEP, PAD_SLOTS};
use rzproto::catalog::{Cap, FanKind};
use rzproto::{CapKind, Session};

use super::{line, parse_num, parse_percent, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "fans",
    cap: Some(CapKind::Fans),
    args: "[FAN] [SETTING]",
    help: fans_help,
    run: fans,
}];

fn names(p: &Params) -> String {
    p.presets
        .iter()
        .map(|q| q.name)
        .collect::<Vec<_>>()
        .join(" ")
}

fn fans_help(c: Option<&Cap>) -> String {
    let Some(p) = c.and_then(Params::of) else {
        return "fan modes and fixed speeds".into();
    };
    match p.kind {
        FanKind::Pwm => format!(
            "fan channels 1..{}: {}, a duty cycle 0..100% or off; FAN is a \
             channel, all of them without it",
            p.fans.len(),
            names(&p)
        ),
        FanKind::CoolingPad => format!(
            "fan: a slot ({}) and a speed RPM, {}..{} rpm in steps of \
             {PAD_RPM_STEP} (rzctl's own limit, not the firmware's), or off. \
             The smart modes are Synapse's curves and are not set here",
            PAD_SLOTS.join(" "),
            PAD_RPM.min,
            PAD_RPM.max
        ),
        FanKind::CoreX => "fan: auto, or a fixed speed in rpm within the range the \
                           device reports"
            .into(),
    }
}

fn show(s: &mut Session, p: &Params, io: &mut Io) {
    for &fan in p.fans {
        line(io, &fans::fan_name(fan), fans::setting(s, fan), |v| {
            p.describe(v)
        });
    }
    if p.kind != FanKind::CoolingPad {
        line(io, "fan speed", fans::speeds(s), |v| fans::speeds_line(&v));
    }
    if p.kind == FanKind::CoreX {
        line(io, "speed range", fans::rpm_range(s), |r| {
            format!("{}..{} rpm", r.min, r.max)
        });
    }
}

fn parse_rpm(s: &str) -> CliResult<u16> {
    parse_num(s.trim_end_matches("rpm"), "fan speed")
}

/// The setting `args` name for the entry's kind of fan.
fn parse_setting(p: &Params, args: &[&str]) -> CliResult<FanSetting> {
    let bad = || {
        usage(format!(
            "unknown fan setting: {} (see help)",
            args.join(" ")
        ))
    };
    match (p.kind, args) {
        (FanKind::Pwm, ["off"]) => Ok(FanSetting::Duty(0)),
        (FanKind::Pwm, [w]) if w.ends_with('%') => Ok(FanSetting::Duty(parse_percent(w)?)),
        (FanKind::CoolingPad, ["off"]) => Ok(FanSetting::Off),
        (FanKind::CoolingPad, [slot, rpm]) => {
            let Some(slot) = p.pad_slot(slot) else {
                return bad();
            };
            let rpm = parse_rpm(rpm)?;
            Ok(FanSetting::Slot { slot, rpm })
        }
        (FanKind::CoreX, [w]) if w.bytes().next().is_some_and(|b| b.is_ascii_digit()) => {
            Ok(FanSetting::Rpm(parse_rpm(w)?))
        }
        (FanKind::Pwm | FanKind::CoreX, [w]) => match p.find_preset(w) {
            Some(q) => Ok(FanSetting::Preset(q.id)),
            None => bad(),
        },
        _ => bad(),
    }
}

fn fans(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let p = fans::params(s)?;
    if args.is_empty() {
        show(s, &p, io);
        return Ok(());
    }
    // A channel number comes first, on the controller only.
    let (fan, rest) = match (p.kind, args) {
        (FanKind::Pwm, [n, rest @ ..]) if !rest.is_empty() => {
            let n: u8 = parse_num(n, "fan")?;
            match p.fan_id(n) {
                Some(id) => (Some(id), rest),
                None => return usage(format!("no fan {n}: the channels are 1..{}", p.fans.len())),
            }
        }
        _ => (None, args),
    };
    if rest.len() > 2 {
        return wrong("fans", args);
    }
    let want = parse_setting(&p, rest)?;
    fans::check(&p, want)?;
    match fan {
        Some(f) => was(s, io, |s| fans::setting(s, f), |v| p.describe(v))?,
        None => was(s, io, fans::settings, |v| {
            if let [one] = v.as_slice() {
                return p.describe(one.setting);
            }
            v.iter()
                .map(|f| format!("{} {}", fans::fan_name(f.fan), p.describe(f.setting)))
                .collect::<Vec<_>>()
                .join(", ")
        })?,
    }
    if fans::set_fan_checked(s, fan, want)?.is_some() {
        outln!(
            io,
            "note: the mode was read back, the speed cannot be (the device has no read of it)"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::io::fake::FakeDevice;

    const PWM: u16 = 0x0f3c;
    const PAD: u16 = 0x0f43;
    const COREX: u16 = 0x0f51;

    fn ids(f: &FakeDevice) -> Vec<(u8, u8)> {
        f.sent().iter().map(|r| (r.class, r.id)).collect()
    }

    fn writes(f: &FakeDevice) -> Vec<String> {
        f.sent_lines()
            .into_iter()
            .filter(|l| !l.starts_with("0d/8") && !l.starts_with("0d/9"))
            .collect()
    }

    #[test]
    fn pwm_channels() {
        let f = FakeDevice::default();
        f.answer(0x0d, 0x82, &[1, 5, 6, 0]);
        f.answer(0x0d, 0x81, &[1, 5, 0, 0, 0x03, 0xe8]);
        let mut host = FakeHost::new(vec![(found(PWM, 1), f.clone())]);
        let r = run(&mut host, "fans");
        assert!(r.result.is_ok(), "{:?}", r.result);
        let lines: Vec<&str> = r.out.lines().collect();
        assert_eq!(lines.len(), 9, "{}", r.out);
        assert_eq!(lines[0], "fan 1          normal");
        assert_eq!(lines[7], "fan 8          normal");
        assert!(
            lines[8].starts_with("fan speed      fan 1 1000 rpm, "),
            "{}",
            r.out
        );

        f.clear_log();
        f.remember_writes(true);
        let r = run(&mut host, "fans 3 quiet");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: normal\n");
        assert_eq!(writes(&f), ["0d/02 [new] n=4 01070500"]);
        assert_eq!(ids(&f)[0], (0x0d, 0x82));

        f.clear_log();
        let r = run(&mut host, "fans 3 40%");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: quiet\n");
        assert_eq!(
            writes(&f),
            ["0d/02 [new] n=4 01070400", "0d/0d [new] n=3 010728"]
        );

        // Wrong channel, name, or duty: nothing is sent.
        f.clear_log();
        for line in [
            "fans 9 quiet",
            "fans 3 turbo",
            "fans 3 140%",
            "fans 0 quiet",
        ] {
            let r = run(&mut host, line);
            assert!(r.result.is_err(), "{line}: {:?}", r.result);
        }
        assert!(f.sent().is_empty());
        let r = run(&mut host, "fans 3 140%");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
    }

    #[test]
    fn cooling_pad_slots() {
        let f = FakeDevice::default();
        f.answer(0x0d, 0x90, &[0, 4, 0]);
        let mut host = FakeHost::new(vec![(found(PAD, 1), f.clone())]);
        let r = run(&mut host, "fans");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "fan 1          balanced (smart, driven by Synapse)\n"
        );

        f.clear_log();
        f.remember_writes(true);
        let r = run(&mut host, "fans medium 2200");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: balanced (smart, driven by Synapse)\n");
        assert_eq!(writes(&f), ["0d/10 [new] n=3 01012c"]);

        f.clear_log();
        let r = run(&mut host, "fans high 2500rpm");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: medium, 2200 rpm\n");
        assert_eq!(writes(&f), ["0d/10 [new] n=3 010232"]);

        f.clear_log();
        let r = run(&mut host, "fans off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(writes(&f), ["0d/10 [new] n=3 000600"]);

        f.clear_log();
        // The low end of the range.
        f.clear_log();
        let r = run(&mut host, "fans low 1000");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(writes(&f), ["0d/10 [new] n=3 010014"]);

        f.clear_log();
        for line in [
            "fans high 2750",
            "fans high 450",
            "fans high 1525",
            "fans high",
            "fans 2000",
            "fans quiet",
            "fans 1 low",
            "fans 40%",
        ] {
            let r = run(&mut host, line);
            assert!(r.result.is_err(), "{line}: {:?}", r.result);
        }
        assert!(f.sent().is_empty());
    }

    #[test]
    fn corex_auto_and_rpm() {
        let f = FakeDevice::default();
        f.answer(0x0d, 0x82, &[0, 6, 0, 0]);
        f.answer(0x0d, 0x81, &[0, 6, 0x07, 0xd0]);
        f.answer(0x0d, 0x83, &[0, 0, 0, 0, 0, 0, 10, 0, 0, 0, 26, 0]);
        let mut host = FakeHost::new(vec![(found(COREX, 1), f.clone())]);
        let r = run(&mut host, "fans");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "fan 2          auto\n\
             fan speed      fan 2 2000 rpm\n\
             speed range    1000..2600 rpm\n"
        );

        f.clear_log();
        f.answer(0x0d, 0x82, &[0, 6, 1, 0]);
        let r = run(&mut host, "fans 1500");
        // The fake answers manual: the read before the write says so.
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "was: fixed 2000 rpm\n\
             note: the mode was read back, the speed cannot be (the device has no read of it)\n"
        );
        assert_eq!(
            writes(&f),
            [
                "0d/02 [new] n=6 000601000000",
                "0d/01 [new] n=6 000605dc0000"
            ]
        );

        f.clear_log();
        let r = run(&mut host, "fans 3000");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
        assert!(writes(&f).is_empty());

        f.answer(0x0d, 0x82, &[0, 6, 0, 0]);
        let r = run(&mut host, "fans auto");
        assert!(r.result.is_ok(), "{:?}", r.result);
        let r = run(&mut host, "fans quiet");
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
    }

    #[test]
    fn help_names_each_kind() {
        let f = FakeDevice::default();
        let mut host = FakeHost::new(vec![
            (found(PWM, 1), f.clone()),
            (found(PAD, 2), f.clone()),
            (found(COREX, 3), f.clone()),
        ]);
        let r = run(&mut host, "1 help");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(r.out.contains("fans [FAN] [SETTING]"), "{}", r.out);
        let all = [
            run(&mut host, "1 help").out,
            run(&mut host, "2 help").out,
            run(&mut host, "3 help").out,
        ]
        .join("");
        assert!(all.contains("quiet normal performance"), "{all}");
        assert!(
            all.contains("(low medium high)") && all.contains("500..2700 rpm"),
            "{all}"
        );
        assert!(all.contains("auto, or a fixed speed"), "{all}");
        assert!(f.sent().is_empty());
    }
}
