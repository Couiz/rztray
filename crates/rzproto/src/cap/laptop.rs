//! Laptop extras (Razer Blade, Razer Book): the battery charge limit
//! (`07/12`), the power-control bits (`07/0f`), the adapter wattage
//! (`07/8c`), and the [`LaptopMask`] features: Fn key mode (`02/06`), the
//! touchpad LED (`00/59`), the speaker and mic mute LEDs (`18/04`), the
//! boot animation (`0f/18`) and the mini-LED panel mode (`0d/0e`).
//!
//! Laptop game mode (`00/08`) is in [`super::gamemode`], fans and
//! performance modes in [`super::thermal`].
//!
//! Layouts: docs/protocol.md section 3.16. None of this has been
//! tried on a laptop yet. Known gaps:
//!
//! - The charge-limit range in the catalog (50..80 %) is a guess: Synapse's
//!   device code has only the default, 80 %, and openrazer has nothing.
//! - Synapse never reads the touchpad LED; `00/d9` is the read its command
//!   table declares next to `00/59`.
//! - The mute LEDs have no read command at all. They only show the host's
//!   mute state (Synapse sends them on Windows volume events) and hold no
//!   setting, so their write is the one exception to the write-after-read
//!   rule here ([`set_mute_led`]).
//! - Fn key mode is read and written in the persistent store (1), as
//!   Synapse does on the 2025 models; the older ones get store 0 from
//!   Synapse.

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, LaptopMask, Span};
use crate::session::{Session, Unreadable};
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const CHARGE_LIMIT_SET: Command = Command::new(0x07, 0x12, 1);
    pub const CHARGE_LIMIT_GET: Command = Command::new(0x07, 0x92, 1);
    pub const POWER_BITS_SET: Command = Command::new(0x07, 0x0f, 1);
    pub const POWER_BITS_GET: Command = Command::new(0x07, 0x8f, 1);
    pub const ADAPTER_GET: Command = Command::new(0x07, 0x8c, 2);
    pub const FN_KEY_SET: Command = Command::new(0x02, 0x06, 2);
    pub const FN_KEY_GET: Command = Command::new(0x02, 0x86, 2);
    pub const MULTI_FUNCTION_SET: Command = Command::new(0x00, 0x59, 3);
    pub const MULTI_FUNCTION_GET: Command = Command::new(0x00, 0xd9, 3);
    pub const MUTE_LED_SET: Command = Command::new(0x18, 0x04, 3);
    pub const BOOT_ANIMATION_SET: Command = Command::new(0x0f, 0x18, 2);
    pub const BOOT_ANIMATION_GET: Command = Command::new(0x0f, 0x98, 1);
    pub const PANEL_MODE_SET: Command = Command::new(0x0d, 0x0e, 1);
    pub const PANEL_MODE_GET: Command = Command::new(0x0d, 0x8e, 1);
}

/// The store byte of the Fn-key commands: 1 keeps the mode in the
/// laptop.
const FN_STORE: u8 = 0x01;
/// The touchpad's id in the `00/59` "system multi function" status.
const TOUCHPAD: u8 = 0x01;

// ---- values ---------------------------------------------------------------------

/// The battery charge limit ("battery health optimizer"): when enabled,
/// charging stops at `percent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChargeLimit {
    pub enabled: bool,
    pub percent: u8,
}

impl ChargeLimit {
    /// Synapse's default: off, at 80 %.
    pub const DEFAULT_PERCENT: u8 = 80;

    fn from_byte(b: u8) -> ChargeLimit {
        ChargeLimit {
            enabled: b & 0x80 != 0,
            percent: b & 0x7f,
        }
    }

    fn byte(self) -> u8 {
        ((self.enabled as u8) << 7) | self.percent
    }

    /// What a read-back has to match: the percentage only counts while
    /// the limit is on.
    fn kept_value(self) -> (bool, u8) {
        (self.enabled, if self.enabled { self.percent } else { 0 })
    }
}

