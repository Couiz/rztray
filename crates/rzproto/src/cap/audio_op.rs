//! Audio over the shared audio opcode set ([`crate::proto::audio_op`]):
//! the Macronix headsets (BlackShark V2 Pro 2023, Barracuda Pro and
//! Barracuda, [`crate::proto::mxic`]) and the routed audio output
//! reports (Kraken V4, Kitty V3 Pro, Barracuda X Chroma, BlackShark V2
//! HyperSpeed and V3, [`crate::proto::p40out`]). The Kitty Bluetooth
//! headsets frame the same commands over GATT; they are in
//! `cap::audio::kitty`.
//!
//! The settings, the same on every framing:
//!
//! - sidetone `18`/`98` (0 or 1) and its level `19`/`99`, 0..=15 as the
//!   device has it (Synapse shows it as a percentage);
//! - the EQ preset `13`/`93` and the custom EQ's ten bands `15`/`95`, one
//!   signed byte (two's complement) per band;
//! - auto off `2c`/`ac`: one byte, the time in minutes, 0 when off.
//!   Synapse writes its minutes or 0, so turning it off forgets the time.
//!
//! Battery `21` (percent) and charging `2a` (1 charging) are
//! [`super::super::power`]'s, which comes here through [`battery`].
//!
//! Not here: volume and mic mute, which these headsets leave to Windows
//! (Synapse uses the system mute for every Macronix headset), ANC, do not
//! disturb and voice prompts, which no Macronix entry has. The BlackShark
//! V3 Pro's ANC and the BlackShark V3's voice prompts (routed audio output
//! reports) are not encoded yet: their catalog bits stay unoffered. Their
//! commands are in `proto::audio_op`.
//!
//! Layouts: docs/protocol.md sections 4.2 and 4.3. From Synapse's code, not
//! checked on hardware.

use super::{AutoOff, Bands, Family, Level, Setting, Switch, BANDS};
use crate::cap::power::Battery;
use crate::cap::unsupported;
use crate::catalog::{AudioMask, DeviceInfo, HidChannel, OpFraming, Span, TransportSpec};
use crate::proto::audio_op::{self, band_byte, band_db, cmd, Charging, Framing};
use crate::proto::mxic::Mxic;
use crate::proto::p40out::P40Out;
use crate::session::Session;
use crate::Result;

/// The audio settings over one framing.
struct OpAudio {
    f: &'static dyn Framing,
}

static MXIC: OpAudio = OpAudio { f: &Mxic::Pa };
static MXIC_T1: OpAudio = OpAudio { f: &Mxic::T1 };
static P40_OUT: OpAudio = OpAudio { f: &P40Out };

/// The settings over the framing the entry's transport names, when this
/// build has it.
fn audio(info: &DeviceInfo) -> Option<&'static OpAudio> {
    match info.transport {
        TransportSpec::Hid {
            channel: HidChannel::AudioOp { framing, .. },
            ..
        } => match framing {
            OpFraming::Mxic => Some(&MXIC),
            OpFraming::MxicT1 => Some(&MXIC_T1),
            OpFraming::P40Out => Some(&P40_OUT),
            // No entry uses the plain framing.
            OpFraming::Plain => None,
        },
        // Bluetooth (BleFraming::AudioOp) is `cap::audio::kitty`'s.
        _ => None,
    }
}

/// The framing an entry's transport names, when this build has it.
pub(crate) fn framing(info: &DeviceInfo) -> Option<&'static dyn Framing> {
    audio(info).map(|a| a.f)
}

/// The family's encodings on the entry's framing, when this build has
/// it.
pub(super) fn family(info: &DeviceInfo) -> Option<&'static dyn Family> {
    audio(info).map(|a| a as &'static dyn Family)
}

impl OpAudio {
    fn byte(&self, s: &mut Session, c: audio_op::Cmd) -> Result<u8> {
        audio_op::get_byte(self.f, s, c)
    }

