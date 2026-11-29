//! The page's scroll bar: a thumb at the window's right edge while the
//! page is taller than the window. It shows how far the page is scrolled
//! and can be dragged; a press beside the thumb brings its middle there
//! first. The wheel scrolls as before.
//!
//! Only the arithmetic is here, in 96-DPI units: the window draws the
//! thumb and follows the mouse.

use super::CLIP_TOP;

/// How wide the column at the window's right edge is that a press counts
/// in; the thumb is drawn narrower inside it.
pub const COLUMN: i32 = 14;
/// The shortest thumb, where the track is at least twice as long.
const MIN_THUMB: i32 = 32;
/// The shortest track that has a bar.
const MIN_TRACK: i32 = 16;

/// The bar of a window whose page can scroll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    /// The track: where the thumb's top is unscrolled, and where its
    /// bottom is at the page's end.
    pub top: i32,
    pub bottom: i32,
    /// The thumb's height.
    pub thumb: i32,
    /// How far the page scrolls.
    max: i32,
}

/// The bar in a window `height` tall whose page scrolls up to `max`;
/// `None` while the page fits, or the window is too short for a thumb
/// that could move.
pub fn bar(height: i32, max: i32) -> Option<Bar> {
    let (top, bottom) = (CLIP_TOP + 4, height - 8);
    let span = bottom - top;
    if max <= 0 || span < MIN_TRACK {
        return None;
    }
    // As much of the track as the window shows of the page: less than
    // all of it, so the thumb can move.
    let shown = i64::from(span) * i64::from(span) / (i64::from(span) + i64::from(max));
    Some(Bar {
        top,
        bottom,
        thumb: (shown as i32).max(MIN_THUMB.min(span / 2)),
        max,
    })
}

impl Bar {
    /// How far the thumb moves.
    fn travel(&self) -> i32 {
        self.bottom - self.top - self.thumb
    }

    /// The thumb's top while the page is scrolled by `scroll`.
    pub fn thumb_top(&self, scroll: i32) -> i32 {
        let scroll = i64::from(scroll.clamp(0, self.max));
        self.top + (i64::from(self.travel()) * scroll / i64::from(self.max)) as i32
    }

    /// The scroll that puts the thumb's top at `y`, kept on the track.
    pub fn scroll_at(&self, y: i32) -> i32 {
        let travel = i64::from(self.travel());
        let at = i64::from((y - self.top).clamp(0, self.travel()));
        // Rounded up: the thumb then is at `y` ([`Self::thumb_top`] rounds
        // down), and the ends of the track are the ends of the page.
        ((at * i64::from(self.max) + travel - 1) / travel) as i32
    }

    /// A press at `y` while scrolled by `scroll`: how far under the
    /// thumb's top the pointer holds it, and the scroll after it. On the
    /// thumb the page stays where it is; beside it, the thumb's middle
    /// comes to the pointer.
    pub fn press(&self, y: i32, scroll: i32) -> (i32, i32) {
        let top = self.thumb_top(scroll);
        if (top..top + self.thumb).contains(&y) {
            (y - top, scroll)
        } else {
            let grab = self.thumb / 2;
            (grab, self.drag(y, grab))
        }
    }

    /// The scroll with the pointer at `y`, holding the thumb by `grab`.
    fn drag(&self, y: i32, grab: i32) -> i32 {
        self.scroll_at(y - grab)
    }

