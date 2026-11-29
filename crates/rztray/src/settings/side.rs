//! The sidebar: a card per connected device (its battery, name, link and a
//! line about it),
//! and under them the selected device's pages, then under a line the
//! app's settings, which are no device's. Past three devices the other
//! cards shrink to one line.
//!
//! When the cards, the pages and the version line do not all fit the
//! window's height, the pages are pinned above the version line and the
//! cards scroll in the strip left above them ([`layout`]): the wheel over
//! the sidebar moves them, and selecting a device brings its card into
//! view ([`reveal_selected`]). The cards are cut off at the strip's
//! edges, and so are their click targets.

use rzproto::catalog::Category;
use rzproto::{Battery, DpiStages};

use super::pages::Page;
use super::sections::lighting::effect_name;
use super::widgets::{Ui, CENTER};
use super::{bottom, Hit, Pane, State, SIDE};
use crate::devices;
use crate::gfx::{colors, rect, Rect};
use crate::i18n;
use crate::model::lighting::quick_named;

/// Devices shown as full cards; with more, all but the selected one are
/// compact.
const FULL_CARDS: usize = 3;
const CARD: i32 = 80;
const COMPACT: i32 = 48;
/// The first card's top, and the room kept above a card scrolled to.
const CARDS_TOP: i32 = 12;
/// A page's row in the list, its 4 px gap included.
const PAGE_ROW: i32 = 40;
/// The room of the line between the device's pages and the app's.
const APP_GAP: i32 = 8;
/// The version line's room at the bottom: the pages end above it.
const FOOTER: i32 = 44;
/// The band at an end of the cards' strip that says how many more cards
/// there are that way.
const MORE: i32 = 20;

/// Where the sidebar's parts go in a window `height` tall.
pub struct SideLayout {
    /// The strip the device cards show in; they are cut off outside it.
    pub cards: Rect,
    /// How far the cards scroll up; 0 when they all fit.
    pub max_scroll: i32,
    /// The top of the selected device's pages.
    pub pages_top: i32,
    /// Whether the version line fits under the pages. It does at any
    /// height the window lets the user pick; a tiling window manager may
    /// force a smaller one, and then the pages win.
    pub footer: bool,
}

/// Whether the strip has room for the bands that count the cards cut off
/// at its ends besides a whole card: in a shorter one the card wins.
fn has_bands(l: &SideLayout) -> bool {
    l.max_scroll > 0 && l.cards.bottom - l.cards.top >= CARDS_TOP + CARD + 8 + 2 * MORE
}

/// A device's card height: full, or one line past [`FULL_CARDS`] devices
/// when it is not the selected one.
pub(super) fn card_height(s: &State, p: &Pane) -> i32 {
    let can_summarize = p.dev.info.is_some_and(|info| {
        info.caps.iter().any(|cap| {
            crate::model::dpi::DpiLimits::of(cap).is_some()
                || matches!(cap, rzproto::catalog::Cap::Polling { rates, .. } if !rates.is_empty())
        }) || crate::model::lighting::has_regions(info.caps)
    });
    let name_only = connection_status(&p.dev).is_empty() && !can_summarize;
    if name_only || (s.panes.len() > FULL_CARDS && s.selected != Some(p.key)) {
        COMPACT
    } else {
        CARD
    }
}

/// Lays out the sidebar. While everything fits, the pages follow the
/// cards. Otherwise they sit right above the version line and the cards
/// scroll in what is left above them, never less than one full card.
pub fn layout(s: &State, height: i32) -> SideLayout {
    // Where the cards end, the 8 px under the last one included.
    let cards_end = CARDS_TOP + s.panes.iter().map(|p| card_height(s, p) + 8).sum::<i32>();
    let pages = pages_height(&nav(s));
    let room_end = height - FOOTER;
    // 16 px under the last card, as before: with the two verified devices'
    // cards (tops 12 and 100) the pages start at 196.
    let natural = cards_end + 8;
    if natural + pages <= room_end {
        return SideLayout {
            cards: rect(0, 0, SIDE, cards_end),
            max_scroll: 0,
            pages_top: natural,
            footer: true,
        };
    }
    let pages_top = (room_end - pages).max(CARDS_TOP + CARD + 16);
    let strip_bottom = pages_top - 8;
    SideLayout {
        cards: rect(0, 0, SIDE, strip_bottom),
        max_scroll: (cards_end - strip_bottom).max(0),
        pages_top,
        footer: pages_top + pages <= room_end,
    }
}

