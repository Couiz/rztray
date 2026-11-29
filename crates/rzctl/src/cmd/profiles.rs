//! Onboard profiles: `profile` (the one in use, or switch) and
//! `profiles` (every slot).

use rzproto::cap::profiles;
use rzproto::catalog::Cap;
use rzproto::{CapKind, Session};

use super::{parse_num, was, wrong, Verb};
use crate::{outln, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "profile",
        cap: Some(CapKind::Profiles),
        args: "[N]",
        help: |c| match c {
            Some(Cap::Profiles { slots }) => format!("onboard profile in use, 1..{slots}"),
            _ => "onboard profile in use".into(),
        },
        run,
    },
    Verb {
        name: "profiles",
        cap: Some(CapKind::Profiles),
        args: "",
        help: |_| "the onboard profile slots: active, filled or empty, with Synapse's names".into(),
        run: run_list,
    },
];

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", profiles::active(s)?),
        [n] => {
            let n = parse_num(n, "profile")?;
            was(s, io, profiles::active, |p| p.to_string())?;
            profiles::set_active(s, n)?;
        }
        _ => return wrong("profile", args),
    }
    Ok(())
}

/// One line per slot: `2  filled  FPS`. Names are read for filled slots
/// but 1 (which never has one); a name that cannot be read is left out.
fn run_list(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("profiles", args);
    }
    let slots = profiles::slots(s)?;
    let active = profiles::active(s)?;
    let filled = profiles::list(s)?;
    for id in 1..=slots {
        let state = if id == active {
            "active"
        } else if filled.contains(&id) {
            "filled"
        } else {
            "empty"
        };
        let name = if filled.contains(&id) {
            profiles::name(s, id).ok().flatten()
        } else {
            None
        };
        let name = name.filter(|n| !n.is_empty());
        match name {
            Some(n) => outln!(io, "{id}  {state:<8}{n}"),
            None => outln!(io, "{id}  {state}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rzproto::catalog::{all, Status};
    use rzproto::io::fake::FakeDevice;
    use rzproto::{DeviceInfo, Link};

    use crate::testing::{found, kbd_fake, run, FakeHost};

    /// An untested mouse with four profile slots.
    fn untested() -> &'static DeviceInfo {
        all()
            .find(|d| {
                d.status == Status::FromSynapse
                    && d.iface().is_some()
                    && d.link != Link::Bluetooth
                    && d.has(|c| matches!(c, rzproto::catalog::Cap::Profiles { slots: 4 }))
            })
            .expect("the catalog has an untested device with four profiles")
    }

    fn list_line() -> String {
        format!("05/81 [new] n=80 {}", "00".repeat(80))
    }

    fn ok(host: &mut FakeHost, line: &str) -> String {
        let r = run(host, line);
        assert!(r.result.is_ok(), "{line}: {:?}", r.result);
        r.out
    }

    #[test]
    fn untested_devices_read_switch_and_read_back() {
        let info = untested();
        let fake = FakeDevice::default();
        fake.set_link(info.link);
        fake.answer(0x05, 0x84, &[1]);
        fake.answer(0x05, 0x81, &[2, 1, 2]);
        let mut host = FakeHost::new(vec![(found(info.pid, 1), fake.clone())]);
        assert_eq!(ok(&mut host, "profile"), "1\n");

        fake.clear_log();
        let r = run(&mut host, "profile 2");
        // The fake still answers 1 to the read back.
        assert!(r.result.is_err());
        assert_eq!(r.out, "was: 1\n");
        let l = list_line();
        assert_eq!(
            fake.sent_lines(),
            [
                "05/84 [new] n=1 00",
                l.as_str(),
                "05/04 [new] n=1 02",
                "05/84 [new] n=1 00",
            ]
        );
        fake.answer(0x05, 0x84, &[2]);
        assert_eq!(ok(&mut host, "profile 2"), "was: 2\n");
        // Empty slots and slots past the entry's are refused.
        for n in ["3", "5"] {
            fake.clear_log();
            assert!(run(&mut host, &format!("profile {n}")).result.is_err());
            assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        }
    }

    #[test]
    fn lists_every_slot() {
        let k = kbd_fake(Link::Dongle);
        let mut name = vec![2, 0, 0, 0, 64];
        name.extend_from_slice(&[0x5a; 16]);
        name.extend_from_slice(b"FPS");
        k.answer(0x05, 0x88, &name);
        let mut host = FakeHost::new(vec![(found(0x025c, 1), k.clone())]);
        assert_eq!(
            ok(&mut host, "kbd profiles"),
            "1  active\n2  filled  FPS\n3  empty\n4  empty\n"
        );
        let l = list_line();
        let chunk = |off: &str| format!("05/88 [new] n=69 02{off}0000{}", "00".repeat(64));
        assert_eq!(
            k.sent_lines(),
            [
                "05/84 [new] n=1 00".to_string(),
                l,
                chunk("0000"),
                chunk("0040"),
            ]
        );

        // A slot whose name cannot be read is listed without one.
        k.status(0x05, 0x88, 5);
        assert_eq!(
            ok(&mut host, "kbd profiles"),
            "1  active\n2  filled\n3  empty\n4  empty\n"
        );
        assert!(run(&mut host, "kbd profiles 2").result.is_err());
    }
}
