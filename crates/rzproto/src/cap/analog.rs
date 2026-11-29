//! Analog and Hall-effect keys (class 02): actuation point, rapid
//! trigger, continuous rapid trigger, Snap Tap, bottom dead zone and
//! dual-key priority.
//!
//! Which settings a board has comes from its entry's [`AnalogMask`]; how
//! key travel is encoded from its [`AnalogUnits`] and its key mapping:
//!
//! - The first analog generation (Huntsman V2 Analog, Huntsman Mini
//!   Analog, Tartarus Pro: one byte, keys written with `02/12`) keeps each
//!   key's actuation in the key's own record: `02/92` reads it with the
//!   key's action and `02/12` writes both (see [`super::keys`]). Synapse's
//!   onboard-memory engine maps 0..255 linearly onto 1.5..3.6 mm. The
//!   second byte (the release point) is not understood yet: it is kept as it is.
//! - The third generation (Huntsman V3, the HE boards, the Tartarus V2
//!   Pro) has commands of its own. Travel is two big-endian bytes, 16380
//!   per millimetre (1638 = 0.1 mm, 65520 = 4.0 mm), up to the entry's
//!   travel (2.8 mm on the Huntsman V3 Pro Low-Profile TKL 8K). A one-byte variant
//!   (255 = 3.6 mm) is in Synapse but no board in the catalog uses it.
//!
//! The third-generation commands (docs/protocol.md section 3.14), every
//! one on an onboard profile:
//!
//! | Command | Size | Arguments |
//! |---|---|---|
//! | `02/19`, `02/99` | 2+5n | `[0, profile, (key, release BE16, press BE16) x n<=15]`; the read sends the key ids at the same places |
//! | `02/1a`, `02/9a` | 2+6n | `[0, profile, (key, on, release BE16, press BE16) x n<=13]`: rapid trigger and its sensitivities |
//! | `02/20`, `02/a0` | 2 | `[profile, on]`: continuous rapid trigger |
//! | `02/27`, `02/a7` | 15 | `[profile, n, on, (key1, key2, mode) x n<=4]`: Snap Tap pairs |
//! | `02/2c`, `02/ac` | 11 | `[profile, n, on, (key, usage) x n<=4]`: single-key Snap Tap |
//! | `02/28`, `02/a8` | 2 | `[profile, level]`: bottom dead zone |
//! | `02/31`, `02/b1` | 7 | `[profile, n, on, key x 4]`: dual-key priority |
//!
//! Key ids are the firmware's key-position numbers (`Key`); 255 in
//! `02/19` and `02/1a` is every key at once ([`ALL_KEYS`]), which Synapse
//! sends before the keys that differ. The press point is the deeper
//! one; Synapse puts the release point 0.1 mm above it.
//!
//! `02/28` is also the 1-byte function-key swap on other firmware; this
//! module only sends it to entries with [`AnalogMask::DEAD_ZONE`].
//!
//! Values are in millimetres at this API; each entry's units convert
//! them. Writes are read back by comparing the raw values.

use std::fmt;

use super::keys::{self, copy_error, key_92, set_key_12, AnalogKey, KEYPAD_KEYS};
use super::{invalid, CapKind, Readings, SettingKey};
use crate::action::Layer;
use crate::catalog::gen::keysets;
use crate::catalog::{AnalogMask, AnalogUnits, Cap};
use crate::keyboard::Key;
use crate::proto::p25::Command;
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    // 02/19, 02/99, 02/1a and 02/9a are sent with the size their keys
    // take (`super::sized`); 80 is the most.
    pub const ACTUATION_SET: Command = Command::new(0x02, 0x19, 80);
    pub const ACTUATION_GET: Command = Command::new(0x02, 0x99, 80);
    pub const RAPID_SET: Command = Command::new(0x02, 0x1a, 80);
    pub const RAPID_GET: Command = Command::new(0x02, 0x9a, 80);
    pub const CONTINUOUS_SET: Command = Command::new(0x02, 0x20, 2);
    pub const CONTINUOUS_GET: Command = Command::new(0x02, 0xa0, 2);
    pub const SNAP_TAP_SET: Command = Command::new(0x02, 0x27, 15);
    pub const SNAP_TAP_GET: Command = Command::new(0x02, 0xa7, 15);
    pub const SINGLE_SNAP_SET: Command = Command::new(0x02, 0x2c, 11);
    pub const SINGLE_SNAP_GET: Command = Command::new(0x02, 0xac, 11);
    pub const DEAD_ZONE_SET: Command = Command::new(0x02, 0x28, 2);
    pub const DEAD_ZONE_GET: Command = Command::new(0x02, 0xa8, 2);
    pub const DUAL_KEY_SET: Command = Command::new(0x02, 0x31, 7);
    pub const DUAL_KEY_GET: Command = Command::new(0x02, 0xb1, 7);
}

/// The key id that stands for every key in `02/19` and `02/1a`.
pub const ALL_KEYS: u8 = 255;
/// Keys per `02/19` or `02/99` request.
pub const ACTUATION_BATCH: usize = 15;
/// Keys per `02/1a` or `02/9a` request.
pub const RAPID_BATCH: usize = 13;
/// Pairs in `02/27`, keys in `02/2c` and `02/31`.
pub const MAX_PAIRS: usize = 4;
/// The first byte of `02/19`, `02/1a` and their reads (a data type).
const DATA_TYPE: u8 = 0;
/// One key's record in `02/19`: key, release, press.
const ACT_RECORD: usize = 5;
/// One key's record in `02/1a`: key, on, release, press.
const RAPID_RECORD: usize = 6;

// ---- units ---------------------------------------------------------------------

/// How an entry encodes key travel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// First generation: one byte in the key's `02/12` record, 0..255 =
    /// 1.5..3.6 mm.
    V1,
    /// Third generation, one byte: 255 = 3.6 mm (7 is about 0.1 mm).
    OneByte,
    /// Third generation, two bytes: 16380 = 1 mm, up to `max` (at most
    /// [`TWO_BYTE_MAX`]).
    TwoByte { max: u16 },
}

/// The deepest two-byte point: 4.0 mm, 40 steps of 0.1 mm. Two boards
/// give 65535 as their travel; it is 4.0 mm too.
pub const TWO_BYTE_MAX: u16 = 65520;

impl Scale {
    /// Raw units per millimetre, and the raw value of 0 mm.
    fn factor(self) -> (f64, f64) {
        match self {
            Scale::V1 => (255.0 / 2.1, -1.5 * 255.0 / 2.1),
            Scale::OneByte => (255.0 / 3.6, 0.0),
            Scale::TwoByte { .. } => (16380.0, 0.0),
        }
    }

    /// The raw values a point may take.
    fn raw_range(self) -> (u16, u16) {
        match self {
            Scale::V1 => (0, 255),
            // The product apps: unit 7, max 255; unit 1638, max the travel.
            Scale::OneByte => (7, 255),
            Scale::TwoByte { max } => (1638, max),
        }
    }

    /// The press and release points an entry takes, in millimetres.
    pub fn range(self) -> (f32, f32) {
        let (lo, hi) = self.raw_range();
        (self.to_mm(lo), self.to_mm(hi))
    }

    /// Raw units of 0.1 mm, the gap Synapse leaves between the release
    /// and the press point.
    fn step(self) -> u16 {
        match self {
            Scale::V1 => 12,
            Scale::OneByte => 7,
            Scale::TwoByte { .. } => 1638,
        }
    }

    /// The shallowest release point.
    fn min_release(self) -> u16 {
        match self {
            Scale::V1 | Scale::OneByte => 1,
            Scale::TwoByte { .. } => 256,
        }
    }

    pub fn to_mm(self, raw: u16) -> f32 {
        let (k, zero) = self.factor();
        ((raw as f64 - zero) / k) as f32
    }

