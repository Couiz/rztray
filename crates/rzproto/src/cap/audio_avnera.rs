//! Audio over the Avnera feature report 0xFF (Nari, Nari Ultimate, Nari
//! Essential, BlackShark V2 Pro 2020), and these headsets' battery.
//!
//! Synapse (with a variant for the BlackShark V2 Pro 2020) reads and writes device registers through the
//! framing in [`crate::proto::avnera`]. What the device keeps:
//!
//! - Sidetone level: read `FD 04 00 F1 05 81 60 B4 01` (answer header
//!   `FE 00 04 1F 05 81 60 B4`, one signed byte), written with
//!   `FF 04 0E F1 05 01 04 00` and the byte. The byte goes from -64 to
//!   -20 (-18 on the BlackShark V2 Pro 2020); Synapse shows it as a
//!   percentage. Here the level is the byte above its minimum, 0..=44
//!   (0..=46), so a written level reads back the same; a percentage does
//!   not survive the round trip. There is no sidetone switch.
//! - Auto off ("silence detection"): read `FD 04 12 F1 02 41` (header
//!   `FE 12 04 1F 05 41`), written with `FF 04 12 F1 05 41`; the data is
//!   `[on, seconds lo, seconds hi]`. Synapse writes minutes times 60 and
//!   always writes the time; turning it off here writes the device's own
//!   time back, so only the switch changes.
//! - Battery: read `FD 04 12 F1 02 05` (header `FE 12 04 1F 08 05`): the
//!   level in percent is data byte 5, and data byte 0 is 5 while
//!   charging. [`super::power::battery`] asks for it.
//!
//! Not here: haptics (no capability bit asks for it), the lighting
//! registers (`70`, `71`, `72`), the link status, and the headset and
//! dock firmware and serial reads. EQ and THX go through Razer's DLLs.
//!
//! Layouts: docs/protocol.md section 4.5. From Synapse's code, not
//! checked on hardware.

use super::{AutoOff, Family, Level, Setting};
use crate::cap::power::Battery;
use crate::cap::unsupported;
use crate::catalog::{AudioMask, ChargeEnc, DeviceInfo, Span};
use crate::proto::avnera::{self, Read};
use crate::session::Session;
use crate::Result;

pub(crate) mod cmd {
    use crate::proto::avnera::Read;

    /// `[status, .., .., .., .., percent]`; status 5 is charging.
    pub const BATTERY: Read = Read::new(
        &[0xfd, 0x04, 0x12, 0xf1, 0x02, 0x05],
        &[0xfe, 0x12, 0x04, 0x1f, 0x08, 0x05],
    );
    /// One signed byte.
    pub const SIDETONE: Read = Read::new(
        &[0xfd, 0x04, 0x00, 0xf1, 0x05, 0x81, 0x60, 0xb4, 0x01],
        &[0xfe, 0x00, 0x04, 0x1f, 0x05, 0x81, 0x60, 0xb4],
    );
    pub const SIDETONE_SET: &[u8] = &[0xff, 0x04, 0x0e, 0xf1, 0x05, 0x01, 0x04, 0x00];
    /// `[on, seconds lo, seconds hi]`.
    pub const SILENCE: Read = Read::new(
        &[0xfd, 0x04, 0x12, 0xf1, 0x02, 0x41],
        &[0xfe, 0x12, 0x04, 0x1f, 0x05, 0x41],
    );
    pub const SILENCE_SET: &[u8] = &[0xff, 0x04, 0x12, 0xf1, 0x05, 0x41];
}

/// The battery's charging status.
const CHARGING: u8 = 5;

/// The BlackShark V2 Pro 2020, whose sidetone goes up to -18.
const BLACKSHARK_PIDS: [u16; 1] = [0x0528];

/// The family, with the range of the sidetone byte.
struct Avnera {
    sidetone: Span<i8>,
}

static NARI: Avnera = Avnera {
    sidetone: Span::new(-64, -20),
};

static BLACKSHARK: Avnera = Avnera {
    sidetone: Span::new(-64, -18),
};

