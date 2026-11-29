//! Lighting: `brightness`, `effect`, `regions`, over class 0f
//! (`light0f`) or class 03 (`light03`) lighting, whichever the entry has.
//!
//! Class 0f: they act on the entry's first LED region unless `--region
//! NAME` names another (devices whose entry lists no regions take every
//! LED, region `all`, and the regions the device lists).
//!
//! Class 03: they act on the backlight, else the entry's first region.
//! The effect covers every LED at once and cannot be read back; a laptop's
//! lid logo (`--region logo`) and the Cynosa Pro's LED have effects of
//! their own that can.
//!
//! Devices without a stored brightness (the host scales the colours)
//! take it with the effect: `effect static ff0000 --brightness 40`.
//!
//! `frame` sends per-LED colours once on the devices that take frames as
//! an output report (`ledframe`: the Soma Pro): one colour on every LED,
//! or a list spread over them.

use rzproto::cap::ledframe;
use rzproto::cap::light03;
use rzproto::cap::light0f::{self, RegionInfo};
use rzproto::catalog::{BrightnessKind, Cap};
use rzproto::{CapKind, DeviceInfo, Effect, Rgb, Session};

use super::{line, parse_percent, was, wrong, Verb};
use crate::{failed, outln, usage, CliError, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "brightness",
        cap: Some(CapKind::Lighting),
        args: "[PERCENT] [--region NAME]",
        help: |c| match c {
            Some(Cap::Lighting {
                brightness: BrightnessKind::Software,
                ..
            }) => format!(
                "lighting brightness: not stored, give it with effect --brightness{}",
                regions(c)
            ),
            _ => format!("lighting brightness, 0..100{}", regions(c)),
        },
        run: brightness,
    },
    Verb {
        name: "effect",
        cap: Some(CapKind::Lighting),
        args: "[EFFECT] [--region NAME] [--brightness PERCENT]",
        help: |c| {
            format!(
                "hardware lighting effect, one of {}{}",
                effects(c),
                regions(c)
            )
        },
        run: effect,
    },
    Verb {
        name: "regions",
        cap: Some(CapKind::Lighting),
        args: "",
        help: |_| "the LED regions, and those the device lists".into(),
        run: list_regions,
    },
    Verb {
        name: "frame",
        cap: Some(CapKind::Lighting),
        args: "RRGGBB[,RRGGBB...]",
        // Per entry: see `frame_help`.
        help: |_| "per-LED colours sent once, on devices that take lighting frames".into(),
        run: frame,
    },
];

/// The `frame` verb's help for an entry: empty when it takes no frames.
pub fn frame_help(info: &DeviceInfo) -> String {
    match ledframe::Params::of(info) {
        Some(p) => format!(
            "colours on the {} LEDs, sent once (not stored): one for all, or a list spread over them",
            p.leds
        ),
        None => String::new(),
    }
}

/// `; regions logo scroll-wheel` when there is more than one; a pointer
/// to the `regions` command when the entry lists none.
fn regions(c: Option<&Cap>) -> String {
    match c {
        Some(Cap::Lighting { regions, .. }) if regions.len() > 1 => format!(
            "; regions {}",
            regions.iter().map(|r| r.name).collect::<Vec<_>>().join(" ")
        ),
        Some(Cap::Lighting { regions: &[], .. }) => {
            "; region all, or one the regions command lists".into()
        }
        _ => String::new(),
    }
}

/// The effect names the entry lists.
fn effects(c: Option<&Cap>) -> String {
    match c {
        Some(Cap::Lighting { effects, .. }) => light0f::effect_names(*effects).join(" "),
        _ => rzproto::EFFECT_NAMES.join(" "),
    }
}

/// Takes `FLAG VALUE` out of the arguments.
fn take<'a>(args: &[&'a str], flag: &str) -> CliResult<(Option<&'a str>, Vec<&'a str>)> {
    let mut words = Vec::new();
    let mut value = None;
    let mut it = args.iter();
    while let Some(w) = it.next() {
        if *w == flag {
            let Some(v) = it.next() else {
                return usage(format!("{flag} needs a value"));
            };
            value = Some(*v);
        } else {
            words.push(*w);
        }
    }
    Ok((value, words))
}

