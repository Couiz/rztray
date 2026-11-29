//! Audio over the 64-byte class/id reports, feature or output reports (Barracuda V2 Pro,
//! Hammerhead V3, Mako, Kraken V4 X Sensa). The frames are
//! [`crate::proto::p40`]'s.
//!
//! The class-18 audio commands, on profile 1 as Synapse sends them, with
//! a device type byte where a command serves several (1 speaker, 2 mic,
//! 3 sidetone):
//!
//! - EQ preset `18/80` `[profile, 1, group 0]` -> `[profile, 1, group,
//!   preset]`, set `18/00` `[profile, 1, group 0, preset]`.
//! - EQ bands `18/81` `[profile, 1]` -> `[profile, 1, 10 bands]`, set
//!   `18/01` with the same layout; a band below 0 is `0x80 | -dB`. The
//!   Mako carries the preset with them: `18/81`
//!   `[profile, 1, group 0]` -> `[profile, 1, group, preset, 10 bands]`,
//!   set `18/01` with 14 bytes and `remaining` 14; we write the bands of
//!   the preset the device reports.
//! - Sidetone level `18/83` and on/off `18/84` (`[profile, 3, value]`),
//!   mic mute `18/84` `[profile, 2, muted]`.
//! - Do not disturb `18/85` `[profile, on]`.
//! - Noise cancelling `18/86` `[profile]` -> `[profile, mode, level]`,
//!   set `18/06` `[profile, mode, level]`: mode 0 off, 1 on, 80 ambient;
//!   level 1..10.
//! - Voice prompts `18/90` `[profile, 255 = all prompts]` -> `[profile,
//!   255, on]`, set `18/10` `[profile, 255, on]`.
//! - Auto off: `07/88` `[profile]` -> `[profile, on]`, set `07/08`, and
//!   the time `07/83` -> big-endian seconds, set `07/03`. Synapse
//!   never sends `07/08` to these devices (its auto-sleep switch sends a
//!   dongle read instead), so the switch write is the one command here
//!   Synapse does not send.
//! - Battery `07/80` with no arguments, sent with device type 0 in the
//!   transaction id as Synapse does: `[left, right]` in percent on the
//!   earbuds (the lower one counts), `[battery id, percent]` on the
//!   headset. Charging `07/84` `[0]` -> `[0, status]`.
//!
//! Do not disturb has no catalog bit: it is offered on the entries with
//! voice prompts (the wireless headset and earbuds), and the device's
//! answer to the read decides.
//!
//! Not here: volume (`18/83` device type 1) and bass (`08/87`), which no
//! catalog entry has (Synapse sets the volume through Windows); the EQ
//! status (`18/82`), which Synapse switches off only while THX is on; and
//! the Kraken V4 X Sensa's haptics endpoint on interface 4, which has a
//! report format of its own and needs an auxiliary channel in its entry.
//!
//! Layouts: docs/protocol.md section 4.1. From Synapse's code, not
//! checked on hardware.

use super::{Anc, AncMode, AutoOff, Bands, Family, Level, Setting, Switch, BANDS};
use crate::cap::power::Battery;
use crate::cap::unsupported;
use crate::catalog::{AudioMask, ChargeEnc, Span};
use crate::proto::p25::Command;
use crate::proto::p40::{self, Channel, Options};
use crate::session::Session;
use crate::Result;

pub(crate) mod cmd {
    use crate::proto::p25::Command;

