//! Drawing shared by the flyout and the settings window: our own geometry,
//! colour and text-flag types, the light and dark palettes, and a painter
//! that works in 96-DPI units.
//!
//! This file is portable. `Painter` is a concrete type picked by target:
//! `gdi.rs` draws with GDI on Windows (and is the only place that converts
//! these types to Win32); `null.rs` draws nothing elsewhere and measures
//! text deterministically, so the pages can be laid out in tests on any
//! host.

#[cfg(windows)]
mod gdi;
#[cfg(not(windows))]
mod null;
/// The antialiased shapes and the text widths the GDI painter keeps.
#[cfg_attr(not(windows), allow(dead_code))]
mod tiles;
#[cfg_attr(not(windows), allow(dead_code))]
mod widths;

#[cfg(all(windows, feature = "demo"))]
pub use gdi::paint_through;
#[cfg(all(test, windows))]
pub use gdi::test_painter;
#[cfg(windows)]
pub use gdi::{make_font, paint_buffered, window_dpi, Buffer, Painter};
#[cfg(not(windows))]
pub use null::Painter;

/// A painter for tests: the null painter off Windows.
#[cfg(all(test, not(windows)))]
pub fn test_painter(dpi: u32) -> Painter {
    Painter::new(dpi)
}

/// Pseudo font weight that selects the icon font (Segoe Fluent Icons, or
/// Segoe MDL2 Assets where Windows has no Fluent font: the same code points).
pub const ICON: i32 = -1;

/// Which of Windows 11's fonts are installed.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Faces {
    /// Segoe UI Variable.
    pub variable: bool,
    /// Segoe Fluent Icons.
    pub fluent: bool,
}

/// The font face for `px` (96-DPI pixels) at `weight`, and the weight to ask
/// GDI for.
///
/// Segoe UI Variable is one family per optical size in GDI (Small, Text,
/// Display, by the sizes of Windows 11's type ramp). A semibold has to be
/// asked for by the face's name, cut to the 31 characters a `LOGFONT` holds:
/// weight 600 on the regular face gets a smeared regular instead.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn face(px: i32, weight: i32, faces: Faces) -> (&'static str, i32) {
    if weight == ICON {
        let name = if faces.fluent {
            "Segoe Fluent Icons"
        } else {
            "Segoe MDL2 Assets"
        };
        return (name, 400);
    }
    let semibold = (500..700).contains(&weight);
    let name = match (faces.variable, semibold) {
        (false, false) => "Segoe UI",
        (false, true) => "Segoe UI Semibold",
        (true, false) if px <= 12 => "Segoe UI Variable Small",
        (true, false) if px < 20 => "Segoe UI Variable Text",
        (true, false) => "Segoe UI Variable Display",
        (true, true) if px <= 12 => "Segoe UI Variable Small Semibol",
        (true, true) if px < 20 => "Segoe UI Variable Text Semibold",
        (true, true) => "Segoe UI Variable Display Semib",
    };
    (name, if semibold { 600 } else { weight })
}

/// One pixel of an antialiased shape: `layers` are colours with the share of
/// the pixel each covers (together at most 1). Premultiplied
/// alpha-red-green-blue, as `AlphaBlend` takes it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn premultiplied(layers: &[(Color, f32)]) -> u32 {
    let (mut a, mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &(c, cover) in layers {
        let cover = cover.clamp(0.0, 1.0);
        a += cover;
        r += c.r() as f32 * cover;
        g += c.g() as f32 * cover;
        b += c.b() as f32 * cover;
    }
    let a = (a.min(1.0) * 255.0).round() as u32;
    // No channel may exceed alpha.
    let ch = |v: f32| (v.round() as u32).min(a);
    a << 24 | ch(r) << 16 | ch(g) << 8 | ch(b)
}

/// How much of a pixel lies inside an edge, `d` pixels from its centre
/// (positive inside).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn cover(d: f32) -> f32 {
    (d + 0.5).clamp(0.0, 1.0)
}

/// A rectangle, right and bottom exclusive. Same layout as Win32's `RECT`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// A colour as `0x00BBGGRR`, the byte order of Win32's `COLORREF`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color(pub u32);

