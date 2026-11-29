//! ARGB controllers: `argb`, `argb-leds`, `argb-color`, `argb-frame`,
//! `argb-detect`.
//!
//! Ports are numbered from 1, as on the controller. A port's stored
//! effects other than a plain colour are the `effect` verb's, with
//! `--region port-N`. `argb-frame` sets per-LED colours once (the
//! controller keeps showing them); nothing is animated from here.
//!
//! Every controller is untested, so each setting is read (and printed)
//! before it is written, and read back after.

use rzproto::cap::argb;
use rzproto::catalog::Cap;
use rzproto::{CapKind, Effect, Rgb, Session};

use super::{line, on_off, parse_num, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "argb",
        cap: Some(CapKind::Argb),
        args: "",
        help: |_| {
            "the ports: LED counts, detected strips, power protection, each port's effect".into()
        },
        run: show_all,
    },
    Verb {
        name: "argb-leds",
        cap: Some(CapKind::Argb),
        args: "[N,N,... | PORT N]",
        help: |c| {
            format!(
                "the LED count of every port, or of one{}",
                match c {
                    Some(Cap::Argb { ports, .. }) => format!(" (ports 1..{ports})"),
                    _ => String::new(),
                }
            )
        },
        run: leds,
    },
    Verb {
        name: "argb-color",
        cap: Some(CapKind::Argb),
        args: "PORT|all RRGGBB|off",
        help: |_| "a static colour on a port or on all of them (stored)".into(),
        run: color,
    },
    Verb {
        name: "argb-frame",
        cap: Some(CapKind::Argb),
        args: "COLORS...",
        help: |_| {
            "per-LED colours, sent once: one RRGGBB[,RRGGBB...] per port, spread over its LEDs"
                .into()
        },
        run: frame,
    },
    Verb {
        name: "argb-detect",
        cap: Some(CapKind::Argb),
        args: "[on | off]",
        help: |_| "hardware auto-detection of the strips".into(),
        run: detect,
    },
];

/// The ARGB lines of `status`.
pub fn status(s: &mut Session, io: &mut Io) {
    line(io, "argb leds", argb::led_counts(s), |c| {
        argb::format_counts(&c)
    });
    line(io, "argb power", argb::power_security(s), |p| p.to_string());
}

fn show_all(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("argb", args);
    }
    let n = argb::ports(s)?;
    line(io, "leds", argb::led_counts(s), |c| argb::format_counts(&c));
    line(io, "detected", argb::hw_info(s), |h| {
        argb::format_hw_info(&h)
    });
    line(io, "power", argb::power_security(s), |p| p.to_string());
    line(io, "ext power", argb::external_power(s), |b| {
        if b { "plugged in" } else { "not plugged in" }.into()
    });
    line(io, "auto-detect", argb::auto_detect(s), |b| {
        on_off(b).into()
    });
    for p in 1..=n {
        line(io, &format!("port {p}"), argb::effect(s, p), |e| {
            e.to_string()
        });
    }
    Ok(())
}

fn parse_port(s: &Session, w: &str) -> CliResult<u8> {
    let p = parse_num(w, "port")?;
    argb::port_region(s, p)?;
    Ok(p)
}

/// `60,60,0`: one count per port.
fn parse_counts(w: &str) -> CliResult<Vec<u8>> {
    w.split(',').map(|n| parse_num(n, "LED count")).collect()
}

fn leds(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => {
            outln!(io, "{}", argb::format_counts(&argb::led_counts(s)?));
        }
        [list] => {
            let counts = parse_counts(list)?;
            was(s, io, argb::led_counts, |c| argb::format_counts(&c))?;
            argb::set_led_counts(s, &counts)?;
        }
        [port, n] => {
            let port = parse_port(s, port)?;
            let n: u8 = parse_num(n, "LED count")?;
            // Reads every count first (and prints them): 0f/08 takes all.
            was(s, io, argb::led_counts, |c| argb::format_counts(&c))?;
            argb::set_port_leds(s, port, n)?;
        }
        _ => return wrong("argb-leds", args),
    }
    Ok(())
}

