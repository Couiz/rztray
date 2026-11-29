//! Audio, battery, lighting and identity of the Kitty Bluetooth headsets
//! (Kraken BT Kitty Edition, the Sanrio and Hello Kitty editions, Kraken
//! Kitty V2 BT), over their GATT framing of the audio opcode set
//! ([`crate::proto::kitty`]).
//!
//! What Synapse shows for every one of them, and so what is here:
//!
//! - the hardware EQ preset `13`/`93` (default, amplified, vocals, bass
//!   boost, enhanced clarity, custom) and the custom EQ's ten bands
//!   `15`/`95`, -5..=+5 dB, each sent as the level plus 5;
//! - auto off `27`/`a7`: 5, 15, 30, 45 or 60 minutes, or off;
//! - the battery `21` (percent) and charging `29` (1 charging), for
//!   [`super::super::power`];
//! - the lighting of the ears ([`light`], [`brightness`]): off,
//!   spectrum, static, breathing with two colours and the audio meter,
//!   and the brightness, which Synapse caps at 60 % on two editions of
//!   the Kraken Kitty V2 BT. The entries have no lighting capability (it
//!   is the 90-byte report's), so `rzctl dump` reads it and rzproto's API sets it.
//!
//! Not here: volume, mic volume and mute, which Synapse leaves to
//! Windows on these headsets; the sidetone, which it does not show for
//! them; and the mic EQ (`16`/`96`, `17`/`97`), which has no setting in
//! [`super`] yet.
//!
//! A write of the EQ or auto off is answered with a status, which is
//! checked as Synapse checks it ([`kitty::check`]). Untested devices
//! write a setting only after reading it and read it back after
//! (`Session::may_write`, `Session::kept`).
//!
//! From Synapse's code, not checked on hardware.

use std::fmt;

use super::{AutoOff, Bands, Family, Setting, BANDS};
use crate::cap::identity::Firmware;
use crate::cap::power::Battery;
use crate::cap::{from_percent_floor, invalid, to_percent, CapKind, Reading, Readings};
use crate::catalog::{AudioMask, BleFraming, ChargeEnc, DeviceInfo, Span, TransportSpec};
use crate::effect::Rgb;
use crate::proto::audio_op::{self, cmd as op, Cmd};
use crate::proto::kitty::{self, cmd, effect, KITTY};
use crate::session::{Dir, Session};
use crate::{Error, Result, SettingKey};

/// Whether the entry is a Kitty Bluetooth headset (the audio opcode set
/// over Bluetooth LE).
pub fn is_kitty(info: &DeviceInfo) -> bool {
    matches!(
        info.transport,
        TransportSpec::Ble {
            framing: BleFraming::AudioOp,
            ..
        }
    )
}

fn get(s: &mut Session, c: Cmd) -> Result<Vec<u8>> {
    audio_op::get(&KITTY, s, c)
}

fn byte(s: &mut Session, c: Cmd) -> Result<u8> {
    audio_op::get_byte(&KITTY, s, c)
}

/// A write whose answer's status Synapse does not look at.
fn set(s: &mut Session, c: Cmd, args: &[u8]) -> Result<()> {
    audio_op::set(&KITTY, s, c, args)
}

/// A write whose answer's status must say done.
fn set_checked(s: &mut Session, c: Cmd, args: &[u8]) -> Result<()> {
    let answer = audio_op::send(&KITTY, s, c, args)?;
    kitty::check(c, &answer)
}

fn short(c: Cmd, d: &[u8]) -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("{c}: unexpected answer {d:02x?}"),
    ))
}

// ---- the audio family -----------------------------------------------------------

struct Kitty;

static FAMILY: Kitty = Kitty;

/// The family, for [`super::family_of`].
pub(super) fn family() -> &'static dyn Family {
    &FAMILY
}

impl Family for Kitty {
    fn offers(&self, ops: AudioMask, what: Setting) -> bool {
        matches!(
            what,
            Setting::EqPreset | Setting::EqBands | Setting::AutoOff
        ) && what.in_mask(ops)
    }

    fn band_range(&self) -> Span<i8> {
        Span::new(kitty::BAND_MIN, kitty::BAND_MAX)
    }

    fn auto_off_range(&self) -> Span<u16> {
        let steps = kitty::AUTO_OFF_STEPS;
        Span::new(steps[0], steps[steps.len() - 1])
    }

