//! OLED screen and command dial (class 17): `oled` and its settings
//! (`oled brightness 60`, `oled home animation 2`...).
//!
//! Pictures, animations, banner text and language fonts are uploaded over
//! a second interface (MI_05) that rzctl does not drive: it switches
//! between what the keyboard already holds.

use rzproto::cap::oled::{
    self, format_dial_active, format_dial_modes, format_dim, format_home_time, format_low_battery,
    format_screensaver, format_slots, language_name, HomeScreen, Roller, Screensaver,
    ANIMATION_SLOTS, DIM_MAX, IMAGE_SLOTS,
};
use rzproto::{CapKind, Session};

use super::{line, on_off, parse_num, parse_percent, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "oled",
    cap: Some(CapKind::Oled),
    args: "[SETTING [VALUE]]",
    help: |_| help(),
    run,
}];

fn help() -> String {
    format!(
        "OLED screen: home off|keyboard-info|animation 1..{ANIMATION_SLOTS}|image 1..{IMAGE_SLOTS}, \
         animations N,N (slots shown), images N,N, brightness 0..100, \
         home-time 0|5|10|15|20 (seconds, 0 never), dim 0..{DIM_MAX} (minutes, 0 never), \
         low-battery off|PERCENT, screensaver off|1..3, roller standard|reverse; \
         read only: language, low-power, dial. Custom pictures, banner text and \
         languages need an upload over MI_05, which rzctl does not do"
    )
}

fn parse_home(args: &[&str]) -> CliResult<HomeScreen> {
    match args {
        ["off"] => Ok(HomeScreen::Off),
        ["keyboard-info"] => Ok(HomeScreen::KeyboardInfo),
        ["animation", n] => Ok(HomeScreen::Animation(parse_num(n, "slot")?)),
        ["image", n] => Ok(HomeScreen::Image(parse_num(n, "slot")?)),
        _ => usage(format!(
            "expected off, keyboard-info, animation N or image N: {}",
            args.join(" ")
        )),
    }
}

/// Slots as `1,3` or `1 3`; `none` for no slot.
fn parse_slots(args: &[&str]) -> CliResult<Vec<u8>> {
    if args == ["none"] {
        return Ok(Vec::new());
    }
    args.iter()
        .flat_map(|a| a.split(','))
        .filter(|w| !w.is_empty())
        .map(|w| parse_num(w, "slot"))
        .collect()
}

/// `off` or a number.
fn parse_off_or(v: &str, what: &str) -> CliResult<u8> {
    match v {
        "off" | "never" => Ok(0),
        v => parse_num(v.trim_end_matches('%'), what),
    }
}

fn parse_roller(v: &str) -> CliResult<Roller> {
    match v {
        "standard" => Ok(Roller::Standard),
        "reverse" => Ok(Roller::Reverse),
        _ => usage(format!("expected standard or reverse: {v}")),
    }
}

fn show_home(h: HomeScreen) -> String {
    h.to_string()
}

fn show_percent(p: u8) -> String {
    format!("{p} %")
}

