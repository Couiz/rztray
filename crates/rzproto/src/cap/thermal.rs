//! Laptop fans and performance modes (class 0d, "Thermal").
//!
//! Only what the firmware holds: the performance mode of each fan and
//! whether it runs automatically or at a fixed speed (`0d/02`), that
//! fixed speed (`0d/01`), the custom mode's CPU and GPU levels (`0d/07`)
//! and the GPU mode (`0d/09`), with their reads, plus the measured fan
//! speed (`0d/88`). Synapse's smart fan curve is software (a timer that
//! writes `0d/01` from host temperatures), so it is not here
//! (docs/devices.md, "Not done, by design").
//!
//! Every laptop is untested: each write needs a successful read of its
//! setting first and is read back afterwards (docs/protocol.md, section 5).
//!
//! Layout: docs/protocol.md section 3.16. Selectors of [`SettingKey`]: 0 the
//! mode and fan control of every fan, 1 the fixed fan speeds, 2 the
//! custom levels, 3 the GPU mode.

use std::fmt;

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, PerfMode, Span};
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const FAN_SPEED_SET: Command = Command::new(0x0d, 0x01, 3);
    pub const FAN_MODE_SET: Command = Command::new(0x0d, 0x02, 4);
    pub const LEVEL_SET: Command = Command::new(0x0d, 0x07, 3);
    pub const GPU_SET: Command = Command::new(0x0d, 0x09, 2);
    pub const FAN_IDS: Command = Command::new(0x0d, 0x80, 80);
    pub const FAN_SPEED_GET: Command = Command::new(0x0d, 0x81, 3);
    pub const FAN_MODE_GET: Command = Command::new(0x0d, 0x82, 4);
    pub const LEVEL_GET: Command = Command::new(0x0d, 0x87, 3);
    pub const FAN_CURRENT: Command = Command::new(0x0d, 0x88, 3);
    pub const GPU_GET: Command = Command::new(0x0d, 0x89, 2);
}

/// The first argument of every fan command: a profile, always 1.
const CLASS: u8 = 0x01;
/// The fan ids the custom levels go to: the CPU and the GPU fan.
const CPU: u8 = 0x01;
const GPU: u8 = 0x02;
/// Synapse waits this long after each `0d/02`.
const SETTLE_MS: u64 = 200;
/// Fan speeds are sent and read in hundreds of rpm.
pub const RPM_STEP: u16 = 100;

/// The mode bytes of `0d/02` (Synapse's UI enum).
pub mod mode {
    pub const BALANCED: u8 = 0;
    pub const GAMING: u8 = 1;
    pub const PERFORMANCE: u8 = 2;
    pub const BATTERY_SAVER: u8 = 3;
    pub const CUSTOM: u8 = 4;
    pub const SILENT: u8 = 5;
    /// Balanced on battery: what Synapse sends for balanced on battery on
    /// some models. Read only here.
    pub const BALANCED_BATTERY: u8 = 6;
    pub const HYPERBOOST: u8 = 7;
}

/// Mode words and the byte each stands for: the catalog's names and the
/// other names Synapse uses for the same byte.
const MODE_WORDS: &[(&str, u8)] = &[
    ("balanced", mode::BALANCED),
    ("gaming", mode::GAMING),
    ("turbo", mode::GAMING),
    ("creator", mode::PERFORMANCE),
    ("performance", mode::PERFORMANCE),
    ("battery-saver", mode::BATTERY_SAVER),
    ("low-power", mode::BATTERY_SAVER),
    ("custom", mode::CUSTOM),
    ("silent", mode::SILENT),
    ("hyperboost", mode::HYPERBOOST),
];

/// The entry's mode `word` names: its own name, or another name of the
/// same byte (`turbo` for `gaming`, `performance` for `creator`...).
pub fn find_mode(modes: &[PerfMode], word: &str) -> Option<PerfMode> {
    let word = word.to_ascii_lowercase();
    if let Some(m) = modes.iter().find(|m| m.name == word) {
        return Some(*m);
    }
    let (_, id) = MODE_WORDS.iter().find(|(w, _)| *w == word)?;
    modes.iter().find(|m| m.id == *id).copied()
}

