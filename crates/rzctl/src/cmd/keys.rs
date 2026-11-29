//! Keyboard and keypad keys: `key`, `keys`.

use rzproto::cap::{keys, profiles};
use rzproto::catalog::Cap;
use rzproto::{CapKind, Key, Layer, Session};

use super::buttons::{layer_name, parse_action};
use super::{parse_num, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "key",
        cap: Some(CapKind::Keys),
        args: "[NAME [ACTION]] [--hypershift] [--profile N]",
        help: |_| {
            "key assignments in an onboard profile (default: the active one); NAME as listed by keys"
                .into()
        },
        run: key,
    },
    Verb {
        name: "keys",
        cap: Some(CapKind::Keys),
        args: "",
        help: |_| "list the key names".into(),
        run: list,
    },
];

/// The profile slots `--profile` may name: the entry's, else just 1.
fn slots(s: &Session) -> u8 {
    match s.has(CapKind::Profiles) {
        Some(Cap::Profiles { slots }) => *slots,
        _ => 1,
    }
}

/// `key` arguments: the words left, the layer and the profile asked for.
fn key_args<'a>(rest: &[&'a str], slots: u8) -> CliResult<(Vec<&'a str>, Layer, Option<u8>)> {
    let mut words = Vec::new();
    let mut layer = Layer::Normal;
    let mut profile = None;
    let mut it = rest.iter();
    while let Some(w) = it.next() {
        match *w {
            "--hypershift" => layer = Layer::Hypershift,
            "--profile" => {
                let Some(n) = it.next() else {
                    return usage("--profile needs a number");
                };
                let n: u8 = parse_num(n, "profile")?;
                if !(1..=slots).contains(&n) {
                    return usage(format!("profile must be 1..{slots}"));
                }
                profile = Some(n);
            }
            w => words.push(w),
        }
    }
    Ok((words, layer, profile))
}

/// The keys `key` lists and `keys` names: those of the board's layout
/// (read from it). The BlackWidow V3 Pro, verified, keeps listing every
/// key without reading its layout, as it always did.
fn board_keys(s: &mut Session) -> CliResult<Vec<Key>> {
    if s.is_verified() {
        return Ok(keys::known_keys(s));
    }
    Ok(keys::device_keys(s)?)
}

fn key(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (words, layer, profile) = key_args(args, slots(s))?;
    let profile = match profile {
        Some(p) => p,
        None if s.has(CapKind::Profiles).is_some() => profiles::active(s)?,
        None => 1,
    };
    match words.split_first() {
        None => {
            let list = board_keys(s)?;
            let ids: Vec<u8> = list.iter().map(|k| k.id).collect();
            // Eight keys per request on boards that read them in batches.
            let got = keys::key_actions(s, profile, &ids, layer)?;
            for (k, r) in list.iter().zip(got) {
                match r {
                    Ok(a) => outln!(io, "{:<18}{a}{}", k.name, layer_name(layer)),
                    Err(e) => outln!(io, "{:<18}? ({e})", k.name),
                }
            }
        }
        Some((name, action)) => {
            let Some(k) = keys::find_key(s, name) else {
                return usage(format!("unknown key: {name}"));
            };
            if action.is_empty() {
                outln!(
                    io,
                    "{}{}",
                    keys::key_action(s, profile, k.id, layer)?,
                    layer_name(layer)
                );
            } else {
                let action = parse_action(action)?;
                was(
                    s,
                    io,
                    |s| keys::key_action(s, profile, k.id, layer),
                    |a| format!("{a}{}", layer_name(layer)),
                )?;
                keys::set_key_action(s, profile, k.id, layer, &action)?;
            }
        }
    }
    Ok(())
}

