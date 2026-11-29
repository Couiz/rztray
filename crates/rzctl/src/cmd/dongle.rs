//! Indicator LEDs: `leds` (the dongle's three LEDs, or its single one) and
//! `indicator` (a keyboard's indicator LED).

use rzproto::cap::dongle::{self, IndicatorMode};
use rzproto::catalog::{Cap, DongleLedKind};
use rzproto::{CapKind, LedMode, Session};

use super::{line, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "leds",
        cap: Some(CapKind::DongleLeds),
        args: "[MODE MODE MODE]",
        help: |c| match c {
            Some(Cap::DongleLeds {
                kind: DongleLedKind::Single0710,
            }) => format!("the dongle's LED, one MODE: {}", indicator_names()),
            _ => "dongle LEDs: off battery link polling dpi".into(),
        },
        run,
    },
    Verb {
        name: "indicator",
        cap: Some(CapKind::IndicatorLed),
        args: "[MODE]",
        help: |_| format!("indicator LED: {}", indicator_names()),
        run: indicator,
    },
];

fn show(l: [LedMode; 3]) -> String {
    l.map(LedMode::name).join(" ")
}

fn parse(s: &str) -> CliResult<LedMode> {
    match LedMode::NAMES.iter().find(|(n, _)| *n == s) {
        Some(&(_, m)) => Ok(m),
        None => usage(format!("unknown LED mode: {s}")),
    }
}

fn indicator_names() -> String {
    IndicatorMode::NAMES.map(|(n, _)| n).join(" ")
}

fn parse_indicator(s: &str) -> CliResult<IndicatorMode> {
    match IndicatorMode::NAMES.iter().find(|(n, _)| *n == s) {
        Some(&(_, m)) => Ok(m),
        None => usage(format!(
            "unknown indicator mode: {s} (one of {})",
            indicator_names()
        )),
    }
}

fn single(s: &Session) -> bool {
    matches!(
        s.has(CapKind::DongleLeds),
        Some(Cap::DongleLeds {
            kind: DongleLedKind::Single0710
        })
    )
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if single(s) {
        return led(s, args, io);
    }
    match args {
        [] => outln!(io, "{}", show(dongle::leds(s)?)),
        [a, b, c] => {
            let leds = [parse(a)?, parse(b)?, parse(c)?];
            was(s, io, dongle::leds, show)?;
            dongle::set_leds(s, leds)?;
        }
        _ => return wrong("leds", args),
    }
    Ok(())
}

/// `leds` on a dongle with one LED.
fn led(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", dongle::led(s)?.name()),
        [m] => {
            let mode = parse_indicator(m)?;
            was(s, io, dongle::led, IndicatorMode::name)?;
            dongle::set_led(s, mode)?;
        }
        _ => return wrong("leds", args),
    }
    Ok(())
}

fn indicator(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", dongle::indicator(s)?.name()),
        [m] => {
            let mode = parse_indicator(m)?;
            was(s, io, dongle::indicator, IndicatorMode::name)?;
            dongle::set_indicator(s, mode)?;
        }
        _ => return wrong("indicator", args),
    }
    Ok(())
}

/// The status lines of the indicator LEDs.
pub fn status(s: &mut Session, io: &mut Io) {
    if s.has(CapKind::DongleLeds).is_some() {
        if single(s) {
            line(io, "dongle led", dongle::led(s), IndicatorMode::name);
        } else {
            line(io, "dongle leds", dongle::leds(s), show);
        }
    }
    if s.has(CapKind::IndicatorLed).is_some() {
        line(
            io,
            "indicator led",
            dongle::indicator(s),
            IndicatorMode::name,
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::io::fake::FakeDevice;

    fn ok(host: &mut FakeHost, line: &str) -> String {
        let r = run(host, line);
        if let Err(e) = r.result {
            panic!("{line}: {e:?}");
        }
        r.out
    }

    #[test]
    fn keyboard_indicator_led() {
        // BlackWidow V4 Pro 75% (untested, indicator LED).
        let fake = FakeDevice::default();
        fake.answer(0x07, 0x90, &[1]);
        let mut h = FakeHost::new(vec![(found(0x02b3, 1), fake.clone())]);
        assert_eq!(ok(&mut h, "indicator"), "connection\n");
        fake.remember_writes(true);
        fake.clear_log();
        assert_eq!(ok(&mut h, "indicator battery"), "was: connection\n");
        assert_eq!(
            fake.sent_lines(),
            [
                "07/90 [new] n=1 00",
                "07/10 [new] n=1 02",
                "07/90 [new] n=1 00",
            ]
        );
        let out = ok(&mut h, "status");
        assert!(out.contains("\nindicator led  battery\n"), "{out}");
        // There is no off; a wrong word sends nothing.
        fake.clear_log();
        let r = run(&mut h, "indicator off");
        assert!(matches!(r.result, Err(CliError::Usage(_))));
        assert!(fake.sent().is_empty());
        let out = ok(&mut h, "1 help");
        assert!(
            out.contains("indicator [MODE]             indicator LED: connection battery warning"),
            "{out}"
        );
    }
}
