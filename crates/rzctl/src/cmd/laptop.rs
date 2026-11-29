//! Laptop extras: `charge-limit`, `adapter`, `power-bits`, `fn-key`,
//! `touchpad-led`, `mute-led`, `boot-animation`, `panel-mode`.
//!
//! The verbs of a [`LaptopMask`] feature have no help line on laptops
//! without that feature (their help text is empty).

use rzproto::cap::laptop::{self, ChargeLimit, FnKeyMode, MuteLed, PanelMode, PowerBit};
use rzproto::catalog::{Cap, LaptopMask};
use rzproto::{CapKind, Session};

use super::{line, on_off, parse_percent, was, wrong, Verb};
use crate::{errln, outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "charge-limit",
        cap: Some(CapKind::ChargeLimit),
        args: "[PERCENT | off]",
        help: |c| match c {
            Some(Cap::ChargeLimit { range }) => format!(
                "stop charging at {}..{} % (range unconfirmed), or off",
                range.min, range.max
            ),
            _ => "stop charging at a percentage, or off".into(),
        },
        run: charge_limit,
    },
    Verb {
        name: "adapter",
        cap: Some(CapKind::ChargeLimit),
        args: "",
        help: |_| "the power adapter's wattage and the one the laptop wants".into(),
        run: adapter,
    },
    Verb {
        name: "power-bits",
        cap: Some(CapKind::PowerBits),
        args: "[NAME on|off]",
        help: |c| match c {
            Some(Cap::PowerBits { mask }) => format!(
                "power options: {}",
                PowerBit::in_mask(*mask)
                    .map(PowerBit::name)
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            _ => "power options".into(),
        },
        run: power_bits,
    },
    Verb {
        name: "fn-key",
        cap: Some(CapKind::LaptopMisc),
        args: "[fkeys | media]",
        help: |c| feature_help(c, LaptopMask::FN_KEY, "what the top row sends without Fn"),
        run: fn_key,
    },
    Verb {
        name: "touchpad-led",
        cap: Some(CapKind::LaptopMisc),
        args: "[on | off]",
        help: |c| feature_help(c, LaptopMask::TOUCHPAD_LED, "the touchpad-off LED"),
        run: touchpad_led,
    },
    Verb {
        name: "mute-led",
        cap: Some(CapKind::LaptopMisc),
        args: "<speaker | mic> <on | off>",
        help: |c| {
            feature_help(
                c,
                LaptopMask::MUTE_LEDS,
                "light a mute LED (cannot be read)",
            )
        },
        run: mute_led,
    },
    Verb {
        name: "boot-animation",
        cap: Some(CapKind::LaptopMisc),
        args: "[on | off]",
        help: |c| {
            feature_help(
                c,
                LaptopMask::BOOT_ANIMATION,
                "the logo animation at power-on",
            )
        },
        run: boot_animation,
    },
    Verb {
        name: "panel-mode",
        cap: Some(CapKind::LaptopMisc),
        args: "[uhd | fhd]",
        help: |c| {
            feature_help(
                c,
                LaptopMask::MINI_LED,
                "mini-LED panel native mode, after a restart",
            )
        },
        run: panel_mode,
    },
];

/// `text` when the entry has feature `f`, else nothing (no help line).
fn feature_help(c: Option<&Cap>, f: LaptopMask, text: &str) -> String {
    match c {
        Some(Cap::LaptopMisc { features }) if features.contains(f) => text.into(),
        _ => String::new(),
    }
}

