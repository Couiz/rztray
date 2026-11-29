//! Controllers: `sensitivity`, `deadzone`, `circularity`, `trigger`,
//! `ignore-diagonals`, `socd`, `vibration`, `safe-mode`, `usb-mode` and
//! `calibration` (read only).
//!
//! Every controller is untested, so each setting is read (and printed)
//! before it is written, and read back after; the USB mode is not read
//! back, because the controller then reconnects under another PID.

use rzproto::cap::controller::{self, Calibrated, Params, Side, Socd, Trigger, UsbMode};
use rzproto::catalog::{Cap, ControllerMask};
use rzproto::{CapKind, Session};

use super::{on_off, parse_num, parse_percent, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

const fn verb(
    name: &'static str,
    args: &'static str,
    help: fn(Option<&Cap>) -> String,
    run: super::Run,
) -> Verb {
    Verb {
        name,
        cap: Some(CapKind::Controller),
        args,
        help,
        run,
    }
}

pub const VERBS: &[Verb] = &[
    verb(
        "sensitivity",
        "[STICK [VALUE]]",
        |c| {
            help(
                c,
                ControllerMask::SENSITIVITY,
                "the sticks' sensitivity 0..100; STICK is left or right",
            )
        },
        run_sensitivity,
    ),
    verb(
        "deadzone",
        "[STICK [VALUE]]",
        |c| {
            help(
                c,
                ControllerMask::DEADZONE,
                "the sticks' dead zones 0..100; STICK is left or right",
            )
        },
        run_deadzone,
    ),
    verb(
        "circularity",
        "[circular | standard]",
        |c| {
            help(
                c,
                ControllerMask::CIRCULARITY,
                "the sticks' range, circular or standard (both sticks)",
            )
        },
        run_circularity,
    ),
    verb(
        "trigger",
        "[SIDE [analog START END | digital POINT [rapid]]]",
        |c| {
            help(
                c,
                ControllerMask::TRIGGERS,
                "the triggers: an analog range, or a digital actuation point (0..100) with \
                 rapid trigger; SIDE is left or right",
            )
        },
        run_trigger,
    ),
    verb(
        "ignore-diagonals",
        "[on | off]",
        |c| help(c, ControllerMask::DPAD, "the d-pad ignores its diagonals"),
        run_diagonals,
    ),
    verb(
        "socd",
        "[neutral | last | first | off | up]",
        |c| {
            help(
                c,
                ControllerMask::SOCD,
                "the d-pad's SOCD cleaning: opposite directions give neither, the last, \
                 the first, both, or up",
            )
        },
        run_socd,
    ),
    verb(
        "vibration",
        "[PERCENT | off]",
        |c| {
            help(
                c,
                ControllerMask::VIBRATION,
                "vibration strength of all four motors, 0 (off)..100 %",
            )
        },
        run_vibration,
    ),
    verb(
        "safe-mode",
        "[on | off]",
        |c| {
            help(
                c,
                ControllerMask::MODE_SWITCH,
                "the safe mode (off: standard)",
            )
        },
        run_safe_mode,
    ),
    verb(
        "usb-mode",
        "[hid | xbox | xinput]",
        |c| {
            help(
                c,
                ControllerMask::USB_MODE,
                "how the controller connects; it reconnects in the new mode, and rzctl \
                 configures it in hid mode only",
            )
        },
        run_usb_mode,
    ),
    verb(
        "calibration",
        "",
        |c| match c.and_then(Params::of) {
            Some(p) if p.has(ControllerMask::DEADZONE) || p.has(ControllerMask::TRIGGERS) => {
                "the sticks' and triggers' calibration (read only)".into()
            }
            Some(_) => String::new(),
            None => "the sticks' and triggers' calibration (read only)".into(),
        },
        run_calibration,
    ),
];

/// The verb's help, or nothing when the device's entry lacks the feature
/// (no entry: general help).
fn help(c: Option<&Cap>, f: ControllerMask, text: &str) -> String {
    match c.and_then(Params::of) {
        Some(p) if !p.has(f) => String::new(),
        _ => text.into(),
    }
}

fn side(word: &str) -> CliResult<Side> {
    Side::from_name(word).map_or_else(
        || usage(format!("unknown stick or trigger: {word} (left or right)")),
        Ok,
    )
}

fn value(word: &str, what: &str) -> CliResult<u8> {
    let v: u8 = parse_num(word, what)?;
    if v > controller::MAX_VALUE {
        return usage(format!(
            "invalid {what}: {v} (0..{})",
            controller::MAX_VALUE
        ));
    }
    Ok(v)
}

fn on_off_arg(word: &str) -> CliResult<bool> {
    match word {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => usage(format!("expected on or off: {word}")),
    }
}

fn run_sensitivity(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => {
            for sd in Side::BOTH {
                let v = controller::sensitivity(s, sd)?;
                outln!(io, "{:<7}{v}", sd.name());
            }
        }
        [w] => outln!(io, "{}", controller::sensitivity(s, side(w)?)?),
        [w, v] => {
            let (sd, v) = (side(w)?, value(v, "sensitivity")?);
            was(s, io, |s| controller::sensitivity(s, sd), |v| v.to_string())?;
            controller::set_sensitivity(s, sd, v)?;
        }
        _ => return wrong("sensitivity", args),
    }
    Ok(())
}

