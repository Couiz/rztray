//! The GDI painter: draws our `Rect`, `Color` and text flags on a device
//! context. The only place in the page code that converts them to Win32.
//!
//! A window keeps one [`Buffer`] while it is open: its back buffer and
//! the painter on it, with the fonts, the antialiased shapes and the text
//! widths its paints made. A paint draws only the part that was
//! invalidated and copies only that to the screen. Every GDI object a
//! painter makes is gone when it is dropped, and the buffer with the
//! window: nothing of it is left while no window is open.

use std::cell::{Cell, RefCell};
use std::mem::{align_of, size_of};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{COLORREF, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CLR_INVALID, DC_BRUSH, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, NULL_BRUSH, NULL_PEN,
    TRANSPARENT,
};

use super::tiles::{self, Tiles};
use super::widths::{self, Widths};
use super::{
    cover, face, lines_by_words, overlap, premultiplied, rect, rgb, scale, text, text_on, Color,
    Colors, Faces, Rect, Seg, ICON,
};
use rzsys::ui::gdi as sysgdi;

// The conversions below are free: same layouts.
const _: () =
    assert!(size_of::<Rect>() == size_of::<RECT>() && align_of::<Rect>() == align_of::<RECT>());
const _: () = assert!(size_of::<Color>() == size_of::<COLORREF>());

