//! Lays out every page of a few catalog devices with the painter of the
//! host (the null painter off Windows), at two window sizes, and checks
//! the layout: no panic, every click target on the page, none overlapping
//! another (but for the wheel on the mouse picture).
//!
//! The devices are read through rzproto's fake device: it answers every
//! request by echoing it, so most settings read as zeros and their
//! controls show. A device the fake cannot read fails the test: its
//! unread page is not laid out here.

use std::sync::Arc;

use rzproto::catalog::{self, Category, DeviceInfo, P25Frame};
use rzproto::io::fake::FakeDevice;
use rzproto::Session;

use super::widgets::{take_cut_labels, Ui};
use super::{
    draw, io, pages, sections, side, DoneQueue, Hit, Page, Pane, State, Value, CLIP_TOP,
    LAYOUT_MIN_WIDTH, SIDE,
};
use crate::devices::{self, DevKey, IconShows, Quick, Snapshot};
use crate::gfx::{colors, test_painter, Rect, Theme};
use crate::i18n::Choice;
use crate::model::sensor::LiftMemory;
use crate::model::{DeviceView, History};
use crate::platform::Window;

/// The window sizes laid out: the smallest and a large one.
const SIZES: [(i32, i32); 2] = [(860, 600), (1400, 900)];

/// A mouse, a keyboard, a headset, a laptop and accessories: the entry
/// with the most capabilities in each category.
fn devices() -> Vec<&'static DeviceInfo> {
    [
        Category::Mouse,
        Category::Keyboard,
        Category::Headset,
        Category::Laptop,
        Category::Dock,
        Category::Cooler,
        Category::LightingKit,
        Category::Controller,
    ]
    .into_iter()
    .filter_map(|c| {
        catalog::all()
            .filter(|i| i.category == c)
            .max_by_key(|i| i.caps.len())
    })
    .collect()
}

/// The device's settings as the fake device answers them; nothing read
/// when it does not speak the device's family.
pub(super) fn view_of(info: &'static DeviceInfo) -> Option<DeviceView> {
    let frame = info.p25().map_or(P25Frame::STANDARD, |(f, _, _)| f);
    let fake = FakeDevice::new(frame);
    let mut s = Session::with_io(info, info.link, Box::new(fake)).ok()?;
    let mut v = io::load(&mut s).ok()?;
    // The keys come in a read of their own; laid out as not set yet.
    if v.keys.layers > 0 {
        v.keys.map = Some(crate::model::keys::unread_map());
    }
    Some(v)
}

/// The registry's view of a connected device rztray can talk to.
pub(super) fn dev_of(info: &'static DeviceInfo, id: u32) -> devices::View {
    devices::View {
        id,
        key: DevKey {
            product: info.pid,
            nth: 0,
        },
        info: Some(info),
        usable: true,
        ble: false,
        quick: Quick::of(info),
        gen: 0,
        unit: None,
        snapshot: Snapshot {
            link: Some(info.link),
            answered: true,
            ..Snapshot::default()
        },
    }
}

/// A pane as the window keeps it once the device was read.
pub(super) fn pane_of(dev: devices::View, view: Option<DeviceView>, page: Page) -> Pane {
    Pane {
        key: dev.key,
        dev,
        jobs: None,
        idle: None,
        stop: Arc::default(),
        load_error: None,
        loading: false,
        read_at: 0,
        refreshed: false,
        pending: 0,
        key_writes: 0,
        history: History::default(),
        keys_loading: false,
        keys_error: None,
        analog_loading: false,
        analog_error: None,
        device_error: None,
        error: None,
        page,
        layer: 0,
        button: 0,
        analog_scroll: 0,
        analog_selected: false,
        analog_has_key: false,
        analog_asked: None,
        analog_owner: None,
        analog_reveal: false,
        analog_revision: 0,
        kbd_key: 0,
        separate_xy: false,
        lift: LiftMemory::default(),
        diagnostics: None,
        remove_asked: None,
        saved: false,
        outside: false,
        view,
    }
}

/// The window's state with one device, selected.
pub(super) fn state_of(pane: Pane, theme: Theme) -> State {
    let selected = Some(pane.key);
    State {
        kept: super::Kept::default(),
        hwnd: Window::NONE,
        theme,
        done: DoneQueue::default(),
        autostart: false,
        language: Choice::Auto,
        icon_shows: IconShows::Auto,
        update: crate::update::Shown::Unknown,
        panes: vec![pane],
        listed: true,
        selected,
        error: None,
        capture: None,
        hover: None,
        pointer_x: None,
        pressed: None,
        dragging: None,
        bar_drag: None,
        tracking_mouse: false,
        analog_question_press: false,
        targets: Vec::new(),
        fields: Vec::new(),
        edit: None,
        scroll: 0,
        page_end: 0,
        side_scroll: 0,
        custom_colors: [crate::gfx::Color(0xffffff); 16],
        battery_range: crate::model::battery::Range::default(),
    }
}

/// What a paint leaves: the click targets, the number fields and where
/// the page ends.
struct Laid {
    targets: Vec<(Rect, Hit)>,
    fields: Vec<(Rect, super::Value)>,
    page_end: i32,
}

