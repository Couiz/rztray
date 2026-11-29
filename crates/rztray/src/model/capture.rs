//! The key-capture tables: scan codes to HID usages, modifier bits, and
//! the keys the capture hook holds.

/// Whether a key caught while capturing cancels the capture: Esc on its
/// own. Esc with modifiers is assigned; plain Esc can be typed instead.
pub fn cancels_capture(usage: u8, modifiers: u8) -> bool {
    const USAGE_ESCAPE: u8 = 0x29;
    usage == USAGE_ESCAPE && modifiers == 0
}

/// A key whose press the key-capture hook swallowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// Virtual-key code.
    pub vk: u32,
    /// Time of its last event in ms, on the hook's clock (`GetTickCount`).
    pub time: u32,
    /// Its modifier bit, 0 for other keys.
    pub bit: u8,
}

/// Drops the held keys silent for `timeout` ms at `now` (except `vk`, the
/// key being handled): their release went where the hook could not see it.
/// Returns the modifier bits they held, to clear.
pub fn drop_stale(held: &mut Vec<Held>, now: u32, timeout: u32, vk: Option<u32>) -> u8 {
    let mut bits = 0;
    held.retain(|h| {
        let keep = Some(h.vk) == vk || now.wrapping_sub(h.time) < timeout;
        if !keep {
            bits |= h.bit;
        }
        keep
    });
    bits
}

/// HID modifier bits for the modifier keys, by scan code: `(code,
/// extended, bit)`. Same bit order as [`rzproto::keys::MODIFIERS`]. Right
/// Shift is listed both ways: the low-level keyboard hook can report it as
/// extended.
const MODIFIER_SCANS: [(u8, bool, u8); 9] = [
    (0x1d, false, 0x01),
    (0x2a, false, 0x02),
    (0x38, false, 0x04),
    (0x5b, true, 0x08),
    (0x1d, true, 0x10),
    (0x36, false, 0x20),
    (0x36, true, 0x20),
    (0x38, true, 0x40),
    (0x5c, true, 0x80),
];

/// The modifier bit of a modifier key, or `None` for other keys.
pub fn modifier_bit(scan: u8, extended: bool) -> Option<u8> {
    MODIFIER_SCANS
        .iter()
        .find(|(s, e, _)| *s == scan && *e == extended)
        .map(|(_, _, bit)| *bit)
}

