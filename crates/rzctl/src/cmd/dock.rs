//! Docks and chargers: `dock-charging`, `dock-sync`, `charging-effect`,
//! `paired`.
//!
//! The verbs of a [`DockMask`] feature have no help line on devices
//! without that feature (their help text is empty). Pairing is not
//! offered: `paired` only lists what the receiver has.

use rzproto::cap::dock;
use rzproto::catalog::{Cap, DockMask};
use rzproto::{CapKind, Session};

use super::{line, on_off, was, wrong, Verb};
use crate::{outln, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "dock-charging",
        cap: Some(CapKind::Dock),
        args: "",
        help: |c| {
            feature_help(
                c,
                DockMask::CHARGE_STATUS,
                "the charging state of the device on the dock (raw code)",
            )
        },
        run: charging,
    },
    Verb {
        name: "dock-sync",
        cap: Some(CapKind::Dock),
        args: "[on | off]",
        help: |c| {
            feature_help(
                c,
                DockMask::LED_SYNC,
                "the dock's LED follows the docked device (unconfirmed)",
            )
        },
        run: sync,
    },
    Verb {
        name: "charging-effect",
        cap: Some(CapKind::Dock),
        args: "[on | off]",
        help: |c| {
            feature_help(
                c,
                DockMask::CHARGING_EFFECT,
                "the lighting effect while a device charges",
            )
        },
        run: charging_effect,
    },
    Verb {
        name: "paired",
        cap: Some(CapKind::Dock),
        args: "",
        help: |c| {
            feature_help(
                c,
                DockMask::PAIRED,
                "the devices paired with the receiver inside (read only)",
            )
        },
        run: paired,
    },
];

/// `text` when the entry has feature `f`, else nothing (no help line).
fn feature_help(c: Option<&Cap>, f: DockMask, text: &str) -> String {
    match c {
        Some(Cap::Dock { features }) if features.contains(f) => text.into(),
        _ => String::new(),
    }
}

/// The dock lines of `status`: every feature the entry has.
pub fn status(s: &mut Session, io: &mut Io) {
    if dock::has_feature(s, DockMask::CHARGE_STATUS) {
        line(
            io,
            "docked charge",
            dock::charge_status(s),
            dock::format_charge_status,
        );
    }
    if dock::has_feature(s, DockMask::LED_SYNC) {
        line(io, "dock led sync", dock::led_sync(s), |on| {
            on_off(on).into()
        });
    }
    if dock::has_feature(s, DockMask::CHARGING_EFFECT) {
        line(io, "charging fx", dock::charging_effect(s), |on| {
            on_off(on).into()
        });
    }
    if dock::has_feature(s, DockMask::PAIRED) {
        line(io, "paired", dock::paired(s), |p| dock::format_paired(&p));
    }
}

fn on_off_arg(verb: &str, args: &[&str]) -> CliResult<bool> {
    match args {
        ["on"] => Ok(true),
        ["off"] => Ok(false),
        _ => wrong(verb, args).map(|_| false),
    }
}

fn charging(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("dock-charging", args);
    }
    outln!(
        io,
        "{}",
        dock::format_charge_status(dock::charge_status(s)?)
    );
    Ok(())
}

fn sync(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if args.is_empty() {
        outln!(io, "{}", on_off(dock::led_sync(s)?));
        return Ok(());
    }
    let on = on_off_arg("dock-sync", args)?;
    was(s, io, dock::led_sync, |b| on_off(b).into())?;
    dock::set_led_sync(s, on)?;
    Ok(())
}

fn charging_effect(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if args.is_empty() {
        outln!(io, "{}", on_off(dock::charging_effect(s)?));
        return Ok(());
    }
    let on = on_off_arg("charging-effect", args)?;
    was(s, io, dock::charging_effect, |b| on_off(b).into())?;
    dock::set_charging_effect(s, on)?;
    Ok(())
}

