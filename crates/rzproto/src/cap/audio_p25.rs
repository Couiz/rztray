//! Audio over the 90-byte report, standard and short frames: two command sets.
//!
//! - Class 08, the speaker and mic DSP class of the 90-byte report speakers
//!   and mics (Nommo Chroma and Pro, Leviathan V2, Nommo V2, Clio,
//!   Seiren V3): master volume `08/86`/`08/06` `[profile, volume]` and
//!   the EQ preset `08/82`/`08/02` `[profile, preset]`, on profile 0.
//!   Auto off on the Clio: auto sleep `07/88`/`07/08`
//!   `[profile, on, 0]` and the time `07/83`/`07/03`, big-endian
//!   seconds.
//! - Class 18 on the 90-byte report headsets (BlackShark V3 X, Barracuda V2
//!   X, Kraken Kitty V3), which reuse the 64-byte class/id report audio
//!   numbers: sidetone `18/84`/`18/04` and its level `18/83`/`18/03`
//!   (`[profile, 3 = sidetone, value]`), do not disturb `18/85`/`18/05`
//!   `[profile, on]`, the EQ preset `18/80`/`18/00` `[profile, 1, 0,
//!   preset]` (group 1, "standard") and its bands `18/81`/`18/01`
//!   `[profile, 1, 10 bands]`, the mic-mute voice prompt `18/90`/`18/10`
//!   `[1, 0, on]`, and auto off as silence detection `07/88`/`07/08`
//!   `[profile, on]` with its time `07/83`/`07/03`. Profile 0, as
//!   Synapse sends.
//!
//! The frame decides the set: the class-18 headsets are the ones with
//! report 7 and a 64-byte buffer (63 after the report id); every other
//! audio entry on the 90-byte report uses class 08. The frames themselves
//! (report id, length, checksum range) are the session's.
//!
//! Not here: class 08's custom EQ, bass, mute, sources and the Seiren V3
//! mic DSP (no catalog entry asks for them yet), and the mic state of
//! the class-18 headsets, which Synapse mutes through Windows.
//!
//! Layouts: docs/protocol.md section 3.19.

use super::{AutoOff, Bands, Family, Level, Setting, Switch, BANDS};
use crate::cap::unsupported;
use crate::catalog::{AudioMask, P25Frame, Span};
use crate::proto::p25::{Command, Status};
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;

    // Class 08.
    /// `[profile]` -> `[profile, preset]`.
    pub const EQ_PRESET_GET: Command = Command::new(0x08, 0x82, 2);
    pub const EQ_PRESET_SET: Command = Command::new(0x08, 0x02, 2);
    /// `[profile]` -> `[profile, volume]`.
    pub const VOLUME_GET: Command = Command::new(0x08, 0x86, 2);
    pub const VOLUME_SET: Command = Command::new(0x08, 0x06, 2);

    // Class 07, auto off.
    /// The Clio: `[profile]` -> `[profile, on, status]`.
    pub const AUTO_SLEEP_GET: Command = Command::new(0x07, 0x88, 3);
    pub const AUTO_SLEEP_SET: Command = Command::new(0x07, 0x08, 3);
    /// The class-18 headsets: `[profile]` -> `[profile, on]`.
    pub const SILENCE_GET: Command = Command::new(0x07, 0x88, 2);
    pub const SILENCE_SET: Command = Command::new(0x07, 0x08, 2);
    /// Big-endian seconds.
    pub const OFF_TIME_GET: Command = Command::new(0x07, 0x83, 2);
    pub const OFF_TIME_SET: Command = Command::new(0x07, 0x03, 2);

    // Class 18.
    /// `[profile, 1]` -> `[profile, 1, group, preset]`.
    pub const EQ18_PRESET_GET: Command = Command::new(0x18, 0x80, 2);
    /// `[profile, 1, 0, preset]`.
    pub const EQ18_PRESET_SET: Command = Command::new(0x18, 0x00, 4);
    /// `[profile, 1]` -> `[profile, 1, 10 bands]`.
    pub const EQ18_BANDS_GET: Command = Command::new(0x18, 0x81, 2);
    pub const EQ18_BANDS_SET: Command = Command::new(0x18, 0x01, 12);
    /// `[profile, 3]` -> `[profile, 3, level]`.
    pub const SIDETONE_LEVEL_GET: Command = Command::new(0x18, 0x83, 3);
    pub const SIDETONE_LEVEL_SET: Command = Command::new(0x18, 0x03, 3);
    /// `[profile, 3]` -> `[profile, 3, on]`.
    pub const SIDETONE_GET: Command = Command::new(0x18, 0x84, 3);
    pub const SIDETONE_SET: Command = Command::new(0x18, 0x04, 3);
    /// `[profile]` -> `[profile, on]`.
    pub const DND_GET: Command = Command::new(0x18, 0x85, 2);
    pub const DND_SET: Command = Command::new(0x18, 0x05, 2);
    /// `[1, prompt]` -> `[1, prompt, on]`.
    pub const PROMPT_GET: Command = Command::new(0x18, 0x90, 2);
    pub const PROMPT_SET: Command = Command::new(0x18, 0x10, 3);
}

