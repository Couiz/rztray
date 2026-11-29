//! Scroll wheel: `scroll` and its settings (`scroll mode free`, `scroll
//! accel on`...).

use rzproto::cap::scroll::{self, format_enabled, format_mode, WheelMode};
use rzproto::catalog::{Cap, ScrollMask};
use rzproto::{CapKind, Session};

use super::{line, on_off, parse_num, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "scroll",
    cap: Some(CapKind::Scroll),
    args: "[SETTING [VALUE]]",
    help: |c| match c {
        Some(Cap::Scroll { features }) => help(*features),
        _ => "scroll wheel settings".into(),
    },
    run,
}];

const V2: [ScrollMask; 3] = [
    ScrollMask::TACTILE_V2,
    ScrollMask::FREE_SPIN_V2,
    ScrollMask::MICRO_V2,
];

fn is_v2(f: ScrollMask) -> bool {
    V2.iter().any(|&b| f.contains(b))
}

/// The settings an entry's scroll features give, for help.
fn help(f: ScrollMask) -> String {
    let mut parts = Vec::new();
    if is_v2(f) {
        let names: Vec<&str> = V2
            .iter()
            .zip(WheelMode::NAMES)
            .filter(|(b, _)| f.contains(**b))
            .map(|(_, (n, _))| n)
            .collect();
        parts.push(format!("mode {}", names.join("|")));
    } else if f.contains(ScrollMask::MODE) {
        parts.push("mode tactile|free".into());
    }
    if is_v2(f) || f.contains(ScrollMask::HAPTIC) {
        parts.push("modes MODE,MODE (what the mode button cycles through)".into());
    }
    if f.contains(ScrollMask::ACCELERATION) {
        parts.push("accel on|off".into());
        parts.push("accel-level N".into());
    }
    if f.contains(ScrollMask::SMART_REEL) {
        parts.push("smart-reel on|off".into());
        parts.push("smart-reel-level N".into());
    }
    format!("scroll wheel: {}", parts.join(", "))
}

fn parse_on_off(v: &str) -> CliResult<bool> {
    match v {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => usage(format!("expected on or off: {v}")),
    }
}

fn parse_mode(v: &str) -> CliResult<WheelMode> {
    WheelMode::NAMES
        .iter()
        .find(|(n, _)| *n == v)
        .map(|&(_, m)| m)
        .map_or_else(|| usage(format!("unknown scroll mode: {v}")), Ok)
}

/// Modes as `tactile,free` or `tactile free`.
fn parse_modes(args: &[&str]) -> CliResult<Vec<WheelMode>> {
    args.iter()
        .flat_map(|a| a.split(','))
        .filter(|w| !w.is_empty())
        .map(parse_mode)
        .collect()
}

fn show_flag(on: bool) -> String {
    on_off(on).into()
}

