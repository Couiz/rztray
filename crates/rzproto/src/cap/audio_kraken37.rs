//! Audio, lighting and identity over the Kraken 37-byte reports
//! ([`crate::proto::kraken37`]): Kraken TE's USB audio controller, Kraken
//! Kitty Edition, Kraken X USB, Kraken Ultimate, the BlackShark V2 USB
//! sound card, Kraken V3 HyperSense, V3, V3 X, V4 X, Kitty V2 and Kitty V2
//! Pro.
//!
//! Two groups (docs/protocol.md section 4.4): the base models (TE,
//! X USB, Ultimate, the sound card) read their identity from memory;
//! the extended models (the Kitty Edition, Kraken V3, V3 X, V4 X, Kitty
//! V2 and V2 Pro) add the lighting, sidetone and haptics reports. What each model gets is in [`Model`]:
//!
//! - **Sidetone.** Only two classes set it on the device. The TE writes a
//!   level of 0..16 to RAM at 0x1277 (0 is off, there is no switch); the
//!   Kraken V3 and V3 HyperSense send `70 01 01 <on>
//!   <level>` and read `70 81`. Every other model gets its sidetone from
//!   Windows (the THX capture endpoint, or a Windows audio service on the
//!   Kitty V2), so it is not offered here although the catalog bit is set.
//! - **Lighting** ([`light`], [`brightness`]): report 0x40 on the models
//!   with Chroma. The extended models take a region byte
//!   (writes go to 15, all; reads ask region 1, as Synapse does), the
//!   Ultimate a layout with the region at 0 and the effect id only. The
//!   Kitty Edition's LEDs are a separate USB device (0F19); the TE, X USB
//!   and the sound card have none Synapse shows.
//! - **Haptics** on the V3 HyperSense: read only here ([`haptics`]); the
//!   intensity range Synapse writes is not known.
//! - **Battery:** none of these is wireless.
//!
//! Writes are only what Synapse writes: no EEPROM write, and the one RAM
//! write is the TE's sidetone level. Untested devices write a setting
//! only after reading it (`Session::may_write`) and read it back after.
//!
//! None of this was checked on hardware.

use std::fmt;

use super::{Family, Level, Setting, Switch};
use crate::cap::{from_percent, invalid, to_percent, unsupported, CapKind, Reading, Readings};
use crate::catalog::{AudioMask, DeviceInfo, Span};
use crate::effect::Rgb;
use crate::proto::kraken37::{self, id, sub, Memory, Reply, OUT_LEN};
use crate::session::{Dir, Session};
use crate::{Error, Result, SettingKey};

// ---- the models -------------------------------------------------------------------

/// The model of each PID of the family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// 0520, Kraken Tournament Edition's USB audio controller.
    Te,
    /// 0521, Kraken Kitty Edition.
    Kitty,
    /// 0526, Kraken X USB.
    XUsb,
    /// 0527, Kraken Ultimate.
    Ultimate,
    /// 0529, BlackShark V2's USB sound card.
    SoundCard,
    /// 0533 Kraken V3 HyperSense, 0549 Kraken V3.
    KrakenV3,
    /// 0537 Kraken V3 X, 056D Kraken V4 X.
    KrakenV3X,
    /// 0554, Kraken Kitty V2 Pro.
    KittyV2Pro,
    /// 0560, Kraken Kitty V2.
    KittyV2,
}

/// How a model sets its sidetone on the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidetoneKind {
    /// A level of 0..16 in RAM; 0 is off.
    Ram,
    /// Reports 0x70 and 0x71: on/off and a level.
    Report,
}

/// The lighting report's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// The extended models: `40 01 <1> <region> <effect> <n> rgb...`.
    Region,
    /// The Kraken Ultimate: `40 01 00 00 <effect>`.
    Ultimate,
}

/// The TE's sidetone level in RAM, 0..16.
const TE_SIDETONE: u16 = 0x1277;
const TE_SIDETONE_MAX: u8 = 16;
/// The TE's surround LED byte in RAM (bit 3), read by the probe only.
const TE_SURROUND: u16 = 0x15fd;
/// The firmware, two EEPROM bytes.
const FIRMWARE: u16 = 0x0030;
/// Serial (22 bytes), edition and hardware id in the EEPROM; the TE keeps
/// the first two elsewhere.
const SERIAL: u16 = 0x7f00;
const EDITION: u16 = 0x7f20;
const HARDWARE_ID: u16 = 0x7f21;
const TE_SERIAL: u16 = 0x3fb0;
const TE_EDITION: u16 = 0x3fe0;
const SERIAL_LEN: usize = 22;

/// The lighting region of writes (all) and of reads.
const REGION_ALL: u8 = 15;
const REGION_READ: u8 = 1;
/// The audio meter's intensity Synapse sends when it has none.
pub const DEFAULT_INTENSITY: u8 = 4;

impl Model {
    /// The model of a PID, when it is one of this family.
    pub fn of(pid: u16) -> Option<Model> {
        Some(match pid {
            0x0520 => Model::Te,
            0x0521 => Model::Kitty,
            0x0526 => Model::XUsb,
            0x0527 => Model::Ultimate,
            0x0529 => Model::SoundCard,
            0x0533 | 0x0549 => Model::KrakenV3,
            0x0537 | 0x056d => Model::KrakenV3X,
            0x0554 => Model::KittyV2Pro,
            0x0560 => Model::KittyV2,
            _ => return None,
        })
    }