fn run_deadzone(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => {
            for sd in Side::BOTH {
                let d = controller::deadzone(s, sd)?;
                outln!(io, "{:<7}{d}", sd.name());
            }
        }
        [w] => outln!(io, "{}", controller::deadzone(s, side(w)?)?),
        [w, v] => {
            let (sd, v) = (side(w)?, value(v, "dead zone")?);
            // The write takes the "prevent double dead zone" flag as read.
            let old = controller::deadzone(s, sd)?;
            if !s.is_verified() {
                outln!(io, "was: {old}");
            }
            controller::set_deadzone(s, sd, v.into(), old.prevent_double)?;
        }
        _ => return wrong("deadzone", args),
    }
    Ok(())
}

fn run_circularity(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let both = |s: &mut Session| -> rzproto::Result<String> {
        let l = controller::circular(s, Side::Left)?;
        let r = controller::circular(s, Side::Right)?;
        Ok(if l == r {
            controller::circularity_name(l).to_string()
        } else {
            format!(
                "left {}, right {}",
                controller::circularity_name(l),
                controller::circularity_name(r)
            )
        })
    };
    match args {
        [] => outln!(io, "{}", both(s)?),
        [w @ ("circular" | "standard")] => {
            // Both sticks are written, so both are read first.
            let old = both(s)?;
            if !s.is_verified() {
                outln!(io, "was: {old}");
            }
            controller::set_circular(s, *w == "circular")?;
        }
        _ => return wrong("circularity", args),
    }
    Ok(())
}

fn run_trigger(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let Some((w, rest)) = args.split_first() else {
        for sd in Side::BOTH {
            let t = controller::trigger(s, sd)?;
            outln!(io, "{:<7}{t}", sd.name());
        }
        return Ok(());
    };
    let sd = side(w)?;
    let want = match rest {
        [] => {
            outln!(io, "{}", controller::trigger(s, sd)?);
            return Ok(());
        }
        ["analog", a, b] => {
            let (start, end) = (value(a, "trigger start")?, value(b, "trigger end")?);
            if start >= end {
                return usage(format!("the range must start below its end: {start} {end}"));
            }
            Trigger::Analog { start, end }
        }
        ["digital", p] | ["digital", p, "rapid"] => Trigger::Digital {
            actuation: value(p, "actuation point")?,
            rapid: rest.len() == 3,
        },
        _ => return wrong("trigger", args),
    };
    was(s, io, |s| controller::trigger(s, sd), |t| t.to_string())?;
    controller::set_trigger(s, sd, want)?;
    Ok(())
}

fn run_diagonals(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", on_off(controller::ignore_diagonals(s)?)),
        [w] => {
            let on = on_off_arg(w)?;
            was(s, io, controller::ignore_diagonals, |v| on_off(v).into())?;
            controller::set_ignore_diagonals(s, on)?;
        }
        _ => return wrong("ignore-diagonals", args),
    }
    Ok(())
}

fn run_socd(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", controller::socd(s)?),
        [w] => {
            let Some(mode) = Socd::from_name(w) else {
                let names: Vec<&str> = Socd::ALL.iter().map(|m| m.name()).collect();
                return usage(format!("unknown SOCD mode: {w} ({})", names.join(", ")));
            };
            was(s, io, controller::socd, |m| m.to_string())?;
            controller::set_socd(s, mode)?;
        }
        _ => return wrong("socd", args),
    }
    Ok(())
}

