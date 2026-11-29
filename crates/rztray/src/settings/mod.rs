//! The settings window: every connected device in a sidebar, and under the
//! selected one the pages its capabilities need ,
//! drawn with GDI like the flyout. Every change is written to the device
//! right away, on a worker thread (one per device, so a keyboard's long key
//! read never holds up the others), and can be undone; each device has its
//! own undo history. A device is read, and its worker started, when it is
//! first shown: opening the window reads the device it opens on, not the
//! others.
//!
//! The window exists only while it is open. Closing it destroys the window,
//! ends its worker threads and frees every GDI object it made; nothing runs
//! for it in the background.
//!
//! This file is portable: the window's state, its layout constants, the
//! numbers its sliders and fields show, and drawing a page. It builds on
//! every target, so the pages can be laid out in tests on any host.
//! [`window`] (Windows only) has the window itself, the workers, editing and
//! input. [`io`] has what the workers send to a device, [`widgets`] the
//! painter helpers, [`side`] the sidebar, [`pages`] the pages and the
//! sections on each, [`sections`] one file per capability (its drawing, and
//! on Windows its clicks), and [`capture`] the key capture.

mod bar;
#[cfg(windows)]
mod capture;
mod io;
mod pages;
mod sections;
mod side;
mod snapshot;
#[cfg(test)]
mod tests;
mod widgets;
#[cfg(windows)]
mod window;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use rzproto::catalog::{Category, DeviceInfo};
use rzproto::{Action, Button, CapKind, DpiAction, Tracking, LANDING_RANGE, LIFT_OFF_RANGE};

use crate::devices::{self, DevKey, IconShows};
use crate::editor;
use crate::gfx::{colors, mix, rect, Color, Rect, Theme};
use crate::i18n::{self, t, Choice};
use crate::model::accessory::AccessoryEdit;
use crate::model::audio::AudioEdit;
use crate::model::buttons::LAYERS;
use crate::model::dpi::{self as dpi_model, DpiLimits};
use crate::model::keys::KeyMap;
use crate::model::sensor::LiftMemory;
use crate::model::{self, Change, DeviceView, Drag, History, Scale, Write};
use crate::platform::Window;
use pages::Page;
use sections::draw_page;
use side::draw_side;
use widgets::Ui;

#[cfg(all(windows, feature = "demo"))]
pub use window::take_shots;
#[cfg(windows)]
pub use window::{
    autostart_changed, close_window, device_refreshed, devices_changed, is_open, open, open_device,
    open_dpi, open_update, update_changed,
};
// What the sections' click handlers call on the window.
#[cfg(windows)]
use window::{commit, invalidate, menu, set_button, stale, with};

/// Default client size in 96-DPI pixels.
const WIDTH: i32 = 960;
const HEIGHT: i32 = 660;
/// Below this the page is cut off on the right instead of squeezed.
const LAYOUT_MIN_WIDTH: i32 = 800;
/// The widest the page's column of cards gets: in a wider window the
/// rest stays empty on its right, so a row's text and its controls are
/// never a screen apart.
const PAGE_MAX_WIDTH: i32 = 920;
const SIDE: i32 = 240;
const L: i32 = SIDE + 24;
/// Top of the page content.
const TOP: i32 = 84;
/// The page scrolls under the header from here up.
const CLIP_TOP: i32 = TOP - 8;

const GLYPH_REFRESH: char = '\u{E72C}';
const GLYPH_UNDO: char = '\u{E7A7}';
const GLYPH_REDO: char = '\u{E7A6}';

const TURBO_RATE: std::ops::RangeInclusive<i32> = 1..=100;

/// A number the user sets with a slider, a text field or both.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Value {
    DpiX,
    DpiY,
    Lift,
    Land,
    Angle,
    Sleep,
    Dim,
    LowBattery,
    Clutch,
    Rate,
    /// Not a number: a key combination typed as text (`ctrl+f13`), for
    /// keys the keyboard does not have.
    Combo,
    /// The brightness of an LED region, by id.
    Brightness(u8),
    /// A laptop's fixed fan speed, in rpm.
    FanRpm,
    /// A laptop's battery charge limit, in percent.
    ChargeLimit,
    /// A distance of analog keys, in hundredths of a millimetre.
    Analog(model::analog::Slider),
    /// The OLED screen's and accessory fans' sliders.
    Acc(crate::model::accessory::AccValue),
    /// A stick's or trigger's number on the Controller page.
    Controller(crate::model::controller::Knob),
    /// A camera control, in the camera's own units.
    Camera(rzproto::cap::camera::Control),
    /// Volume, sidetone, auto off and the custom EQ's bands.
    Audio(sections::audio::AudioValue),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    /// A page in the sidebar, by [`Page::index`].
    Nav(usize),
    Undo,
    Redo,
    Refresh,
    Stage(usize),
    RemoveStage(usize),
    AddStage,
    SeparateXY,
    Slider(Value),
    Field(Value),
    /// A polling rate, by index in the device's rates.
    Poll(usize),
    /// An onboard profile slot, by index (slot 1 is 0).
    Profile(usize),
    LiftMode(usize),
    Distance(usize),
    AngleOn,
    Dynamic(usize),
    Layer(usize),
    /// A button, by index in the device's button list.
    Button(usize),
    Kind(usize),
    ValueMenu,
    Capture,
    Default,
    RestoreButtons,
    Led(usize),
    Autostart,
    Language(usize),
    /// Whose battery the tray icon shows: opens its choices.
    IconShows,
    /// The page's scroll bar ([`bar`]): pressed and dragged, never clicked.
    PageBar,
    /// "Remove rztray from this PC" on the app's page.
    RemoveApp,
    /// How far back the Battery card's chart looks, by index in
    /// `model::battery::Range::ALL`.
    BatteryRange(usize),
    /// The Battery card's chart: says the time and the level under the
    /// pointer, never clicked.
    BatteryChart,
    /// "Check for updates", its toggle.
    UpdateCheck,
    /// The available release's page in the browser.
    ReleaseNotes,
    /// Installs the available release (asked first).
    Install,
    /// Checks for updates now, whenever the last check was.
    CheckNow,
    /// A device card in the sidebar, by index in the list.
    Device(usize),
    /// A key on the picture, by index in `Key::ALL` (then the keypad
    /// keys: `model::keys::key_at`).
    Key(usize),
    /// An effect of an LED region (by id), by index in `EFFECT_NAMES`.
    Effect(u8, usize),
    /// One colour, two or random, for breathing and starlight.
    ColorMode(u8, usize),
    Color(u8, usize),
    Direction(u8, usize),
    Speed(u8, usize),
    /// An LED region in the Lighting page's zone picker, by id.
    LightRegion(u8),
    GameMode,
    /// A switch of what game mode locks.
    GameLock(crate::model::gamemode::Lock),
    SleepOn,
    DimOn,
    NormalMode,
    SaveDiagnostics,
    /// A control on the Laptop page's fans and performance card.
    Thermal(sections::thermal::ThermalHit),
    /// A control on the Laptop page's other card.
    Laptop(sections::laptop::LaptopHit),
    /// The Scroll page's controls.
    Scroll(sections::scroll::ScrollHit),
    /// Smart dimming and the indicator light on Power & device.
    Extras(sections::power_extras::ExtrasHit),
    /// The Analog page's switches, choices and lists.
    Analog(sections::analog::AnalogHit),
    /// The OLED card on a keyboard's Lighting page.
    Oled(sections::oled::OledHit),
    /// The Accessory page's cards.
    Dock(sections::dock::DockHit),
    Fans(sections::fans::FansHit),
    Haptics(sections::haptics::HapticsHit),
    /// The Controller page's choices and switches.
    Controller(sections::controller::ControllerHit),
    /// The Camera page's switches, choices and reset.
    Camera(sections::camera::CameraHit),
    /// The Audio page's switches and presets.
    Audio(sections::audio::AudioHit),
    /// The ARGB controller's colours and switch on Accessory.
    Argb(sections::argb::ArgbHit),
    /// The AIO cooler's modes, effects, colours and directions.
    Aio(sections::aio::AioHit),
    /// The capture card's mutes on the Camera page.
    CaptureCard(sections::capture_card::CaptureHit),
}

