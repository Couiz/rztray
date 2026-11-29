//! The Hanbo AIO cooler (0x0F35), over its 64-byte reports
//! ([`crate::proto::aio64`]).
//!
//! What the firmware keeps, and nothing the host has to run:
//!
//! - **Cooling.** The pump and the fans each run a mode the firmware
//!   holds (quiet, normal, performance), sent with a duty cycle:
//!   `14 [mode, duty]` for the pump, `22 [mode, duty]` for the fans. The
//!   duty is the user's choice within [`AIO_DUTY`], our own conservative
//!   limit; changing the mode keeps the duty set now. Synapse's curves (by liquid temperature, or by CPU and GPU
//!   temperatures it pushes from the host) are not here
//!   (docs/devices.md, "Not done, by design").
//! - **Readings, on request only.** The liquid temperature and the pump's
//!   speed (`12`), the fans' speed (`20`), the error bits (`a0`), the
//!   device id and versions (`01`). Nothing polls them.
//! - **LEDs.** The pump cap and the fan strips each run an effect the
//!   firmware stores: off, static, breathing, spectrum, wave, wheel or
//!   fire, with one colour for static and breathing and a direction for
//!   wave and wheel (`32` and `40`, read with `34` and `42`; colours are
//!   sent as GRB). Before writing one, host-driven frames are turned off
//!   for that part (`80 [part, 0]`) when `82` says they are on: Synapse
//!   turns them on to stream its own effects. LED brightness per part is
//!   `70 [part, value]`, read with `72`.
//!
//! The cooler is untested: every write needs a successful read of the
//! same setting first and is read back afterwards (docs/protocol.md, section 5).
//! The LED writes get no answer, so the read-back is their only check.
//! Which LED colour kind (`colours` byte: 0 random, 1 one colour) the
//! firmware wants with each effect is inferred from Synapse's enums, not
//! seen in its traffic: Synapse itself only streams frames.
//!
//! Layouts: docs/protocol.md section 4.8. [`SettingKey`]
//! selectors: 1 pump, 2 fans, 3 pump-cap LEDs, 4 fan LEDs, 5 brightness.

use std::fmt;

use super::identity::mask_serial;
use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{AioMode, Cap, Span};
use crate::effect::Rgb;
use crate::proto::aio64::{self, cmd, Answer};
use crate::session::Session;
use crate::Result;

const PUMP: SettingKey = SettingKey::new(CapKind::Aio, 1);
const FANS: SettingKey = SettingKey::new(CapKind::Aio, 2);
const PUMP_LEDS: SettingKey = SettingKey::new(CapKind::Aio, 3);
const FAN_LEDS: SettingKey = SettingKey::new(CapKind::Aio, 4);
const BRIGHTNESS: SettingKey = SettingKey::new(CapKind::Aio, 5);

/// The highest duty cycle and LED brightness.
pub const MAX: u8 = 100;

/// The duty cycles (percent) we send a mode with. This is our own
/// conservative limit, not the firmware's (its real floor is not known):
/// it keeps the pump from being run slower than a fifth of full duty.
pub const AIO_DUTY: Span<u8> = Span::new(20, MAX);

/// The entry's [`Cap::Aio`] parameters, with [`AIO_DUTY`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub modes: &'static [AioMode],
    /// The duty cycles a mode may be sent with, in percent: [`AIO_DUTY`].
    pub duty: Span<u8>,
    pub pump_leds: u8,
    pub fan_strips: u8,
    pub fan_leds: u8,
}

impl Params {
    pub fn of(cap: &Cap) -> Option<Params> {
        match *cap {
            Cap::Aio {
                modes,
                pump_leds,
                fan_strips,
                fan_leds,
            } => Some(Params {
                modes,
                duty: AIO_DUTY,
                pump_leds,
                fan_strips,
                fan_leds,
            }),
            _ => None,
        }
    }

    /// The mode called `name`.
    pub fn mode(&self, name: &str) -> Option<AioMode> {
        self.modes.iter().copied().find(|m| m.name == name)
    }

    /// The name of mode `id`: the entry's, `none` for 0, else `mode N`.
    pub fn mode_name(&self, id: u8) -> String {
        match self.modes.iter().find(|m| m.id == id) {
            Some(m) => m.name.into(),
            None if id == 0 => "none".into(),
            None => format!("mode {id}"),
        }
    }

    /// The lowest duty a mode may be sent with.
    pub fn min_duty(&self) -> u8 {
        self.duty.min
    }

    /// The highest duty a mode may be sent with.
    pub fn max_duty(&self) -> u8 {
        self.duty.max
    }

    /// `quiet, 20 %`.
    pub fn describe(&self, c: Cooling) -> String {
        format!("{}, {} %", self.mode_name(c.mode), c.duty)
    }

    /// The LEDs of `part`.
    pub fn leds(&self, part: Part) -> u8 {
        match part {
            Part::Pump => self.pump_leds,
            Part::Fans => self.fan_leds,
        }
    }
}

/// The pump (with its cap's LEDs) or the fans (with their LED strips).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Pump,
    Fans,
}

