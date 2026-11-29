//! Haptics (16/25): the chairs' global haptic intensity.
//!
//! The firmware keeps one setting: haptics on or off, and an intensity
//! level, `16/25 [enabled, level]`, read with `16/a5`. The level is a
//! number, 1 (weakest) up to the entry's highest (6 on every chair), and
//! is sent as it is.
//! The audio-to-haptics stream (`16/0e`) and the per-zone gains are
//! software and not here (docs/devices.md, "Not done, by design").
//!
//! The Soma Pro talks over report id 16 on interface 2; the session's
//! frame comes from its entry, so it needs nothing more here (its LED
//! frames are in [`super::ledframe`]). The Bluetooth links (Head Cushion,
//! Soma Sensa HD's 0x0F6E, Freyja's 0x0F46) talk the 8-byte-header GATT framing, where only
//! the basics are implemented; the Head Cushion's app has no haptic
//! setting at all (lighting only), and the Freyja's app streams its
//! haptics from the host, so neither has this capability.
//!
//! The firmware also has an Interhaptics mode (`16/07`, `16/87`) and an
//! audio-to-haptics profile (`16/24`, `16/a4`), but no Synapse app calls
//! them and their values are not known, so they are left out.
//!
//! Every chair is untested: a write needs a successful read first and is
//! read back afterwards (docs/protocol.md, section 5).
//!
//! Layout: docs/protocol.md section 3.17, checked against the Soma apps. Synapse sends `16/a5` with a size
//! of 0; we send the size of the answer (2), as for every other read.
//! [`SettingKey`] selector: 0.

use std::fmt;

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, Span};
use crate::session::Session;
use crate::Result;

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const INTENSITY_SET: Command = Command::new(0x16, 0x25, 2);
    pub const INTENSITY_GET: Command = Command::new(0x16, 0xa5, 2);
}

const KEY: SettingKey = SettingKey::of(CapKind::Haptics);

/// The entry's [`Cap::Haptics`] parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// The level numbers the chair takes, weakest to strongest.
    pub levels: Span<u8>,
}

impl Params {
    pub fn of(cap: &Cap) -> Option<Params> {
        match *cap {
            Cap::Haptics { levels } => Some(Params { levels }),
            _ => None,
        }
    }

    /// The highest level (6 on every chair).
    pub fn max_level(&self) -> u8 {
        self.levels.max
    }

    /// The lowest level (1).
    pub fn min_level(&self) -> u8 {
        self.levels.min
    }

    /// `on, level 4 of 1..6`.
    pub fn describe(&self, h: Haptics) -> String {
        format!("{h} of {}..{}", self.levels.min, self.levels.max)
    }
}

/// The haptics setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Haptics {
    pub on: bool,
    /// One of [`Params::levels`]; kept while haptics are off.
    pub level: u8,
}

impl fmt::Display for Haptics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}, level {}",
            if self.on { "on" } else { "off" },
            self.level
        )
    }
}

/// `16/a5`: `[enabled, level]`.
fn intensity_a5(s: &mut Session) -> Result<Haptics> {
    let d = s.query(cmd::INTENSITY_GET, &[], 2)?;
    Ok(Haptics {
        on: d[0] != 0,
        level: d[1],
    })
}

pub fn params(s: &Session) -> Result<Params> {
    Ok(Params::of(s.need(CapKind::Haptics)?).expect("a haptics capability"))
}

/// The haptics setting.
pub fn haptics(s: &mut Session) -> Result<Haptics> {
    params(s)?;
    s.reading(KEY, intensity_a5)
}