    /// The model's products.
    pub fn name(self) -> &'static str {
        match self {
            Model::Te => "Kraken Tournament Edition",
            Model::Kitty => "Kraken Kitty Edition",
            Model::XUsb => "Kraken X USB",
            Model::Ultimate => "Kraken Ultimate",
            Model::SoundCard => "BlackShark V2 USB sound card",
            Model::KrakenV3 => "Kraken V3, V3 HyperSense",
            Model::KrakenV3X => "Kraken V3 X, V4 X",
            Model::KittyV2Pro => "Kraken Kitty V2 Pro",
            Model::KittyV2 => "Kraken Kitty V2",
        }
    }

    /// Whether it is an extended model (lighting, sidetone and haptics
    /// reports, the firmware in four nibbles, the hardware id), not a
    /// base one.
    fn is_device_class(self) -> bool {
        matches!(
            self,
            Model::Kitty | Model::KrakenV3 | Model::KrakenV3X | Model::KittyV2Pro | Model::KittyV2
        )
    }

    fn sidetone(self) -> Option<SidetoneKind> {
        match self {
            Model::Te => Some(SidetoneKind::Ram),
            Model::KrakenV3 => Some(SidetoneKind::Report),
            _ => None,
        }
    }

    fn layout(self) -> Option<Layout> {
        match self {
            Model::KrakenV3 | Model::KrakenV3X | Model::KittyV2Pro | Model::KittyV2 => {
                Some(Layout::Region)
            }
            Model::Ultimate => Some(Layout::Ultimate),
            Model::Te | Model::Kitty | Model::XUsb | Model::SoundCard => None,
        }
    }

    fn serial_at(self) -> u16 {
        if self == Model::Te {
            TE_SERIAL
        } else {
            SERIAL
        }
    }

    fn edition_at(self) -> u16 {
        if self == Model::Te {
            TE_EDITION
        } else {
            EDITION
        }
    }
}

/// The model of the session's device, else [`Error::Unsupported`].
fn model(s: &Session) -> Result<Model> {
    Model::of(s.info().pid).ok_or_else(|| {
        Error::Unsupported(format!(
            "{} does not talk the Kraken 37-byte reports",
            s.info().name
        ))
    })
}

/// Haptics are on the V3 HyperSense only, of the two Kraken V3 PIDs.
const HYPERSENSE: u16 = 0x0533;

// ---- requests ---------------------------------------------------------------------

fn read(s: &mut Session, head: &[u8], reply: Reply, need: usize) -> Result<Vec<u8>> {
    let r = kraken37::read(&mut s.port(), &kraken37::frame(head), reply)?;
    if r.len() < need {
        return Err(kraken37::short(&r));
    }
    Ok(r)
}

fn write(s: &mut Session, f: &[u8; OUT_LEN]) -> Result<()> {
    kraken37::write(&mut s.port(), f)
}

fn memory(s: &mut Session, mem: Memory, addr: u16, len: usize) -> Result<Vec<u8>> {
    kraken37::read_memory(&mut s.port(), mem, addr, len)
}

// ---- audio ------------------------------------------------------------------------

/// The family of an entry: the sidetone encoding of its model, `None` for
/// the models that set nothing audio on the device.
pub(super) fn family(info: &DeviceInfo) -> Option<&'static dyn Family> {
    match Model::of(info.pid)?.sidetone()? {
        SidetoneKind::Ram => Some(&RamSidetone),
        SidetoneKind::Report => Some(&ReportSidetone),
    }
}

/// The TE: a level in RAM, no switch.
struct RamSidetone;

impl Family for RamSidetone {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        what == Setting::Level(Level::Sidetone) && what.in_mask(ops)
    }

    /// The device's own steps: Synapse scales its 0..100 to
    /// `floor(v / 100 * 16)` and reads the raw value back.
    fn level_range(&self, _what: Level) -> Span<u8> {
        Span::new(0, TE_SIDETONE_MAX)
    }

    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Sidetone => Ok(memory(s, Memory::Ram, TE_SIDETONE, 1)?[0]),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Sidetone => write(s, &kraken37::ram_write_frame(TE_SIDETONE, &[v])?),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }
}

/// The Kraken V3 and V3 HyperSense: on/off and a level in one report.
struct ReportSidetone;

/// `70 81` -> `71 81 00 <on> <level>`.
fn sidetone(s: &mut Session) -> Result<(bool, u8)> {
    let r = read(
        s,
        &[id::SIDETONE, sub::get(sub::SIDETONE)],
        Reply::sub(id::SIDETONE_REPLY, sub::get(sub::SIDETONE)),
        5,
    )?;
    Ok((r[3] != 0, r[4]))
}

/// `70 01 01 <on> <level>`, unanswered.
fn set_sidetone(s: &mut Session, on: bool, level: u8) -> Result<()> {
    write(
        s,
        &kraken37::frame(&[id::SIDETONE, sub::SIDETONE, 1, on as u8, level]),
    )
}

impl Family for ReportSidetone {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        matches!(
            what,
            Setting::Level(Level::Sidetone) | Setting::Switch(Switch::Sidetone)
        ) && what.in_mask(ops)
    }

    /// Synapse passes its 0..100 straight through.
    fn level(&self, s: &mut Session, what: Level) -> Result<u8> {
        match what {
            Level::Sidetone => Ok(sidetone(s)?.1),
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    /// The report carries both: the switch is read first and kept.
    fn set_level(&self, s: &mut Session, what: Level, v: u8) -> Result<()> {
        match what {
            Level::Sidetone => {
                let (on, _) = sidetone(s)?;
                set_sidetone(s, on, v)
            }
            Level::Volume => unsupported(Setting::Level(what)),
        }
    }

    fn switch(&self, s: &mut Session, what: Switch) -> Result<bool> {
        match what {
            Switch::Sidetone => Ok(sidetone(s)?.0),
            _ => unsupported(Setting::Switch(what)),
        }
    }

    /// The level is read first and kept.
    fn set_switch(&self, s: &mut Session, what: Switch, on: bool) -> Result<()> {
        match what {
            Switch::Sidetone => {
                let (_, level) = sidetone(s)?;
                set_sidetone(s, on, level)
            }
            _ => unsupported(Setting::Switch(what)),
        }
    }
}

// ---- lighting ---------------------------------------------------------------------

/// A lighting effect of these headsets (effect ids 0, 1, 2, 3, 4 and 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Off,
    Static(Rgb),
    /// One colour, or two in turn.
    Breathing(Rgb, Option<Rgb>),
    Spectrum,
    /// The LEDs follow the sound.
    AudioMeter {
        intensity: u8,
    },
    /// Frames sent by a program (Synapse's lighting engine); read only.
    CustomFrame,
    /// An effect id this crate does not model; read only.
    Other(u8),
}

mod effect_id {
    pub const OFF: u8 = 0;
    pub const STATIC: u8 = 1;
    pub const BREATHING: u8 = 2;
    pub const SPECTRUM: u8 = 3;
    pub const AUDIO_METER: u8 = 4;
    pub const CUSTOM: u8 = 8;
}