impl Part {
    pub const ALL: [Part; 2] = [Part::Pump, Part::Fans];

    pub fn name(self) -> &'static str {
        match self {
            Part::Pump => "pump",
            Part::Fans => "fans",
        }
    }

    /// The part's number in `70` and `80`.
    fn wire(self) -> u8 {
        match self {
            Part::Pump => 0,
            Part::Fans => 1,
        }
    }

    fn cooling_key(self) -> SettingKey {
        match self {
            Part::Pump => PUMP,
            Part::Fans => FANS,
        }
    }

    fn led_key(self) -> SettingKey {
        match self {
            Part::Pump => PUMP_LEDS,
            Part::Fans => FAN_LEDS,
        }
    }
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A cooling mode and the duty cycle (percent) it runs at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cooling {
    pub mode: u8,
    pub duty: u8,
}

/// The pump, `12`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pump {
    pub connected: bool,
    /// What was set, and what it runs at.
    pub set: Cooling,
    pub actual: Cooling,
    /// The liquid temperature in tenths of a degree Celsius.
    pub liquid: u16,
    pub rpm: u16,
}

/// The fans, `20`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fans {
    /// How many fans the controller counts.
    pub count: u8,
    pub detected: bool,
    pub set: Cooling,
    pub actual: Cooling,
    pub rpm: u16,
}

/// `31.5 °C`.
pub fn celsius(tenths: u16) -> String {
    format!("{}.{} °C", tenths / 10, tenths % 10)
}

impl Pump {
    /// `normal, 50 % (runs at 49 %), 2412 rpm`.
    pub fn describe(&self, p: &Params) -> String {
        if !self.connected {
            return "not connected".into();
        }
        format!("{}, {} rpm", running(p, self.set, self.actual), self.rpm)
    }
}

impl Fans {
    /// `quiet, 20 % (runs at 21 %), 840 rpm, 2 fans`.
    pub fn describe(&self, p: &Params) -> String {
        if !self.detected {
            return "no fans detected".into();
        }
        format!(
            "{}, {} rpm, {} fan{}",
            running(p, self.set, self.actual),
            self.rpm,
            self.count,
            if self.count == 1 { "" } else { "s" }
        )
    }
}

/// The set mode, and what it runs at when that differs.
fn running(p: &Params, set: Cooling, actual: Cooling) -> String {
    let mut s = p.describe(set);
    if actual.mode != set.mode {
        s.push_str(&format!(" (runs {})", p.describe(actual)));
    } else if actual.duty != set.duty {
        s.push_str(&format!(" (runs at {} %)", actual.duty));
    }
    s
}

/// The device id and versions, `01`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// The device id: 15 ASCII characters, a serial number.
    pub id: String,
    /// 0: the 240 mm cooler (two fans), 0x80: the 360 mm one (three).
    pub edition: u16,
    /// 1 application, 2 firmware update, 3 factory test.
    pub mode: u8,
    pub firmware: [u8; 3],
    pub debug: bool,
    pub hardware: [u8; 3],
}

impl Info {
    /// The edition's radiator: `240 mm`, `360 mm` or the raw value.
    pub fn radiator(&self) -> String {
        match self.edition {
            0 => "240 mm".into(),
            0x80 => "360 mm".into(),
            e => format!("edition {e:#06x}"),
        }
    }

    /// `firmware 1.2.3, hardware 2.0.1, 360 mm, id XX0000A00000004`;
    /// with `mask`, the id but for its last four characters is masked.
    pub fn describe(&self, mask: bool) -> String {
        let v = |v: [u8; 3]| format!("{}.{}.{}", v[0], v[1], v[2]);
        let mut s = format!(
            "firmware {}{}, hardware {}, {}",
            v(self.firmware),
            if self.debug { " (debug)" } else { "" },
            v(self.hardware),
            self.radiator()
        );
        match self.mode {
            1 => {}
            2 => s.push_str(", in firmware update mode"),
            3 => s.push_str(", in factory test mode"),
            m => s.push_str(&format!(", mode {m}")),
        }
        let id = if mask {
            mask_serial(&self.id)
        } else {
            self.id.clone()
        };
        s.push_str(&format!(", id {id}"));
        s
    }
}

/// The error bits, `a0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Errors(pub u8);

impl Errors {
    const NAMES: [&'static str; 8] = [
        "no SATA power",
        "fan LEDs broken",
        "fan speed error",
        "fan count not 2 or 3",
        "fans not connected",
        "pump speed error",
        "temperature sensor error",
        "pump not connected",
    ];

    /// The errors set, from the pump's down.
    pub fn names(self) -> Vec<&'static str> {
        (0..8)
            .rev()
            .filter(|b| self.0 & (1 << b) != 0)
            .map(|b| Self::NAMES[b])
            .collect()
    }
}

impl fmt::Display for Errors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.names().as_slice() {
            [] => f.write_str("none"),
            n => f.write_str(&n.join(", ")),
        }
    }
}

/// The LED brightness of each part, `72`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brightness {
    pub pump: u8,
    pub fans: u8,
}