/// The profile byte of every command Synapse sends to these devices
/// (but the voice prompt's).
const PROFILE: u8 = 0;
/// The sidetone's device type in the class-18 commands (1 is the
/// speaker, 2 the mic).
const DEV_SIDETONE: u8 = 3;
/// The EQ preset group of the class-18 headsets (the hardware EQ's
/// "standard" group).
const EQ_GROUP: u8 = 1;
/// The voice prompt commands' profile byte, and the mic-mute prompt,
/// the one prompt Synapse configures.
const PROMPT_PROFILE: u8 = 1;
const PROMPT_MIC_MUTE: u8 = 0;

/// The command set of an entry's frame (see the module documentation).
pub(super) fn family(frame: &P25Frame) -> &'static dyn Family {
    if frame.report_id == 7 && frame.len == 63 {
        &Class18
    } else {
        &Class08
    }
}

/// Sends a read and returns the first `len` bytes of the answer's
/// arguments, failing on any status but OK and on an answer whose size
/// byte declares fewer than `len` bytes (its padding is no value).
///
/// This holds for class 18 too, although some of its answers are longer
/// than their requests (`18/80` asks with 2 bytes and answers with 4):
/// Synapse's code for the class-18 headsets takes an answer's data as
/// the bytes its size byte declares and reads the preset at data index
/// 3, so a device that works with Synapse declares the whole answer.
fn read(s: &mut Session, cmd: Command, args: &[u8], len: usize) -> Result<Vec<u8>> {
    let r = s.exchange(cmd, args)?;
    if r.status != Status::Ok {
        return Err(Error::Status {
            cmd,
            status: r.status,
        });
    }
    let n = (r.size as usize).min(r.args.len());
    if n < len {
        return Err(Error::Unexpected {
            cmd,
            data: r.args[..n].to_vec(),
        });
    }
    Ok(r.args[..len].to_vec())
}

fn write(s: &mut Session, cmd: Command, args: &[u8]) -> Result<()> {
    s.command(cmd, args).map(drop)
}

/// A band in dB as the class-18 commands carry it: `0x80 | dB` below 0.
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

/// The auto-off time, read as seconds and shown in whole minutes.
fn off_time(s: &mut Session) -> Result<u16> {
    let d = read(s, cmd::OFF_TIME_GET, &[0, 0], 2)?;
    Ok(u16::from_be_bytes([d[0], d[1]]) / 60)
}

fn set_off_time(s: &mut Session, minutes: u16) -> Result<()> {
    let secs = minutes.saturating_mul(60).to_be_bytes();
    write(s, cmd::OFF_TIME_SET, &secs)
}

// ---- class 08 ---------------------------------------------------------------------

/// Speakers and mics.
struct Class08;

