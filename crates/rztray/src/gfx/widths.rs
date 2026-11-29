//! The widths of the texts a painter measured, kept while the window is
//! open: laying a page out asks for the same ones at every paint.
//!
//! Portable, and tested on any host; only the GDI painter uses it.

use std::collections::HashMap;

/// The most widths kept; at the next all are let go, and those still
/// shown are measured again.
pub const LIMIT: usize = 4096;

/// Widths by font (pixel size and weight), then by text.
pub struct Widths {
    by_font: HashMap<(i32, i32), HashMap<String, i32>>,
    count: usize,
    limit: usize,
}

impl Widths {
    pub fn new(limit: usize) -> Widths {
        Widths {
            by_font: HashMap::new(),
            count: 0,
            limit,
        }
    }

    /// The width of `s` at `px` and `weight`: the one kept, else what
    /// `measure` says, kept from now on. `None` when `measure` could not
    /// say: nothing is kept then, and the next asking measures again.
    pub fn get(
        &mut self,
        s: &str,
        px: i32,
        weight: i32,
        measure: impl FnOnce() -> Option<i32>,
    ) -> Option<i32> {
        if let Some(w) = self.by_font.get(&(px, weight)).and_then(|f| f.get(s)) {
            return Some(*w);
        }
        let w = measure()?;
        if self.count >= self.limit {
            self.by_font.clear();
            self.count = 0;
        }
        self.by_font
            .entry((px, weight))
            .or_default()
            .insert(s.to_string(), w);
        self.count += 1;
        Some(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_measured_once_per_font() {
        let mut w = Widths::new(3);
        let mut asked = 0;
        let mut get = |w: &mut Widths, s: &str, px: i32, weight: i32| {
            w.get(s, px, weight, || {
                asked += 1;
                Some(s.len() as i32 * px + weight)
            })
            .unwrap()
        };
        assert_eq!(get(&mut w, "ab", 10, 400), 420);
        assert_eq!(get(&mut w, "ab", 10, 400), 420);
        // Another size or weight is another font.
        assert_eq!(get(&mut w, "ab", 12, 400), 424);
        assert_eq!(get(&mut w, "ab", 10, 600), 620);
        assert_eq!(get(&mut w, "abc", 10, 400), 430);
        // Past the limit everything went, and is measured again when
        // asked for.
        assert_eq!(get(&mut w, "abc", 10, 400), 430);
        assert_eq!(get(&mut w, "ab", 10, 400), 420);
        assert_eq!(asked, 5);
    }

    #[test]
    fn a_measure_that_failed_is_not_kept() {
        let mut w = Widths::new(8);
        // GDI gave no measure: no width, and none kept.
        assert_eq!(w.get("ab", 10, 400, || None), None);
        // Asked again once it does: measured, then kept.
        assert_eq!(w.get("ab", 10, 400, || Some(21)), Some(21));
        assert_eq!(w.get("ab", 10, 400, || None), Some(21));
    }
}
