//! The Hanbo AIO cooler: `aio`.
//!
//! The liquid temperature and the pump and fan speeds, read when asked;
//! the pump and fan modes the firmware holds, each with a duty cycle; the
//! LED effects the pump cap and the fans store, and their brightness. No
//! curves: those are Synapse's, run from the host. The cooler is untested,
//! so each setting is read (and printed) before it is written, and read
//! back after.

use rzproto::cap::aio::{self, Cooling, Direction, LedEffect, LedMode, Params, Part};
use rzproto::catalog::Cap;
use rzproto::{CapKind, Rgb, Session};

use super::{line, parse_percent, was, wrong, Verb};
use crate::{failed, outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "aio",
    cap: Some(CapKind::Aio),
    args: "[pump | fans [MODE [PERCENT]] | leds pump|fans [EFFECT] | brightness [pump|fans] [PERCENT]]",
    help: aio_help,
    run: run_aio,
}];

const EFFECTS: &str = "off, static RRGGBB, breathing [RRGGBB], spectrum, wave [cw|ccw], \
                       wheel [cw|ccw] or fire";

fn mode_names(p: &Params) -> String {
    p.modes.iter().map(|m| m.name).collect::<Vec<_>>().join(" ")
}

fn aio_help(c: Option<&Cap>) -> String {
    let Some(p) = c.and_then(Params::of) else {
        return "liquid temperature, pump and fan modes, LEDs".into();
    };
    format!(
        "the cooler: liquid temperature, speeds, LEDs and errors. pump or fans \
         MODE: {}, with a duty cycle PERCENT of {}..{}% (rzctl's own limit, \
         not the firmware's; without it the current one, refused when the \
         cooler reports one outside the range). leds pump|fans EFFECT: {EFFECTS}. brightness 0..{}, \
         both parts without one",
        mode_names(&p),
        p.min_duty(),
        p.max_duty(),
        aio::MAX
    )
}

fn led_line(io: &mut Io, s: &mut Session, part: Part) {
    let label = match part {
        Part::Pump => "pump LEDs",
        Part::Fans => "fan LEDs",
    };
    line(io, label, aio::leds(s, part), |l| l.effect.to_string());
}

fn brightness_text(b: aio::Brightness) -> String {
    format!("pump {}, fans {}", b.pump, b.fans)
}

/// Every reading of the cooler, one line each; also `status`.
pub fn status(s: &mut Session, io: &mut Io) {
    let Ok(p) = aio::params(s) else {
        return;
    };
    let pump = aio::pump(s);
    match &pump {
        Ok(v) => outln!(io, "{:<15}{}", "liquid", aio::celsius(v.liquid)),
        Err(e) => outln!(io, "{:<15}? ({e})", "liquid"),
    }
    line(io, "pump", pump, |v| v.describe(&p));
    line(io, "fans", aio::fans(s), |v| v.describe(&p));
    led_line(io, s, Part::Pump);
    led_line(io, s, Part::Fans);
    line(io, "brightness", aio::brightness(s), brightness_text);
    line(io, "errors", aio::errors(s), |e| e.to_string());
    line(io, "device", aio::info(s), |i| i.describe(false));
}

fn part(w: &str) -> Option<Part> {
    match w {
        "pump" => Some(Part::Pump),
        "fans" | "fan" => Some(Part::Fans),
        _ => None,
    }
}

fn run_aio(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let p = aio::params(s)?;
    match args {
        [] => {
            status(s, io);
            Ok(())
        }
        ["leds", w, effect @ ..] => match part(w) {
            Some(part) => leds(s, part, effect, io),
            None => wrong("aio", args),
        },
        ["brightness", rest @ ..] => brightness(s, rest, io),
        [w, rest @ ..] => match part(w) {
            Some(part) => cooling(s, &p, part, rest, io),
            None => wrong("aio", args),
        },
    }
}

