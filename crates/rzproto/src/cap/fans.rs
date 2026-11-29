//! Accessory fans (class 0d variants): the PWM PC fan controller, the
//! laptop cooling pad and the Core X V2.
//!
//! Only what the firmware holds (docs/devices.md, "Not done, by design"):
//!
//! - PWM controller (`FanKind::Pwm`): each channel's preset mode (quiet,
//!   normal, performance) or a fixed duty cycle, `0d/02 [1, fan, mode, 0]`
//!   followed by `0d/0d [1, fan, percent]` in manual mode (mode 4). Read
//!   back with `0d/82` and `0d/8d`; `0d/81` (6 bytes) gives the measured
//!   speed. Synapse's "advanced" mode is a curve it writes from the host
//!   CPU temperature, so it is not here.
//! - Cooling pad (`FanKind::CoolingPad`): one of three fixed slots (mode
//!   bytes 0..2) at a speed within [`PAD_RPM`], or off, `0d/10
//!   [controller, mode, rpm/50]`, read with `0d/90`. Its smart modes
//!   (3..5) are curves Synapse drives from host temperatures with `0d/01`:
//!   read and shown, never set.
//! - Core X V2 (`FanKind::CoreX`): firmware auto, or manual at a fixed
//!   speed, `0d/02 [0, fan, 0 | 1]` (6 bytes) and `0d/01 [0, fan, rpm
//!   u16be]`, read with `0d/82` and `0d/81`. The fixed speed must be
//!   within the range `0d/83` reports. Synapse's manual mode is a curve
//!   it drives from the chassis temperature; we only set a fixed speed.
//!
//! None of these devices has been tested: every write needs a successful
//! read of the fan's setting first and is read back afterwards
//! (docs/protocol.md, section 5).
//!
//! Layouts: docs/protocol.md section 3.17, from the Synapse bundles (the
//! cooling pad's `0d/10` and the Core X's 6-byte commands are in its
//! device classes; the pad's `0d/01` is its smart curve). Selectors of [`SettingKey`]: the fan id (Synapse's thermal id,
//! Fan1..Fan8 = 5..12) of the fan whose setting it is.

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, FanKind, FanPreset, Span};
use crate::proto::p25::Command;
use crate::session::{Session, Unreadable};
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    // PWM controller.
    pub const MODE_SET: Command = Command::new(0x0d, 0x02, 4);
    pub const MODE_GET: Command = Command::new(0x0d, 0x82, 4);
    pub const DUTY_SET: Command = Command::new(0x0d, 0x0d, 3);
    pub const DUTY_GET: Command = Command::new(0x0d, 0x8d, 3);
    /// `[class, fan, target u16be, measured u16be]`.
    pub const PWM_SPEED_GET: Command = Command::new(0x0d, 0x81, 6);
    // Core X V2: its class sends 6 bytes for these.
    pub const X_MODE_SET: Command = Command::new(0x0d, 0x02, 6);
    pub const X_SPEED_SET: Command = Command::new(0x0d, 0x01, 6);
    pub const X_SPEED_GET: Command = Command::new(0x0d, 0x81, 6);
    pub const X_INFO_GET: Command = Command::new(0x0d, 0x83, 12);
    // Cooling pad.
    pub const COOLING_SET: Command = Command::new(0x0d, 0x10, 3);
    pub const COOLING_GET: Command = Command::new(0x0d, 0x90, 3);
}

/// The class byte of the PWM controller's and the cooling pad's commands.
const PWM_CLASS: u8 = 0x01;
/// The class byte of the Core X V2's.
const COREX_CLASS: u8 = 0x00;
/// The PWM controller's manual mode: a fixed duty cycle (`0d/0d`).
const PWM_MANUAL: u8 = 4;
/// The Core X V2's modes.
const COREX_AUTO: u8 = 0;
const COREX_MANUAL: u8 = 1;
/// Synapse waits this long after each `0d/02`.
const SETTLE_MS: u64 = 200;

