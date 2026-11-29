//! DPI (class 04), in the two forms the entry's `Cap::Dpi` names
//! (docs/protocol.md section 3.3):
//!
//! - `Stages0406`: the stage table. `04/06` n=3+7k `[profile, active
//!   (1-based), k, {stage (0-based), X BE16, Y BE16, 0, 0}...]`; `04/86`
//!   `[profile]` answers the same layout with 1-based stage ids.
//! - `Single0405`: one value. `04/05` n=7 `[profile, X BE16, Y BE16, 0,
//!   0]`; `04/85` `[profile]` answers the same layout. The session API
//!   shows it as a table of one stage, so callers handle both forms
//!   alike.
//!
//! Ranges, step and whether X and Y may differ come from the entry.
//! Writes go to profile 1 and then to the active onboard profile when
//! that is another one ([`write_profiles`]); reads come from profile 1.
//!
//! [`write_profiles`]: super::polling::write_profiles

use std::fmt;

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, DpiCmd};
use crate::proto::p25::Command;
use crate::session::Session;
use crate::Result;

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const DPI_STAGES_SET: Command = Command::new(0x04, 0x06, 0); // size depends on stage count
    pub const DPI_STAGES_GET: Command = Command::new(0x04, 0x86, 80);
    pub const DPI_SET: Command = Command::new(0x04, 0x05, 7);
    pub const DPI_GET: Command = Command::new(0x04, 0x85, 7);
}

/// Variable storage selector used by DPI, rotation and acceleration
/// commands (profile 1).
pub(crate) const STORE: u8 = 0x01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dpi {
    pub x: u16,
    pub y: u16,
}

impl fmt::Display for Dpi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.x == self.y {
            write!(f, "{}", self.x)
        } else {
            write!(f, "{}x{}", self.x, self.y)
        }
    }
}