impl Brightness {
    pub fn of(self, part: Part) -> u8 {
        match part {
            Part::Pump => self.pump,
            Part::Fans => self.fans,
        }
    }
}

/// Whether each part shows frames the host sends, `82`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostFrames {
    pub pump: bool,
    pub fans: bool,
}

impl HostFrames {
    pub fn of(self, part: Part) -> bool {
        match part {
            Part::Pump => self.pump,
            Part::Fans => self.fans,
        }
    }
}

/// An LED effect the firmware runs (`Custom`: frames from the host).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedMode {
    Off,
    Wave,
    Spectrum,
    Breathing,
    Static,
    Wheel,
    Fire,
    Custom,
    Other(u8),
}

impl LedMode {
    /// The effects that can be set, in the firmware's order.
    pub const SETTABLE: [LedMode; 7] = [
        LedMode::Off,
        LedMode::Wave,
        LedMode::Spectrum,
        LedMode::Breathing,
        LedMode::Static,
        LedMode::Wheel,
        LedMode::Fire,
    ];

    pub fn id(self) -> u8 {
        match self {
            LedMode::Off => 0,
            LedMode::Wave => 1,
            LedMode::Spectrum => 2,
            LedMode::Breathing => 3,
            LedMode::Static => 4,
            LedMode::Wheel => 5,
            LedMode::Fire => 6,
            LedMode::Custom => 7,
            LedMode::Other(n) => n,
        }
    }

    pub fn from_id(id: u8) -> LedMode {
        match id {
            0 => LedMode::Off,
            1 => LedMode::Wave,
            2 => LedMode::Spectrum,
            3 => LedMode::Breathing,
            4 => LedMode::Static,
            5 => LedMode::Wheel,
            6 => LedMode::Fire,
            7 => LedMode::Custom,
            n => LedMode::Other(n),
        }
    }

    pub fn name(self) -> String {
        match self {
            LedMode::Off => "off".into(),
            LedMode::Wave => "wave".into(),
            LedMode::Spectrum => "spectrum".into(),
            LedMode::Breathing => "breathing".into(),
            LedMode::Static => "static".into(),
            LedMode::Wheel => "wheel".into(),
            LedMode::Fire => "fire".into(),
            LedMode::Custom => "host frames".into(),
            LedMode::Other(n) => format!("effect {n}"),
        }
    }

    /// The settable effect called `name`.
    pub fn parse(name: &str) -> Option<LedMode> {
        LedMode::SETTABLE.into_iter().find(|m| m.name() == name)
    }

    /// Whether the effect takes a colour (static must have one, breathing
    /// cycles random colours without).
    pub fn has_color(self) -> bool {
        matches!(self, LedMode::Static | LedMode::Breathing)
    }

    /// Whether the effect turns, and so takes a direction.
    pub fn has_direction(self) -> bool {
        matches!(self, LedMode::Wave | LedMode::Wheel)
    }
}

/// Which way wave and wheel turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    None,
    Clockwise,
    Anticlockwise,
}

impl Direction {
    fn id(self) -> u8 {
        match self {
            Direction::None => 0,
            Direction::Clockwise => 1,
            Direction::Anticlockwise => 2,
        }
    }

    fn from_id(id: u8) -> Direction {
        match id {
            1 => Direction::Clockwise,
            2 => Direction::Anticlockwise,
            _ => Direction::None,
        }
    }
}

/// An LED effect of one part: the effect, its colour (static and
/// breathing) and its direction (wave and wheel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedEffect {
    pub mode: LedMode,
    pub color: Option<Rgb>,
    pub direction: Direction,
}

impl LedEffect {
    /// An effect without colour or direction.
    pub fn plain(mode: LedMode) -> LedEffect {
        LedEffect {
            mode,
            color: None,
            direction: Direction::None,
        }
    }

    /// Whether the firmware can run it as given.
    fn check(&self) -> Result<()> {
        match self.mode {
            LedMode::Custom | LedMode::Other(_) => {
                invalid(format!("the {} LED effect cannot be set", self.mode.name()))
            }
            LedMode::Static if self.color.is_none() => invalid("static needs a colour"),
            m if self.color.is_some() && !m.has_color() => {
                invalid(format!("{} takes no colour", m.name()))
            }
            m if self.direction != Direction::None && !m.has_direction() => {
                invalid(format!("{} takes no direction", m.name()))
            }
            _ => Ok(()),
        }
    }
}

impl fmt::Display for LedEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.mode.name())?;
        if let Some(c) = self.color {
            write!(f, " {c}")?;
        } else if self.mode == LedMode::Breathing {
            f.write_str(" random")?;
        }
        match self.direction {
            Direction::Clockwise => f.write_str(" clockwise"),
            Direction::Anticlockwise => f.write_str(" anticlockwise"),
            Direction::None => Ok(()),
        }
    }
}

/// The LEDs of one part, `34` or `42`: the effect and the colour of each
/// LED.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leds {
    pub effect: LedEffect,
    pub colors: Vec<Rgb>,
}

// ---- encodings ------------------------------------------------------------------

