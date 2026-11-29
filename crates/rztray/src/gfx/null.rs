//! The painter off Windows: the GDI painter's methods, drawing nothing.
//! It measures text deterministically, so pages can be laid out in tests
//! on any host.

use super::{lines_by_words, rect, scale, Color, Colors, Rect, Seg, ICON};

/// The width of one character, as a share of the pixel size, in 1/100.
const ADVANCE_PERCENT: i32 = 55;

/// Draws nothing, in 96-DPI units like the GDI painter.
pub struct Painter {
    pub dpi: u32,
    /// The surface in device pixels.
    pub size: (i32, i32),
}

impl Painter {
    pub fn new(dpi: u32) -> Painter {
        Painter { dpi, size: (0, 0) }
    }

    pub fn clip_rect(&self) -> Option<Rect> {
        None
    }
    pub fn clip(&self, _r: Option<Rect>) {}

    /// The GDI painter's dry pass: this one never draws.
    pub fn set_dry(&self, _dry: bool) {}

    pub fn frame(&self, _color: Color) {}

    pub fn px(&self, v: i32) -> i32 {
        scale(v, self.dpi)
    }

    pub fn r(&self, r: Rect) -> Rect {
        rect(
            self.px(r.left),
            self.px(r.top),
            self.px(r.right),
            self.px(r.bottom),
        )
    }

    pub fn text(&self, s: &str, r: Rect, _px: i32, _weight: i32, color: Color, _flags: u32) {
        #[cfg(test)]
        super::record(super::Drawn::Text(s.into(), r, color));
        let _ = (s, r, color);
    }

    pub fn icon(&self, _glyph: char, _r: Rect, _px: i32, _color: Color) {}

    /// Width of one line of text, in 96-DPI units: a fixed advance per
    /// character, scaled by the pixel size, whatever the weight. Icon
    /// glyphs (`weight == ICON`) are about one em wide, so they count as
    /// one em each.
    pub fn text_width(&self, s: &str, px: i32, weight: i32) -> i32 {
        let n = s.chars().count() as i32;
        let advance = if weight == ICON { 100 } else { ADVANCE_PERCENT };
        (n * px * advance + 99) / 100
    }

    /// The lines `s` takes wrapped between its words in a box as wide as
    /// `r`, as the GDI painter draws it: a word that does not fit the
    /// rest of a line starts the next. 0 for no text.
    pub fn text_lines(&self, s: &str, r: Rect, px: i32, weight: i32) -> i32 {
        if s.is_empty() {
            return 0;
        }
        lines_by_words(s, r.right - r.left, |t| self.text_width(t, px, weight))
    }

    pub fn round_r(&self, _r: Rect, _radius: i32, _fill: Color, _border: Color) {}

    pub fn round(&self, _r: Rect, _fill: Color, _border: Color) {}

    pub fn fill(&self, _r: Rect, _color: Color) {}

    pub fn ellipse(&self, r: Rect, fill: Option<Color>, _border: Option<Color>) {
        #[cfg(test)]
        super::record(super::Drawn::Ellipse(r, fill));
        let _ = (r, fill);
    }

    pub fn ring(
        &self,
        _r: Rect,
        _thickness: i32,
        _fraction: f32,
        _on: Color,
        _off: Color,
        _bg: Color,
    ) {
    }

    pub fn line(&self, _x1: f32, _y1: f32, _x2: f32, _y2: f32, _color: Color) {}

    pub fn polyline(&self, _points: &[(f32, f32)], _width: i32, _color: Color) {}

    pub fn plot(&self, _points: &[(f32, f32)], _width: i32, _color: Color) {}

    pub fn path(
        &self,
        _start: (f32, f32),
        _segs: &[Seg],
        _fill: Option<Color>,
        _stroke: Option<Color>,
    ) {
    }

    pub fn button(&self, _label: &str, _r: Rect, _c: &Colors, _selected: bool, _hover: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_text_by_characters_and_size() {
        let p = Painter::new(96);
        assert_eq!(p.text_width("", 12, 400), 0);
        assert_eq!(p.text_width("abcd", 10, 400), 22);
        // Characters, not bytes; the weight does not matter.
        assert_eq!(p.text_width("żółw", 10, 600), 22);
        // Icon glyphs are one em wide.
        assert_eq!(p.text_width("\u{E72C}\u{E7A7}", 16, ICON), 32);
        // Rounded up, like the GDI painter's conversion to 96-DPI units.
        assert_eq!(p.text_width("a", 13, 400), 8);
        assert_eq!(Painter::new(192).text_width("abcd", 10, 400), 22);
    }

    #[test]
    fn scales_to_device_pixels() {
        let p = Painter::new(144);
        assert_eq!(p.px(10), 15);
        assert_eq!(p.r(rect(0, 10, 20, 30)), rect(0, 15, 30, 45));
    }
}
