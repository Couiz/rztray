//! The Buttons page and the button and key editor.

use super::{lang, t, Lang, EN};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! buttons_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// Below changed button tiles on mouse and controller pages: explains the accent dot.
            changed_legend: &'static str = "changed", "zmieniony";
            /// In [`crate::editor::BUTTONS`] order. The part before " (" names the
            /// button on the picture of the mouse.
            buttons: [&'static str; crate::editor::BUTTONS.len()] =
                ["Left", "Right", "Middle (wheel click)", "Back (side)", "Forward (side)",
                 "Wheel up", "Wheel down", "Bottom (DPI)"],
                ["Lewy", "Prawy", "Środkowy (kliknięcie kółkiem)", "Wstecz (boczny)", "Dalej (boczny)",
                 "Kółko w górę", "Kółko w dół", "Dolny (DPI)"];
            /// Action types, in the order of the indexes in [`crate::editor`].
            types: [&'static str; crate::editor::TYPE_COUNT] =
                ["Mouse", "Key", "Media", "DPI", "Double click", "Mouse turbo", "Key turbo", "Disabled",
                 "Profile", "Power", "Hypershift"],
                ["Przycisk myszy", "Klawisz", "Multimedia", "DPI", "Dwuklik", "Turbo przycisku",
                 "Turbo klawisza", "Wyłączony", "Profil", "Zasilanie", "Hypershift"];
            /// Profile key actions: cycle up, cycle down, next, previous, profile 1 to 4.
            profile_actions: [&'static str; 8] =
                ["Cycle up", "Cycle down", "Next", "Previous", "Profile 1", "Profile 2", "Profile 3",
                 "Profile 4"],
                ["Następny (w kółko)", "Poprzedni (w kółko)", "Następny", "Poprzedni", "Profil 1",
                 "Profil 2", "Profil 3", "Profil 4"];
            /// In `rzproto::PowerAction::ALL` order.
            power_actions: [&'static str; 3] =
                ["Power", "Sleep", "Wake"],
                ["Zasilanie", "Uśpienie", "Wybudzenie"];
            /// Mouse button actions, in `rzproto::MouseButton::ALL` order. English
            /// keeps rzctl's names.
            mouse_buttons: [&'static str; rzproto::MouseButton::ALL.len()] =
                ["left", "right", "middle", "back", "forward", "wheel-up", "wheel-down", "wheel-left",
                 "wheel-right"],
                ["lewy", "prawy", "środkowy", "wstecz", "dalej", "kółko w górę", "kółko w dół",
                 "kółko w lewo", "kółko w prawo"];
            /// The same actions as the window names them, on a button's chip
            /// and in the editor's list: `mouse_buttons` are rzctl's words.
            mouse_actions: [&'static str; rzproto::MouseButton::ALL.len()] =
                ["Left click", "Right click", "Middle click", "Back", "Forward", "Scroll up",
                 "Scroll down", "Scroll left", "Scroll right"],
                ["Lewy klik", "Prawy klik", "Środkowy klik", "Wstecz", "Dalej", "Przewijanie w górę",
                 "Przewijanie w dół", "Przewijanie w lewo", "Przewijanie w prawo"];
            /// Media keys, in `rzproto::keys::MEDIA` order. English keeps rzctl's names.
            media: [&'static str; rzproto::keys::MEDIA.len()] =
                ["volume-up", "volume-down", "mute", "play-pause", "next", "previous", "stop",
                 "calculator", "mail", "browser", "explorer"],
                ["głośniej", "ciszej", "wycisz", "odtwórz/wstrzymaj", "następny utwór",
                 "poprzedni utwór", "zatrzymaj", "kalkulator", "poczta", "przeglądarka",
                 "eksplorator plików"];
            /// DPI actions: cycle up, cycle down, stage up, stage down, clutch.
            dpi_actions: [&'static str; 5] =
                ["Cycle up", "Cycle down", "Stage up", "Stage down", "Clutch (hold)"],
                ["Następny (w kółko)", "Poprzedni (w kółko)", "Poziom w górę", "Poziom w dół",
                 "Clutch DPI (przytrzymaj)"];
            /// The same, short, under a button's name on the picture.
            dpi_actions_short: [&'static str; 5] =
                ["DPI: next", "DPI: previous", "DPI: up", "DPI: down", "DPI clutch"],
                ["DPI: następny", "DPI: poprzedni", "DPI: w górę", "DPI: w dół", "Clutch DPI"];
            layers: [&'static str; 2] = ["Normal", "Hypershift"], ["Podstawowa", "Hypershift"];
            buttons_desc: &'static str =
                "What each button does.",
                "Co robi każdy przycisk.";
            hypershift_desc: &'static str =
                "Works while a Hypershift button is held.",
                "Działa, gdy trzymasz przycisk Hypershift.";
            /// Under the bottom button on the picture.
            bottom_lower: &'static str = "bottom", "dolny";
            /// What a button does, under its name, where no list has it.
            double_click_action: &'static str = "Double click", "Dwuklik";
            disabled_action: &'static str = "Disabled", "Wyłączony";
            /// The same on a keyboard's key, which is small.
            disabled_cap: &'static str = "off", "wył.";
            other_action: &'static str = "Other (macro?)", "Inne (makro?)";
            /// Over the chips of the buttons the picture of the mouse does
            /// not show.
            buttons_off_picture: &'static str =
                "This model's other buttons. The picture does not show them: where they sit on the body is not known here.",
                "Pozostałe przyciski tego modelu. Rysunek ich nie pokazuje: ich miejsce na obudowie nie jest tu znane.";
            /// Sets the selected button back to what it does out of the box.
            reset_button: &'static str = "Reset this button", "Przywróć ten przycisk";
            /// The same for a keyboard's or keypad's key.
            reset_key: &'static str = "Reset this key", "Przywróć ten klawisz";
            /// In the box that takes key presses, while it waits for them.
            press_keys: &'static str = "Press the keys…", "Naciśnij klawisze…";
            /// In that box at rest, after the keys: a click starts taking them.
            record: &'static str = "Record", "Nagraj";
            /// Between that box and the field the keys are typed into.
            or: &'static str = "or", "lub";
            /// The empty field's placeholder: it follows `or`.
            or_type_keys: &'static str = "type, e.g. ctrl+f13", "wpisz, np. ctrl+f13";
            /// Buttons not on the picture of the mouse, by the catalog's name
            /// for them; the others are made by [`button_name`].
            wheel_tilt_left: &'static str = "Wheel tilt left", "Przechył kółka w lewo";
            wheel_tilt_right: &'static str = "Wheel tilt right", "Przechył kółka w prawo";
            dpi_up_button: &'static str = "DPI up", "DPI w górę";
            dpi_down_button: &'static str = "DPI down", "DPI w dół";
            profile_button: &'static str = "Profile button", "Przycisk profilu";
            clutch_button: &'static str = "DPI clutch", "Clutch DPI";
            keys: &'static str = "Keys", "Klawisze";
            rate: &'static str = "Rate", "Tempo";
            button: &'static str = "Button", "Przycisk";
            media_key: &'static str = "Media key", "Multimedia";
            action: &'static str = "Action", "Akcja";
            dpi_while_held: &'static str = "DPI while held", "DPI przy przytrzymaniu";
            clicks_per_second: &'static str = "Clicks per second", "Kliknięć na sekundę";
            hint_capturing: &'static str =
                "Ctrl, Shift, Alt and Win held with the key are kept. Esc or a click elsewhere cancels.",
                "Ctrl, Shift, Alt i Win wciśnięte z klawiszem zostaną dodane. Esc lub kliknięcie obok anuluje.";
            hint_typing: &'static str =
                "Join keys with +, like ctrl+shift+f13 or esc. Enter sets them, Esc cancels.",
                "Łącz klawisze znakiem +, np. ctrl+shift+f13 albo esc. Enter zatwierdza, Esc anuluje.";
            hint_dpi: &'static str =
                "Cycle wraps around after the last stage; up and down stop there.",
                "„W kółko” po ostatnim poziomie wraca do pierwszego; „w górę” i „w dół” zatrzymują się.";
            hint_mouse_turbo: &'static str =
                "Repeats the click while the button is held.",
                "Powtarza kliknięcie, dopóki przycisk jest wciśnięty.";
            hint_key_turbo: &'static str =
                "Repeats the keys while the button is held.",
                "Powtarza klawisze, dopóki przycisk jest wciśnięty.";
            hint_double_click: &'static str =
                "One press sends a left double click.",
                "Jedno naciśnięcie wysyła podwójne kliknięcie lewym przyciskiem.";
            hint_disabled: &'static str = "The button does nothing.", "Przycisk nic nie robi.";
            hint_profile: &'static str =
                "Switches the keyboard's onboard profile.",
                "Przełącza profil zapisany w klawiaturze.";
            hint_power: &'static str =
                "Sends the system power key.",
                "Wysyła systemowy klawisz zasilania.";
            hint_hypershift: &'static str =
                "Works like Fn: hold it for the Hypershift layer.",
                "Działa jak Fn: przytrzymaj, aby użyć warstwy Hypershift.";
            hint_raw: &'static str = "Pick a type above to replace it.", "Wybierz typ powyżej, aby to zastąpić.";
            cannot_hook_keyboard: &'static str =
                "Cannot read the keyboard to capture keys.",
                "Nie można odczytać klawiatury, aby przechwycić klawisze.";
            key_unassignable: &'static str =
                "That key cannot be assigned.",
                "Tego klawisza nie można przypisać.";
        }
    };
}

/// The catalog's names of the buttons on the picture of the mouse, in
/// [`crate::editor::BUTTONS`] order.
const ON_PICTURE: [&str; crate::editor::BUTTONS.len()] = [
    "left",
    "right",
    "middle",
    "back",
    "forward",
    "wheel-up",
    "wheel-down",
    "bottom",
];

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// A mouse button's name, from the catalog's name for it (`side-3`,
/// `wheel-left`, `button-106`): never that name itself. A name of no
/// pattern known here is tidied up: `thumb-rest` is "Thumb rest".
pub fn button_name(catalog: &str) -> String {
    let text = t();
    if let Some(b) = ON_PICTURE.iter().position(|n| *n == catalog) {
        return text.buttons[b].to_string();
    }
    let known = match catalog {
        "wheel-left" => Some(text.wheel_tilt_left),
        "wheel-right" => Some(text.wheel_tilt_right),
        "dpi-up" => Some(text.dpi_up_button),
        "dpi-down" => Some(text.dpi_down_button),
        "profile" => Some(text.profile_button),
        "clutch" => Some(text.clutch_button),
        _ => None,
    };
    if let Some(name) = known {
        return name.to_string();
    }
    let (side, button, of, extra) = match lang() {
        Lang::En => ("Side", "Button", "of", "Extra button"),
        Lang::Pl => ("Boczny", "Przycisk", "z", "Dodatkowy przycisk"),
    };
    // `side-3`, `button-106`, and the panels of 7 and of 12 side buttons
    // a mouse can have both of: `side12-3` is "Side 3 of 12".
    match catalog.rsplit_once('-').filter(|(_, n)| digits(n)) {
        Some(("side", n)) => return format!("{side} {n}"),
        // A button the catalog has only a number for: the number is the
        // firmware's, not a place, so it goes in brackets (the editor's
        // title shows it, the chip does not).
        Some(("button", n)) => return format!("{extra} (id {n})"),
        Some((panel, n)) => {
            if let Some(count) = panel.strip_prefix("side").filter(|c| digits(c)) {
                return format!("{side} {n} {of} {count}");
            }
        }
        None => {}
    }
    // The controllers' `m1`, as printed on the device.
    if catalog.len() <= 2 && catalog.bytes().any(|b| b.is_ascii_digit()) {
        return catalog.to_uppercase();
    }
    let words: Vec<&str> = catalog
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let tidy = words.join(" ");
    let mut chars = tidy.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => button.to_string(),
    }
}

/// A profile key action, short.
pub fn profile_action(p: rzproto::ProfileAction) -> String {
    use rzproto::ProfileAction::*;
    let i = match p {
        CycleUp => 0,
        CycleDown => 1,
        Next => 2,
        Previous => 3,
        Select(n) => 3 + n.clamp(1, 4) as usize,
    };
    t().profile_actions[i].to_string()
}

pub fn power_action(p: rzproto::PowerAction) -> &'static str {
    let i = rzproto::PowerAction::ALL.iter().position(|(_, a)| *a == p);
    i.map_or("?", |i| t().power_actions[i])
}

/// Keys typed into the key field that do not parse; `e` is rzproto's reason.
pub fn bad_keys(text: &str, e: &str) -> String {
    match lang() {
        Lang::En => {
            let mut e = e.chars();
            let e: String = e
                .next()
                .map(|c| c.to_ascii_uppercase())
                .into_iter()
                .chain(e)
                .collect();
            format!("{e}. Type keys like f13 or ctrl+shift+f13.")
        }
        Lang::Pl => {
            format!("Nie rozpoznano „{text}”. Wpisz klawisze np. jako f13 albo ctrl+shift+f13.")
        }
    }
}

/// The button editor's title: "Back (side) · Normal layer".
pub fn button_on_layer(button: &str, layer: usize) -> String {
    match lang() {
        Lang::En => format!("{button} · {} layer", EN.layers[layer]),
        Lang::Pl => {
            let layer = if layer == 0 {
                "podstawowa"
            } else {
                "Hypershift"
            };
            format!("{button} · warstwa {layer}")
        }
    }
}

/// A turbo action under a button's name: "Turbo: left 10/s".
pub fn turbo(what: &str, rate: u16) -> String {
    format!("Turbo: {what} {rate}/s")
}

/// A list value as the window shows it: rzctl's `volume-up` is
/// "Volume up".
pub fn sentence(s: &str) -> String {
    let s = s.replace('-', " ");
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => s,
    }
}

/// A mouse button action as the window names it, by its place in
/// `rzproto::MouseButton::ALL`.
pub fn mouse_action(b: rzproto::MouseButton) -> &'static str {
    let i = rzproto::MouseButton::ALL.iter().position(|(_, m)| *m == b);
    i.map_or("?", |i| t().mouse_actions[i])
}

/// A DPI clutch under a button's name: "DPI clutch 400".
pub fn clutch(dpi: &str) -> String {
    format!("{} {dpi}", t().dpi_actions_short[4])
}

pub fn set_by_other(action: &str) -> String {
    match lang() {
        Lang::En => format!("Set by other software: {action}"),
        Lang::Pl => format!("Ustawione przez inny program: {action}"),
    }
}

/// A mouse button action's name, by its place in `rzproto::MouseButton::ALL`.
pub fn mouse_button(b: rzproto::MouseButton) -> &'static str {
    let i = rzproto::MouseButton::ALL.iter().position(|(_, m)| *m == b);
    i.map_or("?", |i| t().mouse_buttons[i])
}

/// A media key's name, `None` for a usage rztray does not know.
pub fn media(usage: u16) -> Option<&'static str> {
    let i = rzproto::keys::MEDIA.iter().position(|(_, u)| *u == usage)?;
    Some(t().media[i])
}

/// Restores the counted assignments with known factory defaults.
pub fn restore_all(n: usize) -> String {
    match super::lang() {
        super::Lang::En => format!("Restore changed ({n})"),
        super::Lang::Pl => format!("Przywróć zmienione ({n})"),
    }
}
#[cfg(test)]
mod tests {
    use super::super::{set, tests::lock_lang};
    use super::*;

    #[test]
    fn buttons_are_not_named_as_the_catalog_names_them() {
        let _lang = lock_lang();
        let cases = [
            ("side-3", "Side 3", "Boczny 3"),
            ("side-4", "Side 4", "Boczny 4"),
            ("side12-11", "Side 11 of 12", "Boczny 11 z 12"),
            ("side7-7", "Side 7 of 7", "Boczny 7 z 7"),
            ("wheel-left", "Wheel tilt left", "Przechył kółka w lewo"),
            ("wheel-right", "Wheel tilt right", "Przechył kółka w prawo"),
            ("dpi-up", "DPI up", "DPI w górę"),
            ("dpi-down", "DPI down", "DPI w dół"),
            ("profile", "Profile button", "Przycisk profilu"),
            ("clutch", "DPI clutch", "Clutch DPI"),
            (
                "button-106",
                "Extra button (id 106)",
                "Dodatkowy przycisk (id 106)",
            ),
            ("wheel-up", "Wheel up", "Kółko w górę"),
            ("m1", "M1", "M1"),
            ("share", "Share", "Share"),
            // Names of no pattern known: tidied up.
            ("thumb-rest", "Thumb rest", "Thumb rest"),
            ("side-x", "Side x", "Side x"),
            ("", "Button", "Przycisk"),
            ("-", "Button", "Przycisk"),
        ];
        for (catalog, en, pl) in cases {
            set(Lang::En);
            assert_eq!(button_name(catalog), en);
            set(Lang::Pl);
            assert_eq!(button_name(catalog), pl);
        }
        // Every name in the catalog: readable, and no two buttons of a
        // device named alike.
        let mut seen = 0;
        for lang in [Lang::En, Lang::Pl] {
            set(lang);
            for info in rzproto::catalog::all() {
                let defs = info.caps.iter().find_map(|c| match c {
                    rzproto::catalog::Cap::Buttons { ids, .. } => Some(*ids),
                    _ => None,
                });
                let mut names: Vec<String> = Vec::new();
                for def in defs.unwrap_or(&[]) {
                    let name = button_name(def.name);
                    let first = name.chars().next();
                    assert!(
                        !name.contains('-') && first.is_some_and(char::is_uppercase),
                        "{}: {name}",
                        def.name
                    );
                    assert!(!names.contains(&name), "{}: {name} twice", info.name);
                    names.push(name);
                    seen += 1;
                }
            }
        }
        assert!(seen > 1000, "{seen}");
    }
}