    /// Millimetres to raw units, rounded to nearest. Fails outside the
    /// raw values `lo..=hi`.
    fn to_raw_in(self, mm: f32, lo: u16, hi: u16, what: &str) -> Result<u16> {
        let (k, zero) = self.factor();
        let raw = (mm as f64 * k + zero).round();
        if !mm.is_finite() || raw < lo as f64 || raw > hi as f64 {
            return invalid(format!(
                "{what} must be {}..{} mm",
                format_mm(self.to_mm(lo)),
                format_mm(self.to_mm(hi))
            ));
        }
        Ok(raw as u16)
    }

    /// A point (press or release) in raw units, within [`range`](Self::range).
    pub fn to_raw(self, mm: f32) -> Result<u16> {
        let (lo, hi) = self.raw_range();
        self.to_raw_in(mm, lo, hi, "the actuation point")
    }
}

/// Millimetres with at most two decimals and at least one: `1.2`, `0.25`,
/// `4.0`.
pub fn format_mm(mm: f32) -> String {
    let s = format!("{mm:.2}");
    let s = s.trim_end_matches('0');
    if s.ends_with('.') {
        format!("{s}0")
    } else {
        s.to_string()
    }
}

/// A key by id, for messages: its name, else the number.
fn key_name(id: u8) -> String {
    if id == ALL_KEYS {
        return "all".into();
    }
    Key::from_id(id)
        .or_else(|| KEYPAD_KEYS.iter().copied().find(|k| k.id == id))
        .map_or_else(|| id.to_string(), |k| k.name.to_string())
}

/// A HID usage, for messages: the key that sends it, else the number.
fn usage_name(usage: u8) -> String {
    Key::ALL
        .iter()
        .find(|k| k.usage == usage)
        .map_or_else(|| format!("{usage:#04x}"), |k| k.name.to_string())
}

// ---- values ----------------------------------------------------------------------

/// A key's actuation, in raw units: where it presses and where it lets
/// go again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawActuation {
    /// The press point (deeper).
    pub press: u16,
    /// The release point.
    pub release: u16,
}

/// A key's actuation in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actuation {
    pub press: f32,
    pub release: f32,
}

impl Actuation {
    fn from_raw(scale: Scale, r: RawActuation) -> Actuation {
        Actuation {
            press: scale.to_mm(r.press),
            release: scale.to_mm(r.release),
        }
    }
}

impl fmt::Display for Actuation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} mm (release {} mm)",
            format_mm(self.press),
            format_mm(self.release)
        )
    }
}

/// A key's rapid trigger, in raw units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawRapid {
    pub on: bool,
    /// How far the key goes down again to press.
    pub press: u16,
    /// How far it comes up to let go.
    pub release: u16,
}

/// A key's rapid trigger: on or off, and its two sensitivities in
/// millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RapidTrigger {
    pub on: bool,
    pub press: f32,
    pub release: f32,
}

impl RapidTrigger {
    fn from_raw(scale: Scale, r: RawRapid) -> RapidTrigger {
        RapidTrigger {
            on: r.on,
            press: scale.to_mm(r.press),
            release: scale.to_mm(r.release),
        }
    }
}

impl fmt::Display for RapidTrigger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}, press {} mm, release {} mm",
            if self.on { "on" } else { "off" },
            format_mm(self.press),
            format_mm(self.release)
        )
    }
}

/// What Snap Tap does when both keys of a pair are down (mode bytes 0..4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapMode {
    /// The last key pressed wins (0).
    Last,
    /// The first key of the pair wins (1).
    First,
    /// The second key wins (2).
    Second,
    /// Neither: both are released (3).
    Neutral,
    /// The key pressed deeper wins (4).
    Deeper,
    /// A code Synapse does not send.
    Other(u8),
}

impl SnapMode {
    pub const NAMES: [(&'static str, SnapMode); 5] = [
        ("last", SnapMode::Last),
        ("first", SnapMode::First),
        ("second", SnapMode::Second),
        ("neutral", SnapMode::Neutral),
        ("deeper", SnapMode::Deeper),
    ];

    pub fn code(self) -> u8 {
        match self {
            SnapMode::Last => 0,
            SnapMode::First => 1,
            SnapMode::Second => 2,
            SnapMode::Neutral => 3,
            SnapMode::Deeper => 4,
            SnapMode::Other(c) => c,
        }
    }

    pub fn from_code(c: u8) -> SnapMode {
        SnapMode::NAMES
            .iter()
            .map(|&(_, m)| m)
            .find(|m| m.code() == c)
            .unwrap_or(SnapMode::Other(c))
    }

    pub fn name(self) -> String {
        SnapMode::NAMES
            .iter()
            .find(|&&(_, m)| m == self)
            .map_or_else(|| format!("mode {}", self.code()), |(n, _)| n.to_string())
    }
}

/// Two keys Snap Tap keeps from being down together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapPair {
    pub first: u8,
    pub second: u8,
    pub mode: SnapMode,
}

/// Snap Tap (`02/27`): on or off, and up to [`MAX_PAIRS`] pairs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapTap {
    pub on: bool,
    pub pairs: Vec<SnapPair>,
}

fn on_list(f: &mut fmt::Formatter<'_>, on: bool, items: &[String]) -> fmt::Result {
    f.write_str(if on { "on" } else { "off" })?;
    if !items.is_empty() {
        write!(f, ": {}", items.join(", "))?;
    }
    Ok(())
}

impl fmt::Display for SnapTap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let items: Vec<String> = self
            .pairs
            .iter()
            .map(|p| {
                format!(
                    "{}+{} {}",
                    key_name(p.first),
                    key_name(p.second),
                    p.mode.name()
                )
            })
            .collect();
        on_list(f, self.on, &items)
    }
}

/// One key of single-key Snap Tap: a key, and the key (as the HID usage
/// it sends) it releases when pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SingleSnap {
    pub key: u8,
    pub usage: u8,
}

/// Single-key Snap Tap (`02/2c`): on or off, and up to [`MAX_PAIRS`]
/// keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SingleSnapTap {
    pub on: bool,
    pub keys: Vec<SingleSnap>,
}

impl fmt::Display for SingleSnapTap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let items: Vec<String> = self
            .keys
            .iter()
            .map(|k| format!("{}={}", key_name(k.key), usage_name(k.usage)))
            .collect();
        on_list(f, self.on, &items)
    }
}

/// Dual-key priority (`02/31`): on or off, and up to [`MAX_PAIRS`] keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DualKey {
    pub on: bool,
    pub keys: Vec<u8>,
}

impl fmt::Display for DualKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let items: Vec<String> = self.keys.iter().map(|&k| key_name(k)).collect();
        on_list(f, self.on, &items)
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// `cmd` with the size `n` keys of `record` bytes take.
fn sized(cmd: Command, n: usize, record: usize) -> Command {
    Command::new(cmd.class, cmd.id, (2 + record * n) as u8)
}

fn be16(d: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([d[at], d[at + 1]])
}

/// The records of a `02/99` or `02/9a` answer, matched to `ids` by key
/// id: each key's own result.
fn records<T>(
    cmd: Command,
    d: &[u8],
    ids: &[u8],
    record: usize,
    decode: impl Fn(&[u8]) -> T,
) -> Vec<Result<T>> {
    let recs: Vec<&[u8]> = d[2..2 + record * ids.len()].chunks(record).collect();
    ids.iter()
        .map(|&id| {
            recs.iter()
                .find(|r| r[0] == id)
                .map(|r| decode(r))
                .ok_or_else(|| Error::Unexpected {
                    cmd,
                    data: d.to_vec(),
                })
        })
        .collect()
}

/// The actuation of `ids` (at most [`ACTUATION_BATCH`]) in `profile`.
pub(crate) fn actuation_99(
    s: &mut Session,
    profile: u8,
    ids: &[u8],
) -> Result<Vec<Result<RawActuation>>> {
    assert!(!ids.is_empty() && ids.len() <= ACTUATION_BATCH);
    let cmd = sized(cmd::ACTUATION_GET, ids.len(), ACT_RECORD);
    let mut args = vec![DATA_TYPE, profile];
    for &id in ids {
        args.extend_from_slice(&[id, 0, 0, 0, 0]);
    }
    let d = s.query(cmd, &args, args.len())?;
    Ok(records(cmd, &d, ids, ACT_RECORD, |r| RawActuation {
        release: be16(r, 1),
        press: be16(r, 3),
    }))
}

