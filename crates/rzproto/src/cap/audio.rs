//! Audio: volume, EQ presets and bands, sidetone, do not disturb, auto
//! off, voice prompts, mic mute and noise cancelling, the settings
//! headsets, speakers and mics keep on the device.
//!
//! Synapse talks to audio devices in about ten wire families
//! (docs/protocol.md sections 3.19 and 4). Each one implements [`Family`] in its own file,
//! `audio_<family>.rs`: which settings it encodes and how. This module
//! does the rest for every family: the capability check, the ranges, the
//! write-after-read rule and the read-back (docs/protocol.md, section 5). A family
//! without an implementation has a stub whose `family()` is `None`.
//!
//! Only what the device keeps is here. THX Spatial and THX EQ, the
//! Windows endpoint volume, mute and sidetone of the devices that use
//! the system's, and the Seiren mic monitor, mix and gain go through Razer's
//! DLLs and the Windows audio stack, not the device protocol. Battery and charging are [`super::power`]'s; on
//! the families other than the 90-byte report, `power` asks the family's
//! [`Family::battery`].

use std::fmt;

use super::power::Battery;
use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{
    AudioMask, BleFraming, Cap, ChargeEnc, DeviceInfo, EqPreset, HidChannel, SerialFraming, Span,
    TransportSpec,
};
use crate::session::Session;
use crate::{Error, Result};

#[path = "audio_avnera.rs"]
mod avnera;
/// The Kitty Bluetooth headsets: also their lighting and identity.
#[path = "audio_kitty.rs"]
pub mod kitty;
#[path = "audio_kraken37.rs"]
pub mod kraken37;
#[path = "audio_nxp.rs"]
pub(crate) mod nxp;
/// Also [`super::power`]'s battery on the opcode families.
#[path = "audio_op.rs"]
pub(super) mod op;
#[path = "audio_p25.rs"]
mod p25;
#[path = "audio_p40.rs"]
mod p40;

// ---- values -----------------------------------------------------------------------

/// A setting with a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// The speaker's master volume.
    Volume,
    /// How loud the wearer hears their own mic.
    Sidetone,
}

/// An on/off setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Switch {
    /// The sidetone itself; its level is [`Level::Sidetone`].
    Sidetone,
    /// Do not disturb: no notification sounds from the headset.
    Dnd,
    /// The voice prompts the headset plays (on the class-18 headsets,
    /// the mic-mute prompt).
    VoicePrompts,
    /// The mic is muted.
    MicMute,
}

/// Every audio setting, in the order `settings` and dumps list them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    Level(Level),
    Switch(Switch),
    /// One of the entry's hardware EQ presets.
    EqPreset,
    /// The custom EQ's bands.
    EqBands,
    /// Turning off after a time without sound.
    AutoOff,
    /// Active noise cancelling and the ambient (pass-through) mode.
    Anc,
}

impl Setting {
    pub const ALL: [Setting; 10] = [
        Setting::Level(Level::Volume),
        Setting::EqPreset,
        Setting::EqBands,
        Setting::Switch(Switch::Sidetone),
        Setting::Level(Level::Sidetone),
        Setting::Switch(Switch::Dnd),
        Setting::Switch(Switch::VoicePrompts),
        Setting::AutoOff,
        Setting::Switch(Switch::MicMute),
        Setting::Anc,
    ];

