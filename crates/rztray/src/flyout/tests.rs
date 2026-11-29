//! Lays out the flyout for a few catalog devices with the painter of the
//! host (the null painter off Windows) and checks the layout: no panic,
//! every click target inside the flyout, none overlapping another. The
//! flyout has one width; its layout does not depend on the DPI.

use rzproto::cap::dpi::{Dpi, DpiStages};
use rzproto::catalog::{self, Category, DeviceInfo};
use rzproto::Battery;

use super::{
    brightness, draw, targets, volume, Fold, Hit, Layout, Shape, MAX_SECTIONS, MIN_ROOM, WIDTH,
};
use crate::devices::{DevKey, Quick, Snapshot, View};
use crate::gfx::{test_painter, Color, Rect, Theme};

/// The layout that never folds: the first three devices in full.
fn layout(views: Option<&[View]>) -> Layout {
    super::layout(views, Fold::Never)
}

/// The layout as the window has it, with `open` unfolded, on a screen
/// with `room` for it.
fn fitted(views: &[View], open: Option<u32>, room: i32) -> Layout {
    super::layout(Some(views), Fold::Fit { open, room })
}

/// The devices of [`devices`] that have a section, `n` of them: the same
/// ones again past the last, each with an id of its own.
fn sectioned(n: usize) -> Vec<View> {
    let infos: Vec<&'static DeviceInfo> = devices()
        .into_iter()
        .filter(|i| view_of(i, 0).in_flyout())
        .collect();
    assert!(infos.len() > MAX_SECTIONS);
    (0..n)
        .map(|i| view_of(infos[i % infos.len()], i as u32 + 1))
        .collect()
}

const THEME: Theme = Theme {
    dark: true,
    accent: Color(0xd77800),
};

/// The targets of `l` are inside it and apart from one another.
fn check_targets(l: &Layout, what: &str) {
    let t = targets(l);
    for (i, (a, _)) in t.iter().enumerate() {
        assert!(
            a.left >= 0 && a.top >= 0 && a.right <= WIDTH && a.bottom <= l.height,
            "{what}: target {a:?} outside the flyout ({WIDTH}x{})",
            l.height
        );
        assert!(
            a.left < a.right && a.top < a.bottom,
            "{what}: empty target {a:?}"
        );
        for (b, _) in &t[i + 1..] {
            assert!(!overlap(a, b), "{what}: {a:?} overlaps {b:?}");
        }
    }
}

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

