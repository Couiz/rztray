//! The Lighting page: brightness, effects and LED zones.

use super::{lang, Lang};
use rzproto::catalog::Region;

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! lighting_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            brightness: &'static str = "Brightness", "Jasność";
            brightness_desc: &'static str =
                "The backlight. Fn+F11 and Fn+F12 change it too.",
                "Podświetlenie klawiszy. Zmieniają je też Fn+F11 i Fn+F12.";
            game_mode: &'static str = "Game mode", "Tryb gry";
            game_mode_desc: &'static str =
                "The keyboard's own game mode, shown by its LED. Fn+F10 switches it too.",
                "Wbudowany tryb gry klawiatury, sygnalizowany diodą. Przełącza go też Fn+F10.";
            effect: &'static str = "Effect", "Efekt";
            effect_desc: &'static str =
                "Stored in the keyboard: it runs without any app.",
                "Zapisany w klawiaturze: działa bez żadnego programu.";
            effect_custom_desc: &'static str =
                "Another program draws the lighting now. Pick an effect to store one in the keyboard.",
                "Podświetlenie rysuje teraz inny program. Wybierz efekt, aby zapisać go w klawiaturze.";
            effect_custom: &'static str = "custom", "własny";
            /// In `rzproto::EFFECT_NAMES` order.
            effects: [&'static str; rzproto::EFFECT_NAMES.len()] =
                ["Off", "Static", "Breathing", "Spectrum", "Wave", "Reactive", "Ripple", "Starlight",
                 "Wheel"],
                ["Wyłączone", "Statyczny", "Oddychanie", "Spektrum", "Fala", "Reakcja", "Fale wokół",
                 "Gwiezdny pył", "Koło"];
            colors: &'static str = "Colours", "Kolory";
            color: &'static str = "Colour", "Kolor";
            color_modes: [&'static str; 3] =
                ["One colour", "Two colours", "Random"],
                ["Jeden kolor", "Dwa kolory", "Losowe"];
            direction: &'static str = "Direction", "Kierunek";
            directions: [&'static str; 2] = ["Left", "Right"], ["W lewo", "W prawo"];
            speed: &'static str = "Speed", "Szybkość";
            /// In `rzproto::Speed::ALL` order.
            speeds: [&'static str; 3] = ["Slow", "Medium", "Fast"], ["Wolno", "Średnio", "Szybko"];
            driver_mode: &'static str = "Held by Synapse", "Przejęta przez Synapse";
            driver_mode_desc: &'static str =
                "Synapse left the keyboard waiting for it to draw the lighting. Give control back to the keyboard so its own effects and Fn keys work.",
                "Synapse zostawił klawiaturę w trybie, w którym czeka ona na jego podświetlenie. Oddaj sterowanie klawiaturze, aby działały jej efekty i klawisze Fn.";
            give_back: &'static str = "Give back control", "Oddaj sterowanie";
            zone: &'static str = "Zone", "Strefa";
            zone_desc: &'static str =
                "The LEDs the settings below change.",
                "Diody, których dotyczą ustawienia poniżej.";
            brightness_device_desc: &'static str =
                "How bright the LEDs are, stored in the device.",
                "Jasność diod, zapisana w urządzeniu.";
            brightness_soft_desc: &'static str =
                "Set by dimming the effect's colours: the device keeps no brightness of its own.",
                "Ustawiana przez przyciemnienie kolorów efektu: urządzenie nie przechowuje własnej jasności.";
            effect_device_desc: &'static str =
                "Stored in the device: it runs without any app.",
                "Zapisany w urządzeniu: działa bez żadnego programu.";
            effect_device_custom_desc: &'static str =
                "Another program draws the lighting now. Pick an effect to store one in the device.",
                "Podświetlenie rysuje teraz inny program. Wybierz efekt, aby zapisać go w urządzeniu.";
            effect_unread_desc: &'static str =
                "Current effect: not readable, the device does not report it. Pick one to store it.",
                "Bieżący efekt: nie do odczytania, urządzenie go nie podaje. Wybierz efekt, aby go zapisać.";
            effect_unread_set_desc: &'static str =
                "The effect last set here: the device does not report the one it shows.",
                "Efekt ostatnio ustawiony tutaj: urządzenie nie podaje tego, który pokazuje.";
            effect_logo_desc: &'static str =
                "The lid logo, in its own colour. Stored in the laptop.",
                "Logo na pokrywie, we własnym kolorze. Zapisane w laptopie.";
        }
    };
}

/// The name of an LED region, by the name the catalog gives it. A name
/// without a translation is shown as the catalog writes it, capitalised.
pub fn region_name(r: &Region) -> String {
    region_name_in(r, lang())
}

fn region_name_in(r: &Region, lang: Lang) -> String {
    translated(r, lang).unwrap_or_else(|| {
        let mut t = r.name.replace('-', " ");
        if let Some(c) = t.get(..1) {
            let up = c.to_uppercase();
            t.replace_range(..1, &up);
        }
        t
    })
}

fn translated(r: &Region, lang: Lang) -> Option<String> {
    let pl = lang == Lang::Pl;
    let numbered = |prefix: &str| {
        r.name
            .strip_prefix(prefix)
            .and_then(|n| n.parse::<u8>().ok())
    };
    if let Some(n) = numbered("port-") {
        return Some(format!("Port {n}"));
    }
    if let Some(n) = numbered("charging-") {
        return Some(if pl {
            format!("Ładowarka {n}")
        } else {
            format!("Charger {n}")
        });
    }
    if r.name == "unnamed" {
        return Some(if pl {
            format!("Diody {}", r.id)
        } else {
            format!("LEDs {}", r.id)
        });
    }
    let (en, pl_) = match r.name {
        "all" => ("All LEDs", "Wszystkie diody"),
        "backlight" => ("Backlight", "Podświetlenie"),
        "logo" => ("Logo", "Logo"),
        "scroll-wheel" | "scroll wheel" => ("Scroll wheel", "Kółko"),
        "underglow" => ("Underglow", "Podświetlenie spodu"),
        "side-stripe" => ("Side stripe", "Pasek boczny"),
        "left-side" => ("Left side", "Lewy bok"),
        "right-side" => ("Right side", "Prawy bok"),
        "dpi" => ("DPI indicator", "Wskaźnik DPI"),
        "battery" => ("Battery indicator", "Wskaźnik baterii"),
        "dock" => ("Dock", "Stacja"),
        "fan" => ("Fan", "Wentylator"),
        "mousemat" => ("Mouse mat", "Podkładka"),
        "mouse" => ("Mouse", "Mysz"),
        "mute" => ("Mute key", "Klawisz wyciszenia"),
        _ => return None,
    };
    Some(if pl { pl_ } else { en }.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rzproto::catalog::{Cap, LightFamily};

    #[test]
    fn region_names() {
        let en = |id, name| region_name_in(&Region { id, name }, Lang::En);
        let pl = |id, name| region_name_in(&Region { id, name }, Lang::Pl);
        assert_eq!(en(1, "scroll-wheel"), "Scroll wheel");
        assert_eq!(en(0x1c, "port-3"), "Port 3");
        assert_eq!(en(0x21, "charging-2"), "Charger 2");
        assert_eq!(en(0x26, "vc-led"), "Vc led", "as the catalog writes it");
        assert_eq!(en(0x30, "unnamed"), "LEDs 48");
        assert_eq!(pl(1, "scroll-wheel"), "Kółko");
        assert_eq!(pl(0, "all"), "Wszystkie diody");
        assert_eq!(pl(0x1a, "port-1"), "Port 1");
        assert_eq!(pl(0x21, "charging-2"), "Ładowarka 2");
        assert_eq!(pl(0x30, "unnamed"), "Diody 48");
        // Every region of the catalog (but the laptops' VC LED, which the
        // window does not show), and every name rzproto gives a region
        // id, is translated.
        for info in rzproto::catalog::all() {
            for c in info.caps {
                if let Cap::Lighting {
                    family, regions, ..
                } = c
                {
                    for r in regions.iter() {
                        if *family != LightFamily::L0f && r.name == "vc-led" {
                            continue;
                        }
                        assert!(translated(r, Lang::Pl).is_some(), "{}", r.name);
                    }
                }
            }
        }
        for id in 0..=255 {
            if let Some(name) = rzproto::cap::light0f::region_name(id) {
                assert!(
                    translated(&Region { id, name }, Lang::Pl).is_some(),
                    "{name}"
                );
            }
        }
    }
}