/// One bit of the power-control byte (`07/0f`, `07/8f`). The catalog
/// entry's mask says which ones a laptop has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerBit {
    /// Bit 0: CPU boost.
    CpuBoost,
    /// Bit 1: fans at maximum speed.
    MaxFanSpeed,
    /// Bit 2: one-time charge override: charge to 100 % once despite the
    /// charge limit.
    ChargeOverrideOnce,
    /// Bit 3: mini-LED local dimming.
    LocalDimming,
}

impl PowerBit {
    pub const ALL: [PowerBit; 4] = [
        PowerBit::CpuBoost,
        PowerBit::MaxFanSpeed,
        PowerBit::ChargeOverrideOnce,
        PowerBit::LocalDimming,
    ];

    pub const fn bit(self) -> u8 {
        match self {
            PowerBit::CpuBoost => 0x01,
            PowerBit::MaxFanSpeed => 0x02,
            PowerBit::ChargeOverrideOnce => 0x04,
            PowerBit::LocalDimming => 0x08,
        }
    }

    /// The name rzctl and the dump use.
    pub const fn name(self) -> &'static str {
        match self {
            PowerBit::CpuBoost => "cpu-boost",
            PowerBit::MaxFanSpeed => "max-fan",
            PowerBit::ChargeOverrideOnce => "full-charge-once",
            PowerBit::LocalDimming => "local-dimming",
        }
    }

    pub fn from_name(name: &str) -> Option<PowerBit> {
        PowerBit::ALL.into_iter().find(|b| b.name() == name)
    }

    /// The bits of a catalog mask, in bit order.
    pub fn in_mask(mask: u32) -> impl Iterator<Item = PowerBit> {
        PowerBit::ALL
            .into_iter()
            .filter(move |b| mask & b.bit() as u32 != 0)
    }
}

/// The power adapter, as the laptop reports it (`07/8c`): the level of
/// the connected adapter and the level the laptop wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub level: u8,
    pub recommended: u8,
}

impl Adapter {
    /// The watts of a level code (Synapse's table; 255 and codes it does
    /// not list are unknown).
    pub fn watts(code: u8) -> Option<u16> {
        const W: [u16; 20] = [
            0, 40, 45, 60, 65, 80, 90, 100, 120, 130, 150, 180, 200, 230, 250, 310, 0, 280, 330,
            400,
        ];
        match code {
            16 => None,
            c if (c as usize) < W.len() => Some(W[c as usize]),
            _ => None,
        }
    }

    /// The connected adapter delivers less than the laptop wants (Synapse
    /// then keeps the fans out of the faster modes).
    pub fn underpowered(self) -> bool {
        match (Adapter::watts(self.level), Adapter::watts(self.recommended)) {
            (Some(a), Some(r)) => a < r,
            _ => false,
        }
    }
}

/// Which keys the top row sends without Fn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnKeyMode {
    /// F1..F12 (Synapse's "func", 0).
    FunctionKeys,
    /// The media and system keys (Synapse's "multi", 1).
    MediaKeys,
}

impl FnKeyMode {
    fn code(self) -> u8 {
        match self {
            FnKeyMode::FunctionKeys => 0,
            FnKeyMode::MediaKeys => 1,
        }
    }

    fn from_code(cmd: crate::Command, c: u8) -> Result<FnKeyMode> {
        match c {
            0 => Ok(FnKeyMode::FunctionKeys),
            1 => Ok(FnKeyMode::MediaKeys),
            _ => Err(Error::Unexpected { cmd, data: vec![c] }),
        }
    }
}

/// A mute LED (`18/04`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuteLed {
    Speaker,
    Mic,
}

impl MuteLed {
    fn code(self) -> u8 {
        match self {
            MuteLed::Speaker => 1,
            MuteLed::Mic => 2,
        }
    }
}

/// The native mode of a mini-LED panel (`0d/0e`). Synapse restarts the
/// laptop right after setting it, so it presumably takes effect at the
/// next boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelMode {
    Uhd,
    Fhd,
}

impl PanelMode {
    fn code(self) -> u8 {
        match self {
            PanelMode::Uhd => 0,
            PanelMode::Fhd => 1,
        }
    }