/// Parses `1600` or `1600x800`.
impl std::str::FromStr for Dpi {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Dpi, String> {
        let num = |v: &str| {
            v.trim()
                .parse::<u16>()
                .map_err(|_| format!("invalid DPI: {s}"))
        };
        match s.split_once(['x', 'X']) {
            Some((x, y)) => Ok(Dpi {
                x: num(x)?,
                y: num(y)?,
            }),
            None => {
                let v = num(s)?;
                Ok(Dpi { x: v, y: v })
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DpiStages {
    /// 1-based index into `stages`.
    pub active: u8,
    pub stages: Vec<Dpi>,
}

impl DpiStages {
    pub fn active_dpi(&self) -> Option<Dpi> {
        self.stages
            .get(self.active.checked_sub(1)? as usize)
            .copied()
    }
}

/// The limits a stage table is checked against.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub min: u16,
    pub max: u16,
    pub stages: usize,
}

// ---- encodings (no capability check) --------------------------------------------

pub(crate) fn stages_86(s: &mut Session) -> Result<DpiStages> {
    stages_86_at(s, STORE)
}

/// The stage table of `profile`.
pub(crate) fn stages_86_at(s: &mut Session, profile: u8) -> Result<DpiStages> {
    let d = s.query(cmd::DPI_STAGES_GET, &[profile], 3)?;
    let (active, count) = (d[1], d[2] as usize);
    let mut stages = Vec::with_capacity(count);
    for chunk in d[3..].as_chunks::<7>().0.iter().take(count) {
        stages.push(Dpi {
            x: u16::from_be_bytes([chunk[1], chunk[2]]),
            y: u16::from_be_bytes([chunk[3], chunk[4]]),
        });
    }
    if stages.len() != count {
        return Err(crate::Error::Unexpected {
            cmd: cmd::DPI_STAGES_GET,
            data: d,
        });
    }
    Ok(DpiStages { active, stages })
}

/// Checks a table against `limits` (the messages the mouse always gave).
pub(crate) fn check(table: &DpiStages, limits: Limits) -> Result<()> {
    let n = table.stages.len();
    if n == 0 || n > limits.stages {
        return invalid(format!("between 1 and {} DPI stages", limits.stages));
    }
    if table.active == 0 || table.active as usize > n {
        return invalid(format!("active stage must be 1..={n}"));
    }
    for s in &table.stages {
        for v in [s.x, s.y] {
            if !(limits.min..=limits.max).contains(&v) {
                return invalid(format!("DPI must be {}..={}", limits.min, limits.max));
            }
        }
    }
    Ok(())
}

/// Writes the stage table after checking it against `limits`.
pub(crate) fn set_stages_06(s: &mut Session, table: &DpiStages, limits: Limits) -> Result<()> {
    set_stages_06_at(s, STORE, table, limits)
}

/// Writes the stage table of `profile` after checking it against
/// `limits`.
pub(crate) fn set_stages_06_at(
    s: &mut Session,
    profile: u8,
    table: &DpiStages,
    limits: Limits,
) -> Result<()> {
    check(table, limits)?;
    let mut args = vec![profile, table.active, table.stages.len() as u8];
    for (i, st) in table.stages.iter().enumerate() {
        // SET uses 0-based stage indices, GET answers with 1-based ones.
        args.push(i as u8);
        args.extend_from_slice(&st.x.to_be_bytes());
        args.extend_from_slice(&st.y.to_be_bytes());
        args.extend_from_slice(&[0, 0]);
    }
    let cmd = Command {
        size: args.len() as u8,
        ..cmd::DPI_STAGES_SET
    };
    s.command(cmd, &args).map(drop)
}

/// The DPI of `profile`, from `04/85`.
pub(crate) fn dpi_85(s: &mut Session, profile: u8) -> Result<Dpi> {
    let d = s.query(cmd::DPI_GET, &[profile], 5)?;
    Ok(Dpi {
        x: u16::from_be_bytes([d[1], d[2]]),
        y: u16::from_be_bytes([d[3], d[4]]),
    })
}

/// Writes the DPI of `profile` with `04/05`. The caller checks the value.
pub(crate) fn set_dpi_05(s: &mut Session, profile: u8, dpi: Dpi) -> Result<()> {
    let [xh, xl] = dpi.x.to_be_bytes();
    let [yh, yl] = dpi.y.to_be_bytes();
    s.command(cmd::DPI_SET, &[profile, xh, xl, yh, yl, 0, 0])
        .map(drop)
}

// ---- the session API ------------------------------------------------------------

/// Selector: the profile (0 for profile 1, the one every read shows).
fn key(profile: u8) -> SettingKey {
    if profile == STORE {
        SettingKey::of(CapKind::Dpi)
    } else {
        SettingKey::new(CapKind::Dpi, profile as u32)
    }
}

struct Params {
    limits: Limits,
    step: u16,
    xy: bool,
    cmd: DpiCmd,
}

fn params(s: &Session) -> Result<Params> {
    let Cap::Dpi {
        min,
        max,
        step,
        xy,
        stages,
        cmd,
    } = *s.need(CapKind::Dpi)?
    else {
        unreachable!()
    };
    let stages = match cmd {
        DpiCmd::Stages0406 => stages as usize,
        DpiCmd::Single0405 => 1,
    };
    Ok(Params {
        limits: Limits { min, max, stages },
        step,
        xy,
        cmd,
    })
}

/// The table of `profile` in the entry's form.
fn table_at(s: &mut Session, cmd: DpiCmd, profile: u8) -> Result<DpiStages> {
    match cmd {
        DpiCmd::Stages0406 => stages_86_at(s, profile),
        DpiCmd::Single0405 => dpi_85(s, profile).map(|d| DpiStages {
            active: 1,
            stages: vec![d],
        }),
    }
}

/// Writes a checked table to `profile` in the entry's form.
fn set_table_at(s: &mut Session, p: &Params, profile: u8, table: &DpiStages) -> Result<()> {
    match p.cmd {
        DpiCmd::Stages0406 => set_stages_06_at(s, profile, table, p.limits),
        DpiCmd::Single0405 => set_dpi_05(s, profile, table.stages[0]),
    }
}

/// Whether the entry keeps a stage table (`04/06`), rather than one DPI
/// value (`04/05`).
pub fn has_stages(s: &Session) -> Result<bool> {
    params(s).map(|p| p.cmd == DpiCmd::Stages0406)
}

/// The stage table of profile 1. On devices that take one DPI value
/// (`04/85`) it is a table of one stage, active.
pub fn stages(s: &mut Session) -> Result<DpiStages> {
    let cmd = params(s)?.cmd;
    s.reading(key(STORE), |s| table_at(s, cmd, STORE))
}

/// The DPI in use: the active stage's, or the single value.
pub fn dpi(s: &mut Session) -> Result<Dpi> {
    let t = stages(s)?;
    t.active_dpi().ok_or_else(|| crate::Error::Unexpected {
        cmd: cmd::DPI_STAGES_GET,
        data: vec![STORE, t.active, t.stages.len() as u8],
    })
}

/// Writes the stage table, checked against the entry's range, step, stage
/// count (one on devices with a single DPI value) and whether X and Y may
/// differ. It goes to profile 1, then to the active profile when that is
/// another one; that profile is read first and left alone when it already
/// holds `table`; a failed read of it fails the call after profile 1 was
/// written.
pub fn set_stages(s: &mut Session, table: &DpiStages) -> Result<()> {
    let p = params(s)?;
    check(table, p.limits)?;
    for st in &table.stages {
        if !p.xy && st.x != st.y {
            return invalid("this device has one DPI for both axes");
        }
        for v in [st.x, st.y] {
            if p.step > 1 && (v - p.limits.min) % p.step != 0 {
                return invalid(format!(
                    "DPI must be a multiple of {} from {}",
                    p.step, p.limits.min
                ));
            }
        }
    }
    s.may_write(key(STORE))?;
    for profile in super::polling::write_profiles(s) {
        let k = key(profile);
        if profile != STORE && s.reading(k, |s| table_at(s, p.cmd, profile))? == *table {
            continue;
        }
        s.may_write(k)?;
        set_table_at(s, &p, profile, table)?;
        s.kept(k, table.clone(), |s| table_at(s, p.cmd, profile))?;
    }
    Ok(())
}

/// Sets one DPI value: on a stage table, replaces the table with a single
/// stage, which is what Synapse does when you set one DPI value.
pub fn set_dpi(s: &mut Session, dpi: Dpi) -> Result<()> {
    set_stages(
        s,
        &DpiStages {
            active: 1,
            stages: vec![dpi],
        },
    )
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    match cap {
        Cap::Dpi {
            cmd: DpiCmd::Single0405,
            ..
        } => out.read(s, "DPI", |s| dpi(s).map(|d| d.to_string())),
        _ => out.read(s, "DPI stages", |s| {
            stages(s).map(|t| {
                let list: Vec<String> = t.stages.iter().map(|d| d.to_string()).collect();
                format!("active {} of [{}]", t.active, list.join(", "))
            })
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_KBD, TEST_MOUSE, TEST_MOUSE_VERIFIED};
    use crate::catalog::{DeviceInfo, PollingCmd, Status};
    use crate::Error;

    #[test]
    fn checks_the_entry_limits() {
        let fake = testing::fake();
        fake.answer(0x04, 0x86, &[1, 1, 1, 1, 0x06, 0x40, 0x06, 0x40, 0, 0]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        let t = stages(&mut s).unwrap();
        assert_eq!(t.active_dpi(), Some(Dpi { x: 1600, y: 1600 }));
        let one = |x, y| DpiStages {
            active: 1,
            stages: vec![Dpi { x, y }],
        };
        // TEST_MOUSE: 100..=30000 in steps of 50, X = Y, three stages.
        for bad in [
            one(1600, 800),
            one(1625, 1625),
            one(50, 50),
            one(30050, 30050),
            DpiStages {
                active: 1,
                stages: vec![Dpi { x: 400, y: 400 }; 4],
            },
        ] {
            assert!(
                matches!(set_stages(&mut s, &bad), Err(Error::InvalidArgument(_))),
                "{bad:?}"
            );
        }
        assert_eq!(fake.sent().len(), 1);
    }

    #[test]
    fn writes_and_reads_back_the_stage_table() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(
            set_dpi(&mut s, Dpi { x: 800, y: 800 }),
            Err(Error::NotRead(_))
        ));
        fake.answer(0x04, 0x86, &[1, 1, 1, 1, 0x06, 0x40, 0x06, 0x40, 0, 0]);
        stages(&mut s).unwrap();
        // The device still answers 1600: not kept.
        assert!(matches!(
            set_dpi(&mut s, Dpi { x: 800, y: 800 }),
            Err(Error::NotKept(_))
        ));
        assert_eq!(
            fake.sent_lines()[1],
            "04/06 [new] n=10 01010100032003200000"
        );
        fake.answer(0x04, 0x86, &[1, 1, 1, 1, 0x03, 0x20, 0x03, 0x20, 0, 0]);
        set_dpi(&mut s, Dpi { x: 800, y: 800 }).unwrap();
        assert_eq!(dpi(&mut s).unwrap(), Dpi { x: 800, y: 800 });
        assert!(has_stages(&s).unwrap());

        let mut k = testing::session(&TEST_KBD, &testing::fake());
        assert!(matches!(stages(&mut k), Err(Error::Unsupported(_))));
    }

    /// The verified mouse's table goes to profile 1 only, without a
    /// profile or read-back request: what the legacy `Device` sends.
    #[test]
    fn verified_writes_send_what_they_always_sent() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        set_dpi(&mut s, Dpi { x: 1600, y: 1600 }).unwrap();
        set_stages(
            &mut s,
            &DpiStages {
                active: 2,
                stages: vec![Dpi { x: 400, y: 400 }, Dpi { x: 800, y: 800 }],
            },
        )
        .unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "04/06 [new] n=10 01010100064006400000",
                "04/06 [new] n=17 0102020001900190000001032003200000",
            ]
        );
    }