impl From<Rect> for RECT {
    fn from(r: Rect) -> RECT {
        RECT {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Rect {
        rect(r.left, r.top, r.right, r.bottom)
    }
}

impl From<Color> for COLORREF {
    fn from(c: Color) -> COLORREF {
        c.0
    }
}

/// Our text flags as `DrawTextW` flags.
fn dt(flags: u32) -> DRAW_TEXT_FORMAT {
    [
        (text::CENTER, DT_CENTER),
        (text::RIGHT, DT_RIGHT),
        (text::VCENTER, DT_VCENTER),
        (text::WORD_BREAK, DT_WORDBREAK),
        (text::SINGLE_LINE, DT_SINGLELINE),
        (text::ELLIPSIS, DT_END_ELLIPSIS),
    ]
    .iter()
    .filter(|(ours, _)| flags & ours != 0)
    .fold(DT_LEFT, |acc, (_, win)| acc | win)
}

/// A painter for tests, measuring text like the window does, on a memory
/// device context (not freed: tests only).
#[cfg(test)]
pub fn test_painter(dpi: u32) -> Painter {
    let dc = sysgdi::Dc::compatible(None);
    Painter::new(dc, dpi)
}

pub fn window_dpi(hwnd: impl Into<rzsys::ui::window::Hwnd>) -> u32 {
    match sysgdi::window_dpi(hwnd) {
        0 => 96,
        d => d,
    }
}

/// Which of Windows 11's fonts this PC has. Looked up once: installing a
/// font while rztray runs changes nothing until it restarts.
pub fn faces() -> Faces {
    static FACES: OnceLock<Faces> = OnceLock::new();
    *FACES.get_or_init(|| {
        let dc = sysgdi::Dc::compatible(None);
        if dc.is_null() {
            return Faces {
                variable: false,
                fluent: false,
            };
        }
        // GDI gives some other font for a face it does not have, so ask what
        // it selected. It answers with the full name, we ask with the first
        // 31 characters.
        let has = |name: &str| {
            let font = sysgdi::create_font(16, 400, false, name);
            if font.is_null() {
                return false;
            }
            let got = sysgdi::selected_text_face(dc, font.handle());
            drop(font);
            got.starts_with(name)
        };
        let all = Faces {
            variable: true,
            fluent: true,
        };
        // Every face `face` may name: a Windows with only some of them keeps
        // Segoe UI throughout.
        let variable = [12, 13, 20].iter().all(|&px| {
            [400, 600]
                .iter()
                .all(|&weight| has(face(px, weight, all).0))
        });
        let fluent = has(face(16, ICON, all).0);
        dc.delete();
        Faces { variable, fluent }
    })
}

/// The font for text of `px` 96-DPI pixels at `weight` (`ICON`: the icon
/// font), `height` device pixels tall. Smoothed with ClearType, or
/// (`cleartype` off) as Windows is set to. The caller deletes it.
pub fn make_font(height: i32, px: i32, weight: i32, cleartype: bool) -> sysgdi::Font {
    owned_font(height, px, weight, cleartype)
}

fn owned_font(height: i32, px: i32, weight: i32, cleartype: bool) -> sysgdi::Font {
    let (name, weight) = face(px, weight, faces());
    sysgdi::create_font(height, weight, cleartype, name)
}

/// A 32-bit bitmap in memory that antialiased shapes are made in, before
/// they are blended onto the painter's surface. Top row first.
struct Scratch {
    dib: sysgdi::Dib,
    w: i32,
    h: i32,
}

impl Scratch {
    fn new(w: i32, h: i32) -> Option<Scratch> {
        Some(Scratch {
            dib: sysgdi::Dib::new(w, h)?,
            w,
            h,
        })
    }

    /// All its pixels, `w` to a row. After drawing on `dc`, call `GdiFlush`
    /// first.
    fn pixels(&mut self) -> &mut [u32] {
        self.dib.pixels()
    }
}

/// Paths are drawn this many times larger and scaled down: 16 shades on an
/// edge.
const SAMPLES: i32 = 4;

/// The largest path, in device pixels a side, that is antialiased (64 MB of
/// scratch bitmap at most); larger ones are drawn plain.
const SMOOTH_PATH_LIMIT: i32 = 1024;

/// The largest piece of a [`Painter::polyline`] and tile of a
/// [`Painter::plot`], in device pixels a side.
const PIECE: i32 = 256;

/// The largest scratch bitmap, in pixels a side. Nothing drawn comes near.
const SCRATCH_LIMIT: i32 = SMOOTH_PATH_LIMIT * SAMPLES;

/// The largest scratch bitmap kept from one paint to the next, in pixels
/// (1 MB): enough to blend any shape that is kept. The one a path is
/// made in, [`SAMPLES`] times larger each way, goes after the paint.
const SCRATCH_KEPT: i32 = 512 * 512;

/// What an antialiased shape is made from, in device pixels: the same
/// again are the same pixels, wherever on the surface they go.
#[derive(PartialEq, Eq, Hash)]
enum Shape {
    /// A whole rounded box, when it is small ([`SMALL_BOX`]).
    Box {
        w: i32,
        h: i32,
        rad: i32,
        bw: i32,
        fill: Color,
        border: Color,
    },
    /// One corner of a larger rounded box.
    Corner {
        rad: i32,
        bw: i32,
        fill: Color,
        border: Color,
        right: bool,
        bottom: bool,
    },
    Ellipse {
        w: i32,
        h: i32,
        bw: i32,
        fill: Option<Color>,
        border: Option<Color>,
    },
    Ring {
        w: i32,
        h: i32,
        thickness: i32,
        /// The bits of the fraction lit.
        fraction: u32,
        on: Color,
        off: Color,
        bg: Color,
    },
    /// A path in its box: its start, then per segment [`LINE`] and a
    /// point or [`CURVE`] and three, from the box's corner. In pixels;
    /// when `fine` in [`SAMPLES`]ths of one, and [`MOVE`] and a point
    /// begin another line.
    Path {
        w: i32,
        h: i32,
        pen: i32,
        fine: bool,
        fill: Option<Color>,
        stroke: Option<Color>,
        points: Vec<i32>,
    },
}

/// The largest rounded box, in pixels, that is kept and blended as one
/// shape (a button, a key cap, a switch): one call in place of the eleven
/// its fills and corners take. A larger one is mostly fill, which is
/// cheaper filled than blended.
const SMALL_BOX: i32 = 96 * 96;

/// What comes before a segment's points in [`Shape::Path`].
const LINE: i32 = 0;
const CURVE: i32 = 1;
const MOVE: i32 = 2;

/// The farthest point of a [`Painter::plot`] from the origin, in
/// [`SAMPLES`]ths of a device pixel: what is beyond is taken as there.
const PLOT_REACH: i32 = 1 << 24;

/// The most tiles a [`Painter::plot`] is smoothed in.
const PLOT_TILES: i32 = 1024;

/// Draws on a device context in 96-DPI units. Fonts are made on first use
/// and deleted with the painter; so are the scratch bitmap of the
/// antialiased shapes, the shapes it keeps ([`Tiles`]) and the text
/// widths it measured ([`Widths`]). A window's painter lives as long as
/// the window ([`Buffer`]), so its paints share them.
pub struct Painter {
    pub dc: sysgdi::Dc,
    pub dpi: u32,
    /// The surface in device pixels.
    pub size: (i32, i32),
    fonts: RefCell<Vec<(i32, i32, sysgdi::Font)>>,
    scratch: RefCell<Option<Scratch>>,
    tiles: RefCell<Tiles<Shape>>,
    widths: RefCell<Widths>,
    /// The lines the texts it wrapped take ([`Self::text_lines`]), kept
    /// the same way: by font and box width, then by text.
    lines: RefCell<Widths>,
    /// The device context's own brush, which takes its colour per fill.
    brush: sysgdi::Object,
    /// The part of the surface this paint draws, in device pixels: all
    /// that drawing reaches. `None`: the whole surface.
    part: Cell<Option<Rect>>,
    /// What drawing reaches now: `part` within the clip of
    /// [`Self::clip`]. `None`: everything.
    clipped: Cell<Option<Rect>>,
    /// Caller clip before it is intersected with the paint damage region.
    requested_clip: Cell<Option<Rect>>,
    /// GDI gave no font or no measure, or refused something drawn, since
    /// this was last asked ([`Self::check`]): what the surface holds is
    /// not what should be there, and nothing made that way is kept, so
    /// the next paint tries again and draws everything.
    flawed: Cell<bool>,
    /// Nothing is drawn (text is still measured): a pass over a page that
    /// only lays it out ([`Self::set_dry`]).
    dry: Cell<bool>,
}

/// Selects `obj` into `dc` for the life of the guard.
type Selected = sysgdi::Selected;

impl Painter {
    pub fn new(dc: sysgdi::Dc, dpi: u32) -> Painter {
        sysgdi::set_bk_mode(&dc, TRANSPARENT as i32);
        Painter {
            dc,
            dpi,
            size: (0, 0),
            fonts: RefCell::new(Vec::new()),
            scratch: RefCell::new(None),
            tiles: RefCell::new(Tiles::new(tiles::LIMIT)),
            widths: RefCell::new(Widths::new(widths::LIMIT)),
            lines: RefCell::new(Widths::new(widths::LIMIT)),
            brush: sysgdi::stock_object(DC_BRUSH).handle(),
            part: Cell::new(None),
            clipped: Cell::new(None),
            requested_clip: Cell::new(None),
            flawed: Cell::new(false),
            dry: Cell::new(false),
        }
    }

    /// While `dry`, drawing draws nothing and the clip stays as it is:
    /// the settings window lays a page out once this way, to learn how
    /// tall its cards get, before it paints it.
    pub fn set_dry(&self, dry: bool) {
        self.dry.set(dry);
    }

    /// Before a paint: what [`Self::new`] set on the surface, again. It
    /// lives as long as the window, so what GDI refused then is asked for
    /// at every paint until it is given, not taken for done.
    fn prepare(&mut self) {
        let transparent = sysgdi::set_bk_mode(&self.dc, TRANSPARENT as i32) != 0;
        if self.brush.is_null() {
            self.brush = sysgdi::stock_object(DC_BRUSH).handle();
        }
        self.check(transparent && !self.brush.is_null());
    }

    /// Draws on another surface of `size` device pixels from now on, of
    /// the same DPI: what the painter keeps stays (the demo's
    /// screenshots, one bitmap each).
    #[cfg(feature = "demo")]
    pub fn target(&mut self, dc: sysgdi::Dc, size: (i32, i32)) {
        sysgdi::set_bk_mode(&dc, TRANSPARENT as i32);
        self.dc = dc;
        self.size = size;
        self.clipped.set(None);
    }

    /// The caller's current drawing limit.
    pub fn clip_rect(&self) -> Option<Rect> {
        self.requested_clip.get()
    }

    /// Limits drawing to `r`, or lifts the limit; never past the part being painted.
    pub fn clip(&self, r: Option<Rect>) {
        self.requested_clip.set(r);
        if self.dry.get() {
            return;
        }
        let part = self.part.get();
        let r = r.map(|r| self.r(r));
        self.check(sysgdi::select_clip_none(&self.dc) != 0);
        for c in [part, r].into_iter().flatten() {
            self.check(sysgdi::intersect_clip_rect(&self.dc, c.into()) != 0);
        }
        // A box that is none is GDI's to make sense of: nothing is
        // skipped for it.
        let r = r.filter(|r| r.right > r.left && r.bottom > r.top);
        self.clipped.set(match (part, r) {
            (Some(a), Some(b)) => Some(overlap(&a, &b).unwrap_or_default()),
            (a, b) => a.or(b),
        });
    }

    /// Whether drawing inside `r` (device pixels) can show: false only
    /// for a box wholly outside the clip or the part being painted,
    /// which GDI would cut away after the work was done. An empty box is
    /// GDI's to make sense of.
    fn reaches(&self, r: Rect) -> bool {
        if self.dry.get() {
            return false;
        }
        match self.clipped.get() {
            Some(c) if r.right > r.left && r.bottom > r.top => overlap(&r, &c).is_some(),
            _ => true,
        }
    }

    /// After a paint: lets go of the scratch bitmap when a path made it
    /// large and, after a paint of the `whole` surface, of the shapes it
    /// did not use (a paint of a part skips what is outside it).
    pub fn rest(&self, whole: bool) {
        if whole {
            self.tiles.borrow_mut().sweep();
        }
        let mut scratch = self.scratch.borrow_mut();
        if scratch.as_ref().is_some_and(|s| s.w * s.h > SCRATCH_KEPT) {
            *scratch = None;
        }
    }

    /// A 1-pixel border around the whole surface.
    pub fn frame(&self, color: Color) {
        let (w, h) = self.size;
        for r in [
            rect(0, 0, w, 1),
            rect(0, h - 1, w, h),
            rect(0, 0, 1, h),
            rect(w - 1, 0, w, h),
        ] {
            self.fill_any(r, color);
        }
    }

    pub fn px(&self, v: i32) -> i32 {
        scale(v, self.dpi)
    }

    /// Takes note of a GDI call of this paint that failed (`done`
    /// false): before the window kept its surface, the next paint drew
    /// everything again, and so it does after such a one. Returns `done`.
    fn check(&self, done: bool) -> bool {
        if !done {
            self.flawed.set(true);
        }
        done
    }

    pub fn r(&self, r: Rect) -> Rect {
        rect(
            self.px(r.left),
            self.px(r.top),
            self.px(r.right),
            self.px(r.bottom),
        )
    }

    fn pt(&self, x: f32, y: f32) -> POINT {
        let s = self.dpi as f32 / 96.0;
        POINT {
            x: (x * s).round() as i32,
            y: (y * s).round() as i32,
        }
    }

    /// The text font, or the icon font for `weight == ICON`.
    fn font(&self, px: i32, weight: i32) -> sysgdi::Object {
        let mut fonts = self.fonts.borrow_mut();
        if let Some((_, _, f)) = fonts.iter().find(|(p, w, _)| *p == px && *w == weight) {
            return f.handle();
        }
        // Cached under `weight` as asked: ICON and 400 are different fonts.
        let font = owned_font(self.px(px), px, weight, true);
        let handle = font.handle();
        if font.is_null() {
            // Not kept: asked for again at the next paint.
            self.flawed.set(true);
        } else {
            fonts.push((px, weight, font));
        }
        handle
    }

    pub fn text(&self, s: &str, r: Rect, px: i32, weight: i32, color: Color, flags: u32) {
        #[cfg(test)]
        super::record(super::Drawn::Text(s.into(), r, color));
        // DrawTextW reads the string even when told its length is 0, and an
        // empty Vec points nowhere.
        if s.is_empty() {
            return;
        }
        // DrawTextW draws inside the box it is given.
        let r = self.r(r);
        if !self.reaches(r) {
            return;
        }
        let mut r: RECT = r.into();
        let mut w: Vec<u16> = s.encode_utf16().collect();
        let font = Selected::borrowed(&self.dc, self.font(px, weight));
        // Drawn in whatever font was selected before, when not.
        self.check(font.ok());
        // Drawn in the colour before it, when not set.
        self.check(sysgdi::set_text_color(&self.dc, color.0) != CLR_INVALID);
        // No `&` mnemonics: "Power & device" is text, not a menu label.
        self.check(sysgdi::draw_text(&self.dc, &mut w, &mut r, dt(flags) | DT_NOPREFIX) != 0);
    }

    /// An icon-font glyph centred in `r`.
    pub fn icon(&self, glyph: char, r: Rect, px: i32, color: Color) {
        self.text(
            &glyph.to_string(),
            r,
            px,
            ICON,
            color,
            text::CENTER | text::VCENTER | text::SINGLE_LINE,
        );
    }

    /// Width of one line of text, in 96-DPI units.
    pub fn text_width(&self, s: &str, px: i32, weight: i32) -> i32 {
        if s.is_empty() {
            return 0;
        }
        let measured = self.widths.borrow_mut().get(s, px, weight, || {
            let w: Vec<u16> = s.encode_utf16().collect();
            let mut size = SIZE { cx: 0, cy: 0 };
            let font = self.font(px, weight);
            let selected = Selected::borrowed(&self.dc, font);
            let ok = selected.ok() && sysgdi::text_extent(&self.dc, &w, &mut size);
            // Of another font, or none at all: not a width to keep.
            (ok && !font.is_null()).then(|| (size.cx * 96 + self.dpi as i32 - 1) / self.dpi as i32)
        });
        measured.unwrap_or_else(|| {
            self.flawed.set(true);
            0
        })
    }

    /// The lines `s` takes when [`Self::text`] draws it with
    /// [`text::WORD_BREAK`] in a box as wide as `r`: `DrawTextW` is asked,
    /// with the font, the width in device pixels and the flags it then
    /// draws with, so what is measured is what is drawn. 0 for no text.
    ///
    /// With a word wider than the box `DrawTextW` measures in a box as
    /// wide as that word, which is not the one it draws in: the lines
    /// are then counted by the words' widths, which gives no fewer than
    /// are drawn.
    pub fn text_lines(&self, s: &str, r: Rect, px: i32, weight: i32) -> i32 {
        if s.is_empty() {
            return 0;
        }
        let units = r.right - r.left;
        let r = self.r(r);
        let width = (r.right - r.left).max(0);
        // Kept under the font and the width: `Widths` has two keys.
        let measured = self
            .lines
            .borrow_mut()
            .get(s, px * 1000 + weight, width, || {
                let font = self.font(px, weight);
                let selected = Selected::borrowed(&self.dc, font);
                let height = |flags: DRAW_TEXT_FORMAT| {
                    let mut w: Vec<u16> = s.encode_utf16().collect();
                    let mut r = RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: 0,
                    };
                    let flags = flags | DT_CALCRECT | DT_NOPREFIX;
                    let h = sysgdi::draw_text(&self.dc, &mut w, &mut r, flags);
                    (h, r.right)
                };
                let (all, right) = height(dt(text::LEFT | text::WORD_BREAK));
                let (line, _) = height(dt(text::LEFT | text::SINGLE_LINE));
                // Of another font, or no height at all: not one to keep.
                let ok = selected.ok() && !font.is_null() && all > 0 && line > 0;
                ok.then(|| {
                    if right > width {
                        lines_by_words(s, units, |t| self.text_width(t, px, weight))
                    } else {
                        (all + line - 1) / line
                    }
                })
            });
        measured.unwrap_or_else(|| {
            self.flawed.set(true);
            1
        })
    }

    /// A scratch bitmap of at least `w` by `h` pixels; `None` when that is
    /// over the limit or GDI has none to give (the shape is then not drawn).
    fn with_scratch<R>(&self, w: i32, h: i32, f: impl FnOnce(&mut Scratch) -> R) -> Option<R> {
        if w > SCRATCH_LIMIT || h > SCRATCH_LIMIT {
            return None;
        }
        let mut slot = self.scratch.borrow_mut();
        let (has_w, has_h) = slot.as_ref().map_or((0, 0), |s| (s.w, s.h));
        if has_w < w || has_h < h {
            // The old one goes first: never two at a time.
            *slot = None;
            *slot = Scratch::new(w.max(has_w).max(64), h.max(has_h).max(64));
        }
        slot.as_mut().map(f)
    }

    /// Blends the shape `key`, `w` by `h` device pixels, onto the
    /// surface at (`x`, `y`). `pixel(i, j)` is the one in column `i` of
    /// row `j`, premultiplied; asked only when the shape is not kept.
    fn blend(
        &self,
        key: Shape,
        (x, y): (i32, i32),
        (w, h): (i32, i32),
        mut pixel: impl FnMut(i32, i32) -> u32,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.tile(key, (x, y), (w, h), |pixels| {
            for (j, row) in pixels.chunks_exact_mut(w as usize).enumerate() {
                for (i, p) in row.iter_mut().enumerate() {
                    *p = pixel(i as i32, j as i32);
                }
            }
            true
        });
    }

    /// Blends the shape `key`, `w` by `h` device pixels (both positive),
    /// onto the surface at (`x`, `y`): the pixels kept for it, else the
    /// ones `make` writes, kept from now on. Skipped where nothing of it
    /// would show. False when the shape could not be made or blended.
    fn tile(
        &self,
        key: Shape,
        (x, y): (i32, i32),
        (w, h): (i32, i32),
        make: impl FnOnce(&mut [u32]) -> bool,
    ) -> bool {
        if !self.reaches(rect(x, y, x + w, y + h)) {
            return true;
        }
        let mut tiles = self.tiles.borrow_mut();
        let Some(pixels) = tiles.get(key, (w * h) as usize, make) else {
            // Not kept: made again at the next paint, which draws all.
            return self.check(false);
        };
        let blended = self.with_scratch(w, h, |s| {
            let stride = s.w as usize;
            let to = s.pixels();
            for (j, row) in pixels.chunks_exact(w as usize).enumerate() {
                to[j * stride..][..w as usize].copy_from_slice(row);
            }
            sysgdi::alpha_blend(self.dc, x, y, w, h, &s.dib)
        });
        self.check(blended.unwrap_or(false))
    }

    /// `r` in device pixels, filled with `color` by the device
    /// context's own brush: none is made for it. An empty or reversed
    /// `r` too, as GDI takes it.
    fn fill_any(&self, r: Rect, color: Color) {
        self.check(sysgdi::set_dc_brush_color(&self.dc, color.0) != CLR_INVALID);
        self.check(sysgdi::fill_rect(&self.dc, r.into(), self.brush));
    }

    /// `r` in device pixels, filled.
    fn fill_px(&self, r: Rect, color: Color) {
        if r.right > r.left && r.bottom > r.top {
            self.fill_any(r, color);
        }
    }

    /// A box with rounded corners and a 1-pixel border inside its edge.
    pub fn round_r(&self, r: Rect, radius: i32, fill: Color, border: Color) {
        let r = self.r(r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let rad = self.px(radius).clamp(0, w.min(h) / 2);
        let bw = self.px(1).max(1).min((w.min(h) + 1) / 2);
        // All of it is inside `r`.
        if !self.reaches(r) {
            return;
        }
        // A corner's pixel: of a quarter disc, its centre `rad` in from
        // both edges.
        let (radius, inner) = (rad as f32, (rad - bw) as f32);
        let corner = |i: i32, j: i32, right: bool, bottom: bool| {
            // From the disc's centre to the pixel's, along one axis.
            let from = |centre_first: bool, v: i32| {
                if centre_first {
                    v as f32 + 0.5
                } else {
                    radius - v as f32 - 0.5
                }
            };
            let dist = from(right, i).hypot(from(bottom, j));
            let (outer, inner) = (cover(radius - dist), cover(inner - dist));
            premultiplied(&[(fill, inner), (border, outer - inner)])
        };
        if w * h <= SMALL_BOX {
            // The same pixels as the fills and the corners below give:
            // the straight parts whole, in the order they are filled.
            let within = |i: i32, j: i32, (l, t, rt, b): (i32, i32, i32, i32)| {
                i >= l && i < rt && j >= t && j < b
            };
            let key = Shape::Box {
                w,
                h,
                rad,
                bw,
                fill,
                border,
            };
            self.blend(key, (r.left, r.top), (w, h), |i, j| {
                let (right, bottom) = (i >= w - rad, j >= h - rad);
                if (i < rad || right) && (j < rad || bottom) {
                    let (ci, cj) = (
                        if right { i - (w - rad) } else { i },
                        if bottom { j - (h - rad) } else { j },
                    );
                    return corner(ci, cj, right, bottom);
                }
                let edge = border != fill
                    && (within(i, j, (rad, 0, w - rad, bw))
                        || within(i, j, (rad, h - bw, w - rad, h))
                        || within(i, j, (0, rad, bw, h - rad))
                        || within(i, j, (w - bw, rad, w, h - rad)));
                let filled = within(i, j, (0, rad, w, h - rad))
                    || within(i, j, (rad, 0, w - rad, rad))
                    || within(i, j, (rad, h - rad, w - rad, h));
                if edge {
                    premultiplied(&[(border, 1.0)])
                } else if filled {
                    premultiplied(&[(fill, 1.0)])
                } else {
                    0
                }
            });
            return;
        }
        // The straight parts: a cross of the fill, and the four edges.
        self.fill_px(rect(r.left, r.top + rad, r.right, r.bottom - rad), fill);
        self.fill_px(rect(r.left + rad, r.top, r.right - rad, r.top + rad), fill);
        self.fill_px(
            rect(r.left + rad, r.bottom - rad, r.right - rad, r.bottom),
            fill,
        );
        if border != fill {
            let (l, t, rt, b) = (r.left + rad, r.top + rad, r.right - rad, r.bottom - rad);
            self.fill_px(rect(l, r.top, rt, r.top + bw), border);
            self.fill_px(rect(l, r.bottom - bw, rt, r.bottom), border);
            self.fill_px(rect(r.left, t, r.left + bw, b), border);
            self.fill_px(rect(r.right - bw, t, r.right, b), border);
        }
        for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)] {
            let x = if right { r.right - rad } else { r.left };
            let y = if bottom { r.bottom - rad } else { r.top };
            let key = Shape::Corner {
                rad,
                bw,
                fill,
                border,
                right,
                bottom,
            };
            self.blend(key, (x, y), (rad, rad), |i, j| corner(i, j, right, bottom));
        }
    }