impl Light {
    pub fn id(&self) -> u8 {
        match *self {
            Light::Off => effect_id::OFF,
            Light::Static(_) => effect_id::STATIC,
            Light::Breathing(..) => effect_id::BREATHING,
            Light::Spectrum => effect_id::SPECTRUM,
            Light::AudioMeter { .. } => effect_id::AUDIO_METER,
            Light::CustomFrame => effect_id::CUSTOM,
            Light::Other(id) => id,
        }
    }

    /// The colours the effect carries.
    fn colors(&self) -> Vec<Rgb> {
        match *self {
            Light::Static(c) => vec![c],
            Light::Breathing(a, b) => std::iter::once(a).chain(b).collect(),
            _ => Vec::new(),
        }
    }

    /// From a `41 81` answer in the region layout: `[4]` the effect, `[5]`
    /// the number of colours, the colours from `[6]`, `[12]` the audio
    /// meter's intensity. An answer that ends before the bytes its effect
    /// needs is an error, not zeros.
    fn decode_region(r: &[u8]) -> Result<Light> {
        let byte = |i: usize| r.get(i).copied().unwrap_or(0);
        let rgb = |i: usize| Rgb(byte(i), byte(i + 1), byte(i + 2));
        let n = byte(5);
        let need = match byte(4) {
            effect_id::STATIC if n >= 1 => 9,
            effect_id::BREATHING if n >= 2 => 12,
            effect_id::BREATHING if n >= 1 => 9,
            effect_id::AUDIO_METER => 13,
            _ => 6,
        };
        if r.len() < need {
            return Err(kraken37::short(r));
        }
        Ok(match byte(4) {
            effect_id::OFF => Light::Off,
            effect_id::STATIC if n >= 1 => Light::Static(rgb(6)),
            effect_id::BREATHING if n >= 1 => Light::Breathing(rgb(6), (n >= 2).then(|| rgb(9))),
            effect_id::SPECTRUM => Light::Spectrum,
            effect_id::AUDIO_METER => Light::AudioMeter {
                intensity: byte(12),
            },
            effect_id::CUSTOM => Light::CustomFrame,
            id => Light::Other(id),
        })
    }

    /// From the Ultimate's `41 81` answer: the effect id only, at `[4]`.
    fn decode_ultimate(r: &[u8]) -> Light {
        match r.get(4).copied().unwrap_or(0) {
            effect_id::OFF => Light::Off,
            effect_id::SPECTRUM => Light::Spectrum,
            effect_id::CUSTOM => Light::CustomFrame,
            id => Light::Other(id),
        }
    }
}

/// `off`, `static ff0000`, `breathing ff0000 0000ff`, `spectrum`,
/// `audio meter, intensity 4`, `custom frame`, `effect 0x07`.
impl fmt::Display for Light {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Light::Off => f.write_str("off"),
            Light::Static(c) => write!(f, "static {c}"),
            Light::Breathing(a, None) => write!(f, "breathing {a}"),
            Light::Breathing(a, Some(b)) => write!(f, "breathing {a} {b}"),
            Light::Spectrum => f.write_str("spectrum"),
            Light::AudioMeter { intensity } => write!(f, "audio meter, intensity {intensity}"),
            Light::CustomFrame => f.write_str("custom frame"),
            Light::Other(id) => write!(f, "effect {id:#04x}"),
        }
    }
}

/// The write-after-read keys of the effect and the brightness.
const KEY_LIGHT: SettingKey = SettingKey::new(CapKind::Lighting, 1);
const KEY_BRIGHTNESS: SettingKey = SettingKey::new(CapKind::Lighting, 2);

fn layout(s: &Session) -> Result<Layout> {
    model(s)?.layout().ok_or_else(|| {
        Error::Unsupported(format!(
            "{} has no lighting these reports reach",
            s.info().name
        ))
    })
}

/// Whether the entry's model has lighting over these reports.
pub fn has_lighting(info: &DeviceInfo) -> bool {
    Model::of(info.pid).is_some_and(|m| m.layout().is_some())
}

/// The effects [`set_light`] takes on the entry's model, by name.
pub fn light_names(info: &DeviceInfo) -> &'static [&'static str] {
    match Model::of(info.pid).and_then(Model::layout) {
        Some(Layout::Region) => &["off", "static", "breathing", "spectrum", "audio-meter"],
        Some(Layout::Ultimate) => &["off", "spectrum"],
        None => &[],
    }
}

fn read_light(s: &mut Session) -> Result<Light> {
    let reply = Reply::sub(id::LIGHTING_REPLY, sub::get(sub::EFFECT));
    let get = sub::get(sub::EFFECT);
    Ok(match layout(s)? {
        Layout::Region => {
            Light::decode_region(&read(s, &[id::LIGHTING, get, 0, REGION_READ], reply, 6)?)?
        }
        Layout::Ultimate => Light::decode_ultimate(&read(s, &[id::LIGHTING, get, 0, 0], reply, 5)?),
    })
}

/// The effect the headset shows.
pub fn light(s: &mut Session) -> Result<Light> {
    s.reading(KEY_LIGHT, read_light)
}

/// The report that sets `l`, else why the model does not take it.
fn light_frame(layout: Layout, l: &Light) -> Result<[u8; OUT_LEN]> {
    match (layout, l) {
        (_, Light::CustomFrame | Light::Other(_)) => {
            invalid(format!("{l} cannot be set: it is read only"))
        }
        (Layout::Ultimate, Light::Off | Light::Spectrum) => {
            Ok(kraken37::frame(&[id::LIGHTING, sub::EFFECT, 0, 0, l.id()]))
        }
        (Layout::Ultimate, _) => invalid("this headset takes the effects off and spectrum only"),
        (Layout::Region, _) => {
            // `[2]` is 0 for a custom frame, else 1; `[5]` the colours.
            let colors = l.colors();
            let mut f = kraken37::frame(&[
                id::LIGHTING,
                sub::EFFECT,
                1,
                REGION_ALL,
                l.id(),
                colors.len() as u8,
            ]);
            for (i, c) in colors.iter().enumerate() {
                f[6 + 3 * i..9 + 3 * i].copy_from_slice(&[c.0, c.1, c.2]);
            }
            if let Light::AudioMeter { intensity } = *l {
                f[12] = intensity;
            }
            Ok(f)
        }
    }
}