    /// The name used in messages and dumps.
    pub fn name(self) -> &'static str {
        match self {
            Setting::Level(Level::Volume) => "volume",
            Setting::Level(Level::Sidetone) => "sidetone level",
            Setting::Switch(Switch::Sidetone) => "sidetone",
            Setting::Switch(Switch::Dnd) => "do not disturb",
            Setting::Switch(Switch::VoicePrompts) => "voice prompts",
            Setting::Switch(Switch::MicMute) => "mic mute",
            Setting::EqPreset => "EQ preset",
            Setting::EqBands => "EQ bands",
            Setting::AutoOff => "auto off",
            Setting::Anc => "ANC",
        }
    }

    /// The catalog bit that says an entry has the setting. Do not
    /// disturb has none: the families that have its commands offer it
    /// on all their entries, and the device's answer to the read decides.
    pub fn bit(self) -> Option<AudioMask> {
        match self {
            Setting::Level(Level::Volume) => Some(AudioMask::VOLUME),
            Setting::Level(Level::Sidetone) | Setting::Switch(Switch::Sidetone) => {
                Some(AudioMask::SIDETONE)
            }
            Setting::Switch(Switch::Dnd) => None,
            Setting::Switch(Switch::VoicePrompts) => Some(AudioMask::VOICE_PROMPTS),
            Setting::Switch(Switch::MicMute) => Some(AudioMask::MIC_MUTE),
            Setting::EqPreset => Some(AudioMask::EQ_PRESET),
            Setting::EqBands => Some(AudioMask::CUSTOM_EQ),
            Setting::AutoOff => Some(AudioMask::AUTO_OFF),
            Setting::Anc => Some(AudioMask::ANC),
        }
    }

    /// Whether the entry's catalog bits name this setting.
    pub fn in_mask(self, ops: AudioMask) -> bool {
        self.bit().is_some_and(|b| ops.contains(b))
    }

    /// The write-after-read key: selectors 1.. per setting.
    fn key(self) -> SettingKey {
        let sel = match self {
            Setting::Level(Level::Volume) => 1,
            Setting::Level(Level::Sidetone) => 2,
            Setting::Switch(Switch::Sidetone) => 3,
            Setting::Switch(Switch::Dnd) => 4,
            Setting::Switch(Switch::VoicePrompts) => 5,
            Setting::EqPreset => 6,
            Setting::EqBands => 7,
            Setting::AutoOff => 8,
            Setting::Switch(Switch::MicMute) => 9,
            Setting::Anc => 10,
        };
        SettingKey::new(CapKind::Audio, sel)
    }
}

impl fmt::Display for Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The number of custom EQ bands.
pub const BANDS: usize = 10;

/// The custom EQ's bands, in dB, lowest frequency first.
pub type Bands = [i8; BANDS];

/// `+2 0 -1 ...`.
pub fn format_bands(b: &Bands) -> String {
    let v: Vec<String> = b
        .iter()
        .map(|&x| {
            if x > 0 {
                format!("+{x}")
            } else {
                x.to_string()
            }
        })
        .collect();
    v.join(" ")
}

/// Turning off after a time without sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoOff {
    pub on: bool,
    /// The time; kept by the device while auto off is off too.
    pub minutes: u16,
}

/// `on, 15 min` or `off (15 min)`.
impl fmt::Display for AutoOff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.on {
            write!(f, "on, {} min", self.minutes)
        } else {
            write!(f, "off ({} min)", self.minutes)
        }
    }
}

/// The noise cancelling mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AncMode {
    Off,
    /// Cancelling, at a level.
    On,
    /// Ambient sound let through.
    Ambient,
}

impl AncMode {
    pub const NAMES: [(&'static str, AncMode); 3] = [
        ("off", AncMode::Off),
        ("on", AncMode::On),
        ("ambient", AncMode::Ambient),
    ];

    pub fn name(self) -> &'static str {
        match self {
            AncMode::Off => "off",
            AncMode::On => "on",
            AncMode::Ambient => "ambient",
        }
    }
}

/// Noise cancelling: the mode, and the cancelling level, which the
/// device keeps in the other modes too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anc {
    pub mode: AncMode,
    pub level: u8,
}

/// `on, level 5`, `off` or `ambient`.
impl fmt::Display for Anc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.mode {
            AncMode::On => write!(f, "on, level {}", self.level),
            m => f.write_str(m.name()),
        }
    }
}

/// An EQ preset id with its name from the entry, else in hex.
pub fn format_preset(presets: &[EqPreset], id: u8) -> String {
    match presets.iter().find(|p| p.id == id) {
        Some(p) => p.name.to_string(),
        None => format!("{id:#04x}"),
    }
}

