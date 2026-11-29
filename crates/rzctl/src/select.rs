//! Device selection: the numbered rows of `rzctl list`, the selectors that
//! name one of them, and the link a command goes through.
//!
//! A row is one connected product. Its links (cable, dongle, Bluetooth)
//! are enumerated as separate PIDs; when each link has at most one unit,
//! they are folded into one row with the cable first, which a command prefers.
//! Multiple units on any link keep every link of that product separate:
//! enumeration cannot tell which cable belongs to which dongle.
//! Rows are ordered mice first, then keyboards, then the rest, so
//! a command without a selector reaches the mouse when one is there.

use rzproto::catalog::{HidChannel, P25Frame, TransportSpec};
use rzproto::session::UNKNOWN_P25;
use rzproto::{CapKind, Category, DeviceInfo, Found, Link};

use crate::{failed, usage, CliResult};

/// One connected product: its links, the preferred one first.
#[derive(Clone, Debug)]
pub struct Row {
    pub links: Vec<Found>,
}

impl Row {
    /// The preferred link.
    pub fn main(&self) -> &Found {
        &self.links[0]
    }

    pub fn name(&self) -> String {
        self.main().name()
    }

    pub fn category(&self) -> Option<Category> {
        self.main().category()
    }

    /// Whether any link's entry has a capability of `kind`.
    pub fn has(&self, kind: CapKind) -> bool {
        self.links.iter().any(|f| entry_has(f, kind))
    }
}

/// Whether rzctl talks to an entry for the verbs of `cap`: the 90-byte report,
/// 64-byte class/id report, Kraken 37-byte report and serial entries for every verb
/// but the camera's, the capture card's and the cooler's; the entries of
/// another wire family whose audio settings this build encodes for the
/// audio and battery verbs (rzproto reads their battery with the
/// family's commands), and the entries on Bluetooth LE for battery.
/// Cameras only for theirs, the capture card and the AIO cooler for
/// their own.
pub fn talks(info: &DeviceInfo, cap: Option<CapKind>) -> bool {
    let family_audio = || !rzproto::cap::audio::settings(info).is_empty();
    match cap {
        Some(CapKind::Camera) => info.transport == TransportSpec::Uvc,
        Some(CapKind::Capture) => rzproto::cap::capture::is_ripsaw(info),
        Some(CapKind::Aio) => true,
        _ if info.p25().is_some() => true,
        _ if rzproto::proto::p40::Channel::of(info).is_some() => true,
        _ if is_kraken37(info) => true,
        _ if matches!(info.transport, TransportSpec::Serial { .. }) => true,
        // Over Bluetooth LE only the battery is read.
        Some(CapKind::Battery) if rzproto::ble::talks(info) => true,
        Some(CapKind::Audio | CapKind::Battery) => family_audio(),
        _ => false,
    }
}

fn entry_has(f: &Found, kind: CapKind) -> bool {
    f.info
        .is_some_and(|i| i.caps.iter().any(|c| c.kind() == kind))
}

fn link_rank(l: Link) -> u8 {
    match l {
        Link::Wired => 0,
        Link::Dongle => 1,
        Link::Bluetooth => 2,
    }
}

fn category_rank(c: Option<Category>) -> u8 {
    match c {
        Some(Category::Mouse) => 0,
        Some(Category::Keyboard) => 1,
        _ => 2,
    }
}

/// The product a device belongs to: its entry's, else its own PID.
fn product(f: &Found) -> u16 {
    f.info.map_or(f.pid, |i| i.product)
}