fn run_vibration(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let max = controller::MAX_VIBRATION;
    match args {
        [] => outln!(io, "{}", controller::vibration(s)?),
        [w] => {
            let percent = if *w == "off" { 0 } else { parse_percent(w)? };
            if percent > max {
                return usage(format!("invalid vibration: {percent} % (0..{max})"));
            }
            was(s, io, controller::vibration, |v| v.to_string())?;
            controller::set_vibration(s, percent)?;
        }
        _ => return wrong("vibration", args),
    }
    Ok(())
}

fn run_safe_mode(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", on_off(controller::safe_mode(s)?)),
        [w] => {
            let on = on_off_arg(w)?;
            was(s, io, controller::safe_mode, |v| on_off(v).into())?;
            controller::set_safe_mode(s, on)?;
        }
        _ => return wrong("safe-mode", args),
    }
    Ok(())
}

fn run_usb_mode(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", controller::usb_mode(s)?),
        [w] => {
            let Some(mode) = UsbMode::from_name(w) else {
                return usage(format!("unknown USB mode: {w} (hid, xbox or xinput)"));
            };
            let old = controller::usb_mode(s)?;
            if old == mode {
                outln!(io, "already {mode}");
                return Ok(());
            }
            outln!(io, "was: {old}");
            controller::set_usb_mode(s, mode)?;
            outln!(io, "the controller reconnects in {mode} mode");
        }
        _ => return wrong("usb-mode", args),
    }
    Ok(())
}

