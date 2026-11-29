//! The panel a left click on the tray icon opens: one section per
//! connected device with its battery and quick settings (DPI stage and
//! polling rate, brightness, game mode, a laptop's performance mode, a
//! headset's sidetone, a speaker's volume), mice first. Up to three are
//! shown in full; more than that, or fewer too tall for the screen, fold
//! to a line each, all but the one the user opened ([`Fold`]). A device's
//! name leads to its pages in the settings window, where everything else
//! lives.
//!
//! Drawn with GDI in the system's light or dark mode and accent colour, and
//! closed when it loses focus, like the Windows flyouts.
//!
//! Each quick capability has a file of its own ([`dpi`], [`polling`],
//! [`brightness`], [`game_mode`], [`perf`], [`sidetone`], [`volume`]) that
//! lays it out, draws it and handles its click; this file has the layout
//! and the device headers, and builds on every target. [`window`] (Windows
//! only) has the window, input and clicks.

mod brightness;
mod dpi;
mod game_mode;
mod perf;
mod polling;
mod sidetone;
#[cfg(test)]
mod tests;
mod volume;
#[cfg(windows)]
mod window;

use rzproto::Category;

use crate::devices::{self, Bound, DevId, View};
use crate::gfx::{self, colors, rect, text, Painter, Rect, Theme};
use crate::i18n::{self, t};

#[cfg(windows)]
pub use window::{close, redraw, toggle};

/// Width in pixels at 96 DPI.
const WIDTH: i32 = 320;
const PAD: i32 = 16;

/// What the pointer is on; the controls name their device.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Stage(Bound, usize),
    /// The "+" after the stages: to the stage table in the settings.
    AddStage(Bound),
    Poll(Bound, usize),
    Brightness(Bound, usize),
    GameMode(Bound),
    /// A performance mode, by index in the laptop's modes.
    Perf(Bound, usize),
    Sidetone(Bound),
    /// A step down, or up when set, of a speaker's volume.
    Volume(Bound, bool),
    /// A click on the volume bar, nearest tenth of the range.
    VolumeStep(Bound, usize),
    /// A device's name: to its pages in the settings.
    Device(Bound),
    /// "More devices": to the first of them there.
    More(Bound),
    /// A folded device's line: unfolds it, and folds the one that was.
    Unfold(Bound),
    Settings,
}

/// Pointer messages share the same screen coordinate system across window resizes.
#[derive(Clone, Copy)]
enum PointerMessage {
    Click(Hit, (i32, i32)),
    Move(Option<Hit>, (i32, i32)),
    Leave,
}

/// A toggle keeps its state label until a real screen move or leave.
#[derive(Default)]
struct Pointer {
    hover: Option<Hit>,
    clicked: Option<(Hit, (i32, i32))>,
}

impl Pointer {
    fn message(&mut self, message: PointerMessage) -> Option<Hit> {
        match message {
            PointerMessage::Click(hit, point) => {
                self.clicked = None;
                if matches!(hit, Hit::GameMode(_) | Hit::Sidetone(_)) {
                    self.clicked = Some((hit, point));
                    self.hover = None;
                }
            }
            PointerMessage::Move(hit, point) => {
                if !self
                    .clicked
                    .is_some_and(|(clicked, at)| at == point && hit == Some(clicked))
                {
                    self.clicked = None;
                    self.hover = hit;
                }
            }
            PointerMessage::Leave => {
                self.clicked = None;
                self.hover = None;
            }
        }
        self.hover
    }
}

/// The volume preview lights the whole track, beyond one step's target.
fn hover_damage(targets: &[(Rect, Hit)], old: Option<Hit>, new: Option<Hit>) -> gfx::Damage {
    let damage = gfx::hover_damage(targets, old, new);
    if [old, new]
        .into_iter()
        .flatten()
        .any(|h| matches!(h, Hit::VolumeStep(_, _)))
    {
        if let gfx::Damage::Part(r) = damage {
            return gfx::Damage::Part(rect(
                r.left.min(PAD),
                r.top,
                r.right.max(WIDTH - PAD),
                r.bottom,
            ));
        }
    }
    damage
}

// ---- layout (in 96-DPI pixels) ----------------------------------------------------

/// Device sections shown in full at most. Past them a line points to the
/// settings ([`Fold::Never`]), or the devices fold to a line each
/// ([`Fold::Fit`]).
const MAX_SECTIONS: usize = 3;

