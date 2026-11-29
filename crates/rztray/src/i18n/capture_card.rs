//! The capture card's card on the Camera page.

use rzproto::cap::capture::HdmiInput;

use super::{lang, Lang};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! capture_card_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            /// In `rzproto::cap::capture::Channel::ALL` order.
            capture_channels: [&'static str; 5] =
                ["Microphone", "Headphones", "HDMI audio", "PC audio", "Microphone to the PC"],
                ["Mikrofon", "Słuchawki", "Dźwięk z HDMI", "Dźwięk z komputera", "Mikrofon do komputera"];
            /// In `rzproto::cap::capture::Channel::ALL` order.
            capture_channel_descs: [&'static str; 5] =
                ["The microphone plugged into the card, in what it mixes.",
                 "What the card plays in its headphone output.",
                 "The sound of the console or camera on the HDMI input.",
                 "The sound the PC sends to the card.",
                 "The microphone as the PC hears it."],
                ["Mikrofon podłączony do karty, w jej miksie.",
                 "Co karta gra w wyjściu słuchawkowym.",
                 "Dźwięk konsoli lub kamery z wejścia HDMI.",
                 "Dźwięk, który komputer wysyła do karty.",
                 "Mikrofon tak, jak słyszy go komputer."];
            capture_muted: &'static str = "Muted", "Wyciszony";
            capture_input: &'static str = "Video input", "Wejście wideo";
            capture_input_desc: &'static str =
                "What the card received when the page was read, and its firmware.",
                "Co karta odbierała przy odczycie strony, i jej oprogramowanie.";
        }
    };
}

/// What the HDMI input receives: `1920 × 1080 at 60 fps`, or that
/// nothing is connected.
pub fn capture_hdmi_text(h: HdmiInput) -> String {
    capture_hdmi_in(h, lang())
}

fn capture_hdmi_in(h: HdmiInput, l: Lang) -> String {
    match (h.connected, l) {
        (false, Lang::En) => "Nothing connected".into(),
        (false, Lang::Pl) => "Nic nie podłączono".into(),
        (true, Lang::En) => format!("{} × {} at {} fps", h.width, h.height, h.fps),
        (true, Lang::Pl) => format!("{} × {}, {} kl./s", h.width, h.height, h.fps),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdmi_in_words() {
        let h = HdmiInput {
            connected: true,
            width: 1920,
            height: 1080,
            fps: 60,
        };
        assert_eq!(capture_hdmi_in(h, Lang::En), "1920 × 1080 at 60 fps");
        assert_eq!(capture_hdmi_in(h, Lang::Pl), "1920 × 1080, 60 kl./s");
        let off = HdmiInput {
            connected: false,
            ..h
        };
        assert_eq!(capture_hdmi_in(off, Lang::En), "Nothing connected");
    }

    #[test]
    fn a_name_for_every_channel() {
        use rzproto::cap::capture::Channel;
        let en = &super::super::EN;
        assert_eq!(en.capture_channels.len(), Channel::ALL.len());
        assert_eq!(en.capture_channel_descs.len(), Channel::ALL.len());
    }
}
