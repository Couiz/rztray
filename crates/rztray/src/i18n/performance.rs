//! The Performance page: DPI, polling rate and onboard profiles.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! performance_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// Button on the Performance page that adds a DPI stage.
            add_stage: &'static str = "Add", "Dodaj";
            dpi_stages: &'static str = "DPI stages", "Poziomy DPI";
            dpi_stages_desc: &'static str =
                "The bottom button cycles through these.",
                "Dolny przycisk przełącza między nimi.";
            active: &'static str = "Active", "Aktywny";
            /// On a stage's tile after a click on its cross: a second
            /// click there removes the stage.
            dpi_remove_confirm: &'static str = "Remove?", "Usunąć?";
            separate_xy: &'static str =
                "Separate DPI for X and Y", "Osobne DPI dla osi X i Y";
            polling_rate: &'static str = "Polling rate", "Częstotliwość odpytywania";
            polling_desc: &'static str =
                "How often the mouse reports its position. Higher is smoother but costs CPU and battery.",
                "Jak często mysz podaje swoją pozycję. Wyższa jest płynniejsza, ale obciąża procesor i baterię.";
            polling_high: &'static str =
                "4000 and 8000 Hz cost CPU time in games and drain the battery faster.",
                "4000 i 8000 Hz obciążają procesor w grach i szybciej rozładowują baterię.";
            polling_safe: &'static str =
                "1000 Hz is the safe choice for most games.",
                "1000 Hz to bezpieczny wybór w większości gier.";
            dpi: &'static str = "DPI", "DPI";
            dpi_single_desc: &'static str =
                "How far the pointer moves for an inch of mouse travel. This mouse keeps one DPI value, without stages.",
                "Jak daleko przesuwa się wskaźnik na cal ruchu myszy. Ta mysz ma jedną wartość DPI, bez poziomów.";
            polling_desc_keyboard: &'static str =
                "How often the keyboard reports key presses. Higher reacts sooner but costs CPU time.",
                "Jak często klawiatura zgłasza naciśnięcia klawiszy. Wyższa reaguje szybciej, ale obciąża procesor.";
            polling_desc_device: &'static str =
                "How often the device reports to the computer. Higher reacts sooner but costs CPU time.",
                "Jak często urządzenie komunikuje się z komputerem. Wyższa reaguje szybciej, ale obciąża procesor.";
            profiles: &'static str = "Onboard profiles", "Profile w pamięci urządzenia";
            profiles_desc: &'static str =
                "Click a profile to switch the device to it.",
                "Kliknij profil, żeby przełączyć na niego urządzenie.";
            profiles_note: &'static str =
                "Changes to DPI and polling rate are saved to profile 1 and to the profile in use.",
                "Zmiany DPI i częstotliwości odpytywania zapisują się w profilu 1 i w profilu w użyciu.";
            profiles_note_dpi: &'static str =
                "Changes to DPI are saved to profile 1 and to the profile in use.",
                "Zmiany DPI zapisują się w profilu 1 i w profilu w użyciu.";
            profiles_note_polling: &'static str =
                "Changes to the polling rate are saved to profile 1 and to the profile in use.",
                "Zmiany częstotliwości odpytywania zapisują się w profilu 1 i w profilu w użyciu.";
            profile_in_use: &'static str = "In use", "W użyciu";
            profile_empty: &'static str = "Empty", "Pusty";
        }
    };
}

/// "2 of 5" DPI stages.
pub fn count_of(n: usize, max: usize) -> String {
    match lang() {
        Lang::En => format!("{n} of {max}"),
        Lang::Pl => format!("{n} z {max}"),
    }
}

/// "Profile 2".
pub fn profile(n: u8) -> String {
    match lang() {
        Lang::En => format!("Profile {n}"),
        Lang::Pl => format!("Profil {n}"),
    }
}

/// A typed DPI the device does not take: its range and its steps.
pub fn enter_dpi_steps(min: u16, max: u16, step: u16) -> String {
    match lang() {
        Lang::En => format!("Enter a DPI from {min} to {max}, in steps of {step}."),
        Lang::Pl => format!("Wpisz DPI od {min} do {max}, co {step}."),
    }
}

/// "Stage 2".
pub fn stage(n: usize) -> String {
    match lang() {
        Lang::En => format!("Stage {n}"),
        Lang::Pl => format!("Poziom {n}"),
    }
}
