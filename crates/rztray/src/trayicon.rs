//! The tray icon's picture: the charge of one device in digits of our own,
//! and under them a bar per device with a battery. Drawn pixel by pixel, so
//! it is as sharp at every size and needs no font. Portable: `tray.rs` turns
//! the pixels into an icon. Also what the shell was last given
//! ([`Shown`]), so the icon is drawn and the shell told only when that
//! changes.

use rzproto::Battery;

use crate::devices::IconLevels;
use crate::gfx::{rgb, Color};

/// The most bars that fit under the digits.
pub const MAX_BARS: usize = 3;

/// The digits, 3 by 5 cells: a row is three bits, the left cell the highest.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// No reading: a device that is asleep, or none at all.
const DASH: Glyph = Glyph {
    width: 3,
    rows: [0, 0, 7, 0, 0],
};

/// The 1 of "100", one cell wide: three whole digits do not fit 16 pixels.
const NARROW_ONE: Glyph = Glyph {
    width: 1,
    rows: [1; 5],
};

#[derive(Clone, Copy)]
struct Glyph {
    /// In cells.
    width: i32,
    /// The lowest `width` bits of each row, the left cell the highest.
    rows: [u8; 5],
}

fn digit(d: u8) -> Glyph {
    Glyph {
        width: 3,
        rows: DIGITS[usize::from(d % 10)],
    }
}

fn glyphs(shown: Option<Battery>) -> Vec<Glyph> {
    match shown.map(|b| b.percent.min(100)) {
        None => vec![DASH],
        Some(100) => vec![NARROW_ONE, digit(0), digit(0)],
        Some(p) if p >= 10 => vec![digit(p / 10), digit(p)],
        Some(p) => vec![digit(p)],
    }
}

/// A charge's colour on a dark or light taskbar: charging, half or more, a
/// fifth or more, less; grey without a reading.
fn tone(battery: Option<Battery>, dark: bool) -> Color {
    let pick = |on_dark: Color, on_light: Color| if dark { on_dark } else { on_light };
    match battery {
        None => pick(rgb(0x9a, 0x9a, 0x9a), rgb(0x6b, 0x6b, 0x6b)),
        Some(b) if b.charging => pick(rgb(0x4c, 0xc2, 0xff), rgb(0x00, 0x67, 0xc0)),
        Some(b) if b.percent >= 50 => pick(rgb(0x6c, 0xcb, 0x5f), rgb(0x0f, 0x7b, 0x0f)),
        Some(b) if b.percent >= 20 => pick(rgb(0xfc, 0xb9, 0x00), rgb(0x9d, 0x5d, 0x00)),
        Some(_) => pick(rgb(0xff, 0x6b, 0x6b), rgb(0xc4, 0x2b, 0x1c)),
    }
}