    fn from_code(cmd: crate::Command, c: u8) -> Result<PanelMode> {
        match c {
            0 => Ok(PanelMode::Uhd),
            1 => Ok(PanelMode::Fhd),
            _ => Err(Error::Unexpected { cmd, data: vec![c] }),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PanelMode::Uhd => "uhd",
            PanelMode::Fhd => "fhd",
        }
    }
}

// ---- encodings (no capability check) --------------------------------------------

pub(crate) fn charge_limit_92(s: &mut Session) -> Result<ChargeLimit> {
    Ok(ChargeLimit::from_byte(
        s.query(cmd::CHARGE_LIMIT_GET, &[], 1)?[0],
    ))
}

pub(crate) fn set_charge_limit_12(s: &mut Session, limit: ChargeLimit) -> Result<()> {
    s.command(cmd::CHARGE_LIMIT_SET, &[limit.byte()]).map(drop)
}

pub(crate) fn power_bits_8f(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::POWER_BITS_GET, &[], 1)?[0])
}

pub(crate) fn set_power_bits_0f(s: &mut Session, bits: u8) -> Result<()> {
    s.command(cmd::POWER_BITS_SET, &[bits]).map(drop)
}

pub(crate) fn adapter_8c(s: &mut Session) -> Result<Adapter> {
    let d = s.query(cmd::ADAPTER_GET, &[], 2)?;
    Ok(Adapter {
        level: d[0],
        recommended: d[1],
    })
}

/// The reply is `[store, mode]`.
pub(crate) fn fn_key_86(s: &mut Session) -> Result<FnKeyMode> {
    let d = s.query(cmd::FN_KEY_GET, &[FN_STORE, 0], 2)?;
    FnKeyMode::from_code(cmd::FN_KEY_GET, d[1])
}

pub(crate) fn set_fn_key_06(s: &mut Session, mode: FnKeyMode) -> Result<()> {
    s.command(cmd::FN_KEY_SET, &[FN_STORE, mode.code()])
        .map(drop)
}

/// The reply is `[0, 1 (touchpad), on]`.
pub(crate) fn touchpad_led_d9(s: &mut Session) -> Result<bool> {
    Ok(s.query(cmd::MULTI_FUNCTION_GET, &[0, TOUCHPAD, 0], 3)?[2] != 0)
}

pub(crate) fn set_touchpad_led_59(s: &mut Session, on: bool) -> Result<()> {
    s.command(cmd::MULTI_FUNCTION_SET, &[0, TOUCHPAD, on as u8])
        .map(drop)
}

pub(crate) fn set_mute_led_04(s: &mut Session, led: MuteLed, muted: bool) -> Result<()> {
    s.command(cmd::MUTE_LED_SET, &[0, led.code(), muted as u8])
        .map(drop)
}

/// Whether the boot animation plays. The reply is `[disable]`, or
/// `[profile, disable]` when the laptop answers with two bytes (Synapse
/// takes both).
pub(crate) fn boot_animation_98(s: &mut Session) -> Result<bool> {
    let d = s.query(cmd::BOOT_ANIMATION_GET, &[0], 1)?;
    let disable = if d.len() >= 2 { d[1] } else { d[0] };
    Ok(disable == 0)
}

pub(crate) fn set_boot_animation_18(s: &mut Session, on: bool) -> Result<()> {
    s.command(cmd::BOOT_ANIMATION_SET, &[0, u8::from(!on)])
        .map(drop)
}

pub(crate) fn panel_mode_8e(s: &mut Session) -> Result<PanelMode> {
    let d = s.query(cmd::PANEL_MODE_GET, &[], 1)?;
    PanelMode::from_code(cmd::PANEL_MODE_GET, d[0])
}

pub(crate) fn set_panel_mode_0e(s: &mut Session, mode: PanelMode) -> Result<()> {
    s.command(cmd::PANEL_MODE_SET, &[mode.code()]).map(drop)
}

// ---- the session API ------------------------------------------------------------