/// The cards' scroll that shows the selected device's card whole, as
/// near to the current one as it can be.
pub fn reveal_selected(s: &State, height: i32) -> i32 {
    let l = layout(s, height);
    let scroll = s.side_scroll.clamp(0, l.max_scroll);
    let mut top = CARDS_TOP;
    for (i, p) in s.panes.iter().enumerate() {
        let h = card_height(s, p);
        if s.selected == Some(p.key) {
            // Its bottom 8 px above the strip's end, and its top (which
            // wins in a strip shorter than the card) under the margin;
            // clear of the bands that count the cards before and after.
            let bands = has_bands(&l);
            let before = if bands && i > 0 {
                MORE - CARDS_TOP + 4
            } else {
                0
            };
            let after = if bands && i + 1 < s.panes.len() {
                MORE
            } else {
                0
            };
            return scroll
                .max(top + h + 8 + after - l.cards.bottom)
                .min(top - CARDS_TOP - before)
                .clamp(0, l.max_scroll);
        }
        top += h + 8;
    }
    scroll
}

/// The pages listed: the selected device's, or only the app's settings
/// while no device is connected.
fn nav(s: &State) -> Vec<Page> {
    s.pane().map_or_else(|| vec![Page::App], Pane::pages)
}

/// How far under the list's top the page at `row` is: the app's settings
/// are [`APP_GAP`] further when a device's pages come before them.
fn page_top(pages: &[Page], row: usize) -> i32 {
    let gap = if row > 0 && pages[row] == Page::App {
        APP_GAP
    } else {
        0
    };
    row as i32 * PAGE_ROW + gap
}

fn pages_height(pages: &[Page]) -> i32 {
    match pages.len() {
        0 => 0,
        n => page_top(pages, n - 1) + PAGE_ROW,
    }
}

pub fn draw_side(ui: &mut Ui, s: &State, views: &[devices::View]) {
    let c = colors(s.theme);
    let l = layout(s, bottom());
    let scroll = s.side_scroll.clamp(0, l.max_scroll);
    if l.max_scroll > 0 {
        ui.p.clip(Some(l.cards));
    }
    let mut y = CARDS_TOP - scroll;
    for (i, p) in s.panes.iter().enumerate() {
        let dev = views.iter().find(|v| v.key == p.key).unwrap_or(&p.dev);
        let h = card_height(s, p);
        if y < l.cards.bottom && y + h > l.cards.top {
            device_card(ui, s, i, p, dev, y, h, l.cards);
        }
        y += h + 8;
    }
    if l.max_scroll > 0 {
        ui.p.clip(None);
        // A line where the cards go under the pages, and how far they
        // are scrolled, in the gap right of the cards.
        let end = l.cards.bottom;
        ui.p.fill(rect(12, end - 1, SIDE - 12, end), c.border);
        let track = (CARDS_TOP, end - 8);
        let span = track.1 - track.0;
        let content = span + l.max_scroll;
        let thumb = (span * span / content.max(1)).clamp(24.min(span), span);
        let at = track.0 + (span - thumb) * scroll / l.max_scroll;
        // How many cards are cut off or hidden at each end, over the
        // cut: a card ending mid-way is then the list going on, counted.
        let (mut above, mut below) = (0, 0);
        let mut y = CARDS_TOP - scroll;
        for p in &s.panes {
            let h = card_height(s, p);
            above += (y < 0) as usize;
            below += (y + h > end) as usize;
            y += h + 8;
        }
        for (n, top, down) in [(above, 0, false), (below, end - MORE, true)] {
            if n > 0 && has_bands(&l) {
                ui.p.fill(rect(0, top, SIDE - 10, top + MORE - 1), c.window);
                ui.p.text(
                    &i18n::more_devices(n, down),
                    rect(12, top, SIDE - 12, top + MORE - 1),
                    11,
                    600,
                    c.muted,
                    CENTER,
                );
            }
        }
        ui.p.round_r(
            rect(SIDE - 8, at, SIDE - 4, at + thumb),
            2,
            c.muted,
            c.muted,
        );
    }

    let y = l.pages_top;
    let pages = nav(s);
    for (row, &page) in pages.iter().enumerate() {
        let (name, glyph) = (
            super::page_title(s.pane(), page),
            page_glyph(s.pane(), page),
        );
        let y = y + page_top(&pages, row);
        // The app's settings are no device's: under a line.
        if row > 0 && page == Page::App {
            ui.p.fill(rect(12, y - 6, SIDE - 12, y - 5), c.border);
        }
        let r = rect(12, y, SIDE - 12, y + 36);
        let hit = Hit::Nav(page.index());
        let on = s.page() == page;
        if on {
            ui.p.round(r, c.control, c.control);
            ui.p.round_r(rect(12, y + 10, 15, y + 26), 1, c.accent, c.accent);
        } else if ui.hovered(hit) {
            ui.p.round(r, c.hover, c.hover);
        }
        let color = if on { c.accent } else { c.muted };
        ui.p.icon(glyph, rect(24, y, 44, y + 36), 14, color);
        ui.text(
            name,
            rect(54, y, SIDE - 20, y + 36),
            13,
            if on { 600 } else { 400 },
            c.text,
        );
        ui.hit(r, hit);
    }
    if l.footer {
        ui.text(
            concat!("rztray ", env!("CARGO_PKG_VERSION")),
            rect(24, bottom() - 36, SIDE - 12, bottom() - 16),
            12,
            400,
            c.muted,
        );
    }
}

