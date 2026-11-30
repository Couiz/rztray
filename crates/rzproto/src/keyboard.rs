//! Typed commands for the BlackWidow V3 Pro. Layouts come from Synapse's
//! product 602 app and openrazer (docs/protocol.md, section 3).

use crate::action::{Action, Layer};
use crate::cap::power::SleepSpec;
use crate::cap::{gamemode, identity, invalid, keys, light0f, power, profiles};
use crate::catalog::{Category, ChargeEnc, DeviceInfo, Rounding, Timing};
use crate::device::{verified_entry, Battery, DeviceMode, Firmware};
use crate::effect::Effect;
use crate::io::Transport;
use crate::proto::p25::P25;
use crate::session::Session;
use crate::{Device, Link, Result};

/// openrazer's transaction ids: `0x1f` on the cable, `0x9f` through the
/// dongle. Synapse also sets the high bit through the dongle, which can
/// carry a paired mouse too.
pub const KBD_TID_WIRED: u8 = 0x1f;
pub const KBD_TID_WIRELESS: u8 = 0x9f;

/// Power saving (sleep on battery), in minutes, as Synapse's slider offers it.
pub const KBD_SLEEP_MINUTES: std::ops::RangeInclusive<u16> = 15..=60;
/// Dimming the backlight on battery, in minutes, as Synapse offers it.
pub const KBD_DIM_MINUTES: std::ops::RangeInclusive<u16> = 1..=15;
/// openrazer clamps the threshold to `0x0c..=0x3f`. 5 % encodes as `0x0d`
/// and 24 % as `0x3d`; 25 % would be `0x40`, past the clamp.
pub const KBD_LOW_BATTERY_RANGE: std::ops::RangeInclusive<u8> = 5..=24;
/// Onboard profile slots; slot 1 always exists.
pub const KBD_PROFILES: std::ops::RangeInclusive<u8> = 1..=4;

/// One key of the keyboard: its name, the firmware's key id (the old Razer
/// key-position number) and the HID usage it sends by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub name: &'static str,
    pub id: u8,
    pub usage: u8,
}

const fn key(name: &'static str, id: u8, usage: u8) -> Key {
    Key { name, id, usage }
}