pub(crate) fn set_actuation_19(
    s: &mut Session,
    profile: u8,
    keys: &[(u8, RawActuation)],
) -> Result<()> {
    assert!(!keys.is_empty() && keys.len() <= ACTUATION_BATCH);
    let mut args = vec![DATA_TYPE, profile];
    for &(id, a) in keys {
        args.push(id);
        args.extend_from_slice(&a.release.to_be_bytes());
        args.extend_from_slice(&a.press.to_be_bytes());
    }
    let cmd = sized(cmd::ACTUATION_SET, keys.len(), ACT_RECORD);
    s.command(cmd, &args).map(drop)
}

/// The rapid trigger of `ids` (at most [`RAPID_BATCH`]) in `profile`.
pub(crate) fn rapid_9a(s: &mut Session, profile: u8, ids: &[u8]) -> Result<Vec<Result<RawRapid>>> {
    assert!(!ids.is_empty() && ids.len() <= RAPID_BATCH);
    let cmd = sized(cmd::RAPID_GET, ids.len(), RAPID_RECORD);
    let mut args = vec![DATA_TYPE, profile];
    for &id in ids {
        args.extend_from_slice(&[id, 0, 0, 0, 0, 0]);
    }
    let d = s.query(cmd, &args, args.len())?;
    Ok(records(cmd, &d, ids, RAPID_RECORD, |r| RawRapid {
        on: r[1] != 0,
        release: be16(r, 2),
        press: be16(r, 4),
    }))
}

pub(crate) fn set_rapid_1a(s: &mut Session, profile: u8, keys: &[(u8, RawRapid)]) -> Result<()> {
    assert!(!keys.is_empty() && keys.len() <= RAPID_BATCH);
    let mut args = vec![DATA_TYPE, profile];
    for &(id, r) in keys {
        args.extend_from_slice(&[id, r.on as u8]);
        args.extend_from_slice(&r.release.to_be_bytes());
        args.extend_from_slice(&r.press.to_be_bytes());
    }
    let cmd = sized(cmd::RAPID_SET, keys.len(), RAPID_RECORD);
    s.command(cmd, &args).map(drop)
}

/// A `[profile, value]` read: the value byte.
fn byte(s: &mut Session, cmd: Command, profile: u8) -> Result<u8> {
    Ok(s.query(cmd, &[profile], 2)?[1])
}

pub(crate) fn continuous_a0(s: &mut Session, profile: u8) -> Result<bool> {
    byte(s, cmd::CONTINUOUS_GET, profile).map(|v| v != 0)
}

pub(crate) fn set_continuous_20(s: &mut Session, profile: u8, on: bool) -> Result<()> {
    s.command(cmd::CONTINUOUS_SET, &[profile, on as u8])
        .map(drop)
}

pub(crate) fn dead_zone_a8(s: &mut Session, profile: u8) -> Result<u8> {
    byte(s, cmd::DEAD_ZONE_GET, profile)
}

pub(crate) fn set_dead_zone_28(s: &mut Session, profile: u8, level: u8) -> Result<()> {
    s.command(cmd::DEAD_ZONE_SET, &[profile, level]).map(drop)
}

/// `[profile, n, on, items...]`: `on` and the `n` items of `width`
/// bytes, all-zero items left out. A count above [`MAX_PAIRS`] (the
/// answers' sizes hold four) or fewer items than the count is no answer:
/// a missing item would read as an empty list.
fn list_answer(cmd: Command, d: &[u8], width: usize) -> Result<(bool, Vec<&[u8]>)> {
    let n = d[1] as usize;
    if n > MAX_PAIRS || d.len() < 3 + n * width {
        return Err(Error::Unexpected {
            cmd,
            data: d.to_vec(),
        });
    }
    let items = d[3..3 + n * width]
        .chunks(width)
        .filter(|c| c.iter().any(|&b| b != 0))
        .collect();
    Ok((d[2] != 0, items))
}

pub(crate) fn snap_tap_a7(s: &mut Session, profile: u8) -> Result<SnapTap> {
    let d = s.query(cmd::SNAP_TAP_GET, &[profile], 3)?;
    let (on, items) = list_answer(cmd::SNAP_TAP_GET, &d, 3)?;
    Ok(SnapTap {
        on,
        pairs: items
            .iter()
            .map(|c| SnapPair {
                first: c[0],
                second: c[1],
                mode: SnapMode::from_code(c[2]),
            })
            .collect(),
    })
}

pub(crate) fn set_snap_tap_27(s: &mut Session, profile: u8, v: &SnapTap) -> Result<()> {
    let mut args = vec![profile, v.pairs.len() as u8, v.on as u8];
    for p in &v.pairs {
        args.extend_from_slice(&[p.first, p.second, p.mode.code()]);
    }
    s.command(cmd::SNAP_TAP_SET, &args).map(drop)
}

pub(crate) fn single_snap_ac(s: &mut Session, profile: u8) -> Result<SingleSnapTap> {
    let d = s.query(cmd::SINGLE_SNAP_GET, &[profile], 3)?;
    let (on, items) = list_answer(cmd::SINGLE_SNAP_GET, &d, 2)?;
    Ok(SingleSnapTap {
        on,
        keys: items
            .iter()
            .map(|c| SingleSnap {
                key: c[0],
                usage: c[1],
            })
            .collect(),
    })
}

pub(crate) fn set_single_snap_2c(s: &mut Session, profile: u8, v: &SingleSnapTap) -> Result<()> {
    let mut args = vec![profile, v.keys.len() as u8, v.on as u8];
    for k in &v.keys {
        args.extend_from_slice(&[k.key, k.usage]);
    }
    s.command(cmd::SINGLE_SNAP_SET, &args).map(drop)
}

pub(crate) fn dual_key_b1(s: &mut Session, profile: u8) -> Result<DualKey> {
    let d = s.query(cmd::DUAL_KEY_GET, &[profile], 3)?;
    let (on, items) = list_answer(cmd::DUAL_KEY_GET, &d, 1)?;
    Ok(DualKey {
        on,
        keys: items.iter().map(|c| c[0]).collect(),
    })
}

pub(crate) fn set_dual_key_31(s: &mut Session, profile: u8, v: &DualKey) -> Result<()> {
    // Synapse always sends four key bytes, zero after the last key.
    let mut args = vec![profile, v.keys.len() as u8, v.on as u8, 0, 0, 0, 0];
    args[3..3 + v.keys.len()].copy_from_slice(&v.keys);
    s.command(cmd::DUAL_KEY_SET, &args).map(drop)
}

// ---- the session API ------------------------------------------------------------

/// The settings, as the write-after-read rule tracks them: selector
/// `feature << 16 | profile << 8 | key id` (key 0 for the settings of a
/// whole profile).
const ACTUATION: u32 = 1;
const RAPID: u32 = 2;
const CONTINUOUS: u32 = 3;
const SNAP_TAP: u32 = 4;
const SINGLE_SNAP: u32 = 5;
const DEAD_ZONE_SEL: u32 = 6;
const DUAL_KEY: u32 = 7;

fn setting(feature: u32, profile: u8, key: u8) -> SettingKey {
    SettingKey::new(
        CapKind::Analog,
        feature << 16 | (profile as u32) << 8 | key as u32,
    )
}

/// The entry's analog capability.
fn analog(s: &Session) -> Result<(AnalogUnits, AnalogMask)> {
    let Cap::Analog {
        units, features, ..
    } = *s.need(CapKind::Analog)?
    else {
        unreachable!()
    };
    Ok((units, features))
}

/// The entry's analog features.
pub fn features(s: &Session) -> Result<AnalogMask> {
    analog(s).map(|(_, f)| f)
}