/// A device worker's jobs.
enum Job {
    /// Reads the device, without its keys.
    Load,
    /// Reads `present` keys (by index in `Key::ALL`) of onboard profile
    /// `profile`, on the first `layers` layers.
    Keys {
        profile: u8,
        present: Vec<usize>,
        layers: u8,
    },
    /// Reads the actuation and rapid trigger of `present` analog keys (by
    /// index, as for `Keys`) of onboard profile `profile`, `per_hold` at a
    /// time.
    Analog {
        profile: u8,
        present: Vec<usize>,
        per_hold: usize,
    },
    /// Carries the value it replaces, shown again if the write fails, and
    /// counts as accepted until it is written ([`devices::accept_write`]).
    Write(Write, devices::WriteGuard),
    /// Writes the device's diagnostics report to this file.
    Diagnostics(std::path::PathBuf),
}

/// A worker's result, for the device of its key.
enum Done {
    /// Boxed: a view is several times the size of the other results.
    /// With how often the tray's snapshot of the device had changed when
    /// the read began ([`devices::stamp`]); `None` for a camera, which the
    /// tray shows nothing of.
    Loaded(
        DevKey,
        Result<Box<DeviceView>, String>,
        Option<devices::Stamp>,
    ),
    /// The profile the keys were read from, and the keys.
    Keys(DevKey, u8, Result<KeyMap, String>),
    /// `Ok` carries what of the write was not read back.
    Written(DevKey, Write, Result<Option<rzproto::Unreadable>, String>),
    /// The profile each analog key's settings were read from, and them.
    Analog(DevKey, u8, Result<model::analog::PerKey, String>),
    /// The path the worker wrote the report to, or why not: only shown
    /// by the window ([`Pane::diagnostics_done`]).
    Diagnostics(DevKey, Result<String, String>),
}

/// One device's side of the window: its view, its history, its reads and
/// what is selected on its pages. Kept by the device's key while the
/// device is connected.
struct Pane {
    key: DevKey,
    /// The registry's view of the device when the list last changed.
    dev: devices::View,
    /// Its worker; `None` for a device rztray cannot talk to. Each job
    /// goes with the link generation it was made under ([`Pane::submit`]).
    jobs: Option<Sender<(devices::Gen, Job)>>,
    /// The worker's end of `jobs` until the worker starts, which is when
    /// the pane is first shown: a device never shown has no thread, and
    /// nothing is read from it ([`Pane::load`]).
    idle: Option<Receiver<(devices::Gen, Job)>>,
    /// Set when the pane goes (the device left or the window closed): the
    /// worker then skips the reads still queued and stops a key read part
    /// way (writes already queued still run).
    stop: Arc<AtomicBool>,
    /// What the window shows: the device plus changes still being written.
    view: Option<DeviceView>,
    /// Why the first read failed.
    load_error: Option<String>,
    loading: bool,
    /// When the view was last read whole (seconds since 1970), 0 before:
    /// the Information cards say it.
    read_at: i64,
    /// Refresh was clicked: once a read is in, the tray reads the device
    /// too (its battery, which the window does not read).
    refreshed: bool,
    /// Writes sent and not answered yet.
    pending: usize,
    /// Of those, key writes: a key read answered before them is stale.
    /// Writes sent during a key read mostly run between its holds of the
    /// device and are patched into it, so they answer before it; only
    /// those sent after its last hold make it stale.
    key_writes: usize,
    history: History,
    keys_loading: bool,
    keys_error: Option<String>,
    /// Each analog key's settings are being read, or why they could not.
    analog_loading: bool,
    analog_error: Option<String>,
    /// A failed device read or write, with a retry action.
    device_error: Option<String>,
    /// A validation message, fixed under the title until the next edit.
    error: Option<String>,
    page: Page,
    /// The layer shown on Buttons and Keys, by index in `LAYERS`.
    layer: usize,
    /// The selected button, by index in the device's button list.
    button: usize,
    /// The selected key on Keys and Analog, by index in `Key::ALL` (then
    /// the keypad keys).
    kbd_key: usize,
    /// Horizontal offset of the Analog keyboard map.
    analog_scroll: i32,
    /// The editor targets the selected key instead of all keys.
    analog_selected: bool,
    /// A key has been picked on the Analog map.
    analog_has_key: bool,
    /// Bulk edit held for confirmation, previewed without writing.
    analog_asked: Option<crate::model::analog::AnalogEdit>,
    /// Row owning the pending proposal; set when a control proposes a replacement.
    analog_owner: Option<sections::analog::QuestionRow>,
    /// A new proposal requests one reveal; consumed by its next layout.
    analog_reveal: bool,
    /// Proposal generation, incremented on each proposal to consume its opening press.
    analog_revision: u64,
    separate_xy: bool,
    /// Lift-off settings to return to when switching modes.
    lift: LiftMemory,
    /// The last Save diagnostics.
    diagnostics: Option<sections::diagnostics::Saving>,
    /// The DPI stage whose cross was clicked once: its tile asks whether
    /// to remove it, and a second click there does
    /// ([`Pane::cross_clicked`]). Anything else takes the question back
    /// ([`State::unask`]).
    remove_asked: Option<usize>,
    /// The device confirmed a write, and was not read again on request
    /// since: the header says "Saved", not "Read" ([`status`]).
    saved: bool,
    /// The displayed values were changed outside this window.
    outside: bool,
}

