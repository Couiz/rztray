//! The ARGB controllers' card on the Accessory page.

use rzproto::cap::argb::{PowerSecurity, MAX_PORTS};

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! argb_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            argb_static: &'static str = "Static colour", "Kolor stały";
            /// The port runs an effect the window has no name for (frames
            /// another app sent).
            argb_other_effect: &'static str = "Another effect", "Inny efekt";
            argb_auto_detect: &'static str = "Detect strips by themselves", "Samodzielne wykrywanie taśm";
            argb_auto_detect_desc: &'static str =
                "The controller counts the LEDs of each strip plugged in.",
                "Kontroler sam liczy diody każdej podłączonej taśmy.";
            argb_power: &'static str = "Power", "Zasilanie";
        }
    };
}

/// A port's title: the same word in both languages, as on the Lighting
/// page.
pub fn argb_port(port: u8) -> String {
    format!("Port {port}")
}

/// The external power and the power protection, as read.
pub fn argb_power_text(external: Option<bool>, sec: Option<PowerSecurity>) -> String {
    argb_power_in(external, sec, lang())
}

fn argb_power_in(external: Option<bool>, sec: Option<PowerSecurity>, l: Lang) -> String {
    let en = l == Lang::En;
    let w = |e: &str, p: &str| if en { e } else { p }.to_string();
    let mut parts: Vec<String> = Vec::new();
    match external {
        Some(true) => parts.push(w(
            "External power connected",
            "Zasilanie zewnętrzne podłączone",
        )),
        Some(false) => parts.push(w("No external power", "Brak zasilania zewnętrznego")),
        None => {}
    }
    if let Some(s) = sec {
        if !s.tripped() {
            parts.push(w("protection OK", "zabezpieczenia OK"));
        } else {
            let mut what: Vec<String> = Vec::new();
            if s.short != 0 {
                what.push(w("short circuit", "zwarcie"));
            }
            if s.voltage != 0 {
                what.push(w("abnormal voltage", "złe napięcie"));
            }
            let ports: Vec<String> = (1..=MAX_PORTS)
                .filter(|&p| s.over_current(p))
                .map(|p| p.to_string())
                .collect();
            if !ports.is_empty() {
                let on = w("too much current on port", "za duży prąd na porcie");
                what.push(format!("{on} {}", ports.join(", ")));
            }
            if s.global() || (what.is_empty() && s.current != 0) {
                what.push(w("too much current", "za duży prąd"));
            }
            let head = w("protection tripped", "zadziałało zabezpieczenie");
            parts.push(format!("{head}: {}", what.join(", ")));
        }
    }
    let mut s = parts.join(" · ");
    // The first word starts with a capital.
    if let Some(c) = s.get(..1) {
        let upper = c.to_uppercase();
        s.replace_range(..1, &upper);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_in_words() {
        let ok = PowerSecurity::default();
        assert_eq!(
            argb_power_in(Some(true), Some(ok), Lang::En),
            "External power connected · protection OK"
        );
        assert_eq!(argb_power_in(None, Some(ok), Lang::En), "Protection OK");
        assert_eq!(
            argb_power_in(Some(false), None, Lang::Pl),
            "Brak zasilania zewnętrznego"
        );
        let tripped = PowerSecurity {
            short: 1,
            voltage: 0,
            current: 0b101,
        };
        assert_eq!(
            argb_power_in(None, Some(tripped), Lang::En),
            "Protection tripped: short circuit, too much current on port 1, 3"
        );
        assert_eq!(
            argb_power_in(None, Some(tripped), Lang::Pl),
            "Zadziałało zabezpieczenie: zwarcie, za duży prąd na porcie 1, 3"
        );
        let all = PowerSecurity {
            short: 0,
            voltage: 0,
            current: 0x80,
        };
        assert_eq!(
            argb_power_in(None, Some(all), Lang::En),
            "Protection tripped: too much current"
        );
        assert_eq!(argb_power_in(None, None, Lang::En), "");
    }
}