/// The laptop lines of `status`: every extra the entry has and can read.
pub fn status(s: &mut Session, io: &mut Io) {
    if s.has(CapKind::ChargeLimit).is_some() {
        line(
            io,
            "charge limit",
            laptop::charge_limit(s),
            laptop::format_charge_limit,
        );
    }
    if s.has(CapKind::ChargeLimit).is_some() || s.has(CapKind::PowerBits).is_some() {
        line(io, "adapter", laptop::adapter(s), laptop::format_adapter);
    }
    if s.has(CapKind::PowerBits).is_some() {
        line(io, "power bits", laptop::power_bits(s), |b| {
            laptop::format_power_bits(&b)
        });
    }
    if laptop::has_feature(s, LaptopMask::FN_KEY) {
        line(io, "fn key", laptop::fn_key(s), |m| {
            laptop::format_fn_key(m).into()
        });
    }
    if laptop::has_feature(s, LaptopMask::TOUCHPAD_LED) {
        line(io, "touchpad led", laptop::touchpad_led(s), |on| {
            on_off(on).into()
        });
    }
    if laptop::has_feature(s, LaptopMask::BOOT_ANIMATION) {
        line(io, "boot animation", laptop::boot_animation(s), |on| {
            on_off(on).into()
        });
    }
    if laptop::has_feature(s, LaptopMask::MINI_LED) {
        line(io, "panel mode", laptop::panel_mode(s), |m| m.name().into());
    }
}

fn on_off_arg(verb: &str, args: &[&str]) -> CliResult<bool> {
    match args {
        ["on"] => Ok(true),
        ["off"] => Ok(false),
        _ => wrong(verb, args).map(|_| false),
    }
}

fn charge_limit(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let new = match args {
        [] => {
            outln!(
                io,
                "{}",
                laptop::format_charge_limit(laptop::charge_limit(s)?)
            );
            return Ok(());
        }
        ["off"] => {
            // The byte carries the percentage even when the limit is off:
            // keep the one the laptop has.
            let old = laptop::charge_limit(s)?;
            if !s.is_verified() {
                outln!(io, "was: {}", laptop::format_charge_limit(old));
            }
            let range = laptop::charge_limit_range(s)?;
            let percent = if range.contains(old.percent) {
                old.percent
            } else {
                ChargeLimit::DEFAULT_PERCENT.clamp(range.min, range.max)
            };
            laptop::set_charge_limit(
                s,
                ChargeLimit {
                    enabled: false,
                    percent,
                },
            )?;
            return Ok(());
        }
        [p] => ChargeLimit {
            enabled: true,
            percent: parse_percent(p)?,
        },
        _ => return wrong("charge-limit", args),
    };
    was(s, io, laptop::charge_limit, laptop::format_charge_limit)?;
    laptop::set_charge_limit(s, new)?;
    Ok(())
}

fn adapter(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("adapter", args);
    }
    outln!(io, "{}", laptop::format_adapter(laptop::adapter(s)?));
    Ok(())
}

fn power_bits(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let show = |b: Vec<(PowerBit, bool)>| laptop::format_power_bits(&b);
    match args {
        [] => outln!(io, "{}", show(laptop::power_bits(s)?)),
        [name, rest @ ..] => {
            let Some(bit) = PowerBit::from_name(name) else {
                return usage(format!("unknown power bit: {name}"));
            };
            let on = match rest {
                ["on"] => true,
                ["off"] => false,
                _ => return wrong("power-bits", args),
            };
            was(s, io, laptop::power_bits, show)?;
            laptop::set_power_bit(s, bit, on)?;
        }
    }
    Ok(())
}

fn fn_key(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let show = |m| laptop::format_fn_key(m).to_string();
    let mode = match args {
        [] => {
            outln!(io, "{}", show(laptop::fn_key(s)?));
            return Ok(());
        }
        ["fkeys"] => FnKeyMode::FunctionKeys,
        ["media"] => FnKeyMode::MediaKeys,
        _ => return wrong("fn-key", args),
    };
    was(s, io, laptop::fn_key, show)?;
    laptop::set_fn_key(s, mode)?;
    Ok(())
}

fn touchpad_led(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if args.is_empty() {
        outln!(io, "{}", on_off(laptop::touchpad_led(s)?));
        return Ok(());
    }
    let on = on_off_arg("touchpad-led", args)?;
    was(s, io, laptop::touchpad_led, |b| on_off(b).into())?;
    laptop::set_touchpad_led(s, on)?;
    Ok(())
}

