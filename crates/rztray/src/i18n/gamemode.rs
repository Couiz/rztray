//! The game mode card of keyboards whose firmware stores what game mode
//! locks (the title is the Lighting page's `game_mode`).

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! gamemode_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            game_locks_desc: &'static str =
                "The keyboard's own game mode, shown by its LED. While it is on, the keyboard blocks the Windows key and the shortcuts switched on below.",
                "Wbudowany tryb gry klawiatury, sygnalizowany diodą. Gdy jest włączony, klawiatura blokuje klawisz Windows i skróty włączone poniżej.";
            game_lock_win: &'static str =
                "Windows key: always blocked", "Klawisz Windows: zawsze zablokowany";
            game_lock_alt_tab: &'static str = "Block Alt+Tab", "Blokuj Alt+Tab";
            game_lock_alt_f4: &'static str = "Block Alt+F4", "Blokuj Alt+F4";
        }
    };
}

/// A custom combo's switch: its number (1-based) and keys.
pub fn game_lock_combo(n: u8, keys: &str) -> String {
    match lang() {
        Lang::En => format!("Block custom shortcut {n} ({keys})"),
        Lang::Pl => format!("Blokuj własny skrót {n} ({keys})"),
    }
}

/// Where the locks are kept: in the keyboard, for onboard profile `slot`
/// on a keyboard with profiles.
pub fn game_locks_saved(slot: Option<u8>) -> String {
    match (lang(), slot) {
        (Lang::En, Some(n)) => format!("Saved in the keyboard, in onboard profile {n}."),
        (Lang::En, None) => "Saved in the keyboard.".into(),
        (Lang::Pl, Some(n)) => format!("Zapisane w klawiaturze, w profilu {n}."),
        (Lang::Pl, None) => "Zapisane w klawiaturze.".into(),
    }
}
