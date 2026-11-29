//! Audio: `audio` (every audio setting at once), `volume`, `eq`,
//! `eq-bands`, `sidetone`, `dnd`, `voice-prompts`, `auto-off`,
//! `mic-mute`, `anc`.
//!
//! Which of them a device has depends on its entry's audio bits and its
//! wire family (rzproto's `cap::audio`), so each verb's help asks
//! rzproto with the device's entry ([`entry_help`]), or with the entries
//! the capability belongs to.

use rzproto::cap::audio::{self, Anc, AncMode, AutoOff, Bands, Level, Setting, Switch, BANDS};
use rzproto::catalog::{Cap, HidChannel, TimeUnit, TransportSpec};
use rzproto::{CapKind, DeviceInfo, Session};

use super::power::parse_time;
use super::{line, on_off, parse_num, parse_percent, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[
    Verb {
        name: "audio",
        cap: Some(CapKind::Audio),
        args: "",
        help: |c| help_of(c, "audio"),
        run: run_audio,
    },
    Verb {
        name: "volume",
        cap: Some(CapKind::Audio),
        args: "[LEVEL]",
        help: |c| help_of(c, "volume"),
        run: run_volume,
    },
    Verb {
        name: "eq",
        cap: Some(CapKind::Audio),
        args: "[PRESET]",
        help: |c| help_of(c, "eq"),
        run: run_eq,
    },
    Verb {
        name: "eq-bands",
        cap: Some(CapKind::Audio),
        args: "[DB x10]",
        help: |c| help_of(c, "eq-bands"),
        run: run_bands,
    },
    Verb {
        name: "sidetone",
        cap: Some(CapKind::Audio),
        args: "[on | off | LEVEL]",
        help: |c| help_of(c, "sidetone"),
        run: run_sidetone,
    },
    Verb {
        name: "dnd",
        cap: Some(CapKind::Audio),
        args: "[on | off]",
        help: |c| help_of(c, "dnd"),
        run: |s, a, io| run_switch(s, a, io, "dnd", Switch::Dnd),
    },
    Verb {
        name: "voice-prompts",
        cap: Some(CapKind::Audio),
        args: "[on | off]",
        help: |c| help_of(c, "voice-prompts"),
        run: |s, a, io| run_switch(s, a, io, "voice-prompts", Switch::VoicePrompts),
    },
    Verb {
        name: "auto-off",
        cap: Some(CapKind::Audio),
        args: "[MINUTES | off]",
        help: |c| help_of(c, "auto-off"),
        run: run_auto_off,
    },
    Verb {
        name: "mic-mute",
        cap: Some(CapKind::Audio),
        args: "[on | off]",
        help: |c| help_of(c, "mic-mute"),
        run: |s, a, io| run_switch(s, a, io, "mic-mute", Switch::MicMute),
    },
    Verb {
        name: "anc",
        cap: Some(CapKind::Audio),
        args: "[off | on [LEVEL] | ambient]",
        help: |c| help_of(c, "anc"),
        run: run_anc,
    },
];

/// One verb's help for one catalog entry; `None` when the entry lacks
/// the verb's setting.
type EntryHelp = fn(&'static DeviceInfo) -> Option<String>;

const ALL: &str = "every audio setting below at once";

/// Each verb's help for one entry, and what the verb says when the
/// entries sharing a capability describe it differently, or without a
/// catalog entry.
const HELP: &[(&str, EntryHelp, &str)] = &[
    (
        "audio",
        |info| (!audio::settings(info).is_empty()).then(|| ALL.into()),
        ALL,
    ),
    (
        "volume",
        |info| {
            let r = audio::level_range(info, Level::Volume)?;
            Some(format!("speaker volume, {}..{}", r.min, r.max))
        },
        "volume",
    ),
    (
        "eq",
        |info| {
            if !audio::offers(info, Setting::EqPreset) {
                return None;
            }
            let names: Vec<&str> = audio::eq_presets(info).iter().map(|p| p.name).collect();
            Some(if names.is_empty() {
                "hardware EQ preset, by number".into()
            } else {
                format!("hardware EQ preset: {}", names.join(" "))
            })
        },
        "EQ preset",
    ),
    (
        "eq-bands",
        |info| {
            let r = audio::band_range(info)?;
            Some(format!(
                "custom EQ, {BANDS} bands from low to high, {}..{} dB",
                r.min, r.max
            ))
        },
        "EQ bands",
    ),
    (
        "sidetone",
        |info| {
            // The Kraken TE and the Avnera headsets have a level only;
            // on the Kraken TE, 0 is off.
            let switch = audio::offers(info, Setting::Switch(Switch::Sidetone));
            if !switch && !audio::offers(info, Setting::Level(Level::Sidetone)) {
                return None;
            }
            let kraken37 = matches!(
                info.transport,
                TransportSpec::Hid {
                    channel: HidChannel::Kraken37,
                    ..
                }
            );
            Some(match audio::level_range(info, Level::Sidetone) {
                Some(r) if !switch && kraken37 => {
                    format!("hear your own mic, level {}..{} (0 is off)", r.min, r.max)
                }
                Some(r) => format!("hear your own mic, level {}..{}", r.min, r.max),
                None => "hear your own mic".into(),
            })
        },
        "hear your own mic; the level's range depends on the model",
    ),
    (
        "dnd",
        |info| {
            audio::offers(info, Setting::Switch(Switch::Dnd))
                .then(|| "do not disturb: no notification sounds".into())
        },
        "do not disturb",
    ),
    (
        "voice-prompts",
        |info| {
            audio::offers(info, Setting::Switch(Switch::VoicePrompts))
                .then(|| "the headset's voice prompts".into())
        },
        "voice prompts",
    ),
    (
        "auto-off",
        |info| {
            let r = audio::auto_off_range(info)?;
            Some(format!(
                "turn off after {}..{} minutes without sound",
                r.min, r.max
            ))
        },
        "auto off",
    ),
    (
        "mic-mute",
        |info| audio::offers(info, Setting::Switch(Switch::MicMute)).then(|| "mute the mic".into()),
        "mic mute",
    ),
    (
        "anc",
        |info| {
            let r = audio::anc_range(info)?;
            Some(format!(
                "noise cancelling, level {}..{}, or ambient sound let through",
                r.min, r.max
            ))
        },
        "noise cancelling",
    ),
];

/// A verb's help for one device entry, for `rzctl SELECTOR help`;
/// `None` when the entry lacks the verb's setting. Models of one family
/// may share a capability but not their settings (the Kraken 37-byte
/// reports), so the device's own entry decides.
pub fn entry_help(verb: &str, info: &'static DeviceInfo) -> Option<String> {
    HELP.iter()
        .find(|h| h.0 == verb)
        .and_then(|&(_, text, _)| text(info))
}

/// The catalog entries `cap` belongs to, found by address: a verb's help
/// gets only the capability, and what an audio device has depends on its
/// family, and on the Kraken 37-byte reports its model, too. Entries with
/// equal capability lists may share one in memory (links of one product,
/// entries of one family), so there may be several.
fn entries_of(cap: &Cap) -> Vec<&'static DeviceInfo> {
    rzproto::catalog::all()
        .filter(|d| d.caps.iter().any(|c| std::ptr::eq(c, cap)))
        .collect()
}

/// A verb's help from a capability alone: the text of the entries of
/// `cap` that have the verb's setting; empty (the verb is left out) when
/// none has. When they describe it differently (models of one family
/// sharing a capability), the verb's general text; also without a
/// catalog entry.
fn help_of(cap: Option<&Cap>, verb: &str) -> String {
    let Some(&(_, text, other)) = HELP.iter().find(|h| h.0 == verb) else {
        return String::new();
    };
    let entries = cap.map(entries_of).unwrap_or_default();
    if entries.is_empty() {
        return other.into();
    }
    let mut texts: Vec<String> = Vec::new();
    for t in entries.into_iter().filter_map(text) {
        if !texts.contains(&t) {
            texts.push(t);
        }
    }
    match texts.len() {
        0 => String::new(),
        1 => texts.remove(0),
        _ => other.into(),
    }
}

fn parse_on_off(w: &str) -> CliResult<bool> {
    match w {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => usage(format!("expected on or off: {w}")),
    }
}

fn show_switch(on: bool) -> String {
    on_off(on).into()
}

/// Every audio setting the device has, one line each.
fn run_audio(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if !args.is_empty() {
        return wrong("audio", args);
    }
    let list = audio::settings(s.info());
    if list.is_empty() {
        // The rzproto error names what is missing.
        audio::level(s, Level::Volume)?;
    }
    for what in list {
        line(io, what.name(), audio::show(s, what), |v| v);
    }
    Ok(())
}

fn run_volume(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let get = |s: &mut Session| audio::level(s, Level::Volume);
    match args {
        [] => outln!(io, "{}", get(s)?),
        [v] => {
            let v = parse_percent(v)?;
            was(s, io, get, |v| v.to_string())?;
            audio::set_level(s, Level::Volume, v)?;
        }
        _ => return wrong("volume", args),
    }
    Ok(())
}

/// A preset by name (as `help` lists them) or number.
fn parse_preset(s: &Session, w: &str) -> CliResult<u8> {
    let presets = audio::eq_presets(s.info());
    if let Some(p) = presets.iter().find(|p| p.name.eq_ignore_ascii_case(w)) {
        return Ok(p.id);
    }
    let id = match w.strip_prefix("0x") {
        Some(h) => u8::from_str_radix(h, 16).ok(),
        None => w.parse().ok(),
    };
    id.map_or_else(|| usage(format!("unknown EQ preset: {w}")), Ok)
}

fn run_eq(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let presets = audio::eq_presets(s.info());
    let show = |id: u8| audio::format_preset(presets, id);
    match args {
        [] => outln!(io, "{}", show(audio::eq_preset(s)?)),
        [w] => {
            let id = parse_preset(s, w)?;
            was(s, io, audio::eq_preset, show)?;
            audio::set_eq_preset(s, id)?;
        }
        _ => return wrong("eq", args),
    }
    Ok(())
}

/// Ten band values in dB, separated by spaces or commas: `2 0 -1 ...`.
fn parse_bands(args: &[&str]) -> CliResult<Bands> {
    let v = args
        .iter()
        .flat_map(|a| a.split(','))
        .filter(|w| !w.is_empty())
        .map(|w| parse_num::<i8>(w, "band"))
        .collect::<CliResult<Vec<i8>>>()?;
    match <Bands>::try_from(v.as_slice()) {
        Ok(b) => Ok(b),
        Err(_) => usage(format!("eq-bands takes {BANDS} values, got {}", v.len())),
    }
}

fn run_bands(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    if args.is_empty() {
        outln!(io, "{}", audio::format_bands(&audio::eq_bands(s)?));
        return Ok(());
    }
    let b = parse_bands(args)?;
    was(s, io, audio::eq_bands, |b| audio::format_bands(&b))?;
    audio::set_eq_bands(s, &b)?;
    Ok(())
}

/// The switch and the level, either of which a headset may lack (the
/// Avnera headsets have only the level).
fn run_sidetone(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let has_level = audio::level_range(s.info(), Level::Sidetone).is_some();
    let has_switch = audio::offers(s.info(), Setting::Switch(Switch::Sidetone));
    match args {
        // A level without a switch (the Kraken TE, where 0 is off, and
        // the Avnera headsets).
        [] if has_level && !has_switch => {
            outln!(io, "level {}", audio::level(s, Level::Sidetone)?);
        }
        [] => {
            let on = audio::switch(s, Switch::Sidetone)?;
            if has_level {
                let l = audio::level(s, Level::Sidetone)?;
                outln!(io, "{}, level {l}", on_off(on));
            } else {
                outln!(io, "{}", on_off(on));
            }
        }
        [w @ ("on" | "off")] => {
            let on = parse_on_off(w)?;
            was(s, io, |s| audio::switch(s, Switch::Sidetone), show_switch)?;
            audio::set_switch(s, Switch::Sidetone, on)?;
        }
        [v] => {
            let l = parse_num(v, "sidetone level")?;
            was(
                s,
                io,
                |s| audio::level(s, Level::Sidetone),
                |l| l.to_string(),
            )?;
            audio::set_level(s, Level::Sidetone, l)?;
        }
        _ => return wrong("sidetone", args),
    }
    Ok(())
}

fn run_switch(s: &mut Session, args: &[&str], io: &mut Io, verb: &str, what: Switch) -> CliResult {
    match args {
        [] => outln!(io, "{}", on_off(audio::switch(s, what)?)),
        [w] => {
            let on = parse_on_off(w)?;
            was(s, io, |s| audio::switch(s, what), show_switch)?;
            audio::set_switch(s, what, on)?;
        }
        _ => return wrong(verb, args),
    }
    Ok(())
}

fn run_auto_off(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    match args {
        [] => outln!(io, "{}", audio::auto_off(s)?),
        [w] => {
            let v = match parse_time(w, TimeUnit::Minutes, true)? {
                Some(minutes) => AutoOff { on: true, minutes },
                None => AutoOff {
                    on: false,
                    minutes: 0,
                },
            };
            was(s, io, audio::auto_off, |a| a.to_string())?;
            audio::set_auto_off(s, v)?;
        }
        _ => return wrong("auto-off", args),
    }
    Ok(())
}

/// `anc on 5`, `anc ambient`. The device keeps the level in every mode:
/// without one, `on` keeps the device's (within the range) and the other
/// modes send it back unchanged.
fn run_anc(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    let (w, level) = match args {
        [] => {
            outln!(io, "{}", audio::anc(s)?);
            return Ok(());
        }
        [w] => (*w, None),
        [w @ "on", l] => (*w, Some(parse_num::<u8>(l, "ANC level")?)),
        _ => return wrong("anc", args),
    };
    let Some(&(_, mode)) = AncMode::NAMES.iter().find(|(n, _)| *n == w) else {
        return usage(format!("expected off, on or ambient: {w}"));
    };
    let old = audio::anc(s)?;
    if !s.is_verified() {
        outln!(io, "was: {old}");
    }
    let level = match (mode, level) {
        (_, Some(l)) => l,
        (AncMode::On, None) => match audio::anc_range(s.info()) {
            Some(r) => old.level.clamp(r.min, r.max),
            None => old.level,
        },
        _ => old.level,
    };
    audio::set_anc(s, Anc { mode, level })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{run, FakeHost};
    use crate::Host;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use rzproto::catalog::{by_pid, Guid, HidChannel, Link, Timing, TransportSpec};
    use rzproto::io::fake::{Answer, FakeDevice, FakeHid};
    use rzproto::io::serial;
    use rzproto::proto::mxic::{fake::Headset, Mxic};
    use rzproto::proto::p40::Packet;
    use rzproto::proto::p40out;
    use rzproto::{Collection, FeatureIo, Found, Status};

    /// A connected catalog device whose one collection has the feature
    /// report length of its entry's frame (the short audio frames are
    /// not 91 bytes).
    fn host(pid: u16) -> (FakeHost, FakeDevice) {
        let info = by_pid(pid).unwrap();
        let (frame, _, _) = info.p25().unwrap();
        let mi = info.iface().unwrap_or(0);
        let found = Found {
            info: Some(info),
            pid,
            link: info.link,
            container: Some(Guid(7)),
            collections: vec![Collection {
                path: format!(r"\\?\hid#vid_1532&pid_{pid:04x}&mi_{mi:02}#7#{{x}}"),
                mi: Some(mi),
                col: None,
                usage_page: 0x0c,
                usage: 1,
                input_len: 0,
                output_len: 0,
                feature_len: frame.buf_len() as u16,
            }],
            shared: None,
        };
        let fake = FakeDevice::new(frame);
        fake.set_link(info.link);
        (FakeHost::new(vec![(found, fake.clone())]), fake)
    }

    #[test]
    fn headset_settings_read_before_they_are_written() {
        let (mut host, fake) = host(0x057c);
        fake.answer(0x18, 0x84, &[0, 3, 1]);
        fake.answer(0x18, 0x83, &[0, 3, 30]);
        fake.answer(0x18, 0x85, &[0, 0]);
        fake.answer_exact(0x18, 0x80, &[0, 1, 1, 1]);
        fake.answer_exact(0x18, 0x90, &[1, 0, 1]);
        fake.answer(0x07, 0x88, &[0, 1]);
        fake.answer(0x07, 0x83, &[0x03, 0x84]);
        let r = run(&mut host, "audio");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(
            r.out,
            "EQ preset      game\n\
             sidetone       on\n\
             sidetone level 30\n\
             do not disturb off\n\
             voice prompts  on\n\
             auto off       on, 15 min\n"
        );
        let r = run(&mut host, "sidetone");
        assert_eq!(r.out, "on, level 30\n");

        // From here on the fake answers each read with what was written.
        fake.clear_log();
        fake.remember_writes(true);
        let r = run(&mut host, "dnd on");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: off\n");
        assert_eq!(
            fake.sent_lines(),
            [
                "18/85 [new] n=2 0000",
                "18/05 [new] n=2 0001",
                "18/85 [new] n=2 0000"
            ]
        );

        fake.clear_log();
        let r = run(&mut host, "eq movie");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: game\n");
        assert_eq!(fake.sent_lines()[1], "18/00 [new] n=4 00010003");

        fake.clear_log();
        let r = run(&mut host, "sidetone 55");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 30\n");
        assert_eq!(fake.sent_lines()[1], "18/03 [new] n=3 000337");

        fake.clear_log();
        let r = run(&mut host, "auto-off off");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: on, 15 min\n");
        assert_eq!(fake.sent_lines()[2], "07/08 [new] n=2 0000");

        // Not on this headset, and a preset it does not list.
        assert!(run(&mut host, "volume 40").result.is_err());
        assert!(run(&mut host, "eq-bands").result.is_err());
        assert!(run(&mut host, "eq custom").result.is_err());
    }

    #[test]
    fn speaker_volume_and_eq_bands() {
        let (mut host, fake) = host(0x0532);
        fake.answer(0x08, 0x86, &[0, 20]);
        let r = run(&mut host, "volume");
        assert_eq!(r.out, "20\n");
        fake.clear_log();
        fake.remember_writes(true);
        let r = run(&mut host, "volume 35%");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 20\n");
        assert_eq!(
            fake.sent_lines(),
            [
                "08/86 [new] n=2 0000",
                "08/06 [new] n=2 0023",
                "08/86 [new] n=2 0000"
            ]
        );
        assert!(run(&mut host, "dnd").result.is_err());

        let (mut kitty, fake) = self::host(0x05b6);
        fake.answer_exact(0x18, 0x81, &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        fake.clear_log();
        fake.remember_writes(true);
        let r = run(&mut kitty, "eq-bands 1,-1 0 0 0 0 0 0 -6 +6");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 0 0 0 0 0 0 0 0 0 0\n");
        assert_eq!(
            fake.sent_lines()[1],
            "18/01 [new] n=12 000101810000000000008606"
        );
        assert!(matches!(
            run(&mut kitty, "eq-bands 1 2 3").result,
            Err(crate::CliError::Usage(_))
        ));
    }

    /// A headset of the audio opcode set (a Macronix dongle, or one of
    /// the routed audio output reports) on a fake collection, its
    /// entry without waiting.
    struct OpHost {
        found: Found,
        hid: FakeHid,
    }

    impl OpHost {
        fn new(pid: u16, hid: FakeHid) -> OpHost {
            let info = by_pid(pid).unwrap();
            let TransportSpec::Hid {
                iface,
                channel:
                    HidChannel::AudioOp {
                        framing,
                        route,
                        tid,
                        ..
                    },
                aux,
            } = info.transport
            else {
                panic!("{} is not an opcode device", info.name)
            };
            let fast: &'static DeviceInfo = Box::leak(Box::new(DeviceInfo {
                transport: TransportSpec::Hid {
                    iface,
                    channel: HidChannel::AudioOp {
                        framing,
                        route,
                        tid,
                        timing: Timing {
                            first_ms: 0,
                            step_ms: 0,
                            attempts: 5,
                        },
                    },
                    aux,
                },
                ..*info
            }));
            let mi = info.iface().unwrap_or(3);
            let found = Found {
                info: Some(fast),
                pid,
                link: info.link,
                container: Some(Guid(0x5555)),
                collections: vec![Collection {
                    path: format!(r"\\?\hid#vid_1532&pid_{pid:04x}&mi_{mi:02x}#7#{{x}}"),
                    mi: Some(mi),
                    col: None,
                    usage_page: 0xff00,
                    usage: 1,
                    input_len: 64,
                    output_len: 64,
                    feature_len: 0,
                }],
                shared: None,
            };
            OpHost { found, hid }
        }

        fn run(&mut self, line: &str) -> (CliResult, String) {
            let argv: Vec<&str> = line.split_whitespace().collect();
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let r = crate::run(
                self,
                &mut Io {
                    out: &mut out,
                    err: &mut err,
                },
                &argv,
            );
            (r, String::from_utf8(out).unwrap())
        }
    }

    impl Host for OpHost {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            Ok(vec![self.found.clone()])
        }

        fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
            let hid = self.hid.clone();
            Session::open_with(found, info, &mut |_| {
                Ok(Box::new(hid.clone()) as Box<dyn FeatureIo>)
            })
        }
    }

    #[test]
    fn macronix_headset_verbs_reach_its_family() {
        let hs = Headset::new(Mxic::Pa);
        hs.value(0x13, &[7]);
        hs.value(0x15, &[0, 0, 0, 0, 0, 0, 0, 0, 0xff, 2]);
        hs.value(0x18, &[0]);
        hs.value(0x19, &[5]);
        hs.value(0x21, &[64]);
        hs.value(0x2a, &[1]);
        let mut host = OpHost::new(0x0555, hs.hid());
        let (r, out) = host.run("audio");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "EQ preset      game\n\
             EQ bands       0 0 0 0 0 0 0 0 -1 +2\n\
             sidetone       off\n\
             sidetone level 5\n"
        );
        assert_eq!(host.run("battery").1, "64% (charging)\n");
        assert_eq!(host.run("sidetone").1, "off, level 5\n");
        assert!(hs.remote());
        hs.commands();

        let (r, out) = host.run("sidetone 9");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: 5\n");
        let (r, out) = host.run("eq music");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: game\n");
        let cmds: Vec<String> = hs.commands().into_iter().filter(|c| c != "e1 01").collect();
        assert_eq!(
            cmds,
            [
                "19 00 00",
                "99 00 01 09",
                "19 00 00",
                "13 00 00",
                "93 00 01 08",
                "13 00 00"
            ]
        );
        // The device's own steps, and what this headset does not have.
        assert!(host.run("sidetone 16").0.is_err());
        assert!(host.run("volume").0.is_err());
        assert!(host.run("auto-off").0.is_err());

        // `list` shows the family's collection; the device's help its
        // audio and battery verbs only.
        let (r, out) = host.run("list");
        assert!(r.is_ok(), "{r:?}");
        assert!(out.contains("MI_03"), "{out}");
        let (r, out) = host.run("blackshark help");
        assert!(r.is_ok(), "{r:?}");
        for verb in ["battery", "eq-bands", "sidetone [on | off | LEVEL]"] {
            assert!(out.contains(verb), "{out}");
        }
        assert!(!out.contains("raw"), "{out}");
    }

    #[test]
    fn routed_output_headset_verbs_reach_its_family() {
        // The Kraken V4's dongle.
        let hs = p40out::fake::Headset::new();
        hs.value(0x13, &[0xff]);
        hs.value(0x15, &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0xfe]);
        hs.value(0x18, &[1]);
        hs.value(0x19, &[3]);
        hs.value(0x21, &[90]);
        hs.value(0x2a, &[0]);
        let mut host = OpHost::new(0x056c, hs.hid());
        let (r, out) = host.run("audio");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "EQ preset      custom\n\
             EQ bands       +1 0 0 0 0 0 0 0 0 -2\n\
             sidetone       on\n\
             sidetone level 3\n"
        );
        assert_eq!(host.run("battery").1, "90%\n");
        hs.commands();

        let (r, out) = host.run("sidetone off");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: on\n");
        assert_eq!(hs.commands(), ["18 00 00", "98 00 01 00", "18 00 00"]);
        // Through the dongle: route 0x80, transaction id 0x60.
        let w = hs
            .hid()
            .frames()
            .into_iter()
            .rfind(|f| f.dir == rzproto::session::Dir::Out && f.bytes[10] == 0x98)
            .unwrap();
        assert_eq!(
            w.bytes[..14],
            [0x02, 0, 0x60, 0, 0, 0, 5, 0, 0, 0x80, 0x98, 0, 1, 0]
        );
        assert!(host.run("auto-off").0.is_err());
        let (r, out) = host.run("kraken help");
        assert!(r.is_ok(), "{r:?}");
        for verb in ["battery", "eq-bands", "sidetone [on | off | LEVEL]"] {
            assert!(out.contains(verb), "{out}");
        }
    }

    /// The Kraken V3 Pro's dongle, with a HID collection and its COM
    /// port, the port a fake that answers like the headset: sidetone on
    /// at step 2, auto off on at 900 s, battery 80 % charging. Sets are
    /// kept.
    struct SerialHost {
        found: Found,
        port: FakeHid,
    }

    impl SerialHost {
        fn new() -> SerialHost {
            let info = by_pid(0x052c).unwrap();
            let found = Found {
                info: Some(info),
                pid: 0x052c,
                link: info.link,
                container: Some(Guid(9)),
                collections: vec![
                    Collection {
                        path: r"\\.\COM5".into(),
                        mi: Some(3),
                        col: None,
                        usage_page: 0,
                        usage: 0,
                        input_len: 0,
                        output_len: 0,
                        feature_len: 0,
                    },
                    Collection {
                        path: r"\\?\hid#vid_1532&pid_052c&mi_04#9#{x}".into(),
                        mi: Some(4),
                        col: None,
                        usage_page: 0x0c,
                        usage: 1,
                        input_len: 3,
                        output_len: 0,
                        feature_len: 0,
                    },
                ],
                shared: None,
            };
            let port = FakeHid::new();
            let mut sidetone = [1u8, 2];
            let mut silence = [1u8, 0x84, 0x03];
            port.respond(move |_, b| {
                let (dir, cmd) = (b[5], b[6]);
                let data = match (dir, cmd) {
                    (0x21, 0x25) => {
                        sidetone.copy_from_slice(&b[7..9]);
                        sidetone.to_vec()
                    }
                    (0x21, 0x26) => {
                        silence.copy_from_slice(&b[7..10]);
                        silence.to_vec()
                    }
                    (_, 0x25) => sidetone.to_vec(),
                    (_, 0x26) => silence.to_vec(),
                    (_, 0x24) => vec![5, 0x0f, 0xa0, 80],
                    _ => return Vec::new(),
                };
                let mut p = vec![0x04, 0x0e, 0, 0x01, 0xf3, 0xff, 0x00, b[4], dir, cmd];
                p.extend_from_slice(&data);
                p[2] = (p.len() - 3) as u8;
                vec![Answer::Input(p)]
            });
            SerialHost { found, port }
        }

        fn run(&mut self, line: &str) -> (CliResult, String) {
            let argv: Vec<&str> = line.split_whitespace().collect();
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let r = crate::run(
                self,
                &mut Io {
                    out: &mut out,
                    err: &mut err,
                },
                &argv,
            );
            (r, String::from_utf8(out).unwrap())
        }

        /// The requests sent, as `dir cmd args` without the zeros after.
        fn sent(&self) -> Vec<String> {
            self.port
                .sent()
                .iter()
                .map(|(_, b)| {
                    let args = &b[7..27];
                    let used = args.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
                    let hex: String = args[..used].iter().map(|x| format!("{x:02x}")).collect();
                    format!("{:02x} {:02x} {hex}", b[5], b[6])
                })
                .collect()
        }
    }

    impl Host for SerialHost {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            Ok(vec![self.found.clone()])
        }

        fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
            let port = self.port.clone();
            Session::open_shaped(found, info, &mut |c, _| {
                assert!(serial::is_port_path(&c.path), "{}", c.path);
                Ok(Box::new(port.clone()) as Box<dyn FeatureIo>)
            })
        }
    }

    #[test]
    fn kraken_v3_pro_over_its_com_port() {
        let mut host = SerialHost::new();
        let (r, out) = host.run("list");
        assert!(r.is_ok(), "{r:?}");
        assert!(out.contains("serial COM5"), "{out}");

        let (r, out) = host.run("audio");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "sidetone       on\n\
             sidetone level 3\n\
             auto off       on, 15 min\n"
        );
        let (r, out) = host.run("battery");
        assert!(r.is_ok(), "{r:?}");
        assert!(out.contains("80"), "{out}");

        host.port.clear_log();
        let (r, out) = host.run("sidetone 5");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: 3\n");
        assert_eq!(host.sent(), ["20 25 ", "20 25 ", "21 25 0104", "20 25 "]);

        host.port.clear_log();
        let (r, out) = host.run("auto-off 30");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: on, 15 min\n");
        assert_eq!(host.sent(), ["20 26 ", "21 26 010807", "20 26 "]);

        // Not on this headset; out of its five steps.
        assert!(host.run("volume 40").0.is_err());
        assert!(host.run("sidetone 6").0.is_err());
    }

    #[test]
    fn help_lists_what_each_device_has() {
        let help = |pid: u16| {
            let info = by_pid(pid).unwrap();
            let cap = info.caps.iter().find(|c| c.kind() == CapKind::Audio);
            VERBS
                .iter()
                .map(|v| (v.name, (v.help)(cap)))
                .filter(|(_, h)| !h.is_empty())
                .map(|(n, h)| format!("{n}: {h}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            help(0x0517),
            [
                "audio: every audio setting below at once",
                "volume: speaker volume, 0..100"
            ]
        );
        assert_eq!(
            help(0x05b3),
            [
                "audio: every audio setting below at once",
                "eq: hardware EQ preset: default game music movie",
                "eq-bands: custom EQ, 10 bands from low to high, -6..6 dB",
                "sidetone: hear your own mic, level 0..100",
                "dnd: do not disturb: no notification sounds",
                "voice-prompts: the headset's voice prompts",
                "auto-off: turn off after 1..60 minutes without sound",
            ]
        );
        // The 64-byte class/id reports: the Barracuda V2 Pro and the Kraken V4 X Sensa.
        assert_eq!(
            help(0x0593),
            [
                "audio: every audio setting below at once",
                "dnd: do not disturb: no notification sounds",
                "voice-prompts: the headset's voice prompts",
                "auto-off: turn off after 1..60 minutes without sound",
                "anc: noise cancelling, level 1..10, or ambient sound let through",
            ]
        );
        assert_eq!(
            help(0x059f),
            [
                "audio: every audio setting below at once",
                "mic-mute: mute the mic"
            ]
        );
        // The audio opcode set: the BlackShark V2 Pro.
        assert_eq!(
            help(0x0555),
            [
                "audio: every audio setting below at once",
                "eq: hardware EQ preset: default game music movie apex-legends cs-go valorant fortnite call-of-duty custom",
                "eq-bands: custom EQ, 10 bands from low to high, -6..6 dB",
                "sidetone: hear your own mic, level 0..15",
            ]
        );
        // Avnera: the sidetone level without a switch, and auto off. The
        // Nari (0..44) and the BlackShark V2 Pro 2020 (0..46) share one
        // capability, so the help from the capability names no range;
        // device help asks with the entry.
        assert_eq!(
            help(0x051a),
            [
                "audio: every audio setting below at once",
                "sidetone: hear your own mic; the level's range depends on the model",
                "auto-off: turn off after 15..60 minutes without sound",
            ]
        );
        // The routed audio output reports: the BlackShark V2
        // HyperSpeed's dongle and the BlackShark V3.
        assert_eq!(
            help(0x0565),
            [
                "audio: every audio setting below at once",
                "eq: hardware EQ preset: default game music movie custom",
                "eq-bands: custom EQ, 10 bands from low to high, -6..6 dB",
                "sidetone: hear your own mic, level 0..15",
            ]
        );
        assert_eq!(
            help(0x0579),
            [
                "audio: every audio setting below at once",
                "sidetone: hear your own mic, level 0..15",
                "auto-off: turn off after 15..60 minutes without sound",
            ]
        );
        // Kraken 37-byte reports: the TE's level only, the V3's switch
        // and level. Their entries share one capability, so the help
        // from the capability cannot tell the models apart; device help
        // asks with the entry (below).
        let kraken = [
            "audio: every audio setting below at once",
            "sidetone: hear your own mic; the level's range depends on the model",
        ];
        assert_eq!(help(0x0520), kraken);
        assert_eq!(help(0x0549), kraken);
    }

    /// A Kraken of the 37-byte report family on a fake collection of its
    /// shape: RAM 0x1277 holds the TE's sidetone level, reports 70/71 the
    /// V3's sidetone.
    struct Kraken {
        found: Found,
        fake: FakeHid,
    }

    impl crate::Host for Kraken {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            Ok(vec![self.found.clone()])
        }

        fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
            let fake = self.fake.clone();
            Session::open_shaped(found, info, &mut |_, _| {
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })
        }
    }

    fn kraken(pid: u16) -> Kraken {
        let info = by_pid(pid).unwrap();
        let fake = FakeHid::new();
        let state = Arc::new(Mutex::new((9u8, (1u8, 40u8))));
        fake.respond(move |_, b| {
            let mut st = state.lock().unwrap();
            let mut r = vec![0u8; 33];
            r[0] = b[0] + 1;
            r[1] = b[1];
            match (b[0], b[1]) {
                (0x04, 0x00) => r[1] = st.0,
                (0x04, 0x40) => {
                    st.0 = b[5];
                    return vec![];
                }
                (0x70, 0x81) => r[3..5].copy_from_slice(&[st.1 .0, st.1 .1]),
                (0x70, 0x01) => {
                    st.1 = (b[3], b[4]);
                    return vec![];
                }
                _ => return vec![],
            }
            vec![Answer::Input(r)]
        });
        let found = Found {
            info: Some(info),
            pid,
            link: Link::Wired,
            container: Some(Guid(5)),
            collections: vec![Collection {
                path: "kraken".into(),
                mi: Some(3),
                col: None,
                usage_page: 0xff00,
                usage: 1,
                input_len: 33,
                output_len: 37,
                feature_len: 0,
            }],
            shared: None,
        };
        Kraken { found, fake }
    }

    fn run_on(host: &mut impl Host, line: &str) -> (CliResult, String) {
        let argv: Vec<&str> = line.split_whitespace().collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let r = crate::run(
            host,
            &mut Io {
                out: &mut out,
                err: &mut err,
            },
            &argv,
        );
        (r, String::from_utf8(out).unwrap())
    }

    /// The reports sent, without their trailing zeros.
    fn sent(fake: &FakeHid) -> Vec<String> {
        fake.sent()
            .iter()
            .map(|(_, b)| {
                let n = b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
                b[..n].iter().map(|x| format!("{x:02x}")).collect()
            })
            .collect()
    }

    #[test]
    fn kraken_te_sidetone_is_a_level() {
        let mut host = kraken(0x0520);
        let (r, out) = run_on(&mut host, "sidetone");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "level 9
"
        );
        let (r, out) = run_on(&mut host, "audio");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "sidetone level 9
