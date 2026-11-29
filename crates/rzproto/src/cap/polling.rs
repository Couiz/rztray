//! Polling rate, in its three encodings (docs/protocol.md section 3.4);
//! the entry's `Cap::Polling` names the one a device
//! takes:
//!
//! | Encoding     | Set                     | Get                         | Code        |
//! |--------------|-------------------------|-----------------------------|-------------|
//! | Legacy05     | `00/05` n=1 `[code]`    | `00/85` → `[code]`          | 1000 / rate |
//! | Profile0e    | `00/0e` n=2 `[p, code]` | `00/8e [p]` → `[p, code]`   | 1000 / rate |
//! | Hyper40      | `00/40` n=2 `[p, code]` | `00/c0 [p]` → `[p, code]`   | 8000 / rate |
//!
//! The 1000 Hz codes are 1, 2, 3, 4, 5, 8 and 10 (1000 down to 100 Hz);
//! the HyperPolling codes are the powers of two 1..=64 (8000 down to
//! 125 Hz), used by mice, dongles and the 8 kHz keyboards alike.
//!
//! The two per-profile encodings write profile 1 and then the active
//! onboard profile when that is another one ([`write_profiles`]), as
//! Synapse does. Reads come from profile 1.

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, PollingCmd};
use crate::proto::p25::Command;
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const POLLING_SET: Command = Command::new(0x00, 0x40, 2);
    pub const POLLING_GET: Command = Command::new(0x00, 0xc0, 2);
    pub const LEGACY_SET: Command = Command::new(0x00, 0x05, 1);
    pub const LEGACY_GET: Command = Command::new(0x00, 0x85, 1);
    pub const PROFILE_SET: Command = Command::new(0x00, 0x0e, 2);
    pub const PROFILE_GET: Command = Command::new(0x00, 0x8e, 2);
}

/// The profile the rate is read from and written to first.
const PROFILE: u8 = 0x01;

/// `00/05` and `00/0e` codes.
const CODES_1K: [(u8, u16); 7] = [
    (1, 1000),
    (2, 500),
    (3, 333),
    (4, 250),
    (5, 200),
    (8, 125),
    (10, 100),
];

/// `00/40` codes.
const CODES_8K: [(u8, u16); 7] = [
    (0x01, 8000),
    (0x02, 4000),
    (0x04, 2000),
    (0x08, 1000),
    (0x10, 500),
    (0x20, 250),
    (0x40, 125),
];

fn codes(enc: PollingCmd) -> &'static [(u8, u16)] {
    match enc {
        PollingCmd::Legacy05 | PollingCmd::Profile0e => &CODES_1K,
        PollingCmd::Hyper40 => &CODES_8K,
    }
}

/// The code of `hz` in an encoding, if it has one.
pub(crate) fn code_of(enc: PollingCmd, hz: u16) -> Option<u8> {
    codes(enc).iter().find(|&&(_, r)| r == hz).map(|&(c, _)| c)
}

/// The rate of a code in an encoding, if it is one.
pub(crate) fn hz_of(enc: PollingCmd, code: u8) -> Option<u16> {
    codes(enc)
        .iter()
        .find(|&&(c, _)| c == code)
        .map(|&(_, r)| r)
}

// ---- encodings (no capability check) --------------------------------------------

/// The rate in Hz, from `00/c0`: 8000 / code. The legacy `Device` reads
/// it this way.
pub(crate) fn rate_c0(s: &mut Session) -> Result<u16> {
    let code = s.query(cmd::POLLING_GET, &[PROFILE], 2)?[1];
    if code == 0 {
        return Err(Error::Unexpected {
            cmd: cmd::POLLING_GET,
            data: vec![PROFILE, code],
        });
    }
    Ok(8000 / code as u16)
}

/// Sets the rate with `00/40` after checking it is one of `rates`.
pub(crate) fn set_rate_40(s: &mut Session, rates: &[u16], hz: u16) -> Result<()> {
    if !rates.contains(&hz) {
        return invalid(format!("polling rate must be one of {rates:?} Hz"));
    }
    s.command(cmd::POLLING_SET, &[PROFILE, (8000 / hz) as u8])
        .map(drop)
}

