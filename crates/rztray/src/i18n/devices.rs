//! Many devices: the tray and the flyout over every connected device, and
//! the choice of whose battery the icon shows.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! devices_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// In the flyout, before the first enumeration ends.
            looking_for_devices: &'static str = "Looking for devices...", "Szukanie urządzeń...";
            no_devices: &'static str =
                "No Razer device found. Plug one in.",
                "Nie znaleziono urządzenia Razer. Podłącz je.";
            /// In the tooltip, after "rztray: ".
            no_devices_lower: &'static str = "no Razer device", "brak urządzenia Razer";
            /// In the tooltip, after a device's name.
            no_answer_lower: &'static str = "no answer", "brak odpowiedzi";
            reading_device: &'static str = "Reading the device...", "Odczytywanie urządzenia...";
            device_not_found: &'static str =
                "The device is no longer connected.",
                "Urządzenie nie jest już podłączone.";
            device_asleep: &'static str =
                "The device is asleep or out of range. Wake it and try again.",
                "Urządzenie jest uśpione albo poza zasięgiem. Wybudź je i spróbuj ponownie.";
            icon_shows: &'static str = "Tray icon shows", "Ikona w zasobniku pokazuje";
            icon_shows_desc: &'static str =
                "The icon shows this device's battery. If it is disconnected: the mouse, then the keyboard, then the lowest battery.",
                "Ikona pokazuje baterię tego urządzenia. Gdy jest odłączone: mysz, potem klawiatura, potem urządzenie z najsłabszą baterią.";
            /// The icon's choice that names no device.
            icon_lowest: &'static str = "Lowest battery", "Najsłabsza bateria";
        }
    };
}

pub fn icon_choice_failed(e: &str) -> String {
    match lang() {
        Lang::En => format!("Icon choice not saved: {e}"),
        Lang::Pl => format!("Nie zapisano wyboru ikony: {e}"),
    }
}
