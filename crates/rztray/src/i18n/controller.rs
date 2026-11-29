//! The Controller page.

/// The USB modes, in `rzproto::cap::controller::UsbMode::ALL` order.
/// Names, the same in every language.
pub const USB_MODES: [&str; 3] = ["HID", "Xbox", "XInput"];

/// A controller input's name when it is the one printed on the
/// controller, the same in every language: "M1", "LB", "Share". `None`
/// for the inputs named in words (`Strings::pad_inputs_worded`).
fn printed_input(name: &str) -> Option<String> {
    match name {
        "view" => Some("View".into()),
        "menu" => Some("Menu".into()),
        "share" => Some("Share".into()),
        // No controller prints these on its sticks.
        "l3" | "r3" => None,
        // A, B, X, Y, the bumpers and triggers, M1 to M6.
        n if n.len() <= 2 => Some(n.to_uppercase()),
        _ => None,
    }
}

/// The controller inputs a button can act as, in `rzproto::PadInput::ALL`
/// order.
pub fn pad_input_names() -> Vec<String> {
    let mut worded = super::t().pad_inputs_worded.iter();
    rzproto::PadInput::ALL
        .iter()
        .map(|(name, _)| {
            printed_input(name)
                .or_else(|| worded.next().map(|w| w.to_string()))
                .unwrap_or_else(|| name.to_string())
        })
        .collect()
}