fn paired(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("paired", args);
    }
    let slots = dock::paired(s)?;
    if slots.is_empty() {
        outln!(io, "none");
    }
    for (i, slot) in slots.into_iter().enumerate() {
        outln!(io, "{}: {}", i + 1, dock::format_slot(slot));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rzproto::io::fake::FakeDevice;

    use crate::testing::{found, run, FakeHost};
    use crate::CliError;

    /// The Mouse Dock (charging state, LED sync, charging effect) and the
    /// HyperFlux V2 mat (a receiver: the paired list only).
    fn desk() -> (FakeHost, FakeDevice, FakeDevice) {
        let dock = FakeDevice::default();
        dock.answer(0x00, 0xbb, &[1]);
        dock.answer(0x03, 0x8f, &[1, 0, 0]);
        dock.answer(0x03, 0x90, &[1]);
        dock.answer(0x00, 0x84, &[0, 0]);
        let mat = FakeDevice::default();
        mat.set_link(rzproto::Link::Dongle);
        mat.answer(0x00, 0xbf, &[2, 3, 0x00, 0xe6, 0, 0xff, 0xff]);
        mat.answer(0x00, 0x84, &[0, 0]);
        (
            FakeHost::new(vec![
                (found(0x007e, 1), dock.clone()),
                (found(0x00cf, 2), mat.clone()),
            ]),
            dock,
            mat,
        )
    }

    fn sent(fake: &FakeDevice) -> Vec<String> {
        let lines = fake.sent_lines();
        fake.clear_log();
        lines
    }

    #[test]
    fn verbs_read_before_writing() {
        let (mut host, dock, mat) = desk();

        let r = run(&mut host, "dock-charging");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "code 1 (not decoded)\n");
        assert_eq!(sent(&dock), ["00/bb [new] n=1 00"]);

        dock.remember_writes(true);
        let r = run(&mut host, "dock-sync on");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: off\n");
        assert_eq!(
            sent(&dock),
            [
                "03/8f [new] n=3 010000",
                "03/0f [new] n=3 010001",
                "03/8f [new] n=3 010000"
            ]
        );

        let r = run(&mut host, "charging-effect off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: on\n");
        assert_eq!(
            sent(&dock),
            [
                "03/90 [new] n=1 00",
                "03/10 [new] n=1 00",
                "03/90 [new] n=1 00"
            ]
        );
        let r = run(&mut host, "charging-effect maybe");
        assert!(matches!(r.result, Err(CliError::Usage(_))));
        assert!(sent(&dock).is_empty());

        // Without a selector the first dock-capable device is chosen,
        // which here has no paired list; the selector reaches the mat.
        let r = run(&mut host, "paired");
        assert!(matches!(r.result, Err(CliError::Device(_))));
        assert!(sent(&dock).is_empty());
        let r = run(&mut host, "00cf paired");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "1: Razer Viper V4 Pro (00e6, status 3)\n2: empty\n");
        let s = mat.sent();
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].class, s[0].id, s[0].transaction_id), (0, 0xbf, 0xe0));
        let r = run(&mut host, "00cf paired now");
        assert!(matches!(r.result, Err(CliError::Usage(_))));
    }

    #[test]
    fn status_and_help_show_what_the_dock_has() {
        let (mut host, _, _) = desk();
        let r = run(&mut host, "007e status");
        assert!(r.result.is_ok(), "{:?}", r.result);
        for l in [
            "docked charge  code 1 (not decoded)\n",
            "dock led sync  off\n",
            "charging fx    on\n",
        ] {
            assert!(r.out.contains(l), "{l}{}", r.out);
        }
        assert!(!r.out.contains("paired"), "{}", r.out);
        let r = run(&mut host, "00cf status");
        assert!(
            r.out
                .contains("paired         Razer Viper V4 Pro (00e6, status 3), empty\n"),
            "{}",
            r.out
        );

        let r = run(&mut host, "007e help");
        for v in ["dock-charging", "dock-sync", "charging-effect"] {
            assert!(r.out.contains(&format!("\n  {v} ")), "{v}: {}", r.out);
        }
        assert!(!r.out.contains("paired"), "{}", r.out);
        let r = run(&mut host, "00cf help");
        assert!(r.out.contains("\n  paired "), "{}", r.out);
        assert!(!r.out.contains("dock-sync"), "{}", r.out);
    }
}
