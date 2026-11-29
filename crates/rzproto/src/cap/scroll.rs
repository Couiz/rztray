//! Scroll wheel (class 02, and class 15 on ScrollModeV2 devices): wheel
//! mode, scroll acceleration, smart reel, and on ScrollModeV2 devices the
//! modes the wheel's mode button cycles through.
//!
//! Which commands a device takes comes from its entry's [`ScrollMask`]:
//!
//! - `MODE`: tactile or free spin with `02/14` (`02/94` reads).
//! - `TACTILE_V2`, `FREE_SPIN_V2`, `MICRO_V2` (ScrollModeV2, Basilisk V4
//!   Pro and Naga V3 Pro): the modes the wheel has. The mode is set with
//!   `02/30` (`02/b0`), and the enabled modes with the class 15 command
//!   `15/0b` (`15/8b`). Synapse writes `15/0b` before every `02/30`.
//! - `HAPTIC`: the device takes `15/0b` (HaptiCore scroll). Implied by
//!   the ScrollModeV2 bits; on its own it allows all three modes.
//! - `ACCELERATION`: `02/16` on/off and `02/22` level.
//! - `SMART_REEL`: `02/17` on/off (size 80) and `02/23` threshold level.
//!
//! Every command's arguments are `[profile, value]`. Reads and writes use
//! profile 1, as the DPI and polling commands here do; Synapse also
//! writes the active onboard profile when it is not 1, which is not done
//! here.
//!
//! Layouts: docs/protocol.md section 3.13.

use super::dpi::STORE;
use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, ScrollMask};
use crate::proto::p25::Command;
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const MODE_SET: Command = Command::new(0x02, 0x14, 2);
    pub const MODE_GET: Command = Command::new(0x02, 0x94, 2);
    pub const ACCEL_SET: Command = Command::new(0x02, 0x16, 2);
    pub const ACCEL_GET: Command = Command::new(0x02, 0x96, 2);
    pub const SMART_REEL_SET: Command = Command::new(0x02, 0x17, 80);
    pub const SMART_REEL_GET: Command = Command::new(0x02, 0x97, 80);
    pub const ACCEL_LEVEL_SET: Command = Command::new(0x02, 0x22, 2);
    pub const ACCEL_LEVEL_GET: Command = Command::new(0x02, 0xa2, 2);
    pub const SMART_REEL_LEVEL_SET: Command = Command::new(0x02, 0x23, 2);
    pub const SMART_REEL_LEVEL_GET: Command = Command::new(0x02, 0xa3, 2);
    pub const MODE_V2_SET: Command = Command::new(0x02, 0x30, 2);
    pub const MODE_V2_GET: Command = Command::new(0x02, 0xb0, 2);
    pub const ENABLED_MODES_SET: Command = Command::new(0x15, 0x0b, 2);
    pub const ENABLED_MODES_GET: Command = Command::new(0x15, 0x8b, 2);
}

/// What the wheel does. `02/14` knows tactile (notched) and free spin,
/// `02/30` adds micro-tactile; both use the same codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelMode {
    /// Notched steps (code 0).
    Tactile,
    /// Free spin (code 1).
    FreeSpin,
    /// Finer notched steps (code 2), ScrollModeV2 only.
    MicroTactile,
    /// A code Synapse does not send.
    Other(u8),
}

impl WheelMode {
    /// The names rzctl takes, in Synapse's order (the order the mode
    /// button cycles through).
    pub const NAMES: [(&'static str, WheelMode); 3] = [
        ("tactile", WheelMode::Tactile),
        ("free", WheelMode::FreeSpin),
        ("micro", WheelMode::MicroTactile),
    ];

    pub fn name(self) -> &'static str {
        match self {
            WheelMode::Tactile => "tactile",
            WheelMode::FreeSpin => "free",
            WheelMode::MicroTactile => "micro",
            WheelMode::Other(_) => "other",
        }
    }

    pub fn code(self) -> u8 {
        match self {
            WheelMode::Tactile => 0,
            WheelMode::FreeSpin => 1,
            WheelMode::MicroTactile => 2,
            WheelMode::Other(c) => c,
        }
    }