/// A connected device that answered every quick setting it has.
fn view_of(info: &'static DeviceInfo, id: u32) -> View {
    let quick = Quick::of(info);
    let stages = (1..=rzproto::MAX_DPI_STAGES as u16)
        .map(|n| Dpi {
            x: n * 800,
            y: n * 800,
        })
        .collect();
    View {
        id,
        key: DevKey {
            product: info.pid,
            nth: 0,
        },
        info: Some(info),
        usable: true,
        ble: false,
        quick,
        gen: 0,
        unit: None,
        snapshot: Snapshot {
            gen: 0,
            link: Some(info.link),
            answered: true,
            battery: quick.battery.then_some(Battery {
                percent: 64,
                charging: false,
            }),
            stages: quick.dpi.then_some(DpiStages { active: 2, stages }),
            polling: quick.polling.and_then(|r| r.first().copied()),
            brightness: quick.brightness.map(|_| 50),
            game_mode: quick.game_mode.then_some(false),
            perf_mode: quick.perf.and_then(|m| m.first()).map(|m| Some(m.id)),
            sidetone: quick.sidetone.then_some(true),
            volume: quick.volume.map(|r| r.min + (r.max - r.min) / 2),
            problem: None,
        },
    }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Lays out and draws the flyout for `views`; checks the targets.
fn check(views: &[View], what: &str) {
    let l = layout(Some(views));
    let p = test_painter(96);
    draw(&p, &l, true, THEME, None);
    assert!(
        (60..2000).contains(&l.height),
        "{what}: height {}",
        l.height
    );
    check_targets(&l, what);
}

#[test]
fn flyout_lays_out_within_bounds() {
    let all: Vec<View> = devices()
        .into_iter()
        .enumerate()
        .map(|(i, info)| view_of(info, i as u32 + 1))
        .collect();
    assert!(all.len() >= 5);
    // Each device alone, then all of them (three sections and a line
    // pointing to the settings).
    for v in &all {
        check(std::slice::from_ref(v), v.info.map_or("?", |i| i.name));
    }
    check(&all, "all devices");
    // Nothing connected, and before the first enumeration.
    check(&[], "no devices");
    let l = layout(None);
    assert!(l.empty.is_some());
}

/// A connected device without a quick setting or a battery (a camera, a
/// cooler) is named with a line saying so; "not found" is for when
/// nothing is connected.
#[test]
fn devices_without_quick_settings_are_named() {
    let quiet: Vec<View> = catalog::all()
        .filter(|i| {
            let q = Quick::of(i);
            !q.controls() && !q.battery
        })
        .take(MAX_SECTIONS + 1)
        .enumerate()
        .map(|(i, info)| view_of(info, i as u32 + 1))
        .collect();
    assert_eq!(quiet.len(), MAX_SECTIONS + 1, "devices without controls");
    assert!(quiet.iter().all(|v| !v.in_flyout()));

    let one = layout(Some(&quiet[..1]));
    assert!(one.empty.is_none() && one.sections.is_empty());
    let q = one.quiet.as_ref().expect("the device is named");
    assert_eq!(q.count, 1);
    assert_eq!(q.names.len(), 1);
    assert_eq!(q.names[0].0, quiet[0].name());
    assert!(one.more.is_none());
    assert!(targets(&one).iter().any(|(_, h)| *h == Hit::Settings));
    // As tall as the message it replaces.
    assert_eq!(one.height, layout(Some(&[])).height);
    check(&quiet[..1], "one device without controls");

    // Several: a name each up to the sections there would be, then the
    // line pointing to the settings; nothing overlaps.
    let all = layout(Some(&quiet));
    let q = all.quiet.as_ref().unwrap();
    assert_eq!((q.count, q.names.len()), (MAX_SECTIONS + 1, MAX_SECTIONS));
    let mut lines: Vec<Rect> = q.names.iter().map(|(_, r, _)| *r).collect();
    lines.push(q.line);
    lines.push(all.more.expect("more devices than names").0);
    for pair in lines.windows(2) {
        assert!(pair[0].bottom <= pair[1].top, "{pair:?}");
    }
    assert!(lines.last().unwrap().bottom <= all.separator);
    check(&quiet, "devices without controls");

    // With a device that has a section, the others stay out as before.
    let mouse = view_of(catalog::by_pid(rzproto::PID_WIRED).unwrap(), 9);
    let mixed = layout(Some(&[quiet[0].clone(), mouse]));
    assert!(mixed.quiet.is_none() && mixed.empty.is_none());
    assert_eq!(mixed.sections.len(), 1);

    // Nothing connected, and nothing looked for yet: the message.
    for views in [Some(&[][..]), None] {
        let l = layout(views);
        assert!(l.empty.is_some() && l.quiet.is_none());
    }
}

/// The brightness in the label is the device's; a step is lit only when
/// it is that brightness, not the nearest one.
#[test]
fn brightness_between_steps_lights_none() {
    for (i, step) in brightness::BRIGHTNESS_STEPS.into_iter().enumerate() {
        assert_eq!(brightness::step_of(step), Some(i));
    }
    for between in [1, 24, 70, 74, 76, 99] {
        assert_eq!(brightness::step_of(between), None, "{between}");
    }
    let info = catalog::all()
        .find(|i| Quick::of(i).brightness.is_some())
        .expect("a device with brightness");
    let label = brightness::label(&view_of(info, 1), 70);
    assert!(label.ends_with(" · 70%"), "{label}");
    assert!(label.starts_with(crate::i18n::t().brightness), "{label}");
}

/// The "+" after the DPI stages is there while the table has room, and the
/// chips make room for it.
#[test]
fn add_stage_chip_while_the_table_has_room() {
    let info = rzproto::catalog::by_pid(rzproto::PID_WIRED).unwrap();
    let adds = |l: &super::Layout| {
        targets(l)
            .iter()
            .filter(|(_, h)| matches!(h, Hit::AddStage(_)))
            .count()
    };
    let mut v = view_of(info, 1);
    assert_eq!(adds(&layout(Some(std::slice::from_ref(&v)))), 0, "full");
    // Downwards: truncating never grows the table.
    for n in (1..rzproto::MAX_DPI_STAGES).rev() {
        v.snapshot.stages.as_mut().unwrap().stages.truncate(n);
        assert_eq!(v.snapshot.stages.as_ref().unwrap().stages.len(), n);
        check(std::slice::from_ref(&v), "room for a stage");
        assert_eq!(adds(&layout(Some(std::slice::from_ref(&v)))), 1, "{n}");
    }
}

/// A laptop with six performance modes: they wrap onto rows instead of
/// sharing one, each segment wide enough for its name.
#[test]
fn many_performance_modes_wrap() {
    let info = catalog::all()
        .filter(|i| Quick::of(i).perf.is_some())
        .max_by_key(|i| Quick::of(i).perf.map_or(0, <[_]>::len))
        .expect("a laptop with performance modes");
    let modes = Quick::of(info).perf.unwrap();
    assert!(modes.len() >= 6, "{}: {} modes", info.name, modes.len());
    let l = layout(Some(&[view_of(info, 1)]));
    let segments: Vec<Rect> = targets(&l)
        .into_iter()
        .filter(|(_, h)| matches!(h, Hit::Perf(..)))
        .map(|(r, _)| r)
        .collect();
    assert_eq!(segments.len(), modes.len());
    let rows: std::collections::BTreeSet<i32> = segments.iter().map(|r| r.top).collect();
    assert!(rows.len() >= 2, "{} modes on one row", modes.len());
    for (r, m) in segments.iter().zip(modes) {
        let name = crate::i18n::perf_mode_name(m.name);
        // Even at 7 px a character, wider than this font's average.
        assert!(
            r.right - r.left >= name.chars().count() as i32 * 7,
            "{name} in {r:?}"
        );
    }
}

mod position {
    use super::super::{position, room, Edge};
    use crate::gfx::{rect, scale, Rect};

    /// 1920 x 1080 with a 48-pixel taskbar at the bottom.
    const SCREEN: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    const WORK: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };

    fn inside(r: Rect, area: Rect) -> bool {
        r.left >= area.left && r.top >= area.top && r.right <= area.right && r.bottom <= area.bottom
    }

    #[test]
    fn against_the_taskbar_by_the_icon() {
        let r = position(
            (1700, 1056),
            (320, 400),
            12,
            SCREEN,
            WORK,
            Some((Edge::Bottom, 48)),
        );
        assert_eq!(r, rect(1540, 620, 1860, 1020));
        // Near the corner: kept on the screen.
        let r = position(
            (1910, 1056),
            (320, 400),
            12,
            SCREEN,
            WORK,
            Some((Edge::Bottom, 48)),
        );
        assert_eq!(r.right, 1908);
        // Without the shell's answer, the work area tells the edge.
        let r = position((1700, 1056), (320, 400), 12, SCREEN, WORK, None);
        assert_eq!(r, rect(1540, 620, 1860, 1020));
    }

    #[test]
    fn a_flyout_taller_than_the_work_area_fits_in_it() {
        // Several devices at 250 % on a 1366 x 768 display: once the
        // bounds crossed and `clamp` panicked, which aborted rztray.
        let screen = rect(0, 0, 1366, 768);
        let work = rect(0, 0, 1366, 720);
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            for taskbar in [Some((edge, 48)), None] {
                let r = position((1300, 744), (800, 2000), 30, screen, work, taskbar);
                assert!(inside(r, work), "{r:?} {taskbar:?}");
                // As tall as it can be: the work area, less the taskbar
                // when it is on top, and the gaps.
                assert!((600..=660).contains(&(r.bottom - r.top)), "{taskbar:?}");
            }
        }
    }

    /// The room the layout is told of is what `position` then gives a
    /// flyout: one laid out within it is not cut.
    #[test]
    fn a_flyout_within_its_room_is_not_cut() {
        let screen = rect(0, 0, 1366, 768);
        let work = rect(0, 0, 1366, 720);
        for dpi in [96, 120, 144, 192, 240, 288] {
            let gap = scale(12, dpi);
            for taskbar in [Some((Edge::Bottom, 48)), Some((Edge::Left, 48)), None] {
                let room = room(gap, dpi, screen, work, taskbar);
                assert!(room > 0, "{dpi} {taskbar:?}");
                let size = (scale(320, dpi), scale(room, dpi));
                let r = position((1300, 744), size, gap, screen, work, taskbar);
                assert_eq!(r.bottom - r.top, size.1, "{dpi} {taskbar:?}");
                assert!(inside(r, work), "{dpi} {taskbar:?}");
                // A pixel more would be.
                let tall = (size.0, scale(room + 2, dpi));
                let r = position((1300, 744), tall, gap, screen, work, taskbar);
                assert!(r.bottom - r.top < tall.1, "{dpi} {taskbar:?}");
            }
        }
        // Nothing known of the monitor: no room, and no panic.
        let none = rect(0, 0, 0, 0);
        assert_eq!(room(12, 96, none, none, None), 0);
        assert_eq!(room(12, 0, none, none, None), 0);
    }

    #[test]
    fn nothing_known_of_the_monitor_does_not_panic() {
        let none = rect(0, 0, 0, 0);
        let r = position((0, 0), (320, 400), 12, none, none, None);
        assert!(r.right > r.left && r.bottom > r.top);
        // A taskbar thicker than the screen is not believed.
        let r = position(
            (1700, 1056),
            (320, 400),
            12,
            SCREEN,
            WORK,
            Some((Edge::Bottom, 5000)),
        );
        assert!(inside(r, WORK));
    }
}