/// What becomes of more devices than [`MAX_SECTIONS`], or of more than
/// the screen has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
enum Fold {
    /// The first [`MAX_SECTIONS`] in full, the others not at all, however
    /// tall that is.
    #[cfg_attr(not(any(test, feature = "demo")), allow(dead_code))]
    Never,
    /// As the window does, so that "Open settings" is never under the
    /// screen's edge: the flyout no taller than `room` (96-DPI pixels)
    /// while that is [`MIN_ROOM`] at least. The first that fits of:
    ///
    /// 1. up to [`MAX_SECTIONS`] devices, each in full;
    /// 2. every device folded to a line with its name and battery
    ///    ([`Shape::Folded`]) but `open`, the one the user unfolded: the
    ///    first while that one is not among them (it left, or none was
    ///    unfolded yet);
    /// 3. every device a line that leads to its pages ([`Shape::Named`]),
    ///    as many as there is room for, and under them the line to the
    ///    others in the settings.
    Fit { open: Option<DevId>, room: i32 },
}

/// What "More devices" adds to the height.
const MORE: i32 = 32;

/// From the end of the devices to the end of the flyout: the separator
/// and "Open settings".
const FOOTER: i32 = 64;

/// The room the smallest flyout with devices takes: the line to them in
/// the settings, and "Open settings".
const MIN_ROOM: i32 = MORE + FOOTER;

/// How a device's section is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// Its header and its controls.
    Full,
    /// A line with its name and battery; a click unfolds it.
    Folded,
    /// The same line where no device has room in full: a click leads to
    /// the device's pages.
    Named,
}

struct Layout {
    height: i32,
    sections: Vec<Section>,
    /// No device connected, or none looked for yet: which of the two.
    empty: Option<Rect>,
    /// Devices are connected and none has a section: their names, and
    /// under them that they have no quick settings.
    quiet: Option<Quiet>,
    /// "More devices", and the first device with neither
    /// a section nor a name here: where a click on it leads.
    more: Option<(Rect, Bound)>,
    /// Connected devices with neither a section nor a name shown here.
    hidden_count: usize,
    /// "Open settings", as wide as the flyout's content.
    settings: Rect,
    separator: i32,
}

/// The connected devices when none of them has a section.
struct Quiet {
    /// At most [`MAX_SECTIONS`] of them, each a way to its pages.
    names: Vec<(String, Rect, Bound)>,
    /// How many are connected: the line under the names speaks of one
    /// device or of several.
    count: usize,
    line: Rect,
}

/// One device: a header (name, connection, battery) and its quick
/// controls. The first has the larger header at the top; the others start
/// with a line.
struct Section {
    view: View,
    top: i32,
    first: bool,
    /// In full, or a line with its name and battery: no controls then.
    shape: Shape,
    /// What a click takes to the device's pages: its whole header.
    /// Of a line, all of it: that unfolds it, or leads
    /// to its pages ([`Shape`]).
    header: Rect,
    /// The connection under the name; empty when there is none to name
    /// (a laptop), and the controls then start that much higher.
    status: String,
    controls: Vec<Control>,
    /// Instead of the controls, in the first section: why there are none
    /// (asleep, not read yet).
    note: Option<Rect>,
    /// A failed change, or why the device does not answer.
    problem: Option<Rect>,
}

enum Control {
    Dpi(dpi::Layout),
    Polling(polling::Layout),
    Brightness(brightness::Layout),
    GameMode(Rect),
    Perf(perf::Layout),
    Sidetone(Rect),
    Volume(volume::Layout),
}

