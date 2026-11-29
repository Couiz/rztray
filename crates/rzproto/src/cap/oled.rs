//! OLED settings (class 17): the screen and command dial of the
//! BlackWidow V4 Pro 75% (`02B3`, and its dongle `02B4`).
//!
//! The firmware runs the screen and the dial by itself. What it stores,
//! and what this module reads and writes:
//!
//! - the home screen (`17/0d` active item, `17/02` its parameters): off,
//!   keyboard info, or one of the built-in animation (1..6) and picture
//!   (1..10) slots;
//! - which animation and picture slots are enabled (`17/14`, `17/15`);
//! - the screen brightness (`17/03`, 0..100 %);
//! - the time back to the home screen (`17/04`: never, 5, 10, 15 or 20 s);
//! - the time to dim (`17/06`, minutes, 0 = never);
//! - the low-battery warning (`17/12`, a percentage, 0 = off);
//! - the screensaver (`17/16`, on or off and one of three items);
//! - the roller direction (`17/0c`).
//!
//! Read only:
//!
//! - the screen language (`17/85`). Synapse changes it by uploading a font
//!   first, see below.
//! - low-power mode (`17/93`), which the keyboard enters by itself
//!   (Hyper+Esc).
//! - the command dial's enabled modes (`17/81`) and its active mode
//!   (`17/80`). Synapse switches dial modes together with the key
//!   mappings of the active onboard profile, so a write here would leave
//!   the two out of step.
//!
//! Not here, because they need content from the host:
//!
//! - Pictures, animations, banner text and language fonts are uploaded
//!   over a second HID interface (MI_05, 64-byte output reports with their
//!   own framing). rzproto has no transport for it, so custom slots and
//!   the banner-text, emote, audio and system-info screens can be shown
//!   when the keyboard already has them, but not set up.
//! - The audio meter (`17/0a`), volume (`17/0b`), system information
//!   (`17/09`) and notifications (`17/08`) are pushed by Synapse while it
//!   runs. That is a background task, which rztray does not do.
//!
//! All reads send profile 1 where the command takes one, as Synapse does.
//! The entry's [`OledMask`](crate::catalog::OledMask) has no bits: one
//! product has the capability, and every entry with it gets this whole
//! set.
//!
//! Layouts: docs/protocol.md section 3.15 (the class 17
//! encoders of the BlackWidow V4 Pro 75% app). None of this has been tried
//! on the keyboard yet.

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::Cap;
use crate::proto::p25::Command;
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const DIAL_ACTIVE_GET: Command = Command::new(0x17, 0x80, 4);
    pub const DIAL_MODES_GET: Command = Command::new(0x17, 0x81, 11);
    pub const HOME_PARAM_SET: Command = Command::new(0x17, 0x02, 7);
    pub const HOME_PARAM_GET: Command = Command::new(0x17, 0x82, 7);
    pub const BRIGHTNESS_SET: Command = Command::new(0x17, 0x03, 1);
    pub const BRIGHTNESS_GET: Command = Command::new(0x17, 0x83, 1);
    pub const HOME_TIME_SET: Command = Command::new(0x17, 0x04, 1);
    pub const HOME_TIME_GET: Command = Command::new(0x17, 0x84, 1);
    pub const LANGUAGE_GET: Command = Command::new(0x17, 0x85, 1);
    pub const DIM_SET: Command = Command::new(0x17, 0x06, 1);
    pub const DIM_GET: Command = Command::new(0x17, 0x86, 1);
    pub const ROLLER_SET: Command = Command::new(0x17, 0x0c, 1);
    pub const ROLLER_GET: Command = Command::new(0x17, 0x8c, 1);
    pub const HOME_ITEM_SET: Command = Command::new(0x17, 0x0d, 2);
    pub const HOME_ITEM_GET: Command = Command::new(0x17, 0x8d, 2);
    pub const LOW_BATTERY_SET: Command = Command::new(0x17, 0x12, 1);
    pub const LOW_BATTERY_GET: Command = Command::new(0x17, 0x92, 1);
    pub const LOW_POWER_GET: Command = Command::new(0x17, 0x93, 1);
    pub const ANIMATIONS_SET: Command = Command::new(0x17, 0x14, 6);
    pub const ANIMATIONS_GET: Command = Command::new(0x17, 0x94, 6);
    pub const IMAGES_SET: Command = Command::new(0x17, 0x15, 10);
    pub const IMAGES_GET: Command = Command::new(0x17, 0x95, 10);
    pub const SCREENSAVER_SET: Command = Command::new(0x17, 0x16, 2);
    pub const SCREENSAVER_GET: Command = Command::new(0x17, 0x96, 2);
}

/// The profile byte of the dial reads: Synapse always sends 1.
const PROFILE: u8 = 1;