/// Sets haptics on or off and the level: `16/25 [enabled, level]`, the
/// way Synapse does (it sends the level with "off" too). A level outside
/// the entry's is refused before anything is sent.
pub fn set_haptics(s: &mut Session, h: Haptics) -> Result<()> {
    let p = params(s)?;
    if !p.levels.contains(h.level) {
        return invalid(format!(
            "haptic level must be {}..{}",
            p.min_level(),
            p.max_level()
        ));
    }
    s.may_write(KEY)?;
    s.command(cmd::INTENSITY_SET, &[h.on as u8, h.level])?;
    s.kept(KEY, h, intensity_a5)
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Some(p) = Params::of(cap) else {
        return out.not_implemented(cap);
    };
    out.read(s, "haptics", |s| haptics(s).map(|h| p.describe(h)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::catalog::{by_pid, Link};
    use crate::io::fake::FakeDevice;
    use crate::Error;

    /// The Soma Sensa HD Haptics (report id 0, dongle).
    fn sensa() -> &'static crate::DeviceInfo {
        by_pid(0x0f6d).expect("the Soma Sensa HD Haptics")
    }

    fn fake() -> FakeDevice {
        let f = testing::fake();
        f.answer(0x16, 0xa5, &[1, 4]);
        f
    }

    #[test]
    fn reads_the_level() {
        let fake = fake();
        let mut s = testing::session(sensa(), &fake);
        let p = params(&s).unwrap();
        let h = haptics(&mut s).unwrap();
        assert_eq!(h, Haptics { on: true, level: 4 });
        // The level number only: no strength in percent.
        assert_eq!(p.describe(h), "on, level 4 of 1..6");
        assert_eq!(p.levels, Span::new(1, 6));
        assert_eq!(fake.sent_lines(), ["16/a5 [new] n=2 0000"]);
        assert_eq!(
            p.describe(Haptics {
                on: false,
                level: 9
            }),
            "off, level 9 of 1..6"
        );
    }

    #[test]
    fn writes_after_a_read_within_the_levels() {
        let fake = fake();
        let mut s = testing::session(sensa(), &fake);
        let off = Haptics {
            on: false,
            level: 4,
        };
        assert!(matches!(set_haptics(&mut s, off), Err(Error::NotRead(_))));
        assert!(fake.sent().is_empty());
        haptics(&mut s).unwrap();
        for level in [0, 7] {
            assert!(matches!(
                set_haptics(&mut s, Haptics { on: true, level }),
                Err(Error::InvalidArgument(_))
            ));
        }
        fake.clear_log();
        fake.remember_writes(true);
        set_haptics(&mut s, off).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["16/25 [new] n=2 0004", "16/a5 [new] n=2 0000"]
        );
        // A chair that keeps another level.
        fake.remember_writes(false);
        fake.answer(0x16, 0xa5, &[1, 4]);
        assert!(matches!(
            set_haptics(&mut s, Haptics { on: true, level: 6 }),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn soma_pro_over_report_16() {
        let info = by_pid(0x0f66).expect("the Soma Pro");
        let crate::catalog::TransportSpec::Hid {
            channel: crate::catalog::HidChannel::P25 { frame, .. },
            ..
        } = info.transport
        else {
            panic!("the Soma Pro talks the 90-byte report over HID");
        };
        assert_eq!(frame.report_id, 0x10);
        let fake = FakeDevice::new(frame);
        fake.set_link(Link::Dongle);
        fake.answer(0x16, 0xa5, &[1, 2]);
        let mut s = crate::Session::with_io(info, Link::Dongle, Box::new(fake.clone())).unwrap();
        assert_eq!(haptics(&mut s).unwrap(), Haptics { on: true, level: 2 });
        fake.remember_writes(true);
        set_haptics(&mut s, Haptics { on: true, level: 5 }).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "16/a5 [new] n=2 0000",
                "16/25 [new] n=2 0105",
                "16/a5 [new] n=2 0000"
            ]
        );
        let frames = fake.frames();
        assert!(frames.iter().all(|f| f.bytes[0] == 0x10));
        assert!(frames.iter().all(|f| f.bytes.len() == 91));
    }

    #[test]
    fn no_bluetooth_link_has_haptics_yet() {
        for d in crate::catalog::all() {
            if matches!(d.transport, crate::catalog::TransportSpec::Ble { .. }) {
                assert!(
                    !d.caps.iter().any(|c| Params::of(c).is_some()),
                    "{}",
                    d.name
                );
            }
        }
    }

    #[test]
    fn what_the_entry_lacks_is_refused() {
        let fake = fake();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(haptics(&mut m), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn dump_reads_only() {
        let fake = fake();
        let mut s = testing::session(sensa(), &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        super::dump(
            &mut s,
            sensa()
                .caps
                .iter()
                .find(|c| Params::of(c).is_some())
                .unwrap(),
            &mut out,
        );
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].name, "haptics");
        assert_eq!(out.items[0].value.as_ref().unwrap(), "on, level 4 of 1..6");
    }

    #[test]
    fn every_haptics_entry_has_levels() {
        for d in crate::catalog::all() {
            for c in d.caps {
                if let Some(p) = Params::of(c) {
                    assert!(p.min_level() >= 1, "{}", d.name);
                    assert!(p.min_level() <= p.max_level(), "{}", d.name);
                }
            }
        }
    }
}