#[test]
fn brightness_between_steps_has_a_marker() {
    for (i, step) in brightness::BRIGHTNESS_STEPS.into_iter().enumerate() {
        assert_eq!(brightness::step_of(step), Some(i));
        assert!(brightness::marker(
            &brightness::layout(crate::gfx::rect(16, 0, 304, 16), 20),
            step
        )
        .is_none());
    }
    for between in [1, 12, 37, 38, 70, 99] {
        assert!(brightness::marker(
            &brightness::layout(crate::gfx::rect(16, 0, 304, 16), 20),
            between
        )
        .is_some());
    }
}

/// A laptop is not plugged into itself: no connection under its name,
/// and its controls start a line higher. One that does not answer still
/// says so.
#[test]
fn a_laptop_names_no_connection() {
    let info = catalog::all()
        .find(|i| i.category == Category::Laptop && Quick::of(i).controls())
        .expect("a laptop with quick settings");
    let mut v = view_of(info, 1);
    assert_eq!(super::status(&v), "");
    let l = layout(Some(std::slice::from_ref(&v)));
    let mouse = view_of(catalog::by_pid(rzproto::PID_WIRED).unwrap(), 2);
    let m = layout(Some(std::slice::from_ref(&mouse)));
    assert!(!super::status(&mouse).is_empty());
    assert_eq!(
        l.sections[0].header.bottom + 18,
        m.sections[0].header.bottom
    );
    check(std::slice::from_ref(&v), "a laptop");
    v.snapshot.answered = false;
    v.snapshot.link = None;
    assert_eq!(super::status(&v), crate::i18n::t().not_connected);
}

