//! The devices rztray talks to: every Razer device that is plugged in, as
//! enumeration finds it.
//!
//! Each connected device has an id that stays while it is plugged in, its
//! enumerated links (cable, dongle, Bluetooth: one device, the cable
//! preferred), a slot lock, the [`Snapshot`] the tray and the flyout show,
//! a queue of changes and a refresh counter. The tray re-enumerates when
//! Windows reports that a device that can be one of them came or went
//! ([`concerns`]), when the flyout opens, on Refresh and after a resume.
//! The 60-second battery read enumerates only after an enumeration that
//! failed or was partial. `WM_REFRESHED` names the device read by its
//! [`DevId`].
//!
//! # Events
//!
//! A device of the 90-byte report tells on its own when its DPI button
//! was pressed (`rzproto::io::events`). Each such device has one thread
//! that waits for those reports while it is connected: a blocked read,
//! which runs only when the device sends one. It sends nothing and takes
//! neither the slot nor the device mutex. The DPI it names goes into the
//! snapshot at once, when it is one of the stages read before; otherwise
//! the device is read again, unless a fullscreen app runs. A read that
//! was on its way when the report came may hold the stage from before
//! it: once it is stored, the reported DPI is put into it again
//! (`Dev::reported`).
//!
//! Every exchange with a device holds its slot: two threads talking to one
//! device would read each other's responses. Each device has its own, so
//! a long key read on the keyboard never blocks the mouse, and a waiting
//! counter lets other threads in between the holds of a long read.
//!
//! The settings window reads and writes through the same slots
//! ([`with_device`]), on workers of its own.
//!
//! Most devices are reached through a [`Session`]: the 90-byte report, the audio
//! report families and the Kraken V3 Pro's serial port. A device on
//! Bluetooth LE has no session: rztray reads only its battery, through
//! its GATT service ([`rzproto::BleSession`]), opened for each read on
//! the same worker as the others and closed after it. It listens for
//! notifications only while a request waits for its answer.
//!
//! The registry logic (grouping links into devices, ids, which battery the
//! icon shows, the tooltip, the queues) is plain and tested on any host;
//! the device I/O is Windows only.
//!
//! # Link generations
//!
//! Every device has a link generation ([`Gen`]) that increases whenever
//! the set of its links, or the unit it is reached through, changes: a
//! cable plugged in beside a dongle may be another, identical mouse, and
//! enumeration cannot tell. Everything derived from a device or meant to
//! act on it carries the generation it was made under:
//!
//! - the [`Snapshot`] the tray and the flyout draw ([`Snapshot::gen`]),
//!   and so each flyout control's click ([`Bound`]);
//! - the settings window's pane: its view, its undo and redo entries, an
//!   open text box or modal dialog's target, each read and write job it
//!   queues and each result it gets back;
//! - each change queued here ([`change`]).
//!
//! Work is checked when it takes the device ([`Dev::reach_at`], under the
//! slot lock, and again once the named device mutex is held): one whose
//! generation is not the device's current one is dropped, never sent to
//! the device's other links. A result or snapshot of an older generation
//! is dropped too. The UI then reads the device again and shows its real
//! state. A generation only ever opens the unit it is reached through
//! ([`Dev::reach_at`]), so what was read under it and what is written
//! under it go to the same physical unit.
//!
//! Where it is checked against the device's current generation, with the
//! device's links locked: [`Dev::reach_at`] (work taking the device),
//! [`Dev::stale`] (once the named device mutex is held, for sessions,
//! cameras and Bluetooth alike), [`Holds::next`] (Save diagnostics, before
//! it opens each link), [`Dev::store_at`] (a read's snapshot),
//! [`Dev::edit_at`] (a change shown before the device confirms it, a
//! battery read) and [`Dev::fill_at`] (what the settings window read of
//! the snapshot's settings). The settings window checks its results
//! against its pane and the registry (`Pane::current`, `Pane::load_done`,
//! `Pane::diagnostics_done`).
//!
//! What the tray shows (the icon's battery, the tooltip) is drawn from
//! the last snapshot, which may be of an older generation for a moment,
//! until the read that follows a change of links replaces it. Nothing acts
//! on those: they are text. The menu's device rows show names only and
//! open the settings on the unit they were made for. The flyout shows
//! the snapshot too, but offers its controls only while the snapshot is
//! of the current generation ([`View::current`], [`view_at`]).
//!
//! # Lock order
//!
//! A thread that holds more than one lock takes them in this order, and
//! never one earlier in it while it holds a later one:
//!
//! 1. a device's [`Slot`] (one device at a time; nothing takes two);
//! 2. the named device mutex rzproto takes when it opens the device,
//!    which another program (rzctl) may hold too;
//! 3. the registry (`REGISTRY`);
//! 4. a device's links (`Dev::links`, with their generation);
//! 5. a device's snapshot (`Dev::snapshot`).
//!
//! The rest are leaves, taken last and with nothing taken under them:
//! a device's queued changes ([`Changes`]), the unit its battery reads
//! belong to (`Dev::unit`), its event listener (`Dev::listener`) and the
//! DPI it last reported (`Dev::reported`), the sweep queue, the settings window's queue
//! of results, the lighting module's dimmed effects, the battery
//! history's two locks ([`crate::history::store`]) and rzproto's ledgers.
//! Code that holds the registry, the links or the snapshot calls nothing
//! that talks to a device, and the closures [`Dev::edit_at`] runs take no
//! lock. The settings window's own state
//! lives on its UI thread and is never locked.

use std::any::TypeId;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rzproto::catalog::{
    BrightnessKind, Cap, DpiCmd, GameModeCmd, PerfMode, SerialFraming, Span, TransportSpec,
};
use rzproto::io::events::Stopper;
use rzproto::ledger::LedgerId;
use rzproto::{Battery, Category, DeviceInfo, DpiStages, Found, Link, Session};

use crate::history;
use crate::i18n::t;
use crate::model::DeviceView;

/// A connected device, for as long as it stays connected.
pub type DevId = u32;

/// A device's link generation: see the module's "Link generations".
/// Starts at 1; 0 is "never read".
pub type Gen = u64;

/// What a piece of work acts on: the device, and the link generation of
/// the data it was made from. It runs only while that is the device's
/// current generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bound {
    pub id: DevId,
    pub gen: Gen,
}

/// Which device a set of links is: the `nth` connected unit of a product.
/// Slots are kept by key, so the settings window and the registry lock the
/// same device the same way, and the window follows a device by its key
/// while it comes and goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DevKey {
    /// The PID that names the product ([`DeviceInfo::product`]); the PID
    /// itself for one the catalog does not know.
    pub product: u16,
    pub nth: u8,
}

// ---- grouping enumerated links into devices ------------------------------------

fn product(f: &Found) -> u16 {
    f.info.map_or(f.pid, |i| i.product)
}

/// The cable first, then the dongle, then Bluetooth.
fn link_rank(link: Link) -> usize {
    match link {
        Link::Wired => 0,
        Link::Dongle => 1,
        Link::Bluetooth => 2,
    }
}

/// Mice first, then keyboards and keypads, then the rest; PIDs the
/// catalog does not know last.
fn category_rank(c: Option<Category>) -> u8 {
    match c {
        Some(Category::Mouse) => 0,
        Some(Category::Keyboard) => 1,
        Some(Category::Keypad) => 2,
        Some(_) => 3,
        None => 4,
    }
}

/// Groups enumerated PIDs into devices: the links of one product (cable,
/// dongle, Bluetooth) are one device, the cable first, while each link has
/// at most one unit. Enumeration has no serial number that would tell
/// which cable goes with which dongle, so with two units on any link of a
/// product every link is a device of its own: wrongly joined, a change
/// meant for one unit could go to the other. Mice come first, then
/// keyboards, then the rest.
pub fn group(found: Vec<Found>) -> Vec<(DevKey, Vec<Found>)> {
    let mut products: Vec<(u16, [Vec<Found>; 3])> = Vec::new();
    for f in found {
        let p = product(&f);
        let i = match products.iter().position(|(q, _)| *q == p) {
            Some(i) => i,
            None => {
                products.push((p, Default::default()));
                products.len() - 1
            }
        };
        products[i].1[link_rank(f.link)].push(f);
    }
    let mut out = Vec::new();
    for (p, mut links) in products {
        for l in &mut links {
            l.sort_by_key(|f| (f.container, f.pid));
        }
        let devices: Vec<Vec<Found>> = if links.iter().all(|l| l.len() <= 1) {
            vec![links.into_iter().flatten().collect()]
        } else {
            links.into_iter().flatten().map(|f| vec![f]).collect()
        };
        for (nth, device) in devices.into_iter().enumerate() {
            let key = DevKey {
                product: p,
                nth: nth.min(u8::MAX as usize) as u8,
            };
            out.push((key, device));
        }
    }
    out.sort_by_key(|(k, links)| (category_rank(links[0].category()), k.product, k.nth));
    out
}

fn has_battery_cap(info: &DeviceInfo) -> bool {
    info.has(|c| matches!(c, Cap::Battery { .. }))
}

/// Whether rztray reads the battery of an entry over a serial port: the
/// Kraken V3 Pro, through a session.
fn serial_battery(info: &DeviceInfo) -> bool {
    has_battery_cap(info)
        && info.transport
            == TransportSpec::Serial {
                framing: SerialFraming::Nxp,
            }
}

/// Whether rztray reads the battery of an entry over Bluetooth LE: an
/// entry on the 8-byte-header GATT framing ([`rzproto::ble::talks`]) with
/// a battery. Nothing
/// else: Bluetooth has no session yet.
fn ble_battery(info: &DeviceInfo) -> bool {
    has_battery_cap(info) && rzproto::ble::talks(info)
}

/// Whether an entry has a battery rztray reads: [`Quick::battery`],
/// without the rest of its quick settings.
fn reads_battery(info: &DeviceInfo) -> bool {
    if info.p25().is_none() {
        return serial_battery(info) || ble_battery(info);
    }
    has_battery_cap(info)
}

/// Whether rztray opens a session to an entry: on the 90-byte report, for audio
/// rzproto implements on another HID family or a serial port, for the AIO
/// cooler or capture card on theirs, or for the battery over a serial port.
fn opens_session(info: &DeviceInfo) -> bool {
    info.p25().is_some()
        || crate::model::audio::usable(info)
        || crate::model::accessory::own_family(info)
        || serial_battery(info)
}

/// Whether rztray can talk to a link through a session ([`opens_session`]).
fn usable(f: &Found) -> bool {
    f.info.is_some_and(opens_session)
}

/// Whether rztray reads a link's battery over Bluetooth LE: its entry
/// has one ([`ble_battery`]) and enumeration found its GATT service.
fn over_ble(f: &Found) -> bool {
    f.info.is_some_and(ble_battery) && rzproto::io::ble::service_of(f).is_some()
}

/// How rztray reaches a device: the first link it opens a session to,
/// else (`true`) the first it reads over Bluetooth LE.
fn reach(links: &[Found]) -> Option<(&Found, bool)> {
    match links.iter().find(|f| usable(f)) {
        Some(f) => Some((f, false)),
        None => links.iter().find(|f| over_ble(f)).map(|f| (f, true)),
    }
}

/// Whether an entry is a webcam whose controls the settings window reads
/// through its video interface (docs/protocol.md, section 1.6). Cameras are not
/// [`View::usable`]: the tray, the flyout and the battery pass never talk
/// to them.
pub fn is_camera(info: &DeviceInfo) -> bool {
    info.transport == TransportSpec::Uvc && info.has(|c| matches!(c, Cap::Camera { .. }))
}

// ---- what the flyout and the tray show -----------------------------------------------

/// The quick settings of an entry the flyout shows, and whether it has a
/// battery. Only the command variants rzproto implements count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quick {
    pub battery: bool,
    /// DPI stage chips: only on a stage table (`04/06`), not on mice with
    /// one DPI value.
    pub dpi: bool,
    /// The polling rates, in Hz, in any of the three encodings.
    pub polling: Option<&'static [u16]>,
    /// The LED region whose brightness the flyout sets.
    pub brightness: Option<u8>,
    pub game_mode: bool,
    /// A laptop's performance modes.
    pub perf: Option<&'static [PerfMode]>,
    /// A headset's sidetone switch, on any audio family rzproto
    /// implements.
    pub sidetone: bool,
    /// A speaker's own volume and its range, on any audio family rzproto
    /// implements.
    pub volume: Option<Span<u8>>,
}

impl Quick {
    pub fn of(info: &DeviceInfo) -> Quick {
        let mut q = Quick {
            sidetone: crate::model::audio::quick_sidetone(info),
            volume: crate::model::audio::quick_volume(info),
            ..Quick::default()
        };
        q.battery = reads_battery(info);
        if info.p25().is_none() {
            return q;
        }
        q.brightness = crate::model::lighting::quick_region(info.caps);
        for cap in info.caps {
            match cap {
                Cap::Dpi {
                    cmd: DpiCmd::Stages0406,
                    ..
                } => q.dpi = true,
                Cap::Polling { rates, .. } if !rates.is_empty() => q.polling = Some(rates),
                Cap::GameMode {
                    cmd: GameModeCmd::Led0300 | GameModeCmd::Selection5a | GameModeCmd::Laptop08,
                } => q.game_mode = true,
                Cap::Thermal { modes, .. } if !modes.is_empty() => q.perf = Some(modes),
                _ => {}
            }
        }
        q
    }

    /// Whether it has a control in the flyout.
    pub fn controls(&self) -> bool {
        self.dpi
            || self.polling.is_some()
            || self.brightness.is_some()
            || self.game_mode
            || self.perf.is_some()
            || self.sidetone
            || self.volume.is_some()
    }
}

/// What the tray and the flyout show of one device: its last read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// The link generation it was read under; 0 before the first read.
    /// Its values are that generation's unit's: a flyout click on them
    /// acts under it ([`View::bound`]).
    pub gen: Gen,
    /// The link the last read went over.
    pub link: Option<Link>,
    /// The last read got through (with a battery: the battery answered).
    pub answered: bool,
    pub battery: Option<Battery>,
    pub stages: Option<DpiStages>,
    pub polling: Option<u16>,
    pub brightness: Option<u8>,
    pub game_mode: Option<bool>,
    /// A laptop's performance mode: `None` until read, `Some(None)` when
    /// its fans are in different modes.
    pub perf_mode: Option<Option<u8>>,
    /// A headset's sidetone, on or off.
    pub sidetone: Option<bool>,
    /// A speaker's own volume.
    pub volume: Option<u8>,
    /// Why there is no data, or why the last change failed.
    pub problem: Option<String>,
}

impl Snapshot {
    pub fn online(&self) -> bool {
        self.answered
    }
}

/// The quick settings of a [`Snapshot`] as a read of the settings window
/// got them, for the snapshot to take instead of a read of the tray's own
/// ([`Dev::fill_at`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuickRead {
    pub stages: Option<DpiStages>,
    pub polling: Option<u16>,
    pub brightness: Option<u8>,
    pub game_mode: Option<bool>,
    pub perf_mode: Option<Option<u8>>,
    pub sidetone: Option<bool>,
    pub volume: Option<u8>,
}

impl QuickRead {
    /// What `v` says of the quick settings the tray's read asks its
    /// device for, each as that read would have it. `None` when it does
    /// not say them all (one the device refused, or one the window does
    /// not read): the tray then reads the device itself.
    pub fn of(v: &DeviceView) -> Option<QuickRead> {
        let q = Quick::of(v.info);
        let mut l = QuickRead::default();
        if q.dpi {
            l.stages = Some(v.dpi.stages.clone()?);
        }
        if q.polling.is_some() {
            l.polling = Some(v.polling.hz?);
        }
        if let Some(region) = q.brightness {
            let r = v.lighting.region(region)?;
            let percent = r.brightness?;
            // The flyout shows none while the host applies it and the
            // effect has no colours to dim: the effect says which.
            if v.lighting.brightness == BrightnessKind::Software {
                r.effect.as_ref()?;
            }
            l.brightness = v.lighting.brightness_shown(r).then_some(percent);
        }
        if q.game_mode {
            l.game_mode = Some(v.game_mode?);
        }
        if q.perf.is_some() {
            l.perf_mode = Some(v.thermal.perf.as_ref()?.mode());
        }
        if q.sidetone {
            l.sidetone = Some(v.audio.sidetone?);
        }
        if q.volume.is_some() {
            l.volume = Some(v.audio.volume?);
        }
        Some(l)
    }
}

/// How often a device's snapshot had changed when a read of the settings
/// window began ([`stamp`]): the snapshot takes what that read got only
/// while it is still so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp(u64);

/// What became of a read of the settings window handed to a snapshot
/// ([`Dev::fill_at`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filled {
    /// The snapshot said the same already: nothing new to show.
    Same,
    /// The snapshot took it: the tray and the flyout show it.
    Changed,
    /// Not taken: the tray reads the device itself.
    No,
}

/// One device as the UI sees it: a copy, taken on the UI thread.
#[derive(Clone, Debug)]
pub struct View {
    pub id: DevId,
    pub key: DevKey,
    /// The preferred link's entry; `None` for a PID the catalog does not know.
    pub info: Option<&'static DeviceInfo>,
    /// Whether rztray can talk to it through a session.
    pub usable: bool,
    /// Reached over Bluetooth LE only, for its battery: no session, so
    /// no flyout controls and no settings pages.
    pub ble: bool,
    pub quick: Quick,
    pub snapshot: Snapshot,
    /// Its link generation now. When it changes (a cable plugged in or
    /// pulled), what was read from the device may be another unit's: the
    /// settings window drops its view and reads it again, and the flyout
    /// shows no controls until the snapshot is read again.
    pub gen: Gen,
    /// The battery history of what is behind its links now: known once
    /// a battery read of the current generation got through.
    pub unit: Option<history::Id>,
}

impl View {
    /// What a click on its snapshot acts on: the snapshot's generation.
    pub fn bound(&self) -> Bound {
        Bound {
            id: self.id,
            gen: self.snapshot.gen,
        }
    }

    /// Whether its snapshot was read under its current generation: only
    /// then does the flyout offer its controls.
    pub fn current(&self) -> bool {
        self.snapshot.gen == self.gen
    }

    /// The name without "Razer": "Viper V4 Pro".
    pub fn name(&self) -> String {
        match self.info {
            Some(i) => short_name(i.name).to_string(),
            None => format!("Razer device {:04X}", self.key.product),
        }
    }

    pub fn category(&self) -> Option<Category> {
        self.info.map(|i| i.category)
    }

    /// Whether rztray reads anything from it: through a session, or its
    /// battery over Bluetooth LE.
    pub fn reads(&self) -> bool {
        self.usable || self.ble
    }

    /// Whether it has a battery rztray can read.
    pub fn has_battery(&self) -> bool {
        self.reads() && self.quick.battery
    }

    /// Whether the flyout has a section for it: a quick setting or a battery.
    pub fn in_flyout(&self) -> bool {
        self.reads() && (self.quick.controls() || self.quick.battery)
    }

    /// Whether it is a camera: see [`is_camera`].
    pub fn is_camera(&self) -> bool {
        self.info.is_some_and(is_camera)
    }

    /// Whether the settings window can read and change it: through a
    /// session, or a camera. Not over Bluetooth LE: its sidebar card
    /// shows the battery, its page that rztray cannot change it yet.
    pub fn in_window(&self) -> bool {
        self.usable || self.is_camera()
    }
}

/// A product name without the brand: "Razer Viper V4 Pro" is "Viper V4 Pro".
pub fn short_name(name: &str) -> &str {
    name.strip_prefix("Razer ").unwrap_or(name)
}

/// Whose battery the tray icon shows; stored in the registry like the
/// language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconShows {
    /// Nothing was picked: the mouse, else the keyboard, else the lowest
    /// battery. The settings never offer it by a name of its own: they
    /// show what it comes to ([`IconShows::resolved`]).
    Auto,
    /// The device with the lowest charge.
    Lowest,
    /// One product ([`DevKey::product`]), its first unit; as
    /// [`IconShows::Auto`] while none is connected.
    Device(u16),
}

