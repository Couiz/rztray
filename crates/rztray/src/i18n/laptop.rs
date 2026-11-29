//! The Laptop page (fans and performance modes, charge limit, power bits,
//! keys and lights) and the flyout's performance mode.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! laptop_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// Also the flyout's label.
            perf_mode: &'static str = "Performance mode", "Tryb wydajności";
            perf_mode_desc: &'static str =
                "How the laptop balances speed against heat and fan noise.",
                "Jak laptop równoważy wydajność, temperaturę i hałas wentylatorów.";
            fixed_fan: &'static str = "Fixed fan speed", "Stała prędkość wentylatorów";
            fixed_fan_desc: &'static str =
                "Off: the fans follow the performance mode.",
                "Wyłączone: wentylatory działają według trybu wydajności.";
            fixed_fan_confirm: &'static str =
                "A fixed fan speed has not been tested on any laptop yet. If the laptop runs hot, turn it off again. Turn it on?",
                "Stała prędkość wentylatorów nie była jeszcze testowana na żadnym laptopie. Jeśli laptop się nagrzewa, wyłącz ją z powrotem. Włączyć?";
            fan_now: &'static str = "Fan speed now", "Obecna prędkość wentylatorów";
            cpu_level: &'static str = "CPU power", "Moc procesora";
            cpu_level_desc: &'static str =
                "The processor's power level in the Custom mode.",
                "Poziom mocy procesora w trybie własnym.";
            gpu_level: &'static str = "GPU power", "Moc karty graficznej";
            gpu_level_desc: &'static str =
                "The graphics card's power level in the Custom mode.",
                "Poziom mocy karty graficznej w trybie własnym.";
            /// In `rzproto::cap::thermal::Level::ALL` order.
            levels: [&'static str; 4] =
                ["Low", "Medium", "High", "Extreme"],
                ["Niski", "Średni", "Wysoki", "Ekstremalny"];
            /// After the level, while another mode is on.
            custom_only: &'static str =
                "used in Custom mode",
                "stosowany w trybie Własnym";
            gpu_mode: &'static str = "GPU mode", "Tryb grafiki";
            gpu_mode_desc: &'static str =
                "Which graphics drive the display. Takes effect after a restart.",
                "Która grafika obsługuje ekran. Zmiana działa po ponownym uruchomieniu.";
            /// Optimus, then the discrete GPU only.
            gpu_modes: [&'static str; 2] =
                ["Hybrid", "Discrete only"],
                ["Hybrydowa", "Tylko dedykowana"];
            charge_limit: &'static str = "Battery charge limit", "Limit ładowania baterii";
            charge_limit_desc: &'static str =
                "Stops charging at this level, which is easier on the battery.",
                "Zatrzymuje ładowanie na tym poziomie, co oszczędza baterię.";
            /// In `rzproto::cap::laptop::PowerBit::ALL` order.
            power_bits: [&'static str; 4] =
                ["CPU boost", "Fans at full speed", "Full charge once", "Local dimming"],
                ["Podkręcanie procesora", "Wentylatory na maksimum", "Jednorazowe pełne ładowanie", "Lokalne przyciemnianie"];
            power_bits_desc: [&'static str; 4] =
                [
                    "Lets the processor run above its base clock.",
                    "Runs the fans at full speed.",
                    "Charges to 100 % once, past the charge limit.",
                    "Dims the mini-LED backlight zone by zone, for deeper blacks.",
                ],
                [
                    "Pozwala procesorowi pracować powyżej taktowania bazowego.",
                    "Wentylatory pracują z pełną prędkością.",
                    "Jednorazowo ładuje do 100 %, ponad limit ładowania.",
                    "Przyciemnia podświetlenie mini-LED strefami, dla głębszej czerni.",
                ];
            fn_key: &'static str = "Top row keys", "Górny rząd klawiszy";
            fn_key_desc: &'static str =
                "What the top row does without Fn.",
                "Co robi górny rząd bez klawisza Fn.";
            /// F1 to F12, then the media and system keys.
            fn_modes: [&'static str; 2] =
                ["F1 to F12", "Media keys"],
                ["F1 do F12", "Multimedia"];
            touchpad_led: &'static str = "Touchpad light", "Lampka touchpada";
            touchpad_led_desc: &'static str =
                "The touchpad's status light.",
                "Lampka stanu touchpada.";
            boot_animation: &'static str = "Boot animation", "Animacja startowa";
            boot_animation_desc: &'static str =
                "The lighting animation when the laptop starts.",
                "Animacja podświetlenia przy uruchamianiu laptopa.";
            panel_mode: &'static str = "Display mode", "Tryb ekranu";
            panel_mode_desc: &'static str =
                "The mini-LED display's native resolution. Takes effect after a restart.",
                "Natywna rozdzielczość ekranu mini-LED. Zmiana działa po ponownym uruchomieniu.";
            laptop_game_mode_desc: &'static str =
                "The laptop's own game mode, which Synapse switches with its game mode.",
                "Tryb gry samego laptopa, przełączany przez tryb gry Synapse.";
        }
    };
}

/// The performance modes by the names the catalog and rzproto use, in
/// English and Polish.
const MODES: &[(&str, &str, &str)] = &[
    ("balanced", "Balanced", "Zrównoważony"),
    (
        "balanced (battery)",
        "Balanced (battery)",
        "Zrównoważony (bateria)",
    ),
    ("gaming", "Gaming", "Do gier"),
    ("turbo", "Turbo", "Turbo"),
    ("creator", "Creator", "Twórczy"),
    ("performance", "Performance", "Wydajny"),
    ("battery-saver", "Battery saver", "Oszczędny"),
    ("low-power", "Low power", "Niski pobór"),
    ("custom", "Custom", "Własny"),
    ("silent", "Silent", "Cichy"),
    ("hyperboost", "HyperBoost", "HyperBoost"),
];

/// A performance mode's name (`rzproto::cap::thermal::mode_name`) as
/// shown; one this table does not know as it is.
pub fn perf_mode_name(name: &str) -> String {
    match MODES.iter().find(|(n, _, _)| *n == name) {
        Some((_, en, pl)) => match lang() {
            Lang::En => en,
            Lang::Pl => pl,
        }
        .to_string(),
        None => name.to_string(),
    }
}

/// The laptop is in a mode it does not list: "Now: Balanced (battery)".
pub fn perf_mode_now(name: &str) -> String {
    let name = perf_mode_name(name);
    match lang() {
        Lang::En => format!("Now: {name}"),
        Lang::Pl => format!("Teraz: {name}"),
    }
}

/// Each fan's speed: "3400 rpm, 3500 rpm".
pub fn fan_speeds(rpm: &[u16]) -> String {
    rpm.iter()
        .map(|r| format!("{r} rpm"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::super::tests::lock_lang;
    use super::super::*;
    use rzproto::cap::thermal::mode_name;
    use rzproto::catalog::Cap;

    #[test]
    fn every_catalog_mode_has_a_name() {
        let _lang = lock_lang();
        set(Lang::Pl);
        for info in rzproto::catalog::all() {
            for c in info.caps {
                if let Cap::Thermal { modes, .. } = c {
                    for m in *modes {
                        let name = mode_name(modes, m.id);
                        assert_ne!(perf_mode_name(&name), name, "{name}");
                    }
                }
            }
        }
        assert_eq!(perf_mode_name(&mode_name(&[], 6)), "Zrównoważony (bateria)");
        assert_eq!(perf_mode_name("mode 9"), "mode 9");
        assert_eq!(perf_mode_now("silent"), "Teraz: Cichy");
        set(Lang::En);
        assert_eq!(perf_mode_name("battery-saver"), "Battery saver");
        assert_eq!(fan_speeds(&[3400, 3500]), "3400 rpm, 3500 rpm");
    }
}
