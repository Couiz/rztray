//! Game mode: `game-mode`, with the locks of the keyboards whose firmware
//! applies them (`--alt-tab`, `--alt-f4`, `--combo`, `--profile`).

use rzproto::cap::gamemode::{self, Combo, COMBOS};
use rzproto::catalog::{Cap, GameModeCmd};
use rzproto::{CapKind, Key, Session};

use super::{on_off, parse_num, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "game-mode",
    cap: Some(CapKind::GameMode),
    args: "[on | off]",
    help,
    run,
}];

fn help(cap: Option<&Cap>) -> String {
    match cap {
        Some(Cap::GameMode {
            cmd: GameModeCmd::Selection5a,
        }) => "game mode; the keyboard locks the Win key, and with --alt-tab on|off, \
               --alt-f4 on|off, --combo 1..3 KEY[+KEY] | off what you choose, per profile \
               (--profile N, default: the active one)"
            .into(),
        Some(Cap::GameMode {
            cmd: GameModeCmd::Laptop08,
        }) => "game mode".into(),
        _ => "game mode (the game-mode LED)".into(),
    }
}

pub fn show(on: bool) -> String {
    on_off(on).into()
}

/// What a `game-mode` command line asks for.
#[derive(Default)]
struct Args {
    on: Option<bool>,
    alt_tab: Option<bool>,
    alt_f4: Option<bool>,
    /// `--combo N`: the combo (0-based) and its keys, `None` for off.
    combos: Vec<(usize, Option<Combo>)>,
    profile: Option<u8>,
}

impl Args {
    fn locks(&self) -> bool {
        self.alt_tab.is_some() || self.alt_f4.is_some() || !self.combos.is_empty()
    }
}

fn parse_on_off(w: Option<&&str>, what: &str) -> CliResult<bool> {
    match w {
        Some(&"on") => Ok(true),
        Some(&"off") => Ok(false),
        _ => usage(format!("{what} needs on or off")),
    }
}

/// A key of a combo: a name as listed by `keys`, or a firmware key id.
fn parse_key(w: &str) -> CliResult<u8> {
    if let Some(k) = Key::from_name(w) {
        return Ok(k.id);
    }
    let id = match w.strip_prefix("0x") {
        Some(h) => u8::from_str_radix(h, 16).ok(),
        None => w.parse().ok(),
    };
    id.map_or_else(|| usage(format!("unknown key: {w}")), Ok)
}

/// `off`, or one or two keys joined with `+`.
fn parse_combo(w: &str) -> CliResult<Option<Combo>> {
    if w == "off" {
        return Ok(None);
    }
    let ids = w
        .split('+')
        .map(parse_key)
        .collect::<CliResult<Vec<u8>>>()?;
    if ids.len() > 2 {
        return usage("a combo has one or two keys");
    }
    Ok(Some(Combo::new(&ids)?))
}

fn parse(args: &[&str]) -> CliResult<Args> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(w) = it.next() {
        match *w {
            "on" | "off" if a.on.is_none() => a.on = Some(*w == "on"),
            "--alt-tab" => a.alt_tab = Some(parse_on_off(it.next(), "--alt-tab")?),
            "--alt-f4" => a.alt_f4 = Some(parse_on_off(it.next(), "--alt-f4")?),
            "--combo" => {
                let (Some(n), Some(keys)) = (it.next(), it.next()) else {
                    return usage("--combo needs a number and KEY[+KEY] or off");
                };
                let n: usize = parse_num(n, "combo")?;
                if !(1..=COMBOS).contains(&n) {
                    return usage(format!("combo must be 1..{COMBOS}"));
                }
                a.combos.push((n - 1, parse_combo(keys)?));
            }
            "--profile" => {
                let Some(n) = it.next() else {
                    return usage("--profile needs a number");
                };
                a.profile = Some(parse_num(n, "profile")?);
            }
            _ => return wrong("game-mode", args).map(|_| Args::default()),
        }
    }
    Ok(a)
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let a = parse(args)?;
    if (a.locks() || a.profile.is_some()) && !gamemode::has_selection(s) {
        // The rzproto error names what the device lacks.
        gamemode::selection(s, 1)?;
    }
    if a.on.is_none() && !a.locks() {
        outln!(io, "{}", show(gamemode::game_mode(s)?));
        if gamemode::has_selection(s) {
            let slot = match a.profile {
                Some(p) => p,
                None => gamemode::active_slot(s)?,
            };
            show_locks(s, io, slot)?;
        }
        return Ok(());
    }
    if let Some(on) = a.on {
        was(s, io, gamemode::game_mode, show)?;
        gamemode::set_game_mode(s, on)?;
    }
    if !a.locks() {
        return Ok(());
    }
    let slot = match a.profile {
        Some(p) => p,
        None => gamemode::active_slot(s)?,
    };
    // Synapse's order: the combos' keys (a combo that is off has none),
    // then the selection that locks them.
    if !a.combos.is_empty() {
        let mut combos = gamemode::combos(s, slot)?;
        if !s.is_verified() {
            outln!(io, "was: {}", combos_line(&combos));
        }
        for &(i, c) in &a.combos {
            combos[i] = c.unwrap_or(Combo::NONE);
        }
        gamemode::set_combos(s, slot, &combos)?;
    }
    let cur = gamemode::selection(s, slot)?;
    if !s.is_verified() {
        outln!(io, "was: {cur}");
    }
    let mut want = cur;
    if let Some(on) = a.alt_tab {
        want = want.with_alt_tab(on);
    }
    if let Some(on) = a.alt_f4 {
        want = want.with_alt_f4(on);
    }
    for &(i, c) in &a.combos {
        want = want.with_combo(i, c.is_some());
    }
    gamemode::set_selection(s, slot, want)?;
    Ok(())
}