/// The name of mode byte `id`: the entry's, else Synapse's.
pub fn mode_name(modes: &[PerfMode], id: u8) -> String {
    if let Some(m) = modes.iter().find(|m| m.id == id) {
        return m.name.into();
    }
    match id {
        mode::BALANCED_BATTERY => "balanced (battery)".into(),
        _ => match MODE_WORDS.iter().find(|(_, b)| *b == id) {
            Some((w, _)) => (*w).into(),
            None => format!("mode {id}"),
        },
    }
}

/// One fan's performance mode and control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanMode {
    pub fan: u8,
    /// The `0d/02` mode byte ([`mode`]).
    pub mode: u8,
    /// A fixed speed (`0d/01`) instead of automatic control.
    pub manual: bool,
}

/// The mode and control of every fan the laptop lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Perf {
    pub fans: Vec<FanMode>,
}

impl Perf {
    /// The mode, when every fan is in the same one.
    pub fn mode(&self) -> Option<u8> {
        let first = self.fans.first()?.mode;
        self.fans.iter().all(|f| f.mode == first).then_some(first)
    }

    /// Whether the fans run at a fixed speed, when they all agree.
    pub fn manual(&self) -> Option<bool> {
        let first = self.fans.first()?.manual;
        self.fans.iter().all(|f| f.manual == first).then_some(first)
    }

    /// `balanced`, or each fan's mode when they differ.
    pub fn describe_mode(&self, modes: &[PerfMode]) -> String {
        match self.mode() {
            Some(m) => mode_name(modes, m),
            None => self
                .fans
                .iter()
                .map(|f| format!("{} (fan {})", mode_name(modes, f.mode), f.fan))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    /// `auto`, `manual`, or each fan's when they differ.
    pub fn describe_control(&self) -> String {
        let word = |m: bool| if m { "manual" } else { "auto" };
        match self.manual() {
            Some(m) => word(m).into(),
            None => self
                .fans
                .iter()
                .map(|f| format!("{} (fan {})", word(f.manual), f.fan))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

/// How the fans are driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanControl {
    /// The firmware drives them for the performance mode.
    Auto,
    /// A fixed speed, in rpm: a multiple of [`RPM_STEP`] within the
    /// entry's range.
    Manual(u16),
}

/// A fan speed, in rpm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanSpeed {
    pub fan: u8,
    pub rpm: u16,
}

/// A custom-mode level: CPU boost or GPU wattage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    Medium,
    High,
    Extreme,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Low, Level::Medium, Level::High, Level::Extreme];

    pub fn byte(self) -> u8 {
        self as u8
    }

    pub fn from_byte(b: u8) -> Option<Level> {
        Level::ALL.get(b as usize).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
            Level::Extreme => "extreme",
        }
    }

    /// A name, or its byte `0..3`.
    pub fn parse(s: &str) -> Option<Level> {
        let s = s.to_ascii_lowercase();
        Level::ALL
            .into_iter()
            .find(|l| l.name() == s)
            .or_else(|| s.parse().ok().and_then(Level::from_byte))
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The custom mode's CPU boost and GPU wattage levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomLevels {
    pub cpu: Level,
    pub gpu: Level,
}

impl fmt::Display for CustomLevels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cpu {}, gpu {}", self.cpu, self.gpu)
    }
}

/// Which GPU drives the display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuMode {
    /// Switchable graphics (NVIDIA Optimus).
    Optimus,
    /// The discrete GPU only.
    Dgpu,
    /// A value this crate does not know, as read.
    Other(u8),
}

impl GpuMode {
    pub fn byte(self) -> u8 {
        match self {
            GpuMode::Optimus => 0,
            GpuMode::Dgpu => 1,
            GpuMode::Other(b) => b,
        }
    }

    pub fn from_byte(b: u8) -> GpuMode {
        match b {
            0 => GpuMode::Optimus,
            1 => GpuMode::Dgpu,
            b => GpuMode::Other(b),
        }
    }

