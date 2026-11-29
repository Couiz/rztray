//! The Ripsaw HD capture card: `capture`.
//!
//! `capture` shows the HDMI input and each audio channel's volume and
//! mute; `capture volume` and `capture mute` set them, `capture info`
//! shows the firmware, serial number and edition (rzproto's
//! `cap::capture`, report 0x5A). The card is untested, so a setting is
//! read (and printed) before it is written, and read back after.

use rzproto::cap::capture::{self, Channel, Mutes, VOLUME_MAX};
use rzproto::{CapKind, Session};

use super::{line, on_off, parse_percent, was, wrong, Verb};
use crate::{outln, usage, CliResult, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "capture",
    cap: Some(CapKind::Capture),
    args: "[volume [CHANNEL [PERCENT]] | mute CHANNEL [on | off] | info]",
    help: |_| {
        format!(
            "capture card: the HDMI input, and each audio channel's volume (0..{VOLUME_MAX}) \
             and mute; CHANNEL is {}; info shows the firmware, serial number and edition",
            names()
        )
    },
    run,
}];

/// `mic speaker hdmi pc pc-mic`.
fn names() -> String {
    let names: Vec<&str> = Channel::ALL.iter().map(|c| c.name()).collect();
    names.join(" ")
}

fn channel(w: &str) -> CliResult<Channel> {
    Channel::parse(w).map_or_else(
        || usage(format!("unknown audio channel: {w} (one of {})", names())),
        Ok,
    )
}

fn volume(w: &str) -> CliResult<u8> {
    let v = parse_percent(w)?;
    if v > VOLUME_MAX {
        return usage(format!("invalid volume: {v} (0..{VOLUME_MAX})"));
    }
    Ok(v)
}

fn on_off_word(w: &str) -> CliResult<bool> {
    match w {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => usage(format!("invalid mute: {w} (on or off)")),
    }
}

fn run(s: &mut Session, args: &[&str], io: &mut Io) -> CliResult {
    // Arguments first: a mistyped one sends nothing.
    match args {
        [] => show(s, io),
        ["info"] => {
            line(io, "firmware", capture::firmware(s), |f| f.to_string());
            line(io, "serial", capture::serial(s), |v| v);
            line(io, "edition", capture::edition(s), |(a, b)| {
                format!("{a:02x} {b:02x}")
            });
            Ok(())
        }
        ["volume"] => {
            let v = capture::volumes(s)?;
            for c in Channel::ALL {
                outln!(io, "{:<15}{} %", c.name(), v.get(c));
            }
            Ok(())
        }
        ["volume", c] => {
            let c = channel(c)?;
            outln!(io, "{} %", capture::volumes(s)?.get(c));
            Ok(())
        }
        ["volume", c, v] => {
            let (c, v) = (channel(c)?, volume(v)?);
            was(s, io, capture::volumes, |old| format!("{} %", old.get(c)))?;
            capture::set_volume(s, c, v)?;
            Ok(())
        }
        ["mute", c] => {
            let c = channel(c)?;
            outln!(io, "{}", on_off(capture::mutes(s)?.get(c)));
            Ok(())
        }
        ["mute", c, w] => {
            let (c, on) = (channel(c)?, on_off_word(w)?);
            // The five mutes are written at once, so they are read on
            // every card.
            let mut m: Mutes = capture::mutes(s)?;
            if !s.is_verified() {
                outln!(io, "was: {}", on_off(m.get(c)));
            }
            m.set(c, on);
            capture::set_mutes(s, m)?;
            Ok(())
        }
        _ => wrong("capture", args),
    }
}