const CHARGE: SettingKey = SettingKey::of(CapKind::ChargeLimit);
/// The power-control byte as a whole: a bit is written by changing it in
/// the byte last read.
const POWER: SettingKey = SettingKey::of(CapKind::PowerBits);

/// The setting of one [`LaptopMask`] feature: the feature's bit.
const fn misc_key(f: LaptopMask) -> SettingKey {
    SettingKey::new(CapKind::LaptopMisc, f.0)
}

/// The entry's charge-limit range, in percent.
pub fn charge_limit_range(s: &Session) -> Result<Span<u8>> {
    let Cap::ChargeLimit { range } = *s.need(CapKind::ChargeLimit)? else {
        unreachable!()
    };
    Ok(range)
}

pub fn charge_limit(s: &mut Session) -> Result<ChargeLimit> {
    s.need(CapKind::ChargeLimit)?;
    s.reading(CHARGE, charge_limit_92)
}

/// Sets the charge limit. The percentage has to be in the entry's range
/// even when the limit is turned off, since the byte carries it.
pub fn set_charge_limit(s: &mut Session, limit: ChargeLimit) -> Result<()> {
    let range = charge_limit_range(s)?;
    if !range.contains(limit.percent) {
        return invalid(format!(
            "charge limit {} % is out of range ({}..{})",
            limit.percent, range.min, range.max
        ));
    }
    s.may_write(CHARGE)?;
    set_charge_limit_12(s, limit)?;
    s.kept(CHARGE, limit.kept_value(), |s| {
        charge_limit_92(s).map(ChargeLimit::kept_value)
    })
}

/// The power-control bits the entry has.
pub fn power_bits_supported(s: &Session) -> Result<Vec<PowerBit>> {
    let Cap::PowerBits { mask } = *s.need(CapKind::PowerBits)? else {
        unreachable!()
    };
    Ok(PowerBit::in_mask(mask).collect())
}

/// The state of each power-control bit the entry has.
pub fn power_bits(s: &mut Session) -> Result<Vec<(PowerBit, bool)>> {
    let bits = power_bits_supported(s)?;
    let byte = s.reading(POWER, power_bits_8f)?;
    Ok(bits.into_iter().map(|b| (b, byte & b.bit() != 0)).collect())
}

/// Turns one power-control bit on or off. The byte is read again just
/// before the write and only `bit` changes in it, as Synapse does:
/// writing the byte from scratch would clear the other bits.
pub fn set_power_bit(s: &mut Session, bit: PowerBit, on: bool) -> Result<()> {
    if !power_bits_supported(s)?.contains(&bit) {
        return Err(Error::Unsupported(format!(
            "{} has no {} power bit",
            s.info().name,
            bit.name()
        )));
    }
    s.may_write(POWER)?;
    let old = s.reading(POWER, power_bits_8f)?;
    let new = if on {
        old | bit.bit()
    } else {
        old & !bit.bit()
    };
    set_power_bits_0f(s, new)?;
    s.kept(POWER, on, |s| Ok(power_bits_8f(s)? & bit.bit() != 0))
}

/// The power adapter. Read only; on laptops with a charge limit or power
/// bits (the class 07 power commands).
pub fn adapter(s: &mut Session) -> Result<Adapter> {
    if s.has(CapKind::ChargeLimit).is_none() {
        s.need(CapKind::PowerBits)?;
    }
    adapter_8c(s)
}

/// Checks that the entry has the laptop feature `f`.
fn misc(s: &Session, f: LaptopMask, what: &str) -> Result<()> {
    let Cap::LaptopMisc { features } = *s.need(CapKind::LaptopMisc)? else {
        unreachable!()
    };
    if features.contains(f) {
        Ok(())
    } else {
        Err(Error::Unsupported(format!(
            "{} has no {what} setting",
            s.info().name
        )))
    }
}

/// Whether the entry has the laptop feature `f`.
pub fn has_feature(s: &Session, f: LaptopMask) -> bool {
    matches!(s.has(CapKind::LaptopMisc), Some(Cap::LaptopMisc { features }) if features.contains(f))
}