impl Color {
    pub const fn r(self) -> u8 {
        self.0 as u8
    }

    pub const fn g(self) -> u8 {
        (self.0 >> 8) as u8
    }

    pub const fn b(self) -> u8 {
        (self.0 >> 16) as u8
    }
}

/// How `Painter::text` places text in its box. Combine with `|`.
pub mod text {
    pub const LEFT: u32 = 0x0000;
    pub const CENTER: u32 = 0x0001;
    pub const RIGHT: u32 = 0x0002;
    /// Centred vertically; only with `SINGLE_LINE`.
    pub const VCENTER: u32 = 0x0004;
    /// Breaks lines between words.
    pub const WORD_BREAK: u32 = 0x0010;
    pub const SINGLE_LINE: u32 = 0x0020;
    /// Ends text that does not fit with "…".
    pub const ELLIPSIS: u32 = 0x8000;
}

/// The lines `s` takes in `width` when it is wrapped between its words
/// only: a word that does not fit the rest of a line starts the next,
/// and one wider than `width` has a line of its own. `measure` says how
/// wide a text is.
fn lines_by_words(s: &str, width: i32, measure: impl Fn(&str) -> i32) -> i32 {
    let space = measure(" ");
    let (mut lines, mut used) = (1, 0);
    for word in s.split_whitespace() {
        let w = measure(word);
        if used > 0 && used + space + w > width {
            lines += 1;
            used = w;
        } else {
            used += if used > 0 { space } else { 0 } + w;
        }
    }
    lines
}

pub fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

pub fn scale(v: i32, dpi: u32) -> i32 {
    v * dpi as i32 / 96
}

pub fn contains(r: &Rect, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// What `a` and `b` share; `None` when that is nothing.
pub fn overlap(a: &Rect, b: &Rect) -> Option<Rect> {
    let r = rect(
        a.left.max(b.left),
        a.top.max(b.top),
        a.right.min(b.right),
        a.bottom.min(b.bottom),
    );
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

/// What of a window a change makes it draw anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    All,
    /// This much, in the units of the targets it was worked out from.
    Part(Rect),
}

/// How far around a control its look may reach: a border, a slider's
/// knob at the end of its track.
const REACH: i32 = 4;

/// What a pointer that went from `old` to `new` changes of a window whose
/// last paint put its click targets at `targets`: one box around the
/// targets of both and around every target that lies over one of them
/// (the cross on a DPI stage's tile is lit with the tile), [`REACH`]
/// wider. A control draws its lit look inside its target; `--check-hover`
/// of the demo proves it of every page it has.
///
/// Everything when one of the two is not among the targets: a paint
/// since then no longer drew it, and where it showed is not known.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn hover_damage<H: PartialEq + Copy>(
    targets: &[(Rect, H)],
    old: Option<H>,
    new: Option<H>,
) -> Damage {
    let mut own: Vec<Rect> = Vec::new();
    for h in [old, new].into_iter().flatten() {
        let before = own.len();
        own.extend(targets.iter().filter(|(_, t)| *t == h).map(|(r, _)| *r));
        if own.len() == before {
            return Damage::All;
        }
    }
    let around = |a: Rect, b: &Rect| {
        rect(
            a.left.min(b.left),
            a.top.min(b.top),
            a.right.max(b.right),
            a.bottom.max(b.bottom),
        )
    };
    let Some(mut all) = own.first().copied() else {
        return Damage::Part(Rect::default());
    };
    for (r, _) in targets {
        if own.iter().any(|o| overlap(o, r).is_some()) {
            all = around(all, r);
        }
    }
    Damage::Part(rect(
        all.left - REACH,
        all.top - REACH,
        all.right + REACH,
        all.bottom + REACH,
    ))
}

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

/// Black or white, whichever reads better on `bg`.
pub fn text_on(bg: Color) -> Color {
    let (r, g, b) = (bg.r() as u32, bg.g() as u32, bg.b() as u32);
    if r * 299 + g * 587 + b * 114 > 150_000 {
        rgb(0, 0, 0)
    } else {
        rgb(255, 255, 255)
    }
}

