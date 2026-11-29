//! Analog and Hall-effect keys: `actuation`, `rapid-trigger`, `snap-tap`,
//! `snap-tap-key`, `dead-zone`, `dual-key`.
//!
//! Every setting is per onboard profile: `--profile N`, else the one in
//! use. Distances are in millimetres (`1.5` or `1.5mm`). Every analog
//! board is untested, so each setting is read (and printed) before it is
//! written, and read back after.

use std::fmt::Display;

use rzproto::cap::analog::{
    self, format_mm, DualKey, RapidTrigger, Scale, SingleSnap, SingleSnapTap, SnapMode, SnapPair,
    SnapTap, ALL_KEYS, MAX_PAIRS,
};
use rzproto::cap::{keys, profiles};
use rzproto::catalog::{AnalogMask, Cap};
use rzproto::{CapKind, Session};

use super::{on_off, parse_num, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "actuation",
        cap: Some(CapKind::Analog),
        args: "[KEY | all] [MM [RELEASE]] [--profile N]",
        help: actuation_help,
        run: actuation,
    },
    Verb {
        name: "rapid-trigger",
        cap: Some(CapKind::Analog),
        args: "[KEY | all] [on|off [MM [RELEASE]]] [--profile N]",
        help: rapid_help,
        run: rapid_trigger,
    },
    Verb {
        name: "snap-tap",
        cap: Some(CapKind::Analog),
        args: "[off | on [KEY+KEY[:MODE]...]] [--profile N]",
        help: |c| {
            if has(c, AnalogMask::SNAP_TAP) {
                let modes: Vec<&str> = SnapMode::NAMES.iter().map(|(n, _)| *n).collect();
                format!(
                    "Snap Tap: up to {MAX_PAIRS} key pairs, e.g. a+d or a+d:deeper; when \
                     both are down, MODE wins: {} (default last)",
                    modes.join("|")
                )
            } else {
                String::new()
            }
        },
        run: snap_tap,
    },
    Verb {
        name: "snap-tap-key",
        cap: Some(CapKind::Analog),
        args: "[off | on [KEY=KEY...]] [--profile N]",
        help: |c| {
            if has(c, AnalogMask::SNAP_TAP) {
                format!(
                    "single-key Snap Tap: up to {MAX_PAIRS} KEY=OTHER, pressing KEY releases OTHER"
                )
            } else {
                String::new()
            }
        },
        run: snap_tap_key,
    },
    Verb {
        name: "dead-zone",
        cap: Some(CapKind::Analog),
        args: "[LEVEL] [--profile N]",
        help: |c| match c {
            Some(Cap::Analog {
                dead_zone: Some(l), ..
            }) => format!(
                "bottom dead zone: how far from the bottom keys stop changing, \
                 raw level {} (higher is deeper)",
                analog::level_list(l)
            ),
            _ => String::new(),
        },
        run: dead_zone,
    },
    Verb {
        name: "dual-key",
        cap: Some(CapKind::Analog),
        args: "[off | on [KEY...]] [--profile N]",
        help: |c| {
            if has(c, AnalogMask::DUAL_KEY_PRIORITY) {
                format!("dual-key priority, for up to {MAX_PAIRS} keys")
            } else {
                String::new()
            }
        },
        run: dual_key,
    },
];

fn has(c: Option<&Cap>, bit: AnalogMask) -> bool {
    match c {
        Some(Cap::Analog { features, .. }) => features.contains(bit),
        // `rzctl help` without a device lists every verb.
        _ => true,
    }
}

fn range(c: Option<&Cap>) -> String {
    match c.and_then(analog::scale_of) {
        Some(sc) => {
            let (lo, hi) = sc.range();
            format!("{}..{} mm", format_mm(lo), format_mm(hi))
        }
        None => "mm".into(),
    }
}