/// The pane's side of the module [`devices`]' "Link generations": the
/// pane acts under `dev.gen`. Its view is read under that generation and
/// dropped, with its errors and undo history, when the generation changes
/// ([`Pane::relink`]); every job is sent under it ([`Pane::submit`]) and
/// refused by the device under another; a result of another generation is
/// dropped ([`Pane::load_done`], `job_done`).
impl Pane {
    /// Holds an edit without changing the view, history, or worker queue.
    fn ask_analog(
        &mut self,
        e: &crate::model::analog::AnalogEdit,
        row: Option<sections::analog::QuestionRow>,
    ) -> bool {
        self.analog_asked = None;
        let Some(v) = self.view.as_ref() else {
            return false;
        };
        if sections::analog::reads_keys(v) && sections::analog::exception_count(&v.analog, e) > 0 {
            self.analog_owner = row;
            self.analog_reveal = true;
            self.analog_revision = self.analog_revision.wrapping_add(1);
            self.analog_asked = Some(e.clone());
            true
        } else {
            false
        }
    }

    /// Hands `job` to the worker under the pane's link generation; false
    /// without a worker.
    fn submit(&self, job: Job) -> bool {
        self.jobs
            .as_ref()
            .is_some_and(|j| j.send((self.dev.gen, job)).is_ok())
    }

    /// Reads the device again (without its keys), unless a read is already
    /// on its way: that one is read again when it ends if its generation
    /// is not the pane's by then ([`Pane::load_done`]). Not before the
    /// pane was shown (its worker has not started): its first read comes
    /// with that.
    fn load(&mut self) {
        if !self.loading && self.idle.is_none() && self.submit(Job::Load) {
            self.loading = true;
            self.keys_error = None;
        }
    }

    /// Takes the registry's view of the device. When its link generation
    /// changed (a cable plugged in or pulled: what was read, typed or can
    /// be undone may be another unit's), the view goes with its errors
    /// and undo history, and the device is read again: now, or once the
    /// read on its way ends. A camera is read again once shown, and so is
    /// a device that was never shown. The open page stays one the device
    /// still has. True when the generation changed.
    fn relink(&mut self, v: devices::View) -> bool {
        let relinked = v.gen != self.dev.gen;
        let had_pages = self.pages().len() > 1;
        self.dev = v;
        if relinked {
            self.view = None;
            self.load_error = None;
            self.device_error = None;
            self.error = None;
            self.keys_error = None;
            self.analog_error = None;
            self.saved = false;
            self.remove_asked = None;
            self.analog_asked = None;
            self.history.clear();
            if !self.dev.is_camera() {
                self.load();
            }
        }
        // Its links decide its pages: one it lost is not left open, and
        // a device that can be talked to again opens on its first page,
        // as when it is first seen.
        if !had_pages && self.pages().len() > 1 {
            self.select_first();
        } else {
            self.fix_page();
        }
        relinked
    }

    /// A read made under generation `gen` came back; `now` is the
    /// device's generation in the registry (`None` once it left). Of
    /// another generation than both the pane's and the device's, it is
    /// dropped, whatever it says, and the read the pane is owed starts
    /// (when the registry is ahead of the pane, the device list that
    /// follows starts it). True when the view was taken: the tray reads
    /// the device too.
    fn load_done(
        &mut self,
        gen: devices::Gen,
        now: Option<devices::Gen>,
        result: Result<Box<DeviceView>, String>,
    ) -> bool {
        self.loading = false;
        if gen != self.dev.gen || now != Some(gen) {
            if now == Some(self.dev.gen) {
                self.load();
            }
            return false;
        }
        match result {
            // Writes queued after this read would be undone by it; read
            // again after them.
            Ok(_) if self.pending > 0 => {
                self.load();
                false
            }
            Ok(v) => {
                self.separate_xy = v.dpi.stages.as_ref().is_some_and(dpi_model::xy_differ);
                if let Some(t) = &v.sensor.tracking {
                    self.lift.remember(t);
                }
                self.outside = false;
                self.view = Some(*v);
                self.read_at = crate::history::now();
                self.load_error = None;
                self.remove_asked = None;
                self.analog_asked = None;
                // Read again because the user asked: what shows is what
                // was read, whatever was saved before. The header's
                // "Read" and the Information cards' time are of this
                // one read: nothing else sets either.
                if self.refreshed {
                    self.saved = false;
                }
                self.fix_page();
                true
            }
            Err(e) if self.view.is_none() => {
                self.load_error = Some(e);
                false
            }
            Err(e) => {
                self.device_error = Some(e);
                false
            }
        }
    }

    /// The device answered the write `w`, which was the pane's
    /// ([`Pane::current`]). True when the tray should read the device
    /// again, for what it shows of it.
    fn written(&mut self, w: &Write, result: Result<Option<rzproto::Unreadable>, String>) -> bool {
        match result {
            Ok(note) => {
                self.outside = false;
                self.saved = true;
                match &w.change {
                    // Handing a device back resets its lighting, and
                    // another profile has other keys: show them. Another
                    // EQ preset may come with other bands.
                    Change::Mode(_)
                    | Change::Profile(_)
                    | Change::Audio(AudioEdit::EqPreset(_)) => {
                        self.load();
                        false
                    }
                    change => {
                        // A fixed fan speed that was not read back: say so.
                        if let (Some(view), Change::Accessory(AccessoryEdit::Fans(e))) =
                            (self.view.as_mut(), change)
                        {
                            view.accessory.fans.written(e, note);
                        }
                        change.in_snapshot(self.dev.info)
                    }
                }
            }
            Err(e) => {
                // Show what the device still holds: the old value now,
                // and whatever the reread finds once it is back (if it
                // fails too, the window still shows no unsaved value).
                if let Some(view) = self.view.as_mut() {
                    w.failed(view);
                    if let Some(t) = &view.dpi.stages {
                        self.separate_xy |= dpi_model::xy_differ(t);
                    }
                }
                self.device_error = Some(i18n::not_saved_because(&e));
                self.saved = false;
                self.remove_asked = None;
                self.analog_asked = None;
                self.history.clear();
                self.load();
                false
            }
        }
    }

