//! The flyout, and what the sidebar shares with it.

use rzproto::{Category, Link};

use super::t;

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! flyout_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            wired: &'static str = "Wired", "Przewodowo";
            wireless: &'static str = "Wireless", "Bezprzewodowo";
            /// After the connection: "Wired · charging".
            charging: &'static str = "charging", "ładowanie";
            not_connected: &'static str = "Not connected", "Brak połączenia";
            reading: &'static str = "Reading the mouse...", "Odczytywanie myszy...";
            reading_keyboard: &'static str = "Reading the keyboard...", "Odczytywanie klawiatury...";
            /// In the status pill of the settings window.
            reading_short: &'static str = "Reading...", "Odczytywanie...";
            dpi_stage: &'static str = "DPI stage", "Poziom DPI";
            polling_rate_hz: &'static str = "Polling rate (Hz)", "Częstotliwość odpytywania (Hz)";
            open_settings: &'static str = "Open settings", "Otwórz ustawienia";
            game_mode_enable: &'static str = "Turn game mode on", "Włącz tryb gry";
            game_mode_disable: &'static str = "Turn game mode off", "Wyłącz tryb gry";
            /// The flyout's lowest brightness step.
            off: &'static str = "Off", "Wył.";
            game_mode_on: &'static str = "✓ Game mode on", "✓ Tryb gry włączony";
            game_mode_off: &'static str = "Game mode off", "Tryb gry wyłączony";
            /// Under the name of a connected device the flyout has no
            /// control for (a camera, a cooler).
            no_quick_settings: &'static str =
                "No quick settings for this device",
                "Brak szybkich ustawień dla tego urządzenia";
            /// The same under several names.
            no_quick_settings_many: &'static str =
                "No quick settings for these devices",
                "Brak szybkich ustawień dla tych urządzeń";
        }
    };
}

/// The connection as a device's card names it, in the flyout and in the
/// sidebar alike: "Wired" or "Wireless", and none for a laptop, which is
/// not plugged into itself, or while the link is not known.
pub fn link_name(category: Option<Category>, link: Option<Link>) -> Option<&'static str> {
    let text = t();
    match link? {
        _ if category == Some(Category::Laptop) => None,
        Link::Wired => Some(text.wired),
        _ => Some(text.wireless),
    }
}

/// What a device's card says under its name, in the flyout and in the
/// sidebar alike: "Not connected" while a device with a battery has not
/// said its charge (`charging` is `None` until it has), else its
/// connection ([`link_name`]) and whether it charges; nothing when there
/// is no connection to name.
pub fn connection_status(
    category: Option<Category>,
    link: Option<Link>,
    has_battery: bool,
    charging: Option<bool>,
) -> String {
    if has_battery && charging.is_none() {
        return t().not_connected.to_string();
    }
    match (link_name(category, link), charging) {
        (Some(name), Some(true)) => link_charging(name),
        (Some(name), _) => name.to_string(),
        (None, _) => String::new(),
    }
}

/// "Wired · charging".
pub fn link_charging(link: &str) -> String {
    format!("{link} · {}", t().charging)
}

/// Devices omitted from this flyout.
pub fn flyout_device_count(n: usize, more: bool) -> String {
    match super::lang() {
        super::Lang::En => format!(
            "{n}{} {}",
            if more { " more" } else { "" },
            if n == 1 { "device" } else { "devices" }
        ),
        super::Lang::Pl => {
            let noun = if n == 1 {
                "urządzenie"
            } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
                "urządzenia"
            } else {
                "urządzeń"
            };
            format!("{}{n} {noun}", if more { "Jeszcze " } else { "" })
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn remaining_devices_use_english_and_polish_plural_forms() {
        use crate::i18n::{self, Lang};
        let _lang = i18n::lock_lang();
        i18n::set(Lang::En);
        assert_eq!(super::flyout_device_count(1, true), "1 more device");
        assert_eq!(super::flyout_device_count(22, true), "22 more devices");
        i18n::set(Lang::Pl);
        for (n, noun) in [
            (0, "urządzeń"),
            (1, "urządzenie"),
            (2, "urządzenia"),
            (4, "urządzenia"),
            (5, "urządzeń"),
            (11, "urządzeń"),
            (12, "urządzeń"),
            (14, "urządzeń"),
            (21, "urządzeń"),
            (22, "urządzenia"),
            (24, "urządzenia"),
            (25, "urządzeń"),
            (112, "urządzeń"),
            (114, "urządzeń"),
            (122, "urządzenia"),
        ] {
            assert_eq!(
                super::flyout_device_count(n, true),
                format!("Jeszcze {n} {noun}")
            );
        }
    }
}