impl Key {
    /// Every key the firmware can remap, as Synapse maps them. The Win keys, Fn, the media keys
    /// and the roller are not remappable. `yen`, `non-us-hash`,
    /// `non-us-backslash`, `ro` and the Japanese/Korean keys exist only on
    /// those layouts.
    pub const ALL: [Key; 111] = [
        key("esc", 110, 0x29),
        key("f1", 112, 0x3a),
        key("f2", 113, 0x3b),
        key("f3", 114, 0x3c),
        key("f4", 115, 0x3d),
        key("f5", 116, 0x3e),
        key("f6", 117, 0x3f),
        key("f7", 118, 0x40),
        key("f8", 119, 0x41),
        key("f9", 120, 0x42),
        key("f10", 121, 0x43),
        key("f11", 122, 0x44),
        key("f12", 123, 0x45),
        key("printscreen", 124, 0x46),
        key("scrolllock", 125, 0x47),
        key("pause", 126, 0x48),
        key("grave", 1, 0x35),
        key("1", 2, 0x1e),
        key("2", 3, 0x1f),
        key("3", 4, 0x20),
        key("4", 5, 0x21),
        key("5", 6, 0x22),
        key("6", 7, 0x23),
        key("7", 8, 0x24),
        key("8", 9, 0x25),
        key("9", 10, 0x26),
        key("0", 11, 0x27),
        key("minus", 12, 0x2d),
        key("equal", 13, 0x2e),
        key("yen", 14, 0x89),
        key("backspace", 15, 0x2a),
        key("tab", 16, 0x2b),
        key("q", 17, 0x14),
        key("w", 18, 0x1a),
        key("e", 19, 0x08),
        key("r", 20, 0x15),
        key("t", 21, 0x17),
        key("y", 22, 0x1c),
        key("u", 23, 0x18),
        key("i", 24, 0x0c),
        key("o", 25, 0x12),
        key("p", 26, 0x13),
        key("lbracket", 27, 0x2f),
        key("rbracket", 28, 0x30),
        key("backslash", 29, 0x31),
        key("capslock", 30, 0x39),
        key("a", 31, 0x04),
        key("s", 32, 0x16),
        key("d", 33, 0x07),
        key("f", 34, 0x09),
        key("g", 35, 0x0a),
        key("h", 36, 0x0b),
        key("j", 37, 0x0d),
        key("k", 38, 0x0e),
        key("l", 39, 0x0f),
        key("semicolon", 40, 0x33),
        key("quote", 41, 0x34),
        key("non-us-hash", 42, 0x32),
        key("enter", 43, 0x28),
        key("lshift", 44, 0xe1),
        key("non-us-backslash", 45, 0x64),
        key("z", 46, 0x1d),
        key("x", 47, 0x1b),
        key("c", 48, 0x06),
        key("v", 49, 0x19),
        key("b", 50, 0x05),
        key("n", 51, 0x11),
        key("m", 52, 0x10),
        key("comma", 53, 0x36),
        key("period", 54, 0x37),
        key("slash", 55, 0x38),
        key("ro", 56, 0x87),
        key("rshift", 57, 0xe5),
        key("lctrl", 58, 0xe0),
        key("lalt", 60, 0xe2),
        key("space", 61, 0x2c),
        key("ralt", 62, 0xe6),
        key("rctrl", 64, 0xe4),
        key("menu", 129, 0x65),
        key("insert", 75, 0x49),
        key("delete", 76, 0x4c),
        key("left", 79, 0x50),
        key("home", 80, 0x4a),
        key("end", 81, 0x4d),
        key("up", 83, 0x52),
        key("down", 84, 0x51),
        key("pageup", 85, 0x4b),
        key("pagedown", 86, 0x4e),
        key("right", 89, 0x4f),
        key("numlock", 90, 0x53),
        key("kp-7", 91, 0x5f),
        key("kp-4", 92, 0x5c),
        key("kp-1", 93, 0x59),
        key("kp-divide", 95, 0x54),
        key("kp-8", 96, 0x60),
        key("kp-5", 97, 0x5d),
        key("kp-2", 98, 0x5a),
        key("kp-0", 99, 0x62),
        key("kp-multiply", 100, 0x55),
        key("kp-9", 101, 0x61),
        key("kp-6", 102, 0x5e),
        key("kp-3", 103, 0x5b),
        key("kp-period", 104, 0x63),
        key("kp-minus", 105, 0x56),
        key("kp-plus", 106, 0x57),
        key("kp-enter", 108, 0x58),
        key("muhenkan", 150, 0x8b),
        key("katakana-hiragana", 151, 0x88),
        key("hanja", 152, 0x91),
        key("hangul", 153, 0x90),
        key("henkan", 154, 0x8a),
    ];

    pub fn from_name(name: &str) -> Option<Key> {
        let name = name.to_ascii_lowercase();
        Key::ALL.iter().copied().find(|k| k.name == name)
    }

    pub fn from_id(id: u8) -> Option<Key> {
        Key::ALL.iter().copied().find(|k| k.id == id)
    }

    /// What the key does out of the box: its own usage, as a key action.
    pub fn default_action(self) -> Action {
        Action::Key {
            modifiers: 0,
            usage: self.usage,
        }
    }
}

/// Physical layout, from `00/86`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KbdLayout {
    /// US (ANSI): no `non-us-hash` or `non-us-backslash` keys.
    Ansi,
    /// European (ISO): the extra key next to the left Shift and a tall Enter.
    Iso,
    Japanese,
    Korean,
}

impl KbdLayout {
    /// Synapse's enum, `0x80 |` the same for Mac. ANSI: 1 US, 2 Greek,
    /// 5 Russian, 8 Traditional Chinese, 11 Thai, 19 Hebrew, 21 Ukrainian
    /// (and 0, not a keyboard). 9 Korean is ANSI-shaped with two more keys,
    /// 12 Japanese has its own. Everything else is ISO: 3 German, 4 French,
    /// 6 UK, 7 Nordic, 10 Turkish, 13 Portuguese (BR), 14 Spanish (LA),
    /// 15 Swiss, 16 Spanish, 17 Italian, 18 Portuguese.
    pub(crate) fn from_code(code: u8) -> KbdLayout {
        match code & 0x7f {
            0 | 1 | 2 | 5 | 8 | 11 | 19 | 21 => KbdLayout::Ansi,
            9 => KbdLayout::Korean,
            12 => KbdLayout::Japanese,
            _ => KbdLayout::Iso,
        }
    }