    /// A mouse that takes one DPI value, X and Y apart, 200..=6400 by 100.
    static SINGLE: DeviceInfo = DeviceInfo {
        caps: &[Cap::Dpi {
            min: 200,
            max: 6400,
            step: 100,
            xy: true,
            stages: 1,
            cmd: DpiCmd::Single0405,
        }],
        ..TEST_MOUSE
    };

    #[test]
    fn single_value_04_05() {
        let fake = testing::fake();
        let mut s = testing::session(&SINGLE, &fake);
        assert!(!has_stages(&s).unwrap());
        assert!(matches!(
            set_dpi(&mut s, Dpi { x: 800, y: 800 }),
            Err(Error::NotRead(_))
        ));
        fake.answer(0x04, 0x85, &[1, 0x03, 0x20, 0x01, 0x90, 0, 0]);
        assert_eq!(dpi(&mut s).unwrap(), Dpi { x: 800, y: 400 });
        assert_eq!(
            stages(&mut s).unwrap(),
            DpiStages {
                active: 1,
                stages: vec![Dpi { x: 800, y: 400 }]
            }
        );
        for bad in [
            Dpi { x: 100, y: 100 },
            Dpi { x: 6500, y: 6500 },
            Dpi { x: 850, y: 800 },
        ] {
            assert!(
                matches!(set_dpi(&mut s, bad), Err(Error::InvalidArgument(_))),
                "{bad:?}"
            );
        }
        // One stage only.
        assert!(matches!(
            set_stages(
                &mut s,
                &DpiStages {
                    active: 1,
                    stages: vec![Dpi { x: 800, y: 800 }; 2]
                }
            ),
            Err(Error::InvalidArgument(_))
        ));
        fake.clear_log();
        fake.remember_writes(true);
        set_dpi(&mut s, Dpi { x: 1600, y: 6400 }).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "04/05 [new] n=7 01064019000000",
                "04/85 [new] n=7 01000000000000",
            ]
        );
        assert_eq!(dpi(&mut s).unwrap(), Dpi { x: 1600, y: 6400 });
    }

    static SINGLE_XY: DeviceInfo = DeviceInfo {
        caps: &[Cap::Dpi {
            min: 100,
            max: 16000,
            step: 1,
            xy: false,
            stages: 1,
            cmd: DpiCmd::Single0405,
        }],
        ..TEST_MOUSE
    };

    #[test]
    fn single_value_with_one_axis() {
        let fake = testing::fake();
        fake.answer(0x04, 0x85, &[1, 0x03, 0x20, 0x03, 0x20, 0, 0]);
        let mut s = testing::session(&SINGLE_XY, &fake);
        dpi(&mut s).unwrap();
        assert!(matches!(
            set_dpi(&mut s, Dpi { x: 1601, y: 800 }),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_dpi(&mut s, Dpi { x: 1601, y: 1601 }).unwrap();
        assert_eq!(fake.sent_lines()[1], "04/05 [new] n=7 01064106410000");
    }

    /// A mouse with a stage table and four onboard profiles.
    static PROFILES: DeviceInfo = DeviceInfo {
        caps: &[
            Cap::Dpi {
                min: 100,
                max: 30000,
                step: 50,
                xy: true,
                stages: 5,
                cmd: DpiCmd::Stages0406,
            },
            Cap::Polling {
                cmd: PollingCmd::Profile0e,
                rates: &[125, 500, 1000],
            },
            Cap::Profiles { slots: 4 },
        ],
        ..TEST_MOUSE
    };

    static PROFILES_VERIFIED: DeviceInfo = DeviceInfo {
        status: Status::Verified,
        ..PROFILES
    };

    #[test]
    fn writes_profile_1_and_the_active_profile() {
        let table = DpiStages {
            active: 1,
            stages: vec![Dpi { x: 800, y: 800 }],
        };
        // Untested, profile 2 in use and already holding the table: read,
        // not written.
        let fake = testing::fake();
        fake.answer(0x04, 0x86, &[1, 1, 1, 1, 0x06, 0x40, 0x06, 0x40, 0, 0]);
        fake.answer(0x05, 0x84, &[2]);
        let mut s = testing::session(&PROFILES, &fake);
        stages(&mut s).unwrap();
        fake.remember_writes(true);
        set_stages(&mut s, &table).unwrap();
        assert_eq!(
            fake.sent_lines()[1..],
            [
                "05/84 [new] n=1 00",
                "04/06 [new] n=10 01010100032003200000",
                format!("04/86 [new] n=80 01{}", "00".repeat(79)).as_str(),
                format!("04/86 [new] n=80 02{}", "00".repeat(79)).as_str(),
            ]
        );

        // Verified (no read-back), profile 3 in use with another table:
        // written after profile 1.
        let fake = testing::fake();
        fake.answer(0x04, 0x86, &[3, 1, 1, 1, 0x06, 0x40, 0x06, 0x40, 0, 0]);
        fake.answer(0x05, 0x84, &[3]);
        let mut s = testing::session(&PROFILES_VERIFIED, &fake);
        set_stages(&mut s, &table).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "05/84 [new] n=1 00",
                "04/06 [new] n=10 01010100032003200000",
                format!("04/86 [new] n=80 03{}", "00".repeat(79)).as_str(),
                "04/06 [new] n=10 03010100032003200000",
            ]
        );
    }

    #[test]
    fn dumps_name_the_form() {
        let fake = testing::fake();
        fake.answer(0x04, 0x85, &[1, 0x03, 0x20, 0x03, 0x20, 0, 0]);
        let mut s = testing::session(&SINGLE, &fake);
        let mut out = Readings::default();
        dump(&mut s, &SINGLE.caps[0], &mut out);
        assert_eq!(out.items[0].name, "DPI");
        assert_eq!(out.items[0].value.as_deref().unwrap(), "800");

        let fake = testing::fake();
        fake.answer(
            0x04,
            0x86,
            &[
                1, 2, 2, 1, 0x03, 0x20, 0x03, 0x20, 0, 0, 2, 0x06, 0x40, 0x03, 0x20, 0, 0,
            ],
        );
        let mut s = testing::session(&PROFILES, &fake);
        let mut out = Readings::default();
        dump(&mut s, &PROFILES.caps[0], &mut out);
        assert_eq!(out.items[0].name, "DPI stages");
        assert_eq!(
            out.items[0].value.as_deref().unwrap(),
            "active 2 of [800, 1600x800]"
        );
    }
}