/// Shows `l` on every LED, then reads it back on untested devices.
pub fn set_light(s: &mut Session, l: &Light) -> Result<()> {
    let f = light_frame(layout(s)?, l)?;
    s.may_write(KEY_LIGHT)?;
    write(s, &f)?;
    s.kept(KEY_LIGHT, *l, read_light)
}

fn read_brightness(s: &mut Session) -> Result<u8> {
    let get = sub::get(sub::BRIGHTNESS);
    let head: &[u8] = match layout(s)? {
        Layout::Region => &[id::LIGHTING, get, REGION_READ],
        Layout::Ultimate => &[id::LIGHTING, get, 0],
    };
    let r = read(s, head, Reply::sub(id::LIGHTING_REPLY, get), 5)?;
    Ok(to_percent(r[4]))
}

/// The lighting brightness in percent (`[4]` of the `41 82` answer,
/// 0..255).
pub fn brightness(s: &mut Session) -> Result<u8> {
    s.reading(KEY_BRIGHTNESS, read_brightness)
}

/// Sets the brightness of every LED, 0..100 %, as `round(p * 2.55)`.
pub fn set_brightness(s: &mut Session, percent: u8) -> Result<()> {
    let region = match layout(s)? {
        Layout::Region => REGION_ALL,
        Layout::Ultimate => 0,
    };
    if percent > 100 {
        return invalid("brightness must be 0..=100 %");
    }
    s.may_write(KEY_BRIGHTNESS)?;
    let f = kraken37::frame(&[
        id::LIGHTING,
        sub::BRIGHTNESS,
        0,
        region,
        from_percent(percent),
    ]);
    write(s, &f)?;
    s.kept(KEY_BRIGHTNESS, percent, read_brightness)
}

// ---- haptics ----------------------------------------------------------------------

/// The V3 HyperSense's haptics: on/off and the intensity, from `60 8b`
/// (with its checksum) -> `61 8b 00 00 <on> <intensity>`.
pub fn haptics(s: &mut Session) -> Result<(bool, u8)> {
    model(s)?;
    if s.info().pid != HYPERSENSE {
        return Err(Error::Unsupported(format!(
            "{} has no haptics",
            s.info().name
        )));
    }
    let get = sub::HAPTICS_GET;
    let f = kraken37::with_checksum(kraken37::frame(&[id::HAPTICS, get]));
    let r = kraken37::read(&mut s.port(), &f, Reply::sub(id::HAPTICS_REPLY, get))?;
    if r.len() < 6 {
        return Err(kraken37::short(&r));
    }
    Ok((r[4] == 1, r[5]))
}

// ---- identity ---------------------------------------------------------------------

/// The firmware version as Synapse shows it: four nibbles of the two
/// bytes at 0x0030 on the extended models, the two bytes and
/// `.0.0` on the others.
pub fn firmware(s: &mut Session) -> Result<String> {
    let m = model(s)?;
    let d = memory(s, Memory::Eeprom, FIRMWARE, 2)?;
    let (lo, hi) = (d[0], d[1]);
    Ok(if m.is_device_class() {
        format!("{}.{}.{}.{}", hi >> 4, hi & 15, lo >> 4, lo & 15)
    } else {
        format!("{hi}.{lo}.0.0")
    })
}

/// The serial number: up to 22 printable characters.
pub fn serial(s: &mut Session) -> Result<String> {
    let at = model(s)?.serial_at();
    let d = memory(s, Memory::Eeprom, at, SERIAL_LEN)?;
    Ok(d.iter()
        .filter(|&&c| (32..127).contains(&c))
        .map(|&c| c as char)
        .collect())
}

/// The edition byte.
pub fn edition(s: &mut Session) -> Result<u8> {
    let at = model(s)?.edition_at();
    Ok(memory(s, Memory::Eeprom, at, 1)?[0])
}

/// The hardware id byte (the extended models).
pub fn hardware_id(s: &mut Session) -> Result<u8> {
    if !model(s)?.is_device_class() {
        return Err(Error::Unsupported(format!(
            "{} has no hardware id",
            s.info().name
        )));
    }
    Ok(memory(s, Memory::Eeprom, HARDWARE_ID, 1)?[0])
}

/// Reads `len` bytes of the device's memory. Reads only: there is no
/// memory write here.
pub fn read_memory(s: &mut Session, mem: Memory, addr: u16, len: usize) -> Result<Vec<u8>> {
    model(s)?;
    memory(s, mem, addr, len)
}

// ---- dumps ------------------------------------------------------------------------

/// `ab12` without the trailing zeros, `00` when all are zero.
fn hex_trimmed(d: &[u8]) -> String {
    let used = d.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
    if used == 0 {
        return "00".into();
    }
    d[..used].iter().map(|x| format!("{x:02x}")).collect()
}

/// `****1234`: all but the last four characters masked.
fn mask(v: &str) -> String {
    let n = v.chars().count();
    v.chars()
        .enumerate()
        .map(|(i, c)| if i + 4 < n { '*' } else { c })
        .collect()
}

/// Masks the serial characters in the answers of a reading's frames (the
/// memory replies, `05` then the characters), all but the last four.
fn mask_frames(r: &mut Reading) {
    for f in &mut r.frames {
        if f.dir != Dir::In || f.bytes.first() != Some(&id::MEMORY_REPLY) {
            continue;
        }
        let end = f.bytes.len().min(1 + SERIAL_LEN);
        let data = &mut f.bytes[1..end];
        let n = data
            .iter()
            .rposition(|&c| (32..127).contains(&c))
            .map_or(0, |i| i + 1);
        for c in &mut data[..n.saturating_sub(4)] {
            *c = b'*';
        }
    }
}

/// Reads the serial into `out`, masked unless `full`.
fn dump_serial(s: &mut Session, out: &mut Readings, name: &str, full: bool, at: u16) {
    out.read(s, name, |s| {
        let d = memory(s, Memory::Eeprom, at, SERIAL_LEN)?;
        let v: String = d
            .iter()
            .filter(|&&c| (32..127).contains(&c))
            .map(|&c| c as char)
            .collect();
        Ok(if full { v } else { mask(&v) })
    });
    if !full {
        if let Some(r) = out.items.last_mut() {
            mask_frames(r);
        }
    }
}