/// `a` blended towards `b` by `t` (0.0 to 1.0).
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let ch = |c: Color, s: u32| ((c.0 >> s) & 0xff) as f32;
    let m = |s| (ch(a, s) + (ch(b, s) - ch(a, s)) * t).round() as u8;
    rgb(m(0), m(8), m(16))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    /// The system accent, in the shade Windows uses on this background.
    pub accent: Color,
}

#[derive(Clone, Copy)]
pub struct Colors {
    /// The settings window's background.
    pub window: Color,
    /// The flyout's background.
    pub bg: Color,
    /// Cards in the settings window.
    pub card: Color,
    pub control: Color,
    pub hover: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

pub fn colors(t: Theme) -> Colors {
    if t.dark {
        Colors {
            window: rgb(0x20, 0x20, 0x20),
            bg: rgb(0x2c, 0x2c, 0x2c),
            card: rgb(0x2b, 0x2b, 0x2b),
            control: rgb(0x3a, 0x3a, 0x3a),
            hover: rgb(0x47, 0x47, 0x47),
            border: rgb(0x4a, 0x4a, 0x4a),
            text: rgb(0xff, 0xff, 0xff),
            muted: rgb(0xa8, 0xa8, 0xa8),
            accent: t.accent,
            good: rgb(0x6c, 0xcb, 0x5f),
            warn: rgb(0xfc, 0xb9, 0x00),
            bad: rgb(0xff, 0x99, 0xa4),
        }
    } else {
        Colors {
            window: rgb(0xf3, 0xf3, 0xf3),
            bg: rgb(0xf3, 0xf3, 0xf3),
            card: rgb(0xfb, 0xfb, 0xfb),
            control: rgb(0xfd, 0xfd, 0xfd),
            hover: rgb(0xe9, 0xe9, 0xe9),
            border: rgb(0xd5, 0xd5, 0xd5),
            text: rgb(0x1a, 0x1a, 0x1a),
            muted: rgb(0x5f, 0x5f, 0x5f),
            accent: t.accent,
            good: rgb(0x0f, 0x7b, 0x0f),
            warn: rgb(0x9d, 0x5d, 0x00),
            bad: rgb(0xc4, 0x2b, 0x1c),
        }
    }
}

/// A path segment for `Painter::path`.
#[derive(Clone, Copy)]
pub enum Seg {
    Line(f32, f32),
    Curve([f32; 6]),
}

/// The dashes of a dashed line along `points`: each `on` long and `off`
/// from the next, measured along the line and around its corners. Each
/// dash is a line of its own, for `Painter::plot`.
pub fn dashes(points: &[(f32, f32)], on: f32, off: f32) -> Vec<Vec<(f32, f32)>> {
    let mut out = Vec::new();
    let positive = |v: f32| v.is_finite() && v > 0.0;
    if points.len() < 2 || !positive(on) || !positive(off) {
        return out;
    }
    let mut dash = vec![points[0]];
    let mut drawing = true;
    // What is left of the dash, or of the space after it.
    let mut left = on;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let mut done = 0.0;
        while len - done > left {
            done += left;
            let p = (
                a.0 + (b.0 - a.0) * done / len,
                a.1 + (b.1 - a.1) * done / len,
            );
            if drawing {
                // Not twice when the dash ends on a corner.
                if dash.last() != Some(&p) {
                    dash.push(p);
                }
                out.push(std::mem::take(&mut dash));
            } else {
                dash = vec![p];
            }
            drawing = !drawing;
            left = if drawing { on } else { off };
        }
        left -= len - done;
        if drawing {
            dash.push(b);
        }
    }
    if drawing && dash.len() >= 2 {
        out.push(dash);
    }
    out
}