/// A speaker's volume is a quick setting; its buttons go a step at a
/// time over its range and stop at its ends.
#[test]
fn a_speaker_has_volume_steps() {
    let info = catalog::all()
        .find(|i| Quick::of(i).volume.is_some())
        .expect("a speaker with a volume");
    assert_eq!(info.category, Category::Speaker);
    let v = view_of(info, 1);
    assert!(v.in_flyout());
    let l = layout(Some(std::slice::from_ref(&v)));
    let t = targets(&l);
    for up in [false, true] {
        assert!(t.iter().any(|(_, h)| *h == Hit::Volume(v.bound(), up)));
    }
    let range = catalog::Span::new(0, 100);
    assert_eq!(volume::stepped(50, range, true), 60);
    assert_eq!(volume::stepped(50, range, false), 40);
    assert_eq!(volume::stepped(53, range, true), 60);
    assert_eq!(volume::stepped(53, range, false), 50);
    assert_eq!(volume::stepped(100, range, true), 100);
    assert_eq!(volume::stepped(0, range, false), 0);
    let odd = catalog::Span::new(1, 16);
    let mut now = odd.min;
    for _ in 0..10 {
        let next = volume::stepped(now, odd, true);
        assert!(next > now && odd.contains(next), "{now} to {next}");
        now = next;
    }
    assert_eq!(now, odd.max);
    assert_eq!(volume::stepped(now, odd, true), odd.max);
    for _ in 0..10 {
        let next = volume::stepped(now, odd, false);
        assert!(next < now && odd.contains(next), "{now} to {next}");
        now = next;
    }
    assert_eq!(now, odd.min);
    assert_eq!(volume::stepped(now, odd, false), odd.min);
    // Outside its range (a device that says more than it takes): back
    // into it.
    assert_eq!(volume::stepped(200, range, true), 100);
    assert_eq!(volume::stepped(200, range, false), 90);

    assert_eq!(volume::percent(odd.min, odd), 0);
    assert_eq!(volume::percent(odd.max, odd), 100);
    assert_eq!(volume::percent(53, range), 53);
    let label = volume::label(&v).expect("a volume that was read");
    assert!(label.starts_with(crate::i18n::t().volume), "{label}");
    assert!(label.ends_with(" · 50%"), "{label}");

    // Not read: no row, and no targets for it.
    let mut unread = v.clone();
    unread.snapshot.volume = None;
    let l = layout(Some(std::slice::from_ref(&unread)));
    assert!(!targets(&l)
        .iter()
        .any(|(_, h)| matches!(h, Hit::Volume(..))));
    // A headset's volume is Windows': only a speaker has the row.
    for info in catalog::all().filter(|i| Quick::of(i).volume.is_some()) {
        assert_eq!(info.category, Category::Speaker, "{}", info.name);
    }
}