impl Family for Class08 {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        matches!(
            what,
            Setting::Level(Level::Volume) | Setting::EqPreset | Setting::AutoOff
        ) && what.in_mask(ops)
    }

    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Volume => Ok(read(s, cmd::VOLUME_GET, &[PROFILE], 2)?[1]),
            Level::Sidetone => unsupported(Setting::Level(what)),
        }
    }

    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Volume => write(s, cmd::VOLUME_SET, &[PROFILE, v]),
            Level::Sidetone => unsupported(Setting::Level(what)),
        }
    }

    fn eq_preset(&self, s: &mut Session) -> Result<u8> {
        Ok(read(s, cmd::EQ_PRESET_GET, &[PROFILE], 2)?[1])
    }

    fn set_eq_preset(&self, s: &mut Session, id: u8) -> Result<()> {
        write(s, cmd::EQ_PRESET_SET, &[PROFILE, id])
    }

    /// Synapse writes 15..60 minutes only.
    fn auto_off_range(&self) -> Span<u16> {
        Span::new(15, 60)
    }

    fn auto_off(&self, s: &mut Session) -> Result<AutoOff> {
        let on = read(s, cmd::AUTO_SLEEP_GET, &[PROFILE], 2)?[1] != 0;
        Ok(AutoOff {
            on,
            minutes: off_time(s)?,
        })
    }

    fn set_auto_off(&self, s: &mut Session, v: AutoOff) -> Result<()> {
        write(s, cmd::AUTO_SLEEP_SET, &[PROFILE, v.on as u8, 0])?;
        if v.on {
            set_off_time(s, v.minutes)?;
        }
        Ok(())
    }
}

// ---- class 18 ---------------------------------------------------------------------

/// The class-18 headsets (BlackShark V3 X, Barracuda V2 X, Kraken Kitty
/// V3).
struct Class18;