    pub fn parse(s: &str) -> Option<GpuMode> {
        match s.to_ascii_lowercase().as_str() {
            "optimus" | "hybrid" => Some(GpuMode::Optimus),
            "dgpu" | "discrete" => Some(GpuMode::Dgpu),
            _ => None,
        }
    }
}

impl fmt::Display for GpuMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GpuMode::Optimus => f.write_str("optimus"),
            GpuMode::Dgpu => f.write_str("dgpu"),
            GpuMode::Other(b) => write!(f, "mode {b}"),
        }
    }
}

// ---- encodings (no capability check) --------------------------------------------

fn unexpected<T>(cmd: crate::proto::p25::Command, data: &[u8]) -> Result<T> {
    Err(Error::Unexpected {
        cmd,
        data: data.to_vec(),
    })
}

/// The fan ids, from `0d/80`: `[count, id...]`.
pub(crate) fn fan_ids_80(s: &mut Session) -> Result<Vec<u8>> {
    let data = s.query(cmd::FAN_IDS, &[], 1)?;
    let n = data[0] as usize;
    if n == 0 || n >= data.len() {
        return unexpected(cmd::FAN_IDS, &data);
    }
    Ok(data[1..=n].to_vec())
}

/// One fan's mode, from `0d/82 [1, fan]`: `[1, fan, mode, manual]`.
pub(crate) fn fan_mode_82(s: &mut Session, fan: u8) -> Result<FanMode> {
    let d = s.query(cmd::FAN_MODE_GET, &[CLASS, fan], 4)?;
    Ok(FanMode {
        fan,
        mode: d[2],
        manual: d[3] != 0,
    })
}

/// The fan ids, then each fan's mode.
pub(crate) fn perf_82(s: &mut Session) -> Result<Perf> {
    let ids = fan_ids_80(s)?;
    let fans = ids
        .into_iter()
        .map(|fan| fan_mode_82(s, fan))
        .collect::<Result<_>>()?;
    Ok(Perf { fans })
}

/// `0d/02 [1, fan, mode, manual]`, then Synapse's pause.
pub(crate) fn set_fan_mode_02(s: &mut Session, f: FanMode) -> Result<()> {
    s.command(cmd::FAN_MODE_SET, &[CLASS, f.fan, f.mode, f.manual as u8])?;
    if !cfg!(test) {
        std::thread::sleep(std::time::Duration::from_millis(SETTLE_MS));
    }
    Ok(())
}

/// A speed in rpm from a `[1, fan, rpm/100]` answer.
fn rpm_of(c: crate::proto::p25::Command, s: &mut Session, fan: u8) -> Result<FanSpeed> {
    let d = s.query(c, &[CLASS, fan], 3)?;
    Ok(FanSpeed {
        fan,
        rpm: d[2] as u16 * RPM_STEP,
    })
}

/// The fixed speed of every fan, from `0d/81`.
pub(crate) fn targets_81(s: &mut Session) -> Result<Vec<FanSpeed>> {
    let ids = fan_ids_80(s)?;
    ids.into_iter()
        .map(|fan| rpm_of(cmd::FAN_SPEED_GET, s, fan))
        .collect()
}

/// The measured speed of every fan, from `0d/88`.
pub(crate) fn current_88(s: &mut Session) -> Result<Vec<FanSpeed>> {
    let ids = fan_ids_80(s)?;
    ids.into_iter()
        .map(|fan| rpm_of(cmd::FAN_CURRENT, s, fan))
        .collect()
}

fn level_87(s: &mut Session, which: u8) -> Result<Level> {
    let d = s.query(cmd::LEVEL_GET, &[CLASS, which], 3)?;
    Level::from_byte(d[2]).map_or_else(|| unexpected(cmd::LEVEL_GET, &d), Ok)
}

/// The custom levels, from `0d/87 [1, 1]` and `0d/87 [1, 2]`.
pub(crate) fn levels_87(s: &mut Session) -> Result<CustomLevels> {
    Ok(CustomLevels {
        cpu: level_87(s, CPU)?,
        gpu: level_87(s, GPU)?,
    })
}

