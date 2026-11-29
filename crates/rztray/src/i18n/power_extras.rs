//! Smart dimming, the indicator light and what a device reports about
//! itself, on Power & device.

use rzproto::cap::power::{SidePlate, WristRest};

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! power_extras_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            smart_dimming: &'static str = "Smart dimming", "Inteligentne przygaszanie";
            smart_dimming_desc: &'static str =
                "Dims the lighting while you play on battery, to make the charge last longer.",
                "Przygasza podświetlenie podczas pracy na baterii, aby dłużej wytrzymała.";
            /// In `model::power_extras::DIM_LEVELS` order.
            smart_dim_levels: [&'static str; 3] =
                ["To 50 %", "To 25 %", "Lights off"],
                ["Do 50 %", "Do 25 %", "Bez światła"];
            indicator_led: &'static str = "Indicator light", "Dioda stanu";
            indicator_led_desc: &'static str =
                "What the keyboard's status light shows.",
                "Co pokazuje dioda stanu klawiatury.";
            /// In `rzproto::cap::dongle::IndicatorMode::NAMES` order.
            indicator_modes: [&'static str; 3] =
                ["Connection", "Battery level", "Low battery warning"],
                ["Połączenie", "Poziom baterii", "Ostrzeżenie o niskiej baterii"];
            low_power_state: &'static str = "Low-power mode", "Tryb oszczędzania energii";
            low_power_state_desc: &'static str =
                "The device turns it on by itself. Shown, not set.",
                "Urządzenie włącza go samo. Tylko do odczytu.";
            low_power_on: &'static str = "On", "Włączony";
            low_power_off: &'static str = "Off", "Wyłączony";
            side_plate: &'static str = "Side plate", "Panel boczny";
            side_plate_desc: &'static str =
                "The button plate on the side of the mouse, as the mouse reports it.",
                "Panel z przyciskami na boku myszy, według odczytu z myszy.";
            wrist_rest: &'static str = "Wrist rest", "Podpórka pod nadgarstki";
            wrist_rest_desc: &'static str =
                "Whether the wrist rest is attached, and whether it has power for its lighting.",
                "Czy podpórka jest podłączona i czy ma zasilanie dla podświetlenia.";
        }
    };
}

/// The side plate, as the Power & device page shows it.
pub fn side_plate_name(p: SidePlate) -> String {
    side_plate_in(p, lang())
}

fn side_plate_in(p: SidePlate, lang: Lang) -> String {
    match (p, p.buttons(), lang) {
        (SidePlate::None, _, Lang::En) => "None".into(),
        (SidePlate::None, _, Lang::Pl) => "Brak".into(),
        (_, Some(n), Lang::En) => format!("{n} buttons"),
        // 2 przyciski, 6 przycisków, 12 przycisków.
        (_, Some(n), Lang::Pl) if (2..=4).contains(&n) => format!("{n} przyciski"),
        (_, Some(n), Lang::Pl) => format!("{n} przycisków"),
        (SidePlate::Other(c), None, Lang::En) => format!("Unknown (0x{c:02x})"),
        (SidePlate::Other(c), None, Lang::Pl) => format!("Nieznany (0x{c:02x})"),
        (_, None, _) => String::new(),
    }
}

/// The wrist rest, as the Power & device page shows it.
pub fn wrist_rest_state(w: WristRest) -> &'static str {
    wrist_rest_in(w, lang())
}

fn wrist_rest_in(w: WristRest, lang: Lang) -> &'static str {
    match (w.attached, w.powered, lang) {
        (false, _, Lang::En) => "Not attached",
        (false, _, Lang::Pl) => "Niepodłączona",
        (true, Some(true), Lang::En) => "Attached, powered",
        (true, Some(true), Lang::Pl) => "Podłączona, zasilana",
        (true, Some(false), Lang::En) => "Attached, not powered",
        (true, Some(false), Lang::Pl) => "Podłączona, bez zasilania",
        (true, None, Lang::En) => "Attached",
        (true, None, Lang::Pl) => "Podłączona",
    }
}

#[cfg(test)]
mod tests {
    use super::super::EN;
    use super::*;

    #[test]
    fn indicator_modes_follow_rzproto() {
        use rzproto::cap::dongle::IndicatorMode;
        assert_eq!(EN.indicator_modes.len(), IndicatorMode::NAMES.len());
        for (i, (name, _)) in IndicatorMode::NAMES.iter().enumerate() {
            let en = EN.indicator_modes[i].to_lowercase();
            let word = if *name == "warning" {
                "low battery"
            } else {
                name
            };
            assert!(en.starts_with(word), "indicator_modes[{i}]: {en:?}");
        }
    }

    #[test]
    fn device_reports_in_words() {
        let plate = |p| side_plate_in(p, Lang::En);
        assert_eq!(plate(SidePlate::None), "None");
        assert_eq!(plate(SidePlate::TwelveButtons), "12 buttons");
        assert_eq!(plate(SidePlate::Other(9)), "Unknown (0x09)");
        let plate = |p| side_plate_in(p, Lang::Pl);
        assert_eq!(plate(SidePlate::TwoButtons), "2 przyciski");
        assert_eq!(plate(SidePlate::SevenButtons), "7 przycisków");
        assert_eq!(plate(SidePlate::None), "Brak");
        let w = |attached, powered| wrist_rest_in(WristRest { attached, powered }, Lang::En);
        assert_eq!(w(false, Some(true)), "Not attached");
        assert_eq!(w(true, Some(false)), "Attached, not powered");
        assert_eq!(w(true, None), "Attached");
        let w = WristRest {
            attached: true,
            powered: Some(true),
        };
        assert_eq!(wrist_rest_in(w, Lang::Pl), "Podłączona, zasilana");
    }
}