/// `all` or one port.
fn parse_ports(s: &Session, w: &str) -> CliResult<Vec<u8>> {
    if w.eq_ignore_ascii_case("all") {
        return Ok((1..=argb::ports(s)?).collect());
    }
    Ok(vec![parse_port(s, w)?])
}

fn parse_rgb(w: &str) -> CliResult<Rgb> {
    w.parse().or_else(|e: String| usage(e))
}

fn color(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let [which, value] = args else {
        return wrong("argb-color", args);
    };
    let ports = parse_ports(s, which)?;
    let effect = if value.eq_ignore_ascii_case("off") {
        Effect::Off
    } else {
        Effect::Static(parse_rgb(value)?)
    };
    for p in ports {
        let old = argb::effect(s, p)?;
        outln!(io, "port {p} was: {old}");
        argb::set_effect(s, p, &effect)?;
    }
    Ok(())
}

/// `colors` spread over `leds` LEDs in equal parts, in order: one colour
/// fills them all, two give two halves.
pub fn spread(colors: &[Rgb], leds: usize) -> Vec<Rgb> {
    if colors.is_empty() {
        return Vec::new();
    }
    (0..leds).map(|i| colors[i * colors.len() / leds]).collect()
}

fn frame(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let n = argb::ports(s)? as usize;
    if args.len() != n {
        return usage(format!(
            "argb-frame takes one colour list per port ({n}): RRGGBB[,RRGGBB...] each"
        ));
    }
    let lists: Vec<Vec<Rgb>> = args
        .iter()
        .map(|a| a.split(',').map(parse_rgb).collect::<CliResult<Vec<Rgb>>>())
        .collect::<CliResult<_>>()?;
    // The colours go over each port's LED count; the most a port takes
    // when the controller does not say.
    let counts = argb::led_counts(s).ok();
    let max = argb::max_leds(s)? as usize;
    let rows: Vec<Vec<Rgb>> = lists
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let leds = counts
                .as_ref()
                .and_then(|v| v.get(i))
                .map_or(max, |&l| (l as usize).min(max));
            spread(c, leds)
        })
        .collect();
    argb::set_frame(s, &rows)?;
    outln!(
        io,
        "frame set: {}",
        rows.iter()
            .enumerate()
            .map(|(i, r)| format!("port {} {} LEDs", i + 1, r.len()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}

fn detect(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let on = match args {
        [] => {
            outln!(io, "{}", on_off(argb::auto_detect(s)?));
            return Ok(());
        }
        ["on"] => true,
        ["off"] => false,
        _ => return wrong("argb-detect", args),
    };
    was(s, io, argb::auto_detect, |b| on_off(b).into())?;
    argb::set_auto_detect(s, on)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::spread;
    use rzproto::catalog::by_pid;
    use rzproto::io::fake::{FakeDevice, FakeHid};
    use rzproto::session::Via;
    use rzproto::{DeviceInfo, FeatureIo, Found, Rgb, Session};

    use crate::testing::found;
    use crate::{CliError, CliResult, Host, Io};

    /// The wired controller (6 ports of 80 LEDs) on fakes: the 90-byte report on
    /// MI_00 and the frame collection on MI_01.
    struct Argb {
        found: Found,
        main: FakeDevice,
        frames: FakeHid,
    }

    impl Argb {
        fn new() -> Argb {
            let mut found = found(0x0f1f, 1);
            let mut col = found.collections[0].clone();
            col.path = col.path.replace("mi_00", "mi_01");
            col.mi = Some(1);
            col.feature_len = 321;
            found.collections.push(col);
            let main = FakeDevice::default();
            main.answer(
                0x0f,
                0x88,
                &[6, 0x1a, 60, 0x1b, 2, 0x1c, 0, 0x1d, 0, 0x1e, 0, 0x1f, 0],
            );
            main.answer(0x00, 0xb5, &[1, 6, 0, 60, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
            main.answer(0x00, 0xb7, &[1]);
            main.answer(0x0f, 0x82, &[1, 0x1a, 1, 0, 0, 1, 0, 0xff, 0]);
            main.answer(0x00, 0x84, &[0, 0]);
            let frames = FakeHid::features_only();
            frames.lens(321, 0);
            Argb {
                found,
                main,
                frames,
            }
        }
    }

    impl Host for Argb {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            Ok(vec![self.found.clone()])
        }

        fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
            let (main, frames) = (self.main.clone(), self.frames.clone());
            Session::open_shaped(found, info, &mut |c, _| {
                Ok(if c.mi == Some(1) {
                    Box::new(frames.clone()) as Box<dyn FeatureIo>
                } else {
                    Box::new(main.clone())
                })
            })
        }
    }

    fn run(host: &mut Argb, line: &str) -> (CliResult, String) {
        let argv: Vec<&str> = line.split_whitespace().collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let r = crate::run(
            host,
            &mut Io {
                out: &mut out,
                err: &mut err,
            },
            &argv,
        );
        (r, String::from_utf8(out).unwrap())
    }

    fn sent(fake: &FakeDevice) -> Vec<String> {
        let l = fake.sent_lines();
        fake.clear_log();
        l
    }

    #[test]
    fn the_controller_opens_with_its_frame_collection() {
        assert!(by_pid(0x0f1f).is_some());
        let mut host = Argb::new();
        let (r, out) = run(&mut host, "argb");
        assert!(r.is_ok(), "{r:?}");
        for l in [
            "leds           1: 60, 2: 2, 3: 0, 4: 0, 5: 0, 6: 0\n",
            "detected       1: 60, 2: 2, 3: 0, 4: 0, 5: 0, 6: 0 (type 1)\n",
            "power          ok\n",
            "ext power      plugged in\n",
            "auto-detect    off\n",
            "port 1         static 00ff00\n",
            "port 6         static 00ff00\n",
        ] {
            assert!(out.contains(l), "{l}{out}");
        }
        assert!(host.main.sent().iter().all(|r| r.id & 0x80 != 0));
        let (r, out) = run(&mut host, "argb now");
        assert!(matches!(r, Err(CliError::Usage(_))), "{out}");

        let (r, out) = run(&mut host, "lighting-kit status");
        assert!(r.is_ok(), "{r:?}");
        assert!(out.contains("argb leds      1: 60, 2: 2"), "{out}");
        assert!(out.contains("argb power     ok"), "{out}");
    }

    #[test]
    fn led_counts_read_before_writing() {
        let mut host = Argb::new();
        let main = host.main.clone();
        main.clear_log();
        let (r, out) = run(&mut host, "argb-leds");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "1: 60, 2: 2, 3: 0, 4: 0, 5: 0, 6: 0\n");
        sent(&main);

        main.remember_writes(true);
        let (r, out) = run(&mut host, "argb-leds 3 40");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: 1: 60, 2: 2, 3: 0, 4: 0, 5: 0, 6: 0\n");
        let l = sent(&main);
        assert!(
            l.contains(&"0f/08 [new] n=13 061a3c1b021c281d001e001f00".to_string()),
            "{l:?}"
        );

        // Over the limits: refused before anything is written.
        let (r, _) = run(&mut host, "argb-leds 80,80,80,1,0,0");
        assert!(matches!(r, Err(CliError::Device(_))));
        assert!(!sent(&main).iter().any(|l| l.starts_with("0f/08")));
        let (r, _) = run(&mut host, "argb-leds 7 1");
        assert!(matches!(r, Err(CliError::Device(_))));
        let (r, _) = run(&mut host, "argb-leds 1,x");
        assert!(matches!(r, Err(CliError::Usage(_))));
        let (r, _) = run(&mut host, "argb-leds 1 2 3");
        assert!(matches!(r, Err(CliError::Usage(_))));
    }

    #[test]
    fn colors_per_port_and_on_all() {
        let mut host = Argb::new();
        let main = host.main.clone();
        main.remember_writes(true);
        let (r, out) = run(&mut host, "argb-color 2 ff0000");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "port 2 was: static 00ff00\n");
        let l = sent(&main);
        assert!(
            l.contains(&"0f/02 [new] n=9 011b01000001ff0000".to_string()),
            "{l:?}"
        );

        let (r, out) = run(&mut host, "argb-color all off");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out.lines().count(), 6, "{out}");
        let writes: Vec<String> = sent(&main)
            .into_iter()
            .filter(|l| l.starts_with("0f/02"))
            .collect();
        assert_eq!(writes.len(), 6);
        assert_eq!(writes[5], "0f/02 [new] n=6 011f00000000");

        let (r, _) = run(&mut host, "argb-color 0 ff0000");
        assert!(matches!(r, Err(CliError::Device(_))));
        let (r, _) = run(&mut host, "argb-color 1 red");
        assert!(matches!(r, Err(CliError::Usage(_))));
    }

    #[test]
    fn frames_go_once_to_the_frame_collection() {
        let mut host = Argb::new();
        let (main, frames) = (host.main.clone(), host.frames.clone());
        main.remember_writes(true);
        let (r, out) = run(
            &mut host,
            "argb-frame ff0000,0000ff 00ff00 ffffff 000000 000000 000000",
        );
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "frame set: port 1 60 LEDs, port 2 2 LEDs, port 3 0 LEDs, port 4 0 LEDs, \
             port 5 0 LEDs, port 6 0 LEDs\n"
        );
        let sent = frames.sent();
        assert_eq!(sent.len(), 6);
        assert!(sent
            .iter()
            .all(|(v, b)| *v == Via::Feature && b.len() == 321));
        let b = &sent[0].1;
        assert_eq!(&b[..6], &[0, 0x04, 0, 0, 0, 79]);
        assert_eq!(&b[6..9], &[0xff, 0, 0]);
        assert_eq!(&b[6 + 3 * 29..6 + 3 * 30], &[0xff, 0, 0]);
        assert_eq!(&b[6 + 3 * 30..6 + 3 * 31], &[0, 0, 0xff]);
        assert_eq!(&b[6 + 3 * 59..6 + 3 * 60], &[0, 0, 0xff]);
        assert!(b[6 + 3 * 60..].iter().all(|&x| x == 0));
        assert_eq!(&sent[5].1[..2], &[0, 0x84]);

        let (r, _) = run(&mut host, "argb-frame ff0000");
        assert!(matches!(r, Err(CliError::Usage(_))));
        let (r, _) = run(&mut host, "argb-frame 1 2 3 4 5 6");
        assert!(matches!(r, Err(CliError::Usage(_))));
    }

    #[test]
    fn auto_detect_reads_before_writing() {
        let mut host = Argb::new();
        let main = host.main.clone();
        main.answer(0x00, 0xc4, &[1]);
        let (r, out) = run(&mut host, "argb-detect");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "on\n");
        main.remember_writes(true);
        main.clear_log();
        let (r, out) = run(&mut host, "argb-detect off");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: on\n");
        let l = sent(&main);
        assert!(
            l.ends_with(&[
                "00/c4 [new] n=1 00".to_string(),
                "00/44 [new] n=1 00".to_string(),
                "00/c4 [new] n=1 00".to_string()
            ]),
            "{l:?}"
        );
        let (r, _) = run(&mut host, "argb-detect maybe");
        assert!(matches!(r, Err(CliError::Usage(_))));
    }

    #[test]
    fn spreading_colours() {
        let (r, g, b) = (Rgb(1, 0, 0), Rgb(0, 1, 0), Rgb(0, 0, 1));
        assert_eq!(spread(&[r], 3), [r, r, r]);
        assert_eq!(spread(&[r, g], 4), [r, r, g, g]);
        assert_eq!(spread(&[r, g, b], 4), [r, r, g, b]);
        assert_eq!(spread(&[r, g, b], 2), [r, g]);
        assert!(spread(&[r], 0).is_empty());
        assert!(spread(&[], 3).is_empty());
    }
}
