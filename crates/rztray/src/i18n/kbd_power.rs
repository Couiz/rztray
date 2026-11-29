//! The keyboard's Power & device page.

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! kbd_power_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            kbd_sleep_desc: &'static str =
                "Idle time on battery before the keyboard sleeps.",
                "Czas bezczynności na baterii, po którym klawiatura usypia.";
            dim: &'static str = "Dim the backlight", "Przygaszanie podświetlenia";
            dim_desc: &'static str =
                "Idle time on battery before the backlight dims to 20 %.",
                "Czas bezczynności na baterii, po którym podświetlenie przygasa do 20 %.";
            kbd_low_battery_desc: &'static str =
                "Battery level at which the keyboard switches to low-power mode.",
                "Poziom baterii, przy którym klawiatura przechodzi w tryb oszczędzania energii.";
        }
    };
}