/// The built-in animation slots (`17/14` has one byte each).
pub const ANIMATION_SLOTS: u8 = 6;
/// The picture slots (`17/15` has one byte each).
pub const IMAGE_SLOTS: u8 = 10;

// ---- values ---------------------------------------------------------------------

/// What the screen shows when idle: `17/0d` (the type) plus, for
/// animations and pictures, the slot from `17/02`. Slots count from 1, as
/// on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeScreen {
    /// Type 0, an animation slot (1..6).
    Animation(u8),
    /// Type 1, a picture slot (1..10).
    Image(u8),
    /// Type 2: uploaded banner text.
    BannerText,
    /// Type 3: the keyboard's own status page.
    KeyboardInfo,
    /// Type 4: an uploaded emote.
    Emote,
    /// Type 5: the audio meter Synapse pushes.
    AudioDisplay,
    /// Type 6: the CPU, GPU and clock page Synapse pushes.
    SystemInfo,
    /// Type 7: the screen stays dark.
    Off,
    /// A type Synapse does not know.
    Other(u8),
}

impl HomeScreen {
    /// The type byte of `17/0d` and `17/02`.
    pub fn code(self) -> u8 {
        match self {
            HomeScreen::Animation(_) => 0,
            HomeScreen::Image(_) => 1,
            HomeScreen::BannerText => 2,
            HomeScreen::KeyboardInfo => 3,
            HomeScreen::Emote => 4,
            HomeScreen::AudioDisplay => 5,
            HomeScreen::SystemInfo => 6,
            HomeScreen::Off => 7,
            HomeScreen::Other(c) => c,
        }
    }

    /// The screen of a type byte; animations and pictures with slot 0
    /// until `17/82` says which.
    fn from_code(code: u8) -> HomeScreen {
        match code {
            0 => HomeScreen::Animation(0),
            1 => HomeScreen::Image(0),
            2 => HomeScreen::BannerText,
            3 => HomeScreen::KeyboardInfo,
            4 => HomeScreen::Emote,
            5 => HomeScreen::AudioDisplay,
            6 => HomeScreen::SystemInfo,
            7 => HomeScreen::Off,
            c => HomeScreen::Other(c),
        }
    }

    /// Whether this build can switch the screen to it: the ones that need
    /// nothing from the host.
    pub fn settable(self) -> bool {
        match self {
            HomeScreen::Off | HomeScreen::KeyboardInfo => true,
            HomeScreen::Animation(n) => (1..=ANIMATION_SLOTS).contains(&n),
            HomeScreen::Image(n) => (1..=IMAGE_SLOTS).contains(&n),
            _ => false,
        }
    }
}

impl std::fmt::Display for HomeScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HomeScreen::Animation(n) => write!(f, "animation {n}"),
            HomeScreen::Image(n) => write!(f, "image {n}"),
            HomeScreen::BannerText => f.write_str("banner text"),
            HomeScreen::KeyboardInfo => f.write_str("keyboard info"),
            HomeScreen::Emote => f.write_str("emote"),
            HomeScreen::AudioDisplay => f.write_str("audio display"),
            HomeScreen::SystemInfo => f.write_str("system info"),
            HomeScreen::Off => f.write_str("off"),
            HomeScreen::Other(c) => write!(f, "type {c}"),
        }
    }
}

/// The time the screen waits before it goes back to the home screen, in
/// seconds (`17/04`). The wire has a code: 0 never, 1 5 s, 2 10 s, 3 15 s,
/// 4 20 s.
pub const HOME_TIMES: [u8; 5] = [0, 5, 10, 15, 20];

/// The enabled slots of `17/14` or `17/15`: bit `n - 1` for slot `n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slots {
    pub mask: u16,
    pub count: u8,
}

impl Slots {
    /// The slots in `list` (1-based) out of `count`; others are left out.
    pub fn of(list: &[u8], count: u8) -> Slots {
        Slots {
            mask: list
                .iter()
                .filter(|&&n| (1..=count).contains(&n))
                .fold(0, |m, &n| m | 1 << (n - 1)),
            count,
        }
    }

    pub fn contains(self, n: u8) -> bool {
        (1..=self.count).contains(&n) && self.mask & (1 << (n - 1)) != 0
    }

    /// The enabled slots, from 1.
    pub fn list(self) -> Vec<u8> {
        (1..=self.count).filter(|&n| self.contains(n)).collect()
    }

    fn from_bytes(b: &[u8]) -> Slots {
        Slots {
            mask: b
                .iter()
                .enumerate()
                .fold(0, |m, (i, &v)| if v != 0 { m | 1 << i } else { m }),
            count: b.len() as u8,
        }
    }

    fn bytes(self) -> Vec<u8> {
        (1..=self.count).map(|n| self.contains(n) as u8).collect()
    }
}