fn mute_led(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let led = match args.first() {
        Some(&"speaker") => MuteLed::Speaker,
        Some(&"mic") => MuteLed::Mic,
        _ => return wrong("mute-led", args),
    };
    let on = match args.get(1..) {
        Some(["on"]) => true,
        Some(["off"]) => false,
        _ => return wrong("mute-led", args),
    };
    if !s.is_verified() {
        errln!(
            io,
            "warning: {} is untested; the mute LEDs cannot be read, so this is sent without reading first",
            s.info().name
        );
    }
    laptop::set_mute_led(s, led, on)?;
    Ok(())
}

fn boot_animation(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if args.is_empty() {
        outln!(io, "{}", on_off(laptop::boot_animation(s)?));
        return Ok(());
    }
    let on = on_off_arg("boot-animation", args)?;
    was(s, io, laptop::boot_animation, |b| on_off(b).into())?;
    laptop::set_boot_animation(s, on)?;
    Ok(())
}

fn panel_mode(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let show = |m: PanelMode| m.name().to_string();
    let mode = match args {
        [] => {
            outln!(io, "{}", show(laptop::panel_mode(s)?));
            return Ok(());
        }
        ["uhd"] => PanelMode::Uhd,
        ["fhd"] => PanelMode::Fhd,
        _ => return wrong("panel-mode", args),
    };
    was(s, io, laptop::panel_mode, show)?;
    laptop::set_panel_mode(s, mode)?;
    outln!(io, "the panel switches to {} after a restart", show(mode));
    Ok(())
}

#[cfg(test)]
mod tests {
    use rzproto::catalog::{Cap, Category, LaptopMask};
    use rzproto::io::fake::FakeDevice;
    use rzproto::DeviceInfo;

    use crate::testing::{found, run, FakeHost};
    use crate::CliError;