/// More devices than are shown in full fold to a line each, all but one:
/// the first, or the one the user unfolded. Every one has a target, and
/// no line points to the settings for the rest.
#[test]
fn more_than_three_devices_fold() {
    let all = sectioned(5);
    let p = test_painter(96);
    // None unfolded yet, the third, and one that is not connected.
    for open in [None, Some(all[2].id), Some(9999)] {
        let l = fitted(&all, open, i32::MAX);
        draw(&p, &l, true, THEME, None);
        assert_eq!(l.sections.len(), all.len());
        assert!(l.more.is_none());
        let want = all
            .iter()
            .position(|v| Some(v.id) == open)
            .unwrap_or_default();
        let t = targets(&l);
        for (i, (s, v)) in l.sections.iter().zip(&all).enumerate() {
            let (shape, hit) = if i == want {
                (Shape::Full, Hit::Device(v.bound()))
            } else {
                (Shape::Folded, Hit::Unfold(v.bound()))
            };
            assert_eq!(s.shape, shape, "{open:?}: section {i}");
            assert!(s.shape == Shape::Full || s.controls.is_empty());
            assert!(t.iter().any(|(_, h)| *h == hit), "{open:?}: device {i}");
        }
        check_targets(&l, "folded");
        // Shorter than the three in full it replaces.
        assert!(l.height < layout(Some(&all)).height);
    }
    // Up to three stay in full.
    let l = fitted(&all[..3], None, i32::MAX);
    assert!(l.sections.iter().all(|s| s.shape == Shape::Full));
    assert_eq!(l.height, layout(Some(&all[..3])).height);
}

/// The device that was unfolded leaves while the flyout is open, or the
/// list changes around it: the unfolded one is followed by its id, and
/// the first takes its place once it is gone.
#[test]
fn the_unfolded_device_is_followed_and_replaced_when_it_leaves() {
    let all = sectioned(6);
    let open = all[3].id;
    let unfolded = |views: &[View]| -> Vec<u32> {
        fitted(views, Some(open), i32::MAX)
            .sections
            .iter()
            .filter(|s| s.shape == Shape::Full)
            .map(|s| s.view.id)
            .collect()
    };
    assert_eq!(unfolded(&all), [open]);
    // One before it leaves, one comes first: still that one.
    let mut moved = all.clone();
    moved.remove(1);
    moved.insert(0, view_of(all[0].info.unwrap(), 77));
    assert_eq!(unfolded(&moved), [open]);
    // It leaves: the first; it comes back: it again.
    let mut left = all.clone();
    left.remove(3);
    assert_eq!(unfolded(&left), [all[0].id]);
    assert_eq!(unfolded(&all), [open]);
    // Few enough are left to show each in full: nothing folds.
    assert_eq!(unfolded(&left[..3]).len(), 3);
    for views in [&moved, &left] {
        check_targets(&fitted(views, Some(open), i32::MAX), "after a change");
    }
}

/// However many devices and however little room: the flyout is no taller
/// than the screen has room for, so "Open settings" is on it, and every
/// device is a click away: its section, its line, or the line to the
/// devices in the settings.
#[test]
fn the_flyout_fits_the_room_there_is() {
    let p = test_painter(96);
    let rooms = [MIN_ROOM, 120, 200, 264, 400, 520, 664, 1008, 4000];
    for n in 1..=12 {
        let views = sectioned(n);
        for open in [None, Some(views[n - 1].id)] {
            for room in rooms {
                let what = format!("{n} devices, {open:?} open, room {room}");
                let l = fitted(&views, open, room);
                draw(&p, &l, true, THEME, None);
                assert!(l.height <= room, "{what}: {} tall", l.height);
                assert!(l.settings.bottom <= l.height, "{what}");
                check_targets(&l, &what);
                let t = targets(&l);
                assert!(t.iter().any(|(_, h)| *h == Hit::Settings), "{what}");
                // The devices in order: those with a section, then the
                // line that leads to the first without one.
                let placed = l.sections.len();
                for (s, v) in l.sections.iter().zip(&views) {
                    assert_eq!(s.view.id, v.id, "{what}");
                    let hit = match s.shape {
                        Shape::Folded => Hit::Unfold(v.bound()),
                        Shape::Full | Shape::Named => Hit::Device(v.bound()),
                    };
                    assert!(t.iter().any(|(_, h)| *h == hit), "{what}");
                }
                assert_eq!(
                    l.more.map(|(_, b)| b),
                    views.get(placed).map(View::bound),
                    "{what}"
                );
                // A line that unfolds has a section in full to fold; one
                // that leads to the pages has none.
                let count = |shape| l.sections.iter().filter(|s| s.shape == shape).count();
                let (full, folded, named) = (
                    count(Shape::Full),
                    count(Shape::Folded),
                    count(Shape::Named),
                );
                assert!(folded == 0 || full == 1, "{what}");
                assert!(named == 0 || full + folded == 0, "{what}");
            }
        }
    }
    // With room for it, as tall as without a limit; with a little less,
    // folded, and the one unfolded is the one asked for.
    let views = sectioned(3);
    let tall = layout(Some(&views)).height;
    assert_eq!(fitted(&views, None, tall).height, tall);
    let l = fitted(&views, Some(views[1].id), tall - 1);
    let shapes: Vec<Shape> = l.sections.iter().map(|s| s.shape).collect();
    assert_eq!(shapes, [Shape::Folded, Shape::Full, Shape::Folded]);
    // One device too tall for the screen: its line, to its pages.
    let one = fitted(&views[..1], None, 150);
    assert_eq!(one.sections.len(), 1);
    assert_eq!(one.sections[0].shape, Shape::Named);
    assert!(one.more.is_none());
    // Under the least room, the line to the settings alone.
    let none = fitted(&views, None, 0);
    assert!(none.sections.is_empty() && none.more.is_some());
    assert_eq!(none.height, MIN_ROOM);
}