/// The screensaver (`17/16`): on or off, and which of its three items
/// (`item` 0..2 on the wire; what each one shows is not known).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screensaver {
    pub on: bool,
    pub item: u8,
}

/// The roller direction (`17/0c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Roller {
    Standard,
    Reverse,
    Other(u8),
}

impl Roller {
    pub fn code(self) -> u8 {
        match self {
            Roller::Standard => 0,
            Roller::Reverse => 1,
            Roller::Other(c) => c,
        }
    }

    fn from_code(c: u8) -> Roller {
        match c {
            0 => Roller::Standard,
            1 => Roller::Reverse,
            c => Roller::Other(c),
        }
    }

    pub fn name(self) -> String {
        match self {
            Roller::Standard => "standard".into(),
            Roller::Reverse => "reverse".into(),
            Roller::Other(c) => format!("direction {c}"),
        }
    }
}

/// The screen's language (`17/85`), by code.
pub fn language_name(code: u8) -> String {
    match code {
        0 => "English".into(),
        1 => "Simplified Chinese".into(),
        2 => "Japanese".into(),
        3 => "German".into(),
        4 => "Korean".into(),
        5 => "French".into(),
        255 => "none".into(),
        // Synapse writes the code inverted while it uploads a font.
        c if c > 127 => format!("updating ({c:#04x})"),
        c => format!("language {c}"),
    }
}

/// The command dial's modes, in the order of `17/01` and `17/81`.
pub const DIAL_MODES: [&str; 10] = [
    "volume",
    "track-selector",
    "oled-brightness",
    "keyboard-brightness",
    "switch-apps",
    "windows-zoom",
    "track-jogging",
    "vertical-scroll",
    "horizontal-scroll",
    "custom-1",
];

/// The dial's active mode (`17/80`): its id in [`DIAL_MODES`], its place
/// among the enabled ones and how many are enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialActive {
    pub mode: u8,
    pub order: u8,
    pub enabled: u8,
}

// ---- encodings (no capability check) --------------------------------------------

/// A one-byte read without arguments.
fn byte(s: &mut Session, cmd: Command) -> Result<u8> {
    Ok(s.query(cmd, &[], 1)?[0])
}

fn set_byte(s: &mut Session, cmd: Command, v: u8) -> Result<()> {
    s.command(cmd, &[v]).map(drop)
}

/// The home screen: `17/8d` for the type (its second byte, as Synapse
/// reads it), then `17/82 [type]` for an animation's or picture's slot.
pub(crate) fn home_8d(s: &mut Session) -> Result<HomeScreen> {
    let t = s.query(cmd::HOME_ITEM_GET, &[], 2)?[1];
    Ok(match HomeScreen::from_code(t) {
        HomeScreen::Animation(_) => HomeScreen::Animation(slot_82(s, t)?),
        HomeScreen::Image(_) => HomeScreen::Image(slot_82(s, t)?),
        h => h,
    })
}

fn slot_82(s: &mut Session, t: u8) -> Result<u8> {
    let d = s.query(cmd::HOME_PARAM_GET, &[t], 2)?;
    if d[0] != t {
        return Err(Error::Unexpected {
            cmd: cmd::HOME_PARAM_GET,
            data: d,
        });
    }
    Ok(d[1])
}

/// Switches the home screen as Synapse does: the slot first (`17/02
/// [type, slot, 0...]`), then the type (`17/0d [type, type]`).
pub(crate) fn set_home_0d(s: &mut Session, h: HomeScreen) -> Result<()> {
    if let HomeScreen::Animation(n) | HomeScreen::Image(n) = h {
        s.command(cmd::HOME_PARAM_SET, &[h.code(), n])?;
    }
    s.command(cmd::HOME_ITEM_SET, &[h.code(), h.code()])
        .map(drop)
}

fn slots(s: &mut Session, get: Command) -> Result<Slots> {
    let n = get.size as usize;
    Ok(Slots::from_bytes(&s.query(get, &[], n)?[..n]))
}

pub(crate) fn screensaver_96(s: &mut Session) -> Result<Screensaver> {
    let d = s.query(cmd::SCREENSAVER_GET, &[], 2)?;
    Ok(Screensaver {
        on: d[0] != 0,
        item: d[1],
    })
}

pub(crate) fn dial_modes_81(s: &mut Session) -> Result<Vec<bool>> {
    let d = s.query(cmd::DIAL_MODES_GET, &[PROFILE], 11)?;
    Ok(d[1..11].iter().map(|&v| v != 0).collect())
}

pub(crate) fn dial_active_80(s: &mut Session) -> Result<DialActive> {
    let d = s.query(cmd::DIAL_ACTIVE_GET, &[PROFILE], 4)?;
    Ok(DialActive {
        mode: d[1],
        order: d[2],
        enabled: d[3],
    })
}

// ---- the session API ------------------------------------------------------------