    /// The scroll after the pointer, holding the thumb by `grab`, moved
    /// to `y` while scrolled by `scroll`. A move that leaves the thumb
    /// where it is leaves the page too (a long page has several scrolls
    /// to one place of the thumb: the pointer coming back to where it
    /// pressed must not shift it), but at the ends of the track, which
    /// are the ends of the page.
    pub fn drag_from(&self, y: i32, grab: i32, scroll: i32) -> i32 {
        let to = self.drag(y, grab);
        if to == 0 || to == self.max || self.thumb_top(to) != self.thumb_top(scroll) {
            to
        } else {
            scroll
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_bar_while_the_page_fits() {
        assert_eq!(bar(660, 0), None);
        assert_eq!(bar(660, -40), None);
        // A window too short for a track.
        assert_eq!(bar(CLIP_TOP + 12 + MIN_TRACK - 1, 500), None);
        assert!(bar(CLIP_TOP + 12 + MIN_TRACK, 500).is_some());
        assert_eq!(bar(0, 500), None);
        assert!(bar(660, 1).is_some());
    }

    /// A window 660 tall: its track is 572 long.
    const SPAN: i32 = 660 - 8 - (CLIP_TOP + 4);

    #[test]
    fn the_thumb_is_the_share_of_the_page_shown() {
        let b = bar(660, SPAN).unwrap();
        assert_eq!((b.top, b.bottom), (CLIP_TOP + 4, 652));
        assert_eq!(b.bottom - b.top, SPAN);
        // Half the page shows: half the track.
        assert_eq!(b.thumb, SPAN / 2);
        // A very long page keeps a thumb that can be held.
        let long = bar(660, 100_000).unwrap();
        assert_eq!(long.thumb, MIN_THUMB);
        // In a short window the thumb is still shorter than the track.
        for height in 0..200 {
            for max in [1, 37, 5000] {
                if let Some(b) = bar(height, max) {
                    let span = b.bottom - b.top;
                    assert!(b.thumb < span && b.thumb > 0, "{height} {max}");
                }
            }
        }
    }

    #[test]
    fn the_thumb_goes_from_end_to_end() {
        for (height, max) in [(660, 568), (660, 3), (400, 100_000), (120, 37)] {
            let b = bar(height, max).unwrap();
            assert_eq!(b.thumb_top(0), b.top);
            assert_eq!(b.thumb_top(max) + b.thumb, b.bottom);
            // Past the ends, as at them.
            assert_eq!(b.thumb_top(-5), b.top);
            assert_eq!(b.thumb_top(max + 5), b.thumb_top(max));
            assert_eq!(b.scroll_at(b.top), 0);
            assert_eq!(b.scroll_at(b.top - 100), 0);
            assert_eq!(b.scroll_at(b.bottom - b.thumb), max);
            assert_eq!(b.scroll_at(b.bottom + 100), max);
            // Never back as the thumb goes down.
            let mut last = 0;
            for y in b.top..=b.bottom {
                let s = b.scroll_at(y);
                assert!((last..=max).contains(&s), "{height} {max} at {y}");
                last = s;
            }
        }
    }

    #[test]
    fn a_press_on_the_thumb_does_not_move_the_page() {
        let b = bar(660, 568).unwrap();
        for scroll in [0, 100, 283, 284, 568] {
            let top = b.thumb_top(scroll);
            for y in [top, top + b.thumb / 3, top + b.thumb - 1] {
                assert_eq!(b.press(y, scroll), (y - top, scroll), "{scroll} at {y}");
            }
        }
    }

    #[test]
    fn a_move_that_keeps_the_thumb_keeps_the_page() {
        // Some ten pixels of page to one of the thumb's way.
        let b = bar(660, 5400).unwrap();
        let scroll = 1234;
        let top = b.thumb_top(scroll);
        let (grab, _) = b.press(top + 5, scroll);
        // Back where it pressed: the page did not move.
        assert_eq!(b.drag_from(top + 5, grab, scroll), scroll);
        // A pixel on, it follows.
        let on = b.drag_from(top + 6, grab, scroll);
        assert_eq!(b.thumb_top(on), top + 1);
        // The ends of the track are the ends of the page, also from a
        // scroll whose thumb is there already.
        assert_eq!(b.thumb_top(4), b.top);
        assert_eq!(b.drag_from(b.top + grab, grab, 4), 0);
        assert_eq!(b.thumb_top(5400 + 50) + b.thumb, b.bottom);
        assert_eq!(b.drag_from(b.bottom, grab, 5400 + 50), 5400);
    }

    #[test]
    fn a_press_beside_the_thumb_brings_its_middle_there() {
        let b = bar(660, SPAN).unwrap();
        // Under the thumb, with room for half of it on either side.
        let y = b.top + b.thumb + 100;
        let (grab, scroll) = b.press(y, 0);
        assert_eq!(grab, b.thumb / 2);
        assert!(scroll > 0);
        assert!((b.thumb_top(scroll) + grab - y).abs() <= 1);
        // Near an end the thumb stops at it.
        assert_eq!(b.press(b.bottom - 2, 0).1, SPAN);
        assert_eq!(b.press(b.top + 1, SPAN).1, 0);
        // Dragged on from there, the pointer keeps its hold.
        assert_eq!(b.drag_from(y + 10, grab, scroll), scroll + 20);
        assert_eq!(b.drag(b.top - 300, grab), 0);
        assert_eq!(b.drag(b.bottom + 300, grab), SPAN);
    }
}