pub fn fn_key(s: &mut Session) -> Result<FnKeyMode> {
    misc(s, LaptopMask::FN_KEY, "Fn key")?;
    s.reading(misc_key(LaptopMask::FN_KEY), fn_key_86)
}

pub fn set_fn_key(s: &mut Session, mode: FnKeyMode) -> Result<()> {
    misc(s, LaptopMask::FN_KEY, "Fn key")?;
    let key = misc_key(LaptopMask::FN_KEY);
    s.may_write(key)?;
    set_fn_key_06(s, mode)?;
    s.kept(key, mode, fn_key_86)
}

pub fn touchpad_led(s: &mut Session) -> Result<bool> {
    misc(s, LaptopMask::TOUCHPAD_LED, "touchpad LED")?;
    s.reading(misc_key(LaptopMask::TOUCHPAD_LED), touchpad_led_d9)
}

pub fn set_touchpad_led(s: &mut Session, on: bool) -> Result<()> {
    misc(s, LaptopMask::TOUCHPAD_LED, "touchpad LED")?;
    let key = misc_key(LaptopMask::TOUCHPAD_LED);
    s.may_write(key)?;
    set_touchpad_led_59(s, on)?;
    s.kept(key, on, touchpad_led_d9)
}

/// Lights a mute LED or turns it off. There is no read command, so this
/// write needs no read first and is not read back: the LED only shows the
/// host's mute state and holds nothing (see the module documentation,
/// and [`Unreadable::MuteLed`]). A read-only session still refuses it.
pub fn set_mute_led(s: &mut Session, led: MuteLed, muted: bool) -> Result<()> {
    misc(s, LaptopMask::MUTE_LEDS, "mute LED")?;
    s.may_write_unreadable(Unreadable::MuteLed, None)?;
    set_mute_led_04(s, led, muted)
}

pub fn boot_animation(s: &mut Session) -> Result<bool> {
    misc(s, LaptopMask::BOOT_ANIMATION, "boot animation")?;
    s.reading(misc_key(LaptopMask::BOOT_ANIMATION), boot_animation_98)
}

pub fn set_boot_animation(s: &mut Session, on: bool) -> Result<()> {
    misc(s, LaptopMask::BOOT_ANIMATION, "boot animation")?;
    let key = misc_key(LaptopMask::BOOT_ANIMATION);
    s.may_write(key)?;
    set_boot_animation_18(s, on)?;
    s.kept(key, on, boot_animation_98)
}

pub fn panel_mode(s: &mut Session) -> Result<PanelMode> {
    misc(s, LaptopMask::MINI_LED, "mini-LED panel mode")?;
    s.reading(misc_key(LaptopMask::MINI_LED), panel_mode_8e)
}

/// Sets the mini-LED panel's native mode. Synapse restarts the laptop
/// right after this; we leave that to the user.
pub fn set_panel_mode(s: &mut Session, mode: PanelMode) -> Result<()> {
    misc(s, LaptopMask::MINI_LED, "mini-LED panel mode")?;
    let key = misc_key(LaptopMask::MINI_LED);
    s.may_write(key)?;
    set_panel_mode_0e(s, mode)?;
    s.kept(key, mode, panel_mode_8e)
}

// ---- formatting -----------------------------------------------------------------

pub fn format_charge_limit(l: ChargeLimit) -> String {
    if l.enabled {
        format!("{} %", l.percent)
    } else {
        format!("off ({} % when on)", l.percent)
    }
}