// ---- the families -----------------------------------------------------------------

/// One wire family's encodings of the audio settings. Every method but
/// `offers` has a default: the ranges Synapse uses where the families
/// agree, and "not implemented" for the encodings, so a family writes
/// only what it has. This module calls an encoding only after `offers`
/// said yes, and checks values against the family's ranges first.
pub(crate) trait Family: Sync {
    /// Whether the family encodes `what` on an entry whose catalog
    /// audio bits are `ops`. Usually `what.in_mask(ops)` for the
    /// settings it has commands for.
    fn offers(&self, ops: AudioMask, what: Setting) -> bool;

    fn level_range(&self, _what: Level) -> Span<u8> {
        Span::new(0, 100)
    }

    fn band_range(&self) -> Span<i8> {
        Span::new(-6, 6)
    }

    /// Auto off, in minutes.
    fn auto_off_range(&self) -> Span<u16> {
        Span::new(15, 60)
    }

    fn level(&self, _s: &mut Session, what: Level) -> Result<u8> {
        super::unsupported(Setting::Level(what))
    }

    fn set_level(&self, _s: &mut Session, what: Level, _v: u8) -> Result<()> {
        super::unsupported(Setting::Level(what))
    }

    fn switch(&self, _s: &mut Session, what: Switch) -> Result<bool> {
        super::unsupported(Setting::Switch(what))
    }

    fn set_switch(&self, _s: &mut Session, what: Switch, _on: bool) -> Result<()> {
        super::unsupported(Setting::Switch(what))
    }

    fn eq_preset(&self, _s: &mut Session) -> Result<u8> {
        super::unsupported(Setting::EqPreset)
    }

    fn set_eq_preset(&self, _s: &mut Session, _id: u8) -> Result<()> {
        super::unsupported(Setting::EqPreset)
    }

    fn eq_bands(&self, _s: &mut Session) -> Result<Bands> {
        super::unsupported(Setting::EqBands)
    }

    fn set_eq_bands(&self, _s: &mut Session, _b: &Bands) -> Result<()> {
        super::unsupported(Setting::EqBands)
    }

    fn auto_off(&self, _s: &mut Session) -> Result<AutoOff> {
        super::unsupported(Setting::AutoOff)
    }

    fn set_auto_off(&self, _s: &mut Session, _v: AutoOff) -> Result<()> {
        super::unsupported(Setting::AutoOff)
    }

    /// The noise cancelling levels.
    fn anc_range(&self) -> Span<u8> {
        Span::new(1, 10)
    }

    fn anc(&self, _s: &mut Session) -> Result<Anc> {
        super::unsupported(Setting::Anc)
    }

    fn set_anc(&self, _s: &mut Session, _v: Anc) -> Result<()> {
        super::unsupported(Setting::Anc)
    }

    /// The battery, for [`Cap::Battery`] on the families other than
    /// the 90-byte report (no capability check: `power` has done it).
    fn battery(&self, _s: &mut Session, _charge: ChargeEnc) -> Result<Battery> {
        super::unsupported("battery")
    }
}

/// The family an entry's transport names, when this build implements
/// it.
fn family_of(info: &DeviceInfo) -> Option<&'static dyn Family> {
    match info.transport {
        TransportSpec::Hid { channel, .. } => match channel {
            HidChannel::P25 { frame, .. } => Some(p25::family(&frame)),
            HidChannel::P40 { .. } => p40::family(),
            HidChannel::AudioOp { .. } => op::family(info),
            HidChannel::Kraken37 => kraken37::family(info),
            HidChannel::Avnera => avnera::family(info),
            _ => None,
        },
        TransportSpec::Ble {
            framing: BleFraming::AudioOp,
            ..
        } => Some(kitty::family()),
        TransportSpec::Serial {
            framing: SerialFraming::Nxp,
        } => nxp::family(),
        _ => None,
    }
}

