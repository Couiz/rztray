//! The picture of the BlackWidow V3 Pro on the Keys page: where each key
//! sits, in quarters of a key width, for the US (ANSI) and European (ISO)
//! layouts. Plain data, tested on any host.

use rzproto::{KbdLayout, Key};

/// One cap on the picture.
#[derive(Clone, Copy, Debug)]
pub struct Cap {
    /// The key's name in [`Key::ALL`]; empty for keys that cannot be
    /// remapped (Win, Fn, the media keys), drawn greyed out.
    pub name: &'static str,
    pub label: &'static str,
    /// Position and size, in quarters of a key.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Which layouts a cap is on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    All,
    Ansi,
    Iso,
}

const fn cap(name: &'static str, label: &'static str, x: i32, y: i32, w: i32) -> (Cap, On) {
    (
        Cap {
            name,
            label,
            x,
            y,
            w,
            h: 4,
        },
        On::All,
    )
}

const fn tall(name: &'static str, label: &'static str, x: i32, y: i32) -> (Cap, On) {
    (
        Cap {
            name,
            label,
            x,
            y,
            w: 4,
            h: 8,
        },
        On::All,
    )
}

const fn only(c: (Cap, On), on: On) -> (Cap, On) {
    (c.0, on)
}

/// Width and height of the picture, in quarters.
pub const WIDTH: i32 = 90;
pub const HEIGHT: i32 = 26;

const R0: i32 = 0;
const R1: i32 = 6;
const R2: i32 = 10;
const R3: i32 = 14;
const R4: i32 = 18;
const R5: i32 = 22;
/// The navigation and numpad blocks.
const NAV: i32 = 61;
const PAD: i32 = 74;

const CAPS: [(Cap, On); 112] = [
    // Function row, the media keys and the volume roller over the numpad.
    cap("esc", "Esc", 0, R0, 4),
    cap("f1", "F1", 8, R0, 4),
    cap("f2", "F2", 12, R0, 4),
    cap("f3", "F3", 16, R0, 4),
    cap("f4", "F4", 20, R0, 4),
    cap("f5", "F5", 26, R0, 4),
    cap("f6", "F6", 30, R0, 4),
    cap("f7", "F7", 34, R0, 4),
    cap("f8", "F8", 38, R0, 4),
    cap("f9", "F9", 44, R0, 4),
    cap("f10", "F10", 48, R0, 4),
    cap("f11", "F11", 52, R0, 4),
    cap("f12", "F12", 56, R0, 4),
    cap("printscreen", "PrtSc", NAV, R0, 4),
    cap("scrolllock", "ScrLk", NAV + 4, R0, 4),
    cap("pause", "Pause", NAV + 8, R0, 4),
    cap("", "|◀", PAD, R0, 4),
    cap("", "▶‖", PAD + 4, R0, 4),
    cap("", "▶|", PAD + 8, R0, 4),
    cap("", "◉", PAD + 12, R0, 4),
    // Number row.
    cap("grave", "`", 0, R1, 4),
    cap("1", "1", 4, R1, 4),
    cap("2", "2", 8, R1, 4),
    cap("3", "3", 12, R1, 4),
    cap("4", "4", 16, R1, 4),
    cap("5", "5", 20, R1, 4),
    cap("6", "6", 24, R1, 4),
    cap("7", "7", 28, R1, 4),
    cap("8", "8", 32, R1, 4),
    cap("9", "9", 36, R1, 4),
    cap("0", "0", 40, R1, 4),
    cap("minus", "-", 44, R1, 4),
    cap("equal", "=", 48, R1, 4),
    cap("backspace", "Bksp", 52, R1, 8),
    cap("insert", "Ins", NAV, R1, 4),
    cap("home", "Home", NAV + 4, R1, 4),
    cap("pageup", "PgUp", NAV + 8, R1, 4),
    cap("numlock", "Num", PAD, R1, 4),
    cap("kp-divide", "/", PAD + 4, R1, 4),
    cap("kp-multiply", "*", PAD + 8, R1, 4),
    cap("kp-minus", "-", PAD + 12, R1, 4),
    // Top letter row.
    cap("tab", "Tab", 0, R2, 6),
    cap("q", "Q", 6, R2, 4),
    cap("w", "W", 10, R2, 4),
    cap("e", "E", 14, R2, 4),
    cap("r", "R", 18, R2, 4),
    cap("t", "T", 22, R2, 4),
    cap("y", "Y", 26, R2, 4),
    cap("u", "U", 30, R2, 4),
    cap("i", "I", 34, R2, 4),
    cap("o", "O", 38, R2, 4),
    cap("p", "P", 42, R2, 4),
    cap("lbracket", "[", 46, R2, 4),
    cap("rbracket", "]", 50, R2, 4),
    only(cap("backslash", "\\", 54, R2, 6), On::Ansi),
    // ISO: the tall Enter spans this row and the next.
    only(
        (
            Cap {
                name: "enter",
                label: "Enter",
                x: 55,
                y: R2,
                w: 5,
                h: 8,
            },
            On::All,
        ),
        On::Iso,
    ),
    cap("delete", "Del", NAV, R2, 4),
    cap("end", "End", NAV + 4, R2, 4),
    cap("pagedown", "PgDn", NAV + 8, R2, 4),
    cap("kp-7", "7", PAD, R2, 4),
    cap("kp-8", "8", PAD + 4, R2, 4),
    cap("kp-9", "9", PAD + 8, R2, 4),
    tall("kp-plus", "+", PAD + 12, R2),
    // Home row.
    cap("capslock", "Caps", 0, R3, 7),
    cap("a", "A", 7, R3, 4),
    cap("s", "S", 11, R3, 4),
    cap("d", "D", 15, R3, 4),
    cap("f", "F", 19, R3, 4),
    cap("g", "G", 23, R3, 4),
    cap("h", "H", 27, R3, 4),
    cap("j", "J", 31, R3, 4),
    cap("k", "K", 35, R3, 4),
    cap("l", "L", 39, R3, 4),
    cap("semicolon", ";", 43, R3, 4),
    cap("quote", "'", 47, R3, 4),
    only(cap("enter", "Enter", 51, R3, 9), On::Ansi),
    only(cap("non-us-hash", "#", 51, R3, 4), On::Iso),
    cap("kp-4", "4", PAD, R3, 4),
    cap("kp-5", "5", PAD + 4, R3, 4),
    cap("kp-6", "6", PAD + 8, R3, 4),
    // Bottom letter row.
    only(cap("lshift", "Shift", 0, R4, 9), On::Ansi),
    only(cap("lshift", "Shift", 0, R4, 5), On::Iso),
    only(cap("non-us-backslash", "\\", 5, R4, 4), On::Iso),
    cap("z", "Z", 9, R4, 4),
    cap("x", "X", 13, R4, 4),
    cap("c", "C", 17, R4, 4),
    cap("v", "V", 21, R4, 4),
    cap("b", "B", 25, R4, 4),
    cap("n", "N", 29, R4, 4),
    cap("m", "M", 33, R4, 4),
    cap("comma", ",", 37, R4, 4),
    cap("period", ".", 41, R4, 4),
    cap("slash", "/", 45, R4, 4),
    cap("rshift", "Shift", 49, R4, 11),
    cap("up", "↑", NAV + 4, R4, 4),
    cap("kp-1", "1", PAD, R4, 4),
    cap("kp-2", "2", PAD + 4, R4, 4),
    cap("kp-3", "3", PAD + 8, R4, 4),
    tall("kp-enter", "Ent", PAD + 12, R4),
    // Space row.
    cap("lctrl", "Ctrl", 0, R5, 5),
    cap("", "Win", 5, R5, 5),
    cap("lalt", "Alt", 10, R5, 5),
    cap("space", "", 15, R5, 25),
    cap("ralt", "Alt", 40, R5, 5),
    cap("", "Fn", 45, R5, 5),
    cap("menu", "Menu", 50, R5, 5),
    cap("rctrl", "Ctrl", 55, R5, 5),
    cap("left", "←", NAV, R5, 4),
    cap("down", "↓", NAV + 4, R5, 4),
    cap("right", "→", NAV + 8, R5, 4),
    cap("kp-0", "0", PAD, R5, 8),
    cap("kp-period", ".", PAD + 8, R5, 4),
];

