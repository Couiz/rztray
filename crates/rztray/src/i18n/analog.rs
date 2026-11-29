//! The Analog page: actuation, rapid trigger, Snap Tap, the bottom dead
//! zone and dual-key priority.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! analog_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// Disabled scope cell before a map key is selected.
            analog_selected_key: &'static str = "Selected key", "Wybrany klawisz";
            /// Map caption on a board without common values.
            analog_select_key: &'static str = "Click a key on the map.", "Kliknij klawisz na mapie.";
            /// Accepts the proposed bulk edit inside the editor card.
            analog_replace: &'static str = "Replace", "Zastąp";
            /// Discards the proposed bulk edit inside the editor card.
            analog_cancel: &'static str = "Cancel", "Anuluj";
            /// Hint beside Snap Tap when no key pair is set and enabling is blocked.
            snap_pair_required: &'static str = "Add a key pair to turn this on.", "Dodaj parę klawiszy, żeby włączyć.";
            /// First scope cell below the map, for editing every key at once.
            all_keys: &'static str = "All keys", "Wszystkie klawisze";
            /// Standing warning below the common rows when per-key values are unknown.
            all_keys_desc: &'static str =
                "A change here also applies to keys set on their own.",
                "Zmiana obejmie też klawisze ustawione osobno.";
            /// Heads the actuation slider in either editor scope.
            actuation: &'static str = "Actuation point", "Punkt aktywacji";
            /// Explains the actuation slider while all keys are edited.
            actuation_all_desc: &'static str =
                "How far every key goes down before it presses.",
                "Jak głęboko trzeba wcisnąć każdy klawisz, aby zadziałał.";
            /// Explains the actuation slider for the selected map key.
            actuation_key_desc: &'static str =
                "How far this key goes down before it presses.",
                "Jak głęboko trzeba wcisnąć ten klawisz, aby zadziałał.";
            /// Labels the rapid trigger switch in either scope.
            rapid_trigger: &'static str = "Rapid trigger", "Szybkie wyzwalanie";
            /// Explains the rapid trigger switch for all keys.
            rapid_all_desc: &'static str =
                "Every key presses again as soon as it goes down and lets go as soon as it comes up, wherever it is.",
                "Każdy klawisz działa ponownie, gdy tylko ruszy w dół, i puszcza, gdy tylko ruszy w górę, niezależnie od położenia.";
            /// Explains the rapid trigger switch for the selected key.
            rapid_key_desc: &'static str =
                "This key presses again as soon as it goes down and lets go as soon as it comes up.",
                "Ten klawisz działa ponownie, gdy tylko ruszy w dół, i puszcza, gdy tylko ruszy w górę.";
            /// Labels the downward sensitivity slider below rapid trigger.
            rapid_press: &'static str = "Press sensitivity", "Czułość wciśnięcia";
            /// Explains downward travel beside the press sensitivity slider.
            rapid_press_desc: &'static str =
                "How far a key goes down again to press.",
                "Jak daleko klawisz musi ponownie zejść w dół, aby zadziałał.";
            /// Labels the upward sensitivity slider below rapid trigger.
            rapid_release: &'static str = "Release sensitivity", "Czułość zwolnienia";
            /// Explains upward travel beside the release sensitivity slider.
            rapid_release_desc: &'static str =
                "How far a key comes up to let go.",
                "Jak daleko klawisz musi wrócić w górę, aby puścił.";
            /// Labels the continuous trigger switch, only in all-keys scope.
            continuous_rapid: &'static str = "Continuous rapid trigger", "Ciągłe szybkie wyzwalanie";
            /// Explains full-travel triggering beside the continuous switch.
            continuous_rapid_desc: &'static str =
                "Rapid trigger stays on all the way up the key, not only below its actuation point.",
                "Szybkie wyzwalanie działa na całym skoku klawisza, nie tylko poniżej punktu aktywacji.";
            /// Labels the bottom dead zone choice, only in all-keys scope.
            dead_zone: &'static str = "Bottom dead zone", "Martwa strefa na dole";
            /// Explains the raw dead zone levels beside their choice.
            dead_zone_desc: &'static str =
                "Ignores small movements at the bottom of a press, so a key held down does not let go by itself. A higher level ignores more.",
                "Pomija drobne ruchy na dole skoku, aby przytrzymany klawisz sam nie puszczał. Wyższy poziom pomija więcej.";
            /// Heads the keyboard map card after the per-key read.
            each_key: &'static str = "Each key", "Każdy klawisz";
            /// Map caption on boards with common values, explaining selection and tint.
            each_key_desc: &'static str =
                "Click a key on the map. Tinted keys have their own settings.",
                "Kliknij klawisz na mapie. Wyróżnione mają własne ustawienia.";
            /// Shown in place of the map while the per-key read is pending.
            reading_analog: &'static str =
                "Reading the settings of each key...",
                "Odczytywanie ustawień każdego klawisza...";
            /// Labels the Snap Tap switch above the list of pairs.
            snap_tap: &'static str = "Snap Tap", "Funkcja Snap Tap";
            /// Explains pair priority beside the Snap Tap switch.
            snap_tap_desc: &'static str =
                "When both keys of a pair are down, only one of them counts.",
                "Gdy oba klawisze pary są wciśnięte, liczy się tylko jeden z nich.";
            /// In `rzproto::cap::analog::SnapMode::NAMES` order.
            snap_modes: [&'static str; rzproto::cap::analog::SnapMode::NAMES.len()] =
                ["Last pressed wins", "First key wins", "Second key wins", "Neutral: neither counts", "Deeper key wins"],
                ["Wygrywa ostatnio wciśnięty", "Wygrywa pierwszy", "Wygrywa drugi", "Żaden się nie liczy", "Wygrywa głębiej wciśnięty"];
            /// Button below Snap Tap pairs while another pair fits.
            add_pair: &'static str = "Add a pair", "Dodaj parę";
            /// Labels the dual-key priority switch above its key list.
            dual_key: &'static str = "Dual-key priority", "Priorytet przy dwóch klawiszach";
            /// Explains priority beside the dual-key switch.
            dual_key_desc: &'static str =
                "When one of these keys is down together with another key, it takes priority.",
                "Gdy jeden z tych klawiszy jest wciśnięty razem z innym, ma pierwszeństwo.";
            /// Button below priority keys while another key fits.
            add_key: &'static str = "Add a key", "Dodaj klawisz";
        }
    };
}