/// A control to place, before it has a layout.
enum Kind {
    /// That many stages, and whether the table has room for more.
    Dpi(usize, bool),
    Polling(&'static [u16]),
    Brightness,
    GameMode,
    Perf(&'static [rzproto::catalog::PerfMode]),
    Sidetone,
    Volume,
}

/// The controls a device shows: those whose setting it answered.
fn kinds(v: &View) -> Vec<Kind> {
    let s = &v.snapshot;
    let mut k = Vec::new();
    if !s.online() || !v.current() {
        return k;
    }
    if let Some(t) = s.stages.as_ref().filter(|_| v.quick.dpi) {
        if !t.stages.is_empty() {
            k.push(Kind::Dpi(t.stages.len(), dpi::can_add(v)));
        }
    }
    if let (Some(rates), Some(_)) = (v.quick.polling, s.polling) {
        k.push(Kind::Polling(rates));
    }
    if v.quick.brightness.is_some() && s.brightness.is_some() {
        k.push(Kind::Brightness);
    }
    if v.quick.game_mode && s.game_mode.is_some() {
        k.push(Kind::GameMode);
    }
    if let (Some(modes), Some(_)) = (v.quick.perf, s.perf_mode) {
        k.push(Kind::Perf(modes));
    }
    if v.quick.sidetone && s.sidetone.is_some() {
        k.push(Kind::Sidetone);
    }
    if v.quick.volume.is_some() && s.volume.is_some() {
        k.push(Kind::Volume);
    }
    k
}

/// Places a control at `y`; returns it and where it ends. A row of
/// choices has its label above it.
fn place_control(kind: Kind, y: i32) -> (Control, i32) {
    let label = rect(PAD, y, WIDTH - PAD, y + 16);
    let row = y + 20;
    match kind {
        Kind::Dpi(n, add) => (Control::Dpi(dpi::layout(label, row, n, add)), row + 32),
        Kind::Polling(rates) => (
            Control::Polling(polling::layout(label, row, rates)),
            row + 32,
        ),
        Kind::Brightness => (
            Control::Brightness(brightness::layout(label, row)),
            row + 32,
        ),
        Kind::GameMode => (Control::GameMode(rect(PAD, y, WIDTH - PAD, y + 32)), y + 32),
        Kind::Perf(modes) => {
            let l = perf::layout(label, row, modes);
            let bottom = l.bottom();
            (Control::Perf(l), bottom)
        }
        Kind::Sidetone => (Control::Sidetone(rect(PAD, y, WIDTH - PAD, y + 32)), y + 32),
        Kind::Volume => (Control::Volume(volume::layout(label, row)), row + 32),
    }
}

/// How tall a folded device's line is, with the gap that a section
/// leaves before the next one in it.
const FOLDED: i32 = 40;

/// Shared chevron box width in headers, device lines and the footer.
const ARROW: i32 = 12;
const BATTERY_GAP: i32 = 8;

/// Measured header boxes, leaving only a small gap before the battery text.
fn header_boxes(p: &Painter, sec: &Section) -> (Rect, Rect, Rect, i32, i32) {
    let right = WIDTH - PAD;
    let (y, name_size, battery_size) = if sec.first {
        (16, 15, 24)
    } else {
        (sec.top + 12, 14, 20)
    };
    let battery_right = right - ARROW - 8;
    let width = sec
        .view
        .snapshot
        .battery
        .map(|b| p.text_width(&format!("{}%", b.percent), battery_size, 600))
        .unwrap_or(0);
    let battery = rect(
        battery_right - width,
        y - 2,
        battery_right,
        y + if sec.first { 30 } else { 28 },
    );
    let end = if width > 0 {
        battery.left - BATTERY_GAP
    } else {
        right - ARROW - 8
    };
    (
        rect(PAD, y, end, y + 20),
        if sec.first {
            rect(PAD, y + 22, end, y + 40)
        } else {
            rect(PAD, y + 20, end, y + 36)
        },
        battery,
        name_size,
        battery_size,
    )
}

/// Lays out one device's section from `top`; returns it and where it ends.
fn section(v: &View, top: i32, first: bool, shape: Shape) -> (Section, i32) {
    let s = &v.snapshot;
    let right = WIDTH - PAD;
    if shape != Shape::Full {
        let section = Section {
            view: v.clone(),
            top,
            first,
            shape,
            header: rect(PAD - 8, top + 4, right + 8, top + FOLDED - 4),
            status: String::new(),
            controls: Vec::new(),
            note: None,
            problem: None,
        };
        // The gap before the next section is in the line already.
        return (section, top + FOLDED - 12);
    }
    let status = status(v);
    // Without a connection to name, everything under the name is a line
    // higher.
    let line = if status.is_empty() { 18 } else { 0 };
    let header = if first {
        rect(PAD - 8, 10, right + 8, 60 - line)
    } else {
        rect(PAD - 8, top + 8, right + 8, top + 52 - line)
    };
    let start = if first { 68 } else { top + 56 } - line;
    let mut y = start;
    let mut controls = Vec::new();
    for kind in kinds(v) {
        if !controls.is_empty() {
            // Less room above the buttons: they have no label.
            y += if matches!(kind, Kind::GameMode | Kind::Sidetone) {
                10
            } else {
                12
            };
        }
        let (c, bottom) = place_control(kind, y);
        controls.push(c);
        y = bottom;
    }
    let mut note = None;
    if controls.is_empty() {
        y = match (first, s.online()) {
            (true, false) => {
                note = Some(rect(PAD, start, right, start + 40));
                start + 40
            }
            (true, true) => 56 - line,
            (false, _) => top + 52 - line,
        };
    }
    let problem = (note.is_none() && s.problem.is_some()).then(|| {
        y += 40;
        rect(PAD, y - 32, right, y)
    });
    let section = Section {
        view: v.clone(),
        top,
        first,
        shape,
        header,
        status,
        controls,
        note,
        problem,
    };
    (section, y)
}

/// The sections of `shown` under one another, each as `shape` says of
/// its place among them; with them, where the last one ends.
fn stack(shown: &[&View], shape: impl Fn(usize) -> Shape) -> (Vec<Section>, i32) {
    let mut sections = Vec::with_capacity(shown.len());
    let mut y = 0;
    for (i, v) in shown.iter().enumerate() {
        let top = if i == 0 { 0 } else { y + 12 };
        let (s, bottom) = section(v, top, i == 0, shape(i));
        sections.push(s);
        y = bottom;
    }
    (sections, y)
}

/// The sections of `shown`, the devices that have one, as `fold` has
/// them: with them where the last ends, and how many of `shown` got one.
fn sections(shown: &[&View], fold: Fold) -> (Vec<Section>, i32, usize) {
    let all = shown.len();
    let full = all.min(MAX_SECTIONS);
    let Fold::Fit { open, room } = fold else {
        let (sections, y) = stack(&shown[..full], |_| Shape::Full);
        return (sections, y, full);
    };
    if all == full {
        let (sections, y) = stack(shown, |_| Shape::Full);
        if y + FOOTER <= room {
            return (sections, y, all);
        }
    }
    // A device alone is the one in full: that did not fit.
    if all > 1 {
        let open = shown
            .iter()
            .position(|v| Some(v.id) == open)
            .unwrap_or_default();
        let (sections, y) = stack(shown, |i| {
            if i == open {
                Shape::Full
            } else {
                Shape::Folded
            }
        });
        if y + FOOTER <= room {
            return (sections, y, all);
        }
    }
    // Lines only: all of them, or those that leave room for the line to
    // the others. Under `MIN_ROOM`, that line alone.
    let lines = |n: usize| {
        let (sections, mut y) = stack(&shown[..n], |_| Shape::Named);
        let mut more = 0;
        if n < all {
            more = MORE;
            // Clear of the last line, which is lit past its end.
            y += if n > 0 { 12 } else { 0 };
        }
        (y + more + FOOTER <= room.max(MIN_ROOM)).then_some((sections, y, n))
    };
    (0..=all)
        .rev()
        .find_map(lines)
        .unwrap_or((Vec::new(), 0, 0))
}

/// `views` the connected devices, `None` before the first enumeration
/// ends; `fold` what becomes of more of them than there is room for.
fn layout(views: Option<&[View]>, fold: Fold) -> Layout {
    let right = WIDTH - PAD;
    let connected = views.unwrap_or_default();
    let shown: Vec<&View> = connected.iter().filter(|v| v.in_flyout()).collect();
    let mut sections = Vec::new();
    let mut empty = None;
    let mut quiet = None;
    // The first device with no section and no name here.
    let mut hidden = None;
    let mut y;
    if connected.is_empty() {
        empty = Some(rect(PAD, 16, right, 56));
        y = 56;
    } else if shown.is_empty() {
        // Connected, with nothing to set here (a camera, a cooler): named
        // as a section's header names its device, the line where the
        // header has the connection.
        let names: Vec<(String, Rect, Bound)> = connected
            .iter()
            .take(MAX_SECTIONS)
            .enumerate()
            .map(|(i, v)| {
                let top = 16 + 22 * i as i32;
                (v.name(), rect(PAD, top, right, top + 20), v.bound())
            })
            .collect();
        let top = 16 + 22 * names.len() as i32;
        y = top + 18;
        quiet = Some(Quiet {
            names,
            count: connected.len(),
            line: rect(PAD, top, right, y),
        });
        hidden = connected.get(MAX_SECTIONS);
    } else {
        let placed;
        (sections, y, placed) = self::sections(&shown, fold);
        hidden = shown.get(placed).copied();
    }
    let more = hidden.map(|v| {
        y += MORE;
        (rect(PAD, y - 24, right, y), v.bound())
    });
    let separator = y + 12;
    let footer = separator + 8;
    Layout {
        hidden_count: if let Some(q) = &quiet {
            connected.len() - q.names.len()
        } else {
            shown.len() - sections.len()
        },
        height: footer + 32 + 12,
        sections,
        empty,
        quiet,
        more,
        settings: rect(PAD, footer, right, footer + 32),
        separator,
    }
}

// ---- painting ----------------------------------------------------------------------

const LINE: u32 = text::LEFT | text::VCENTER | text::SINGLE_LINE | text::ELLIPSIS;

fn more_label(l: &Layout) -> String {
    i18n::flyout_device_count(l.hidden_count, !l.sections.is_empty() || l.quiet.is_some())
}

fn draw(p: &Painter, l: &Layout, enumerated: bool, theme: Theme, hover: Option<Hit>) {
    let c = colors(theme);
    let text = t();
    p.fill(rect(0, 0, WIDTH, l.height), c.bg);

    if let Some(r) = l.empty {
        let msg = if enumerated {
            text.no_devices
        } else {
            text.looking_for_devices
        };
        p.text(msg, r, 12, 400, c.muted, text::LEFT | text::WORD_BREAK);
    }
    if let Some(q) = &l.quiet {
        for (i, (name, r, b)) in q.names.iter().enumerate() {
            let size = if i == 0 { 15 } else { 14 };
            let over = hover == Some(Hit::Device(*b));
            if over {
                p.round(name_box(*r), c.hover, c.hover);
            }
            link(p, name, *r, size, &c, over);
        }
        let msg = if q.count == 1 {
            text.no_quick_settings
        } else {
            text.no_quick_settings_many
        };
        p.text(msg, q.line, 12, 400, c.muted, LINE);
    }
    for s in &l.sections {
        draw_section(p, s, &c, hover);
    }
    if let Some((r, b)) = l.more {
        let over = hover == Some(Hit::More(b));
        if over {
            p.round(link_box(r), c.hover, c.hover);
        }
        p.text(&more_label(l), r, 12, 400, c.text, LINE);
        let end = rect(r.right - ARROW, r.top, r.right, r.bottom);
        chevron(p, end, false, if over { c.text } else { c.muted });
    }

    p.fill(rect(0, l.separator, WIDTH, l.separator + 1), c.border);
    p.button(
        text.open_settings,
        l.settings,
        &c,
        false,
        hover == Some(Hit::Settings),
    );
}

/// What a click target that is a line of text lights under the pointer:
/// the line `r`, and room around it.
fn link_box(r: Rect) -> Rect {
    rect(r.left - 8, r.top - 2, r.right + 8, r.bottom + 2)
}

/// The same for a name among the devices without quick settings: they
/// are a line apart, so with less room above and under it.
fn name_box(r: Rect) -> Rect {
    rect(r.left - 8, r.top - 1, r.right + 8, r.bottom + 1)
}

/// A chevron in the middle of `r`: to the right (this leads somewhere),
/// or `down` (this unfolds).
fn chevron(p: &Painter, r: Rect, down: bool, color: gfx::Color) {
    let (x, y) = (
        (r.left + r.right) as f32 / 2.0,
        (r.top + r.bottom) as f32 / 2.0,
    );
    let points = if down {
        [(x - 4.0, y - 2.0), (x, y + 2.0), (x + 4.0, y - 2.0)]
    } else {
        [(x - 2.0, y - 4.0), (x + 2.0, y), (x - 2.0, y + 4.0)]
    };
    p.polyline(&points, 1, color);
}

/// A name that leads to its device's pages: the text, cut short where
/// `r` ends, and a chevron after it.
fn link(p: &Painter, name: &str, r: Rect, size: i32, c: &gfx::Colors, over: bool) {
    let room = r.right - r.left - 16;
    let text_r = rect(r.left, r.top, r.left + room, r.bottom);
    p.text(name, text_r, size, 600, c.text, LINE);
    let after = rect(r.right - ARROW, r.top, r.right, r.bottom);
    chevron(p, after, false, if over { c.text } else { c.muted });
}

/// How the demo's screenshots fold the devices: as the window does with
/// `fit`, the place among the devices of the one that is unfolded and the
/// room the screen leaves the flyout; or never (the first three in full
/// and the line to the settings).
#[cfg(all(windows, feature = "demo"))]
fn demo_fold(fit: Option<(usize, i32)>, views: &[View]) -> Fold {
    match fit {
        Some((open, room)) => Fold::Fit {
            open: views
                .iter()
                .filter(|v| v.in_flyout())
                .nth(open)
                .map(|v| v.id),
            room,
        },
        None => Fold::Never,
    }
}

/// The flyout's size for `views`, in 96-DPI pixels (the demo's
/// screenshots); `fit` as [`demo_fold`] takes it.
#[cfg(all(windows, feature = "demo"))]
pub fn demo_size(views: &[View], fit: Option<(usize, i32)>) -> (i32, i32) {
    (WIDTH, layout(Some(views), demo_fold(fit, views)).height)
}

/// Draws the flyout for `views` as its window would, the pointer on its
/// `over`-th click target (the demo's screenshots and its check of what
/// a moving pointer repaints).
#[cfg(all(windows, feature = "demo"))]
pub fn demo_draw(
    p: &Painter,
    views: &[View],
    theme: Theme,
    over: Option<usize>,
    fit: Option<(usize, i32)>,
) {
    let l = layout(Some(views), demo_fold(fit, views));
    let hover = over.and_then(|i| targets(&l).get(i).map(|(_, h)| *h));
    draw(p, &l, true, theme, hover);
}

/// How many click targets the flyout for `views` has, and what of it a
/// pointer that goes from its `old`-th to its `new`-th makes the window
/// draw anew, in 96-DPI units (the demo's check).
#[cfg(all(windows, feature = "demo"))]
pub fn demo_hover(
    views: &[View],
    old: Option<usize>,
    new: Option<usize>,
    fit: Option<(usize, i32)>,
) -> (usize, gfx::Damage) {
    let targets = targets(&layout(Some(views), demo_fold(fit, views)));
    let hit = |i: Option<usize>| i.and_then(|i| targets.get(i).map(|(_, h)| *h));
    (targets.len(), hover_damage(&targets, hit(old), hit(new)))
}

/// "Wired", "Wireless · charging", or "Not connected" when it does not
/// answer; nothing for a laptop that does: as the sidebar of the
/// settings window says it ([`i18n::connection_status`]).
pub(crate) fn status(v: &View) -> String {
    let s = &v.snapshot;
    // A video-only interface has no Razer read whose absence could fail.
    if !v.reads() && s.link.is_none() && s.problem.is_none() {
        return String::new();
    }
    if s.link.is_none() || !(v.quick.battery || s.online()) {
        return t().not_connected.to_string();
    }
    i18n::connection_status(
        v.category(),
        s.link,
        v.quick.battery,
        s.battery.map(|b| b.charging),
    )
}

/// What the first section says while it has no controls.
fn reading(v: &View) -> &'static str {
    let text = t();
    match v.category() {
        Some(Category::Mouse) => text.reading,
        Some(Category::Keyboard | Category::Keypad) => text.reading_keyboard,
        _ => text.reading_device,
    }
}

fn draw_section(p: &Painter, sec: &Section, c: &gfx::Colors, hover: Option<Hit>) {
    let right = WIDTH - PAD;
    let (v, top) = (&sec.view, sec.top);
    let s = &v.snapshot;
    if sec.shape != Shape::Full {
        draw_line(p, sec, c, hover);
        return;
    }
    // Name, connection and battery: larger in the first section.
    if !sec.first {
        p.fill(rect(0, top, WIDTH, top + 1), c.border);
    }
    let (name, status_r, battery, name_size, battery_size) = header_boxes(p, sec);
    let over = hover == Some(Hit::Device(v.bound()));
    if over {
        p.round(sec.header, c.hover, c.hover);
    }
    p.text(&v.name(), name, name_size, 600, c.text, LINE);
    chevron(
        p,
        rect(right - ARROW, name.top, right, name.bottom),
        false,
        if over { c.text } else { c.muted },
    );
    p.text(&sec.status, status_r, 12, 400, c.muted, LINE);
    if let Some(b) = s.battery {
        let color = battery_color(b, c);
        p.text(
            &format!("{}%", b.percent),
            battery,
            battery_size,
            600,
            color,
            text::RIGHT | text::VCENTER | text::SINGLE_LINE,
        );
    }

    if let Some(r) = sec.note {
        let msg = s.problem.as_deref().unwrap_or(reading(v));
        p.text(msg, r, 12, 400, c.muted, text::LEFT | text::WORD_BREAK);
    }
    for control in &sec.controls {
        match control {
            Control::Dpi(l) => dpi::draw(p, v, l, c, hover),
            Control::Polling(l) => polling::draw(p, v, l, c, hover),
            Control::Brightness(l) => brightness::draw(p, v, l, c, hover),
            Control::GameMode(r) => game_mode::draw(p, v, *r, c, hover),
            Control::Perf(l) => perf::draw(p, v, l, c, hover),
            Control::Sidetone(r) => sidetone::draw(p, v, *r, c, hover),
            Control::Volume(l) => volume::draw(p, v, l, c, hover),
        }
    }
    if let (Some(r), Some(problem)) = (sec.problem, &s.problem) {
        p.text(problem, r, 12, 400, c.bad, text::LEFT | text::WORD_BREAK);
    }
}

/// The battery's colour: the accent while it charges, else by its charge.
fn battery_color(b: rzproto::Battery, c: &gfx::Colors) -> gfx::Color {
    if b.charging {
        c.accent
    } else if b.percent >= 50 {
        c.good
    } else if b.percent >= 20 {
        c.warn
    } else {
        c.bad
    }
}

/// What a click on a section's header does.
fn header_hit(s: &Section) -> Hit {
    let b = s.view.bound();
    match s.shape {
        Shape::Folded => Hit::Unfold(b),
        Shape::Full | Shape::Named => Hit::Device(b),
    }
}

/// A device in one line: its name, its battery and a chevron, down where
/// a click unfolds it and to the right where it leads to its pages.
fn draw_line(p: &Painter, sec: &Section, c: &gfx::Colors, hover: Option<Hit>) {
    let right = WIDTH - PAD;
    let (v, top) = (&sec.view, sec.top);
    if !sec.first {
        p.fill(rect(0, top, WIDTH, top + 1), c.border);
    }
    let over = hover == Some(header_hit(sec));
    if over {
        p.round(sec.header, c.hover, c.hover);
    }
    // The name has the battery's room too when there is none.
    let end = if v.snapshot.battery.is_some() { 70 } else { 20 };
    let line = rect(PAD, top + 10, right - end, top + 30);
    p.text(&v.name(), line, 14, 600, c.text, LINE);
    if let Some(b) = v.snapshot.battery {
        p.text(
            &format!("{}%", b.percent),
            rect(right - 70, top + 10, right - 20, top + 30),
            14,
            600,
            battery_color(b, c),
            text::RIGHT | text::VCENTER | text::SINGLE_LINE,
        );
    }
    let end = rect(right - ARROW, top + 10, right, top + 30);
    let down = sec.shape == Shape::Folded;
    chevron(p, end, down, if over { c.text } else { c.muted });
}

fn targets(l: &Layout) -> Vec<(Rect, Hit)> {
    let mut t = vec![(l.settings, Hit::Settings)];
    if let Some(q) = &l.quiet {
        t.extend(
            q.names
                .iter()
                .map(|(_, r, b)| (name_box(*r), Hit::Device(*b))),
        );
    }
    t.extend(l.more.map(|(r, b)| (link_box(r), Hit::More(b))));
    for s in &l.sections {
        let id = s.view.bound();
        t.push((s.header, header_hit(s)));
        for control in &s.controls {
            match control {
                Control::Dpi(c) => {
                    t.extend(
                        c.chips
                            .iter()
                            .enumerate()
                            .map(|(i, r)| (*r, Hit::Stage(id, i))),
                    );
                    t.extend(c.add.map(|r| (r, Hit::AddStage(id))));
                }
                Control::Polling(c) => t.extend(
                    c.segments
                        .iter()
                        .enumerate()
                        .map(|(i, r)| (*r, Hit::Poll(id, i))),
                ),
                Control::Brightness(c) => t.extend(
                    c.steps
                        .iter()
                        .enumerate()
                        .map(|(i, r)| (*r, Hit::Brightness(id, i))),
                ),
                Control::GameMode(r) => t.push((*r, Hit::GameMode(id))),
                Control::Perf(c) => t.extend(
                    c.segments
                        .iter()
                        .enumerate()
                        .map(|(i, r)| (*r, Hit::Perf(id, i))),
                ),
                Control::Sidetone(r) => t.push((*r, Hit::Sidetone(id))),
                Control::Volume(c) => {
                    t.extend(
                        c.steps
                            .iter()
                            .enumerate()
                            .map(|(i, r)| (*r, Hit::VolumeStep(id, i))),
                    );
                    for (rect, up) in [(c.down, false), (c.up, true)] {
                        if volume::can_step(&s.view, up) {
                            t.push((rect, Hit::Volume(id, up)));
                        }
                    }
                }
            }
        }
    }
    t
}

/// The devices as the flyout shows them: `None` before the first
/// enumeration ends.
fn current() -> (Option<Vec<View>>, bool) {
    let enumerated = devices::enumerated();
    (enumerated.then(devices::views), enumerated)
}

// ---- where it goes on screen ------------------------------------------------------

/// The screen edge the taskbar is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Edge {
    Bottom,
    Top,
    Left,
    Right,
}

