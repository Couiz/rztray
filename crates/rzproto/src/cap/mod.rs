//! Capabilities: the code that reads and writes one setting or group of
//! settings, one module per capability family (docs/devices.md,
//! "Capability families").
//!
//! Each module has free functions over a [`Session`]: `cap::dpi::stages(&mut
//! session)`, `cap::dpi::set_stages(&mut session, &table)`. They check that
//! the session's catalog entry has the capability, take its parameters
//! (ranges, encodings) from the entry, and follow the write-after-read
//! rule (section 8): on entries that are not verified, a write needs a
//! successful read of the same [`SettingKey`] first, and is read back
//! afterwards.
//!
//! The legacy `Device` and `Keyboard` types call the same encodings
//! without the capability check, so the verified devices send exactly
//! what they sent before.
//!
//! Families without an implementation are stubs: their dump says so.

use std::fmt;

use crate::catalog::Cap;
use crate::session::{Frame, Session};
use crate::Result;

pub mod aio;
pub mod analog;
pub mod argb;
pub mod audio;
pub mod buttons;
pub mod camera;
pub mod capture;
pub mod controller;
pub mod dock;
pub mod dongle;
pub mod dpi;
pub mod fans;
pub mod gamemode;
pub mod haptics;
pub mod identity;
pub mod keys;
pub mod laptop;
pub mod ledframe;
pub mod light03;
pub mod light0f;
pub mod oled;
pub mod polling;
pub mod power;
pub mod profiles;
pub mod scroll;
pub mod sensor;
pub mod thermal;

/// The kind of a [`Cap`], without its parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CapKind {
    Battery,
    Sleep,
    LowBattery,
    Dim,
    SmartDimming,
    LowPowerState,
    Dpi,
    Polling,
    Tracking,
    Rotation,
    DynamicSensitivity,
    Buttons,
    Keys,
    Profiles,
    Lighting,
    GameMode,
    DongleLeds,
    IndicatorLed,
    LinkQuality,
    Scroll,
    Analog,
    Oled,
    SidePlate,
    WristRest,
    Thermal,
    ChargeLimit,
    PowerBits,
    LaptopMisc,
    Dock,
    Argb,
    Fans,
    Haptics,
    Aio,
    Controller,
    Audio,
    Camera,
    Capture,
    DeviceMode,
}

impl CapKind {
    /// The name used in messages, `rzctl help` and dumps.
    pub fn name(self) -> &'static str {
        match self {
            CapKind::Battery => "battery",
            CapKind::Sleep => "sleep",
            CapKind::LowBattery => "low battery",
            CapKind::Dim => "dimming",
            CapKind::SmartDimming => "smart dimming",
            CapKind::LowPowerState => "low-power state",
            CapKind::Dpi => "DPI",
            CapKind::Polling => "polling rate",
            CapKind::Tracking => "tracking",
            CapKind::Rotation => "rotation",
            CapKind::DynamicSensitivity => "dynamic sensitivity",
            CapKind::Buttons => "buttons",
            CapKind::Keys => "keys",
            CapKind::Profiles => "profiles",
            CapKind::Lighting => "lighting",
            CapKind::GameMode => "game mode",
            CapKind::DongleLeds => "dongle LEDs",
            CapKind::IndicatorLed => "indicator LED",
            CapKind::LinkQuality => "link quality",
            CapKind::Scroll => "scroll wheel",
            CapKind::Analog => "analog keys",
            CapKind::Oled => "OLED",
            CapKind::SidePlate => "side plate",
            CapKind::WristRest => "wrist rest",
            CapKind::Thermal => "fans and performance",
            CapKind::ChargeLimit => "charge limit",
            CapKind::PowerBits => "power bits",
            CapKind::LaptopMisc => "laptop extras",
            CapKind::Dock => "dock",
            CapKind::Argb => "ARGB",
            CapKind::Fans => "fans",
            CapKind::Haptics => "haptics",
            CapKind::Aio => "cooler",
            CapKind::Controller => "controller",
            CapKind::Audio => "audio",
            CapKind::Camera => "camera",
            CapKind::Capture => "capture",
            CapKind::DeviceMode => "device mode",
        }
    }
}