    /// `[profile, type, group]` -> `[profile, type, group, preset]`.
    pub const EQ_PRESET_GET: Command = Command::new(0x18, 0x80, 3);
    pub const EQ_PRESET_SET: Command = Command::new(0x18, 0x00, 4);
    /// `[profile, type]` -> `[profile, type, 10 bands]`.
    pub const EQ_BANDS_GET: Command = Command::new(0x18, 0x81, 2);
    pub const EQ_BANDS_SET: Command = Command::new(0x18, 0x01, 12);
    /// The Mako: `[profile, type, group]` -> `[profile, type, group,
    /// preset, 10 bands]`.
    pub const EQ_PRESET_BANDS_GET: Command = Command::new(0x18, 0x81, 3);
    pub const EQ_PRESET_BANDS_SET: Command = Command::new(0x18, 0x01, 14);
    /// `[profile, type]` -> `[profile, type, level]`.
    pub const LEVEL_GET: Command = Command::new(0x18, 0x83, 2);
    pub const LEVEL_SET: Command = Command::new(0x18, 0x03, 3);
    /// `[profile, type]` -> `[profile, type, muted]` (on, for the
    /// sidetone).
    pub const MUTE_GET: Command = Command::new(0x18, 0x84, 2);
    pub const MUTE_SET: Command = Command::new(0x18, 0x04, 3);
    /// `[profile]` -> `[profile, on]`.
    pub const DND_GET: Command = Command::new(0x18, 0x85, 1);
    pub const DND_SET: Command = Command::new(0x18, 0x05, 2);
    /// `[profile]` -> `[profile, mode, level]`.
    pub const ANC_GET: Command = Command::new(0x18, 0x86, 1);
    pub const ANC_SET: Command = Command::new(0x18, 0x06, 3);
    /// `[profile, prompt]` -> `[profile, prompt, on]`.
    pub const PROMPTS_GET: Command = Command::new(0x18, 0x90, 2);
    pub const PROMPTS_SET: Command = Command::new(0x18, 0x10, 3);

    /// No arguments -> two bytes (see the module documentation).
    pub const BATTERY_GET: Command = Command::new(0x07, 0x80, 0);
    /// `[battery]` -> `[battery, status]`.
    pub const CHARGING_GET: Command = Command::new(0x07, 0x84, 2);
    /// No arguments -> big-endian seconds.
    pub const OFF_TIME_GET: Command = Command::new(0x07, 0x83, 0);
    pub const OFF_TIME_SET: Command = Command::new(0x07, 0x03, 2);
    /// `[profile]` -> `[profile, on]`.
    pub const AUTO_OFF_GET: Command = Command::new(0x07, 0x88, 1);
    pub const AUTO_OFF_SET: Command = Command::new(0x07, 0x08, 2);
}

/// The profile of every command (Synapse's default profile).
const PROFILE: u8 = 1;
/// The device type bytes.
const DEV_SPEAKER: u8 = 1;
const DEV_MIC: u8 = 2;
const DEV_SIDETONE: u8 = 3;
/// The EQ group Synapse passes.
const EQ_GROUP: u8 = 0;
/// The voice prompt index for all of them.
const PROMPTS_ALL: u8 = 0xff;
/// The noise cancelling modes.
const ANC_OFF: u8 = 0;
const ANC_ON: u8 = 1;
const ANC_AMBIENT: u8 = 80;
/// The device type of the battery read's transaction id.
const DEV_BATTERY_TID: u8 = 0;

/// The family's encodings.
pub(super) fn family() -> Option<&'static dyn Family> {
    Some(&P40)
}

/// The session's channel: `need` has checked the family.
fn channel(s: &Session) -> Channel {
    Channel::of(s.info()).expect("an entry of the 64-byte class/id reports")
}

fn read(s: &mut Session, cmd: Command, args: &[u8], len: usize) -> Result<Vec<u8>> {
    p40::query(s, cmd, args, len)
}

fn write(s: &mut Session, cmd: Command, args: &[u8]) -> Result<()> {
    p40::command(s, cmd, args)
}

/// A band in dB as the commands carry it: `0x80 | dB` below 0.
fn encode_band(db: i8) -> u8 {
    if db < 0 {
        0x80 | db.unsigned_abs()
    } else {
        db as u8
    }
}

fn decode_band(b: u8) -> i8 {
    if b & 0x80 != 0 {
        -((b & 0x7f) as i8)
    } else {
        (b & 0x7f) as i8
    }
}

fn bands_from(d: &[u8]) -> Bands {
    std::array::from_fn(|i| decode_band(d[i]))
}

struct P40;