    fn eq_preset(&self, s: &mut Session) -> Result<u8> {
        byte(s, op::EQ_PRESET_GET)
    }

    fn set_eq_preset(&self, s: &mut Session, id: u8) -> Result<()> {
        set_checked(s, op::EQ_PRESET_SET, &[id])
    }

    fn eq_bands(&self, s: &mut Session) -> Result<Bands> {
        let d = get(s, op::EQ_BANDS_GET)?;
        Ok(std::array::from_fn(|i| kitty::band_db(d[i])))
    }

    fn set_eq_bands(&self, s: &mut Session, b: &Bands) -> Result<()> {
        let args: [u8; BANDS] = b.map(kitty::band_byte);
        set_checked(s, op::EQ_BANDS_SET, &args)
    }

    fn auto_off(&self, s: &mut Session) -> Result<AutoOff> {
        let step = byte(s, cmd::AUTO_OFF_GET)?;
        let minutes =
            kitty::auto_off_minutes(step).ok_or_else(|| short(cmd::AUTO_OFF_GET, &[step]))?;
        Ok(AutoOff {
            on: minutes > 0,
            minutes,
        })
    }

    /// Only the headset's own times: another would read back as the step
    /// Synapse rounds it to.
    fn set_auto_off(&self, s: &mut Session, v: AutoOff) -> Result<()> {
        let steps = kitty::AUTO_OFF_STEPS;
        if v.on && !steps.contains(&v.minutes) {
            let list: Vec<String> = steps.iter().map(u16::to_string).collect();
            return invalid(format!(
                "auto off on this headset is {} minutes",
                list.join(", ")
            ));
        }
        let step = if v.on {
            kitty::auto_off_step(v.minutes)
        } else {
            0
        };
        set_checked(s, cmd::AUTO_OFF_SET, &[step])
    }

    /// The level, and whether it charges; a failed charging read only
    /// loses the charging mark.
    fn battery(&self, s: &mut Session, _charge: ChargeEnc) -> Result<Battery> {
        let percent = byte(s, op::BATTERY_GET)?.min(100);
        let charging = byte(s, cmd::CHARGING_GET).is_ok_and(|c| c == 1);
        Ok(Battery { percent, charging })
    }
}

// ---- lighting -------------------------------------------------------------------

/// A lighting effect of the ears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Off,
    Spectrum,
    Static(Rgb),
    /// Two colours in turn.
    Breathing(Rgb, Rgb),
    /// The LEDs follow the sound, in one colour.
    AudioMeter(Rgb),
    /// The LEDs on, without an effect named; read only.
    On,
    /// Frames sent by a program (Synapse's lighting engine); read only.
    CustomFrame,
    /// An effect id this crate does not model; read only.
    Other(u8),
}

/// `off`, `static ff0000`, `breathing ff0000 0000ff`, `spectrum`,
/// `audio meter 00ff00`, `on`, `custom frame`, `effect 0x07`.
impl fmt::Display for Light {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Light::Off => f.write_str("off"),
            Light::Spectrum => f.write_str("spectrum"),
            Light::Static(c) => write!(f, "static {c}"),
            Light::Breathing(a, b) => write!(f, "breathing {a} {b}"),
            Light::AudioMeter(c) => write!(f, "audio meter {c}"),
            Light::On => f.write_str("on"),
            Light::CustomFrame => f.write_str("custom frame"),
            Light::Other(id) => write!(f, "effect {id:#04x}"),
        }
    }
}

/// The effects [`set_light`] takes, by name.
pub const LIGHT_NAMES: [&str; 5] = ["off", "spectrum", "static", "breathing", "audio-meter"];

/// The write-after-read keys of the effect and the brightness.
const KEY_LIGHT: SettingKey = SettingKey::new(CapKind::Lighting, 1);
const KEY_BRIGHTNESS: SettingKey = SettingKey::new(CapKind::Lighting, 2);

fn need_lighting(s: &Session) -> Result<()> {
    if is_kitty(s.info()) {
        Ok(())
    } else {
        Err(Error::Unsupported(format!(
            "{} has no lighting these commands reach",
            s.info().name
        )))
    }
}

fn rgb(d: &[u8]) -> Rgb {
    Rgb(d[0], d[1], d[2])
}