impl IconShows {
    /// How it is stored; `None` while nothing was picked.
    pub fn code(self) -> Option<String> {
        match self {
            IconShows::Auto => None,
            IconShows::Lowest => Some("lowest".to_string()),
            IconShows::Device(p) => Some(format!("device:{p:04x}")),
        }
    }

    /// Anything unknown is the default.
    pub fn from_code(code: Option<&str>) -> IconShows {
        let Some(code) = code.map(|c| c.trim().to_ascii_lowercase()) else {
            return IconShows::Auto;
        };
        let product = code
            .strip_prefix("device:")
            .filter(|hex| hex.len() == 4 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|hex| u16::from_str_radix(hex, 16).ok());
        match product {
            Some(p) => IconShows::Device(p),
            None if code == "lowest" => IconShows::Lowest,
            None => IconShows::Auto,
        }
    }

    /// What it comes to with `views` connected, for the settings to show:
    /// itself once picked; before that the mouse's product, else the
    /// keyboard's, else the lowest battery, as the icon does
    /// ([`icon_levels`]).
    pub fn resolved(self, views: &[View]) -> IconShows {
        if self != IconShows::Auto {
            return self;
        }
        let first = |cats: &[Category]| {
            views
                .iter()
                .filter(|v| v.has_battery())
                .find(|v| v.category().is_some_and(|c| cats.contains(&c)))
                .map(|v| IconShows::Device(v.key.product))
        };
        first(&[Category::Mouse])
            .or_else(|| first(&[Category::Keyboard, Category::Keypad]))
            .unwrap_or(IconShows::Lowest)
    }

    /// What the settings call a choice they show ([`IconShows::resolved`]):
    /// a product by its name.
    pub fn label(self) -> String {
        match self {
            IconShows::Auto | IconShows::Lowest => t().icon_lowest.to_string(),
            IconShows::Device(p) => product_name(p),
        }
    }
}

/// A product's name without the brand, as [`View::name`] has it.
fn product_name(product: u16) -> String {
    match rzproto::catalog::by_pid(product) {
        Some(i) => short_name(i.name).to_string(),
        None => format!("Razer device {product:04X}"),
    }
}

/// What the settings offer for the icon: every connected product with a
/// battery, `chosen` when it is a product that is not connected (it stays
/// the choice until it is back), then the lowest battery.
pub fn icon_choices(views: &[View], chosen: IconShows) -> Vec<IconShows> {
    let mut choices = Vec::new();
    let products = views
        .iter()
        .filter(|v| v.has_battery())
        .map(|v| IconShows::Device(v.key.product));
    let chosen = Some(chosen).filter(|c| matches!(c, IconShows::Device(_)));
    for c in products.chain(chosen) {
        if !choices.contains(&c) {
            choices.push(c);
        }
    }
    choices.push(IconShows::Lowest);
    choices
}

/// What the tray icon shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconLevels {
    /// The charge in digits. A device that is there but asleep keeps the
    /// icon (`None`, a dash): its battery is what the icon is about.
    pub shown: Option<Battery>,
    /// A bar per device with a battery, that of the digits first, then as
    /// the devices are listed; `None` for one without a reading.
    pub bars: Vec<Option<Battery>>,
}

/// The battery in the icon's digits, and every battery for its bars.
pub fn icon_levels(views: &[View], choice: IconShows) -> IconLevels {
    let with_battery: Vec<&View> = views.iter().filter(|v| v.has_battery()).collect();
    let first = |cats: &[Category]| {
        with_battery
            .iter()
            .position(|v| v.category().is_some_and(|c| cats.contains(&c)))
    };
    let mouse = || first(&[Category::Mouse]);
    let keyboard = || first(&[Category::Keyboard, Category::Keypad]);
    let lowest = || {
        with_battery
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.snapshot.battery.map(|b| (i, b.percent)))
            .min_by_key(|&(_, percent)| percent)
            .map(|(i, _)| i)
    };
    let auto = || mouse().or_else(keyboard);
    let device = match choice {
        IconShows::Auto => auto(),
        IconShows::Lowest => None,
        IconShows::Device(p) => with_battery
            .iter()
            .position(|v| v.key.product == p)
            .or_else(auto),
    }
    .or_else(lowest);
    let battery = |i: usize| with_battery[i].snapshot.battery;
    IconLevels {
        shown: device.and_then(battery),
        bars: device
            .into_iter()
            .chain((0..with_battery.len()).filter(|i| Some(*i) != device))
            .map(battery)
            .collect(),
    }
}

/// The battery the icon shows in digits.
#[cfg(test)]
pub fn icon_battery(views: &[View], choice: IconShows) -> Option<Battery> {
    icon_levels(views, choice).shown
}

/// The tray's line for a device with a battery: "Viper V4 Pro 57%",
/// "BlackWidow V3 Pro 80% (charging)", "Viper V4 Pro: no answer".
pub fn battery_line(v: &View) -> String {
    let text = t();
    match v.snapshot.battery {
        Some(b) => {
            let mut line = format!("{} {}%", v.name(), b.percent);
            if b.charging {
                line.push_str(text.charging_paren);
            }
            line
        }
        None if v.snapshot.problem.is_some() => {
            format!("{}: {}", v.name(), text.no_answer_lower)
        }
        None => v.name(),
    }
}

/// The devices with a row in the tray's menu, which is its name and opens
/// its settings: those rztray reads or the settings window has pages for.
pub fn menu_devices(views: &[View]) -> Vec<&View> {
    views
        .iter()
        .filter(|v| v.reads() || v.in_window())
        .collect()
}

/// The lines the tooltip shows: one per device with a battery; without
/// any, the names of the devices rztray talks to.
pub fn status_lines(views: &[View]) -> Vec<String> {
    let lines: Vec<String> = views
        .iter()
        .filter(|v| v.has_battery())
        .map(battery_line)
        .collect();
    if !lines.is_empty() {
        return lines;
    }
    views.iter().filter(|v| v.reads()).map(View::name).collect()
}

/// The shell's tooltip limit, in UTF-16 units without the final NUL.
pub const TIP_MAX: usize = 127;

/// The tooltip: the status lines, as many whole ones as fit in `max`
/// UTF-16 units (the first cut short when even it does not fit).
pub fn tooltip(lines: &[String], max: usize) -> String {
    if lines.is_empty() {
        return cut(&format!("rztray: {}", t().no_devices_lower), max);
    }
    let mut tip = String::new();
    for line in lines {
        let sep = usize::from(!tip.is_empty());
        if tip.encode_utf16().count() + sep + line.encode_utf16().count() > max {
            break;
        }
        if sep == 1 {
            tip.push('\n');
        }
        tip.push_str(line);
    }
    if tip.is_empty() {
        tip = cut(&lines[0], max);
    }
    tip
}

/// `s` cut to at most `max` UTF-16 units, on a character boundary.
fn cut(s: &str, max: usize) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= max
        })
        .collect()
}

// ---- the slot lock -------------------------------------------------------------------

/// One device's lock within rztray, and the threads waiting for it.
#[derive(Default)]
pub struct Slot {
    lock: Mutex<()>,
    /// Threads of this process waiting for `lock`. A long read lets them
    /// in between its holds: the lock is not fair and would go straight
    /// back to it.
    waiting: AtomicUsize,
}

impl Slot {
    pub fn lock(&self) -> MutexGuard<'_, ()> {
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        guard
    }

    /// [`lock`](Self::lock) for a read that may be called off: `None` when
    /// `cancel` says so once the lock is held. A read that waited behind
    /// a long one (rztray exiting, the settings window closed meanwhile)
    /// then lets the device go without sending anything.
    pub fn lock_unless(&self, cancel: Option<&dyn Fn() -> bool>) -> Option<MutexGuard<'_, ()>> {
        let guard = self.lock();
        (!cancel.is_some_and(|c| c())).then_some(guard)
    }

    /// Waits, up to 100 ms, until no other thread waits for the device.
    pub fn let_others_in(&self) {
        for _ in 0..50 {
            if self.waiting.load(Ordering::SeqCst) == 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

// ---- queues ----------------------------------------------------------------------------

/// Counts a read asked for in `reads`: 0 none on its way, 1 one, 2 one and
/// another asked for after it (it may have read before a change that asks
/// for this). True when it should start a worker, false when one runs and
/// will read once more.
pub fn start_read(reads: &AtomicU8) -> bool {
    let mut n = reads.load(Ordering::Acquire);
    while n < 2 {
        match reads.compare_exchange_weak(n, n + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return n == 0,
            Err(now) => n = now,
        }
    }
    false
}

/// A worker finished a read; true when nothing more was asked for.
pub fn read_done(reads: &AtomicU8) -> bool {
    reads.fetch_sub(1, Ordering::AcqRel) == 1
}

/// Makes the stage whose DPI is `x` by `y` the active one: what the device
/// reported after its DPI button was pressed. False, with nothing
/// changed, unless exactly one stage has that DPI: the device is read
/// again then.
pub fn dpi_reported(stages: &mut DpiStages, x: u16, y: u16) -> bool {
    let mut hits = stages
        .stages
        .iter()
        .enumerate()
        .filter(|(_, d)| d.x == x && d.y == y)
        .map(|(i, _)| i);
    match (hits.next(), hits.next()) {
        (Some(i), None) => {
            stages.active = u8::try_from(i + 1).unwrap_or(stages.active);
            true
        }
        _ => false,
    }
}

/// Changes waiting for one device, and whether a worker runs them. Clicks
/// made while the device is busy (the settings window's key read) land in
/// order, and of those for one setting only the last counts.
pub struct Changes<T> {
    slot: Mutex<Waiting<T>>,
}

struct Waiting<T> {
    /// By setting (the type of the closure that makes the change: each
    /// flyout control has its own), oldest first.
    ops: VecDeque<(TypeId, T)>,
    running: bool,
}

impl<T> Default for Changes<T> {
    fn default() -> Self {
        Changes {
            slot: Mutex::new(Waiting {
                ops: VecDeque::new(),
                running: false,
            }),
        }
    }
}

impl<T> Changes<T> {
    fn slot(&self) -> MutexGuard<'_, Waiting<T>> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Leaves `op` for the worker, replacing a waiting one of the same
    /// setting; true when no worker runs and one should start.
    pub fn put(&self, setting: TypeId, op: T) -> bool {
        let mut w = self.slot();
        match w.ops.iter_mut().find(|(s, _)| *s == setting) {
            Some(waiting) => waiting.1 = op,
            None => w.ops.push_back((setting, op)),
        }
        !std::mem::replace(&mut w.running, true)
    }

    /// The worker's next change; `None` when there is none, and the worker
    /// then stops.
    pub fn take(&self) -> Option<T> {
        let mut w = self.slot();
        let op = w.ops.pop_front().map(|(_, op)| op);
        w.running = op.is_some();
        op
    }
}

/// What a pass over the devices does after enumerating. Every pass reads
/// the devices its enumeration found new in full, so a bigger pass can
/// stand for a smaller one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sweep {
    /// Only enumerate (a device change); new devices are read.
    Enumerate,
    /// The 60-second read: each battery, one after another, and new
    /// devices in full.
    Battery,
    /// Everything the tray and the flyout show (the flyout opens, Refresh).
    Full,
}

/// The devices a pass reads after enumerating.
#[derive(Default)]
pub struct Reads {
    /// Read in full, each on a worker of its own.
    pub full: Vec<Arc<Dev>>,
    /// Only the battery, one after another on the pass's worker.
    pub battery: Vec<Arc<Dev>>,
}

impl Sweep {
    /// What the pass reads, given the connected `devices` and the `fresh`
    /// ones its enumeration found.
    pub fn reads(self, devices: &[Arc<Dev>], fresh: Vec<Arc<Dev>>) -> Reads {
        match self {
            Sweep::Enumerate => Reads {
                full: fresh,
                battery: Vec::new(),
            },
            Sweep::Full => Reads {
                full: devices.to_vec(),
                battery: Vec::new(),
            },
            Sweep::Battery => {
                let battery = devices
                    .iter()
                    .filter(|d| !fresh.iter().any(|f| Arc::ptr_eq(f, d)))
                    .filter(|d| d.has_battery())
                    .cloned()
                    .collect();
                Reads {
                    full: fresh,
                    battery,
                }
            }
        }
    }
}

impl Sweep {
    /// Whether the pass enumerates first. The 60-second battery read does
    /// not: it reads the devices the registry has, which device change
    /// notifications, Refresh and resume keep up to date.
    pub fn enumerates(self) -> bool {
        self != Sweep::Battery
    }
}

/// A pass to run: what it reads, and whether it enumerates first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pass {
    pub sweep: Sweep,
    pub enumerate: bool,
}

/// Passes asked for, and whether a worker runs them. A pass asked for
/// while one runs follows it; of several waiting, the one that reads the
/// most stands for all, and it enumerates if any of them would have.
#[derive(Default)]
pub struct Sweeps {
    running: bool,
    next: Option<Sweep>,
    enumerate: bool,
}

impl Sweeps {
    pub const fn new() -> Self {
        Sweeps {
            running: false,
            next: None,
            enumerate: false,
        }
    }

    /// True when no worker runs and one should start.
    pub fn ask(&mut self, s: Sweep) -> bool {
        self.next = self.next.max(Some(s));
        self.enumerate |= s.enumerates();
        !std::mem::replace(&mut self.running, true)
    }

    /// The worker's next pass; `None` stops it.
    pub fn take(&mut self) -> Option<Pass> {
        let pass = self.next.take().map(|sweep| Pass {
            sweep,
            enumerate: std::mem::take(&mut self.enumerate),
        });
        self.running = pass.is_some();
        pass
    }
}

/// Whether rztray still takes work, and the writes it accepted that have
/// not finished. Exit closes it, then waits (a bounded time) for the
/// writes: a change the user made is not cut off, nor one of several
/// commands left half done. Reads are dropped.
///
/// The two sides cross: a writer counts itself, then looks whether the
/// gate is closed; the ending closes it, then looks at the count. For one
/// of them always to see the other, all four accesses are sequentially
/// consistent: with weaker orderings both could read the old value, and
/// the ending would see no write while one was accepted.
pub struct Gate {
    closed: AtomicBool,
    writes: AtomicUsize,
}

/// One accepted write, counted until it is dropped.
pub struct WriteGuard(&'static Gate);

impl Drop for WriteGuard {
    fn drop(&mut self) {
        self.0.writes.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Gate {
    pub const fn new() -> Self {
        Gate {
            closed: AtomicBool::new(false),
            writes: AtomicUsize::new(0),
        }
    }

    /// Accepts a write, unless rztray is closing.
    pub fn accept(&'static self) -> Option<WriteGuard> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        let guard = WriteGuard(self);
        // Checked after counting: a write accepted while `close` runs is
        // either refused here or counted before `pending` is read.
        (!self.closed()).then_some(guard)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Accepted writes still running or queued.
    pub fn pending(&self) -> usize {
        self.writes.load(Ordering::SeqCst)
    }
}

impl Default for Gate {
    fn default() -> Self {
        Gate::new()
    }
}

#[cfg(test)]
mod gate_tests {
    use super::Gate;
    use std::sync::mpsc;
    use std::sync::{Arc, Barrier};

    /// A writer and the ending at the same moment, many times: whenever
    /// the writer was accepted, the ending saw it (the writer keeps its
    /// guard until the ending has looked).
    #[test]
    fn the_ending_never_misses_an_accepted_write() {
        for round in 0..20_000 {
            let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
            let barrier = Arc::new(Barrier::new(2));
            let (looked, wait) = mpsc::channel::<()>();
            let at = Arc::clone(&barrier);
            let writer = std::thread::spawn(move || {
                at.wait();
                let guard = gate.accept();
                let accepted = guard.is_some();
                // Held until the ending has read the count.
                let _ = wait.recv();
                drop(guard);
                accepted
            });
            barrier.wait();
            gate.close();
            let seen = gate.pending();
            looked.send(()).unwrap();
            let accepted = writer.join().unwrap();
            assert!(
                !accepted || seen > 0,
                "round {round}: a write was accepted and the ending saw none"
            );
            assert_eq!(gate.pending(), 0);
            assert!(gate.accept().is_none());
        }
    }
}

static GATE: Gate = Gate::new();

/// Accepts a write for a device (the flyout's, the settings window's);
/// `None` once rztray is closing. Keep the guard until the write is done.
pub fn accept_write() -> Option<WriteGuard> {
    GATE.accept()
}

/// rztray is closing: no new work, and reads still waiting are dropped.
pub fn close() {
    GATE.close();
}

pub fn closing() -> bool {
    GATE.closed()
}

/// Writes accepted before [`close`] that have not finished.
pub fn writes_pending() -> usize {
    GATE.pending()
}

// ---- the registry ------------------------------------------------------------------------

/// A change for a device's worker.
pub type Op = Box<dyn FnOnce(&mut Session) -> rzproto::Result<()> + Send>;

/// A queued change and the generation it was made under: the snapshot's
/// the user clicked on.
type Queued = (Gen, Op);

/// A device's links and their generation, changed together.
struct Links {
    /// Its enumerated links, the preferred first. Shared with the work
    /// that opens them ([`Reached`]), which takes no copy: a change of
    /// links puts a new list here.
    found: Arc<Vec<Found>>,
    gen: Gen,
}

/// The links work may open ([`Dev::reach_at`]): the device's own list as
/// it was when the work took the device, not a copy of it.
#[derive(Debug)]
pub struct Reached {
    links: Arc<Vec<Found>>,
    /// Which of them, when not all: the device has links of other units
    /// too.
    only: Option<Vec<usize>>,
}

impl Reached {
    /// The links, the preferred first.
    pub fn iter(&self) -> impl Iterator<Item = &Found> + '_ {
        self.links
            .iter()
            .enumerate()
            .filter(|(i, _)| match &self.only {
                Some(only) => only.contains(i),
                None => true,
            })
            .map(|(_, f)| f)
    }
}

/// Why work did not get the device.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its generation is not the device's current one: dropped.
    Stale,
    /// The device left the registry.
    Gone,
}

/// Which history a device's battery reads go to: learned from a read of
/// one link generation and good for that generation only, like
/// everything read from the device (the module's "Link generations").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Unit {
    gen: Gen,
    /// The serial number was asked for under this generation, or an
    /// answer about it was taken: it is not asked again, whatever came
    /// back.
    asked: bool,
    id: Option<history::Id>,
}

impl Unit {
    /// The history under `gen`, once known.
    fn at(&self, gen: Gen) -> Option<history::Id> {
        self.id.filter(|_| self.gen == gen)
    }

    /// Moves on to `gen`; false for a generation that is over.
    fn enter(&mut self, gen: Gen) -> bool {
        if gen > self.gen {
            *self = Unit {
                gen,
                ..Unit::default()
            };
        }
        gen == self.gen
    }

    /// Whether a session of generation `gen` asks the unit for its serial
    /// number now: true once per generation, and remembered before the
    /// request goes out, so that it is the only one whether it is
    /// answered, fails or never returns.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn ask(&mut self, gen: Gen) -> bool {
        self.enter(gen) && !std::mem::replace(&mut self.asked, true)
    }

    /// Takes what the one request of generation `gen` answered about the
    /// serial number of the unit behind the device `id` of `dev`
    /// (`None`: it failed, or the device has none to ask for); the
    /// history its reads go to. A unit that tells a serial number that
    /// names it ([`history::usable_serial`]) has a history of its own,
    /// kept in a file: the same over its cable and its dongle, and never
    /// another unit's. Anything else gets a history for this device and
    /// this generation only, kept in memory: where a device sits among
    /// the connected ones (`DevKey::nth`) says nothing about which unit
    /// it is, so nothing is stored or loaded on the strength of it. An
    /// answer of an older generation is dropped.
    fn learn(
        &mut self,
        dev: DevKey,
        id: DevId,
        gen: Gen,
        serial: Option<&str>,
    ) -> Option<history::Id> {
        if !self.enter(gen) {
            return None;
        }
        self.asked = true;
        if self.id.is_none() {
            self.id = Some(match serial.and_then(history::usable_serial) {
                Some(s) => history::Id::Stored(history::Key::of_serial(dev.product, s)),
                None => history::Id::Session(history::Source { dev: id, gen }),
            });
        }
        self.id
    }
}