impl Family for P40 {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        match what {
            // No entry has it (see the module documentation).
            Setting::Level(Level::Volume) => false,
            // On the wireless headset and earbuds: no catalog bit.
            Setting::Switch(Switch::Dnd) => ops.contains(AudioMask::VOICE_PROMPTS),
            _ => what.in_mask(ops),
        }
    }

    /// Synapse checks no range, and its default is 5 minutes on the
    /// earbuds: one minute to an hour.
    fn auto_off_range(&self) -> Span<u16> {
        Span::new(1, 60)
    }

    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Sidetone => Ok(read(s, cmd::LEVEL_GET, &[PROFILE, DEV_SIDETONE], 3)?[2]),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Sidetone => write(s, cmd::LEVEL_SET, &[PROFILE, DEV_SIDETONE, v]),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn switch(&self, s: &mut Session, what: Switch) -> Result<bool> {
        let b = match what {
            Switch::Sidetone => read(s, cmd::MUTE_GET, &[PROFILE, DEV_SIDETONE], 3)?[2],
            Switch::MicMute => read(s, cmd::MUTE_GET, &[PROFILE, DEV_MIC], 3)?[2],
            Switch::Dnd => read(s, cmd::DND_GET, &[PROFILE], 2)?[1],
            Switch::VoicePrompts => read(s, cmd::PROMPTS_GET, &[PROFILE, PROMPTS_ALL], 3)?[2],
        };
        Ok(b != 0)
    }

    fn set_switch(&self, s: &mut Session, what: Switch, on: bool) -> Result<()> {
        let on = on as u8;
        match what {
            Switch::Sidetone => write(s, cmd::MUTE_SET, &[PROFILE, DEV_SIDETONE, on]),
            Switch::MicMute => write(s, cmd::MUTE_SET, &[PROFILE, DEV_MIC, on]),
            Switch::Dnd => write(s, cmd::DND_SET, &[PROFILE, on]),
            Switch::VoicePrompts => write(s, cmd::PROMPTS_SET, &[PROFILE, PROMPTS_ALL, on]),
        }
    }

    fn eq_preset(&self, s: &mut Session) -> Result<u8> {
        Ok(read(s, cmd::EQ_PRESET_GET, &[PROFILE, DEV_SPEAKER, EQ_GROUP], 4)?[3])
    }

    fn set_eq_preset(&self, s: &mut Session, id: u8) -> Result<()> {
        write(s, cmd::EQ_PRESET_SET, &[PROFILE, DEV_SPEAKER, EQ_GROUP, id])
    }

    fn eq_bands(&self, s: &mut Session) -> Result<Bands> {
        if channel(s).is_mako() {
            let args = [PROFILE, DEV_SPEAKER, EQ_GROUP];
            let d = read(s, cmd::EQ_PRESET_BANDS_GET, &args, 4 + BANDS)?;
            return Ok(bands_from(&d[4..]));
        }
        let d = read(s, cmd::EQ_BANDS_GET, &[PROFILE, DEV_SPEAKER], 2 + BANDS)?;
        Ok(bands_from(&d[2..]))
    }

    fn set_eq_bands(&self, s: &mut Session, b: &Bands) -> Result<()> {
        let bands = b.iter().map(|&x| encode_band(x));
        if channel(s).is_mako() {
            // The bands of the preset the device has now.
            let p = read(s, cmd::EQ_PRESET_GET, &[PROFILE, DEV_SPEAKER, EQ_GROUP], 4)?;
            let mut args = vec![PROFILE, DEV_SPEAKER, p[2], p[3]];
            args.extend(bands);
            let opt = Options {
                remaining: cmd::EQ_PRESET_BANDS_SET.size.into(),
                ..Options::default()
            };
            return p40::command_with(s, cmd::EQ_PRESET_BANDS_SET, &args, opt);
        }
        let mut args = vec![PROFILE, DEV_SPEAKER];
        args.extend(bands);
        write(s, cmd::EQ_BANDS_SET, &args)
    }

    fn auto_off(&self, s: &mut Session) -> Result<AutoOff> {
        let on = read(s, cmd::AUTO_OFF_GET, &[PROFILE], 2)?[1] != 0;
        let t = read(s, cmd::OFF_TIME_GET, &[], 2)?;
        Ok(AutoOff {
            on,
            minutes: u16::from_be_bytes([t[0], t[1]]) / 60,
        })
    }

    /// The switch, then the time when it is on.
    fn set_auto_off(&self, s: &mut Session, v: AutoOff) -> Result<()> {
        write(s, cmd::AUTO_OFF_SET, &[PROFILE, v.on as u8])?;
        if v.on {
            let secs = v.minutes.saturating_mul(60).to_be_bytes();
            write(s, cmd::OFF_TIME_SET, &secs)?;
        }
        Ok(())
    }

    fn anc(&self, s: &mut Session) -> Result<Anc> {
        let d = read(s, cmd::ANC_GET, &[PROFILE], 3)?;
        let mode = match d[1] {
            ANC_OFF => AncMode::Off,
            ANC_AMBIENT => AncMode::Ambient,
            _ => AncMode::On,
        };
        Ok(Anc { mode, level: d[2] })
    }

    fn set_anc(&self, s: &mut Session, v: Anc) -> Result<()> {
        let mode = match v.mode {
            AncMode::Off => ANC_OFF,
            AncMode::On => ANC_ON,
            AncMode::Ambient => ANC_AMBIENT,
        };
        write(s, cmd::ANC_SET, &[PROFILE, mode, v.level])
    }

    /// Synapse caps the level at 100. With the status enum (1 charging, 4
    /// fast charging), a failed status read only loses the charging
    /// mark.
    fn battery(&self, s: &mut Session, charge: ChargeEnc) -> Result<Battery> {
        let opt = Options {
            dev_type: Some(DEV_BATTERY_TID),
            ..Options::default()
        };
        let d = p40::query_with(s, cmd::BATTERY_GET, &[], 2, opt)?;
        let level = if channel(s).is_headset() {
            d[1]
        } else {
            d[0].min(d[1])
        };
        let status = |s: &mut Session| read(s, cmd::CHARGING_GET, &[0], 2).map(|d| d[1]);
        let charging = match charge {
            ChargeEnc::Bool => status(s)? != 0,
            ChargeEnc::Enum => matches!(status(s).unwrap_or(0), 1 | 4),
        };
        Ok(Battery {
            percent: level.min(100),
            charging,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::*;
    use super::{decode_band, encode_band};
    use crate::cap::testing::FAST;
    use crate::cap::{power, Readings};
    use crate::catalog::*;
    use crate::io::fake::{Answer, FakeHid};
    use crate::proto::p25::Status;
    use crate::proto::p40::{self, Channel, Packet};
    use crate::session::Via;
    use crate::{Error, Session};

    /// A catalog entry with the test timing.
    fn fast(info: &'static DeviceInfo) -> &'static DeviceInfo {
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
        Box::leak(Box::new(DeviceInfo {
            transport: TransportSpec::Hid {
                iface,
                channel: HidChannel::P40 {
                    io,
                    report_id,
                    dev_type,
                    tid,
                    timing: FAST,
                },
                aux,
            },
            ..*info
        }))
    }

    /// What the fake device answers.
    #[derive(Default)]
    struct Script {
        /// `(class, id, argument prefix, data)`: the longest prefix of a
        /// request's arguments that matches picks the data.
        answers: Vec<(u8, u8, Vec<u8>, Vec<u8>)>,
        /// `(class, id, status)`.
        statuses: Vec<(u8, u8, u8)>,
        /// Answers "busy" this many times first.
        busy: u32,
        /// Input reports sent before each answer (notifications).
        before: Vec<Vec<u8>>,
    }

    impl Script {
        fn reply(&mut self, req: &Packet) -> (Status, Vec<u8>) {
            let args = req.data();
            let status = self
                .statuses
                .iter()
                .find(|(c, i, _)| (*c, *i) == (req.class, req.id))
                .map_or(Status::Ok, |&(_, _, st)| Status::from(st));
            let data = self
                .answers
                .iter()
                .filter(|(c, i, p, _)| (*c, *i) == (req.class, req.id) && args.starts_with(p))
                .max_by_key(|(_, _, p, _)| p.len())
                .map(|(_, _, _, d)| d.clone())
                // Writes are acknowledged with their own arguments.
                .unwrap_or_else(|| args.to_vec());
            (status, data)
        }
    }

    /// A fake 64-byte class/id report device: its collection and its script.
    struct Dev {
        hid: FakeHid,
        script: Arc<Mutex<Script>>,
        report_id: u8,
    }

    impl Dev {
        fn answer(&self, class: u8, id: u8, prefix: &[u8], data: &[u8]) {
            let mut s = self.script.lock().unwrap();
            s.answers
                .retain(|(c, i, p, _)| (*c, *i, &p[..]) != (class, id, prefix));
            s.answers.push((class, id, prefix.to_vec(), data.to_vec()));
        }

        fn status(&self, class: u8, id: u8, status: u8) {
            self.script
                .lock()
                .unwrap()
                .statuses
                .push((class, id, status));
        }

        /// The requests sent: `18/85 t61 n=1 01`.
        fn sent_lines(&self) -> Vec<String> {
            self.hid
                .sent()
                .iter()
                .map(|(_, b)| {
                    let p = Packet::decode(self.report_id, b).unwrap();
                    let data: String = p.data().iter().map(|x| format!("{x:02x}")).collect();
                    let mut line =
                        format!("{:02x}/{:02x} t{:02x} n={}", p.class, p.id, p.tid, p.size);
                    if p.remaining != 0 {
                        line.push_str(&format!(" r={}", p.remaining));
                    }
                    if !data.is_empty() {
                        line.push(' ');
                        line.push_str(&data);
                    }
                    line
                })
                .collect()
        }

        fn clear_log(&self) {
            self.hid.clear_log();
        }
    }

    /// A session of catalog entry `pid` over a fake that speaks its
    /// channel, with the transaction ids starting over.
    fn open(pid: u16) -> (Session, Dev) {
        p40::reset_tids();
        let info = fast(by_pid(pid).unwrap());
        let ch = Channel::of(info).unwrap();
        let hid = FakeHid::new();
        let script = Arc::new(Mutex::new(Script::default()));
        let sc = script.clone();
        let rid = ch.report_id;
        let headset = ch.is_headset();
        hid.respond(move |_, b| {
            let Some(req) = Packet::decode(rid, b) else {
                return Vec::new();
            };
            let mut sc = sc.lock().unwrap();
            let mut out: Vec<Vec<u8>> = std::mem::take(&mut sc.before);
            if sc.busy > 0 {
                sc.busy -= 1;
                out.push(req.answer(Status::Busy, &[]).encode(rid).unwrap());
            }
            let (status, data) = sc.reply(&req);
            out.push(req.answer(status, &data).encode(rid).unwrap());
            out.into_iter()
                .map(|r| {
                    if headset {
                        Answer::Input(r)
                    } else {
                        Answer::Feature(r)
                    }
                })
                .collect()
        });
        let s = Session::with_io(info, info.link, Box::new(hid.clone())).unwrap();
        (
            s,
            Dev {
                hid,
                script,
                report_id: rid,
            },
        )
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn bands_carry_the_sign_in_bit_7() {
        for (db, b) in [(0, 0x00), (6, 0x06), (-1, 0x81), (-6, 0x86)] {
            assert_eq!(encode_band(db), b);
            assert_eq!(decode_band(b), db);
        }
    }

    #[test]
    fn settings_follow_the_catalog_bits() {
        let names = |pid| -> Vec<&str> {
            settings(by_pid(pid).unwrap())
                .iter()
                .map(|w| w.name())
                .collect()
        };
        assert_eq!(
            names(0x0a68),
            [
                "EQ bands",
                "sidetone",
                "sidetone level",
                "do not disturb",
                "voice prompts",
                "auto off"
            ]
        );
        assert_eq!(
            names(0x0593),
            ["do not disturb", "voice prompts", "auto off", "ANC"]
        );
        assert_eq!(names(0x05ab), ["EQ preset", "EQ bands", "auto off"]);
        assert_eq!(names(0x059f), ["mic mute"]);
        assert_eq!(names(0x05b9), ["EQ bands", "ANC"]);
        let hh = by_pid(0x0a61).unwrap();
        assert_eq!(auto_off_range(hh), Some(Span::new(1, 60)));
        assert_eq!(anc_range(hh), Some(Span::new(1, 10)));
        assert_eq!(band_range(hh), Some(Span::new(-6, 6)));
        assert_eq!(level_range(hh, Level::Volume), None);
    }

    #[test]
    fn earbuds_in_feature_report_2() {
        let (mut s, dev) = open(0x0a68);
        dev.answer(0x18, 0x84, &[1, 3], &[1, 3, 1]);
        dev.answer(0x18, 0x83, &[1, 3], &[1, 3, 40]);
        dev.answer(0x18, 0x85, &[], &[1, 0]);
        dev.answer(0x18, 0x90, &[], &[1, 0xff, 1]);
        dev.answer(0x07, 0x88, &[], &[1, 1]);
        dev.answer(0x07, 0x83, &[], &[0x01, 0x2c]);
        dev.answer(
            0x18,
            0x81,
            &[],
            &[1, 1, 0, 2, 0x86, 0x81, 0, 0, 0, 0, 6, 0x83],
        );
        assert!(switch(&mut s, Switch::Sidetone).unwrap());
        // Exact bytes: report 2, status 0, tid (3 << 5) | 1, remaining 0,
        // size 2, 18/84, profile 1, sidetone 3, XOR of 2..=60 at 61.
        let out = &dev.hid.sent()[0];
        assert_eq!(out.0, Via::Feature);
        assert_eq!(out.1.len(), 64);
        assert_eq!(hex(&out.1[..11]), "0200610000000218840103");
        assert_eq!(out.1[1 + 61], 0x02 ^ 0x18 ^ 0x84 ^ 0x01 ^ 0x03);
        assert_eq!(out.1[1 + 62], 0);
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 40);
        assert!(!switch(&mut s, Switch::Dnd).unwrap());
        assert!(switch(&mut s, Switch::VoicePrompts).unwrap());
        assert_eq!(
            auto_off(&mut s).unwrap(),
            AutoOff {
                on: true,
                minutes: 5
            }
        );
        assert_eq!(eq_bands(&mut s).unwrap(), [0, 2, -6, -1, 0, 0, 0, 0, 6, -3]);
        assert_eq!(
            dev.sent_lines(),
            [
                "18/84 t61 n=2 0103",
                "18/83 t62 n=2 0103",
                "18/85 t63 n=1 01",
                "18/90 t64 n=2 01ff",
                "07/88 t65 n=1 01",
                "07/83 t66 n=0",
                "18/81 t67 n=2 0101",
            ]
        );
        // Not on these earbuds.
        assert!(matches!(eq_preset(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(anc(&mut s), Err(Error::Unsupported(_))));

        // Writes, each read back.
        dev.clear_log();
        dev.answer(0x18, 0x84, &[1, 3], &[1, 3, 0]);
        set_switch(&mut s, Switch::Sidetone, false).unwrap();
        dev.answer(0x18, 0x83, &[1, 3], &[1, 3, 70]);
        set_level(&mut s, Level::Sidetone, 70).unwrap();
        dev.answer(0x18, 0x85, &[], &[1, 1]);
        set_switch(&mut s, Switch::Dnd, true).unwrap();
        dev.answer(0x18, 0x90, &[], &[1, 0xff, 0]);
        set_switch(&mut s, Switch::VoicePrompts, false).unwrap();
        dev.answer(0x07, 0x83, &[], &[0x02, 0x58]);
        set_auto_off(
            &mut s,
            AutoOff {
                on: true,
                minutes: 10,
            },
        )
        .unwrap();
        let want = [1, -1, 0, 0, 0, 0, 0, 0, -6, 6];
        dev.answer(0x18, 0x81, &[], &[1, 1, 1, 0x81, 0, 0, 0, 0, 0, 0, 0x86, 6]);
        set_eq_bands(&mut s, &want).unwrap();
        assert_eq!(
            dev.sent_lines(),
            [
                "18/04 t68 n=3 010300",
                "18/84 t69 n=2 0103",
                "18/03 t6a n=3 010346",
                "18/83 t6b n=2 0103",
                "18/05 t6c n=2 0101",
                "18/85 t6d n=1 01",
                "18/10 t6e n=3 01ff00",
                "18/90 t6f n=2 01ff",
                "07/08 t70 n=2 0101",
                "07/03 t71 n=2 0258",
                "07/88 t72 n=1 01",
                "07/83 t73 n=0",
                "18/01 t74 n=12 010101810000000000008606",
                "18/81 t75 n=2 0101",
            ]
        );
        // Out of range, before any I/O.
        dev.clear_log();
        assert!(matches!(
            set_eq_bands(&mut s, &[7, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_auto_off(
                &mut s,
                AutoOff {
                    on: true,
                    minutes: 61
                }
            ),
            Err(Error::InvalidArgument(_))
        ));
        assert!(dev.hid.sent().is_empty());
        // A device that keeps another value.
        dev.answer(0x18, 0x85, &[], &[1, 0]);
        assert!(matches!(
            set_switch(&mut s, Switch::Dnd, true),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn earbuds_battery_is_the_lower_one() {
        let (mut s, dev) = open(0x0a68);
        dev.answer(0x07, 0x80, &[], &[80, 65]);
        dev.answer(0x07, 0x84, &[], &[0, 1]);
        let b = power::battery(&mut s).unwrap();
        assert_eq!(b.percent, 65);
        assert!(b.charging);
        // The battery read carries device type 0 in its transaction id,
        // the charging read the entry's 3.
        assert_eq!(dev.sent_lines(), ["07/80 t01 n=0", "07/84 t62 n=2 0000"]);
        // A failed status read only loses the charging mark.
        dev.status(0x07, 0x84, 5);
        dev.answer(0x07, 0x80, &[], &[120, 120]);
        let b = power::battery(&mut s).unwrap();
        assert_eq!(b.percent, 100);
        assert!(!b.charging);
    }

    #[test]
    fn busy_answers_are_waited_for_and_errors_reported() {
        let (mut s, dev) = open(0x0a68);
        dev.answer(0x18, 0x85, &[], &[1, 1]);
        dev.script.lock().unwrap().busy = 2;
        assert!(switch(&mut s, Switch::Dnd).unwrap());
        assert_eq!(dev.hid.sent().len(), 1);
        dev.status(0x18, 0x85, 5);
        match switch(&mut s, Switch::Dnd) {
            Err(Error::Status { cmd, status }) => {
                assert_eq!(cmd.to_string(), "18/85");
                assert_eq!(status, Status::NotSupported);
            }
            r => panic!("{r:?}"),
        }
        // A failed read forgets the setting: the write needs a new one.
        assert!(matches!(
            set_switch(&mut s, Switch::Dnd, true),
            Err(Error::NotRead(_))
        ));
    }

    #[test]
    fn headset_over_output_and_input_reports() {
        let (mut s, dev) = open(0x0593);
        dev.answer(0x18, 0x86, &[], &[1, 1, 4]);
        // A notification comes in first and is not taken for the answer.
        let note = Packet::request(0x60, crate::Command::new(0x18, 0x86, 0), &[])
            .answer(Status::Other(10), &[1, 0, 0])
            .encode(2)
            .unwrap();
        dev.script.lock().unwrap().before.push(note);
        assert_eq!(
            anc(&mut s).unwrap(),
            Anc {
                mode: AncMode::On,
                level: 4
            }
        );
        let (via, out) = &dev.hid.sent()[0];
        assert_eq!(*via, Via::Report);
        // A fixed transaction id, 0x60.
        assert_eq!(hex(&out[..10]), "02006000000001188601");
        assert_eq!(dev.hid.flushes(), 1);

        dev.clear_log();
        dev.answer(0x18, 0x86, &[], &[1, 80, 4]);
        set_anc(
            &mut s,
            Anc {
                mode: AncMode::Ambient,
                level: 4,
            },
        )
        .unwrap();
        dev.answer(0x18, 0x86, &[], &[1, 0, 4]);
        set_anc(
            &mut s,
            Anc {
                mode: AncMode::Off,
                level: 4,
            },
        )
        .unwrap();
        dev.answer(0x18, 0x86, &[], &[1, 1, 10]);
        set_anc(
            &mut s,
            Anc {
                mode: AncMode::On,
                level: 10,
            },
        )
        .unwrap();
        assert!(matches!(
            set_anc(
                &mut s,
                Anc {
                    mode: AncMode::On,
                    level: 11
                }
            ),
            Err(Error::InvalidArgument(_))
        ));
        assert_eq!(
            dev.sent_lines(),
            [
                "18/06 t60 n=3 015004",
                "18/86 t60 n=1 01",
                "18/06 t60 n=3 010004",
                "18/86 t60 n=1 01",
                "18/06 t60 n=3 01010a",
                "18/86 t60 n=1 01",
            ]
        );

        // The battery: [battery id, percent].
        dev.clear_log();
        dev.answer(0x07, 0x80, &[], &[0, 55]);
        dev.answer(0x07, 0x84, &[], &[0, 0]);
        let b = power::battery(&mut s).unwrap();
        assert_eq!((b.percent, b.charging), (55, false));
        assert_eq!(dev.sent_lines(), ["07/80 t60 n=0", "07/84 t60 n=2 0000"]);
    }

    #[test]
    fn mako_keeps_the_preset_with_its_bands() {
        let (mut s, dev) = open(0x05ab);
        dev.answer(0x18, 0x80, &[], &[1, 1, 0, 16]);
        assert_eq!(eq_preset(&mut s).unwrap(), 16);
        assert_eq!(format_preset(eq_presets(s.info()), 16), "custom");
        // Report 7, device type 3.
        let out = &dev.hid.sent()[0].1;
        assert_eq!(hex(&out[..11]), "0700610000000318800101");
        let mut bands = vec![1, 1, 0, 16];
        bands.extend([0, 2, 0x86, 0, 0, 0, 0, 0, 0, 1]);
        dev.answer(0x18, 0x81, &[], &bands);
        assert_eq!(eq_bands(&mut s).unwrap(), [0, 2, -6, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(dev.sent_lines()[1], "18/81 t62 n=3 010100");

        dev.clear_log();
        let want = [3, 0, 0, 0, 0, 0, 0, 0, 0, -3];
        let mut back = vec![1, 1, 0, 16, 3];
        back.extend([0; 8]);
        back.push(0x83);
        dev.answer(0x18, 0x81, &[], &back);
        set_eq_bands(&mut s, &want).unwrap();
        assert_eq!(
            dev.sent_lines(),
            [
                "18/80 t63 n=3 010100",
                "18/01 t64 n=14 r=14 0101001003000000000000000083",
                "18/81 t65 n=3 010100",
            ]
        );
        dev.clear_log();
        dev.answer(0x18, 0x80, &[], &[1, 1, 0, 2]);
        set_eq_preset(&mut s, 2).unwrap();
        assert_eq!(dev.sent_lines()[0], "18/00 t66 n=4 01010002");
        // A preset the entry does not list.
        assert!(matches!(
            set_eq_preset(&mut s, 63),
            Err(Error::InvalidArgument(_))
        ));
        // No do not disturb on a speaker.
        assert!(matches!(
            switch(&mut s, Switch::Dnd),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn sensa_mic_mute_with_device_type_0() {
        let (mut s, dev) = open(0x059f);
        dev.answer(0x18, 0x84, &[1, 2], &[1, 2, 0]);
        assert!(!switch(&mut s, Switch::MicMute).unwrap());
        dev.answer(0x18, 0x84, &[1, 2], &[1, 2, 1]);
        set_switch(&mut s, Switch::MicMute, true).unwrap();
        assert_eq!(
            dev.sent_lines(),
            [
                "18/84 t01 n=2 0102",
                "18/04 t02 n=3 010201",
                "18/84 t03 n=2 0102"
            ]
        );
        // No battery in its entry.
        assert!(matches!(power::battery(&mut s), Err(Error::Unsupported(_))));
    }

    #[test]
    fn read_only_dump_reads_every_setting_and_writes_nothing() {
        let (mut s, dev) = open(0x0a61);
        dev.answer(0x18, 0x81, &[], &[1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        dev.answer(0x18, 0x84, &[1, 3], &[1, 3, 0]);
        dev.answer(0x18, 0x83, &[1, 3], &[1, 3, 50]);
        dev.answer(0x18, 0x85, &[], &[1, 1]);
        dev.answer(0x18, 0x90, &[], &[1, 0xff, 1]);
        dev.answer(0x07, 0x88, &[], &[1, 0]);
        dev.answer(0x07, 0x83, &[], &[0x00, 0x3c]);
        dev.answer(0x18, 0x86, &[], &[1, 80, 3]);
        s.set_read_only(true);
        let mut out = Readings::default();
        let cap = s.has(crate::CapKind::Audio).unwrap();
        dump(&mut s, cap, &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| match &r.value {
                Ok(v) => format!("{}: {v}", r.name),
                Err(e) => format!("{}: ? ({e})", r.name),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "EQ bands: 0 0 0 0 0 0 0 0 0 0",
                "sidetone: off",
                "sidetone level: 50",
                "do not disturb: on",
                "voice prompts: on",
                "auto off: off (1 min)",
                "ANC: ambient",
            ]
        );
        assert!(dev.hid.sent().iter().all(|(_, b)| b[8] & 0x80 != 0));
        assert!(matches!(
            set_switch(&mut s, Switch::Dnd, false),
            Err(Error::ReadOnly(_))
        ));
    }
}
