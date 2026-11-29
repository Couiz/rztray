//! The settings window's frame: pages, status, messages, number fields.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! window_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// In `settings::pages::Page::ALL` order.
            pages: [&'static str; 15] =
                ["Performance", "Sensor", "Buttons", "Lighting", "Screen & dial", "Keys", "Scroll", "Analog",
                 "Laptop", "Audio", "Controller", "Camera", "Accessory", "Power & device",
                 "rztray settings"],
                ["Wydajność", "Sensor", "Przyciski", "Podświetlenie", "Ekran i pokrętło", "Klawisze", "Przewijanie",
                 "Klawisze analogowe", "Laptop", "Dźwięk", "Kontroler", "Kamera", "Akcesoria",
                 "Zasilanie i urządzenie", "Ustawienia rztray"];
            saved_device: &'static str = "Saved to device", "Zapisano w urządzeniu";
            /// What the header's icon buttons say under the pointer: the
            /// action and its key (`model::shortcut`).
            tip_undo: &'static str = "Undo (Ctrl+Z)", "Cofnij (Ctrl+Z)";
            tip_redo: &'static str = "Redo (Ctrl+Y)", "Ponów (Ctrl+Y)";
            tip_refresh: &'static str =
                "Read again from the device (F5)", "Odczytaj ponownie z urządzenia (F5)";
            /// A page of a device whose reads of that page all failed.
            page_unread: &'static str =
                "The device did not answer the reads of this page's settings.",
                "Urządzenie nie odpowiedziało na odczyt ustawień z tej strony.";
            /// A connected device rztray cannot talk to yet.
            unsupported_device: &'static str =
                "rztray cannot change this device's settings yet.",
                "rztray nie potrafi jeszcze zmieniać ustawień tego urządzenia.";
            /// The card with Save diagnostics, on Power & device of an
            /// untested device.
            diagnostics: &'static str = "Diagnostics", "Diagnostyka";
            diagnostics_desc: &'static str =
                "A report of what this device answers, for us to check its support. It only reads: nothing on the device changes.",
                "Raport z odpowiedzi urządzenia, dzięki któremu sprawdzimy jego obsługę. Tylko odczyt: nic w urządzeniu się nie zmienia.";
            save_diagnostics: &'static str = "Save diagnostics", "Zapisz diagnostykę";
            saving_diagnostics: &'static str =
                "Reading the device...", "Odczytywanie urządzenia...";
            /// Save diagnostics came back after the device's links changed
            /// (a cable plugged in or pulled): the report may be another
            /// unit's.
            device_changed_not_saved: &'static str =
                "the device changed while it was read (a cable plugged in or pulled). Try again.",
                "urządzenie zmieniło się podczas odczytu (podłączono lub odłączono kabel). Spróbuj ponownie.";
            /// The save dialog's file types.
            text_files: &'static str = "Text files", "Pliki tekstowe";
            all_files: &'static str = "All files", "Wszystkie pliki";
            cannot_open_window: &'static str =
                "Cannot open the settings window.",
                "Nie można otworzyć okna ustawień.";
            try_again: &'static str = "Try again", "Spróbuj ponownie";
            saving: &'static str = "Saving...", "Zapisywanie...";
            not_saved: &'static str = "Not saved", "Nie zapisano";
            saved: &'static str = "Saved to mouse", "Zapisano w myszy";
            saved_keyboard: &'static str = "Saved to keyboard", "Zapisano w klawiaturze";
            /// A snapshot changed a setting outside this window, invalidating undo.
            changed_elsewhere: &'static str = "Changed outside this window", "Zmieniono poza oknem";
            /// The header's status after a read, before anything was
            /// saved: what the window shows is what the device holds.
            read_mouse: &'static str = "Read from mouse", "Odczytano z myszy";
            read_keyboard: &'static str = "Read from keyboard", "Odczytano z klawiatury";
            read_device: &'static str = "Read from device", "Odczytano z urządzenia";
            /// After a write to a device that does not keep its settings.
            applied: &'static str = "Applied", "Zastosowano";
            change_anyway: &'static str =
                "Change it anyway? Ctrl+Z undoes the change.",
                "Zmienić mimo to? Ctrl+Z cofa zmianę.";
            warn_no_click: &'static str =
                "No button will left-click or right-click any more, so this window could no longer be used with the mouse.",
                "Żaden przycisk nie będzie już wykonywał lewego ani prawego kliknięcia, więc tego okna nie da się obsłużyć myszą.";
            warn_left_button: &'static str =
                "The left button will no longer click.",
                "Lewy przycisk przestanie klikać.";
        }
    };
}