/// Every scroll setting of the entry, one line each.
pub fn status(s: &mut Session, io: &mut Io) -> CliResult {
    let f = scroll::features(s)?;
    if is_v2(f) || f.contains(ScrollMask::MODE) {
        line(io, "scroll mode", scroll::mode(s), format_mode);
    }
    if is_v2(f) || f.contains(ScrollMask::HAPTIC) {
        line(io, "mode button", scroll::enabled_modes(s), format_enabled);
    }
    if f.contains(ScrollMask::ACCELERATION) {
        line(io, "acceleration", scroll::acceleration(s), show_flag);
        line(io, "accel level", scroll::acceleration_level(s), |l| {
            l.to_string()
        });
    }
    if f.contains(ScrollMask::SMART_REEL) {
        line(io, "smart reel", scroll::smart_reel(s), show_flag);
        line(io, "reel level", scroll::smart_reel_level(s), |l| {
            l.to_string()
        });
    }
    Ok(())
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => status(s, io)?,
        ["mode"] => outln!(io, "{}", format_mode(scroll::mode(s)?)),
        ["mode", m] => {
            let m = parse_mode(m)?;
            was(s, io, scroll::mode, format_mode)?;
            scroll::set_mode(s, m)?;
        }
        ["modes"] => outln!(io, "{}", format_enabled(scroll::enabled_modes(s)?)),
        ["modes", list @ ..] => {
            let modes = parse_modes(list)?;
            was(s, io, scroll::enabled_modes, format_enabled)?;
            scroll::set_enabled_modes(s, &modes)?;
        }
        ["accel"] => outln!(io, "{}", show_flag(scroll::acceleration(s)?)),
        ["accel", v] => {
            let on = parse_on_off(v)?;
            was(s, io, scroll::acceleration, show_flag)?;
            scroll::set_acceleration(s, on)?;
        }
        ["accel-level"] => outln!(io, "{}", scroll::acceleration_level(s)?),
        ["accel-level", v] => {
            let level = parse_num(v, "level")?;
            was(s, io, scroll::acceleration_level, |l| l.to_string())?;
            scroll::set_acceleration_level(s, level)?;
        }
        ["smart-reel"] => outln!(io, "{}", show_flag(scroll::smart_reel(s)?)),
        ["smart-reel", v] => {
            let on = parse_on_off(v)?;
            was(s, io, scroll::smart_reel, show_flag)?;
            scroll::set_smart_reel(s, on)?;
        }
        ["smart-reel-level"] => outln!(io, "{}", scroll::smart_reel_level(s)?),
        ["smart-reel-level", v] => {
            let level = parse_num(v, "level")?;
            was(s, io, scroll::smart_reel_level, |l| l.to_string())?;
            scroll::set_smart_reel_level(s, level)?;
        }
        _ => return wrong("scroll", args),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::catalog::Status;
    use rzproto::io::fake::FakeDevice;
    use rzproto::DeviceInfo;

    /// An untested catalog mouse whose scroll features include `bits`.
    fn mouse(bits: ScrollMask) -> &'static DeviceInfo {
        rzproto::catalog::all()
            .find(|d| {
                d.status == Status::FromSynapse
                    && d.iface().is_some()
                    && d.has(|c| matches!(c, Cap::Scroll { features } if features.contains(bits)))
            })
            .expect("the catalog has a mouse with these scroll features")
    }

    fn host(info: &DeviceInfo) -> (FakeHost, FakeDevice) {
        let fake = FakeDevice::default();
        fake.set_link(info.link);
        (
            FakeHost::new(vec![(found(info.pid, 1), fake.clone())]),
            fake,
        )
    }

    fn ids(fake: &FakeDevice) -> Vec<(u8, u8)> {
        fake.sent().iter().map(|r| (r.class, r.id)).collect()
    }

    #[test]
    fn v2_mode_reads_enables_and_sets() {
        let info = mouse(ScrollMask::MICRO_V2);
        let (mut host, fake) = host(info);
        fake.answer(0x02, 0xb0, &[1, 0]);
        fake.answer(0x15, 0x8b, &[1, 3]);
        fake.remember_writes(true);
        let r = run(&mut host, "scroll mode micro");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: tactile\n");
        assert_eq!(
            ids(&fake),
            [
                (0x02, 0xb0),
                (0x15, 0x8b),
                (0x15, 0x0b),
                (0x02, 0x30),
                (0x15, 0x8b),
                (0x02, 0xb0),
            ]
        );
        // Micro is the current mode: leaving it out moves the wheel to
        // tactile.
        fake.clear_log();
        let r = run(&mut host, "scroll modes tactile,free");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: tactile,free,micro\n");
        assert_eq!(
            fake.sent_lines()[1..4],
            [
                "02/b0 [new] n=2 0100",
                "15/0b [new] n=2 0103",
                "02/30 [new] n=2 0100"
            ]
        );
        let r = run(&mut host, "scroll modes");
        assert_eq!(r.out, "tactile,free\n");
    }

    #[test]
    fn shows_every_setting_and_sets_acceleration() {
        let info = mouse(
            ScrollMask::MODE
                .with(ScrollMask::ACCELERATION)
                .with(ScrollMask::SMART_REEL),
        );
        let (mut host, fake) = host(info);
        fake.answer(0x02, 0x94, &[1, 1]);
        fake.answer(0x02, 0x96, &[1, 1]);
        fake.answer(0x02, 0xa2, &[1, 2]);
        fake.answer(0x02, 0x97, &[1, 0]);
        fake.status(0x02, 0xa3, 5);
        let r = run(&mut host, "scroll");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "scroll mode    free\n\
             acceleration   on\n\
             accel level    2\n\
             smart reel     off\n\
             reel level     ? (02/a3: not supported)\n"
        );
        fake.clear_log();
        fake.remember_writes(true);
        let r = run(&mut host, "scroll accel off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: on\n");
        assert_eq!(
            fake.sent_lines(),
            [
                "02/96 [new] n=2 0100",
                "02/16 [new] n=2 0100",
                "02/96 [new] n=2 0100"
            ]
        );
        // 02/14 has no micro-tactile, refused before anything is written.
        fake.clear_log();
        let r = run(&mut host, "scroll mode micro");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
        assert!(ids(&fake).iter().all(|(_, id)| id & 0x80 != 0));
        assert!(matches!(
            run(&mut host, "scroll accel maybe").result,
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            run(&mut host, "scroll wobble").result,
            Err(CliError::Usage(_))
        ));
    }

    #[test]
    fn help_lists_the_entrys_settings() {
        let info = mouse(ScrollMask::MICRO_V2);
        let (mut host, _) = host(info);
        let r = run(&mut host, "1 help");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(
            r.out
                .contains("scroll wheel: mode tactile|free|micro, modes MODE,MODE"),
            "{}",
            r.out
        );
        assert_eq!(help(ScrollMask::MODE), "scroll wheel: mode tactile|free");
    }
}