/// A device's name leads to its pages: in a section, among the devices
/// without quick settings, and through the line to those not shown.
#[test]
fn names_lead_to_the_devices_pages() {
    let all = sectioned(5);
    let l = layout(Some(&all));
    let t = targets(&l);
    for (s, v) in l.sections.iter().zip(&all) {
        let (r, _) = t
            .iter()
            .find(|(_, h)| *h == Hit::Device(v.bound()))
            .expect("the name is a target");
        assert_eq!(*r, s.header);
        // The whole header, including its battery and arrow.
        let end = WIDTH - 8;
        assert_eq!(r.right, end, "{r:?}");
    }
    // The line leads to the first device that has no section.
    assert_eq!(l.more.map(|(_, b)| b), Some(all[MAX_SECTIONS].bound()));
    assert!(t
        .iter()
        .any(|(_, h)| *h == Hit::More(all[MAX_SECTIONS].bound())));
    assert!(!t.iter().any(|(_, h)| matches!(h, Hit::Unfold(_))));

    let quiet: Vec<View> = catalog::all()
        .filter(|i| {
            let q = Quick::of(i);
            !q.controls() && !q.battery
        })
        .take(MAX_SECTIONS + 1)
        .enumerate()
        .map(|(i, info)| view_of(info, i as u32 + 1))
        .collect();
    // Whatever the room: these never fold.
    for l in [layout(Some(&quiet)), fitted(&quiet, None, i32::MAX)] {
        let t = targets(&l);
        for v in &quiet[..MAX_SECTIONS] {
            assert!(t.iter().any(|(_, h)| *h == Hit::Device(v.bound())));
        }
        assert!(t
            .iter()
            .any(|(_, h)| *h == Hit::More(quiet[MAX_SECTIONS].bound())));
    }
}

/// The connection under a device's name: none for a laptop, "Not
/// connected" for a battery that has not answered.
#[test]
fn the_connection_is_named_in_one_place() {
    use crate::i18n::{connection_status, link_name, t};
    use rzproto::Link;

    let mouse = Some(Category::Mouse);
    let laptop = Some(Category::Laptop);
    let text = t();
    assert_eq!(link_name(mouse, Some(Link::Wired)), Some(text.wired));
    assert_eq!(link_name(mouse, Some(Link::Dongle)), Some(text.wireless));
    assert_eq!(link_name(mouse, None), None);
    assert_eq!(link_name(laptop, Some(Link::Wired)), None);

    let wired = Some(Link::Wired);
    assert_eq!(connection_status(mouse, wired, false, None), text.wired);
    assert_eq!(
        connection_status(mouse, wired, true, Some(false)),
        text.wired
    );
    let charging = connection_status(mouse, Some(Link::Dongle), true, Some(true));
    assert!(charging.starts_with(text.wireless), "{charging}");
    assert!(charging.ends_with(text.charging), "{charging}");
    assert_eq!(
        connection_status(mouse, wired, true, None),
        text.not_connected
    );
    assert_eq!(connection_status(laptop, wired, false, None), "");
    assert_eq!(connection_status(laptop, wired, true, Some(true)), "");
    assert_eq!(
        connection_status(laptop, wired, true, None),
        text.not_connected
    );
}

#[test]
fn a_device_without_a_razer_read_is_not_disconnected() {
    let info = catalog::all()
        .find(|i| i.category == Category::Camera)
        .unwrap();
    let mut v = view_of(info, 1);
    v.usable = false;
    v.ble = false;
    v.snapshot.link = None;
    v.snapshot.answered = false;
    assert_eq!(super::status(&v), "");
    // An actual failure must still be reported, including on a camera.
    v.snapshot.problem = Some("read failed".into());
    assert_eq!(super::status(&v), crate::i18n::t().not_connected);
    v.snapshot.problem = None;
    v.usable = true;
    v.snapshot.link = Some(rzproto::Link::Wired);
    assert_eq!(super::status(&v), crate::i18n::t().not_connected);
}