    pub fn from_code(code: u8) -> WheelMode {
        match code {
            0 => WheelMode::Tactile,
            1 => WheelMode::FreeSpin,
            2 => WheelMode::MicroTactile,
            c => WheelMode::Other(c),
        }
    }

    /// The mode's bit in the `15/0b` mask: 1 tactile, 2 free spin, 4
    /// micro-tactile.
    fn bit(self) -> u8 {
        match self {
            WheelMode::Tactile => 1,
            WheelMode::FreeSpin => 2,
            WheelMode::MicroTactile => 4,
            WheelMode::Other(_) => 0,
        }
    }
}

/// The modes the wheel's mode button switches between (`15/0b`): a mask
/// of [`WheelMode`] bits. Synapse lets at most two of three be disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnabledModes(pub u8);

impl EnabledModes {
    pub fn of(modes: &[WheelMode]) -> EnabledModes {
        EnabledModes(modes.iter().fold(0, |m, w| m | w.bit()))
    }

    pub fn contains(self, mode: WheelMode) -> bool {
        mode.bit() != 0 && self.0 & mode.bit() != 0
    }

    pub fn with(self, mode: WheelMode) -> EnabledModes {
        EnabledModes(self.0 | mode.bit())
    }

    /// The known modes in the mask, in Synapse's order.
    pub fn modes(self) -> Vec<WheelMode> {
        WheelMode::NAMES
            .iter()
            .map(|&(_, m)| m)
            .filter(|&m| self.contains(m))
            .collect()
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// A `[profile, value]` read: the value byte.
fn byte(s: &mut Session, cmd: Command) -> Result<u8> {
    Ok(s.query(cmd, &[STORE], 2)?[1])
}

fn set_byte(s: &mut Session, cmd: Command, v: u8) -> Result<()> {
    s.command(cmd, &[STORE, v]).map(drop)
}

/// The mode, from `02/94`.
pub(crate) fn mode_94(s: &mut Session) -> Result<WheelMode> {
    byte(s, cmd::MODE_GET).map(WheelMode::from_code)
}

/// Sets tactile or free spin with `02/14`.
pub(crate) fn set_mode_14(s: &mut Session, mode: WheelMode) -> Result<()> {
    set_byte(s, cmd::MODE_SET, mode.code())
}

/// The mode, from `02/b0` (ScrollModeV2).
pub(crate) fn mode_b0(s: &mut Session) -> Result<WheelMode> {
    byte(s, cmd::MODE_V2_GET).map(WheelMode::from_code)
}

/// Sets the mode with `02/30` (ScrollModeV2).
pub(crate) fn set_mode_30(s: &mut Session, mode: WheelMode) -> Result<()> {
    set_byte(s, cmd::MODE_V2_SET, mode.code())
}

/// The enabled modes, from `15/8b`.
pub(crate) fn enabled_8b(s: &mut Session) -> Result<EnabledModes> {
    byte(s, cmd::ENABLED_MODES_GET).map(EnabledModes)
}

pub(crate) fn set_enabled_0b(s: &mut Session, modes: EnabledModes) -> Result<()> {
    set_byte(s, cmd::ENABLED_MODES_SET, modes.0)
}

pub(crate) fn acceleration_96(s: &mut Session) -> Result<bool> {
    byte(s, cmd::ACCEL_GET).map(|v| v != 0)
}

pub(crate) fn set_acceleration_16(s: &mut Session, on: bool) -> Result<()> {
    set_byte(s, cmd::ACCEL_SET, on as u8)
}

pub(crate) fn acceleration_level_a2(s: &mut Session) -> Result<u8> {
    byte(s, cmd::ACCEL_LEVEL_GET)
}

pub(crate) fn set_acceleration_level_22(s: &mut Session, level: u8) -> Result<()> {
    set_byte(s, cmd::ACCEL_LEVEL_SET, level)
}

pub(crate) fn smart_reel_97(s: &mut Session) -> Result<bool> {
    byte(s, cmd::SMART_REEL_GET).map(|v| v != 0)
}

pub(crate) fn set_smart_reel_17(s: &mut Session, on: bool) -> Result<()> {
    set_byte(s, cmd::SMART_REEL_SET, on as u8)
}

pub(crate) fn smart_reel_level_a3(s: &mut Session) -> Result<u8> {
    byte(s, cmd::SMART_REEL_LEVEL_GET)
}

pub(crate) fn set_smart_reel_level_23(s: &mut Session, level: u8) -> Result<()> {
    set_byte(s, cmd::SMART_REEL_LEVEL_SET, level)
}

// ---- the session API ------------------------------------------------------------

/// The settings, as the write-after-read rule tracks them.
const MODE: SettingKey = SettingKey::new(CapKind::Scroll, 0);
const ENABLED: SettingKey = SettingKey::new(CapKind::Scroll, 1);
const ACCEL: SettingKey = SettingKey::new(CapKind::Scroll, 2);
const ACCEL_LEVEL: SettingKey = SettingKey::new(CapKind::Scroll, 3);
const SMART_REEL: SettingKey = SettingKey::new(CapKind::Scroll, 4);
const SMART_REEL_LEVEL: SettingKey = SettingKey::new(CapKind::Scroll, 5);

const V2: [(ScrollMask, WheelMode); 3] = [
    (ScrollMask::TACTILE_V2, WheelMode::Tactile),
    (ScrollMask::FREE_SPIN_V2, WheelMode::FreeSpin),
    (ScrollMask::MICRO_V2, WheelMode::MicroTactile),
];

/// The entry's scroll features.
pub fn features(s: &Session) -> Result<ScrollMask> {
    let Cap::Scroll { features } = *s.need(CapKind::Scroll)? else {
        unreachable!()
    };
    Ok(features)
}

/// Whether the entry sets the mode with ScrollModeV2 (`02/30` and `15/0b`).
fn is_v2(f: ScrollMask) -> bool {
    V2.iter().any(|&(b, _)| f.contains(b))
}

/// The modes `15/0b` can enable: the ScrollModeV2 ones, or all three on
/// an entry that only says `HAPTIC`.
fn v2_modes(f: ScrollMask) -> Vec<WheelMode> {
    if is_v2(f) {
        V2.iter()
            .filter(|&&(b, _)| f.contains(b))
            .map(|&(_, m)| m)
            .collect()
    } else {
        V2.iter().map(|&(_, m)| m).collect()
    }
}

fn lacks<T>(s: &Session, what: &str) -> Result<T> {
    Err(Error::Unsupported(format!(
        "{} has no {what}",
        s.info().name
    )))
}

fn need(s: &Session, bit: ScrollMask, what: &str) -> Result<()> {
    if features(s)?.contains(bit) {
        Ok(())
    } else {
        lacks(s, what)
    }
}

/// The wheel modes the entry can set, in Synapse's order.
pub fn modes(s: &Session) -> Result<Vec<WheelMode>> {
    let f = features(s)?;
    if is_v2(f) {
        Ok(v2_modes(f))
    } else if f.contains(ScrollMask::MODE) {
        Ok(vec![WheelMode::Tactile, WheelMode::FreeSpin])
    } else {
        lacks(s, "scroll wheel mode switch")
    }
}

pub fn mode(s: &mut Session) -> Result<WheelMode> {
    modes(s)?;
    if is_v2(features(s)?) {
        s.reading(MODE, mode_b0)
    } else {
        s.reading(MODE, mode_94)
    }
}

/// Sets the wheel mode. On ScrollModeV2 devices the mode is first added
/// to the enabled modes (`15/0b`) when it is not among them, the way
/// Synapse enables a mode it switches to.
pub fn set_mode(s: &mut Session, m: WheelMode) -> Result<()> {
    let allowed = modes(s)?;
    if !allowed.contains(&m) {
        let names: Vec<&str> = allowed.iter().map(|m| m.name()).collect();
        return invalid(format!("scroll mode must be {}", names.join(" or ")));
    }
    s.may_write(MODE)?;
    if !is_v2(features(s)?) {
        set_mode_14(s, m)?;
        return s.kept(MODE, m, mode_94);
    }
    let enabled = s.reading(ENABLED, enabled_8b)?;
    if !enabled.contains(m) {
        set_enabled_0b(s, enabled.with(m))?;
    }
    set_mode_30(s, m)?;
    if !enabled.contains(m) {
        s.kept(ENABLED, enabled.with(m), enabled_8b)?;
    }
    s.kept(MODE, m, mode_b0)
}

fn need_enabled(s: &Session) -> Result<Vec<WheelMode>> {
    let f = features(s)?;
    if is_v2(f) || f.contains(ScrollMask::HAPTIC) {
        Ok(v2_modes(f))
    } else {
        lacks(s, "scroll mode button setting")
    }
}

/// The modes the wheel's mode button switches between (`15/8b`).
pub fn enabled_modes(s: &mut Session) -> Result<EnabledModes> {
    need_enabled(s)?;
    s.reading(ENABLED, enabled_8b)
}

/// Sets the modes the mode button switches between: at least one, all
/// of the entry's. When the current mode is no longer enabled, the wheel
/// switches to the first enabled one (`02/30`), as Synapse does.
pub fn set_enabled_modes(s: &mut Session, modes: &[WheelMode]) -> Result<()> {
    let allowed = need_enabled(s)?;
    if modes.is_empty() {
        return invalid("at least one scroll mode must stay enabled");
    }
    if let Some(m) = modes.iter().find(|m| !allowed.contains(m)) {
        return invalid(format!("this wheel has no {} mode", m.name()));
    }
    let want = EnabledModes::of(modes);
    s.may_write(ENABLED)?;
    let v2 = is_v2(features(s)?);
    let next = if v2 {
        let current = s.reading(MODE, mode_b0)?;
        (!want.contains(current)).then(|| want.modes()[0])
    } else {
        None
    };
    set_enabled_0b(s, want)?;
    if let Some(m) = next {
        set_mode_30(s, m)?;
    }
    s.kept(ENABLED, want, enabled_8b)?;
    match next {
        Some(m) => s.kept(MODE, m, mode_b0),
        None => Ok(()),
    }
}

pub fn acceleration(s: &mut Session) -> Result<bool> {
    need(s, ScrollMask::ACCELERATION, "scroll acceleration")?;
    s.reading(ACCEL, acceleration_96)
}

pub fn set_acceleration(s: &mut Session, on: bool) -> Result<()> {
    need(s, ScrollMask::ACCELERATION, "scroll acceleration")?;
    s.may_write(ACCEL)?;
    set_acceleration_16(s, on)?;
    s.kept(ACCEL, on, acceleration_96)
}

/// The acceleration level (`02/a2`). Its range is not known; Synapse's
/// default is 2.
pub fn acceleration_level(s: &mut Session) -> Result<u8> {
    need(s, ScrollMask::ACCELERATION, "scroll acceleration")?;
    s.reading(ACCEL_LEVEL, acceleration_level_a2)
}

pub fn set_acceleration_level(s: &mut Session, level: u8) -> Result<()> {
    need(s, ScrollMask::ACCELERATION, "scroll acceleration")?;
    s.may_write(ACCEL_LEVEL)?;
    set_acceleration_level_22(s, level)?;
    s.kept(ACCEL_LEVEL, level, acceleration_level_a2)
}

/// Smart reel: the wheel switches to free spin by itself when flicked.
pub fn smart_reel(s: &mut Session) -> Result<bool> {
    need(s, ScrollMask::SMART_REEL, "smart reel")?;
    s.reading(SMART_REEL, smart_reel_97)
}

pub fn set_smart_reel(s: &mut Session, on: bool) -> Result<()> {
    need(s, ScrollMask::SMART_REEL, "smart reel")?;
    s.may_write(SMART_REEL)?;
    set_smart_reel_17(s, on)?;
    s.kept(SMART_REEL, on, smart_reel_97)
}

/// The smart-reel threshold level (`02/a3`). Its range is not known;
/// Synapse's default is 2.
pub fn smart_reel_level(s: &mut Session) -> Result<u8> {
    need(s, ScrollMask::SMART_REEL, "smart reel")?;
    s.reading(SMART_REEL_LEVEL, smart_reel_level_a3)
}

pub fn set_smart_reel_level(s: &mut Session, level: u8) -> Result<()> {
    need(s, ScrollMask::SMART_REEL, "smart reel")?;
    s.may_write(SMART_REEL_LEVEL)?;
    set_smart_reel_level_23(s, level)?;
    s.kept(SMART_REEL_LEVEL, level, smart_reel_level_a3)
}

/// A wheel mode as rzctl and dumps show it.
pub fn format_mode(m: WheelMode) -> String {
    match m {
        WheelMode::Other(c) => format!("mode {c}"),
        m => m.name().into(),
    }
}

/// Enabled modes as rzctl and dumps show them: `tactile,free`.
pub fn format_enabled(e: EnabledModes) -> String {
    let names: Vec<&str> = e.modes().iter().map(|m| m.name()).collect();
    match (names.is_empty(), e.0 & !7) {
        (true, 0) => "none".into(),
        (_, 0) => names.join(","),
        (_, _) => format!("{} (mask {:#04x})", names.join(","), e.0),
    }
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.into()
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Cap::Scroll { features: f } = *cap else {
        return;
    };
    if is_v2(f) || f.contains(ScrollMask::MODE) {
        out.read(s, "scroll mode", |s| mode(s).map(format_mode));
    }
    if is_v2(f) || f.contains(ScrollMask::HAPTIC) {
        out.read(s, "scroll modes enabled", |s| {
            enabled_modes(s).map(format_enabled)
        });
    }
    if f.contains(ScrollMask::ACCELERATION) {
        out.read(s, "scroll acceleration", |s| acceleration(s).map(on_off));
        out.read(s, "scroll acceleration level", |s| {
            acceleration_level(s).map(|l| l.to_string())
        });
    }
    if f.contains(ScrollMask::SMART_REEL) {
        out.read(s, "smart reel", |s| smart_reel(s).map(on_off));
        out.read(s, "smart reel level", |s| {
            smart_reel_level(s).map(|l| l.to_string())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE, TEST_MOUSE_VERIFIED};
    use crate::catalog::DeviceInfo;

    /// TEST_MOUSE with these scroll features in place of its own.
    fn mouse(features: ScrollMask) -> &'static DeviceInfo {
        let caps: Vec<Cap> = TEST_MOUSE
            .caps
            .iter()
            .map(|c| match c {
                Cap::Scroll { .. } => Cap::Scroll { features },
                c => *c,
            })
            .collect();
        Box::leak(Box::new(DeviceInfo {
            caps: Box::leak(caps.into_boxed_slice()),
            ..TEST_MOUSE
        }))
    }

    fn v2() -> &'static DeviceInfo {
        mouse(
            ScrollMask::ACCELERATION
                .with(ScrollMask::SMART_REEL)
                .with(ScrollMask::TACTILE_V2)
                .with(ScrollMask::FREE_SPIN_V2)
                .with(ScrollMask::MICRO_V2),
        )
    }

    fn v1() -> &'static DeviceInfo {
        mouse(
            ScrollMask::MODE
                .with(ScrollMask::ACCELERATION)
                .with(ScrollMask::SMART_REEL),
        )
    }

    // 02/14 and 02/94, [profile, 0 notched | 1 free-spin].
    #[test]
    fn mode_02_14_reads_then_writes_profile_1() {
        let fake = testing::fake();
        fake.answer(0x02, 0x94, &[1, 0]);
        let mut s = testing::session(v1(), &fake);
        assert_eq!(
            modes(&s).unwrap(),
            [WheelMode::Tactile, WheelMode::FreeSpin]
        );
        // Untested: no write before a read.
        assert!(matches!(
            set_mode(&mut s, WheelMode::FreeSpin),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        assert_eq!(mode(&mut s).unwrap(), WheelMode::Tactile);
        // 02/14 has no micro-tactile.
        assert!(matches!(
            set_mode(&mut s, WheelMode::MicroTactile),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_mode(&mut s, WheelMode::FreeSpin).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "02/94 [new] n=2 0100",
                "02/14 [new] n=2 0101",
                "02/94 [new] n=2 0100",
            ]
        );
        // The frame after report id, status and tid: size 2, class 02, id
        // 14, profile 1, free spin.
        let out = &fake.frames()[2].bytes;
        assert_eq!(out[..2], [0, 0]);
        assert_eq!(out[3..11], [0, 0, 0, 2, 0x02, 0x14, 1, 1]);
    }

    // 02/30 [profile, 0 tactile | 1 free | 2 micro] after 15/0b
    // [profile, enabled-modes mask].
    #[test]
    fn mode_v2_enables_the_mode_first() {
        let fake = testing::fake();
        fake.answer(0x02, 0xb0, &[1, 0]);
        fake.answer(0x15, 0x8b, &[1, 3]);
        let mut s = testing::session(v2(), &fake);
        assert_eq!(
            modes(&s).unwrap(),
            [
                WheelMode::Tactile,
                WheelMode::FreeSpin,
                WheelMode::MicroTactile
            ]
        );
        assert_eq!(mode(&mut s).unwrap(), WheelMode::Tactile);
        fake.remember_writes(true);
        // Free spin is enabled: only 02/30.
        set_mode(&mut s, WheelMode::FreeSpin).unwrap();
        assert_eq!(
            fake.sent_lines()[1..],
            [
                "15/8b [new] n=2 0100",
                "02/30 [new] n=2 0101",
                "02/b0 [new] n=2 0100",
            ]
        );
        // Micro is not: 15/0b adds it before 02/30.
        fake.clear_log();
        set_mode(&mut s, WheelMode::MicroTactile).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "15/8b [new] n=2 0100",
                "15/0b [new] n=2 0107",
                "02/30 [new] n=2 0102",
                "15/8b [new] n=2 0100",
                "02/b0 [new] n=2 0100",
            ]
        );
    }

    #[test]
    fn enabled_modes_move_the_wheel_off_a_disabled_mode() {
        let fake = testing::fake();
        fake.answer(0x15, 0x8b, &[1, 7]);
        fake.answer(0x02, 0xb0, &[1, 1]);
        let mut s = testing::session(v2(), &fake);
        assert_eq!(
            format_enabled(enabled_modes(&mut s).unwrap()),
            "tactile,free,micro"
        );
        assert!(matches!(
            set_enabled_modes(&mut s, &[]),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        // Free spin (the current mode) goes: the wheel moves to tactile.
        set_enabled_modes(&mut s, &[WheelMode::MicroTactile, WheelMode::Tactile]).unwrap();
        assert_eq!(
            fake.sent_lines()[1..],
            [
                "02/b0 [new] n=2 0100",
                "15/0b [new] n=2 0105",
                "02/30 [new] n=2 0100",
                "15/8b [new] n=2 0100",
                "02/b0 [new] n=2 0100",
            ]
        );
        // The current mode stays: 15/0b only.
        fake.clear_log();
        set_enabled_modes(&mut s, &[WheelMode::Tactile]).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "02/b0 [new] n=2 0100",
                "15/0b [new] n=2 0101",
                "15/8b [new] n=2 0100",
            ]
        );
        // 02/14 wheels have no mode button setting.
        let mut s = testing::session(v1(), &testing::fake());
        assert!(matches!(enabled_modes(&mut s), Err(Error::Unsupported(_))));
    }

    #[test]
    fn haptic_alone_has_the_mode_mask_but_no_mode() {
        let fake = testing::fake();
        fake.answer(0x15, 0x8b, &[1, 2]);
        let mut s = testing::session(mouse(ScrollMask::HAPTIC), &fake);
        assert_eq!(
            enabled_modes(&mut s).unwrap().modes(),
            [WheelMode::FreeSpin]
        );
        fake.remember_writes(true);
        set_enabled_modes(&mut s, &[WheelMode::MicroTactile]).unwrap();
        assert_eq!(
            fake.sent_lines()[1..],
            ["15/0b [new] n=2 0104", "15/8b [new] n=2 0100"]
        );
        assert!(matches!(mode(&mut s), Err(Error::Unsupported(_))));
    }

    // 02/16 [profile, 0|1], 02/22 [profile, level], 02/17 (size
    // 80) [profile, 0|1], 02/23 [profile, level].
    #[test]
    fn acceleration_and_smart_reel() {
        let fake = testing::fake();
        fake.answer(0x02, 0x96, &[1, 1]);
        fake.answer(0x02, 0xa2, &[1, 2]);
        fake.answer(0x02, 0x97, &[1, 0]);
        fake.answer(0x02, 0xa3, &[1, 2]);
        let mut s = testing::session(v1(), &fake);
        assert!(acceleration(&mut s).unwrap());
        assert_eq!(acceleration_level(&mut s).unwrap(), 2);
        assert!(!smart_reel(&mut s).unwrap());
        assert_eq!(smart_reel_level(&mut s).unwrap(), 2);
        fake.clear_log();
        fake.remember_writes(true);
        set_acceleration(&mut s, false).unwrap();
        set_acceleration_level(&mut s, 3).unwrap();
        set_smart_reel(&mut s, true).unwrap();
        set_smart_reel_level(&mut s, 4).unwrap();
        let zeros = "00".repeat(78);
        assert_eq!(
            fake.sent_lines(),
            [
                "02/16 [new] n=2 0100".to_string(),
                "02/96 [new] n=2 0100".into(),
                "02/22 [new] n=2 0103".into(),
                "02/a2 [new] n=2 0100".into(),
                format!("02/17 [new] n=80 0101{zeros}"),
                format!("02/97 [new] n=80 0100{zeros}"),
                "02/23 [new] n=2 0104".into(),
                "02/a3 [new] n=2 0100".into(),
            ]
        );
    }

    #[test]
    fn read_back_mismatch_and_missing_features() {
        let fake = testing::fake();
        fake.answer(0x02, 0x96, &[1, 0]);
        let mut s = testing::session(v1(), &fake);
        acceleration(&mut s).unwrap();
        // The device keeps answering "off".
        assert!(matches!(
            set_acceleration(&mut s, true),
            Err(Error::NotKept(_))
        ));
        let mut s = testing::session(mouse(ScrollMask::MODE), &testing::fake());
        assert!(matches!(acceleration(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(smart_reel(&mut s), Err(Error::Unsupported(_))));
        let mut s = testing::session(mouse(ScrollMask::ACCELERATION), &testing::fake());
        assert!(matches!(mode(&mut s), Err(Error::Unsupported(_))));
    }

    #[test]
    fn verified_entries_write_without_reading() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        set_mode(&mut s, WheelMode::FreeSpin).unwrap();
        assert_eq!(fake.sent_lines(), ["02/14 [new] n=2 0101"]);
    }

    #[test]
    fn dump_reads_every_feature() {
        let fake = testing::fake();
        fake.answer(0x15, 0x8b, &[1, 5]);
        fake.answer(0x02, 0xb0, &[1, 2]);
        fake.status(0x02, 0xa3, 5);
        let mut s = testing::session(v2(), &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        let cap = s.has(CapKind::Scroll).unwrap();
        dump(&mut s, cap, &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| match &r.value {
                Ok(v) => format!("{}: {v}", r.name),
                Err(e) => format!("{}: {e}", r.name),
            })
            .collect();
        assert_eq!(
            lines[..5],
            [
                "scroll mode: micro",
                "scroll modes enabled: tactile,micro",
                "scroll acceleration: off",
                "scroll acceleration level: 0",
                "smart reel: off",
            ]
        );
        assert_eq!(lines[5], "smart reel level: 02/a3: not supported");
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        assert_eq!(
            format_enabled(EnabledModes(0x0d)),
            "tactile,micro (mask 0x0d)"
        );
        assert_eq!(format_enabled(EnabledModes(0)), "none");
        assert_eq!(format_mode(WheelMode::Other(9)), "mode 9");
    }
}
