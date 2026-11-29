//! Our own keyboard layouts: where each key of a [`Picture`] is drawn, in
//! quarters of a key width, like [`crate::kbdmap`].
//!
//! The templates are standard physical layouts written from general
//! knowledge of keyboards: the main block in ANSI, ISO or JIS shape, a
//! function row, the navigation block and the numpad of a full-size board,
//! and the compact forms (tenkeyless, 75 %, 65 %, 60 %). A picture picks
//! its form and shape ([`Form`], [`Shape`]) and draws the keys it has:
//! keys it lacks leave their place empty, and the space bar takes what
//! the bottom row leaves. Macro keys get a column on the left, other
//! Razer keys (media keys, dials) a row of their own. Keys the template
//! has no place for (keys of another shape, codes no template knows) are
//! left in [`Drawing::unplaced`], which the Keys page draws in a row under
//! the picture. Keypads are a plain grid of their keys.

use super::{Form, Input, Key, Picture, Shape};

/// One key and where it is drawn, in quarters of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub key: Key,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A picture laid out: the placed keys, and the size in quarters.
#[derive(Debug)]
pub struct Drawing {
    pub caps: Vec<Placed>,
    pub width: i32,
    pub height: i32,
    /// The keys of the picture not placed, in the picture's order, each
    /// input once.
    pub unplaced: Vec<Key>,
}

/// One key: four quarters.
const U: i32 = 4;
/// Where the navigation block and the numpad start.
const NAV: i32 = 61;
const PAD: i32 = 74;
/// Keypad grid columns.
const KEYPAD_COLUMNS: usize = 5;

const fn s(code: u16) -> Input {
    Input::Scan(code)
}

/// F1..F12.
const F_KEYS: [u16; 12] = [
    0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58,
];
const ESC: Input = s(0x01);
const GRAVE: Input = s(0x29);
const BACKSLASH: Input = s(0x2b);
const ENTER: Input = s(0x1c);
/// The keys of the 65 % and 75 % right column, top to bottom.
const COLUMN: [u16; 7] = [0xe037, 0xe052, 0xe053, 0xe047, 0xe04f, 0xe049, 0xe051];

struct Builder<'a> {
    pic: &'a Picture,
    caps: Vec<Placed>,
    /// Added to every x but the macro column's.
    ox: i32,
}

impl Builder<'_> {
    fn key(&self, input: Input) -> Option<Key> {
        self.pic.keys.iter().find(|k| k.input == input).copied()
    }

    fn placed(&self, input: Input) -> bool {
        self.caps.iter().any(|c| c.key.input == input)
    }

    /// Places `input` if the board has it and it is not placed yet.
    fn put(&mut self, input: Input, x: i32, y: i32, w: i32, h: i32) -> bool {
        match self.key(input) {
            Some(key) if !self.placed(input) => {
                self.caps.push(Placed {
                    key,
                    x: x + self.ox,
                    y,
                    w,
                    h,
                });
                true
            }
            _ => false,
        }
    }

    /// A run of one-unit keys from `x`.
    fn run(&mut self, codes: impl IntoIterator<Item = u16>, x: i32, y: i32) {
        for (i, c) in codes.into_iter().enumerate() {
            self.put(s(c), x + i as i32 * U, y, U, U);
        }
    }

    /// The bottom row from 0 to `end`: modifiers at fixed widths, the
    /// space bar over the rest. Keys the board lacks take no room.
    fn bottom(&mut self, y: i32, end: i32, shape: Shape) {
        let jis = shape == Shape::Jis;
        let mut left: Vec<(Input, i32)> = vec![(s(0x1d), 5), (s(0xe05b), 5), (s(0x38), 5)];
        let mut right: Vec<(Input, i32)> = Vec::new();
        if jis {
            left.push((s(0x7b), U));
            right.extend([(s(0x79), U), (s(0x70), U)]);
        }
        let wide = end == 60 && !jis;
        let w = if wide { 5 } else { U };
        right.extend([s(0xe038), Input::Razer(1), s(0xe05c), s(0xe05d), s(0xe01d)].map(|i| (i, w)));
        left.retain(|(i, _)| self.key(*i).is_some());
        right.retain(|(i, _)| self.key(*i).is_some());
        let used: i32 = left.iter().chain(&right).map(|(_, w)| w).sum();
        let space = (end - used).max(U);
        let mut x = 0;
        for (i, w) in left {
            self.put(i, x, y, w, U);
            x += w;
        }
        if self.put(s(0x39), x, y, space, U) {
            x += space;
        } else {
            x = end - right.iter().map(|(_, w)| w).sum::<i32>();
        }
        for (i, w) in right {
            self.put(i, x, y, w, U);
            x += w;
        }
    }
}