/// The settings, as the write-after-read rule tracks them.
const HOME: SettingKey = SettingKey::new(CapKind::Oled, 0);
const ANIMATIONS: SettingKey = SettingKey::new(CapKind::Oled, 1);
const IMAGES: SettingKey = SettingKey::new(CapKind::Oled, 2);
const BRIGHTNESS: SettingKey = SettingKey::new(CapKind::Oled, 3);
const HOME_TIME: SettingKey = SettingKey::new(CapKind::Oled, 4);
const DIM: SettingKey = SettingKey::new(CapKind::Oled, 5);
const LOW_BATTERY: SettingKey = SettingKey::new(CapKind::Oled, 6);
const SCREENSAVER: SettingKey = SettingKey::new(CapKind::Oled, 7);
const ROLLER: SettingKey = SettingKey::new(CapKind::Oled, 8);
const LANGUAGE: SettingKey = SettingKey::new(CapKind::Oled, 9);
const LOW_POWER: SettingKey = SettingKey::new(CapKind::Oled, 10);
const DIAL_MODES_KEY: SettingKey = SettingKey::new(CapKind::Oled, 11);
const DIAL_ACTIVE: SettingKey = SettingKey::new(CapKind::Oled, 12);

/// The longest dim time a write takes, in minutes. Synapse's code has
/// only the default (1 minute); the keyboard sleeps after 60 at most.
pub const DIM_MAX: u8 = 60;

fn need(s: &Session) -> Result<()> {
    s.need(CapKind::Oled).map(drop)
}

/// A one-byte setting: checked, read first on untested entries, written
/// and read back.
fn write_byte(s: &mut Session, key: SettingKey, set: Command, get: Command, v: u8) -> Result<()> {
    need(s)?;
    s.may_write(key)?;
    set_byte(s, set, v)?;
    s.kept(key, v, |s| byte(s, get))
}

fn read_byte(s: &mut Session, key: SettingKey, get: Command) -> Result<u8> {
    need(s)?;
    s.reading(key, |s| byte(s, get))
}

/// What the screen shows when idle.
pub fn home_screen(s: &mut Session) -> Result<HomeScreen> {
    need(s)?;
    s.reading(HOME, home_8d)
}

/// Switches the home screen to off, keyboard info, or a built-in
/// animation or picture slot. The other screens need content from the
/// host (see the module documentation).
pub fn set_home_screen(s: &mut Session, h: HomeScreen) -> Result<()> {
    need(s)?;
    if !h.settable() {
        return match h {
            HomeScreen::Animation(_) => {
                invalid(format!("animation slots are 1..{ANIMATION_SLOTS}"))
            }
            HomeScreen::Image(_) => invalid(format!("image slots are 1..{IMAGE_SLOTS}")),
            h => Err(Error::Unsupported(format!(
                "the {h} home screen needs content from the host, which rzproto does not send"
            ))),
        };
    }
    s.may_write(HOME)?;
    set_home_0d(s, h)?;
    s.kept(HOME, h, home_8d)
}

/// The animation slots the screen may show (`17/94`).
pub fn animations(s: &mut Session) -> Result<Slots> {
    need(s)?;
    s.reading(ANIMATIONS, |s| slots(s, cmd::ANIMATIONS_GET))
}

/// The picture slots the screen may show (`17/95`).
pub fn images(s: &mut Session) -> Result<Slots> {
    need(s)?;
    s.reading(IMAGES, |s| slots(s, cmd::IMAGES_GET))
}

fn set_slots(
    s: &mut Session,
    key: SettingKey,
    set: Command,
    get: Command,
    list: &[u8],
) -> Result<()> {
    need(s)?;
    let count = set.size;
    if let Some(n) = list.iter().find(|&&n| !(1..=count).contains(&n)) {
        return invalid(format!("slot {n}: slots are 1..{count}"));
    }
    let want = Slots::of(list, count);
    s.may_write(key)?;
    s.command(set, &want.bytes())?;
    s.kept(key, want, |s| slots(s, get))
}

/// Sets the animation slots the screen may show, 1..6. The others are
/// disabled.
pub fn set_animations(s: &mut Session, list: &[u8]) -> Result<()> {
    set_slots(
        s,
        ANIMATIONS,
        cmd::ANIMATIONS_SET,
        cmd::ANIMATIONS_GET,
        list,
    )
}

/// Sets the picture slots the screen may show, 1..10.
pub fn set_images(s: &mut Session, list: &[u8]) -> Result<()> {
    set_slots(s, IMAGES, cmd::IMAGES_SET, cmd::IMAGES_GET, list)
}

/// The screen brightness, 0..100 % (Synapse's default 75).
pub fn brightness(s: &mut Session) -> Result<u8> {
    read_byte(s, BRIGHTNESS, cmd::BRIGHTNESS_GET)
}

