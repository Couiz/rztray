//! The Scroll page.

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! scroll_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            scroll_mode: &'static str = "Scroll mode", "Tryb przewijania";
            scroll_mode_desc: &'static str =
                "Notched steps, or a wheel that spins freely.",
                "Przewijanie skokowe albo swobodnie obracające się kółko.";
            /// In `rzproto::cap::scroll::WheelMode::NAMES` order.
            wheel_modes: [&'static str; rzproto::cap::scroll::WheelMode::NAMES.len()] =
                ["Tactile", "Free spin", "Micro-tactile"],
                ["Skokowy", "Swobodny", "Drobny skok"];
            mode_button: &'static str = "Mode button", "Przycisk trybu";
            mode_button_desc: &'static str =
                "The modes the wheel's mode button switches between. At least one stays on.",
                "Tryby, między którymi przełącza przycisk trybu kółka. Co najmniej jeden zostaje włączony.";
            scroll_acceleration: &'static str = "Scroll acceleration", "Przyspieszenie przewijania";
            scroll_acceleration_desc: &'static str =
                "Scrolls further the faster you turn the wheel.",
                "Im szybciej obracasz kółkiem, tym dalej przewija.";
            smart_reel: &'static str = "Smart reel", "Inteligentne kółko";
            smart_reel_desc: &'static str =
                "Switches to free spin when you flick the wheel, and back to tactile when it stops.",
                "Przełącza na swobodne obracanie, gdy szybko zakręcisz kółkiem, i wraca do skokowego, gdy się zatrzyma.";
        }
    };
}

#[cfg(test)]
mod tests {
    use super::super::EN;

    #[test]
    fn wheel_modes_follow_rzproto() {
        for (i, (name, _)) in rzproto::cap::scroll::WheelMode::NAMES.iter().enumerate() {
            let en = EN.wheel_modes[i].to_lowercase();
            assert!(
                en.starts_with(&name[..4]),
                "wheel_modes[{i}]: {en:?} vs {name:?}"
            );
        }
    }
}