/// The cooling pad's `0d/10` controller byte: 1 when the app sets a fixed
/// slot, 0 for firmware control (Synapse sends it with "off").
const PAD_APP: u8 = 1;
const PAD_FIRMWARE: u8 = 0;
/// The cooling pad's `0d/10` mode byte for "fan off".
const PAD_OFF: u8 = 6;
/// The cooling pad's fixed slots, by `0d/10` mode byte.
pub const PAD_SLOTS: [&str; 3] = ["low", "medium", "high"];
/// The cooling pad's smart modes, `0d/10` mode bytes 3..5.
const PAD_SMART: [&str; 3] = ["quiet", "balanced", "performance"];
/// The cooling pad's speeds are sent in steps of 50 rpm (one byte,
/// rpm / 50).
pub const PAD_RPM_STEP: u16 = 50;
/// The fixed speeds we let the cooling pad take. This is our own
/// conservative limit, not the firmware's: its real limits are not known.
pub const PAD_RPM: Span<u16> = Span::new(500, 2700);
/// The Core X's fan range from `0d/83` is in hundreds of rpm.
const COREX_RANGE_STEP: u16 = 100;

/// The entry's [`Cap::Fans`] parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub kind: FanKind,
    /// The fan ids (Synapse's thermal ids).
    pub fans: &'static [u8],
    /// The firmware presets: PWM and Core X mode bytes.
    pub presets: &'static [FanPreset],
}

impl Params {
    pub fn of(cap: &Cap) -> Option<Params> {
        match *cap {
            Cap::Fans {
                kind,
                fans,
                presets,
            } => Some(Params {
                kind,
                fans,
                presets,
            }),
            _ => None,
        }
    }

    /// The preset named `word` (any case).
    pub fn find_preset(&self, word: &str) -> Option<FanPreset> {
        let word = word.to_ascii_lowercase();
        self.presets.iter().find(|p| p.name == word).copied()
    }

    /// The fan id of fan number `n` as Synapse numbers them (Fan1 = 5).
    pub fn fan_id(&self, n: u8) -> Option<u8> {
        let id = n.checked_add(4)?;
        (n >= 1 && self.fans.contains(&id)).then_some(id)
    }

    /// The cooling pad's slot called `word` (any case), as its mode byte.
    pub fn pad_slot(&self, word: &str) -> Option<u8> {
        let word = word.to_ascii_lowercase();
        PAD_SLOTS.iter().position(|s| *s == word).map(|i| i as u8)
    }

    /// A setting in words, e.g. `quiet`, `40 %`, `low, 1600 rpm`.
    pub fn describe(&self, v: FanSetting) -> String {
        match v {
            FanSetting::Preset(id) => match self.presets.iter().find(|p| p.id == id) {
                Some(p) => p.name.into(),
                None => format!("mode {id}"),
            },
            FanSetting::Duty(p) => format!("{p} %"),
            FanSetting::Rpm(r) => format!("fixed {r} rpm"),
            FanSetting::Slot { slot, rpm } => match PAD_SLOTS.get(slot as usize) {
                Some(name) => format!("{name}, {rpm} rpm"),
                None => format!("slot {slot}, {rpm} rpm"),
            },
            FanSetting::Off => "off".into(),
            FanSetting::Other(b) => match self.kind {
                FanKind::CoolingPad if (3..=5).contains(&b) => {
                    format!("{} (smart, driven by Synapse)", PAD_SMART[b as usize - 3])
                }
                FanKind::Pwm if b == PWM_MANUAL => "manual".into(),
                _ => format!("mode {b}"),
            },
        }
    }
}

/// The name of fan id `id`: Synapse's Fan1..Fan8 for 5..12.
pub fn fan_name(id: u8) -> String {
    if id >= 5 {
        format!("fan {}", id - 4)
    } else {
        format!("fan id {id}")
    }
}

/// What a fan is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanSetting {
    /// A firmware preset of the entry ([`FanPreset::id`]): the PWM
    /// controller's quiet/normal/performance, the Core X's auto.
    Preset(u8),
    /// A fixed duty cycle, in percent (PWM controller; 0 stops the fan).
    Duty(u8),
    /// A fixed speed, in rpm (Core X manual mode).
    Rpm(u16),
    /// One of the cooling pad's fixed slots ([`PAD_SLOTS`]) at a speed.
    Slot { slot: u8, rpm: u16 },
    /// The cooling pad's fan off.
    Off,
    /// A mode this crate reads but does not set, as read.
    Other(u8),
}

