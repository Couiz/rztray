//! The Accessory page (docks, fans, chair haptics) and the OLED screen's
//! card on a keyboard's Lighting page.

use rzproto::cap::oled::HomeScreen;

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! accessory_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            oled_home: &'static str = "Home screen", "Ekran główny";
            oled_home_desc: &'static str =
                "What the screen shows when idle. Animations and pictures are those the keyboard already holds.",
                "Co pokazuje ekran w spoczynku. Animacje i obrazy to te, które klawiatura już ma w pamięci.";
            oled_animations: &'static str = "Animations", "Animacje";
            oled_animations_desc: &'static str =
                "The built-in animation slots the screen may show.",
                "Wbudowane miejsca na animacje, które ekran może pokazywać.";
            oled_images: &'static str = "Pictures", "Obrazy";
            oled_images_desc: &'static str =
                "The picture slots the screen may show.",
                "Miejsca na obrazy, które ekran może pokazywać.";
            oled_brightness: &'static str = "Screen brightness", "Jasność ekranu";
            oled_brightness_desc: &'static str =
                "How bright the OLED screen is.",
                "Jak jasno świeci ekran OLED.";
            oled_home_time: &'static str = "Back to the home screen", "Powrót do ekranu głównego";
            oled_home_time_desc: &'static str =
                "How long the screen shows something else, such as the dial's mode, before it goes back.",
                "Jak długo ekran pokazuje coś innego, na przykład tryb pokrętła, zanim wróci.";
            oled_dim: &'static str = "Dim the screen after", "Przygaś ekran po";
            oled_dim_desc: &'static str =
                "Minutes without use. At 0 the screen never dims.",
                "Minuty bez użycia. Przy 0 ekran nigdy nie przygasa.";
            oled_low_battery: &'static str = "Low battery warning", "Ostrzeżenie o niskiej baterii";
            oled_low_battery_desc: &'static str =
                "The screen warns at this charge. At 0 it does not warn.",
                "Ekran ostrzega przy tym poziomie naładowania. Przy 0 nie ostrzega.";
            oled_screensaver: &'static str = "Screensaver", "Wygaszacz ekranu";
            oled_screensaver_desc: &'static str =
                "On or off, and which of the keyboard's three screensavers.",
                "Włączony lub wyłączony, i który z trzech wygaszaczy klawiatury.";
            /// Label for the command dial direction on the keyboard OLED card.
            oled_roller: &'static str = "Command dial direction", "Kierunek pokrętła poleceń";
            oled_roller_desc: &'static str =
                "Which way the command dial counts when you turn it.",
                "W którą stronę liczy pokrętło poleceń, gdy je obracasz.";
            /// In `model::oled::ROLLERS` order.
            oled_rollers: [&'static str; 2] = ["Standard", "Reverse"], ["Standardowy", "Odwrócony"];
            oled_language: &'static str = "Screen language", "Język ekranu";
            oled_dial: &'static str = "Command dial", "Pokrętło poleceń";
            /// In `rzproto::cap::oled::DIAL_MODES` order.
            dial_modes: [&'static str; 10] =
                ["Volume", "Track selector", "OLED brightness", "Keyboard brightness", "Switch apps",
                 "Windows zoom", "Track jogging", "Vertical scroll", "Horizontal scroll", "Custom"],
                ["Głośność", "Wybór utworu", "Jasność ekranu OLED", "Jasność klawiatury",
                 "Przełączanie aplikacji", "Lupa systemu Windows", "Przewijanie utworu",
                 "Przewijanie w pionie", "Przewijanie w poziomie", "Własny"];
            never: &'static str = "Never", "Nigdy";
            dock_led_sync: &'static str = "Follow the docked device", "Jak urządzenie w stacji";
            dock_led_sync_desc: &'static str =
                "The dock's light shows the lighting of the mouse on it.",
                "Światło stacji pokazuje podświetlenie myszy, która w niej stoi.";
            dock_charging_effect: &'static str = "Charging effect", "Efekt ładowania";
            dock_charging_effect_desc: &'static str =
                "A lighting effect while the device on the dock charges.",
                "Efekt świetlny podczas ładowania urządzenia w stacji.";
            dock_paired: &'static str = "Paired devices", "Sparowane urządzenia";
            dock_none_paired: &'static str = "None", "Brak";
            fans_pwm_desc: &'static str =
                "One of the controller's modes, or a fixed share of full speed.",
                "Jeden z trybów kontrolera albo stały procent pełnej prędkości.";
            fans_pad_desc: &'static str =
                "Off, or one of the pad's three speeds, each at the speed you set.",
                "Wyłączony albo jeden z trzech biegów podstawki, każdy z ustawioną prędkością.";
            fans_corex_desc: &'static str =
                "The enclosure's own control, or a fixed speed within the range it reports.",
                "Sterowanie obudowy albo stała prędkość w podanym przez nią zakresie.";
            /// The cooling pad's choices: off, then `rzproto::cap::fans::PAD_SLOTS`.
            fan_pad_choices: [&'static str; 4] =
                ["Off", "Low", "Medium", "High"],
                ["Wył.", "Niski", "Średni", "Wysoki"];
            fan_fixed: &'static str = "Fixed", "Stała";
            /// Under the Core X's speed after a write: sent, not checked.
            fan_speed_unverified: &'static str =
                "Sent, not verified: this speed has no read.",
                "Wysłano, bez sprawdzenia: tej prędkości nie da się odczytać.";
            fan_fixed_confirm: &'static str =
                "A fixed fan speed has not been tested on this device yet. If it runs hot, switch back to one of its modes. Set it?",
                "Stała prędkość wentylatora nie była jeszcze testowana na tym urządzeniu. Jeśli się nagrzewa, wróć do jednego z jego trybów. Ustawić?";
            haptics: &'static str = "Haptics", "Haptyka";
            haptics_desc: &'static str =
                "Whether the chair vibrates with the game, and how strongly: level 1 is the weakest.",
                "Czy fotel wibruje razem z grą i jak mocno: poziom 1 jest najsłabszy.";
        }
    };
}