/// A percentage the cooler answered: 0..=100, else the answer is not
/// one the decoders understand.
fn percent(a: &Answer, i: usize, what: &str) -> Result<u8> {
    let v = a.at(i);
    if v > MAX {
        return Err(crate::Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "the AIO's answer to command {:02x} has {what} {v}, past {MAX}",
                a.command()
            ),
        )));
    }
    Ok(v)
}

/// `12`: connected at 2, set and actual mode at 3 and 4, liquid at 5 and
/// 6, speed at 7, set and actual duty at 9 and 10.
fn decode_pump(a: Answer) -> Result<Pump> {
    let a = a.need(11)?;
    Ok(Pump {
        connected: a.at(2) == 1,
        set: Cooling {
            mode: a.at(3),
            duty: percent(&a, 9, "the set duty")?,
        },
        actual: Cooling {
            mode: a.at(4),
            duty: a.at(10),
        },
        liquid: a.at(5) as u16 * 10 + a.at(6).min(9) as u16,
        rpm: a.be16(7),
    })
}

/// `20`: count at 2, detected at 3, set and actual mode at 4 and 5, speed
/// at 6, set and actual duty at 8 and 9.
fn decode_fans(a: Answer) -> Result<Fans> {
    let a = a.need(10)?;
    Ok(Fans {
        count: a.at(2),
        detected: a.at(3) == 1,
        set: Cooling {
            mode: a.at(4),
            duty: percent(&a, 8, "the set duty")?,
        },
        actual: Cooling {
            mode: a.at(5),
            duty: a.at(9),
        },
        rpm: a.be16(6),
    })
}

/// `01`: the id at 2..17, edition at 26, mode at 28, versions at 29..34.
fn decode_info(a: Answer) -> Result<Info> {
    let a = a.need(34)?;
    let id = a
        .bytes(2..17)
        .iter()
        .filter(|c| (32..127).contains(*c))
        .map(|&c| c as char)
        .collect();
    let nibbles = |b: u8| [b >> 4, b & 0x0f];
    let fw = nibbles(a.at(30));
    let hw = nibbles(a.at(33));
    Ok(Info {
        id,
        edition: u16::from_le_bytes([a.at(26), a.at(27)]),
        mode: a.at(28),
        firmware: [a.at(29), fw[0], fw[1]],
        debug: a.at(31) != 0,
        hardware: [a.at(32), hw[0], hw[1]],
    })
}

/// `34` and `42`: mode at 2, direction at 5, colour kind at 6, colours
/// (GRB) from 8.
fn decode_leds(a: Answer, count: u8) -> Result<Leds> {
    let a = a.need(8 + 3 * count as usize)?;
    let colors: Vec<Rgb> = a
        .bytes(8..8 + 3 * count as usize)
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[g, r, b]| Rgb(r, g, b))
        .collect();
    let mode = LedMode::from_id(a.at(2));
    // Breathing without a colour (kind 0) cycles random colours.
    let color = match mode {
        LedMode::Static => colors.first().copied(),
        LedMode::Breathing if a.at(6) != 0 => colors.first().copied(),
        _ => None,
    };
    let direction = if mode.has_direction() {
        Direction::from_id(a.at(5))
    } else {
        Direction::None
    };
    Ok(Leds {
        effect: LedEffect {
            mode,
            color,
            direction,
        },
        colors,
    })
}

/// The payload of `32` and `40`: `[mode, 0, 0, direction, colour kind,
/// strip, GRB × count]`. Strip 0 is every fan strip; the pump has none.
fn encode_leds(e: &LedEffect, count: u8) -> Vec<u8> {
    let mut p = vec![
        e.mode.id(),
        0,
        0,
        e.direction.id(),
        e.color.is_some() as u8,
        0,
    ];
    let Rgb(r, g, b) = e.color.unwrap_or(Rgb(0, 0, 0));
    for _ in 0..count {
        p.extend_from_slice(&[g, r, b]);
    }
    p
}

// ---- reads ----------------------------------------------------------------------

pub fn params(s: &Session) -> Result<Params> {
    Ok(Params::of(s.need(CapKind::Aio)?).expect("an AIO capability"))
}

/// The device id and versions.
pub fn info(s: &mut Session) -> Result<Info> {
    params(s)?;
    decode_info(aio64::query(s, cmd::INFO, &[])?)
}

fn pump_12(s: &mut Session) -> Result<Pump> {
    decode_pump(aio64::query(s, cmd::PUMP_STATE, &[])?)
}

fn fans_20(s: &mut Session) -> Result<Fans> {
    decode_fans(aio64::query(s, cmd::FAN_STATE, &[])?)
}

/// The pump: its mode, speed and the liquid temperature.
pub fn pump(s: &mut Session) -> Result<Pump> {
    params(s)?;
    s.reading(PUMP, pump_12)
}

/// The fans: their mode and speed.
pub fn fans(s: &mut Session) -> Result<Fans> {
    params(s)?;
    s.reading(FANS, fans_20)
}

