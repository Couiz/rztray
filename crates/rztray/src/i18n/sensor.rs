//! The Sensor page.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! sensor_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            lift_off_distance: &'static str = "Lift-off distance", "Wysokość odcięcia";
            lift_off_desc: &'static str =
                "How high you can lift the mouse before the sensor stops tracking. Smart tracking keeps it the same on any surface.",
                "Jak wysoko unieść mysz, zanim sensor przestanie śledzić ruch. Inteligentna jest taka sama na każdym podłożu.";
            lift_modes: [&'static str; 3] =
                ["Sensor default", "Smart", "Custom"],
                ["Domyślna", "Inteligentna", "Własna"];
            distances: [&'static str; 3] = ["Low", "Medium", "High"], ["Niska", "Średnia", "Wysoka"];
            /// Before the smart mode's height (`distances`).
            smart_height: &'static str = "Height", "Wysokość";
            lift_off: &'static str = "Lift-off", "Podniesienie";
            landing: &'static str = "Landing", "Opuszczenie";
            sensor_angle: &'static str = "Sensor angle", "Kąt sensora";
            sensor_angle_desc: &'static str =
                "Rotates the sensor so a straight hand movement draws a straight line.",
                "Obraca sensor, aby prosty ruch ręki rysował prostą linię.";
            dynamic: &'static str = "Dynamic sensitivity", "Dynamiczna czułość";
            dynamic_desc: &'static str =
                "Speeds the cursor up for fast movements. Off gives a 1:1 response.",
                "Przyspiesza kursor przy szybkich ruchach. Wyłączona daje odwzorowanie 1:1.";
            dynamic_modes: [&'static str; rzproto::DynamicSensitivity::NAMES.len()] =
                ["Off", "Classic", "Natural", "Jump"],
                ["Wyłączona", "Klasyczna", "Naturalna", "Skokowa"];
            custom_curve: &'static str =
                "A custom curve is set (made in Synapse).",
                "Ustawiona jest własna krzywa (z Synapse).";
        }
    };
}

/// A lift-off setting rztray does not know.
pub fn set_elsewhere(mode: u8, value: u8) -> String {
    match lang() {
        Lang::En => format!("Set elsewhere (mode {mode}, value {value})."),
        Lang::Pl => format!("Ustawiona gdzie indziej (tryb {mode}, wartość {value})."),
    }
}