/// Where each key of `pic` is drawn.
pub fn draw(pic: &Picture) -> Drawing {
    if pic.form == Form::Keypad {
        return grid(pic);
    }
    let form = pic.form;
    let shape = pic.shape;
    let has = |i: Input| pic.has(i);
    let macros: Vec<Input> = (32..=37).map(Input::Razer).filter(|&i| has(i)).collect();
    let mut b = Builder {
        pic,
        caps: Vec::new(),
        ox: if macros.is_empty() { 0 } else { U + 1 },
    };
    let f_row = matches!(form, Form::Full | Form::Tkl | Form::Seventy);
    let compact = matches!(form, Form::Seventy | Form::SixtyFive);
    // The function row at 0, then five rows of the main block.
    let top = match form {
        Form::Full | Form::Tkl => 6,
        Form::Seventy => 5,
        _ => 0,
    };
    let row = |n: i32| top + n * U;
    let (main_end, shift_end, bottom_end) = if compact { (60, 56, 52) } else { (60, 60, 60) };

    // Function row.
    if f_row {
        b.put(ESC, 0, 0, U, U);
        let starts: [i32; 3] = if form == Form::Seventy {
            [5, 22, 39]
        } else {
            [8, 26, 44]
        };
        for (g, x) in starts.into_iter().enumerate() {
            b.run(F_KEYS[g * 4..g * 4 + 4].iter().copied(), x, 0);
        }
    }

    // Number row: Esc takes the grave key's place on boards without a
    // function row when they have no grave key.
    let y = row(0);
    if !f_row && !has(GRAVE) {
        b.put(ESC, 0, y, U, U);
    }
    b.put(GRAVE, 0, y, U, U);
    b.run(0x02..=0x0d, U, y);
    if shape == Shape::Jis && has(s(0x7d)) {
        b.put(s(0x7d), 52, y, U, U);
        b.put(s(0x0e), 56, y, main_end - 56, U);
    } else {
        b.put(s(0x0e), 52, y, main_end - 52, U);
    }

    // Top letter row.
    let y = row(1);
    b.put(s(0x0f), 0, y, 6, U);
    b.run(0x10..=0x1b, 6, y);
    if shape == Shape::Ansi {
        b.put(BACKSLASH, 54, y, main_end - 54, U);
    } else {
        b.put(ENTER, 55, y, main_end - 55, 2 * U);
    }

    // Home row.
    let y = row(2);
    b.put(s(0x3a), 0, y, 7, U);
    b.run(0x1e..=0x28, 7, y);
    if shape == Shape::Ansi {
        b.put(ENTER, 51, y, main_end - 51, U);
    } else {
        b.put(BACKSLASH, 51, y, U, U);
    }

    // Bottom letter row: the ISO key only on ISO boards (JIS boards have
    // Ro instead, ANSI boards a long Shift).
    let y = row(3);
    if shape == Shape::Iso {
        b.put(s(0x2a), 0, y, 5, U);
        b.put(s(0x56), 5, y, U, U);
    } else {
        b.put(s(0x2a), 0, y, 9, U);
    }
    b.run(0x2c..=0x35, 9, y);
    let mut x = 49;
    if shape == Shape::Jis && b.put(s(0x73), x, y, U, U) {
        x += U;
    }
    b.put(s(0x36), x, y, (shift_end - x).max(3), U);

    // Space row.
    b.bottom(row(4), bottom_end, shape);

    // Right of the main block.
    let mut extras: Vec<Input> = pic
        .keys
        .iter()
        .map(|k| k.input)
        .filter(|&i| match i {
            Input::Razer(c) => c != 1 && !(32..=37).contains(&c),
            Input::Mouse(_) => true,
            Input::Scan(_) => false,
        })
        .collect();
    extras.dedup();
    let width;
    match form {
        Form::Full | Form::Tkl => {
            b.run([0xe037, 0x46, 0xe11d], NAV, 0);
            b.run([0xe052, 0xe047, 0xe049], NAV, row(0));
            b.run([0xe053, 0xe04f, 0xe051], NAV, row(1));
            b.put(s(0xe048), NAV + U, row(3), U, U);
            b.run([0xe04b, 0xe050, 0xe04d], NAV, row(4));
            if form == Form::Full {
                b.run([0x45, 0xe035, 0x37, 0x4a], PAD, row(0));
                b.run([0x47, 0x48, 0x49], PAD, row(1));
                b.put(s(0x4e), PAD + 3 * U, row(1), U, 2 * U);
                b.run([0x4b, 0x4c, 0x4d], PAD, row(2));
                b.run([0x4f, 0x50, 0x51], PAD, row(3));
                b.put(s(0xe01c), PAD + 3 * U, row(3), U, 2 * U);
                b.put(s(0x52), PAD, row(4), 2 * U, U);
                b.put(s(0x53), PAD + 2 * U, row(4), U, U);
                // Media keys and the like over the numpad.
                let over: Vec<Input> = extras.drain(..extras.len().min(4)).collect();
                for (i, inp) in over.into_iter().enumerate() {
                    b.put(inp, PAD + i as i32 * U, 0, U, U);
                }
                width = PAD + 4 * U;
            } else {
                width = NAV + 3 * U;
            }
        }
        Form::Seventy | Form::SixtyFive => {
            b.put(s(0xe048), 56, row(3), U, U);
            b.run([0xe04b, 0xe050, 0xe04d], 52, row(4));
            // The column right of the main block, filled from the bottom;
            // on a 75 % board a sixth key goes right of F12.
            let keys: Vec<Input> = COLUMN.iter().map(|&c| s(c)).filter(|&i| has(i)).collect();
            let mut slots: Vec<(i32, i32)> = (0..4).map(|n| (60, row(n))).collect();
            if f_row {
                slots.insert(0, (60, 0));
                if keys.len() > slots.len() {
                    slots.insert(0, (56, 0));
                }
            }
            let n = keys.len().min(slots.len());
            let free = slots.len() - n;
            for (inp, &(x, y)) in keys.iter().zip(&slots[free..]) {
                b.put(*inp, x, y, U, U);
            }
            // Media keys and the like right of F12, and over the column
            // when its top is free.
            if f_row {
                let room: Vec<i32> = [56, 60]
                    .into_iter()
                    .filter(|&x| !b.caps.iter().any(|c| c.y == 0 && c.x == x + b.ox))
                    .collect();
                let n = extras.len().min(room.len());
                for (inp, x) in extras.drain(..n).zip(room) {
                    b.put(inp, x, 0, U, U);
                }
            }
            width = 64;
        }
        Form::Sixty | Form::Keypad => width = 60,
    }
    let width = width + b.ox;
    let mut height = row(5);

    // Macro keys down the left, from the row of the number keys (from the
    // function row when there are six).
    let mut ys: Vec<i32> = (0..5).map(row).collect();
    if f_row {
        ys.insert(0, 0);
    }
    let skip = usize::from(f_row && macros.len() < ys.len());
    let ox = b.ox;
    b.ox = 0;
    for (inp, &y) in macros.iter().zip(&ys[skip..]) {
        b.put(*inp, 0, y, U, U);
    }
    b.ox = ox;

    // The other Razer keys: a row of their own over the board, at its
    // right end.
    if !extras.is_empty() {
        let shift = U + 1;
        for c in &mut b.caps {
            c.y += shift;
        }
        height += shift;
        let x0 = width - b.ox - extras.len() as i32 * U;
        for (i, inp) in extras.iter().enumerate() {
            b.put(*inp, x0 + i as i32 * U, 0, U, U);
        }
    }
    let unplaced = unplaced(pic, &b.caps);
    Drawing {
        caps: b.caps,
        width,
        height,
        unplaced,
    }
}