    /// Reads the device again because the user asked, unless a read is
    /// already on its way. A key read counts too, like the disabled
    /// Refresh button: reading again would throw it away.
    fn refresh(&mut self) {
        self.analog_asked = None;
        if !self.loading && !self.keys_loading && !self.analog_loading {
            self.load();
            self.refreshed = true;
            self.device_error = None;
            self.error = None;
            self.history.clear();
        }
    }

    /// A click on the cross of DPI stage `i`: the first one asks, on the
    /// stage's tile; the second gives the table without the stage, to
    /// write. A cross hit by a click meant for its tile costs nothing.
    fn cross_clicked(&mut self, i: usize) -> Option<rzproto::DpiStages> {
        self.analog_asked = None;
        if self.remove_asked.replace(i) != Some(i) {
            return None;
        }
        self.remove_asked = None;
        dpi_model::remove_stage(self.view.as_ref()?.dpi.stages.as_ref()?, i)
    }

    /// Whether a result of a job made under `gen` is still the pane's:
    /// of its generation, which is the device's (`now`).
    fn current(&self, gen: devices::Gen, now: Option<devices::Gen>) -> bool {
        gen == self.dev.gen && now == Some(gen)
    }

    /// Save diagnostics, asked for under generation `gen`, ended with
    /// `saved`: the path the device's worker wrote the report to, or why
    /// not. `now` as for [`Pane::load_done`]. Only shown: the file is
    /// written (or not) by then, and nothing here has a path to write
    /// through. Shown as it is only while of the pane's and the device's
    /// generation; otherwise the card says the device changed.
    fn diagnostics_done(
        &mut self,
        gen: devices::Gen,
        now: Option<devices::Gen>,
        saved: Result<String, String>,
    ) {
        let saved = if self.current(gen, now) {
            saved
        } else {
            Err(t().device_changed_not_saved.into())
        };
        self.diagnostics = Some(sections::diagnostics::Saving::Done(saved));
    }

    /// The entry its view was read with, else the registry's.
    fn info(&self) -> Option<&'static DeviceInfo> {
        self.view.as_ref().map(|v| v.info).or(self.dev.info)
    }

    fn category(&self) -> Option<Category> {
        self.info().map(|i| i.category)
    }

    /// The pages of its sidebar; only the app's settings for a device
    /// rztray cannot talk to.
    fn pages(&self) -> Vec<Page> {
        match self.info() {
            Some(info) if self.dev.in_window() => pages::pages(info),
            _ => vec![Page::App],
        }
    }

    /// Keeps the open page one the device has (its first otherwise).
    fn fix_page(&mut self) {
        let pages = self.pages();
        if !pages.contains(&self.page) {
            self.page = pages.first().copied().unwrap_or(Page::App);
        }
    }

    /// Opens its first page (Performance on a mouse, Lighting on a
    /// keyboard) and selects the back button as before (else the first).
    fn select_first(&mut self) {
        if let Some(Some(rzproto::catalog::Cap::Buttons { ids, .. })) = self
            .info()
            .map(|i| i.caps.iter().find(|c| c.kind() == CapKind::Buttons))
        {
            self.button = ids.iter().position(|d| d.id == Button::BACK.0).unwrap_or(0);
        }
        self.page = self.pages().first().copied().unwrap_or(Page::App);
    }

    /// The selected button's id.
    fn button_id(&self) -> Option<Button> {
        let v = self.view.as_ref()?;
        v.buttons.defs.get(self.button).map(|d| Button(d.id))
    }
}

/// What the text box shown over a field edits, as drawing needs it.
#[derive(Clone, Copy)]
struct Editing {
    value: Value,
    /// For typed keys: the action type they become (key or key turbo).
    key_kind: usize,
}

/// The workers' results, waiting for the window to pick them up, each
/// with the device it is for and the link generation its job was made
/// under: a result for a device that left never lands on another unit
/// that took its key, and one of an older generation is dropped.
type DoneQueue = Arc<Mutex<VecDeque<(devices::DevId, devices::Gen, Done)>>>;

/// What a click, a text box or a modal dialog acts for: the selected
/// device, its id (which tells it from another unit that takes its key
/// later) and the link generation its pane's view was read under (which
/// tells it from another unit its links gained since). See
/// [`State::target`].
type Acting = (DevKey, devices::DevId, devices::Gen);

struct State {
    /// The window, for its click handlers' dialogs and menus.
    hwnd: Window,
    theme: Theme,
    done: DoneQueue,
    /// Whether rztray starts with Windows. Read when the window opens or
    /// comes forward and after a toggle, not at every paint.
    autostart: bool,
    /// The language picked, read when the window opens.
    language: Choice,
    /// Whose battery the tray icon shows, read when the window opens.
    icon_shows: IconShows,
    /// What the update check shows ([`crate::update::status`]), read when
    /// the window opens and when it changes.
    update: crate::update::Shown,
    /// The connected devices, in the sidebar's order.
    panes: Vec<Pane>,
    /// Whether the panes come from a finished enumeration.
    listed: bool,
    /// The selected device.
    selected: Option<DevKey>,
    /// The message of the app's page: a failed change of the app's own
    /// settings.
    error: Option<String>,
    /// Waiting for a key press for the selected button or key: the action
    /// type it becomes (key or key turbo).
    capture: Option<usize>,
    hover: Option<Hit>,
    /// Where the pointer last was across the window, in units: what the
    /// Battery card's chart says is of that place.
    pointer_x: Option<i32>,
    pressed: Option<Hit>,
    dragging: Option<(Value, Drag)>,
    /// The page's scroll bar is dragged: how far under the thumb's top
    /// the pointer holds it ([`bar::Bar::press`]).
    bar_drag: Option<i32>,
    tracking_mouse: bool,
    /// This press committed an analog field into a question; consume its release.
    analog_question_press: bool,
    targets: Vec<(Rect, Hit)>,
    /// The text fields' whole rectangles; their click targets are cut off
    /// under the header.
    fields: Vec<(Rect, Value)>,
    /// What the open text box edits; the box itself is the window's.
    edit: Option<Editing>,
    /// How far the page is scrolled up, and where it ends unscrolled.
    scroll: i32,
    page_end: i32,
    /// How far the sidebar's device cards are scrolled up
    /// ([`side::layout`]); drawing clamps it to what the window allows.
    side_scroll: i32,
    /// The colours picked last in the colour dialog, kept while the window
    /// is open.
    custom_colors: [Color; 16],
    /// How far back the Battery card's chart looks, kept while the window
    /// is open.
    battery_range: model::battery::Range,
    /// What the pages worked out at their last paint.
    kept: Kept,
}