/// Sets the screen brightness. Synapse caps it at 100; its brightness
/// keys stop at 20.
pub fn set_brightness(s: &mut Session, percent: u8) -> Result<()> {
    if percent > 100 {
        return invalid("OLED brightness is 0..100 %");
    }
    write_byte(
        s,
        BRIGHTNESS,
        cmd::BRIGHTNESS_SET,
        cmd::BRIGHTNESS_GET,
        percent,
    )
}

/// Seconds before the screen goes back to the home screen, 0 for never;
/// `Err(code)` for a code Synapse does not know.
pub fn home_time(s: &mut Session) -> Result<std::result::Result<u8, u8>> {
    let code = read_byte(s, HOME_TIME, cmd::HOME_TIME_GET)?;
    Ok(HOME_TIMES.get(code as usize).copied().ok_or(code))
}

/// Sets the time back to the home screen: one of [`HOME_TIMES`].
pub fn set_home_time(s: &mut Session, seconds: u8) -> Result<()> {
    let Some(code) = HOME_TIMES.iter().position(|&t| t == seconds) else {
        return invalid("the time to the home screen is 0 (never), 5, 10, 15 or 20 s");
    };
    write_byte(
        s,
        HOME_TIME,
        cmd::HOME_TIME_SET,
        cmd::HOME_TIME_GET,
        code as u8,
    )
}

/// Minutes before the screen dims; 0: never.
pub fn dim(s: &mut Session) -> Result<u8> {
    read_byte(s, DIM, cmd::DIM_GET)
}

/// Sets the minutes before the screen dims, 0 (never) or 1..[`DIM_MAX`].
pub fn set_dim(s: &mut Session, minutes: u8) -> Result<()> {
    if minutes > DIM_MAX {
        return invalid(format!(
            "the OLED dims after 1..{DIM_MAX} minutes, or never"
        ));
    }
    write_byte(s, DIM, cmd::DIM_SET, cmd::DIM_GET, minutes)
}

/// The battery level at which the screen warns, in percent; 0: no
/// warning. Synapse's default is 20.
pub fn low_battery(s: &mut Session) -> Result<u8> {
    read_byte(s, LOW_BATTERY, cmd::LOW_BATTERY_GET)
}

/// Sets the battery warning level, 0 (off) or 1..100 %.
pub fn set_low_battery(s: &mut Session, percent: u8) -> Result<()> {
    if percent > 100 {
        return invalid("the OLED battery warning is 1..100 %, or off");
    }
    write_byte(
        s,
        LOW_BATTERY,
        cmd::LOW_BATTERY_SET,
        cmd::LOW_BATTERY_GET,
        percent,
    )
}

pub fn screensaver(s: &mut Session) -> Result<Screensaver> {
    need(s)?;
    s.reading(SCREENSAVER, screensaver_96)
}

/// Sets the screensaver, `item` 0..2, the way Synapse does: `17/16 [on,
/// item]`.
pub fn set_screensaver(s: &mut Session, v: Screensaver) -> Result<()> {
    need(s)?;
    if v.item > 2 {
        return invalid("the screensaver has items 1..3");
    }
    s.may_write(SCREENSAVER)?;
    s.command(cmd::SCREENSAVER_SET, &[v.on as u8, v.item])?;
    s.kept(SCREENSAVER, v, screensaver_96)
}

/// The roller direction. Synapse's app has the command but no setting
/// for it.
pub fn roller(s: &mut Session) -> Result<Roller> {
    read_byte(s, ROLLER, cmd::ROLLER_GET).map(Roller::from_code)
}

pub fn set_roller(s: &mut Session, r: Roller) -> Result<()> {
    if let Roller::Other(_) = r {
        return invalid("the roller direction is standard or reverse");
    }
    write_byte(s, ROLLER, cmd::ROLLER_SET, cmd::ROLLER_GET, r.code())
}

/// The screen language's code (see [`language_name`]). Read only: Synapse
/// uploads the language's font over MI_05 before it sets the code.
pub fn language(s: &mut Session) -> Result<u8> {
    read_byte(s, LANGUAGE, cmd::LANGUAGE_GET)
}

/// Whether the keyboard is in low-power mode (screen and lighting off).
pub fn low_power(s: &mut Session) -> Result<bool> {
    read_byte(s, LOW_POWER, cmd::LOW_POWER_GET).map(|v| v != 0)
}

/// Which command dial modes are enabled, in the order of [`DIAL_MODES`].
pub fn dial_modes(s: &mut Session) -> Result<Vec<bool>> {
    need(s)?;
    s.reading(DIAL_MODES_KEY, dial_modes_81)
}

/// The command dial's active mode.
pub fn dial_active(s: &mut Session) -> Result<DialActive> {
    need(s)?;
    s.reading(DIAL_ACTIVE, dial_active_80)
}