/// A DPI a device reported, and the link generation it came in under.
type Reported = (Gen, u16, u16);

/// One connected device.
pub struct Dev {
    pub id: DevId,
    pub key: DevKey,
    links: Mutex<Links>,
    slot: Arc<Slot>,
    changes: Changes<Queued>,
    /// Reads on their way; see [`start_read`].
    refreshing: AtomicU8,
    snapshot: Mutex<Snapshot>,
    /// How often the snapshot changed: counted with `links` locked, so
    /// [`Dev::fill_at`] sees whether anything came in between.
    changed: AtomicU64,
    /// The unit its battery reads belong to.
    unit: Mutex<Unit>,
    /// The thread that waits for the device's own reports (the module's
    /// "Events"), and the link generation it listens under.
    listener: Mutex<Option<(Gen, Stopper)>>,
    /// How many DPI changes it reported, and the last one's link
    /// generation and DPI: a read tells by the count that one came while
    /// it ran.
    reported: Mutex<(usize, Option<Reported>)>,
    /// Set when it leaves the registry (unplugged, or another unit took
    /// its key): its queued changes are dropped, and nothing opens it.
    gone: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Called by the paths that take two of a device's locks, once they hold
/// the first: a test forces an interleaving there. Nothing in a build.
fn between_locks() {
    #[cfg(test)]
    tests::BETWEEN_LOCKS.with(|h| {
        if let Some(h) = &*h.borrow() {
            h();
        }
    });
}

impl Dev {
    pub fn links(&self) -> Vec<Found> {
        lock(&self.links).found.to_vec()
    }

    /// Its link generation now.
    pub fn gen(&self) -> Gen {
        lock(&self.links).gen
    }

    pub fn snapshot(&self) -> Snapshot {
        lock(&self.snapshot).clone()
    }

    /// Edits the snapshot while both the device's current generation and
    /// the snapshot's are `gen` (a change shown before the device confirms
    /// it, a battery read); otherwise it is left alone. Takes `links`, then
    /// `snapshot` (the module's "Lock order"); `f` takes no lock.
    pub fn edit_at(&self, gen: Gen, f: impl FnOnce(&mut Snapshot)) {
        let links = lock(&self.links);
        between_locks();
        if links.gen != gen {
            return;
        }
        let mut s = lock(&self.snapshot);
        if s.gen == gen {
            f(&mut s);
            self.changed.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// Stores a read made under `gen`, unless the device's links changed
    /// since: then it is dropped (the read that follows the change
    /// replaces the snapshot). True when stored. The links stay locked
    /// from the check through the store, so a change of links cannot
    /// come in between; `links` before `snapshot`, as everywhere.
    pub fn store_at(&self, gen: Gen, mut s: Snapshot) -> bool {
        let links = lock(&self.links);
        between_locks();
        if links.gen != gen {
            return false;
        }
        s.gen = gen;
        *lock(&self.snapshot) = s;
        self.changed.fetch_add(1, Ordering::AcqRel);
        true
    }

    /// How often the snapshot changed so far: taken by a read of the
    /// settings window once it holds the device, before its first request.
    pub fn stamp(&self) -> Stamp {
        Stamp(self.changed.load(Ordering::Acquire))
    }

    /// Hands the snapshot what a read of the settings window, made under
    /// `gen` and begun at `at`, got of the quick settings, so that the
    /// tray need not read them again. Taken only while that shows nothing
    /// a read of the tray's own would not: the device's and the
    /// snapshot's generation are `gen`; the snapshot's last read got
    /// through and left nothing to say (its battery, which the window
    /// does not read, is then the one the 60-second read keeps; a device
    /// that did not answer and a change that failed are for a read to
    /// clear); and nothing changed the snapshot since `at`: a read or a
    /// change that came in between is newer than what the window read.
    /// `links`, then `snapshot`, as everywhere.
    pub fn fill_at(&self, gen: Gen, at: Stamp, l: QuickRead) -> Filled {
        let links = lock(&self.links);
        between_locks();
        if links.gen != gen {
            return Filled::No;
        }
        let mut s = lock(&self.snapshot);
        if s.gen != gen || !s.answered || s.problem.is_some() || self.stamp() != at {
            return Filled::No;
        }
        let shown = QuickRead {
            stages: s.stages.take(),
            polling: s.polling,
            brightness: s.brightness,
            game_mode: s.game_mode,
            perf_mode: s.perf_mode,
            sidetone: s.sidetone,
            volume: s.volume,
        };
        let same = shown == l;
        s.stages = l.stages;
        s.polling = l.polling;
        s.brightness = l.brightness;
        s.game_mode = l.game_mode;
        s.perf_mode = l.perf_mode;
        s.sidetone = l.sidetone;
        s.volume = l.volume;
        if same {
            return Filled::Same;
        }
        self.changed.fetch_add(1, Ordering::AcqRel);
        Filled::Changed
    }

    /// The device as the UI sees it: its links and their generation, and
    /// the snapshot, taken together (`links`, then `snapshot`).
    pub fn view(&self) -> View {
        let links = lock(&self.links);
        between_locks();
        let gen = links.gen;
        let found = &links.found;
        let first = &found[0];
        let reach = reach(found);
        View {
            id: self.id,
            key: self.key,
            info: first.info,
            usable: reach.is_some_and(|(_, ble)| !ble),
            ble: reach.is_some_and(|(_, ble)| ble),
            quick: reach
                .and_then(|(f, _)| f.info)
                .map(Quick::of)
                .unwrap_or_default(),
            snapshot: self.snapshot(),
            gen,
            unit: lock(&self.unit).at(gen),
        }
    }

    /// The battery history of what was read under `gen`, once a read
    /// learned it ([`Dev::learn_unit`]).
    #[cfg_attr(not(windows), allow(dead_code))]
    fn unit_at(&self, gen: Gen) -> Option<history::Id> {
        lock(&self.unit).at(gen)
    }

    /// Whether a session of generation `gen` asks for the serial number
    /// now: once per generation ([`Unit::ask`]).
    #[cfg_attr(not(windows), allow(dead_code))]
    fn ask_unit(&self, gen: Gen) -> bool {
        lock(&self.unit).ask(gen)
    }

    /// Takes what the request of generation `gen` answered about its
    /// unit's serial number ([`Unit::learn`]); the history its reads go
    /// to.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn learn_unit(&self, gen: Gen, serial: Option<&str>) -> Option<history::Id> {
        lock(&self.unit).learn(self.key, self.id, gen, serial)
    }

    /// The links work made under generation `gen` may open: those of the
    /// unit the device is reached through (else, for a camera, all of
    /// them), the preferred first. [`Refused::Stale`] when `gen` is not
    /// the current generation, [`Refused::Gone`] once the device left:
    /// the work is dropped then, not sent to a unit the device gained
    /// since. Enforces the module's "Link generations".
    pub fn reach_at(&self, gen: Gen) -> Result<Reached, Refused> {
        if self.gone() {
            return Err(Refused::Gone);
        }
        let links = lock(&self.links);
        if links.gen != gen {
            return Err(Refused::Stale);
        }
        let only = match reach(&links.found) {
            // Units are compared only when there is another link.
            Some((f, _)) if links.found.len() > 1 => {
                let unit = LedgerId::of(f);
                let own = |l: &Found| std::ptr::eq(l, f) || LedgerId::of(l) == unit;
                let only: Vec<usize> = (0..links.found.len())
                    .filter(|&i| own(&links.found[i]))
                    .collect();
                (only.len() < links.found.len()).then_some(only)
            }
            _ => None,
        };
        Ok(Reached {
            links: links.found.clone(),
            only,
        })
    }

    /// Every link of the device while `gen` is its current generation,
    /// the preferred first: for Save diagnostics, which reports them all
    /// ([`Holds`]).
    pub fn links_at(&self, gen: Gen) -> Result<Arc<Vec<Found>>, Refused> {
        if self.gone() {
            return Err(Refused::Gone);
        }
        let links = lock(&self.links);
        if links.gen != gen {
            return Err(Refused::Stale);
        }
        Ok(links.found.clone())
    }

    /// Whether work made under `gen` still acts on the device: asked
    /// again once the named device mutex is held.
    pub fn stale(&self, gen: Gen) -> bool {
        self.gone() || self.gen() != gen
    }

    /// Queues a change made under `gen`; see [`Changes::put`].
    #[cfg_attr(not(windows), allow(dead_code))]
    fn queue(&self, setting: TypeId, gen: Gen, op: Op) -> bool {
        self.changes.put(setting, (gen, op))
    }

    /// Whether rztray reaches it over Bluetooth LE only ([`View::ble`]).
    #[cfg_attr(not(windows), allow(dead_code))]
    fn ble_only(&self) -> bool {
        reach(&lock(&self.links).found).is_some_and(|(_, ble)| ble)
    }

    /// Whether rztray reads anything from it ([`View::reads`]), asked of
    /// its links alone: no view is made for it.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn reads(&self) -> bool {
        reach(&lock(&self.links).found).is_some()
    }

    /// Whether it has a battery rztray reads ([`View::has_battery`]),
    /// asked of its links alone.
    fn has_battery(&self) -> bool {
        reach(&lock(&self.links).found)
            .and_then(|(f, _)| f.info)
            .is_some_and(reads_battery)
    }

    fn category(&self) -> Option<Category> {
        lock(&self.links).found[0].category()
    }

    /// Whether it left the registry.
    pub fn gone(&self) -> bool {
        self.gone.load(Ordering::Acquire)
    }

    /// Ends the wait for its reports, if a thread waits.
    fn stop_listening(&self) {
        if let Some((_, stop)) = lock(&self.listener).take() {
            stop.stop();
        }
    }

    /// The worker's next change; none once the device is gone, and the
    /// changes still queued are dropped then: they were meant for it, not
    /// for whatever device has its key now.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn next_change(&self) -> Option<Queued> {
        if self.gone() {
            while self.changes.take().is_some() {}
            return None;
        }
        self.changes.take()
    }
}

/// A device held one link at a time, for work of one generation that
/// opens its links one after another (Save diagnostics): the tray and the
/// flyout get the device in between, and each link is opened only while
/// the generation is still the device's.
pub struct Holds<'a> {
    dev: &'a Dev,
    gen: Gen,
    held: Option<MutexGuard<'a, ()>>,
}

impl<'a> Holds<'a> {
    pub fn new(dev: &'a Dev, gen: Gen) -> Self {
        Holds {
            dev,
            gen,
            held: None,
        }
    }

    /// Lets go of the link held before, then takes the device for the
    /// next: refused, holding nothing, once the generation is not the
    /// device's or the device left.
    pub fn next(&mut self) -> Result<(), Refused> {
        self.held = None;
        self.dev.slot.let_others_in();
        let guard = self.dev.slot.lock();
        if self.dev.gone() {
            return Err(Refused::Gone);
        }
        if self.dev.gen() != self.gen {
            return Err(Refused::Stale);
        }
        self.held = Some(guard);
        Ok(())
    }

    /// Whether the work is stale or the device gone by now: asked once
    /// the named device mutex is held.
    pub fn stale(&self) -> bool {
        self.dev.stale(self.gen)
    }
}

/// The units a device's links are: the same unit on the same link has the
/// same id from one enumeration to the next (its container id, else its
/// path).
fn units(links: &[Found]) -> Vec<LedgerId> {
    links.iter().map(LedgerId::of).collect()
}

/// Whether `new` links are the same physical device as `old` ones: they
/// share a unit. A cable plugged in or pulled keeps the dongle.
fn same_unit(old: &[Found], new: &[Found]) -> bool {
    let old = units(old);
    units(new).iter().any(|u| old.contains(u))
}

/// The unit a device is reached through, among its links.
fn reach_unit(links: &[Found]) -> Option<LedgerId> {
    reach(links).map(|(f, _)| LedgerId::of(f))
}

/// The longest wait between two retries of a failed or partial
/// enumeration, in 60-second battery passes.
const RETRY_MAX: u32 = 15;

/// The connected devices, in the order the UI shows them.
pub struct Registry {
    next_id: DevId,
    devices: Vec<Arc<Dev>>,
    /// Every slot handed out, kept after its device leaves: the settings
    /// window may hold one.
    slots: Vec<(DevKey, Arc<Slot>)>,
    /// Whether an enumeration has finished, successfully or not: the
    /// window stops waiting for the first list.
    enumerated: bool,
    /// Failed or partial enumerations in a row.
    misses: u32,
    /// After one: battery passes to let go by before one enumerates
    /// again (`Some(0)`: the next one does). It doubles with each miss up
    /// to [`RETRY_MAX`], so a source that keeps failing is not enumerated
    /// every minute. Device changes, Refresh and resume enumerate anyway.
    retry_in: Option<u32>,
}

/// What an enumeration changed.
#[derive(Default)]
pub struct Update {
    /// Devices came, left or changed links.
    pub changed: bool,
    /// Devices that came, or whose link generation changed: to be read.
    pub fresh: Vec<Arc<Dev>>,
}

impl Registry {
    pub const fn new() -> Self {
        Registry {
            next_id: 1,
            devices: Vec::new(),
            slots: Vec::new(),
            enumerated: false,
            misses: 0,
            retry_in: None,
        }
    }

    pub fn slot(&mut self, key: DevKey) -> Arc<Slot> {
        if let Some((_, s)) = self.slots.iter().find(|(k, _)| *k == key) {
            return s.clone();
        }
        let s = Arc::new(Slot::default());
        self.slots.push((key, s.clone()));
        s
    }

    pub fn devices(&self) -> &[Arc<Dev>] {
        &self.devices
    }

    pub fn get(&self, id: DevId) -> Option<Arc<Dev>> {
        self.devices.iter().find(|d| d.id == id).cloned()
    }

    pub fn by_key(&self, key: DevKey) -> Option<Arc<Dev>> {
        self.devices.iter().find(|d| d.key == key).cloned()
    }

    pub fn enumerated(&self) -> bool {
        self.enumerated
    }

    /// Whether a pass enumerates first: when it asks to, before the first
    /// enumeration, and after a failed or partial one once its wait is
    /// over (the 60-second read then retries; no timer of its own). Each
    /// battery pass that does not counts the wait down.
    pub fn enumerates(&mut self, pass: Pass) -> bool {
        if pass.enumerate || !self.enumerated {
            return true;
        }
        match &mut self.retry_in {
            Some(0) => true,
            Some(n) => {
                *n -= 1;
                false
            }
            None => false,
        }
    }

    /// Records how an enumeration went: a complete one ends the retries,
    /// a failed or partial one waits twice as long as the last before the
    /// next (1, 2, 4, 8, then every 16 battery passes).
    fn enumeration_done(&mut self, complete: bool) {
        self.enumerated = true;
        if complete {
            self.misses = 0;
            self.retry_in = None;
        } else {
            let wait = 1u32
                .checked_shl(self.misses)
                .unwrap_or(u32::MAX)
                .saturating_sub(1);
            self.retry_in = Some(wait.min(RETRY_MAX));
            self.misses = self.misses.saturating_add(1);
        }
    }

    /// Takes a complete enumeration ([`group`]ed); see [`Registry::take`].
    #[cfg(test)]
    pub fn update(&mut self, groups: Vec<(DevKey, Vec<Found>)>) -> Update {
        self.take(groups, true)
    }

    /// Takes an enumeration. A device keeps its id, key, slot, snapshot
    /// and queue while one of its units is there ([`same_unit`]), whatever
    /// position enumeration gives it: B stays B when an identical A before
    /// it leaves. Of the groups sharing units with one device, the one
    /// with the unit it was reached through keeps it. A new device gets
    /// the lowest number of its product that is free. The id is the
    /// device's connection: work queued for an id never reaches another.
    /// When a kept device's links change, its link generation increases
    /// (see the module's "Link generations") and it is read again.
    ///
    /// After a partial pass (`complete` false) the devices it did not see
    /// stay, and those it saw keep their links and generation: their
    /// absence says nothing. New devices are added, but not from a unit
    /// a kept device still has: splitting a device waits for a complete
    /// pass, or one unit would belong to two devices.
    fn take(&mut self, groups: Vec<(DevKey, Vec<Found>)>, complete: bool) -> Update {
        self.enumerated = true;
        let old = self.devices.clone();
        let old_links: Vec<Vec<Found>> = old.iter().map(|d| d.links()).collect();
        let mut claimed = vec![false; old.len()];
        let mut matched: Vec<Option<usize>> = vec![None; groups.len()];
        // First the device whose own unit is in the group, then any device
        // that shares one.
        for first in [true, false] {
            for (g, (_, links)) in groups.iter().enumerate() {
                if matched[g].is_some() {
                    continue;
                }
                let new = units(links);
                let hit = old_links.iter().enumerate().position(|(i, was)| {
                    !claimed[i]
                        && if first {
                            reach_unit(was).is_some_and(|u| new.contains(&u))
                        } else {
                            same_unit(was, links)
                        }
                });
                if let Some(i) = hit {
                    claimed[i] = true;
                    matched[g] = Some(i);
                }
            }
        }
        let mut u = Update::default();
        let mut devices: Vec<Arc<Dev>> = Vec::with_capacity(groups.len());
        // Kept devices hold their keys; new ones take the free ones.
        let mut used: Vec<DevKey> = matched.iter().flatten().map(|&i| old[i].key).collect();
        if !complete {
            for (i, d) in old.iter().enumerate() {
                if !claimed[i] {
                    used.push(d.key);
                    devices.push(d.clone());
                }
            }
        }
        for ((key, links), m) in groups.into_iter().zip(matched) {
            let dev = match m {
                Some(i) => {
                    let dev = old[i].clone();
                    let mut was = lock(&dev.links);
                    if complete && *was.found != links {
                        u.changed = true;
                        was.found = Arc::new(links);
                        was.gen += 1;
                        u.fresh.push(dev.clone());
                    }
                    drop(was);
                    dev
                }
                // Partial: a unit a kept device still has stays with it.
                None if !complete && old_links.iter().any(|was| same_unit(was, &links)) => {
                    continue;
                }
                None => {
                    u.changed = true;
                    let nth = (0..=u8::MAX)
                        .find(|&n| {
                            !used.contains(&DevKey {
                                product: key.product,
                                nth: n,
                            })
                        })
                        .unwrap_or(u8::MAX);
                    let key = DevKey {
                        product: key.product,
                        nth,
                    };
                    used.push(key);
                    let dev = Arc::new(Dev {
                        id: self.next_id,
                        key,
                        links: Mutex::new(Links {
                            found: Arc::new(links),
                            gen: 1,
                        }),
                        slot: self.slot(key),
                        changes: Changes::default(),
                        refreshing: AtomicU8::new(0),
                        snapshot: Mutex::default(),
                        changed: AtomicU64::new(0),
                        unit: Mutex::default(),
                        listener: Mutex::default(),
                        reported: Mutex::default(),
                        gone: AtomicBool::new(false),
                    });
                    self.next_id = self.next_id.wrapping_add(1).max(1);
                    u.fresh.push(dev.clone());
                    dev
                }
            };
            devices.push(dev);
        }
        devices.sort_by_key(|d| (category_rank(d.category()), d.key.product, d.key.nth));
        u.changed |=
            devices.len() != old.len() || devices.iter().zip(&old).any(|(a, b)| !Arc::ptr_eq(a, b));
        for d in &old {
            if !devices.iter().any(|n| Arc::ptr_eq(n, d)) {
                d.gone.store(true, Ordering::Release);
                d.stop_listening();
            }
        }
        self.devices = devices;
        u
    }
}