/// The icon, `size` pixels a side, top row first: straight (not premultiplied)
/// alpha-red-green-blue, clear where nothing is drawn.
///
/// `shown` is the charge in digits (a dash for `None`); `bars` are the
/// devices' charges, the first `MAX_BARS` of them, an empty track for a
/// device without a reading. `dark` is the taskbar's mode: the digits are
/// white on a dark one.
pub fn draw(size: i32, shown: Option<Battery>, bars: &[Option<Battery>], dark: bool) -> Vec<u32> {
    let size = size.max(1);
    let mut pixels = vec![0u32; (size * size) as usize];
    let mut fill = |x: i32, y: i32, w: i32, h: i32, pixel: u32| {
        for row in y.max(0)..(y + h).min(size) {
            for col in x.max(0)..(x + w).min(size) {
                pixels[(row * size + col) as usize] = pixel;
            }
        }
    };
    // A cell of a digit, in pixels: 2 on a 16-pixel icon.
    let cell = (size / 8).max(1);
    let half = (cell / 2).max(1);
    // Always a track, also with no device at all.
    let bars = match bars.len() {
        0 => &[None][..],
        n => &bars[..n.min(MAX_BARS)],
    };
    let count = bars.len() as i32;
    // Three bars are thinner, to fit under the digits.
    let thick = if count >= 3 { half } else { cell };
    let height = 5 * cell + count * (half + thick);
    let top = ((size - height) / 2).max(0);

    let ink = if dark {
        rgb(0xff, 0xff, 0xff)
    } else {
        rgb(0x1a, 0x1a, 0x1a)
    };
    // Alpha-red-green-blue; an icon's colours are not multiplied by alpha.
    let pixel = |c: Color, alpha: u32| {
        alpha << 24 | u32::from(c.r()) << 16 | u32::from(c.g()) << 8 | u32::from(c.b())
    };
    let solid = |c: Color| pixel(c, 0xff);
    let text = solid(if shown.is_some() {
        ink
    } else {
        tone(None, dark)
    });
    let glyphs = glyphs(shown);
    // Three digits stand closer together.
    let gap = if glyphs.len() >= 3 { half } else { cell };
    let width: i32 =
        glyphs.iter().map(|g| g.width * cell).sum::<i32>() + gap * (glyphs.len() as i32 - 1);
    let mut x = (size - width) / 2;
    for g in &glyphs {
        for (row, bits) in g.rows.iter().enumerate() {
            for col in 0..g.width {
                if bits >> (g.width - 1 - col) & 1 == 1 {
                    fill(x + col * cell, top + row as i32 * cell, cell, cell, text);
                }
            }
        }
        x += g.width * cell + gap;
    }

    // The ink at 28 %.
    let track = pixel(ink, 0x47);
    for (i, bar) in bars.iter().enumerate() {
        let y = top + 5 * cell + half + i as i32 * (thick + half);
        fill(0, y, size, thick, track);
        if let Some(b) = bar {
            let percent = i32::from(b.percent.min(100));
            // Never nothing: an empty battery still shows its colour.
            let lit = ((size * percent + 50) / 100).clamp(cell.min(size), size);
            fill(0, y, lit, thick, solid(tone(*bar, dark)));
        }
    }
    pixels
}

/// What the shell shows of the tray icon: everything its picture and its
/// tooltip are made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub levels: IconLevels,
    /// The taskbar's mode it was drawn for.
    pub dark: bool,
    /// In pixels.
    pub size: i32,
    pub tip: String,
}

/// Whether the shell is given `next`: when the icon is added (at startup,
/// after Explorer restarted), and when it is not what the shell has
/// (`last`; `None` when that is not known). A device read mostly changes
/// nothing of it: the level moves about once an hour.
pub fn redraws(last: Option<&Shown>, next: &Shown, adding: bool) -> bool {
    adding || last != Some(next)
}

/// What the shell was last given, across updates of the icon that can run
/// inside each other: the shell is asked across processes, and a message
/// sent to the tray window meanwhile may update the icon too.
#[derive(Debug, Default)]
pub struct Told {
    /// `None` when it is not known: not given yet, the last update
    /// failed, one is on its way, or two crossed.
    shown: Option<Shown>,
    /// How many updates began.
    updates: u32,
}

impl Told {
    /// What the shell has, when that is known.
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// An update to `next` begins, unless the shell has it already
    /// ([`redraws`]): its number, for [`Told::end`]. Until it ends, what
    /// the shell has is not known.
    pub fn begin(&mut self, next: &Shown, adding: bool) -> Option<u32> {
        if !redraws(self.shown.as_ref(), next, adding) {
            return None;
        }
        self.shown = None;
        self.updates = self.updates.wrapping_add(1);
        Some(self.updates)
    }

    /// The update `update` to `next` ended; `taken` says whether the
    /// shell took it (and the icon was made). True when another update
    /// began meanwhile, whatever became of it: which of the two the shell
    /// shows is not known then, so one more has to follow.
    pub fn end(&mut self, update: u32, next: Shown, taken: bool) -> bool {
        let crossed = self.updates != update;
        self.shown = (taken && !crossed).then_some(next);
        crossed
    }
}