// ---- formatting -----------------------------------------------------------------

/// Slots as `1,3,5`, or `none`.
pub fn format_slots(v: Slots) -> String {
    let l = v.list();
    if l.is_empty() {
        return "none".into();
    }
    l.iter().map(u8::to_string).collect::<Vec<_>>().join(",")
}

pub fn format_home_time(v: std::result::Result<u8, u8>) -> String {
    match v {
        Ok(0) => "never".into(),
        Ok(t) => format!("{t} s"),
        Err(code) => format!("code {code}"),
    }
}

pub fn format_dim(minutes: u8) -> String {
    match minutes {
        0 => "never".into(),
        1 => "1 minute".into(),
        m => format!("{m} minutes"),
    }
}

pub fn format_low_battery(percent: u8) -> String {
    match percent {
        0 => "off".into(),
        p => format!("{p} %"),
    }
}

/// `on, item 2` or `off (item 2)`; items count from 1 here.
pub fn format_screensaver(v: Screensaver) -> String {
    let item = v.item as u16 + 1;
    if v.on {
        format!("on, item {item}")
    } else {
        format!("off (item {item})")
    }
}

pub fn format_dial_modes(modes: &[bool]) -> String {
    let on: Vec<&str> = DIAL_MODES
        .iter()
        .zip(modes)
        .filter(|(_, &on)| on)
        .map(|(n, _)| *n)
        .collect();
    if on.is_empty() {
        "none".into()
    } else {
        on.join(",")
    }
}

pub fn format_dial_active(v: DialActive) -> String {
    let name = DIAL_MODES
        .get(v.mode as usize)
        .map_or_else(|| format!("mode {}", v.mode), |n| n.to_string());
    format!("{name} ({} of {})", v.order, v.enabled)
}

