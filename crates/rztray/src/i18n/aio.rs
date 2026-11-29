//! The AIO cooler's cards on the Accessory page.

use rzproto::cap::aio::{Errors, Info};

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! aio_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            aio_pump: &'static str = "Pump", "Pompa";
            aio_pump_desc: &'static str =
                "One of the cooler's modes, at a speed you may fix. Never slower than its quietest mode.",
                "Jeden z trybów chłodzenia, z prędkością, którą można ustalić. Nigdy wolniej niż w najcichszym trybie.";
            aio_fans: &'static str = "Fans", "Wentylatory";
            aio_fans_desc: &'static str =
                "One of the cooler's modes for the radiator fans, at a speed you may fix.",
                "Jeden z trybów chłodzenia dla wentylatorów chłodnicy, z prędkością, którą można ustalić.";
            aio_pump_off: &'static str = "The pump is not connected.", "Pompa nie jest podłączona.";
            aio_no_fans: &'static str = "No fans detected.", "Nie wykryto wentylatorów.";
            aio_errors: &'static str = "Problems", "Problemy";
            aio_errors_desc: &'static str =
                "What the cooler reported when the page was read.",
                "Co zgłosiło chłodzenie przy odczycie strony.";
            aio_cooler: &'static str = "Cooler", "Chłodzenie";
            aio_pump_leds: &'static str = "Pump cap lighting", "Podświetlenie pompy";
            aio_fan_leds: &'static str = "Fan lighting", "Podświetlenie wentylatorów";
            aio_leds_desc: &'static str =
                "An effect the cooler stores and runs by itself.",
                "Efekt zapisany w chłodzeniu, działa bez komputera.";
            aio_host_frames: &'static str =
                "Now an effect Synapse streams from the PC. Pick one to store it.",
                "Teraz efekt przesyłany przez Synapse z komputera. Wybierz jeden, aby go zapisać.";
            /// In `rzproto::cap::aio::LedMode::SETTABLE` order.
            aio_effects: [&'static str; 7] =
                ["Off", "Wave", "Spectrum", "Breathing", "Static", "Wheel", "Fire"],
                ["Wyłączone", "Fala", "Spektrum", "Oddychanie", "Statyczny", "Koło", "Ogień"];
            /// Breathing in one colour, or random ones.
            aio_color_modes: [&'static str; 2] = ["One colour", "Random"], ["Jeden kolor", "Losowe"];
            /// Clockwise, anticlockwise.
            aio_directions: [&'static str; 2] =
                ["Clockwise", "Anticlockwise"],
                ["Zgodnie z zegarem", "Przeciwnie do zegara"];
        }
    };
}

/// The error bits in words, the pump's first.
pub fn aio_error_names(e: Errors) -> String {
    aio_errors_in(e, lang())
}

fn aio_errors_in(e: Errors, l: Lang) -> String {
    // By bit, as `rzproto::cap::aio::Errors` numbers them.
    const EN: [&str; 8] = [
        "no SATA power",
        "fan LEDs broken",
        "fan speed error",
        "fan count not 2 or 3",
        "fans not connected",
        "pump speed error",
        "temperature sensor error",
        "pump not connected",
    ];
    const PL: [&str; 8] = [
        "brak zasilania SATA",
        "uszkodzone diody wentylatorów",
        "błąd prędkości wentylatorów",
        "liczba wentylatorów inna niż 2 lub 3",
        "wentylatory niepodłączone",
        "błąd prędkości pompy",
        "błąd czujnika temperatury",
        "pompa niepodłączona",
    ];
    let names = if l == Lang::En { EN } else { PL };
    let set: Vec<&str> = (0..8)
        .rev()
        .filter(|b| e.0 & (1 << b) != 0)
        .map(|b| names[b])
        .collect();
    if set.is_empty() {
        return if l == Lang::En { "None" } else { "Brak" }.into();
    }
    let mut s = set.join(", ");
    if let Some(c) = s.get(..1) {
        let upper = c.to_uppercase();
        s.replace_range(..1, &upper);
    }
    s
}

/// The radiator and the firmware: `360 mm radiator · firmware 1.2.3`.
pub fn aio_info_line(i: &Info) -> String {
    aio_info_in(i, lang())
}