fn read_light(s: &mut Session) -> Result<Light> {
    let d = get(s, cmd::EFFECT_GET)?;
    let Some(&id) = d.first() else {
        return Err(short(cmd::EFFECT_GET, &d));
    };
    Ok(match id {
        effect::OFF => Light::Off,
        effect::SPECTRUM => Light::Spectrum,
        effect::STATIC => Light::Static(rgb(&get(s, cmd::STATIC_GET)?)),
        effect::BREATHING => {
            let c = get(s, cmd::BREATHING_GET)?;
            Light::Breathing(rgb(&c), rgb(&c[3..]))
        }
        effect::AUDIO_METER => Light::AudioMeter(rgb(&get(s, cmd::AUDIO_METER_GET)?)),
        effect::STREAMING => Light::CustomFrame,
        effect::ON => Light::On,
        id => Light::Other(id),
    })
}

/// The effect the ears show, with its colours.
pub fn light(s: &mut Session) -> Result<Light> {
    need_lighting(s)?;
    s.reading(KEY_LIGHT, read_light)
}

/// Shows `l`, then reads it back on untested devices. As Synapse does,
/// an effect with colours is set by writing its colours alone.
pub fn set_light(s: &mut Session, l: &Light) -> Result<()> {
    need_lighting(s)?;
    let (c, args) = match *l {
        Light::Off => (cmd::EFFECT_SET, vec![effect::OFF]),
        Light::Spectrum => (cmd::EFFECT_SET, vec![effect::SPECTRUM]),
        Light::Static(c) => (cmd::STATIC_SET, vec![c.0, c.1, c.2]),
        Light::Breathing(a, b) => (cmd::BREATHING_SET, vec![a.0, a.1, a.2, b.0, b.1, b.2]),
        Light::AudioMeter(c) => (cmd::AUDIO_METER_SET, vec![c.0, c.1, c.2]),
        Light::On | Light::CustomFrame | Light::Other(_) => {
            return invalid(format!("{l} cannot be set: it is read only"));
        }
    };
    s.may_write(KEY_LIGHT)?;
    set(s, c, &args)?;
    s.kept(KEY_LIGHT, *l, read_light)
}

/// What Synapse shows as 100 %: the edition decides on the Kraken Kitty
/// V2 BT ([`kitty::brightness_max`]), so it is read there first.
fn brightness_max(s: &mut Session) -> Result<u8> {
    let pid = s.info().pid;
    if !kitty::edition_scales_brightness(pid) {
        return Ok(100);
    }
    let edition = byte(s, cmd::EDITION_GET)?;
    Ok(kitty::brightness_max(pid, edition))
}

fn read_brightness(s: &mut Session) -> Result<u8> {
    byte(s, op::CHROMA_BRIGHTNESS_GET)
}

/// The brightness in percent of what Synapse shows as 100 % (the
/// device's 0..=255, `41`).
pub fn brightness(s: &mut Session) -> Result<u8> {
    need_lighting(s)?;
    s.reading(KEY_BRIGHTNESS, |s| {
        let max = u32::from(brightness_max(s)?);
        let device = u32::from(to_percent(read_brightness(s)?));
        Ok(((device * 100 + max / 2) / max).min(100) as u8)
    })
}

/// Sets the brightness, 0..=100 % of what Synapse shows as 100 %: that
/// share of the headset's scale, then `floor(% * 2.55)`, as Synapse
/// writes it (`c1`). The read-back compares the byte written.
pub fn set_brightness(s: &mut Session, percent: u8) -> Result<()> {
    need_lighting(s)?;
    if percent > 100 {
        return invalid("brightness must be 0..=100 %");
    }
    s.may_write(KEY_BRIGHTNESS)?;
    let max = u32::from(brightness_max(s)?);
    let device = ((u32::from(percent) * max + 50) / 100) as u8;
    let b = from_percent_floor(device);
    set(s, op::CHROMA_BRIGHTNESS_SET, &[b])?;
    s.kept(KEY_BRIGHTNESS, b, read_brightness)
}

// ---- identity and the dump --------------------------------------------------------

/// The firmware version, `02`: `[major, minor, internal, reserved]`.
pub fn firmware(s: &mut Session) -> Result<Firmware> {
    let d = get(s, cmd::FIRMWARE_GET)?;
    if d.len() < 2 {
        return Err(short(cmd::FIRMWARE_GET, &d));
    }
    let at = |i: usize| d.get(i).copied().unwrap_or(0);
    Ok(Firmware([at(0), at(1), at(2), at(3)]))
}