/// What the pages keep from one paint to the next, each with what it was
/// worked out from: worked out again only when that changed. Part of the
/// window's state, and gone with it.
#[derive(Default)]
struct Kept {
    /// The Battery card's chart, last charge and use.
    battery: RefCell<Option<sections::battery::Kept>>,
    /// The caps of the board's picture on Keys and Analog.
    caps: RefCell<Option<sections::keys::KeptCaps>>,
    /// The paint under way worked out anew something that shows outside
    /// the controls (the Battery card, for another minute or a history
    /// that changed): a paint of a part of the window is then followed
    /// by one of all of it, or the card would show old beside new.
    renewed: Cell<bool>,
}

impl State {
    fn pane(&self) -> Option<&Pane> {
        let key = self.selected?;
        self.panes.iter().find(|p| p.key == key)
    }

    fn pane_mut(&mut self) -> Option<&mut Pane> {
        let key = self.selected?;
        self.panes.iter_mut().find(|p| p.key == key)
    }

    /// The pane of device `id`, while it has `key`.
    fn pane_of(&mut self, key: DevKey, id: devices::DevId) -> Option<&mut Pane> {
        self.panes
            .iter_mut()
            .find(|p| p.key == key && p.dev.id == id)
    }

    /// The selected device and the generation it is acted on under
    /// ([`Acting`]). Work begun for one target (an open text box, a colour
    /// dialog or menu) is dropped when it no longer is the target once it
    /// ends: the device left, another took its key, or its links changed.
    fn target(&self) -> Option<Acting> {
        self.pane().map(|p| (p.key, p.dev.id, p.dev.gen))
    }

    /// The open page: the app's settings while no device is connected.
    fn page(&self) -> Page {
        self.pane().map_or(Page::App, |p| p.page)
    }

    /// The message line of the open page: the selected device's on its
    /// pages, the window's own on the app's page (start with Windows, the
    /// language, the tray icon, the update check), so neither shows under
    /// the other's title.
    fn error_mut(&mut self) -> &mut Option<String> {
        let key = self.selected.filter(|_| self.page() != Page::App);
        match self.panes.iter_mut().find(|p| Some(p.key) == key) {
            Some(p) => &mut p.error,
            None => &mut self.error,
        }
    }

    fn error(&self) -> Option<&String> {
        match self.pane().filter(|p| p.page != Page::App) {
            Some(p) => p.error.as_ref(),
            None => self.error.as_ref(),
        }
    }

    /// Remember whether committing the field during this press opened a question.
    fn question_opened_by_press(&mut self, revision: u64) -> bool {
        self.analog_question_press = self
            .pane()
            .is_some_and(|p| p.analog_asked.is_some() && p.analog_revision != revision);
        if self.analog_question_press {
            self.pressed = None;
            self.dragging = None;
            self.bar_drag = None;
        }
        self.analog_question_press
    }

    /// A release outside the client area will never reach button_up.
    fn question_pointer_left(&mut self) {
        self.pressed = None;
        self.analog_question_press = false;
    }

    /// Consume only the release belonging to a field commit that opened a question.
    fn question_release(&mut self) -> bool {
        std::mem::take(&mut self.analog_question_press)
    }

    /// Takes back the question a DPI stage's tile asks after a click on
    /// its cross ([`Pane::cross_clicked`]); true when one was asked. Esc
    /// does it, before it closes the window, and whatever changes the
    /// stages or the page under the question. Of every device: a tile
    /// asks only while it is the one shown. Also takes back analog
    /// overwrite proposals when their context becomes stale.
    fn unask(&mut self) -> bool {
        self.panes.iter_mut().fold(false, |any, p| {
            let dpi = p.remove_asked.take().is_some();
            let analog = p.analog_asked.take().is_some();
            any | dpi | analog
        })
    }

    /// A click on `hit`: any but one on a DPI stage's cross, which asks
    /// or answers, takes the question back. True when it did. Analog
    /// answers, map arrows and the proposing control preserve its preview;
    /// another control cancels it before acting on real values.
    fn click_unasks(&mut self, hit: Hit) -> bool {
        if self.pane().is_some_and(|p| sections::analog::owns(p, hit)) {
            return false;
        }
        if matches!(
            hit,
            Hit::Analog(
                sections::analog::AnalogHit::Replace
                    | sections::analog::AnalogHit::Cancel
                    | sections::analog::AnalogHit::Scroll(_)
            )
        ) {
            return false;
        }
        !matches!(hit, Hit::RemoveStage(_)) && self.unask()
    }

    /// Keep the control the user saw, but refresh its placement if removing an
    /// Analog question moved the rows. Never hit-test the old point again.
    fn prepare_click(&mut self, hit: Hit) -> (Hit, bool, bool) {
        let question = self
            .pane()
            .is_some_and(|p| p.page == Page::Analog && p.analog_asked.is_some());
        let cancelled = self.click_unasks(hit);
        (hit, cancelled, question && cancelled)
    }

    /// The pointer is over `hit` now: off the tile that asks, the
    /// question is taken back. True when it was.
    fn pointer_unasks(&mut self, hit: Option<Hit>) -> bool {
        let asked = self.pane().and_then(|p| p.remove_asked);
        let on_tile = matches!(hit, Some(Hit::Stage(i) | Hit::RemoveStage(i)) if Some(i) == asked);
        if on_tile {
            return false;
        }
        self.panes
            .iter_mut()
            .fold(false, |any, p| any | p.remove_asked.take().is_some())
    }
}

/// What the header says of the selected device's settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    Reading,
    /// A write is on its way.
    Saving,
    /// The last write failed, or a read after the first.
    NotSaved,
    /// The device confirmed a write. "Saved" after a read alone would
    /// claim a save nobody made.
    Saved,
    /// What the window shows is what was read.
    Read,
    Outside,
    NotConnected,
}

/// The header's status for the selected device.
fn status(s: &State) -> Status {
    let p = s.pane();
    if p.is_some_and(|p| p.loading || p.keys_loading || p.analog_loading) {
        Status::Reading
    } else if p.is_some_and(|p| p.pending > 0) {
        Status::Saving
    } else if s.error().is_some() || s.pane().is_some_and(|p| p.device_error.is_some()) {
        Status::NotSaved
    } else if p.is_some_and(|p| p.view.is_some() && p.outside) {
        Status::Outside
    } else if p.is_some_and(|p| p.view.is_some() && p.saved) {
        Status::Saved
    } else if p.is_some_and(|p| p.view.is_some()) {
        Status::Read
    } else {
        Status::NotConnected
    }
}