/// The entry's audio bits and presets, when it has the capability.
fn audio_cap(info: &DeviceInfo) -> Option<(AudioMask, &'static [EqPreset])> {
    info.caps.iter().find_map(|c| match *c {
        Cap::Audio { ops, eq_presets } => Some((ops, eq_presets)),
        _ => None,
    })
}

// ---- what an entry has (no I/O) ---------------------------------------------------

/// Whether the entry has `what`: its catalog bits name it (do not
/// disturb: its family has the commands) and this build encodes it.
pub fn offers(info: &DeviceInfo, what: Setting) -> bool {
    match (audio_cap(info), family_of(info)) {
        (Some((ops, _)), Some(f)) => f.offers(ops, what),
        _ => false,
    }
}

/// The settings the entry has, in [`Setting::ALL`] order.
pub fn settings(info: &DeviceInfo) -> Vec<Setting> {
    Setting::ALL
        .into_iter()
        .filter(|&w| offers(info, w))
        .collect()
}

/// The entry's hardware EQ presets.
pub fn eq_presets(info: &DeviceInfo) -> &'static [EqPreset] {
    audio_cap(info).map_or(&[], |(_, p)| p)
}

/// The range of a level, when the entry has it.
pub fn level_range(info: &DeviceInfo, what: Level) -> Option<Span<u8>> {
    offered(info, Setting::Level(what)).map(|f| f.level_range(what))
}

/// The range of each custom EQ band in dB, when the entry has them.
pub fn band_range(info: &DeviceInfo) -> Option<Span<i8>> {
    offered(info, Setting::EqBands).map(|f| f.band_range())
}

/// The auto-off range in minutes, when the entry has it.
pub fn auto_off_range(info: &DeviceInfo) -> Option<Span<u16>> {
    offered(info, Setting::AutoOff).map(|f| f.auto_off_range())
}

/// The noise cancelling levels, when the entry has noise cancelling.
pub fn anc_range(info: &DeviceInfo) -> Option<Span<u8>> {
    offered(info, Setting::Anc).map(|f| f.anc_range())
}

fn offered(info: &DeviceInfo, what: Setting) -> Option<&'static dyn Family> {
    let (ops, _) = audio_cap(info)?;
    family_of(info).filter(|f| f.offers(ops, what))
}

// ---- the session API --------------------------------------------------------------

/// The family of the session's entry if it has `what`, else
/// [`Error::Unsupported`] naming what is missing.
fn need(s: &Session, what: Setting) -> Result<&'static dyn Family> {
    s.need(CapKind::Audio)?;
    let info = s.info();
    let Some(f) = family_of(info) else {
        return super::unsupported(format!("audio on {}", info.name));
    };
    if !offers(info, what) {
        return Err(Error::Unsupported(format!(
            "{} has no {what} setting",
            info.name
        )));
    }
    Ok(f)
}

pub fn level(s: &mut Session, what: Level) -> Result<u8> {
    let f = need(s, Setting::Level(what))?;
    s.reading(Setting::Level(what).key(), |s| f.level(s, what))
}

pub fn set_level(s: &mut Session, what: Level, v: u8) -> Result<()> {
    let f = need(s, Setting::Level(what))?;
    let r = f.level_range(what);
    if !r.contains(v) {
        return invalid(format!(
            "{} must be {}..={}",
            Setting::Level(what),
            r.min,
            r.max
        ));
    }
    let key = Setting::Level(what).key();
    s.may_write(key)?;
    f.set_level(s, what, v)?;
    s.kept(key, v, |s| f.level(s, what))
}

pub fn switch(s: &mut Session, what: Switch) -> Result<bool> {
    let f = need(s, Setting::Switch(what))?;
    s.reading(Setting::Switch(what).key(), |s| f.switch(s, what))
}

pub fn set_switch(s: &mut Session, what: Switch, on: bool) -> Result<()> {
    let f = need(s, Setting::Switch(what))?;
    let key = Setting::Switch(what).key();
    s.may_write(key)?;
    f.set_switch(s, what, on)?;
    s.kept(key, on, |s| f.switch(s, what))
}