    pub fn round(&self, r: Rect, fill: Color, border: Color) {
        self.round_r(r, 4, fill, border);
    }

    pub fn fill(&self, r: Rect, color: Color) {
        let r = self.r(r);
        if !self.dry.get() && self.reaches(r) {
            self.fill_any(r, color);
        }
    }

    /// An ellipse touching the sides of `r`, its 1-pixel border inside.
    pub fn ellipse(&self, r: Rect, fill: Option<Color>, border: Option<Color>) {
        #[cfg(test)]
        super::record(super::Drawn::Ellipse(r, fill));
        let r = self.r(r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let (a, b) = (w as f32 / 2.0, h as f32 / 2.0);
        let bw = if border.is_some() {
            self.px(1).max(1)
        } else {
            0
        };
        let key = Shape::Ellipse {
            w,
            h,
            bw,
            fill,
            border,
        };
        let bw = bw as f32;
        self.blend(key, (r.left, r.top), (w, h), |i, j| {
            let (x, y) = (i as f32 + 0.5 - a, j as f32 + 0.5 - b);
            // 1 on the edge, less inside.
            let k = (x / a).hypot(y / b);
            // How far inside the edge, along the line from the centre: exact
            // for a circle, close for the near-circles drawn here.
            let d = if k > 0.0 {
                x.hypot(y) * (1.0 - k) / k
            } else {
                a.min(b)
            };
            let (outer, inner) = (cover(d), cover(d - bw));
            let filled = if fill.is_some() { inner } else { 0.0 };
            premultiplied(&[
                (fill.unwrap_or_default(), filled),
                (border.unwrap_or_default(), outer - inner),
            ])
        });
    }

    /// A ring filled clockwise from 12 o'clock to `fraction` (0.0 to 1.0),
    /// around a disc of `bg`.
    pub fn ring(&self, r: Rect, thickness: i32, fraction: f32, on: Color, off: Color, bg: Color) {
        let r = self.r(r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let radius = cx.min(cy);
        let thickness = self.px(thickness);
        let hole_radius = radius - thickness as f32;
        let fraction = fraction.clamp(0.0, 1.0);
        // The end of the lit part, as an angle clockwise from 12 o'clock.
        let (sin, cos) = (fraction * std::f32::consts::TAU).sin_cos();
        let key = Shape::Ring {
            w,
            h,
            thickness,
            fraction: fraction.to_bits(),
            on,
            off,
            bg,
        };
        self.blend(key, (r.left, r.top), (w, h), |i, j| {
            let (x, y) = (i as f32 + 0.5 - cx, j as f32 + 0.5 - cy);
            let dist = x.hypot(y);
            let disc = cover(radius - dist);
            let hole = cover(hole_radius - dist).min(disc);
            let band = disc - hole;
            let lit = if fraction >= 1.0 {
                1.0
            } else if fraction <= 0.0 {
                0.0
            } else {
                // Right of the line up from the centre, and before the line
                // to the end: both up to half a turn, either beyond it.
                let (after_start, before_end) = (cover(x), cover(-(x * cos + y * sin)));
                if fraction <= 0.5 {
                    after_start.min(before_end)
                } else {
                    after_start.max(before_end)
                }
            };
            premultiplied(&[(bg, hole), (on, band * lit), (off, band * (1.0 - lit))])
        });
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color) {
        self.path((x1, y1), &[Seg::Line(x2, y2)], None, Some(color));
    }

    /// A path from `start` through cubic Béziers (`[c1, c2, end]` triples)
    /// and straight segments (`Seg::Line`). Filled and/or stroked.
    pub fn path(
        &self,
        start: (f32, f32),
        segs: &[Seg],
        fill: Option<Color>,
        stroke: Option<Color>,
    ) {
        self.path_with(start, segs, fill, stroke, self.px(1).max(1));
    }

    /// An open line through `points`, `width` units wide, with round ends
    /// and corners: a chart's line. Antialiased like [`Self::path`], in
    /// pieces of at most [`PIECE`] device pixels a side (a long line would
    /// need a scratch bitmap of its whole box otherwise, and one over
    /// [`SMOOTH_PATH_LIMIT`] would not be smoothed at all); a piece ends
    /// on a point of the line, where the next begins. Its points are on
    /// whole device pixels: an icon's strokes stay sharp.
    pub fn polyline(&self, points: &[(f32, f32)], width: i32, color: Color) {
        let pen = self.px(width).max(1);
        let limit = PIECE as f32 * 96.0 / self.dpi.max(1) as f32;
        // A stretch longer than a piece is cut into several.
        let mut pts: Vec<(f32, f32)> = Vec::with_capacity(points.len());
        for &p in points {
            if !(p.0.is_finite() && p.1.is_finite()) {
                continue;
            }
            match pts.last().copied() {
                Some(a) => {
                    let far = (p.0 - a.0).abs().max((p.1 - a.1).abs());
                    let n = (far / limit).ceil().clamp(1.0, 4096.0) as usize;
                    for k in 1..=n {
                        let t = k as f32 / n as f32;
                        pts.push((a.0 + (p.0 - a.0) * t, a.1 + (p.1 - a.1) * t));
                    }
                }
                None => pts.push(p),
            }
        }
        let mut i = 0;
        while i + 1 < pts.len() {
            let start = pts[i];
            let (mut low, mut high) = (start, start);
            let mut segs = Vec::new();
            let mut j = i + 1;
            while j < pts.len() {
                let p = pts[j];
                let (l, h) = (
                    (low.0.min(p.0), low.1.min(p.1)),
                    (high.0.max(p.0), high.1.max(p.1)),
                );
                if !segs.is_empty() && (h.0 - l.0 > limit || h.1 - l.1 > limit) {
                    break;
                }
                (low, high) = (l, h);
                segs.push(Seg::Line(p.0, p.1));
                j += 1;
            }
            self.path_with(start, &segs, None, Some(color), pen);
            i = j - 1;
        }
    }

    /// A [`Self::polyline`] with its points where they are, to a
    /// [`SAMPLES`]th of a device pixel: a chart's line, whose steps of a
    /// pixel and a half would come out one or two pixels high otherwise.
    /// Smoothed in tiles of at most [`PIECE`] device pixels a side that
    /// do not overlap, each with all of the line that reaches it: no
    /// pixel is blended twice, so nothing shows where two tiles meet.
    pub fn plot(&self, points: &[(f32, f32)], width: i32, color: Color) {
        let pen = self.px(width).max(1);
        let s = self.dpi as f32 / 96.0 * SAMPLES as f32;
        let sub = |v: f32| ((v * s).round() as i32).clamp(-PLOT_REACH, PLOT_REACH);
        let pts: Vec<(i32, i32)> = points
            .iter()
            .filter(|p| p.0.is_finite() && p.1.is_finite())
            .map(|p| (sub(p.0), sub(p.1)))
            .collect();
        if pts.len() < 2 {
            return;
        }
        // The box around the line in device pixels, with room for the pen.
        let pad = pen + 1;
        let span = |of: fn(&(i32, i32)) -> i32| {
            let low = pts.iter().map(of).min().unwrap_or(0);
            let high = pts.iter().map(of).max().unwrap_or(0);
            (
                low.div_euclid(SAMPLES) - pad,
                high.div_euclid(SAMPLES) + 1 + pad,
            )
        };
        let ((left, right), (top, bottom)) = (span(|p| p.0), span(|p| p.1));
        if !self.reaches(rect(left, top, right, bottom)) {
            return;
        }
        // Unsmoothed, where smoothing failed: inside `within` only, so
        // a tile's stretches stay off the tiles beside it.
        let plain = |figures: &[Vec<POINT>], origin: (i32, i32), within: Option<Rect>| {
            if let Some(tile) = within {
                self.check(sysgdi::intersect_clip_rect(&self.dc, tile.into()) != 0);
            }
            let px = |v: i32, o: i32| o + (v + SAMPLES / 2).div_euclid(SAMPLES);
            let figures: Vec<Vec<POINT>> = figures
                .iter()
                .map(|f| {
                    f.iter()
                        .map(|p| POINT {
                            x: px(p.x, origin.0),
                            y: px(p.y, origin.1),
                        })
                        .collect()
                })
                .collect();
            self.check(strokes(&self.dc, &figures, (0, 0), color, pen));
            if within.is_some() {
                // The limit as it was.
                self.clip(self.clip_rect());
            }
        };
        let tiles = ((right - left) / PIECE + 1) * ((bottom - top) / PIECE + 1);
        if tiles > PLOT_TILES {
            let all = pts.iter().map(|p| POINT { x: p.0, y: p.1 }).collect();
            plain(&[all], (0, 0), None);
            return;
        }
        // An odd pen goes half a pixel in, as in `path_with`.
        let centre = if pen % 2 == 1 { SAMPLES / 2 } else { 0 };
        let reach = pad * SAMPLES;
        for ty in (top..bottom).step_by(PIECE as usize) {
            for tx in (left..right).step_by(PIECE as usize) {
                let (w, h) = ((right - tx).min(PIECE), (bottom - ty).min(PIECE));
                if !self.reaches(rect(tx, ty, tx + w, ty + h)) {
                    continue;
                }
                // The stretches that reach the tile, from its corner:
                // those that follow one another are one line.
                let (ox, oy) = (tx * SAMPLES, ty * SAMPLES);
                let (far_x, far_y) = (w * SAMPLES + reach, h * SAMPLES + reach);
                let mut figures: Vec<Vec<POINT>> = Vec::new();
                let mut open = false;
                for pair in pts.windows(2) {
                    let (a, b) = (
                        POINT {
                            x: pair[0].0 - ox,
                            y: pair[0].1 - oy,
                        },
                        POINT {
                            x: pair[1].0 - ox,
                            y: pair[1].1 - oy,
                        },
                    );
                    let touches = a.x.min(b.x) <= far_x
                        && a.x.max(b.x) >= -reach
                        && a.y.min(b.y) <= far_y
                        && a.y.max(b.y) >= -reach;
                    match figures.last_mut() {
                        Some(line) if touches && open => line.push(b),
                        _ if touches => figures.push(vec![a, b]),
                        _ => {}
                    }
                    open = touches;
                }
                if figures.is_empty() {
                    continue;
                }
                let mut points = Vec::new();
                for line in &figures {
                    for (i, p) in line.iter().enumerate() {
                        match (i, points.is_empty()) {
                            (0, true) => {}
                            (0, false) => points.push(MOVE),
                            _ => points.push(LINE),
                        }
                        points.extend([p.x, p.y]);
                    }
                }
                let key = Shape::Path {
                    w,
                    h,
                    pen,
                    fine: true,
                    fill: None,
                    stroke: Some(color),
                    points,
                };
                let drawn = self.smoothed(key, (tx, ty), (w, h), None, Some(color), |canvas| {
                    strokes(
                        canvas,
                        &figures,
                        (centre, centre),
                        rgb(0, 255, 0),
                        pen * SAMPLES,
                    )
                });
                if !drawn {
                    plain(&figures, (tx, ty), Some(rect(tx, ty, tx + w, ty + h)));
                }
            }
        }
    }

    /// Blends what `draw` paints [`SAMPLES`] times larger on a scratch
    /// bitmap, scaled down, at `at`: what it fills in red in `fill`, what
    /// it strokes in green in `stroke`. Kept as the shape `key`. False
    /// when it could not be made or blended.
    fn smoothed(
        &self,
        key: Shape,
        at: (i32, i32),
        (w, h): (i32, i32),
        fill: Option<Color>,
        stroke: Option<Color>,
        draw: impl FnOnce(&sysgdi::DibCanvas<'_>) -> bool,
    ) -> bool {
        self.tile(key, at, (w, h), |out| {
            self.with_scratch(w * SAMPLES, h * SAMPLES, |sc| {
                let n = SAMPLES as usize;
                let (stride, w, h) = (sc.w as usize, w as usize, h as usize);
                for row in sc.pixels().chunks_mut(stride).take(h * n) {
                    row[..w * n].fill(0);
                }
                // A path GDI did not draw is no shape to keep.
                let canvas = sc.dib.canvas();
                let traced = draw(&canvas);
                sc.dib.flush();
                // Scaled down.
                let pixels = sc.pixels();
                let full = (255 * n * n) as f32;
                for j in 0..h {
                    for i in 0..w {
                        let (mut red, mut green) = (0u32, 0u32);
                        for row in 0..n {
                            let from = (j * n + row) * stride + i * n;
                            for p in &pixels[from..from + n] {
                                red += p >> 16 & 0xff;
                                green += p >> 8 & 0xff;
                            }
                        }
                        out[j * w + i] = premultiplied(&[
                            (fill.unwrap_or_default(), red as f32 / full),
                            (stroke.unwrap_or_default(), green as f32 / full),
                        ]);
                    }
                }
                traced
            })
            .unwrap_or(false)
        })
    }

    /// [`Self::path`] with a pen `pen` device pixels wide.
    fn path_with(
        &self,
        start: (f32, f32),
        segs: &[Seg],
        fill: Option<Color>,
        stroke: Option<Color>,
        pen: i32,
    ) {
        // The box around every point, control points included (a Bézier
        // stays inside theirs), with room for the pen.
        let s = self.dpi as f32 / 96.0;
        let (mut x0, mut y0, mut x1, mut y1) = (start.0, start.1, start.0, start.1);
        let mut add = |x: f32, y: f32| {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        };
        for seg in segs {
            match *seg {
                Seg::Line(x, y) => add(x, y),
                Seg::Curve(c) => c.chunks(2).for_each(|p| add(p[0], p[1])),
            }
        }
        let pad = pen + 1;
        let (left, top) = ((x0 * s).floor() as i32 - pad, (y0 * s).floor() as i32 - pad);
        let (w, h) = (
            (x1 * s).ceil() as i32 + pad - left,
            (y1 * s).ceil() as i32 + pad - top,
        );
        // All of it is inside its box, smoothed or not.
        if !self.reaches(rect(left, top, left + w, top + h)) {
            return;
        }
        let smooth = w <= SMOOTH_PATH_LIMIT && h <= SMOOTH_PATH_LIMIT;
        // Where a point sits in the box, in device pixels: on a whole
        // one, as GDI would place it, so straight edges stay sharp.
        let at = |v: f32, origin: i32| (v * s).round() as i32 - origin;
        let key = || {
            let mut points = vec![at(start.0, left), at(start.1, top)];
            for seg in segs {
                match *seg {
                    Seg::Line(x, y) => points.extend([LINE, at(x, left), at(y, top)]),
                    Seg::Curve(c) => {
                        points.push(CURVE);
                        points.extend(c.chunks(2).flat_map(|p| [at(p[0], left), at(p[1], top)]));
                    }
                }
            }
            Shape::Path {
                w,
                h,
                pen,
                fine: false,
                fill,
                stroke,
                points,
            }
        };
        let drawn = smooth
            && self.smoothed(key(), (left, top), (w, h), fill, stroke, |canvas| {
                // SAMPLES times larger, the fill in the red channel and
                // the stroke in the green one. A pen an odd number of
                // pixels wide goes half a pixel in, to cover whole
                // pixels like GDI's own line.
                let centre = if pen % 2 == 1 { SAMPLES / 2 } else { 0 };
                let to = |x: f32, y: f32| POINT {
                    x: at(x, left) * SAMPLES + centre,
                    y: at(y, top) * SAMPLES + centre,
                };
                trace(
                    canvas,
                    to,
                    start,
                    segs,
                    fill.map(|_| rgb(255, 0, 0)),
                    stroke.map(|_| rgb(0, 255, 0)),
                    pen * SAMPLES,
                )
            });
        if !drawn {
            let traced = trace(
                &self.dc,
                |x, y| self.pt(x, y),
                start,
                segs,
                fill,
                stroke,
                pen,
            );
            self.check(traced);
        }
    }

    /// A clickable rounded box with centred text.
    pub fn button(&self, label: &str, r: Rect, c: &Colors, selected: bool, hover: bool) {
        let (fill, border, color) = if selected {
            (c.accent, c.accent, text_on(c.accent))
        } else if hover {
            (c.hover, c.border, c.text)
        } else {
            (c.control, c.border, c.text)
        };
        self.round(r, fill, border);
        self.text(
            label,
            r,
            13,
            if selected { 600 } else { 400 },
            color,
            text::CENTER | text::VCENTER | text::SINGLE_LINE,
        );
    }
}

/// Fills and/or strokes a path on `dc` with GDI, its points placed by
/// `to`. False when GDI gave no brush or pen for it or did not draw it.
fn trace(
    dc: &impl sysgdi::Surface,
    to: impl Fn(f32, f32) -> POINT,
    start: (f32, f32),
    segs: &[Seg],
    fill: Option<Color>,
    stroke: Option<Color>,
    pen_width: i32,
) -> bool {
    let brush = match fill {
        Some(c) => sysgdi::brush(c.0),
        None => sysgdi::stock_object(NULL_BRUSH),
    };
    let pen = match stroke {
        Some(c) => sysgdi::pen(pen_width, c.0),
        None => sysgdi::stock_object(NULL_PEN),
    };
    let mut done = !brush.is_null() && !pen.is_null();
    let brush = sysgdi::Selected::new(dc, brush);
    let pen = sysgdi::Selected::new(dc, pen);
    // Drawn with the brush or pen before it, when not selected.
    done &= brush.ok() && pen.ok();
    done &= sysgdi::begin_path(dc);
    let p = to(start.0, start.1);
    done &= sysgdi::move_to(dc, p.x, p.y);
    for s in segs {
        match *s {
            Seg::Line(x, y) => {
                let p = to(x, y);
                done &= sysgdi::line_to(dc, p.x, p.y);
            }
            Seg::Curve(c) => {
                let pts = [to(c[0], c[1]), to(c[2], c[3]), to(c[4], c[5])];
                done &= sysgdi::poly_bezier_to(dc, &pts);
            }
        }
    }
    done &= sysgdi::end_path(dc);
    let drawn = sysgdi::draw_path(dc, fill.is_some(), stroke.is_some());
    done && drawn
}

/// Strokes the lines `figures` on `dc` with GDI, each point moved by
/// `by`. False when GDI gave no pen for them or did not draw them.
fn strokes(
    dc: &impl sysgdi::Surface,
    figures: &[Vec<POINT>],
    by: (i32, i32),
    color: Color,
    pen_width: i32,
) -> bool {
    let pen = sysgdi::pen(pen_width, color.0);
    let mut done = !pen.is_null();
    let pen = sysgdi::Selected::new(dc, pen);
    done &= pen.ok();
    done &= sysgdi::begin_path(dc);
    for line in figures {
        for (i, p) in line.iter().enumerate() {
            let (x, y) = (p.x + by.0, p.y + by.1);
            done &= if i == 0 {
                sysgdi::move_to(dc, x, y)
            } else {
                sysgdi::line_to(dc, x, y)
            };
        }
    }
    done &= sysgdi::end_path(dc);
    let drawn = sysgdi::draw_path(dc, false, true);
    done && drawn
}

/// A window's back buffer and the painter on it, kept from one paint to
/// the next while the window is open: the window as it was last drawn,
/// and what its painter keeps. A window that is destroyed drops it, and
/// all of it is freed.
pub struct Buffer {
    painter: Painter,
    bitmap: sysgdi::Bitmap,
    /// The bitmap the device context came with.
    old: sysgdi::Object,
    /// Holds the whole window as it was last drawn: only then can a part
    /// of it be painted alone.
    whole: bool,
}

impl Buffer {
    /// A buffer of `size` pixels for a screen of `dpi`, in the format of
    /// `like`; `None` when GDI has none to give.
    fn new(like: sysgdi::Dc, size: (i32, i32), dpi: u32) -> Option<Buffer> {
        let dc = sysgdi::Dc::compatible(Some(like));
        if dc.is_null() {
            return None;
        }
        let bitmap = sysgdi::Bitmap::compatible(like, size.0, size.1);
        if bitmap.is_null() {
            dc.delete();
            return None;
        }
        let old = sysgdi::select_bitmap(dc, &bitmap);
        if old.is_null() {
            // Not selected: nothing drawn would reach the bitmap.
            drop(bitmap);
            dc.delete();
            return None;
        }
        let mut painter = Painter::new(dc, dpi);
        painter.size = size;
        Some(Buffer {
            painter,
            bitmap,
            old,
            whole: false,
        })
    }

    /// Another bitmap, for a window that changed its size; the painter
    /// and what it keeps stay. False when GDI has none to give.
    fn resize(&mut self, like: sysgdi::Dc, size: (i32, i32)) -> bool {
        let bitmap = sysgdi::Bitmap::compatible(like, size.0, size.1);
        if bitmap.is_null() {
            return false;
        }
        if sysgdi::select_bitmap(self.painter.dc, &bitmap).is_null() {
            // The old bitmap is still the selected one, and of the wrong
            // size: no buffer, as when GDI had no bitmap to give.
            drop(bitmap);
            return false;
        }
        self.bitmap.delete_now();
        self.bitmap = bitmap;
        self.painter.size = size;
        self.whole = false;
        true
    }

    /// Whether it holds a window of `size` pixels on a screen of `dpi`
    /// as it was last drawn.
    fn holds(&self, size: (i32, i32), dpi: u32) -> bool {
        self.whole && self.painter.size == size && self.painter.dpi == dpi
    }

    /// The window was not drawn when it should have been: what the
    /// buffer holds is no longer the window, and the next paint draws
    /// all of it.
    pub fn forget(&mut self) {
        self.whole = false;
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        sysgdi::restore_object(self.painter.dc, self.old);
        self.bitmap.delete_now();
        self.painter.dc.delete();
    }
}

/// Paints the client area through the window's back buffer `back`, so
/// nothing flickers: draws the part of it that was invalidated and copies
/// that to the screen. `draw` gets a painter in 96-DPI units and the
/// client size in those units; it draws the whole window, and what falls
/// outside the part is skipped or cut away. The buffer is made here when
/// there is none, and again for another DPI. True when the whole window
/// was drawn.
pub fn paint_buffered(
    hwnd: impl Into<rzsys::ui::window::Hwnd>,
    back: &mut Option<Buffer>,
    draw: impl FnOnce(&Painter, i32, i32),
) -> bool {
    let hwnd = hwnd.into();
    let client = sysgdi::client_rect(hwnd);
    let size = (client.right.max(1), client.bottom.max(1));
    let dpi = window_dpi(hwnd);
    // Without the window as it was last drawn there is no painting a
    // part of it: all of it then, on the screen too.
    if !back.as_ref().is_some_and(|b| b.holds(size, dpi)) {
        sysgdi::invalidate(hwnd);
    }
    let paint = sysgdi::PaintSession::begin(hwnd);
    let whole = paint_through(paint.dc(), back, size, dpi, paint.part().into(), draw);
    drop(paint);
    whole
}

/// [`paint_buffered`] between its `BeginPaint` and `EndPaint`: a surface
/// of `size` pixels for a screen of `dpi`, of which `part` is drawn on
/// `back` and copied to `hdc`. All of it when the buffer does not hold
/// the rest (it is new, or of another size), and when `part` is empty or
/// everything. True when all of it was drawn.
pub fn paint_through(
    hdc: sysgdi::Dc,
    back: &mut Option<Buffer>,
    size: (i32, i32),
    dpi: u32,
    part: Rect,
    draw: impl FnOnce(&Painter, i32, i32),
) -> bool {
    // Fonts, shapes and widths are made for one DPI.
    if back.as_ref().is_some_and(|b| b.painter.dpi != dpi) {
        *back = None;
    }
    let fits = match back {
        Some(b) if b.painter.size == size => true,
        Some(b) => b.resize(hdc, size),
        None => {
            *back = Buffer::new(hdc, size, dpi);
            back.is_some()
        }
    };
    let Some(b) = back.as_mut().filter(|_| fits) else {
        // No bitmap to draw on: nothing is drawn, as nothing could be
        // shown; tried again at the next paint.
        *back = None;
        return true;
    };
    let (w, h) = size;
    let all = rect(0, 0, w, h);
    let part = overlap(&part, &all).filter(|p| b.whole && *p != all);
    b.painter.prepare();
    let p = &b.painter;
    p.part.set(part);
    p.clip(None);
    draw(p, w * 96 / dpi as i32 + 1, h * 96 / dpi as i32 + 1);
    p.part.set(None);
    p.clip(None);
    let r = part.unwrap_or(all);
    let shown = sysgdi::bit_blt(&hdc, p.dc, r.into());
    p.rest(part.is_none());
    // Something of it GDI did not give or did not draw, or it did not
    // reach the screen: not the window as it should be, so the next paint
    // draws all of it again.
    b.whole = !p.flawed.replace(false) && shown;
    part.is_none()
}