/// `status` in words, for the selected device: a mouse's settings are
/// saved "to mouse". A camera keeps nothing when unplugged: there a write
/// is applied, not saved.
fn status_text(s: &State, status: Status) -> &'static str {
    let text = t();
    let p = s.pane();
    let (read, saved) = match p.and_then(Pane::category) {
        Some(Category::Mouse) => (text.read_mouse, text.saved),
        Some(Category::Keyboard | Category::Keypad) => (text.read_keyboard, text.saved_keyboard),
        _ => (text.read_device, text.saved_device),
    };
    match status {
        Status::Reading => text.reading_short,
        Status::Saving => text.saving,
        Status::NotSaved => text.not_saved,
        Status::Saved if p.is_some_and(|p| p.dev.is_camera()) => text.applied,
        Status::Saved => saved,
        Status::Read => read,
        Status::Outside => text.changed_elsewhere,
        Status::NotConnected => text.not_connected,
    }
}

thread_local! {
    /// The client size of the last paint, in 96-DPI units: the page's right
    /// edge and the window's bottom.
    static RIGHT: Cell<i32> = const { Cell::new(WIDTH - 24) };
    static BOTTOM: Cell<i32> = const { Cell::new(HEIGHT) };
}

fn right() -> i32 {
    RIGHT.with(Cell::get)
}

fn bottom() -> i32 {
    BOTTOM.with(Cell::get)
}

/// The action the editor shows: the selected key's on the Keys page, the
/// selected button's otherwise. `None` when it was not read.
fn selected(s: &State) -> Option<&Action> {
    let p = s.pane()?;
    let v = p.view.as_ref()?;
    let layer = LAYERS[p.layer.min(1)];
    if p.page == Page::Keys {
        v.keys.get(layer, p.kbd_key)
    } else {
        v.buttons.get(layer, p.button_id()?)
    }
}

/// The DPI limits of the open device; rzproto's full range for a mouse
/// whose DPI was not read (a clutch button still takes one).
fn dpi_limits(v: Option<&DeviceView>) -> DpiLimits {
    v.and_then(|v| v.dpi.limits).unwrap_or(DpiLimits {
        min: rzproto::DPI_MIN,
        max: rzproto::DPI_MAX,
        step: 1,
        xy: true,
        stages: rzproto::MAX_DPI_STAGES as u8,
        single: false,
    })
}

fn scale_of(value: Value, s: &State) -> Scale {
    let v = s.pane().and_then(|p| p.view.as_ref());
    let range = |r: Option<(i32, i32)>| r.map_or(Scale::linear(0, 0), |(a, b)| Scale::linear(a, b));
    match value {
        Value::DpiX | Value::DpiY | Value::Clutch => dpi_limits(v).scale(),
        Value::Lift => linear(LIFT_OFF_RANGE),
        Value::Land => {
            let lift = match v.and_then(|v| v.sensor.tracking) {
                Some(Tracking::Asymmetric { lift_off, .. }) => lift_off,
                _ => *LIFT_OFF_RANGE.end(),
            };
            // Landing stays below lift-off.
            let top = (lift as i32 - 1).min(*LANDING_RANGE.end() as i32);
            Scale::linear(
                *LANDING_RANGE.start() as i32,
                top.max(*LANDING_RANGE.start() as i32),
            )
        }
        Value::Angle => range(
            v.and_then(|v| v.sensor.rotation_range)
                .map(|r| (r.min as i32, r.max as i32)),
        ),
        Value::Sleep => range(v.and_then(|v| v.power.sleep_spec).map(|s| s.minutes())),
        Value::Dim => range(
            v.and_then(|v| v.power.dim_range)
                .map(|r| (r.min as i32, r.max as i32)),
        ),
        Value::LowBattery => range(
            v.and_then(|v| v.power.low_battery_range)
                .map(|r| (r.min as i32, r.max as i32)),
        ),
        Value::Rate => linear(TURBO_RATE),
        // Typed text, never on a slider.
        Value::Combo => Scale::linear(0, 0),
        Value::Brightness(_) => Scale::linear(0, 100),
        Value::FanRpm => v
            .and_then(|v| v.thermal.rpm_scale())
            .unwrap_or(Scale::linear(0, 0)),
        Value::ChargeLimit => range(
            v.and_then(|v| v.laptop.charge_range)
                .map(|r| (r.min as i32, r.max as i32)),
        ),
        Value::Analog(_) => sections::analog::scale(v),
        Value::Acc(a) => v.map_or(Scale::linear(0, 0), |v| v.accessory.scale(a)),
        Value::Controller(k) => range(v.map(|v| v.controller.range(k))),
        Value::Camera(c) => v
            .and_then(|v| v.camera.get(c))
            .map_or(Scale::linear(0, 0), |c| c.scale()),
        Value::Audio(a) => sections::audio::scale(a, v),
    }
}

/// A linear slider over one of rzproto's ranges.
fn linear<T: Copy + Into<i32>>(r: std::ops::RangeInclusive<T>) -> Scale {
    Scale::linear((*r.start()).into(), (*r.end()).into())
}