/// The active hardware EQ preset's id ([`eq_presets`] names them).
pub fn eq_preset(s: &mut Session) -> Result<u8> {
    let f = need(s, Setting::EqPreset)?;
    s.reading(Setting::EqPreset.key(), |s| f.eq_preset(s))
}

/// Switches to preset `id`, one of the entry's presets (any id when the
/// entry lists none).
pub fn set_eq_preset(s: &mut Session, id: u8) -> Result<()> {
    let f = need(s, Setting::EqPreset)?;
    let presets = eq_presets(s.info());
    if !presets.is_empty() && !presets.iter().any(|p| p.id == id) {
        let names: Vec<&str> = presets.iter().map(|p| p.name).collect();
        return invalid(format!("EQ preset must be one of {}", names.join(", ")));
    }
    let key = Setting::EqPreset.key();
    s.may_write(key)?;
    f.set_eq_preset(s, id)?;
    s.kept(key, id, |s| f.eq_preset(s))
}

pub fn eq_bands(s: &mut Session) -> Result<Bands> {
    let f = need(s, Setting::EqBands)?;
    s.reading(Setting::EqBands.key(), |s| f.eq_bands(s))
}

pub fn set_eq_bands(s: &mut Session, b: &Bands) -> Result<()> {
    let f = need(s, Setting::EqBands)?;
    let r = f.band_range();
    if !b.iter().all(|&x| r.contains(x)) {
        return invalid(format!("EQ bands must be {}..={} dB", r.min, r.max));
    }
    let key = Setting::EqBands.key();
    s.may_write(key)?;
    f.set_eq_bands(s, b)?;
    s.kept(key, *b, |s| f.eq_bands(s))
}

pub fn auto_off(s: &mut Session) -> Result<AutoOff> {
    let f = need(s, Setting::AutoOff)?;
    s.reading(Setting::AutoOff.key(), |s| f.auto_off(s))
}

/// Sets auto off. The time is written only when it is on, as Synapse
/// does, so turning it off leaves the device's time alone and the
/// read-back compares only the switch.
pub fn set_auto_off(s: &mut Session, v: AutoOff) -> Result<()> {
    let f = need(s, Setting::AutoOff)?;
    let r = f.auto_off_range();
    if v.on && !r.contains(v.minutes) {
        return invalid(format!("auto off must be {}..={} minutes", r.min, r.max));
    }
    let key = Setting::AutoOff.key();
    s.may_write(key)?;
    f.set_auto_off(s, v)?;
    let norm = |a: AutoOff| (a.on, if a.on { a.minutes } else { 0 });
    s.kept(key, norm(v), |s| f.auto_off(s).map(norm))
}

pub fn anc(s: &mut Session) -> Result<Anc> {
    let f = need(s, Setting::Anc)?;
    s.reading(Setting::Anc.key(), |s| f.anc(s))
}

/// Sets noise cancelling. The level is checked only when cancelling is
/// on; the read-back compares the level only then too.
pub fn set_anc(s: &mut Session, v: Anc) -> Result<()> {
    let f = need(s, Setting::Anc)?;
    let r = f.anc_range();
    if v.mode == AncMode::On && !r.contains(v.level) {
        return invalid(format!("ANC level must be {}..={}", r.min, r.max));
    }
    let key = Setting::Anc.key();
    s.may_write(key)?;
    f.set_anc(s, v)?;
    let norm = |a: Anc| (a.mode, if a.mode == AncMode::On { a.level } else { 0 });
    s.kept(key, norm(v), |s| f.anc(s).map(norm))
}

/// The battery of an entry on a family other than the 90-byte report, through
/// its family (`power::battery` checks the capability and records the
/// read).
pub(crate) fn battery(s: &mut Session, charge: ChargeEnc) -> Result<Battery> {
    match family_of(s.info()) {
        Some(f) => f.battery(s, charge),
        None => super::unsupported(format!("the battery of {}", s.info().name)),
    }
}