/// Folds a product's links into one row only if each link has at most one
/// unit. Otherwise every link stays separate to avoid cross-unit writes.
pub fn rows(mut found: Vec<Found>) -> Vec<Row> {
    let mut counts = std::collections::HashMap::<u16, [usize; 3]>::new();
    for f in &found {
        counts.entry(product(f)).or_default()[usize::from(link_rank(f.link))] += 1;
    }
    found.sort_by_key(|f| link_rank(f.link));
    let mut rows: Vec<Row> = Vec::new();
    for f in found {
        let unambiguous = counts[&product(&f)].iter().all(|&n| n <= 1);
        let slot = rows
            .iter_mut()
            .find(|r| unambiguous && product(r.main()) == product(&f));
        match slot {
            Some(r) => r.links.push(f),
            None => rows.push(Row { links: vec![f] }),
        }
    }
    rows.sort_by_key(|r| (category_rank(r.category()), r.main().pid));
    rows
}

/// What a selector word asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    /// A row number from `rzctl list`, 1-based.
    Index(usize),
    /// A product id.
    Pid(u16),
    Category(Category),
    /// Part of the name.
    Name(String),
}

/// The category words: each category's name with `-` for spaces, plus
/// `kbd`.
pub fn category_word(w: &str) -> Option<Category> {
    const ALL: [Category; 22] = [
        Category::Mouse,
        Category::Keyboard,
        Category::Keypad,
        Category::Laptop,
        Category::Mousemat,
        Category::Dock,
        Category::Dongle,
        Category::Stand,
        Category::Case,
        Category::LightingKit,
        Category::FanController,
        Category::Cooler,
        Category::Chair,
        Category::Headset,
        Category::Earbuds,
        Category::Speaker,
        Category::Microphone,
        Category::Mixer,
        Category::Controller,
        Category::Camera,
        Category::CaptureCard,
        Category::Other,
    ];
    let w = w.to_ascii_lowercase();
    if w == "kbd" {
        return Some(Category::Keyboard);
    }
    ALL.into_iter()
        .find(|c| c.name().replace(' ', "-") == w || c.name() == w)
}

pub fn parse_selector(s: &str) -> Selector {
    let digits = s.strip_prefix('#').unwrap_or(s);
    if !digits.is_empty() && digits.len() < 4 && digits.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(n) = digits.parse() {
            return Selector::Index(n);
        }
    }
    let lower = s.to_ascii_lowercase();
    let hex = lower.strip_prefix("0x");
    if let Some(h) = hex.or((lower.len() == 4).then_some(lower.as_str())) {
        if !h.is_empty() && h.len() <= 4 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
            if let Ok(pid) = u16::from_str_radix(h, 16) {
                return Selector::Pid(pid);
            }
        }
    }
    match category_word(s) {
        Some(c) => Selector::Category(c),
        None => Selector::Name(lower),
    }
}

fn describe(rows: &[&Row], all: &[Row]) -> String {
    rows.iter()
        .map(|r| {
            let i = all.iter().position(|x| std::ptr::eq(x, *r)).unwrap_or(0);
            format!("#{} {}", i + 1, r.name())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The row a selector names. A PID also says which link to use.
pub fn find<'r>(rows: &'r [Row], sel: &str) -> CliResult<(&'r Row, Option<u16>)> {
    let one = |matches: Vec<&'r Row>, what: &str| match matches.as_slice() {
        [r] => Ok(*r),
        [] => failed(format!(
            "no connected device is {what}; rzctl list shows what is connected"
        )),
        many => failed(format!(
            "{what} matches {} devices ({}); pick one by number",
            many.len(),
            describe(many, rows)
        )),
    };
    match parse_selector(sel) {
        Selector::Index(n) => match n.checked_sub(1).and_then(|i| rows.get(i)) {
            Some(r) => Ok((r, None)),
            None => failed(format!(
                "there is no device #{n}; rzctl list shows {} device{}",
                rows.len(),
                if rows.len() == 1 { "" } else { "s" }
            )),
        },
        Selector::Pid(pid) => {
            let m: Vec<&Row> = rows
                .iter()
                .filter(|r| r.links.iter().any(|f| f.pid == pid))
                .collect();
            if m.is_empty() && sel.len() == 4 && !sel.starts_with("0x") {
                // Four hex letters can be a name too ("face").
                if let Ok(r) = by_name(rows, &sel.to_ascii_lowercase()) {
                    return Ok((r, None));
                }
            }
            one(m, &format!("{pid:04X}")).map(|r| (r, Some(pid)))
        }
        Selector::Category(c) => {
            let m = rows.iter().filter(|r| r.category() == Some(c)).collect();
            one(m, &format!("a {}", c.name())).map(|r| (r, None))
        }
        Selector::Name(n) => by_name(rows, &n).map(|r| (r, None)),
    }
}

fn by_name<'r>(rows: &'r [Row], name: &str) -> CliResult<&'r Row> {
    let m: Vec<&Row> = rows
        .iter()
        .filter(|r| r.name().to_ascii_lowercase().contains(name))
        .collect();
    match m.as_slice() {
        [r] => Ok(*r),
        [] => usage(format!("unknown command or device: {name}")),
        many => failed(format!(
            "\"{name}\" matches {} devices ({}); pick one by number",
            many.len(),
            describe(many, rows)
        )),
    }
}