/// The caps of `layout`. Japanese boards draw as ISO, Korean ones as ANSI;
/// their extra keys are not on the picture.
pub fn caps(layout: KbdLayout) -> impl Iterator<Item = Cap> {
    let iso = matches!(layout, KbdLayout::Iso | KbdLayout::Japanese);
    CAPS.iter()
        .filter(move |(_, on)| match on {
            On::All => true,
            On::Ansi => !iso,
            On::Iso => iso,
        })
        .map(|(c, _)| *c)
}

/// The index in [`Key::ALL`] of the key a cap stands for.
pub fn key_index(cap: &Cap) -> Option<usize> {
    if cap.name.is_empty() {
        return None;
    }
    Key::ALL.iter().position(|k| k.name == cap.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_present_key_is_drawn_once() {
        for layout in [KbdLayout::Ansi, KbdLayout::Iso] {
            let drawn: Vec<usize> = caps(layout).filter_map(|c| key_index(&c)).collect();
            for (i, k) in Key::ALL.iter().enumerate() {
                let n = drawn.iter().filter(|d| **d == i).count();
                // Keys only Japanese and Korean boards have.
                let japanese_or_korean = !KbdLayout::Iso.has(*k) && !KbdLayout::Ansi.has(*k);
                let want = usize::from(layout.has(*k) && !japanese_or_korean);
                assert_eq!(n, want, "{layout:?} {}", k.name);
            }
        }
    }

    #[test]
    fn caps_stay_inside_and_do_not_overlap() {
        for layout in [KbdLayout::Ansi, KbdLayout::Iso] {
            let all: Vec<Cap> = caps(layout).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(a.x >= 0 && a.y >= 0, "{}", a.label);
                assert!(a.x + a.w <= WIDTH && a.y + a.h <= HEIGHT, "{}", a.label);
                for b in &all[i + 1..] {
                    let apart = a.x + a.w <= b.x
                        || b.x + b.w <= a.x
                        || a.y + a.h <= b.y
                        || b.y + b.h <= a.y;
                    assert!(apart, "{layout:?}: {} overlaps {}", a.label, b.label);
                }
            }
        }
    }
}