/// A home screen in words; product names stay as they are.
pub fn home_screen_name(h: HomeScreen) -> String {
    home_screen_in(h, lang())
}

fn home_screen_in(h: HomeScreen, l: Lang) -> String {
    let en = l == Lang::En;
    let pick = |e: &str, p: &str| if en { e } else { p }.to_string();
    match h {
        HomeScreen::Off => pick("Off", "Wyłączony"),
        HomeScreen::KeyboardInfo => pick("Keyboard info", "Informacje o klawiaturze"),
        HomeScreen::Animation(n) => format!("{} {n}", if en { "Animation" } else { "Animacja" }),
        HomeScreen::Image(n) => format!("{} {n}", if en { "Picture" } else { "Obraz" }),
        HomeScreen::BannerText => pick("Banner text", "Tekst banera"),
        HomeScreen::Emote => pick("Emote", "Emotka"),
        HomeScreen::AudioDisplay => pick("Audio meter", "Wskaźnik dźwięku"),
        HomeScreen::SystemInfo => pick("System info", "Informacje o systemie"),
        HomeScreen::Other(c) => format!("{} {c}", if en { "Type" } else { "Typ" }),
    }
}

/// A time back to the home screen: never, or seconds.
pub fn home_time_label(seconds: u8) -> String {
    match seconds {
        0 => super::t().never.to_string(),
        s => format!("{s} s"),
    }
}

/// The OLED's dim time on its slider's field.
pub fn oled_dim_text(minutes: i32) -> String {
    match minutes {
        0 => super::t().never.to_string(),
        m => format!("{m} min"),
    }
}

/// The OLED's battery warning on its slider's field.
pub fn oled_low_battery_text(percent: i32) -> String {
    match (percent, lang()) {
        (0, Lang::En) => "Off".into(),
        (0, Lang::Pl) => "Wył.".into(),
        (p, _) => format!("{p} %"),
    }
}

/// The screen language by its code (`17/85`).
pub fn oled_language_name(code: u8) -> String {
    oled_language_in(code, lang())
}

fn oled_language_in(code: u8, l: Lang) -> String {
    let names: [(&str, &str); 6] = [
        ("English", "angielski"),
        ("Simplified Chinese", "chiński uproszczony"),
        ("Japanese", "japoński"),
        ("German", "niemiecki"),
        ("Korean", "koreański"),
        ("French", "francuski"),
    ];
    let en = l == Lang::En;
    match code {
        c if (c as usize) < names.len() => {
            let (e, p) = names[c as usize];
            if en { e } else { p }.to_string()
        }
        255 => if en { "None" } else { "Brak" }.to_string(),
        // Synapse writes the code inverted while it uploads a font.
        c if c > 127 => format!(
            "{} ({c:#04x})",
            if en { "Updating" } else { "Aktualizacja" }
        ),
        c => format!("{} {c}", if en { "Language" } else { "Język" }),
    }
}

/// A paired device: its name when the catalog knows its product id.
pub fn paired_device(pid: u16) -> String {
    match rzproto::catalog::by_pid(pid) {
        Some(d) => d.name.to_string(),
        None => format!("{pid:04X}"),
    }
}

/// A fan's title: "Fan" on a device with one, "Fan 2" (Synapse's
/// numbering) on one with several.
pub fn fan_title(fan: u8, single: bool) -> String {
    let word = match lang() {
        Lang::En => "Fan",
        Lang::Pl => "Wentylator",
    };
    if single {
        word.to_string()
    } else {
        format!("{word} {}", fan.saturating_sub(4))
    }
}

