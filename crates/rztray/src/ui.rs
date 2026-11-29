//! Small helpers for the windows: strings, and the language and icon
//! choices kept in rztray's stored settings.

use crate::devices::IconShows;
use crate::i18n::{self, Choice};
use crate::platform;

/// The application's name. Device names stay in the windows' content:
/// rztray serves more than one device.
pub const APP_NAME: &str = "rztray";

/// The window titles and message box captions: [`APP_NAME`], or in the
/// demo a title that says so. The hidden window is found by its class
/// ([`tray_class`]), never by this title, so a rename keeps a running
/// instance findable.
pub fn app_name() -> &'static str {
    #[cfg(feature = "demo")]
    if crate::demo::running() {
        return crate::demo::APP_NAME;
    }
    APP_NAME
}

/// The class of the hidden window, which a second start looks for: the
/// demo has its own, so it and a real rztray run side by side.
pub fn tray_class() -> &'static str {
    #[cfg(feature = "demo")]
    if crate::demo::running() {
        return "rztray.demo";
    }
    "rztray"
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// ---- rztray's own settings -------------------------------------------------------

/// The names of the language and the icon choice picked in the settings
/// window, in rztray's stored settings.
const LANGUAGE_VALUE: &str = "Language";
const ICON_VALUE: &str = "IconShows";

/// The language picked in the settings window, automatic when none was.
pub fn language_choice() -> Choice {
    Choice::from_code(platform::setting(LANGUAGE_VALUE).as_deref())
}

/// Shows rztray in the language `choice` stands for. Called once at start
/// and when the user picks another language.
pub fn apply_language(choice: Choice) {
    i18n::set(choice.resolve(platform::display_language()));
}

/// Remembers the language picked; automatic removes the value.
pub fn save_language(choice: Choice) -> Result<(), String> {
    platform::save_setting(LANGUAGE_VALUE, choice.code())
}

/// Whose battery the tray icon shows, as picked in the settings window;
/// automatic when nothing was picked.
pub fn icon_choice() -> IconShows {
    IconShows::from_code(platform::setting(ICON_VALUE).as_deref())
}

/// Remembers whose battery the icon shows; the default removes the value.
pub fn save_icon_choice(choice: IconShows) -> Result<(), String> {
    platform::save_setting(ICON_VALUE, choice.code().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_name_the_app_not_a_product() {
        assert_eq!(app_name(), "rztray");
        assert!(!app_name().contains("Razer"));
        // The single-instance check finds the running one by this class.
        assert_eq!(tray_class(), "rztray");
    }
}