/// Every OLED setting, one line each.
pub fn status(s: &mut Session, io: &mut Io) -> CliResult {
    line(io, "home screen", oled::home_screen(s), show_home);
    line(io, "animations", oled::animations(s), format_slots);
    line(io, "images", oled::images(s), format_slots);
    line(io, "brightness", oled::brightness(s), show_percent);
    line(io, "home after", oled::home_time(s), format_home_time);
    line(io, "dim after", oled::dim(s), format_dim);
    line(io, "low battery", oled::low_battery(s), format_low_battery);
    line(io, "screensaver", oled::screensaver(s), format_screensaver);
    line(io, "roller", oled::roller(s), Roller::name);
    line(io, "language", oled::language(s), language_name);
    line(io, "low-power mode", oled::low_power(s), |on| {
        on_off(on).into()
    });
    line(io, "dial modes", oled::dial_modes(s), |m| {
        format_dial_modes(&m)
    });
    line(io, "dial mode", oled::dial_active(s), format_dial_active);
    Ok(())
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => status(s, io)?,
        ["home"] => outln!(io, "{}", show_home(oled::home_screen(s)?)),
        ["home", rest @ ..] => {
            let h = parse_home(rest)?;
            was(s, io, oled::home_screen, show_home)?;
            oled::set_home_screen(s, h)?;
        }
        ["animations"] => outln!(io, "{}", format_slots(oled::animations(s)?)),
        ["animations", list @ ..] => {
            let list = parse_slots(list)?;
            was(s, io, oled::animations, format_slots)?;
            oled::set_animations(s, &list)?;
        }
        ["images"] => outln!(io, "{}", format_slots(oled::images(s)?)),
        ["images", list @ ..] => {
            let list = parse_slots(list)?;
            was(s, io, oled::images, format_slots)?;
            oled::set_images(s, &list)?;
        }
        ["brightness"] => outln!(io, "{}", show_percent(oled::brightness(s)?)),
        ["brightness", v] => {
            let p = parse_percent(v)?;
            was(s, io, oled::brightness, show_percent)?;
            oled::set_brightness(s, p)?;
        }
        ["home-time"] => outln!(io, "{}", format_home_time(oled::home_time(s)?)),
        ["home-time", v] => {
            let t = parse_off_or(v.trim_end_matches('s'), "seconds")?;
            was(s, io, oled::home_time, format_home_time)?;
            oled::set_home_time(s, t)?;
        }
        ["dim"] => outln!(io, "{}", format_dim(oled::dim(s)?)),
        ["dim", v] => {
            let m = parse_off_or(v, "minutes")?;
            was(s, io, oled::dim, format_dim)?;
            oled::set_dim(s, m)?;
        }
        ["low-battery"] => outln!(io, "{}", format_low_battery(oled::low_battery(s)?)),
        ["low-battery", v] => {
            let p = parse_off_or(v, "percent")?;
            was(s, io, oled::low_battery, format_low_battery)?;
            oled::set_low_battery(s, p)?;
        }
        ["screensaver"] => outln!(io, "{}", format_screensaver(oled::screensaver(s)?)),
        ["screensaver", v] => {
            let item: Option<u8> = match *v {
                "off" => None,
                v => Some(parse_num(v, "screensaver item")?),
            };
            if item.is_some_and(|i| !(1..=3).contains(&i)) {
                return super::invalid("the screensaver has items 1..3");
            }
            // Off keeps the item; the read is the one the write needs.
            let old = oled::screensaver(s)?;
            outln!(io, "was: {}", format_screensaver(old));
            let new = match item {
                None => Screensaver { on: false, ..old },
                Some(i) => Screensaver {
                    on: true,
                    item: i - 1,
                },
            };
            oled::set_screensaver(s, new)?;
        }
        ["roller"] => outln!(io, "{}", oled::roller(s)?.name()),
        ["roller", v] => {
            let r = parse_roller(v)?;
            was(s, io, oled::roller, Roller::name)?;
            oled::set_roller(s, r)?;
        }
        ["language"] => outln!(io, "{}", language_name(oled::language(s)?)),
        ["low-power"] => outln!(io, "{}", on_off(oled::low_power(s)?)),
        ["dial"] => {
            line(io, "dial modes", oled::dial_modes(s), |m| {
                format_dial_modes(&m)
            });
            line(io, "dial mode", oled::dial_active(s), format_dial_active);
        }
        _ => return wrong("oled", args),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{found, run, FakeHost};
    use crate::CliError;
    use rzproto::catalog::by_pid;
    use rzproto::io::fake::FakeDevice;

    fn host() -> (FakeHost, FakeDevice) {
        let info = by_pid(0x02b3).unwrap();
        let fake = FakeDevice::default();
        fake.set_link(info.link);
        (
            FakeHost::new(vec![(found(info.pid, 1), fake.clone())]),
            fake,
        )
    }

    #[test]
    fn shows_every_setting() {
        let (mut host, fake) = host();
        fake.answer(0x17, 0x8d, &[0, 0]);
        fake.answer(0x17, 0x82, &[0, 3]);
        fake.answer(0x17, 0x94, &[1, 1, 1, 1, 1, 1]);
        fake.answer(0x17, 0x95, &[1, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        fake.answer(0x17, 0x83, &[75]);
        fake.answer(0x17, 0x84, &[1]);
        fake.answer(0x17, 0x86, &[1]);
        fake.answer(0x17, 0x92, &[20]);
        fake.answer(0x17, 0x96, &[1, 1]);
        fake.status(0x17, 0x8c, 5);
        fake.answer(0x17, 0x81, &[1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0]);
        fake.answer(0x17, 0x80, &[1, 0, 1, 4]);
        let r = run(&mut host, "oled");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "home screen    animation 3\n\
             animations     1,2,3,4,5,6\n\
             images         1,10\n\
             brightness     75 %\n\
             home after     5 s\n\
             dim after      1 minute\n\
             low battery    20 %\n\
             screensaver    on, item 2\n\
             roller         ? (17/8c: not supported)\n\
             language       English\n\
             low-power mode off\n\
             dial modes     volume,track-selector,oled-brightness,keyboard-brightness\n\
             dial mode      volume (1 of 4)\n"
        );
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    #[test]
    fn writes_read_first() {
        let (mut host, fake) = host();
        fake.answer(0x17, 0x8d, &[7, 7]);
        fake.answer(0x17, 0x83, &[75]);
        fake.answer(0x17, 0x96, &[1, 2]);
        fake.remember_writes(true);
        let r = run(&mut host, "oled home animation 2");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: off\n");
        assert_eq!(
            fake.sent_lines(),
            [
                "17/8d [new] n=2 0000",
                "17/02 [new] n=7 00020000000000",
                "17/0d [new] n=2 0000",
                "17/8d [new] n=2 0000",
                "17/82 [new] n=7 00000000000000",
            ]
        );
        assert_eq!(run(&mut host, "oled home").out, "animation 2\n");

        fake.clear_log();
        let r = run(&mut host, "oled brightness 40%");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 75 %\n");
        assert_eq!(fake.sent_lines()[1], "17/03 [new] n=1 28");

        // Off keeps the screensaver's item.
        fake.clear_log();
        let r = run(&mut host, "oled screensaver off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: on, item 3\n");
        assert_eq!(fake.sent_lines()[1], "17/16 [new] n=2 0002");

        fake.clear_log();
        for (line, sent) in [
            ("oled home-time 15s", "17/04 [new] n=1 03"),
            ("oled dim never", "17/06 [new] n=1 00"),
            ("oled low-battery 15", "17/12 [new] n=1 0f"),
            ("oled animations 1,3", "17/14 [new] n=6 010001000000"),
            ("oled images none", "17/15 [new] n=10 00000000000000000000"),
            ("oled roller reverse", "17/0c [new] n=1 01"),
        ] {
            fake.clear_log();
            let r = run(&mut host, line);
            assert!(r.result.is_ok(), "{line}: {:?}", r.result);
            assert_eq!(fake.sent_lines()[1], sent, "{line}");
        }
    }

    #[test]
    fn refuses_bad_values_before_writing() {
        let (mut host, fake) = host();
        for line in [
            "oled home banner",
            "oled roller sideways",
            "oled brightness lots",
            "oled wobble",
        ] {
            assert!(
                matches!(run(&mut host, line).result, Err(CliError::Usage(_))),
                "{line}"
            );
        }
        for line in [
            "oled home animation 7",
            "oled brightness 120",
            "oled home-time 30",
            "oled screensaver 4",
            "oled animations 9",
        ] {
            assert!(
                matches!(run(&mut host, line).result, Err(CliError::Device(_))),
                "{line}"
            );
        }
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    #[test]
    fn help_mentions_the_upload_limit() {
        let (mut host, _) = host();
        let r = run(&mut host, "1 help");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(
            r.out.contains("OLED screen: home off|keyboard-info"),
            "{}",
            r.out
        );
        assert!(r.out.contains("MI_05"), "{}", r.out);
    }
}