impl Default for Registry {
    fn default() -> Self {
        Registry::new()
    }
}

/// Takes what an enumeration found. After a complete one, the devices
/// that are gone lose what was read from them (a device that comes back
/// is read again before a write) and their queued work ([`Dev::gone`]).
/// After a partial one, new devices are added and nothing is removed or
/// pruned. After one that failed, everything stays. Both make a later
/// battery pass enumerate again ([`Registry::enumerates`]).
#[cfg_attr(not(windows), allow(dead_code))]
fn take_enumeration(r: &mut Registry, found: rzproto::Result<rzproto::Enumeration>) -> Update {
    match found {
        Ok(e) => {
            if e.complete {
                rzproto::ledger::retain(&e.found);
            }
            r.enumeration_done(e.complete);
            r.take(group(e.found), e.complete)
        }
        Err(_) => {
            let first = !r.enumerated;
            r.enumeration_done(false);
            Update {
                changed: first,
                fresh: Vec::new(),
            }
        }
    }
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry::new());

fn registry() -> MutexGuard<'static, Registry> {
    lock(&REGISTRY)
}

/// A connected device.
pub fn device(id: DevId) -> Option<Arc<Dev>> {
    registry().get(id)
}

/// The connected devices, in the order the UI shows them.
pub fn views() -> Vec<View> {
    let devices = registry().devices().to_vec();
    devices.iter().map(|d| d.view()).collect()
}

pub fn view(id: DevId) -> Option<View> {
    let dev = registry().get(id)?;
    Some(dev.view())
}

/// What Windows says came or went (`WM_DEVICECHANGE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival<'a> {
    /// A device interface of a class the tray asked about, by its path.
    Interface(&'a str),
    /// A volume: a drive, a mounted image.
    Volume,
    /// Anything else, or nothing that could be read. A COM port is one:
    /// it names no vendor, and the Kraken V3 Pro is talked to through
    /// its own.
    Other,
}

/// Whether the devices are looked for again after it. Not after another
/// vendor's device, which can be none of ours ([`rzproto::io::concerns`]:
/// the paths the enumeration itself takes), nor after a volume; after
/// anything that is not told apart, they are.
pub fn concerns(a: Arrival) -> bool {
    match a {
        Arrival::Interface(path) => rzproto::io::concerns(path),
        Arrival::Volume => false,
        Arrival::Other => true,
    }
}

/// Whether the first enumeration has finished.
pub fn enumerated() -> bool {
    registry().enumerated()
}

/// The key of a connected device.
pub fn key_of(id: DevId) -> Option<DevKey> {
    registry().get(id).map(|d| d.key)
}

/// Edits a device's snapshot in place, for showing a change before the
/// device confirms it.
/// Only while the snapshot is of `b`'s generation.
pub fn update_snapshot(b: Bound, f: impl FnOnce(&mut Snapshot)) {
    let dev = registry().get(b.id);
    if let Some(dev) = dev {
        dev.edit_at(b.gen, f);
    }
}

/// The device of `b` as it is now, while what was shown of it (its
/// snapshot, of `b`'s generation) is still its current state: a flyout
/// click acts on it only then.
pub fn view_at(b: Bound) -> Option<View> {
    view(b.id).filter(|v| v.current() && v.snapshot.gen == b.gen)
}

/// Puts a battery read into a snapshot, the quick settings of the last
/// full read kept: the level, or why there is none, and the link it went
/// over. True when the snapshot is not what it was: only then is there
/// anything of it to redraw.
#[cfg_attr(not(windows), allow(dead_code))]
fn take_battery(s: &mut Snapshot, link: Option<Link>, read: Result<Battery, String>) -> bool {
    let (answered, battery, problem) = match read {
        Ok(b) => (true, Some(b), None),
        Err(e) => (false, None, Some(e)),
    };
    let link = link.or(s.link);
    let same =
        s.link == link && s.answered == answered && s.battery == battery && s.problem == problem;
    s.link = link;
    s.answered = answered;
    s.battery = battery;
    s.problem = problem;
    !same
}

/// The link generation of a connected device.
pub fn gen_of(id: DevId) -> Option<Gen> {
    let dev = registry().get(id)?;
    Some(dev.gen())
}

/// How often the snapshot of a connected device changed so far: see
/// [`Dev::stamp`].
#[cfg_attr(not(windows), allow(dead_code))]
pub fn stamp(id: DevId) -> Option<Stamp> {
    let dev = registry().get(id)?;
    Some(dev.stamp())
}