fn combos_line(c: &[Combo; COMBOS]) -> String {
    let parts: Vec<String> = c
        .iter()
        .enumerate()
        .map(|(i, c)| format!("combo {} {c}", i + 1))
        .collect();
    parts.join(", ")
}

/// The locks of profile `slot`, and its combos when the keyboard has
/// them.
fn show_locks(s: &mut Session, io: &mut Io, slot: u8) -> CliResult {
    let v = gamemode::selection(s, slot)?;
    outln!(io, "profile {slot}: {v}");
    // Not every keyboard with the selection has the combos.
    if let Ok(c) = gamemode::combos(s, slot) {
        outln!(io, "{}", combos_line(&c));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{found, run as run_line, FakeHost};
    use rzproto::io::fake::FakeDevice;

    /// The Huntsman V3 HE Mini (02E4): firmware selection, five profiles,
    /// combos. Game mode off, profile 2 active, Win lock only.
    fn selection_kbd() -> (FakeHost, FakeDevice) {
        let fake = FakeDevice::default();
        fake.answer(0x03, 0x80, &[0, 8, 0]);
        fake.answer(0x05, 0x84, &[2]);
        fake.answer(0x00, 0xda, &[2, 0x03, 0x00]);
        fake.answer(0x00, 0xdd, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let host = FakeHost::new(vec![(found(0x02e4, 1), fake.clone())]);
        (host, fake)
    }

    #[test]
    fn shows_and_sets_the_locks() {
        let (mut host, fake) = selection_kbd();
        let r = run_line(&mut host, "game-mode");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "off\nprofile 2: locks: win\ncombo 1 none, combo 2 none, combo 3 none\n"
        );

        fake.clear_log();
        fake.remember_writes(true);
        let r = run_line(&mut host, "game-mode on --alt-tab on --combo 1 lalt+tab");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "was: off\nwas: combo 1 none, combo 2 none, combo 3 none\nwas: locks: win\n"
        );
        assert_eq!(
            fake.sent_lines(),
            [
                "03/80 [new] n=3 000800",
                "03/00 [new] n=3 000801",
                "03/80 [new] n=3 000800",
                "05/84 [new] n=1 00",
                "00/dd [new] n=10 02000000000000000000",
                "00/5d [new] n=10 02023c10000000000000",
                "00/dd [new] n=10 02000000000000000000",
                "00/da [new] n=3 020000",
                "00/da [new] n=3 020000",
                "00/5a [new] n=3 020702",
                "00/da [new] n=3 020000",
            ]
        );
        let r = run_line(&mut host, "game-mode --profile 2");
        assert_eq!(
            r.out,
            "on\nprofile 2: locks: win, alt+tab, combo 1\n\
             combo 1 lalt+tab, combo 2 none, combo 3 none\n"
        );

        // The 2-byte form when the combos stay as they are. The fake
        // would remember those 2 bytes alone, so it answers by hand.
        fake.remember_writes(false);
        fake.answer(0x00, 0xda, &[2, 0x0f, 0x02]);
        fake.clear_log();
        let r = run_line(&mut host, "game-mode --alt-f4 on --profile 2");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert!(fake
            .sent_lines()
            .contains(&"00/5a [new] n=2 020f".to_string()));
    }

    #[test]
    fn locks_need_the_selection() {
        let info = rzproto::catalog::by_pid(0x025a).unwrap();
        let fake = crate::testing::kbd_fake(info.link);
        let mut host = FakeHost::new(vec![(found(0x025a, 1), fake.clone())]);
        let r = run_line(&mut host, "kbd game-mode on --alt-tab on");
        assert!(r.result.is_err());
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn parses_the_options() {
        let a = parse(&[
            "on",
            "--alt-tab",
            "on",
            "--combo",
            "2",
            "lalt+f4",
            "--profile",
            "3",
        ])
        .ok()
        .unwrap();
        assert_eq!(a.on, Some(true));
        assert_eq!(a.alt_tab, Some(true));
        assert_eq!(a.alt_f4, None);
        assert_eq!(a.profile, Some(3));
        assert_eq!(a.combos.len(), 1);
        assert_eq!(a.combos[0].0, 1);
        assert_eq!(a.combos[0].1.unwrap().ids(), [60, 115]);

        let a = parse(&["--combo", "1", "off", "--alt-f4", "off"])
            .ok()
            .unwrap();
        assert_eq!(a.on, None);
        assert_eq!(a.alt_f4, Some(false));
        assert!(a.combos[0].1.is_none());
        let a = parse(&["--combo", "3", "0x7f+k"]).ok().unwrap();
        assert_eq!(a.combos[0].1.unwrap().ids(), [127, 38]);

        for bad in [
            &["maybe"][..],
            &["on", "off"],
            &["--alt-tab"],
            &["--alt-tab", "yes"],
            &["--combo", "4", "k"],
            &["--combo", "1"],
            &["--combo", "1", "a+b+c"],
            &["--combo", "1", "nokey"],
            &["--profile"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