/// The keys of the connected board, for per-key lists:
/// [`keys::device_keys`] on entries that map their keys, else the keys
/// of the catalog's first key set for the product (the Tartarus Pro,
/// whose keys are not mapped yet, has one).
pub fn analog_keys(s: &mut Session) -> Result<Vec<Key>> {
    analog(s)?;
    if s.has(CapKind::Keys).is_some() {
        return keys::device_keys(s);
    }
    let product = s.info().product;
    let Some(&(.., set)) = keysets::INDEX.iter().find(|&&(p, ..)| p == product) else {
        return lacks(s, "list of its keys");
    };
    let ids = keysets::KEY_SETS[set as usize];
    Ok(Key::ALL
        .iter()
        .copied()
        .filter(|k| ids.contains(&k.id))
        .collect())
}

/// How the entry encodes key travel, as [`scale_of`] says.
pub fn scale(s: &Session) -> Result<Scale> {
    let cap = s.need(CapKind::Analog)?;
    Ok(scale_of(cap).expect("an analog capability"))
}

/// How an analog capability encodes key travel: a one-byte entry is the
/// first generation ([`Scale::V1`]), whether or not the entry maps its
/// keys (the Tartarus Pro does not yet), since every one-byte board in the
/// catalog is; [`Scale::OneByte`] is never picked. A two-byte entry goes
/// as deep as its `travel`, at most [`TWO_BYTE_MAX`].
pub fn scale_of(cap: &Cap) -> Option<Scale> {
    match cap {
        Cap::Analog {
            units: AnalogUnits::OneByte,
            ..
        } => Some(Scale::V1),
        Cap::Analog {
            units: AnalogUnits::TwoByte,
            travel,
            ..
        } => Some(Scale::TwoByte {
            max: travel.map_or(TWO_BYTE_MAX, |t| t.min(TWO_BYTE_MAX)),
        }),
        _ => None,
    }
}

fn lacks<T>(s: &Session, what: &str) -> Result<T> {
    Err(Error::Unsupported(format!(
        "{} has no {what}",
        s.info().name
    )))
}

/// Checks the entry has `bit` and `profile` is one of its slots (1 on
/// boards without onboard profiles).
fn need(s: &Session, bit: AnalogMask, what: &str, profile: u8) -> Result<()> {
    if !features(s)?.contains(bit) {
        return lacks(s, what);
    }
    let slots = match s.has(CapKind::Profiles) {
        Some(Cap::Profiles { slots }) => *slots,
        _ => 1,
    };
    if !(1..=slots).contains(&profile) {
        return invalid(format!("profile must be 1..={slots}"));
    }
    Ok(())
}

/// Checks a key id for `02/19` and `02/1a`: [`ALL_KEYS`] only on the
/// third generation.
fn check_key(scale: Scale, key: u8) -> Result<()> {
    if key == 0 {
        return invalid("key id 0 is not a key");
    }
    if key == ALL_KEYS && scale == Scale::V1 {
        return invalid("this keyboard sets the actuation of each key on its own: name a key");
    }
    Ok(())
}

/// One key's actuation, raw: `02/92` on the first generation, `02/99`
/// on the others. No checks.
fn read_actuation(s: &mut Session, scale: Scale, profile: u8, key: u8) -> Result<RawActuation> {
    if scale == Scale::V1 {
        let k = key_92(s, profile, key, Layer::Normal)?;
        return Ok(RawActuation {
            press: k.thr_l as u16,
            release: k.thr_h as u16,
        });
    }
    actuation_99(s, profile, &[key])?.remove(0)
}

/// Where `key` presses and lets go in `profile`. [`ALL_KEYS`] reads the
/// value every key was last given at once (third generation; not every
/// firmware may answer it).
pub fn actuation(s: &mut Session, profile: u8, key: u8) -> Result<Actuation> {
    need(s, AnalogMask::ACTUATION, "actuation setting", profile)?;
    let scale = scale(s)?;
    check_key(scale, key)?;
    let r = s.reading(setting(ACTUATION, profile, key), |s| {
        read_actuation(s, scale, profile, key)
    })?;
    Ok(Actuation::from_raw(scale, r))
}

/// The actuation of each of `ids` in `profile`, each key's own result:
/// [`ACTUATION_BATCH`] keys per request on the third generation, one at a
/// time on the first. Fails as a whole only on the checks.
pub fn actuations(s: &mut Session, profile: u8, ids: &[u8]) -> Result<Vec<Result<Actuation>>> {
    need(s, AnalogMask::ACTUATION, "actuation setting", profile)?;
    let scale = scale(s)?;
    for &id in ids {
        check_key(scale, id)?;
    }
    let mut out = Vec::with_capacity(ids.len());
    if scale == Scale::V1 {
        for &id in ids {
            let r = s.reading(setting(ACTUATION, profile, id), |s| {
                read_actuation(s, scale, profile, id)
            });
            out.push(r.map(|r| Actuation::from_raw(scale, r)));
        }
        return Ok(out);
    }
    for chunk in ids.chunks(ACTUATION_BATCH) {
        let got = match actuation_99(s, profile, chunk) {
            Ok(got) => got,
            Err(e) => chunk.iter().map(|_| Err(copy_error(&e))).collect(),
        };
        for (&id, r) in chunk.iter().zip(got) {
            let r = s.reading(setting(ACTUATION, profile, id), |_| r);
            out.push(r.map(|r| Actuation::from_raw(scale, r)));
        }
    }
    Ok(out)
}

/// The raw points of a write: `press`, and `release`, else 0.1 mm above
/// the press point (Synapse's presets), but not above the entry's
/// shallowest release point.
fn raw_points(scale: Scale, press: f32, release: Option<f32>) -> Result<RawActuation> {
    let press = scale.to_raw(press)?;
    let min = scale.min_release();
    let release = match release {
        Some(mm) => {
            let (_, hi) = scale.raw_range();
            let r = scale.to_raw_in(mm, min, hi, "the release point")?;
            if r >= press {
                return invalid("the release point must be above the press point (fewer mm)");
            }
            r
        }
        None => press.saturating_sub(scale.step()).max(min),
    };
    Ok(RawActuation { press, release })
}

/// Sets where `key` (or [`ALL_KEYS`]) presses in `profile`, in mm from
/// the top, and where it lets go again: `release`, else 0.1 mm above.
///
/// On the first generation the key's record is read, its first byte
/// changed and written back with the key's action; its second byte is
/// kept (what it does is not known), so `release` must be `None` there.
pub fn set_actuation(
    s: &mut Session,
    profile: u8,
    key: u8,
    press: f32,
    release: Option<f32>,
) -> Result<()> {
    need(s, AnalogMask::ACTUATION, "actuation setting", profile)?;
    let scale = scale(s)?;
    check_key(scale, key)?;
    let k = setting(ACTUATION, profile, key);
    if scale == Scale::V1 {
        if release.is_some() {
            return invalid(
                "this keyboard's second actuation byte is not understood yet; it is kept",
            );
        }
        let press = scale.to_raw(press)? as u8;
        s.may_write(k)?;
        // A read like any other: one that fails takes the setting out
        // of the ledger.
        let cur = s.reading(k, |s| key_92(s, profile, key, Layer::Normal))?;
        let new = AnalogKey {
            thr_l: press,
            ..cur.clone()
        };
        set_key_12(s, profile, key, Layer::Normal, &new)?;
        let want = RawActuation {
            press: press as u16,
            release: cur.thr_h as u16,
        };
        return s.kept(k, want, |s| read_actuation(s, scale, profile, key));
    }
    let want = raw_points(scale, press, release)?;
    s.may_write(k)?;
    set_actuation_19(s, profile, &[(key, want)])?;
    s.kept(k, want, |s| read_actuation(s, scale, profile, key))
}

/// The range rapid-trigger sensitivities take, in mm: the entry's travel.
pub fn sensitivity_range(s: &Session) -> Result<(f32, f32)> {
    Ok(scale(s)?.range())
}