fn actuation_help(c: Option<&Cap>) -> String {
    if !has(c, AnalogMask::ACTUATION) {
        return String::new();
    }
    if c.and_then(analog::scale_of) == Some(Scale::V1) {
        return format!("where a key actuates, {}; one key at a time", range(c));
    }
    format!(
        "where a key, or every key (all, or no KEY), actuates, {}; it lets go 0.1 mm \
         above unless RELEASE says. Write distances as 1.5 or 1.5mm",
        range(c)
    )
}

fn rapid_help(c: Option<&Cap>) -> String {
    if !has(c, AnalogMask::RAPID_TRIGGER) {
        return String::new();
    }
    let mut text = format!(
        "rapid trigger of a key or every key: how far it moves to press again (MM) and \
         to let go (RELEASE, default MM), {}",
        range(c)
    );
    if has(c, AnalogMask::CONTINUOUS_RAPID_TRIGGER) {
        text.push_str("; rapid-trigger continuous [on|off]");
    }
    text
}

// ---- arguments --------------------------------------------------------------------

/// The words left after `--profile N`, and the profile: N, else the one
/// in use on boards with onboard profiles, else 1.
fn profile_args<'a>(s: &mut Session, args: &[&'a str]) -> CliResult<(Vec<&'a str>, u8)> {
    let (words, profile) = split_profile(args)?;
    Ok((words, resolve_profile(s, profile)?))
}

/// `args` without `--profile N`, and N; no I/O.
fn split_profile<'a>(args: &[&'a str]) -> CliResult<(Vec<&'a str>, Option<u8>)> {
    let mut words = Vec::new();
    let mut profile = None;
    let mut it = args.iter();
    while let Some(w) = it.next() {
        if *w == "--profile" {
            let Some(n) = it.next() else {
                return usage("--profile needs a number");
            };
            profile = Some(parse_num(n, "profile")?);
        } else {
            words.push(*w);
        }
    }
    Ok((words, profile))
}

/// The profile given, else the active one (read from the device when it
/// has profiles), else 1.
fn resolve_profile(s: &mut Session, profile: Option<u8>) -> CliResult<u8> {
    Ok(match profile {
        Some(p) => p,
        None if s.has(CapKind::Profiles).is_some() => profiles::active(s)?,
        None => 1,
    })
}

/// A key by name, `all` for every key.
fn key_word(s: &Session, w: &str) -> Option<u8> {
    if w == "all" {
        return Some(ALL_KEYS);
    }
    keys::find_key(s, w).map(|k| k.id)
}

fn key_id(s: &Session, w: &str) -> CliResult<u8> {
    match key_word(s, w) {
        Some(ALL_KEYS) | None => usage(format!("unknown key: {w}")),
        Some(id) => Ok(id),
    }
}

/// A distance: `1.5` or `1.5mm`.
fn parse_mm(w: &str) -> CliResult<f32> {
    parse_num(w.trim_end_matches("mm"), "distance")
}

fn parse_on_off(v: &str) -> CliResult<bool> {
    match v {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => usage(format!("expected on or off: {v}")),
    }
}

/// Reads the current value; on untested boards (every analog board)
/// prints it as `was`.
fn current<T: Display>(
    s: &mut Session,
    io: &mut Io,
    read: impl FnOnce(&mut Session) -> rzproto::Result<T>,
) -> CliResult<T> {
    let v = read(s)?;
    if !s.is_verified() {
        outln!(io, "was: {v}");
    }
    Ok(v)
}

/// The keys of the board, for the per-key lists.
fn board_keys(s: &mut Session) -> CliResult<Vec<rzproto::Key>> {
    Ok(analog::analog_keys(s)?)
}

fn show_list<T: Display>(io: &mut Io, names: &[&str], got: Vec<rzproto::Result<T>>) {
    for (name, r) in names.iter().zip(got) {
        match r {
            Ok(v) => outln!(io, "{name:<18}{v}"),
            Err(e) => outln!(io, "{name:<18}? ({e})"),
        }
    }
}

// ---- actuation --------------------------------------------------------------------