/// A firmware fan preset by rzproto's name.
pub fn fan_preset_name(name: &str) -> String {
    let pl = lang() == Lang::Pl;
    match (name, pl) {
        ("quiet", false) => "Quiet".into(),
        ("quiet", true) => "Cichy".into(),
        ("normal", false) => "Normal".into(),
        ("normal", true) => "Normalny".into(),
        ("performance", false) => "Performance".into(),
        ("performance", true) => "Wydajny".into(),
        ("auto", false) => "Auto".into(),
        ("auto", true) => "Automatyczny".into(),
        (n, _) => n.to_string(),
    }
}

/// A fan mode the window shows but does not set: the cooling pad's smart
/// modes (driven by Synapse), or a mode byte nobody named.
pub fn fan_other_mode(byte: u8, pad: bool) -> String {
    let smart = ["quiet", "balanced", "performance"];
    let en = lang() == Lang::En;
    match (pad, byte) {
        (true, 3..=5) => {
            let name = match (smart[byte as usize - 3], en) {
                ("quiet", true) => "quiet",
                ("quiet", false) => "cichy",
                ("balanced", true) => "balanced",
                ("balanced", false) => "zrównoważony",
                (_, true) => "performance",
                (_, false) => "wydajny",
            };
            if en {
                format!("Smart mode set by Synapse: {name}")
            } else {
                format!("Tryb inteligentny ustawiony przez Synapse: {name}")
            }
        }
        _ if en => format!("Mode {byte}"),
        _ => format!("Tryb {byte}"),
    }
}

/// A fan's speed, measured when the page was read: `1200 rpm`.
pub fn fan_speed(rpm: u16) -> String {
    format!("{rpm} rpm")
}

#[cfg(test)]
mod tests {
    use super::super::{set, tests::lock_lang, EN};
    use super::*;

    #[test]
    fn dial_modes_follow_rzproto() {
        use rzproto::cap::oled::DIAL_MODES;
        assert_eq!(EN.dial_modes.len(), DIAL_MODES.len());
        for (i, name) in DIAL_MODES.iter().enumerate() {
            let en = EN.dial_modes[i].to_lowercase().replace(' ', "-");
            assert!(
                name.starts_with(&en[..4]),
                "dial_modes[{i}]: {en:?} vs {name:?}"
            );
        }
        assert_eq!(
            EN.fan_pad_choices.len(),
            rzproto::cap::fans::PAD_SLOTS.len() + 1
        );
        for (i, name) in rzproto::cap::fans::PAD_SLOTS.iter().enumerate() {
            assert_eq!(EN.fan_pad_choices[i + 1].to_lowercase(), *name);
        }
    }

    #[test]
    fn oled_in_words() {
        assert_eq!(
            home_screen_in(HomeScreen::Animation(3), Lang::En),
            "Animation 3"
        );
        assert_eq!(home_screen_in(HomeScreen::Image(10), Lang::Pl), "Obraz 10");
        assert_eq!(home_screen_in(HomeScreen::Other(9), Lang::En), "Type 9");
        assert_eq!(oled_language_in(2, Lang::En), "Japanese");
        assert_eq!(oled_language_in(3, Lang::Pl), "niemiecki");
        assert_eq!(oled_language_in(255, Lang::En), "None");
        assert_eq!(oled_language_in(0xfd, Lang::En), "Updating (0xfd)");
        assert_eq!(oled_language_in(9, Lang::Pl), "Język 9");
    }

    #[test]
    fn numbers_follow_the_language() {
        let _lang = lock_lang();
        set(Lang::En);
        assert_eq!(home_time_label(0), "Never");
        assert_eq!(home_time_label(15), "15 s");
        assert_eq!(oled_dim_text(0), "Never");
        assert_eq!(oled_dim_text(5), "5 min");
        assert_eq!(oled_low_battery_text(0), "Off");
        assert_eq!(oled_low_battery_text(20), "20 %");
        assert_eq!(fan_title(6, false), "Fan 2");
        assert_eq!(fan_title(5, true), "Fan");
        assert_eq!(fan_preset_name("quiet"), "Quiet");
        assert_eq!(fan_preset_name("turbo"), "turbo");
        assert_eq!(
            fan_other_mode(4, true),
            "Smart mode set by Synapse: balanced"
        );
        assert_eq!(fan_other_mode(9, false), "Mode 9");
        assert_eq!(fan_speed(1200), "1200 rpm");
        assert_eq!(paired_device(0x00a4), "Razer Mouse Dock Pro");
        assert_eq!(paired_device(0xabcd), "ABCD");
        set(Lang::Pl);
        assert_eq!(home_time_label(0), "Nigdy");
        assert_eq!(oled_low_battery_text(0), "Wył.");
        assert_eq!(fan_title(7, false), "Wentylator 3");
        assert_eq!(fan_preset_name("auto"), "Automatyczny");
    }
}
