//! The Audio page and the flyout's sidetone switch.

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! audio_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            volume: &'static str = "Volume", "Głośność";
            volume_desc: &'static str =
                "The volume the device keeps itself, apart from Windows' volume.",
                "Głośność zapisana w samym urządzeniu, niezależna od głośności Windows.";
            eq_preset: &'static str = "EQ preset", "Ustawienie korektora";
            eq_preset_desc: &'static str =
                "The equalizer setting the device plays with.",
                "Ustawienie korektora dźwięku, którego używa urządzenie.";
            custom_eq: &'static str = "Custom EQ", "Własny korektor";
            custom_eq_desc: &'static str =
                "The equalizer's bands, lowest frequency first.",
                "Pasma korektora, od najniższej częstotliwości.";
            sidetone: &'static str = "Sidetone", "Odsłuch mikrofonu";
            sidetone_desc: &'static str =
                "Hear your own voice through the headset while you talk, and how loud.",
                "Słyszysz w słuchawkach własny głos, gdy mówisz; obok jego głośność.";
            do_not_disturb: &'static str = "Do not disturb", "Nie przeszkadzać";
            do_not_disturb_desc: &'static str =
                "No notification sounds from the headset.",
                "Słuchawki nie odtwarzają dźwięków powiadomień.";
            voice_prompts: &'static str = "Voice prompts", "Komunikaty głosowe";
            voice_prompts_desc: &'static str =
                "The voice that tells you when the mic is muted.",
                "Głos, który mówi, że mikrofon jest wyciszony.";
            auto_off: &'static str = "Auto off", "Automatyczne wyłączanie";
            auto_off_desc: &'static str =
                "Turns the device off after this long without sound.",
                "Wyłącza urządzenie po takim czasie bez dźwięku.";
            mic_mute: &'static str = "Mic mute", "Wyciszenie mikrofonu";
            mic_mute_desc: &'static str =
                "Mutes the headset's mic, as its mute button does.",
                "Wycisza mikrofon słuchawek, tak jak ich przycisk wyciszenia.";
            noise_cancelling: &'static str = "Noise cancelling", "Redukcja szumów";
            noise_cancelling_desc: &'static str =
                "Cancels the sound around you, or lets it in. The level counts while it is on.",
                "Tłumi dźwięki otoczenia albo je przepuszcza. Poziom działa, gdy redukcja jest włączona.";
            /// Noise cancelling's modes, in the order of `AncMode::NAMES`.
            anc_modes: [&'static str; rzproto::cap::audio::AncMode::NAMES.len()] =
                ["Off", "On", "Ambient"],
                ["Wyłączona", "Włączona", "Otoczenie"];
            sidetone_enable: &'static str = "Turn sidetone on", "Włącz odsłuch";
            sidetone_disable: &'static str = "Turn sidetone off", "Wyłącz odsłuch";
            sidetone_on: &'static str = "✓ Sidetone on", "✓ Odsłuch włączony";
            sidetone_off: &'static str = "Sidetone off", "Odsłuch wyłączony";
        }
    };
}

/// A custom EQ band's label, numbered from 1.
pub fn eq_band(n: usize) -> String {
    match lang() {
        Lang::En => format!("Band {n}"),
        Lang::Pl => format!("Pasmo {n}"),
    }
}