pub fn format_power_bits(bits: &[(PowerBit, bool)]) -> String {
    bits.iter()
        .map(|(b, on)| format!("{} {}", b.name(), if *on { "on" } else { "off" }))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn format_adapter(a: Adapter) -> String {
    let w = |c: u8| match Adapter::watts(c) {
        Some(w) => format!("{w} W"),
        None => format!("unknown ({c})"),
    };
    let mut s = format!("{}, recommended {}", w(a.level), w(a.recommended));
    if a.underpowered() {
        s.push_str(" (underpowered)");
    }
    s
}

pub fn format_fn_key(m: FnKeyMode) -> &'static str {
    match m {
        FnKeyMode::FunctionKeys => "function keys",
        FnKeyMode::MediaKeys => "media keys",
    }
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.to_string()
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    match cap {
        Cap::ChargeLimit { .. } => {
            out.read(s, "charge limit", |s| {
                charge_limit(s).map(format_charge_limit)
            });
            out.read(s, "adapter", |s| adapter(s).map(format_adapter));
        }
        Cap::PowerBits { .. } => {
            out.read(s, "power bits", |s| {
                power_bits(s).map(|b| format_power_bits(&b))
            });
            if s.has(CapKind::ChargeLimit).is_none() {
                out.read(s, "adapter", |s| adapter(s).map(format_adapter));
            }
        }
        Cap::LaptopMisc { features } => {
            let f = *features;
            if f.contains(LaptopMask::FN_KEY) {
                out.read(s, "Fn key", |s| {
                    fn_key(s).map(|m| format_fn_key(m).to_string())
                });
            }
            if f.contains(LaptopMask::TOUCHPAD_LED) {
                out.read(s, "touchpad LED", |s| touchpad_led(s).map(on_off));
            }
            if f.contains(LaptopMask::MUTE_LEDS) {
                out.read(s, "mute LEDs", |_| {
                    Err(Error::Unsupported(
                        "the mute LEDs (18/04) can be set but not read".into(),
                    ))
                });
            }
            if f.contains(LaptopMask::BOOT_ANIMATION) {
                out.read(s, "boot animation", |s| boot_animation(s).map(on_off));
            }
            if f.contains(LaptopMask::MINI_LED) {
                out.read(s, "panel mode", |s| {
                    panel_mode(s).map(|m| m.name().to_string())
                });
            }
        }
        _ => out.not_implemented(cap),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, FAST, TEST_MOUSE};
    use crate::catalog::*;

    /// An untested laptop with every extra, power bits 1, 4 and 8.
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
        caps: &[
            Cap::ChargeLimit {
                range: Span::new(50, 80),
            },
            Cap::PowerBits { mask: 0b1101 },
            Cap::LaptopMisc {
                features: LaptopMask::FN_KEY
                    .with(LaptopMask::TOUCHPAD_LED)
                    .with(LaptopMask::MUTE_LEDS)
                    .with(LaptopMask::BOOT_ANIMATION)
                    .with(LaptopMask::MINI_LED),
            },
        ],
        lock: None,
    };

    /// The same laptop with only the mini-LED panel among the extras.
    static PLAIN_LAPTOP: DeviceInfo = DeviceInfo {
        caps: &[Cap::LaptopMisc {
            features: LaptopMask::MINI_LED,
        }],
        ..TEST_LAPTOP
    };

    fn session(fake: &crate::io::fake::FakeDevice) -> Session {
        testing::session(&TEST_LAPTOP, fake)
    }

    #[test]
    fn charge_limit_frames() {
        let fake = testing::fake();
        fake.answer(0x07, 0x92, &[0x50]);
        let mut s = session(&fake);
        let off = ChargeLimit {
            enabled: false,
            percent: 80,
        };
        assert_eq!(charge_limit(&mut s).unwrap(), off);
        fake.remember_writes(true);
        let on = ChargeLimit {
            enabled: true,
            percent: 60,
        };
        set_charge_limit(&mut s, on).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "07/92 [new] n=1 00",
                "07/12 [new] n=1 bc",
                "07/92 [new] n=1 00"
            ]
        );
        assert_eq!(charge_limit(&mut s).unwrap(), on);
        set_charge_limit(&mut s, off).unwrap();
        assert_eq!(fake.sent_lines()[4], "07/12 [new] n=1 50");

        // Out of the entry's range: refused before any I/O.
        fake.clear_log();
        for p in [49, 81, 0x80] {
            let l = ChargeLimit {
                enabled: true,
                percent: p,
            };
            assert!(matches!(
                set_charge_limit(&mut s, l),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn charge_limit_off_ignores_the_percentage_read_back() {
        let fake = testing::fake();
        fake.answer(0x07, 0x92, &[0xd0]);
        let mut s = session(&fake);
        assert!(charge_limit(&mut s).unwrap().enabled);
        // The laptop answers 0 after the limit is turned off.
        fake.answer(0x07, 0x92, &[0x00]);
        set_charge_limit(
            &mut s,
            ChargeLimit {
                enabled: false,
                percent: 80,
            },
        )
        .unwrap();
    }

    #[test]
    fn writes_need_a_read_first() {
        let fake = testing::fake();
        let mut s = session(&fake);
        let l = ChargeLimit {
            enabled: true,
            percent: 80,
        };
        assert!(matches!(
            set_charge_limit(&mut s, l),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_power_bit(&mut s, PowerBit::CpuBoost, true),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_fn_key(&mut s, FnKeyMode::MediaKeys),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_touchpad_led(&mut s, true),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_boot_animation(&mut s, false),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_panel_mode(&mut s, PanelMode::Fhd),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn power_bits_change_one_bit() {
        let fake = testing::fake();
        // Max fan speed (not in this entry's mask) and local dimming on.
        fake.answer(0x07, 0x8f, &[0x0a]);
        let mut s = session(&fake);
        assert_eq!(
            power_bits(&mut s).unwrap(),
            [
                (PowerBit::CpuBoost, false),
                (PowerBit::ChargeOverrideOnce, false),
                (PowerBit::LocalDimming, true)
            ]
        );
        fake.answer(0x07, 0x8f, &[0x0b]);
        set_power_bit(&mut s, PowerBit::CpuBoost, true).unwrap();
        assert_eq!(
            fake.sent_lines()[1..],
            [
                "07/8f [new] n=1 00",
                "07/0f [new] n=1 0b",
                "07/8f [new] n=1 00"
            ]
        );
        fake.clear_log();
        set_power_bit(&mut s, PowerBit::LocalDimming, false).unwrap_err();
        // 0x0b with bit 3 cleared; the answer still has it, so NotKept.
        assert_eq!(fake.sent_lines()[1], "07/0f [new] n=1 03");

        // A bit the entry does not have.
        assert!(matches!(
            set_power_bit(&mut s, PowerBit::MaxFanSpeed, true),
            Err(Error::Unsupported(_))
        ));
        assert_eq!(
            format_power_bits(&power_bits(&mut s).unwrap()),
            "cpu-boost on, full-charge-once off, local-dimming on"
        );
    }

    #[test]
    fn adapter_wattage() {
        let fake = testing::fake();
        fake.answer(0x07, 0x8c, &[13, 15]);
        let mut s = session(&fake);
        let a = adapter(&mut s).unwrap();
        assert_eq!(fake.sent_lines(), ["07/8c [new] n=2 0000"]);
        assert_eq!(format_adapter(a), "230 W, recommended 310 W (underpowered)");
        assert_eq!(Adapter::watts(19), Some(400));
        assert_eq!(Adapter::watts(16), None);
        assert_eq!(Adapter::watts(255), None);
        let mut m = testing::session(&TEST_MOUSE, &testing::fake());
        assert!(matches!(adapter(&mut m), Err(Error::Unsupported(_))));
    }

    #[test]
    fn fn_key_frames() {
        let fake = testing::fake();
        fake.answer(0x02, 0x86, &[1, 0]);
        let mut s = session(&fake);
        assert_eq!(fn_key(&mut s).unwrap(), FnKeyMode::FunctionKeys);
        fake.remember_writes(true);
        set_fn_key(&mut s, FnKeyMode::MediaKeys).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "02/86 [new] n=2 0100",
                "02/06 [new] n=2 0101",
                "02/86 [new] n=2 0100"
            ]
        );
        fake.answer(0x02, 0x86, &[1, 7]);
        assert!(matches!(fn_key(&mut s), Err(Error::Unexpected { .. })));
    }

    #[test]
    fn touchpad_led_frames() {
        let fake = testing::fake();
        fake.answer(0x00, 0xd9, &[0, 1, 0]);
        let mut s = session(&fake);
        assert!(!touchpad_led(&mut s).unwrap());
        fake.remember_writes(true);
        set_touchpad_led(&mut s, true).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/d9 [new] n=3 000100",
                "00/59 [new] n=3 000101",
                "00/d9 [new] n=3 000100"
            ]
        );
    }

    #[test]
    fn mute_leds_are_written_without_a_read() {
        let fake = testing::fake();
        let mut s = session(&fake);
        set_mute_led(&mut s, MuteLed::Mic, true).unwrap();
        set_mute_led(&mut s, MuteLed::Speaker, false).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["18/04 [new] n=3 000201", "18/04 [new] n=3 000100"]
        );
        s.set_read_only(true);
        assert!(matches!(
            set_mute_led(&mut s, MuteLed::Mic, false),
            Err(Error::ReadOnly(_))
        ));
        assert_eq!(fake.sent().len(), 2);
    }

    #[test]
    fn boot_animation_frames() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x98, &[0]);
        let mut s = session(&fake);
        assert!(boot_animation(&mut s).unwrap());
        // The read answers `[disable]` here: one byte, as the request.
        fake.answer(0x0f, 0x98, &[1]);
        set_boot_animation(&mut s, false).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0f/98 [new] n=1 00",
                "0f/18 [new] n=2 0001",
                "0f/98 [new] n=1 00"
            ]
        );
        fake.answer(0x0f, 0x98, &[0]);
        set_boot_animation(&mut s, true).unwrap();
        assert_eq!(fake.sent_lines()[3], "0f/18 [new] n=2 0000");
    }

    #[test]
    fn panel_mode_frames() {
        let fake = testing::fake();
        fake.answer(0x0d, 0x8e, &[0]);
        let mut s = session(&fake);
        assert_eq!(panel_mode(&mut s).unwrap(), PanelMode::Uhd);
        fake.remember_writes(true);
        set_panel_mode(&mut s, PanelMode::Fhd).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0d/8e [new] n=1 00",
                "0d/0e [new] n=1 01",
                "0d/8e [new] n=1 00"
            ]
        );
    }

    #[test]
    fn features_the_entry_lacks_are_unsupported() {
        let fake = testing::fake();
        let mut s = testing::session(&PLAIN_LAPTOP, &fake);
        assert!(matches!(fn_key(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(touchpad_led(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_mute_led(&mut s, MuteLed::Mic, true),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(boot_animation(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(charge_limit(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(power_bits(&mut s), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
        assert!(has_feature(&s, LaptopMask::MINI_LED));
        assert!(!has_feature(&s, LaptopMask::FN_KEY));
    }

    #[test]
    fn dump_reads_only() {
        let fake = testing::fake();
        fake.answer(0x07, 0x92, &[0xd0]);
        fake.answer(0x07, 0x8c, &[13, 13]);
        fake.answer(0x07, 0x8f, &[0x01]);
        fake.answer(0x02, 0x86, &[1, 1]);
        let mut s = session(&fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        for c in TEST_LAPTOP.caps {
            dump(&mut s, c, &mut out);
        }
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| match &r.value {
                Ok(v) => format!("{}: {v}", r.name),
                Err(_) => format!("{}: ?", r.name),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "charge limit: 80 %",
                "adapter: 230 W, recommended 230 W",
                "power bits: cpu-boost on, full-charge-once off, local-dimming off",
                "Fn key: media keys",
                "touchpad LED: off",
                "mute LEDs: ?",
                "boot animation: on",
                "panel mode: uhd"
            ]
        );
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    #[test]
    fn catalog_power_masks_are_named_bits() {
        for d in crate::catalog::all() {
            for c in d.caps {
                if let Cap::PowerBits { mask } = c {
                    assert_eq!(mask & !0x0f, 0, "{:04x}", d.pid);
                    assert!(PowerBit::in_mask(*mask).next().is_some());
                }
            }
        }
    }
}
