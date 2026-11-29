//! Chair haptics: `haptics`.
//!
//! On or off and the intensity level the firmware keeps (16/25). Every
//! chair is untested, so the setting is read (and printed) before it is
//! written, and read back after.

use rzproto::cap::haptics::{self, Haptics, Params};
use rzproto::{CapKind, Session};

use super::{parse_num, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "haptics",
    cap: Some(CapKind::Haptics),
    args: "[on | off | LEVEL]",
    help: |c| match c.and_then(Params::of) {
        Some(p) => format!(
            "haptic feedback on or off, or its intensity level {}..{} (a level \
             number, higher is stronger; turns it on)",
            p.min_level(),
            p.max_level()
        ),
        None => "haptic feedback and its intensity".into(),
    },
    run: run_haptics,
}];

fn run_haptics(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let p = haptics::params(s)?;
    let want = match args {
        [] => {
            let h = haptics::haptics(s)?;
            outln!(io, "{}", p.describe(h));
            return Ok(());
        }
        // On and off keep the level, so they read it on every device.
        [w @ ("on" | "off")] => {
            let now = haptics::haptics(s)?;
            if !s.is_verified() {
                outln!(io, "was: {}", p.describe(now));
            }
            Haptics {
                on: *w == "on",
                level: now.level,
            }
        }
        [level] => {
            let level: u8 = parse_num(level, "haptic level")?;
            if !p.levels.contains(level) {
                return usage(format!(
                    "invalid haptic level: {level} ({}..{}, or off)",
                    p.min_level(),
                    p.max_level()
                ));
            }
            was(s, io, haptics::haptics, |h| p.describe(h))?;
            Haptics { on: true, level }
        }
        _ => return wrong("haptics", args),
    };
    haptics::set_haptics(s, want)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::io::fake::FakeDevice;

    /// The Soma Sensa HD Haptics, on its dongle.
    const SENSA: u16 = 0x0f6d;

    fn fake() -> FakeDevice {
        let f = FakeDevice::default();
        f.answer(0x16, 0xa5, &[1, 4]);
        f
    }

    #[test]
    fn shows_and_sets_the_level() {
        let f = fake();
        let mut host = FakeHost::new(vec![(found(SENSA, 1), f.clone())]);
        let r = run(&mut host, "haptics");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "on, level 4 of 1..6\n");

        f.clear_log();
        f.remember_writes(true);
        let r = run(&mut host, "haptics off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: on, level 4 of 1..6\n");
        assert_eq!(
            f.sent_lines(),
            [
                "16/a5 [new] n=2 0000",
                "16/25 [new] n=2 0004",
                "16/a5 [new] n=2 0000"
            ]
        );

        f.clear_log();
        let r = run(&mut host, "haptics 6");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: off, level 4 of 1..6\n");
        assert_eq!(f.sent_lines()[1], "16/25 [new] n=2 0106");

        f.clear_log();
        for line in ["haptics 0", "haptics 7", "haptics loud", "haptics on 3"] {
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
    fn help_names_the_levels() {
        let f = fake();
        let mut host = FakeHost::new(vec![(found(SENSA, 1), f.clone())]);
        let r = run(&mut host, "1 help");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(r.out.contains("haptics [on | off | LEVEL]"), "{}", r.out);
        assert!(r.out.contains("intensity level 1..6"), "{}", r.out);
        assert!(!r.out.contains('%'), "{}", r.out);
        assert!(f.sent().is_empty());
    }
}