/// Whether the device's lighting is class 03.
fn class03(s: &Session) -> bool {
    light03::is_class03(s)
}

/// Takes `--region NAME|ID` out of the arguments and returns the region
/// id: the one named, else the default (class 0f: the entry's first;
/// class 03: the backlight or the first).
fn region<'a>(s: &Session, args: &[&'a str]) -> CliResult<(u8, Vec<&'a str>)> {
    let (named, words) = take(args, "--region")?;
    let c03 = class03(s);
    let regions = if c03 {
        light03::regions(s)?
    } else {
        light0f::regions(s)?
    };
    let found = |n: &str| {
        if c03 {
            light03::find_region(s, n)
        } else {
            light0f::find_region(s, n)
        }
    };
    let id = match named {
        None if c03 => light03::main_region(s)?,
        None => regions.first().map_or(0, |r| r.id),
        Some(n) => match found(n)? {
            Some(id) => id,
            None => {
                return usage(format!(
                    "unknown region: {n} (this device has {})",
                    regions
                        .iter()
                        .map(|r| r.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }
        },
    };
    Ok((id, words))
}

/// What a class 03 effect read shows: the effect, or that it has no read.
fn show03(e: Option<Effect>) -> String {
    e.map_or_else(
        || "not readable (class 03 effects can only be set)".into(),
        |e| e.to_string(),
    )
}

/// The device's brightness kind.
fn kind(s: &Session) -> rzproto::Result<BrightnessKind> {
    if class03(s) {
        light03::brightness_kind(s)
    } else {
        light0f::brightness_kind(s)
    }
}

fn get_brightness(s: &mut Session, region: u8) -> rzproto::Result<u8> {
    if class03(s) {
        light03::brightness(s, region)
    } else {
        light0f::brightness(s, region)
    }
}

fn set_brightness(s: &mut Session, region: u8, percent: u8) -> rzproto::Result<()> {
    if class03(s) {
        light03::set_brightness(s, region, percent)
    } else {
        light0f::set_brightness(s, region, percent)
    }
}

/// The effect as text: class 03 effects may have no read.
fn get_effect(s: &mut Session, region: u8) -> rzproto::Result<String> {
    if class03(s) {
        light03::effect(s, region).map(show03)
    } else {
        light0f::effect(s, region).map(|e| e.to_string())
    }
}

fn set_effect(s: &mut Session, region: u8, e: &Effect) -> rzproto::Result<()> {
    if class03(s) {
        light03::set_effect(s, region, e)
    } else {
        light0f::set_effect(s, region, e)
    }
}

fn set_effect_scaled(s: &mut Session, region: u8, e: &Effect, p: u8) -> rzproto::Result<()> {
    if class03(s) {
        light03::set_effect_scaled(s, region, e, p)
    } else {
        light0f::set_effect_scaled(s, region, e, p)
    }
}

/// The status lines: brightness and effect of the default region.
pub fn status(s: &mut Session, io: &mut Io) {
    if class03(s) {
        let region = match light03::main_region(s) {
            Ok(r) => r,
            Err(e) => {
                line::<()>(io, "lighting", Err(e), |_| String::new());
                return;
            }
        };
        if light03::brightness_kind(s).ok() == Some(BrightnessKind::Hw) {
            line(io, "brightness", light03::brightness(s, region), |p| {
                format!("{p}%")
            });
        }
        line(io, "effect", light03::effect(s, region), show03);
        return;
    }
    let region = match light0f::regions(s) {
        Ok(r) => r.first().map_or(0, |r| r.id),
        Err(e) => {
            line::<()>(io, "lighting", Err(e), |_| String::new());
            return;
        }
    };
    if light0f::brightness_kind(s).ok() == Some(BrightnessKind::Hw) {
        line(io, "brightness", light0f::brightness(s, region), |p| {
            format!("{p}%")
        });
    }
    line(io, "effect", light0f::effect(s, region), |e| e.to_string());
}

/// The error of `brightness` on devices whose host scales the colours.
fn software<T>(s: &Session) -> CliResult<T> {
    failed(format!(
        "{} keeps no brightness; give it with the effect, e.g. effect static ff0000 --brightness 40",
        s.info().name
    ))
}

fn brightness(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (region, args) = region(s, args)?;
    if kind(s)? == BrightnessKind::Software {
        return software(s);
    }
    match args.as_slice() {
        [] => outln!(io, "{}%", get_brightness(s, region)?),
        [p] => {
            let p = parse_percent(p)?;
            was(s, io, |s| get_brightness(s, region), |v| format!("{v}%"))?;
            set_brightness(s, region, p)?;
        }
        _ => return wrong("brightness", &args),
    }
    Ok(())
}

fn effect(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (region, words) = region(s, args)?;
    let (level, words) = take(&words, "--brightness")?;
    if words.is_empty() {
        if level.is_some() {
            return usage("--brightness goes with an effect");
        }
        outln!(io, "{}", get_effect(s, region)?);
        return Ok(());
    }
    let e: Effect = words.join(" ").parse().map_err(CliError::Usage)?;
    let level = level.map(parse_percent).transpose()?;
    // Checked before anything is sent: on a device that stores its
    // brightness the effect is written first.
    if level.is_some_and(|p| p > 100) {
        return usage("brightness must be 0..100 %");
    }
    was(s, io, |s| get_effect(s, region), |e| e)?;
    match level {
        None => set_effect(s, region, &e)?,
        Some(p) if kind(s)? == BrightnessKind::Software => set_effect_scaled(s, region, &e, p)?,
        Some(p) => {
            set_effect(s, region, &e)?;
            was(s, io, |s| get_brightness(s, region), |v| format!("{v}%"))?;
            set_brightness(s, region, p)?;
        }
    }
    Ok(())
}

/// `colors` spread over `leds` LEDs in equal parts, in order: one colour
/// fills them all, two give two halves.
fn spread(colors: &[Rgb], leds: usize) -> Vec<Rgb> {
    (0..leds).map(|i| colors[i * colors.len() / leds]).collect()
}

fn frame(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let p = ledframe::params(s)?;
    let [list] = args else {
        return wrong("frame", args);
    };
    let colors: Vec<Rgb> = list
        .split(',')
        .map(|w| w.parse().or_else(|e: String| usage(e)))
        .collect::<CliResult<_>>()?;
    let leds = p.leds as usize;
    if colors.len() > leds {
        return usage(format!("a frame has at most {leds} colours"));
    }
    was(
        s,
        io,
        |s| light0f::effect(s, light0f::ALL.id),
        |e| e.to_string(),
    )?;
    ledframe::set_frame(s, &spread(&colors, leds))?;
    outln!(io, "frame set on {leds} LEDs");
    Ok(())
}

fn show_region(r: &RegionInfo) -> String {
    format!("{} {}", r.id, r.region().name)
}

fn list_regions(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("regions", args);
    }
    if class03(s) {
        let named = light03::regions(s)?
            .iter()
            .map(|r| format!("{} {}", r.id, r.name))
            .collect::<Vec<_>>()
            .join(", ");
        line(io, "regions", Ok(named), |t| t);
        line(io, "device lists", light03::led_ids(s), |l| {
            light03::format_ids(&l)
        });
        return Ok(());
    }
    let named = light0f::regions(s)?
        .iter()
        .map(|r| format!("{} {}", r.id, r.name))
        .collect::<Vec<_>>()
        .join(", ");
    line(io, "regions", Ok(named), |t| t);
    line(io, "device lists", light0f::region_list(s), |l| {
        if l.is_empty() {
            "none".into()
        } else {
            l.iter().map(show_region).collect::<Vec<_>>().join(", ")
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use rzproto::catalog::{all, LightFamily, Status};
    use rzproto::io::fake::FakeDevice;
    use rzproto::DeviceInfo;

    use crate::testing::{found, run, FakeHost};
    use crate::CliError;

    /// An untested entry with class 0f lighting that `f` accepts.
    fn untested(f: impl Fn(&rzproto::catalog::Cap) -> bool) -> &'static DeviceInfo {
        all()
            .find(|d| {
                d.status == Status::FromSynapse
                    && d.p25().is_some()
                    && d.has(|c| {
                        matches!(
                            c,
                            rzproto::catalog::Cap::Lighting {
                                family: LightFamily::L0f,
                                ..
                            }
                        ) && f(c)
                    })
            })
            .expect("the catalog has such a device")
    }

    fn host(info: &DeviceInfo, fake: &FakeDevice) -> FakeHost {
        fake.set_link(info.link);
        FakeHost::new(vec![(found(info.pid, 1), fake.clone())])
    }

    fn ids(fake: &FakeDevice) -> Vec<(u8, u8)> {
        fake.sent().iter().map(|r| (r.class, r.id)).collect()
    }

    #[test]
    fn untested_regions_are_read_before_writing() {
        use rzproto::catalog::{BrightnessKind, Cap};
        // A mouse with a logo and a scroll wheel.
        let info = untested(|c| {
            matches!(c, Cap::Lighting { regions, brightness: BrightnessKind::Hw, .. }
                if regions.iter().any(|r| r.name == "logo") && regions.iter().any(|r| r.name == "scroll-wheel"))
        });
        let fake = FakeDevice::default();
        fake.answer(0x0f, 0x84, &[1, 4, 0x80]);
        fake.answer(0x0f, 0x82, &[1, 4, 1, 0, 0, 1, 0, 0xff, 0]);
        let mut h = host(info, &fake);
        // The device keeps what it is sent.
        fake.remember_writes(true);
        let line = format!("{:04x} brightness 30 --region logo", info.pid);
        let r = run(&mut h, &line);
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 50%\n");
        // Read, write, read back, all on region 4.
        assert_eq!(ids(&fake), [(0x0f, 0x84), (0x0f, 0x04), (0x0f, 0x84)]);
        assert!(fake.sent().iter().all(|r| r.args[1] == 4));

        fake.clear_log();
        let line = format!(
            "{:04x} effect static ff0000 --region scroll-wheel",
            info.pid
        );
        let r = run(&mut h, &line);
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: static 00ff00\n");
        assert_eq!(ids(&fake), [(0x0f, 0x82), (0x0f, 0x02), (0x0f, 0x82)]);
        assert_eq!(fake.sent()[1].args[..9], [1, 1, 1, 0, 0, 1, 0xff, 0, 0]);

        let r = run(
            &mut h,
            &format!("{:04x} effect off --region nose", info.pid),
        );
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
    }

    #[test]
    fn devices_without_listed_regions() {
        use rzproto::catalog::Cap;
        let info = untested(|c| matches!(c, Cap::Lighting { regions: &[], .. }));
        let fake = FakeDevice::default();
        fake.answer(0x0f, 0x80, &[0x16, 0x10, 1, 15, 1]);
        fake.answer(0x0f, 0x84, &[1, 0x16, 0xff]);
        fake.remember_writes(true);
        let mut h = host(info, &fake);
        let pid = format!("{:04x}", info.pid);
        let r = run(&mut h, &format!("{pid} regions"));
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "regions        0 all\ndevice lists   22 mousemat\n");
        fake.clear_log();
        let r = run(&mut h, &format!("{pid} brightness 40"));
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 100%\n");
        // Region 0 is read through the first listed region, and written
        // as region 0.
        assert_eq!(
            ids(&fake),
            [
                (0x0f, 0x80),
                (0x0f, 0x84),
                (0x0f, 0x04),
                (0x0f, 0x80),
                (0x0f, 0x84)
            ]
        );
        assert_eq!(fake.sent()[1].args[..2], [1, 0x16]);
        assert_eq!(fake.sent()[2].args[..3], [1, 0, 0x66]);

        fake.clear_log();
        let r = run(&mut h, &format!("{pid} effect spectrum --region mousemat"));
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(ids(&fake), [(0x0f, 0x82), (0x0f, 0x02), (0x0f, 0x82)]);
        assert_eq!(fake.sent()[1].args[..6], [1, 0x16, 3, 0, 0, 0]);
    }

    #[test]
    fn software_brightness_goes_with_the_effect() {
        use rzproto::catalog::{BrightnessKind, Cap};
        let info = untested(|c| {
            matches!(
                c,
                Cap::Lighting {
                    brightness: BrightnessKind::Software,
                    ..
                }
            )
        });
        let fake = FakeDevice::default();
        fake.remember_writes(true);
        let mut h = host(info, &fake);
        let pid = format!("{:04x}", info.pid);
        let r = run(&mut h, &format!("{pid} brightness 40"));
        assert!(
            matches!(r.result, Err(CliError::Failed(_))),
            "{:?}",
            r.result
        );
        assert!(fake.sent().is_empty());

        let r = run(
            &mut h,
            &format!("{pid} effect static ff8040 --brightness 50"),
        );
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(ids(&fake), [(0x0f, 0x82), (0x0f, 0x02), (0x0f, 0x82)]);
        let set = &fake.sent()[1];
        assert_eq!(set.args[2..9], [1, 0, 0, 1, 0x80, 0x40, 0x20]);

        let r = run(&mut h, &format!("{pid} help"));
        assert!(
            r.out
                .contains("not stored, give it with effect --brightness"),
            "{}",
            r.out
        );
    }

    #[test]
    fn verified_keyboard_is_unchanged() {
        // No reads before writes, no region list: the requests the
        // keyboard always got, plus the brightness after the effect.
        let fake = crate::testing::kbd_fake(rzproto::Link::Wired);
        let mut h = FakeHost::new(vec![(found(0x025a, 1), fake.clone())]);
        let r = run(&mut h, "kbd effect static ff8000 --brightness 40");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "");
        assert_eq!(ids(&fake), [(0x0f, 0x02), (0x0f, 0x04)]);
        let r = run(&mut h, "kbd effect --brightness 40");
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
        // An out-of-range brightness sends nothing, not even the effect.
        fake.clear_log();
        let r = run(&mut h, "kbd effect static ff0000 --brightness 150");
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
        assert!(fake.sent().is_empty(), "{:?}", ids(&fake));
    }

    fn entry(pid: u16) -> &'static DeviceInfo {
        rzproto::catalog::by_pid(pid).expect("in the catalog")
    }

    #[test]
    fn class_03_mouse_effect_is_device_wide() {
        // Mamba Elite: class 03, regions scroll wheel, logo, side stripe.
        let info = entry(0x0046);
        let fake = FakeDevice::default();
        fake.answer(0x03, 0x89, &[3, 1, 4, 0x0b]);
        fake.answer(0x03, 0x83, &[1, 1, 0xff]);
        let mut h = host(info, &fake);
        let r = run(&mut h, "0046 effect static ff0000");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "was: not readable (class 03 effects can only be set)\n"
        );
        assert_eq!(ids(&fake), [(0x03, 0x89), (0x03, 0x0a)]);
        assert_eq!(fake.sent()[1].args[..4], [6, 0xff, 0, 0]);
        assert_eq!(fake.sent()[1].size, 4);

        // Not per region.
        fake.clear_log();
        let r = run(&mut h, "0046 effect spectrum --region logo");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
        assert!(fake.sent().is_empty());

        // Brightness: the scroll wheel by default, the logo when named.
        fake.remember_writes(true);
        let r = run(&mut h, "0046 brightness 30");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 100%\n");
        assert_eq!(ids(&fake), [(0x03, 0x83), (0x03, 0x03), (0x03, 0x83)]);
        assert_eq!(fake.sent()[1].args[..3], [1, 1, 0x4d]);
        fake.clear_log();
        let r = run(&mut h, "0046 brightness --region logo");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(fake.sent()[0].args[..2], [1, 4]);

        let r = run(&mut h, "0046 regions");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "regions        1 scroll-wheel, 4 logo, 11 side-stripe\n\
             device lists   1 scroll-wheel, 4 logo, 11 side-stripe\n"
        );
    }

    #[test]
    fn class_03_laptop_backlight_and_logo() {
        // Blade 16 (2023): per-key, logo and backlight.
        let info = entry(0x029f);
        assert!(info.has(|c| matches!(
            c,
            rzproto::catalog::Cap::Lighting {
                family: LightFamily::Laptop03Direct,
                ..
            }
        )));
        let fake = FakeDevice::default();
        fake.answer(0x03, 0x83, &[1, 5, 0xff]);
        fake.answer(0x03, 0x80, &[1, 4, 1]);
        fake.answer(0x03, 0x82, &[1, 4, 0]);
        let mut h = host(info, &fake);
        fake.remember_writes(true);
        let r = run(&mut h, "029f brightness 50");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 100%\n");
        assert_eq!(ids(&fake), [(0x03, 0x83), (0x03, 0x03), (0x03, 0x83)]);
        // 50 % is step 8 of 16: ceil(50 * 2.55) = 128.
        assert_eq!(fake.sent()[1].args[..3], [1, 5, 0x80]);

        fake.clear_log();
        let r = run(&mut h, "029f effect --region logo");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "static ffffff\n");
        let r = run(&mut h, "029f effect breathing ffffff --region logo");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: static ffffff\n");
        assert_eq!(
            ids(&fake)[2..],
            [
                (0x03, 0x80),
                (0x03, 0x82),
                (0x03, 0x02),
                (0x03, 0x00),
                (0x03, 0x80),
                (0x03, 0x82)
            ]
        );
        assert_eq!(fake.sent()[4].args[..3], [1, 4, 2]);
        assert_eq!(fake.sent()[5].args[..3], [1, 4, 1]);

        // The status reads the backlight.
        fake.clear_log();
        let r = run(&mut h, "029f status");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(r.out.contains("brightness     50%\n"), "{}", r.out);
        assert!(
            r.out
                .contains("effect         not readable (class 03 effects can only be set)\n"),
            "{}",
            r.out
        );
    }

    #[test]
    fn class_03_single_led() {
        // Cynosa Pro: one LED with an effect and colour that read back.
        let info = entry(0x028e);
        let fake = FakeDevice::default();
        fake.answer(0x03, 0x82, &[1, 5, 0]);
        fake.answer(0x03, 0x81, &[1, 5, 0, 0xff, 0]);
        let mut h = host(info, &fake);
        let r = run(&mut h, "028e effect");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "static 00ff00\n");
        let r = run(&mut h, "028e help");
        assert!(
            r.out.contains("one of off static breathing spectrum"),
            "{}",
            r.out
        );
    }

    /// The Soma Pro on fakes: the 90-byte report in feature report 16 on MI_02
    /// (usage page 0x0C) and the frame collection beside it (usage page
    /// 0xFF14, 781-byte output reports).
    struct Soma {
        found: rzproto::Found,
        main: FakeDevice,
        frames: rzproto::io::fake::FakeHid,
    }

    impl Soma {
        fn new() -> Soma {
            let info = entry(0x0f66);
            let mut found = found(0x0f66, 1);
            found.collections[0].usage_page = 0x0c;
            found.collections[0].usage = 1;
            let mut col = found.collections[0].clone();
            col.path = col.path.replace("{x}", "{y}");
            col.usage_page = 0xff14;
            col.feature_len = 0;
            col.output_len = 781;
            found.collections.push(col);
            let main = FakeDevice::new(info.p25().unwrap().0);
            main.set_link(info.link);
            main.answer(0x16, 0xa5, &[1, 2]);
            main.answer(0x0f, 0x82, &[1, 0, 1, 0, 0, 1, 0, 0xff, 0]);
            Soma {
                found,
                main,
                frames: rzproto::io::fake::FakeHid::new(),
            }
        }
    }

    impl crate::Host for Soma {
        fn enumerate(&mut self) -> rzproto::Result<Vec<rzproto::Found>> {
            Ok(vec![self.found.clone()])
        }

        fn open(
            &mut self,
            found: &rzproto::Found,
            info: &'static DeviceInfo,
        ) -> rzproto::Result<rzproto::Session> {
            let (main, frames) = (self.main.clone(), self.frames.clone());
            rzproto::Session::open_shaped(found, info, &mut |c, _| {
                Ok(if c.usage_page == 0xff14 {
                    Box::new(frames.clone()) as Box<dyn rzproto::FeatureIo>
                } else {
                    Box::new(main.clone())
                })
            })
        }
    }

    fn run_soma(host: &mut Soma, line: &str) -> crate::testing::Ran {
        let argv: Vec<&str> = line.split_whitespace().collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = crate::run(
            host,
            &mut crate::Io {
                out: &mut out,
                err: &mut err,
            },
            &argv,
        );
        crate::testing::Ran {
            result,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    #[test]
    fn the_soma_pro_haptics_lighting_and_frames() {
        let mut h = Soma::new();
        let r = run_soma(&mut h, "haptics");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "on, level 2 of 1..6\n");
        let r = run_soma(&mut h, "effect");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "static 00ff00\n");
        // Every setting went over report 16.
        assert!(h.main.frames().iter().all(|f| f.bytes[0] == 0x10));
        assert!(h.frames.sent().is_empty());

        h.main.clear_log();
        let r = run_soma(&mut h, "frame ff0000,0000ff");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: static 00ff00\nframe set on 176 LEDs\n");
        // A read, no effect set; one output report to the frame
        // collection: two halves.
        assert_eq!(ids(&h.main), [(0x0f, 0x82)]);
        let sent = h.frames.sent();
        assert_eq!(sent.len(), 1);
        let (via, b) = &sent[0];
        assert_eq!(*via, rzproto::session::Via::Report);
        assert_eq!(b.len(), 781);
        assert_eq!(b[..10], [0x17, 0, 0x84, 0, 1, 0, 0x57, 0xff, 0, 0]);
        assert_eq!(b[7 + 3 * 87..7 + 3 * 89], [0xff, 0, 0, 0, 0, 0xff]);
        assert_eq!(b[7 + 3 * 175..7 + 3 * 176], [0, 0, 0xff]);

        // Wrong colour lists send nothing.
        h.frames.clear_log();
        for line in ["frame", "frame red", "frame ff0000 00ff00"] {
            let r = run_soma(&mut h, line);
            assert!(
                matches!(r.result, Err(CliError::Usage(_))),
                "{line}: {:?}",
                r.result
            );
        }
        let many = vec!["010203"; 177].join(",");
        let r = run_soma(&mut h, &format!("frame {many}"));
        assert!(
            matches!(r.result, Err(CliError::Usage(_))),
            "{:?}",
            r.result
        );
        assert!(h.frames.sent().is_empty());

        let r = run_soma(&mut h, "1 help");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(r.out.contains("frame RRGGBB[,RRGGBB...]"), "{}", r.out);
        assert!(r.out.contains("colours on the 176 LEDs"), "{}", r.out);
        assert!(r.out.contains("haptics [on | off | LEVEL]"), "{}", r.out);
    }

    #[test]
    fn devices_without_frames_have_no_frame_verb() {
        let info = untested(|_| true);
        assert!(!rzproto::cap::ledframe::has_frames(info));
        let fake = FakeDevice::default();
        fake.answer(0x0f, 0x82, &[1, 0, 1, 0, 0, 1, 0, 0xff, 0]);
        let mut h = host(info, &fake);
        let r = run(&mut h, &format!("{:04x} help", info.pid));
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(!r.out.contains("frame RRGGBB"), "{}", r.out);
        let r = run(&mut h, &format!("{:04x} frame ff0000", info.pid));
        assert!(
            matches!(
                r.result,
                Err(CliError::Device(rzproto::Error::Unsupported(_)))
            ),
            "{:?}",
            r.result
        );
        assert!(fake.sent().is_empty());
    }
}