/// The identity reads of a dump: firmware, serial (masked unless
/// `full_serial`), edition and, on the extended models, the
/// hardware id.
pub fn dump_identity(s: &mut Session, out: &mut Readings, full_serial: bool) {
    let Ok(m) = model(s) else {
        return;
    };
    out.read(s, "model", |_| Ok(m.name().to_string()));
    out.read(s, "firmware", firmware);
    dump_serial(s, out, "serial", full_serial, m.serial_at());
    out.read(s, "edition", |s| edition(s).map(|e| e.to_string()));
    if m.is_device_class() {
        out.read(s, "hardware id", |s| hardware_id(s).map(|h| h.to_string()));
    }
}

/// The settings of a dump that are not in the entry's capabilities:
/// lighting and haptics, where the model has them.
pub fn dump_extras(s: &mut Session, out: &mut Readings) {
    let Ok(m) = model(s) else {
        return;
    };
    if m.layout().is_some() {
        out.read(s, "lighting effect", |s| light(s).map(|l| l.to_string()));
        out.read(s, "lighting brightness", |s| {
            brightness(s).map(|b| format!("{b} %"))
        });
    }
    if s.info().pid == HYPERSENSE {
        out.read(s, "haptics", |s| {
            haptics(s).map(|(on, i)| format!("{}, intensity {i}", if on { "on" } else { "off" }))
        });
    }
}

/// One raw read of the probe: the answer after its id, or the error.
fn probe(s: &mut Session, out: &mut Readings, name: &str, f: [u8; OUT_LEN], reply: Reply) {
    out.read(s, name, |s| {
        let r = kraken37::read(&mut s.port(), &f, reply)?;
        Ok(hex_trimmed(r.get(1..).unwrap_or(&[])))
    });
}