fn cooling(s: &mut Session, p: &Params, part: Part, args: &[&str], io: &mut Io) -> CliResult {
    let (mode, duty) = match args {
        [] => {
            match part {
                Part::Pump => {
                    let v = aio::pump(s)?;
                    outln!(io, "{}", v.describe(p));
                    outln!(io, "liquid {}", aio::celsius(v.liquid));
                }
                Part::Fans => {
                    let v = aio::fans(s)?;
                    outln!(io, "{}", v.describe(p));
                }
            }
            return Ok(());
        }
        [m] => (*m, None),
        [m, d] => (*m, Some(*d)),
        _ => return wrong("aio", args),
    };
    let Some(m) = p.mode(mode) else {
        return usage(format!(
            "unknown {part} mode: {mode} (one of {})",
            mode_names(p)
        ));
    };
    let duty = match duty {
        Some(d) => {
            let d = parse_percent(d)?;
            if !p.duty.contains(d) {
                return usage(format!(
                    "invalid duty cycle: {d}% ({}..{}%)",
                    p.min_duty(),
                    p.max_duty()
                ));
            }
            Some(d)
        }
        None => None,
    };
    // Without a duty, the mode keeps the one set now, never another.
    let now = aio::cooling(s, part)?;
    outln!(io, "was: {}", p.describe(now));
    let duty = match duty {
        Some(d) => d,
        None if p.duty.contains(now.duty) => now.duty,
        None => {
            return failed(format!(
                "the {part} reports a duty cycle of {}%, outside {}..{}%: \
                 give the duty with the mode",
                now.duty,
                p.min_duty(),
                p.max_duty()
            ))
        }
    };
    aio::set_cooling(s, part, Cooling { mode: m.id, duty })?;
    Ok(())
}

fn parse_color(w: &str) -> CliResult<Rgb> {
    w.parse().or_else(|e: String| usage(e))
}

fn parse_direction(w: Option<&&str>) -> CliResult<Direction> {
    match w.copied() {
        None | Some("cw" | "clockwise") => Ok(Direction::Clockwise),
        Some("ccw" | "anticlockwise" | "counterclockwise") => Ok(Direction::Anticlockwise),
        Some(w) => usage(format!("invalid direction: {w} (cw or ccw)")),
    }
}

/// The effect `args` name.
fn parse_effect(args: &[&str]) -> CliResult<LedEffect> {
    let bad = || {
        usage(format!(
            "unknown LED effect: {} (one of {EFFECTS})",
            args.join(" ")
        ))
    };
    let Some((name, rest)) = args.split_first() else {
        return bad();
    };
    let Some(mode) = LedMode::parse(name) else {
        return bad();
    };
    let mut e = LedEffect::plain(mode);
    match (mode, rest) {
        (LedMode::Static, [c]) => e.color = Some(parse_color(c)?),
        (LedMode::Breathing, [] | ["random"]) => {}
        (LedMode::Breathing, [c]) => e.color = Some(parse_color(c)?),
        (LedMode::Wave | LedMode::Wheel, [] | [_]) => e.direction = parse_direction(rest.first())?,
        (LedMode::Off | LedMode::Spectrum | LedMode::Fire, []) => {}
        _ => return bad(),
    }
    Ok(e)
}

fn leds(s: &mut Session, part: Part, args: &[&str], io: &mut Io) -> CliResult {
    if args.is_empty() {
        let l = aio::leds(s, part)?;
        outln!(io, "{}", l.effect);
        return Ok(());
    }
    let want = parse_effect(args)?;
    was(s, io, |s| aio::leds(s, part), |l| l.effect.to_string())?;
    aio::set_leds(s, part, want)?;
    Ok(())
}