/// Reads one setting for a dump or a status line, formatted.
pub fn show(s: &mut Session, what: Setting) -> Result<String> {
    match what {
        Setting::Level(l) => level(s, l).map(|v| v.to_string()),
        Setting::Switch(w) => switch(s, w).map(|on| if on { "on" } else { "off" }.into()),
        Setting::EqPreset => {
            let id = eq_preset(s)?;
            Ok(format_preset(eq_presets(s.info()), id))
        }
        Setting::EqBands => eq_bands(s).map(|b| format_bands(&b)),
        Setting::AutoOff => auto_off(s).map(|a| a.to_string()),
        Setting::Anc => anc(s).map(|a| a.to_string()),
    }
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let list = settings(s.info());
    if list.is_empty() {
        out.not_implemented(cap);
        return;
    }
    for what in list {
        out.read(s, what.name(), |s| show(s, what));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::catalog::by_pid;

    #[test]
    fn settings_follow_the_catalog_bits_and_the_family() {
        // Nommo Chroma: class 08, volume only.
        let nommo = by_pid(0x0517).unwrap();
        assert_eq!(settings(nommo), [Setting::Level(Level::Volume)]);
        assert_eq!(level_range(nommo, Level::Volume), Some(Span::new(0, 100)));
        assert_eq!(level_range(nommo, Level::Sidetone), None);
        // Clio: class 08, volume and auto off.
        let clio = by_pid(0x0570).unwrap();
        assert_eq!(
            settings(clio),
            [Setting::Level(Level::Volume), Setting::AutoOff]
        );
        assert_eq!(auto_off_range(clio), Some(Span::new(15, 60)));
        // BlackShark V3 X: class 18, with do not disturb from its family.
        let bs = by_pid(0x057c).unwrap();
        assert_eq!(
            settings(bs),
            [
                Setting::EqPreset,
                Setting::Switch(Switch::Sidetone),
                Setting::Level(Level::Sidetone),
                Setting::Switch(Switch::Dnd),
                Setting::Switch(Switch::VoicePrompts),
                Setting::AutoOff,
            ]
        );
        assert_eq!(auto_off_range(bs), Some(Span::new(1, 60)));
        assert_eq!(eq_presets(bs).len(), 4);
        // Kraken Kitty V3: class 18 with custom EQ bands.
        let kitty = by_pid(0x05b6).unwrap();
        assert!(offers(kitty, Setting::EqBands));
        assert_eq!(band_range(kitty), Some(Span::new(-6, 6)));
        assert!(!offers(kitty, Setting::Switch(Switch::Sidetone)));
        // A family without an implementation yet (Kraken V3 X, the
        // Kraken 37-byte reports).
        let kraken = by_pid(0x0537).unwrap();
        assert!(settings(kraken).is_empty());
        // No audio capability at all.
        assert!(settings(&TEST_MOUSE).is_empty());
    }

    #[test]
    fn a_device_without_audio_is_refused_before_any_io() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(
            level(&mut s, Level::Volume),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(
            set_switch(&mut s, Switch::Dnd, true),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn formats() {
        assert_eq!(
            format_bands(&[0, 1, -2, 6, -6, 0, 0, 0, 0, 3]),
            "0 +1 -2 +6 -6 0 0 0 0 +3"
        );
        assert_eq!(
            AutoOff {
                on: true,
                minutes: 15
            }
            .to_string(),
            "on, 15 min"
        );
        assert_eq!(
            AutoOff {
                on: false,
                minutes: 20
            }
            .to_string(),
            "off (20 min)"
        );
        let anc = |mode, level| Anc { mode, level }.to_string();
        assert_eq!(anc(AncMode::On, 5), "on, level 5");
        assert_eq!(anc(AncMode::Off, 5), "off");
        assert_eq!(anc(AncMode::Ambient, 3), "ambient");
        let presets = [EqPreset {
            id: 1,
            name: "game",
        }];
        assert_eq!(format_preset(&presets, 1), "game");
        assert_eq!(format_preset(&presets, 31), "0x1f");
    }
}