impl fmt::Display for CapKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Cap {
    pub fn kind(&self) -> CapKind {
        match self {
            Cap::Battery { .. } => CapKind::Battery,
            Cap::Sleep { .. } => CapKind::Sleep,
            Cap::LowBattery { .. } => CapKind::LowBattery,
            Cap::Dim { .. } => CapKind::Dim,
            Cap::SmartDimming => CapKind::SmartDimming,
            Cap::LowPowerState => CapKind::LowPowerState,
            Cap::Dpi { .. } => CapKind::Dpi,
            Cap::Polling { .. } => CapKind::Polling,
            Cap::Tracking { .. } => CapKind::Tracking,
            Cap::Rotation { .. } => CapKind::Rotation,
            Cap::DynamicSensitivity => CapKind::DynamicSensitivity,
            Cap::Buttons { .. } => CapKind::Buttons,
            Cap::Keys { .. } => CapKind::Keys,
            Cap::Profiles { .. } => CapKind::Profiles,
            Cap::Lighting { .. } => CapKind::Lighting,
            Cap::GameMode { .. } => CapKind::GameMode,
            Cap::DongleLeds { .. } => CapKind::DongleLeds,
            Cap::IndicatorLed => CapKind::IndicatorLed,
            Cap::LinkQuality => CapKind::LinkQuality,
            Cap::Scroll { .. } => CapKind::Scroll,
            Cap::Analog { .. } => CapKind::Analog,
            Cap::Oled { .. } => CapKind::Oled,
            Cap::SidePlate => CapKind::SidePlate,
            Cap::WristRest => CapKind::WristRest,
            Cap::Thermal { .. } => CapKind::Thermal,
            Cap::ChargeLimit { .. } => CapKind::ChargeLimit,
            Cap::PowerBits { .. } => CapKind::PowerBits,
            Cap::LaptopMisc { .. } => CapKind::LaptopMisc,
            Cap::Dock { .. } => CapKind::Dock,
            Cap::Argb { .. } => CapKind::Argb,
            Cap::Fans { .. } => CapKind::Fans,
            Cap::Haptics { .. } => CapKind::Haptics,
            Cap::Aio { .. } => CapKind::Aio,
            Cap::Controller { .. } => CapKind::Controller,
            Cap::Audio { .. } => CapKind::Audio,
            Cap::Camera { .. } => CapKind::Camera,
            Cap::Capture => CapKind::Capture,
            Cap::DeviceMode => CapKind::DeviceMode,
        }
    }
}

/// One setting of a device, as the write-after-read rule tracks it: the
/// capability and a selector within it (button id and layer, key id and
/// layer, profile, region...). Each module documents its selectors; 0 is
/// "the" setting of a capability that has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SettingKey {
    pub kind: CapKind,
    pub sel: u32,
}

impl SettingKey {
    pub const fn new(kind: CapKind, sel: u32) -> SettingKey {
        SettingKey { kind, sel }
    }

    /// The single setting of `kind`.
    pub const fn of(kind: CapKind) -> SettingKey {
        SettingKey { kind, sel: 0 }
    }
}

impl fmt::Display for SettingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.sel == 0 {
            write!(f, "{}", self.kind)
        } else {
            write!(f, "{} {:#x}", self.kind, self.sel)
        }
    }
}

/// One line of a diagnostics report: a setting, its decoded value or the
/// error, and the frames its read sent and received.
#[derive(Debug)]
pub struct Reading {
    pub name: String,
    pub value: Result<String>,
    pub frames: Vec<Frame>,
}

/// The readings of a dump, in order.
#[derive(Debug, Default)]
pub struct Readings {
    pub items: Vec<Reading>,
}

impl Readings {
    /// Runs one read with the session's trace on and keeps its frames.
    pub fn read(
        &mut self,
        s: &mut Session,
        name: impl Into<String>,
        f: impl FnOnce(&mut Session) -> Result<String>,
    ) {
        s.trace(true);
        let value = f(s);
        let frames = s.trace(true);
        self.items.push(Reading {
            name: name.into(),
            value,
            frames,
        });
    }

    /// A line for a capability this build cannot read yet. Sends nothing.
    pub fn not_implemented(&mut self, cap: &Cap) {
        self.items.push(Reading {
            name: cap.kind().name().to_string(),
            value: Err(crate::Error::Unsupported(format!(
                "reading {} is not implemented yet",
                cap.kind()
            ))),
            frames: Vec::new(),
        });
    }
}