/// The keys of `pic` none of `caps` shows, each input once.
fn unplaced(pic: &Picture, caps: &[Placed]) -> Vec<Key> {
    let mut out: Vec<Key> = Vec::new();
    for k in pic.keys {
        if !caps.iter().any(|c| c.key.input == k.input) && !out.iter().any(|o| o.input == k.input) {
            out.push(*k);
        }
    }
    out
}

/// A keypad: its keys in a grid, by LED (keys without one last), then by
/// what they send.
fn grid(pic: &Picture) -> Drawing {
    let mut keys: Vec<Key> = pic.keys.to_vec();
    keys.sort_by_key(|k| (k.led.is_none(), k.led, k.input));
    keys.dedup_by_key(|k| k.input);
    let caps: Vec<Placed> = keys
        .iter()
        .enumerate()
        .map(|(n, &key)| Placed {
            key,
            x: (n % KEYPAD_COLUMNS) as i32 * U,
            y: (n / KEYPAD_COLUMNS) as i32 * U,
            w: U,
            h: U,
        })
        .collect();
    let cols = keys.len().clamp(1, KEYPAD_COLUMNS) as i32;
    Drawing {
        caps,
        width: cols * U,
        height: keys.len().div_ceil(KEYPAD_COLUMNS).max(1) as i32 * U,
        unplaced: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::gen;
    use super::*;
    use crate::model::keys::key_index;

    fn overlap(a: &Placed, b: &Placed) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn caps_stay_inside_and_do_not_overlap() {
        for p in gen::PICTURES {
            let d = draw(p);
            assert!(!d.caps.is_empty(), "{p:?}");
            for (i, a) in d.caps.iter().enumerate() {
                assert!(a.w >= 3 && a.h >= U, "{a:?}");
                assert!(a.x >= 0 && a.y >= 0, "{a:?}");
                assert!(
                    a.x + a.w <= d.width && a.y + a.h <= d.height,
                    "{a:?} in {} x {} ({:?} {:?})",
                    d.width,
                    d.height,
                    p.form,
                    p.shape
                );
                for b in &d.caps[i + 1..] {
                    assert!(!overlap(a, b), "{a:?} overlaps {b:?} ({:?})", p.form);
                }
            }
        }
    }

    /// Every key a picture has but does not place, whatever it is.
    fn unplaced(p: &Picture) -> Vec<Input> {
        draw(p).unplaced.iter().map(|k| k.input).collect()
    }

    #[test]
    fn unplaced_is_every_key_not_drawn() {
        for p in gen::PICTURES {
            let d = draw(p);
            let mut inputs: Vec<Input> = p.keys.iter().map(|k| k.input).collect();
            inputs.dedup();
            for i in inputs {
                let drawn = d.caps.iter().filter(|c| c.key.input == i).count();
                let left = d.unplaced.iter().filter(|k| k.input == i).count();
                assert_eq!(drawn + left, 1, "{i:x?} ({:?} {:?})", p.form, p.shape);
            }
        }
    }

    #[test]
    fn full_size_and_tenkeyless_boards_place_every_key() {
        let numpad = |c: u16| matches!(c, 0x37 | 0x45 | 0x47..=0x53 | 0xe035 | 0xe01c);
        for p in gen::PICTURES {
            if matches!(p.form, Form::Full | Form::Tkl) {
                let left = unplaced(p);
                // Some boards list keys beyond the standard ones (F13 and
                // up, keys of other layouts, codes no key has; the numpad
                // on tenkeyless boards whose key list names one); none of
                // the usual keys.
                assert!(
                    left.iter().all(|i| match *i {
                        Input::Scan(c) => {
                            (0x54..0xe000).contains(&c)
                                || key_index(Input::Scan(c)).is_none()
                                || (p.form == Form::Tkl && numpad(c))
                        }
                        _ => false,
                    }),
                    "{:?} {:?}: {left:x?}",
                    p.form,
                    p.shape
                );
            }
        }
    }

    #[test]
    fn only_iso_boards_draw_the_iso_key() {
        for p in gen::PICTURES {
            let d = draw(p);
            let iso = d.caps.iter().any(|c| c.key.input == s(0x56));
            assert!(!iso || p.shape == Shape::Iso, "{:?} {:?}", p.form, p.shape);
            if p.shape == Shape::Iso && p.has(s(0x56)) {
                assert!(iso, "{:?}", p.form);
            }
        }
    }

    #[test]
    fn every_board_places_its_main_block() {
        // The letters, digits and modifiers; a compact board may leave
        // out keys it has no room for (arrows on a 60 %, extra F-keys).
        let main = |c: u16| {
            matches!(c, 0x02..=0x0e | 0x0f..=0x1d | 0x1e..=0x28 | 0x2a..=0x36 | 0x38..=0x3a)
                || matches!(c, 0x56 | 0xe038 | 0xe01d)
        };
        for p in gen::PICTURES {
            if p.form == Form::Keypad {
                assert!(unplaced(p).is_empty());
                continue;
            }
            // The ISO key is the main block's only on ISO boards.
            let left: Vec<Input> = unplaced(p)
                .into_iter()
                .filter(|i| matches!(*i, Input::Scan(c) if main(c) && (c != 0x56 || p.shape == Shape::Iso)))
                .collect();
            assert!(left.is_empty(), "{:?} {:?}: {left:x?}", p.form, p.shape);
        }
    }

    #[test]
    fn the_joro_places_its_six_navigation_keys() {
        // A 75 % board with Ins, Del, Home, End, PgUp and PgDn: five in the
        // right column, one right of F12.
        let p = super::super::picture(0x02cd, 0, 1).unwrap();
        assert_eq!(p.form, Form::Seventy);
        let d = draw(p);
        for c in [0xe052, 0xe053, 0xe047, 0xe04f, 0xe049, 0xe051] {
            assert!(d.caps.iter().any(|k| k.key.input == s(c)), "{c:x}");
        }
    }

    #[test]
    fn a_full_size_iso_board() {
        let p = super::super::picture(0x02a6, 0, 6).unwrap();
        let d = draw(p);
        let at = |c: u16| {
            d.caps
                .iter()
                .find(|k| k.key.input == s(c))
                .map(|k| (k.x, k.y, k.w, k.h))
        };
        assert_eq!(d.width, PAD + 4 * U);
        assert_eq!(at(0x01), Some((0, 0, U, U)));
        assert_eq!(at(0x1c), Some((55, 10, 5, 8)), "the two-row Enter");
        assert_eq!(at(0x56), Some((5, 18, U, U)));
        assert_eq!(at(0x2b), Some((51, 14, U, U)));
        let space = at(0x39).unwrap();
        assert!(space.2 >= 20, "{space:?}");
    }
}