    /// A laptop of the catalog with every extra.
    fn laptop(all: bool) -> &'static DeviceInfo {
        let every = LaptopMask::FN_KEY
            .with(LaptopMask::TOUCHPAD_LED)
            .with(LaptopMask::MUTE_LEDS)
            .with(LaptopMask::BOOT_ANIMATION)
            .with(LaptopMask::MINI_LED);
        rzproto::catalog::all()
            .find(|d| {
                d.category == Category::Laptop
                    && d.iface().is_some()
                    && d.has(|c| matches!(c, Cap::ChargeLimit { .. }))
                    && d.has(|c| matches!(c, Cap::PowerBits { mask } if mask & 4 != 0))
                    && d.has(|c| match c {
                        Cap::LaptopMisc { features } => features.contains(every) == all,
                        _ => false,
                    })
            })
            .expect("the catalog has such a laptop")
    }

    fn laptop_host(info: &DeviceInfo) -> (FakeHost, FakeDevice) {
        let fake = FakeDevice::default();
        fake.answer(0x07, 0x92, &[0x50]);
        fake.answer(0x07, 0x8c, &[13, 13]);
        fake.answer(0x07, 0x8f, &[0x00]);
        fake.answer(0x02, 0x86, &[1, 0]);
        fake.answer(0x00, 0xd9, &[0, 1, 1]);
        fake.answer(0x0f, 0x98, &[0]);
        fake.answer(0x0d, 0x8e, &[0]);
        fake.remember_writes(true);
        (
            FakeHost::new(vec![(found(info.pid, 1), fake.clone())]),
            fake,
        )
    }

    fn sent(fake: &FakeDevice) -> Vec<String> {
        let lines = fake.sent_lines();
        fake.clear_log();
        lines
    }

    #[test]
    fn verbs_read_before_writing() {
        let info = laptop(true);
        let (mut host, fake) = laptop_host(info);

        let r = run(&mut host, "charge-limit");
        assert_eq!(r.out, "off (80 % when on)\n");
        fake.clear_log();
        let r = run(&mut host, "charge-limit 60");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: off (80 % when on)\n");
        assert_eq!(
            sent(&fake),
            [
                "07/92 [new] n=1 00",
                "07/12 [new] n=1 bc",
                "07/92 [new] n=1 00"
            ]
        );
        let r = run(&mut host, "charge-limit off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 60 %\n");
        assert_eq!(sent(&fake)[1], "07/12 [new] n=1 3c");
        let r = run(&mut host, "charge-limit 95");
        assert!(matches!(r.result, Err(CliError::Device(_))));
        assert_eq!(sent(&fake), ["07/92 [new] n=1 00"]);

        let r = run(&mut host, "power-bits full-charge-once on");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(sent(&fake)[2], "07/0f [new] n=1 04");
        let r = run(&mut host, "power-bits turbo on");
        assert!(matches!(r.result, Err(CliError::Usage(_))));

        let r = run(&mut host, "fn-key media");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: function keys\n");
        assert_eq!(sent(&fake)[1], "02/06 [new] n=2 0101");

        let r = run(&mut host, "touchpad-led off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: on\n");
        assert_eq!(sent(&fake)[1], "00/59 [new] n=3 000100");

        // The boot animation's write and read layouts differ, so the fake
        // answers the read by hand.
        fake.remember_writes(false);
        fake.answer(0x0f, 0x98, &[1]);
        let r = run(&mut host, "boot-animation off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: off\n");
        assert_eq!(sent(&fake)[1], "0f/18 [new] n=2 0001");
        fake.remember_writes(true);

        let r = run(&mut host, "panel-mode fhd");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "was: uhd\nthe panel switches to fhd after a restart\n"
        );
        assert_eq!(sent(&fake)[1], "0d/0e [new] n=1 01");

        let r = run(&mut host, "mute-led mic on");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(r.err.starts_with("warning: "), "{}", r.err);
        assert_eq!(sent(&fake), ["18/04 [new] n=3 000201"]);
        let r = run(&mut host, "mute-led mic");
        assert!(matches!(r.result, Err(CliError::Usage(_))));
        assert!(sent(&fake).is_empty());

        let r = run(&mut host, "adapter");
        assert_eq!(r.out, "230 W, recommended 230 W\n");
    }

    #[test]
    fn status_and_help_show_what_the_laptop_has() {
        let info = laptop(true);
        let (mut host, _) = laptop_host(info);
        let r = run(&mut host, &format!("{:04x} status", info.pid));
        assert!(r.result.is_ok(), "{:?}", r.result);
        for l in [
            "charge limit   off (80 % when on)\n",
            "adapter        230 W, recommended 230 W\n",
            "fn key         function keys\n",
            "touchpad led   on\n",
            "boot animation on\n",
            "panel mode     uhd\n",
        ] {
            assert!(r.out.contains(l), "{l}{}", r.out);
        }
        let r = run(&mut host, &format!("{:04x} help", info.pid));
        for v in [
            "charge-limit",
            "power-bits",
            "fn-key",
            "mute-led",
            "panel-mode",
        ] {
            assert!(r.out.contains(&format!("\n  {v} ")), "{v}: {}", r.out);
        }

        // A laptop without some extras has no help line for them.
        let info = laptop(false);
        let (mut host, _) = laptop_host(info);
        let r = run(&mut host, &format!("{:04x} help", info.pid));
        assert!(r.out.contains("\n  charge-limit "), "{}", r.out);
        let Some(Cap::LaptopMisc { features }) = info
            .caps
            .iter()
            .find(|c| matches!(c, Cap::LaptopMisc { .. }))
        else {
            return;
        };
        if !features.contains(LaptopMask::FN_KEY) {
            assert!(!r.out.contains("fn-key"), "{}", r.out);
        }
    }
}