/// The serial number, `00`: its printable characters.
pub fn serial(s: &mut Session) -> Result<String> {
    let d = get(s, cmd::SERIAL_GET)?;
    Ok(d.iter()
        .filter(|c| (32..127).contains(*c))
        .map(|&c| c as char)
        .collect())
}

fn mask(v: &str) -> String {
    let n = v.chars().count();
    v.chars()
        .enumerate()
        .map(|(i, c)| if i + 4 < n { '*' } else { c })
        .collect()
}

/// Masks the serial in the answers of a reading's frames, all but its
/// last four characters.
fn mask_frames(r: &mut Reading) {
    let op = cmd::SERIAL_GET.op;
    for f in &mut r.frames {
        if f.dir != Dir::In || f.bytes.len() <= 3 || f.bytes[..2] != [op, audio_op::REPLY] {
            continue;
        }
        let data = &mut f.bytes[3..];
        let n = data
            .iter()
            .rposition(|c| (32..127).contains(c))
            .map_or(0, |i| i + 1);
        for c in &mut data[..n.saturating_sub(4)] {
            *c = b'*';
        }
    }
}

/// The identity reads of a dump: firmware, serial (masked unless
/// `full_serial`), product type and model, edition.
pub fn dump_identity(s: &mut Session, out: &mut Readings, full_serial: bool) {
    out.read(s, "firmware", |s| firmware(s).map(|f| f.to_string()));
    out.read(s, "serial", |s| {
        serial(s).map(|v| if full_serial { v } else { mask(&v) })
    });
    if !full_serial {
        if let Some(r) = out.items.last_mut() {
            mask_frames(r);
        }
    }
    out.read(s, "product", |s| {
        let d = get(s, cmd::PRODUCT_GET)?;
        Ok(format!("type {}, model {}", d[0], d[1]))
    });
    out.read(s, "edition", |s| {
        byte(s, cmd::EDITION_GET).map(|e| e.to_string())
    });
}