/// The mode and duty set for `part`.
pub fn cooling(s: &mut Session, part: Part) -> Result<Cooling> {
    Ok(match part {
        Part::Pump => pump(s)?.set,
        Part::Fans => fans(s)?.set,
    })
}

fn set_cooling_of(s: &mut Session, part: Part) -> Result<Cooling> {
    Ok(match part {
        Part::Pump => pump_12(s)?.set,
        Part::Fans => fans_20(s)?.set,
    })
}

/// The error bits.
pub fn errors(s: &mut Session) -> Result<Errors> {
    params(s)?;
    Ok(Errors(aio64::query(s, cmd::ERRORS, &[])?.need(3)?.at(2)))
}

fn brightness_72(s: &mut Session) -> Result<Brightness> {
    // Pump at 2, fans at 3.
    let a = aio64::query(s, cmd::BRIGHTNESS_GET, &[])?.need(4)?;
    Ok(Brightness {
        pump: percent(&a, 2, "the pump's brightness")?,
        fans: percent(&a, 3, "the fans' brightness")?,
    })
}

/// The LED brightness of both parts.
pub fn brightness(s: &mut Session) -> Result<Brightness> {
    params(s)?;
    s.reading(BRIGHTNESS, brightness_72)
}

/// Whether each part shows frames from the host.
pub fn host_frames(s: &mut Session) -> Result<HostFrames> {
    params(s)?;
    let a = aio64::query(s, cmd::CUSTOM_GET, &[])?.need(4)?;
    Ok(HostFrames {
        pump: a.at(2) == 1,
        fans: a.at(3) == 1,
    })
}

fn leds_of(s: &mut Session, p: &Params, part: Part) -> Result<Leds> {
    let c = match part {
        Part::Pump => cmd::PUMP_LEDS_GET,
        Part::Fans => cmd::FAN_LEDS_GET,
    };
    decode_leds(aio64::query(s, c, &[])?, p.leds(part))
}

/// The LEDs of `part`.
pub fn leds(s: &mut Session, part: Part) -> Result<Leds> {
    let p = params(s)?;
    s.reading(part.led_key(), |s| leds_of(s, &p, part))
}

// ---- writes ---------------------------------------------------------------------

/// Sets the mode of the pump or the fans, with a duty cycle: a mode of
/// the entry's, at a duty within [`AIO_DUTY`].
pub fn set_cooling(s: &mut Session, part: Part, c: Cooling) -> Result<()> {
    let p = params(s)?;
    if !p.modes.iter().any(|m| m.id == c.mode) {
        return invalid(format!("the AIO has no {} mode {}", part, c.mode));
    }
    if !p.duty.contains(c.duty) {
        return invalid(format!(
            "the {part} duty cycle must be {}..{} %",
            p.min_duty(),
            p.max_duty()
        ));
    }
    let key = part.cooling_key();
    s.may_write(key)?;
    let id = match part {
        Part::Pump => cmd::PUMP_SET,
        Part::Fans => cmd::FAN_SET,
    };
    aio64::command(s, id, &[c.mode, c.duty])?;
    s.kept(key, c, |s| set_cooling_of(s, part))
}

/// Sets the LED brightness of `part`, 0..=100. The answer carries both
/// parts' values; the read-back checks this one.
pub fn set_brightness(s: &mut Session, part: Part, value: u8) -> Result<()> {
    params(s)?;
    if value > MAX {
        return invalid(format!("LED brightness must be 0..{MAX}"));
    }
    s.may_write(BRIGHTNESS)?;
    aio64::query(s, cmd::BRIGHTNESS_SET, &[part.wire(), value])?;
    s.kept(BRIGHTNESS, value, |s| brightness_72(s).map(|b| b.of(part)))
}

/// Sets the LED effect `part` runs, every LED in the effect's colour.
/// Host frames are turned off for the part first when they are on.
pub fn set_leds(s: &mut Session, part: Part, e: LedEffect) -> Result<()> {
    let p = params(s)?;
    e.check()?;
    let key = part.led_key();
    s.may_write(key)?;
    if host_frames(s)?.of(part) {
        aio64::command(s, cmd::CUSTOM_SET, &[part.wire(), 0])?;
    }
    let id = match part {
        Part::Pump => cmd::PUMP_LEDS,
        Part::Fans => cmd::FAN_LEDS,
    };
    aio64::send(s, id, &encode_leds(&e, p.leds(part)))?;
    s.kept(key, e, |s| leds_of(s, &p, part).map(|l| l.effect))
}