#[test]
fn volume_endpoints_have_no_hit_target() {
    let info = catalog::all()
        .find(|i| Quick::of(i).volume.is_some())
        .unwrap();
    let mut v = view_of(info, 1);
    let range = v.quick.volume.unwrap();
    for (now, blocked) in [(range.min, false), (range.max, true)] {
        v.snapshot.volume = Some(now);
        let l = layout(Some(std::slice::from_ref(&v)));
        let t = targets(&l);
        assert!(!volume::can_step(&v, blocked));
        assert!(!t.iter().any(|(_, h)| *h == Hit::Volume(v.bound(), blocked)));
        assert!(t
            .iter()
            .any(|(_, h)| *h == Hit::Volume(v.bound(), !blocked)));
    }
}

#[test]
fn brightness_marker_tracks_actual_value_below_the_scale() {
    let l = brightness::layout(crate::gfx::rect(16, 0, 304, 16), 20);
    let centers: Vec<i32> = l.steps.iter().map(|r| (r.left + r.right) / 2).collect();
    // Independently specified intervals and fractions of their distance.
    for (value, lo, hi, numerator, denominator) in [
        (10, 0, 1, 2, 5),
        (30, 1, 2, 1, 5),
        (60, 2, 3, 2, 5),
        (70, 2, 3, 4, 5),
        (90, 3, 4, 3, 5),
    ] {
        let r = brightness::marker(&l, value).unwrap();
        let center = (r.left + r.right) / 2;
        let expected = centers[lo] + (centers[hi] - centers[lo]) * numerator / denominator;
        assert_eq!(center, expected, "brightness {value}");
        assert_eq!((r.top, r.bottom), (54, 57));
        for &other in &centers {
            assert!(
                other < r.left || other >= r.right,
                "{value}% under a step centre"
            );
        }
    }
    for value in brightness::BRIGHTNESS_STEPS {
        assert!(brightness::marker(&l, value).is_none());
    }
}

#[test]
fn volume_bar_clicks_choose_the_nearest_tenth_including_ends() {
    use rzproto::catalog::Span;
    let l = volume::layout(crate::gfx::rect(16, 0, 304, 16), 20);
    // Track runs from x=68 through x=252; half-step boundaries choose up.
    for (x, expected) in [
        (64, 0),
        (68, 0),
        (77, 0),
        (78, 1),
        (95, 1),
        (96, 2),
        (160, 5),
        (242, 9),
        (243, 10),
        (252, 10),
        (255, 10),
    ] {
        let step = l
            .steps
            .iter()
            .position(|r| x >= r.left && x < r.right)
            .unwrap();
        assert_eq!(step, expected, "x={x}");
        assert_eq!(
            volume::at_step(Span { min: 10, max: 210 }, step),
            10 + expected as u8 * 20
        );
    }
    assert_eq!(volume::at_step(Span { min: 3, max: 38 }, 1), 7);
    assert_eq!(volume::at_step(Span { min: 3, max: 38 }, 10), 38);
}

#[test]
#[cfg(windows)]
fn state_and_action_button_labels_fit_in_both_languages() {
    let _lang = crate::i18n::lock_lang();
    let painter = test_painter(96);
    for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Pl] {
        crate::i18n::set(lang);
        for kind in [super::Kind::GameMode, super::Kind::Sidetone] {
            let (control, _) = super::place_control(kind, 0);
            let (r, label): (_, fn(bool, bool) -> &'static str) = match control {
                super::Control::GameMode(r) => (r, super::game_mode::label),
                super::Control::Sidetone(r) => (r, super::sidetone::label),
                _ => unreachable!(),
            };
            assert_eq!(r.bottom - r.top, 32);
            for on in [false, true] {
                assert_ne!(label(on, false), label(on, true));
                for over in [false, true] {
                    let text = label(on, over);
                    assert!(
                        painter.text_width(text, 13, if on { 600 } else { 400 })
                            <= r.right - r.left - 16,
                        "{text}"
                    );
                }
            }
        }
    }
}

#[test]
fn hidden_device_count_matches_omitted_sections_and_names() {
    let pids = [
        0x00e2, 0x02cf, 0x02b3, 0x02eb, 0x02e0, 0x057c, 0x0532, 0x0a4c, 0x0e05, 0x00a4, 0x0f1f,
        0x0f35, 0x0f3c, 0x0f66,
    ];
    let views: Vec<View> = pids
        .iter()
        .enumerate()
        .map(|(n, pid)| {
            view_of(
                catalog::all().find(|i| i.pid == *pid).unwrap(),
                n as u32 + 1,
            )
        })
        .collect();
    for (l, count, sections) in [
        (layout(Some(&views)), 8, 3),
        (fitted(&views, None, 400), 4, 7),
        (fitted(&views, None, i32::MAX), 0, 11),
    ] {
        assert_eq!(l.hidden_count, count);
        assert_eq!(l.sections.len(), sections);
        assert_eq!(l.more.is_some(), count > 0);
    }
    let quiet: Vec<View> = views.iter().filter(|v| !v.in_flyout()).cloned().collect();
    assert_eq!(quiet.len(), 3);
    let mut mixed = quiet.clone();
    mixed.push(views[0].clone());
    for v in [&quiet, &mixed] {
        let l = layout(Some(v));
        assert_eq!(l.hidden_count, 0);
        assert!(l.more.is_none());
    }
}