fn value_of(value: Value, s: &State) -> i32 {
    let p = s.pane();
    let v = p.and_then(|p| p.view.as_ref());
    let lift = p.map_or(LiftMemory::default(), |p| p.lift);
    let scale = scale_of(value, s);
    match value {
        Value::Clutch => match selected(s) {
            Some(Action::Dpi(DpiAction::Clutch { x, .. })) => *x as i32,
            _ => 400,
        },
        Value::Rate => match selected(s) {
            Some(Action::MouseTurbo { rate, .. } | Action::KeyTurbo { rate, .. }) => *rate as i32,
            // Shown (disabled) only while a key turbo waits for its keys.
            _ => editor::KEY_TURBO_RATE as i32,
        },
        Value::Combo => 0,
        Value::Brightness(r) => v
            .and_then(|v| v.lighting.region(r))
            .and_then(|r| r.brightness)
            .map_or(0, i32::from),
        // Off (or unread: no slider then) shows where the slider would start.
        Value::Sleep => match (
            v.and_then(|v| v.power.sleep_spec),
            v.and_then(|v| v.power.sleep),
        ) {
            (Some(spec), Some(Some(n))) => spec.shown(n),
            _ => scale.min,
        },
        Value::Dim => v
            .and_then(|v| v.power.dim.flatten())
            .map_or(scale.min, i32::from),
        Value::LowBattery => v
            .and_then(|v| v.power.low_battery)
            .map_or(scale.min, i32::from),
        Value::DpiX | Value::DpiY => {
            let dpi = v
                .and_then(|v| v.dpi.stages.as_ref())
                .and_then(|t| t.stages.get(dpi_model::active_index(t)).copied());
            match value {
                Value::DpiX => dpi.map_or(800, |d| d.x as i32),
                _ => dpi.map_or(800, |d| d.y as i32),
            }
        }
        Value::Lift => match v.and_then(|v| v.sensor.tracking) {
            Some(Tracking::Asymmetric { lift_off, .. }) => lift_off as i32,
            _ => lift.lift.0 as i32,
        },
        Value::Land => match v.and_then(|v| v.sensor.tracking) {
            Some(Tracking::Asymmetric { landing, .. }) => landing as i32,
            _ => lift.lift.1 as i32,
        },
        Value::Angle => v
            .and_then(|v| v.sensor.rotation)
            .map_or(0, |r| r.degrees as i32),
        // Not set yet (0) shows where the slider starts.
        Value::FanRpm => v
            .and_then(|v| v.thermal.rpm())
            .map_or(scale.min, i32::from)
            .clamp(scale.min, scale.max),
        Value::ChargeLimit => v
            .and_then(|v| v.laptop.charge_percent())
            .map_or(scale.min, i32::from),
        Value::Analog(a) => sections::analog::value(a, s),
        Value::Acc(a) => v.map_or(scale.min, |v| v.accessory.value(a)),
        Value::Controller(k) => v
            .and_then(|v| v.controller.value(k))
            .map_or(scale.min, |n| n.clamp(scale.min, scale.max)),
        Value::Camera(c) => v
            .and_then(|v| v.camera.get(c))
            .map_or(scale.min, |c| c.state.value),
        Value::Audio(a) => sections::audio::value(a, v, scale),
    }
}

fn value_text(value: Value, n: i32) -> String {
    match value {
        Value::Sleep | Value::Dim => format!("{n} min"),
        Value::LowBattery | Value::Brightness(_) | Value::ChargeLimit => format!("{n} %"),
        Value::FanRpm => format!("{n} rpm"),
        Value::Angle => format!("{n}°"),
        Value::Analog(_) => model::analog::mm_text(n.max(0) as u16),
        Value::Rate => format!("{n}/s"),
        Value::Acc(a) => sections::accessory::value_text(a, n),
        // Synapse's 0..100 scales, shown as percentages.
        Value::Controller(_) => format!("{n} %"),
        Value::Camera(c) => model::camera::field_text(c, n),
        Value::Audio(a) => sections::audio::text(a, n),
        _ => n.to_string(),
    }
}

fn draw(ui: &mut Ui, s: &State, views: &[devices::View], width: i32, height: i32) {
    RIGHT.with(|r| r.set((width.max(LAYOUT_MIN_WIDTH) - 24).min(L + PAGE_MAX_WIDTH)));
    BOTTOM.with(|b| b.set(height));
    let c = colors(s.theme);
    ui.p.fill(rect(0, 0, width, height), c.window);
    ui.p.fill(rect(SIDE, 0, SIDE + 1, height), c.border);
    draw_side(ui, s, views);
    draw_header(ui, s);
    ui.p.clip(Some(rect(SIDE + 1, CLIP_TOP, width, height)));
    ui.clip_top = CLIP_TOP;
    // Laid out twice: the cards are as tall as their rows turn out.
    widgets::measure(ui, |ui| draw_body(ui, s));
    ui.p.clip(None);
    ui.clip_top = 0;
    draw_bar(ui, s, width, height);
}

/// The page under the header: the open device's, or what stands in for
/// it.
fn draw_body(ui: &mut Ui, s: &State) {
    let text = t();
    match s.pane() {
        None => {
            let line = if s.listed {
                text.no_devices
            } else {
                text.looking_for_devices
            };
            ui.muted(line, rect(L, TOP, right(), TOP + 40));
            sections::app_card(ui, s, TOP + 48 - s.scroll);
        }
        Some(p) if !p.dev.in_window() => {
            ui.muted(text.unsupported_device, rect(L, TOP, right(), TOP + 40));
            // Its battery is read all the same (over Bluetooth LE): its
            // history shows.
            let mut top = TOP + 48 - s.scroll;
            if p.dev.has_battery() {
                top = sections::battery::draw(ui, s, &p.dev, top) + 12;
            }
            sections::app_card(ui, s, top);
        }
        // The app's settings do not wait for the device's read.
        Some(p) if p.page == Page::App => sections::app_card(ui, s, TOP - s.scroll),
        Some(p) => match (&p.view, &p.load_error) {
            (Some(v), _) => draw_page(ui, s, p, v),
            (None, Some(e)) => {
                let e = match p.category() {
                    Some(Category::Mouse) => i18n::cannot_read_settings(e),
                    Some(Category::Keyboard | Category::Keypad) => i18n::cannot_read_keyboard(e),
                    _ => i18n::cannot_read_device(e),
                };
                let end = sections::error_band(ui, &e, TOP - s.scroll);
                sections::diagnostics::draw(ui, p, end);
            }
            (None, None) => {
                let reading = match p.category() {
                    Some(Category::Mouse) => text.reading,
                    Some(Category::Keyboard | Category::Keypad) => text.reading_keyboard,
                    _ => text.reading_device,
                };
                ui.muted(reading, rect(L, TOP, right(), TOP + 40));
            }
        },
    }
}

/// The page's scroll bar at the window's right edge, while the page drawn
/// is taller than the window: wider and darker under the pointer and
/// while it is dragged. Right of the page's margin, so over none of its
/// controls; in a window narrower than the layout (the page is cut off on
/// the right there) it lies over what the page has at the edge, and wins.
fn draw_bar(ui: &mut Ui, s: &State, width: i32, height: i32) {
    // As the window's `max_scroll`, from this paint's page end.
    let max = ui.page_end + s.scroll + 20 - height;
    let Some(b) = bar::bar(height, max) else {
        return;
    };
    let held = s.bar_drag.is_some() || ui.hovered(Hit::PageBar);
    let (left, color) = if held {
        (width - 10, ui.c.muted)
    } else {
        (width - 8, mix(ui.c.window, ui.c.muted, 0.5))
    };
    let top = b.thumb_top(s.scroll);
    ui.p.round_r(rect(left, top, width - 4, top + b.thumb), 3, color, color);
    ui.hit(
        rect(width - bar::COLUMN, b.top, width, b.bottom),
        Hit::PageBar,
    );
}