// ---- dump -----------------------------------------------------------------------

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Some(p) = Params::of(cap) else {
        return out.not_implemented(cap);
    };
    out.read(s, "device info (01)", |s| info(s).map(|i| i.describe(true)));
    out.read(s, "pump (12)", |s| pump(s).map(|v| v.describe(&p)));
    out.read(s, "liquid temperature (12)", |s| {
        pump_12(s).map(|v| celsius(v.liquid))
    });
    out.read(s, "fans (20)", |s| fans(s).map(|v| v.describe(&p)));
    out.read(s, "errors (a0)", |s| errors(s).map(|e| e.to_string()));
    out.read(s, "LED brightness (72)", |s| {
        brightness(s).map(|b| format!("pump {}, fans {}", b.pump, b.fans))
    });
    out.read(s, "host frames (82)", |s| {
        host_frames(s).map(|h| format!("pump {}, fans {}", on_off(h.pump), on_off(h.fans)))
    });
    out.read(s, "pump-cap LEDs (34)", |s| {
        leds(s, Part::Pump).map(|l| l.effect.to_string())
    });
    out.read(s, "fan LEDs (42)", |s| {
        leds(s, Part::Fans).map(|l| l.effect.to_string())
    });
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::catalog::by_pid;
    use crate::proto::aio64::fake::{hanbo, FakeAio};
    use crate::Error;

    fn green() -> Rgb {
        Rgb(0, 0xff, 0)
    }

    #[test]
    fn the_entry() {
        let p = Params::of(&hanbo().caps[0]).unwrap();
        assert_eq!(
            p.modes.iter().map(|m| (m.id, m.name)).collect::<Vec<_>>(),
            [(1, "quiet"), (2, "normal"), (3, "performance")]
        );
        assert_eq!((p.pump_leds, p.fan_strips, p.fan_leds), (16, 3, 18));
        // Our own limit, not the entry's: the table carries no duty range.
        assert_eq!(p.duty, AIO_DUTY);
        assert_eq!((p.min_duty(), p.max_duty()), (20, 100));
        assert_eq!(p.mode_name(0), "none");
        assert_eq!(p.mode_name(9), "mode 9");
        assert_eq!(p.mode("performance").unwrap().id, 3);
    }

    #[test]
    fn reads_the_state() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        let p = params(&s).unwrap();
        let pump = pump(&mut s).unwrap();
        assert_eq!(
            pump,
            Pump {
                connected: true,
                set: Cooling { mode: 2, duty: 50 },
                actual: Cooling { mode: 2, duty: 49 },
                liquid: 315,
                rpm: 2412,
            }
        );
        assert_eq!(pump.describe(&p), "normal, 50 % (runs at 49 %), 2412 rpm");
        assert_eq!(celsius(pump.liquid), "31.5 °C");
        let fans = fans(&mut s).unwrap();
        assert_eq!(
            fans.describe(&p),
            "quiet, 20 % (runs at 21 %), 840 rpm, 2 fans"
        );
        let i = info(&mut s).unwrap();
        assert_eq!(i.id, "XX0000A00000004");
        assert_eq!((i.firmware, i.hardware, i.mode), ([1, 2, 3], [2, 0, 1], 1));
        assert_eq!(
            i.describe(true),
            "firmware 1.2.3, hardware 2.0.1, 360 mm, id ***********0004"
        );
        assert_eq!(errors(&mut s).unwrap().to_string(), "none");
        assert_eq!(
            brightness(&mut s).unwrap(),
            Brightness { pump: 80, fans: 60 }
        );
        let l = leds(&mut s, Part::Pump).unwrap();
        assert_eq!(l.colors.len(), 16);
        assert_eq!(l.effect.to_string(), "static 00ff00");
        assert_eq!(leds(&mut s, Part::Fans).unwrap().colors.len(), 18);
        assert_eq!(aio.sent_lines(), ["12", "20", "01", "a0", "72", "34", "42"]);
    }

    #[test]
    fn decodes_what_runs_and_what_is_wrong() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        let p = params(&s).unwrap();
        aio.set(cmd::PUMP_STATE, &[1, 3, 1, 40, 9, 0x0b, 0xb8, 80, 20]);
        assert_eq!(
            pump(&mut s).unwrap().describe(&p),
            "performance, 80 % (runs quiet, 20 %), 3000 rpm"
        );
        aio.set(cmd::PUMP_STATE, &[0]);
        assert_eq!(pump(&mut s).unwrap().describe(&p), "not connected");
        aio.set(cmd::FAN_STATE, &[0, 0]);
        assert_eq!(fans(&mut s).unwrap().describe(&p), "no fans detected");
        aio.set(cmd::ERRORS, &[0x91]);
        assert_eq!(
            errors(&mut s).unwrap().to_string(),
            "pump not connected, fans not connected, no SATA power"
        );
        // Breathing in random colours; a wave turning anticlockwise.
        aio.set(cmd::PUMP_LEDS_GET, &[3, 0, 0, 0, 0, 0, 1, 2, 3]);
        assert_eq!(
            leds(&mut s, Part::Pump).unwrap().effect.to_string(),
            "breathing random"
        );
        aio.set(cmd::FAN_LEDS_GET, &[1, 0, 0, 2, 0, 0]);
        assert_eq!(
            leds(&mut s, Part::Fans).unwrap().effect.to_string(),
            "wave anticlockwise"
        );
        aio.set(cmd::FAN_LEDS_GET, &[7]);
        assert_eq!(
            leds(&mut s, Part::Fans).unwrap().effect.to_string(),
            "host frames"
        );
    }

    #[test]
    fn sets_cooling_after_a_read_and_reads_it_back() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        let perf = Cooling { mode: 3, duty: 80 };
        assert!(matches!(
            set_cooling(&mut s, Part::Pump, perf),
            Err(Error::NotRead(_))
        ));
        assert!(aio.sent().is_empty());
        pump(&mut s).unwrap();
        aio.clear_log();
        set_cooling(&mut s, Part::Pump, perf).unwrap();
        assert_eq!(aio.sent_lines(), ["14 0350", "12"]);
        assert_eq!(pump(&mut s).unwrap().set, perf);

        // The fans need their own read.
        let quiet = Cooling { mode: 1, duty: 20 };
        assert!(matches!(
            set_cooling(&mut s, Part::Fans, quiet),
            Err(Error::NotRead(_))
        ));
        fans(&mut s).unwrap();
        aio.clear_log();
        set_cooling(&mut s, Part::Fans, Cooling { mode: 2, duty: 65 }).unwrap();
        assert_eq!(aio.sent_lines(), ["22 0241", "20"]);

        // Out of range: refused before anything is sent.
        aio.clear_log();
        for c in [
            Cooling { mode: 0, duty: 50 },
            Cooling { mode: 4, duty: 50 },
            Cooling { mode: 1, duty: 19 },
            Cooling { mode: 3, duty: 101 },
        ] {
            assert!(
                matches!(
                    set_cooling(&mut s, Part::Pump, c),
                    Err(Error::InvalidArgument(_))
                ),
                "{c:?}"
            );
        }
        assert!(aio.sent().is_empty());

        // A cooler that keeps its old mode; one that refuses.
        aio.keep_writes(false);
        assert!(matches!(
            set_cooling(&mut s, Part::Pump, quiet),
            Err(Error::NotKept(_))
        ));
        aio.keep_writes(true);
        pump(&mut s).unwrap();
        aio.refuse(cmd::PUMP_SET, 0);
        assert!(matches!(
            set_cooling(&mut s, Part::Pump, quiet),
            Err(Error::Io(_))
        ));
    }

    #[test]
    fn sets_led_effects() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        let red = LedEffect {
            mode: LedMode::Static,
            color: Some(Rgb(0xff, 0x10, 0x00)),
            direction: Direction::None,
        };
        assert!(matches!(
            set_leds(&mut s, Part::Pump, red),
            Err(Error::NotRead(_))
        ));
        leds(&mut s, Part::Pump).unwrap();
        aio.clear_log();
        set_leds(&mut s, Part::Pump, red).unwrap();
        let sent = aio.sent();
        assert_eq!(sent.len(), 3);
        assert_eq!(sent[0], (cmd::CUSTOM_GET, vec![]));
        // Static, one colour, 16 LEDs in GRB.
        assert_eq!(sent[1].0, cmd::PUMP_LEDS);
        let payload = &aio.hid.sent()[1].1[3..];
        assert_eq!(&payload[..6], &[4, 0, 0, 0, 1, 0]);
        assert!(payload[6..6 + 3 * 16]
            .chunks(3)
            .all(|g| g == [0x10, 0xff, 0x00]));
        assert!(payload[6 + 3 * 16..].iter().all(|&b| b == 0));
        assert_eq!(sent[2], (cmd::PUMP_LEDS_GET, vec![]));
        assert_eq!(leds(&mut s, Part::Pump).unwrap().effect, red);

        // The fans, from host frames: those are turned off first.
        aio.set(cmd::CUSTOM_GET, &[1, 1]);
        leds(&mut s, Part::Fans).unwrap();
        aio.clear_log();
        let wave = LedEffect {
            mode: LedMode::Wave,
            color: None,
            direction: Direction::Clockwise,
        };
        set_leds(&mut s, Part::Fans, wave).unwrap();
        let lines = aio.sent_lines();
        assert_eq!(lines[..2], ["82", "80 01"]);
        assert_eq!(lines[2], "40 01000001");
        assert_eq!(lines[3], "42");
        assert_eq!(
            aio.get(cmd::CUSTOM_GET),
            [1, 0],
            "the pump keeps its frames"
        );
        assert_eq!(leds(&mut s, Part::Fans).unwrap().effect, wave);

        // Breathing in random colours, and off.
        set_leds(&mut s, Part::Fans, LedEffect::plain(LedMode::Breathing)).unwrap();
        set_leds(&mut s, Part::Fans, LedEffect::plain(LedMode::Off)).unwrap();
        assert_eq!(
            leds(&mut s, Part::Fans).unwrap().effect,
            LedEffect::plain(LedMode::Off)
        );

        // What the firmware cannot run is refused before anything is sent.
        aio.clear_log();
        for e in [
            LedEffect::plain(LedMode::Static),
            LedEffect::plain(LedMode::Custom),
            LedEffect::plain(LedMode::Other(9)),
            LedEffect {
                color: Some(green()),
                ..LedEffect::plain(LedMode::Spectrum)
            },
            LedEffect {
                direction: Direction::Clockwise,
                ..LedEffect::plain(LedMode::Fire)
            },
        ] {
            assert!(
                matches!(
                    set_leds(&mut s, Part::Pump, e),
                    Err(Error::InvalidArgument(_))
                ),
                "{e:?}"
            );
        }
        assert!(aio.sent().is_empty());

        // A cooler that ignores the write: the read-back says so.
        aio.keep_writes(false);
        assert!(matches!(
            set_leds(&mut s, Part::Pump, LedEffect::plain(LedMode::Fire)),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn sets_brightness() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        assert!(matches!(
            set_brightness(&mut s, Part::Fans, 30),
            Err(Error::NotRead(_))
        ));
        brightness(&mut s).unwrap();
        aio.clear_log();
        set_brightness(&mut s, Part::Fans, 30).unwrap();
        assert_eq!(aio.sent_lines(), ["70 011e", "72"]);
        assert_eq!(
            brightness(&mut s).unwrap(),
            Brightness { pump: 80, fans: 30 }
        );
        set_brightness(&mut s, Part::Pump, 0).unwrap();
        assert!(matches!(
            set_brightness(&mut s, Part::Pump, 101),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn short_or_odd_answers_are_not_reads() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        // `00 73 02`: the header of the brightness answer and no data.
        aio.cut(cmd::BRIGHTNESS_GET, 3);
        assert!(matches!(brightness(&mut s), Err(Error::Io(_))));
        assert!(matches!(
            set_brightness(&mut s, Part::Pump, 0),
            Err(Error::NotRead(_))
        ));
        // Cut after the pump's brightness: the fans' is missing.
        aio.cut(cmd::BRIGHTNESS_GET, 4);
        assert!(brightness(&mut s).is_err());
        // A write of 0 is not verified by a read-back that ran short.
        aio.cut(cmd::BRIGHTNESS_GET, 65);
        brightness(&mut s).unwrap();
        aio.keep_writes(false);
        aio.cut(cmd::BRIGHTNESS_GET, 3);
        assert!(set_brightness(&mut s, Part::Pump, 0).is_err());
        assert!(!s.ledger().has(BRIGHTNESS));

        // Out of range: brightness past 100.
        aio.cut(cmd::BRIGHTNESS_GET, 65);
        aio.set(cmd::BRIGHTNESS_GET, &[80, 200]);
        assert!(matches!(brightness(&mut s), Err(Error::Io(_))));

        // The pump and fan states, cut before their duty cycles.
        aio.cut(cmd::PUMP_STATE, 10);
        assert!(pump(&mut s).is_err());
        assert!(matches!(
            set_cooling(&mut s, Part::Pump, Cooling { mode: 2, duty: 60 }),
            Err(Error::NotRead(_))
        ));
        aio.cut(cmd::FAN_STATE, 10);
        assert!(fans(&mut s).is_err());
        aio.cut(cmd::FAN_STATE, 11);
        assert!(fans(&mut s).is_ok());
        aio.set(cmd::FAN_STATE, &[2, 1, 1, 1, 0x03, 0x48, 120, 21]);
        assert!(fans(&mut s).is_err());

        aio.cut(cmd::PUMP_LEDS_GET, 20);
        assert!(leds(&mut s, Part::Pump).is_err());
        aio.cut(cmd::INFO, 30);
        assert!(info(&mut s).is_err());
        aio.cut(cmd::ERRORS, 3);
        assert!(errors(&mut s).is_err());
        aio.cut(cmd::CUSTOM_GET, 4);
        assert!(host_frames(&mut s).is_err());
    }

    #[test]
    fn what_the_entry_lacks_is_refused() {
        let fake = testing::fake();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(pump(&mut m), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_leds(&mut m, Part::Pump, LedEffect::plain(LedMode::Off)),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn dump_reads_only() {
        let aio = FakeAio::new();
        let mut s = aio.session();
        s.set_read_only(true);
        let mut out = Readings::default();
        super::dump(&mut s, &hanbo().caps[0], &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| format!("{}: {}", r.name, r.value.as_ref().unwrap()))
            .collect();
        assert_eq!(
            lines,
            [
                "device info (01): firmware 1.2.3, hardware 2.0.1, 360 mm, id ***********0004",
                "pump (12): normal, 50 % (runs at 49 %), 2412 rpm",
                "liquid temperature (12): 31.5 °C",
                "fans (20): quiet, 20 % (runs at 21 %), 840 rpm, 2 fans",
                "errors (a0): none",
                "LED brightness (72): pump 80, fans 60",
                "host frames (82): pump off, fans off",
                "pump-cap LEDs (34): static 00ff00",
                "fan LEDs (42): static 00ff00",
            ]
        );
        assert!(out.items.iter().all(|r| !r.frames.is_empty()));
        assert!(aio
            .sent()
            .iter()
            .all(|(c, _)| crate::proto::aio64::is_read(*c)));
    }

    #[test]
    fn only_the_hanbo_has_it() {
        for d in crate::catalog::all() {
            let has = d.caps.iter().any(|c| Params::of(c).is_some());
            assert_eq!(has, d.pid == 0x0f35, "{}", d.name);
        }
        assert!(by_pid(0x0f35).unwrap().p25().is_none());
    }
}