pub fn dump(s: &mut Session, _cap: &Cap, out: &mut Readings) {
    out.read(s, "OLED home screen", |s| {
        home_screen(s).map(|h| h.to_string())
    });
    out.read(s, "OLED animations enabled", |s| {
        animations(s).map(format_slots)
    });
    out.read(s, "OLED images enabled", |s| images(s).map(format_slots));
    out.read(s, "OLED brightness", |s| {
        brightness(s).map(|b| format!("{b} %"))
    });
    out.read(s, "OLED home screen after", |s| {
        home_time(s).map(format_home_time)
    });
    out.read(s, "OLED dim after", |s| dim(s).map(format_dim));
    out.read(s, "OLED battery warning", |s| {
        low_battery(s).map(format_low_battery)
    });
    out.read(s, "OLED screensaver", |s| {
        screensaver(s).map(format_screensaver)
    });
    out.read(s, "OLED roller direction", |s| roller(s).map(Roller::name));
    out.read(s, "OLED language", |s| language(s).map(language_name));
    out.read(s, "low-power mode", |s| {
        low_power(s).map(|on| if on { "on" } else { "off" }.into())
    });
    out.read(s, "command dial modes", |s| {
        dial_modes(s).map(|m| format_dial_modes(&m))
    });
    out.read(s, "command dial mode", |s| {
        dial_active(s).map(format_dial_active)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_KBD};
    use crate::catalog::{by_pid, DeviceInfo, OledMask, Status};

    /// TEST_KBD with the OLED capability.
    fn kbd(status: Status) -> &'static DeviceInfo {
        let mut caps = TEST_KBD.caps.to_vec();
        caps.push(Cap::Oled {
            features: OledMask::NONE,
        });
        Box::leak(Box::new(DeviceInfo {
            caps: Box::leak(caps.into_boxed_slice()),
            status,
            lock: (status == Status::Verified).then_some("test-oled"),
            ..TEST_KBD
        }))
    }

    fn untested() -> &'static DeviceInfo {
        kbd(Status::FromSynapse)
    }

    #[test]
    fn the_catalog_entries_have_it() {
        for pid in [0x02b3, 0x02b4] {
            let d = by_pid(pid).unwrap();
            assert!(
                d.caps.iter().any(|c| c.kind() == CapKind::Oled),
                "{pid:04x}"
            );
        }
    }

    // 17/83 (size 1) -> [brightness], 17/03 [brightness].
    #[test]
    fn brightness_reads_then_writes() {
        let fake = testing::fake();
        fake.answer(0x17, 0x83, &[75]);
        let mut s = testing::session(untested(), &fake);
        assert!(matches!(set_brightness(&mut s, 40), Err(Error::NotRead(_))));
        assert!(fake.sent().is_empty());
        assert_eq!(brightness(&mut s).unwrap(), 75);
        assert!(matches!(
            set_brightness(&mut s, 101),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_brightness(&mut s, 40).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "17/83 [new] n=1 00",
                "17/03 [new] n=1 28",
                "17/83 [new] n=1 00",
            ]
        );
        // The frame: size 1, class 17, id 03, the value.
        let out = &fake.frames()[2].bytes;
        assert_eq!(out[3..10], [0, 0, 0, 1, 0x17, 0x03, 40]);
    }

    // 17/8d -> [type, type]; 17/82 [type] (size 7) -> [type,
    // slot...]; 17/02 [type, slot, 0...]; 17/0d [type, type].
    #[test]
    fn home_screen_slot_then_type() {
        let fake = testing::fake();
        fake.answer(0x17, 0x8d, &[0, 0]);
        fake.answer(0x17, 0x82, &[0, 2, 0, 0, 0, 0, 0]);
        let mut s = testing::session(untested(), &fake);
        assert_eq!(home_screen(&mut s).unwrap(), HomeScreen::Animation(2));
        assert_eq!(
            fake.sent_lines(),
            ["17/8d [new] n=2 0000", "17/82 [new] n=7 00000000000000"]
        );
        fake.clear_log();
        fake.remember_writes(true);
        set_home_screen(&mut s, HomeScreen::Image(10)).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "17/02 [new] n=7 010a0000000000",
                "17/0d [new] n=2 0101",
                "17/8d [new] n=2 0000",
                "17/82 [new] n=7 01000000000000",
            ]
        );
        // Off and keyboard info have no slot.
        fake.clear_log();
        set_home_screen(&mut s, HomeScreen::Off).unwrap();
        set_home_screen(&mut s, HomeScreen::KeyboardInfo).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "17/0d [new] n=2 0707",
                "17/8d [new] n=2 0000",
                "17/0d [new] n=2 0303",
                "17/8d [new] n=2 0000",
            ]
        );
        assert_eq!(home_screen(&mut s).unwrap(), HomeScreen::KeyboardInfo);
        // Screens that need the host, and slots out of range, are refused
        // before anything is sent.
        fake.clear_log();
        for h in [
            HomeScreen::SystemInfo,
            HomeScreen::BannerText,
            HomeScreen::AudioDisplay,
        ] {
            assert!(matches!(
                set_home_screen(&mut s, h),
                Err(Error::Unsupported(_))
            ));
        }
        for h in [
            HomeScreen::Animation(0),
            HomeScreen::Animation(7),
            HomeScreen::Image(11),
        ] {
            assert!(matches!(
                set_home_screen(&mut s, h),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn home_screen_read_back_must_match() {
        let fake = testing::fake();
        fake.answer(0x17, 0x8d, &[7, 7]);
        let mut s = testing::session(untested(), &fake);
        assert_eq!(home_screen(&mut s).unwrap(), HomeScreen::Off);
        // The keyboard keeps saying "off".
        assert!(matches!(
            set_home_screen(&mut s, HomeScreen::KeyboardInfo),
            Err(Error::NotKept(_))
        ));
        // A slot read for another type is not believed.
        fake.answer(0x17, 0x8d, &[1, 1]);
        fake.answer(0x17, 0x82, &[0, 3]);
        assert!(matches!(home_screen(&mut s), Err(Error::Unexpected { .. })));
    }

    // 17/14 (6) and 17/15 (10), one enable byte per slot.
    #[test]
    fn slot_lists() {
        let fake = testing::fake();
        fake.answer(0x17, 0x94, &[1, 1, 0, 1, 1, 1]);
        fake.answer(0x17, 0x95, &[1; 10]);
        let mut s = testing::session(untested(), &fake);
        assert_eq!(format_slots(animations(&mut s).unwrap()), "1,2,4,5,6");
        assert_eq!(images(&mut s).unwrap().list().len(), 10);
        fake.clear_log();
        fake.remember_writes(true);
        set_animations(&mut s, &[3, 1]).unwrap();
        set_images(&mut s, &[]).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "17/14 [new] n=6 010001000000",
                "17/94 [new] n=6 000000000000",
                "17/15 [new] n=10 00000000000000000000",
                "17/95 [new] n=10 00000000000000000000",
            ]
        );
        assert_eq!(format_slots(images(&mut s).unwrap()), "none");
        assert!(matches!(
            set_animations(&mut s, &[7]),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_images(&mut s, &[0]),
            Err(Error::InvalidArgument(_))
        ));
    }

    // 17/04 codes 0 never, 1..4 = 5..20 s; 17/06 minutes; 17/12
    // percent; 17/16 [mode, item]; 17/0c direction.
    #[test]
    fn timers_warning_screensaver_and_roller() {
        let fake = testing::fake();
        fake.answer(0x17, 0x84, &[1]);
        fake.answer(0x17, 0x86, &[1]);
        fake.answer(0x17, 0x92, &[20]);
        fake.answer(0x17, 0x96, &[0, 0]);
        fake.answer(0x17, 0x8c, &[0]);
        let mut s = testing::session(untested(), &fake);
        assert_eq!(format_home_time(home_time(&mut s).unwrap()), "5 s");
        assert_eq!(format_dim(dim(&mut s).unwrap()), "1 minute");
        assert_eq!(format_low_battery(low_battery(&mut s).unwrap()), "20 %");
        assert_eq!(
            format_screensaver(screensaver(&mut s).unwrap()),
            "off (item 1)"
        );
        assert_eq!(roller(&mut s).unwrap(), Roller::Standard);
        fake.clear_log();
        fake.remember_writes(true);
        set_home_time(&mut s, 20).unwrap();
        set_home_time(&mut s, 0).unwrap();
        set_dim(&mut s, 0).unwrap();
        set_low_battery(&mut s, 10).unwrap();
        set_screensaver(&mut s, Screensaver { on: true, item: 2 }).unwrap();
        set_roller(&mut s, Roller::Reverse).unwrap();
        let ids: Vec<String> = fake
            .sent_lines()
            .into_iter()
            .filter(|l| !l.starts_with("17/8") && !l.starts_with("17/9"))
            .collect();
        assert_eq!(
            ids,
            [
                "17/04 [new] n=1 04",
                "17/04 [new] n=1 00",
                "17/06 [new] n=1 00",
                "17/12 [new] n=1 0a",
                "17/16 [new] n=2 0102",
                "17/0c [new] n=1 01",
            ]
        );
        assert_eq!(format_home_time(home_time(&mut s).unwrap()), "never");
        assert_eq!(
            format_screensaver(screensaver(&mut s).unwrap()),
            "on, item 3"
        );
        fake.clear_log();
        for r in [
            set_home_time(&mut s, 7),
            set_dim(&mut s, DIM_MAX + 1),
            set_low_battery(&mut s, 101),
            set_screensaver(&mut s, Screensaver { on: true, item: 3 }),
            set_roller(&mut s, Roller::Other(2)),
        ] {
            assert!(matches!(r, Err(Error::InvalidArgument(_))), "{r:?}");
        }
        assert!(fake.sent().is_empty());
        fake.answer(0x17, 0x84, &[9]);
        assert_eq!(format_home_time(home_time(&mut s).unwrap()), "code 9");
    }

    #[test]
    fn read_only_values() {
        let fake = testing::fake();
        fake.answer(0x17, 0x85, &[3]);
        fake.answer(0x17, 0x93, &[1]);
        fake.answer(0x17, 0x81, &[1, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0]);
        fake.answer(0x17, 0x80, &[1, 2, 2, 3]);
        let mut s = testing::session(untested(), &fake);
        assert_eq!(language_name(language(&mut s).unwrap()), "German");
        assert!(low_power(&mut s).unwrap());
        assert_eq!(
            format_dial_modes(&dial_modes(&mut s).unwrap()),
            "volume,oled-brightness,vertical-scroll"
        );
        assert_eq!(
            format_dial_active(dial_active(&mut s).unwrap()),
            "oled-brightness (2 of 3)"
        );
        // The dial reads carry profile 1.
        assert_eq!(
            fake.sent_lines()[2..],
            [
                "17/81 [new] n=11 0100000000000000000000",
                "17/80 [new] n=4 01000000",
            ]
        );
        assert_eq!(language_name(!3), "updating (0xfc)");
        assert_eq!(language_name(255), "none");
    }

    #[test]
    fn entries_without_the_capability_send_nothing() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_KBD, &fake);
        assert!(matches!(brightness(&mut s), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_home_screen(&mut s, HomeScreen::Off),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn verified_entries_write_without_reading() {
        let fake = testing::fake();
        let mut s = testing::session(kbd(Status::Verified), &fake);
        set_brightness(&mut s, 50).unwrap();
        set_home_screen(&mut s, HomeScreen::Animation(1)).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "17/03 [new] n=1 32",
                "17/02 [new] n=7 00010000000000",
                "17/0d [new] n=2 0000",
            ]
        );
    }

    #[test]
    fn dump_reads_everything_and_writes_nothing() {
        let fake = testing::fake();
        fake.answer(0x17, 0x8d, &[3, 3]);
        fake.answer(0x17, 0x83, &[75]);
        fake.status(0x17, 0x8c, 5);
        let mut s = testing::session(untested(), &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        let cap = s.has(CapKind::Oled).unwrap();
        dump(&mut s, cap, &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| match &r.value {
                Ok(v) => format!("{}: {v}", r.name),
                Err(e) => format!("{}: {e}", r.name),
            })
            .collect();
        assert_eq!(lines.len(), 13);
        assert_eq!(lines[0], "OLED home screen: keyboard info");
        assert_eq!(lines[3], "OLED brightness: 75 %");
        assert_eq!(lines[8], "OLED roller direction: 17/8c: not supported");
        assert_eq!(lines[9], "OLED language: English");
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }
}