/// The catalog entry to open a link as: its own, else the stand-in for
/// an unknown PID with a 90-byte report collection. An unknown device on
/// another device's DualLink dongle has none: the dongle would not know
/// where to send the stand-in's requests.
pub fn entry(f: &Found) -> Option<&'static DeviceInfo> {
    match f.info {
        Some(i) => Some(i),
        None if f.is_guest() => None,
        None if !f.p25_candidates(&P25Frame::STANDARD).is_empty() => Some(&UNKNOWN_P25),
        None => None,
    }
}

/// Whether the entry talks the Kraken 37-byte reports.
fn is_kraken37(i: &DeviceInfo) -> bool {
    matches!(
        i.transport,
        TransportSpec::Hid {
            channel: HidChannel::Kraken37,
            ..
        }
    )
}

/// The device a command goes to and the links to try, in order.
#[derive(Debug)]
pub struct Target<'r> {
    pub row: &'r Row,
    pub links: Vec<&'r Found>,
}

/// The links of `row` a command may use: on `link` when asked, of `pid`
/// when the selector named one, with a capability of `cap` when the
/// command needs one, and that rzctl can open.
fn usable(row: &Row, link: Option<Link>, pid: Option<u16>, cap: Option<CapKind>) -> Vec<&Found> {
    row.links
        .iter()
        .filter(|f| link.is_none_or(|l| f.link == l))
        .filter(|f| pid.is_none_or(|p| f.pid == p))
        .filter(|f| cap.is_none_or(|k| entry_has(f, k)))
        .collect()
}

/// The links of `row` on `link` (all of them without one).
pub fn on_link(row: &Row, link: Option<Link>) -> Vec<&Found> {
    usable(row, link, None, None)
}

fn link_word(l: Link) -> &'static str {
    match l {
        Link::Wired => "on a cable",
        Link::Dongle => "through a dongle",
        Link::Bluetooth => "over Bluetooth",
    }
}