/// The band under the header's icon buttons their tooltips show in, and
/// the widest a tooltip gets.
const TIP_TOP: i32 = 54;
const TIP_WIDTH: i32 = 320;

/// What the header's icon button `hit` says under the pointer: what it
/// does and its key ([`model::shortcut`]).
fn tip_of(hit: Hit) -> Option<&'static str> {
    let text = t();
    match hit {
        Hit::Undo => Some(text.tip_undo),
        Hit::Redo => Some(text.tip_redo),
        Hit::Refresh => Some(text.tip_refresh),
        _ => None,
    }
}

/// Where the tooltip of the pointer on `hit` may show, when it has one:
/// outside the button's click target, so a pointer that reaches or leaves
/// the button changes this much of the window too (the window's
/// `hover_to`). Above [`CLIP_TOP`]: over none of the page.
fn tip_reach(hit: Hit) -> Option<Rect> {
    tip_of(hit).map(|_| rect(right() - TIP_WIDTH, TIP_TOP, right(), CLIP_TOP))
}

/// The tooltip of the header button `hit`, whose middle is at `x`, while
/// the pointer is on it: under the button, within [`tip_reach`].
fn draw_tip(ui: &Ui, hit: Hit, x: i32) {
    let (Some(label), Some(reach)) = (tip_of(hit), tip_reach(hit)) else {
        return;
    };
    if !ui.hovered(hit) {
        return;
    }
    let c = ui.c;
    let w = (ui.p.text_width(label, 12, 400) + 18).min(reach.right - reach.left);
    let left = (x - w / 2).clamp(reach.left, reach.right - w);
    let tip = rect(left, reach.top, left + w, reach.bottom);
    ui.p.round(tip, c.control, c.border);
    ui.text(
        label,
        rect(tip.left + 8, tip.top, tip.right - 6, tip.bottom),
        12,
        400,
        c.text,
    );
}

/// What `page` is called for the device of `p`: the Accessory page by
/// what it holds, Power & device without a battery or a power setting
/// just Device; else the page's own name.
fn page_title(p: Option<&Pane>, page: Page) -> &'static str {
    let text = t();
    let info = p.and_then(Pane::info);
    match (page, info) {
        (Page::Accessory, Some(i)) => {
            pages::accessory_name(i).map_or(text.pages[page.index()], |n| text.accessory_pages[n])
        }
        (Page::Power, Some(i))
            if pages::only_identity(i) && !p.is_some_and(|p| p.dev.has_battery()) =>
        {
            text.device_page
        }
        _ => text.pages[page.index()],
    }
}

fn header_status_text(s: &State, status: Status) -> String {
    if status == Status::Read {
        sections::info::clock(s)
            .map(|at| i18n::read_at(&at))
            .unwrap_or_else(|| status_text(s, status).to_string())
    } else {
        status_text(s, status).to_string()
    }
}

fn draw_header(ui: &mut Ui, s: &State) {
    let c = colors(s.theme);
    let page = s.page();
    // Whose page it is, over its name: the sidebar's card may be
    // scrolled away or cut off. The app's settings are no device's.
    let device = s.pane().filter(|_| page != Page::App);
    if let Some(p) = device {
        ui.text(
            &p.dev.name(),
            rect(L, 8, right() - 124, 24),
            12,
            400,
            c.muted,
        );
    }
    let title_top = if device.is_some() { 22 } else { 18 };
    ui.text(
        page_title(s.pane(), page),
        rect(L, title_top, L + 300, title_top + 36),
        22,
        600,
        c.text,
    );

    if let Some(error) = s.error() {
        ui.text(error, rect(L, 56, right(), 76), 12, 400, c.bad);
    }
    // The app's settings are not the device's: nothing of them is read
    // from it, saved to it or undone.
    if page == Page::App {
        return;
    }
    let y = 20;
    let p = s.pane();
    let loading = p.is_some_and(|p| p.loading || p.keys_loading || p.analog_loading);
    let can_undo = p.is_some_and(|p| p.history.can_undo());
    let can_redo = p.is_some_and(|p| p.history.can_redo());
    let can_refresh = p.is_some_and(|p| p.jobs.is_some()) && !loading;
    ui.icon_button(
        GLYPH_REFRESH,
        rect(right() - 32, y, right(), y + 32),
        Hit::Refresh,
        can_refresh,
    );
    ui.icon_button(
        GLYPH_REDO,
        rect(right() - 72, y, right() - 40, y + 32),
        Hit::Redo,
        can_redo,
    );
    ui.icon_button(
        GLYPH_UNDO,
        rect(right() - 108, y, right() - 76, y + 32),
        Hit::Undo,
        can_undo,
    );

    let status = status(s);
    let label = header_status_text(s, status);
    let dot = match status {
        Status::Reading | Status::Read | Status::Outside => c.muted,
        Status::Saving => c.accent,
        Status::NotSaved | Status::NotConnected => c.bad,
        Status::Saved => c.good,
    };
    // Plain text behind its dot: it says something, it is not a button.
    let end = right() - 124;
    let x = end - ui.p.text_width(&label, 12, 400) - 3;
    if status != Status::Read {
        ui.p.ellipse(rect(x - 13, y + 13, x - 6, y + 20), Some(dot), None);
    }
    ui.text(
        &label,
        rect(x, y + 2, end, y + 30),
        12,
        400,
        if status == Status::Saved {
            c.text
        } else {
            c.muted
        },
    );

    // The icon buttons have no labels: the one under the pointer says
    // what it does. Only a button that can be clicked (the page's own
    // "Try again" is a refresh too).
    for (hit, enabled, x) in [
        (Hit::Undo, can_undo, right() - 92),
        (Hit::Redo, can_redo, right() - 56),
        (Hit::Refresh, can_refresh, right() - 16),
    ] {
        if enabled {
            draw_tip(ui, hit, x);
        }
    }
}

/// Parses a number field without touching device jobs or undo history on error.
#[cfg(any(windows, test))]
fn typed_number(s: &mut State, text: &str) -> Option<i32> {
    match text.trim().trim_end_matches(['°', '%']).trim().parse() {
        Ok(n) => Some(n),
        Err(_) => {
            if !text.trim().is_empty() {
                *s.error_mut() = Some(i18n::not_a_number(text.trim()));
            }
            None
        }
    }
}
