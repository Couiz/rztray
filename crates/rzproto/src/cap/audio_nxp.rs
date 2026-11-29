//! Audio and battery of the Kraken V3 Pro over its serial port (NXP
//! framing, [`crate::proto::nxp`]; docs/protocol.md section 4.6).
//!
//! - Sidetone, `25`: `[on, step]` with the level in five steps, 0..4.
//!   Synapse's slider maps 0..100 onto them (up to 20 is step 0, up to
//!   40 step 1, ...) and shows step `n` as `20 n + 20`; here the level
//!   is the step plus one, 1..5. The switch and the level go out
//!   together, so writing one reads the other first.
//! - Auto off, `26` (silence detection): `[on, seconds]`, seconds
//!   little-endian. The headset's app counts it in seconds,
//!   its default is 15 minutes; minutes here, as on
//!   the other families.
//! - Battery, `24`: `[state, voltage (big-endian), level]`. State 5 is
//!   charging, 6 charged; 0 (no reading) and 7 (error) are reported as
//!   errors.
//!
//! Every request goes to the headset (destination 2); through the dongle
//! that is the dongle's business. Synapse waits 2 s for each answer, and
//! so does this. Haptics, lighting (the `40` sub-commands) and the dock
//! commands are not here: no capability asks for them yet.
//!
//! Nothing here was checked on hardware.

use std::io;

use super::{AutoOff, Family, Level, Setting, Switch};
use crate::cap::power::Battery;
use crate::cap::unsupported;
use crate::catalog::{AudioMask, Span, Timing};
use crate::proto::nxp::{self, cmd, DEST_HEADSET, DIR_GET, DIR_SET};
use crate::session::{ReplyAs, Request, SendAs, Session, Verdict};
use crate::{Error, Result};

/// Up to 20 packets within 2 s: the answer, after any event the
/// headset sends on its own.
const TIMING: Timing = Timing {
    first_ms: 0,
    step_ms: 100,
    attempts: 20,
};

/// The sidetone's steps, as levels.
const SIDETONE: Span<u8> = Span::new(1, 5);

/// Battery states.
const CHARGING: u8 = 5;
const STATE_INVALID: u8 = 0;
const STATE_ERROR: u8 = 7;

pub(super) fn family() -> Option<&'static dyn Family> {
    Some(&Nxp)
}

/// Sends a request to the headset and returns its answer's data.
fn exchange(s: &mut Session, dir: u8, command: u8, args: &[u8]) -> Result<Vec<u8>> {
    let req = nxp::request(DEST_HEADSET, dir, command, args);
    let answer = s.port().request(
        &Request {
            bytes: &req,
            send: SendAs::Output,
            reply: ReplyAs::Input,
            read: dir == DIR_GET,
            timing: TIMING,
        },
        |p| {
            Ok(if nxp::answers(&req, p) {
                Verdict::Take
            } else {
                Verdict::Skip
            })
        },
    )?;
    Ok(answer[nxp::DATA..].to_vec())
}

fn unexpected(command: u8, data: &[u8]) -> Error {
    Error::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("unexpected answer to command {command:02x}: {data:02x?}"),
    ))
}

/// Reads `command`, whose answer has at least `len` bytes of data.
fn get(s: &mut Session, command: u8, len: usize) -> Result<Vec<u8>> {
    let d = exchange(s, DIR_GET, command, &[])?;
    if d.len() < len {
        return Err(unexpected(command, &d));
    }
    Ok(d)
}

fn set(s: &mut Session, command: u8, args: &[u8]) -> Result<()> {
    exchange(s, DIR_SET, command, args).map(drop)
}

/// The sidetone switch and step (0..4).
fn sidetone(s: &mut Session) -> Result<(bool, u8)> {
    let d = get(s, cmd::SIDETONE, 2)?;
    if d[1] > SIDETONE.max - 1 {
        return Err(unexpected(cmd::SIDETONE, &d[..2]));
    }
    Ok((d[0] != 0, d[1]))
}