/// Whether a `WM_SETTINGCHANGE` that names `area` can be the taskbar
/// going from dark to light or back: Windows names the colour set then.
/// One that names nothing is not told apart, so it can.
pub fn names_theme(area: Option<&str>) -> bool {
    area.is_none_or(|a| a.eq_ignore_ascii_case("ImmersiveColorSet"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(percent: u8) -> Option<Battery> {
        Some(Battery {
            percent,
            charging: false,
        })
    }

    /// The pixels of row `y` that are `pixel`.
    fn count(pixels: &[u32], size: i32, y: i32, pixel: u32) -> usize {
        pixels[(y * size) as usize..][..size as usize]
            .iter()
            .filter(|p| **p == pixel)
            .count()
    }

    /// The first and last column drawn on in the rows of the digits.
    fn digits_span(pixels: &[u32], size: i32, rows: std::ops::Range<i32>) -> (i32, i32) {
        let cols =
            || (0..size).filter(|x| rows.clone().any(|y| pixels[(y * size + x) as usize] != 0));
        (cols().min().unwrap(), cols().max().unwrap())
    }

    const WHITE: u32 = 0xffff_ffff;
    const GREEN: u32 = 0xff6c_cb5f;
    const AMBER: u32 = 0xfffc_b900;
    const RED: u32 = 0xffff_6b6b;
    const BLUE: u32 = 0xff4c_c2ff;

    #[test]
    fn one_device_on_a_16_pixel_icon() {
        // 10 rows of digits, a gap, a 2-pixel bar: rows 1 to 13.
        let p = draw(16, battery(87), &[battery(87)], true);
        assert!(p[..16].iter().all(|p| *p == 0));
        assert!(p[14 * 16..].iter().all(|p| *p == 0));
        // "87": two digits of 6 pixels and a gap of 2, centred.
        assert_eq!(digits_span(&p, 16, 1..11), (1, 14));
        // The top row of an 8 and a 7 is all ink.
        assert_eq!(count(&p, 16, 1, WHITE), 12);
        assert_eq!(count(&p, 16, 11, 0), 16);
        // 87 % of 16 pixels, the rest of the track.
        for y in [12, 13] {
            assert_eq!(count(&p, 16, y, GREEN), 14);
            assert_eq!(count(&p, 16, y, 0), 0);
        }
    }

    #[test]
    fn a_bar_for_each_device() {
        let charging = Some(Battery {
            percent: 50,
            charging: true,
        });
        // Two bars fill the icon: digits in rows 0 to 9, bars in 11-12 and 14-15.
        let p = draw(16, battery(42), &[battery(42), battery(10)], true);
        assert_eq!(count(&p, 16, 11, AMBER), 7);
        assert_eq!(count(&p, 16, 12, AMBER), 7);
        assert_eq!(count(&p, 16, 13, 0), 16);
        assert_eq!(count(&p, 16, 14, RED), 2);
        assert_eq!(count(&p, 16, 15, RED), 2);
        // Three are one pixel each; a device without a reading has its track.
        let p = draw(16, battery(42), &[battery(42), None, charging], true);
        assert_eq!(count(&p, 16, 11, AMBER), 7);
        assert_eq!(count(&p, 16, 12, 0), 16);
        assert_eq!(count(&p, 16, 13, 0), 0);
        assert_eq!(count(&p, 16, 13, 0x47ff_ffff), 16);
        assert_eq!(count(&p, 16, 15, BLUE), 8);
        // More than three: the first three.
        let four = [battery(42), None, charging, battery(99)];
        assert_eq!(draw(16, battery(42), &four, true), p);
    }

    #[test]
    fn a_hundred_fits_and_nothing_is_a_dash() {
        for size in [16, 20, 24, 32, 40, 48, 64] {
            let cell = size / 8;
            for bars in 1..=MAX_BARS {
                let p = draw(size, battery(100), &vec![battery(100); bars], true);
                // Digits and bars: nothing cut off at the bottom.
                let (left, right) = digits_span(&p, size, 0..5 * cell);
                assert!(left >= 0 && right < size, "{size} {bars}");
                // 1 + 3 + 3 cells and two half gaps.
                let gap = (cell / 2).max(1);
                assert_eq!(right - left + 1, 7 * cell + 2 * gap, "{size} {bars}");
                // Every row of the digits and the bars is there.
                let thick = if bars >= 3 { gap } else { cell };
                let drawn = (0..size)
                    .filter(|&y| count(&p, size, y, 0) < size as usize)
                    .count();
                assert_eq!(
                    drawn as i32,
                    5 * cell + bars as i32 * thick,
                    "{size} {bars}"
                );
            }
        }
        // No device: a grey dash over an empty track.
        let p = draw(16, None, &[], true);
        let grey = 0xff9a_9a9a;
        assert_eq!(count(&p, 16, 5, grey) + count(&p, 16, 6, grey), 12);
        assert_eq!(p.iter().filter(|p| **p == grey).count(), 12);
        assert_eq!(count(&p, 16, 12, p[12 * 16]), 16);
        assert_ne!(p[12 * 16], 0);
    }

    #[test]
    fn the_shell_is_told_only_what_it_does_not_show() {
        let shown = |percent: u8, tip: &str| Shown {
            levels: IconLevels {
                shown: battery(percent),
                bars: vec![battery(percent)],
            },
            dark: true,
            size: 16,
            tip: tip.to_string(),
        };
        let last = shown(57, "Viper V4 Pro 57%");
        // The read of most minutes: the same level, nothing to do.
        assert!(!redraws(Some(&last), &last.clone(), false));
        // Explorer restarted, or rztray just started: the icon is added
        // whatever it shows.
        assert!(redraws(Some(&last), &last.clone(), true));
        assert!(redraws(None, &last, true));
        // Not known what the shell has (the last time failed): told.
        assert!(redraws(None, &last, false));
        // Each thing it is made from counts: the level, a bar more, the
        // taskbar's mode, the size, the tooltip (another language).
        let level = shown(56, "Viper V4 Pro 56%");
        let mut bar = last.clone();
        bar.levels.bars.push(None);
        let mut light = last.clone();
        light.dark = false;
        let mut bigger = last.clone();
        bigger.size = 20;
        let tip = shown(57, "Viper V4 Pro 57% (charging)");
        for next in [level, bar, light, bigger, tip] {
            assert!(redraws(Some(&last), &next, false), "{next:?}");
        }
    }

    #[test]
    fn updates_that_cross_are_followed_by_one_more() {
        let shown = |dark: bool| Shown {
            levels: IconLevels {
                shown: battery(57),
                bars: vec![battery(57)],
            },
            dark,
            size: 16,
            tip: "Viper V4 Pro 57%".to_string(),
        };
        let (dark, light) = (shown(true), shown(false));

        // One update that the shell takes: known, and not given again.
        let mut told = Told::default();
        let first = told.begin(&dark, true).unwrap();
        assert_eq!(told.shown(), None, "not known while it is on its way");
        assert!(!told.end(first, dark.clone(), true));
        assert_eq!(told.shown(), Some(&dark));
        assert_eq!(told.begin(&dark, false), None);
        // One the shell refused (or whose icon could not be made): not
        // known, so the next look gives it again.
        let again = told.begin(&light, false).unwrap();
        assert!(!told.end(again, light.clone(), false));
        assert_eq!(told.shown(), None);
        assert!(told.begin(&light, false).is_some());

        // While the shell is asked for the dark icon, the theme changes
        // and an update to the light one runs inside it. Whatever became
        // of that one (taken, refused, its icon not made), the outer one
        // does not know which icon the shell shows: one more follows.
        for inner_taken in [true, false] {
            let mut told = Told::default();
            let outer = told.begin(&dark, false).unwrap();
            let inner = told.begin(&light, false).unwrap();
            assert!(!told.end(inner, light.clone(), inner_taken));
            assert!(told.end(outer, dark.clone(), true), "crossed");
            assert_eq!(told.shown(), None);
            // The one that follows gives the icon again and settles it.
            let last = told.begin(&light, false).unwrap();
            assert!(!told.end(last, light.clone(), true));
            assert_eq!(told.shown(), Some(&light));
        }
        // The outer one refused, the inner one taken: the same.
        let mut told = Told::default();
        let outer = told.begin(&dark, false).unwrap();
        let inner = told.begin(&light, false).unwrap();
        assert!(!told.end(inner, light.clone(), true));
        assert!(told.end(outer, dark, false));
        assert_eq!(told.shown(), None);
    }

    #[test]
    fn only_the_colour_set_names_the_theme() {
        assert!(names_theme(Some("ImmersiveColorSet")));
        assert!(names_theme(Some("immersivecolorset")));
        // What other programs and Windows broadcast all day.
        for area in ["Environment", "Policy", "intl", "WindowMetrics", ""] {
            assert!(!names_theme(Some(area)), "{area}");
        }
        // Nothing named: it may be the theme.
        assert!(names_theme(None));
    }

    #[test]
    fn dark_ink_on_a_light_taskbar() {
        let p = draw(16, battery(87), &[battery(87)], false);
        assert_eq!(count(&p, 16, 1, 0xff1a_1a1a), 12);
        assert_eq!(count(&p, 16, 12, 0xff0f_7b0f), 14);
        // An empty battery still shows a pixel of its colour.
        let p = draw(16, battery(0), &[battery(0)], false);
        assert_eq!(count(&p, 16, 12, 0xffc4_2b1c), 2);
    }
}