/// A hardware EQ preset's name, from the catalog's (`game`, `music`...);
/// the game titles keep theirs, and a name we do not know shows as it is.
pub fn eq_preset_name(name: &str) -> String {
    let (en, pl) = match name {
        "default" => ("Default", "Domyślne"),
        "game" => ("Game", "Gry"),
        "music" => ("Music", "Muzyka"),
        "movie" => ("Movie", "Filmy"),
        "custom" => ("Custom", "Własne"),
        "amplified" => ("Amplified", "Wzmocnione"),
        "vocals" => ("Vocals", "Wokal"),
        "bass-boost" => ("Bass boost", "Wzmocnienie basów"),
        "enhanced-clarity" => ("Enhanced clarity", "Lepsza wyrazistość"),
        "apex-legends" => ("Apex Legends", "Apex Legends"),
        "cs-go" => ("CS:GO", "CS:GO"),
        "valorant" => ("Valorant", "Valorant"),
        "fortnite" => ("Fortnite", "Fortnite"),
        "call-of-duty" => ("Call of Duty", "Call of Duty"),
        other => return other.to_string(),
    };
    match lang() {
        Lang::En => en,
        Lang::Pl => pl,
    }
    .to_string()
}

/// A preset the entry does not name: its id.
pub fn eq_preset_id(id: u8) -> String {
    match lang() {
        Lang::En => format!("Preset {id}"),
        Lang::Pl => format!("Ustawienie {id}"),
    }
}

/// What an audio slider sets, for [`audio_enter_range`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioQuantity {
    Volume,
    Sidetone,
    Minutes,
    Decibels,
    /// A noise cancelling level.
    Cancelling,
}

/// The message for a typed value outside its range.
pub fn audio_enter_range(what: AudioQuantity, min: i32, max: i32) -> String {
    use AudioQuantity::*;
    match lang() {
        Lang::En => {
            let what = match what {
                Volume => "a volume",
                Sidetone => "a sidetone level",
                Minutes => "a number of minutes",
                Decibels => "a level in dB",
                Cancelling => "a noise cancelling level",
            };
            format!("Enter {what} from {min} to {max}.")
        }
        Lang::Pl => {
            let what = match what {
                Volume => "głośność",
                Sidetone => "głośność odsłuchu",
                Minutes => "liczbę minut",
                Decibels => "poziom w dB",
                Cancelling => "poziom redukcji szumów",
            };
            format!("Wpisz {what} od {min} do {max}.")
        }
    }
}

/// A band's level: `+3 dB`, `0 dB`, `-2 dB`.
pub fn decibels(n: i32) -> String {
    if n > 0 {
        format!("+{n} dB")
    } else {
        format!("{n} dB")
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::lock_lang;
    use super::super::{set, Lang};
    use super::*;

    #[test]
    fn preset_names_and_numbers() {
        let _lang = lock_lang();
        set(Lang::Pl);
        assert_eq!(eq_preset_name("music"), "Muzyka");
        assert_eq!(eq_preset_name("valorant"), "Valorant");
        assert_eq!(eq_band(3), "Pasmo 3");
        assert_eq!(
            audio_enter_range(AudioQuantity::Cancelling, 1, 10),
            "Wpisz poziom redukcji szumów od 1 do 10."
        );
        assert_eq!(
            audio_enter_range(AudioQuantity::Decibels, -6, 6),
            "Wpisz poziom w dB od -6 do 6."
        );
        set(Lang::En);
        assert_eq!(eq_preset_name("game"), "Game");
        assert_eq!(eq_preset_name("bass-boost"), "Bass boost");
        assert_eq!(eq_preset_name("treble-boost"), "treble-boost");
        assert_eq!(eq_preset_id(31), "Preset 31");
        assert_eq!(
            audio_enter_range(AudioQuantity::Minutes, 1, 60),
            "Enter a number of minutes from 1 to 60."
        );
        assert_eq!(decibels(3), "+3 dB");
        assert_eq!(decibels(0), "0 dB");
        assert_eq!(decibels(-6), "-6 dB");
    }

    #[test]
    fn every_catalog_preset_has_a_name() {
        let _lang = lock_lang();
        set(Lang::En);
        for info in rzproto::catalog::all() {
            for p in rzproto::cap::audio::eq_presets(info) {
                let shown = eq_preset_name(p.name);
                assert!(
                    shown != p.name || p.name.is_empty(),
                    "{}: {}",
                    info.name,
                    p.name
                );
            }
        }
    }
}