fn set_sidetone(s: &mut Session, on: bool, step: u8) -> Result<()> {
    set(s, cmd::SIDETONE, &[on as u8, step])
}

/// Silence detection: the switch and the time in seconds.
fn silence(s: &mut Session) -> Result<(bool, u16)> {
    let d = get(s, cmd::SILENCE, 3)?;
    Ok((d[0] != 0, u16::from_le_bytes([d[1], d[2]])))
}

fn set_silence(s: &mut Session, on: bool, seconds: u16) -> Result<()> {
    let [lo, hi] = seconds.to_le_bytes();
    set(s, cmd::SILENCE, &[on as u8, lo, hi])
}

/// The headset's battery (`24`). The power module calls this for the
/// entries with this framing; the capability check is its.
pub(crate) fn battery(s: &mut Session) -> Result<Battery> {
    let d = get(s, cmd::BATTERY, 4)?;
    let state = d[0];
    if state == STATE_INVALID || state == STATE_ERROR {
        return Err(Error::Io(io::Error::other(format!(
            "the headset reports no battery level (state {state})"
        ))));
    }
    Ok(Battery {
        percent: d[3].min(100),
        charging: state == CHARGING,
    })
}

struct Nxp;

impl Family for Nxp {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        match what {
            Setting::Switch(Switch::Sidetone)
            | Setting::Level(Level::Sidetone)
            | Setting::AutoOff => what.in_mask(ops),
            _ => false,
        }
    }

    fn level_range(&self, _what: Level) -> Span<u8> {
        SIDETONE
    }

    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Sidetone => sidetone(s).map(|(_, step)| step + 1),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Sidetone => {
                let (on, _) = sidetone(s)?;
                set_sidetone(s, on, v - SIDETONE.min)
            }
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn switch(&self, s: &mut Session, what: Switch) -> Result<bool> {
        match what {
            Switch::Sidetone => sidetone(s).map(|(on, _)| on),
            _ => unsupported(Setting::Switch(what)),
        }
    }

    fn set_switch(&self, s: &mut Session, what: Switch, on: bool) -> Result<()> {
        match what {
            Switch::Sidetone => {
                let (_, step) = sidetone(s)?;
                set_sidetone(s, on, step)
            }
            _ => unsupported(Setting::Switch(what)),
        }
    }

    fn auto_off(&self, s: &mut Session) -> Result<AutoOff> {
        let (on, seconds) = silence(s)?;
        Ok(AutoOff {
            on,
            minutes: seconds.div_ceil(60),
        })
    }

    /// Turning it off sends the headset's own time back with it.
    fn set_auto_off(&self, s: &mut Session, v: AutoOff) -> Result<()> {
        let seconds = if v.on { v.minutes * 60 } else { silence(s)?.1 };
        set_silence(s, v.on, seconds)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::{self as audio, Level, Setting, Switch};
    use super::*;
    use crate::catalog::{by_pid, DeviceInfo, Link};
    use crate::io::fake::{Answer, FakeHid};
    use crate::session::Via;

    fn kraken() -> &'static DeviceInfo {
        by_pid(0x052c).unwrap()
    }

    /// What the fake headset keeps.
    #[derive(Clone, Copy)]
    struct State {
        sidetone: [u8; 2],
        silence: [u8; 3],
        battery: [u8; 4],
        /// Sends an event of its own before each answer.
        chatty: bool,
        /// Answers nothing.
        mute: bool,
    }

    /// An answer event, laid out as the headset sends it.
    fn event(dir: u8, command: u8, data: &[u8]) -> Vec<u8> {
        let mut p = vec![0x04, 0x0e, 0, 0x01, 0xf3, 0xff, 0x00];
        p.extend_from_slice(&[DEST_HEADSET, dir, command]);
        p.extend_from_slice(data);
        p[2] = (p.len() - 3) as u8;
        p
    }

    /// A fake headset on a fake port: it answers gets with its state and
    /// keeps what sets write.
    fn headset(state: State) -> (FakeHid, Arc<Mutex<State>>) {
        let fake = FakeHid::new();
        let st = Arc::new(Mutex::new(state));
        let shared = st.clone();
        fake.respond(move |via, b| {
            assert_eq!(via, Via::Report);
            assert_eq!(b.len(), nxp::FRAME_LEN);
            let sum = b[7..].iter().fold(0u8, |a, &x| a.wrapping_add(x));
            assert_eq!(sum, 0, "checksum");
            let mut st = shared.lock().unwrap();
            if st.mute {
                return Vec::new();
            }
            let (dir, command) = (b[5], b[6]);
            let mut out = Vec::new();
            if st.chatty {
                // Battery status, unasked: another command.
                out.push(Answer::Input(event(DIR_GET, 0x27, &[1])));
            }
            let data = match (dir, command) {
                (DIR_GET, cmd::SIDETONE) => st.sidetone.to_vec(),
                (DIR_GET, cmd::SILENCE) => st.silence.to_vec(),
                (DIR_GET, cmd::BATTERY) => st.battery.to_vec(),
                (DIR_SET, cmd::SIDETONE) => {
                    st.sidetone.copy_from_slice(&b[7..9]);
                    st.sidetone.to_vec()
                }
                (DIR_SET, cmd::SILENCE) => {
                    st.silence.copy_from_slice(&b[7..10]);
                    st.silence.to_vec()
                }
                _ => return out,
            };
            out.push(Answer::Input(event(dir, command, &data)));
            out
        });
        (fake, st)
    }

    const QUIET: State = State {
        sidetone: [1, 2],
        // 900 s.
        silence: [1, 0x84, 0x03],
        battery: [5, 0x0f, 0xa0, 80],
        chatty: false,
        mute: false,
    };

    fn session(fake: &FakeHid) -> Session {
        Session::with_io(kraken(), Link::Dongle, Box::new(fake.clone())).unwrap()
    }

    /// The requests sent, as `dir cmd args` without the zeros after.
    fn sent(fake: &FakeHid) -> Vec<String> {
        fake.sent()
            .iter()
            .map(|(_, b)| {
                let args = &b[7..27];
                let used = args.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
                let hex: String = args[..used].iter().map(|x| format!("{x:02x}")).collect();
                format!("{:02x} {:02x} {hex}", b[5], b[6])
            })
            .collect()
    }

    #[test]
    fn the_entry_has_sidetone_and_auto_off() {
        let k = kraken();
        assert_eq!(
            audio::settings(k),
            [
                Setting::Switch(Switch::Sidetone),
                Setting::Level(Level::Sidetone),
                Setting::AutoOff
            ]
        );
        assert_eq!(
            audio::level_range(k, Level::Sidetone),
            Some(Span::new(1, 5))
        );
        assert_eq!(audio::level_range(k, Level::Volume), None);
        assert_eq!(audio::auto_off_range(k), Some(Span::new(15, 60)));
        assert!(audio::offers(by_pid(0x052d).unwrap(), Setting::AutoOff));
        // A session over the port has no 90-byte report channel.
        let (fake, _) = headset(QUIET);
        let mut s = session(&fake);
        assert!(s.p25().is_err());
        assert!(s.p25_engine().is_none());
    }

    #[test]
    fn reads_sidetone_auto_off_and_battery() {
        let (fake, _) = headset(QUIET);
        let mut s = session(&fake);
        assert!(audio::switch(&mut s, Switch::Sidetone).unwrap());
        assert_eq!(audio::level(&mut s, Level::Sidetone).unwrap(), 3);
        assert_eq!(
            audio::auto_off(&mut s).unwrap(),
            AutoOff {
                on: true,
                minutes: 15
            }
        );
        let b = crate::cap::power::battery(&mut s).unwrap();
        assert_eq!((b.percent, b.charging), (80, true));
        assert_eq!(sent(&fake), ["20 25 ", "20 25 ", "20 26 ", "20 24 "]);
        // Each request flushed what came in before it.
        assert_eq!(fake.flushes(), 4);
        // The frame on the wire.
        let (_, first) = &fake.sent()[0];
        assert_eq!(&first[..7], &[0x01, 0xf3, 0xff, 0x18, 0x02, 0x20, 0x25]);
    }

    #[test]
    fn writes_after_reading_and_reads_back() {
        let (fake, st) = headset(QUIET);
        let mut s = session(&fake);
        // Untested: no write before a read.
        assert!(matches!(
            audio::set_level(&mut s, Level::Sidetone, 5),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());

        audio::level(&mut s, Level::Sidetone).unwrap();
        fake.clear_log();
        audio::set_level(&mut s, Level::Sidetone, 5).unwrap();
        // The switch is read for the set, then the level read back.
        assert_eq!(sent(&fake), ["20 25 ", "21 25 0104", "20 25 "]);
        assert_eq!(st.lock().unwrap().sidetone, [1, 4]);
        assert!(matches!(
            audio::set_level(&mut s, Level::Sidetone, 6),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            audio::set_level(&mut s, Level::Sidetone, 0),
            Err(Error::InvalidArgument(_))
        ));

        audio::switch(&mut s, Switch::Sidetone).unwrap();
        fake.clear_log();
        audio::set_switch(&mut s, Switch::Sidetone, false).unwrap();
        assert_eq!(sent(&fake), ["20 25 ", "21 25 0004", "20 25 "]);

        audio::auto_off(&mut s).unwrap();
        fake.clear_log();
        audio::set_auto_off(
            &mut s,
            AutoOff {
                on: true,
                minutes: 30,
            },
        )
        .unwrap();
        // 1800 s little-endian.
        assert_eq!(sent(&fake), ["21 26 010807", "20 26 "]);
        fake.clear_log();
        audio::set_auto_off(
            &mut s,
            AutoOff {
                on: false,
                minutes: 0,
            },
        )
        .unwrap();
        // Off keeps the headset's time.
        assert_eq!(sent(&fake), ["20 26 ", "21 26 000807", "20 26 "]);
        assert_eq!(st.lock().unwrap().silence, [0, 0x08, 0x07]);
    }

    #[test]
    fn read_only_sessions_send_no_sets() {
        let (fake, _) = headset(QUIET);
        let mut s = session(&fake);
        audio::switch(&mut s, Switch::Sidetone).unwrap();
        s.set_read_only(true);
        assert!(matches!(
            audio::set_switch(&mut s, Switch::Sidetone, false),
            Err(Error::ReadOnly(_))
        ));
        // A set request is refused by the port as well.
        let req = nxp::request(DEST_HEADSET, DIR_SET, cmd::SIDETONE, &[0, 0]);
        assert!(matches!(
            s.port().send(SendAs::Output, &req, false),
            Err(Error::ReadOnly(_))
        ));
        assert_eq!(sent(&fake), ["20 25 "]);
    }

    #[test]
    fn skips_events_it_did_not_ask_for() {
        let (fake, _) = headset(State {
            chatty: true,
            ..QUIET
        });
        let mut s = session(&fake);
        assert_eq!(audio::level(&mut s, Level::Sidetone).unwrap(), 3);
    }

    #[test]
    fn no_answer_is_a_timeout_and_bad_answers_are_errors() {
        let (fake, st) = headset(State {
            mute: true,
            ..QUIET
        });
        let mut s = session(&fake);
        match audio::switch(&mut s, Switch::Sidetone) {
            Err(Error::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::TimedOut),
            r => panic!("{r:?}"),
        }
        // A failed read is forgotten: still no write.
        assert!(matches!(
            audio::set_switch(&mut s, Switch::Sidetone, true),
            Err(Error::NotRead(_))
        ));

        let mut st = st.lock().unwrap();
        st.mute = false;
        st.sidetone = [1, 7];
        st.battery = [0, 0, 0, 0];
        drop(st);
        assert!(audio::level(&mut s, Level::Sidetone).is_err());
        assert!(crate::cap::power::battery(&mut s).is_err());
    }
}