fn actuation(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (words, profile) = profile_args(s, args)?;
    let v1 = analog::scale(s)? == Scale::V1;
    // `actuation KEY ...` or `actuation MM ...` (every key).
    let (key, rest) = match words.split_first() {
        None => {
            if !v1 {
                match analog::actuation(s, profile, ALL_KEYS) {
                    Ok(a) => outln!(io, "{:<18}{a}", "all"),
                    Err(e) => outln!(io, "{:<18}? ({e})", "all"),
                }
            }
            let list = board_keys(s)?;
            let ids: Vec<u8> = list.iter().map(|k| k.id).collect();
            let names: Vec<&str> = list.iter().map(|k| k.name).collect();
            let got = analog::actuations(s, profile, &ids)?;
            show_list(io, &names, got);
            return Ok(());
        }
        Some((w, rest)) => match key_word(s, w) {
            Some(id) => (id, rest),
            None => (ALL_KEYS, &words[..]),
        },
    };
    match rest {
        [] => outln!(io, "{}", analog::actuation(s, profile, key)?),
        [press] | [press, _] => {
            let press = parse_mm(press)?;
            let release = rest.get(1).map(|r| parse_mm(r)).transpose()?;
            current(s, io, |s| analog::actuation(s, profile, key))?;
            analog::set_actuation(s, profile, key, press, release)?;
        }
        _ => return super::wrong("actuation", args),
    }
    Ok(())
}

// ---- rapid trigger ----------------------------------------------------------------

fn rapid_trigger(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (words, profile) = profile_args(s, args)?;
    match words.as_slice() {
        [] => {
            let f = analog::features(s)?;
            if f.contains(AnalogMask::CONTINUOUS_RAPID_TRIGGER) {
                super::line(
                    io,
                    "continuous",
                    analog::continuous_rapid_trigger(s, profile),
                    |on| on_off(on).into(),
                );
            }
            match analog::rapid_trigger(s, profile, ALL_KEYS) {
                Ok(r) => outln!(io, "{:<18}{r}", "all"),
                Err(e) => outln!(io, "{:<18}? ({e})", "all"),
            }
            let list = board_keys(s)?;
            let ids: Vec<u8> = list.iter().map(|k| k.id).collect();
            let names: Vec<&str> = list.iter().map(|k| k.name).collect();
            let got = analog::rapid_triggers(s, profile, &ids)?;
            show_list(io, &names, got);
        }
        ["continuous"] => outln!(
            io,
            "{}",
            on_off(analog::continuous_rapid_trigger(s, profile)?)
        ),
        ["continuous", v] => {
            let on = parse_on_off(v)?;
            current(s, io, |s| {
                analog::continuous_rapid_trigger(s, profile).map(on_off)
            })?;
            analog::set_continuous_rapid_trigger(s, profile, on)?;
        }
        [w] if parse_on_off(w).is_err() => {
            let key = key_id_or_all(s, w)?;
            outln!(io, "{}", analog::rapid_trigger(s, profile, key)?);
        }
        [w, rest @ ..] => {
            // `rapid-trigger on ...` is every key; else a key comes first.
            let (key, rest) = match parse_on_off(w) {
                Ok(_) => (ALL_KEYS, &words[..]),
                Err(_) => (key_id_or_all(s, w)?, rest),
            };
            let (on, sens) = match rest.split_first() {
                Some((v, sens)) if sens.len() <= 2 => (parse_on_off(v)?, sens),
                _ => return super::wrong("rapid-trigger", args),
            };
            let press = sens.first().map(|m| parse_mm(m)).transpose()?;
            let release = sens.get(1).map(|m| parse_mm(m)).transpose()?;
            let cur = current(s, io, |s| analog::rapid_trigger(s, profile, key))?;
            let new = RapidTrigger {
                on,
                press: press.unwrap_or(cur.press),
                release: release.or(press).unwrap_or(cur.release),
            };
            analog::set_rapid_trigger(s, profile, key, &new)?;
        }
    }
    Ok(())
}