    fn set(&self, s: &mut Session, c: audio_op::Cmd, args: &[u8]) -> Result<()> {
        audio_op::set(self.f, s, c, args)
    }
}

impl Family for OpAudio {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        matches!(
            what,
            Setting::Switch(Switch::Sidetone)
                | Setting::Level(Level::Sidetone)
                | Setting::EqPreset
                | Setting::EqBands
                | Setting::AutoOff
        ) && what.in_mask(ops)
    }

    /// The device's own steps.
    fn level_range(&self, _what: Level) -> Span<u8> {
        Span::new(0, 15)
    }

    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Sidetone => self.byte(s, cmd::SIDETONE_LEVEL_GET),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Sidetone => self.set(s, cmd::SIDETONE_LEVEL_SET, &[v]),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn switch(&self, s: &mut Session, what: Switch) -> Result<bool> {
        match what {
            Switch::Sidetone => Ok(self.byte(s, cmd::SIDETONE_GET)? != 0),
            _ => unsupported(Setting::Switch(what)),
        }
    }

    fn set_switch(&self, s: &mut Session, what: Switch, on: bool) -> Result<()> {
        match what {
            Switch::Sidetone => self.set(s, cmd::SIDETONE_SET, &[on as u8]),
            _ => unsupported(Setting::Switch(what)),
        }
    }

    fn eq_preset(&self, s: &mut Session) -> Result<u8> {
        self.byte(s, cmd::EQ_PRESET_GET)
    }

    fn set_eq_preset(&self, s: &mut Session, id: u8) -> Result<()> {
        self.set(s, cmd::EQ_PRESET_SET, &[id])
    }

    fn eq_bands(&self, s: &mut Session) -> Result<Bands> {
        let d = audio_op::get(self.f, s, cmd::EQ_BANDS_GET)?;
        Ok(std::array::from_fn(|i| band_db(d[i])))
    }

    fn set_eq_bands(&self, s: &mut Session, b: &Bands) -> Result<()> {
        let args: [u8; BANDS] = b.map(band_byte);
        self.set(s, cmd::EQ_BANDS_SET, &args)
    }

    fn auto_off(&self, s: &mut Session) -> Result<AutoOff> {
        let m = self.byte(s, cmd::AUTO_OFF_GET)?;
        Ok(AutoOff {
            on: m > 0,
            minutes: m.into(),
        })
    }

    fn set_auto_off(&self, s: &mut Session, v: AutoOff) -> Result<()> {
        // The range (at most 60) keeps the minutes in the byte.
        let m = if v.on { v.minutes.min(255) as u8 } else { 0 };
        self.set(s, cmd::AUTO_OFF_SET, &[m])
    }
}