/// `key`'s rapid trigger in `profile`.
pub fn rapid_trigger(s: &mut Session, profile: u8, key: u8) -> Result<RapidTrigger> {
    need(s, AnalogMask::RAPID_TRIGGER, "rapid trigger", profile)?;
    let scale = scale(s)?;
    check_key(scale, key)?;
    let r = s.reading(setting(RAPID, profile, key), |s| {
        rapid_9a(s, profile, &[key])?.remove(0)
    })?;
    Ok(RapidTrigger::from_raw(scale, r))
}

/// The rapid trigger of each of `ids` in `profile`, [`RAPID_BATCH`] keys
/// per request, each key's own result.
pub fn rapid_triggers(
    s: &mut Session,
    profile: u8,
    ids: &[u8],
) -> Result<Vec<Result<RapidTrigger>>> {
    need(s, AnalogMask::RAPID_TRIGGER, "rapid trigger", profile)?;
    let scale = scale(s)?;
    for &id in ids {
        check_key(scale, id)?;
    }
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(RAPID_BATCH) {
        let got = match rapid_9a(s, profile, chunk) {
            Ok(got) => got,
            Err(e) => chunk.iter().map(|_| Err(copy_error(&e))).collect(),
        };
        for (&id, r) in chunk.iter().zip(got) {
            let r = s.reading(setting(RAPID, profile, id), |_| r);
            out.push(r.map(|r| RapidTrigger::from_raw(scale, r)));
        }
    }
    Ok(out)
}

/// Sets `key`'s (or [`ALL_KEYS`]') rapid trigger in `profile`.
pub fn set_rapid_trigger(s: &mut Session, profile: u8, key: u8, v: &RapidTrigger) -> Result<()> {
    need(s, AnalogMask::RAPID_TRIGGER, "rapid trigger", profile)?;
    let scale = scale(s)?;
    check_key(scale, key)?;
    let (lo, hi) = scale.raw_range();
    let want = RawRapid {
        on: v.on,
        press: scale.to_raw_in(v.press, lo, hi, "the sensitivity")?,
        release: scale.to_raw_in(v.release, lo, hi, "the sensitivity")?,
    };
    let k = setting(RAPID, profile, key);
    s.may_write(k)?;
    set_rapid_1a(s, profile, &[(key, want)])?;
    s.kept(k, want, |s| rapid_9a(s, profile, &[key])?.remove(0))
}

/// Whether rapid trigger stays active all the way up the key
/// (`02/a0`), in `profile`.
pub fn continuous_rapid_trigger(s: &mut Session, profile: u8) -> Result<bool> {
    need(
        s,
        AnalogMask::CONTINUOUS_RAPID_TRIGGER,
        "continuous rapid trigger",
        profile,
    )?;
    s.reading(setting(CONTINUOUS, profile, 0), |s| {
        continuous_a0(s, profile)
    })
}

pub fn set_continuous_rapid_trigger(s: &mut Session, profile: u8, on: bool) -> Result<()> {
    need(
        s,
        AnalogMask::CONTINUOUS_RAPID_TRIGGER,
        "continuous rapid trigger",
        profile,
    )?;
    let k = setting(CONTINUOUS, profile, 0);
    s.may_write(k)?;
    set_continuous_20(s, profile, on)?;
    s.kept(k, on, |s| continuous_a0(s, profile))
}

/// Checks a list of key ids: at most [`MAX_PAIRS`], none 0, none twice.
fn check_keys(ids: &[u8], what: &str) -> Result<()> {
    if ids.len() > MAX_PAIRS {
        return invalid(format!("at most {MAX_PAIRS} {what}"));
    }
    if ids.contains(&0) {
        return invalid("key id 0 is not a key");
    }
    if ids
        .iter()
        .enumerate()
        .any(|(i, k)| ids[i + 1..].contains(k))
    {
        return invalid("a key can only be named once");
    }
    Ok(())
}

pub fn snap_tap(s: &mut Session, profile: u8) -> Result<SnapTap> {
    need(s, AnalogMask::SNAP_TAP, "Snap Tap", profile)?;
    s.reading(setting(SNAP_TAP, profile, 0), |s| snap_tap_a7(s, profile))
}

/// Sets Snap Tap in `profile`: on or off, and its pairs (each key in one
/// pair at most).
pub fn set_snap_tap(s: &mut Session, profile: u8, v: &SnapTap) -> Result<()> {
    need(s, AnalogMask::SNAP_TAP, "Snap Tap", profile)?;
    let ids: Vec<u8> = v.pairs.iter().flat_map(|p| [p.first, p.second]).collect();
    if v.pairs.len() > MAX_PAIRS {
        return invalid(format!("at most {MAX_PAIRS} Snap Tap pairs"));
    }
    check_pairs(&ids)?;
    if v.on && v.pairs.is_empty() {
        return invalid("Snap Tap needs at least one pair");
    }
    let k = setting(SNAP_TAP, profile, 0);
    s.may_write(k)?;
    set_snap_tap_27(s, profile, v)?;
    s.kept(k, v.clone(), |s| snap_tap_a7(s, profile))
}

/// The keys of Snap Tap pairs: none 0, none twice.
fn check_pairs(ids: &[u8]) -> Result<()> {
    if ids.contains(&0) {
        return invalid("key id 0 is not a key");
    }
    if ids
        .iter()
        .enumerate()
        .any(|(i, k)| ids[i + 1..].contains(k))
    {
        return invalid("a key can only be in one pair");
    }
    Ok(())
}

/// Single-key Snap Tap shares its feature bit with Snap Tap: Synapse
/// offers it on every board with Snap Tap but the Huntsman V3 Pro Mini, which may answer "not supported".
pub fn single_snap_tap(s: &mut Session, profile: u8) -> Result<SingleSnapTap> {
    need(s, AnalogMask::SNAP_TAP, "Snap Tap", profile)?;
    s.reading(setting(SINGLE_SNAP, profile, 0), |s| {
        single_snap_ac(s, profile)
    })
}

pub fn set_single_snap_tap(s: &mut Session, profile: u8, v: &SingleSnapTap) -> Result<()> {
    need(s, AnalogMask::SNAP_TAP, "Snap Tap", profile)?;
    let ids: Vec<u8> = v.keys.iter().map(|k| k.key).collect();
    check_keys(&ids, "single-key Snap Tap keys")?;
    if v.keys.iter().any(|k| k.usage == 0) {
        return invalid("each key needs the key it releases");
    }
    if v.on && v.keys.is_empty() {
        return invalid("single-key Snap Tap needs at least one key");
    }
    let k = setting(SINGLE_SNAP, profile, 0);
    s.may_write(k)?;
    set_single_snap_2c(s, profile, v)?;
    s.kept(k, v.clone(), |s| single_snap_ac(s, profile))
}

/// The raw bottom dead zone levels the entry takes, shallow to deep:
/// only these, not the numbers between them.
pub fn dead_zone_levels(s: &Session) -> Result<&'static [u8]> {
    match *s.need(CapKind::Analog)? {
        Cap::Analog {
            dead_zone: Some(r), ..
        } => Ok(r),
        _ => lacks(s, "bottom dead zone"),
    }
}

/// The bottom dead zone level in `profile` (`02/a8`).
pub fn dead_zone(s: &mut Session, profile: u8) -> Result<u8> {
    need(s, AnalogMask::DEAD_ZONE, "bottom dead zone", profile)?;
    s.reading(setting(DEAD_ZONE_SEL, profile, 0), |s| {
        dead_zone_a8(s, profile)
    })
}

/// `levels` as `3, 5, 8`.
pub fn level_list(levels: &[u8]) -> String {
    let words: Vec<String> = levels.iter().map(u8::to_string).collect();
    words.join(", ")
}

/// Sets the bottom dead zone to one of [`dead_zone_levels`].
pub fn set_dead_zone(s: &mut Session, profile: u8, level: u8) -> Result<()> {
    need(s, AnalogMask::DEAD_ZONE, "bottom dead zone", profile)?;
    let levels = dead_zone_levels(s)?;
    if !levels.contains(&level) {
        return invalid(format!("dead zone must be one of {}", level_list(levels)));
    }
    let k = setting(DEAD_ZONE_SEL, profile, 0);
    s.may_write(k)?;
    set_dead_zone_28(s, profile, level)?;
    s.kept(k, level, |s| dead_zone_a8(s, profile))
}