/// The settings of a dump that are not in the entry's capabilities: the
/// lighting.
pub fn dump_extras(s: &mut Session, out: &mut Readings) {
    if !is_kitty(s.info()) {
        return;
    }
    out.read(s, "lighting effect", |s| light(s).map(|l| l.to_string()));
    out.read(s, "lighting brightness", |s| {
        brightness(s).map(|b| format!("{b} %"))
    });
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use crate::cap::power;
    use crate::catalog::{by_pid, Cap, Link};
    use crate::io::ble::GattReports;
    use crate::proto::kitty::fake::{self, Headset};

    /// A session of catalog entry `pid` on a fake headset.
    fn open(pid: u16) -> (Session, Headset) {
        let info = by_pid(pid).unwrap();
        let hs = Headset::default();
        let io = GattReports::new(Box::new(hs.clone()));
        let s = Session::with_io(info, Link::Bluetooth, Box::new(io)).unwrap();
        (s, hs)
    }

    const KITTIES: [u16; 6] = [0x0309, 0x0530, 0x0534, 0x0562, 0x057e, 0x057f];

    #[test]
    fn every_kitty_has_the_same_settings() {
        for pid in KITTIES {
            let info = by_pid(pid).unwrap();
            assert!(is_kitty(info), "{pid:04x}");
            assert_eq!(
                settings(info),
                [Setting::EqPreset, Setting::EqBands, Setting::AutoOff],
                "{pid:04x}"
            );
            assert_eq!(band_range(info), Some(Span::new(-5, 5)));
            assert_eq!(auto_off_range(info), Some(Span::new(5, 60)));
            let names: Vec<&str> = eq_presets(info).iter().map(|p| p.name).collect();
            assert_eq!(
                names,
                [
                    "default",
                    "amplified",
                    "vocals",
                    "bass-boost",
                    "enhanced-clarity",
                    "custom"
                ]
            );
            assert!(info.caps.iter().any(|c| matches!(c, Cap::Battery { .. })));
        }
        assert!(!is_kitty(by_pid(0x0555).unwrap()));
    }

    #[test]
    fn opens_the_gatt_service_of_an_enumerated_headset() {
        use crate::catalog::Guid;
        use crate::io::{Collection, FeatureIo, Found};
        let info = by_pid(0x0562).unwrap();
        let path = r"\\?\bthledevice#{416d656c-2d52-617a-6572-424c4501f40a}_dev_vid&021532_pid&0562_rev&0001_aabbccddeeff#a#{416d656c-2d52-617a-6572-424c4501f40a}";
        let mut found = Found {
            info: Some(info),
            pid: 0x0562,
            link: Link::Bluetooth,
            container: Some(Guid(7)),
            collections: vec![Collection {
                path: path.into(),
                mi: None,
                col: None,
                usage_page: 0,
                usage: 0,
                input_len: 0,
                output_len: 0,
                feature_len: 0,
            }],
            shared: None,
        };
        let hs = Headset::default();
        hs.value(0x21, &[30]);
        let mut opened = Vec::new();
        let mut s = Session::open_shaped(&found, info, &mut |c, _| {
            opened.push(c.path.clone());
            let io = GattReports::new(Box::new(hs.clone()));
            Ok(Box::new(io) as Box<dyn FeatureIo>)
        })
        .unwrap();
        assert_eq!(opened, [path]);
        assert_eq!(s.channel().map(|c| c.path.as_str()), Some(path));
        assert_eq!(
            (s.link(), s.p25_engine().is_none()),
            (Link::Bluetooth, true)
        );
        assert_eq!(power::battery(&mut s).unwrap().percent, 30);
        // Without its GATT service (not paired, or not connected).
        found.collections.clear();
        let r = Session::open_shaped(&found, info, &mut |_, _| unreachable!());
        assert!(matches!(r, Err(Error::Unsupported(_))));
    }

    #[test]
    fn requests_go_out_as_written_and_listen_only_while_waiting() {
        let (mut s, hs) = open(0x0530);
        hs.value(0x21, &[64]);
        hs.value(0x29, &[1]);
        s.trace(true);
        assert_eq!(
            power::battery(&mut s).unwrap(),
            Battery {
                percent: 64,
                charging: true
            }
        );
        assert_eq!(hs.commands(), ["21 00 00", "29 00 00"]);
        let frames: Vec<String> = s.trace(false).iter().map(|f| f.to_string()).collect();
        assert_eq!(
            frames,
            [
                "> out 210000",
                "< in 21010140",
                "> out 290000",
                "< in 29010101"
            ]
        );
        // Each request listened from its write to its answer.
        assert_eq!(hs.listens(), 2);
        assert!(!hs.is_listening());
        // Not charging; a failed charging read loses only the mark.
        hs.value(0x29, &[0]);
        assert!(!power::battery(&mut s).unwrap().charging);
        hs.silence(0x29);
        assert_eq!(power::battery(&mut s).unwrap().percent, 64);
        assert!(!hs.is_listening());
    }

    #[test]
    fn events_are_not_answers() {
        let (mut s, hs) = open(0x0562);
        hs.value(0x21, &[90]);
        hs.value(0x29, &[0]);
        // The headset reports its battery by itself just before.
        hs.event(&fake::event(0x21, &[12]));
        hs.event(&fake::event(0x29, &[1]));
        assert_eq!(
            power::battery(&mut s).unwrap(),
            Battery {
                percent: 90,
                charging: false
            }
        );
    }

    #[test]
    fn no_answer_is_sent_once_more() {
        let (mut s, hs) = open(0x0530);
        hs.value(0x13, &[2]);
        hs.drop_next(1);
        assert_eq!(eq_preset(&mut s).unwrap(), 2);
        assert_eq!(hs.commands(), ["13 00 00", "13 00 00"]);
        // Twice silent: no answer, and nothing listens.
        hs.drop_next(2);
        match eq_preset(&mut s) {
            Err(Error::Io(e)) => assert_eq!(e.kind(), std::io::ErrorKind::TimedOut),
            r => panic!("{r:?}"),
        }
        assert_eq!(hs.commands().len(), 2);
        assert!(!hs.is_listening());
    }

    #[test]
    fn the_length_byte_is_not_enforced_but_the_value_must_be_there() {
        let (mut s, hs) = open(0x057e);
        // `13 01 00 02`: declares no data but carries the preset, which
        // Synapse reads; so do we.
        hs.value(0x13, &[2]);
        hs.declare(0x13, 0);
        assert_eq!(eq_preset(&mut s).unwrap(), 2);
        // `13 01 01`: declares the preset but does not carry it. No
        // value, so no read and no write allowed.
        let (mut s, hs) = open(0x057e);
        hs.value(0x13, &[]);
        hs.declare(0x13, 1);
        assert!(eq_preset(&mut s).is_err());
        assert!(matches!(set_eq_preset(&mut s, 3), Err(Error::NotRead(_))));
    }

    #[test]
    fn eq_presets_and_bands() {
        let (mut s, hs) = open(0x057e);
        hs.value(0x13, &[0]);
        hs.value(0x15, &[5, 6, 7, 8, 9, 10, 4, 3, 1, 0]);
        // Untested: no write before a read.
        assert!(matches!(set_eq_preset(&mut s, 3), Err(Error::NotRead(_))));
        assert!(hs.commands().is_empty());
        assert_eq!(show(&mut s, Setting::EqPreset).unwrap(), "default");
        assert_eq!(
            eq_bands(&mut s).unwrap(),
            [0, 1, 2, 3, 4, 5, -1, -2, -4, -5]
        );
        hs.commands();

        set_eq_preset(&mut s, 3).unwrap();
        assert_eq!(show(&mut s, Setting::EqPreset).unwrap(), "bass-boost");
        set_eq_bands(&mut s, &[-5, -4, 0, 0, 0, 0, 0, 0, 4, 5]).unwrap();
        assert_eq!(
            hs.commands(),
            [
                "93 00 01 03",
                "13 00 00",
                "13 00 00",
                "95 00 0a 00 01 05 05 05 05 05 05 09 0a",
                "15 00 00"
            ]
        );
        // Out of the headset's range: refused before sending.
        assert!(matches!(
            set_eq_bands(&mut s, &[6, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_eq_preset(&mut s, 7),
            Err(Error::InvalidArgument(_))
        ));
        assert!(hs.commands().is_empty());
        // The headset answers "not supported", then "failed".
        hs.status(0x93, 1);
        assert!(matches!(
            set_eq_preset(&mut s, 255),
            Err(Error::Unsupported(_))
        ));
        hs.status(0x93, 0xff);
        assert!(matches!(set_eq_preset(&mut s, 255), Err(Error::Io(_))));
    }

    #[test]
    fn auto_off_is_a_step() {
        let (mut s, hs) = open(0x0309);
        hs.value(0x27, &[2]);
        assert_eq!(
            auto_off(&mut s).unwrap(),
            AutoOff {
                on: true,
                minutes: 15
            }
        );
        set_auto_off(
            &mut s,
            AutoOff {
                on: true,
                minutes: 45,
            },
        )
        .unwrap();
        assert_eq!(hs.get(0x27), Some(vec![4]));
        set_auto_off(
            &mut s,
            AutoOff {
                on: false,
                minutes: 45,
            },
        )
        .unwrap();
        assert_eq!(auto_off(&mut s).unwrap().to_string(), "off (0 min)");
        // A time the headset does not have: refused before sending.
        hs.commands();
        assert!(matches!(
            set_auto_off(
                &mut s,
                AutoOff {
                    on: true,
                    minutes: 20
                }
            ),
            Err(Error::InvalidArgument(_))
        ));
        assert!(hs.commands().is_empty());
        // A step this crate does not know.
        hs.value(0x27, &[9]);
        assert!(matches!(auto_off(&mut s), Err(Error::Io(_))));
    }

    #[test]
    fn read_only_sessions_send_only_reads() {
        let (mut s, hs) = open(0x0530);
        hs.value(0x13, &[0]);
        eq_preset(&mut s).unwrap();
        s.set_read_only(true);
        assert!(matches!(set_eq_preset(&mut s, 1), Err(Error::ReadOnly(_))));
        assert_eq!(hs.commands(), ["13 00 00"]);
        // A raw write is refused by the port before it goes out.
        let r = audio_op::set(&KITTY, &mut s, audio_op::cmd::EQ_PRESET_SET, &[1]);
        assert!(matches!(r, Err(Error::ReadOnly(_))), "{r:?}");
        assert!(hs.commands().is_empty());
        assert!(!hs.is_listening());
    }

    #[test]
    fn lighting() {
        let (mut s, hs) = open(0x0530);
        hs.value(0x40, &[effect::STATIC]);
        hs.value(0x43, &[0xff, 0x80, 0xc0]);
        assert_eq!(light(&mut s).unwrap(), Light::Static(Rgb(0xff, 0x80, 0xc0)));
        assert_eq!(hs.commands(), ["40 00 00", "43 00 00"]);

        let b = Light::Breathing(Rgb(1, 2, 3), Rgb(4, 5, 6));
        set_light(&mut s, &b).unwrap();
        assert_eq!(
            hs.commands(),
            ["c2 00 06 01 02 03 04 05 06", "40 00 00", "42 00 00"]
        );
        assert_eq!(b.to_string(), "breathing 010203 040506");
        set_light(&mut s, &Light::Spectrum).unwrap();
        assert_eq!(hs.commands(), ["c0 00 01 01", "40 00 00"]);
        set_light(&mut s, &Light::AudioMeter(Rgb(0, 0xff, 0))).unwrap();
        assert_eq!(light(&mut s).unwrap().to_string(), "audio meter 00ff00");
        assert!(matches!(
            set_light(&mut s, &Light::On),
            Err(Error::InvalidArgument(_))
        ));
        hs.value(0x40, &[effect::STREAMING]);
        assert_eq!(light(&mut s).unwrap(), Light::CustomFrame);
    }

    #[test]
    fn brightness_follows_synapses_scale() {
        // 100 % is 255.
        let (mut s, hs) = open(0x0530);
        hs.value(0x41, &[0xff]);
        assert_eq!(brightness(&mut s).unwrap(), 100);
        set_brightness(&mut s, 50).unwrap();
        assert_eq!(hs.get(0x41), Some(vec![127]));
        assert_eq!(brightness(&mut s).unwrap(), 50);
        assert!(!hs.commands().iter().any(|c| c.starts_with("04")));

        // Kraken Kitty V2 BT, edition 134: Synapse's 100 % is 60 %.
        let (mut s, hs) = open(0x0562);
        hs.value(0x04, &[134]);
        hs.value(0x41, &[153]);
        assert_eq!(brightness(&mut s).unwrap(), 100);
        set_brightness(&mut s, 50).unwrap();
        // 30 % of 255, rounded down.
        assert_eq!(hs.get(0x41), Some(vec![76]));
        assert_eq!(brightness(&mut s).unwrap(), 50);
        // Another edition: the whole scale.
        hs.value(0x04, &[0]);
        set_brightness(&mut s, 100).unwrap();
        assert_eq!(hs.get(0x41), Some(vec![255]));
        // Every percentage reads back as the byte written.
        hs.value(0x04, &[137]);
        for p in 0..=100 {
            set_brightness(&mut s, p).unwrap();
        }
    }

    #[test]
    fn dump_reads_everything_without_writing() {
        let (mut s, hs) = open(0x0530);
        hs.value(0x02, &[1, 2, 3, 0]);
        hs.value(0x00, b"KITTY0123456789");
        hs.value(0x03, &[5, 1]);
        hs.value(0x04, &[128]);
        hs.value(0x21, &[80]);
        hs.value(0x29, &[0]);
        hs.value(0x13, &[255]);
        hs.value(0x15, &[5; 10]);
        hs.value(0x27, &[1]);
        hs.value(0x40, &[effect::SPECTRUM]);
        hs.value(0x41, &[0xff]);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump_identity(&mut s, &mut out, false);
        crate::cap::dump_all(&mut s, &mut out);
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
                "firmware: 1.2.3.0",
                "serial: ***********6789",
                "product: type 5, model 1",
                "edition: 128",
                "battery: 80 %",
                "EQ preset: custom",
                "EQ bands: 0 0 0 0 0 0 0 0 0 0",
                "auto off: on, 5 min",
                "lighting effect: spectrum",
                "lighting brightness: 100 %",
            ]
        );
        // Only reads, each with its frames; the serial masked in them.
        assert!(hs.commands().iter().all(|c| c.ends_with("00 00")));
        assert!(out.items.iter().all(|r| !r.frames.is_empty()));
        let serial = out.items[1].frames[1].to_string();
        assert!(serial.ends_with("2a2a36373839"), "{serial}");
        assert!(!serial.contains("4b495454"), "{serial}");
    }
}