/// A fan's setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanState {
    pub fan: u8,
    pub setting: FanSetting,
}

/// A measured fan speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanSpeed {
    pub fan: u8,
    pub rpm: u16,
}

// ---- encodings ------------------------------------------------------------------

fn unexpected<T>(cmd: Command, data: &[u8]) -> Result<T> {
    Err(Error::Unexpected {
        cmd,
        data: data.to_vec(),
    })
}

fn settle() {
    if !cfg!(test) {
        std::thread::sleep(std::time::Duration::from_millis(SETTLE_MS));
    }
}

fn be16(hi: u8, lo: u8) -> u16 {
    (hi as u16) << 8 | lo as u16
}

/// A PWM channel's setting: `0d/82 [1, fan]` answers `[1, fan, mode,
/// value]`; in manual mode `0d/8d [1, fan]` answers `[1, fan, percent]`.
fn pwm_82(s: &mut Session, p: &Params, fan: u8) -> Result<FanSetting> {
    let d = s.query(cmd::MODE_GET, &[PWM_CLASS, fan], 3)?;
    let mode = d[2];
    if mode == PWM_MANUAL {
        let d = s.query(cmd::DUTY_GET, &[PWM_CLASS, fan], 3)?;
        if d[2] > 100 {
            return unexpected(cmd::DUTY_GET, &d);
        }
        return Ok(FanSetting::Duty(d[2]));
    }
    Ok(if p.presets.iter().any(|q| q.id == mode) {
        FanSetting::Preset(mode)
    } else {
        FanSetting::Other(mode)
    })
}

/// The Core X's speed, from `0d/81 [0, fan]`: `[0, fan, rpm u16be]`.
fn corex_81(s: &mut Session, fan: u8) -> Result<u16> {
    let d = s.query(cmd::X_SPEED_GET, &[COREX_CLASS, fan], 4)?;
    Ok(be16(d[2], d[3]))
}

/// The Core X's mode, from `0d/82 [0, fan]`: `[0, fan, mode, ...]`.
fn corex_mode_82(s: &mut Session, fan: u8) -> Result<u8> {
    let d = s.query(cmd::MODE_GET, &[COREX_CLASS, fan], 3)?;
    Ok(d[2])
}

/// The Core X's setting: its mode, and in manual mode its speed.
fn corex_82(s: &mut Session, fan: u8) -> Result<FanSetting> {
    Ok(match corex_mode_82(s, fan)? {
        COREX_AUTO => FanSetting::Preset(COREX_AUTO),
        COREX_MANUAL => FanSetting::Rpm(corex_81(s, fan)?),
        b => FanSetting::Other(b),
    })
}

/// The cooling pad's setting, from `0d/90`: `[controller, mode, rpm/50]`.
/// Synapse never reads it, so its request byte is a guess (0).
fn pad_90(s: &mut Session) -> Result<FanSetting> {
    let d = s.query(cmd::COOLING_GET, &[0, 0, 0], 3)?;
    Ok(match d[1] {
        slot @ 0..=2 => FanSetting::Slot {
            slot,
            rpm: d[2] as u16 * PAD_RPM_STEP,
        },
        PAD_OFF => FanSetting::Off,
        b => FanSetting::Other(b),
    })
}

fn read_setting(s: &mut Session, p: &Params, fan: u8) -> Result<FanSetting> {
    match p.kind {
        FanKind::Pwm => pwm_82(s, p, fan),
        FanKind::CoreX => corex_82(s, fan),
        FanKind::CoolingPad => pad_90(s),
    }
}

/// The Core X's fan range, from `0d/83 [fan]`: bytes 6 and 10 are the
/// lowest and highest speed in hundreds of rpm (Synapse reads it with the
/// fan's thermal id).
fn corex_83(s: &mut Session, fan: u8) -> Result<Span<u16>> {
    let d = s.query(cmd::X_INFO_GET, &[fan], 11)?;
    let r = Span::new(
        d[6] as u16 * COREX_RANGE_STEP,
        d[10] as u16 * COREX_RANGE_STEP,
    );
    if r.min == 0 || r.max < r.min {
        return unexpected(cmd::X_INFO_GET, &d);
    }
    Ok(r)
}

