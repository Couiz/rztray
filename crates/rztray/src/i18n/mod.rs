//! The text rztray shows, in English and Polish.
//!
//! Every text is a field of [`Strings`], defined once with both languages
//! side by side, so a missing translation does not compile. [`t`] picks the
//! table with one atomic load: no allocation, nothing in the background.
//! Each area of the app has a file of its own with its fields of the table
//! and its texts with numbers or names in them (functions); `all_strings!`
//! puts the areas' fields together into the one table. The language follows Windows' display language unless the user picked one
//! in the settings window. Plain logic, tested on any host.

#[macro_use]
mod tray;
#[macro_use]
mod flyout;
#[macro_use]
mod errors;
#[macro_use]
mod window;
#[macro_use]
mod performance;
#[macro_use]
mod sensor;
#[macro_use]
mod buttons;
#[macro_use]
mod power;
#[macro_use]
mod lighting;
#[macro_use]
mod gamemode;
#[macro_use]
mod keys;
#[macro_use]
mod kbd_power;
#[macro_use]
mod devices;
#[macro_use]
mod laptop;
#[macro_use]
mod scroll;
#[macro_use]
mod power_extras;
#[macro_use]
mod analog;
#[macro_use]
mod accessory;
#[macro_use]
mod controller;
#[macro_use]
mod camera;
#[macro_use]
mod audio;
#[macro_use]
mod argb;
#[macro_use]
mod aio;
#[macro_use]
mod capture_card;
#[macro_use]
mod update;
#[macro_use]
mod battery;
#[macro_use]
mod info;

pub use accessory::*;
pub use aio::*;
pub use analog::*;
pub use argb::*;
pub use audio::*;
pub use battery::*;
pub use buttons::*;
pub use camera::*;
pub use capture_card::*;
pub use controller::*;
// The window's messages about the app's own settings.
#[cfg(windows)]
pub use devices::*;
pub use flyout::*;
pub use gamemode::*;
pub use info::*;
pub use keys::*;
pub use laptop::*;
pub use lighting::*;
pub use performance::*;
pub use power::*;
pub use power_extras::*;
pub use sensor::*;
pub use update::*;
pub use window::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Pl,
}

/// What the user picked in the settings window, in the order of
/// [`Strings::language_modes`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    /// Follow Windows' display language.
    Auto,
    Fixed(Lang),
}

impl Choice {
    pub const ALL: [Choice; 3] = [
        Choice::Auto,
        Choice::Fixed(Lang::En),
        Choice::Fixed(Lang::Pl),
    ];

    /// How it is stored in the registry; `None` for automatic.
    pub fn code(self) -> Option<&'static str> {
        match self {
            Choice::Auto => None,
            Choice::Fixed(Lang::En) => Some("en"),
            Choice::Fixed(Lang::Pl) => Some("pl"),
        }
    }

    /// Anything unknown is automatic.
    pub fn from_code(code: Option<&str>) -> Choice {
        match code.map(str::trim) {
            Some(c) if c.eq_ignore_ascii_case("en") => Choice::Fixed(Lang::En),
            Some(c) if c.eq_ignore_ascii_case("pl") => Choice::Fixed(Lang::Pl),
            _ => Choice::Auto,
        }
    }

    /// The language to show for this choice, given the system's display
    /// language.
    pub fn resolve(self, system: Lang) -> Lang {
        match self {
            Choice::Fixed(l) => l,
            Choice::Auto => system,
        }
    }
}

impl Lang {
    /// The language for a Windows LANGID (from `GetUserDefaultUILanguage`):
    /// Polish for any Polish region, English for the rest.
    pub fn from_langid(langid: u16) -> Lang {
        const LANG_POLISH: u16 = 0x15;
        if langid & 0x3ff == LANG_POLISH {
            Lang::Pl
        } else {
            Lang::En
        }
    }
}

/// The language that is set: one for the program.
#[cfg(not(test))]
mod current {
    use std::sync::atomic::{AtomicU8, Ordering};

    static LANG: AtomicU8 = AtomicU8::new(0);

    pub fn set(code: u8) {
        LANG.store(code, Ordering::Relaxed);
    }

    pub fn get() -> u8 {
        LANG.load(Ordering::Relaxed)
    }
}

/// The language that is set, in tests: one for each thread. Tests run in
/// parallel, each on a thread of its own, and one that sets Polish must
/// not change the texts another reads or lays a page out with.
#[cfg(test)]
mod current {
    use std::cell::Cell;

    thread_local! {
        static LANG: Cell<u8> = const { Cell::new(0) };
    }

    pub fn set(code: u8) {
        LANG.with(|l| l.set(code));
    }

    pub fn get() -> u8 {
        LANG.with(Cell::get)
    }
}

pub fn set(lang: Lang) {
    current::set(lang as u8);
}

pub fn lang() -> Lang {
    match current::get() {
        1 => Lang::Pl,
        _ => Lang::En,
    }
}