    /// Whether the key exists on this layout.
    pub fn has(self, key: Key) -> bool {
        match key.name {
            // ISO and Japanese boards have no key above Enter, but one
            // left of it and one right of the left Shift.
            "backslash" => matches!(self, KbdLayout::Ansi | KbdLayout::Korean),
            "non-us-hash" | "non-us-backslash" => {
                matches!(self, KbdLayout::Iso | KbdLayout::Japanese)
            }
            "yen" | "ro" | "muhenkan" | "henkan" | "katakana-hiragana" => {
                self == KbdLayout::Japanese
            }
            "hanja" | "hangul" => self == KbdLayout::Korean,
            _ => true,
        }
    }
}

/// The BlackWidow V3 Pro. Shares the report format and the identity, power
/// and battery commands with the mouse; every command is encoded by the
/// capability modules ([`crate::cap`]).
///
/// Like [`Device`], it talks to whatever its transport reaches as the
/// verified entry, outside the write-after-read rule, and is public for
/// the frame tests only: rztray and rzctl open the connected product's
/// entry with [`crate::Session::open`].
pub struct Keyboard<T: Transport> {
    dev: Device<T>,
}

impl<T: Transport + 'static> Keyboard<T> {
    pub fn new(transport: T) -> Self {
        let link = transport.link();
        let tid = match link {
            Link::Wired => KBD_TID_WIRED,
            Link::Dongle | Link::Bluetooth => KBD_TID_WIRELESS,
        };
        let p25 = P25::fixed(tid, Timing::for_link(link));
        Self::with_p25(transport, p25)
    }

    /// A keyboard on a 90-byte report channel from the catalog.
    pub(crate) fn with_p25(transport: T, p25: P25) -> Self {
        let info = verified_entry(Category::Keyboard, transport.link());
        Self::with_entry(transport, info, p25)
    }

    /// A keyboard of a verified catalog entry.
    pub(crate) fn with_entry(transport: T, info: &'static DeviceInfo, p25: P25) -> Self {
        Keyboard {
            dev: Device::with_entry(transport, info, p25),
        }
    }
}

impl<T: Transport> Keyboard<T> {
    pub fn link(&self) -> Link {
        self.dev.link()
    }

    /// The underlying device, for raw commands (public for the frame
    /// tests, see [`Keyboard`]).
    pub fn device(&mut self) -> &mut Device<T> {
        &mut self.dev
    }

    fn s(&mut self) -> &mut Session {
        self.dev.session()
    }

    // ---- identity ------------------------------------------------------------

    pub fn firmware(&mut self) -> Result<Firmware> {
        self.dev.firmware()
    }

    pub fn serial(&mut self) -> Result<String> {
        self.dev.serial()
    }

    /// The physical layout (`00/86` byte 0).
    pub fn layout(&mut self) -> Result<KbdLayout> {
        Ok(KbdLayout::from_code(identity::layout_86(self.s())?))
    }

    // ---- power ---------------------------------------------------------------

    /// Synapse's device mode: it sets driver mode while it runs and normal
    /// mode when it quits. In driver mode the keyboard waits for a program
    /// to draw its lighting and handle Fn keys; rztray never sets it.
    pub fn device_mode(&mut self) -> Result<DeviceMode> {
        self.dev.device_mode()
    }

    pub fn set_device_mode(&mut self, mode: DeviceMode) -> Result<()> {
        self.dev.set_device_mode(mode)
    }

    /// 1 charging, 4 fast charging; 5 full and 6 at the charge limit are
    /// not. A failed status read only loses the charging mark.
    pub fn battery(&mut self) -> Result<Battery> {
        power::battery_80(self.s(), ChargeEnc::Enum)
    }

