//! What a painter keeps of the antialiased shapes it made: their pixels,
//! by what they were made from, for as long as the window's paints keep
//! asking for them. A shape asked for again is not worked out again.
//!
//! Portable, and tested on any host; only the GDI painter uses it.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::hash::Hash;

/// The most pixels kept (8 MB of them). A shape past it is made each
/// time it is drawn, as every shape was before any was kept.
pub const LIMIT: usize = 2 << 20;

/// The shapes kept, by key: premultiplied pixels, top row first.
pub struct Tiles<K> {
    kept: HashMap<K, Tile>,
    /// The pixels of all of them.
    pixels: usize,
    limit: usize,
    /// The shape made last that was not kept.
    spare: Vec<u32>,
}

struct Tile {
    pixels: Box<[u32]>,
    /// Asked for since the last sweep.
    used: bool,
}

impl<K: Hash + Eq> Tiles<K> {
    pub fn new(limit: usize) -> Tiles<K> {
        Tiles {
            kept: HashMap::new(),
            pixels: 0,
            limit,
            spare: Vec::new(),
        }
    }

    /// The `len` pixels of the shape `key`: the ones kept, else what
    /// `make` writes into as many transparent pixels, kept from now on
    /// while there is room. `None` when `make` could not make them (it
    /// says so with false): nothing is kept then.
    pub fn get(
        &mut self,
        key: K,
        len: usize,
        make: impl FnOnce(&mut [u32]) -> bool,
    ) -> Option<&[u32]> {
        // A key stands for one shape, so for one size: anything else
        // kept under it is not believed.
        if self.kept.get(&key).is_some_and(|t| t.pixels.len() != len) {
            if let Some(t) = self.kept.remove(&key) {
                self.pixels -= t.pixels.len();
            }
        }
        match self.kept.entry(key) {
            Entry::Occupied(e) => {
                let tile = e.into_mut();
                tile.used = true;
                Some(&tile.pixels)
            }
            Entry::Vacant(e) => {
                let mut pixels = std::mem::take(&mut self.spare);
                pixels.clear();
                pixels.resize(len, 0);
                if !make(&mut pixels) {
                    self.spare = pixels;
                    return None;
                }
                if self.pixels + len > self.limit {
                    self.spare = pixels;
                    return Some(&self.spare);
                }
                self.pixels += len;
                let tile = e.insert(Tile {
                    pixels: pixels.into_boxed_slice(),
                    used: true,
                });
                Some(&tile.pixels)
            }
        }
    }

    /// Lets go of every shape not asked for since the last sweep: after
    /// a paint of the whole window, the ones it no longer shows.
    pub fn sweep(&mut self) {
        self.kept.retain(|_, t| std::mem::take(&mut t.used));
        self.pixels = self.kept.values().map(|t| t.pixels.len()).sum();
        self.spare = Vec::new();
    }

    /// How many shapes are kept, and their pixels.
    #[cfg(test)]
    fn held(&self) -> (usize, usize) {
        (self.kept.len(), self.pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shape of `len` pixels, all `v`; counts how often it was made.
    fn fill(v: u32, made: &mut u32) -> impl FnOnce(&mut [u32]) -> bool + '_ {
        move |p| {
            *made += 1;
            p.fill(v);
            true
        }
    }

    #[test]
    fn a_shape_is_made_once_and_kept_while_paints_use_it() {
        let mut t = Tiles::new(100);
        let mut made = 0;
        assert_eq!(t.get("a", 4, fill(7, &mut made)), Some(&[7u32; 4][..]));
        assert_eq!(t.get("a", 4, fill(9, &mut made)), Some(&[7u32; 4][..]));
        assert_eq!(t.get("b", 2, fill(1, &mut made)), Some(&[1u32; 2][..]));
        assert_eq!((made, t.held()), (2, (2, 6)));
        // A paint that used both keeps both.
        t.sweep();
        assert_eq!(t.held(), (2, 6));
        // The next uses only one: the other goes after it.
        assert_eq!(t.get("b", 2, fill(5, &mut made)), Some(&[1u32; 2][..]));
        t.sweep();
        assert_eq!((made, t.held()), (2, (1, 2)));
        // Gone means made again, from transparent pixels.
        let got = t.get("a", 4, |p| {
            assert_eq!(p, [0; 4]);
            p[0] = 3;
            true
        });
        assert_eq!(got, Some(&[3, 0, 0, 0][..]));
        // A paint that used nothing leaves nothing.
        t.sweep();
        t.sweep();
        assert_eq!(t.held(), (0, 0));
    }

    #[test]
    fn a_shape_past_the_limit_is_drawn_but_not_kept() {
        let mut t = Tiles::new(10);
        let mut made = 0;
        assert!(t.get(1, 6, fill(1, &mut made)).is_some());
        // No room: made every time, never kept, and still drawn right.
        for _ in 0..2 {
            assert_eq!(t.get(2, 5, fill(2, &mut made)), Some(&[2u32; 5][..]));
        }
        assert_eq!((made, t.held()), (3, (1, 6)));
        // What fits is still kept, and the kept one is untouched.
        assert_eq!(t.get(3, 4, fill(3, &mut made)), Some(&[3u32; 4][..]));
        assert_eq!(t.get(1, 6, fill(8, &mut made)), Some(&[1u32; 6][..]));
        assert_eq!((made, t.held()), (4, (2, 10)));
        // Room again once the paints stopped using the others.
        t.sweep();
        assert_eq!(t.held(), (2, 10));
        t.sweep();
        assert_eq!(t.held(), (0, 0));
        assert!(t.get(2, 5, fill(2, &mut made)).is_some());
        assert_eq!((made, t.held()), (5, (1, 5)));
        assert_eq!(t.get(2, 5, fill(4, &mut made)), Some(&[2u32; 5][..]));
        assert_eq!(made, 5);
    }

    #[test]
    fn a_shape_that_cannot_be_made_is_not_kept() {
        let mut t = Tiles::new(100);
        assert_eq!(t.get("a", 4, |_| false), None);
        assert_eq!(t.held(), (0, 0));
        // Asked again, it is tried again.
        let mut made = 0;
        assert_eq!(t.get("a", 4, fill(6, &mut made)), Some(&[6u32; 4][..]));
        // Another size under a kept key: the kept one is not handed out.
        assert_eq!(t.get("a", 2, fill(5, &mut made)), Some(&[5u32; 2][..]));
        assert_eq!((made, t.held()), (2, (1, 2)));
    }
}