/// The texts in the current language.
pub fn t() -> &'static Strings {
    match lang() {
        Lang::En => &EN,
        Lang::Pl => &PL,
    }
}

/// Defines [`Strings`], [`EN`] and [`PL`] from `name: Type = english, polish;`
/// entries, plus (for tests) a list of every plain text pair.
macro_rules! strings {
    ($($(#[$doc:meta])* $name:ident: $ty:ty = $en:expr, $pl:expr;)*) => {
        pub struct Strings {
            $($(#[$doc])* pub $name: $ty,)*
        }
        pub static EN: Strings = Strings { $($name: $en,)* };
        pub static PL: Strings = Strings { $($name: $pl,)* };

        /// Every text as (field, English, Polish), arrays flattened.
        #[cfg(test)]
        fn pairs() -> Vec<(&'static str, &'static str, &'static str)> {
            let mut v = Vec::new();
            $(
                let (en, pl): ($ty, $ty) = ($en, $pl);
                for (e, p) in Texts::texts(&en).into_iter().zip(Texts::texts(&pl)) {
                    v.push((stringify!($name), e, p));
                }
            )*
            v
        }
    };
}

#[cfg(test)]
trait Texts {
    fn texts(&self) -> Vec<&'static str>;
}

#[cfg(test)]
impl Texts for &'static str {
    fn texts(&self) -> Vec<&'static str> {
        vec![*self]
    }
}

#[cfg(test)]
impl<const N: usize> Texts for [&'static str; N] {
    fn texts(&self) -> Vec<&'static str> {
        self.to_vec()
    }
}

/// Hands the entries of every area listed in `[...]`, in order, to
/// [`strings!`]: each area's macro adds its entries and calls this again
/// with the areas left. A new area is a file declared with `#[macro_use]`
/// above and its macro added to the list below.
macro_rules! all_strings {
    ([] $($entries:tt)*) => {
        strings! { $($entries)* }
    };
    ([$area:ident $(, $rest:ident)*] $($entries:tt)*) => {
        $area! { all_strings [$($rest),*] $($entries)* }
    };
}

all_strings!([
    tray_strings,
    flyout_strings,
    errors_strings,
    window_strings,
    performance_strings,
    sensor_strings,
    buttons_strings,
    power_strings,
    lighting_strings,
    gamemode_strings,
    keys_strings,
    kbd_power_strings,
    devices_strings,
    laptop_strings,
    scroll_strings,
    power_extras_strings,
    analog_strings,
    accessory_strings,
    controller_strings,
    camera_strings,
    audio_strings,
    argb_strings,
    aio_strings,
    capture_card_strings,
    update_strings,
    battery_strings,
    info_strings
]);

/// For other modules' tests that switch the language.
#[cfg(test)]
pub(crate) use tests::lock_lang;

/// Localize a formatted decimal, preserving precision chosen by the caller.
pub fn decimal(number: &str) -> String {
    match lang() {
        Lang::Pl => number.replace('.', ","),
        Lang::En => number.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_decimals_have_no_point() {
        let _guard = crate::i18n::lock_lang();
        crate::i18n::set(Lang::Pl);
        for value in ["1.5", "0.3", "31.5"] {
            assert!(!decimal(value).contains('.'));
        }
        assert_eq!(decimal("1.5"), "1,5");
    }

    #[test]
    fn decimal_keeps_precision_in_both_languages() {
        let _guard = crate::i18n::lock_lang();
        crate::i18n::set(Lang::Pl);
        assert_eq!(crate::model::analog::mm_text(150), "1,5 mm");
        crate::i18n::set(Lang::En);
        assert_eq!(crate::model::analog::mm_text(150), "1.5 mm");
    }

    /// Puts English back when dropped, even when an assertion fails.
    pub(crate) struct LangGuard;

    impl Drop for LangGuard {
        fn drop(&mut self) {
            set(Lang::En);
        }
    }

    /// For a test that switches the language: English again when the
    /// guard goes. Nothing is locked: the language a test sets is its own
    /// thread's, and no other test reads it.
    pub(crate) fn lock_lang() -> LangGuard {
        LangGuard
    }

    #[test]
    fn a_test_sets_the_language_of_its_own_thread_only() {
        let _lang = lock_lang();
        set(Lang::Pl);
        assert_eq!(lang(), Lang::Pl);
        // Another test, on its thread, beside this one.
        let other = std::thread::spawn(lang).join().unwrap();
        assert_eq!(other, Lang::En);
        assert_eq!(lang(), Lang::Pl);
    }

    #[test]
    fn every_text_is_translated() {
        for (name, en, pl) in pairs() {
            assert!(!en.trim().is_empty(), "{name}: empty English");
            assert!(!pl.trim().is_empty(), "{name}: empty Polish");
            // A doubled space or a stray newline is a typo here.
            for s in [en, pl] {
                assert!(!s.contains("  ") && !s.contains('\n'), "{name}: {s:?}");
            }
        }
    }

    #[test]
    fn menu_texts_have_no_mnemonics() {
        // Menus read `&` as an underline marker; DrawText is told not to.
        let _lang = lock_lang();
        let s = [&EN, &PL];
        for s in s {
            let mut menu = vec![s.menu_settings, s.refresh, s.start_with_windows, s.exit];
            menu.extend(s.mouse_buttons);
            menu.extend(s.media);
            menu.extend(s.dpi_actions);
            menu.extend(s.led_modes);
            menu.extend(s.profile_actions);
            menu.extend(s.power_actions);
            for m in menu {
                assert!(!m.contains('&'), "{m}");
            }
            set(if std::ptr::eq(s, &EN) {
                Lang::En
            } else {
                Lang::Pl
            });
            assert!(!update_menu("1.2.3").contains('&'));
        }
    }

    #[test]
    fn english_keeps_rzctl_names() {
        let mouse: Vec<&str> = rzproto::MouseButton::ALL.iter().map(|(n, _)| *n).collect();
        assert_eq!(EN.mouse_buttons.to_vec(), mouse);
        let media: Vec<&str> = rzproto::keys::MEDIA.iter().map(|(n, _)| *n).collect();
        assert_eq!(EN.media.to_vec(), media);
        // The settings window picks these by index, in rzproto's order.
        for (i, (name, _)) in rzproto::LedMode::NAMES.iter().enumerate() {
            let en = EN.led_modes[i].to_lowercase();
            assert!(en.starts_with(name), "led_modes[{i}]: {en:?} vs {name:?}");
        }
        for (i, (name, _)) in rzproto::DynamicSensitivity::NAMES.iter().enumerate() {
            assert_eq!(
                EN.dynamic_modes[i].to_lowercase(),
                *name,
                "dynamic_modes[{i}]"
            );
        }
    }

    #[test]
    fn polish_is_polish() {
        // Names that stay the same in both languages.
        let same = [
            "DPI",
            "Sensor",
            "Hypershift",
            "English",
            "Polski",
            "Laptop",
            "Bluetooth",
            "Model",
        ];
        // Speeds and directions keep rzproto's names in English; the effect
        // names follow `rzproto::EFFECT_NAMES`.
        for (i, name) in rzproto::EFFECT_NAMES.iter().enumerate() {
            assert_eq!(EN.effects[i].to_lowercase(), *name, "effects[{i}]");
        }
        for (i, (name, _)) in rzproto::Speed::ALL.iter().enumerate() {
            assert_eq!(EN.speeds[i].to_lowercase(), *name, "speeds[{i}]");
        }
        let mut differ = 0;
        for (name, en, pl) in pairs() {
            if en != pl {
                differ += 1;
            } else {
                assert!(same.contains(&en), "{name}: {en:?} is not translated");
            }
        }
        assert!(differ > 100);
    }

    #[test]
    fn language_choice() {
        let polish = 0x0415;
        let polish_other_region = 0x0815;
        let english = 0x0409;
        let german = 0x0407;
        let resolve = |c: Choice, langid| c.resolve(Lang::from_langid(langid));
        assert_eq!(resolve(Choice::Auto, polish), Lang::Pl);
        assert_eq!(resolve(Choice::Auto, polish_other_region), Lang::Pl);
        assert_eq!(resolve(Choice::Auto, english), Lang::En);
        assert_eq!(resolve(Choice::Auto, german), Lang::En);
        assert_eq!(resolve(Choice::Fixed(Lang::En), polish), Lang::En);
        assert_eq!(resolve(Choice::Fixed(Lang::Pl), german), Lang::Pl);
        for c in Choice::ALL {
            assert_eq!(Choice::from_code(c.code()), c);
        }
        assert_eq!(Choice::from_code(Some("PL")), Choice::Fixed(Lang::Pl));
        assert_eq!(Choice::from_code(Some("de")), Choice::Auto);
        assert_eq!(Choice::from_code(None), Choice::Auto);
    }

    #[test]
    fn texts_follow_the_language() {
        let _lang = lock_lang();
        set(Lang::Pl);
        assert_eq!(t().refresh, "Odśwież");
        assert_eq!(stage(2), "Poziom 2");
        assert_eq!(mouse_button(rzproto::MouseButton::Back), "wstecz");
        assert_eq!(media(0x00cd), Some("odtwórz/wstrzymaj"));
        assert_eq!(
            enter_range(Quantity::Angle, -44, 44),
            "Wpisz kąt od -44 do 44."
        );
        assert_eq!(button_on_layer("Lewy", 0), "Lewy · warstwa podstawowa");
        set(Lang::En);
        assert_eq!(t().refresh, "Refresh");
        assert_eq!(stage(2), "Stage 2");
        assert_eq!(mouse_button(rzproto::MouseButton::Back), "back");
        assert_eq!(media(0x0001), None);
        assert_eq!(button_on_layer("Left", 1), "Left · Hypershift layer");
        assert_eq!(
            bad_keys("f25", "unknown key f25"),
            "Unknown key f25. Type keys like f13 or ctrl+shift+f13."
        );
    }
}