/// Sends `want` to one fan, without checks.
fn send(s: &mut Session, p: &Params, fan: u8, want: FanSetting) -> Result<()> {
    match (p.kind, want) {
        (FanKind::Pwm, FanSetting::Preset(m)) => {
            s.command(cmd::MODE_SET, &[PWM_CLASS, fan, m, 0])?;
            settle();
        }
        (FanKind::Pwm, FanSetting::Duty(pct)) => {
            s.command(cmd::MODE_SET, &[PWM_CLASS, fan, PWM_MANUAL, 0])?;
            settle();
            s.command(cmd::DUTY_SET, &[PWM_CLASS, fan, pct])?;
        }
        (FanKind::CoreX, FanSetting::Preset(m)) => {
            s.command(cmd::X_MODE_SET, &[COREX_CLASS, fan, m])?;
            settle();
        }
        (FanKind::CoreX, FanSetting::Rpm(rpm)) => {
            s.command(cmd::X_MODE_SET, &[COREX_CLASS, fan, COREX_MANUAL])?;
            settle();
            let [hi, lo] = rpm.to_be_bytes();
            s.command(cmd::X_SPEED_SET, &[COREX_CLASS, fan, hi, lo])?;
        }
        (FanKind::CoolingPad, FanSetting::Slot { slot, rpm }) => {
            let speed = (rpm / PAD_RPM_STEP) as u8;
            s.command(cmd::COOLING_SET, &[PAD_APP, slot, speed])?;
        }
        (FanKind::CoolingPad, FanSetting::Off) => {
            s.command(cmd::COOLING_SET, &[PAD_FIRMWARE, PAD_OFF, 0])?;
        }
        _ => unreachable!("checked by check()"),
    }
    Ok(())
}

// ---- the session API ------------------------------------------------------------

fn key(fan: u8) -> SettingKey {
    SettingKey::new(CapKind::Fans, fan as u32)
}

pub fn params(s: &Session) -> Result<Params> {
    Ok(Params::of(s.need(CapKind::Fans)?).expect("a fans capability"))
}

/// Checks `want` against what the entry's kind of fan takes, before
/// anything is sent. The Core X's fixed speed is checked against its
/// range in [`set_fan`].
pub fn check(p: &Params, want: FanSetting) -> Result<()> {
    let ok = match (p.kind, want) {
        (FanKind::Pwm, FanSetting::Preset(id)) | (FanKind::CoreX, FanSetting::Preset(id)) => {
            p.presets.iter().any(|q| q.id == id)
        }
        (FanKind::Pwm, FanSetting::Duty(pct)) => pct <= 100,
        (FanKind::CoreX, FanSetting::Rpm(rpm)) => rpm > 0,
        (FanKind::CoolingPad, FanSetting::Slot { slot, rpm }) => {
            if (slot as usize) >= PAD_SLOTS.len() {
                false
            } else if !PAD_RPM.contains(rpm) || !rpm.is_multiple_of(PAD_RPM_STEP) {
                return invalid(format!(
                    "fan speed must be {}..{} rpm in steps of {PAD_RPM_STEP}",
                    PAD_RPM.min, PAD_RPM.max
                ));
            } else {
                true
            }
        }
        (FanKind::CoolingPad, FanSetting::Off) => true,
        _ => false,
    };
    if !ok {
        return invalid(format!("{} is not a setting of this fan", p.describe(want)));
    }
    Ok(())
}

/// One fan's setting.
pub fn setting(s: &mut Session, fan: u8) -> Result<FanSetting> {
    let p = params(s)?;
    if !p.fans.contains(&fan) {
        return invalid(format!("{} has no {}", s.info().name, fan_name(fan)));
    }
    s.reading(key(fan), |s| read_setting(s, &p, fan))
}

/// Every fan's setting, in the entry's order.
pub fn settings(s: &mut Session) -> Result<Vec<FanState>> {
    let p = params(s)?;
    p.fans
        .iter()
        .map(|&fan| {
            Ok(FanState {
                fan,
                setting: s.reading(key(fan), |s| read_setting(s, &p, fan))?,
            })
        })
        .collect()
}

