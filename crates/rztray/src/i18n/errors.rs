//! Errors from the devices.

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! errors_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            mouse_not_found: &'static str =
                "Mouse not found. Plug in the cable or the dongle.",
                "Nie znaleziono myszy. Podłącz kabel albo odbiornik.";
            mouse_asleep: &'static str =
                "The mouse is asleep or out of range. Move it and try again.",
                "Mysz jest uśpiona albo poza zasięgiem. Porusz nią i spróbuj ponownie.";
            keyboard_not_found: &'static str =
                "Keyboard not found. Plug in the cable or the dongle.",
                "Nie znaleziono klawiatury. Podłącz kabel albo odbiornik.";
            keyboard_asleep: &'static str =
                "The keyboard is asleep or out of range. Press a key and try again.",
                "Klawiatura jest uśpiona albo poza zasięgiem. Naciśnij klawisz i spróbuj ponownie.";
        }
    };
}