"
        );
        host.fake.clear_log();
        let (r, out) = run_on(&mut host, "sidetone 12");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "was: 9
"
        );
        assert_eq!(
            sent(&host.fake),
            ["0400011277", "04400112770c", "0400011277"]
        );
        assert!(run_on(&mut host, "sidetone 17").0.is_err());
        assert!(run_on(&mut host, "sidetone on").0.is_err());
    }

    #[test]
    fn kraken_v3_sidetone_switch_and_level() {
        let mut host = kraken(0x0549);
        let (r, out) = run_on(&mut host, "sidetone");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "on, level 40
"
        );
        host.fake.clear_log();
        let (r, out) = run_on(&mut host, "sidetone off");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "was: on
"
        );
        assert_eq!(sent(&host.fake), ["7081", "7081", "7001010028", "7081"]);
        // The models that set sidetone through Windows have no verb.
        let mut v3x = kraken(0x0537);
        assert!(run_on(&mut v3x, "sidetone").0.is_err());
        assert!(v3x.fake.sent().is_empty());
    }

    /// A 64-byte class/id report device on one fake collection that answers each
    /// request with its header and the data kept for its command: what
    /// the test gives, or what the last write of it sent.
    struct P40Host {
        found: Found,
        fake: FakeHid,
        info: &'static DeviceInfo,
    }

    impl crate::Host for P40Host {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            Ok(vec![self.found.clone()])
        }

        /// Opens the entry with no waiting between reads.
        fn open(&mut self, found: &Found, _: &'static DeviceInfo) -> rzproto::Result<Session> {
            let fake = self.fake.clone();
            Session::open_shaped(found, self.info, &mut |_, _| {
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })
        }
    }

    /// The data a [`P40Host`] answers with, by class and read id.
    type Kept = Arc<Mutex<HashMap<(u8, u8), Vec<u8>>>>;

    fn p40_host(pid: u16) -> (P40Host, Kept) {
        let info = by_pid(pid).unwrap();
        let TransportSpec::Hid {
            iface,
            channel:
                HidChannel::P40 {
                    io,
                    report_id,
                    dev_type,
                    tid,
                    ..
                },
            aux,
        } = info.transport
        else {
            panic!("{} does not talk the 64-byte class/id reports", info.name)
        };
        let timing = Timing {
            first_ms: 0,
            step_ms: 0,
            attempts: 5,
        };
        let fast: &'static DeviceInfo = Box::leak(Box::new(DeviceInfo {
            transport: TransportSpec::Hid {
                iface,
                channel: HidChannel::P40 {
                    io,
                    report_id,
                    dev_type,
                    tid,
                    timing,
                },
                aux,
            },
            ..*info
        }));
        let mi = info.iface().unwrap_or(0);
        let found = Found {
            info: Some(info),
            pid,
            link: info.link,
            container: Some(Guid(7)),
            collections: vec![Collection {
                path: format!(r"\\?\hid#vid_1532&pid_{pid:04x}&mi_{mi:02}#7#{{x}}"),
                mi: Some(mi),
                col: None,
                usage_page: 0xff00,
                usage: 1,
                input_len: 64,
                output_len: 64,
                feature_len: 0,
            }],
            shared: None,
        };
        let data: Kept = Arc::default();
        let kept = data.clone();
        let fake = FakeHid::new();
        fake.respond(move |_, b| {
            let Some(req) = Packet::decode(report_id, b) else {
                return Vec::new();
            };
            let mut kept = kept.lock().unwrap();
            let key = (req.class, req.id | 0x80);
            if req.id & 0x80 == 0 {
                kept.insert(key, req.data().to_vec());
            }
            let d = kept
                .get(&key)
                .cloned()
                .unwrap_or_else(|| req.data().to_vec());
            let r = req.answer(Status::Ok, &d).encode(report_id).unwrap();
            vec![Answer::Input(r)]
        });
        (
            P40Host {
                found,
                fake,
                info: fast,
            },
            data,
        )
    }

    #[test]
    fn class_id_report_headset_noise_cancelling_and_battery() {
        let (mut host, data) = p40_host(0x0593);
        {
            let mut d = data.lock().unwrap();
            d.insert((0x18, 0x86), vec![1, 1, 3]);
            d.insert((0x18, 0x85), vec![1, 0]);
            d.insert((0x18, 0x90), vec![1, 0xff, 1]);
            d.insert((0x07, 0x88), vec![1, 1]);
            d.insert((0x07, 0x83), vec![0x03, 0x84]);
            d.insert((0x07, 0x80), vec![0, 77]);
            d.insert((0x07, 0x84), vec![0, 1]);
        }
        let (r, out) = run_on(&mut host, "audio");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            out,
            "do not disturb off\n\
             voice prompts  on\n\
             auto off       on, 15 min\n\
             ANC            on, level 3\n"
        );
        let (r, out) = run_on(&mut host, "battery");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "77% (charging)\n");

        let (r, out) = run_on(&mut host, "anc ambient");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: on, level 3\n");
        // Output report 2: the mode and the level the device had.
        let sent: Vec<Packet> = host
            .fake
            .sent()
            .iter()
            .map(|(_, b)| Packet::decode(2, b).unwrap())
            .collect();
        let set = sent.iter().rev().find(|p| p.id == 0x06).unwrap();
        assert_eq!(set.data(), [1, 80, 3]);
        assert_eq!(run_on(&mut host, "anc").1, "ambient\n");
        let (r, out) = run_on(&mut host, "anc on 7");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(out, "was: ambient\n");
        assert_eq!(run_on(&mut host, "anc").1, "on, level 7\n");

        assert!(run_on(&mut host, "anc on 11").0.is_err());
        assert!(matches!(
            run_on(&mut host, "anc loud").0,
            Err(crate::CliError::Usage(_))
        ));
        assert!(matches!(
            run_on(&mut host, "anc off 3").0,
            Err(crate::CliError::Usage(_))
        ));
        // Not on this headset.
        assert!(run_on(&mut host, "mic-mute").0.is_err());
        assert!(run_on(&mut host, "eq").0.is_err());
    }

    /// `rzctl PID help` on the Kraken 37-byte reports lists the verbs of
    /// the model's own entry, though the family's entries share one
    /// capability.
    #[test]
    fn kraken_device_help_lists_the_models_own_verbs() {
        let help = |pid: u16| {
            let mut host = kraken(pid);
            let (r, out) = run_on(&mut host, &format!("{pid:04x} help"));
            assert!(r.is_ok(), "{r:?}");
            assert!(host.fake.sent().is_empty());
            out
        };
        let untested = "Untested: its settings come from Synapse. Each one is read before it is \
                        written, and\nrzctl dump writes a read-only report you can send us.\n\n";
        assert_eq!(
            help(0x0520),
            format!(
                "Razer USB Audio Controller: 0520 (cable)\n{untested}\
                 \x20 audio                        every audio setting below at once\n\
                 \x20 sidetone [on | off | LEVEL]  hear your own mic, level 0..16 (0 is off)\n"
            )
        );
        assert_eq!(
            help(0x0549),
            format!(
                "Razer Kraken V3: 0549 (cable)\n{untested}\
                 \x20 audio                        every audio setting below at once\n\
                 \x20 sidetone [on | off | LEVEL]  hear your own mic, level 0..100\n"
            )
        );
        // The V3 X sets sidetone through Windows: no verb of the family.
        assert_eq!(
            help(0x0537),
            format!(
                "Razer Kraken V3 X: 0537 (cable)\n{untested}\
                 rzctl has no commands for this device yet.\n"
            )
        );
    }

    /// A Nari Ultimate on its 65-byte collection, answering the sidetone
    /// and auto-off reads of the Avnera feature report 0xFF and keeping
    /// what the writes set.
    fn nari() -> (FakeHost, FakeHid) {
        const BATTERY: &[u8] = &[0xfd, 0x04, 0x12, 0xf1, 0x02, 0x05];
        const BATTERY_HDR: &[u8] = &[0xfe, 0x12, 0x04, 0x1f, 0x08, 0x05];
        const SIDETONE: &[u8] = &[0xfd, 0x04, 0x00, 0xf1, 0x05, 0x81, 0x60, 0xb4, 0x01];
        const SIDETONE_HDR: &[u8] = &[0xfe, 0x00, 0x04, 0x1f, 0x05, 0x81, 0x60, 0xb4];
        const SIDETONE_SET: &[u8] = &[0xff, 0x04, 0x0e, 0xf1, 0x05, 0x01, 0x04, 0x00];
        const SILENCE: &[u8] = &[0xfd, 0x04, 0x12, 0xf1, 0x02, 0x41];
        const SILENCE_HDR: &[u8] = &[0xfe, 0x12, 0x04, 0x1f, 0x05, 0x41];
        const SILENCE_SET: &[u8] = &[0xff, 0x04, 0x12, 0xf1, 0x05, 0x41];
        let reply = |hdr: &[u8], data: &[u8]| {
            let mut a = vec![0xff, 0x0a, 0x00];
            a.extend_from_slice(hdr);
            a.extend_from_slice(data);
            a.resize(65, 0);
            Answer::Feature(a)
        };
        let fake = FakeHid::features_only();
        fake.lens(65, 0);
        // -42, and on after 900 s.
        let (mut sidetone, mut silence) = (0xd6u8, [1u8, 0x84, 0x03]);
        fake.respond(move |_, b| {
            let req = &b[3..];
            if req.starts_with(BATTERY) {
                // Charging, 80 %.
                vec![reply(BATTERY_HDR, &[5, 0, 0, 0, 0, 80])]
            } else if req.starts_with(SIDETONE) {
                vec![reply(SIDETONE_HDR, &[sidetone])]
            } else if req.starts_with(SILENCE) {
                vec![reply(SILENCE_HDR, &silence)]
            } else if req.starts_with(SIDETONE_SET) {
                sidetone = req[SIDETONE_SET.len()];
                vec![]
            } else if req.starts_with(SILENCE_SET) {
                silence.copy_from_slice(&req[SILENCE_SET.len()..][..3]);
                vec![]
            } else {
                vec![]
            }
        });
        let pid = 0x051a;
        let found = Found {
            info: by_pid(pid),
            pid,
            link: Link::Dongle,
            container: Some(Guid(9)),
            collections: vec![Collection {
                path: format!(r"\\?\hid#vid_1532&pid_{pid:04x}&mi_05#9#{{x}}"),
                mi: Some(5),
                col: None,
                usage_page: 0xff00,
                usage: 1,
                input_len: 0,
                output_len: 0,
                feature_len: 65,
            }],
            shared: None,
        };
        let host = FakeHost::new(Vec::new()).with_hid(found, fake.clone());
        (host, fake)
    }

    /// The requests sent, without the prefix and the zeros after them.
    fn avnera_sent(fake: &FakeHid) -> Vec<String> {
        fake.sent()
            .iter()
            .map(|(_, b)| {
                let used = b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
                b[3..used].iter().map(|x| format!("{x:02x}")).collect()
            })
            .collect()
    }

    #[test]
    fn avnera_sidetone_level_and_auto_off() {
        let (mut host, fake) = nari();
        let r = run(&mut host, "audio");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "sidetone level 22\nauto off       on, 15 min\n");
        let r = run(&mut host, "sidetone");
        assert_eq!(r.out, "level 22\n");

        fake.clear_log();
        let r = run(&mut host, "sidetone 30");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 22\n");
        assert_eq!(
            avnera_sent(&fake),
            [
                "fd0400f1058160b401",
                "ff040ef105010400de",
                "fd0400f1058160b401"
            ]
        );
        // No switch on this headset.
        assert!(run(&mut host, "sidetone off").result.is_err());
        assert!(run(&mut host, "sidetone 45").result.is_err());

        fake.clear_log();
        let r = run(&mut host, "auto-off 30");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: on, 15 min\n");
        assert_eq!(
            avnera_sent(&fake),
            ["fd0412f10241", "ff0412f10541010807", "fd0412f10241"]
        );

        // Its battery, read in the same report.
        fake.clear_log();
        let r = run(&mut host, "battery");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "80% (charging)\n");
        assert_eq!(avnera_sent(&fake), ["fd0412f10205"]);
    }

    #[test]
    fn avnera_device_help_and_list() {
        let (mut host, fake) = nari();
        let r = run(&mut host, "1 help");
        assert!(r.result.is_ok(), "{:?}", r.result);
        // The verbs the headset answers, and only those.
        let verbs: Vec<&str> = r
            .out
            .lines()
            .filter(|l| l.starts_with("  "))
            .filter_map(|l| l.split_whitespace().next())
            .collect();
        assert_eq!(
            verbs,
            ["battery", "audio", "sidetone", "auto-off"],
            "{}",
            r.out
        );
        assert!(
            r.out.contains("hear your own mic, level 0..44\n"),
            "{}",
            r.out
        );
        assert!(
            r.out
                .contains("turn off after 15..60 minutes without sound\n"),
            "{}",
            r.out
        );

        // list names the collection the session opens.
        let r = run(&mut host, "list");
        assert!(r.result.is_ok(), "{:?}", r.result);
        let line = r.out.lines().nth(1).unwrap();
        assert!(line.ends_with("MI_05"), "{}", r.out);
        assert!(fake.sent().is_empty());
    }
}