fn brightness(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (parts, value): (&[Part], _) = match args {
        [] => {
            outln!(io, "{}", brightness_text(aio::brightness(s)?));
            return Ok(());
        }
        [w] if part(w).is_none() => (&Part::ALL, *w),
        [w] => {
            let part = part(w).expect("a part");
            outln!(io, "{}", aio::brightness(s)?.of(part));
            return Ok(());
        }
        [w, v] => match part(w) {
            Some(Part::Pump) => (&[Part::Pump], *v),
            Some(Part::Fans) => (&[Part::Fans], *v),
            None => return wrong("aio", args),
        },
        _ => return wrong("aio", args),
    };
    let value = parse_percent(value)?;
    if value > aio::MAX {
        return usage(format!("invalid brightness: {value} (0..{})", aio::MAX));
    }
    was(s, io, aio::brightness, brightness_text)?;
    for &part in parts {
        aio::set_brightness(s, part, value)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rzproto::catalog::Guid;
    use rzproto::io::fake::FakeHid;
    use rzproto::proto::aio64::cmd;
    use rzproto::proto::aio64::fake::FakeAio;
    use rzproto::{Collection, DeviceInfo, FeatureIo, Found, Link, Session};

    use crate::testing::Ran;
    use crate::{CliError, Host, Io};

    /// The cooler on its 65-byte output and input collection, MI_00.
    fn found() -> Found {
        Found {
            info: rzproto::catalog::by_pid(0x0f35),
            pid: 0x0f35,
            link: Link::Wired,
            container: Some(Guid(9)),
            collections: vec![Collection {
                path: r"\\?\hid#vid_1532&pid_0f35&mi_00#9#{x}".into(),
                mi: Some(0),
                col: None,
                usage_page: 0xff00,
                usage: 1,
                input_len: 65,
                output_len: 65,
                feature_len: 0,
            }],
            shared: None,
        }
    }

    struct AioHost(FakeHid, Found);

    impl Host for AioHost {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            Ok(vec![self.1.clone()])
        }

        fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
            let hid = self.0.clone();
            Session::open_shaped(found, info, &mut |_, _| {
                Ok(Box::new(hid.clone()) as Box<dyn FeatureIo>)
            })
        }
    }

    fn run_on(host: &mut AioHost, line: &str) -> Ran {
        let argv: Vec<&str> = line.split_whitespace().collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = crate::run(
            host,
            &mut Io {
                out: &mut out,
                err: &mut err,
            },
            &argv,
        );
        Ran {
            result,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    fn host() -> (AioHost, FakeAio) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let aio = FakeAio::new();
        let mut found = found();
        // Independent fake coolers must not share read-before-write state:
        // another test's failed read can revoke this host's permission.
        found.container = Some(Guid(u128::from(NEXT.fetch_add(1, Ordering::Relaxed))));
        (AioHost(aio.hid.clone(), found), aio)
    }

    fn ok(host: &mut AioHost, line: &str) -> Ran {
        let r = run_on(host, line);
        assert!(r.result.is_ok(), "{line}: {:?}", r.result);
        r
    }

    #[test]
    fn shows_everything() {
        let (mut host, aio) = host();
        let r = ok(&mut host, "aio");
        assert_eq!(
            r.out,
            "liquid         31.5 °C\n\
             pump           normal, 50 % (runs at 49 %), 2412 rpm\n\
             fans           quiet, 20 % (runs at 21 %), 840 rpm, 2 fans\n\
             pump LEDs      static 00ff00\n\
             fan LEDs       static 00ff00\n\
             brightness     pump 80, fans 60\n\
             errors         none\n\
             device         firmware 1.2.3, hardware 2.0.1, 360 mm, id XX0000A00000004\n"
        );
        assert!(aio
            .sent()
            .iter()
            .all(|(c, _)| rzproto::proto::aio64::is_read(*c)));

        // The status of the cooler is the same, after its connection.
        let r = ok(&mut host, "cooler status");
        assert!(
            r.out
                .starts_with("connection     wired\nliquid         31.5 °C\n"),
            "{}",
            r.out
        );
        assert!(!r.out.contains("firmware  "), "{}", r.out);
    }

    #[test]
    fn sets_pump_and_fans() {
        let (mut host, aio) = host();
        let r = ok(&mut host, "aio pump");
        assert_eq!(
            r.out,
            "normal, 50 % (runs at 49 %), 2412 rpm\nliquid 31.5 °C\n"
        );

        aio.clear_log();
        // A mode alone keeps the duty set now.
        let r = ok(&mut host, "aio pump performance");
        assert_eq!(r.out, "was: normal, 50 %\n");
        assert_eq!(aio.sent_lines(), ["12", "14 0332", "12"]);

        aio.clear_log();
        let r = ok(&mut host, "aio fans normal 65%");
        assert_eq!(r.out, "was: quiet, 20 %\n");
        assert_eq!(aio.sent_lines(), ["20", "22 0241", "20"]);

        aio.clear_log();
        for line in [
            "aio pump turbo",
            "aio pump quiet 10",
            "aio pump quiet 101",
            "aio fans quiet 30 more",
            "aio radiator",
        ] {
            let r = run_on(&mut host, line);
            assert!(
                matches!(r.result, Err(CliError::Usage(_))),
                "{line}: {:?}",
                r.result
            );
        }
        assert!(aio.sent().is_empty());
    }

    #[test]
    fn mode_alone_refuses_a_duty_out_of_range() {
        let (mut host, aio) = host();
        for duty in [0, 19] {
            aio.set(cmd::PUMP_STATE, &[1, 2, 2, 31, 5, 0x09, 0x6c, duty, 49]);
            aio.clear_log();
            let r = run_on(&mut host, "aio pump performance");
            let Err(CliError::Failed(msg)) = &r.result else {
                panic!("duty {duty}: {:?}", r.result);
            };
            assert!(msg.contains(&format!("{duty}%")), "{msg}");
            assert_eq!(aio.sent_lines(), ["12"], "duty {duty}: read only");
        }
        // A duty past 100 % is not a read at all: the decoder refuses it.
        aio.set(cmd::PUMP_STATE, &[1, 2, 2, 31, 5, 0x09, 0x6c, 101, 49]);
        aio.clear_log();
        let r = run_on(&mut host, "aio pump performance");
        let Err(CliError::Device(e)) = &r.result else {
            panic!("duty 101: {:?}", r.result);
        };
        assert!(e.to_string().contains("101, past 100"), "{e}");
        assert_eq!(aio.sent_lines(), ["12"], "duty 101: read only");
        aio.set(cmd::PUMP_STATE, &[1, 2, 2, 31, 5, 0x09, 0x6c, 19, 49]);
        // With the duty given, the mode is set.
        aio.clear_log();
        ok(&mut host, "aio pump performance 40");
        assert_eq!(aio.sent_lines(), ["12", "14 0328", "12"]);
    }

    #[test]
    fn sets_leds() {
        let (mut host, aio) = host();
        let r = ok(&mut host, "aio leds pump");
        assert_eq!(r.out, "static 00ff00\n");

        aio.clear_log();
        let r = ok(&mut host, "aio leds fans wave ccw");
        assert_eq!(r.out, "was: static 00ff00\n");
        assert_eq!(aio.sent_lines(), ["42", "82", "40 01000002", "42"]);
        let r = ok(&mut host, "aio leds fans");
        assert_eq!(r.out, "wave anticlockwise\n");

        aio.clear_log();
        ok(&mut host, "aio leds pump static ff8000");
        let lines = aio.sent_lines();
        assert!(lines[2].starts_with("32 04000000010080ff00"), "{lines:?}");
        ok(&mut host, "aio leds pump breathing");
        ok(&mut host, "aio leds pump off");
        let r = ok(&mut host, "aio leds pump");
        assert_eq!(r.out, "off\n");

        aio.clear_log();
        for line in [
            "aio leds pump static",
            "aio leds pump spectrum 00ff00",
            "aio leds pump wave up",
            "aio leds pump rainbow",
            "aio leds radiator off",
        ] {
            let r = run_on(&mut host, line);
            assert!(
                matches!(r.result, Err(CliError::Usage(_))),
                "{line}: {:?}",
                r.result
            );
        }
        assert!(aio.sent().is_empty());
    }

    #[test]
    fn sets_brightness() {
        let (mut host, aio) = host();
        assert_eq!(ok(&mut host, "aio brightness").out, "pump 80, fans 60\n");
        assert_eq!(ok(&mut host, "aio brightness fans").out, "60\n");

        aio.clear_log();
        let r = ok(&mut host, "aio brightness 40");
        assert_eq!(r.out, "was: pump 80, fans 60\n");
        assert_eq!(aio.sent_lines(), ["72", "70 0028", "72", "70 0128", "72"]);

        aio.clear_log();
        ok(&mut host, "aio brightness pump 0");
        assert_eq!(aio.sent_lines(), ["72", "70", "72"]);
        assert_eq!(ok(&mut host, "aio brightness").out, "pump 0, fans 40\n");

        let r = run_on(&mut host, "aio brightness 101");
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
    }

    #[test]
    fn help_lists_the_verb() {
        let (mut host, aio) = host();
        let r = ok(&mut host, "1 help");
        assert!(r.out.contains("aio [pump | fans"), "{}", r.out);
        assert!(
            r.out.contains("quiet normal performance") && r.out.contains("20..100%"),
            "{}",
            r.out
        );
        assert!(r.out.contains("status"), "{}", r.out);
        assert!(!r.out.contains("raw "), "{}", r.out);
        assert!(aio.hid.sent().is_empty());
    }
}