/// The HID keyboard usage of a key from its set-1 scan code, as Windows
/// reports it in `WM_KEYDOWN` and to keyboard hooks. Scan codes name physical keys, like HID
/// usages, so the result does not depend on the keyboard layout.
///
/// Extended (E0) codes are a table of their own: media and browser keys
/// reuse the codes of letters (Volume Up is E0 30, the code of B), so they
/// must never fall through to the plain table. Those keys have no keyboard
/// usage and give `None`.
pub fn scan_to_usage(scan: u8, extended: bool) -> Option<u8> {
    if extended {
        let usage = match scan {
            0x1c => 0x58, // keypad enter
            0x35 => 0x54, // keypad /
            0x37 => 0x46, // print screen
            // Windows reports Num Lock as extended 0x45 (Pause as plain 0x45).
            0x45 => 0x53,
            0x47 => 0x4a, // home
            0x48 => 0x52, // up
            0x49 => 0x4b, // page up
            0x4b => 0x50, // left
            0x4d => 0x4f, // right
            0x4f => 0x4d, // end
            0x50 => 0x51, // down
            0x51 => 0x4e, // page down
            0x52 => 0x49, // insert
            0x53 => 0x4c, // delete
            0x5d => 0x65, // menu
            // Media and browser keys, and Ctrl+Break (E0 46, not Scroll Lock).
            _ => return None,
        };
        return Some(usage);
    }
    const LETTERS: [(u8, u8); 26] = [
        (0x1e, 0x04),
        (0x30, 0x05),
        (0x2e, 0x06),
        (0x20, 0x07),
        (0x12, 0x08),
        (0x21, 0x09),
        (0x22, 0x0a),
        (0x23, 0x0b),
        (0x17, 0x0c),
        (0x24, 0x0d),
        (0x25, 0x0e),
        (0x26, 0x0f),
        (0x32, 0x10),
        (0x31, 0x11),
        (0x18, 0x12),
        (0x19, 0x13),
        (0x10, 0x14),
        (0x13, 0x15),
        (0x1f, 0x16),
        (0x14, 0x17),
        (0x16, 0x18),
        (0x2f, 0x19),
        (0x11, 0x1a),
        (0x2d, 0x1b),
        (0x15, 0x1c),
        (0x2c, 0x1d),
    ];
    // Only plain codes from here on.
    if let Some((_, u)) = LETTERS.iter().find(|(s, _)| *s == scan) {
        return Some(*u);
    }
    let usage = match scan {
        0x02..=0x0b => 0x1e + (scan - 0x02), // 1..9, 0
        0x01 => 0x29,                        // esc
        0x0c => 0x2d,
        0x0d => 0x2e,
        0x0e => 0x2a,
        0x0f => 0x2b,
        0x1a => 0x2f,
        0x1b => 0x30,
        0x1c => 0x28,
        0x27 => 0x33,
        0x28 => 0x34,
        0x29 => 0x35,
        0x2b => 0x31,
        0x33 => 0x36,
        0x34 => 0x37,
        0x35 => 0x38,
        0x37 => 0x55, // keypad *
        0x39 => 0x2c,
        0x3a => 0x39,
        0x3b..=0x44 => 0x3a + (scan - 0x3b), // F1..F10
        0x45 => 0x48,                        // pause
        0x46 => 0x47,                        // scroll lock
        0x47 => 0x5f,
        0x48 => 0x60,
        0x49 => 0x61,
        0x4a => 0x56,
        0x4b => 0x5c,
        0x4c => 0x5d,
        0x4d => 0x5e,
        0x4e => 0x57,
        0x4f => 0x59,
        0x50 => 0x5a,
        0x51 => 0x5b,
        0x52 => 0x62,
        0x53 => 0x63,
        // SysRq: Print Screen pressed with Alt.
        0x54 => 0x46,
        0x56 => 0x64,
        0x57 => 0x44,                        // F11
        0x58 => 0x45,                        // F12
        0x64..=0x6e => 0x68 + (scan - 0x64), // F13..F23
        0x76 => 0x73,                        // F24
        _ => return None,
    };
    Some(usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rzproto::keys;

    #[test]
    fn esc_cancels_capture() {
        let esc = scan_to_usage(0x01, false).unwrap();
        assert!(cancels_capture(esc, 0));
        assert!(!cancels_capture(esc, 0x02), "shift+esc is assigned");
        assert!(!cancels_capture(scan_to_usage(0x39, false).unwrap(), 0));
    }

    #[test]
    fn stale_held_keys() {
        let key = |vk, time, bit| Held { vk, time, bit };
        let mut held = vec![
            key(0xa2, 1000, 0x01),
            key(0x41, 1000, 0),
            key(0x5b, 9000, 0x08),
        ];
        let bits = drop_stale(&mut held, 10_000, 5000, Some(0x41));
        assert_eq!(bits, 0x01, "ctrl's release was missed; its bit goes");
        assert_eq!(held, vec![key(0x41, 1000, 0), key(0x5b, 9000, 0x08)]);
        assert_eq!(drop_stale(&mut held, 10_000, 5000, None), 0);
        assert_eq!(held, vec![key(0x5b, 9000, 0x08)]);
        // The tick count wraps after 49 days.
        let mut held = vec![key(0x10, u32::MAX - 100, 0x02)];
        assert_eq!(drop_stale(&mut held, 100, 5000, None), 0);
        assert_eq!(drop_stale(&mut held, 6000, 5000, None), 0x02);
        assert!(held.is_empty());
    }

    #[test]
    fn scan_codes() {
        let name = |scan, ext| scan_to_usage(scan, ext).map(keys::key_name);
        assert_eq!(name(0x1e, false).as_deref(), Some("a"));
        assert_eq!(name(0x2c, false).as_deref(), Some("z"));
        assert_eq!(name(0x0b, false).as_deref(), Some("0"));
        assert_eq!(name(0x02, false).as_deref(), Some("1"));
        assert_eq!(name(0x3b, false).as_deref(), Some("f1"));
        assert_eq!(name(0x58, false).as_deref(), Some("f12"));
        assert_eq!(name(0x1c, true).as_deref(), Some("kp-enter"));
        assert_eq!(name(0x48, true).as_deref(), Some("up"));
        assert_eq!(name(0x48, false).as_deref(), Some("kp-8"));
        assert_eq!(name(0x45, false).as_deref(), Some("pause"));
        assert_eq!(name(0x39, false).as_deref(), Some("space"));
        assert_eq!(scan_to_usage(0x1d, false), None, "ctrl is a modifier");
        assert_eq!(modifier_bit(0x1d, false), Some(0x01));
        assert_eq!(modifier_bit(0x38, true), Some(0x40));
        assert_eq!(modifier_bit(0x36, false), Some(0x20), "right shift");
        assert_eq!(modifier_bit(0x36, true), Some(0x20), "right shift, hook");
        assert_eq!(name(0x37, true).as_deref(), Some("printscreen"));
        assert_eq!(name(0x54, false).as_deref(), Some("printscreen"), "sysrq");
        assert_eq!(name(0x46, false).as_deref(), Some("scrolllock"));
        assert_eq!(name(0x45, true).as_deref(), Some("numlock"));
        // Every plain and every extended code maps to a distinct usage.
        for ext in [false, true] {
            let mut seen: Vec<u8> = (0..=0x7f).filter_map(|s| scan_to_usage(s, ext)).collect();
            let n = seen.len();
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), n, "extended {ext}");
        }
    }

    #[test]
    fn extended_media_codes_are_not_letters() {
        // Volume up/down, mute, play/pause, stop, previous, next, browser
        // home, calculator, mail, browser back: all share a letter's code.
        for scan in [
            0x30, 0x2e, 0x20, 0x22, 0x24, 0x10, 0x19, 0x32, 0x21, 0x6c, 0x6a,
        ] {
            assert_eq!(scan_to_usage(scan, true), None, "E0 {scan:02x}");
        }
        assert_eq!(scan_to_usage(0x46, true), None, "ctrl+break");
        assert_eq!(
            scan_to_usage(0x30, false),
            Some(0x05),
            "plain b still works"
        );
    }
}