impl Family for Class18 {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        match what {
            // Not encoded here (see the module documentation).
            Setting::Level(Level::Volume) | Setting::Switch(Switch::MicMute) | Setting::Anc => {
                false
            }
            // The class has the commands; no catalog bit names it.
            Setting::Switch(Switch::Dnd) => true,
            _ => what.in_mask(ops),
        }
    }

    /// Synapse checks no range; one minute to an hour.
    fn auto_off_range(&self) -> Span<u16> {
        Span::new(1, 60)
    }

    /// Synapse reads the level from byte 1 of the answer, where the
    /// The 64-byte class/id report command this one mirrors has the device type; byte 2
    /// holds the level there and in the request, so that is what is read
    /// (to confirm on hardware).
    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Sidetone => {
                Ok(read(s, cmd::SIDETONE_LEVEL_GET, &[PROFILE, DEV_SIDETONE, 0], 3)?[2])
            }
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Sidetone => write(s, cmd::SIDETONE_LEVEL_SET, &[PROFILE, DEV_SIDETONE, v]),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn switch(&self, s: &mut Session, what: Switch) -> Result<bool> {
        let b = match what {
            Switch::Sidetone => read(s, cmd::SIDETONE_GET, &[PROFILE, DEV_SIDETONE, 0], 3)?[2],
            Switch::Dnd => read(s, cmd::DND_GET, &[PROFILE], 2)?[1],
            Switch::VoicePrompts => {
                read(s, cmd::PROMPT_GET, &[PROMPT_PROFILE, PROMPT_MIC_MUTE], 3)?[2]
            }
            Switch::MicMute => return unsupported(Setting::Switch(what)),
        };
        Ok(b != 0)
    }

    fn set_switch(&self, s: &mut Session, what: Switch, on: bool) -> Result<()> {
        let on = on as u8;
        match what {
            Switch::Sidetone => write(s, cmd::SIDETONE_SET, &[PROFILE, DEV_SIDETONE, on]),
            Switch::Dnd => write(s, cmd::DND_SET, &[PROFILE, on]),
            Switch::VoicePrompts => {
                write(s, cmd::PROMPT_SET, &[PROMPT_PROFILE, PROMPT_MIC_MUTE, on])
            }
            Switch::MicMute => unsupported(Setting::Switch(what)),
        }
    }

    fn eq_preset(&self, s: &mut Session) -> Result<u8> {
        Ok(read(s, cmd::EQ18_PRESET_GET, &[PROFILE, EQ_GROUP], 4)?[3])
    }

    fn set_eq_preset(&self, s: &mut Session, id: u8) -> Result<()> {
        write(s, cmd::EQ18_PRESET_SET, &[PROFILE, EQ_GROUP, 0, id])
    }

    fn eq_bands(&self, s: &mut Session) -> Result<Bands> {
        let d = read(s, cmd::EQ18_BANDS_GET, &[PROFILE, EQ_GROUP], 2 + BANDS)?;
        Ok(std::array::from_fn(|i| decode_band(d[2 + i])))
    }

    fn set_eq_bands(&self, s: &mut Session, b: &Bands) -> Result<()> {
        let mut args = vec![PROFILE, EQ_GROUP];
        args.extend(b.iter().map(|&x| encode_band(x)));
        write(s, cmd::EQ18_BANDS_SET, &args)
    }

    fn auto_off(&self, s: &mut Session) -> Result<AutoOff> {
        let on = read(s, cmd::SILENCE_GET, &[PROFILE], 2)?[1] != 0;
        Ok(AutoOff {
            on,
            minutes: off_time(s)?,
        })
    }

    /// Synapse's order: the switch, then the time when it is on.
    fn set_auto_off(&self, s: &mut Session, v: AutoOff) -> Result<()> {
        write(s, cmd::SILENCE_SET, &[PROFILE, v.on as u8])?;
        if v.on {
            set_off_time(s, v.minutes)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{decode_band, encode_band};
    use crate::cap::testing::FAST;
    use crate::cap::{power, Readings};
    use crate::catalog::*;
    use crate::io::fake::FakeDevice;
    use crate::{Error, Session};

    /// A catalog entry with the test timing.
    fn fast(info: &'static DeviceInfo) -> &'static DeviceInfo {
        let TransportSpec::Hid {
            iface,
            channel: HidChannel::P25 { frame, tid, .. },
            aux,
        } = info.transport
        else {
            panic!("{} does not talk the 90-byte report", info.name)
        };
        Box::leak(Box::new(DeviceInfo {
            transport: TransportSpec::Hid {
                iface,
                channel: HidChannel::P25 {
                    frame,
                    tid,
                    timing: FAST,
                },
                aux,
            },
            ..*info
        }))
    }

    /// A session of catalog entry `pid` over a fake that speaks its
    /// frame.
    fn open(pid: u16) -> (Session, FakeDevice) {
        let info = fast(by_pid(pid).unwrap());
        let (frame, _, _) = info.p25().unwrap();
        let fake = FakeDevice::new(frame);
        fake.set_link(info.link);
        let s = Session::with_io(info, info.link, Box::new(fake.clone())).unwrap();
        (s, fake)
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn bands_carry_the_sign_in_bit_7() {
        for (db, b) in [(0, 0x00), (3, 0x03), (6, 0x06), (-1, 0x81), (-6, 0x86)] {
            assert_eq!(encode_band(db), b);
            assert_eq!(decode_band(b), db);
        }
        assert_eq!(decode_band(0x80), 0);
    }

    #[test]
    fn nommo_volume_in_the_standard_frame() {
        let (mut s, fake) = open(0x0517);
        fake.answer(0x08, 0x86, &[0, 40]);
        assert_eq!(level(&mut s, Level::Volume).unwrap(), 40);
        // Exact bytes: report 0, rolling tid 0, size 2, class 08, id 86,
        // profile 0, CRC 2..88 at 88.
        let out = &fake.frames()[0].bytes;
        assert_eq!(out.len(), 91);
        assert_eq!(hex(&out[..11]), "0000000000000208860000");
        assert_eq!(out[89], 0x02 ^ 0x08 ^ 0x86);

        fake.clear_log();
        fake.remember_writes(true);
        set_level(&mut s, Level::Volume, 55).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["08/06 [new] n=2 0037", "08/86 [new] n=2 0000"]
        );
        assert_eq!(level(&mut s, Level::Volume).unwrap(), 55);
        // Out of range, and settings the entry does not have.
        assert!(matches!(
            set_level(&mut s, Level::Volume, 101),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            switch(&mut s, Switch::Dnd),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(eq_preset(&mut s), Err(Error::Unsupported(_))));
    }

    #[test]
    fn an_answer_declaring_less_than_its_value_is_no_read() {
        // 08/86 declaring only the profile: no volume, so no read, and
        // no write allowed.
        let (mut s, fake) = open(0x0517);
        fake.answer_exact(0x08, 0x86, &[0]);
        assert!(matches!(
            level(&mut s, Level::Volume),
            Err(Error::Unexpected { .. })
        ));
        assert!(matches!(
            set_level(&mut s, Level::Volume, 0),
            Err(Error::NotRead(_))
        ));
        // After a real read, the same cut answer does not verify a write
        // of 0 the device ignored.
        fake.answer(0x08, 0x86, &[0, 40]);
        assert_eq!(level(&mut s, Level::Volume).unwrap(), 40);
        fake.answer_exact(0x08, 0x86, &[0]);
        assert!(set_level(&mut s, Level::Volume, 0).is_err());
        // Class 18: an EQ preset answer that declares 2 bytes.
        let (mut s, fake) = open(0x057c);
        fake.answer_exact(0x18, 0x80, &[0, 1]);
        assert!(matches!(eq_preset(&mut s), Err(Error::Unexpected { .. })));
    }

    #[test]
    fn leviathan_volume_in_report_8_with_a_short_frame() {
        let (mut s, fake) = open(0x0532);
        fake.answer(0x08, 0x86, &[0, 0x30]);
        // Writes need a read first on untested devices.
        assert!(matches!(
            set_level(&mut s, Level::Volume, 20),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        assert_eq!(level(&mut s, Level::Volume).unwrap(), 0x30);
        // Report 8, 64 bytes after it, CRC 2..62 at 62.
        let out = &fake.frames()[0].bytes;
        assert_eq!(out.len(), 65);
        assert_eq!(hex(&out[..11]), "0800000000000208860000");
        assert_eq!(out[1 + 62], 0x02 ^ 0x08 ^ 0x86);
    }

    #[test]
    fn nommo_v2_uses_report_7_with_the_standard_length() {
        let (mut s, fake) = open(0x055a);
        fake.answer(0x08, 0x86, &[0, 70]);
        assert_eq!(level(&mut s, Level::Volume).unwrap(), 70);
        let out = &fake.frames()[0].bytes;
        assert_eq!(out.len(), 91);
        assert_eq!(hex(&out[..9]), "070000000000020886");
        assert_eq!(out[1 + 88], 0x02 ^ 0x08 ^ 0x86);
    }

    #[test]
    fn clio_auto_off_and_battery() {
        let (mut s, fake) = open(0x0570);
        fake.answer(0x07, 0x88, &[0, 1, 0]);
        fake.answer(0x07, 0x83, &[0x03, 0x84]);
        fake.answer(0x07, 0x80, &[0, 0xff]);
        fake.answer(0x07, 0x84, &[0, 1]);
        assert_eq!(
            auto_off(&mut s).unwrap(),
            AutoOff {
                on: true,
                minutes: 15
            }
        );
        // Report 7, 64 bytes, CRC 0..62 at 62 (it covers the status and
        // the transaction id).
        let out = &fake.frames()[0].bytes;
        assert_eq!(out.len(), 65);
        assert_eq!(hex(&out[..9]), "070000000000030788");
        assert_eq!(out[1 + 62], 0x03 ^ 0x07 ^ 0x88);
        // The second request has the next rolling transaction id, which
        // the CRC covers.
        let out = &fake.frames()[2].bytes;
        assert_eq!(hex(&out[..9]), "070001000000020783");
        assert_eq!(out[1 + 62], 0x01 ^ 0x02 ^ 0x07 ^ 0x83);

        assert_eq!(power::battery(&mut s).unwrap().percent, 100);

        fake.clear_log();
        let on = AutoOff {
            on: true,
            minutes: 30,
        };
        assert!(matches!(
            set_auto_off(
                &mut s,
                AutoOff {
                    on: true,
                    minutes: 10
                }
            ),
            Err(Error::InvalidArgument(_))
        ));
        fake.answer(0x07, 0x88, &[0, 1, 0]);
        fake.answer(0x07, 0x83, &[0x07, 0x08]);
        set_auto_off(&mut s, on).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "07/08 [new] n=3 000100",
                "07/03 [new] n=2 0708",
                "07/88 [new] n=3 000000",
                "07/83 [new] n=2 0000"
            ]
        );
        // Off: only the switch goes out, the time stays.
        fake.clear_log();
        fake.answer(0x07, 0x88, &[0, 0, 0]);
        set_auto_off(
            &mut s,
            AutoOff {
                on: false,
                minutes: 99,
            },
        )
        .unwrap();
        assert_eq!(fake.sent_lines()[0], "07/08 [new] n=3 000000");
        assert_eq!(fake.sent().len(), 3);
    }

    #[test]
    fn class_18_headset() {
        let (mut s, fake) = open(0x057c);
        fake.answer(0x18, 0x84, &[0, 3, 1]);
        fake.answer(0x18, 0x83, &[0, 3, 40]);
        fake.answer(0x18, 0x85, &[0, 0]);
        fake.answer_exact(0x18, 0x80, &[0, 1, 1, 2]);
        fake.answer_exact(0x18, 0x90, &[1, 0, 1]);
        fake.answer(0x07, 0x88, &[0, 1]);
        fake.answer(0x07, 0x83, &[0x04, 0xb0]);
        assert!(switch(&mut s, Switch::Sidetone).unwrap());
        // Report 7, 63 bytes after it, CRC 2..61 at 61.
        let out = &fake.frames()[0].bytes;
        assert_eq!(out.len(), 64);
        assert_eq!(hex(&out[..11]), "0700000000000318840003");
        assert_eq!(out[1 + 61], 0x03 ^ 0x18 ^ 0x84 ^ 0x03);
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 40);
        assert!(!switch(&mut s, Switch::Dnd).unwrap());
        assert_eq!(eq_preset(&mut s).unwrap(), 2);
        assert!(switch(&mut s, Switch::VoicePrompts).unwrap());
        assert_eq!(
            auto_off(&mut s).unwrap(),
            AutoOff {
                on: true,
                minutes: 20
            }
        );
        assert_eq!(
            fake.sent_lines(),
            [
                "18/84 [new] n=3 000300",
                "18/83 [new] n=3 000300",
                "18/85 [new] n=2 0000",
                "18/80 [new] n=2 0001",
                "18/90 [new] n=2 0100",
                "07/88 [new] n=2 0000",
                "07/83 [new] n=2 0000",
            ]
        );
        // No volume: Synapse sets it through Windows.
        assert!(matches!(
            level(&mut s, Level::Volume),
            Err(Error::Unsupported(_))
        ));

        // Writes, each read back.
        fake.clear_log();
        fake.answer(0x18, 0x84, &[0, 3, 0]);
        set_switch(&mut s, Switch::Sidetone, false).unwrap();
        fake.answer(0x18, 0x83, &[0, 3, 70]);
        set_level(&mut s, Level::Sidetone, 70).unwrap();
        fake.answer(0x18, 0x85, &[0, 1]);
        set_switch(&mut s, Switch::Dnd, true).unwrap();
        fake.answer_exact(0x18, 0x80, &[0, 1, 0, 3]);
        set_eq_preset(&mut s, 3).unwrap();
        fake.answer_exact(0x18, 0x90, &[1, 0, 0]);
        set_switch(&mut s, Switch::VoicePrompts, false).unwrap();
        fake.answer(0x07, 0x88, &[0, 1]);
        fake.answer(0x07, 0x83, &[0x0e, 0x10]);
        set_auto_off(
            &mut s,
            AutoOff {
                on: true,
                minutes: 60,
            },
        )
        .unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "18/04 [new] n=3 000300",
                "18/84 [new] n=3 000300",
                "18/03 [new] n=3 000346",
                "18/83 [new] n=3 000300",
                "18/05 [new] n=2 0001",
                "18/85 [new] n=2 0000",
                "18/00 [new] n=4 00010003",
                "18/80 [new] n=2 0001",
                "18/10 [new] n=3 010000",
                "18/90 [new] n=2 0100",
                "07/08 [new] n=2 0001",
                "07/03 [new] n=2 0e10",
                "07/88 [new] n=2 0000",
                "07/83 [new] n=2 0000",
            ]
        );
        // A preset the entry does not list.
        assert!(matches!(
            set_eq_preset(&mut s, 31),
            Err(Error::InvalidArgument(_))
        ));
        // A device that keeps another value.
        fake.answer(0x18, 0x85, &[0, 0]);
        assert!(matches!(
            set_switch(&mut s, Switch::Dnd, true),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn class_18_bands() {
        let (mut s, fake) = open(0x05b6);
        fake.answer_exact(
            0x18,
            0x81,
            &[0, 1, 0x00, 0x02, 0x86, 0x81, 0, 0, 0, 0, 0x06, 0x83],
        );
        assert_eq!(eq_bands(&mut s).unwrap(), [0, 2, -6, -1, 0, 0, 0, 0, 6, -3]);
        fake.clear_log();
        let want = [1, -1, 0, 0, 0, 0, 0, 0, -6, 6];
        assert!(matches!(
            set_eq_bands(&mut s, &[7, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Err(Error::InvalidArgument(_))
        ));
        fake.answer_exact(
            0x18,
            0x81,
            &[0, 1, 0x01, 0x81, 0, 0, 0, 0, 0, 0, 0x86, 0x06],
        );
        set_eq_bands(&mut s, &want).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "18/01 [new] n=12 000101810000000000008606",
                "18/81 [new] n=2 0001",
            ]
        );
        // Kitty V3: custom (31) is one of its presets.
        fake.answer_exact(0x18, 0x80, &[0, 1, 0, 31]);
        assert_eq!(eq_preset(&mut s).unwrap(), 31);
        fake.clear_log();
        set_eq_preset(&mut s, 31).unwrap();
        assert_eq!(fake.sent_lines()[0], "18/00 [new] n=4 0001001f");
    }

    #[test]
    fn dump_reads_every_setting_and_writes_nothing() {
        let (mut s, fake) = open(0x057c);
        fake.answer(0x18, 0x84, &[0, 3, 1]);
        fake.answer(0x18, 0x83, &[0, 3, 25]);
        fake.answer(0x18, 0x85, &[0, 1]);
        fake.answer_exact(0x18, 0x80, &[0, 1, 1, 1]);
        fake.answer_exact(0x18, 0x90, &[1, 0, 0]);
        fake.answer(0x07, 0x88, &[0, 0]);
        fake.answer(0x07, 0x83, &[0x03, 0x84]);
        fake.status(0x18, 0x85, 5);
        s.set_read_only(true);
        let mut out = Readings::default();
        let info = s.info();
        let cap = info
            .caps
            .iter()
            .find(|c| c.kind() == crate::CapKind::Audio)
            .unwrap();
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
                "EQ preset: game",
                "sidetone: on",
                "sidetone level: 25",
                "do not disturb: ? (18/85: not supported)",
                "voice prompts: off",
                "auto off: off (15 min)",
            ]
        );
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        assert_eq!(out.items[0].frames.len(), 2);
    }
}