/// The HDMI input, then a line per channel.
fn show(s: &mut Session, io: &mut Io) -> CliResult {
    line(io, "HDMI input", capture::hdmi(s), |h| h.to_string());
    let volumes = capture::volumes(s);
    let mutes = capture::mutes(s);
    if let (Ok(v), Ok(m)) = (&volumes, &mutes) {
        for c in Channel::ALL {
            outln!(
                io,
                "{:<15}{}",
                c.name(),
                capture::describe(v.get(c), m.get(c))
            );
        }
        return Ok(());
    }
    // One of them failed: each on a line of its own.
    line(io, "volumes", volumes, |v| {
        let all: Vec<String> = Channel::ALL
            .iter()
            .map(|&c| format!("{c} {} %", v.get(c)))
            .collect();
        all.join(", ")
    });
    line(io, "muted", mutes, |m| {
        let on: Vec<&str> = Channel::ALL
            .iter()
            .filter(|&&c| m.get(c))
            .map(|c| c.name())
            .collect();
        if on.is_empty() {
            "none".into()
        } else {
            on.join(", ")
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use rzproto::catalog::by_pid;
    use rzproto::io::fake::{Answer, FakeHid};
    use rzproto::{DeviceInfo, FeatureIo, Found, Session};

    use crate::testing::{found, Ran};
    use crate::{CliError, Host, Io};

    const RIPSAW: u16 = 0x0d03;

    /// The card's volumes and mutes.
    type Card = Arc<Mutex<([u8; 5], [u8; 5])>>;

    /// A fake Ripsaw HD: report 0x5A answered from the state it keeps.
    fn card() -> (FakeHid, Card) {
        let state: Card = Arc::new(Mutex::new(([80, 70, 60, 50, 40], [0, 1, 0, 0, 0])));
        let fake = FakeHid::features_only();
        let st = state.clone();
        fake.respond(move |_, b| {
            let mut c = st.lock().unwrap();
            let mut a = vec![0u8; 17];
            a[0] = 0x5a;
            a[1] = b[1];
            match b[1] {
                0x0b => a[6..11].copy_from_slice(&c.0),
                0x26 => a[6..11].copy_from_slice(&c.1),
                0x0c..=0x10 => c.0[[1, 0, 2, 3, 4][usize::from(b[1] - 0x0c)]] = b[7],
                0x27 => c.1.copy_from_slice(&b[7..12]),
                0x2d => a[6..12].copy_from_slice(&[1, 0x80, 0x07, 0x38, 0x04, 60]),
                0x16 => a[6..10].copy_from_slice(&[1, 2, 7, 0]),
                0x18 => a[6..13].copy_from_slice(b"RHD2101"),
                0x1a => a[6..14].copy_from_slice(b"23456789"),
                0x1c => a[6..8].copy_from_slice(&[2, 0]),
                _ => {}
            }
            vec![Answer::Feature(a)]
        });
        (fake, state)
    }

    /// One Ripsaw HD on its fake, in a container of its own (each test
    /// its own, so their ledgers, which hold the init report and the
    /// write-after-read readings, stay apart).
    struct CardHost(FakeHid, u128);

    impl Host for CardHost {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            Ok(vec![found(RIPSAW, self.1)])
        }

        fn open(&mut self, f: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
            let fake = self.0.clone();
            Session::open_with(f, info, &mut |_| {
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })
        }
    }

    fn run(host: &mut CardHost, line: &str) -> Ran {
        let argv: Vec<&str> = line.split_whitespace().collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = crate::run(
            host,
            &mut Io {
                out: &mut out,
                err: &mut err,
            },
            &argv,
        );
        Ran {
            result,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    fn ok(host: &mut CardHost, line: &str) -> String {
        let r = run(host, line);
        if let Err(e) = r.result {
            panic!("{line}: {e:?}");
        }
        r.out
    }

    /// The commands sent, as their byte [1] (`I` is the init report).
    fn cmds(fake: &FakeHid) -> Vec<u8> {
        fake.sent().iter().map(|(_, b)| b[1]).collect()
    }

    #[test]
    fn shows_the_card() {
        assert!(by_pid(RIPSAW).is_some());
        let (fake, _) = card();
        let mut host = CardHost(fake.clone(), 0x5a01);
        assert_eq!(
            ok(&mut host, "capture"),
            "HDMI input     1920x1080 at 60 fps\n\
             mic            80 %\n\
             speaker        70 %, muted\n\
             hdmi           60 %\n\
             pc             50 %\n\
             pc-mic         40 %\n"
        );
        assert_eq!(cmds(&fake), [b'I', 0x2d, 0x0b, 0x26]);
        assert_eq!(
            ok(&mut host, "capture-card capture info"),
            "firmware       1.2.7\n\
             serial         RHD210123456789\n\
             edition        02 00\n"
        );
        assert_eq!(ok(&mut host, "capture volume hdmi"), "60 %\n");
        assert_eq!(ok(&mut host, "capture mute speaker"), "on\n");
        assert!(ok(&mut host, "capture volume").starts_with("mic            80 %\n"));
    }

    #[test]
    fn sets_a_volume_after_reading_it() {
        let (fake, card) = card();
        let mut host = CardHost(fake.clone(), 0x5a02);
        assert_eq!(ok(&mut host, "capture volume pc 25%"), "was: 50 %\n");
        assert_eq!(cmds(&fake), [b'I', 0x0b, 0x0f, 0x0b]);
        assert_eq!(fake.sent()[2].1[7], 25);
        assert_eq!(card.lock().unwrap().0, [80, 70, 60, 25, 40]);
    }

    #[test]
    fn mutes_one_channel_and_keeps_the_others() {
        let (fake, card) = card();
        let mut host = CardHost(fake.clone(), 0x5a03);
        assert_eq!(ok(&mut host, "capture mute mic on"), "was: off\n");
        assert_eq!(cmds(&fake), [b'I', 0x26, 0x27, 0x26]);
        assert_eq!(card.lock().unwrap().1, [1, 1, 0, 0, 0]);
        fake.clear_log();
        assert_eq!(ok(&mut host, "capture mute speaker off"), "was: on\n");
        assert_eq!(card.lock().unwrap().1, [1, 0, 0, 0, 0]);
    }

    #[test]
    fn wrong_arguments_send_nothing() {
        let (fake, _) = card();
        let mut host = CardHost(fake.clone(), 0x5a04);
        for line in [
            "capture volume master 10",
            "capture volume pc 101",
            "capture volume pc loud",
            "capture mute pc maybe",
            "capture mute",
            "capture hdmi",
        ] {
            let r = run(&mut host, line);
            assert!(
                matches!(r.result, Err(CliError::Usage(_))),
                "{line}: {:?}",
                r.result
            );
        }
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn help_lists_the_verb_for_the_card() {
        let (fake, _) = card();
        let mut host = CardHost(fake.clone(), 0x5a05);
        let out = ok(&mut host, "1 help");
        assert!(out.contains("capture [volume"), "{out}");
        assert!(out.contains("mic speaker hdmi pc pc-mic"), "{out}");
        // The 90-byte report verbs are not offered.
        assert!(!out.contains("status"), "{out}");
        assert!(fake.sent().is_empty());
    }
}
