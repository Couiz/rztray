//! The Camera page.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! camera_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// Hint below a camera control that the device reports as read-only.
            camera_readonly: &'static str = "The camera reports this control as read-only.", "Kamera zgłasza to ustawienie jako tylko do odczytu.";
            /// Hint below a camera control disabled while automatic mode is on.
            camera_manual_required: &'static str = "Turn off automatic mode to change this value.", "Wyłącz tryb automatyczny, żeby zmienić tę wartość.";
            /// In `rzproto::cap::camera::Control::ALL` order.
            camera_controls: [&'static str; rzproto::cap::camera::Control::ALL.len()] =
                ["Brightness", "Contrast", "Saturation", "Sharpness", "Gamma",
                 "White balance", "Backlight compensation", "Gain", "Anti-flicker",
                 "Exposure", "Focus", "Zoom", "Pan", "Tilt"],
                ["Jasność", "Kontrast", "Nasycenie", "Wyostrzanie", "Korekcja gamma",
                 "Balans bieli", "Kompensacja tła", "Wzmocnienie", "Redukcja migotania",
                 "Ekspozycja", "Ostrość", "Powiększenie", "Przesunięcie w poziomie", "Przesunięcie w pionie"];
            /// In `rzproto::cap::camera::Control::ALL` order.
            camera_controls_desc: [&'static str; rzproto::cap::camera::Control::ALL.len()] =
                ["How light the picture is.",
                 "The difference between light and dark parts.",
                 "How strong the colours are.",
                 "How crisp edges look.",
                 "How light the middle tones are.",
                 "Makes white look white under warm or cool light, in kelvin.",
                 "Brightens a face against a bright window behind it.",
                 "Amplifies the picture in low light, with more noise.",
                 "Matches the frame rate to the mains frequency, so lights do not flicker.",
                 "How long each frame takes in light: shorter is darker but sharper in motion.",
                 "The distance the lens focuses at.",
                 "How close the picture is.",
                 "Turns the picture left or right, in degrees.",
                 "Turns the picture up or down, in degrees."],
                ["Jak jasny jest obraz.",
                 "Różnica między jasnymi a ciemnymi częściami obrazu.",
                 "Jak intensywne są kolory.",
                 "Jak wyraźne są krawędzie.",
                 "Jak jasne są półcienie.",
                 "Sprawia, że biel jest biała przy ciepłym lub zimnym świetle, w kelwinach.",
                 "Rozjaśnia twarz na tle jasnego okna.",
                 "Wzmacnia obraz przy słabym świetle, kosztem szumu.",
                 "Dopasowuje klatki do częstotliwości sieci, żeby światło nie migotało.",
                 "Jak długo każda klatka zbiera światło: krócej jest ciemniej, ale ostrzej w ruchu.",
                 "Odległość, na którą obiektyw ustawia ostrość.",
                 "Jak blisko jest obraz.",
                 "Przesuwa obraz w lewo lub w prawo, w stopniach.",
                 "Przesuwa obraz w górę lub w dół, w stopniach."];
            camera_auto: &'static str = "Automatic", "Automatycznie";
            /// The anti-flicker choices: off and automatic (the others
            /// are 50 Hz and 60 Hz).
            camera_flicker_off: &'static str = "Off", "Wył.";
            camera_flicker_auto: &'static str = "Auto", "Autom.";
            camera_note: &'static str =
                "Most cameras forget these settings when unplugged, and an app that opens the camera may set its own. While another app is using the camera, it may refuse changes.",
                "Większość kamer zapomina te ustawienia po odłączeniu, a aplikacja, która otwiera kamerę, może ustawić własne. Gdy kamery używa inna aplikacja, kamera może odrzucać zmiany.";
            camera_reset: &'static str = "Defaults", "Ustawienia domyślne";
            camera_reset_desc: &'static str =
                "Puts every control back to the camera's default. White balance, exposure and focus go back to automatic.",
                "Przywraca domyślne wartości wszystkich ustawień kamery. Balans bieli, ekspozycja i ostrość wracają do trybu automatycznego.";
            camera_reset_button: &'static str = "Reset", "Przywróć";
            camera_busy: &'static str =
                "Another app is using the camera, or Windows' camera privacy settings keep desktop apps out (Settings, Privacy & security, Camera). Close the other app and try again.",
                "Kamery używa inna aplikacja albo ustawienia prywatności Windows nie dopuszczają aplikacji klasycznych (Ustawienia, Prywatność i zabezpieczenia, Aparat). Zamknij inną aplikację i spróbuj ponownie.";
        }
    };
}

/// The name of camera control `c`.
pub fn camera_control(c: rzproto::cap::camera::Control) -> (&'static str, &'static str) {
    let i = rzproto::cap::camera::Control::ALL
        .iter()
        .position(|x| *x == c)
        .unwrap_or(0);
    let t = super::t();
    (t.camera_controls[i], t.camera_controls_desc[i])
}

/// A camera value typed outside the camera's range.
pub fn enter_camera_value(min: i32, max: i32) -> String {
    match lang() {
        Lang::En => format!("Enter a value from {min} to {max}."),
        Lang::Pl => format!("Wpisz wartość od {min} do {max}."),
    }
}

/// An anti-flicker choice: off, 50 Hz, 60 Hz or automatic.
pub fn flicker_choice(v: i32) -> String {
    let t = super::t();
    match v {
        0 => t.camera_flicker_off.into(),
        1 => "50 Hz".into(),
        2 => "60 Hz".into(),
        3 => t.camera_flicker_auto.into(),
        _ => v.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::lock_lang;
    use super::super::{set, Lang};
    use super::*;
    use rzproto::cap::camera::Control;

    #[test]
    fn controls_follow_rzproto() {
        let _lang = lock_lang();
        set(Lang::En);
        for c in Control::ALL {
            let (name, desc) = camera_control(c);
            assert!(!name.is_empty() && desc.ends_with('.'), "{c:?}");
        }
        assert_eq!(camera_control(Control::WhiteBalance).0, "White balance");
        assert_eq!(camera_control(Control::Tilt).0, "Tilt");
        assert_eq!(flicker_choice(1), "50 Hz");
        assert_eq!(flicker_choice(3), "Auto");
        assert_eq!(enter_camera_value(-10, 10), "Enter a value from -10 to 10.");
        set(Lang::Pl);
        assert_eq!(camera_control(Control::Focus).0, "Ostrość");
        assert_eq!(flicker_choice(0), "Wył.");
    }
}