/// Sets fan `fan` (a fan id), or every fan of the entry, to `want`.
///
/// The PWM controller takes its presets and a duty cycle; the cooling pad
/// a slot and speed, or off; the Core X auto, or a fixed speed within the
/// range it reports (read first). Every fan's setting must have been read
/// ([`setting`] or [`settings`]); nothing is sent otherwise. Each fan is
/// read back after, except the Core X's fixed speed, which has no read
/// (only its manual mode is checked): [`set_fan_checked`] says so.
///
/// Untested on hardware: the commands are Synapse's, the cooling pad's
/// read and the Core X's thermal id are inferred.
pub fn set_fan(s: &mut Session, fan: Option<u8>, want: FanSetting) -> Result<()> {
    set_fan_checked(s, fan, want).map(drop)
}

/// [`set_fan`], returning what of the write was not read back:
/// [`Unreadable::FanSpeed`] for a fixed speed on the Core X, whose
/// `0d/81` answers a speed that need not be the one written.
pub fn set_fan_checked(
    s: &mut Session,
    fan: Option<u8>,
    want: FanSetting,
) -> Result<Option<Unreadable>> {
    let p = params(s)?;
    check(&p, want)?;
    let fans: Vec<u8> = match fan {
        Some(f) if p.fans.contains(&f) => vec![f],
        Some(f) => return invalid(format!("{} has no {}", s.info().name, fan_name(f))),
        None => p.fans.to_vec(),
    };
    for &f in &fans {
        s.may_write(key(f))?;
    }
    if let (FanKind::CoreX, FanSetting::Rpm(rpm)) = (p.kind, want) {
        for &f in &fans {
            let r = corex_83(s, f)?;
            if !r.contains(rpm) {
                return invalid(format!("fan speed must be {}..{} rpm", r.min, r.max));
            }
        }
    }
    for &f in &fans {
        send(s, &p, f, want)?;
    }
    for &f in &fans {
        match want {
            // The Core X answers its speed in rpm, which need not be the
            // one written to the last rpm: check the mode only.
            FanSetting::Rpm(_) => s.kept(key(f), COREX_MANUAL, |s| corex_mode_82(s, f))?,
            _ => s.kept(key(f), want, |s| read_setting(s, &p, f))?,
        }
    }
    Ok(matches!(want, FanSetting::Rpm(_)).then_some(Unreadable::FanSpeed))
}

/// The measured speed of each fan: `0d/81` on the PWM controller (its
/// second u16) and on the Core X. The cooling pad reports none.
pub fn speeds(s: &mut Session) -> Result<Vec<FanSpeed>> {
    let p = params(s)?;
    match p.kind {
        FanKind::Pwm => p
            .fans
            .iter()
            .map(|&fan| {
                let d = s.query(cmd::PWM_SPEED_GET, &[PWM_CLASS, fan], 6)?;
                Ok(FanSpeed {
                    fan,
                    rpm: be16(d[4], d[5]),
                })
            })
            .collect(),
        FanKind::CoreX => p
            .fans
            .iter()
            .map(|&fan| {
                Ok(FanSpeed {
                    fan,
                    rpm: corex_81(s, fan)?,
                })
            })
            .collect(),
        FanKind::CoolingPad => Err(Error::Unsupported(format!(
            "{} reports no fan speed",
            s.info().name
        ))),
    }
}

/// The fixed speeds the Core X takes (`0d/83`).
pub fn rpm_range(s: &mut Session) -> Result<Span<u16>> {
    let p = params(s)?;
    match (p.kind, p.fans.first()) {
        (FanKind::CoreX, Some(&fan)) => corex_83(s, fan),
        _ => Err(Error::Unsupported(format!(
            "{} has no fixed fan speed range",
            s.info().name
        ))),
    }
}