    /// Minutes without a key press before the keyboard sleeps on battery;
    /// `None` when auto sleep is off.
    pub fn sleep_minutes(&mut self) -> Result<Option<u16>> {
        power::sleep_83(self.s(), SleepSpec::KEYBOARD)
    }

    /// Sets the sleep time, or turns auto sleep off with `None`. Like
    /// Synapse: auto sleep first, then the time.
    pub fn set_sleep_minutes(&mut self, minutes: Option<u16>) -> Result<()> {
        if let Some(m) = minutes {
            if !KBD_SLEEP_MINUTES.contains(&m) {
                return invalid(format!(
                    "sleep must be {}..={} minutes",
                    KBD_SLEEP_MINUTES.start(),
                    KBD_SLEEP_MINUTES.end()
                ));
            }
        }
        power::set_sleep_03(self.s(), SleepSpec::KEYBOARD, minutes)
    }

    /// Minutes without a key press before the backlight dims to 20 % on
    /// battery; `None` when dimming is off.
    pub fn dim_minutes(&mut self) -> Result<Option<u16>> {
        power::dim_8b(self.s())
    }

    pub fn set_dim_minutes(&mut self, minutes: Option<u16>) -> Result<()> {
        if let Some(m) = minutes {
            if !KBD_DIM_MINUTES.contains(&m) {
                return invalid(format!(
                    "dimming must be {}..={} minutes",
                    KBD_DIM_MINUTES.start(),
                    KBD_DIM_MINUTES.end()
                ));
            }
        }
        // The level it dims to: 0x14 = 20 %.
        power::set_dim_0b(self.s(), minutes, *KBD_DIM_MINUTES.start(), 0x14)
    }

    /// Battery percentage at which the keyboard enters low-power mode.
    pub fn low_battery_threshold(&mut self) -> Result<u8> {
        power::low_battery_81(self.s())
    }

    pub fn set_low_battery_threshold(&mut self, percent: u8) -> Result<()> {
        if !KBD_LOW_BATTERY_RANGE.contains(&percent) {
            return invalid(format!(
                "low-battery threshold must be {}..={} %",
                KBD_LOW_BATTERY_RANGE.start(),
                KBD_LOW_BATTERY_RANGE.end()
            ));
        }
        power::set_low_battery_01(self.s(), Rounding::HalfUp, percent)
    }

    // ---- lighting ------------------------------------------------------------

    /// Backlight brightness, 0..=100 %.
    pub fn brightness(&mut self) -> Result<u8> {
        light0f::brightness_84(self.s(), REGION)
    }

    /// Synapse rounds down (`floor(pct * 255 / 100)`).
    pub fn set_brightness(&mut self, percent: u8) -> Result<()> {
        light0f::set_brightness_04(self.s(), REGION, percent)
    }

    pub fn effect(&mut self) -> Result<Effect> {
        light0f::effect_82(self.s(), REGION)
    }

    pub fn set_effect(&mut self, effect: &Effect) -> Result<()> {
        light0f::set_effect_02(self.s(), REGION, effect)
    }

    // ---- game mode -----------------------------------------------------------

    /// Game mode, which is the game-mode LED's state (`03/00`, LED 8): all
    /// Synapse sends for it on this keyboard, and what openrazer calls game
    /// mode. Synapse's Alt+Tab and Alt+F4 locks are its own software.
    pub fn game_mode(&mut self) -> Result<bool> {
        gamemode::led_80(self.s(), gamemode::GAME_MODE_LED)
    }

    pub fn set_game_mode(&mut self, on: bool) -> Result<()> {
        gamemode::set_led_00(self.s(), gamemode::GAME_MODE_LED, on)
    }

    /// The macro-recording LED.
    pub fn macro_led(&mut self) -> Result<bool> {
        gamemode::led_80(self.s(), gamemode::MACRO_LED)
    }

    // ---- profiles ------------------------------------------------------------

    /// The onboard profile in use (1..=4), switched with the profile key.
    pub fn active_profile(&mut self) -> Result<u8> {
        profiles::active_84(self.s())
    }

    pub fn set_active_profile(&mut self, id: u8) -> Result<()> {
        profiles::set_active_04(self.s(), *KBD_PROFILES.end(), id)
    }