fn run_calibration(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("calibration", args);
    }
    let p = controller::params(s)?;
    let mut any = false;
    for part in Calibrated::ALL {
        let needs = match part {
            Calibrated::LeftStick | Calibrated::RightStick => ControllerMask::DEADZONE,
            _ => ControllerMask::TRIGGERS,
        };
        if !p.has(needs) {
            continue;
        }
        any = true;
        let c = controller::calibration(s, part)?;
        outln!(io, "{:<15}{c}", part.name());
    }
    if !any {
        return Err(rzproto::Error::Unsupported(format!(
            "{} has no sticks or analog triggers",
            s.info().name
        ))
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::catalog::by_pid;
    use rzproto::io::fake::FakeDevice;

    /// The Wolverine V4 Pro on its cable: report id 10.
    const V4: u16 = 0x0a74;
    /// The Kitsune: report id 4, SOCD and the safe mode only.
    const KITSUNE: u16 = 0x1013;

    fn fake(pid: u16) -> FakeDevice {
        let (frame, _, _) = by_pid(pid).unwrap().p25().unwrap();
        let f = FakeDevice::new(frame);
        f.answer(0x0c, 0x82, &[1, 1, 50]);
        f.answer(0x0c, 0x85, &[1, 1, 0, 7, 0, 0, 0, 0, 1]);
        f.answer(0x0c, 0x92, &[1, 1, 0]);
        f.answer(0x0c, 0x95, &[1, 1, 0]);
        f.answer(0x0c, 0x93, &[1, 1, 0, 100]);
        f.answer(0x0c, 0x97, &[1, 0]);
        f.answer(0x0c, 0x9b, &[1, 0]);
        f.answer(0x0c, 0x86, &[1, 5, 67]);
        f.answer(0x0c, 0x9c, &[1, 1]);
        f.answer(0x00, 0xd3, &[0]);
        f
    }

    fn ok(host: &mut FakeHost, line: &str) -> String {
        let r = run(host, line);
        assert!(r.result.is_ok(), "{line}: {:?}", r.result);
        r.out
    }

    #[test]
    fn shows_the_settings() {
        let f = fake(V4);
        let mut host = FakeHost::new(vec![(found(V4, 1), f.clone())]);
        assert_eq!(ok(&mut host, "sensitivity"), "left   50\nright  50\n");
        assert_eq!(ok(&mut host, "deadzone right"), "7\n");
        assert_eq!(ok(&mut host, "circularity"), "standard\n");
        assert_eq!(
            ok(&mut host, "trigger"),
            "left   analog 0..100\nright  analog 0..100\n"
        );
        assert_eq!(ok(&mut host, "ignore-diagonals"), "off\n");
        assert_eq!(ok(&mut host, "socd"), "neutral\n");
        assert_eq!(ok(&mut host, "vibration"), "67 %\n");
        assert_eq!(ok(&mut host, "usb-mode"), "hid\n");
        // Every request went out in report 10, and only reads.
        assert!(f.frames().iter().all(|fr| fr.bytes[0] == 10));
        assert!(f.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    #[test]
    fn reads_before_it_writes() {
        let f = fake(V4);
        f.remember_writes(true);
        let mut host = FakeHost::new(vec![(found(V4, 1), f.clone())]);
        assert_eq!(ok(&mut host, "sensitivity left 40"), "was: 50\n");
        assert_eq!(
            f.sent_lines(),
            [
                "0c/82 [new] n=3 010100",
                "0c/02 [new] n=3 010128",
                "0c/82 [new] n=3 010100"
            ]
        );

        f.clear_log();
        assert_eq!(ok(&mut host, "deadzone left 10"), "was: 7\n");
        assert_eq!(f.sent_lines()[1], "0c/05 [new] n=9 0101000a0000000001");

        f.clear_log();
        f.answer(0x0c, 0x95, &[1, 2, 1]);
        f.answer(0x0c, 0x96, &[1, 2, 30, 1]);
        assert_eq!(
            ok(&mut host, "trigger right digital 30 rapid"),
            "was: digital at 30, rapid trigger\n"
        );
        assert_eq!(
            f.sent_lines()[2..4],
            ["0c/15 [new] n=3 010201", "0c/16 [new] n=4 01021e01"]
        );

        f.clear_log();
        assert_eq!(ok(&mut host, "socd up"), "was: neutral\n");
        assert_eq!(f.sent_lines()[1], "0c/1b [new] n=2 0104");

        f.clear_log();
        f.answer(0x0c, 0x86, &[1, 5, 42]);
        assert_eq!(ok(&mut host, "vibration 42"), "was: 42 %\n");
        assert_eq!(f.sent_lines().len(), 12);
        assert_eq!(f.sent_lines()[4], "0c/06 [new] n=3 01052a");

        f.clear_log();
        assert_eq!(
            ok(&mut host, "usb-mode xinput"),
            "was: hid\nthe controller reconnects in xinput mode\n"
        );
        assert_eq!(f.sent_lines(), ["00/d3 [new] n=1 00", "00/53 [new] n=1 02"]);
    }

    #[test]
    fn refuses_bad_arguments_before_io() {
        let f = fake(V4);
        let mut host = FakeHost::new(vec![(found(V4, 1), f.clone())]);
        for line in [
            "sensitivity up 40",
            "sensitivity left 101",
            "deadzone left x",
            "circularity round",
            "trigger left analog 50 40",
            "trigger left digital",
            "trigger left digital 30 fast",
            "socd maybe",
            "vibration 101",
            "vibration strong",
            "ignore-diagonals yes",
            "usb-mode ps5",
            "calibration now",
        ] {
            let r = run(&mut host, line);
            assert!(
                matches!(r.result, Err(CliError::Usage(_))),
                "{line}: {:?}",
                r.result
            );
        }
        assert!(f.sent().is_empty());
    }

    #[test]
    fn the_kitsune_has_socd_and_the_safe_mode() {
        let f = fake(KITSUNE);
        let mut host = FakeHost::new(vec![(found(KITSUNE, 1), f.clone())]);
        let help = ok(&mut host, "1 help");
        assert!(help.contains("socd [neutral"), "{help}");
        assert!(help.contains("safe-mode [on | off]"), "{help}");
        for absent in ["sensitivity", "vibration", "usb-mode", "calibration"] {
            assert!(!help.contains(absent), "{absent}: {help}");
        }
        assert_eq!(ok(&mut host, "safe-mode"), "off\n");
        f.remember_writes(true);
        assert_eq!(ok(&mut host, "safe-mode on"), "was: off\n");
        assert_eq!(f.sent_lines()[2], "0c/1c [new] n=2 0100");
        assert!(f.frames().iter().all(|fr| fr.bytes[0] == 4));
        let r = run(&mut host, "sensitivity");
        assert!(r.result.is_err());
    }
}
