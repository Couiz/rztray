//! HID keyboard and consumer usage names for button assignments.

/// HID modifier bits as used in the key assignment's first data byte.
pub const MODIFIERS: [(&str, u8); 8] = [
    ("ctrl", 0x01),
    ("shift", 0x02),
    ("alt", 0x04),
    ("win", 0x08),
    ("rctrl", 0x10),
    ("rshift", 0x20),
    ("ralt", 0x40),
    ("rwin", 0x80),
];

const NAMED_KEYS: [(&str, u8); 48] = [
    ("enter", 0x28),
    ("esc", 0x29),
    ("backspace", 0x2a),
    ("tab", 0x2b),
    ("space", 0x2c),
    ("minus", 0x2d),
    ("equal", 0x2e),
    ("lbracket", 0x2f),
    ("rbracket", 0x30),
    ("backslash", 0x31),
    ("semicolon", 0x33),
    ("quote", 0x34),
    ("grave", 0x35),
    ("comma", 0x36),
    ("period", 0x37),
    ("slash", 0x38),
    ("capslock", 0x39),
    ("printscreen", 0x46),
    ("scrolllock", 0x47),
    ("pause", 0x48),
    ("insert", 0x49),
    ("home", 0x4a),
    ("pageup", 0x4b),
    ("delete", 0x4c),
    ("end", 0x4d),
    ("pagedown", 0x4e),
    ("right", 0x4f),
    ("left", 0x50),
    ("down", 0x51),
    ("up", 0x52),
    ("numlock", 0x53),
    ("kp-divide", 0x54),
    ("kp-multiply", 0x55),
    ("kp-minus", 0x56),
    ("kp-plus", 0x57),
    ("kp-enter", 0x58),
    ("kp-1", 0x59),
    ("kp-2", 0x5a),
    ("kp-3", 0x5b),
    ("kp-4", 0x5c),
    ("kp-5", 0x5d),
    ("kp-6", 0x5e),
    ("kp-7", 0x5f),
    ("kp-8", 0x60),
    ("kp-9", 0x61),
    ("kp-0", 0x62),
    ("kp-period", 0x63),
    ("menu", 0x65),
];

/// Common consumer-page usages (the values Synapse sends for media keys).
pub const MEDIA: [(&str, u16); 11] = [
    ("volume-up", 0x00e9),
    ("volume-down", 0x00ea),
    ("mute", 0x00e2),
    ("play-pause", 0x00cd),
    ("next", 0x00b5),
    ("previous", 0x00b6),
    ("stop", 0x00b7),
    ("calculator", 0x0192),
    ("mail", 0x018a),
    ("browser", 0x0196),
    ("explorer", 0x0194),
];

/// Usage id for a key name: `a`..`z`, `0`..`9`, `f1`..`f24`, the names in
/// [`NAMED_KEYS`], or a raw `0x..` usage.
pub fn key_usage(name: &str) -> Option<u8> {
    let name = name.to_ascii_lowercase();
    let bytes = name.as_bytes();
    if bytes.len() == 1 {
        let c = bytes[0];
        return match c {
            b'a'..=b'z' => Some(0x04 + (c - b'a')),
            b'1'..=b'9' => Some(0x1e + (c - b'1')),
            b'0' => Some(0x27),
            _ => None,
        };
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return match n {
            1..=12 => Some(0x3a + n - 1),
            13..=24 => Some(0x68 + n - 13),
            _ => None,
        };
    }
    if let Some(hex) = name.strip_prefix("0x") {
        return u8::from_str_radix(hex, 16).ok();
    }
    NAMED_KEYS.iter().find(|(n, _)| *n == name).map(|(_, u)| *u)
}

pub fn key_name(usage: u8) -> String {
    match usage {
        0x04..=0x1d => ((b'a' + usage - 0x04) as char).to_string(),
        0x1e..=0x26 => ((b'1' + usage - 0x1e) as char).to_string(),
        0x27 => "0".to_string(),
        0x3a..=0x45 => format!("f{}", usage - 0x3a + 1),
        0x68..=0x73 => format!("f{}", usage - 0x68 + 13),
        _ => match NAMED_KEYS.iter().find(|(_, u)| *u == usage) {
            Some((n, _)) => n.to_string(),
            None => format!("0x{usage:02x}"),
        },
    }
}

/// Parses `ctrl+shift+f` into `(modifiers, usage)`.
pub fn parse_combo(combo: &str) -> Option<(u8, u8)> {
    let mut mods = 0u8;
    let mut usage = None;
    for part in combo.split('+') {
        let part = part.to_ascii_lowercase();
        if let Some((_, bit)) = MODIFIERS.iter().find(|(n, _)| *n == part) {
            mods |= bit;
        } else if usage.is_none() {
            usage = Some(key_usage(&part)?);
        } else {
            return None;
        }
    }
    Some((mods, usage?))
}

pub fn format_combo(modifiers: u8, usage: u8) -> String {
    let mut parts: Vec<String> = MODIFIERS
        .iter()
        .filter(|(_, bit)| modifiers & bit != 0)
        .map(|(n, _)| n.to_string())
        .collect();
    parts.push(key_name(usage));
    parts.join("+")
}

pub fn media_usage(name: &str) -> Option<u16> {
    if let Some(hex) = name.strip_prefix("0x") {
        return u16::from_str_radix(hex, 16).ok();
    }
    MEDIA.iter().find(|(n, _)| *n == name).map(|(_, u)| *u)
}

pub fn media_name(usage: u16) -> Option<&'static str> {
    MEDIA.iter().find(|(_, u)| *u == usage).map(|(n, _)| *n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys() {
        assert_eq!(key_usage("f"), Some(0x09));
        assert_eq!(key_usage("F12"), Some(0x45));
        assert_eq!(key_usage("f13"), Some(0x68));
        assert_eq!(key_usage("0"), Some(0x27));
        assert_eq!(parse_combo("ctrl+shift+t"), Some((0x03, 0x17)));
        assert_eq!(parse_combo("ctrl+a+b"), None);
        assert_eq!(format_combo(0x05, 0x06), "ctrl+alt+c");
        for u in [0x04, 0x1e, 0x27, 0x3a, 0x45, 0x68, 0x2c, 0x50] {
            assert_eq!(key_usage(&key_name(u)), Some(u));
        }
    }
}