/// A page's icon in the list: the gamepad for a controller's buttons,
/// which are not a mouse's.
fn page_glyph(p: Option<&Pane>, page: Page) -> char {
    if page == Page::Buttons && p.and_then(Pane::category) == Some(Category::Controller) {
        category_glyph(Some(Category::Controller))
    } else {
        page.glyph()
    }
}

/// The DPI and polling rate of a summary: "1600 DPI", "1000 Hz".
fn pointer_items(stages: Option<&DpiStages>, hz: Option<u16>) -> Vec<String> {
    match (stages.and_then(|t| t.active_dpi()), hz) {
        (Some(d), Some(hz)) => vec![format!("{d} DPI"), format!("{hz} Hz")],
        (Some(d), None) => vec![format!("{d} DPI")],
        (None, Some(hz)) if stages.is_none() => vec![format!("{hz} Hz")],
        _ => Vec::new(),
    }
}

/// What separates a summary's items.
pub(super) const ITEM_GAP: &str = " · ";

/// The summary line of `items`: as many of them, from the first, as
/// `fits` says the line holds, never a part of one. The first one even
/// when it does not fit: there is no shorter line.
pub(super) fn whole_items(items: &[String], fits: impl Fn(&str) -> bool) -> String {
    let mut line = String::new();
    for item in items {
        if line.is_empty() {
            line.push_str(item);
            continue;
        }
        let longer = format!("{line}{ITEM_GAP}{item}");
        if !fits(&longer) {
            break;
        }
        line = longer;
    }
    line
}

/// The line under the name of a device not shown yet: nothing was read
/// from it for the window, so it says what the tray last read of it
/// (`dev`'s snapshot). Its brightness only when the device has one LED
/// region: of several, the line may name another once it is read.
fn unread_summary(dev: &devices::View) -> Vec<String> {
    let snap = &dev.snapshot;
    let mut items = pointer_items(snap.stages.as_ref(), snap.polling);
    let one_region = dev.info.is_some_and(|i| quick_named(i.caps).is_none());
    if let Some(b) = snap.brightness.filter(|_| one_region) {
        items.push(i18n::light_level(b));
    }
    items
}

/// The items of the line under a device's name, the most telling first:
/// what it is set to, from what was read ("1600 DPI", "1000 Hz", then
/// "Lighting 50 %", "Spectrum"); before the device is shown for the
/// first time, from what the tray shows of it ([`unread_summary`]). The
/// card shows as many as fit ([`whole_items`]): the brightness, named in
/// full, only with room for all of it.
pub(super) fn summary(p: &Pane, dev: &devices::View) -> Vec<String> {
    if p.idle.is_some() {
        return unread_summary(dev);
    }
    let Some(v) = p.view.as_ref() else {
        return Vec::new();
    };
    let mut items = pointer_items(v.dpi.stages.as_ref(), v.polling.hz);
    if let Some(r) = v
        .lighting
        .regions
        .iter()
        .find(|r| r.brightness.is_some() || r.effect.is_some())
    {
        items.extend(r.brightness.map(i18n::light_level));
        let effect = r.effect.as_ref().map(effect_name);
        items.extend(effect.map(|e| match r.brightness {
            Some(_) => e,
            None => i18n::light_effect(&e),
        }));
    }
    items
}

/// The icon of a device without a battery (Segoe MDL2 Assets). The font
/// has none for a fan, a chair, a mat, a stand or a case: a fan
/// controller gets its sliders, the others the icon of any device.
pub(super) fn category_glyph(c: Option<Category>) -> char {
    match c {
        Some(Category::Mouse) => '\u{E962}',
        Some(Category::Keyboard | Category::Keypad) => '\u{E765}',
        Some(Category::Headset | Category::Earbuds) => '\u{E7F6}',
        Some(Category::Speaker | Category::Mixer) => '\u{E767}',
        Some(Category::Microphone) => '\u{E720}',
        Some(Category::Controller) => '\u{E7FC}',
        Some(Category::Camera | Category::CaptureCard) => '\u{E714}',
        Some(Category::Laptop) => '\u{E7F8}',
        // A USB plug, a lamp, a thermometer, sliders.
        Some(Category::Dock | Category::Dongle) => '\u{E88E}',
        Some(Category::LightingKit) => '\u{E781}',
        Some(Category::Cooler) => '\u{E9CA}',
        Some(Category::FanController) => '\u{E9E9}',
        _ => '\u{E772}',
    }
}