/// The GPU mode, from `0d/89`: `[total, mode]`.
pub(crate) fn gpu_89(s: &mut Session) -> Result<GpuMode> {
    let d = s.query(cmd::GPU_GET, &[], 2)?;
    Ok(GpuMode::from_byte(d[1]))
}

// ---- the session API ------------------------------------------------------------

const PERF: SettingKey = SettingKey::new(CapKind::Thermal, 0);
const SPEED: SettingKey = SettingKey::new(CapKind::Thermal, 1);
const LEVELS: SettingKey = SettingKey::new(CapKind::Thermal, 2);
const GPU_MODE: SettingKey = SettingKey::new(CapKind::Thermal, 3);

/// The entry's [`Cap::Thermal`] parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// The performance modes the laptop offers.
    pub modes: &'static [PerfMode],
    /// The fixed fan speeds it takes, in rpm.
    pub rpm: Span<u16>,
    /// Whether it has the custom mode's CPU and GPU levels.
    pub custom_levels: bool,
    /// Whether it has a GPU mode switch.
    pub gpu_mode: bool,
}

impl Params {
    pub fn of(cap: &Cap) -> Option<Params> {
        match *cap {
            Cap::Thermal {
                modes,
                rpm,
                custom_levels,
                gpu_mode,
                ..
            } => Some(Params {
                modes,
                rpm,
                custom_levels,
                gpu_mode,
            }),
            _ => None,
        }
    }
}

pub fn params(s: &Session) -> Result<Params> {
    Ok(Params::of(s.need(CapKind::Thermal)?).expect("a thermal capability"))
}

fn need_levels(s: &Session) -> Result<Params> {
    let p = params(s)?;
    if !p.custom_levels {
        return Err(Error::Unsupported(format!(
            "{} has no custom CPU and GPU levels",
            s.info().name
        )));
    }
    Ok(p)
}

fn need_gpu(s: &Session) -> Result<()> {
    if !params(s)?.gpu_mode {
        return Err(Error::Unsupported(format!(
            "{} has no GPU mode switch",
            s.info().name
        )));
    }
    Ok(())
}

/// Every fan's performance mode and control.
pub fn perf(s: &mut Session) -> Result<Perf> {
    params(s)?;
    s.reading(PERF, perf_82)
}