fn aio_info_in(i: &Info, l: Lang) -> String {
    let en = l == Lang::En;
    let v = |v: [u8; 3]| format!("{}.{}.{}", v[0], v[1], v[2]);
    let radiator = match (i.edition, en) {
        (0, true) => "240 mm radiator".to_string(),
        (0, false) => "Chłodnica 240 mm".to_string(),
        (0x80, true) => "360 mm radiator".to_string(),
        (0x80, false) => "Chłodnica 360 mm".to_string(),
        (e, true) => format!("Edition {e:#06x}"),
        (e, false) => format!("Wersja {e:#06x}"),
    };
    let fw = if en { "firmware" } else { "oprogramowanie" };
    format!("{radiator} · {fw} {}", v(i.firmware))
}

/// Why a mode alone was not set: the duty read is outside the range, and
/// a mode is always sent with a duty. Moving the slider sets both.
pub fn aio_bad_duty(duty: u8) -> String {
    aio_bad_duty_in(duty, lang())
}

fn aio_bad_duty_in(duty: u8, l: Lang) -> String {
    if l == Lang::En {
        format!("The cooler reported a duty cycle of {duty} %, outside its range; set the duty with the slider first")
    } else {
        format!("Chłodzenie zgłosiło wypełnienie {duty} %, poza zakresem; najpierw ustaw wypełnienie suwakiem")
    }
}

/// Why a mode alone was not set when the slider is off too: the cooler
/// runs a mode the entry does not list, at a duty outside the range.
/// `command` is the rzctl command that sets both (its PERCENT the user's).
pub fn aio_set_with_rzctl(duty: u8, command: &str, min: u8, max: u8) -> String {
    aio_set_with_rzctl_in(duty, command, min, max, lang())
}

fn aio_set_with_rzctl_in(duty: u8, command: &str, min: u8, max: u8, l: Lang) -> String {
    if l == Lang::En {
        format!("The cooler reported an unknown mode and a duty cycle of {duty} %, outside its range, so a mode needs a duty given with it. Set both with: {command} (PERCENT from {min} to {max})")
    } else {
        format!("Chłodzenie zgłosiło nieznany tryb i wypełnienie {duty} %, poza zakresem, więc tryb trzeba podać razem z wypełnieniem. Ustaw oba poleceniem: {command} (PERCENT od {min} do {max})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_in_words() {
        assert_eq!(aio_errors_in(Errors(0), Lang::En), "None");
        assert_eq!(
            aio_errors_in(Errors(0x81), Lang::En),
            "Pump not connected, no SATA power"
        );
        assert_eq!(
            aio_errors_in(Errors(0x02), Lang::Pl),
            "Uszkodzone diody wentylatorów"
        );
        let info = Info {
            id: "HB0000".into(),
            edition: 0x80,
            mode: 1,
            firmware: [1, 2, 3],
            debug: false,
            hardware: [2, 0, 1],
        };
        assert_eq!(
            aio_info_in(&info, Lang::En),
            "360 mm radiator · firmware 1.2.3"
        );
        assert_eq!(
            aio_info_in(&info, Lang::Pl),
            "Chłodnica 360 mm · oprogramowanie 1.2.3"
        );
    }

    #[test]
    fn bad_duty_in_words() {
        assert!(aio_bad_duty_in(0, Lang::En).contains("0 %"));
        assert!(aio_bad_duty_in(101, Lang::Pl).contains("101 %"));
        let cmd = "rzctl 0f35 aio pump quiet PERCENT";
        for l in [Lang::En, Lang::Pl] {
            let m = aio_set_with_rzctl_in(0, cmd, 20, 100, l);
            assert!(
                m.contains(cmd) && m.contains("0 %") && m.contains("20"),
                "{m}"
            );
        }
    }

    #[test]
    fn effect_names_follow_rzproto() {
        use rzproto::cap::aio::LedMode;
        let en = &super::super::EN;
        assert_eq!(en.aio_effects.len(), LedMode::SETTABLE.len());
        for (name, mode) in en.aio_effects.iter().zip(LedMode::SETTABLE) {
            assert_eq!(name.to_lowercase(), mode.name(), "{mode:?}");
        }
    }
}