fn lay_out(s: &State, views: &[devices::View], (w, h): (i32, i32)) -> Laid {
    let p = test_painter(96);
    let mut ui = Ui {
        p: &p,
        c: colors(s.theme),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    draw(&mut ui, s, views, w, h);
    Laid {
        targets: ui.targets,
        fields: ui.fields,
        page_end: ui.page_end,
    }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

#[test]
fn the_battery_card_says_when_it_worked_its_picture_out_anew() {
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let info = devices()
        .into_iter()
        .find(|i| dev_of(i, 1).has_battery())
        .expect("a device with a battery");
    let dev = dev_of(info, 1);
    let views = vec![dev.clone()];
    let mut s = state_of(pane_of(dev, view_of(info), Page::Power), theme);
    let renewed = |s: &State| {
        lay_out(s, &views, (960, 660));
        s.kept.renewed.take()
    };
    // The first paint works it out. The paints after it do not, until
    // something it was worked out from changes; only a minute that ends
    // between two of them makes one do so.
    assert!(renewed(&s));
    let again = (0..3).filter(|_| renewed(&s)).count();
    assert!(again <= 1, "{again} of 3 paints worked it out again");
    s.battery_range = crate::model::battery::Range::Day;
    assert!(renewed(&s));
    // The page scrolled: the chart is elsewhere.
    s.scroll = 40;
    assert!(renewed(&s));
}

/// The column of cards is as wide as the window lets it, up to
/// `PAGE_MAX_WIDTH`: in a wider window nothing of the page is further
/// right, and its controls still end at the column's edge.
#[test]
fn the_page_is_no_wider_than_its_limit() {
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let info = devices()[0];
    let dev = dev_of(info, 1);
    let views = vec![dev.clone()];
    let page = pages::pages(info)[0];
    let s = state_of(pane_of(dev, view_of(info), page), theme);
    let limit = super::L + super::PAGE_MAX_WIDTH;
    for (width, right) in [
        (LAYOUT_MIN_WIDTH, 776),
        (960, 936),
        (1400, limit),
        (3840, limit),
    ] {
        let l = lay_out(&s, &views, (width, 900));
        assert_eq!(super::right(), right, "{width}");
        let furthest = l
            .targets
            .iter()
            .filter(|(_, h)| *h != Hit::PageBar)
            .map(|(r, _)| r.right)
            .max();
        assert!(
            furthest.is_some_and(|x| x <= right && x > right - 100),
            "{width}: {furthest:?} with the page's edge at {right}"
        );
    }
}

#[test]
fn pages_lay_out_within_bounds() {
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let mut laid_pages = 0;
    for info in devices() {
        let view = view_of(info);
        assert!(view.is_some(), "{} not read through the fake", info.name);
        let dev = dev_of(info, 1);
        let views = vec![dev.clone()];
        let page_list = pages::pages(info);
        assert!(!page_list.is_empty(), "{} has no pages", info.name);
        for &page in &page_list {
            for size in SIZES {
                let s = state_of(pane_of(dev.clone(), view.clone(), page), theme);
                let l = lay_out(&s, &views, size);
                let what = format!("{} {:?} at {}x{}", info.name, page, size.0, size.1);
                let width = size.0.max(LAYOUT_MIN_WIDTH);
                let right = width - 24;
                // The page ends below its header and above any sane
                // height.
                assert!(
                    l.page_end == 0 || (CLIP_TOP..10_000).contains(&l.page_end),
                    "{what}: page ends at {}",
                    l.page_end
                );
                let bottom = size.1.max(l.page_end);
                for (r, h) in &l.targets {
                    assert!(
                        r.left < r.right && r.top < r.bottom,
                        "{what}: empty target {h:?} {r:?}"
                    );
                    assert!(
                        r.left >= 0 && r.top >= 0 && r.right <= width && r.bottom <= bottom,
                        "{what}: {h:?} {r:?} outside the window"
                    );
                    // The sidebar's targets stay in it, the page's on
                    // the page, left of its right margin. The scroll
                    // bar is the window's: right of the page, down to
                    // the window's end.
                    if *h == Hit::PageBar {
                        assert!(r.left >= right && r.top >= CLIP_TOP, "{what}: {r:?}");
                        assert!(l.page_end + 20 > size.1, "{what}: a bar, yet all fits");
                    } else if r.left >= SIDE {
                        assert!(r.right <= right, "{what}: {h:?} {r:?} past the right edge");
                        assert!(
                            r.bottom <= l.page_end.max(CLIP_TOP + 1) || r.top < CLIP_TOP,
                            "{what}: {h:?} {r:?} below the page end {}",
                            l.page_end
                        );
                    } else {
                        assert!(r.right <= SIDE, "{what}: {h:?} {r:?} across the sidebar");
                    }
                }
                for (i, (a, ha)) in l.targets.iter().enumerate() {
                    for (b, hb) in &l.targets[i + 1..] {
                        // On the mouse picture the wheel's hotspots lie
                        // over the left and right buttons'. The window
                        // hit-tests the targets last to first (it reverses
                        // this list after drawing), so the smaller one
                        // must come later here to win.
                        let area = |r: &Rect| (r.right - r.left) * (r.bottom - r.top);
                        // So does a DPI stage's cross, on its tile.
                        let stacked = match (ha, hb) {
                            (Hit::Button(_), Hit::Button(_)) => true,
                            (Hit::Stage(i), Hit::RemoveStage(j)) => i == j,
                            _ => false,
                        } && area(a) > area(b);
                        assert!(
                            stacked || !overlap(a, b),
                            "{what}: {ha:?} {a:?} overlaps {hb:?} {b:?}"
                        );
                    }
                }
                laid_pages += 1;
            }
        }
    }
    assert!(laid_pages >= 20, "only {laid_pages} pages laid out");
}

/// The devices of the demo's `all-pages` (`rzproto::demo::ALL_PAGES`),
/// which together show every page.
pub(super) const DEMO_PIDS: [u16; 14] = [
    0x00e2, 0x02cf, 0x02b3, 0x02eb, 0x02e0, 0x057c, 0x0532, 0x0a4c, 0x0e05, 0x00a4, 0x0f1f, 0x0f35,
    0x0f3c, 0x0f66,
];

/// No label of a segmented choice is cut off on any page, in either
/// language, in the narrowest layout and at the default width: a choice
/// whose labels do not fit a row takes more rows. Laid out are the
/// demo's devices and one device of every category for each set of
/// pages it has, as the fake reads them. The widget tells what it draws
/// wider than its cell.
#[test]
fn no_label_of_a_choice_is_cut_off() {
    use crate::i18n::{self, Lang};
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let _ = take_cut_labels();
    let _lang = i18n::lock_lang();
    let (mut laid_pages, mut cut) = (0, Vec::new());
    let mut kinds = Vec::new();
    let infos = catalog::all().filter(|i| {
        let kind = (i.category, pages::pages(i));
        let new = !kinds.contains(&kind);
        kinds.push(kind);
        new || DEMO_PIDS.contains(&i.pid)
    });
    for info in infos {
        let Some(view) = view_of(info) else { continue };
        let dev = dev_of(info, 1);
        let views = vec![dev.clone()];
        for page in pages::pages(info) {
            let s = state_of(pane_of(dev.clone(), Some(view.clone()), page), theme);
            for lang in [Lang::En, Lang::Pl] {
                i18n::set(lang);
                for width in [LAYOUT_MIN_WIDTH, super::WIDTH] {
                    lay_out(&s, &views, (width, 900));
                    let what = format!("{} {page:?} {lang:?} at {width}", info.name);
                    cut.extend(take_cut_labels().iter().map(|l| format!("{what}: {l}")));
                    laid_pages += 1;
                }
            }
        }
    }
    assert!(laid_pages >= 200, "only {laid_pages} pages laid out");
    assert!(cut.is_empty(), "{} cut off:\n{}", cut.len(), cut.join("\n"));
}

/// Fourteen devices, one of each of fourteen categories, the first
/// selected: more cards than a window of the default height shows.
fn crowded() -> (State, Vec<devices::View>) {
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let mut seen = Vec::new();
    let infos: Vec<&'static DeviceInfo> = catalog::all()
        .filter(|i| pages::pages(i).len() >= 2)
        .filter(|i| {
            let new = !seen.contains(&i.category);
            seen.push(i.category);
            new
        })
        .take(14)
        .collect();
    assert_eq!(infos.len(), 14, "not enough categories with pages");
    let views: Vec<devices::View> = infos
        .iter()
        .enumerate()
        .map(|(i, info)| dev_of(info, i as u32 + 1))
        .collect();
    let page_of = |info| pages::pages(info)[0];
    let mut s = state_of(pane_of(views[0].clone(), None, page_of(infos[0])), theme);
    for (v, info) in views.iter().zip(&infos).skip(1) {
        s.panes.push(pane_of(v.clone(), None, page_of(info)));
    }
    (s, views)
}

/// The sidebar's click targets after a paint at `size`.
fn side_targets(s: &State, views: &[devices::View], size: (i32, i32)) -> Vec<(Rect, Hit)> {
    lay_out(s, views, size)
        .targets
        .into_iter()
        .filter(|(r, _)| r.right <= SIDE)
        .collect()
}

/// With more devices than fit, at any height: every page of the selected
/// device has its whole target, above the version line; the device cards'
/// targets stay in their strip above the pages; the selected device's
/// card is whole; nothing overlaps.
#[test]
fn sidebar_fits_many_devices_at_any_height() {
    let (mut s, views) = crowded();
    // The smallest window, shorter ones a tiling window manager may
    // force, the default, and one tall enough for everything.
    for h in [600, 420, 300, 660, 900, 2000] {
        let size = (860, h);
        for d in 0..s.panes.len() {
            s.selected = Some(s.panes[d].key);
            s.side_scroll = side::reveal_selected(&s, h);
            let what = format!("device {d} at height {h}");
            let l = side::layout(&s, h);
            let rows = s.panes[d].pages().len();
            assert!(rows >= 2, "{what}: {rows} pages");
            if h >= 600 {
                assert!(l.footer, "{what}: no room for the version line");
            }
            if h == 2000 {
                assert_eq!(l.max_scroll, 0, "{what}: scrolls though all fits");
            }
            if h <= 660 {
                assert!(l.max_scroll > 0, "{what}: 14 cards fit {h}?");
            }
            let targets = side_targets(&s, &views, size);
            let navs: Vec<&Rect> = targets
                .iter()
                .filter(|(_, hit)| matches!(hit, Hit::Nav(_)))
                .map(|(r, _)| r)
                .collect();
            assert_eq!(navs.len(), rows, "{what}: pages in the sidebar");
            // The app's settings come last, under a line: 8 px further
            // than a device's page.
            let last = targets.iter().rfind(|(_, h)| matches!(h, Hit::Nav(_)));
            assert_eq!(last.map(|(_, h)| *h), Some(Hit::Nav(Page::App.index())));
            let tops: Vec<i32> = navs.iter().map(|r| r.top).collect();
            assert_eq!(tops[rows - 1] - tops[rows - 2], 48, "{what}");
            assert!(tops[..rows - 1].windows(2).all(|w| w[1] - w[0] == 40));
            for r in &navs {
                assert_eq!(r.bottom - r.top, 36, "{what}: page {r:?} cut off");
                assert!(r.top >= l.pages_top, "{what}: page {r:?} above the list");
                // The version line is 36 px from the bottom.
                assert!(
                    !l.footer || r.bottom <= h - 36,
                    "{what}: page {r:?} over the version line"
                );
            }
            let mut selected_whole = false;
            for (r, hit) in &targets {
                let Hit::Device(i) = hit else { continue };
                assert!(
                    r.top >= l.cards.top && r.bottom <= l.cards.bottom,
                    "{what}: card {i} {r:?} outside the strip {:?}",
                    l.cards
                );
                assert!(
                    r.bottom <= l.pages_top,
                    "{what}: card {i} {r:?} over the pages at {}",
                    l.pages_top
                );
                // Whole unless the strip itself is shorter (tiny windows).
                let full = side::card_height(&s, &s.panes[d]);
                if *i == d && (r.bottom - r.top == full || l.cards.bottom < 12 + full + 8) {
                    selected_whole = true;
                }
            }
            assert!(selected_whole, "{what}: the selected card is not in view");
            for (i, (a, ha)) in targets.iter().enumerate() {
                for (b, hb) in &targets[i + 1..] {
                    assert!(!overlap(a, b), "{what}: {ha:?} {a:?} overlaps {hb:?} {b:?}");
                }
            }
        }
    }
}

/// The cards scroll from the first, whole under the top margin, to the
/// last, whole above the strip's end, and no further either way.
#[test]
fn sidebar_scrolls_between_its_ends() {
    let (mut s, views) = crowded();
    let size = (860, 600);
    let l = side::layout(&s, size.1);
    assert!(l.max_scroll > 0);
    let last = s.panes.len() - 1;
    let card = |s: &State, i: usize| {
        side_targets(s, &views, size)
            .into_iter()
            .find(|(_, h)| *h == Hit::Device(i))
            .map(|(r, _)| r)
    };
    // Unscrolled, and scrolled back past the start.
    for scroll in [0, -500] {
        s.side_scroll = scroll;
        let first = card(&s, 0).expect("the first card");
        assert_eq!((first.top, first.bottom), (12, 92));
        assert!(card(&s, last).is_none(), "the last card shows unscrolled");
    }
    // At the end, and past it.
    for scroll in [l.max_scroll, l.max_scroll + 500] {
        s.side_scroll = scroll;
        let r = card(&s, last).expect("the last card");
        assert_eq!((r.bottom - r.top, r.bottom), (48, l.cards.bottom - 8));
        assert!(card(&s, 0).is_none(), "the first card shows at the end");
    }
    // Selecting the last device brings its (now full) card into view.
    s.side_scroll = 0;
    s.selected = Some(s.panes[last].key);
    s.side_scroll = side::reveal_selected(&s, size.1);
    let r = card(&s, last).expect("the selected card");
    assert_eq!(r.bottom - r.top, 80);
}

/// Check boxes are separate boxes with a gap between them, each a target
/// of its own that holds its label; the locked one has no target, and
/// they wrap when their labels do not fit one row.
#[test]
fn check_boxes_are_separate_and_wrap() {
    let p = test_painter(96);
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let mut ui = Ui {
        p: &p,
        c: colors(theme),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    let numbers = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
    assert_eq!(ui.checks_rows(300, &numbers[..6]), 1);
    assert_eq!(ui.checks_rows(300, &numbers), 2);
    assert_eq!(ui.checks_rows(60, &["a very long label", "b"]), 2);
    let modes = ["Skokowy", "Swobodny", "Drobny skok"];
    for (items, locked) in [(&numbers[..], None), (&modes[..], Some(1))] {
        let rows = ui.checks_rows(300, items);
        let r = crate::gfx::rect(100, 50, 400, 50 + Ui::checks_height(rows));
        ui.targets.clear();
        ui.checks(r, rows, items, |i| i % 2 == 1, locked, Hit::Poll);
        let widest = items
            .iter()
            .map(|m| p.text_width(m, 12, 400))
            .max()
            .unwrap();
        assert_eq!(
            ui.targets.len(),
            items.len() - locked.is_some() as usize,
            "the locked box has no target"
        );
        assert!(!ui
            .targets
            .iter()
            .any(|(_, h)| Some(*h) == locked.map(Hit::Poll)));
        for (i, (a, _)) in ui.targets.iter().enumerate() {
            assert!(
                a.left >= r.left && a.right <= r.right && a.top >= r.top && a.bottom <= r.bottom,
                "{a:?} outside {r:?}"
            );
            assert!(a.right - a.left > widest, "{a:?} narrower than its label");
            for (b, _) in &ui.targets[i + 1..] {
                assert!(!overlap(a, b), "{a:?} overlaps {b:?}");
                // A gap between neighbours: never one bar.
                let beside = a.top == b.top && (a.right == b.left || b.right == a.left);
                let under = a.left == b.left && (a.bottom == b.top || b.bottom == a.top);
                assert!(!beside && !under, "{a:?} touches {b:?}");
            }
        }
    }
}

/// A key counts as set on its own when its actuation point or its rapid
/// trigger is not what all keys have; what was not read is not compared.
#[test]
fn analog_keys_set_on_their_own_are_told_apart() {
    use super::sections::analog::differs;
    use crate::model::analog::{AnalogView, PerKey, Rapid};
    let mut a = AnalogView::default();
    let rapid = Rapid {
        on: false,
        press: 30,
        release: 30,
    };
    a.actuation = Some(150);
    a.rapid = Some(rapid);
    let keys = PerKey {
        actuation: vec![Some(150), Some(80), Some(150), None, Some(150)],
        rapid: vec![
            Some(rapid),
            Some(rapid),
            Some(Rapid { on: true, ..rapid }),
            None,
            None,
        ],
    };
    let own: Vec<bool> = (0..6).map(|i| differs(&a, &keys, i)).collect();
    assert_eq!(own, [false, true, true, false, false, false]);
    // Nothing read for all keys: nothing to differ from.
    a.actuation = None;
    a.rapid = None;
    assert!((0..6).all(|i| !differs(&a, &keys, i)));
}

/// A segmented choice wraps when its labels do not fit one row, and its
/// targets then tile the control without overlapping.
#[test]
fn segmented_choices_wrap_long_labels() {
    let p = test_painter(96);
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let mut ui = Ui {
        p: &p,
        c: colors(theme),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    assert_eq!(ui.rows_for(300, &["On", "Off"]), 1);
    let modes = [
        "Zrównoważony",
        "Cichy",
        "Wydajny",
        "Własny",
        "HyperBoost",
        "Oszczędny",
    ];
    let rows = ui.rows_for(300, &modes);
    assert!((2..=3).contains(&rows), "{rows} rows");
    // Each label fits its cell.
    let widest = modes
        .iter()
        .map(|m| p.text_width(m, 12, 600))
        .max()
        .unwrap();
    let per_row = (modes.len() as i32 + rows - 1) / rows;
    assert!((300 - 4) / per_row >= widest);
    // One too long for any share still gets a row of its own, no more.
    assert_eq!(ui.rows_for(60, &["a very long label", "b"]), 2);

    let bar = crate::gfx::rect(100, 50, 400, 50 + Ui::segmented_height(rows));
    ui.segmented_rows(bar, rows, &modes, None, Hit::Poll);
    assert_eq!(ui.targets.len(), modes.len());
    for (i, (a, _)) in ui.targets.iter().enumerate() {
        assert!(
            a.left >= bar.left
                && a.right <= bar.right
                && a.top >= bar.top
                && a.bottom <= bar.bottom,
            "{a:?} outside {bar:?}"
        );
        assert!(a.right - a.left >= widest, "{a:?} narrower than its label");
        for (b, _) in &ui.targets[i + 1..] {
            assert!(!overlap(a, b), "{a:?} overlaps {b:?}");
        }
    }
}

/// A window made shorter (a tiling window manager) keeps the selected
/// device's card whole once its scroll is brought to it again; the scroll
/// of the taller window, only clamped, leaves it cut off or hidden.
#[test]
fn sidebar_keeps_the_selected_card_when_shorter() {
    let (mut s, views) = crowded();
    let last = s.panes.len() - 1;
    s.selected = Some(s.panes[last].key);
    s.side_scroll = side::reveal_selected(&s, 900);
    let card = |s: &State, h: i32| {
        side_targets(s, &views, (860, h))
            .into_iter()
            .find(|(_, hit)| *hit == Hit::Device(last))
            .map(|(r, _)| r.bottom - r.top)
    };
    assert_eq!(card(&s, 900), Some(80));
    for h in [600, 420] {
        assert_ne!(card(&s, h), Some(80), "whole at {h} without scrolling");
        let mut shorter = crowded().0;
        shorter.selected = s.selected;
        shorter.side_scroll = s.side_scroll;
        shorter.side_scroll = side::reveal_selected(&shorter, h);
        assert_eq!(card(&shorter, h), Some(80), "cut off at {h}");
    }
}

/// A controller's Buttons page wraps its description and its hint in a
/// narrow window, and what is under them moves down by their lines.
/// How narrow a window wraps them depends on what measures the text (the
/// host's painter, or GDI with this PC's fonts) and on the language, so
/// every width is checked against the lines the painter counts, in both
/// languages and for both hints, and somewhere the description and the
/// hint that shows have to wrap.
#[test]
fn pad_buttons_texts_wrap_when_narrow() {
    use crate::i18n::{self, Lang};
    use rzproto::{Action, PadInput};
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let (info, view) = catalog::all()
        .filter(|i| i.category == Category::Controller)
        .filter(|i| pages::pages(i).contains(&Page::Buttons))
        .find_map(|i| Some((i, view_of(i).filter(|v| v.buttons.any_read())?)))
        .expect("a controller whose buttons the fake reads");
    let dev = dev_of(info, 1);
    let views = vec![dev.clone()];
    // The selected button (the first) as the fake left it, which is no
    // controller input, and acting as one: each has a hint of its own.
    assert_eq!(
        view.buttons.actions[0][0].as_ref().map(Action::pad_input),
        Some(None)
    );
    let mut as_input = view.clone();
    as_input.buttons.actions[0][0] = Some(Action::pad(PadInput::ALL[0].1));
    let other = state_of(pane_of(dev.clone(), Some(view), Page::Buttons), theme);
    let input = state_of(pane_of(dev, Some(as_input), Page::Buttons), theme);
    let p = test_painter(96);
    let ui = Ui {
        p: &p,
        c: colors(theme),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    // The page is laid out in the language that is set (this test's
    // own: no other test sees it).
    let _lang = i18n::lock_lang();
    let (mut desc_wrapped, mut hint_wrapped) = (false, false);
    for lang in [Lang::En, Lang::Pl] {
        i18n::set(lang);
        let text = i18n::t();
        for (s, hint) in [(&input, text.hint_pad), (&other, text.hint_pad_other)] {
            // The first chip's top, the selected button's card under its
            // input, the lines of the description, and what the card is
            // under the input with the lines of its hint (50 px with one).
            let measure = |width: i32| {
                let l = lay_out(s, &views, (width, 900));
                let top_of = |hit: Hit| l.targets.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r);
                let chip = top_of(Hit::Button(0)).expect("the first button's chip");
                let input = top_of(Hit::ValueMenu).expect("the selected button's input");
                // As `draw` lays it out: no wider than `PAGE_MAX_WIDTH`.
                let page = (width - 24 - (SIDE + 24)).min(super::PAGE_MAX_WIDTH);
                (
                    chip.top,
                    l.page_end - input.bottom,
                    ui.wrapped_lines(text.pad_buttons_desc, 12, 400, page),
                    50 + (ui.wrapped_lines(hint, 12, 400, page - 40) - 1) * 16,
                )
            };
            let (wide_chip, wide_under, wide_desc, wide_hint) = measure(1400);
            assert_eq!(
                (wide_desc, wide_hint),
                (1, 50),
                "{lang:?}: one line when wide"
            );
            assert_eq!(wide_under, 50, "{lang:?}");
            for width in [860, LAYOUT_MIN_WIDTH] {
                let (chip, under, desc, hint) = measure(width);
                assert_eq!(chip - wide_chip, (desc - 1) * 16, "{lang:?} at {width}");
                assert_eq!(under, hint, "{lang:?} at {width}: under the input");
                desc_wrapped |= desc > 1;
                hint_wrapped |= under > 50;
            }
        }
    }
    assert!(desc_wrapped, "the description fits one line everywhere");
    assert!(hint_wrapped, "the hint that shows fits one line everywhere");
}

/// On the Buttons and Keys pages, in both languages and in the narrowest
/// layout: the line beside the layer switch is whole, and the editor's
/// title is whole beside the button that resets the button or key.
#[test]
fn the_buttons_and_keys_texts_fit_the_narrowest_layout() {
    use super::sections::{buttons, editor};
    use crate::i18n::{self, Lang};
    let p = test_painter(96);
    let ui = Ui {
        p: &p,
        c: colors(Theme {
            dark: true,
            accent: crate::gfx::Color(0xd77800),
        }),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    super::RIGHT.with(|r| r.set(LAYOUT_MIN_WIDTH - 24));
    // The line starts 236 px into the page, after the switch.
    let beside = super::right() - (super::L + 236);
    let _lang = i18n::lock_lang();
    for lang in [Lang::En, Lang::Pl] {
        i18n::set(lang);
        let text = i18n::t();
        let lines = [
            text.buttons_desc.to_string(),
            text.hypershift_desc.to_string(),
            text.kbd_hypershift_desc.to_string(),
            i18n::keys_desc(8),
        ];
        for line in lines {
            let w = p.text_width(&line, 12, 400);
            assert!(w <= beside, "{lang:?}: {line:?} is {w} of {beside}");
        }
        // Every button on the picture, on both layers: a name too long
        // with what it adds in brackets goes without.
        let reset = Some(text.reset_button);
        let room = editor::title_room(&ui, reset);
        for name in text.buttons {
            for layer in 0..2 {
                let title = buttons::title(&ui, name, layer, reset);
                let w = p.text_width(&title, 14, 600);
                assert!(w <= room, "{lang:?}: {title:?} is {w} of {room}");
                let short = name.split(" (").next().unwrap();
                assert!(title.starts_with(short), "{lang:?}: {title:?}");
            }
        }
        // A key's title is its name: a keypad's own keys have the
        // longest.
        let room = editor::title_room(&ui, Some(text.reset_key));
        for name in text.keypad_keys {
            let title = i18n::key_on_layer(name, 1);
            let w = p.text_width(&title, 14, 600);
            assert!(w <= room, "{lang:?}: {title:?} is {w} of {room}");
        }
    }
    // With room, the name is whole.
    super::RIGHT.with(|r| r.set(1400 - 24));
    i18n::set(Lang::En);
    let wide = buttons::title(&ui, "Middle (wheel click)", 0, Some("Reset this button"));
    assert_eq!(wide, "Middle (wheel click) · Normal layer");
}

/// "Remove rztray from this PC" fits its row on the app's page in both
/// languages, from the narrowest layout up: its title on one line beside
/// the button, its description in the row's three lines, the button's
/// label in the button. The button is where the page draws it.
#[test]
fn the_removal_row_fits_in_both_languages() {
    use super::sections::app::{remove_button, REMOVE_HEIGHT};
    use crate::i18n::{EN, PL};
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let info = devices()[0];
    let dev = dev_of(info, 1);
    let views = vec![dev.clone()];
    let s = state_of(pane_of(dev, view_of(info), Page::App), theme);
    let p = test_painter(96);
    let ui = Ui {
        p: &p,
        c: colors(theme),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    for width in [LAYOUT_MIN_WIDTH - 100, LAYOUT_MIN_WIDTH, 860, 1400] {
        // Sets the page's right edge for this width.
        let l = lay_out(&s, &views, (width, 900));
        let drawn = l
            .targets
            .iter()
            .find(|(_, h)| *h == Hit::RemoveApp)
            .map(|(r, _)| *r)
            .unwrap_or_else(|| panic!("no Remove button at {width}"));
        let y = drawn.top - 18;
        for text in [&EN, &PL] {
            let button = remove_button(&ui, text.remove_button, y);
            assert_eq!(button.right, drawn.right, "{width}");
            let room = button.left - 24 - (super::L + 20);
            let title = p.text_width(text.remove_app, 14, 600);
            assert!(
                title <= room,
                "{width}: {:?} is {title} in {room}",
                text.remove_app
            );
            let lines = ui.wrapped_lines(text.remove_app_desc, 12, 400, room);
            assert!(
                36 + lines * 16 <= REMOVE_HEIGHT - 4,
                "{width}: the description takes {lines} lines"
            );
            let label = p.text_width(text.remove_button, 13, 400);
            assert!(label + 16 <= button.right - button.left, "{width}");
        }
    }
}

/// "Check for updates" fits its row on the app's page in both languages,
/// from the narrowest layout up: its title on one line beside the
/// toggle, its description in two lines, and under it the status line
/// beside its button, each label in its button; Install and "Release
/// notes" on a line of their own under the line and the install's
/// details, which take at most `DETAIL_LINES`.
#[test]
fn the_update_row_fits_in_both_languages() {
    use super::sections::app::{
        buttons_below, update_buttons_left, update_detail, update_height, update_line,
        DETAIL_HEIGHT, DETAIL_LINES,
    };
    use crate::i18n::{self, Lang, EN, PL};
    use crate::update::{parse_version, Shown, Why};
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let info = devices()[0];
    let dev = dev_of(info, 1);
    let views = vec![dev.clone()];
    let mut s = state_of(pane_of(dev, view_of(info), Page::App), theme);
    let p = test_painter(96);
    let ui = Ui {
        p: &p,
        c: colors(theme),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    let v = parse_version("10.20.30").unwrap();
    let folder = r"C:\Users\someone.longer\AppData\Local\Programs\rztray".to_string();
    let failed = |why: Why, left: bool| Shown::InstallFailed {
        version: v.clone(),
        why,
        left: if left {
            vec![
                format!(r"{folder}\rztray.exe.new"),
                format!(r"{folder}\rzctl.exe.new"),
            ]
        } else {
            vec![]
        },
    };
    let states = [
        Shown::Unknown,
        Shown::Checking,
        Shown::Available(v.clone()),
        Shown::UpToDate(1_794_355_200),
        Shown::Failed,
        Shown::Installing(v.clone()),
        failed(Why::NotFound, false),
        failed(Why::Download, true),
        failed(Why::Checksum, true),
        failed(Why::Folder(folder.clone()), true),
        failed(Why::TimedOut, false),
        failed(Why::Broken(folder.clone()), false),
        Shown::Installed(v.clone()),
        Shown::Updated(v.clone()),
    ];
    for width in [LAYOUT_MIN_WIDTH - 100, LAYOUT_MIN_WIDTH, 860, 1400] {
        for shown in &states {
            s.update = shown.clone();
            let l = lay_out(&s, &views, (width, 900));
            let toggle = l
                .targets
                .iter()
                .find(|(_, h)| *h == Hit::UpdateCheck)
                .map(|(r, _)| *r)
                .unwrap_or_else(|| panic!("no update toggle at {width}"));
            // The toggle's target reaches 4 left and 6 above it.
            let (x, y) = (toggle.left + 4, toggle.top + 6 - 18);
            for (lang, text) in [(Lang::En, &EN), (Lang::Pl, &PL)] {
                let room = x - 24 - (super::L + 20);
                let title = p.text_width(text.update_check, 14, 600);
                assert!(title <= room, "{width}: {title} in {room}");
                let lines = ui.wrapped_lines(text.update_check_desc, 12, 400, room);
                assert!(
                    lines <= 2,
                    "{width} {lang:?}: the description takes {lines}"
                );
                let _lang = i18n::lock_lang();
                i18n::set(lang);
                let (buttons, line) = update_line(&ui, shown, y);
                let left = update_buttons_left(&ui, shown, y);
                let room = left - 16 - (super::L + 20);
                let w = p.text_width(&line, 13, 600);
                assert!(
                    w <= room,
                    "{width} {lang:?} {shown:?}: {line:?} is {w} in {room}"
                );
                // The details, wrapped to the row.
                let row_end = y + update_height(shown);
                if let Some(d) = update_detail(shown) {
                    let room = toggle.right - 4 - (super::L + 20);
                    let lines = ui.wrapped_lines(&d, 12, 400, room);
                    assert!(
                        lines <= DETAIL_LINES,
                        "{width} {lang:?} {shown:?}: {lines} lines"
                    );
                }
                // Install and "Release notes" beside the line would not
                // fit at the narrowest width in Polish: below it there.
                if let Shown::Available(_) = shown {
                    assert!(buttons_below(shown));
                    if width <= LAYOUT_MIN_WIDTH && lang == Lang::Pl {
                        let both: i32 = buttons.iter().map(|(_, r, _)| r.right - r.left + 8).sum();
                        let beside = toggle.right - 4 - both - 16 - (super::L + 20);
                        assert!(w > beside, "{width}: {w} would fit in {beside}");
                    }
                }
                let below_from = y
                    + 102
                    + if update_detail(shown).is_some() {
                        DETAIL_HEIGHT
                    } else {
                        0
                    };
                for (label, r, hit) in &buttons {
                    assert!(p.text_width(label, 13, 400) + 16 <= r.right - r.left);
                    assert!(
                        r.left >= super::L + 20 && r.right <= toggle.right,
                        "{width}"
                    );
                    assert!(r.bottom <= row_end, "{width} {shown:?}");
                    if buttons_below(shown) {
                        assert!(r.top >= below_from, "{width} {shown:?}");
                    }
                    // Drawn where the page draws it (the page draws in
                    // English here).
                    if lang == Lang::En {
                        assert!(l.targets.iter().any(|(t, h)| h == hit && t == r), "{hit:?}");
                    }
                }
            }
        }
    }
    // Off: no status line, no buttons.
    s.update = Shown::Off;
    let l = lay_out(&s, &views, (LAYOUT_MIN_WIDTH, 900));
    assert!(l.targets.iter().any(|(_, h)| *h == Hit::UpdateCheck));
    assert!(!l
        .targets
        .iter()
        .any(|(_, h)| matches!(h, Hit::CheckNow | Hit::ReleaseNotes | Hit::Install)));
    // Install is offered with a newer version and after a failure only.
    for shown in &states {
        s.update = shown.clone();
        let l = lay_out(&s, &views, (LAYOUT_MIN_WIDTH, 1400));
        let offered = l.targets.iter().any(|(_, h)| *h == Hit::Install);
        let want = matches!(shown, Shown::Available(_) | Shown::InstallFailed { .. })
            && !matches!(
                shown,
                Shown::InstallFailed {
                    why: Why::Broken(_),
                    ..
                }
            );
        assert_eq!(offered, want, "{shown:?}");
        // "Release notes" is drawn exactly where its click has a version
        // to open, and opens that version's page.
        let notes = l.targets.iter().any(|(_, h)| *h == Hit::ReleaseNotes);
        let opens = crate::update::release_notes(shown);
        assert_eq!(notes, opens.is_some(), "{shown:?}");
        if let Some(o) = opens {
            assert_eq!(o, &v, "{shown:?}");
            assert_eq!(
                crate::update::release_url(o),
                "https://github.com/Couiz/rztray/releases/tag/v10.20.30"
            );
        }
    }
}

/// A load stopped before it starts (the window closed, the device left)
/// sends nothing; once a started load kept reading after the window
/// closed. The parts after the stop are skipped the same way.
#[test]
fn a_stopped_load_reads_nothing_more() {
    use std::sync::atomic::AtomicBool;
    let info = catalog::by_pid(rzproto::PID_WIRED).unwrap();
    let frame = info.p25().map_or(P25Frame::STANDARD, |(f, _, _)| f);
    let fake = FakeDevice::new(frame);
    let mut s = Session::with_io(info, info.link, Box::new(fake.clone())).unwrap();
    fake.clear_log();
    assert!(io::load_until(&mut s, &AtomicBool::new(false)).is_ok());
    assert!(!fake.sent().is_empty());
    fake.clear_log();
    assert!(io::load_until(&mut s, &AtomicBool::new(true)).is_err());
    assert!(fake.sent().is_empty());
}

/// The window closes while a load runs: the request that was on its way
/// is the last. Once the load was stopped only between parts, and the
/// firmware, serial, edition and every audio setting were still read.
#[test]
fn a_load_stopped_by_its_first_request_sends_no_other() {
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The fake device, and the window closing as its first request goes.
    struct ClosesOnFirst(FakeDevice, Arc<AtomicBool>);
    impl rzproto::FeatureIo for ClosesOnFirst {
        fn set_feature(&mut self, buf: &[u8]) -> std::io::Result<()> {
            self.1.store(true, Ordering::Relaxed);
            rzproto::FeatureIo::set_feature(&mut self.0, buf)
        }
        fn get_feature(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
            rzproto::FeatureIo::get_feature(&mut self.0, buf)
        }
    }

    // The Viper V4 Pro, the BlackWidow V3 Pro and the BlackShark V3 X
    // (audio on the 90-byte report).
    for pid in [rzproto::PID_WIRED, rzproto::KBD_PID_WIRED, 0x057c] {
        let info = catalog::by_pid(pid).unwrap();
        let frame = info.p25().map_or(P25Frame::STANDARD, |(f, _, _)| f);
        let fake = FakeDevice::new(frame);
        let stop = Arc::new(AtomicBool::new(false));
        let io = ClosesOnFirst(fake.clone(), stop.clone());
        let mut s = Session::with_io(info, info.link, Box::new(io)).unwrap();
        fake.clear_log();
        stop.store(false, Ordering::Relaxed);
        assert!(io::load_until(&mut s, &stop).is_err(), "{pid:04x}");
        assert_eq!(fake.sent().len(), 1, "{pid:04x}: {:?}", fake.sent_lines());
    }
}

/// A pane with a worker's channel, on the Viper V4 Pro read under link
/// generation `gen`.
fn linked_pane(gen: devices::Gen) -> (Pane, std::sync::mpsc::Receiver<(devices::Gen, super::Job)>) {
    let info = catalog::by_pid(rzproto::PID_WIRED).unwrap();
    let mut dev = dev_of(info, 7);
    dev.gen = gen;
    let mut p = pane_of(dev, view_of(info), Page::Performance);
    let (tx, rx) = std::sync::mpsc::channel();
    p.jobs = Some(tx);
    (p, rx)
}

/// The registry's view of the pane's device under another generation:
/// the same key and id, other links.
fn relinked(p: &Pane, gen: devices::Gen) -> devices::View {
    let mut v = p.dev.clone();
    v.gen = gen;
    v
}

/// A colour dialog (or menu, or text box) opened for keyboard A on its
/// dongle keeps running while an identical keyboard B is plugged in by
/// cable: same key and id, other links. Its target is no longer the
/// pane's, so what it returns is dropped; once only key and id were
/// compared and the colour went to B. Jobs made after go under the new
/// generation.
#[test]
fn work_begun_before_a_relink_is_not_the_panes_after_it() {
    let (p, rx) = linked_pane(1);
    let theme = Theme {
        dark: false,
        accent: crate::gfx::Color(0xd77800),
    };
    let mut s = state_of(p, theme);
    let opened = s.target();
    assert_eq!(opened.map(|t| t.2), Some(1));
    // Undo has an entry from before.
    let p = &mut s.panes[0];
    let view = p.view.as_mut().unwrap();
    view.polling.hz = Some(1000);
    let change = crate::model::Change::Polling(crate::model::polling::PollingEdit(125));
    assert!(p.history.apply(view, change).is_some());
    assert!(p.history.can_undo());
    let v = relinked(&s.panes[0], 2);
    assert!(s.panes[0].relink(v));
    assert_ne!(s.target(), opened, "the dialog's target is stale");
    let p = &s.panes[0];
    assert!(p.view.is_none() && !p.history.can_undo());
    // The device is read again, under the new generation.
    assert!(matches!(rx.try_recv(), Ok((2, super::Job::Load))));
    // Nothing changes for the same generation.
    let same = relinked(&s.panes[0], 2);
    assert!(!s.panes[0].relink(same));
    assert!(rx.try_recv().is_err());
}

/// The cable is pulled while the mouse is read over it: the pane's view
/// goes, but a load is already on its way. Its result, failed or not, is
/// of the old generation: dropped, and the replacement load starts then.
/// Once the failure was shown as the pane's load error with the dongle
/// never read, or the obsolete view filled the pane.
#[test]
fn a_load_running_across_a_relink_is_replaced() {
    for old in [Err("the cable is gone".to_string()), Ok(())] {
        let (mut p, rx) = linked_pane(1);
        p.view = None;
        p.load();
        assert!(matches!(rx.try_recv(), Ok((1, super::Job::Load))));
        let v = relinked(&p, 2);
        assert!(p.relink(v));
        // A load runs: none starts yet.
        assert!(p.loading && rx.try_recv().is_err());
        let info = p.dev.info.unwrap();
        let result = old.clone().map(|()| Box::new(view_of(info).unwrap()));
        assert!(!p.load_done(1, Some(2), result));
        assert!(p.view.is_none() && p.load_error.is_none() && p.error.is_none());
        assert!(p.loading);
        assert!(matches!(rx.try_recv(), Ok((2, super::Job::Load))));
        // The replacement's result is taken.
        let fresh = Box::new(view_of(info).unwrap());
        assert!(p.load_done(2, Some(2), Ok(fresh)));
        assert!(p.view.is_some() && !p.loading);
    }
    // The registry is ahead of the pane (its device list is on its way):
    // the result is dropped, and the list starts the next load.
    let (mut p, rx) = linked_pane(1);
    p.load();
    let _ = rx.try_recv();
    let info = p.dev.info.unwrap();
    assert!(!p.load_done(1, Some(2), Ok(Box::new(view_of(info).unwrap()))));
    assert!(!p.loading && rx.try_recv().is_err());
}

/// Save diagnostics asked for on mouse A on its dongle ends after an
/// identical mouse B was plugged in by cable (the pane relinked), or
/// before the pane heard of it (the registry is ahead). Its outcome is not
/// shown as the pane's: the card says the device changed. Once a report
/// that may be B's was saved as A's.
#[test]
fn a_diagnostics_report_of_another_generation_is_not_saved() {
    use super::sections::diagnostics::Saving;
    let changed = || crate::i18n::t().device_changed_not_saved.to_string();

    let (mut p, _rx) = linked_pane(1);
    let v = relinked(&p, 2);
    assert!(p.relink(v));
    p.diagnostics = Some(Saving::Running);
    p.diagnostics_done(1, Some(2), Ok("A.txt".into()));
    assert!(matches!(&p.diagnostics, Some(Saving::Done(Err(e))) if *e == changed()));

    // The registry is ahead of the pane.
    p.diagnostics = Some(Saving::Running);
    p.diagnostics_done(2, Some(3), Ok("A.txt".into()));
    assert!(matches!(&p.diagnostics, Some(Saving::Done(Err(e))) if *e == changed()));

    // Why the worker did not save it, as it said.
    p.diagnostics = Some(Saving::Running);
    p.diagnostics_done(2, Some(2), Err("asleep".into()));
    assert!(matches!(&p.diagnostics, Some(Saving::Done(Err(e))) if e == "asleep"));
}

/// The worker wrote the report and says where. The window only shows
/// that: what it gets is the outcome, with no report and no path to
/// write through, so it touches no file (a share that stopped answering
/// would hang the window, the flyout and the tray). Once the window wrote
/// the file itself.
#[test]
fn the_window_only_shows_where_diagnostics_were_saved() {
    use super::sections::diagnostics::Saving;
    let (mut p, _rx) = linked_pane(1);
    p.diagnostics = Some(Saving::Running);
    // A report the worker saved: the window must leave its bytes alone.
    let dir = std::env::temp_dir().join(format!("rztray-shown-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let saved = dir.join("report.txt");
    std::fs::write(&saved, "the worker's report").unwrap();
    let shown = saved.display().to_string();
    p.diagnostics_done(1, Some(1), Ok(shown.clone()));
    assert!(matches!(&p.diagnostics, Some(Saving::Done(Ok(path))) if *path == shown));
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap(),
        "the worker's report"
    );
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(left.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A fixed speed on the Core X V2 is written but not read back: the
/// write says so, and the fans card keeps the note until the next write
/// of that fan.
#[test]
fn corex_fixed_speed_is_written_unverified() {
    use crate::model::accessory::AccessoryEdit;
    use crate::model::fans::FansEdit;
    use crate::model::Change;
    use rzproto::cap::fans::FanSetting;
    use rzproto::Unreadable;

    let info = catalog::by_pid(0x0f51).unwrap();
    let frame = info.p25().map_or(P25Frame::STANDARD, |(f, _, _)| f);
    let fake = FakeDevice::new(frame);
    fake.answer(0x0d, 0x82, &[0, 6, 0, 0]);
    fake.answer(0x0d, 0x81, &[0, 6, 0x07, 0xd0]);
    // 0d/83: 1000 to 2600 rpm.
    fake.answer(0x0d, 0x83, &[0, 0, 0, 0, 0, 0, 10, 0, 0, 0, 26, 0]);
    let mut s = Session::with_io(info, info.link, Box::new(fake.clone())).unwrap();
    let mut v = io::load(&mut s).unwrap();
    assert_eq!(v.accessory.fans.setting(6), Some(FanSetting::Preset(0)));

    let fixed = FansEdit {
        fan: 6,
        setting: FanSetting::Rpm(1800),
    };
    // The manual mode reads back; the speed cannot.
    fake.answer(0x0d, 0x82, &[0, 6, 1, 0]);
    let note = io::write_checked(&mut s, &Change::Accessory(AccessoryEdit::Fans(fixed))).unwrap();
    assert_eq!(note, Some(Unreadable::FanSpeed));
    v.accessory.fans.written(&fixed, note);
    assert!(v.accessory.fans.speed_unverified(6));

    // Back to auto: read back whole, the note goes.
    let auto = FansEdit {
        fan: 6,
        setting: FanSetting::Preset(0),
    };
    fake.answer(0x0d, 0x82, &[0, 6, 0, 0]);
    let note = io::write_checked(&mut s, &Change::Accessory(AccessoryEdit::Fans(auto))).unwrap();
    assert_eq!(note, None);
    v.accessory.fans.written(&auto, note);
    assert!(!v.accessory.fans.speed_unverified(6));
}

#[test]
fn the_battery_card_shows_for_devices_with_a_battery() {
    use super::sections::battery;
    let theme = Theme {
        dark: false,
        accent: crate::gfx::Color(0xd77800),
    };
    let with = catalog::by_pid(0x00e5).expect("the Viper V4 Pro");
    let without = catalog::all()
        .find(|i| i.category == Category::Mouse && !Quick::of(i).battery && view_of(i).is_some())
        .expect("a mouse without a battery");
    let ranges = |l: &Laid| -> Vec<Rect> {
        l.targets
            .iter()
            .filter(|(_, h)| matches!(h, Hit::BatteryRange(_)))
            .map(|(r, _)| *r)
            .collect()
    };
    let lay = |info: &'static DeviceInfo, unit, size| {
        let mut dev = dev_of(info, 1);
        dev.unit = unit;
        let s = state_of(pane_of(dev.clone(), view_of(info), Page::Power), theme);
        lay_out(&s, &[dev], size)
    };
    // A unit rztray has not read yet (no history), and one it knows: in
    // the demo build that one has the demo's history, drawn here.
    let unit = Some(crate::history::Id::Session(crate::history::Source {
        dev: 1,
        gen: 0,
    }));
    let plain = lay(without, None, SIZES[0]);
    assert!(ranges(&plain).is_empty());
    for unit in [None, unit] {
        for size in SIZES {
            let l = lay(with, unit, size);
            // The range shown is not a target: the two others are.
            let r = ranges(&l);
            assert_eq!(r.len(), 2, "{size:?}");
            // At the card's top right, whatever the width.
            // As `draw` sets it: the column of cards is never wider than
            // `PAGE_MAX_WIDTH`.
            let right = (size.0.max(LAYOUT_MIN_WIDTH) - 24).min(super::L + super::PAGE_MAX_WIDTH);
            assert!(r
                .iter()
                .all(|r| r.right <= right - 20 && r.left > right - 400));
            assert!(r
                .iter()
                .all(|r| r.top >= super::TOP && r.bottom <= super::TOP + 60));
        }
    }
    // The card is above the rest of the page, which moves down by it:
    // the mouse's sleep slider is under it.
    let l = lay(with, None, SIZES[0]);
    let first = l
        .targets
        .iter()
        .filter(|(r, _)| r.left >= super::L && r.top >= super::TOP)
        .filter(|(_, h)| !matches!(h, Hit::BatteryRange(_)))
        .map(|(r, _)| r.top)
        .min()
        .expect("no control under the card");
    assert!(first > super::TOP + battery::HEIGHT);
    // Another range is another choice shown.
    let mut dev = dev_of(with, 1);
    dev.unit = unit;
    let mut s = state_of(pane_of(dev.clone(), view_of(with), Page::Power), theme);
    s.battery_range = crate::model::battery::Range::Day;
    let l = lay_out(&s, &[dev], SIZES[1]);
    let shown: Vec<Hit> = l
        .targets
        .iter()
        .map(|(_, h)| *h)
        .filter(|h| matches!(h, Hit::BatteryRange(_)))
        .collect();
    assert_eq!(shown, [Hit::BatteryRange(1), Hit::BatteryRange(2)]);
}

/// A pane as the window makes it for a device that came: its jobs wait
/// in the channel, and no worker runs before it is shown.
fn unshown_pane(gen: devices::Gen) -> (Pane, std::sync::mpsc::Sender<(devices::Gen, super::Job)>) {
    let info = catalog::by_pid(rzproto::PID_WIRED).unwrap();
    let mut dev = dev_of(info, 7);
    dev.gen = gen;
    let mut p = pane_of(dev, None, Page::Performance);
    let (tx, rx) = std::sync::mpsc::channel();
    p.jobs = Some(tx.clone());
    p.idle = Some(rx);
    (p, tx)
}

/// The window opens with three devices: only the one it opens on is
/// read. The others ask their device for nothing, whatever happens to
/// their links, until they are shown. Once every connected device was
/// read in full when the window opened.
#[test]
fn a_device_is_read_when_it_is_first_shown() {
    let queued = |p: &Pane| {
        let rx = p.idle.as_ref().expect("the worker has not started");
        rx.try_recv().is_ok()
    };
    let (mut p, _tx) = unshown_pane(1);
    p.load();
    assert!(!p.loading && !queued(&p));
    // A cable is plugged in: the pane follows, and still reads nothing.
    let v = relinked(&p, 2);
    assert!(p.relink(v));
    assert!(!p.loading && !queued(&p));
    assert!(p.view.is_none() && p.load_error.is_none());
    // Shown: the window starts its worker (which takes the channel's
    // end), and the device is read under the generation it has now.
    let rx = p.idle.take().unwrap();
    p.load();
    assert!(p.loading);
    assert!(matches!(rx.try_recv(), Ok((2, super::Job::Load))));
    assert!(rx.try_recv().is_err());
    // From then on its links are followed at once, as before.
    let info = p.dev.info.unwrap();
    assert!(p.load_done(2, Some(2), Ok(Box::new(view_of(info).unwrap()))));
    let v = relinked(&p, 3);
    assert!(p.relink(v));
    assert!(matches!(rx.try_recv(), Ok((3, super::Job::Load))));
}

/// A card's summary with every item it has.
fn summary_line(p: &Pane, dev: &devices::View) -> Option<String> {
    let items = side::summary(p, dev);
    (!items.is_empty()).then(|| items.join(side::ITEM_GAP))
}

/// The card of a device not shown yet says what the tray last read of
/// it; once it was read for the window, what that read says.
#[test]
fn an_unread_device_card_shows_what_the_tray_read() {
    let (mut p, _tx) = unshown_pane(1);
    let mut dev = p.dev.clone();
    assert_eq!(summary_line(&p, &dev), None);
    dev.snapshot.polling = Some(1000);
    assert_eq!(summary_line(&p, &dev).as_deref(), Some("1000 Hz"));
    dev.snapshot.stages = Some(rzproto::DpiStages {
        active: 2,
        stages: vec![
            rzproto::Dpi { x: 800, y: 800 },
            rzproto::Dpi { x: 1600, y: 1600 },
        ],
    });
    assert_eq!(
        summary_line(&p, &dev).as_deref(),
        Some("1600 DPI · 1000 Hz")
    );
    // Being read: nothing, as before, then the window's own read (the
    // fake's: no stage active, no rate).
    let _rx = p.idle.take();
    assert_eq!(summary_line(&p, &dev), None);
    let info = p.dev.info.unwrap();
    let mut view = view_of(info).unwrap();
    view.polling.hz = Some(8000);
    view.dpi.stages = None;
    p.view = Some(view);
    assert_eq!(summary_line(&p, &dev).as_deref(), Some("8000 Hz"));

    // A brightness is shown for a device with one LED region only: with
    // several, the read may name another one's.
    let lit = |regions: usize| {
        catalog::all()
            .find(|i| {
                let q = Quick::of(i);
                let named = crate::model::lighting::quick_named(i.caps).is_some();
                q.brightness.is_some() && !q.dpi && q.polling.is_none() && named == (regions > 1)
            })
            .expect("a lit device")
    };
    let level = crate::i18n::light_level(40);
    for (regions, want) in [(1, Some(level.as_str())), (2, None)] {
        let mut dev = dev_of(lit(regions), 3);
        dev.snapshot.brightness = Some(40);
        let mut p = pane_of(dev.clone(), None, Page::Lighting);
        let (_tx, rx) = std::sync::mpsc::channel();
        p.idle = Some(rx);
        assert_eq!(summary_line(&p, &dev).as_deref(), want, "{regions}");
    }
}

/// What a load of the window says of the tray's quick settings is what
/// the tray's own read gets from the same device: asked here as
/// `devices`' read asks them, of the two verified devices on each of
/// their links and of the entry with the most capabilities in each
/// category. Only then may the tray take them from the load instead of
/// reading the device again.
#[test]
fn a_load_says_what_the_trays_read_would() {
    use crate::devices::QuickRead;
    use rzproto::cap;

    // The fake echoes requests; a polling rate needs a real answer (8000 Hz).
    let session = |info: &'static DeviceInfo| {
        let frame = info.p25().map_or(P25Frame::STANDARD, |(f, _, _)| f);
        let fake = FakeDevice::new(frame);
        fake.answer(0x00, 0xc0, &[1, 1]);
        Session::with_io(info, info.link, Box::new(fake)).ok()
    };
    let verified = [
        rzproto::PID_WIRED,
        rzproto::PID_DONGLE,
        rzproto::KBD_PID_WIRED,
        rzproto::KBD_PID_DONGLE,
    ];
    let mut entries: Vec<&'static DeviceInfo> = verified
        .iter()
        .map(|&pid| catalog::by_pid(pid).unwrap())
        .collect();
    entries.extend(devices());
    let mut taken = Vec::new();
    for info in entries {
        let Some(view) = session(info).and_then(|mut s| io::load(&mut s).ok()) else {
            continue;
        };
        let Some(read) = QuickRead::of(&view) else {
            continue;
        };
        let mut s = session(info).unwrap();
        let s = &mut s;
        let q = Quick::of(info);
        let mut tray = QuickRead::default();
        if q.dpi {
            tray.stages = cap::dpi::stages(s).ok();
        }
        if q.polling.is_some() {
            tray.polling = cap::polling::rate(s).ok();
        }
        if let Some(region) = q.brightness {
            tray.brightness = crate::model::lighting::quick_brightness(s, region).ok();
        }
        if q.game_mode {
            tray.game_mode = cap::gamemode::game_mode(s).ok();
        }
        if q.perf.is_some() {
            tray.perf_mode = cap::thermal::perf(s).ok().map(|p| p.mode());
        }
        if q.sidetone {
            tray.sidetone = cap::audio::switch(s, cap::audio::Switch::Sidetone).ok();
        }
        if q.volume.is_some() {
            tray.volume = cap::audio::level(s, cap::audio::Level::Volume).ok();
        }
        assert_eq!(read, tray, "{} ({:04x})", info.name, info.pid);
        taken.push(info.pid);
    }
    // The mouse's stage table and rate, the keyboard's brightness and
    // game mode: all there, so neither is read again by the tray.
    for pid in verified {
        assert!(taken.contains(&pid), "{pid:04x} is read again by the tray");
    }
    let mouse = session(catalog::by_pid(rzproto::PID_DONGLE).unwrap())
        .and_then(|mut s| io::load(&mut s).ok())
        .unwrap();
    let read = QuickRead::of(&mouse).unwrap();
    assert!(read.stages.is_some() && read.polling.is_some());
    // A setting the load did not get is not made up: the tray reads.
    let mut refused = mouse.clone();
    refused.polling.hz = None;
    assert_eq!(QuickRead::of(&refused), None);
}

/// A card's summary shows whole items only: the ones that fit, from the
/// first, and no part of the next.
#[test]
fn a_summary_drops_the_items_that_do_not_fit() {
    let items: Vec<String> = ["800 DPI", "1000 Hz", "70 %", "Spectrum"]
        .map(String::from)
        .to_vec();
    let line = |room: usize| side::whole_items(&items, |s| s.chars().count() <= room);
    assert_eq!(line(100), "800 DPI · 1000 Hz · 70 % · Spectrum");
    assert_eq!(line(34), "800 DPI · 1000 Hz · 70 %");
    assert_eq!(line(24), "800 DPI · 1000 Hz · 70 %");
    assert_eq!(line(23), "800 DPI · 1000 Hz");
    assert_eq!(line(17), "800 DPI · 1000 Hz");
    assert_eq!(line(16), "800 DPI");
    // The first one whatever the room: the card cuts it off itself.
    assert_eq!(line(3), "800 DPI");
    assert_eq!(side::whole_items(&[], |_| true), "");

    // On a card: a mouse's DPI, rate, brightness and effect do not all
    // fit beside its battery; what shows is some of them, whole.
    let p = test_painter(96);
    let room = SIDE - 20 - 72;
    let shown = side::whole_items(&items, |s| p.text_width(s, 12, 400) <= room);
    assert!(p.text_width(&shown, 12, 400) <= room, "{shown}");
    assert!(items.join(side::ITEM_GAP).starts_with(&shown));
    assert!(shown == "800 DPI" || shown.ends_with("Hz") || shown.ends_with('%'));
}

/// The sidebar tells a dock, a lighting kit and a cooler from each other
/// and from a device it has no icon for.
#[test]
fn accessories_have_icons_of_their_own() {
    let any = side::category_glyph(Some(Category::Other));
    assert_eq!(side::category_glyph(None), any);
    assert_eq!(side::category_glyph(Some(Category::Chair)), any);
    let own = [
        Category::Dock,
        Category::LightingKit,
        Category::Cooler,
        Category::FanController,
        Category::Laptop,
        Category::Mouse,
        Category::Keyboard,
    ]
    .map(|c| side::category_glyph(Some(c)));
    for (i, a) in own.iter().enumerate() {
        assert_ne!(*a, any);
        assert!(!own[i + 1..].contains(a), "{a:?} twice");
    }
}

/// A mouse with DPI stages, and its settings as the fake answers them.
fn staged_mouse() -> (&'static DeviceInfo, DeviceView) {
    catalog::all()
        .filter(|i| i.category == Category::Mouse)
        .find_map(|i| {
            let v = view_of(i)?;
            let l = v.dpi.limits?;
            (!l.single && l.stages >= 3 && pages::pages(i).contains(&Page::Performance))
                .then_some((i, v))
        })
        .expect("a mouse with DPI stages")
}

/// Every stage's tile has its cross whether the pointer is on it or not
/// (none on an only stage, which stays), inside the tile and on top of
/// it; at the device's limit the add tile takes no click.
#[test]
fn stages_show_their_cross_and_the_add_tile_stops_at_the_limit() {
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let (info, mut view) = staged_mouse();
    let max = view.dpi.limits.unwrap().stages as usize;
    let dev = dev_of(info, 1);
    let views = vec![dev.clone()];
    for n in 1..=max {
        view.dpi.stages = Some(rzproto::DpiStages {
            active: 1,
            stages: vec![rzproto::Dpi { x: 800, y: 800 }; n],
        });
        let s = state_of(
            pane_of(dev.clone(), Some(view.clone()), Page::Performance),
            theme,
        );
        for size in SIZES {
            // Laid out with the pointer nowhere.
            let l = lay_out(&s, &views, size);
            let at = |hit: Hit| l.targets.iter().position(|(_, h)| *h == hit);
            for i in 0..n {
                let what = format!("stage {} of {n} at {}", i + 1, size.0);
                let tile = at(Hit::Stage(i)).unwrap_or_else(|| panic!("{what}: no tile"));
                match at(Hit::RemoveStage(i)) {
                    Some(cross) => {
                        assert!(n > 1, "{what}: the only stage has a cross");
                        // Hit-tested last to first: the cross wins.
                        assert!(cross > tile, "{what}: the cross is under its tile");
                        let (t, x) = (l.targets[tile].0, l.targets[cross].0);
                        assert!(
                            x.left >= t.left
                                && x.right <= t.right
                                && x.top >= t.top
                                && x.bottom <= t.bottom,
                            "{what}: {x:?} outside {t:?}"
                        );
                    }
                    None => assert_eq!(n, 1, "{what}: no cross"),
                }
            }
            assert_eq!(at(Hit::AddStage).is_some(), n < max, "{n} of {max}");
        }
    }
}

/// Only the profiles that can be switched to take a click: not the one in
/// use, not an empty slot.
#[test]
fn only_saved_profiles_take_a_click() {
    let theme = Theme {
        dark: false,
        accent: crate::gfx::Color(0xd77800),
    };
    let (info, mut view) = catalog::all()
        .filter(|i| pages::pages(i).contains(&Page::Performance))
        .find_map(|i| {
            let v = view_of(i)?;
            (v.profiles.slots >= 4).then_some((i, v))
        })
        .expect("a device with onboard profiles");
    view.profiles.active = Some(2);
    view.profiles.filled = Some(vec![1, 2, 4]);
    let dev = dev_of(info, 1);
    let views = vec![dev.clone()];
    let s = state_of(pane_of(dev, Some(view), Page::Performance), theme);
    for size in SIZES {
        let l = lay_out(&s, &views, size);
        let mut slots: Vec<usize> = l
            .targets
            .iter()
            .filter_map(|(_, h)| match h {
                Hit::Profile(i) => Some(*i),
                _ => None,
            })
            .collect();
        slots.sort_unstable();
        assert_eq!(slots, [0, 3], "at {}", size.0);
    }
}

/// The header's tooltips name the keys the window takes for what they
/// say, in both languages, and show where a pointer on their button
/// makes the window draw anew: under the buttons, above the page.
#[test]
fn header_tooltips_name_the_real_shortcuts() {
    use crate::i18n::{EN, PL};
    use crate::model::{shortcut, Shortcut};
    assert_eq!(shortcut(0x5a, true, false, false), Some(Shortcut::Undo));
    assert_eq!(shortcut(0x59, true, false, false), Some(Shortcut::Redo));
    assert_eq!(shortcut(0x74, false, false, false), Some(Shortcut::Reload));
    for text in [&EN, &PL] {
        assert!(text.tip_undo.ends_with("(Ctrl+Z)"), "{}", text.tip_undo);
        assert!(text.tip_redo.ends_with("(Ctrl+Y)"), "{}", text.tip_redo);
        assert!(text.tip_refresh.ends_with("(F5)"), "{}", text.tip_refresh);
    }
    let p = test_painter(96);
    for hit in [Hit::Undo, Hit::Redo, Hit::Refresh] {
        let reach = super::tip_reach(hit).expect("a tooltip");
        assert!(reach.top >= 52 && reach.bottom <= CLIP_TOP, "{reach:?}");
        for text in [&EN, &PL] {
            for tip in [text.tip_undo, text.tip_redo, text.tip_refresh] {
                let w = p.text_width(tip, 12, 400) + 18;
                assert!(w <= reach.right - reach.left, "{tip:?} is {w} wide");
            }
        }
    }
    // Nothing else reaches past its click target.
    assert_eq!(super::tip_reach(Hit::AddStage), None);
    assert_eq!(super::tip_reach(Hit::Nav(0)), None);
}

/// One device's page, laid out in the default window.
fn lay_page(info: &'static DeviceInfo, view: DeviceView, page: Page) -> Laid {
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let dev = dev_of(info, 1);
    let s = state_of(pane_of(dev.clone(), Some(view), page), theme);
    lay_out(&s, &[dev], (960, 700))
}

/// The card of the Power & device page ends under what the device is,
/// however many rows that takes: what is under the card starts there.
#[test]
fn the_power_card_ends_under_what_the_device_is() {
    for pid in [0x0532, 0x02cf, 0x02b3] {
        let info = catalog::by_pid(pid).unwrap();
        let view = view_of(info).unwrap();
        let id = &view.identity;
        let read = [id.firmware.is_some(), id.serial.is_some()];
        let read = read.iter().filter(|r| **r).count() as i32;
        assert!(read > 0, "{pid:04x}");
        let mut bare = view.clone();
        bare.identity.firmware = None;
        bare.identity.serial = None;
        let full = lay_page(info, view, Page::Power).page_end;
        let bare = lay_page(info, bare, Page::Power).page_end;
        assert_eq!(full - bare, 28 * read, "{pid:04x}");
    }
}

/// The header and the sidebar call the Accessory page by what the device
/// has on it, and Power & device just Device where there is no battery
/// and nothing to set.
#[test]
fn pages_are_named_after_what_the_device_has() {
    use crate::i18n::{self, Lang};
    let _lang = i18n::lock_lang();
    let title = |pid: u16, page: Page, battery: bool| {
        let info = catalog::by_pid(pid).unwrap();
        let mut dev = dev_of(info, 1);
        dev.quick.battery = battery;
        super::page_title(Some(&pane_of(dev, None, page)), page)
    };
    let accessory = [
        (0x00a4, "Dock", "Stacja dokująca"),
        (0x0f3c, "Fans", "Wentylatory"),
        (0x0f66, "Haptics", "Haptyka"),
        (0x0f1f, "ARGB ports", "Porty ARGB"),
        (0x0f35, "Cooling", "Chłodzenie"),
    ];
    for (pid, en, pl) in accessory {
        assert_eq!(title(pid, Page::Accessory, false), en, "{pid:04x}");
        i18n::set(Lang::Pl);
        assert_eq!(title(pid, Page::Accessory, false), pl, "{pid:04x}");
        i18n::set(Lang::En);
    }
    // A camera, a speaker and a wired keyboard: nothing but what they are.
    for pid in [0x0e05, 0x0532, 0x02cf] {
        assert_eq!(title(pid, Page::Power, false), "Device", "{pid:04x}");
        // With a battery the page has its card: the name stays.
        assert_eq!(title(pid, Page::Power, true), "Power & device");
    }
    // A mouse with power settings, with or without a battery read.
    for battery in [false, true] {
        assert_eq!(title(0x00e2, Page::Power, battery), "Power & device");
    }
    // The other pages, and a page with no device, keep their names.
    assert_eq!(title(0x00e2, Page::Scroll, false), "Scroll");
    assert_eq!(title(0x02b3, Page::Screen, false), "Screen & dial");
    assert_eq!(super::page_title(None, Page::Accessory), "Accessory");
    assert_eq!(super::page_title(None, Page::Power), "Power & device");
    i18n::set(Lang::Pl);
    assert_eq!(title(0x0e05, Page::Power, false), "Urządzenie");
    assert_eq!(title(0x02b3, Page::Screen, false), "Ekran i pokrętło");
}

/// The Information card: under the settings' card, a row for each thing
/// the device reported, none when it reported nothing.
#[test]
fn what_a_device_only_reports_is_in_a_card_under_its_settings() {
    let info = catalog::by_pid(0x00e2).expect("the Basilisk V4 Pro");
    let mut view = view_of(info).unwrap();
    assert!(view.scroll.mode.is_some(), "the wheel was not read");
    let mut end = |acceleration, reel| {
        view.scroll.acceleration_level = acceleration;
        view.scroll.smart_reel_level = reel;
        lay_page(info, view.clone(), Page::Scroll).page_end
    };
    let (none, one, two) = (end(None, None), end(Some(3), None), end(Some(3), Some(2)));
    // 12 under the settings, the head, a row, the room under it.
    assert_eq!(one - none, 12 + 64 + 28 + 10);
    assert_eq!(two - one, 28);
    // The switches' own rows do not change with it.
    let switches = |l: &Laid| {
        l.targets
            .iter()
            .filter(|(_, h)| matches!(h, Hit::Scroll(_)))
            .count()
    };
    view.scroll.acceleration_level = None;
    let bare = lay_page(info, view.clone(), Page::Scroll);
    view.scroll.acceleration_level = Some(3);
    let full = lay_page(info, view.clone(), Page::Scroll);
    assert!(switches(&bare) > 0);
    assert_eq!(switches(&bare), switches(&full));
}

/// The time the Information cards say is that of the read the window
/// makes anyway (when a device is shown, or on Refresh): a read that
/// failed, or one dropped, leaves it.
#[test]
fn the_cards_say_when_the_page_was_last_read_whole() {
    use super::sections::info;
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let (mut p, rx) = linked_pane(1);
    let info_of = p.dev.info.unwrap();
    p.view = None;
    assert_eq!(p.read_at, 0);
    p.load();
    assert!(matches!(rx.try_recv(), Ok((1, super::Job::Load))));
    assert!(p.load_done(1, Some(1), Ok(Box::new(view_of(info_of).unwrap()))));
    assert!(p.read_at > 1_700_000_000, "{}", p.read_at);
    // No job but the load was asked for: the time is its own.
    assert!(rx.try_recv().is_err());
    // A refresh that fails keeps the view, and the time it was read.
    p.read_at = 14 * 3600 + 5 * 60;
    p.load();
    assert!(!p.load_done(1, Some(1), Err("no answer".into())));
    assert_eq!(p.read_at, 14 * 3600 + 5 * 60);
    // One of another generation is dropped.
    assert!(!p.load_done(1, Some(2), Ok(Box::new(view_of(info_of).unwrap()))));
    assert_eq!(p.read_at, 14 * 3600 + 5 * 60);
    let mut s = state_of(p, theme);
    #[cfg(not(windows))]
    assert_eq!(info::clock(&s).as_deref(), Some("1 Jan, 14:05"));
    assert!(info::clock(&s).is_some());
    // Before a read there is no time to say.
    s.panes[0].read_at = 0;
    assert_eq!(info::clock(&s), None);
}

/// The fans' table: a row for each fan, taller by its slider only while
/// the fan runs at a fixed speed, by a note in a mode the window does
/// not set.
#[test]
fn a_fan_shows_its_slider_only_at_a_fixed_speed() {
    use super::sections::fans::FansHit;
    use crate::model::accessory::AccValue;
    use rzproto::cap::fans::FanSetting;
    let info = catalog::by_pid(0x0f3c).expect("the PWM PC Fan Controller");
    let mut view = view_of(info).unwrap();
    let fans: Vec<u8> = view.accessory.fans.rows.iter().map(|r| r.fan).collect();
    assert_eq!(fans.len(), 8);
    let preset = view.accessory.fans.params.unwrap().presets[0].id;
    for row in view.accessory.fans.rows.iter_mut() {
        row.setting = Some(FanSetting::Preset(preset));
    }
    let sliders = |l: &Laid| -> Vec<u8> {
        l.fields
            .iter()
            .filter_map(|(_, v)| match v {
                super::Value::Acc(AccValue::FanDuty(fan)) => Some(*fan),
                _ => None,
            })
            .collect()
    };
    let modes = |l: &Laid| {
        l.targets
            .iter()
            .filter(|(_, h)| matches!(h, Hit::Fans(_)))
            .count()
    };
    let presets = lay_page(info, view.clone(), Page::Accessory);
    assert!(sliders(&presets).is_empty());
    // Every fan has its modes, but for the one it is in.
    let choices = view.accessory.fans.choices().len();
    assert_eq!(modes(&presets), 8 * (choices - 1));

    view.accessory.fans.rows[1].setting = Some(FanSetting::Duty(60));
    let fixed = lay_page(info, view.clone(), Page::Accessory);
    assert_eq!(sliders(&fixed), [fans[1]]);
    assert_eq!(fixed.page_end - presets.page_end, 40);
    assert_eq!(modes(&fixed), modes(&presets));
    // The slider is in its fan's row: under the second fan's modes, over
    // the third's.
    let (field, _) = fixed.fields[0];
    let mode_of = |fan: u8| {
        let of_fan = |h: &Hit| matches!(h, Hit::Fans(FansHit::Choice(f, _)) if *f == fan);
        let (r, _) = fixed.targets.iter().find(|(_, h)| of_fan(h)).unwrap();
        *r
    };
    assert!(field.top >= mode_of(fans[1]).bottom && field.bottom <= mode_of(fans[2]).top);

    // A mode the window has no name for: a line under the modes, none
    // of them lit, no slider.
    view.accessory.fans.rows[1].setting = Some(FanSetting::Other(9));
    let other = lay_page(info, view.clone(), Page::Accessory);
    assert!(sliders(&other).is_empty());
    assert_eq!(other.page_end - presets.page_end, 22);
    assert_eq!(modes(&other), modes(&presets) + 1);

    // A fan whose setting was not read has no row: its measured speed
    // is in the Information card under the table.
    assert!(view.accessory.fans.speed(fans[1]).is_some());
    view.accessory.fans.rows[1].setting = None;
    let seven = lay_page(info, view.clone(), Page::Accessory);
    assert_eq!(seven.page_end - presets.page_end, 12 + 64 + 28 + 10 - 48);
    // Without a speed either, nothing is left of it.
    view.accessory.fans.speeds = None;
    let bare = lay_page(info, view, Page::Accessory);
    assert_eq!(presets.page_end - bare.page_end, 48);
}

/// A keyboard's game mode is a card under its keys: the switch alone on
/// the BlackWidow V3 Pro, with the locks where the firmware holds them.
/// Its Lighting page has no game mode then.
#[test]
fn a_keyboards_game_mode_is_under_its_keys() {
    use rzproto::cap::gamemode::Selection;
    let count = |l: &Laid, lock: bool| {
        l.targets
            .iter()
            .filter(|(_, h)| match h {
                Hit::GameMode => !lock,
                Hit::GameLock(_) => lock,
                _ => false,
            })
            .count()
    };
    for pid in [rzproto::KBD_PID_WIRED, 0x02d1] {
        let info = catalog::by_pid(pid).unwrap();
        let mut view = view_of(info).unwrap();
        view.game_mode = Some(true);
        if pages::has_selection(info) {
            // The Win key and Alt+Tab locked, Alt+F4 not.
            view.game_locks.slot = Some(1);
            view.game_locks.selection = Some(Selection { sel: 0x07, ext: 0 });
        }
        let keys = lay_page(info, view.clone(), Page::Keys);
        let lighting = lay_page(info, view.clone(), Page::Lighting);
        assert_eq!(count(&keys, false), 1, "{pid:04x}");
        assert_eq!(count(&lighting, false), 0, "{pid:04x}");
        assert_eq!(count(&lighting, true), 0, "{pid:04x}");
        let locks = &view.game_locks;
        let want = if pages::has_selection(info) && locks.selection.is_some() {
            locks.options().len()
        } else {
            0
        };
        assert_eq!(count(&keys, true), want, "{pid:04x}");
        // Alt+Tab and Alt+F4 at least, where the keyboard holds them.
        assert_eq!(want >= 2, pid == 0x02d1, "{pid:04x}");
        // Not read: no card, and the keys' own targets stay.
        view.game_mode = None;
        view.game_locks.selection = None;
        let unread = lay_page(info, view, Page::Keys);
        assert_eq!(count(&unread, false) + count(&unread, true), 0);
        assert!(unread.page_end < keys.page_end);
    }
}

/// The note on a setting no unit has confirmed goes after the title, or
/// under the row's text: the row then grows with it, so the plate keeps
/// its distance from the next row's line.
#[test]
fn the_untested_note_keeps_clear_of_the_next_row() {
    use super::sections::info;
    let p = test_painter(96);
    let ui = Ui {
        p: &p,
        c: colors(Theme {
            dark: true,
            accent: crate::gfx::Color(0xd77800),
        }),
        hover: None,
        targets: Vec::new(),
        fields: Vec::new(),
        clip_top: 0,
        page_end: 0,
    };
    use super::widgets::{controls_left, CONTROL_END};
    super::RIGHT.with(|r| r.set(super::WIDTH - 24));
    let x = controls_left();
    let (_, short) = info::untested_item(&ui, 100, "Fan", "Off.", true, true);
    let long = "word ".repeat(40);
    let (_, end) = info::untested_item(
        &ui,
        100,
        "A title as long as the whole column of the row",
        &long,
        true,
        true,
    );
    // Short title: badge beside it, description starts at 136 and is 16 high.
    assert_eq!(short, 58);
    // Long title: badge below the independently measured title block;
    // the description follows its 18-pixel plate and six-pixel gap.
    let width = x - 24 - (super::L + 20) - 2;
    let title_lines = p
        .text_lines(
            "A title as long as the whole column of the row",
            crate::gfx::rect(0, 0, width, 0),
            14,
            600,
        )
        .max(1);
    let desc_lines = p
        .text_lines(&long, crate::gfx::rect(0, 0, width, 0), 12, 400)
        .max(1);
    assert_eq!(end, 46 + title_lines * 20 + desc_lines * 16);
    assert_eq!(ui.row(CONTROL_END.max(end)), (end + 16).max(72));
}

/// A fan table keeps its field below the wrapped modes and
/// the next fan below that field, in the measured page too.
#[test]
fn fan_modes_keep_the_slider_and_the_next_fan_below() {
    use super::sections::fans::FansHit;
    use crate::i18n::{self, Lang};
    use crate::model::accessory::AccValue;
    use rzproto::cap::fans::FanSetting;
    let _lang = i18n::lock_lang();
    i18n::set(Lang::En);
    let info = catalog::by_pid(0x0f3c).unwrap();
    let mut view = view_of(info).unwrap();
    let fans: Vec<u8> = view.accessory.fans.rows.iter().map(|r| r.fan).collect();
    view.accessory.fans.rows[0].setting = Some(FanSetting::Duty(60));
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let dev = dev_of(info, 1);
    let s = state_of(pane_of(dev.clone(), Some(view), Page::Accessory), theme);
    let laid = lay_out(&s, &[dev], (800, 700));
    let modes: Vec<_> = laid
        .targets
        .iter()
        .filter_map(|(r, h)| {
            matches!(h, Hit::Fans(FansHit::Choice(f, _)) if *f == fans[0]).then_some(*r)
        })
        .collect();
    let top = modes.iter().map(|r| r.top).min().unwrap();
    let bottom = modes.iter().map(|r| r.bottom).max().unwrap();
    assert!(bottom - top > 32, "modes wrap to two rows");
    let field = laid
        .fields
        .iter()
        .find(|(_, v)| *v == super::Value::Acc(AccValue::FanDuty(fans[0])))
        .unwrap()
        .0;
    assert!(field.top >= bottom, "the slider stays below all modes");
    let next = laid
        .targets
        .iter()
        .filter_map(|(r, h)| {
            matches!(h, Hit::Fans(FansHit::Choice(f, _)) if *f == fans[1]).then_some(r.top)
        })
        .min()
        .unwrap();
    assert!(next > field.bottom, "the next fan stays below the slider");
    assert!(laid.page_end >= next, "the card grows with its table");
}

/// A mouse with four DPI stages, on Performance.
fn four_stages() -> (State, rzproto::DpiStages) {
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let (info, mut view) = staged_mouse();
    let table = rzproto::DpiStages {
        active: 2,
        stages: [400, 800, 1600, 3200]
            .map(|d| rzproto::Dpi { x: d, y: d })
            .to_vec(),
    };
    view.dpi.stages = Some(table.clone());
    let pane = pane_of(dev_of(info, 1), Some(view), Page::Performance);
    (state_of(pane, theme), table)
}

/// The stages the selected device's view holds.
fn stages_of(s: &State) -> rzproto::DpiStages {
    let view = s.pane().and_then(|p| p.view.as_ref());
    view.and_then(|v| v.dpi.stages.clone()).expect("stages")
}

/// A click on a stage's cross removes nothing: the tile asks, under the
/// stage's name and DPI, which keep their room. The second click removes
/// the stage, and Ctrl+Z brings it back.
#[test]
fn a_stage_goes_with_the_second_click_on_its_cross() {
    use crate::model::dpi::DpiEdit;
    use crate::model::{shortcut, Change, Shortcut};
    let (mut s, table) = four_stages();
    let views = vec![s.panes[0].dev.clone()];
    let sizes = [(LAYOUT_MIN_WIDTH, 600), SIZES[0], SIZES[1]];
    let of = |l: &Laid, hit: Hit| -> Vec<Rect> {
        let own = l.targets.iter().filter(|(_, h)| *h == hit);
        own.map(|(r, _)| *r).collect()
    };
    let at_rest: Vec<Laid> = sizes.iter().map(|&z| lay_out(&s, &views, z)).collect();

    assert_eq!(s.panes[0].cross_clicked(2), None);
    assert_eq!(s.panes[0].remove_asked, Some(2));
    assert_eq!(stages_of(&s), table, "the first click removed a stage");
    for (rest, &size) in at_rest.iter().zip(&sizes) {
        let l = lay_out(&s, &views, size);
        let what = format!("at {}", size.0);
        let tile = of(&l, Hit::Stage(2))[0];
        // The cross where it was, so the stage's name ends where it did,
        // and the question under the DPI, inside the tile.
        let asks = of(&l, Hit::RemoveStage(2));
        assert_eq!(asks.len(), 2, "{what}: {asks:?}");
        assert!(asks.contains(&of(rest, Hit::RemoveStage(2))[0]), "{what}");
        let ask = asks.iter().max_by_key(|r| r.top).unwrap();
        assert!(
            ask.top >= tile.top + 48
                && ask.bottom <= tile.bottom
                && ask.left >= tile.left
                && ask.right <= tile.right,
            "{what}: {ask:?} in {tile:?}"
        );
        // Wide enough for its word.
        let p = test_painter(96);
        for word in [&crate::i18n::EN, &crate::i18n::PL].map(|t| t.dpi_remove_confirm) {
            let w = p.text_width(word, 11, 600);
            assert!(w <= ask.right - ask.left, "{what}: {word:?} is {w}");
        }
        // The other tiles ask nothing.
        for i in [0, 1, 3] {
            assert_eq!(of(&l, Hit::RemoveStage(i)).len(), 1, "{what}: stage {i}");
        }
    }

    let without = s.panes[0].cross_clicked(2).expect("the second click");
    assert_eq!(s.panes[0].remove_asked, None);
    assert_eq!(
        without.stages.iter().map(|d| d.x).collect::<Vec<_>>(),
        [400, 800, 3200]
    );
    // Written as the window writes a change, and undone as Ctrl+Z does.
    let Pane { history, view, .. } = &mut s.panes[0];
    let view = view.as_mut().unwrap();
    let change = Change::Dpi(DpiEdit::Stages(without.clone()));
    assert!(history.apply(view, change).is_some());
    assert_eq!(view.dpi.stages.as_ref(), Some(&without));
    assert_eq!(shortcut(0x5a, true, false, false), Some(Shortcut::Undo));
    let back = history.undo(view).expect("something to undo");
    assert_eq!(back.change, Change::Dpi(DpiEdit::Stages(table.clone())));
    assert_eq!(stages_of(&s), table);
}

/// What a stage's tile asks after a click on its cross is taken back by
/// Esc (which then closes nothing), by the pointer leaving the tile and
/// by a click anywhere else; the next click on the cross asks again and
/// removes nothing.
#[test]
fn the_question_on_a_stage_can_be_taken_back() {
    type Way = (&'static str, fn(&mut State) -> bool);
    let takes: [Way; 8] = [
        ("Esc", |s| s.unask()),
        ("the pointer off the window", |s| s.pointer_unasks(None)),
        ("the pointer on another tile", |s| {
            s.pointer_unasks(Some(Hit::Stage(0)))
        }),
        ("the pointer on another cross", |s| {
            s.pointer_unasks(Some(Hit::RemoveStage(2)))
        }),
        ("the pointer on a slider", |s| {
            s.pointer_unasks(Some(Hit::Slider(super::Value::DpiX)))
        }),
        ("a click on its tile", |s| s.click_unasks(Hit::Stage(1))),
        ("a click on the add tile", |s| s.click_unasks(Hit::AddStage)),
        ("a click on a page", |s| s.click_unasks(Hit::Nav(0))),
    ];
    for (what, take) in takes {
        let (mut s, table) = four_stages();
        assert_eq!(s.panes[0].cross_clicked(1), None, "{what}");
        assert!(take(&mut s), "{what} took nothing back");
        assert_eq!(s.panes[0].remove_asked, None, "{what}");
        // Nothing left to take back: Esc would close the window now.
        assert!(!s.unask(), "{what}");
        assert_eq!(s.panes[0].cross_clicked(1), None, "{what}: removed");
        assert_eq!(stages_of(&s), table, "{what}");
    }
    // On the tile that asks, and on its question, the pointer leaves it
    // asked; a click on a cross is that cross's to answer.
    let keeps: [Way; 3] = [
        ("the pointer on its tile", |s| {
            s.pointer_unasks(Some(Hit::Stage(1)))
        }),
        ("the pointer on its question", |s| {
            s.pointer_unasks(Some(Hit::RemoveStage(1)))
        }),
        ("a click on a cross", |s| {
            s.click_unasks(Hit::RemoveStage(1))
        }),
    ];
    for (what, keep) in keeps {
        let (mut s, _) = four_stages();
        assert_eq!(s.panes[0].cross_clicked(1), None, "{what}");
        assert!(!keep(&mut s), "{what} took it back");
        assert_eq!(s.panes[0].remove_asked, Some(1), "{what}");
    }
    // Another stage's cross asks about that stage instead.
    let (mut s, table) = four_stages();
    assert_eq!(s.panes[0].cross_clicked(1), None);
    assert_eq!(s.panes[0].cross_clicked(3), None);
    assert_eq!(s.panes[0].remove_asked, Some(3));
    assert_eq!(stages_of(&s), table);
    // With nothing asked there is nothing to take back.
    let (mut s, _) = four_stages();
    assert!(!s.unask() && !s.pointer_unasks(None) && !s.click_unasks(Hit::AddStage));
}

/// The header says "Saved" only once the device confirmed a write: "Read"
/// after a read alone, "Not saved" after a write that failed, "Read"
/// again after a read on request. What one device's header says is not
/// another's.
#[test]
fn the_header_says_saved_only_after_a_confirmed_write() {
    use super::{status, status_text, Job, Status};
    use crate::i18n::{self, Lang};
    use crate::model::polling::PollingEdit;
    use crate::model::profiles::ProfileEdit;
    use crate::model::{Change, Write};
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let _lang = i18n::lock_lang();
    i18n::set(Lang::En);
    let (mut p, rx) = linked_pane(1);
    let info = p.dev.info.unwrap();
    p.view.as_mut().unwrap().polling.hz = Some(1000);
    let mut s = state_of(p, theme);
    let says = |s: &State| (status(s), status_text(s, status(s)));
    assert_eq!(says(&s), (Status::Read, "Read from mouse"));

    // A change, as the window makes one: applied to the view and sent.
    let change = |s: &mut State, hz: u16| -> Write {
        let Pane { history, view, .. } = &mut s.panes[0];
        let w = history.apply(view.as_mut().unwrap(), Change::Polling(PollingEdit(hz)));
        s.panes[0].pending += 1;
        s.panes[0].error = None;
        s.panes[0].device_error = None;
        w.expect("a change")
    };
    // The device's answer to it, as the window takes one.
    let answer = |s: &mut State, w: &Write, result: Result<(), &str>| -> bool {
        let p = &mut s.panes[0];
        p.pending -= 1;
        p.written(w, result.map(|()| None).map_err(String::from))
    };
    // The read on its way ends.
    let read = |s: &mut State| {
        let fresh = Box::new(view_of(info).unwrap());
        assert!(s.panes[0].load_done(1, Some(1), Ok(fresh)));
        s.panes[0].refreshed = false;
    };

    let w = change(&mut s, 125);
    assert_eq!(status(&s), Status::Saving);
    // The tray shows the polling rate: it reads the device again.
    assert!(answer(&mut s, &w, Ok(())));
    assert_eq!(says(&s), (Status::Saved, "Saved to mouse"));
    assert!(rx.try_recv().is_err(), "a confirmed write reads nothing");

    // Refresh: read, whatever was saved before. The read the header
    // says is the one the Information cards give the time of.
    s.panes[0].read_at = 1;
    s.panes[0].refresh();
    assert!(matches!(rx.try_recv(), Ok((1, Job::Load))));
    assert_eq!(status(&s), Status::Reading);
    assert_eq!(s.panes[0].read_at, 1);
    read(&mut s);
    assert_eq!(says(&s), (Status::Read, "Read from mouse"));
    assert!(s.panes[0].read_at > 1_700_000_000);

    // A write the device refuses: the old value shows again, nothing
    // can be undone, and the device is read again.
    s.panes[0].view.as_mut().unwrap().polling.hz = Some(1000);
    let w = change(&mut s, 500);
    assert!(answer(&mut s, &w, Ok(())));
    assert_eq!(status(&s), Status::Saved);
    let w = change(&mut s, 125);
    assert!(!answer(&mut s, &w, Err("no answer")));
    let p = &s.panes[0];
    assert_eq!(p.view.as_ref().unwrap().polling.hz, Some(500));
    assert!(!p.history.can_undo() && !p.saved);
    assert_eq!(p.device_error.as_deref(), Some("Not saved: no answer"));
    assert!(matches!(rx.try_recv(), Ok((1, Job::Load))));
    assert_eq!(status(&s), Status::Reading);
    // That read, which nobody asked for, leaves the failure said.
    read(&mut s);
    assert_eq!(says(&s), (Status::NotSaved, "Not saved"));
    // The next write that the device confirms is saved.
    s.panes[0].view.as_mut().unwrap().polling.hz = Some(1000);
    let w = change(&mut s, 125);
    assert!(answer(&mut s, &w, Ok(())));
    assert_eq!(says(&s), (Status::Saved, "Saved to mouse"));

    // A read the window makes for itself after a write (another profile
    // has other settings) does not take the save back.
    let profile = Change::Profile(ProfileEdit(2));
    let w = Write {
        change: profile.clone(),
        before: profile,
    };
    s.panes[0].pending += 1;
    assert!(!answer(&mut s, &w, Ok(())));
    assert!(matches!(rx.try_recv(), Ok((1, Job::Load))));
    read(&mut s);
    assert_eq!(status(&s), Status::Saved);

    // Another device was only read, whatever the first one saved; the
    // first one's save is still its own.
    let keyboard = catalog::all()
        .filter(|i| i.category == Category::Keyboard)
        .find_map(|i| Some((i, view_of(i)?)))
        .expect("a keyboard");
    let mut dev = dev_of(keyboard.0, 8);
    dev.key.nth = 1;
    let (mouse, other) = (s.panes[0].key, dev.key);
    s.panes.push(pane_of(dev, Some(keyboard.1), Page::Lighting));
    s.selected = Some(other);
    assert_eq!(says(&s), (Status::Read, "Read from keyboard"));
    s.selected = Some(mouse);
    assert_eq!(says(&s), (Status::Saved, "Saved to mouse"));

    // Other links may be another unit's: nothing of it was saved.
    let v = relinked(&s.panes[0], 2);
    assert!(s.panes[0].relink(v));
    assert!(matches!(rx.try_recv(), Ok((2, Job::Load))));
    assert_eq!(status(&s), Status::Reading);
    let fresh = Box::new(view_of(info).unwrap());
    assert!(s.panes[0].load_done(2, Some(2), Ok(fresh)));
    assert_eq!(says(&s), (Status::Read, "Read from mouse"));

    // A camera keeps nothing: a write to it is applied; and without a
    // view there is nothing to say of a device.
    let camera = catalog::all()
        .find(|i| devices::is_camera(i))
        .expect("a camera");
    let mut cam = pane_of(dev_of(camera, 9), None, Page::Camera);
    cam.saved = true;
    let s = state_of(cam, theme);
    assert_eq!(says(&s), (Status::NotConnected, "Not connected"));
    assert_eq!(status_text(&s, Status::Saved), "Applied");
    assert_eq!(status_text(&s, Status::Read), "Read from device");
    i18n::set(Lang::Pl);
    assert_eq!(status_text(&s, Status::Saved), "Zastosowano");
    assert_eq!(status_text(&s, Status::Read), "Odczytano z urządzenia");
}

#[test]
fn outside_volume_is_neither_a_window_read_nor_a_window_write() {
    use super::{snapshot::snapshot_changed, status, status_text, Status};
    use crate::i18n::{self, Lang};
    use crate::model::audio::AudioEdit;
    use crate::model::{Change, Write};
    let _lang = i18n::lock_lang();
    i18n::set(Lang::En);
    let info = catalog::all()
        .find(|i| {
            i.category == Category::Speaker && view_of(i).is_some_and(|v| v.audio.volume.is_some())
        })
        .unwrap();
    for saved in [false, true] {
        let mut pane = pane_of(dev_of(info, 1), view_of(info), Page::Audio);
        pane.saved = saved;
        pane.read_at = 123;
        let before = pane.view.as_ref().unwrap().audio.volume.unwrap();
        let level = if before == 50 { 25 } else { 50 };
        let mut s = state_of(
            pane,
            Theme {
                dark: true,
                accent: crate::gfx::Color(0xd77800),
            },
        );
        let snap = Snapshot {
            gen: s.panes[0].dev.gen,
            volume: Some(level),
            ..Snapshot::default()
        };
        s.panes[0].pending = 1;
        snapshot_changed(&mut s.panes[0], &snap);
        assert_eq!(s.panes[0].view.as_ref().unwrap().audio.volume, Some(before));
        s.panes[0].pending = 0;
        let mut stale = snap.clone();
        stale.gen += 1;
        snapshot_changed(&mut s.panes[0], &stale);
        assert_eq!(s.panes[0].view.as_ref().unwrap().audio.volume, Some(before));
        snapshot_changed(&mut s.panes[0], &snap);
        assert_eq!(s.panes[0].view.as_ref().unwrap().audio.volume, Some(level));
        assert_eq!(s.panes[0].read_at, 123);
        assert!(!s.panes[0].saved && !s.panes[0].history.can_undo());
        assert_eq!(status(&s), Status::Outside);
        assert_eq!(status_text(&s, status(&s)), "Changed outside this window");
        // An unchanged notification must not turn it into a read.
        snapshot_changed(&mut s.panes[0], &snap);
        assert_eq!(status(&s), Status::Outside);
        let change = Change::Audio(AudioEdit::Level(rzproto::cap::audio::Level::Volume, before));
        let w = Write {
            change: change.clone(),
            before: change,
        };
        let pane = &mut s.panes[0];
        let write = pane
            .history
            .apply(pane.view.as_mut().unwrap(), w.change.clone())
            .unwrap();
        let refresh = pane.written(&write, Ok(None));
        assert!(
            refresh,
            "job_done must request refresh_key after a speaker volume write"
        );
        assert_eq!(status(&s), Status::Saved);
        // Model the refresh ordered by job_done, then a battery notification
        // retaining its volume. Without refresh the tray still holds level.
        let tray = Snapshot {
            volume: Some(if refresh { before } else { level }),
            ..snap
        };
        snapshot_changed(&mut s.panes[0], &tray);
        snapshot_changed(&mut s.panes[0], &tray);
        assert_eq!(s.panes[0].view.as_ref().unwrap().audio.volume, Some(before));
        assert!(s.panes[0].history.can_undo());
        assert_eq!(status(&s), Status::Saved);
        assert!(!s.panes[0].outside);
        s.panes[0].refreshed = true;
        let gen = s.panes[0].dev.gen;
        assert!(s.panes[0].load_done(gen, Some(gen), Ok(Box::new(view_of(info).unwrap()))));
        assert_eq!(status(&s), Status::Read);
    }
}

#[test]
fn sidebar_shortens_charging_only_when_the_connection_does_not_fit() {
    use crate::i18n::{self, Lang};
    use rzproto::{Battery, Link};
    let _lang = i18n::lock_lang();
    for (lang, full, short) in [
        (Lang::En, "Wireless · charging", "Wireless"),
        (Lang::Pl, "Bezprzewodowo · ładowanie", "Bezprzewodowo"),
    ] {
        i18n::set(lang);
        let mut dev = dev_of(catalog::by_pid(rzproto::PID_DONGLE).unwrap(), 1);
        dev.snapshot.answered = true;
        dev.snapshot.link = Some(Link::Dongle);
        dev.snapshot.battery = Some(Battery {
            percent: 50,
            charging: true,
        });
        assert_eq!(side::card_connection_status(&dev, |_| true), full);
        assert_eq!(side::card_connection_status(&dev, |s| s == short), short);
        dev.snapshot.battery.as_mut().unwrap().charging = false;
        assert_eq!(side::card_connection_status(&dev, |_| false), short);
    }
}

#[test]
fn laptop_card_height_is_stable_before_and_after_read() {
    let info = catalog::all()
        .find(|i| {
            i.category == Category::Laptop
                && view_of(i).is_some_and(|v| !v.lighting.regions.is_empty())
        })
        .unwrap();
    let dev = dev_of(info, 1);
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let mut s = state_of(pane_of(dev, None, Page::Laptop), theme);
    let before = side::card_height(&s, &s.panes[0]);
    s.panes[0].view = view_of(info);
    assert!(!side::summary(&s.panes[0], &s.panes[0].dev).is_empty());
    assert_eq!(before, 80);
    assert_eq!(side::card_height(&s, &s.panes[0]), before);
}

#[test]
fn polling_tiles_and_bottom_follow_the_wrapped_description() {
    use crate::i18n::{self, Lang};
    let _lang = i18n::lock_lang();
    let info = catalog::by_pid(0x00e5).unwrap();
    let mut view = view_of(info).unwrap();
    view.polling.hz = Some(1000);
    let dev = dev_of(info, 1);
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let s = state_of(pane_of(dev, Some(view.clone()), Page::Performance), theme);
    let p = test_painter(96);
    for lang in [Lang::Pl, Lang::En] {
        i18n::set(lang);
        let mut positions = Vec::new();
        for width in [800, 1400] {
            super::RIGHT.with(|r| r.set(width - 24));
            let mut ui = Ui {
                p: &p,
                c: colors(theme),
                hover: None,
                targets: Vec::new(),
                fields: Vec::new(),
                clip_top: 0,
                page_end: 0,
            };
            let lines = ui.wrapped_lines(
                i18n::t().polling_desc,
                12,
                400,
                super::right() - super::L - 42,
            );
            let bottom = super::sections::polling::draw(&mut ui, &s, &view, 100);
            let tile = ui
                .targets
                .iter()
                .find(|(_, h)| *h == Hit::Poll(0))
                .unwrap()
                .0;
            assert_eq!(tile.top, 148 + 16 * lines);
            assert!(tile.top >= 138 + 16 * lines + 10);
            positions.push((lines, tile.top, bottom));
        }
        let delta = 16 * (positions[0].0 - positions[1].0);
        assert!(delta > 0);
        assert_eq!(positions[0].1 - positions[1].1, delta);
        assert_eq!(positions[0].2 - positions[1].2, delta);
    }
}

#[test]
fn a_video_only_camera_uses_a_name_only_sidebar_card() {
    let info = catalog::all()
        .find(|i| i.category == Category::Camera)
        .unwrap();
    let mut dev = dev_of(info, 1);
    dev.usable = false;
    dev.snapshot = Snapshot::default();
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let s = state_of(pane_of(dev.clone(), None, Page::Camera), theme);
    assert_eq!(side::connection_status(&dev), "");
    let laid = lay_out(&s, &[dev], (800, 700));
    let card = laid
        .targets
        .iter()
        .find(|(_, h)| *h == Hit::Device(0))
        .unwrap()
        .0;
    assert_eq!(card.bottom - card.top, 48);
}

#[test]
fn read_header_and_retry_band_follow_state_and_scroll() {
    let _guard = crate::i18n::lock_lang();
    let (p, _rx) = linked_pane(1);
    let theme = Theme {
        dark: false,
        accent: crate::gfx::Color(0),
    };
    let mut s = state_of(p, theme);
    for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Pl] {
        crate::i18n::set(lang);
        let local = |utc: i64| {
            #[cfg(windows)]
            {
                utc + i64::from(crate::platform::utc_offset(utc))
            }
            #[cfg(not(windows))]
            {
                utc
            }
        };
        let today = local(crate::history::now()).div_euclid(86400) * 86400 + 21 * 3600 + 20 * 60;
        for (at, en, pl) in [
            (today, "Read 21:20", "Odczytano 21:20"),
            (1794000000, "Read 6 Nov, 21:20", "Odczytano 6 lis, 21:20"),
        ] {
            s.panes[0].read_at = at - (local(at) - at);
            let expected = if lang == crate::i18n::Lang::En {
                en
            } else {
                pl
            };
            assert_eq!(super::header_status_text(&s, super::Status::Read), expected);
            let painter = test_painter(96);
            let mut ui = Ui {
                p: &painter,
                c: colors(s.theme),
                hover: None,
                targets: vec![],
                fields: vec![],
                clip_top: 0,
                page_end: 0,
            };
            lay_out(&s, &[s.panes[0].dev.clone()], (800, 900));
            crate::gfx::take_drawn();
            super::draw_header(&mut ui, &s);
            let drawn = crate::gfx::take_drawn();
            assert!(drawn
                .iter()
                .any(|d| matches!(d, crate::gfx::Drawn::Text(t,_,_) if t == expected)));
            assert!(!drawn
                .iter()
                .any(|d| matches!(d, crate::gfx::Drawn::Ellipse(_, _))));
        }
        s.panes[0].saved = true;
        assert_eq!(super::status(&s), super::Status::Saved);
        crate::gfx::take_drawn();
        lay_out(&s, &[s.panes[0].dev.clone()], (800, 900));
        assert!(crate::gfx::take_drawn().iter().any(|d| matches!(d, crate::gfx::Drawn::Ellipse(r,Some(c)) if r.top == 33 && *c == colors(s.theme).good)));
        s.panes[0].load_done(1, Some(1), Err("word ".repeat(50)));
        assert_eq!(super::status(&s), super::Status::NotSaved);
        let views = vec![s.panes[0].dev.clone()];
        let first = lay_out(&s, &views, (800, 900));
        let retries: Vec<_> = first
            .targets
            .iter()
            .filter(|(r, h)| *h == Hit::Refresh && r.top >= super::TOP)
            .collect();
        assert_eq!(retries.len(), 1);
        let r = retries[0].0;
        s.scroll = 20;
        let second = lay_out(&s, &views, (800, 900));
        assert!(second
            .targets
            .iter()
            .any(|(next, h)| *h == Hit::Refresh && next.top == r.top - 20));
        s.scroll = 0;
        s.panes[0].device_error = None;
        s.panes[0].saved = false;
    }
}

#[test]
fn performance_tiles_and_restore_label_fit_at_800_in_both_languages() {
    let _guard = crate::i18n::lock_lang();
    let painter = test_painter(96);
    let info = catalog::by_pid(0x00e2).unwrap();
    let view = view_of(info).unwrap();
    let dev = dev_of(info, 1);
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0),
    };
    for lang in [crate::i18n::Lang::Pl, crate::i18n::Lang::En] {
        crate::i18n::set(lang);
        let mut s = state_of(
            pane_of(dev.clone(), Some(view.clone()), Page::Performance),
            theme,
        );
        let laid = lay_out(&s, std::slice::from_ref(&dev), (800, 900));
        for (r, h) in &laid.targets {
            if let Hit::Stage(i) = h {
                assert!(
                    painter.text_width(&crate::i18n::stage(i + 1), 11, 600)
                        <= r.right - r.left - 40
                );
            }
        }
        s.panes[0].page = Page::Buttons;
        s.panes[0].view.as_mut().unwrap().buttons.set_read(
            rzproto::Layer::Normal,
            rzproto::Button::LEFT,
            Some(rzproto::Action::Disabled),
        );
        let laid = lay_out(&s, std::slice::from_ref(&dev), (800, 900));
        let r = laid
            .targets
            .iter()
            .find(|(_, h)| *h == Hit::RestoreButtons)
            .unwrap()
            .0;
        assert!(r.right - r.left >= painter.text_width(&crate::i18n::restore_all(1), 13, 400) + 20);
        assert!(r.left >= super::L + 220);
        for (other, h) in &laid.targets {
            if matches!(h, Hit::Layer(_)) {
                assert!(!overlap(&r, other));
            }
        }
        s.panes[0].view = None;
        s.panes[0].load_error = Some("No answer".into());
        let failed = lay_out(&s, std::slice::from_ref(&dev), (800, 900));
        assert_eq!(
            failed
                .targets
                .iter()
                .filter(|(r, h)| *h == Hit::Refresh && r.top >= super::TOP)
                .count(),
            1
        );
    }
}

/// A stateful mouse fake: each button keeps its own assignment; fail the
/// second write once, after the first has really been acknowledged.
struct ButtonDevice {
    fake: FakeDevice,
    values: std::collections::HashMap<u8, Vec<u8>>,
    writes: usize,
    fail_second: bool,
}
impl rzproto::FeatureIo for ButtonDevice {
    fn set_feature(&mut self, buf: &[u8]) -> std::io::Result<()> {
        if buf[7] == 2 {
            let id = buf[10];
            if buf[8] == 0x0c {
                self.writes += 1;
                let fail = self.fail_second && self.writes == 2;
                self.fake.status(2, 0x0c, if fail { 3 } else { 2 });
                if !fail {
                    self.values.insert(id, buf[9..19].to_vec());
                }
            } else if buf[8] == 0x8c {
                self.fake.answer(
                    2,
                    0x8c,
                    self.values
                        .get(&id)
                        .map_or(&[1, id, 0, 0, 0, 0, 0, 0, 0, 0], Vec::as_slice),
                );
            }
        }
        rzproto::FeatureIo::set_feature(&mut self.fake, buf)
    }
    fn get_feature(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
        rzproto::FeatureIo::get_feature(&mut self.fake, buf)
    }
}
fn button_session(fail_second: bool) -> (Session, FakeDevice) {
    let info = catalog::by_pid(rzproto::PID_WIRED).unwrap();
    let fake = FakeDevice::new(P25Frame::STANDARD);
    let io = ButtonDevice {
        fake: fake.clone(),
        values: Default::default(),
        writes: 0,
        fail_second,
    };
    (
        Session::with_io(info, info.link, Box::new(io)).unwrap(),
        fake,
    )
}

#[test]
fn failed_button_restore_clears_history_and_rereads_partial_device_state() {
    use crate::model::{buttons::ButtonEdit, Change};
    use rzproto::{Action, Button, Layer};
    let (mut session, fake) = button_session(true);
    let (mut p, rx) = linked_pane(1);
    p.view = Some(io::load(&mut session).unwrap());
    let edits = [Button::LEFT, Button::RIGHT, Button::FORWARD]
        .into_iter()
        .map(|button| ButtonEdit {
            button,
            layer: Layer::Normal,
            action: Action::DoubleClick,
        })
        .collect();
    let mut w = p
        .history
        .apply(p.view.as_mut().unwrap(), Change::Buttons(edits))
        .unwrap();
    fake.clear_log();
    let result = io::write_pending(&mut session, &mut w).map_err(|e| e.to_string());
    assert!(result.is_err());
    assert_eq!(
        fake.sent()
            .iter()
            .filter(|r| r.class == 2 && r.id == 0x0c)
            .map(|r| r.args[1])
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert!(!p.written(&w, result));
    assert!(!p.history.can_undo() && !p.history.can_redo());
    assert!(matches!(rx.try_recv(), Ok((1, super::Job::Load))));
    for failed_read in [true, false] {
        let result = if failed_read {
            Err("read failed too".into())
        } else {
            io::load(&mut session)
                .map(Box::new)
                .map_err(|e| e.to_string())
        };
        p.load_done(1, Some(1), result);
        let actual = &p.view.as_ref().unwrap().buttons;
        assert_eq!(
            actual.get(Layer::Normal, Button::LEFT),
            Some(&Action::DoubleClick)
        );
        assert_eq!(
            actual.get(Layer::Normal, Button::RIGHT),
            Some(&Action::Disabled)
        );
        assert_eq!(
            actual.get(Layer::Normal, Button::FORWARD),
            Some(&Action::Disabled)
        );
    }
}

#[test]
fn grouped_button_write_undo_redo_send_exact_ordered_frames() {
    use crate::model::{buttons::ButtonEdit, Change};
    use rzproto::{Action, Button, Layer};
    let (mut session, fake) = button_session(false);
    let mut v = io::load(&mut session).unwrap();
    let mut history = History::default();
    let change = Change::Buttons(
        [1, 2, 5]
            .into_iter()
            .map(|id| ButtonEdit {
                button: Button(id),
                layer: Layer::Normal,
                action: Action::DoubleClick,
            })
            .collect(),
    );
    let mut write = history.apply(&mut v, change).unwrap();
    let expected = |double: bool| {
        [1, 2, 5]
            .map(|id| {
                if double {
                    vec![1, id, 0, 11, 1, 1, 0, 0, 0, 0]
                } else {
                    vec![1, id, 0, 0, 0, 0, 0, 0, 0, 0]
                }
            })
            .to_vec()
    };
    let check = |session: &mut Session, w: &mut crate::model::Write, want| {
        fake.clear_log();
        io::write_pending(session, w).unwrap();
        let sent = fake.sent();
        assert_eq!(
            sent.iter()
                .filter(|r| r.class == 2 && r.id == 0x0c)
                .map(|r| r.data().to_vec())
                .collect::<Vec<_>>(),
            want
        );
        assert_eq!(
            sent.iter().map(|r| (r.class, r.id)).collect::<Vec<_>>(),
            vec![(2, 12), (2, 12), (2, 12)]
        );
    };
    check(&mut session, &mut write, expected(true));
    let mut undo = history.undo(&mut v).unwrap();
    assert!(!history.can_undo());
    check(&mut session, &mut undo, expected(false));
    let mut redo = history.redo(&mut v).unwrap();
    assert!(!history.can_redo());
    check(&mut session, &mut redo, expected(true));
    let (mut session, fake) = button_session(true);
    io::load(&mut session).unwrap();
    fake.clear_log();
    assert!(io::write_pending(&mut session, &mut write).is_err());
    assert_eq!(
        fake.sent()
            .iter()
            .map(|r| (r.class, r.id, r.args[1]))
            .collect::<Vec<_>>(),
        vec![(2, 12, 1), (2, 12, 2)]
    );
}

#[test]
fn validation_stays_in_header_without_retry_or_history_loss() {
    let _lang = crate::i18n::lock_lang();
    let (p, rx) = linked_pane(1);
    let mut s = state_of(
        p,
        Theme {
            dark: true,
            accent: crate::gfx::Color(0),
        },
    );
    let p = &mut s.panes[0];
    let v = p.view.as_mut().unwrap();
    p.history
        .apply(
            v,
            crate::model::Change::Button(crate::model::buttons::ButtonEdit {
                button: rzproto::Button::LEFT,
                layer: rzproto::Layer::Normal,
                action: rzproto::Action::DoubleClick,
            }),
        )
        .unwrap();
    for scroll in [0, 300] {
        s.scroll = scroll;
        assert_eq!(super::typed_number(&mut s, "abc"), None);
        crate::gfx::take_drawn();
        let laid = lay_out(&s, &[s.panes[0].dev.clone()], (800, 900));
        let drawn = crate::gfx::take_drawn();
        assert!(drawn.iter().any(|d| matches!(d, crate::gfx::Drawn::Text(text,r,c) if text == &crate::i18n::not_a_number("abc") && r.top == 56 && *c == colors(s.theme).bad)));
        assert!(!laid
            .targets
            .iter()
            .any(|(r, h)| *h == Hit::Refresh && r.top >= super::TOP));
        assert!(s.panes[0].history.can_undo());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn profile_note_is_drawn_once_before_the_first_saved_card() {
    let _lang = crate::i18n::lock_lang();
    let info = catalog::by_pid(0x00e2).unwrap();
    let mut s = state_of(
        pane_of(dev_of(info, 1), view_of(info), Page::Performance),
        Theme {
            dark: true,
            accent: crate::gfx::Color(0),
        },
    );
    s.panes[0].view.as_mut().unwrap().polling.hz = Some(1000);
    let painter = test_painter(96);
    let mut ui = Ui {
        p: &painter,
        c: colors(s.theme),
        hover: None,
        targets: vec![],
        fields: vec![],
        clip_top: 0,
        page_end: 0,
    };
    crate::gfx::take_drawn();
    super::sections::draw_page(&mut ui, &s, &s.panes[0], s.panes[0].view.as_ref().unwrap());
    let drawn = crate::gfx::take_drawn();
    let notes: Vec<_> = drawn
        .iter()
        .filter_map(|d| match d {
            crate::gfx::Drawn::Text(text, r, _) if text == crate::i18n::t().profiles_note => {
                Some(*r)
            }
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].top, super::TOP);
    assert!(drawn.iter().any(|d| matches!(d, crate::gfx::Drawn::Text(text,r,_) if text == crate::i18n::t().dpi_stages && r.top > notes[0].bottom)));
}

#[test]
fn failed_group_restores_each_unwritten_button_unless_edited_again() {
    use crate::model::{buttons::ButtonEdit, Change, Edit};
    use rzproto::{Action, Button, Layer};
    for later in [Button::LEFT, Button::RIGHT, Button::FORWARD] {
        let (mut session, _) = button_session(true);
        let (mut p, rx) = linked_pane(1);
        p.view = Some(io::load(&mut session).unwrap());
        let edits = [Button::LEFT, Button::RIGHT, Button::FORWARD]
            .into_iter()
            .map(|button| ButtonEdit {
                button,
                layer: Layer::Normal,
                action: Action::DoubleClick,
            })
            .collect();
        let mut w = p
            .history
            .apply(p.view.as_mut().unwrap(), Change::Buttons(edits))
            .unwrap();
        // A later user edit arrives while this group is in flight.
        Change::Button(ButtonEdit {
            button: later,
            layer: Layer::Normal,
            action: Action::Mouse(rzproto::MouseButton::Middle),
        })
        .apply(p.view.as_mut().unwrap());
        let result = io::write_pending(&mut session, &mut w).map_err(|e| e.to_string());
        assert!(result.is_err());
        assert!(!p.written(&w, result));
        assert!(matches!(rx.try_recv(), Ok((1, super::Job::Load))));
        p.load_done(1, Some(1), Err("read failed too".into()));
        for button in [Button::LEFT, Button::RIGHT, Button::FORWARD] {
            let expected = if button == later {
                Action::Mouse(rzproto::MouseButton::Middle)
            } else if button == Button::LEFT {
                Action::DoubleClick
            } else {
                Action::Disabled
            };
            assert_eq!(
                p.view.as_ref().unwrap().buttons.get(Layer::Normal, button),
                Some(&expected)
            );
        }
    }
}

#[test]
fn both_buttons_pages_explain_tile_marks_with_matching_dots() {
    use crate::gfx::Drawn;
    use crate::i18n::{self, Lang};
    let _lang = i18n::lock_lang();
    for category in [Category::Mouse, Category::Controller] {
        let info = catalog::all()
            .filter(|i| i.category == category)
            .find(|i| {
                pages::pages(i).contains(&Page::Buttons)
                    && view_of(i).is_some_and(|v| v.buttons.any_read())
            })
            .unwrap();
        let mut view = view_of(info).unwrap();
        view.buttons.actions[0][0] = Some(rzproto::Action::DoubleClick);
        for lang in [Lang::En, Lang::Pl] {
            i18n::set(lang);
            for dark in [true, false] {
                let theme = Theme {
                    dark,
                    accent: crate::gfx::Color(0xd77800),
                };
                let dev = dev_of(info, 1);
                let s = state_of(
                    pane_of(dev.clone(), Some(view.clone()), Page::Buttons),
                    theme,
                );
                for width in [800, 1400] {
                    crate::gfx::take_drawn();
                    let laid = lay_out(&s, std::slice::from_ref(&dev), (width, 900));
                    let drawn = crate::gfx::take_drawn();
                    let legend = drawn
                        .iter()
                        .find_map(|d| match d {
                            Drawn::Text(text, r, _) if text == i18n::t().changed_legend => Some(*r),
                            _ => None,
                        })
                        .expect("changed legend");
                    let tile = laid
                        .targets
                        .iter()
                        .rev()
                        .find(|(_, h)| *h == Hit::Button(0))
                        .unwrap()
                        .0;
                    let dot = |r: Rect| {
                        drawn
                            .iter()
                            .find_map(|d| match d {
                                Drawn::Ellipse(dot, Some(color))
                                    if dot.left >= r.left
                                        && dot.right <= r.right
                                        && dot.top >= r.top
                                        && dot.bottom <= r.bottom =>
                                {
                                    Some((*dot, *color))
                                }
                                _ => None,
                            })
                            .expect("accent dot")
                    };
                    let (mark, color) = dot(tile);
                    let (legend_dot, legend_color) = dot(crate::gfx::rect(
                        legend.left - 12,
                        legend.top,
                        legend.left,
                        legend.bottom,
                    ));
                    assert_eq!(
                        (mark.right - mark.left, mark.bottom - mark.top, color),
                        (6, 6, colors(theme).accent)
                    );
                    assert_eq!(
                        (
                            legend_dot.right - legend_dot.left,
                            legend_dot.bottom - legend_dot.top,
                            legend_color
                        ),
                        (6, 6, color)
                    );
                }
            }
        }
    }
}

/// Exercise the actual two-pass page renderer for every demo device/page.
/// Check named render expectations and agreement between final passes.
#[test]
fn narrow_demo_cards_stack_only_for_long_descriptions() {
    // The simulator replaces process-wide enumeration: keep it out of other tests.
    #[cfg(feature = "demo")]
    {
        const CHILD: &str = "RZ_NARROW_LAYOUT_TEST";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "settings::tests::narrow_demo_cards_stack_only_for_long_descriptions",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        rzproto::demo::start(rzproto::demo::ALL_PAGES).unwrap();
    }

    use crate::i18n::{self, Lang};
    let _lang = i18n::lock_lang();
    let theme = Theme {
        dark: true,
        accent: crate::gfx::Color(0xd77800),
    };
    let mut count = 0;
    for lang in [Lang::En, Lang::Pl] {
        i18n::set(lang);
        for pid in DEMO_PIDS {
            let info = catalog::all().find(|i| i.pid == pid).expect("demo device");
            let dev = dev_of(info, 1);
            let views = vec![dev.clone()];
            for page in pages::pages(info).into_iter().chain([Page::App]) {
                let view = {
                    #[cfg(not(feature = "demo"))]
                    {
                        let mut view = view_of(info);
                        if info.category == Category::Camera {
                            let mut v = DeviceView::new(info);
                            v.camera.controls = rzproto::cap::camera::Control::ALL
                                .iter()
                                .map(|&control| crate::model::camera::ControlView {
                                    control,
                                    range: rzproto::io::ks::Range {
                                        min: 0,
                                        max: 255,
                                        step: 1,
                                        default: Some(128),
                                        settable: true,
                                    },
                                    state: rzproto::cap::camera::State {
                                        value: 128,
                                        auto: false,
                                        can_auto: false,
                                    },
                                })
                                .collect();
                            view = Some(v);
                        }
                        view
                    }
                    #[cfg(feature = "demo")]
                    {
                        let found = rzproto::enumerate()
                            .unwrap()
                            .into_iter()
                            .find(|f| f.pid == pid)
                            .unwrap();
                        Some(if info.category == Category::Camera {
                            let mut session =
                                rzproto::cap::camera::CameraSession::open(&found).unwrap();
                            crate::model::camera::load_view(&mut session, &|| false).unwrap()
                        } else {
                            io::load(&mut Session::open(&found).unwrap()).unwrap()
                        })
                    }
                };
                let s = state_of(pane_of(dev.clone(), view, page), theme);
                #[cfg(all(windows, feature = "demo"))]
                if matches!(page, Page::Scroll | Page::Laptop | Page::Screen) {
                    use super::sections::{oled::OledHit, scroll::ScrollHit, thermal::ThermalHit};
                    for width in [800, super::WIDTH] {
                        let laid = lay_out(&s, &views, (width, 660));
                        for kind in 0..4 {
                            let mut tops: Vec<_> = laid
                                .targets
                                .iter()
                                .filter_map(|(r, h)| {
                                    let yes = matches!(
                                        (kind, h),
                                        (0, Hit::Scroll(ScrollHit::Enabled(_)))
                                            | (1, Hit::Thermal(ThermalHit::Mode(_)))
                                            | (2, Hit::Oled(OledHit::Animation(_)))
                                            | (3, Hit::Oled(OledHit::Image(_)))
                                    );
                                    yes.then_some(r.top)
                                })
                                .collect();
                            tops.sort();
                            tops.dedup();
                            if !tops.is_empty() {
                                let expected = match kind {
                                    0 => 1,
                                    3 => {
                                        if width == 800 {
                                            1
                                        } else {
                                            2
                                        }
                                    }
                                    1 => {
                                        if width == 800 {
                                            3
                                        } else {
                                            2
                                        }
                                    }
                                    2 => 1,
                                    _ => unreachable!(),
                                };
                                assert_eq!(
                                    tops.len(),
                                    expected,
                                    "{lang:?} {page:?} {width} choice {kind}"
                                );
                            }
                        }
                    }
                }
                super::widgets::take_row_layouts();
                let _laid = lay_out(&s, &views, (800, 660));
                let rows = super::widgets::take_row_layouts();
                if matches!(
                    info.category,
                    Category::FanController | Category::LightingKit
                ) && page == Page::Accessory
                {
                    assert!(rows.iter().all(|r| !r.2), "tables never stack");
                }
                let measured: Vec<_> = rows
                    .iter()
                    .filter(|r| r.0)
                    .map(|r| (&r.1, &r.2, &r.3))
                    .collect();
                let painted: Vec<_> = rows
                    .iter()
                    .filter(|r| !r.0)
                    .map(|r| (&r.1, &r.2, &r.3))
                    .collect();
                assert_eq!(measured, painted);
                #[cfg(all(windows, feature = "demo"))]
                if lang == Lang::Pl {
                    // These named render expectations require the real Windows GDI painter.
                    let expected = match (info.name, page) {
                        ("Razer Basilisk V4 Pro", Page::Sensor | Page::Scroll | Page::Power)
                        | ("Razer Blade 16", Page::Laptop)
                        | ("Razer Wolverine V3 Pro", Page::Controller)
                        | ("Razer BlackWidow V4 Pro 75%", Page::Screen)
                        | ("Razer Kiyo Pro", Page::Camera) => Some(true),
                        (
                            "Razer Basilisk V4 Pro"
                            | "Razer Huntsman V3 Pro 8KHz"
                            | "Razer BlackWidow V4 Pro 75%"
                            | "Razer Tartarus V2 Pro"
                            | "Razer Mouse Dock Pro",
                            Page::Lighting,
                        ) => Some(false),
                        _ => None,
                    };
                    if let Some(expected) = expected {
                        assert!(!rows.is_empty(), "{} {page:?}", info.name);
                        for r in &rows {
                            let expected = if info.name == "Razer Blade 16"
                                && page == Page::Laptop
                                && r.1 == 1
                            {
                                false
                            } else {
                                expected
                            };
                            assert_eq!(r.2, expected, "{} {page:?} card {}", info.name, r.1);
                        }
                    }
                }
                count += 1;
            }
        }
    }
    assert!(count >= 100, "only {count} pages");
}

/// A real analog view, with three actuation exceptions and one rapid exception.
fn analog_state(pid: u16) -> State {
    use crate::model::analog::{PerKey, Rapid};
    let info = catalog::all().find(|i| i.pid == pid).unwrap();
    let mut v = view_of(info).unwrap();
    v.identity.layout = Some(rzproto::KbdLayout::Ansi);
    v.analog.actuation = v.analog.sets_all().then_some(150);
    let rapid = Rapid {
        on: true,
        press: 30,
        release: 30,
    };
    v.analog.rapid = v.analog.sets_all().then_some(rapid);
    let mut keys = PerKey::unread();
    for i in 0..keys.actuation.len() {
        keys.actuation[i] = Some(if i < 3 { 80 } else { 150 });
        keys.rapid[i] = Some(if i == 4 {
            Rapid { press: 50, ..rapid }
        } else {
            rapid
        });
    }
    v.analog.keys = Some(keys);
    state_of(
        pane_of(dev_of(info, 1), Some(v), Page::Analog),
        Theme {
            dark: true,
            accent: crate::gfx::Color(0xd77800),
        },
    )
}

#[test]
fn analog_question_counts_only_the_replaced_setting_and_never_applies_early() {
    use super::sections::analog::{exception_count, preview};
    use crate::model::analog::AnalogEdit;
    let mut s = analog_state(0x02a6);
    let p = &mut s.panes[0];
    let before = p.view.clone().unwrap();
    let e = AnalogEdit::Actuation {
        profile: before.analog.profile,
        all: Some(200),
        keys: vec![],
    };
    assert_eq!(exception_count(&before.analog, &e), 3);
    assert!(p.ask_analog(&e, Some(sections::analog::QuestionRow::Actuation)));
    assert_eq!(p.view.as_ref().unwrap().analog.actuation, Some(150));
    assert_eq!(preview(p).unwrap().analog.actuation, Some(200));
    assert!(!p.history.can_undo());
    assert_eq!(p.pending, 0);
    let rapid = AnalogEdit::Rapid {
        profile: 1,
        all: before.analog.rapid,
        keys: vec![],
    };
    assert_eq!(exception_count(&before.analog, &rapid), 1);
    assert_eq!(
        exception_count(
            &before.analog,
            &AnalogEdit::Continuous {
                profile: 1,
                on: true
            }
        ),
        0
    );
    p.view.as_mut().unwrap().analog.keys = None;
    assert!(!p.ask_analog(&e, Some(sections::analog::QuestionRow::Actuation)));
}

#[test]
fn analog_question_survives_pointer_and_clears_on_stale_actions() {
    use super::sections::analog::{preview, AnalogHit};
    use crate::model::analog::AnalogEdit;
    let e = AnalogEdit::Actuation {
        profile: 1,
        all: Some(200),
        keys: vec![],
    };
    let mut s = analog_state(0x02a6);
    for hit in [
        Hit::Undo,
        Hit::Redo,
        Hit::Refresh,
        Hit::Key(2),
        Hit::Device(0),
        Hit::Nav(0),
        Hit::Analog(AnalogHit::Scope(true)),
        Hit::Analog(AnalogHit::Continuous),
    ] {
        assert!(s.panes[0].ask_analog(&e, Some(sections::analog::QuestionRow::Actuation)));
        s.pointer_unasks(None);
        assert!(s.panes[0].analog_asked.is_some());
        s.click_unasks(hit);
        assert!(s.panes[0].analog_asked.is_none(), "{hit:?}");
        assert!(preview(&s.panes[0]).is_none());
        assert_eq!(s.panes[0].pending, 0);
        assert_eq!(
            s.panes[0].view.as_ref().unwrap().analog.actuation,
            Some(150)
        );
    }
    assert!(s.panes[0].ask_analog(&e, Some(sections::analog::QuestionRow::Actuation)));
    assert!(s.unask()); // Esc and keyboard undo/redo use this path.
    assert!(s.panes[0].analog_asked.is_none());
    assert!(s.panes[0].ask_analog(&e, Some(sections::analog::QuestionRow::Actuation)));
    s.panes[0].refresh();
    assert!(s.panes[0].analog_asked.is_none());
}

#[test]
fn analog_single_editor_layout_and_decimal_in_both_languages() {
    use super::sections::analog::{key_number, AnalogHit};
    use super::Value;
    use crate::i18n;
    use crate::model::analog::Slider;
    let _guard = i18n::lock_lang();
    for lang in [i18n::Lang::En, i18n::Lang::Pl] {
        i18n::set(lang);
        assert_eq!(
            key_number(150),
            if lang == i18n::Lang::Pl { "1,5" } else { "1.5" }
        );
        for pid in [0x02a6, 0x0266] {
            let mut s = analog_state(pid);
            let views = [s.panes[0].dev.clone()];
            for selected in [false, true] {
                s.panes[0].analog_has_key = selected;
                s.panes[0].analog_selected = selected;
                let laid = lay_out(&s, &views, (800, 3000));
                let hits: Vec<_> = laid.targets.iter().map(|(_, h)| *h).collect();
                let key = selected || pid == 0x0266;
                assert!(hits.contains(&Hit::Slider(Value::Analog(if key {
                    Slider::Key
                } else {
                    Slider::All
                }))));
                assert_eq!(
                    hits.contains(&Hit::Analog(AnalogHit::Scope(false))),
                    selected && pid != 0x0266
                );
                assert!(!key || !hits.contains(&Hit::Analog(AnalogHit::Continuous)));
                for (r, _) in laid.targets {
                    assert!(r.right <= 800, "{r:?}");
                }
            }
        }
    }
}

#[test]
fn analog_confirmed_and_immediate_edits_use_the_original_write_frames_and_one_history_step() {
    use crate::model::analog::AnalogEdit;
    for exceptions in [true, false] {
        let mut state = analog_state(0x02e4);
        let p = &mut state.panes[0];
        let v = p.view.as_mut().unwrap();
        v.analog.profile = 2;
        if !exceptions {
            for a in v
                .analog
                .keys
                .as_mut()
                .unwrap()
                .actuation
                .iter_mut()
                .flatten()
            {
                *a = 150;
            }
        }
        let e = AnalogEdit::Actuation {
            profile: 2,
            all: Some(150),
            keys: vec![],
        };
        // Use a changed common point, 1.5 mm, from 1.2 mm.
        v.analog.actuation = Some(120);
        for a in v
            .analog
            .keys
            .as_mut()
            .unwrap()
            .actuation
            .iter_mut()
            .flatten()
        {
            if *a == 150 {
                *a = 120;
            }
        }
        let info = v.info;
        let fake = FakeDevice::new(info.p25().unwrap().0);
        fake.remember_writes(true);
        let mut session = Session::with_io(info, info.link, Box::new(fake.clone())).unwrap();
        rzproto::cap::analog::actuation(&mut session, 2, rzproto::cap::analog::ALL_KEYS).unwrap();
        for i in 0..3 {
            let id = crate::model::keys::key_at(i).unwrap().id;
            rzproto::cap::analog::actuation(&mut session, 2, id).unwrap();
        }
        fake.clear_log();
        let immediate = sections::analog::propose(
            p,
            e,
            Hit::Slider(Value::Analog(crate::model::analog::Slider::All)),
        );
        assert_eq!(immediate.is_none(), exceptions);
        assert!(fake.sent().is_empty());
        assert!(!p.history.can_undo());
        let accepted = immediate
            .or_else(|| sections::analog::answer(p, sections::analog::AnalogHit::Replace))
            .unwrap();
        let w = p
            .history
            .apply(p.view.as_mut().unwrap(), accepted.into())
            .unwrap();
        io::write(&mut session, &w.change).unwrap();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!((sent[0].class, sent[0].id, sent[0].size), (2, 0x19, 7));
        assert_eq!(sent[0].data(), &[0, 2, 0xff, 0x59, 0x94, 0x5f, 0xfa]);
        assert_eq!((sent[1].class, sent[1].id), (2, 0x99));
        let undo = p.history.undo(p.view.as_mut().unwrap()).unwrap();
        fake.clear_log();
        io::write(&mut session, &undo.change).unwrap();
        let undo_sent = fake.sent();
        assert_eq!(undo_sent.len(), if exceptions { 8 } else { 2 });
        assert_eq!(undo_sent[0].data(), &[0, 2, 0xff, 0x46, 0x62, 0x4c, 0xc8]);
        let expected = if exceptions {
            vec![
                "02/19 [new] n=7 0002ff46624cc8",
                "02/99 [new] n=7 0002ff00000000",
                "02/19 [new] n=7 00026e2cca3330",
                "02/99 [new] n=7 00026e00000000",
                "02/19 [new] n=7 0002702cca3330",
                "02/99 [new] n=7 00027000000000",
                "02/19 [new] n=7 0002712cca3330",
                "02/99 [new] n=7 00027100000000",
            ]
        } else {
            vec![
                "02/19 [new] n=7 0002ff46624cc8",
                "02/99 [new] n=7 0002ff00000000",
            ]
        };
        assert_eq!(fake.sent_lines(), expected);
        for i in 0..3 {
            assert_eq!(
                p.view
                    .as_ref()
                    .unwrap()
                    .analog
                    .keys
                    .as_ref()
                    .unwrap()
                    .actuation(i),
                Some(if exceptions { 80 } else { 120 })
            );
        }
        assert!(!p.history.can_undo());
        assert_eq!(p.view.as_ref().unwrap().analog.actuation, Some(120));
    }
}

#[test]
fn analog_field_commit_owns_its_click_only_when_it_asks() {
    use crate::model::analog::Slider;
    use sections::analog::{propose, set_in, AnalogHit};
    for (selected, exceptions, asks) in [
        (false, true, true),
        (false, false, false),
        (true, true, false),
    ] {
        let mut s = analog_state(0x02a6);
        s.panes[0].kbd_key = 0;
        s.panes[0].analog_selected = selected;
        let slider = if selected { Slider::Key } else { Slider::All };
        if !exceptions {
            for a in s.panes[0]
                .view
                .as_mut()
                .unwrap()
                .analog
                .keys
                .as_mut()
                .unwrap()
                .actuation
                .iter_mut()
                .flatten()
            {
                *a = 150;
            }
        }
        let edit = set_in(&mut s, slider, 200).unwrap();
        let immediate = propose(&mut s.panes[0], edit, Hit::Field(Value::Analog(slider)));
        assert_eq!(s.question_opened_by_press(0), asks);
        assert_eq!(s.question_release(), asks);
        assert_eq!(immediate.is_none(), asks);
        assert_eq!(s.panes[0].pending, 0);
        assert!(!s.panes[0].history.can_undo());
        if asks {
            assert!(s.panes[0].analog_asked.is_some());
            assert!(!s.question_release());
            assert!(s.click_unasks(Hit::Analog(AnalogHit::RapidAll)));
            assert!(s.panes[0].analog_asked.is_none());
        }
    }
}

#[test]
fn analog_question_other_cancellation_paths() {
    use crate::model::analog::{AnalogEdit, Slider};
    use sections::analog::{answer, propose, set_in, AnalogHit};
    for path in 0..8 {
        let mut s = analog_state(0x02a6);
        let e = AnalogEdit::Actuation {
            profile: 1,
            all: Some(200),
            keys: vec![],
        };
        assert!(propose(&mut s.panes[0], e, Hit::Slider(Value::Analog(Slider::All))).is_none());
        match path {
            0 => {
                let p = &mut s.panes[0];
                let v = p.view.clone().unwrap();
                p.load_done(p.dev.gen, Some(p.dev.gen), Ok(Box::new(v)));
            }
            1 => {
                let mut dev = s.panes[0].dev.clone();
                dev.gen += 1;
                s.panes[0].relink(dev);
            }
            2 => {
                let p = &mut s.panes[0];
                let profile = p.view.as_ref().unwrap().analog.profile;
                let w = p
                    .history
                    .apply(
                        p.view.as_mut().unwrap(),
                        AnalogEdit::Actuation {
                            profile,
                            all: Some(100),
                            keys: vec![],
                        }
                        .into(),
                    )
                    .unwrap();
                p.written(&w, Err("failed".into()));
            }
            3 => {
                set_in(&mut s, Slider::RapidPressAll, 210);
            }
            4 => {
                s.unask();
            }
            5 => {
                s.panes[0].cross_clicked(0);
            }
            6 => {
                assert!(answer(&mut s.panes[0], AnalogHit::Cancel).is_none());
            }
            _ => {
                assert!(!s.click_unasks(Hit::Analog(AnalogHit::Scroll(true))));
                assert!(s.panes[0].analog_asked.is_some());
                continue;
            }
        }
        assert!(s.panes[0].analog_asked.is_none(), "path {path}");
    }
}

#[test]
fn analog_question_follows_each_trigger_row_and_reveals_buttons() {
    use crate::model::analog::{AnalogEdit, Rapid, Slider};
    use sections::analog::{propose, reveal, AnalogHit};
    let _guard = crate::i18n::lock_lang();
    for lang in [crate::i18n::Lang::Pl, crate::i18n::Lang::En] {
        crate::i18n::set(lang);
        for width in [960, 800] {
            for pid in [0x02a6, 0x02a7, 0x02b0, 0x02e4, 0x02cf, 0x02eb] {
                for row in 0..4 {
                    let mut s = analog_state(pid);
                    let profile = s.panes[0].view.as_ref().unwrap().analog.profile;
                    let rapid = Rapid {
                        on: row != 1,
                        press: if row == 2 { 200 } else { 30 },
                        release: if row == 3 { 200 } else { 30 },
                    };
                    let e = if row == 0 {
                        AnalogEdit::Actuation {
                            profile,
                            all: Some(200),
                            keys: vec![],
                        }
                    } else {
                        AnalogEdit::Rapid {
                            profile,
                            all: Some(rapid),
                            keys: vec![],
                        }
                    };
                    let hit = match row {
                        0 => Hit::Slider(Value::Analog(Slider::All)),
                        1 => Hit::Analog(AnalogHit::RapidAll),
                        2 => Hit::Slider(Value::Analog(Slider::RapidPressAll)),
                        _ => Hit::Slider(Value::Analog(Slider::RapidReleaseAll)),
                    };
                    assert!(propose(&mut s.panes[0], e, hit).is_none());
                    let views = [s.panes[0].dev.clone()];
                    let laid = lay_out(&s, &views, (width, 3000));
                    let replace = laid
                        .targets
                        .iter()
                        .find(|(_, h)| *h == Hit::Analog(AnalogHit::Replace))
                        .unwrap()
                        .0;
                    let control = match row {
                        0 => Hit::Field(Value::Analog(crate::model::analog::Slider::All)),
                        1 => Hit::Analog(AnalogHit::RapidAll),
                        2 => Hit::Field(Value::Analog(crate::model::analog::Slider::RapidPressAll)),
                        _ => {
                            Hit::Field(Value::Analog(crate::model::analog::Slider::RapidReleaseAll))
                        }
                    };
                    let r = laid.targets.iter().find(|(_, h)| *h == control).unwrap().0;
                    assert!(replace.top > r.bottom);
                    let next = match row {
                        0 => Hit::Analog(AnalogHit::RapidAll),
                        1 => Hit::Field(Value::Analog(crate::model::analog::Slider::RapidPressAll)),
                        2 => {
                            Hit::Field(Value::Analog(crate::model::analog::Slider::RapidReleaseAll))
                        }
                        _ => Hit::Analog(AnalogHit::Continuous),
                    };
                    if let Some((r, _)) = laid.targets.iter().find(|(_, h)| *h == next) {
                        assert!(replace.bottom < r.top);
                    }
                    reveal(&mut s, &laid.targets, 660);
                    if pid == 0x02a6 && width == 960 && lang == crate::i18n::Lang::Pl {
                        let offsets = if cfg!(windows) {
                            [0, 0, 62, 134]
                        } else {
                            [0, 0, 78, 166]
                        };
                        assert_eq!(s.scroll, offsets[row]);
                    }
                    s.scroll = 0;
                    assert!(!reveal(&mut s, &laid.targets, 660));
                    assert_eq!(s.scroll, 0);
                    // A fresh proposal reveals again; user scroll is respected until then.
                    let edit = s.panes[0].analog_asked.clone().unwrap();
                    sections::analog::propose(&mut s.panes[0], edit, hit);
                    reveal(&mut s, &laid.targets, 660);
                    let shown = lay_out(&s, &views, (width, 660));
                    let r = shown
                        .targets
                        .iter()
                        .find(|(_, h)| *h == Hit::Analog(AnalogHit::Replace))
                        .unwrap()
                        .0;
                    assert!(
                        r.bottom <= 652 && r.top >= CLIP_TOP,
                        "{pid:x} {width} row {row}: {r:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn analog_owner_edits_preview_and_return_to_real_without_writing() {
    use crate::model::analog::Slider;
    use sections::analog::{self, AnalogHit, QuestionRow};
    let mut s = analog_state(0x02a6);
    let real = s.panes[0].view.clone().unwrap();
    let e = analog::set_in(&mut s, Slider::RapidPressAll, 200).unwrap();
    assert!(analog::propose(
        &mut s.panes[0],
        e,
        Hit::Slider(Value::Analog(Slider::RapidPressAll))
    )
    .is_none());
    assert!(s.panes[0].analog_owner == Some(QuestionRow::Press));
    assert_eq!(analog::value(Slider::RapidPressAll, &s), 200);
    let e = analog::set_in(&mut s, Slider::RapidPressAll, 30).unwrap();
    assert!(analog::propose(
        &mut s.panes[0],
        e,
        Hit::Slider(Value::Analog(Slider::RapidPressAll))
    )
    .is_none());
    assert!(s.panes[0].analog_asked.is_none());
    let e = analog::toggle_all(&mut s).unwrap();
    assert!(analog::propose(&mut s.panes[0], e, Hit::Analog(AnalogHit::RapidAll)).is_none());
    assert!(!s.click_unasks(Hit::Analog(AnalogHit::RapidAll)));
    let e = analog::toggle_all(&mut s).unwrap();
    assert!(analog::propose(&mut s.panes[0], e, Hit::Analog(AnalogHit::RapidAll)).is_none());
    assert!(s.panes[0].analog_asked.is_none());
    let e = analog::set_in(&mut s, Slider::RapidPressAll, 200).unwrap();
    analog::propose(
        &mut s.panes[0],
        e,
        Hit::Slider(Value::Analog(Slider::RapidPressAll)),
    );
    let e = analog::set_in(&mut s, Slider::RapidReleaseAll, 210).unwrap();
    analog::propose(
        &mut s.panes[0],
        e,
        Hit::Slider(Value::Analog(Slider::RapidReleaseAll)),
    );
    let preview = analog::preview(&s.panes[0]).unwrap();
    assert_eq!(preview.analog.rapid.unwrap().press, 30);
    assert_eq!(preview.analog.rapid.unwrap().release, 210);
    assert_eq!(s.panes[0].view.as_ref().unwrap().analog, real.analog);
    assert_eq!(s.panes[0].pending, 0);
    assert!(!s.panes[0].history.can_undo());
}

#[test]
fn analog_cancelled_click_keeps_old_control_and_new_placement() {
    use crate::model::analog::{AnalogEdit, Slider};
    use rzproto::cap::analog::{DualKey, SnapMode, SnapPair, SnapTap};
    use sections::analog::{self, AnalogHit};
    let _guard = crate::i18n::lock_lang();
    crate::i18n::set(crate::i18n::Lang::Pl);
    for width in [960, 800] {
        for owner in [
            Slider::All,
            Slider::RapidPressAll,
            Slider::RapidReleaseAll,
            Slider::Key,
        ] {
            let mut base = analog_state(0x02a6);
            let a = &mut base.panes[0].view.as_mut().unwrap().analog;
            a.snap_tap = Some(SnapTap {
                on: true,
                pairs: vec![SnapPair {
                    first: 4,
                    second: 5,
                    mode: SnapMode::NAMES[0].1,
                }],
            });
            a.dual_key = Some(DualKey {
                on: true,
                keys: vec![4, 5],
            });
            let hit = if owner == Slider::Key {
                Hit::Analog(AnalogHit::RapidAll)
            } else {
                Hit::Slider(Value::Analog(owner))
            };
            let edit = if owner == Slider::Key {
                let a = &base.panes[0].view.as_ref().unwrap().analog;
                AnalogEdit::Rapid {
                    profile: a.profile,
                    all: Some(crate::model::analog::Rapid {
                        on: false,
                        ..a.rapid.unwrap()
                    }),
                    keys: vec![],
                }
            } else {
                analog::set_in(&mut base, owner, 200).unwrap()
            };
            let views = [base.panes[0].dev.clone()];
            let plain = lay_out(&base, &views, (width, 3000));
            analog::propose(&mut base.panes[0], edit, hit);
            let asked = lay_out(&base, &views, (width, 3000));
            let question_bottom = asked
                .targets
                .iter()
                .find(|(_, h)| *h == Hit::Analog(AnalogHit::Replace))
                .unwrap()
                .0
                .bottom;
            for dropdown in [
                AnalogHit::SnapKey(0, false),
                AnalogHit::SnapKey(0, true),
                AnalogHit::SnapMode(0),
                AnalogHit::DualKey(0),
                AnalogHit::DualKey(1),
            ] {
                assert!(asked
                    .targets
                    .iter()
                    .any(|(_, h)| *h == Hit::Analog(dropdown)));
            }
            // Every real field, dropdown, switch, segment and slider target
            // uses the old identity, even when its old point hits a new row.
            for (old, control) in &asked.targets {
                let saved = base.panes[0].analog_asked.clone();
                let (resolved, cancelled, relayout) = base.prepare_click(*control);
                assert_eq!(resolved, *control);
                assert_eq!(relayout, cancelled);
                if relayout {
                    let fresh = lay_out(&base, &views, (width, 3000));
                    if let Some((expected, _)) = plain.targets.iter().find(|(_, h)| h == control) {
                        let actual = fresh
                            .targets
                            .iter()
                            .find(|(_, h)| *h == resolved)
                            .unwrap()
                            .0;
                        assert_eq!(actual, *expected);
                        let displacement = if old.top > question_bottom { 72 } else { 0 };
                        assert_eq!(old.top, actual.top + displacement);
                        if owner == Slider::All
                            && *control == Hit::Field(Value::Analog(Slider::RapidReleaseAll))
                        {
                            let expected = if cfg!(windows) {
                                if width == 960 {
                                    674
                                } else {
                                    690
                                }
                            } else if width == 960 {
                                690
                            } else {
                                810
                            };
                            assert_eq!(actual.top, expected);
                            assert_eq!(old.top, expected + 72);
                        }
                    }
                }
                base.panes[0].analog_asked = saved;
            }
        }
    }
}

#[test]
fn analog_clamp_and_reveal_finish_in_the_same_layout() {
    use crate::model::analog::Slider;
    use sections::analog::{self, AnalogHit};
    let mut s = analog_state(0x02a6);
    let edit = analog::set_in(&mut s, Slider::All, 200).unwrap();
    analog::propose(
        &mut s.panes[0],
        edit,
        Hit::Slider(Value::Analog(Slider::All)),
    );
    s.scroll = 100;
    let targets = [(
        crate::gfx::rect(400, 620, 540, 652),
        Hit::Analog(AnalogHit::Replace),
    )];
    assert!(analog::finish_scroll(&mut s, 590, &targets, 660));
    assert_eq!(s.scroll, 100); // clamp to 50, then reveal the translated bottom 702
    assert!(!s.panes[0].analog_reveal);
    assert!(!analog::reveal(&mut s, &targets, 660));
}

#[test]
fn analog_question_reveals_once_and_consumes_replacement_press() {
    use crate::model::analog::Slider;
    use sections::analog::{self, AnalogHit};
    let mut s = analog_state(0x02a6);
    let propose = |s: &mut State, slider| {
        let e = analog::set_in(s, slider, 200).unwrap();
        analog::propose(&mut s.panes[0], e, Hit::Slider(Value::Analog(slider)));
    };
    propose(&mut s, Slider::RapidReleaseAll);
    let targets = [(
        crate::gfx::rect(400, 700, 540, 732),
        Hit::Analog(AnalogHit::Replace),
    )];
    assert!(analog::reveal(&mut s, &targets, 660));
    assert_eq!(s.scroll, 80);
    s.scroll = 0;
    assert!(!analog::reveal(&mut s, &targets, 660));
    assert_eq!(s.scroll, 0);
    let revision = s.panes[0].analog_revision;
    propose(&mut s, Slider::RapidPressAll);
    s.pressed = Some(Hit::PageBar);
    s.bar_drag = Some(10);
    assert!(s.question_opened_by_press(revision));
    assert_eq!(s.pressed, None);
    assert!(s.dragging.is_none());
    assert!(s.bar_drag.is_none());
    assert!(analog::reveal(&mut s, &targets, 660));
    assert_eq!(s.scroll, 80);
    s.question_pointer_left();
    assert!(!s.question_release());
    assert!(!s.question_opened_by_press(s.panes[0].analog_revision));
}

#[test]
fn analog_switch_preview_keeps_real_slider_targets_and_values() {
    use crate::model::analog::{Rapid, Slider};
    use sections::analog::{self, AnalogHit};
    let _guard = crate::i18n::lock_lang();
    for on in [false, true] {
        let mut s = analog_state(0x02a6);
        s.panes[0].view.as_mut().unwrap().analog.rapid = Some(Rapid {
            on,
            press: 30,
            release: 30,
        });
        let e = analog::toggle_all(&mut s).unwrap();
        assert!(analog::propose(&mut s.panes[0], e, Hit::Analog(AnalogHit::RapidAll)).is_none());
        assert_eq!(
            analog::preview(&s.panes[0])
                .unwrap()
                .analog
                .rapid
                .unwrap()
                .on,
            !on
        );
        let views = [s.panes[0].dev.clone()];
        let laid = lay_out(&s, &views, (960, 3000));
        for slider in [Slider::RapidPressAll, Slider::RapidReleaseAll] {
            assert_eq!(analog::value(slider, &s), 30);
            for hit in [
                Hit::Slider(Value::Analog(slider)),
                Hit::Field(Value::Analog(slider)),
            ] {
                assert_eq!(laid.targets.iter().any(|(_, h)| *h == hit), on);
            }
        }
        if !on {
            assert!(analog::set_in(&mut s, Slider::RapidPressAll, 200).is_none());
            assert!(analog::answer(&mut s.panes[0], AnalogHit::Replace).is_none());
        } else {
            let e = analog::set_in(&mut s, Slider::RapidPressAll, 200).unwrap();
            analog::propose(
                &mut s.panes[0],
                e,
                Hit::Slider(Value::Analog(Slider::RapidPressAll)),
            );
            assert_eq!(
                analog::answer(&mut s.panes[0], AnalogHit::Replace),
                Some(crate::model::analog::AnalogEdit::Rapid {
                    profile: 0,
                    all: Some(Rapid {
                        on: true,
                        press: 200,
                        release: 30
                    }),
                    keys: vec![],
                })
            );
        }
    }
}

#[test]
fn analog_owner_return_ignores_other_normalized_rapid_fields() {
    use crate::model::analog::{AnalogEdit, Rapid, Slider};
    use sections::analog::{self, AnalogHit};
    let mut s = analog_state(0x02a6);
    s.panes[0].view.as_mut().unwrap().analog.rapid = Some(Rapid {
        on: false,
        press: 0,
        release: 0,
    });
    for _ in 0..2 {
        let e = analog::toggle_all(&mut s).unwrap();
        assert!(analog::propose(&mut s.panes[0], e, Hit::Analog(AnalogHit::RapidAll)).is_none());
    }
    assert!(s.panes[0].analog_asked.is_none());
    assert!(analog::answer(&mut s.panes[0], AnalogHit::Replace).is_none());
    s.panes[0].view.as_mut().unwrap().analog.rapid = Some(Rapid {
        on: true,
        press: 30,
        release: 0,
    });
    let e = AnalogEdit::Rapid {
        profile: 0,
        all: Some(Rapid {
            on: true,
            press: 200,
            release: 10,
        }),
        keys: vec![],
    };
    analog::propose(
        &mut s.panes[0],
        e,
        Hit::Slider(Value::Analog(Slider::RapidPressAll)),
    );
    assert_eq!(analog::value(Slider::RapidReleaseAll, &s), 0);
    let e = AnalogEdit::Rapid {
        profile: 0,
        all: Some(Rapid {
            on: true,
            press: 30,
            release: 10,
        }),
        keys: vec![],
    };
    assert!(analog::propose(
        &mut s.panes[0],
        e,
        Hit::Field(Value::Analog(Slider::RapidPressAll))
    )
    .is_none());
    assert!(s.panes[0].analog_asked.is_none());
    assert!(analog::answer(&mut s.panes[0], AnalogHit::Replace).is_none());
    assert_eq!(s.panes[0].pending, 0);
    assert!(!s.panes[0].history.can_undo());
}

#[test]
fn analog_closed_question_clamps_to_the_current_page_end() {
    use sections::analog::{self, AnalogHit};
    let _guard = crate::i18n::lock_lang();
    let mut s = analog_state(0x02a6);
    let views = [s.panes[0].dev.clone()];
    let e = analog::set_in(&mut s, crate::model::analog::Slider::RapidReleaseAll, 200).unwrap();
    analog::propose(
        &mut s.panes[0],
        e,
        Hit::Slider(Value::Analog(crate::model::analog::Slider::RapidReleaseAll)),
    );
    let asked = lay_out(&s, &views, (800, 660));
    s.scroll = asked.page_end + 20 - 660;
    analog::answer(&mut s.panes[0], AnalogHit::Cancel);
    let closed = lay_out(&s, &views, (800, 660));
    assert!(analog::clamp_scroll(&mut s, closed.page_end, 660));
    let laid = lay_out(&s, &views, (800, 660));
    assert_eq!(laid.page_end, 640);
    assert!(!analog::clamp_scroll(&mut s, laid.page_end, 660));
}