/// Reads one capability of the session's entry for a dump: one or more
/// readings, never a write. The one dispatch over capabilities; each
/// family's module has its own `dump`.
pub fn dump(s: &mut Session, cap: &'static Cap, out: &mut Readings) {
    match cap {
        Cap::Battery { .. }
        | Cap::Sleep { .. }
        | Cap::LowBattery { .. }
        | Cap::Dim { .. }
        | Cap::SmartDimming
        | Cap::LowPowerState
        | Cap::SidePlate
        | Cap::WristRest => power::dump(s, cap, out),
        Cap::Dpi { .. } => dpi::dump(s, cap, out),
        Cap::Polling { .. } => polling::dump(s, cap, out),
        Cap::Tracking { .. } | Cap::Rotation { .. } | Cap::DynamicSensitivity => {
            sensor::dump(s, cap, out)
        }
        Cap::Buttons { .. } => buttons::dump(s, cap, out),
        Cap::Keys { .. } => keys::dump(s, cap, out),
        Cap::Profiles { .. } => profiles::dump(s, cap, out),
        Cap::Lighting { family, .. } => match family {
            crate::catalog::LightFamily::L0f => light0f::dump(s, cap, out),
            _ => light03::dump(s, cap, out),
        },
        Cap::GameMode { .. } => gamemode::dump(s, cap, out),
        Cap::DongleLeds { .. } | Cap::IndicatorLed | Cap::LinkQuality => dongle::dump(s, cap, out),
        Cap::Scroll { .. } => scroll::dump(s, cap, out),
        Cap::Analog { .. } => analog::dump(s, cap, out),
        Cap::Oled { .. } => oled::dump(s, cap, out),
        Cap::Thermal { .. } => thermal::dump(s, cap, out),
        Cap::ChargeLimit { .. } | Cap::PowerBits { .. } | Cap::LaptopMisc { .. } => {
            laptop::dump(s, cap, out)
        }
        Cap::Dock { .. } => dock::dump(s, cap, out),
        Cap::Argb { .. } => argb::dump(s, cap, out),
        Cap::Fans { .. } => fans::dump(s, cap, out),
        Cap::Haptics { .. } => haptics::dump(s, cap, out),
        Cap::Aio { .. } => aio::dump(s, cap, out),
        Cap::Controller { .. } => controller::dump(s, cap, out),
        Cap::Audio { .. } => audio::dump(s, cap, out),
        Cap::Camera { .. } => camera::dump(s, cap, out),
        Cap::Capture => capture::dump(s, cap, out),
        Cap::DeviceMode => identity::dump_mode(s, out),
    }
}

/// Reads every capability of the session's entry, in table order.
pub fn dump_all(s: &mut Session, out: &mut Readings) {
    for cap in s.info().caps {
        dump(s, cap, out);
    }
}

// ---- shared helpers -----------------------------------------------------------

/// 0..=255 to a percentage, rounding to nearest.
pub(crate) fn to_percent(v: u8) -> u8 {
    ((v as u32 * 100 + 127) / 255) as u8
}

/// A percentage to 0..=255, rounding half up (Synapse's mouse threshold).
pub(crate) fn from_percent(p: u8) -> u8 {
    ((p as u32 * 255 + 50) / 100) as u8
}

/// A percentage to 0..=255, rounding up (`Math.ceil(p / 100 * 255)`).
pub(crate) fn from_percent_ceil(p: u8) -> u8 {
    (p as u32 * 255).div_ceil(100) as u8
}

/// A percentage to 0..=255, rounding down (Synapse's brightness).
pub(crate) fn from_percent_floor(p: u8) -> u8 {
    (p as u32 * 255 / 100) as u8
}

pub(crate) fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(crate::Error::InvalidArgument(msg.into()))
}

/// A family the catalog names but this build does not encode yet.
pub(crate) fn unsupported<T>(what: impl fmt::Display) -> Result<T> {
    Err(crate::Error::Unsupported(format!(
        "{what} is not implemented yet"
    )))
}

#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;

    #[test]
    fn every_cap_in_the_catalog_has_a_kind_and_a_name() {
        for d in catalog::all() {
            for c in d.caps {
                assert!(!c.kind().name().is_empty());
            }
        }
    }

    #[test]
    fn percent_conversions() {
        for (p, b) in [(5, 0x0d), (25, 0x40), (30, 0x4d), (50, 0x80), (100, 0xff)] {
            assert_eq!(from_percent(p), b);
            assert_eq!(to_percent(b), p);
        }
        // Each rounding reads back as the percentage written.
        for p in 0..=100 {
            for b in [from_percent(p), from_percent_ceil(p), from_percent_floor(p)] {
                assert_eq!(to_percent(b), p, "{p} % -> {b:#x}");
            }
        }
        assert_eq!(from_percent_ceil(1), 3);
        assert_eq!(from_percent_floor(1), 2);
        assert_eq!(from_percent_floor(30), 0x4c);
    }

    #[test]
    fn setting_keys_name_the_setting() {
        assert_eq!(SettingKey::of(CapKind::Sleep).to_string(), "sleep");
        assert_eq!(
            SettingKey::new(CapKind::Buttons, 0x01_00_05).to_string(),
            "buttons 0x10005"
        );
    }
}