/// The part of the monitor the flyout may cover, and the edge it goes
/// against: the work area less the taskbar. `taskbar` is its edge and
/// thickness when the shell says (an auto-hidden one does not shrink the
/// work area but shows while it is clicked); without it, the edge where
/// the work area is smaller than the screen.
#[cfg_attr(not(windows), allow(dead_code))]
fn area(screen: Rect, work: Rect, taskbar: Option<(Edge, i32)>) -> (Rect, Option<Edge>) {
    let mut area = work;
    let edge = match taskbar {
        Some((edge, thick)) => {
            let mut cut = area;
            match edge {
                Edge::Bottom => cut.bottom = cut.bottom.min(screen.bottom - thick),
                Edge::Top => cut.top = cut.top.max(screen.top + thick),
                Edge::Left => cut.left = cut.left.max(screen.left + thick),
                Edge::Right => cut.right = cut.right.min(screen.right - thick),
            }
            // A thickness that leaves nothing is not believed.
            if cut.right > cut.left && cut.bottom > cut.top {
                area = cut;
            }
            Some(edge)
        }
        None if work.bottom < screen.bottom => Some(Edge::Bottom),
        None if work.top > screen.top => Some(Edge::Top),
        None if work.left > screen.left => Some(Edge::Left),
        None if work.right < screen.right => Some(Edge::Right),
        None => None,
    };
    (area, edge)
}