    /// The profile slots that hold a profile.
    pub fn profiles(&mut self) -> Result<Vec<u8>> {
        profiles::list_81(self.s())
    }

    // ---- keys ----------------------------------------------------------------

    /// What `key` does on `layer` in onboard profile `profile`.
    pub fn key(&mut self, profile: u8, key: Key, layer: Layer) -> Result<Action> {
        keys::key_8d(self.s(), profile, key.id, layer)
    }

    pub fn set_key(&mut self, profile: u8, key: Key, layer: Layer, action: &Action) -> Result<()> {
        if !KBD_PROFILES.contains(&profile) {
            return invalid("profile must be 1..=4");
        }
        keys::set_key_0d(self.s(), profile, key.id, layer, action)
    }
}

/// The LED region the effect and brightness commands address.
const REGION: u8 = 0x00;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{PowerAction, ProfileAction};
    use crate::cap::from_percent;
    use crate::effect::{Direction, Rgb, Speed};
    use crate::io::fake::FakeDevice;

    fn fake(link: Link, answers: &[((u8, u8), &[u8])]) -> FakeDevice {
        let f = FakeDevice::default();
        f.set_link(link);
        for ((class, id), data) in answers {
            f.answer(*class, *id, data);
        }
        f
    }

    #[test]
    fn transaction_id_follows_the_link() {
        let f = fake(Link::Wireless, &[]);
        let mut k = Keyboard::new(f.clone());
        k.set_game_mode(true).unwrap();
        assert_eq!(f.sent()[0].transaction_id, 0x9f);
        let f = fake(Link::Wired, &[]);
        let mut k = Keyboard::new(f.clone());
        k.set_game_mode(true).unwrap();
        assert_eq!(f.sent()[0].transaction_id, 0x1f);
    }

    #[test]
    fn decodes_readouts() {
        let mut k = Keyboard::new(fake(
            Link::Wireless,
            &[
                ((0x07, 0x80), &[0, 0xff]),
                ((0x07, 0x84), &[0, 5]),
                ((0x07, 0x88), &[0, 1]),
                ((0x07, 0x83), &[0x03, 0x84]),
                ((0x07, 0x8b), &[0, 1, 0x00, 0x3c, 0x14]),
                ((0x0f, 0x84), &[1, 0, 0x4d]),
                ((0x0f, 0x82), &[1, 0, 3, 0, 0, 0]),
                ((0x03, 0x80), &[0, 8, 1]),
                ((0x05, 0x84), &[2]),
                ((0x05, 0x81), &[2, 1, 2]),
                ((0x02, 0x8d), &[1, 34, 0, 2, 2, 0, 0x09]),
                ((0x00, 0x86), &[6, 0, 0]),
            ],
        ));
        assert_eq!(
            k.battery().unwrap(),
            Battery {
                percent: 100,
                charging: false
            }
        );
        assert_eq!(k.sleep_minutes().unwrap(), Some(15));
        assert_eq!(k.dim_minutes().unwrap(), Some(1));
        assert_eq!(k.brightness().unwrap(), 30);
        assert_eq!(k.effect().unwrap(), Effect::Spectrum);
        assert!(k.game_mode().unwrap());
        assert_eq!(k.active_profile().unwrap(), 2);
        assert_eq!(k.profiles().unwrap(), vec![1, 2]);
        let f = Key::from_name("f").unwrap();
        assert_eq!(k.key(1, f, Layer::Normal).unwrap(), f.default_action());
        assert_eq!(k.layout().unwrap(), KbdLayout::Iso);
    }

    #[test]
    fn encodes_writes_like_synapse() {
        let f = fake(Link::Wired, &[]);
        let mut k = Keyboard::new(f.clone());
        k.set_brightness(30).unwrap();
        k.set_effect(&Effect::Static(Rgb(0xff, 0, 0))).unwrap();
        k.set_effect(&Effect::Wave {
            direction: Direction::Left,
            speed: Speed::Medium,
        })
        .unwrap();
        k.set_game_mode(false).unwrap();
        k.set_sleep_minutes(Some(15)).unwrap();
        k.set_sleep_minutes(None).unwrap();
        k.set_dim_minutes(Some(2)).unwrap();
        k.set_low_battery_threshold(10).unwrap();
        let esc = Key::from_name("esc").unwrap();
        k.set_key(
            1,
            esc,
            Layer::Hypershift,
            &Action::Power(PowerAction::Sleep),
        )
        .unwrap();
        k.set_key(
            2,
            esc,
            Layer::Normal,
            &Action::Profile(ProfileAction::CycleUp),
        )
        .unwrap();
        assert_eq!(
            f.sent_lines(),
            [
                "0f/04 [new] n=3 01004c",
                "0f/02 [new] n=9 010001000001ff0000",
                "0f/02 [new] n=6 010004022800",
                "03/00 [new] n=3 000800",
                "07/08 [new] n=2 0001",
                "07/03 [new] n=2 0384",
                "07/08 [new] n=2 0000",
                "07/0b [new] n=5 0001007814",
                "07/01 [new] n=1 1a",
                "02/0d [new] n=10 016e0109018200000000",
                "02/0d [new] n=10 026e0007010400000000",
            ]
        );
    }

    #[test]
    fn rejects_out_of_range() {
        let f = fake(Link::Wired, &[]);
        let mut k = Keyboard::new(f.clone());
        assert!(k.set_brightness(101).is_err());
        assert!(k.set_sleep_minutes(Some(5)).is_err());
        assert!(k.set_dim_minutes(Some(16)).is_err());
        assert!(k.set_low_battery_threshold(50).is_err());
        let a = Key::from_name("a").unwrap();
        assert!(k.set_key(5, a, Layer::Normal, &Action::Disabled).is_err());
        assert!(k
            .set_key(
                1,
                a,
                Layer::Normal,
                &Action::Dpi(crate::action::DpiAction::Up)
            )
            .is_err());
        assert!(f.sent().is_empty());
    }

    #[test]
    fn key_table_is_consistent() {
        let mut ids: Vec<u8> = Key::ALL.iter().map(|k| k.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), Key::ALL.len());
        for k in Key::ALL {
            assert_eq!(Key::from_name(k.name), Some(k));
        }
        assert!(!KbdLayout::Ansi.has(Key::from_name("non-us-backslash").unwrap()));
        assert!(!KbdLayout::Iso.has(Key::from_name("backslash").unwrap()));
        assert!(KbdLayout::Iso.has(Key::from_name("non-us-backslash").unwrap()));
    }

    #[test]
    fn layout_codes() {
        for code in [0, 1, 2, 5, 8, 11, 19, 21] {
            assert_eq!(KbdLayout::from_code(code), KbdLayout::Ansi, "{code}");
            assert_eq!(KbdLayout::from_code(0x80 | code), KbdLayout::Ansi, "{code}");
        }
        for code in [3, 4, 6, 7, 10, 13, 14, 15, 16, 17, 18] {
            assert_eq!(KbdLayout::from_code(code), KbdLayout::Iso, "{code}");
            assert_eq!(KbdLayout::from_code(0x80 | code), KbdLayout::Iso, "{code}");
        }
        assert_eq!(KbdLayout::from_code(9), KbdLayout::Korean);
        assert_eq!(KbdLayout::from_code(0x89), KbdLayout::Korean);
        assert_eq!(KbdLayout::from_code(12), KbdLayout::Japanese);
        assert_eq!(KbdLayout::from_code(0x8c), KbdLayout::Japanese);
    }

    #[test]
    fn low_battery_range_stays_in_the_firmware_clamp() {
        for p in [*KBD_LOW_BATTERY_RANGE.start(), *KBD_LOW_BATTERY_RANGE.end()] {
            let b = from_percent(p);
            assert!((0x0c..=0x3f).contains(&b), "{p} % -> {b:#x}");
        }
    }

    #[test]
    fn battery_survives_a_failed_charging_read() {
        // A keyboard that does not support the charging read.
        let f = fake(Link::Wireless, &[((0x07, 0x80), &[0, 0x80])]);
        f.status(0x07, 0x84, 5);
        let mut k = Keyboard::new(f);
        assert_eq!(
            k.battery().unwrap(),
            Battery {
                percent: 50,
                charging: false
            }
        );
    }
}