/// A Snap Tap mode Synapse does not send.
pub fn snap_mode_other(code: u8) -> String {
    match lang() {
        Lang::En => format!("Mode {code}"),
        Lang::Pl => format!("Tryb {code}"),
    }
}

/// Second scope cell below the map, naming the selected key.
pub fn key_own_settings(key: &str) -> String {
    match lang() {
        Lang::En => format!("Selected: {key}"),
        Lang::Pl => format!("Wybrany: {key}"),
    }
}

/// A key the board names but rztray does not know, by its id.
pub fn key_number(id: u8) -> String {
    match lang() {
        Lang::En => format!("Key {id}"),
        Lang::Pl => format!("Klawisz {id}"),
    }
}

/// Question under the editor rows while a bulk edit waits for confirmation.
pub fn analog_replace_count(n: usize) -> String {
    match lang() {
        Lang::En => format!(
            "This change will replace the own settings of {n} {}.",
            if n == 1 { "key" } else { "keys" }
        ),
        Lang::Pl => format!(
            "Zmiana zastąpi własne ustawienia {n} {}.",
            if n == 1 { "klawisza" } else { "klawiszy" }
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::EN;

    #[test]
    fn overwrite_question_uses_genitive_counts_in_both_languages() {
        use super::super::{lock_lang, set};
        use super::*;
        let _guard = lock_lang();
        for (n, pl, en) in [
            (
                1,
                "Zmiana zastąpi własne ustawienia 1 klawisza.",
                "This change will replace the own settings of 1 key.",
            ),
            (
                2,
                "Zmiana zastąpi własne ustawienia 2 klawiszy.",
                "This change will replace the own settings of 2 keys.",
            ),
            (
                5,
                "Zmiana zastąpi własne ustawienia 5 klawiszy.",
                "This change will replace the own settings of 5 keys.",
            ),
            (
                12,
                "Zmiana zastąpi własne ustawienia 12 klawiszy.",
                "This change will replace the own settings of 12 keys.",
            ),
            (
                22,
                "Zmiana zastąpi własne ustawienia 22 klawiszy.",
                "This change will replace the own settings of 22 keys.",
            ),
        ] {
            set(Lang::Pl);
            assert_eq!(analog_replace_count(n), pl);
            set(Lang::En);
            assert_eq!(analog_replace_count(n), en);
        }
    }

    #[test]
    fn names_follow_rzproto() {
        let modes = rzproto::cap::analog::SnapMode::NAMES;
        assert_eq!(EN.snap_modes.len(), modes.len());
        for (i, (name, _)) in modes.iter().enumerate() {
            assert!(
                EN.snap_modes[i].to_lowercase().contains(name),
                "snap_modes[{i}]: {:?} vs {name:?}",
                EN.snap_modes[i]
            );
        }
    }
}