/// One device in the sidebar, `h` tall from `top`: its battery (or what it
/// is), name, connection and a line about it. Clicking it opens its pages.
/// `strip` is where the cards show: the click target ends with it.
#[allow(clippy::too_many_arguments)]
fn device_card(
    ui: &mut Ui,
    s: &State,
    index: usize,
    p: &Pane,
    dev: &devices::View,
    top: i32,
    h: i32,
    strip: Rect,
) {
    let c = colors(s.theme);
    let card = rect(12, top, SIDE - 12, top + h);
    let selected = s.selected == Some(p.key);
    let hit = Hit::Device(index);
    let fill = if !selected && ui.hovered(hit) {
        c.hover
    } else {
        c.card
    };
    ui.p.round_r(card, 8, fill, if selected { c.accent } else { c.border });
    let compact = h < CARD;
    // A full card has its name across the whole card, and the ring, as
    // small as a compact card's, under it: beside a ring the name had
    // 136 px and "BlackWidow V4 Pro 75%" was cut off.
    let ring = if compact {
        rect(24, top + 8, 56, top + 40)
    } else {
        rect(24, top + 34, 60, top + 70)
    };
    let x = if compact { 68 } else { 72 };
    let has_battery = dev.has_battery();
    let battery: Option<Battery> = dev.snapshot.battery.filter(|_| has_battery);
    let size = 10;
    match battery {
        Some(b) => {
            let color = if b.charging {
                c.accent
            } else if b.percent >= 50 {
                c.good
            } else if b.percent >= 20 {
                c.warn
            } else {
                c.bad
            };
            ui.p.ring(ring, 4, b.percent as f32 / 100.0, color, c.border, fill);
            ui.p.text(&format!("{}%", b.percent), ring, size, 600, c.text, CENTER);
        }
        None if has_battery => {
            ui.p.ring(ring, 4, 0.0, c.accent, c.border, fill);
            ui.p.text("–", ring, size, 600, c.muted, CENTER);
        }
        // No battery to show: what the device is.
        None => {
            ui.p.ellipse(ring, None, Some(c.border));
            ui.p.icon(category_glyph(dev.category()), ring, size + 4, c.muted);
        }
    }
    let name = dev.name();
    let status = card_connection_status(dev, |text| {
        ui.p.text_width(text, 12, 400) <= (SIDE - 20) - x
    });
    let items = if compact { Vec::new() } else { summary(p, dev) };
    let line = |y: i32| rect(x, top + y, SIDE - 20, top + y + 16);
    let (name_r, status_r, extra_r) = if compact || (status.is_empty() && items.is_empty()) {
        // Without a connection to name (a laptop), the name is level
        // with the middle of the icon.
        let name_r = if status.is_empty() {
            rect(x, ring.top, SIDE - 20, ring.bottom)
        } else {
            rect(x, top + 6, SIDE - 20, top + 26)
        };
        (name_r, rect(x, top + 24, SIDE - 20, top + 42), line(24))
    } else {
        // Beside the ring: the connection and the summary, or the one
        // there is, level with the ring's middle.
        let name_r = rect(24, top + 8, SIDE - 20, top + 28);
        match (status.is_empty(), items.is_empty()) {
            (false, false) => (name_r, line(35), line(52)),
            _ => (name_r, line(44), line(44)),
        }
    };
    ui.text(&name, name_r, 13, 600, c.text);
    ui.text(&status, status_r, 12, 400, c.muted);
    if !items.is_empty() {
        let room = extra_r.right - extra_r.left;
        let extra = whole_items(&items, |s| ui.p.text_width(s, 12, 400) <= room);
        ui.text(&extra, extra_r, 12, 400, c.muted);
    }
    let seen = rect(
        card.left,
        card.top.max(strip.top),
        card.right,
        card.bottom.min(strip.bottom),
    );
    if seen.bottom > seen.top {
        ui.hit(seen, hit);
    }
}

/// The same connection text as the flyout; drawing may shorten charging.
pub(crate) fn connection_status(dev: &devices::View) -> String {
    crate::flyout::status(dev)
}

/// Omit charging only when it does not fit; the battery ring still shows it.
pub(super) fn card_connection_status(dev: &devices::View, fits: impl Fn(&str) -> bool) -> String {
    let status = connection_status(dev);
    if !fits(&status) {
        if let Some(name) = i18n::link_name(dev.category(), dev.snapshot.link) {
            return name.to_string();
        }
    }
    status
}