/// A controller input a button acts as; one rzproto has no name for as
/// its firmware id.
pub fn pad_input(input: rzproto::PadInput) -> String {
    rzproto::PadInput::ALL
        .iter()
        .position(|(_, i)| *i == input)
        .and_then(|i| pad_input_names().into_iter().nth(i))
        .unwrap_or_else(|| format!("0x{:02x}", input.0))
}

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! controller_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// The controller assignment used by default.
            default_assignment: &'static str = "default", "domyślnie";
            /// Over a controller's Buttons page.
            pad_buttons_desc: &'static str =
                "The controller's extra buttons. Each acts as another input of the controller.",
                "Dodatkowe przyciski kontrolera. Każdy działa jak inne wejście kontrolera.";
            /// Before the input a controller button acts as.
            pad_acts_as: &'static str = "Acts as", "Działa jak";
            hint_pad: &'static str =
                "Only controller inputs can be assigned to these buttons.",
                "Tym przyciskom można przypisać tylko wejścia kontrolera.";
            hint_pad_other: &'static str =
                "Not a controller input: set by other software. Pick an input to replace it.",
                "To nie jest wejście kontrolera: ustawił je inny program. Wybierz wejście, aby je zastąpić.";
            /// The controller inputs named in words, in
            /// `rzproto::PadInput::ALL` order without those printed on
            /// the controller (`printed_input`): the stick clicks, the
            /// d-pad, the sensitivity clutches, the touchpad button, and
            /// the sticks pushed as buttons.
            pad_inputs_worded: [&'static str; 18] =
                ["Left stick click (L3)", "Right stick click (R3)",
                 "D-pad up", "D-pad down", "D-pad left", "D-pad right",
                 "Sensitivity clutch: left stick", "Sensitivity clutch: right stick",
                 "Sensitivity clutch: both sticks",
                 "Touchpad button",
                 "Left stick up", "Left stick down", "Left stick left", "Left stick right",
                 "Right stick up", "Right stick down", "Right stick left", "Right stick right"],
                ["Wciśnięcie lewej gałki (L3)", "Wciśnięcie prawej gałki (R3)",
                 "Krzyżak w górę", "Krzyżak w dół", "Krzyżak w lewo", "Krzyżak w prawo",
                 "Sprzęgło czułości: lewa gałka", "Sprzęgło czułości: prawa gałka",
                 "Sprzęgło czułości: obie gałki",
                 "Przycisk touchpada",
                 "Lewa gałka w górę", "Lewa gałka w dół", "Lewa gałka w lewo", "Lewa gałka w prawo",
                 "Prawa gałka w górę", "Prawa gałka w dół", "Prawa gałka w lewo",
                 "Prawa gałka w prawo"];
            /// Left, right: the sticks.
            stick_sensitivity: [&'static str; 2] =
                ["Left stick sensitivity", "Right stick sensitivity"],
                ["Czułość lewej gałki", "Czułość prawej gałki"];
            stick_sensitivity_desc: &'static str =
                "How strongly the stick responds to small movements.",
                "Jak mocno gałka reaguje na drobne ruchy.";
            /// Left, right: the sticks.
            stick_deadzone: [&'static str; 2] =
                ["Left stick dead zone", "Right stick dead zone"],
                ["Martwa strefa lewej gałki", "Martwa strefa prawej gałki"];
            stick_deadzone_desc: &'static str =
                "How far the stick moves from the centre before it counts.",
                "Jak daleko od środka musi się wychylić gałka, zanim ruch zostanie zarejestrowany.";
            /// On: the controller keeps its dead zone from adding to
            /// the game's own (Synapse's "prevent double dead zone").
            prevent_double_deadzone: &'static str =
                "Block double dead zone", "Blokuj podwójną martwą strefę";
            stick_shape: &'static str = "Stick range", "Zakres gałek";
            stick_shape_desc: &'static str =
                "The shape of both sticks' range: square, or a circle like on most gamepads.",
                "Kształt zakresu obu gałek: kwadrat albo koło, jak w większości padów.";
            /// Standard (square), circular.
            stick_shapes: [&'static str; 2] = ["Standard", "Circular"], ["Standardowy", "Kołowy"];
            /// Left, right: the triggers.
            trigger_titles: [&'static str; 2] =
                ["Left trigger", "Right trigger"],
                ["Lewy spust", "Prawy spust"];
            trigger_desc: &'static str =
                "Analog: the part of the travel that counts. Digital: a button pressed at the actuation point, with rapid trigger pressed again on any movement.",
                "Analogowy: część skoku, która się liczy. Cyfrowy: przycisk wciśnięty w punkcie aktywacji, a z szybkim spustem wciskany ponownie przy każdym ruchu.";
            /// Analog, digital.
            trigger_modes: [&'static str; 2] = ["Analog", "Digital"], ["Analogowy", "Cyfrowy"];
            trigger_start: &'static str = "Start", "Od";
            trigger_end: &'static str = "End", "Do";
            trigger_actuation: &'static str = "Point", "Punkt";
            trigger_rapid: &'static str = "Rapid trigger", "Szybki spust";
            /// On: the d-pad ignores its diagonals.
            ignore_diagonals: &'static str =
                "Block diagonal d-pad directions", "Blokuj kierunki ukośne krzyżaka";
            ignore_diagonals_desc: &'static str =
                "When on, the d-pad reports only up, down, left and right.",
                "Po włączeniu krzyżak zgłasza tylko górę, dół, lewo i prawo.";
            socd: &'static str = "SOCD cleaning", "Czyszczenie SOCD";
            socd_desc: &'static str =
                "When opposite directions are pressed together: neither counts, the last or the first pressed wins, both count, or up wins over down.",
                "Gdy przeciwne kierunki są wciśnięte naraz: żaden się nie liczy, wygrywa ostatni lub pierwszy, liczą się oba albo góra wygrywa z dołem.";
            /// In `rzproto::cap::controller::Socd::ALL` order.
            socd_modes: [&'static str; 5] =
                ["Neutral", "Last", "First", "Off", "Up"],
                ["Zero", "Ostatni", "Pierwszy", "Wył.", "Góra"];
            vibration: &'static str = "Vibration", "Wibracje";
            vibration_desc: &'static str =
                "How strongly all four motors vibrate, in percent; 0 turns it off.",
                "Jak mocno wibrują wszystkie cztery silniki, w procentach; 0 wyłącza wibracje.";
            /// Before each motor's strength, when they differ (right high,
            /// left high, right low, left low).
            vibration_motors: &'static str = "Motors now:", "Silniki teraz:";
            safe_mode: &'static str = "Controller mode", "Tryb kontrolera";
            safe_mode_desc: &'static str =
                "The controller's safe or standard mode.",
                "Tryb bezpieczny albo standardowy kontrolera.";
            /// Safe, standard.
            safe_modes: [&'static str; 2] = ["Safe", "Standard"], ["Bezpieczny", "Standardowy"];
            usb_mode: &'static str = "USB mode", "Tryb USB";
            usb_mode_desc: &'static str =
                "How the controller shows itself to the PC. In Xbox or XInput mode it is another device, which rztray cannot set up.",
                "Jak kontroler przedstawia się komputerowi. W trybie Xbox lub XInput jest innym urządzeniem, którego rztray nie skonfiguruje.";
            usb_mode_confirm: &'static str =
                "The controller will disconnect and come back in this mode. In Xbox or XInput mode rztray cannot change its settings, nor switch it back. Switch?",
                "Kontroler rozłączy się i wróci w tym trybie. W trybie Xbox lub XInput rztray nie zmieni jego ustawień ani nie przełączy go z powrotem. Przełączyć?";
        }
    };
}

#[cfg(test)]
mod tests {
    use super::super::tests::lock_lang;
    use super::super::{set, Lang, EN};
    use super::*;
    use rzproto::cap::controller::{Socd, UsbMode};

    #[test]
    fn names_follow_rzproto() {
        for (i, m) in Socd::ALL.iter().enumerate() {
            let en = EN.socd_modes[i].to_lowercase();
            assert!(m.name().starts_with(&en[..2]), "socd_modes[{i}]: {en:?}");
        }
        for (i, m) in UsbMode::ALL.iter().enumerate() {
            assert_eq!(USB_MODES[i].to_lowercase(), m.name(), "USB_MODES[{i}]");
        }
    }

    #[test]
    fn pad_inputs_follow_rzproto() {
        let _g = lock_lang();
        set(Lang::En);
        // What rzproto's name of an input reads as here, lower case.
        let expected = |name: &str| -> String {
            let (head, tail) = name.split_once('-').unwrap_or((name, ""));
            match (head, tail) {
                ("l3", _) => "left stick click (l3)".into(),
                ("r3", _) => "right stick click (r3)".into(),
                ("dpad", way) => format!("d-pad {way}"),
                ("clutch", "") => "sensitivity clutch: both sticks".into(),
                ("clutch", side) => format!("sensitivity clutch: {side} stick"),
                ("touchpad", _) => "touchpad button".into(),
                ("ls", way) => format!("left stick {way}"),
                ("rs", way) => format!("right stick {way}"),
                _ => name.into(),
            }
        };
        let names = pad_input_names();
        assert_eq!(names.len(), rzproto::PadInput::ALL.len());
        let mut worded = 0;
        for (i, (name, input)) in rzproto::PadInput::ALL.iter().enumerate() {
            assert_eq!(names[i].to_lowercase(), expected(name), "input {i}");
            assert_eq!(pad_input(*input), names[i]);
            worded += printed_input(name).is_none() as usize;
        }
        // Every worded name is used, none left over.
        assert_eq!(worded, EN.pad_inputs_worded.len());
        assert_eq!(pad_input(rzproto::PadInput(0xee)), "0xee");
        set(Lang::Pl);
        assert_eq!(pad_input(rzproto::PadInput(44)), "Krzyżak w górę");
        assert_eq!(pad_input(rzproto::PadInput(36)), "LB");
    }
}