/// The rate of `profile` (ignored by `00/85`) in encoding `enc`. A code
/// the encoding does not have is an unexpected answer.
pub(crate) fn rate_at(s: &mut Session, enc: PollingCmd, profile: u8) -> Result<u16> {
    let (get, data, code) = match enc {
        PollingCmd::Legacy05 => {
            let d = s.query(cmd::LEGACY_GET, &[], 1)?;
            (cmd::LEGACY_GET, d[..1].to_vec(), d[0])
        }
        PollingCmd::Profile0e | PollingCmd::Hyper40 => {
            let get = if enc == PollingCmd::Hyper40 {
                cmd::POLLING_GET
            } else {
                cmd::PROFILE_GET
            };
            let d = s.query(get, &[profile], 2)?;
            (get, d[..2].to_vec(), d[1])
        }
    };
    hz_of(enc, code).ok_or(Error::Unexpected { cmd: get, data })
}

/// Writes `hz` to `profile` (ignored by `00/05`) in encoding `enc`.
pub(crate) fn set_rate_at(s: &mut Session, enc: PollingCmd, profile: u8, hz: u16) -> Result<()> {
    let Some(code) = code_of(enc, hz) else {
        return invalid(format!("{hz} Hz has no {} code", set_cmd(enc)));
    };
    match enc {
        PollingCmd::Legacy05 => s.command(cmd::LEGACY_SET, &[code]),
        _ => s.command(set_cmd(enc), &[profile, code]),
    }
    .map(drop)
}

fn set_cmd(enc: PollingCmd) -> Command {
    match enc {
        PollingCmd::Legacy05 => cmd::LEGACY_SET,
        PollingCmd::Profile0e => cmd::PROFILE_SET,
        PollingCmd::Hyper40 => cmd::POLLING_SET,
    }
}

/// The onboard profiles a per-profile setting (polling, DPI) is written
/// to: profile 1, then the active profile when the entry has more than
/// one slot and the device names another one in use (Synapse:
/// `n > 0 && n != 1 ? [1, n] : [1]`). The active
/// profile is read with `05/84` only on such entries; a failed read
/// leaves profile 1 alone.
pub(crate) fn write_profiles(s: &mut Session) -> Vec<u8> {
    let slots = match s.has(CapKind::Profiles) {
        Some(&Cap::Profiles { slots }) if slots > 1 => slots,
        _ => return vec![PROFILE],
    };
    match super::profiles::active_84(s) {
        Ok(n) if n != PROFILE && (1..=slots).contains(&n) => vec![PROFILE, n],
        _ => vec![PROFILE],
    }
}

// ---- the session API ------------------------------------------------------------

/// Selector: the profile (0 for profile 1, the rate every read shows).
fn key(profile: u8) -> SettingKey {
    if profile == PROFILE {
        SettingKey::of(CapKind::Polling)
    } else {
        SettingKey::new(CapKind::Polling, profile as u32)
    }
}

fn params(s: &Session) -> Result<(PollingCmd, &'static [u16])> {
    let Cap::Polling { cmd, rates } = *s.need(CapKind::Polling)? else {
        unreachable!()
    };
    Ok((cmd, rates))
}

/// The entry's rates, in Hz, ascending.
pub fn supported(s: &Session) -> Result<&'static [u16]> {
    params(s).map(|(_, rates)| rates)
}

/// The rate in Hz (of profile 1 where the device keeps one per profile).
pub fn rate(s: &mut Session) -> Result<u16> {
    let (enc, _) = params(s)?;
    s.reading(key(PROFILE), |s| rate_at(s, enc, PROFILE))
}

/// Sets the rate after checking it is one of the entry's. Per-profile
/// encodings also write the active profile when that is not profile 1;
/// that profile is read first and left alone when it already has `hz`;
/// a failed read of it fails the call after profile 1 was written.
pub fn set_rate(s: &mut Session, hz: u16) -> Result<()> {
    let (enc, rates) = params(s)?;
    if !rates.contains(&hz) {
        return invalid(format!("polling rate must be one of {rates:?} Hz"));
    }
    if code_of(enc, hz).is_none() {
        return invalid(format!("{hz} Hz has no {} code", set_cmd(enc)));
    }
    s.may_write(key(PROFILE))?;
    let profiles = match enc {
        PollingCmd::Legacy05 => vec![PROFILE],
        _ => write_profiles(s),
    };
    for p in profiles {
        let k = key(p);
        if p != PROFILE && s.reading(k, |s| rate_at(s, enc, p))? == hz {
            continue;
        }
        s.may_write(k)?;
        set_rate_at(s, enc, p, hz)?;
        s.kept(k, hz, |s| rate_at(s, enc, p))?;
    }
    Ok(())
}