/// `fan 1 1200 rpm, fan 2 0 rpm`.
pub fn speeds_line(v: &[FanSpeed]) -> String {
    v.iter()
        .map(|f| format!("{} {} rpm", fan_name(f.fan), f.rpm))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Some(p) = Params::of(cap) else {
        return out.not_implemented(cap);
    };
    for &fan in p.fans {
        out.read(s, fan_name(fan), |s| setting(s, fan).map(|v| p.describe(v)));
    }
    if p.kind != FanKind::CoolingPad {
        out.read(s, "fan speed", |s| speeds(s).map(|v| speeds_line(&v)));
    }
    if p.kind == FanKind::CoreX {
        out.read(s, "fan speed range", |s| {
            rpm_range(s).map(|r| format!("{}..{} rpm", r.min, r.max))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, FAST, TEST_MOUSE};
    use crate::catalog::*;
    use crate::io::fake::FakeDevice;

    const fn entry(caps: &'static [Cap]) -> DeviceInfo {
        DeviceInfo {
            pid: 0xfff3,
            name: "Test Fans",
            product: 0xfff3,
            category: Category::FanController,
            link: Link::Wired,
            status: Status::FromSynapse,
            provenance: Provenance::ProductApp,
            transport: TransportSpec::Hid {
                iface: Some(0),
                channel: HidChannel::P25 {
                    frame: P25Frame::STANDARD,
                    tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                    timing: FAST,
                },
                aux: None,
            },
            caps,
            lock: None,
        }
    }

    static PWM_PRESETS: [FanPreset; 3] = [
        FanPreset {
            id: 5,
            name: "quiet",
        },
        FanPreset {
            id: 6,
            name: "normal",
        },
        FanPreset {
            id: 7,
            name: "performance",
        },
    ];
    /// A PWM controller with two channels, Fan1 and Fan2.
    static PWM: DeviceInfo = entry(&[Cap::Fans {
        kind: FanKind::Pwm,
        fans: &[5, 6],
        presets: &PWM_PRESETS,
    }]);
    static PAD: DeviceInfo = entry(&[Cap::Fans {
        kind: FanKind::CoolingPad,
        fans: &[5],
        presets: &[],
    }]);
    static COREX: DeviceInfo = entry(&[Cap::Fans {
        kind: FanKind::CoreX,
        fans: &[6],
        presets: &[FanPreset {
            id: 0,
            name: "auto",
        }],
    }]);

    /// Both channels normal, 1200 rpm measured.
    fn pwm() -> FakeDevice {
        let f = testing::fake();
        f.answer(0x0d, 0x82, &[1, 5, 6, 0]);
        f.answer(0x0d, 0x8d, &[1, 5, 40]);
        f.answer(0x0d, 0x81, &[1, 5, 0x04, 0xb0, 0x04, 0xb0]);
        f
    }

    #[test]
    fn pwm_reads() {
        let fake = pwm();
        let mut s = testing::session(&PWM, &fake);
        let v = settings(&mut s).unwrap();
        assert_eq!(
            v,
            [
                FanState {
                    fan: 5,
                    setting: FanSetting::Preset(6)
                },
                FanState {
                    fan: 6,
                    setting: FanSetting::Preset(6)
                }
            ]
        );
        assert_eq!(
            speeds(&mut s).unwrap(),
            [
                FanSpeed { fan: 5, rpm: 1200 },
                FanSpeed { fan: 6, rpm: 1200 }
            ]
        );
        assert_eq!(
            fake.sent_lines(),
            [
                "0d/82 [new] n=4 01050000",
                "0d/82 [new] n=4 01060000",
                "0d/81 [new] n=6 010500000000",
                "0d/81 [new] n=6 010600000000",
            ]
        );
        // Manual mode reads the duty cycle too.
        fake.answer(0x0d, 0x82, &[1, 5, 4, 0]);
        assert_eq!(setting(&mut s, 5).unwrap(), FanSetting::Duty(40));
        fake.answer(0x0d, 0x82, &[1, 5, 9, 0]);
        assert_eq!(setting(&mut s, 5).unwrap(), FanSetting::Other(9));
        fake.answer(0x0d, 0x82, &[1, 5, 4, 0]);
        fake.answer(0x0d, 0x8d, &[1, 5, 140]);
        assert!(matches!(setting(&mut s, 5), Err(Error::Unexpected { .. })));
        assert!(matches!(setting(&mut s, 7), Err(Error::InvalidArgument(_))));
    }

    #[test]
    fn pwm_presets_and_duty() {
        let fake = pwm();
        let mut s = testing::session(&PWM, &fake);
        // Not read yet: nothing is sent.
        assert!(matches!(
            set_fan(&mut s, None, FanSetting::Preset(5)),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        // One channel read is not enough for both.
        setting(&mut s, 5).unwrap();
        fake.clear_log();
        assert!(matches!(
            set_fan(&mut s, None, FanSetting::Preset(5)),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        settings(&mut s).unwrap();
        fake.clear_log();
        for bad in [
            FanSetting::Preset(4),
            FanSetting::Duty(101),
            FanSetting::Off,
            FanSetting::Rpm(1000),
        ] {
            assert!(matches!(
                set_fan(&mut s, None, bad),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(matches!(
            set_fan(&mut s, Some(9), FanSetting::Preset(5)),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());

        fake.remember_writes(true);
        set_fan(&mut s, None, FanSetting::Preset(5)).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0d/02 [new] n=4 01050500",
                "0d/02 [new] n=4 01060500",
                "0d/82 [new] n=4 01050000",
                "0d/82 [new] n=4 01060000",
            ]
        );
        fake.clear_log();
        set_fan(&mut s, Some(6), FanSetting::Duty(30)).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0d/02 [new] n=4 01060400",
                "0d/0d [new] n=3 01061e",
                "0d/82 [new] n=4 01060000",
                "0d/8d [new] n=3 010600",
            ]
        );
        // A device that keeps another value.
        fake.remember_writes(false);
        fake.answer(0x0d, 0x82, &[1, 5, 6, 0]);
        assert!(matches!(
            set_fan(&mut s, Some(5), FanSetting::Preset(7)),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn cooling_pad_slots_and_off() {
        let fake = testing::fake();
        fake.answer(0x0d, 0x90, &[0, 3, 0]);
        let mut s = testing::session(&PAD, &fake);
        let p = params(&s).unwrap();
        let v = setting(&mut s, 5).unwrap();
        assert_eq!(v, FanSetting::Other(3));
        assert_eq!(p.describe(v), "quiet (smart, driven by Synapse)");
        assert_eq!(fake.sent_lines(), ["0d/90 [new] n=3 000000"]);
        assert!(matches!(speeds(&mut s), Err(Error::Unsupported(_))));

        assert_eq!(p.pad_slot("Low"), Some(0));
        assert_eq!(p.pad_slot("quiet"), None);
        let low = FanSetting::Slot { slot: 0, rpm: 1600 };
        assert_eq!(p.describe(low), "low, 1600 rpm");
        for bad in [
            FanSetting::Slot { slot: 1, rpm: 2725 },
            FanSetting::Slot { slot: 1, rpm: 2750 },
            FanSetting::Slot { slot: 1, rpm: 450 },
            FanSetting::Slot { slot: 3, rpm: 1600 },
            FanSetting::Preset(0x20),
        ] {
            assert!(
                matches!(set_fan(&mut s, None, bad), Err(Error::InvalidArgument(_))),
                "{bad:?}"
            );
        }
        fake.clear_log();
        // The write and the read share a layout but for the controller
        // byte, which the read-back ignores.
        fake.remember_writes(true);
        set_fan(&mut s, None, FanSetting::Slot { slot: 1, rpm: 2500 }).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["0d/10 [new] n=3 010132", "0d/90 [new] n=3 000000"]
        );
        fake.clear_log();
        set_fan(&mut s, None, FanSetting::Off).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["0d/10 [new] n=3 000600", "0d/90 [new] n=3 000000"]
        );
        assert_eq!(setting(&mut s, 5).unwrap(), FanSetting::Off);
    }

    #[test]
    fn corex_auto_and_fixed_speed() {
        let fake = testing::fake();
        fake.answer(0x0d, 0x82, &[0, 6, 0, 0]);
        fake.answer(0x0d, 0x81, &[0, 6, 0x07, 0xd0]);
        // 0d/83: lowest 1000, highest 2600 rpm.
        fake.answer(0x0d, 0x83, &[0, 0, 0, 0, 0, 0, 10, 0, 0, 0, 26, 0]);
        let mut s = testing::session(&COREX, &fake);
        assert_eq!(setting(&mut s, 6).unwrap(), FanSetting::Preset(0));
        assert_eq!(speeds(&mut s).unwrap(), [FanSpeed { fan: 6, rpm: 2000 }]);
        assert_eq!(rpm_range(&mut s).unwrap(), Span::new(1000, 2600));
        assert_eq!(
            fake.sent_lines(),
            [
                "0d/82 [new] n=4 00060000",
                "0d/81 [new] n=6 000600000000",
                format!("0d/83 [new] n=12 06{}", "00".repeat(11)).as_str(),
            ]
        );
        fake.clear_log();
        // Outside the range it reports: refused after reading it.
        assert!(matches!(
            set_fan(&mut s, None, FanSetting::Rpm(3000)),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        fake.clear_log();
        fake.answer(0x0d, 0x82, &[0, 6, 1, 0]);
        // The speed is not read back: only the manual mode is.
        assert_eq!(
            set_fan_checked(&mut s, None, FanSetting::Rpm(1800)).unwrap(),
            Some(Unreadable::FanSpeed)
        );
        assert_eq!(
            fake.sent_lines(),
            [
                format!("0d/83 [new] n=12 06{}", "00".repeat(11)).as_str(),
                "0d/02 [new] n=6 000601000000",
                "0d/01 [new] n=6 000607080000",
                "0d/82 [new] n=4 00060000",
            ]
        );
        // Auto.
        fake.clear_log();
        fake.answer(0x0d, 0x82, &[0, 6, 0, 0]);
        assert_eq!(
            set_fan_checked(&mut s, None, FanSetting::Preset(0)).unwrap(),
            None
        );
        assert_eq!(
            fake.sent_lines(),
            ["0d/02 [new] n=6 000600000000", "0d/82 [new] n=4 00060000"]
        );
        // A range the device cannot mean.
        fake.answer(0x0d, 0x83, &[0; 12]);
        assert!(matches!(rpm_range(&mut s), Err(Error::Unexpected { .. })));
    }

    #[test]
    fn what_the_entry_lacks_is_refused() {
        let fake = pwm();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(settings(&mut m), Err(Error::Unsupported(_))));
        let mut s = testing::session(&PWM, &fake);
        assert!(matches!(rpm_range(&mut s), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn names_and_lookups() {
        let p = Params::of(&PWM.caps[0]).unwrap();
        assert_eq!(fan_name(5), "fan 1");
        assert_eq!(fan_name(12), "fan 8");
        assert_eq!(p.fan_id(2), Some(6));
        assert_eq!(p.fan_id(3), None);
        assert_eq!(p.fan_id(0), None);
        assert_eq!(p.find_preset("Quiet").unwrap().id, 5);
        assert_eq!(p.describe(FanSetting::Duty(40)), "40 %");
        assert_eq!(p.describe(FanSetting::Other(4)), "manual");
        assert_eq!(p.pad_slot("high"), Some(2), "any params can name a slot");
        // Only the cooling pad takes a slot.
        assert!(check(&p, FanSetting::Slot { slot: 0, rpm: 1500 }).is_err());
    }

    #[test]
    fn dump_reads_only() {
        let fake = pwm();
        let mut s = testing::session(&PWM, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        super::super::dump_all(&mut s, &mut out);
        let lines: Vec<(String, String)> = out
            .items
            .iter()
            .map(|r| (r.name.clone(), r.value.as_ref().unwrap().clone()))
            .collect();
        assert_eq!(
            lines,
            [
                ("fan 1".into(), "normal".into()),
                ("fan 2".into(), "normal".into()),
                ("fan speed".into(), "fan 1 1200 rpm, fan 2 1200 rpm".into())
            ]
        );
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    #[test]
    fn every_fan_entry_has_sane_parameters() {
        for d in crate::catalog::all() {
            for c in d.caps {
                let Some(p) = Params::of(c) else { continue };
                assert!(!p.fans.is_empty(), "{}", d.name);
                for q in p.presets {
                    assert_eq!(p.find_preset(q.name), Some(*q), "{}", d.name);
                    let v = FanSetting::Preset(q.id);
                    assert!(check(&p, v).is_ok(), "{}: {}", d.name, q.name);
                }
                if p.kind == FanKind::CoolingPad {
                    assert!(p.presets.is_empty(), "{}", d.name);
                    for rpm in [PAD_RPM.min, 1000, PAD_RPM.max] {
                        let v = FanSetting::Slot { slot: 1, rpm };
                        assert!(check(&p, v).is_ok(), "{}", d.name);
                    }
                } else {
                    assert!(!p.presets.is_empty(), "{}", d.name);
                }
            }
        }
    }
}