impl Painter {
    /// A dashed line through `points`, `width` units wide: [`dashes`],
    /// each drawn as a line.
    pub fn dashed(&self, points: &[(f32, f32)], width: i32, color: Color, on: f32, off: f32) {
        for dash in dashes(points, on, off) {
            self.plot(&dash, width, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_colorref_order() {
        let c = rgb(0x12, 0x34, 0x56);
        assert_eq!(c, Color(0x0056_3412));
        assert_eq!((c.r(), c.g(), c.b()), (0x12, 0x34, 0x56));
    }

    #[test]
    fn mixes_and_picks_text_colour() {
        let (black, white) = (rgb(0, 0, 0), rgb(255, 255, 255));
        assert_eq!(mix(black, white, 0.0), black);
        assert_eq!(mix(black, white, 1.0), white);
        assert_eq!(mix(black, white, 0.5), rgb(128, 128, 128));
        assert_eq!(text_on(white), black);
        assert_eq!(text_on(rgb(0x00, 0x5f, 0xb8)), white);
    }

    #[test]
    fn picks_faces_by_size_weight_and_what_is_installed() {
        let old = Faces {
            variable: false,
            fluent: false,
        };
        let new = Faces {
            variable: true,
            fluent: true,
        };
        assert_eq!(face(13, 400, old), ("Segoe UI", 400));
        assert_eq!(face(13, 600, old), ("Segoe UI Semibold", 600));
        assert_eq!(face(13, 700, old), ("Segoe UI", 700));
        assert_eq!(face(16, ICON, old), ("Segoe MDL2 Assets", 400));
        assert_eq!(face(16, ICON, new), ("Segoe Fluent Icons", 400));
        assert_eq!(face(12, 400, new), ("Segoe UI Variable Small", 400));
        assert_eq!(face(13, 400, new), ("Segoe UI Variable Text", 400));
        assert_eq!(face(19, 700, new), ("Segoe UI Variable Text", 700));
        assert_eq!(face(20, 400, new), ("Segoe UI Variable Display", 400));
        assert_eq!(face(12, 600, new), ("Segoe UI Variable Small Semibol", 600));
        assert_eq!(face(13, 600, new), ("Segoe UI Variable Text Semibold", 600));
        assert_eq!(face(22, 600, new), ("Segoe UI Variable Display Semib", 600));
        // A LOGFONT's face name holds 31 characters.
        for px in [10, 13, 24] {
            for weight in [400, 600, 700, ICON] {
                for faces in [old, new] {
                    assert!(face(px, weight, faces).0.len() <= 31);
                }
            }
        }
    }

    #[test]
    fn premultiplies_layers() {
        let (red, blue) = (rgb(255, 0, 0), rgb(0, 0, 255));
        assert_eq!(premultiplied(&[]), 0);
        assert_eq!(premultiplied(&[(red, 1.0)]), 0xffff_0000);
        assert_eq!(premultiplied(&[(red, 0.5)]), 0x8080_0000);
        assert_eq!(premultiplied(&[(red, 0.5), (blue, 0.5)]), 0xff80_0080);
        // Too much cover stays a valid pixel.
        assert_eq!(premultiplied(&[(red, 1.0), (red, 1.0)]), 0xffff_0000);
        assert_eq!(cover(-0.5), 0.0);
        assert_eq!(cover(0.0), 0.5);
        assert_eq!(cover(3.0), 1.0);
    }

    #[test]
    fn dashes_follow_the_line_around_its_corners() {
        // 10 along, then 10 down: dashes of 4, spaces of 2.
        let line = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        let d = dashes(&line, 4.0, 2.0);
        assert_eq!(
            d,
            [
                vec![(0.0, 0.0), (4.0, 0.0)],
                // Around the corner.
                vec![(6.0, 0.0), (10.0, 0.0)],
                vec![(10.0, 2.0), (10.0, 6.0)],
                // Cut short by the line's end.
                vec![(10.0, 8.0), (10.0, 10.0)],
            ]
        );
        // The dashes and the spaces add up to the line.
        let long = [(0.0, 5.0), (100.0, 5.0)];
        let d = dashes(&long, 4.0, 4.0);
        assert_eq!(d.len(), 13);
        assert!(d.iter().all(|p| p.len() == 2 && p[1].0 - p[0].0 <= 4.0));
        // A dash that takes a corner keeps the corner.
        let d = dashes(&line, 12.0, 3.0);
        assert_eq!(d[0], [(0.0, 0.0), (10.0, 0.0), (10.0, 2.0)]);
        assert_eq!(d[1], [(10.0, 5.0), (10.0, 10.0)]);
        // Nothing to draw, or nothing sensible asked.
        assert!(dashes(&line[..1], 4.0, 2.0).is_empty());
        assert!(dashes(&[], 4.0, 2.0).is_empty());
        assert!(dashes(&line, 0.0, 2.0).is_empty());
        assert!(dashes(&line, 4.0, 0.0).is_empty());
        assert!(dashes(&line, f32::NAN, 2.0).is_empty());
        // A line of no length is no dash, and no endless loop.
        assert!(dashes(&[(1.0, 1.0), (1.0, 1.0)], 4.0, 2.0)
            .iter()
            .all(|d| d.len() == 2));
    }

    #[test]
    fn a_pointer_that_moves_damages_what_it_left_and_what_it_reached() {
        #[derive(Clone, Copy, PartialEq, Debug)]
        enum Hit {
            Tile(u8),
            Cross(u8),
            Far,
            Gone,
        }
        use Hit::*;
        let tile = |i: i32| rect(100 * i, 50, 100 * i + 90, 120);
        // Two tiles, the first also in a list further down, a cross on
        // the second, and something far from all of them.
        let targets = [
            (tile(0), Tile(0)),
            (tile(1), Tile(1)),
            (rect(170, 54, 186, 70), Cross(1)),
            (rect(0, 300, 90, 330), Tile(0)),
            (rect(600, 400, 700, 430), Far),
        ];
        let damage = |old, new| hover_damage(&targets, old, new);
        let part = |l, t, r, b| Damage::Part(rect(l - 4, t - 4, r + 4, b + 4));
        // Onto a control or off it: all its targets, a little wider.
        assert_eq!(damage(None, Some(Far)), part(600, 400, 700, 430));
        assert_eq!(damage(Some(Far), None), part(600, 400, 700, 430));
        assert_eq!(damage(None, Some(Tile(0))), part(0, 50, 90, 330));
        // From one to the next: both.
        assert_eq!(damage(Some(Tile(0)), Some(Far)), part(0, 50, 700, 430));
        // The cross lies on its tile: leaving it also unlights the tile,
        // and reaching the tile is reaching what lies on it.
        assert_eq!(damage(Some(Cross(1)), None), part(100, 50, 190, 120));
        assert_eq!(damage(None, Some(Tile(1))), part(100, 50, 190, 120));
        // What is no longer a target shows nobody knows where.
        assert_eq!(damage(Some(Gone), Some(Far)), Damage::All);
        assert_eq!(damage(Some(Far), Some(Gone)), Damage::All);
        assert_eq!(hover_damage::<Hit>(&[], None, Some(Far)), Damage::All);
        // No change of the pointer is no damage.
        assert_eq!(damage(None, None), Damage::Part(Rect::default()));
    }

    #[test]
    fn rects_overlap_where_both_are() {
        let a = rect(0, 0, 10, 10);
        assert_eq!(overlap(&a, &rect(5, 6, 20, 20)), Some(rect(5, 6, 10, 10)));
        assert_eq!(overlap(&a, &a), Some(a));
        // Side by side, or one of them empty: nothing.
        assert_eq!(overlap(&a, &rect(10, 0, 20, 10)), None);
        assert_eq!(overlap(&a, &rect(0, 10, 10, 20)), None);
        assert_eq!(overlap(&a, &rect(5, 5, 5, 9)), None);
    }

    #[test]
    fn rects_contain_their_top_left_only() {
        let r = rect(10, 20, 30, 40);
        assert!(contains(&r, 10, 20));
        assert!(!contains(&r, 30, 20));
        assert!(!contains(&r, 10, 40));
        assert_eq!(scale(30, 144), 45);
    }
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub enum Drawn {
    Text(String, Rect, Color),
    Ellipse(Rect, Option<Color>),
}
#[cfg(test)]
thread_local! { static DRAWN: std::cell::RefCell<Vec<Drawn>> = const { std::cell::RefCell::new(Vec::new()) }; }
#[cfg(test)]
fn record(d: Drawn) {
    DRAWN.with_borrow_mut(|v| v.push(d));
}
#[cfg(test)]
pub fn take_drawn() -> Vec<Drawn> {
    DRAWN.with_borrow_mut(std::mem::take)
}
