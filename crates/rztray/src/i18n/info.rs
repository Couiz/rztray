//! What a device only reports (the Information cards), the note on a
//! setting no unit of the model has confirmed, the names a device's own
//! page goes by and the rows of what the device is.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! info_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// Explains why the reported values have no controls.
            readonly_note: &'static str = "Read-only: rztray does not change these values.", "Tylko do odczytu: rztray nie zmienia tych wartości.";
            /// The card of what the device reports and the window cannot set.
            information: &'static str = "Information", "Informacje";
            /// Beside a setting whose command no unit of this model has
            /// confirmed yet.
            untested_badge: &'static str = "Not checked on this model", "Niesprawdzone na tym modelu";
            /// The Accessory page by what it holds: a dock, fans, chair
            /// haptics, ARGB ports, a liquid cooler.
            accessory_pages: [&'static str; 5] =
                ["Dock", "Fans", "Haptics", "ARGB ports", "Cooling"],
                ["Stacja dokująca", "Wentylatory", "Haptyka", "Porty ARGB", "Chłodzenie"];
            /// Power & device of a device with no power settings and no
            /// battery.
            device_page: &'static str = "Device", "Urządzenie";
            /// Over what the device is, on that page.
            about_device: &'static str = "About this device", "O urządzeniu";
            id_model: &'static str = "Model", "Model";
            id_link: &'static str = "Connection", "Połączenie";
            id_firmware: &'static str = "Firmware", "Oprogramowanie";
            id_dongle_firmware: &'static str = "Dongle firmware", "Oprogramowanie odbiornika";
            id_serial: &'static str = "Serial number", "Numer seryjny";
            id_usb: &'static str = "USB ID", "Identyfikator USB";
            info_fan_speed: &'static str = "Fan speed", "Prędkość wentylatorów";
            info_scroll_acceleration: &'static str =
                "Scroll acceleration level", "Poziom przyspieszenia przewijania";
            info_smart_reel: &'static str = "Smart reel level", "Poziom inteligentnego kółka";
            info_liquid: &'static str = "Liquid temperature", "Temperatura cieczy";
            info_pump_speed: &'static str = "Pump speed", "Prędkość pompy";
            /// The head of the fans' table and its one description.
            fans_table: &'static str = "Fan modes", "Tryby wentylatorów";
            /// The head of the ARGB ports' table and its one description.
            argb_table: &'static str = "Strips on the ports", "Taśmy na portach";
            argb_table_desc: &'static str =
                "How many LEDs each port's strip has, and its colour. Each port's other effects are on the Lighting page.",
                "Ile diod ma taśma na każdym porcie i jej kolor. Pozostałe efekty każdego portu są na stronie Podświetlenie.";
        }
    };
}

/// When the page's values were read: "Read 14:05".
pub fn read_at(clock: &str) -> String {
    match lang() {
        Lang::En => format!("Read {clock}"),
        Lang::Pl => format!("Odczytano {clock}"),
    }
}

/// When the speeds beside the fans were measured.
pub fn measured_at(clock: &str) -> String {
    match lang() {
        Lang::En => format!("Speeds measured at {clock}"),
        Lang::Pl => format!("Prędkości zmierzone o {clock}"),
    }
}

/// Under an ARGB port's name: its effect and the LEDs the controller
/// detects on it.
pub fn argb_port_line(effect: Option<&str>, detected: Option<u16>) -> String {
    let found = detected.map(|n| match lang() {
        Lang::En => format!("{n} detected"),
        Lang::Pl => format!("wykryto {n}"),
    });
    [effect.map(str::to_string), found]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A liquid temperature in tenths of a degree.
pub fn liquid_temperature(tenths: u16) -> String {
    format!(
        "{} °C",
        super::decimal(&format!("{}.{}", tenths / 10, tenths % 10))
    )
}

/// A dial mode's name.
pub fn dial_mode(mode: u8) -> String {
    dial_mode_name(mode, super::t())
}

fn dial_mode_name(mode: u8, t: &super::Strings) -> String {
    t.dial_modes
        .get(mode as usize)
        .map_or_else(|| mode.to_string(), |n| n.to_string())
}

/// A simulated device read failure for offscreen examples.
#[cfg(feature = "demo")]
pub fn demo_read_error() -> &'static str {
    match lang() {
        Lang::En => "Could not read the device settings. The device did not answer. Check its connection and try again.",
        Lang::Pl => "Nie można odczytać ustawień urządzenia. Urządzenie nie odpowiedziało. Sprawdź połączenie i spróbuj ponownie.",
    }
}

/// Both arguments are seconds on the local clock.
pub fn read_time(at: i64, now: i64) -> String {
    if at.div_euclid(86_400) == now.div_euclid(86_400) {
        super::clock_text(at)
    } else {
        super::day_time_text(at)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{set, tests::lock_lang, EN, PL};
    use super::*;

    #[test]
    fn says_when_and_what_was_read() {
        let _lang = lock_lang();
        assert_eq!(read_at("14:05"), "Read 14:05");
        assert_eq!(measured_at("14:05"), "Speeds measured at 14:05");
        assert_eq!(liquid_temperature(315), "31.5 °C");
        assert_eq!(liquid_temperature(40), "4.0 °C");
        assert_eq!(
            argb_port_line(Some("Spectrum"), Some(24)),
            "Spectrum · 24 detected"
        );
        assert_eq!(argb_port_line(Some("Spectrum"), None), "Spectrum");
        assert_eq!(argb_port_line(None, Some(8)), "8 detected");
        assert_eq!(argb_port_line(None, None), "");
        assert_eq!(dial_mode(0), "Volume");
        // A mode the table has no name for shows as its number.
        assert_eq!(dial_mode(200), "200");
        set(Lang::Pl);
        assert_eq!(read_at("14:05"), "Odczytano 14:05");
        assert_eq!(measured_at("14:05"), "Prędkości zmierzone o 14:05");
        assert_eq!(liquid_temperature(315), "31,5 °C");
        assert_eq!(
            argb_port_line(Some("Spektrum"), Some(24)),
            "Spektrum · wykryto 24"
        );
    }

    #[test]
    fn the_pages_named_by_their_content_differ_from_the_plain_names() {
        for t in [&EN, &PL] {
            // The names are the sidebar's too: short.
            for name in t.accessory_pages.iter().chain([&t.device_page]) {
                assert!(!t.pages.contains(name), "{name}");
                assert!(name.chars().count() <= 20, "{name}");
            }
        }
        assert_eq!(EN.untested_badge, "Not checked on this model");
        assert_eq!(PL.untested_badge, "Niesprawdzone na tym modelu");
        assert_eq!(
            (EN.information, PL.information),
            ("Information", "Informacje")
        );
        assert_eq!((EN.device_page, PL.device_page), ("Device", "Urządzenie"));
        assert_eq!(
            PL.accessory_pages,
            [
                "Stacja dokująca",
                "Wentylatory",
                "Haptyka",
                "Porty ARGB",
                "Chłodzenie"
            ]
        );
    }

    #[test]
    fn same_day_uses_time_and_older_days_use_day_and_month() {
        let _guard = crate::i18n::lock_lang();
        for (lang, day, epoch) in [
            (crate::i18n::Lang::En, "6 Nov, 21:20", "1 Jan, 00:00"),
            (crate::i18n::Lang::Pl, "6 lis, 21:20", "1 sty, 00:00"),
        ] {
            crate::i18n::set(lang);
            assert_eq!(read_time(1794000000, 1794000001), "21:20");
            assert_eq!(read_time(1794000000, 1794086400), day);
            assert_eq!(read_time(0, 1794086400), epoch);
        }
    }
}