/// Every read Synapse has for the model's classes, and the memory it
/// reads at the addresses either base class uses: the probe of a dump.
/// Reads only. Serial numbers are masked unless `full_serial`.
pub fn dump_probe(s: &mut Session, out: &mut Readings, full_serial: bool) {
    let Ok(m) = model(s) else {
        return;
    };
    let mem = |mem: Memory, addr: u16, len: usize| -> [u8; OUT_LEN] {
        kraken37::read_frame(mem, addr, len).expect("a valid read")
    };
    let memory_reply = Reply::id(id::MEMORY_REPLY);
    for (what, addr, len) in [
        (Memory::Eeprom, FIRMWARE, 2),
        (Memory::Eeprom, EDITION, 2),
        (Memory::Eeprom, TE_EDITION, 1),
        (Memory::Ram, TE_SIDETONE, 1),
        (Memory::Ram, TE_SURROUND, 1),
    ] {
        let name = format!("probe {} {addr:04x} +{len}", what.name());
        probe(s, out, &name, mem(what, addr, len), memory_reply);
    }
    for at in [SERIAL, TE_SERIAL] {
        let name = format!("probe EEPROM {at:04x} +{SERIAL_LEN}");
        dump_serial(s, out, &name, full_serial, at);
    }
    let lit = |sub: u8| Reply::sub(id::LIGHTING_REPLY, sub);
    let get = sub::get;
    if m.is_device_class() {
        let reads = [
            (
                "probe lighting effect",
                kraken37::frame(&[id::LIGHTING, get(sub::EFFECT), 0, REGION_READ]),
                lit(get(sub::EFFECT)),
            ),
            (
                "probe lighting brightness",
                kraken37::frame(&[id::LIGHTING, get(sub::BRIGHTNESS), REGION_READ]),
                lit(get(sub::BRIGHTNESS)),
            ),
            (
                "probe lighting on/off",
                kraken37::frame(&[id::LIGHTING, get(sub::CHROMA)]),
                lit(get(sub::CHROMA)),
            ),
            (
                "probe sidetone",
                kraken37::frame(&[id::SIDETONE, get(sub::SIDETONE)]),
                Reply::sub(id::SIDETONE_REPLY, get(sub::SIDETONE)),
            ),
            (
                "probe haptics",
                kraken37::with_checksum(kraken37::frame(&[id::HAPTICS, sub::HAPTICS_GET])),
                Reply::sub(id::HAPTICS_REPLY, sub::HAPTICS_GET),
            ),
        ];
        for (name, f, reply) in reads {
            probe(s, out, name, f, reply);
        }
    } else {
        probe(
            s,
            out,
            "probe mic noise cancellation",
            kraken37::frame(&[id::ANC_GET, sub::ANC]),
            Reply::id(id::ANC_REPLY),
        );
        let (effect, bright): (&[u8], &[u8]) = match m {
            Model::Ultimate => (
                &[id::LIGHTING, get(sub::EFFECT), 0, 0],
                &[id::LIGHTING, get(sub::BRIGHTNESS), 0],
            ),
            // The X USB's layout has no region byte.
            _ => (
                &[id::LIGHTING, get(sub::EFFECT), 0],
                &[id::LIGHTING, get(sub::BRIGHTNESS)],
            ),
        };
        probe(
            s,
            out,
            "probe lighting effect",
            kraken37::frame(effect),
            lit(get(sub::EFFECT)),
        );
        probe(
            s,
            out,
            "probe lighting brightness",
            kraken37::frame(bright),
            lit(get(sub::BRIGHTNESS)),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::super::*;
    use super::*;
    use crate::catalog::by_pid;
    use crate::io::fake::{Answer, FakeHid};
    use crate::proto::kraken37::{IN_LEN, OUT_LEN};
    use crate::session::Via;

    #[test]
    fn short_lighting_answers_are_errors() {
        let full = [0x41, 0x81, 0, 0, effect_id::STATIC, 1, 0xff, 0, 0];
        assert_eq!(
            Light::decode_region(&full).unwrap(),
            Light::Static(Rgb(0xff, 0, 0))
        );
        // Cut in the colour: not black.
        assert!(Light::decode_region(&full[..7]).is_err());
        let meter = [0x41, 0x81, 0, 0, effect_id::AUDIO_METER, 0];
        assert!(Light::decode_region(&meter).is_err());
        assert_eq!(
            Light::decode_region(&[0x41, 0x81, 0, 0, effect_id::OFF, 0]).unwrap(),
            Light::Off
        );
    }

    /// A Kraken: memory, sidetone, lighting and haptics as the reports
    /// read and write them. A volume event comes in before each answer.
    #[derive(Default)]
    struct Kraken {
        eeprom: HashMap<u16, u8>,
        ram: HashMap<u16, u8>,
        sidetone: (u8, u8),
        /// Bytes 4..13 of the last effect written.
        effect: [u8; 9],
        brightness: u8,
        haptics: (u8, u8),
        /// Answers nothing to these report ids.
        mute: Vec<u8>,
        /// Answers reads but keeps nothing written.
        ignore_writes: bool,
    }

    impl Kraken {
        fn answer(&mut self, b: &[u8]) -> Vec<Answer> {
            let mut r = vec![0u8; IN_LEN];
            r[0] = b[0] + 1;
            r[1] = b[1];
            if self.mute.contains(&b[0]) {
                return vec![];
            }
            let addr = u16::from_be_bytes([b[3], b[4]]);
            match (b[0], b[1]) {
                (0x04, 0x20) | (0x04, 0x00) => {
                    let mem = if b[1] == 0x20 {
                        &self.eeprom
                    } else {
                        &self.ram
                    };
                    for i in 0..b[2] as usize {
                        r[1 + i] = mem.get(&(addr + i as u16)).copied().unwrap_or(0);
                    }
                }
                (0x04, 0x40) => {
                    for i in 0..b[2] as usize {
                        if !self.ignore_writes {
                            self.ram.insert(addr + i as u16, b[5 + i]);
                        }
                    }
                    return vec![];
                }
                (0x70, 0x81) => {
                    r[3] = self.sidetone.0;
                    r[4] = self.sidetone.1;
                }
                (0x70, 0x01) => {
                    if !self.ignore_writes {
                        self.sidetone = (b[3], b[4]);
                    }
                    return vec![];
                }
                (0x40, 0x81) => r[4..13].copy_from_slice(&self.effect),
                (0x40, 0x01) => {
                    if !self.ignore_writes {
                        self.effect.copy_from_slice(&b[4..13]);
                    }
                    return vec![];
                }
                (0x40, 0x82) => r[4] = self.brightness,
                (0x40, 0x02) => {
                    if !self.ignore_writes {
                        self.brightness = b[4];
                    }
                    return vec![];
                }
                (0x60, 0x8b) => {
                    r[4] = self.haptics.0;
                    r[5] = self.haptics.1;
                }
                (0x32, 0x03) => {
                    r[0] = 0x30;
                    r[1] = 1;
                }
                _ => return vec![],
            }
            // Report 0x52, a volume event: not the answer.
            vec![Answer::Input(vec![0x52, 0x01]), Answer::Input(r)]
        }
    }

    /// A session of catalog entry `pid` over a fake Kraken.
    fn open(pid: u16) -> (Session, FakeHid, Arc<Mutex<Kraken>>) {
        let info = by_pid(pid).unwrap();
        let fake = FakeHid::new();
        let dev = Arc::new(Mutex::new(Kraken::default()));
        let d = dev.clone();
        fake.respond(move |via, b| {
            assert_eq!(via, Via::Report);
            assert_eq!(b.len(), OUT_LEN);
            d.lock().unwrap().answer(b)
        });
        let s = Session::with_io(info, info.link, Box::new(fake.clone())).unwrap();
        (s, fake, dev)
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// The reports sent, without their trailing zeros.
    fn sent(fake: &FakeHid) -> Vec<String> {
        fake.sent().iter().map(|(_, b)| hex_trimmed(b)).collect()
    }

    #[test]
    fn models_follow_synapse_classes() {
        let pids = [
            0x0520, 0x0521, 0x0526, 0x0527, 0x0529, 0x0533, 0x0537, 0x0549, 0x0554, 0x0560, 0x056d,
        ];
        for pid in pids {
            let info = by_pid(pid).unwrap();
            assert!(Model::of(pid).is_some(), "{}", info.name);
            assert!(
                matches!(
                    info.transport,
                    crate::catalog::TransportSpec::Hid {
                        channel: crate::catalog::HidChannel::Kraken37,
                        ..
                    }
                ),
                "{}",
                info.name
            );
        }
        assert_eq!(Model::of(0x0549), Some(Model::KrakenV3));
        assert_eq!(Model::of(0x056d), Some(Model::KrakenV3X));
        assert_eq!(Model::of(0x00e5), None);

        // Sidetone on the device: the TE (level only, 0..16) and the
        // Kraken V3 headsets; the rest set it through Windows.
        let te = by_pid(0x0520).unwrap();
        assert_eq!(settings(te), [Setting::Level(Level::Sidetone)]);
        assert_eq!(level_range(te, Level::Sidetone), Some(Span::new(0, 16)));
        for pid in [0x0533, 0x0549] {
            assert_eq!(
                settings(by_pid(pid).unwrap()),
                [
                    Setting::Switch(Switch::Sidetone),
                    Setting::Level(Level::Sidetone)
                ]
            );
        }
        for pid in [
            0x0521, 0x0526, 0x0527, 0x0529, 0x0537, 0x0554, 0x0560, 0x056d,
        ] {
            assert!(settings(by_pid(pid).unwrap()).is_empty(), "{pid:04x}");
        }
        // Lighting on the Chroma models.
        for pid in [0x0527, 0x0533, 0x0537, 0x0549, 0x0554, 0x0560, 0x056d] {
            assert!(has_lighting(by_pid(pid).unwrap()), "{pid:04x}");
        }
        for pid in [0x0520, 0x0521, 0x0526, 0x0529] {
            assert!(!has_lighting(by_pid(pid).unwrap()), "{pid:04x}");
            assert!(light_names(by_pid(pid).unwrap()).is_empty());
        }
        assert_eq!(light_names(by_pid(0x0527).unwrap()), ["off", "spectrum"]);
    }

    #[test]
    fn te_sidetone_is_a_ram_byte() {
        let (mut s, fake, dev) = open(0x0520);
        dev.lock().unwrap().ram.insert(0x1277, 9);
        // Writes need a read first on untested devices.
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 4),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 9);
        // Exact frame: RAM read of one byte at 0x1277, 37 bytes; the
        // queue was flushed and the event before the answer skipped.
        let out = &fake.sent()[0].1;
        assert_eq!(out.len(), 37);
        assert_eq!(hex(&out[..6]), "040001127700");
        assert_eq!(fake.flushes(), 1);
        assert_eq!(fake.frames().len(), 3);

        fake.clear_log();
        set_level(&mut s, Level::Sidetone, 16).unwrap();
        assert_eq!(sent(&fake), ["044001127710", "0400011277"]);
        assert_eq!(dev.lock().unwrap().ram[&0x1277], 16);
        // The device's steps only, and no switch.
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 17),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            switch(&mut s, Switch::Sidetone),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(
            level(&mut s, Level::Volume),
            Err(Error::Unsupported(_))
        ));
        // Read only: the write is refused before any I/O.
        s.set_read_only(true);
        fake.clear_log();
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 3),
            Err(Error::ReadOnly(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn kraken_v3_sidetone_switch_and_level_share_a_report() {
        let (mut s, fake, dev) = open(0x0549);
        dev.lock().unwrap().sidetone = (1, 40);
        assert!(switch(&mut s, Switch::Sidetone).unwrap());
        assert_eq!(level(&mut s, Level::Sidetone).unwrap(), 40);
        assert_eq!(hex(&fake.sent()[0].1[..3]), "708100");

        fake.clear_log();
        set_switch(&mut s, Switch::Sidetone, false).unwrap();
        // The level is read and kept, then the switch read back.
        assert_eq!(sent(&fake), ["7081", "7001010028", "7081"]);
        assert_eq!(dev.lock().unwrap().sidetone, (0, 40));

        fake.clear_log();
        set_level(&mut s, Level::Sidetone, 75).unwrap();
        assert_eq!(sent(&fake), ["7081", "700101004b", "7081"]);
        assert!(matches!(
            set_level(&mut s, Level::Sidetone, 101),
            Err(Error::InvalidArgument(_))
        ));

        // A device that keeps another value.
        dev.lock().unwrap().ignore_writes = true;
        assert!(matches!(
            set_switch(&mut s, Switch::Sidetone, true),
            Err(Error::NotKept(_))
        ));
        // A device that does not answer: the read times out.
        dev.lock().unwrap().mute.push(0x70);
        assert!(matches!(
            switch(&mut s, Switch::Sidetone),
            Err(Error::Io(_))
        ));
        // The failed read took the setting out of the ledger.
        assert!(matches!(
            set_switch(&mut s, Switch::Sidetone, true),
            Err(Error::NotRead(_))
        ));
    }

    #[test]
    fn region_lighting() {
        let (mut s, fake, dev) = open(0x0537);
        dev.lock().unwrap().effect = [3, 0, 0, 0, 0, 0, 0, 0, 0];
        dev.lock().unwrap().brightness = 128;
        assert_eq!(light(&mut s).unwrap(), Light::Spectrum);
        assert_eq!(brightness(&mut s).unwrap(), 50);
        // Reads ask region 1: the effect at [3], the brightness at [2].
        assert_eq!(sent(&fake), ["40810001", "408201"]);

        fake.clear_log();
        let l = Light::Breathing(Rgb(0xff, 0, 0), Some(Rgb(0, 0, 0xff)));
        set_light(&mut s, &l).unwrap();
        // Region 15, two colours.
        assert_eq!(sent(&fake), ["4001010f0202ff00000000ff", "40810001"]);
        assert_eq!(light(&mut s).unwrap(), l);
        assert_eq!(l.to_string(), "breathing ff0000 0000ff");

        fake.clear_log();
        set_light(&mut s, &Light::Static(Rgb(0, 0x80, 0))).unwrap();
        assert_eq!(sent(&fake)[0], "4001010f01010080");
        set_light(&mut s, &Light::AudioMeter { intensity: 4 }).unwrap();
        let f = &fake.sent()[2].1;
        assert_eq!(hex(&f[..6]), "4001010f0400");
        assert_eq!(f[12], 4);
        set_light(&mut s, &Light::Off).unwrap();
        assert_eq!(light(&mut s).unwrap().to_string(), "off");
        assert!(matches!(
            set_light(&mut s, &Light::CustomFrame),
            Err(Error::InvalidArgument(_))
        ));

        fake.clear_log();
        set_brightness(&mut s, 100).unwrap();
        assert_eq!(sent(&fake), ["4002000fff", "408201"]);
        set_brightness(&mut s, 1).unwrap();
        assert_eq!(dev.lock().unwrap().brightness, 3);
        assert_eq!(brightness(&mut s).unwrap(), 1);
        assert!(matches!(
            set_brightness(&mut s, 101),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn region_lighting_needs_a_read_and_is_read_back() {
        let (mut s, fake, dev) = open(0x0560);
        assert!(matches!(
            set_light(&mut s, &Light::Spectrum),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(set_brightness(&mut s, 50), Err(Error::NotRead(_))));
        assert!(fake.sent().is_empty());
        dev.lock().unwrap().effect = [1, 1, 0xff, 0xff, 0xff, 0, 0, 0, 0];
        assert_eq!(light(&mut s).unwrap(), Light::Static(Rgb(0xff, 0xff, 0xff)));
        // The device answers but stays white: not kept.
        dev.lock().unwrap().ignore_writes = true;
        fake.clear_log();
        assert!(matches!(
            set_light(&mut s, &Light::Spectrum),
            Err(Error::NotKept(_))
        ));
        assert_eq!(sent(&fake), ["4001010f03", "40810001"]);
        // An effect this crate does not model.
        dev.lock().unwrap().effect = [7, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(light(&mut s).unwrap(), Light::Other(7));
    }

    #[test]
    fn ultimate_lighting_has_no_region_and_no_colours() {
        let (mut s, fake, dev) = open(0x0527);
        dev.lock().unwrap().brightness = 255;
        assert_eq!(light(&mut s).unwrap(), Light::Off);
        assert_eq!(brightness(&mut s).unwrap(), 100);
        assert_eq!(sent(&fake), ["4081", "4082"]);
        fake.clear_log();
        set_light(&mut s, &Light::Spectrum).unwrap();
        set_brightness(&mut s, 40).unwrap();
        assert_eq!(sent(&fake), ["4001000003", "4081", "4002000066", "4082"]);
        assert!(matches!(
            set_light(&mut s, &Light::Static(Rgb(1, 2, 3))),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn models_without_lighting_or_haptics_send_nothing() {
        let (mut s, fake, _) = open(0x0526);
        assert!(matches!(light(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_brightness(&mut s, 10),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(haptics(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(hardware_id(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(
            level(&mut s, Level::Sidetone),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn identity_and_haptics() {
        let (mut s, fake, dev) = open(0x0533);
        {
            let mut d = dev.lock().unwrap();
            d.eeprom.insert(0x0030, 0x23);
            d.eeprom.insert(0x0031, 0x10);
            for (i, c) in b"XX0000K00000003".iter().enumerate() {
                d.eeprom.insert(0x7f00 + i as u16, *c);
            }
            d.eeprom.insert(0x7f20, 2);
            d.eeprom.insert(0x7f21, 5);
            d.haptics = (1, 3);
        }
        assert_eq!(firmware(&mut s).unwrap(), "1.0.2.3");
        assert_eq!(serial(&mut s).unwrap(), "XX0000K00000003");
        assert_eq!(edition(&mut s).unwrap(), 2);
        assert_eq!(hardware_id(&mut s).unwrap(), 5);
        assert_eq!(haptics(&mut s).unwrap(), (true, 3));
        assert_eq!(
            sent(&fake),
            [
                "0420020030",
                // 0x7f00, its low byte trimmed with the zeros after it.
                "0420167f",
                "0420017f20",
                "0420017f21",
                &format!("608b{}75", "00".repeat(34)),
            ]
        );
        assert_eq!(fake.sent()[4].1.len(), 37);

        // The base classes: two bytes and .0.0, the TE's serial elsewhere.
        let (mut s, fake, dev) = open(0x0520);
        {
            let mut d = dev.lock().unwrap();
            d.eeprom.insert(0x0030, 0x07);
            d.eeprom.insert(0x0031, 0x01);
            d.eeprom.insert(0x3fb0, b'T');
            d.eeprom.insert(0x3fe0, 1);
        }
        assert_eq!(firmware(&mut s).unwrap(), "1.7.0.0");
        assert_eq!(serial(&mut s).unwrap(), "T");
        assert_eq!(edition(&mut s).unwrap(), 1);
        assert_eq!(sent(&fake)[1..], ["0420163fb0", "0420013fe0"]);
        assert!(matches!(haptics(&mut s), Err(Error::Unsupported(_))));
    }

    #[test]
    fn dump_reads_only_and_masks_the_serial() {
        let (mut s, fake, dev) = open(0x0533);
        {
            let mut d = dev.lock().unwrap();
            d.eeprom.insert(0x0030, 0x00);
            d.eeprom.insert(0x0031, 0x12);
            for (i, c) in b"XX0000K00000003".iter().enumerate() {
                d.eeprom.insert(0x7f00 + i as u16, *c);
            }
            d.sidetone = (1, 50);
            d.effect = [1, 1, 0, 0xff, 0, 0, 0, 0, 0];
            d.brightness = 255;
        }
        s.set_read_only(true);
        let mut out = Readings::default();
        dump_identity(&mut s, &mut out, false);
        let cap = s
            .info()
            .caps
            .iter()
            .find(|c| c.kind() == CapKind::Audio)
            .unwrap();
        dump(&mut s, cap, &mut out);
        dump_extras(&mut s, &mut out);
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
                "model: Kraken V3, V3 HyperSense",
                "firmware: 1.2.0.0",
                "serial: ***********0003",
                "edition: 0",
                "hardware id: 0",
                "sidetone: on",
                "sidetone level: 50",
                "lighting effect: static 00ff00",
                "lighting brightness: 100 %",
                "haptics: off, intensity 0",
            ]
        );
        // The serial's frames are masked too.
        let frames = &out.items[2].frames;
        let answer = frames.iter().find(|f| f.bytes[0] == 0x05).unwrap();
        assert_eq!(&answer.bytes[1..16], b"***********0003");
        assert!(fake
            .sent()
            .iter()
            .all(|(_, b)| matches!((b[0], b[1]), (0x04, 0x20) | (_, 0x80..))));

        // The probe: reads only, the serial masked.
        let mut out = Readings::default();
        fake.clear_log();
        dump_probe(&mut s, &mut out, false);
        let names: Vec<&str> = out.items.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "probe EEPROM 0030 +2",
                "probe EEPROM 7f20 +2",
                "probe EEPROM 3fe0 +1",
                "probe RAM 1277 +1",
                "probe RAM 15fd +1",
                "probe EEPROM 7f00 +22",
                "probe EEPROM 3fb0 +22",
                "probe lighting effect",
                "probe lighting brightness",
                "probe lighting on/off",
                "probe sidetone",
                "probe haptics",
            ]
        );
        assert_eq!(out.items[0].value.as_deref().unwrap(), "0012");
        assert_eq!(out.items[5].value.as_deref().unwrap(), "***********0003");
        assert_eq!(out.items[10].value.as_deref().unwrap(), "81000132");
        assert!(fake.sent().iter().all(|(_, b)| match b[0] {
            0x04 => b[1] != 0x40,
            0x60 => b[1] == 0x8b,
            _ => b[1] & 0x80 != 0,
        }));
    }

    #[test]
    fn base_class_probe_asks_noise_cancellation() {
        let (mut s, fake, _) = open(0x0526);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump_probe(&mut s, &mut out, true);
        let tail: Vec<String> = out.items[7..]
            .iter()
            .map(|r| format!("{}: {}", r.name, r.value.as_deref().unwrap_or("error")))
            .collect();
        assert_eq!(
            tail,
            [
                "probe mic noise cancellation: 01",
                "probe lighting effect: 81",
                "probe lighting brightness: 82",
            ]
        );
        let sent = sent(&fake);
        assert_eq!(sent[sent.len() - 3..], ["3203", "4081", "4082"]);
    }
}