pub fn dual_key(s: &mut Session, profile: u8) -> Result<DualKey> {
    need(
        s,
        AnalogMask::DUAL_KEY_PRIORITY,
        "dual-key priority",
        profile,
    )?;
    s.reading(setting(DUAL_KEY, profile, 0), |s| dual_key_b1(s, profile))
}

pub fn set_dual_key(s: &mut Session, profile: u8, v: &DualKey) -> Result<()> {
    need(
        s,
        AnalogMask::DUAL_KEY_PRIORITY,
        "dual-key priority",
        profile,
    )?;
    check_keys(&v.keys, "dual-key priority keys")?;
    let k = setting(DUAL_KEY, profile, 0);
    s.may_write(k)?;
    set_dual_key_31(s, profile, v)?;
    s.kept(k, v.clone(), |s| dual_key_b1(s, profile))
}

/// The dump: profile 1's settings, and for the per-key ones key A (id
/// 31, on keypads too).
pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Cap::Analog { features: f, .. } = *cap else {
        return;
    };
    const A: u8 = 31;
    if f.contains(AnalogMask::ACTUATION) {
        out.read(s, "actuation a (31)", |s| {
            actuation(s, 1, A).map(|a| a.to_string())
        });
    }
    if f.contains(AnalogMask::RAPID_TRIGGER) {
        out.read(s, "rapid trigger a (31)", |s| {
            rapid_trigger(s, 1, A).map(|r| r.to_string())
        });
    }
    if f.contains(AnalogMask::CONTINUOUS_RAPID_TRIGGER) {
        out.read(s, "continuous rapid trigger", |s| {
            continuous_rapid_trigger(s, 1).map(|on| if on { "on" } else { "off" }.into())
        });
    }
    if f.contains(AnalogMask::SNAP_TAP) {
        out.read(s, "snap tap", |s| snap_tap(s, 1).map(|v| v.to_string()));
        out.read(s, "single-key snap tap", |s| {
            single_snap_tap(s, 1).map(|v| v.to_string())
        });
    }
    if f.contains(AnalogMask::DEAD_ZONE) {
        out.read(s, "bottom dead zone", |s| {
            dead_zone(s, 1).map(|v| v.to_string())
        });
    }
    if f.contains(AnalogMask::DUAL_KEY_PRIORITY) {
        out.read(s, "dual-key priority", |s| {
            dual_key(s, 1).map(|v| v.to_string())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing;
    use crate::catalog::{by_pid, DeviceInfo};
    use crate::io::fake::FakeDevice;

    /// Huntsman V3 HE Magnetic Mini 65%: every feature, two bytes, five
    /// profiles.
    fn he() -> &'static DeviceInfo {
        by_pid(0x02e4).unwrap()
    }

    /// Huntsman V2 Analog: the first generation.
    fn v1() -> &'static DeviceInfo {
        by_pid(0x0266).unwrap()
    }

    fn session(info: &'static DeviceInfo) -> (Session, FakeDevice) {
        let fake = testing::fake();
        (testing::session(info, &fake), fake)
    }

    /// A request as the fake's log prints it, `args` padded to `size`.
    fn line(head: &str, args: &[u8], size: usize) -> String {
        let mut a = args.to_vec();
        a.resize(size, 0);
        let hex: String = a.iter().map(|b| format!("{b:02x}")).collect();
        format!("{head} n={size} {hex}")
    }

    #[test]
    fn scales_convert_millimetres() {
        let two = Scale::TwoByte { max: TWO_BYTE_MAX };
        assert_eq!(two.to_raw(1.2).unwrap(), 19656);
        assert_eq!(two.to_raw(0.1).unwrap(), 1638);
        assert_eq!(two.to_raw(4.0).unwrap(), 65520);
        assert!(two.to_raw(0.05).is_err() && two.to_raw(4.1).is_err());
        assert!(two.to_raw(f32::NAN).is_err());
        assert_eq!(format_mm(two.to_mm(19656)), "1.2");
        assert_eq!(format_mm(two.to_mm(4914)), "0.3");
        assert_eq!(two.range(), (0.1, 4.0));
        // Synapse's presets.
        for (mm, raw) in [(0.3, 4914), (1.0, 16380), (2.5, 40950), (3.0, 49140)] {
            assert_eq!(two.to_raw(mm).unwrap(), raw);
        }
        let one = Scale::OneByte;
        assert_eq!(one.to_raw(1.5).unwrap(), 106);
        assert_eq!(one.to_raw(3.6).unwrap(), 255);
        let v1 = Scale::V1;
        assert_eq!(v1.to_raw(1.5).unwrap(), 0);
        assert_eq!(v1.to_raw(3.6).unwrap(), 255);
        assert_eq!(v1.to_raw(2.4).unwrap(), 109);
        assert_eq!(format_mm(v1.to_mm(109)), "2.4");
        assert!(v1.to_raw(1.4).is_err());
        for (mm, s) in [(4.0, "4.0"), (0.25, "0.25"), (1.0, "1.0"), (2.554, "2.55")] {
            assert_eq!(format_mm(mm), s);
        }
    }

    #[test]
    fn actuation_reads_and_writes_two_bytes() {
        let (mut s, fake) = session(he());
        // Release 1.1 mm, press 1.2 mm.
        fake.answer(0x02, 0x99, &[0, 1, 31, 0x46, 0x62, 0x4c, 0xc8]);
        assert!(matches!(
            set_actuation(&mut s, 1, 31, 2.0, None),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        let a = actuation(&mut s, 1, 31).unwrap();
        assert_eq!(a.to_string(), "1.2 mm (release 1.1 mm)");
        assert_eq!(fake.sent_lines(), [line("02/99 [new]", &[0, 1, 31], 7)]);

        fake.clear_log();
        fake.remember_writes(true);
        // The release point goes 0.1 mm above the press point.
        set_actuation(&mut s, 1, 31, 2.0, None).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                line("02/19 [new]", &[0, 1, 31, 0x79, 0x92, 0x7f, 0xf8], 7),
                line("02/99 [new]", &[0, 1, 31], 7),
            ]
        );
        // Or where it is asked for; never above the shallowest one.
        fake.clear_log();
        set_actuation(&mut s, 1, 31, 2.0, Some(0.5)).unwrap();
        set_actuation(&mut s, 1, 31, 0.1, None).unwrap();
        let sent = fake.sent_lines();
        assert_eq!(
            sent[0],
            line("02/19 [new]", &[0, 1, 31, 0x1f, 0xfe, 0x7f, 0xf8], 7)
        );
        assert_eq!(
            sent[2],
            line("02/19 [new]", &[0, 1, 31, 0x01, 0x00, 0x06, 0x66], 7)
        );
        // Values the board does not take are refused before sending.
        fake.clear_log();
        for (press, release) in [(4.5, None), (0.0, None), (2.0, Some(2.0)), (2.0, Some(0.0))] {
            assert!(matches!(
                set_actuation(&mut s, 1, 31, press, release),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(matches!(
            actuation(&mut s, 6, 31),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn actuation_of_every_key_at_once() {
        let (mut s, fake) = session(he());
        fake.remember_writes(true);
        actuation(&mut s, 2, ALL_KEYS).unwrap();
        set_actuation(&mut s, 2, ALL_KEYS, 1.5, None).unwrap();
        assert_eq!(
            fake.sent_lines()[1],
            line("02/19 [new]", &[0, 2, 0xff, 0x59, 0x94, 0x5f, 0xfa], 7)
        );
        // The first generation sets each key on its own.
        let (mut s, fake) = session(v1());
        assert!(matches!(
            actuation(&mut s, 1, ALL_KEYS),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn low_profile_keys_go_two_point_eight_mm_deep() {
        let (mut s, fake) = session(by_pid(0x02e6).unwrap());
        assert_eq!(scale(&s).unwrap(), Scale::TwoByte { max: 45864 });
        assert_eq!(scale(&s).unwrap().range(), (0.1, 2.8));
        assert_eq!(sensitivity_range(&s).unwrap(), (0.1, 2.8));
        // Deeper points are refused before anything is sent.
        let deep = RapidTrigger {
            on: true,
            press: 2.9,
            release: 0.5,
        };
        for r in [
            set_actuation(&mut s, 1, 31, 2.9, None),
            set_actuation(&mut s, 1, ALL_KEYS, 3.5, None),
            set_rapid_trigger(&mut s, 1, 31, &deep),
        ] {
            assert!(matches!(r, Err(Error::InvalidArgument(_))), "{r:?}");
        }
        assert!(fake.sent().is_empty());
        // 2.8 mm is the bottom: 45864 raw, released at 44226.
        fake.remember_writes(true);
        actuation(&mut s, 1, 31).unwrap();
        set_actuation(&mut s, 1, 31, 2.8, None).unwrap();
        assert_eq!(
            fake.sent_lines()[1],
            line("02/19 [new]", &[0, 1, 31, 0xac, 0xc2, 0xb3, 0x28], 7)
        );
        // Boards whose travel is 65535 stop at 4.0 mm like the others.
        let (s, _) = session(by_pid(0x02cf).unwrap());
        assert_eq!(scale(&s).unwrap(), Scale::TwoByte { max: TWO_BYTE_MAX });
        let (s, _) = session(he());
        assert_eq!(scale(&s).unwrap().range(), (0.1, 4.0));
    }

    #[test]
    fn actuations_go_fifteen_keys_per_request() {
        // The fake echoes each request, so every key reads 0.
        let (mut s, fake) = session(he());
        let ids: Vec<u8> = (1..=20).collect();
        let got = actuations(&mut s, 3, &ids).unwrap();
        assert_eq!(got.len(), 20);
        assert!(got.iter().all(|r| r.as_ref().unwrap().press == 0.0));
        let mut first = vec![0, 3];
        for id in 1..=15 {
            first.extend_from_slice(&[id, 0, 0, 0, 0]);
        }
        let mut second = vec![0, 3];
        for id in 16..=20 {
            second.extend_from_slice(&[id, 0, 0, 0, 0]);
        }
        assert_eq!(
            fake.sent_lines(),
            [
                line("02/99 [new]", &first, 77),
                line("02/99 [new]", &second, 27)
            ]
        );
        for &id in &ids {
            assert!(s.ledger().has(setting(ACTUATION, 3, id)));
        }
        // A key without its record fails alone.
        fake.answer(0x02, 0x99, &[0, 3, 31, 0, 1, 0, 2, 0, 0, 0, 0, 0]);
        let got = actuations(&mut s, 3, &[31, 32]).unwrap();
        let want = RawActuation {
            press: 2,
            release: 1,
        };
        assert_eq!(
            *got[0].as_ref().unwrap(),
            Actuation::from_raw(Scale::TwoByte { max: TWO_BYTE_MAX }, want)
        );
        assert!(matches!(got[1], Err(Error::Unexpected { .. })));
        assert!(!s.ledger().has(setting(ACTUATION, 3, 32)));
    }

    #[test]
    fn tartarus_pro_is_first_generation_without_a_key_mapping() {
        // One byte and no Keys capability: still 02/92 and 02/12.
        let (mut s, fake) = session(by_pid(0x0244).unwrap());
        assert_eq!(scale(&s).unwrap(), Scale::V1);
        fake.answer(0x02, 0x92, &[1, 31, 0, 0x50, 0x40, 2, 2, 0, 0x04]);
        let a = actuation(&mut s, 1, 31).unwrap();
        assert_eq!(a.to_string(), "2.16 mm (release 2.03 mm)");
        assert_eq!(fake.sent_lines(), [line("02/92 [new]", &[1, 31, 0], 10)]);
        fake.clear_log();
        fake.remember_writes(true);
        set_actuation(&mut s, 1, 31, 2.4, None).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                line("02/92 [new]", &[1, 31, 0], 10),
                line("02/12 [new]", &[1, 31, 0, 0x6d, 0x40, 2, 2, 0, 0x04], 10),
                line("02/92 [new]", &[1, 31, 0], 10),
            ]
        );
        fake.clear_log();
        assert!(matches!(
            set_actuation(&mut s, 1, ALL_KEYS, 2.4, None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_actuation(&mut s, 1, 31, 1.0, None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        // Its keys come from the catalog's key set, without a request.
        let keys = analog_keys(&mut s).unwrap();
        assert_eq!(keys.len(), 20);
        assert!(keys.iter().any(|k| k.id == 31));
        assert!(fake.sent().is_empty());
        // The dump reads key A with 02/92.
        let cap = s.has(CapKind::Analog).unwrap();
        let mut out = Readings::default();
        dump(&mut s, cap, &mut out);
        assert!(out.items[0].value.is_ok());
        assert_eq!(fake.sent_lines(), [line("02/92 [new]", &[1, 31, 0], 10)]);
    }

    #[test]
    fn first_generation_actuation_is_in_the_key_record() {
        let (mut s, fake) = session(v1());
        fake.answer(0x02, 0x92, &[1, 31, 0, 0x50, 0x40, 2, 2, 0, 0x04]);
        let a = actuation(&mut s, 1, 31).unwrap();
        assert_eq!(a.to_string(), "2.16 mm (release 2.03 mm)");
        assert_eq!(fake.sent_lines(), [line("02/92 [new]", &[1, 31, 0], 10)]);
        fake.clear_log();
        fake.remember_writes(true);
        // The action and the second byte stay as they are.
        set_actuation(&mut s, 1, 31, 2.4, None).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                line("02/92 [new]", &[1, 31, 0], 10),
                line("02/12 [new]", &[1, 31, 0, 0x6d, 0x40, 2, 2, 0, 0x04], 10),
                line("02/92 [new]", &[1, 31, 0], 10),
            ]
        );
        fake.clear_log();
        assert!(matches!(
            set_actuation(&mut s, 1, 31, 2.4, Some(2.0)),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_actuation(&mut s, 1, 31, 1.0, None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        // No rapid trigger or Snap Tap on these boards.
        assert!(matches!(
            rapid_trigger(&mut s, 1, 31),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(snap_tap(&mut s, 1), Err(Error::Unsupported(_))));
    }

    #[test]
    fn rapid_trigger_per_key() {
        let (mut s, fake) = session(he());
        fake.answer(0x02, 0x9a, &[0, 1, 31, 1, 0x13, 0x32, 0x13, 0x32]);
        let r = rapid_trigger(&mut s, 1, 31).unwrap();
        assert_eq!(r.to_string(), "on, press 0.3 mm, release 0.3 mm");
        assert_eq!(fake.sent_lines(), [line("02/9a [new]", &[0, 1, 31], 8)]);
        fake.clear_log();
        fake.remember_writes(true);
        let new = RapidTrigger {
            on: true,
            press: 0.2,
            release: 0.5,
        };
        set_rapid_trigger(&mut s, 1, 31, &new).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                line("02/1a [new]", &[0, 1, 31, 1, 0x1f, 0xfe, 0x0c, 0xcc], 8),
                line("02/9a [new]", &[0, 1, 31], 8),
            ]
        );
        fake.clear_log();
        let bad = RapidTrigger { press: 0.0, ..new };
        assert!(set_rapid_trigger(&mut s, 1, 31, &bad).is_err());
        assert!(fake.sent().is_empty());
        // Thirteen keys per read.
        let ids: Vec<u8> = (1..=14).collect();
        assert_eq!(rapid_triggers(&mut s, 1, &ids).unwrap().len(), 14);
        let sizes: Vec<u8> = fake.sent().iter().map(|r| r.size).collect();
        assert_eq!(sizes, [2 + 6 * 13, 2 + 6]);
    }

    #[test]
    fn profile_wide_settings() {
        let (mut s, fake) = session(he());
        fake.answer(0x02, 0xa0, &[1, 1]);
        fake.answer(0x02, 0xa8, &[1, 5]);
        assert!(continuous_rapid_trigger(&mut s, 1).unwrap());
        assert_eq!(dead_zone(&mut s, 1).unwrap(), 5);
        fake.remember_writes(true);
        set_continuous_rapid_trigger(&mut s, 1, false).unwrap();
        // Only the listed levels, not the numbers between them; nothing
        // is sent for one that is not listed.
        let before = fake.sent_lines().len();
        for bad in [2, 4, 6, 7, 9] {
            assert!(matches!(
                set_dead_zone(&mut s, 1, bad),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert_eq!(fake.sent_lines().len(), before);
        set_dead_zone(&mut s, 1, 8).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "02/a0 [new] n=2 0100",
                "02/a8 [new] n=2 0100",
                "02/20 [new] n=2 0100",
                "02/a0 [new] n=2 0100",
                "02/28 [new] n=2 0108",
                "02/a8 [new] n=2 0100",
            ]
        );
        // The low-profile board has levels of its own.
        let (mut lp, lp_fake) = session(by_pid(0x02e6).unwrap());
        assert_eq!(dead_zone_levels(&lp).unwrap(), [10, 12, 14]);
        for bad in [11, 13] {
            assert!(matches!(
                set_dead_zone(&mut lp, 1, bad),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(lp_fake.sent().is_empty());
        assert_eq!(dead_zone_levels(&s).unwrap(), [3, 5, 8]);
        assert_eq!(level_list(&[3, 5, 8]), "3, 5, 8");
    }

    #[test]
    fn snap_tap_pairs() {
        let (mut s, fake) = session(he());
        fake.answer(0x02, 0xa7, &[1, 1, 1, 31, 33, 0]);
        assert_eq!(snap_tap(&mut s, 1).unwrap().to_string(), "on: a+d last");
        assert_eq!(fake.sent_lines(), [line("02/a7 [new]", &[1], 15)]);
        fake.clear_log();
        fake.remember_writes(true);
        let pair = |first, second, mode| SnapPair {
            first,
            second,
            mode,
        };
        let v = SnapTap {
            on: true,
            pairs: vec![
                pair(31, 33, SnapMode::Deeper),
                pair(18, 32, SnapMode::Neutral),
            ],
        };
        set_snap_tap(&mut s, 1, &v).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                line("02/27 [new]", &[1, 2, 1, 31, 33, 4, 18, 32, 3], 15),
                line("02/a7 [new]", &[1], 15),
            ]
        );
        assert_eq!(
            snap_tap(&mut s, 1).unwrap().to_string(),
            "on: a+d deeper, w+s neutral"
        );
        fake.clear_log();
        let twice = SnapTap {
            on: true,
            pairs: vec![pair(31, 33, SnapMode::Last), pair(33, 18, SnapMode::Last)],
        };
        let five = SnapTap {
            on: true,
            pairs: (1..=5).map(|k| pair(k, k + 10, SnapMode::Last)).collect(),
        };
        let none = SnapTap {
            on: true,
            pairs: vec![],
        };
        for bad in [twice, five, none] {
            assert!(matches!(
                set_snap_tap(&mut s, 1, &bad),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(fake.sent().is_empty());
        // Off with no pairs is fine.
        set_snap_tap(&mut s, 1, &SnapTap::default()).unwrap();
        assert_eq!(fake.sent_lines()[0], line("02/27 [new]", &[1], 15));
    }

    #[test]
    fn single_key_snap_tap_and_dual_key_priority() {
        let (mut s, fake) = session(he());
        fake.answer(0x02, 0xac, &[1, 1, 1, 31, 0x07]);
        fake.answer(0x02, 0xb1, &[1, 2, 1, 31, 33, 0, 0]);
        assert_eq!(single_snap_tap(&mut s, 1).unwrap().to_string(), "on: a=d");
        assert_eq!(dual_key(&mut s, 1).unwrap().to_string(), "on: a, d");
        fake.remember_writes(true);
        fake.clear_log();
        let single = SingleSnapTap {
            on: true,
            keys: vec![SingleSnap {
                key: 33,
                usage: 0x04,
            }],
        };
        set_single_snap_tap(&mut s, 1, &single).unwrap();
        let dual = DualKey {
            on: false,
            keys: vec![18, 32],
        };
        set_dual_key(&mut s, 1, &dual).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                line("02/2c [new]", &[1, 1, 1, 33, 0x04], 11),
                line("02/ac [new]", &[1], 11),
                line("02/31 [new]", &[1, 2, 0, 18, 32], 7),
                line("02/b1 [new]", &[1], 7),
            ]
        );
        fake.clear_log();
        let five = DualKey {
            on: true,
            keys: vec![1, 2, 3, 4, 5],
        };
        assert!(set_dual_key(&mut s, 1, &five).is_err());
        let no_usage = SingleSnapTap {
            on: true,
            keys: vec![SingleSnap { key: 33, usage: 0 }],
        };
        assert!(set_single_snap_tap(&mut s, 1, &no_usage).is_err());
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn a_list_shorter_than_its_count_is_no_read() {
        let (mut s, fake) = session(he());
        // One record declared, none sent: not "off with no pairs".
        fake.answer_exact(0x02, 0xa7, &[1, 1, 0]);
        fake.answer_exact(0x02, 0xac, &[1, 1, 0, 31]);
        fake.answer_exact(0x02, 0xb1, &[1, 2, 0, 31]);
        assert!(matches!(snap_tap(&mut s, 1), Err(Error::Unexpected { .. })));
        assert!(matches!(
            single_snap_tap(&mut s, 1),
            Err(Error::Unexpected { .. })
        ));
        assert!(matches!(dual_key(&mut s, 1), Err(Error::Unexpected { .. })));
        // So no write is allowed.
        assert!(matches!(
            set_snap_tap(&mut s, 1, &SnapTap::default()),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_dual_key(&mut s, 1, &DualKey::default()),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        // A count above four.
        fake.answer(0x02, 0xb1, &[1, 5, 1, 1, 2, 3, 4]);
        assert!(matches!(dual_key(&mut s, 1), Err(Error::Unexpected { .. })));
        // After a good read, a cut answer does not verify a clear the
        // device ignored.
        fake.answer(0x02, 0xa7, &[1, 1, 1, 31, 33, 0]);
        snap_tap(&mut s, 1).unwrap();
        fake.answer_exact(0x02, 0xa7, &[1, 1, 0]);
        assert!(set_snap_tap(&mut s, 1, &SnapTap::default()).is_err());
        // A full empty list still reads.
        fake.answer_exact(0x02, 0xa7, &[1, 0, 0]);
        assert_eq!(snap_tap(&mut s, 1).unwrap(), SnapTap::default());
    }

    #[test]
    fn features_come_from_the_entry() {
        // Reclusa X Mini: Snap Tap and dual-key priority only.
        let (mut s, fake) = session(by_pid(0x02e3).unwrap());
        assert!(matches!(
            actuation(&mut s, 1, 31),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(dead_zone(&mut s, 1), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
        snap_tap(&mut s, 1).unwrap();
        dual_key(&mut s, 1).unwrap();
        // Boards without analog keys have none of it.
        let (mut s, _) = session(&testing::TEST_KBD);
        assert!(matches!(
            continuous_rapid_trigger(&mut s, 1),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn dump_reads_profile_one() {
        let (mut s, fake) = session(he());
        let cap = s.has(CapKind::Analog).unwrap();
        let mut out = Readings::default();
        dump(&mut s, cap, &mut out);
        let names: Vec<&str> = out.items.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "actuation a (31)",
                "rapid trigger a (31)",
                "continuous rapid trigger",
                "snap tap",
                "single-key snap tap",
                "bottom dead zone",
                "dual-key priority",
            ]
        );
        assert!(out
            .items
            .iter()
            .all(|r| r.value.is_ok() && r.frames.len() == 2));
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }
}