// ---- device I/O (Windows) ----------------------------------------------------------------

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use std::any::TypeId;
    use std::io;
    use std::sync::{Arc, Mutex, MutexGuard};

    use rzproto::cap::camera::{self, CameraSession};
    use rzproto::io::events::{self, Event, Listener, Stopper};
    use rzproto::{cap, BleSession, Category, Error, Session, Status};

    use super::{
        closing, lock, read_done, registry, start_read, Bound, Dev, DevKey, Filled, Gen, Pass,
        Quick, QuickRead, Reads, Refused, Snapshot, Stamp, Sweep, Sweeps,
    };
    use crate::history;
    use crate::i18n::t;
    use crate::tray;

    static SWEEPS: Mutex<Sweeps> = Mutex::new(Sweeps::new());

    /// Re-enumerates, then reads everything the tray and the flyout show,
    /// each device on a worker of its own.
    pub fn refresh() {
        sweep(Sweep::Full);
    }

    /// The 60-second pass: reads each battery of the devices the registry
    /// has, one device after another on one worker. It does not enumerate,
    /// unless the last enumeration failed or was partial, or none has run
    /// yet ([`super::Registry::enumerates`]).
    pub fn read_batteries() {
        sweep(Sweep::Battery);
    }

    /// A HID device came or went: re-enumerates and reads the new ones.
    pub fn devices_changed() {
        sweep(Sweep::Enumerate);
    }

    /// Re-enumerates and reads every device: the system resumed from sleep,
    /// and what the tray shows may be stale.
    pub fn resumed() {
        sweep(Sweep::Full);
    }

    fn sweep(s: Sweep) {
        if closing() || !lock(&SWEEPS).ask(s) {
            return;
        }
        std::thread::spawn(|| loop {
            // The queue's lock is let go before the pass runs.
            let next = lock(&SWEEPS).take();
            match next {
                Some(s) => run_sweep(s),
                None => break,
            }
        });
    }

    fn run_sweep(pass: Pass) {
        if closing() {
            return;
        }
        let enumerate = registry().enumerates(pass);
        let update = if enumerate {
            let found = rzproto::enumeration();
            super::take_enumeration(&mut registry(), found)
        } else {
            super::Update::default()
        };
        if update.changed {
            tray::post_devices();
        }
        let devices = registry().devices().to_vec();
        devices.iter().for_each(listen);
        let Reads { full, battery } = pass.sweep.reads(&devices, update.fresh);
        full.into_iter().for_each(refresh_device);
        for dev in battery {
            if closing() {
                return;
            }
            // The tray and the flyout show the snapshot only: nothing to
            // redraw while it is the same. The settings window also shows
            // what the read added to the battery history.
            if read_battery(&dev) || crate::settings::is_open() {
                tray::post_refreshed(dev.id);
            }
        }
    }

    /// Waits for what the device reports on its own (the module's
    /// "Events") on a thread of its own, under its current link
    /// generation; nothing when a thread waits under it already. One that
    /// waits under an older generation is stopped. Every pass calls this,
    /// so a wait that ended (the collections were gone for a moment, a
    /// sleep) begins again with the next one. The thread ends when the
    /// device is unplugged, leaves the registry or changes its links.
    fn listen(dev: &Arc<Dev>) {
        if closing() || dev.gone() {
            return;
        }
        let gen = dev.gen();
        let Ok(links) = dev.reach_at(gen) else {
            return;
        };
        let paths: Vec<String> = links
            .iter()
            .flat_map(|f| f.event_collections())
            .map(|c| c.path.clone())
            .collect();
        let stop = {
            let mut waiting = lock(&dev.listener);
            if waiting.as_ref().is_some_and(|(g, _)| *g == gen) {
                return;
            }
            if let Some((_, old)) = waiting.take() {
                old.stop();
            }
            if paths.is_empty() {
                return;
            }
            let Ok(stop) = Stopper::new() else {
                return;
            };
            *waiting = Some((gen, stop.clone()));
            stop
        };
        let dev = dev.clone();
        std::thread::spawn(move || {
            if let Ok(mut listener) = Listener::open(&paths, &stop) {
                while let Ok(Some(report)) = listener.wait() {
                    if closing() || dev.stale(gen) {
                        break;
                    }
                    if let Some(Event::Dpi { x, y }) = events::parse(&report) {
                        dpi_changed(&dev, gen, x, y);
                    }
                }
            }
            let mut waiting = lock(&dev.listener);
            if waiting.as_ref().is_some_and(|(g, _)| *g == gen) {
                *waiting = None;
            }
        });
    }

    /// The device said it uses `x` by `y` DPI now. Shown at once, without
    /// asking it, when that is one of the stages read under `gen`
    /// ([`super::dpi_reported`]); otherwise it is read again: but not
    /// while a fullscreen game runs, which nothing interrupts with
    /// requests to the mouse. The next read shows it then. Counted
    /// first, so that a read on its way, which may store the stage from
    /// before the press, puts this DPI back ([`store`]).
    fn dpi_changed(dev: &Arc<Dev>, gen: Gen, x: u16, y: u16) {
        {
            let mut reported = lock(&dev.reported);
            reported.0 = reported.0.wrapping_add(1);
            reported.1 = Some((gen, x, y));
        }
        let shown = show_dpi(dev, gen, x, y);
        if shown {
            tray::post_refreshed(dev.id);
        } else if !tray::fullscreen_app() {
            refresh_device(dev.clone());
        }
    }

    /// Makes the stage of `x` by `y` DPI the active one in the snapshot
    /// of generation `gen`; false when it is no stage of it.
    fn show_dpi(dev: &Dev, gen: Gen, x: u16, y: u16) -> bool {
        let mut shown = false;
        dev.edit_at(gen, |s| {
            shown = s
                .stages
                .as_mut()
                .is_some_and(|stages| super::dpi_reported(stages, x, y));
        });
        shown
    }

    /// Reads one device on a worker of its own. While a read is on its way,
    /// one more follows it.
    pub fn refresh_device(dev: Arc<Dev>) {
        if closing() || dev.gone() || !dev.reads() || !start_read(&dev.refreshing) {
            return;
        }
        std::thread::spawn(move || loop {
            if !closing() {
                store(&dev, None);
            }
            tray::post_refreshed(dev.id);
            if read_done(&dev.refreshing) {
                break;
            }
        });
    }

    /// Reads the device of `key` again (the settings window changed what
    /// the tray shows); with it not in the list, looks for devices first.
    pub fn refresh_key(key: DevKey) {
        let dev = registry().by_key(key);
        match dev {
            Some(dev) => refresh_device(dev),
            None => refresh(),
        }
    }

    /// The settings window read the device of `b`: its read began at `at`
    /// ([`super::stamp`]), and `read` is what it got of the quick
    /// settings. The snapshot takes that instead of a second read of the
    /// same device, and the tray hears of it only when it has something
    /// else to show now. The battery, which the window does not read, is
    /// then read alone ([`refresh_battery`]): the window shows it, and the
    /// 60-second read that keeps it does not run under a fullscreen app.
    /// When the snapshot cannot take it ([`Dev::fill_at`]; `at` or `read`
    /// missing), the device is read again, as after a change.
    pub fn settings_read(b: Bound, at: Option<Stamp>, read: Option<QuickRead>) {
        let dev = registry().get(b.id);
        let Some(dev) = dev else {
            return refresh();
        };
        let filled = match (at, read) {
            (Some(at), Some(read)) => dev.fill_at(b.gen, at, read),
            _ => Filled::No,
        };
        match filled {
            Filled::Same => refresh_battery(dev),
            Filled::Changed => {
                tray::post_refreshed(dev.id);
                refresh_battery(dev);
            }
            Filled::No => refresh_device(dev),
        }
    }

    /// Reads only the battery of one device, on a worker of its own, and
    /// tells the tray: the rest of its snapshot was just filled from a
    /// read of the settings window ([`settings_read`]). Nothing for a
    /// device without a battery.
    fn refresh_battery(dev: Arc<Dev>) {
        if closing() || dev.gone() || !dev.has_battery() {
            return;
        }
        std::thread::spawn(move || {
            if closing() {
                return;
            }
            // Told whether or not the level changed: the window that
            // asked shows what the read added to the battery history.
            read_battery(&dev);
            tray::post_refreshed(dev.id);
        });
    }

    /// Runs a change on the device's worker, then reads it again. See
    /// [`super::Changes`]. The change is for the device `b.id` under the
    /// link generation `b.gen` (the snapshot the user clicked on): if the
    /// device leaves or its links change first (a cable plugged in or
    /// pulled), it is dropped and the device read again, so the flyout
    /// shows what it holds.
    pub fn change<F>(b: Bound, op: F)
    where
        F: FnOnce(&mut Session) -> rzproto::Result<()> + Send + 'static,
    {
        let Some(dev) = registry().get(b.id) else {
            return;
        };
        // Counted until it is written, or dropped with the device.
        let Some(accepted) = super::accept_write() else {
            return;
        };
        let op: super::Op = Box::new(move |s: &mut Session| {
            let _accepted = accepted;
            op(s)
        });
        if !dev.queue(TypeId::of::<F>(), b.gen, op) {
            return;
        }
        std::thread::spawn(move || {
            while let Some((gen, op)) = dev.next_change() {
                // Of another generation: dropped, never sent to a unit the
                // device gained since; nothing to say about it.
                let result = with_session(&dev, gen, None, op)
                    .err()
                    .filter(|_| !dev.stale(gen));
                // Closing: the write is done, the read after it is not.
                if !closing() {
                    store(&dev, result);
                    tray::post_refreshed(dev.id);
                }
            }
        });
    }

    /// What a read called off returns: nothing shows it.
    fn called_off() -> String {
        "called off".into()
    }

    /// What work of an older link generation returns: nothing shows it,
    /// and the device is read again.
    fn stale() -> String {
        "made for links the device no longer has".into()
    }

    /// Takes the device's slot and the links work of generation `gen` may
    /// open ([`Dev::reach_at`]); `Err` with what to return when it may
    /// not run: called off while it waited, of an older generation, or
    /// the device left.
    fn take<'a>(
        dev: &'a Dev,
        gen: Gen,
        cancel: Option<&dyn Fn() -> bool>,
    ) -> Result<(MutexGuard<'a, ()>, super::Reached), String> {
        let Some(guard) = dev.slot.lock_unless(cancel) else {
            return Err(called_off());
        };
        match dev.reach_at(gen) {
            Ok(links) => Ok((guard, links)),
            Err(Refused::Stale) => Err(stale()),
            // Unplugged, or another unit took its key, while this waited.
            Err(Refused::Gone) => Err(friendly(dev.category(), &Error::NotFound)),
        }
    }

    /// Opens the device and runs `f` with exclusive access to it, for
    /// work of link generation `gen`: over the unit it is reached through
    /// then, and only while `gen` is its current generation (see the
    /// module's "Link generations"). A read that may be called off passes
    /// `cancel`. Both are asked once the slot is held and again once the
    /// named device mutex is (another program, rzctl, may hold it for
    /// seconds), before any probe or request; accepted writes pass no
    /// `cancel` and are dropped only for their generation.
    pub fn with_session<R>(
        dev: &Dev,
        gen: Gen,
        cancel: Option<&dyn Fn() -> bool>,
        f: impl FnOnce(&mut Session) -> rzproto::Result<R>,
    ) -> Result<R, String> {
        let (_guard, links) = take(dev, gen, cancel)?;
        let category = dev.category();
        let off = off(dev, gen, cancel);
        let mut last = Error::NotFound;
        for found in links.iter().filter(|f| super::usable(f)) {
            match Session::open_unless(found, &off) {
                Ok(mut s) => return f(&mut s).map_err(|e| friendly(category, &e)),
                Err(Error::Io(e)) if e.kind() == io::ErrorKind::Interrupted => {
                    return Err(interrupted(dev, gen));
                }
                // Another program holds the device: the other links share its lock.
                Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut => {
                    return Err(friendly(category, &Error::Io(e)));
                }
                Err(e) => last = e,
            }
        }
        Err(friendly(category, &last))
    }

    /// What is asked once the named device mutex is held (see
    /// [`Session::open_unless`]): whether work of generation `gen` is
    /// stale by then, or called off.
    fn off<'a>(
        dev: &'a Dev,
        gen: Gen,
        cancel: Option<&'a dyn Fn() -> bool>,
    ) -> impl Fn() -> bool + 'a {
        move || dev.stale(gen) || cancel.is_some_and(|c| c())
    }

    /// What an open stopped by [`off`] returns.
    fn interrupted(dev: &Dev, gen: Gen) -> String {
        if dev.stale(gen) {
            stale()
        } else {
            called_off()
        }
    }

    /// Opens the GATT service of a device rztray reaches over Bluetooth LE
    /// only and runs `f` with exclusive access to it, as [`with_session`]
    /// does for the others. The service is closed when `f` returns; each
    /// request listens for notifications only while it waits for its
    /// answer, so nothing listens in the background.
    fn with_ble<R>(
        dev: &Dev,
        gen: Gen,
        f: impl FnOnce(&mut BleSession) -> rzproto::Result<R>,
    ) -> Result<R, String> {
        // Only reads go over Bluetooth: called off once rztray exits.
        let (_guard, links) = take(dev, gen, Some(&closing))?;
        let category = dev.category();
        let off = off(dev, gen, Some(&closing));
        let mut last = Error::NotFound;
        for found in links.iter().filter(|f| super::over_ble(f)) {
            match BleSession::open_unless(found, &off) {
                Err(Error::Io(e)) if e.kind() == io::ErrorKind::Interrupted => {
                    return Err(interrupted(dev, gen));
                }
                Ok(mut s) => {
                    return f(&mut s).map_err(|e| match e {
                        // No answer over the air: asleep or out of range.
                        Error::Io(io) if io.kind() == io::ErrorKind::TimedOut => asleep(category),
                        e => friendly(category, &e),
                    });
                }
                Err(e) => last = e,
            }
        }
        Err(friendly(category, &last))
    }

    /// Runs `f` with exclusive access to the device `b.id` under link
    /// generation `b.gen`, as [`with_session`] does: the settings window's
    /// reads and writes, each made under the generation its pane's view
    /// was read under. A device that left, even if another unit has its
    /// key now, is not found: `category` words that error. Reads pass
    /// `cancel`; writes do not.
    pub fn with_device<R>(
        b: Bound,
        cancel: Option<&dyn Fn() -> bool>,
        category: Option<Category>,
        f: impl FnOnce(&mut Session) -> rzproto::Result<R>,
    ) -> Result<R, String> {
        // Looked up first: a lookup in the match would keep the registry
        // locked (its guard lives through the arm) while the device is
        // opened, and painting and the menu would wait for it.
        let dev = registry().get(b.id);
        match dev {
            Some(dev) => with_session(&dev, b.gen, cancel, f),
            None => Err(friendly(category, &Error::NotFound)),
        }
    }

    /// Opens the camera `b.id` through its video interface and runs `f`
    /// with exclusive access to it, as [`with_device`] does for the
    /// others: the settings window's Camera page. Opening the interface
    /// does not start the camera.
    pub fn with_camera<R>(
        b: Bound,
        cancel: Option<&dyn Fn() -> bool>,
        category: Option<Category>,
        f: impl FnOnce(&mut CameraSession) -> rzproto::Result<R>,
    ) -> Result<R, String> {
        let dev = registry().get(b.id);
        let Some(dev) = dev else {
            return Err(friendly(category, &Error::NotFound));
        };
        let (_guard, links) = take(&dev, b.gen, cancel)?;
        let off = off(&dev, b.gen, cancel);
        let mut last = Error::NotFound;
        for found in links
            .iter()
            .filter(|f| camera::video_interface(f).is_some())
        {
            match CameraSession::open_unless(found, &off) {
                Ok(mut s) => return f(&mut s).map_err(|e| friendly(category, &e)),
                Err(Error::Io(e)) if e.kind() == io::ErrorKind::Interrupted => {
                    return Err(interrupted(&dev, b.gen));
                }
                Err(e) => last = e,
            }
        }
        Err(friendly(category, &last))
    }

    /// Waits, up to 100 ms, until no other thread of rztray waits for the
    /// device of `key`: a long read lets them in between its holds.
    pub fn let_others_in(key: DevKey) {
        let slot = registry().slot(key);
        slot.let_others_in();
    }

    /// The text that fits the device's kind.
    fn by_kind(category: Option<Category>, mouse: &str, keyboard: &str, other: &str) -> String {
        match category {
            Some(Category::Mouse) => mouse,
            Some(Category::Keyboard | Category::Keypad) => keyboard,
            _ => other,
        }
        .to_string()
    }

    /// The device is asleep or out of range, in the words of its kind.
    fn asleep(category: Option<Category>) -> String {
        let text = t();
        by_kind(
            category,
            text.mouse_asleep,
            text.keyboard_asleep,
            text.device_asleep,
        )
    }

    /// The text for `e`, in the words of the device's kind.
    pub fn friendly(category: Option<Category>, e: &Error) -> String {
        let text = t();
        let pick =
            |mouse: &str, keyboard: &str, other: &str| by_kind(category, mouse, keyboard, other);
        match e {
            Error::NotFound | Error::KeyboardNotFound => pick(
                text.mouse_not_found,
                text.keyboard_not_found,
                text.device_not_found,
            ),
            Error::Io(io) if io.kind() == io::ErrorKind::NotFound => text.device_not_found.into(),
            // Another app streams from the camera, or the privacy setting
            // keeps desktop apps out.
            Error::Io(io)
                if io.kind() == io::ErrorKind::ResourceBusy
                    && category == Some(Category::Camera) =>
            {
                text.camera_busy.into()
            }
            Error::Status {
                status: Status::Timeout,
                ..
            } => asleep(category),
            // Protocol details stay in English, like rzctl's.
            e => e.to_string(),
        }
    }

    /// The battery history of the unit behind `ses`, a session of
    /// generation `gen` whose battery just answered. The first read of a
    /// generation that gets this far asks the unit for its serial number,
    /// over the same link and in the same hold of the device as the
    /// battery read: the level is recorded for the unit it was read from.
    /// That is the generation's only request for it, whatever comes back
    /// ([`super::Unit::ask`]): a unit that does not answer, or answers
    /// with nothing that names it, has a history in memory for this
    /// generation, and no file. Only the 90-byte report has the request;
    /// the other families are never asked.
    fn unit_of(dev: &Dev, gen: Gen, ses: &mut Session) -> Option<history::Id> {
        if let Some(id) = dev.unit_at(gen) {
            return Some(id);
        }
        if ses.info().p25().is_none() {
            return dev.learn_unit(gen, None);
        }
        if !dev.ask_unit(gen) {
            // Asked already, the answer not taken yet.
            return None;
        }
        let serial = cap::identity::serial(ses);
        dev.learn_unit(gen, serial.as_deref().ok())
    }

    /// Reads what the tray and the flyout show under link generation
    /// `gen`: the battery first (a sleeping wireless device times out
    /// there, and the rest is skipped), then the quick settings. Over
    /// Bluetooth LE, only the battery. With the battery, the history of
    /// the unit it was read from ([`unit_of`]) and the read as the
    /// history takes it: begun before the device is asked, and timed
    /// when the battery answered.
    fn read(dev: &Dev, gen: Gen) -> (Snapshot, Option<history::Id>, history::Reading) {
        let mut s = Snapshot::default();
        let mut unit = None;
        let mut seen = history::begin();
        if dev.ble_only() {
            let result = with_ble(dev, gen, |ble| {
                s.link = Some(ble.link());
                s.battery = Some(ble.battery()?);
                seen.answered();
                s.answered = true;
                Ok(())
            });
            if let Err(e) = result {
                s.problem = Some(e);
            }
            // No session over Bluetooth, so no serial number: its history
            // is in memory only.
            if s.battery.is_some() {
                unit = dev.learn_unit(gen, None);
            }
            return (s, unit, seen);
        }
        // Called off between its requests once rztray exits: an accepted
        // write waiting for the device goes first.
        let go = || !closing();
        let result = with_session(dev, gen, Some(&closing), |ses| {
            let q = Quick::of(ses.info());
            s.link = Some(ses.link());
            if q.battery {
                s.battery = Some(cap::power::battery(ses)?);
                seen.answered();
                unit = unit_of(dev, gen, ses);
            }
            s.answered = true;
            if q.dpi && go() {
                s.stages = cap::dpi::stages(ses).ok();
            }
            if q.polling.is_some() && go() {
                s.polling = cap::polling::rate(ses).ok();
            }
            if let Some(region) = q.brightness.filter(|_| go()) {
                s.brightness = crate::model::lighting::quick_brightness(ses, region).ok();
            }
            if q.game_mode && go() {
                s.game_mode = cap::gamemode::game_mode(ses).ok();
            }
            if q.perf.is_some() && go() {
                s.perf_mode = cap::thermal::perf(ses).ok().map(|p| p.mode());
            }
            if q.sidetone && go() {
                let side = cap::audio::Switch::Sidetone;
                s.sidetone = cap::audio::switch(ses, side).ok();
            }
            if q.volume.is_some() && go() {
                s.volume = cap::audio::level(ses, cap::audio::Level::Volume).ok();
            }
            Ok(())
        });
        if let Err(e) = result {
            s.problem = Some(e);
        }
        (s, unit, seen)
    }

    /// Reads the device into its snapshot; `problem` is why the change
    /// before it failed. A read whose generation went meanwhile is
    /// dropped: the read that follows the change of links replaces it.
    /// A battery level that was stored goes into its unit's history, and
    /// a battery that did not answer ends the history's run. A DPI the
    /// device reported while it was read is newer than what the read may
    /// hold, and goes into the stored snapshot again.
    fn store(dev: &Dev, problem: Option<String>) {
        let gen = dev.gen();
        let before = lock(&dev.reported).0;
        let (mut s, unit, seen) = read(dev, gen);
        if problem.is_some() {
            s.problem = problem;
        }
        let battery = s.battery;
        if dev.store_at(gen, s) {
            record(dev, gen, unit, seen, battery);
            // Until no report came in between: one that did was shown by
            // its own thread, and must not be followed by an older one.
            let mut seen = before;
            loop {
                let (count, dpi) = *lock(&dev.reported);
                if count == seen {
                    break;
                }
                seen = count;
                // Only this generation's: another unit's DPI says nothing
                // about this one's stage.
                if let Some((_, x, y)) = dpi.filter(|d| d.0 == gen) {
                    show_dpi(dev, gen, x, y);
                }
            }
        }
    }

    /// Hands what a battery read of `dev` under `gen` said to the battery
    /// history: a level that got through, to the history of the unit it
    /// was read from; a read that failed, as the end of what was
    /// confirmed (of a device without a battery nothing is recorded, so
    /// there is nothing to end). The history takes nothing once the
    /// ending began, and no level whose read (`seen`) began before the
    /// reading was last broken off.
    fn record(
        dev: &Dev,
        gen: Gen,
        unit: Option<history::Id>,
        seen: history::Reading,
        battery: Option<rzproto::Battery>,
    ) {
        let from = history::Source { dev: dev.id, gen };
        match (unit, battery) {
            (Some(id), Some(b)) => history::sample(id, from, seen, b.percent, b.charging),
            (_, None) => history::missed(from),
            // The serial number is being asked for by another read.
            (None, Some(_)) => {}
        }
    }

    /// Reads only the battery, keeping the quick settings of the last
    /// read: only into a snapshot of the generation it was read under.
    /// True when the snapshot is not what it was.
    fn read_battery(dev: &Dev) -> bool {
        let gen = dev.gen();
        let mut link = None;
        let mut unit = None;
        let mut seen = history::begin();
        let result = if dev.ble_only() {
            let read = with_ble(dev, gen, |ble| {
                link = Some(ble.link());
                let battery = ble.battery()?;
                seen.answered();
                Ok(battery)
            });
            if read.is_ok() {
                unit = dev.learn_unit(gen, None);
            }
            read
        } else {
            with_session(dev, gen, Some(&closing), |ses| {
                link = Some(ses.link());
                let battery = cap::power::battery(ses)?;
                seen.answered();
                unit = unit_of(dev, gen, ses);
                Ok(battery)
            })
        };
        if closing() || dev.stale(gen) {
            return false;
        }
        // Read under `gen` from the unit `unit` names, while `gen` is
        // still the device's: the unit's, whatever the snapshot is of.
        record(dev, gen, unit, seen, result.as_ref().ok().copied());
        let mut changed = false;
        dev.edit_at(gen, |s| changed = super::take_battery(s, link, result));
        changed
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rzproto::catalog::Guid;
    use rzproto::Collection;
    use std::cell::RefCell;
    use std::sync::atomic::AtomicBool;
    use std::sync::Condvar;
    use std::time::Instant;

    type Hook = Box<dyn Fn()>;

    thread_local! {
        /// Run by [`between_locks`] on this thread.
        pub(super) static BETWEEN_LOCKS: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// Held by a test that takes a complete enumeration: that drops the
    /// ledgers of every unit it did not find, and the ledgers are the
    /// process's, so those of a test running beside it too.
    fn enumerating() -> MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        lock(&ALONE)
    }

    pub(crate) fn found(pid: u16, container: u128) -> Found {
        let info = rzproto::catalog::by_pid(pid);
        Found {
            info,
            pid,
            link: info.map_or(Link::Wired, |i| i.link),
            container: Some(Guid(container)),
            collections: vec![Collection {
                path: format!(r"\\?\hid#vid_1532&pid_{pid:04x}&mi_03#{container}#{{g}}"),
                mi: Some(3),
                col: None,
                usage_page: 1,
                usage: 2,
                input_len: 0,
                output_len: 0,
                feature_len: 91,
            }],
            shared: None,
        }
    }

    /// The links work of generation `gen` may open, as a list.
    fn reached(dev: &Dev, gen: Gen) -> Result<Vec<Found>, Refused> {
        dev.reach_at(gen).map(|r| r.iter().cloned().collect())
    }

    /// The Viper V4 Pro and the BlackWidow V3 Pro, the first ones connected.
    const MOUSE_KEY: DevKey = DevKey {
        product: rzproto::PID_WIRED,
        nth: 0,
    };
    const KEYBOARD_KEY: DevKey = DevKey {
        product: rzproto::KBD_PID_WIRED,
        nth: 0,
    };

    /// A device on Bluetooth LE with its GATT service (the 8-byte-header framing's).
    fn ble_found(pid: u16, container: u128) -> Found {
        const SERVICE: &str = "{52401523-f97c-7f90-0e7f-6c6f4e36db1c}";
        Found {
            info: rzproto::catalog::by_pid(pid),
            pid,
            link: Link::Bluetooth,
            container: Some(Guid(container)),
            collections: vec![Collection {
                path: format!(
                    r"\\?\bthledevice#{SERVICE}_dev_vid&021532_pid&{pid:04x}_rev&0001_d4a1b2c3e4f5#9&2a1c&0&0021#{SERVICE}"
                ),
                mi: None,
                col: None,
                usage_page: 0,
                usage: 0,
                input_len: 0,
                output_len: 0,
                feature_len: 0,
            }],
            shared: None,
        }
    }

    /// The Kraken V3 Pro (cable 052D, dongle 052C) with its COM port.
    fn serial_found(pid: u16, container: u128) -> Found {
        let info = rzproto::catalog::by_pid(pid).unwrap();
        Found {
            info: Some(info),
            pid,
            link: info.link,
            container: Some(Guid(container)),
            collections: vec![Collection {
                path: r"\\.\COM5".into(),
                mi: Some(0),
                col: None,
                usage_page: 0,
                usage: 0,
                input_len: 0,
                output_len: 0,
                feature_len: 0,
            }],
            shared: None,
        }
    }

    fn keys(groups: &[(DevKey, Vec<Found>)]) -> Vec<(u16, u8, Vec<u16>)> {
        groups
            .iter()
            .map(|(k, l)| (k.product, k.nth, l.iter().map(|f| f.pid).collect()))
            .collect()
    }

    fn view(pid: u16, battery: Option<u8>) -> View {
        let info = rzproto::catalog::by_pid(pid);
        View {
            id: pid as DevId,
            key: DevKey {
                product: info.map_or(pid, |i| i.product),
                nth: 0,
            },
            info,
            usable: info.is_some_and(opens_session),
            ble: info.is_some_and(|i| !opens_session(i) && ble_battery(i)),
            quick: info.map(Quick::of).unwrap_or_default(),
            gen: 0,
            unit: None,
            snapshot: Snapshot {
                answered: battery.is_some(),
                battery: battery.map(|percent| Battery {
                    percent,
                    charging: false,
                }),
                ..Snapshot::default()
            },
        }
    }

    /// A catalog mouse with a battery that is not the Viper V4 Pro.
    fn other_wireless_mouse() -> u16 {
        rzproto::catalog::all()
            .find(|i| {
                i.category == Category::Mouse
                    && i.product != rzproto::PID_WIRED
                    && i.p25().is_some()
                    && Quick::of(i).battery
            })
            .expect("the mice table has wireless mice")
            .pid
    }

    #[test]
    fn links_of_one_product_are_one_device_cable_first() {
        let g = group(vec![
            found(0x025c, 5),
            found(0x00e6, 2),
            found(0x00e5, 1),
            found(0x025a, 4),
        ]);
        assert_eq!(
            keys(&g),
            [
                (0x00e5, 0, vec![0x00e5, 0x00e6]),
                (0x025a, 0, vec![0x025a, 0x025c]),
            ]
        );
        assert_eq!(g[0].0, MOUSE_KEY);
        assert_eq!(g[1].0, KEYBOARD_KEY);
    }

    #[test]
    fn two_units_on_one_link_are_two_devices() {
        let g = group(vec![found(0x00e5, 2), found(0x00e5, 1)]);
        assert_eq!(
            keys(&g),
            [(0x00e5, 0, vec![0x00e5]), (0x00e5, 1, vec![0x00e5])]
        );
        assert_eq!(g[0].1[0].container, Some(Guid(1)));
        // A dongle as well: which cable goes with it is not known, so it
        // joins neither. Once the n-th of each link were joined, and two
        // different mice could be one device.
        let g = group(vec![found(0x00e5, 2), found(0x00e5, 1), found(0x00e6, 3)]);
        assert_eq!(
            keys(&g),
            [
                (0x00e5, 0, vec![0x00e5]),
                (0x00e5, 1, vec![0x00e5]),
                (0x00e5, 2, vec![0x00e6])
            ]
        );
    }

    #[test]
    fn a_unit_keeps_its_device_when_one_before_it_leaves() {
        // Two identical mice on their cables, A and B.
        let mut r = Registry::new();
        r.update(group(vec![found(0x00e5, 1), found(0x00e5, 2)]));
        let a = r.by_key(MOUSE_KEY).unwrap();
        let b = r.devices()[1].clone();
        assert_eq!(b.key.nth, 1);
        // A change for B waits in its queue.
        let op: Op = Box::new(|_| Ok(()));
        assert!(b.queue(TypeId::of::<u8>(), b.gen(), op));

        // A is unplugged. Once B was renumbered into A's key and became a
        // new device: its queued change was dropped and its pane replaced.
        let u = r.update(group(vec![found(0x00e5, 2)]));
        assert!(u.changed && u.fresh.is_empty());
        assert_eq!(r.devices().len(), 1);
        assert!(Arc::ptr_eq(&r.devices()[0], &b));
        assert_eq!(r.get(b.id).map(|d| d.key), Some(b.key));
        assert!(a.gone() && !b.gone());
        assert!(r.get(a.id).is_none());
        // B's links did not change: its change still reaches B, over B's
        // own link.
        let (gen, _op) = b.next_change().expect("B's change is kept");
        assert_eq!(reached(&b, gen), Ok(vec![found(0x00e5, 2)]));
        // A's work is refused: A left.
        assert_eq!(reached(&a, a.gen()), Err(Refused::Gone));

        // A comes back: a device of its own, under the free number.
        let u = r.update(group(vec![found(0x00e5, 1), found(0x00e5, 2)]));
        let back = r.by_key(MOUSE_KEY).unwrap();
        assert_eq!(ids(&u.fresh), [back.id]);
        assert!(back.id != a.id && back.id != b.id);
        assert!(Arc::ptr_eq(&r.devices()[1], &b));
        // The key's slot stays: one lock for whichever unit has it.
        assert!(Arc::ptr_eq(&back.slot, &a.slot));
    }

    /// A snapshot read under `dev`'s current generation, with a stage
    /// table: what the flyout draws and a click acts on.
    fn read_now(dev: &Dev) -> View {
        let stages = DpiStages {
            active: 1,
            stages: vec![rzproto::Dpi { x: 800, y: 800 }],
        };
        let s = Snapshot {
            answered: true,
            stages: Some(stages),
            ..Snapshot::default()
        };
        assert!(dev.store_at(dev.gen(), s));
        dev.view()
    }

    #[test]
    fn work_made_before_the_links_changed_is_dropped() {
        // Mouse A on its dongle; the flyout shows its stage table.
        let (dongle_a, cable_b) = (found(0x00e6, 10), found(0x00e5, 20));
        let mut r = Registry::new();
        r.update(group(vec![dongle_a.clone()]));
        let dev = r.devices()[0].clone();
        let shown = read_now(&dev);
        assert!(shown.current());
        let click = shown.bound();
        assert_eq!(reached(&dev, click.gen), Ok(vec![dongle_a.clone()]));

        // An identical mouse B is plugged in by cable: one entry (each
        // link has one unit), reached over B's cable now. Its generation
        // goes up and it is read again.
        let u = r.update(group(vec![cable_b.clone(), dongle_a.clone()]));
        assert!(Arc::ptr_eq(&r.devices()[0], &dev));
        assert_eq!(ids(&u.fresh), [dev.id]);
        let now = dev.view();
        assert!(now.gen > click.gen);
        // The flyout still has A's table, but offers no controls on it.
        assert!(!now.current());
        // A click on A's table, made before the read finished: refused.
        // Once it was queued for the unit reached at queue time, and
        // `set_stages` wrote A's table to B.
        let op: Op = Box::new(|_| Ok(()));
        assert!(dev.queue(TypeId::of::<u8>(), click.gen, op));
        let (gen, _op) = dev.next_change().unwrap();
        assert_eq!(reached(&dev, gen), Err(Refused::Stale));
        assert!(dev.stale(gen));
        // A read made under A's generation that ends now is dropped; a
        // change shown before the device confirms it does not touch it.
        assert!(!dev.store_at(click.gen, Snapshot::default()));
        dev.edit_at(now.gen, |s| s.polling = Some(1));
        assert_eq!(dev.snapshot().polling, None);

        // Read again: work under the new generation reaches B's cable
        // only, never the dongle beside it.
        let again = read_now(&dev);
        assert!(again.current() && again.gen == now.gen);
        assert_eq!(reached(&dev, again.gen), Ok(vec![cable_b.clone()]));

        // The cable is pulled before a change made on B runs: the
        // generation goes up again and the change has nowhere to go: it
        // is dropped, not sent to the dongle.
        r.update(group(vec![dongle_a.clone()]));
        assert!(Arc::ptr_eq(&r.devices()[0], &dev) && !dev.gone());
        assert_eq!(reached(&dev, again.gen), Err(Refused::Stale));
        assert_eq!(reached(&dev, dev.gen()), Ok(vec![dongle_a]));
    }

    #[test]
    fn work_opens_the_devices_own_list_of_links() {
        let (dongle_a, cable_b) = (found(0x00e6, 10), found(0x00e5, 20));
        let mut r = Registry::new();
        r.update(group(vec![dongle_a.clone()]));
        let dev = r.devices()[0].clone();
        // One link: the list the device has, all of it, not a copy.
        let got = dev.reach_at(dev.gen()).unwrap();
        assert!(Arc::ptr_eq(&got.links, &lock(&dev.links).found));
        assert_eq!(got.only, None);
        assert_eq!(dev.links_at(dev.gen()).unwrap(), got.links);

        // A cable of another unit beside it: still the device's list,
        // and of it only the link the device is reached through.
        r.update(group(vec![cable_b.clone(), dongle_a.clone()]));
        let now = dev.reach_at(dev.gen()).unwrap();
        assert!(Arc::ptr_eq(&now.links, &lock(&dev.links).found));
        assert_eq!(now.only, Some(vec![0]));
        assert_eq!(now.iter().collect::<Vec<_>>(), [&cable_b]);
        // What was taken before the change keeps the list it was made of.
        assert_eq!(got.iter().collect::<Vec<_>>(), [&dongle_a]);

        // Two links of one unit: both, in their order.
        let both = Links {
            found: Arc::new(vec![dongle_a.clone(), dongle_a.clone(), cable_b]),
            gen: dev.gen(),
        };
        *lock(&dev.links) = both;
        let two = dev.reach_at(dev.gen()).unwrap();
        assert_eq!(two.only, Some(vec![0, 1]));
        assert_eq!(two.iter().collect::<Vec<_>>(), [&dongle_a, &dongle_a]);
    }

    /// Two threads meeting once each holds its first lock: each waits
    /// for the other, a bounded time (only one can get there when both
    /// take the same lock first).
    struct Meet {
        here: Mutex<usize>,
        cv: Condvar,
    }

    impl Meet {
        fn arrive(&self) {
            let until = Instant::now() + Duration::from_millis(20);
            let mut here = self.here.lock().unwrap();
            *here += 1;
            self.cv.notify_all();
            while *here < 2 {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                here = self.cv.wait_timeout(here, left).unwrap().0;
            }
        }
    }

    /// Runs `f` on a thread whose [`between_locks`] meets `meet`.
    fn meeting(meet: &Arc<Meet>, f: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
        let meet = meet.clone();
        std::thread::spawn(move || {
            BETWEEN_LOCKS.with(|h| *h.borrow_mut() = Some(Box::new(move || meet.arrive())));
            f();
        })
    }

    #[test]
    fn a_refresh_and_the_ui_never_wait_for_each_other() {
        // A refresh worker stores its read while the UI thread takes the
        // device's view (the flyout opens, the tray updates). Once the
        // worker locked the snapshot and then the links, the UI thread the
        // links and then the snapshot: forced to meet in between, as
        // here, both waited for ever.
        let mut r = Registry::new();
        r.update(group(vec![found(0x00e6, 1)]));
        let dev = r.devices()[0].clone();
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for round in 0..300 {
                // A third of the rounds forced to meet, the rest free.
                let meet = Arc::new(Meet {
                    here: Mutex::new(if round % 3 == 0 { 0 } else { 2 }),
                    cv: Condvar::new(),
                });
                let (d1, d2, d3) = (dev.clone(), dev.clone(), dev.clone());
                // The settings window's read, handed over meanwhile.
                let d4 = dev.clone();
                let filled = meeting(&meet, move || {
                    d4.fill_at(d4.gen(), d4.stamp(), QuickRead::default());
                });
                let refresh = meeting(&meet, move || {
                    d1.store_at(d1.gen(), Snapshot::default());
                });
                let ui = meeting(&meet, move || {
                    let _ = d2.view();
                });
                let shown = meeting(&meet, move || {
                    d3.edit_at(d3.gen(), |s| s.polling = Some(1000));
                });
                for t in [refresh, ui, shown, filled] {
                    t.join().unwrap();
                }
            }
            done.send(()).unwrap();
        });
        // A deadlock fails the test instead of hanging it.
        assert!(
            finished.recv_timeout(Duration::from_secs(60)).is_ok(),
            "the refresh worker and the UI thread deadlocked"
        );
    }

    #[test]
    fn a_change_shown_after_the_links_changed_waits_for_the_read() {
        // A battery read or a flyout change made under the generation of
        // the snapshot still shown, landing after a cable joined the entry
        // and before the read that follows it: the snapshot is of the old
        // generation, and so is the edit, but the device's is newer. Once
        // the edit went in: the old unit's battery shown as current.
        let (dongle, cable) = (found(0x00e6, 2), found(0x00e5, 1));
        let mut r = Registry::new();
        r.update(group(vec![dongle.clone()]));
        let dev = r.devices()[0].clone();
        let old = read_now(&dev).gen;
        r.update(group(vec![cable, dongle]));
        assert!(dev.gen() > old && dev.snapshot().gen == old);
        dev.edit_at(old, |s| {
            s.battery = Some(Battery {
                percent: 40,
                charging: false,
            })
        });
        assert_eq!(dev.snapshot().battery, None);
        // Read again under the new generation: edits of it go in.
        let now = read_now(&dev).gen;
        dev.edit_at(now, |s| s.polling = Some(1000));
        assert_eq!(dev.snapshot().polling, Some(1000));
    }

    /// The quick settings of `s`, as a read of the settings window that
    /// found the same would hand them over.
    fn quick_of(s: &Snapshot) -> QuickRead {
        QuickRead {
            stages: s.stages.clone(),
            polling: s.polling,
            brightness: s.brightness,
            game_mode: s.game_mode,
            perf_mode: s.perf_mode,
            sidetone: s.sidetone,
            volume: s.volume,
        }
    }

    /// A mouse on its dongle whose snapshot the tray read: battery, link,
    /// stage table and polling rate.
    fn read_mouse() -> (Registry, Arc<Dev>, Snapshot) {
        let mut r = Registry::new();
        r.update(group(vec![found(0x00e6, 10)]));
        let dev = r.devices()[0].clone();
        let gen = read_now(&dev).gen;
        dev.edit_at(gen, |s| {
            s.link = Some(Link::Dongle);
            s.polling = Some(1000);
            s.battery = Some(Battery {
                percent: 57,
                charging: false,
            });
        });
        let shown = dev.snapshot();
        (r, dev, shown)
    }

    #[test]
    fn the_snapshot_takes_what_the_settings_window_read() {
        // The window reads the mouse the tray read before: the same
        // values, so the tray has nothing to show and reads nothing. Once
        // every load of the window was followed by a read of the tray's.
        let (_r, dev, shown) = read_mouse();
        let gen = dev.gen();
        let at = dev.stamp();
        assert_eq!(dev.fill_at(gen, at, quick_of(&shown)), Filled::Same);
        assert_eq!(dev.snapshot(), shown);
        assert_eq!(dev.stamp(), at, "nothing changed");

        // The stage was changed on the mouse meanwhile: the snapshot
        // takes the window's read, and keeps what the window does not
        // read (the battery, the link).
        let mut read = quick_of(&shown);
        read.stages.as_mut().unwrap().stages[0] = rzproto::Dpi { x: 1600, y: 1600 };
        read.polling = Some(8000);
        assert_eq!(dev.fill_at(gen, at, read.clone()), Filled::Changed);
        let now = dev.snapshot();
        assert_eq!(quick_of(&now), read);
        assert_eq!(
            (now.battery, now.link, now.answered, now.gen),
            (shown.battery, shown.link, true, gen)
        );
        assert_ne!(dev.stamp(), at, "a change like any other");
    }

    #[test]
    fn a_settings_read_never_replaces_anything_newer() {
        let other = |shown: &Snapshot| {
            let mut read = quick_of(shown);
            read.polling = Some(125);
            read
        };
        // A change in the flyout (shown before the device confirms it) or
        // a read of the tray's came in after the window's read began:
        // newer than what the window read. Once the window's older value
        // would have gone over it, and the tray shown it.
        let (_r, dev, shown) = read_mouse();
        let gen = dev.gen();
        let at = dev.stamp();
        dev.edit_at(gen, |s| s.polling = Some(500));
        assert_eq!(dev.fill_at(gen, at, other(&shown)), Filled::No);
        assert_eq!(dev.snapshot().polling, Some(500));
        let at = dev.stamp();
        assert!(dev.store_at(gen, shown.clone()));
        assert_eq!(dev.fill_at(gen, at, other(&shown)), Filled::No);
        assert_eq!(dev.snapshot(), shown);
        // Even the same values are not taken then: the tray reads.
        assert_eq!(dev.fill_at(gen, at, quick_of(&shown)), Filled::No);

        // The device did not answer the tray's last read, or a change
        // failed: the window does not read the battery and has nothing to
        // say about the change, so the tray's read clears them.
        let (_r, dev, shown) = read_mouse();
        let gen = dev.gen();
        dev.edit_at(gen, |s| s.problem = Some("not saved".into()));
        assert_eq!(dev.fill_at(gen, dev.stamp(), other(&shown)), Filled::No);
        dev.edit_at(gen, |s| {
            s.problem = None;
            s.answered = false;
            s.battery = None;
        });
        assert_eq!(dev.fill_at(gen, dev.stamp(), other(&shown)), Filled::No);
        assert_eq!(dev.snapshot().polling, Some(1000));

        // Never read by the tray: nothing to fill.
        let mut r = Registry::new();
        r.update(group(vec![found(0x00e6, 10)]));
        let dev = r.devices()[0].clone();
        assert_eq!(
            dev.fill_at(dev.gen(), dev.stamp(), QuickRead::default()),
            Filled::No
        );
        assert_eq!(dev.snapshot(), Snapshot::default());
    }

    #[test]
    fn a_settings_read_of_other_links_is_not_taken() {
        // The window read mouse A on its dongle; an identical mouse B is
        // plugged in by cable before the result is handed over. The
        // snapshot is still A's, the device's generation is not: what
        // was read is neither the device's nor, after the read that
        // follows, the snapshot's.
        let (mut r, dev, shown) = read_mouse();
        let old = dev.gen();
        let at = dev.stamp();
        r.update(group(vec![found(0x00e5, 20), found(0x00e6, 10)]));
        assert!(dev.gen() > old);
        assert_eq!(dev.fill_at(old, at, quick_of(&shown)), Filled::No);
        // A read made under the new generation, handed to the snapshot of
        // the old one (the tray's read of B is still on its way).
        assert_eq!(
            dev.fill_at(dev.gen(), dev.stamp(), quick_of(&shown)),
            Filled::No
        );
        assert_eq!(dev.snapshot(), shown);
        // Read again under the new generation: taken.
        let now = read_now(&dev);
        let read = quick_of(&now.snapshot);
        assert_eq!(dev.fill_at(now.gen, dev.stamp(), read), Filled::Same);
    }

    #[test]
    fn the_cable_of_the_one_mouse_keeps_one_device() {
        // The owner's Viper on its dongle; the cable goes in and out.
        let (dongle, cable) = (found(0x00e6, 2), found(0x00e5, 1));
        let mut r = Registry::new();
        r.update(group(vec![dongle.clone()]));
        let dev = r.devices()[0].clone();
        let g1 = dev.gen();
        r.update(group(vec![cable.clone(), dongle.clone()]));
        let g2 = dev.gen();
        r.update(group(vec![dongle.clone()]));
        let g3 = dev.gen();
        // One device and key throughout: at most a reload each time.
        assert_eq!(r.devices().len(), 1);
        assert!(Arc::ptr_eq(&r.devices()[0], &dev));
        assert_eq!(dev.key, MOUSE_KEY);
        assert!(g1 < g2 && g2 < g3);
        // A pass that changes nothing keeps the generation, and so the
        // settings pane's view and the flyout's controls.
        let u = r.update(group(vec![dongle.clone()]));
        assert!(!u.changed && u.fresh.is_empty() && dev.gen() == g3);
        // A partial pass that misses the cable keeps the links as they
        // were, and the generation.
        r.update(group(vec![cable.clone(), dongle.clone()]));
        let g4 = dev.gen();
        r.take(group(vec![dongle.clone()]), false);
        assert_eq!(dev.gen(), g4);
        assert_eq!(dev.links().len(), 2);
    }

    #[test]
    fn a_partial_pass_never_gives_a_unit_to_two_devices() {
        // Cable A and dongle D are one device.
        let (a, b, d) = (found(0x00e5, 1), found(0x00e5, 2), found(0x00e6, 3));
        let mut r = Registry::new();
        r.update(group(vec![a.clone(), d.clone()]));
        let dev = r.devices()[0].clone();
        let gen = dev.gen();
        let owners = |r: &Registry, unit: &Found| {
            r.devices()
                .iter()
                .filter(|x| x.links().contains(unit))
                .map(|x| x.id)
                .collect::<Vec<_>>()
        };
        // An identical cable B appears during a partial pass: A, B and D
        // group apart. The device keeps A and D (the pass is partial); D
        // must not seed a device of its own. Once D belonged to two ids,
        // with two slots and queues.
        r.take(group(vec![a.clone(), b.clone(), d.clone()]), false);
        assert_eq!(owners(&r, &d), [dev.id]);
        assert_eq!(owners(&r, &a), [dev.id]);
        assert_eq!(dev.gen(), gen);
        assert_eq!(r.devices().len(), 2, "B is new: added");
        let b_dev = owners(&r, &b);
        assert_eq!(b_dev.len(), 1);
        // The next complete pass splits them: each unit has one device.
        r.update(group(vec![a.clone(), b.clone(), d.clone()]));
        assert_eq!(r.devices().len(), 3);
        for unit in [&a, &b, &d] {
            assert_eq!(owners(&r, unit).len(), 1);
        }
        assert_eq!(owners(&r, &a), [dev.id]);
        assert_eq!(owners(&r, &b), b_dev);
        assert!(dev.gen() > gen, "its links changed");
    }

    #[test]
    fn a_failed_or_partial_enumeration_keeps_devices_and_ledgers() {
        use rzproto::cap::SettingKey;
        use rzproto::ledger;
        use rzproto::Enumeration;
        let pass = |found: Vec<Found>, complete| Ok(Enumeration { found, complete });
        let _alone = enumerating();
        // A unit of its own, so no other test shares its ledger.
        let mouse = found(0x00e6, 0x5eed_0001);
        let key = SettingKey::new(rzproto::CapKind::Dpi, 0);
        let mut r = Registry::new();
        take_enumeration(&mut r, pass(vec![mouse.clone()], true));
        let dev = r.devices()[0].clone();
        ledger::for_device(&LedgerId::of(&mouse)).record(key);

        // Failed: nothing changes.
        let u = take_enumeration(&mut r, Err(rzproto::Error::NotFound));
        assert!(!u.changed && !dev.gone());
        assert!(ledger::for_device(&LedgerId::of(&mouse)).has(key));

        // Partial (an interface, a camera or port listing could not be
        // read): the mouse it missed stays with its ledger and queue; the
        // keyboard it found is added. Once it was marked gone and its
        // ledger pruned.
        let u = take_enumeration(&mut r, pass(vec![found(0x025a, 0x5eed_0002)], false));
        assert!(u.changed && !dev.gone());
        assert!(Arc::ptr_eq(&r.devices()[0], &dev));
        assert_eq!(r.devices().len(), 2);
        assert!(ledger::for_device(&LedgerId::of(&mouse)).has(key));

        // Complete without it: really gone, so its ledger and queue go.
        let u = take_enumeration(
            &mut r,
            Ok(Enumeration {
                found: Vec::new(),
                complete: true,
            }),
        );
        assert!(u.changed && dev.gone() && r.devices().is_empty());
        assert!(!ledger::for_device(&LedgerId::of(&mouse)).has(key));

        // The first enumeration failing still ends the wait for one.
        let mut r = Registry::new();
        let u = take_enumeration(&mut r, Err(rzproto::Error::NotFound));
        assert!(u.changed && r.enumerated());
    }

    #[test]
    fn the_battery_read_retries_a_failed_enumeration_less_and_less_often() {
        use rzproto::Enumeration;
        let _alone = enumerating();
        let battery = Pass {
            sweep: Sweep::Battery,
            enumerate: false,
        };
        // Battery passes until one enumerates.
        let wait = |r: &mut Registry| (0..100).position(|_| r.enumerates(battery));
        let mut r = Registry::new();
        // Nothing enumerated yet: the first pass does.
        assert_eq!(wait(&mut r), Some(0));
        // The startup enumeration fails. Once the battery read then never
        // enumerated, and the tray stayed empty until a device change.
        take_enumeration(&mut r, Err(rzproto::Error::NotFound));
        assert!(r.enumerated());
        assert_eq!(wait(&mut r), Some(0));
        // A source that keeps failing is retried less and less often, at
        // worst every 16 battery passes, never every one. Once every tick
        // enumerated as long as a source failed.
        let mut waits = Vec::new();
        for _ in 0..7 {
            let partial = Enumeration {
                found: vec![found(0x00e6, 2)],
                complete: false,
            };
            take_enumeration(&mut r, Ok(partial));
            waits.push(wait(&mut r).unwrap());
        }
        assert_eq!(waits, [1, 3, 7, 15, 15, 15, 15]);
        // Device changes and Refresh still enumerate at once.
        take_enumeration(&mut r, Err(rzproto::Error::NotFound));
        assert!(r.enumerates(Pass {
            sweep: Sweep::Battery,
            enumerate: true,
        }));
        // A complete pass ends it: the battery read reads only again.
        let full = Enumeration {
            found: vec![found(0x00e6, 2)],
            complete: true,
        };
        take_enumeration(&mut r, Ok(full));
        assert_eq!(wait(&mut r), None);
        // And the next failure is retried at the next pass again.
        take_enumeration(&mut r, Err(rzproto::Error::NotFound));
        assert_eq!(wait(&mut r), Some(0));
    }

    #[test]
    fn a_read_called_off_while_it_waited_lets_the_device_go() {
        let slot = Arc::new(Slot::default());
        let off = Arc::new(AtomicBool::new(false));
        let held = slot.lock();
        let t = {
            let (slot, off) = (slot.clone(), off.clone());
            std::thread::spawn(move || {
                let cancel = || off.load(Ordering::SeqCst);
                slot.lock_unless(Some(&cancel)).is_some()
            })
        };
        while slot.waiting.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        // rztray exits while the read waits behind another hold.
        off.store(true, Ordering::SeqCst);
        drop(held);
        assert!(!t.join().unwrap(), "the read got the device after Exit");
        // Not called off, or a write (no cancel): the device is taken.
        assert!(slot.lock_unless(None).is_some());
        let never = || false;
        assert!(slot.lock_unless(Some(&never)).is_some());
    }

    #[test]
    fn exit_waits_for_accepted_writes_only() {
        static G: Gate = Gate::new();
        let first = G.accept().expect("open");
        let second = G.accept().expect("open");
        assert_eq!(G.pending(), 2);
        G.close();
        // Closed: nothing new, the accepted ones still count.
        assert!(G.accept().is_none());
        assert_eq!(G.pending(), 2);
        drop(first);
        assert_eq!(G.pending(), 1);
        drop(second);
        assert_eq!(G.pending(), 0);
    }

    #[test]
    fn mice_come_first_and_unknown_pids_last() {
        let g = group(vec![found(0x0fff, 9), found(0x025a, 4), found(0x00e6, 2)]);
        assert_eq!(
            keys(&g),
            [
                (0x00e5, 0, vec![0x00e6]),
                (0x025a, 0, vec![0x025a]),
                (0x0fff, 0, vec![0x0fff]),
            ]
        );
    }

    #[test]
    fn ids_stay_while_a_device_stays() {
        let mut r = Registry::new();
        assert!(!r.enumerated());
        let u = r.update(group(vec![found(0x00e6, 2), found(0x025a, 4)]));
        assert!(u.changed && r.enumerated());
        assert_eq!(u.fresh.len(), 2);
        let (mouse, kbd) = (r.devices()[0].id, r.devices()[1].id);
        assert_ne!(mouse, kbd);

        // Nothing changed: nothing to read.
        let u = r.update(group(vec![found(0x00e6, 2), found(0x025a, 4)]));
        assert!(!u.changed && u.fresh.is_empty());

        // The cable goes in: the same mouse, read again over the cable.
        let m = r.get(mouse).unwrap();
        m.store_at(
            m.gen(),
            Snapshot {
                polling: Some(1000),
                ..Snapshot::default()
            },
        );
        let u = r.update(group(vec![
            found(0x00e5, 1),
            found(0x00e6, 2),
            found(0x025a, 4),
        ]));
        assert!(u.changed);
        assert_eq!(u.fresh.iter().map(|d| d.id).collect::<Vec<_>>(), [mouse]);
        let m = r.by_key(MOUSE_KEY).unwrap();
        assert_eq!(m.id, mouse);
        assert_eq!(m.links()[0].link, Link::Wired);
        assert_eq!(m.snapshot().polling, Some(1000));

        // The cable comes out: read again, over the dongle.
        let u = r.update(group(vec![found(0x00e6, 2), found(0x025a, 4)]));
        assert!(u.changed);
        assert_eq!(u.fresh.len(), 1);

        // The keyboard leaves; it comes back with a new id but its slot.
        let slot = r.by_key(KEYBOARD_KEY).unwrap().slot.clone();
        let u = r.update(group(vec![found(0x00e6, 2)]));
        assert!(u.changed && u.fresh.is_empty());
        assert!(r.get(kbd).is_none());
        r.update(group(vec![found(0x00e6, 2), found(0x025a, 4)]));
        let back = r.by_key(KEYBOARD_KEY).unwrap();
        assert_ne!(back.id, kbd);
        assert!(Arc::ptr_eq(&back.slot, &slot));
        assert!(Arc::ptr_eq(&r.slot(KEYBOARD_KEY), &slot));
    }

    #[test]
    fn quick_settings_of_the_verified_devices() {
        let mouse = Quick::of(rzproto::catalog::by_pid(0x00e6).unwrap());
        assert!(mouse.battery && mouse.dpi && !mouse.game_mode);
        assert_eq!(mouse.polling, Some(&rzproto::POLLING_RATES[..]));
        assert_eq!(mouse.brightness, None);
        let kbd = Quick::of(rzproto::catalog::by_pid(0x025a).unwrap());
        assert!(kbd.battery && kbd.game_mode && !kbd.dpi);
        assert_eq!((kbd.polling, kbd.brightness), (None, Some(0)));
        // Bluetooth carries no feature reports: the battery over GATT only.
        let bt = Quick::of(rzproto::catalog::by_pid(0x025b).unwrap());
        assert_eq!(
            bt,
            Quick {
                battery: true,
                ..Quick::default()
            }
        );
        assert!(!bt.controls());
        assert_eq!((mouse.perf, kbd.perf), (None, None));
    }

    #[test]
    fn laptops_have_a_performance_mode_in_the_flyout() {
        let laptops = rzproto::catalog::all().filter(|i| i.category == Category::Laptop);
        for info in laptops {
            let q = Quick::of(info);
            let modes = info.caps.iter().find_map(|c| match c {
                Cap::Thermal { modes, .. } => Some(*modes),
                _ => None,
            });
            assert_eq!(q.perf, modes.filter(|m| !m.is_empty()), "{}", info.name);
            assert!(!q.battery, "the laptop battery is Windows'");
            assert_eq!(
                q.game_mode,
                info.caps
                    .iter()
                    .any(|c| c.kind() == rzproto::CapKind::GameMode),
                "{}",
                info.name
            );
            assert!(q.perf.is_none() || q.controls(), "{}", info.name);
        }
    }

    #[test]
    fn headsets_have_a_sidetone_switch_in_the_flyout() {
        use crate::model::audio;
        // BlackShark V3 X: class 18 on the 90-byte report.
        let bs = rzproto::catalog::by_pid(0x057c).unwrap();
        let q = Quick::of(bs);
        assert!(q.sidetone && q.controls());
        // A speaker has no sidetone, but its audio makes it usable.
        let nommo = rzproto::catalog::by_pid(0x0517).unwrap();
        assert!(!Quick::of(nommo).sidetone);
        assert!(view(0x0517, None).usable);
        for info in rzproto::catalog::all() {
            let q = Quick::of(info);
            assert_eq!(q.sidetone, audio::quick_sidetone(info), "{}", info.name);
            if info.p25().is_none() {
                // Off the 90-byte report, only the serial port and Bluetooth LE
                // read the battery.
                let other = matches!(
                    info.transport,
                    TransportSpec::Serial { .. } | TransportSpec::Ble { .. }
                );
                assert!(!q.battery || other, "{}", info.name);
            }
        }
        // The verified devices have no audio.
        for pid in [0x00e5, 0x00e6, 0x025a, 0x025c] {
            let q = Quick::of(rzproto::catalog::by_pid(pid).unwrap());
            assert!(!q.sidetone, "{pid:04x}");
        }
    }

    #[test]
    fn quick_settings_of_untested_devices() {
        let quick = |pid| Quick::of(rzproto::catalog::by_pid(pid).unwrap());
        // Razer Mamba Elite: one DPI value (no chips), polling 00/05.
        let elite = quick(0x0046);
        assert!(!elite.dpi);
        assert_eq!(elite.polling, Some(&[125, 500, 1000][..]));
        // Razer Lancehead Wireless: stages, polling per profile (00/0e).
        let lancehead = quick(0x006f);
        assert!(lancehead.dpi && lancehead.polling.is_some());
        // Razer Huntsman V2 Tenkeyless: a keyboard at up to 8000 Hz.
        let huntsman = quick(0x026b);
        assert_eq!(huntsman.polling.and_then(|r| r.last()), Some(&8000));
        assert!(huntsman.controls());
    }

    #[test]
    fn a_bluetooth_only_keyboard_is_listed_but_not_used() {
        // Its HID collections only, no GATT service: nothing to read.
        let g = group(vec![found(0x025b, 7)]);
        let mut r = Registry::new();
        r.update(g);
        let v = r.devices()[0].view();
        assert!(!v.usable && !v.ble && !v.reads());
        assert!(!v.in_flyout() && !v.has_battery() && !v.in_window());
        assert_eq!(v.name(), "BlackWidow V3 Pro");
        assert!(status_lines(&[v]).is_empty());
    }

    #[test]
    fn bluetooth_devices_show_their_battery() {
        // The BlackWidow V3 Pro over Bluetooth with its GATT service: the
        // battery only, no settings window.
        let mut r = Registry::new();
        r.update(group(vec![ble_found(0x025b, 7)]));
        let kbd = r.devices()[0].clone();
        assert!(kbd.ble_only());
        let v = kbd.view();
        assert!(v.ble && !v.usable && v.reads());
        assert!(v.has_battery() && v.in_flyout() && !v.in_window());
        assert_eq!(
            v.quick,
            Quick {
                battery: true,
                ..Quick::default()
            }
        );
        // Read by the 60-second pass, on its one worker.
        let reads = Sweep::Battery.reads(r.devices(), Vec::new());
        assert_eq!(ids(&reads.battery), [v.id]);
        // In the tooltip, and in the icon without a mouse.
        let mut shown = v.clone();
        shown.snapshot.battery = Some(Battery {
            percent: 64,
            charging: false,
        });
        assert_eq!(
            status_lines(std::slice::from_ref(&shown)),
            ["BlackWidow V3 Pro 64%"]
        );
        assert_eq!(
            icon_battery(std::slice::from_ref(&shown), IconShows::Auto).map(|b| b.percent),
            Some(64)
        );

        // On its dongle too: the dongle is used as before, Bluetooth not.
        r.update(group(vec![found(0x025c, 4), ble_found(0x025b, 7)]));
        let kbd = r.by_key(KEYBOARD_KEY).unwrap();
        assert!(!kbd.ble_only());
        let v = kbd.view();
        assert!(v.usable && !v.ble);
        assert_eq!(
            v.quick,
            Quick::of(rzproto::catalog::by_pid(0x025c).unwrap())
        );
        assert_eq!(
            kbd.links().iter().map(|f| f.pid).collect::<Vec<_>>(),
            [0x025c, 0x025b]
        );

        // A Bluetooth mouse of the catalog (DeathAdder V2 Pro, 008E).
        let mut r = Registry::new();
        r.update(group(vec![ble_found(0x008e, 3)]));
        let v = r.devices()[0].view();
        assert!(v.ble && v.has_battery() && v.in_flyout());
        assert_eq!(v.category(), Some(Category::Mouse));
        // A Bluetooth entry without a battery: listed, nothing read.
        let silent = rzproto::catalog::all()
            .find(|i| rzproto::ble::talks(i) && !has_battery_cap(i))
            .map(|i| i.pid);
        if let Some(pid) = silent {
            let mut r = Registry::new();
            r.update(group(vec![ble_found(pid, 5)]));
            let v = r.devices()[0].view();
            assert!(!v.reads() && !v.has_battery(), "{pid:04x}");
        }
    }

    #[test]
    fn the_kraken_v3_pro_talks_over_its_serial_port() {
        let mut r = Registry::new();
        r.update(group(vec![serial_found(0x052c, 2)]));
        let dev = r.devices()[0].clone();
        assert!(!dev.ble_only());
        let v = dev.view();
        assert_eq!(v.name(), "Kraken V3 Pro");
        assert!(v.usable && !v.ble && v.in_window());
        assert!(v.has_battery() && v.in_flyout());
        // Its battery and its sidetone switch.
        assert!(v.quick.battery && v.quick.sidetone);
        assert!(v.quick.controls());
        let reads = Sweep::Battery.reads(r.devices(), Vec::new());
        assert_eq!(ids(&reads.battery), [v.id]);
        // Cable and dongle are one device, the cable first.
        let g = group(vec![serial_found(0x052c, 2), serial_found(0x052d, 1)]);
        assert_eq!(keys(&g), [(0x052d, 0, vec![0x052d, 0x052c])]);
    }

    #[test]
    fn icon_shows_the_mouse_else_the_keyboard_else_the_lowest() {
        let other = other_wireless_mouse();
        let lowest = |v: &[View]| icon_battery(v, IconShows::Lowest).map(|b| b.percent);
        let shown = |v: &[View], c| icon_battery(v, c).map(|b| b.percent);

        let kbd_product = rzproto::catalog::by_pid(0x025c).unwrap().product;
        let keyboard = IconShows::Device(kbd_product);
        let both = [view(0x00e6, Some(57)), view(0x025c, Some(30))];
        assert_eq!(shown(&both, IconShows::Auto), Some(57));
        assert_eq!(shown(&both, keyboard), Some(30));
        assert_eq!(lowest(&both), Some(30));

        // An asleep mouse keeps the icon.
        let asleep = [view(0x00e6, None), view(0x025c, Some(30))];
        assert_eq!(shown(&asleep, IconShows::Auto), None);
        // So does the chosen device, asleep.
        let chosen_asleep = [view(0x00e6, Some(57)), view(0x025c, None)];
        assert_eq!(shown(&chosen_asleep, keyboard), None);
        // The keyboard only without a mouse.
        let kbd = [view(0x025c, Some(80))];
        assert_eq!(shown(&kbd, IconShows::Auto), Some(80));
        // Without the chosen device, as automatic.
        let mouse = [view(0x00e6, Some(57))];
        assert_eq!(shown(&mouse, keyboard), Some(57));
        // The chosen mouse of two, not the first.
        let mice = [view(0x00e6, Some(57)), view(other, Some(40))];
        assert_eq!(
            shown(&mice, IconShows::Device(mice[1].key.product)),
            Some(40)
        );
        // A chosen product rztray cannot talk to is not shown.
        let mut deaf = view(0x0fff, Some(10));
        deaf.quick.battery = true;
        let with_deaf = [deaf, view(0x00e6, Some(57))];
        assert_eq!(shown(&with_deaf, IconShows::Device(0x0fff)), Some(57));

        // The lowest charge of every device with a battery.
        let three = [
            view(0x00e6, Some(57)),
            view(other, Some(40)),
            view(0x025c, Some(45)),
        ];
        assert_eq!(lowest(&three), Some(40));
        assert_eq!(shown(&[], IconShows::Auto), None);
        // A device rztray cannot talk to does not count.
        let mut unknown = view(0x0fff, Some(10));
        unknown.quick.battery = true;
        assert_eq!(lowest(&[unknown, view(other, Some(40))]), Some(40));
    }

    #[test]
    fn icon_has_a_bar_for_each_battery_the_shown_one_first() {
        let other = other_wireless_mouse();
        let bars = |v: &[View], c| {
            let levels = icon_levels(v, c);
            // The first bar is the device of the digits.
            assert_eq!(levels.bars.first().copied().flatten(), levels.shown);
            levels
                .bars
                .iter()
                .map(|b| b.map(|b| b.percent))
                .collect::<Vec<_>>()
        };
        let three = [
            view(0x025c, Some(45)),
            view(0x00e6, Some(57)),
            view(other, Some(40)),
        ];
        assert_eq!(
            bars(&three, IconShows::Auto),
            [Some(57), Some(45), Some(40)]
        );
        assert_eq!(
            bars(&three, IconShows::Device(three[0].key.product)),
            [Some(45), Some(57), Some(40)]
        );
        assert_eq!(
            bars(&three, IconShows::Device(three[2].key.product)),
            [Some(40), Some(45), Some(57)]
        );
        assert_eq!(
            bars(&three, IconShows::Lowest),
            [Some(40), Some(45), Some(57)]
        );
        // An asleep device keeps its bar, empty.
        let asleep = [view(0x025c, Some(30)), view(0x00e6, None)];
        assert_eq!(bars(&asleep, IconShows::Auto), [None, Some(30)]);
        assert_eq!(bars(&asleep, IconShows::Lowest), [Some(30), None]);
        // Nothing with a reading: bars, no digits.
        let none = [view(other, None)];
        assert_eq!(bars(&none, IconShows::Lowest), [None]);
        assert_eq!(bars(&[], IconShows::Auto), []);
        // A device rztray cannot talk to has no bar.
        let mut unknown = view(0x0fff, Some(10));
        unknown.quick.battery = true;
        assert_eq!(
            bars(&[unknown, view(other, Some(40))], IconShows::Lowest),
            [Some(40)]
        );
    }

    #[test]
    fn icon_choice_codes() {
        let all = [
            IconShows::Auto,
            IconShows::Lowest,
            IconShows::Device(0x00e5),
            IconShows::Device(0xffff),
        ];
        for c in all {
            assert_eq!(IconShows::from_code(c.code().as_deref()), c);
        }
        assert_eq!(IconShows::Device(0x00e5).code().unwrap(), "device:00e5");
        assert_eq!(IconShows::from_code(Some(" Lowest ")), IconShows::Lowest);
        assert_eq!(
            IconShows::from_code(Some("Device:00E5")),
            IconShows::Device(0x00e5)
        );
        // What an older rztray stored, and anything else: the default.
        for code in ["keyboard", "cat", "device:", "device:e5", "device:+0e5", ""] {
            assert_eq!(IconShows::from_code(Some(code)), IconShows::Auto, "{code}");
        }
        assert_eq!(IconShows::from_code(None), IconShows::Auto);
    }

    #[test]
    fn icon_choices_are_the_connected_batteries_and_the_chosen_one() {
        let other = other_wireless_mouse();
        let mouse = view(0x00e6, Some(57));
        let product = IconShows::Device(mouse.key.product);
        // A device without a battery rztray reads is no choice.
        let mut deaf = view(0x0fff, Some(10));
        deaf.quick.battery = true;
        let views = [mouse.clone(), deaf, view(other, None)];
        let second = IconShows::Device(views[2].key.product);
        assert_eq!(
            icon_choices(&views, IconShows::Auto),
            [product, second, IconShows::Lowest]
        );
        // Two units of a product are one choice.
        let mut twin = mouse.clone();
        twin.key.nth = 1;
        assert_eq!(
            icon_choices(&[mouse.clone(), twin], IconShows::Lowest),
            [product, IconShows::Lowest]
        );
        // The chosen product stays a choice while it is away.
        let away = IconShows::Device(0x025c);
        assert_eq!(
            icon_choices(std::slice::from_ref(&mouse), away),
            [product, away, IconShows::Lowest]
        );
        // Nothing connected: the lowest battery is all there is to pick.
        assert_eq!(icon_choices(&[], IconShows::Auto), [IconShows::Lowest]);

        // Before anything is picked the settings show what the icon
        // does: the mouse, else the keyboard, else the lowest battery.
        let kbd = view(0x025c, Some(30));
        let keyboard = IconShows::Device(kbd.key.product);
        let auto = |v: &[View]| IconShows::Auto.resolved(v);
        assert_eq!(auto(&[kbd.clone(), mouse.clone()]), product);
        assert_eq!(auto(std::slice::from_ref(&kbd)), keyboard);
        assert_eq!(auto(&[]), IconShows::Lowest);
        let mut deaf = view(0x0fff, Some(10));
        deaf.quick.battery = true;
        assert_eq!(auto(&[deaf]), IconShows::Lowest);
        // It is always one of the choices, and the icon's device.
        for views in [vec![kbd.clone(), mouse.clone()], vec![kbd.clone()], vec![]] {
            let shown = auto(&views);
            assert!(icon_choices(&views, IconShows::Auto).contains(&shown));
            assert_eq!(
                icon_levels(&views, shown),
                icon_levels(&views, IconShows::Auto)
            );
        }
        // A picked choice stays what it is.
        assert_eq!(away.resolved(std::slice::from_ref(&mouse)), away);
        assert_eq!(IconShows::Lowest.resolved(&[mouse]), IconShows::Lowest);
        assert_eq!(product.label(), views[0].name());
        assert_eq!(IconShows::Device(0x0fff).label(), "Razer device 0FFF");
    }

    #[test]
    fn tooltip_has_a_line_per_battery_and_fits() {
        let mut kbd = view(0x025c, Some(80));
        kbd.snapshot.battery.as_mut().unwrap().charging = true;
        let mut asleep = view(0x00e6, None);
        asleep.snapshot.problem = Some("asleep".into());
        let lines = status_lines(&[view(0x00e6, Some(57)), kbd, asleep]);
        assert_eq!(
            lines,
            [
                "Viper V4 Pro 57%",
                "BlackWidow V3 Pro 80% (charging)",
                "Viper V4 Pro: no answer"
            ]
        );
        assert_eq!(
            tooltip(&lines, TIP_MAX),
            "Viper V4 Pro 57%\nBlackWidow V3 Pro 80% (charging)\nViper V4 Pro: no answer"
        );
        // Whole lines only.
        assert_eq!(tooltip(&lines, 40), "Viper V4 Pro 57%");
        assert_eq!(tooltip(&lines, 10), "Viper V4 P");
        let many: Vec<String> = (0..20).map(|i| format!("Device number {i} 50%")).collect();
        let tip = tooltip(&many, TIP_MAX);
        assert!(tip.encode_utf16().count() <= TIP_MAX);
        assert!(tip.ends_with('%'));
        // No battery anywhere: the names; nothing at all: say so.
        assert_eq!(status_lines(&[view(0x0fff, None)]), Vec::<String>::new());
        assert!(tooltip(&[], TIP_MAX).starts_with("rztray: "));
        assert_eq!(cut("zażółć", 3), "zaż");
    }

    #[test]
    fn the_menu_has_a_row_for_every_device_rztray_reads() {
        // With a battery or without one (here: a keyboard taken as having
        // none); no row for a device rztray does not know.
        let mut no_battery = view(0x025c, None);
        no_battery.quick.battery = false;
        assert!(!no_battery.has_battery());
        let views = [view(0x00e6, Some(83)), no_battery, view(0x0fff, None)];
        let names: Vec<String> = menu_devices(&views).iter().map(|v| v.name()).collect();
        assert_eq!(names, ["Viper V4 Pro", "BlackWidow V3 Pro"]);
    }

    #[test]
    fn a_reported_dpi_picks_its_stage() {
        let dpi = |x, y| rzproto::Dpi { x, y };
        let mut stages = DpiStages {
            active: 1,
            stages: vec![dpi(400, 400), dpi(800, 800), dpi(1600, 1600)],
        };
        assert!(dpi_reported(&mut stages, 1600, 1600));
        assert_eq!(stages.active, 3);
        // A DPI that is no stage, or one that two stages have: the device
        // is read instead, and nothing changes here.
        assert!(!dpi_reported(&mut stages, 1200, 1200));
        assert!(!dpi_reported(&mut stages, 800, 400));
        stages.stages.push(dpi(400, 400));
        assert!(!dpi_reported(&mut stages, 400, 400));
        assert_eq!(stages.active, 3);
    }

    #[test]
    fn requests_during_a_read_run_one_more() {
        let reads = AtomicU8::new(0);
        assert!(start_read(&reads));
        // Asked for twice while reading: one more read, not two.
        assert!(!start_read(&reads));
        assert!(!start_read(&reads));
        assert!(!read_done(&reads));
        assert!(read_done(&reads));
        assert!(start_read(&reads));
        assert!(read_done(&reads));
    }

    #[test]
    fn a_change_replaces_a_waiting_one_of_its_setting() {
        let c: Changes<u8> = Changes::default();
        let (dpi, poll) = (TypeId::of::<u8>(), TypeId::of::<u16>());
        assert!(c.put(dpi, 1));
        // A worker runs: later changes wait for it.
        assert!(!c.put(dpi, 2));
        assert!(!c.put(poll, 3));
        assert!(!c.put(dpi, 4));
        assert_eq!(c.take(), Some(4));
        assert_eq!(c.take(), Some(3));
        assert_eq!(c.take(), None);
        // The worker stopped: the next change starts one.
        assert!(c.put(poll, 5));
    }

    #[test]
    fn sweeps_merge_into_the_biggest() {
        let mut s = Sweeps::new();
        assert!(s.ask(Sweep::Battery));
        assert_eq!(s.take().map(|p| p.sweep), Some(Sweep::Battery));
        // Asked for while one runs: no new worker, the biggest follows.
        assert!(!s.ask(Sweep::Enumerate));
        assert!(!s.ask(Sweep::Full));
        assert!(!s.ask(Sweep::Battery));
        assert_eq!(s.take().map(|p| p.sweep), Some(Sweep::Full));
        assert_eq!(s.take(), None);
        assert!(s.ask(Sweep::Enumerate));
    }

    #[test]
    fn the_battery_read_does_not_enumerate() {
        let mut s = Sweeps::new();
        // The 60-second read alone: the registry's devices, no
        // enumeration. Once every tick enumerated HID, cameras, serial
        // ports and Bluetooth.
        assert!(s.ask(Sweep::Battery));
        let battery = Pass {
            sweep: Sweep::Battery,
            enumerate: false,
        };
        assert_eq!(s.take(), Some(battery));
        // A device change waiting with it: the battery pass enumerates.
        assert!(!s.ask(Sweep::Enumerate));
        assert!(!s.ask(Sweep::Battery));
        let both = Pass {
            sweep: Sweep::Battery,
            enumerate: true,
        };
        assert_eq!(s.take(), Some(both));
        assert_eq!(s.take(), None);
        // Refresh and device changes enumerate.
        assert!(Sweep::Full.enumerates() && Sweep::Enumerate.enumerates());
        assert!(!Sweep::Battery.enumerates());
        assert!(s.ask(Sweep::Battery));
        assert_eq!(s.take(), Some(battery));
    }

    #[test]
    fn a_device_answers_for_its_view_without_making_one() {
        // What a pass asks of every device (does rztray read it, has it a
        // battery) is what its view says, for every entry of the catalog
        // on a HID link, over Bluetooth LE and on a serial port.
        let mut checked = 0;
        for info in rzproto::catalog::all() {
            let links = [
                found(info.pid, 1),
                ble_found(info.pid, 1),
                serial_found(info.pid, 1),
            ];
            for link in links {
                let mut r = Registry::new();
                r.update(group(vec![link]));
                for d in r.devices() {
                    let v = d.view();
                    assert_eq!(d.reads(), v.reads(), "{:04x}", info.pid);
                    assert_eq!(d.has_battery(), v.has_battery(), "{:04x}", info.pid);
                    checked += 1;
                }
            }
        }
        assert!(checked > 100);
        // An unknown PID is read by nobody.
        let mut r = Registry::new();
        r.update(group(vec![found(0x0fff, 1)]));
        assert!(!r.devices()[0].reads() && !r.devices()[0].has_battery());
    }

    #[test]
    fn a_battery_read_is_shown_only_when_it_changed_the_snapshot() {
        let level = |percent| Battery {
            percent,
            charging: false,
        };
        let mut s = Snapshot {
            gen: 1,
            link: Some(Link::Wireless),
            answered: true,
            battery: Some(level(57)),
            polling: Some(1000),
            ..Snapshot::default()
        };
        // The same level again, as most minutes: nothing to redraw.
        let before = s.clone();
        assert!(!take_battery(&mut s, Some(Link::Wireless), Ok(level(57))));
        assert_eq!(s, before);
        // A read that did not get as far as a link keeps the last one.
        assert!(!take_battery(&mut s, None, Ok(level(57))));
        assert_eq!(s, before);
        // Another level, the cable, a charge beginning: each is shown.
        assert!(take_battery(&mut s, Some(Link::Wireless), Ok(level(56))));
        assert!(take_battery(&mut s, Some(Link::Wired), Ok(level(56))));
        let charging = Battery {
            percent: 56,
            charging: true,
        };
        assert!(take_battery(&mut s, Some(Link::Wired), Ok(charging)));
        assert_eq!((s.battery, s.link), (Some(charging), Some(Link::Wired)));
        // Asleep: no level, and why; the quick settings stay.
        assert!(take_battery(&mut s, None, Err("asleep".into())));
        assert_eq!((s.battery, s.answered), (None, false));
        assert_eq!(s.problem.as_deref(), Some("asleep"));
        assert_eq!(s.polling, Some(1000));
        // Still asleep a minute later: the same; another reason is shown.
        assert!(!take_battery(&mut s, None, Err("asleep".into())));
        assert!(take_battery(&mut s, None, Err("unplugged".into())));
        // Awake again. A problem left by a failed change goes with it.
        assert!(take_battery(&mut s, None, Ok(level(56))));
        assert_eq!((s.answered, s.problem.as_deref()), (true, None));
        s.problem = Some("the change failed".into());
        assert!(take_battery(&mut s, None, Ok(level(56))));
        assert_eq!(s.problem, None);
    }

    #[test]
    fn devices_are_looked_for_after_what_can_be_one_of_them() {
        const HID: &str = "{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let mouse = format!(r"\\?\hid#vid_1532&pid_00e5&mi_03#8&1d6b0c2a&0&0000#{HID}");
        assert!(concerns(Arrival::Interface(&mouse)));
        // Another vendor's controller, in the middle of a game: nothing.
        let pad = format!(r"\\?\hid#vid_045e&pid_0b13&ig_00#9&1&0&0000#{HID}");
        assert!(!concerns(Arrival::Interface(&pad)));
        // A USB stick neither; a COM port names no vendor, and what
        // could not be read is not told apart.
        assert!(!concerns(Arrival::Volume));
        assert!(concerns(Arrival::Other));
        assert!(concerns(Arrival::Interface("")));
    }

    fn ids(devs: &[Arc<Dev>]) -> Vec<DevId> {
        devs.iter().map(|d| d.id).collect()
    }

    #[test]
    fn a_battery_pass_reads_new_devices_in_full() {
        let mut r = Registry::new();
        r.update(group(vec![found(0x00e6, 2)]));
        let mouse = r.devices()[0].id;

        // A device change waits behind a running pass, then the 60-second
        // read asks too: the Battery pass stands for both.
        let mut s = Sweeps::new();
        assert!(s.ask(Sweep::Full));
        assert_eq!(s.take().map(|p| p.sweep), Some(Sweep::Full));
        assert!(!s.ask(Sweep::Enumerate));
        assert!(!s.ask(Sweep::Battery));
        let pass = s.take().unwrap();
        assert_eq!(pass.sweep, Sweep::Battery);
        assert!(pass.enumerate);
        let pass = pass.sweep;

        // Its enumeration finds the keyboard: read in full, not only its
        // battery; the mouse only for its battery.
        let u = r.update(group(vec![found(0x00e6, 2), found(0x025a, 4)]));
        let kbd = r.by_key(KEYBOARD_KEY).unwrap().id;
        assert_eq!(ids(&u.fresh), [kbd]);
        let reads = pass.reads(r.devices(), u.fresh);
        assert_eq!(ids(&reads.full), [kbd]);
        assert_eq!(ids(&reads.battery), [mouse]);

        // A device without a battery rztray reads is still read when new.
        let u = r.update(group(vec![
            found(0x00e6, 2),
            found(0x025a, 4),
            found(0x0fff, 9),
        ]));
        let other = r.by_key(DevKey {
            product: 0x0fff,
            nth: 0,
        });
        let other = other.unwrap().id;
        assert_eq!(ids(&u.fresh), [other]);
        let reads = Sweep::Battery.reads(r.devices(), u.fresh);
        assert_eq!(ids(&reads.full), [other]);
        assert_eq!(ids(&reads.battery), [mouse, kbd]);

        // Nothing new: only batteries.
        let u = r.update(group(vec![found(0x00e6, 2), found(0x025a, 4)]));
        let reads = Sweep::Battery.reads(r.devices(), u.fresh);
        assert!(reads.full.is_empty());
        assert_eq!(ids(&reads.battery), [mouse, kbd]);

        // The other passes: new devices, or every device.
        let u = r.update(group(vec![found(0x00e6, 2)]));
        let reads = Sweep::Enumerate.reads(r.devices(), u.fresh);
        assert!(reads.full.is_empty() && reads.battery.is_empty());
        let reads = Sweep::Full.reads(r.devices(), Vec::new());
        assert_eq!(ids(&reads.full), [mouse]);
        assert!(reads.battery.is_empty());
    }

    #[test]
    fn a_waiting_thread_is_let_in() {
        let slot = Arc::new(Slot::default());
        let held = slot.lock();
        let got = Arc::new(AtomicBool::new(false));
        let t = {
            let (slot, got) = (slot.clone(), got.clone());
            std::thread::spawn(move || {
                let _g = slot.lock();
                got.store(true, Ordering::SeqCst);
            })
        };
        while slot.waiting.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        drop(held);
        // Gives the waiting thread the lock before taking it again.
        slot.let_others_in();
        drop(slot.lock());
        t.join().unwrap();
        assert!(got.load(Ordering::SeqCst));
        assert_eq!(slot.waiting.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cameras_are_listed_but_have_no_battery_or_flyout() {
        const KIYO_PRO: u16 = 0x0e05;
        let mut r = Registry::new();
        let u = r.update(group(vec![
            found(KIYO_PRO, 9),
            found(rzproto::PID_DONGLE, 1),
        ]));
        assert_eq!(u.fresh.len(), 2);
        let views: Vec<View> = r.devices().iter().map(|d| d.view()).collect();
        // Mice first, the camera after.
        assert_eq!(views[0].info.map(|i| i.pid), Some(rzproto::PID_DONGLE));
        let cam = &views[1];
        assert_eq!(cam.name(), "Kiyo Pro");
        assert!(cam.is_camera() && cam.in_window());
        assert!(!cam.usable && !cam.has_battery() && !cam.in_flyout());
        assert_eq!(cam.quick, Quick::default());
        assert!(!views[0].is_camera() && views[0].in_window());
        // The battery pass reads the mouse only.
        let reads = Sweep::Battery.reads(r.devices(), Vec::new());
        assert_eq!(ids(&reads.battery), [views[0].id]);
        // The tooltip and the icon know nothing of it.
        let cam_only = std::slice::from_ref(cam);
        assert!(status_lines(cam_only).is_empty());
        for choice in icon_choices(cam_only, IconShows::Device(cam.key.product)) {
            assert_eq!(icon_battery(cam_only, choice), None);
        }
        for info in rzproto::catalog::all() {
            assert_eq!(
                is_camera(info),
                info.category == Category::Camera && info.transport == TransportSpec::Uvc,
                "{}",
                info.name
            );
        }
    }

    #[test]
    fn the_cooler_and_the_capture_card_are_used_but_have_no_battery() {
        const HANBO: u16 = 0x0f35;
        const RIPSAW: u16 = 0x0d03;
        let mut r = Registry::new();
        let u = r.update(group(vec![
            found(HANBO, 3),
            found(RIPSAW, 4),
            found(rzproto::PID_DONGLE, 1),
        ]));
        assert_eq!(u.fresh.len(), 3);
        let views: Vec<View> = r.devices().iter().map(|d| d.view()).collect();
        assert_eq!(views[0].info.map(|i| i.pid), Some(rzproto::PID_DONGLE));
        for v in &views[1..] {
            // In the settings window, not in the flyout or the battery pass.
            assert!(v.usable && v.in_window(), "{}", v.name());
            assert!(!v.has_battery() && !v.in_flyout(), "{}", v.name());
            assert_eq!(v.quick, Quick::default());
            assert!(!v.is_camera());
        }
        let reads = Sweep::Battery.reads(r.devices(), Vec::new());
        assert_eq!(ids(&reads.battery), [views[0].id]);
        // The tooltip lists them by name only when nothing has a battery.
        let others = &views[1..];
        assert_eq!(status_lines(others).len(), 2);
        for choice in icon_choices(others, IconShows::Device(others[0].key.product)) {
            assert_eq!(icon_battery(others, choice), None);
        }
    }

    #[test]
    fn short_names() {
        assert_eq!(short_name("Razer Viper V4 Pro"), "Viper V4 Pro");
        assert_eq!(short_name("Viper"), "Viper");
        assert_eq!(view(0x0fff, None).name(), "Razer device 0FFF");
    }

    #[test]
    fn a_history_is_a_units_only_by_its_serial_number() {
        let dev = DevKey {
            product: 0x00e5,
            nth: 0,
        };
        let by_serial = history::Id::Stored(history::Key::of_serial(0x00e5, "PM2412H12345678"));
        let session = |dev, gen| history::Id::Session(history::Source { dev, gen });
        let read = Some("PM2412H12345678");

        // Not known until a read of the generation says.
        let mut u = Unit::default();
        assert_eq!(u.at(1), None);
        assert_eq!(u.learn(dev, 7, 1, read), Some(by_serial));
        assert_eq!(u.at(1), Some(by_serial));
        // Known: nothing changes it within the generation.
        assert_eq!(u.learn(dev, 7, 1, None), Some(by_serial));
        assert_eq!(u.learn(dev, 7, 1, Some("XY99")), Some(by_serial));
        // The cable is pulled, the dongle takes over: asked again, and
        // the same unit has the same history.
        assert_eq!(u.at(2), None);
        assert_eq!(u.learn(dev, 7, 2, read), Some(by_serial));
        // A late answer of the generation before is dropped.
        assert_eq!(u.learn(dev, 7, 1, Some("OTHER1")), None);
        assert_eq!(u.at(2), Some(by_serial));
        // Another unit behind the dongle: another history.
        let other = u.learn(dev, 7, 3, Some("PM2412H00000001"));
        assert!(matches!(other, Some(history::Id::Stored(_))) && other != Some(by_serial));

        // Without a serial number (none to ask for, a request that
        // failed, an answer that names nothing): a history of this
        // connection under this generation, which has no file.
        for none in [None, Some(""), Some("0000"), Some("\0\0\0\0")] {
            let mut u = Unit::default();
            assert_eq!(u.learn(dev, 7, 1, none), Some(session(7, 1)), "{none:?}");
            // It stays that for the generation, even if a serial number
            // turned up: the generation's history does not split.
            assert_eq!(u.learn(dev, 7, 1, read), Some(session(7, 1)));
            // The next generation: another one, empty.
            assert_eq!(u.learn(dev, 7, 2, none), Some(session(7, 2)));
        }
        // Unit A is unplugged and unit B of the same product plugged in:
        // the same place among the connected devices (`DevKey`), another
        // connection, and nothing of A's.
        let a = Unit::default().learn(dev, 7, 1, None);
        let b = Unit::default().learn(dev, 8, 1, None);
        assert_ne!(a, b);
        assert_eq!(b, Some(session(8, 1)));
        // Two units of a product side by side never share one either.
        let second = DevKey {
            product: 0x00e5,
            nth: 1,
        };
        assert_ne!(Unit::default().learn(second, 9, 1, None), a);
    }

    #[test]
    fn a_generation_asks_for_the_serial_number_once() {
        let dev = DevKey {
            product: 0x00e5,
            nth: 0,
        };
        // How many requests go out over battery reads whose serial
        // requests would be answered with `answers`, one after another,
        // asking and learning as `win::unit_of` does.
        fn requests(u: &mut Unit, dev: DevKey, gen: Gen, answers: &[Option<&str>]) -> usize {
            let mut sent = 0;
            for answer in answers {
                if u.at(gen).is_none() && u.ask(gen) {
                    sent += 1;
                    u.learn(dev, 7, gen, *answer);
                }
            }
            sent
        }
        // Three battery reads, the serial number failing each time it
        // would be asked: one request, and the generation is settled.
        let mut u = Unit::default();
        assert_eq!(requests(&mut u, dev, 1, &[None, None, None]), 1);
        assert!(matches!(u.at(1), Some(history::Id::Session(_))));
        // Answered at once: one.
        let mut u = Unit::default();
        let serial = Some("PM2412H12345678");
        assert_eq!(requests(&mut u, dev, 1, &[serial, serial, serial]), 1);
        // A request that never came back (its read was called off) is
        // still the generation's one.
        let mut u = Unit::default();
        assert!(u.ask(1));
        assert!(!u.ask(1));
        assert_eq!(u.at(1), None);
        assert_eq!(requests(&mut u, dev, 1, &[serial, serial]), 0);
        // The next generation asks once more; an older one never.
        assert!(u.ask(2));
        assert!(!u.ask(2));
        assert!(!u.ask(1));
        // A device that is never asked (no request in its family) does
        // not ask later either.
        let mut u = Unit::default();
        u.learn(dev, 7, 1, None);
        assert!(!u.ask(1));
    }

    #[test]
    fn a_view_names_the_unit_only_under_the_generation_that_learned_it() {
        let mut r = Registry::default();
        r.update(group(vec![found(0x00e5, 1)]));
        let dev = r.devices()[0].clone();
        assert_eq!(dev.view().unit, None);
        let key = dev.learn_unit(dev.gen(), Some("PM2412H12345678"));
        assert!(key.is_some());
        assert_eq!(dev.view().unit, key);
        assert_eq!(dev.unit_at(dev.gen()), key);
        // The dongle joins: another generation, the unit not known again.
        r.update(group(vec![found(0x00e5, 1), found(0x00e6, 2)]));
        let dev = r.devices()[0].clone();
        assert_eq!(dev.gen(), 2);
        assert_eq!(dev.view().unit, None);
        assert_eq!(dev.unit_at(2), None);
    }
}