fn key_id_or_all(s: &Session, w: &str) -> CliResult<u8> {
    key_word(s, w).map_or_else(|| usage(format!("unknown key: {w}")), Ok)
}

// ---- Snap Tap, single-key Snap Tap, dual-key priority ------------------------------

/// `off`, `on`, or `on` with a list: whether to turn it on, and the
/// list words (`None`: keep the board's list).
fn on_list<'a>(
    verb: &str,
    words: &'a [&'a str],
    args: &[&str],
) -> CliResult<(bool, Option<&'a [&'a str]>)> {
    match words {
        ["off"] => Ok((false, None)),
        ["on"] => Ok((true, None)),
        ["on", list @ ..] => Ok((true, Some(list))),
        _ => super::wrong(verb, args).map(|_| (false, None)),
    }
}

/// `a+d` or `a+d:MODE`.
fn parse_pair(s: &Session, w: &str) -> CliResult<SnapPair> {
    let (keys, mode) = match w.split_once(':') {
        Some((k, m)) => {
            let Some(&(_, mode)) = SnapMode::NAMES.iter().find(|(n, _)| *n == m) else {
                return usage(format!("unknown Snap Tap mode: {m}"));
            };
            (k, mode)
        }
        None => (w, SnapMode::Last),
    };
    let Some((a, b)) = keys.split_once('+') else {
        return usage(format!("a Snap Tap pair is KEY+KEY: {w}"));
    };
    Ok(SnapPair {
        first: key_id(s, a)?,
        second: key_id(s, b)?,
        mode,
    })
}

fn snap_tap(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (words, profile) = profile_args(s, args)?;
    if words.is_empty() {
        outln!(io, "{}", analog::snap_tap(s, profile)?);
        return Ok(());
    }
    let (on, list) = on_list("snap-tap", &words, args)?;
    let pairs = match list {
        Some(list) => Some(
            list.iter()
                .map(|w| parse_pair(s, w))
                .collect::<CliResult<Vec<_>>>()?,
        ),
        None => None,
    };
    let cur = current(s, io, |s| analog::snap_tap(s, profile))?;
    let new = SnapTap {
        on,
        pairs: pairs.unwrap_or(cur.pairs),
    };
    analog::set_snap_tap(s, profile, &new)?;
    Ok(())
}

/// `KEY=OTHER`: KEY's id and the usage OTHER sends.
fn parse_single(s: &Session, w: &str) -> CliResult<SingleSnap> {
    let Some((a, b)) = w.split_once('=') else {
        return usage(format!("a single-key Snap Tap entry is KEY=KEY: {w}"));
    };
    let key = key_id(s, a)?;
    let Some(other) = keys::find_key(s, b).filter(|k| k.usage != 0) else {
        return usage(format!("not a key that sends a key code: {b}"));
    };
    Ok(SingleSnap {
        key,
        usage: other.usage,
    })
}

fn snap_tap_key(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (words, profile) = profile_args(s, args)?;
    if words.is_empty() {
        outln!(io, "{}", analog::single_snap_tap(s, profile)?);
        return Ok(());
    }
    let (on, list) = on_list("snap-tap-key", &words, args)?;
    let keys = match list {
        Some(list) => Some(
            list.iter()
                .map(|w| parse_single(s, w))
                .collect::<CliResult<Vec<_>>>()?,
        ),
        None => None,
    };
    let cur = current(s, io, |s| analog::single_snap_tap(s, profile))?;
    let new = SingleSnapTap {
        on,
        keys: keys.unwrap_or(cur.keys),
    };
    analog::set_single_snap_tap(s, profile, &new)?;
    Ok(())
}

fn dual_key(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (words, profile) = profile_args(s, args)?;
    if words.is_empty() {
        outln!(io, "{}", analog::dual_key(s, profile)?);
        return Ok(());
    }
    let (on, list) = on_list("dual-key", &words, args)?;
    let keys = match list {
        Some(list) => Some(
            list.iter()
                .map(|w| key_id(s, w))
                .collect::<CliResult<Vec<_>>>()?,
        ),
        None => None,
    };
    let cur = current(s, io, |s| analog::dual_key(s, profile))?;
    let new = DualKey {
        on,
        keys: keys.unwrap_or(cur.keys),
    };
    analog::set_dual_key(s, profile, &new)?;
    Ok(())
}