/// Battery level (`21`, percent) and charging (`2a`, 1 while charging).
/// Both reads must succeed. For [`super::super::power::battery`].
pub(crate) fn battery(s: &mut Session) -> Result<Battery> {
    let Some(f) = framing(s.info()) else {
        return unsupported(format!("the battery of {}", s.info().name));
    };
    let percent = audio_op::get_byte(f, s, cmd::BATTERY_GET)?.min(100);
    let charging = Charging::from_code(audio_op::get_byte(f, s, cmd::CHARGING_GET)?);
    Ok(Battery {
        percent,
        charging: charging == Charging::Yes,
    })
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::cap::testing::FAST;
    use crate::cap::{power, Readings};
    use crate::catalog::*;
    use crate::proto::mxic::fake::Headset;
    use crate::proto::mxic::Mxic;
    use crate::{Error, Session};

    /// A catalog entry with no waiting.
    fn fast(info: &'static DeviceInfo) -> &'static DeviceInfo {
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
        Box::leak(Box::new(DeviceInfo {
            transport: TransportSpec::Hid {
                iface,
                channel: HidChannel::AudioOp {
                    framing,
                    route,
                    tid,
                    timing: FAST,
                },
                aux,
            },
            ..*info
        }))
    }

    /// A session of catalog entry `pid` on a fake headset of its variant.
    fn open(pid: u16) -> (Session, Headset) {
        let info = fast(by_pid(pid).unwrap());
        let v = match info.transport {
            TransportSpec::Hid {
                channel:
                    HidChannel::AudioOp {
                        framing: OpFraming::MxicT1,
                        ..
                    },
                ..
            } => Mxic::T1,
            _ => Mxic::Pa,
        };
        let hs = Headset::new(v);
        let s = Session::with_io(info, info.link, Box::new(hs.hid())).unwrap();
        (s, hs)
    }

    /// The commands without the remote-mode ones before each.
    fn commands(hs: &Headset) -> Vec<String> {
        hs.commands().into_iter().filter(|c| c != "e1 01").collect()
    }

    #[test]
    fn settings_follow_the_catalog_bits() {
        // BlackShark V2 Pro (2023): sidetone, EQ presets and bands.
        let bs = by_pid(0x0555).unwrap();
        assert_eq!(
            settings(bs),
            [
                Setting::EqPreset,
                Setting::EqBands,
                Setting::Switch(Switch::Sidetone),
                Setting::Level(Level::Sidetone),
            ]
        );
        assert_eq!(level_range(bs, Level::Sidetone), Some(Span::new(0, 15)));
        assert_eq!(band_range(bs), Some(Span::new(-6, 6)));
        // Barracuda Pro (T1 and PA) and Barracuda: sidetone only.
        for pid in [0x0539, 0x053a, 0x053b, 0x053c, 0x0583, 0x0584] {
            let info = by_pid(pid).unwrap();
            assert_eq!(
                settings(info),
                [
                    Setting::Switch(Switch::Sidetone),
                    Setting::Level(Level::Sidetone)
                ],
                "{pid:04x}"
            );
        }
        // The routed audio output framing and Bluetooth have their own
        // tests, in `proto::p40out` and `proto::kitty`.
    }

    #[test]
    fn sidetone_and_its_level() {
        let (mut s, hs) = open(0x0555);
        hs.value(0x18, &[0]);
        hs.value(0x19, &[7]);
        // Untested: no write before a read.
        assert!(matches!(
            set_switch(&mut s, Switch::Sidetone, true),
            Err(Error::NotRead(_))
        ));
        assert!(hs.commands().is_empty());
        assert!(!switch(&mut s, Switch::Sidetone).unwrap());
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 7);
        assert_eq!(hs.commands(), ["e1 01", "18 00 00", "e1 01", "19 00 00"]);

        set_switch(&mut s, Switch::Sidetone, true).unwrap();
        set_level(&mut s, Level::Sidetone, 12).unwrap();
        // Each write is read back.
        assert_eq!(
            commands(&hs),
            ["98 00 01 01", "18 00 00", "99 00 01 0c", "19 00 00"]
        );
        assert!(switch(&mut s, Switch::Sidetone).unwrap());
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 16),
            Err(Error::InvalidArgument(_))
        ));
        // Exact frame of the level write: report 2, "PA", type 08, n 4.
        let out = hs
            .hid()
            .frames()
            .into_iter()
            .filter(|f| f.bytes[7] == 0x08 && f.bytes[10] == 0x99)
            .map(|f| f.bytes)
            .next()
            .unwrap();
        assert_eq!(
            out[..14],
            [0x02, 0x80, 0x09, 0, 0, b'P', b'A', 0x08, 0, 0x04, 0x99, 0, 1, 12]
        );
    }

    #[test]
    fn a_reply_cut_by_its_length_is_no_value() {
        use crate::io::fake::{Answer, FakeHid};
        use crate::proto::mxic::fake::reply;
        use crate::session::Via;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        // The sidetone read answers "on" until `cut`; then its sub-frame
        // declares 4 bytes of data but the report's length holds only the
        // reply's header, the value byte being padding. Writes are
        // answered and ignored.
        let cut = Arc::new(AtomicBool::new(false));
        let hid = FakeHid::new();
        let c = cut.clone();
        hid.respond(move |via, buf| {
            if via != Via::Report {
                return Vec::new();
            }
            let mut ok = vec![0u8; 64];
            ok[0] = 2;
            ok[1] = b'O';
            let mut out = vec![Answer::GetInput(ok)];
            match buf[10] {
                0x18 if c.load(Ordering::SeqCst) => {
                    let mut r = vec![2, 0x0d, b'P', b'I', 8, 0, 0, 0, 0, 0, 4, 0, 0x18, 1, 1];
                    r.resize(64, 0);
                    out.push(Answer::Input(r));
                }
                0x18 => out.push(Answer::Input(reply(Mxic::Pa, &[0x18, 1, 1, 1]))),
                0x98 => out.push(Answer::Input(reply(Mxic::Pa, &[0x98, 1, 1, 0]))),
                _ => {}
            }
            out
        });
        let info = fast(by_pid(0x0555).unwrap());
        let mut s = Session::with_io(info, info.link, Box::new(hid.clone())).unwrap();

        // The cut read is an error, not "off", and allows no write.
        cut.store(true, Ordering::SeqCst);
        assert!(switch(&mut s, Switch::Sidetone).is_err());
        assert!(matches!(
            set_switch(&mut s, Switch::Sidetone, false),
            Err(Error::NotRead(_))
        ));
        // After a whole read, the write of "off" the device ignored is
        // not verified by a cut read-back.
        cut.store(false, Ordering::SeqCst);
        assert!(switch(&mut s, Switch::Sidetone).unwrap());
        cut.store(true, Ordering::SeqCst);
        assert!(set_switch(&mut s, Switch::Sidetone, false).is_err());
    }

    #[test]
    fn a_write_without_an_answer_fails() {
        let (mut s, hs) = open(0x0555);
        hs.value(0x13, &[0]);
        assert_eq!(eq_preset(&mut s).unwrap(), 0);
        // The device answers the write but keeps its old value.
        hs.silence(0x93);
        assert!(matches!(
            set_eq_preset(&mut s, 8),
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut
        ));
        // A preset the entry does not list goes nowhere.
        assert!(matches!(
            set_eq_preset(&mut s, 3),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn eq_presets_and_bands() {
        let (mut s, hs) = open(0x0555);
        hs.value(0x13, &[7]);
        hs.value(0x15, &[0, 1, 2, 0xff, 0xfa, 6, 0, 0, 0, 3]);
        assert_eq!(eq_preset(&mut s).unwrap(), 7);
        assert_eq!(show(&mut s, Setting::EqPreset).unwrap(), "game");
        assert_eq!(eq_bands(&mut s).unwrap(), [0, 1, 2, -1, -6, 6, 0, 0, 0, 3]);
        hs.commands();

        set_eq_preset(&mut s, 0xfb).unwrap();
        assert_eq!(show(&mut s, Setting::EqPreset).unwrap(), "cs-go");
        set_eq_bands(&mut s, &[-6, -5, 0, 0, 0, 0, 0, 0, 5, 6]).unwrap();
        assert_eq!(
            commands(&hs),
            [
                "93 00 01 fb",
                "13 00 00",
                "13 00 00",
                "95 00 0a fa fb 00 00 00 00 00 00 05 06",
                "15 00 00"
            ]
        );
        assert!(matches!(
            set_eq_bands(&mut s, &[7, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Err(Error::InvalidArgument(_))
        ));
    }

    /// Auto off: no Macronix entry has it; a test entry does.
    #[test]
    fn auto_off_is_minutes_or_0() {
        static ENTRY: DeviceInfo = DeviceInfo {
            pid: 0xfff8,
            name: "Test Macronix Headset",
            product: 0xfff8,
            category: Category::Headset,
            link: Link::Dongle,
            status: Status::FromSynapse,
            provenance: Provenance::Family,
            transport: TransportSpec::Hid {
                iface: Some(3),
                channel: HidChannel::AudioOp {
                    framing: OpFraming::Mxic,
                    route: None,
                    tid: None,
                    timing: FAST,
                },
                aux: None,
            },
            caps: &[Cap::Audio {
                ops: AudioMask::AUTO_OFF,
                eq_presets: &[],
            }],
            lock: None,
        };
        let hs = Headset::new(Mxic::Pa);
        let mut s = Session::with_io(&ENTRY, Link::Dongle, Box::new(hs.hid())).unwrap();
        assert_eq!(settings(&ENTRY), [Setting::AutoOff]);
        hs.value(0x2c, &[20]);
        assert_eq!(
            auto_off(&mut s).unwrap(),
            AutoOff {
                on: true,
                minutes: 20
            }
        );
        set_auto_off(
            &mut s,
            AutoOff {
                on: false,
                minutes: 20,
            },
        )
        .unwrap();
        assert_eq!(auto_off(&mut s).unwrap().to_string(), "off (0 min)");
        set_auto_off(
            &mut s,
            AutoOff {
                on: true,
                minutes: 45,
            },
        )
        .unwrap();
        assert_eq!(
            commands(&hs),
            [
                "2c 00 00",
                "ac 00 01 00",
                "2c 00 00",
                "2c 00 00",
                "ac 00 01 2d",
                "2c 00 00"
            ]
        );
    }

    #[test]
    fn battery_and_charging() {
        let (mut s, hs) = open(0x0555);
        hs.value(0x21, &[64]);
        hs.value(0x2a, &[1]);
        assert_eq!(
            power::battery(&mut s).unwrap(),
            power::Battery {
                percent: 64,
                charging: true
            }
        );
        assert_eq!(commands(&hs), ["21 00 00", "2a 00 00"]);
        hs.value(0x2a, &[2]);
        assert!(!power::battery(&mut s).unwrap().charging);
        // T1 on the first Barracuda Pro dongle: no status gets.
        let (mut s, hs) = open(0x053a);
        hs.value(0x21, &[100]);
        hs.value(0x2a, &[0]);
        assert_eq!(power::battery(&mut s).unwrap().percent, 100);
        assert!(hs.hid().frames().iter().all(|f| f.bytes[0] == 1));
    }

    #[test]
    fn dump_needs_remote_mode_which_read_only_refuses() {
        let (mut s, hs) = open(0x0555);
        hs.value(0x21, &[80]);
        hs.value(0x2a, &[0]);
        hs.value(0x13, &[255]);
        hs.value(0x15, &[0; 10]);
        hs.value(0x18, &[1]);
        hs.value(0x19, &[15]);
        // Read-only: every read needs remote mode, a write, so none goes
        // out and each says why.
        s.set_read_only(true);
        let mut out = Readings::default();
        for cap in s.info().caps {
            crate::cap::dump(&mut s, cap, &mut out);
        }
        assert_eq!(out.items.len(), 5);
        assert!(out
            .items
            .iter()
            .all(|r| matches!(r.value, Err(crate::Error::ReadOnly(_)))));
        assert!(hs.commands().is_empty());
        // A session that may write reads everything.
        s.set_read_only(false);
        let mut out = Readings::default();
        for cap in s.info().caps {
            crate::cap::dump(&mut s, cap, &mut out);
        }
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
                "battery: 80 %",
                "EQ preset: custom",
                "EQ bands: 0 0 0 0 0 0 0 0 0 0",
                "sidetone: on",
                "sidetone level: 15",
            ]
        );
        // Remote mode and reads only, each reading with its frames.
        assert!(hs
            .commands()
            .iter()
            .all(|c| c == "e1 01" || c.ends_with("00 00")));
        assert!(out.items.iter().all(|r| !r.frames.is_empty()));
    }
}