fn list(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("keys", args);
    }
    let names: Vec<&str> = board_keys(s)?.iter().map(|k| k.name).collect();
    outln!(io, "{}", names.join(" "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use rzproto::io::fake::FakeDevice;

    use crate::testing::{found, run, FakeHost};

    /// An untested board on a fake that answers profile 1 and layout
    /// `layout`.
    fn board(pid: u16, layout: u8) -> (FakeHost, FakeDevice) {
        let fake = FakeDevice::default();
        fake.answer(0x05, 0x84, &[1]);
        fake.answer(0x00, 0x86, &[layout, 0, 0]);
        let host = FakeHost::new(vec![(found(pid, 1), fake.clone())]);
        (host, fake)
    }

    fn ok(host: &mut FakeHost, line: &str) -> String {
        let r = run(host, line);
        assert!(r.result.is_ok(), "{line}: {:?}", r.result);
        r.out
    }

    fn frame(head: &str, args: &[u8], size: usize) -> String {
        let mut a = args.to_vec();
        a.resize(size, 0);
        let hex: String = a.iter().map(|b| format!("{b:02x}")).collect();
        format!("{head} n={size} {hex}")
    }

    #[test]
    fn batch_boards_list_their_layout_eight_keys_a_request() {
        // Huntsman V3 HE Magnetic Mini 65%, US: 66 keys.
        let (mut host, fake) = board(0x02e4, 1);
        let names = ok(&mut host, "keys");
        assert!(names.starts_with("esc 1 2 "), "{names}");
        assert!(!names.contains("f1 ") && !names.contains("non-us-hash"));
        let n = names.split_whitespace().count();
        assert_eq!(fake.sent_lines(), ["00/86 [new] n=3 000000"]);

        fake.answer(0x02, 0x9e, &[1, 31, 0, 2, 2, 0, 0x04]);
        fake.clear_log();
        let out = ok(&mut host, "key");
        assert_eq!(out.lines().count(), n);
        assert!(out.contains("\na                 key a\n"), "{out}");
        let sent = fake.sent_lines();
        assert_eq!(sent[..2], ["05/84 [new] n=1 00", "00/86 [new] n=3 000000"]);
        assert_eq!(sent.len() - 2, n.div_ceil(8));
        assert!(sent[2..]
            .iter()
            .all(|l| l.starts_with("02/9e [new] n=80 01")));

        fake.clear_log();
        fake.answer(0x02, 0x9e, &[2, 31, 0, 2, 2, 0, 0x04]);
        assert_eq!(ok(&mut host, "key a --profile 2"), "key a\n");
        assert_eq!(fake.sent_lines(), [frame("02/9e [new]", &[2, 31], 80)]);
    }

    #[test]
    fn analog_v1_boards_write_keys_with_their_actuation() {
        // Huntsman V2 Analog: 02/92 reads, 02/12 writes.
        let (mut host, fake) = board(0x0266, 1);
        fake.answer(0x02, 0x92, &[1, 31, 0, 0x50, 0x40, 2, 2, 0, 0x04]);
        fake.remember_writes(true);
        assert_eq!(ok(&mut host, "key a key esc"), "was: key a\n");
        assert_eq!(
            fake.sent_lines(),
            [
                "05/84 [new] n=1 00",
                "02/92 [new] n=10 011f0000000000000000",
                "02/92 [new] n=10 011f0000000000000000",
                "02/12 [new] n=10 011f0050400202002900",
                "02/92 [new] n=10 011f0000000000000000",
            ]
        );
    }

    #[test]
    fn keypads_name_their_buttons() {
        // Tartarus V2 Pro: keypad buttons beside its keyboard keys.
        let (mut host, fake) = board(0x02eb, 0);
        let names = ok(&mut host, "keys");
        assert!(names.starts_with("grave 1 2 3 4 5 tab"), "{names}");
        assert!(names.ends_with("fn profile-cycle keymap-cycle stick-button\n"));
        fake.answer(0x02, 0x9e, &[1, 217, 0, 1, 1, 4]);
        fake.clear_log();
        assert_eq!(ok(&mut host, "key profile-cycle"), "back\n");
        assert_eq!(
            fake.sent_lines(),
            [
                "05/84 [new] n=1 00".to_string(),
                frame("02/9e [new]", &[1, 217], 80),
            ]
        );
        // Keyboards do not have them.
        let (mut kbd, _) = board(0x02e4, 1);
        assert!(run(&mut kbd, "key profile-cycle").result.is_err());
    }
}