// ---- bottom dead zone -------------------------------------------------------------

fn dead_zone(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    // The level is checked against the entry's before anything is read,
    // the active profile included.
    let (words, profile) = split_profile(args)?;
    let levels = analog::dead_zone_levels(s)?;
    let level = match words.as_slice() {
        [] => None,
        [w] => {
            let level: u8 = parse_num(w, "dead zone level")?;
            if !levels.contains(&level) {
                return usage(format!(
                    "invalid dead zone level: {level} (one of {})",
                    analog::level_list(levels)
                ));
            }
            Some(level)
        }
        _ => return super::wrong("dead-zone", args),
    };
    let profile = resolve_profile(s, profile)?;
    let show = |v: u8| format!("{v} (of {})", analog::level_list(levels));
    match level {
        None => outln!(io, "{}", show(analog::dead_zone(s, profile)?)),
        Some(level) => {
            current(s, io, |s| analog::dead_zone(s, profile).map(show))?;
            analog::set_dead_zone(s, profile, level)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rzproto::io::fake::FakeDevice;

    use crate::testing::{found, run, FakeHost};
    use crate::CliError;

    /// An untested board on a fake that answers profile 1 and layout
    /// US.
    fn board(pid: u16) -> (FakeHost, FakeDevice) {
        let fake = FakeDevice::default();
        fake.answer(0x05, 0x84, &[1]);
        fake.answer(0x00, 0x86, &[1, 0, 0]);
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

    const ACTIVE: &str = "05/84 [new] n=1 00";

    #[test]
    fn actuation_of_a_key_or_every_key() {
        // Huntsman V3 HE Magnetic Mini 65%.
        let (mut host, fake) = board(0x02e4);
        fake.answer(0x02, 0x99, &[0, 1, 31, 0x46, 0x62, 0x4c, 0xc8]);
        assert_eq!(ok(&mut host, "actuation a"), "1.2 mm (release 1.1 mm)\n");
        fake.remember_writes(true);
        fake.clear_log();
        assert_eq!(
            ok(&mut host, "actuation a 2mm"),
            "was: 1.2 mm (release 1.1 mm)\n"
        );
        assert_eq!(
            fake.sent_lines(),
            [
                ACTIVE.to_string(),
                frame("02/99 [new]", &[0, 1, 31], 7),
                frame("02/19 [new]", &[0, 1, 31, 0x79, 0x92, 0x7f, 0xf8], 7),
                frame("02/99 [new]", &[0, 1, 31], 7),
            ]
        );
        // A distance first: every key, in the profile asked for.
        fake.answer(0x02, 0x99, &[0, 2, 0xff, 0, 0, 0, 0]);
        fake.clear_log();
        ok(&mut host, "actuation 1.5 0.5 --profile 2");
        assert_eq!(
            fake.sent_lines()[1],
            frame("02/19 [new]", &[0, 2, 0xff, 0x1f, 0xfe, 0x5f, 0xfa], 7)
        );
        // `2` is the key, not a distance.
        fake.answer(0x02, 0x99, &[0, 1, 3, 0, 0, 0, 0]);
        fake.clear_log();
        ok(&mut host, "actuation 2");
        assert_eq!(fake.sent_lines()[1], frame("02/99 [new]", &[0, 1, 3], 7));
        // Out of range: nothing written.
        fake.clear_log();
        assert!(run(&mut host, "actuation a 5").result.is_err());
        assert!(!fake.sent_lines().iter().any(|l| l.starts_with("02/19")));
    }

    #[test]
    fn actuation_lists_every_key() {
        let (mut host, fake) = board(0x02e4);
        let out = ok(&mut host, "actuation");
        // The fake echoes: every key reads 0 mm.
        assert!(
            out.starts_with("all               0.0 mm (release 0.0 mm)\nesc "),
            "{out}"
        );
        let keys = out.lines().count() - 1;
        let sent = fake.sent_lines();
        // Profile, every key, layout, then the keys fifteen at a time.
        assert_eq!(sent.len(), 3 + keys.div_ceil(15));
    }

    #[test]
    fn first_generation_boards_set_one_key() {
        // Huntsman V2 Analog: 02/92 reads, 02/12 writes.
        let (mut host, fake) = board(0x0266);
        fake.answer(0x02, 0x92, &[1, 31, 0, 0x50, 0x40, 2, 2, 0, 0x04]);
        fake.remember_writes(true);
        assert_eq!(
            ok(&mut host, "actuation a 2.4"),
            "was: 2.16 mm (release 2.03 mm)\n"
        );
        // Profile, the key read for was and again to keep its action, the
        // write, the read back.
        assert_eq!(
            fake.sent_lines()[3],
            frame("02/12 [new]", &[1, 31, 0, 0x6d, 0x40, 2, 2, 0, 0x04], 10)
        );
        assert!(run(&mut host, "actuation 2.4").result.is_err());
        // No rapid trigger here: help leaves it out.
        let help = ok(&mut host, "0266 help");
        assert!(help.contains("actuation") && help.contains("1.5..3.6 mm"));
        assert!(!help.contains("rapid-trigger") && !help.contains("snap-tap"));
    }

    #[test]
    fn tartarus_pro_is_first_generation() {
        // One byte, no key mapping and no profiles: 02/92 and 02/12.
        let (mut host, fake) = board(0x0244);
        fake.answer(0x02, 0x92, &[1, 31, 0, 0x50, 0x40, 2, 2, 0, 0x04]);
        fake.remember_writes(true);
        assert_eq!(
            ok(&mut host, "actuation a 2.4"),
            "was: 2.16 mm (release 2.03 mm)\n"
        );
        assert_eq!(
            fake.sent_lines(),
            [
                frame("02/92 [new]", &[1, 31, 0], 10),
                frame("02/92 [new]", &[1, 31, 0], 10),
                frame("02/12 [new]", &[1, 31, 0, 0x6d, 0x40, 2, 2, 0, 0x04], 10),
                frame("02/92 [new]", &[1, 31, 0], 10),
            ]
        );
        assert!(run(&mut host, "actuation 2.4").result.is_err());
        // Every key of its key set, one 02/92 each.
        fake.clear_log();
        let out = ok(&mut host, "actuation");
        assert_eq!(out.lines().count(), 20, "{out}");
        assert!(fake.sent_lines().iter().all(|l| l.starts_with("02/92")));
        let help = ok(&mut host, "0244 help");
        assert!(help.contains("1.5..3.6 mm; one key at a time"), "{help}");
    }

    #[test]
    fn rapid_trigger_and_continuous() {
        let (mut host, fake) = board(0x02e4);
        fake.answer(0x02, 0x9a, &[0, 1, 31, 1, 0x13, 0x32, 0x13, 0x32]);
        fake.answer(0x02, 0xa0, &[1, 1]);
        assert_eq!(
            ok(&mut host, "rapid-trigger a"),
            "on, press 0.3 mm, release 0.3 mm\n"
        );
        assert_eq!(ok(&mut host, "rapid-trigger continuous"), "on\n");
        fake.remember_writes(true);
        fake.clear_log();
        assert_eq!(
            ok(&mut host, "rapid-trigger a off"),
            "was: on, press 0.3 mm, release 0.3 mm\n"
        );
        // Off keeps the sensitivities.
        assert_eq!(
            fake.sent_lines()[2],
            frame("02/1a [new]", &[0, 1, 31, 0, 0x13, 0x32, 0x13, 0x32], 8)
        );
        // On for every key, 0.2 mm down and 0.5 mm up.
        fake.answer(0x02, 0x9a, &[0, 1, 0xff, 0, 0, 0, 0, 0]);
        fake.clear_log();
        ok(&mut host, "rapid-trigger on 0.2 0.5");
        assert_eq!(
            fake.sent_lines()[2],
            frame("02/1a [new]", &[0, 1, 0xff, 1, 0x1f, 0xfe, 0x0c, 0xcc], 8)
        );
        fake.clear_log();
        assert_eq!(ok(&mut host, "rapid-trigger continuous off"), "was: on\n");
        assert_eq!(fake.sent_lines()[2], "02/20 [new] n=2 0100");
    }

    #[test]
    fn snap_tap_dual_key_and_dead_zone() {
        let (mut host, fake) = board(0x02e4);
        fake.answer(0x02, 0xa7, &[1, 1, 1, 31, 33, 0]);
        fake.answer(0x02, 0xa8, &[1, 5]);
        assert_eq!(ok(&mut host, "snap-tap"), "on: a+d last\n");
        assert_eq!(ok(&mut host, "dead-zone"), "5 (of 3, 5, 8)\n");
        fake.remember_writes(true);
        fake.clear_log();
        assert_eq!(
            ok(&mut host, "snap-tap on a+d:deeper w+s:neutral"),
            "was: on: a+d last\n"
        );
        assert_eq!(
            fake.sent_lines()[2],
            frame("02/27 [new]", &[1, 2, 1, 31, 33, 4, 18, 32, 3], 15)
        );
        // Off keeps the pairs.
        fake.clear_log();
        ok(&mut host, "snap-tap off");
        assert_eq!(
            fake.sent_lines()[2],
            frame("02/27 [new]", &[1, 2, 0, 31, 33, 4, 18, 32, 3], 15)
        );
        assert!(run(&mut host, "snap-tap on a+d:sideways").result.is_err());
        assert!(run(&mut host, "snap-tap on a").result.is_err());

        fake.clear_log();
        ok(&mut host, "snap-tap-key on d=a");
        assert_eq!(
            fake.sent_lines()[2],
            frame("02/2c [new]", &[1, 1, 1, 33, 0x04], 11)
        );
        fake.clear_log();
        ok(&mut host, "dual-key on a d");
        assert_eq!(
            fake.sent_lines()[2],
            frame("02/31 [new]", &[1, 2, 1, 31, 33], 7)
        );
        fake.clear_log();
        assert_eq!(ok(&mut host, "dead-zone 8"), "was: 5 (of 3, 5, 8)\n");
        assert_eq!(fake.sent_lines()[2], "02/28 [new] n=2 0108");
        fake.clear_log();
        for bad in [
            "dead-zone 4",
            "dead-zone 9",
            "dead-zone stable",
            "dead-zone 4 --profile 1",
            "dead-zone --profile 2 11",
        ] {
            let r = run(&mut host, bad);
            assert!(
                matches!(r.result, Err(CliError::Usage(_))),
                "{bad}: {:?}",
                r.result
            );
            // Refused before anything is read: not the active profile,
            // not the dead zone.
            assert!(fake.sent().is_empty(), "{bad}: {:?}", fake.sent_lines());
        }
    }

    #[test]
    fn help_follows_the_features() {
        // Reclusa X Mini: Snap Tap and dual-key priority, no actuation.
        let (mut host, _) = board(0x02e3);
        let help = ok(&mut host, "02e3 help");
        assert!(help.contains("snap-tap ") && help.contains("dual-key "));
        assert!(!help.contains("actuation") && !help.contains("dead-zone"));
        let (mut host, _) = board(0x02e4);
        let help = ok(&mut host, "02e4 help");
        assert!(help.contains("0.1..4.0 mm"), "{help}");
        assert!(help.contains("rapid-trigger continuous"));
        // The low-profile board's keys go 2.8 mm deep.
        let (mut host, _) = board(0x02e6);
        let help = ok(&mut host, "02e6 help");
        assert!(help.contains("0.1..2.8 mm"), "{help}");
        assert!(!help.contains("4.0 mm"), "{help}");
    }
}