/// Picks the device for a command: the one `selector` names, else the
/// first row (mice, keyboards, the rest) with a link that has `cap`.
pub fn target<'r>(
    rows: &'r [Row],
    selector: Option<&str>,
    link: Option<Link>,
    cap: Option<CapKind>,
) -> CliResult<Target<'r>> {
    if rows.is_empty() {
        return failed("no Razer device is connected");
    }
    let cap_name = |k: CapKind| k.name();
    match selector {
        Some(sel) => {
            let (row, pid) = find(rows, sel)?;
            let links = usable(row, link, pid, cap);
            if links.is_empty() {
                let name = row.name();
                if let Some(k) = cap.filter(|&k| !row.has(k)) {
                    return failed(format!("{name} has no {} setting", cap_name(k)));
                }
                return failed(match (link, cap) {
                    (Some(l), Some(k)) => {
                        format!("{name} has no {} setting {}", cap_name(k), link_word(l))
                    }
                    (Some(l), None) => format!("{name} is not connected {}", link_word(l)),
                    _ => format!("{name} cannot be opened"),
                });
            }
            Ok(Target { row, links })
        }
        None => {
            for row in rows {
                let links = usable(row, link, None, cap);
                // Skip devices rzctl cannot talk to yet (most audio
                // protocols; over Bluetooth only the battery is read).
                // Cameras talk only to the camera verb ([`talks`]).
                if links
                    .iter()
                    .any(|f| entry(f).is_some_and(|i| talks(i, cap)))
                {
                    return Ok(Target { row, links });
                }
            }
            failed(match (link, cap) {
                (Some(l), Some(k)) => format!(
                    "no device connected {} has a {} setting",
                    link_word(l),
                    cap_name(k)
                ),
                (None, Some(k)) => {
                    format!("no connected Razer device has a {} setting", cap_name(k))
                }
                (Some(l), None) => format!(
                    "no Razer device rzctl can talk to is connected {}",
                    link_word(l)
                ),
                (None, None) => "no connected Razer device is one rzctl can talk to yet".into(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::found;

    fn sample() -> Vec<Row> {
        rows(vec![
            found(0x025c, 1),
            found(0x00e6, 2),
            found(0x0fff, 3),
            found(0x00e5, 4),
        ])
    }

    fn pids(r: &Row) -> Vec<u16> {
        r.links.iter().map(|f| f.pid).collect()
    }

    #[test]
    fn folds_links_and_orders_rows() {
        let rows = sample();
        assert_eq!(rows.len(), 3);
        // The mouse first, cable before dongle; the keyboard; the rest.
        assert_eq!(pids(&rows[0]), [0x00e5, 0x00e6]);
        assert_eq!(pids(&rows[1]), [0x025c]);
        assert_eq!(pids(&rows[2]), [0x0fff]);
        assert_eq!(rows[2].name(), "Razer device 0FFF");
    }

    #[test]
    fn multiple_units_on_any_link_keep_the_products_links_separate() {
        // The keyboard has all three link kinds. A duplicate of any of
        // them makes even the other two impossible to pair safely.
        for duplicate in [0x025a, 0x025c, 0x025b] {
            let devices = [(0x025a, 1), (0x025c, 2), (0x025b, 3), (duplicate, 4)];
            for order in [devices.to_vec(), devices.into_iter().rev().collect()] {
                let mut all = order;
                // Ambiguity of one product must not split another's links.
                all.extend([(0x00e5, 5), (0x00e6, 6)]);
                let rows = rows_of(&all);
                assert_eq!(rows.len(), 5, "duplicate {duplicate:04X}");
                assert_eq!(pids(&rows[0]), [0x00e5, 0x00e6]);
                let mut actual: Vec<_> = rows[1..]
                    .iter()
                    .map(|r| {
                        assert_eq!(r.links.len(), 1);
                        (r.main().pid, r.main().container)
                    })
                    .collect();
                let mut expected: Vec<_> = devices
                    .iter()
                    .map(|&(pid, container)| (pid, found(pid, container).container))
                    .collect();
                actual.sort();
                expected.sort();
                assert_eq!(actual, expected);
            }
        }
    }

    fn rows_of(list: &[(u16, u128)]) -> Vec<Row> {
        rows(list.iter().map(|&(p, c)| found(p, c)).collect())
    }

    #[test]
    fn parses_selectors() {
        assert_eq!(parse_selector("2"), Selector::Index(2));
        assert_eq!(parse_selector("#12"), Selector::Index(12));
        assert_eq!(parse_selector("00e6"), Selector::Pid(0x00e6));
        assert_eq!(parse_selector("0x00E6"), Selector::Pid(0x00e6));
        assert_eq!(parse_selector("0xe6"), Selector::Pid(0x00e6));
        assert_eq!(
            parse_selector("kbd"),
            Selector::Category(Category::Keyboard)
        );
        assert_eq!(parse_selector("Mouse"), Selector::Category(Category::Mouse));
        assert_eq!(
            parse_selector("capture-card"),
            Selector::Category(Category::CaptureCard)
        );
        assert_eq!(parse_selector("viper"), Selector::Name("viper".into()));
        assert_eq!(parse_selector("V4"), Selector::Name("v4".into()));
    }

    #[test]
    fn finds_rows() {
        let rows = sample();
        let pick = |s: &str| find(&rows, s).map(|(r, pid)| (pids(r)[0], pid));
        assert_eq!(pick("1").unwrap(), (0x00e5, None));
        assert_eq!(pick("#3").unwrap(), (0x0fff, None));
        assert_eq!(pick("00e6").unwrap(), (0x00e5, Some(0x00e6)));
        assert_eq!(pick("kbd").unwrap(), (0x025c, None));
        assert_eq!(pick("keyboard").unwrap(), (0x025c, None));
        assert_eq!(pick("viper").unwrap(), (0x00e5, None));
        assert_eq!(pick("BLACKWIDOW").unwrap(), (0x025c, None));
        assert!(matches!(pick("4"), Err(crate::CliError::Failed(_))));
        assert!(matches!(pick("headset"), Err(crate::CliError::Failed(_))));
        assert!(matches!(pick("abcd"), Err(crate::CliError::Failed(_))));
        // A word that names nothing reads as a mistyped command.
        assert!(matches!(pick("dpii"), Err(crate::CliError::Usage(_))));
        // "razer" is in every name.
        let Err(crate::CliError::Failed(msg)) = pick("razer") else {
            panic!()
        };
        assert!(msg.contains("#1 Razer Viper V4 Pro"), "{msg}");

        let two = rows_of(&[(0x00e5, 1), (0x00e5, 2)]);
        assert!(find(&two, "mouse").is_err());
        assert!(find(&two, "2").is_ok());
    }

    #[test]
    fn picks_the_link_with_the_capability() {
        let rows = sample();
        let t = |sel, link, cap| {
            target(&rows, sel, link, cap).map(|t| t.links.iter().map(|f| f.pid).collect::<Vec<_>>())
        };
        // DPI: the mouse, cable first.
        assert_eq!(t(None, None, Some(CapKind::Dpi)).unwrap(), [0x00e5, 0x00e6]);
        // Dongle LEDs: only the dongle has them.
        assert_eq!(t(None, None, Some(CapKind::DongleLeds)).unwrap(), [0x00e6]);
        assert_eq!(
            t(None, Some(Link::Dongle), Some(CapKind::Dpi)).unwrap(),
            [0x00e6]
        );
        // Brightness: the keyboard.
        assert_eq!(t(None, None, Some(CapKind::Lighting)).unwrap(), [0x025c]);
        assert_eq!(t(Some("kbd"), None, None).unwrap(), [0x025c]);
        assert_eq!(t(Some("00e6"), None, None).unwrap(), [0x00e6]);
        // Errors name what is missing.
        let msg = |r: CliResult<Vec<u16>>| match r {
            Err(crate::CliError::Failed(m)) => m,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            msg(t(Some("kbd"), None, Some(CapKind::Dpi))),
            "Razer BlackWidow V3 Pro has no DPI setting"
        );
        assert_eq!(
            msg(t(Some("kbd"), Some(Link::Wired), None)),
            "Razer BlackWidow V3 Pro is not connected on a cable"
        );
        assert_eq!(
            msg(t(None, None, Some(CapKind::Thermal))),
            "no connected Razer device has a fans and performance setting"
        );
        assert_eq!(
            msg(target(&[], None, None, None).map(|_| vec![])),
            "no Razer device is connected"
        );
    }

    #[test]
    fn unknown_pids_open_as_the_stand_in() {
        let rows = sample();
        assert_eq!(entry(rows[2].main()).unwrap().name, "Unknown Razer device");
        assert_eq!(entry(rows[0].main()).unwrap().pid, 0x00e5);
    }
}