#[test]
fn toggle_click_shows_state_until_the_next_pointer_move() {
    let _lang = crate::i18n::lock_lang();
    for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Pl] {
        crate::i18n::set(lang);
        let v = sectioned(1).remove(0);
        let text = crate::i18n::t();
        for (hit, label, enable, state, disable) in [
            (
                Hit::GameMode(v.bound()),
                super::game_mode::label as fn(bool, bool) -> &'static str,
                text.game_mode_enable,
                text.game_mode_on,
                text.game_mode_disable,
            ),
            (
                Hit::Sidetone(v.bound()),
                super::sidetone::label as fn(bool, bool) -> &'static str,
                text.sidetone_enable,
                text.sidetone_on,
                text.sidetone_disable,
            ),
        ] {
            use super::PointerMessage::{Click, Leave, Move};
            let mut pointer = super::Pointer::default();
            let point = (1200, 800);
            let mut hover = pointer.message(Move(Some(hit), point));
            assert_eq!(label(false, hover == Some(hit)), enable);
            hover = pointer.message(Click(hit, point));
            assert_eq!(label(true, hover == Some(hit)), state);
            // Same screen point, including after the window origin changes.
            for _ in 0..2 {
                hover = pointer.message(Move(Some(hit), point));
                assert_eq!(label(true, hover == Some(hit)), state);
            }
            hover = pointer.message(Move(Some(hit), (1201, 800)));
            assert_eq!(label(true, hover == Some(hit)), disable);
            // A touch click without a preceding mouse move also shows state.
            assert!(pointer.message(Leave).is_none());
            assert_eq!(label(true, pointer.hover == Some(hit)), state);
            assert!(pointer.clicked.is_none());
            assert!(pointer.message(Click(hit, point)).is_none());
            let other = if matches!(hit, Hit::GameMode(_)) {
                Hit::Sidetone(v.bound())
            } else {
                Hit::GameMode(v.bound())
            };
            assert!(pointer.message(Move(Some(other), (1300, 800))) == Some(other));
            assert!(pointer.clicked.is_none());
            let other_label = if matches!(other, Hit::GameMode(_)) {
                super::game_mode::label
            } else {
                super::sidetone::label
            };
            let other_action = if matches!(other, Hit::GameMode(_)) {
                text.game_mode_disable
            } else {
                text.sidetone_disable
            };
            assert_eq!(
                other_label(true, pointer.hover == Some(other)),
                other_action
            );
            // A relayout putting another button at the same screen point cannot suppress it.
            pointer.message(Click(hit, point));
            assert!(pointer.message(Move(Some(other), point)) == Some(other));
            // Leaving discards suppression even if re-entering at the click point.
            pointer.message(Click(hit, point));
            pointer.message(Leave);
            assert!(pointer.message(Move(Some(hit), point)) == Some(hit));
        }
    }
}

#[test]
fn footer_alone_names_devices_without_more() {
    let _lang = crate::i18n::lock_lang();
    for (lang, expected) in [
        (
            crate::i18n::Lang::En,
            ["1 device", "2 devices", "4 devices", "5 devices"],
        ),
        (
            crate::i18n::Lang::Pl,
            ["1 urządzenie", "2 urządzenia", "4 urządzenia", "5 urządzeń"],
        ),
    ] {
        crate::i18n::set(lang);
        for (n, text) in [1, 2, 4, 5].into_iter().zip(expected) {
            assert_eq!(crate::i18n::flyout_device_count(n, false), text);
            // One named line fits exactly in MIN_ROOM; the bare singular is
            // still covered above, while larger sets need the footer alone.
            if n == 1 {
                continue;
            }
            let views = sectioned(n);
            let l = fitted(&views, None, MIN_ROOM);
            assert!(l.sections.is_empty());
            assert_eq!(super::more_label(&l), text);
        }
    }
}

#[test]
#[cfg(windows)]
fn full_header_name_uses_room_up_to_measured_battery() {
    let p = test_painter(96);
    let mut v = sectioned(1).remove(0);
    v.snapshot.battery = Some(rzproto::Battery {
        percent: 62,
        charging: false,
    });
    for first in [true, false] {
        let (sec, _) = super::section(&v, 0, first, Shape::Full);
        let (name, _, battery, _, size) = super::header_boxes(&p, &sec);
        assert_eq!(battery.right - battery.left, p.text_width("62%", size, 600));
        assert_eq!(name.right, battery.left - 8);
        assert!(name.right > 208, "must extend past the former fixed box");
    }
}
