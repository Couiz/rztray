//! The keyboard's Keys page.

use super::{button_on_layer, lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! keys_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            kbd_hypershift_desc: &'static str =
                "Works while Fn or Hypershift is held.",
                "Działa, gdy trzymasz Fn lub Hypershift.";
            reading_keys: &'static str =
                "Reading the keys from the keyboard...",
                "Odczytywanie klawiszy z klawiatury...";
            /// A keypad's own keys, in `rzproto::cap::keys::KEYPAD_KEYS`
            /// order: Hypershift, profile, keymap, the thumbstick's button.
            keypad_keys: [&'static str; rzproto::cap::keys::KEYPAD_KEYS.len()] =
                ["Hypershift", "Profile", "Keymap", "Stick"],
                ["Hypershift", "Profil", "Mapa klawiszy", "Drążek"];
        }
    };
}

pub fn cannot_read_keys(e: &str) -> String {
    match lang() {
        Lang::En => format!("Cannot read the keys.\n\n{e}"),
        Lang::Pl => format!("Nie można odczytać klawiszy.\n\n{e}"),
    }
}

/// Above the keyboard on the Keys page.
pub fn keys_desc(profile: u8) -> String {
    match lang() {
        Lang::En => format!("Profile {profile}, set with the profile key."),
        Lang::Pl => format!("Profil {profile}, wybierany klawiszem profilu."),
    }
}

/// The key editor's title: "Caps Lock · Normal layer".
pub fn key_on_layer(key: &str, layer: usize) -> String {
    button_on_layer(key, layer)
}

/// A key's name with its firmware key id, for a board whose key set has
/// two ids for scan code 0x2B: `\ (key id 29)`.
pub fn key_with_id(key: &str, id: u8) -> String {
    match lang() {
        Lang::En => format!("{key} (key id {id})"),
        Lang::Pl => format!("{key} (id klawisza {id})"),
    }
}

/// A short label for a Razer key code (a key the OS does not see) on a
/// product's picture: the media keys and dials, as the product apps
/// assign them. `None` for codes not known.
pub fn razer_key(product: u16, code: u8) -> Option<&'static str> {
    let (en, pl) = match (product, code) {
        (_, 80) => ("Vol−", "Głoś−"),
        (_, 81) => ("Vol+", "Głoś+"),
        // The Cynosa V2's mute key; a dial's press elsewhere.
        (0x025e, 82) => ("Mute", "Wycisz"),
        (_, 82) => ("Dial", "Pokr."),
        (_, 83) => ("Next", "Nast."),
        (_, 84) => ("Prev", "Pop."),
        (_, 85) => ("Play", "Odtw."),
        (_, 96 | 103) => ("Knob", "Gałka"),
        (_, 99) => ("L1", "L1"),
        (_, 100) => ("L2", "L2"),
        (_, 101) => ("L3", "L3"),
        (0x02f0, 246) => ("Xbox", "Xbox"),
        (_, 247) => ("AI", "AI"),
        _ => return None,
    };
    Some(match lang() {
        Lang::En => en,
        Lang::Pl => pl,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{set, tests::lock_lang};
    use super::*;

    #[test]
    fn keys_named_with_their_id() {
        let _lang = lock_lang();
        assert_eq!(key_with_id("#", 42), "# (key id 42)");
        set(Lang::Pl);
        assert_eq!(key_with_id("#", 42), "# (id klawisza 42)");
    }
}