/// Sets every fan to performance mode `id` (one of the entry's), under
/// automatic control, the way Synapse does: `0d/02` to each fan id, with
/// a pause after each.
pub fn set_perf(s: &mut Session, id: u8) -> Result<()> {
    let p = params(s)?;
    if !p.modes.iter().any(|m| m.id == id) {
        return invalid(format!(
            "performance mode {id} is not one of {}",
            p.modes
                .iter()
                .map(|m| m.name)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    s.may_write(PERF)?;
    let ids = fan_ids_80(s)?;
    let want: Vec<FanMode> = ids
        .into_iter()
        .map(|fan| FanMode {
            fan,
            mode: id,
            manual: false,
        })
        .collect();
    for &f in &want {
        set_fan_mode_02(s, f)?;
    }
    s.kept(PERF, Perf { fans: want }, perf_82)
}

/// Checks a fixed fan speed against the entry's range.
pub fn check_rpm(p: &Params, rpm: u16) -> Result<()> {
    if !p.rpm.contains(rpm) || !rpm.is_multiple_of(RPM_STEP) {
        return invalid(format!(
            "fan speed must be {}..{} rpm in steps of {RPM_STEP}",
            p.rpm.min, p.rpm.max
        ));
    }
    Ok(())
}

/// Sets every fan to automatic control or a fixed speed, keeping its
/// performance mode: `0d/02 [1, fan, mode, manual]` to each fan, followed
/// by `0d/01 [1, fan, rpm/100]` for a fixed speed. A speed outside the
/// entry's range is refused before anything is sent, and so is a fixed
/// speed before the fixed speeds were read ([`fan_targets`]).
///
/// Untested on hardware: Synapse sends these, but whether each laptop
/// keeps a fixed speed in every mode has not been checked.
pub fn set_fan(s: &mut Session, c: FanControl) -> Result<()> {
    let p = params(s)?;
    if let FanControl::Manual(rpm) = c {
        check_rpm(&p, rpm)?;
    }
    let manual = matches!(c, FanControl::Manual(_));
    s.may_write(PERF)?;
    if manual {
        s.may_write(SPEED)?;
    }
    // The current mode of each fan, sent back with the new control.
    let now = s.reading(PERF, perf_82)?;
    let want: Vec<FanMode> = now.fans.iter().map(|f| FanMode { manual, ..*f }).collect();
    for &f in &want {
        set_fan_mode_02(s, f)?;
        if let FanControl::Manual(rpm) = c {
            s.command(cmd::FAN_SPEED_SET, &[CLASS, f.fan, (rpm / RPM_STEP) as u8])?;
        }
    }
    s.kept(PERF, Perf { fans: want.clone() }, perf_82)?;
    if let FanControl::Manual(rpm) = c {
        let speeds: Vec<FanSpeed> = want.iter().map(|f| FanSpeed { fan: f.fan, rpm }).collect();
        s.kept(SPEED, speeds, targets_81)?;
    }
    Ok(())
}

/// The fixed speed each fan is set to (`0d/81`); it applies while the fan
/// is under manual control.
pub fn fan_targets(s: &mut Session) -> Result<Vec<FanSpeed>> {
    params(s)?;
    s.reading(SPEED, targets_81)
}

/// The measured speed of each fan (`0d/88`).
pub fn fan_speeds(s: &mut Session) -> Result<Vec<FanSpeed>> {
    params(s)?;
    current_88(s)
}

/// The custom mode's CPU and GPU levels.
pub fn custom_levels(s: &mut Session) -> Result<CustomLevels> {
    need_levels(s)?;
    s.reading(LEVELS, levels_87)
}

/// Sets the custom mode's levels: `0d/07 [1, 1, cpu]`, `0d/07 [1, 2,
/// gpu]`. Synapse sends them only in custom mode, so the fans must be in
/// it (read first).
pub fn set_custom_levels(s: &mut Session, l: CustomLevels) -> Result<()> {
    let p = need_levels(s)?;
    s.may_write(LEVELS)?;
    let now = s.reading(PERF, perf_82)?;
    if now.mode() != Some(mode::CUSTOM) {
        return invalid(format!(
            "the CPU and GPU levels apply in custom mode; the laptop is in {}",
            now.describe_mode(p.modes)
        ));
    }
    s.command(cmd::LEVEL_SET, &[CLASS, CPU, l.cpu.byte()])?;
    s.command(cmd::LEVEL_SET, &[CLASS, GPU, l.gpu.byte()])?;
    s.kept(LEVELS, l, levels_87)
}

/// Which GPU drives the display.
pub fn gpu_mode(s: &mut Session) -> Result<GpuMode> {
    need_gpu(s)?;
    s.reading(GPU_MODE, gpu_89)
}

/// Sets the GPU mode: `0d/09 [0, mode]`. The laptop may need a restart
/// before it takes effect.
pub fn set_gpu_mode(s: &mut Session, m: GpuMode) -> Result<()> {
    need_gpu(s)?;
    if let GpuMode::Other(b) = m {
        return invalid(format!("unknown GPU mode {b}"));
    }
    s.may_write(GPU_MODE)?;
    s.command(cmd::GPU_SET, &[0, m.byte()])?;
    s.kept(GPU_MODE, m, gpu_89)
}

fn speeds_line(v: Vec<FanSpeed>) -> String {
    v.iter()
        .map(|f| format!("fan {} {} rpm", f.fan, f.rpm))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Some(p) = Params::of(cap) else {
        return out.not_implemented(cap);
    };
    out.read(s, "fan ids", |s| {
        fan_ids_80(s).map(|ids| {
            ids.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        })
    });
    out.read(s, "performance mode", |s| {
        perf(s).map(|v| {
            format!(
                "{}, fans {}",
                v.describe_mode(p.modes),
                v.describe_control()
            )
        })
    });
    out.read(s, "fan speed", |s| fan_speeds(s).map(speeds_line));
    out.read(s, "fixed fan speed", |s| fan_targets(s).map(speeds_line));
    if p.custom_levels {
        out.read(s, "custom levels", |s| {
            custom_levels(s).map(|l| l.to_string())
        });
    }
    if p.gpu_mode {
        out.read(s, "GPU mode", |s| gpu_mode(s).map(|m| m.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, FAST, TEST_MOUSE};
    use crate::catalog::*;
    use crate::io::fake::FakeDevice;

    static MODES: [PerfMode; 3] = [
        PerfMode {
            id: 0,
            name: "balanced",
        },
        PerfMode {
            id: 1,
            name: "gaming",
        },
        PerfMode {
            id: 4,
            name: "custom",
        },
    ];

    /// An untested laptop with two fans, custom levels and a GPU switch.
    static TEST_LAPTOP: DeviceInfo = DeviceInfo {
        pid: 0xfff2,
        name: "Test Laptop",
        product: 0xfff2,
        category: Category::Laptop,
        link: Link::Wired,
        status: Status::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(2),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                timing: FAST,
            },
            aux: None,
        },
        caps: &[Cap::Thermal {
            fans: 2,
            modes: &MODES,
            rpm: Span::new(3300, 5400),
            custom_levels: true,
            gpu_mode: true,
        }],
        lock: None,
    };

    /// Without levels and GPU switch.
    static PLAIN_LAPTOP: DeviceInfo = DeviceInfo {
        caps: &[Cap::Thermal {
            fans: 2,
            modes: &MODES,
            rpm: Span::new(3300, 5400),
            custom_levels: false,
            gpu_mode: false,
        }],
        ..TEST_LAPTOP
    };

    /// Two fans (1 and 2), balanced, automatic.
    fn laptop() -> FakeDevice {
        let f = testing::fake();
        f.answer(0x0d, 0x80, &[2, 1, 2]);
        f.answer(0x0d, 0x82, &[1, 1, 0, 0]);
        f.answer(0x0d, 0x81, &[1, 1, 45]);
        f.answer(0x0d, 0x88, &[1, 1, 39]);
        f.answer(0x0d, 0x87, &[1, 1, 1]);
        f.answer(0x0d, 0x89, &[1, 0]);
        f
    }

    /// `0d/80` as the fake log shows it: 80 zero bytes.
    fn ids_line() -> String {
        format!("0d/80 [new] n=80 {}", "00".repeat(80))
    }

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter()
            .map(|l| {
                if *l == "ids" {
                    ids_line()
                } else {
                    l.to_string()
                }
            })
            .collect()
    }

    #[test]
    fn mode_words() {
        assert_eq!(find_mode(&MODES, "Gaming").unwrap().id, 1);
        assert_eq!(find_mode(&MODES, "turbo").unwrap().id, 1);
        assert!(find_mode(&MODES, "silent").is_none());
        assert!(find_mode(&MODES, "nonsense").is_none());
        assert_eq!(mode_name(&MODES, 1), "gaming");
        assert_eq!(mode_name(&MODES, 2), "creator");
        assert_eq!(mode_name(&MODES, 6), "balanced (battery)");
        assert_eq!(mode_name(&MODES, 9), "mode 9");
        assert_eq!(Level::parse("High"), Some(Level::High));
        assert_eq!(Level::parse("3"), Some(Level::Extreme));
        assert_eq!(Level::parse("4"), None);
        assert_eq!(GpuMode::parse("dgpu"), Some(GpuMode::Dgpu));
    }

    #[test]
    fn reads() {
        let fake = laptop();
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        let p = perf(&mut s).unwrap();
        assert_eq!(p.mode(), Some(0));
        assert_eq!(p.manual(), Some(false));
        assert_eq!(p.describe_mode(&MODES), "balanced");
        assert_eq!(
            fan_speeds(&mut s).unwrap(),
            [
                FanSpeed { fan: 1, rpm: 3900 },
                FanSpeed { fan: 2, rpm: 3900 }
            ]
        );
        assert_eq!(fan_targets(&mut s).unwrap()[1].rpm, 4500);
        assert_eq!(
            custom_levels(&mut s).unwrap(),
            CustomLevels {
                cpu: Level::Medium,
                gpu: Level::Medium
            }
        );
        assert_eq!(gpu_mode(&mut s).unwrap(), GpuMode::Optimus);
        assert_eq!(
            fake.sent_lines(),
            lines(&[
                "ids",
                "0d/82 [new] n=4 01010000",
                "0d/82 [new] n=4 01020000",
                "ids",
                "0d/88 [new] n=3 010100",
                "0d/88 [new] n=3 010200",
                "ids",
                "0d/81 [new] n=3 010100",
                "0d/81 [new] n=3 010200",
                "0d/87 [new] n=3 010100",
                "0d/87 [new] n=3 010200",
                "0d/89 [new] n=2 0000",
            ])
        );
    }

    #[test]
    fn bad_answers() {
        let fake = laptop();
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        fake.answer(0x0d, 0x80, &[0]);
        assert!(matches!(perf(&mut s), Err(Error::Unexpected { .. })));
        fake.answer(0x0d, 0x80, &[2, 1, 2]);
        fake.answer(0x0d, 0x87, &[1, 1, 7]);
        assert!(matches!(
            custom_levels(&mut s),
            Err(Error::Unexpected { .. })
        ));
        // A failed read leaves nothing to write after.
        assert!(matches!(
            set_custom_levels(
                &mut s,
                CustomLevels {
                    cpu: Level::Low,
                    gpu: Level::Low
                }
            ),
            Err(Error::NotRead(_))
        ));
    }

    #[test]
    fn performance_mode_goes_to_every_fan() {
        let fake = laptop();
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        // Not read yet: nothing is sent.
        assert!(matches!(set_perf(&mut s, 1), Err(Error::NotRead(_))));
        assert!(fake.sent().is_empty());
        perf(&mut s).unwrap();
        // Not one of the entry's modes.
        assert!(matches!(
            set_perf(&mut s, mode::SILENT),
            Err(Error::InvalidArgument(_))
        ));
        fake.clear_log();
        fake.remember_writes(true);
        set_perf(&mut s, 1).unwrap();
        assert_eq!(
            fake.sent_lines(),
            lines(&[
                "ids",
                "0d/02 [new] n=4 01010100",
                "0d/02 [new] n=4 01020100",
                "ids",
                "0d/82 [new] n=4 01010000",
                "0d/82 [new] n=4 01020000",
            ])
        );
        // A device that keeps another mode.
        fake.remember_writes(false);
        fake.answer(0x0d, 0x82, &[1, 1, 0, 0]);
        assert!(matches!(set_perf(&mut s, 4), Err(Error::NotKept(_))));
    }

    #[test]
    fn fixed_fan_speed_within_the_range() {
        let fake = laptop();
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        perf(&mut s).unwrap();
        fake.clear_log();
        // The fixed speeds not read yet: nothing is sent.
        assert!(matches!(
            set_fan(&mut s, FanControl::Manual(4000)),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        // A failed read of them leaves nothing to write after either.
        fake.status(0x0d, 0x81, 5);
        assert!(fan_targets(&mut s).is_err());
        fake.clear_statuses();
        fake.clear_log();
        assert!(matches!(
            set_fan(&mut s, FanControl::Manual(4000)),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        fan_targets(&mut s).unwrap();
        fake.clear_log();
        for rpm in [3200, 5500, 4050, 0] {
            assert!(matches!(
                set_fan(&mut s, FanControl::Manual(rpm)),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(fake.sent().is_empty());
        fake.remember_writes(true);
        set_fan(&mut s, FanControl::Manual(4000)).unwrap();
        assert_eq!(
            fake.sent_lines(),
            lines(&[
                "ids",
                "0d/82 [new] n=4 01010000",
                "0d/82 [new] n=4 01020000",
                "0d/02 [new] n=4 01010001",
                "0d/01 [new] n=3 010128",
                "0d/02 [new] n=4 01020001",
                "0d/01 [new] n=3 010228",
                "ids",
                "0d/82 [new] n=4 01010000",
                "0d/82 [new] n=4 01020000",
                "ids",
                "0d/81 [new] n=3 010100",
                "0d/81 [new] n=3 010200",
            ])
        );
        let p = perf(&mut s).unwrap();
        assert_eq!((p.mode(), p.manual()), (Some(0), Some(true)));
        assert_eq!(p.describe_control(), "manual");

        // Back to automatic: the mode stays, no speed is sent.
        fake.clear_log();
        set_fan(&mut s, FanControl::Auto).unwrap();
        let sent: Vec<(u8, u8)> = fake.sent().iter().map(|r| (r.class, r.id)).collect();
        assert_eq!(
            sent,
            [
                (0x0d, 0x80),
                (0x0d, 0x82),
                (0x0d, 0x82),
                (0x0d, 0x02),
                (0x0d, 0x02),
                (0x0d, 0x80),
                (0x0d, 0x82),
                (0x0d, 0x82)
            ]
        );
        assert_eq!(perf(&mut s).unwrap().manual(), Some(false));
    }

    #[test]
    fn custom_levels_need_custom_mode() {
        let fake = laptop();
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        let both = CustomLevels {
            cpu: Level::High,
            gpu: Level::High,
        };
        custom_levels(&mut s).unwrap();
        // Balanced: refused after the mode read, nothing written.
        assert!(matches!(
            set_custom_levels(&mut s, both),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        fake.answer(0x0d, 0x82, &[1, 1, 4, 0]);
        fake.clear_log();
        fake.remember_writes(true);
        set_custom_levels(&mut s, both).unwrap();
        assert_eq!(
            fake.sent_lines(),
            lines(&[
                "ids",
                "0d/82 [new] n=4 01010000",
                "0d/82 [new] n=4 01020000",
                "0d/07 [new] n=3 010102",
                "0d/07 [new] n=3 010202",
                "0d/87 [new] n=3 010100",
                "0d/87 [new] n=3 010200",
            ])
        );
    }

    #[test]
    fn gpu_mode_switch() {
        let fake = laptop();
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        assert_eq!(gpu_mode(&mut s).unwrap(), GpuMode::Optimus);
        assert!(matches!(
            set_gpu_mode(&mut s, GpuMode::Other(5)),
            Err(Error::InvalidArgument(_))
        ));
        fake.clear_log();
        // 0d/89 answers [total, mode]; the write is [0, mode].
        fake.answer(0x0d, 0x89, &[1, 1]);
        set_gpu_mode(&mut s, GpuMode::Dgpu).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["0d/09 [new] n=2 0001", "0d/89 [new] n=2 0000"]
        );
    }

    #[test]
    fn what_the_entry_lacks_is_refused() {
        let fake = laptop();
        let mut s = testing::session(&PLAIN_LAPTOP, &fake);
        assert!(matches!(custom_levels(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(gpu_mode(&mut s), Err(Error::Unsupported(_))));
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(perf(&mut m), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn dump_reads_only() {
        let fake = laptop();
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        super::super::dump_all(&mut s, &mut out);
        let names: Vec<&str> = out.items.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "fan ids",
                "performance mode",
                "fan speed",
                "fixed fan speed",
                "custom levels",
                "GPU mode"
            ]
        );
        let values: Vec<String> = out
            .items
            .iter()
            .map(|r| r.value.as_ref().unwrap().clone())
            .collect();
        assert_eq!(values[0], "1, 2");
        assert_eq!(values[1], "balanced, fans auto");
        assert_eq!(values[2], "fan 1 3900 rpm, fan 2 3900 rpm");
        assert_eq!(values[4], "cpu medium, gpu medium");
        assert_eq!(values[5], "optimus");
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    #[test]
    fn every_laptop_has_sane_parameters() {
        for d in crate::catalog::all() {
            for c in d.caps {
                if let Some(p) = Params::of(c) {
                    assert!(!p.modes.is_empty(), "{}", d.name);
                    assert!(
                        p.rpm.min >= RPM_STEP && p.rpm.min <= p.rpm.max,
                        "{}",
                        d.name
                    );
                    assert!(p.rpm.max / RPM_STEP <= 255, "{}", d.name);
                    for m in p.modes {
                        assert_eq!(find_mode(p.modes, m.name), Some(*m), "{}", d.name);
                    }
                }
            }
        }
    }
}