/// The family's encodings, for the entry's class.
pub(super) fn family(info: &DeviceInfo) -> Option<&'static dyn Family> {
    Some(if BLACKSHARK_PIDS.contains(&info.pid) {
        &BLACKSHARK
    } else {
        &NARI
    })
}

fn read(s: &mut Session, r: &Read) -> Result<Vec<u8>> {
    avnera::read(&mut s.port(), r)
}

fn write(s: &mut Session, cmd: &[u8], args: &[u8]) -> Result<()> {
    avnera::write(&mut s.port(), cmd, args)
}

/// Auto off as the device keeps it: the switch and the time in seconds.
fn silence(s: &mut Session) -> Result<(bool, u16)> {
    let d = read(s, &cmd::SILENCE)?;
    Ok((d[0] != 0, u16::from_le_bytes([d[1], d[2]])))
}

impl Avnera {
    /// The sidetone level's top: the byte's range above its minimum.
    fn sidetone_top(&self) -> u8 {
        (self.sidetone.max - self.sidetone.min) as u8
    }
}

impl Family for Avnera {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        matches!(what, Setting::Level(Level::Sidetone) | Setting::AutoOff) && what.in_mask(ops)
    }

    fn level_range(&self, what: Level) -> Span<u8> {
        match what {
            Level::Sidetone => Span::new(0, self.sidetone_top()),
            Level::Volume => Span::new(0, 100),
        }
    }

    /// Synapse's default is 15 minutes and it checks no range here; the
    /// range the other families use.
    fn auto_off_range(&self) -> Span<u16> {
        Span::new(15, 60)
    }

    /// A byte outside the range Synapse writes is shown at the nearest
    /// end.
    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Sidetone => {
                let raw = read(s, &cmd::SIDETONE)?[0] as i8;
                let raw = raw.clamp(self.sidetone.min, self.sidetone.max);
                Ok((raw - self.sidetone.min) as u8)
            }
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Sidetone => {
                let raw = self.sidetone.min + v.min(self.sidetone_top()) as i8;
                write(s, cmd::SIDETONE_SET, &[raw as u8])
            }
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn auto_off(&self, s: &mut Session) -> Result<AutoOff> {
        let (on, secs) = silence(s)?;
        Ok(AutoOff {
            on,
            minutes: secs / 60,
        })
    }

    fn set_auto_off(&self, s: &mut Session, v: AutoOff) -> Result<()> {
        let secs = if v.on {
            v.minutes.saturating_mul(60)
        } else {
            silence(s)?.1
        };
        let [lo, hi] = secs.to_le_bytes();
        write(s, cmd::SILENCE_SET, &[v.on as u8, lo, hi])
    }

    fn battery(&self, s: &mut Session, _charge: ChargeEnc) -> Result<Battery> {
        let d = read(s, &cmd::BATTERY)?;
        Ok(Battery {
            percent: d[5].min(100),
            charging: d[0] == CHARGING,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::*;
    use super::cmd;
    use crate::cap::power;
    use crate::cap::{CapKind, Readings};
    use crate::catalog::by_pid;
    use crate::catalog::Span;
    use crate::io::fake::{Answer, FakeHid};
    use crate::proto::avnera::{self, Read, REPORT_ID, REPORT_LEN};
    use crate::session::Via;
    use crate::{Error, Link, Session};

    /// What the fake headset keeps.
    struct Regs {
        battery: [u8; 6],
        sidetone: u8,
        silence: [u8; 3],
    }

    fn answer(read: &Read, data: &[u8]) -> Answer {
        let mut a = vec![REPORT_ID, 0x0a, 0x00];
        a.extend_from_slice(read.reply);
        a.extend_from_slice(data);
        a.resize(REPORT_LEN, 0);
        Answer::Feature(a)
    }

    /// A headset that answers the three reads and keeps what the two
    /// writes set.
    fn headset(regs: Regs) -> (FakeHid, Arc<Mutex<Regs>>) {
        let fake = FakeHid::features_only();
        fake.lens(65, 0);
        let regs = Arc::new(Mutex::new(regs));
        let r = regs.clone();
        fake.respond(move |via, b| {
            assert_eq!(via, Via::Feature);
            assert_eq!(b.len(), 65);
            assert_eq!(b[..3], [0xff, 0x0a, 0x00]);
            let mut r = r.lock().unwrap();
            let req = &b[3..];
            let is = |c: &[u8]| req.starts_with(c) && req[c.len()..].iter().all(|&x| x == 0);
            if is(cmd::BATTERY.cmd) {
                vec![answer(&cmd::BATTERY, &r.battery)]
            } else if is(cmd::SIDETONE.cmd) {
                vec![answer(&cmd::SIDETONE, &[r.sidetone])]
            } else if is(cmd::SILENCE.cmd) {
                vec![answer(&cmd::SILENCE, &r.silence)]
            } else if req.starts_with(cmd::SIDETONE_SET) {
                r.sidetone = req[cmd::SIDETONE_SET.len()];
                vec![]
            } else if req.starts_with(cmd::SILENCE_SET) {
                let n = cmd::SILENCE_SET.len();
                r.silence.copy_from_slice(&req[n..n + 3]);
                vec![]
            } else {
                panic!("unexpected request {req:02x?}")
            }
        });
        (fake, regs)
    }

    fn nari() -> Regs {
        Regs {
            battery: [5, 0, 0, 0, 0, 80],
            sidetone: (-42i8) as u8,
            silence: [1, 0x84, 0x03],
        }
    }

    fn session(pid: u16, fake: &FakeHid) -> Session {
        let info = by_pid(pid).unwrap();
        Session::with_io(info, Link::Dongle, Box::new(fake.clone())).unwrap()
    }

    /// The requests sent, as `cmd + args` without the prefix and padding.
    fn sent(fake: &FakeHid) -> Vec<Vec<u8>> {
        fake.sent()
            .into_iter()
            .map(|(_, b)| {
                let used = b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
                b[3..used].to_vec()
            })
            .collect()
    }

    #[test]
    fn settings_and_ranges() {
        let nari = by_pid(0x051a).unwrap();
        assert_eq!(
            settings(nari),
            [Setting::Level(Level::Sidetone), Setting::AutoOff]
        );
        assert!(!offers(nari, Setting::Switch(Switch::Sidetone)));
        assert_eq!(level_range(nari, Level::Sidetone), Some(Span::new(0, 44)));
        assert_eq!(auto_off_range(nari), Some(Span::new(15, 60)));
        // The Nari and the Nari Essential: the same family.
        for pid in [0x051c, 0x051e] {
            assert_eq!(settings(by_pid(pid).unwrap()).len(), 2);
        }
        // BlackShark V2 Pro 2020 (0x0528): a sidetone range of its own.
        let bs = by_pid(0x0528).unwrap();
        assert_eq!(level_range(bs, Level::Sidetone), Some(Span::new(0, 46)));
    }

    #[test]
    fn battery_over_the_family() {
        let (fake, regs) = headset(nari());
        let mut s = session(0x051a, &fake);
        let b = power::battery(&mut s).unwrap();
        assert_eq!(
            b,
            power::Battery {
                percent: 80,
                charging: true
            }
        );
        assert_eq!(
            fake.sent()[0].1[..9],
            [0xff, 0x0a, 0x00, 0xfd, 0x04, 0x12, 0xf1, 0x02, 0x05]
        );
        regs.lock().unwrap().battery = [1, 0, 0, 0, 0, 37];
        let b = power::battery(&mut s).unwrap();
        assert_eq!((b.percent, b.charging), (37, false));

        // The Nari has no battery in its entry: nothing is sent.
        let (fake, _) = headset(nari());
        let mut s = session(0x051c, &fake);
        assert!(matches!(power::battery(&mut s), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn sidetone_level_is_the_byte_above_its_minimum() {
        let (fake, regs) = headset(nari());
        let mut s = session(0x051a, &fake);
        // Untested: a write before its read is refused before any I/O.
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 30),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());

        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 22);
        fake.clear_log();
        set_level(&mut s, Level::Sidetone, 30).unwrap();
        // -64 + 30 = -34, then the read-back.
        assert_eq!(
            sent(&fake),
            [
                vec![0xff, 0x04, 0x0e, 0xf1, 0x05, 0x01, 0x04, 0x00, 0xde],
                cmd::SIDETONE.cmd.to_vec(),
            ]
        );
        assert_eq!(regs.lock().unwrap().sidetone, 0xde);
        set_level(&mut s, Level::Sidetone, 44).unwrap();
        assert_eq!(regs.lock().unwrap().sidetone, (-20i8) as u8);
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 45),
            Err(Error::InvalidArgument(_))
        ));

        // A byte out of range reads as the nearest end.
        regs.lock().unwrap().sidetone = 0x05;
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 44);
        regs.lock().unwrap().sidetone = (-80i8) as u8;
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 0);

        // Not a setting of this family.
        assert!(matches!(
            switch(&mut s, Switch::Sidetone),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(
            level(&mut s, Level::Volume),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn blackshark_v2_pro_2020_sidetone_goes_to_minus_18() {
        let (fake, regs) = headset(nari());
        let mut s = session(0x0528, &fake);
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 22);
        set_level(&mut s, Level::Sidetone, 46).unwrap();
        assert_eq!(regs.lock().unwrap().sidetone, (-18i8) as u8);
    }

    #[test]
    fn a_setting_the_device_does_not_keep_is_reported() {
        // A headset that ignores the write: the read-back sees the old
        // byte.
        let fake = FakeHid::features_only();
        fake.lens(65, 0);
        fake.respond(|_, b| {
            if b[3..].starts_with(cmd::SIDETONE.cmd) {
                vec![answer(&cmd::SIDETONE, &[(-42i8) as u8])]
            } else {
                vec![]
            }
        });
        let mut s = session(0x051a, &fake);
        level(&mut s, Level::Sidetone).unwrap();
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 10),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn auto_off_in_seconds() {
        let (fake, regs) = headset(nari());
        let mut s = session(0x051a, &fake);
        assert_eq!(
            auto_off(&mut s).unwrap(),
            AutoOff {
                on: true,
                minutes: 15
            }
        );
        fake.clear_log();
        set_auto_off(
            &mut s,
            AutoOff {
                on: true,
                minutes: 30,
            },
        )
        .unwrap();
        // 1800 s, little-endian, then the read-back.
        assert_eq!(
            sent(&fake),
            [
                vec![0xff, 0x04, 0x12, 0xf1, 0x05, 0x41, 0x01, 0x08, 0x07],
                cmd::SILENCE.cmd.to_vec(),
            ]
        );

        // Off keeps the device's time: read it, write it back.
        fake.clear_log();
        set_auto_off(
            &mut s,
            AutoOff {
                on: false,
                minutes: 0,
            },
        )
        .unwrap();
        assert_eq!(
            sent(&fake),
            [
                cmd::SILENCE.cmd.to_vec(),
                vec![0xff, 0x04, 0x12, 0xf1, 0x05, 0x41, 0x00, 0x08, 0x07],
                cmd::SILENCE.cmd.to_vec(),
            ]
        );
        assert_eq!(regs.lock().unwrap().silence, [0, 0x08, 0x07]);
        assert_eq!(auto_off(&mut s).unwrap().to_string(), "off (30 min)");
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
    }

    #[test]
    fn read_only_sessions_read_but_do_not_write() {
        let (fake, _) = headset(nari());
        let mut s = session(0x051a, &fake);
        s.set_read_only(true);
        let mut r = Readings::default();
        let info = s.info();
        let cap = info.caps.iter().find(|c| c.kind() == CapKind::Audio);
        dump(&mut s, cap.unwrap(), &mut r);
        let lines: Vec<String> = r
            .items
            .iter()
            .map(|i| format!("{}: {}", i.name, i.value.as_ref().unwrap()))
            .collect();
        assert_eq!(lines, ["sidetone level: 22", "auto off: on, 15 min"]);
        fake.clear_log();
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 30),
            Err(Error::ReadOnly(_))
        ));
        assert!(fake.sent().is_empty());
        // Every request a read sends is marked as one.
        assert!(avnera::request(cmd::SIDETONE.cmd, &[]).unwrap()[3] == avnera::READ);
    }
}