pub fn dump(s: &mut Session, _cap: &Cap, out: &mut Readings) {
    out.read(s, "polling rate", |s| rate(s).map(|hz| format!("{hz} Hz")));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE, TEST_MOUSE_VERIFIED};
    use crate::catalog::*;

    #[test]
    fn code_tables() {
        for (hz, code) in [
            (1000, 1),
            (500, 2),
            (333, 3),
            (250, 4),
            (200, 5),
            (125, 8),
            (100, 10),
        ] {
            for enc in [PollingCmd::Legacy05, PollingCmd::Profile0e] {
                assert_eq!(code_of(enc, hz), Some(code));
                assert_eq!(hz_of(enc, code), Some(hz));
            }
        }
        for (hz, code) in [
            (8000, 1),
            (4000, 2),
            (2000, 4),
            (1000, 8),
            (500, 0x10),
            (250, 0x20),
            (125, 0x40),
        ] {
            assert_eq!(code_of(PollingCmd::Hyper40, hz), Some(code));
            assert_eq!(hz_of(PollingCmd::Hyper40, code), Some(hz));
        }
        assert_eq!(code_of(PollingCmd::Hyper40, 5000), None);
        assert_eq!(code_of(PollingCmd::Legacy05, 2000), None);
        assert_eq!(hz_of(PollingCmd::Hyper40, 3), None);
        assert_eq!(hz_of(PollingCmd::Profile0e, 0), None);
    }

    #[test]
    fn every_catalog_rate_has_a_code() {
        for d in crate::catalog::all() {
            for c in d.caps {
                if let Cap::Polling { cmd, rates } = *c {
                    for &hz in rates {
                        assert!(code_of(cmd, hz).is_some(), "{:04x}: {hz} Hz", d.pid);
                    }
                }
            }
        }
    }

    #[test]
    fn hyperpolling_codes() {
        let fake = testing::fake();
        fake.answer(0x00, 0xc0, &[1, 2]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(rate(&mut s).unwrap(), 4000);
        assert!(matches!(
            set_rate(&mut s, 500),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_rate(&mut s, 125).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/c0 [new] n=2 0100",
                "00/40 [new] n=2 0140",
                "00/c0 [new] n=2 0100"
            ]
        );
        fake.answer(0x00, 0xc0, &[1, 0]);
        assert!(matches!(rate(&mut s), Err(Error::Unexpected { .. })));
        fake.answer(0x00, 0xc0, &[1, 3]);
        assert!(matches!(rate(&mut s), Err(Error::Unexpected { .. })));
    }

    /// The verified mouse's rate is written to profile 1 only, without a
    /// profile or read-back request: what the legacy `Device` sends.
    #[test]
    fn verified_writes_send_what_they_always_sent() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        set_rate(&mut s, 1000).unwrap();
        set_rate(&mut s, 4000).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["00/40 [new] n=2 0108", "00/40 [new] n=2 0102"]
        );
    }

    static LEGACY: DeviceInfo = DeviceInfo {
        caps: &[Cap::Polling {
            cmd: PollingCmd::Legacy05,
            rates: &[125, 500, 1000],
        }],
        ..TEST_MOUSE
    };

    #[test]
    fn legacy_00_05() {
        let fake = testing::fake();
        let mut s = testing::session(&LEGACY, &fake);
        assert!(matches!(set_rate(&mut s, 500), Err(Error::NotRead(_))));
        fake.answer(0x00, 0x85, &[8]);
        assert_eq!(rate(&mut s).unwrap(), 125);
        assert!(matches!(
            set_rate(&mut s, 250),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_rate(&mut s, 500).unwrap();
        assert_eq!(rate(&mut s).unwrap(), 500);
        assert_eq!(
            fake.sent_lines(),
            [
                "00/85 [new] n=1 00",
                "00/05 [new] n=1 02",
                "00/85 [new] n=1 00",
                "00/85 [new] n=1 00",
            ]
        );
        fake.answer(0x00, 0x85, &[6]);
        assert!(matches!(rate(&mut s), Err(Error::Unexpected { .. })));
    }

    static PER_PROFILE: DeviceInfo = DeviceInfo {
        caps: &[
            Cap::Polling {
                cmd: PollingCmd::Profile0e,
                rates: &[125, 500, 1000],
            },
            Cap::Profiles { slots: 4 },
        ],
        ..TEST_MOUSE
    };

    #[test]
    fn per_profile_00_0e_writes_profile_1_and_the_active_one() {
        // Profile 1 in use: only profile 1.
        let fake = testing::fake();
        fake.answer(0x00, 0x8e, &[1, 1]);
        fake.answer(0x05, 0x84, &[1]);
        let mut s = testing::session(&PER_PROFILE, &fake);
        assert_eq!(rate(&mut s).unwrap(), 1000);
        fake.remember_writes(true);
        set_rate(&mut s, 125).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/8e [new] n=2 0100",
                "05/84 [new] n=1 00",
                "00/0e [new] n=2 0108",
                "00/8e [new] n=2 0100",
            ]
        );

        // Profile 3 in use, and it already has the rate: read, not written.
        fake.clear_log();
        fake.answer(0x05, 0x84, &[3]);
        set_rate(&mut s, 500).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "05/84 [new] n=1 00",
                "00/0e [new] n=2 0102",
                "00/8e [new] n=2 0100",
                "00/8e [new] n=2 0300",
            ]
        );

        // An active profile past the entry's slots is not written.
        fake.clear_log();
        fake.answer(0x05, 0x84, &[9]);
        set_rate(&mut s, 1000).unwrap();
        assert_eq!(fake.sent_lines().len(), 3);
    }

    static PER_PROFILE_VERIFIED: DeviceInfo = DeviceInfo {
        status: Status::Verified,
        ..PER_PROFILE
    };

    #[test]
    fn the_active_profile_is_written_when_it_differs() {
        // Verified: no read-back, so the fake's single answer for 00/8e
        // can stand for profile 2's old rate.
        let fake = testing::fake();
        fake.answer(0x00, 0x8e, &[2, 2]);
        fake.answer(0x05, 0x84, &[2]);
        let mut s = testing::session(&PER_PROFILE_VERIFIED, &fake);
        set_rate(&mut s, 1000).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "05/84 [new] n=1 00",
                "00/0e [new] n=2 0101",
                "00/8e [new] n=2 0200",
                "00/0e [new] n=2 0201",
            ]
        );
        // A failed read of the active profile leaves it alone.
        fake.clear_log();
        fake.status(0x05, 0x84, 5);
        set_rate(&mut s, 500).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["05/84 [new] n=1 00", "00/0e [new] n=2 0102"]
        );
    }

    static KBD_8K: DeviceInfo = DeviceInfo {
        category: Category::Keyboard,
        caps: &[
            Cap::Polling {
                cmd: PollingCmd::Hyper40,
                rates: &[125, 250, 500, 1000, 2000, 4000, 8000],
            },
            Cap::Profiles { slots: 5 },
        ],
        ..TEST_MOUSE
    };

    #[test]
    fn keyboard_hyperpolling_to_8khz() {
        let fake = testing::fake();
        fake.answer(0x00, 0xc0, &[1, 8]);
        fake.answer(0x05, 0x84, &[1]);
        let mut s = testing::session(&KBD_8K, &fake);
        assert_eq!(supported(&s).unwrap().last(), Some(&8000));
        assert_eq!(rate(&mut s).unwrap(), 1000);
        fake.remember_writes(true);
        set_rate(&mut s, 8000).unwrap();
        set_rate(&mut s, 250).unwrap();
        assert_eq!(
            fake.sent_lines()[1..],
            [
                "05/84 [new] n=1 00",
                "00/40 [new] n=2 0101",
                "00/c0 [new] n=2 0100",
                "05/84 [new] n=1 00",
                "00/40 [new] n=2 0120",
                "00/c0 [new] n=2 0100",
            ]
        );
        assert_eq!(rate(&mut s).unwrap(), 250);
    }

    #[test]
    fn no_polling_setting() {
        let mut s = testing::session(&testing::TEST_KBD, &testing::fake());
        assert!(matches!(rate(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(set_rate(&mut s, 1000), Err(Error::Unsupported(_))));
    }
}