/// How tall the flyout may be, in 96-DPI pixels, on a monitor of `dpi`:
/// what [`position`] leaves it of the same screen, work area and taskbar
/// with the same `gap`. The layout folds the devices to stay within it
/// ([`Fold::Fit`]).
#[cfg_attr(not(windows), allow(dead_code))]
fn room(gap: i32, dpi: u32, screen: Rect, work: Rect, taskbar: Option<(Edge, i32)>) -> i32 {
    let (area, _) = area(screen, work, taskbar);
    let dpi = i32::try_from(dpi).unwrap_or(96).max(1);
    (area.bottom - area.top - 2 * gap).max(0) * 96 / dpi
}

/// Where the flyout goes, in screen pixels: `size` (scaled) against the
/// taskbar's edge of the monitor ([`area`]), as close to `center` (the
/// tray icon) as the work area allows, `gap` from its sides.
///
/// It never leaves the work area and is never larger: a flyout taller
/// than that is cut off at the bottom, where "Open settings" is. So the
/// layout is told the [`room`] there is, and folds the devices to fit.
/// The bounds stay ordered whatever the sizes (an empty work area from a
/// failed monitor query too).
#[cfg_attr(not(windows), allow(dead_code))]
fn position(
    center: (i32, i32),
    size: (i32, i32),
    gap: i32,
    screen: Rect,
    work: Rect,
    taskbar: Option<(Edge, i32)>,
) -> Rect {
    let (area, edge) = area(screen, work, taskbar);
    let w = size.0.min(area.right - area.left - 2 * gap).max(1);
    let h = size.1.min(area.bottom - area.top - 2 * gap).max(1);
    // `clamp` panics when the bounds cross; this keeps to the low one.
    let fit = |v: i32, lo: i32, hi: i32| v.min(hi).max(lo);
    let (lo_x, hi_x) = (area.left + gap, area.right - gap - w);
    let (lo_y, hi_y) = (area.top + gap, area.bottom - gap - h);
    let (cx, cy) = (center.0 - w / 2, center.1 - h / 2);
    let (x, y) = match edge {
        Some(Edge::Bottom) => (cx, hi_y),
        Some(Edge::Top) => (cx, lo_y),
        Some(Edge::Left) => (lo_x, cy),
        Some(Edge::Right) => (hi_x, cy),
        None => (cx, cy),
    };
    let (x, y) = (fit(x, lo_x, hi_x), fit(y, lo_y, hi_y));
    rect(x, y, x + w, y + h)
}

/// Representative button, header and volume previews for headless shots.
#[cfg(all(windows, feature = "demo"))]
pub fn demo_button_hovers(views: &[View]) -> Vec<usize> {
    targets(&layout(Some(views), Fold::Never))
        .iter()
        .enumerate()
        .filter_map(|(i, (_, h))| {
            matches!(
                h,
                Hit::GameMode(_) | Hit::Sidetone(_) | Hit::Device(_) | Hit::VolumeStep(_, 7)
            )
            .then_some(i)
        })
        .collect()
}