/// A device's lighting brightness in its card's summary: a bare "70 %"
/// beside the battery ring reads as the battery's.
pub fn light_level(percent: u8) -> String {
    match lang() {
        Lang::En => format!("Lighting {percent} %"),
        Lang::Pl => format!("Podświetlenie {percent} %"),
    }
}

/// A device's lighting effect in its card's summary, when no brightness
/// before it says what the effect is of.
pub fn light_effect(effect: &str) -> String {
    match lang() {
        Lang::En => format!("Lighting: {effect}"),
        Lang::Pl => format!("Podświetlenie: {effect}"),
    }
}

/// Under or over the sidebar's device cards: how many more there are
/// that way.
pub fn more_devices(n: usize, down: bool) -> String {
    let arrow = if down { '↓' } else { '↑' };
    match lang() {
        Lang::En => format!("{arrow} {n} more"),
        Lang::Pl => format!("{arrow} jeszcze {n}"),
    }
}

pub fn not_saved_because(e: &str) -> String {
    match lang() {
        Lang::En => format!("Not saved: {e}"),
        Lang::Pl => format!("Nie zapisano: {e}"),
    }
}

/// Where Save diagnostics wrote its report.
pub fn diagnostics_saved(path: &str) -> String {
    match lang() {
        Lang::En => format!("Saved to {path}"),
        Lang::Pl => format!("Zapisano w {path}"),
    }
}

pub fn cannot_read_keyboard(e: &str) -> String {
    match lang() {
        Lang::En => format!("Cannot read the keyboard settings.\n\n{e}"),
        Lang::Pl => format!("Nie można odczytać ustawień klawiatury.\n\n{e}"),
    }
}

pub fn cannot_read_settings(e: &str) -> String {
    match lang() {
        Lang::En => format!("Cannot read the mouse settings.\n\n{e}"),
        Lang::Pl => format!("Nie można odczytać ustawień myszy.\n\n{e}"),
    }
}

pub fn cannot_read_device(e: &str) -> String {
    match lang() {
        Lang::En => format!("Cannot read the device settings.\n\n{e}"),
        Lang::Pl => format!("Nie można odczytać ustawień urządzenia.\n\n{e}"),
    }
}

/// What a number field takes, for [`enter_range`].
#[derive(Clone, Copy)]
pub enum Quantity {
    Dpi,
    LiftOff,
    Landing,
    Angle,
    Minutes,
    Percent,
    Rate,
    Keys,
    Rpm,
    /// LEDs on an ARGB port.
    Leds,
}

pub fn enter_range(what: Quantity, min: i32, max: i32) -> String {
    use Quantity::*;
    match lang() {
        Lang::En => {
            let what = match what {
                Dpi => "a DPI",
                LiftOff => "a lift-off distance",
                Landing => "a landing distance",
                Angle => "an angle",
                Minutes => "a number of minutes",
                Percent => "a percentage",
                Rate => "a rate",
                Keys => "keys",
                Rpm => "a fan speed",
                Leds => "a number of LEDs",
            };
            format!("Enter {what} from {min} to {max}.")
        }
        Lang::Pl => {
            let what = match what {
                Dpi => "DPI",
                LiftOff => "wysokość podniesienia",
                Landing => "wysokość opuszczenia",
                Angle => "kąt",
                Minutes => "liczbę minut",
                Percent => "procent",
                Rate => "tempo",
                Keys => "klawisze",
                Rpm => "prędkość wentylatorów",
                Leds => "liczbę diod",
            };
            format!("Wpisz {what} od {min} do {max}.")
        }
    }
}

pub fn not_a_number(text: &str) -> String {
    match lang() {
        Lang::En => format!("“{text}” is not a number."),
        Lang::Pl => format!("„{text}” to nie liczba."),
    }
}
