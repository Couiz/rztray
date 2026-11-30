//! The tray icon: a battery level in the icon (the mouse's by default, see
//! [`IconShows`]), a line per device in the tooltip, the flyout on left
//! click, a small menu on right click. Owns the hidden window every other
//! part posts to, and asks Windows for HID device changes.

use rzsys::ui::icons::Icon as HICON;
use rzsys::ui::window::Hwnd as HWND;
use rzsys::ui::{icons as sysicons, shell as sysshell, window as win};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::FW_BOLD;

use windows_sys::Win32::UI::Shell::{NIM_ADD, NIM_DELETE, NIM_MODIFY};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, SM_CXSMICON, WM_APP, WM_COMMAND, WM_DESTROY,
    WM_DEVICECHANGE, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
};

use crate::devices::{self, Arrival, DevId, IconShows, TIP_MAX};
use crate::ending::{self, Ending};
use crate::gfx::{self, Color, Rect};
use crate::platform::{self, Window};
use crate::ui::{self, wide};
use crate::{flyout, history, settings, trayicon, update};

const WM_TRAY: u32 = ending::WM_TRAY;
/// A device was read again; `wparam` is its [`DevId`].
const WM_REFRESHED: u32 = WM_APP + 2;
/// Another thread asks for `refresh`.
const WM_REFRESH: u32 = WM_APP + 3;
/// The list of devices changed.
const WM_DEVICES: u32 = WM_APP + 4;
/// "Remove rztray from this PC" was confirmed ([`remove_app`]).
const WM_REMOVE: u32 = WM_APP + 5;
/// The 60-second battery read.
const TIMER_ID: usize = 1;
const REFRESH_EVERY: Duration = Duration::from_secs(60);
/// A device that can be one of ours came or went: enumerate once this
/// much later, so a device arriving as several collections is looked at
/// once.
const DEVICE_TIMER_ID: usize = 2;
const DEVICE_SETTLE: Duration = Duration::from_millis(500);
/// Back from sleep: enumerate and read everything once, this much later,
/// when the devices have come back.
const RESUME_TIMER_ID: usize = 3;
const RESUME_SETTLE: Duration = Duration::from_secs(2);
// The exit timer (4) and its waits are the module `ending`'s.
/// Once, a little after startup: the first update check
/// ([`update::STARTUP_DELAY`]).
const UPDATE_TIMER_ID: usize = 5;
/// The update check's answer arrived.
const WM_UPDATE_CHECKED: u32 = ending::WM_UPDATE_CHECKED;
/// An install's outcome arrived.
#[cfg(not(feature = "demo"))]
const WM_UPDATE_INSTALLED: u32 = ending::WM_UPDATE_INSTALLED;

/// The HID device interface class (`HidD_GetHidGuid`).
const GUID_DEVINTERFACE_HID: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);
/// The interface class webcams register in (`KSCATEGORY_VIDEO_CAMERA`).
const KSCATEGORY_VIDEO_CAMERA: GUID = GUID::from_u128(rzproto::io::ks::KSCATEGORY_VIDEO_CAMERA.0);

const ID_SETTINGS: usize = 1;
const ID_REFRESH: usize = 2;
const ID_AUTOSTART: usize = 3;
const ID_EXIT: usize = 4;
const ID_UPDATE: usize = 5;
/// The first device row of the menu; the next ones follow.
const ID_DEVICE: usize = 100;

/// Set by [`remove_app`] once the user confirmed: `WM_REMOVE` from
/// anywhere else does nothing.
static REMOVAL_CONFIRMED: AtomicBool = AtomicBool::new(false);

/// The hidden window, for the workers' messages.
static HWND_FOR_WORKERS: win::PostOffice = win::PostOffice::new();

/// The version installed, once an install swapped the exes while the UI
/// waited for it ([`restart_on_exit`]): [`run`] starts the new
/// `rztray.exe` after its message loop. Set on the tray's thread only.
#[cfg(not(feature = "demo"))]
static RESTART: std::sync::Mutex<Option<update::Version>> = std::sync::Mutex::new(None);

fn post(msg: u32, wparam: WPARAM) {
    if let Some(target) = HWND_FOR_WORKERS.get() {
        win::post(target, msg, wparam, 0);
    }
}

/// A device was read again: redraw what shows it.
pub fn post_refreshed(id: DevId) {
    post(WM_REFRESHED, id as WPARAM);
}

/// The list of devices changed.
pub fn post_devices() {
    post(WM_DEVICES, 0);
}

/// The update check's worker is done ([`update::checked`] takes its
/// answer). Dropped once the window is gone or the ending began; a post
/// that fails is not retried: the check expires (`update::Flight`).
pub fn post_update_checked() {
    post(WM_UPDATE_CHECKED, 0);
}

/// An install's worker is done (`update::installing::installed` takes
/// its outcome). Dropped once the window is gone or the ending began
/// ([`ending::admits`] says why that is enough).
#[cfg(not(feature = "demo"))]
pub fn post_update_installed() {
    post(WM_UPDATE_INSTALLED, 0);
}

/// An install swapped the exes: once the tray is gone, start the new one.
#[cfg(not(feature = "demo"))]
pub fn restart_on_exit(v: &update::Version) {
    *RESTART.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.clone());
}

/// Exits as Exit in the menu does.
#[cfg(not(feature = "demo"))]
pub fn exit() {
    if let Some(hwnd) = with_app(|app| app.hwnd) {
        ending::handle(Ending::Exit, &mut Tray(hwnd));
    }
}

struct App {
    hwnd: HWND,
    icon: HICON,
    taskbar_created: u32,
    /// HID devices, then cameras.
    notify: [Option<sysshell::Notification>; 2],
    icon_shows: IconShows,
    /// The taskbar's mode, as last read: when the icon is drawn (at
    /// startup, then whenever it changed) and when a `WM_SETTINGCHANGE`
    /// names the theme. Not with every device read.
    icon_dark: bool,
    /// What the shell was last given, when that is known. See
    /// [`update_icon`].
    told: trayicon::Told,
    /// When Exit began (`GetTickCount`); `None` while running.
    exiting: Option<u32>,
    /// Exit removes rztray's settings and data before the window goes.
    removing: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.borrow_mut().as_mut().map(f))
}

/// Takes this session's instance mutex, held until the process ends (or
/// [`restart`] lets go of it); `None` when another instance holds it. Two
/// launches at once both pass a window check (neither window exists
/// yet); only one gets the mutex. Null when none could be made: the
/// window check stands alone then.
fn first_instance() -> Option<sysshell::InstanceMutex> {
    let name = wide(&format!("Local\\{}", ui::tray_class()));
    sysshell::InstanceMutex::first(&name)
}

/// Another instance runs: opens its settings window, as starting rztray
/// again always did. Its window may not be there yet when both started
/// at once: waits for it a little.
fn activate_running() {
    let class = wide(ui::tray_class());
    for _ in 0..50 {
        if let Some(running) = win::find(&class) {
            running.activate(ID_SETTINGS as u16);
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn run() {
    {
        let class = wide(ui::tray_class());
        let instance = if win::find(&class).is_none() {
            first_instance()
        } else {
            None
        };
        let Some(mutex) = instance else {
            activate_running();
            return;
        };
        // The only rztray now: what an update left beside it can go.
        #[cfg(not(feature = "demo"))]
        update::installing::clean_leftovers();
        // "Start with Windows" follows rztray when its folder was moved.
        platform::refresh_autostart();
        ui::apply_language(ui::language_choice());
        let instance = win::module();
        win::register::<TrayProc>(&class, instance, 0, None);
        let title = wide(ui::app_name());
        // A hidden top-level window: message-only windows cannot own a popup
        // menu, and only top-level windows get device change broadcasts.
        let hwnd = win::create(0, &class, &title, 0, 0, 0, 0, 0, HWND::NONE, instance);
        let taskbar_created = win::register_message(&wide("TaskbarCreated"));
        HWND_FOR_WORKERS.set(hwnd.post_target());

        // HID devices and cameras coming and going; a message, not a
        // thread.
        let notify = [GUID_DEVINTERFACE_HID, KSCATEGORY_VIDEO_CAMERA]
            .map(|class| Some(sysshell::Notification::register(hwnd, class)));

        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                hwnd,
                icon: HICON::NONE,
                taskbar_created,
                notify,
                icon_shows: ui::icon_choice(),
                icon_dark: true,
                told: trayicon::Told::default(),
                exiting: None,
                removing: false,
            })
        });
        update_icon(NIM_ADD);
        refresh();
        win::timer(hwnd, TIMER_ID, REFRESH_EVERY.as_millis() as u32);
        // One shot, killed when it fires: not a periodic check. Only with
        // checks on and never in the demo; turned on later, the next
        // opening of the settings window checks.
        if !cfg!(feature = "demo") && update::is_on() {
            win::timer(
                hwnd,
                UPDATE_TIMER_ID,
                update::STARTUP_DELAY.as_millis() as u32,
            );
        }

        win::message_loop();
        #[cfg(not(feature = "demo"))]
        match RESTART.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(v) => restart(&v, mutex),
            // Kept until process exit, as before; a restart releases it first.
            None => std::mem::forget(mutex),
        }
        #[cfg(feature = "demo")]
        std::mem::forget(mutex);
    }
}

/// After an install, the tray window gone: says so, lets go of the
/// instance mutex and starts the new `rztray.exe`, the last thing before
/// the process ends, so the new one finds no rztray running. If it
/// cannot start, says so too and leaves a line in the crash log.
#[cfg(not(feature = "demo"))]
fn restart(v: &update::Version, mutex: sysshell::InstanceMutex) {
    use crate::i18n;
    let dir = update::installing::exe_folder().map(std::path::PathBuf::as_path);
    let version = v.to_string();
    platform::notice(Window::NONE, &i18n::install_restart(&version), false);
    drop(mutex);
    let started = dir.map_or_else(
        || Err(std::io::Error::other("the folder is unknown")),
        update::installer::relaunch,
    );
    if let Err(e) = started {
        let folder = dir.map_or_else(String::new, |d| d.display().to_string());
        crate::crashlog::note(&format!(
            "rztray {version} was installed but could not be started from {folder}: {e}"
        ));
        let text = i18n::install_restart_failed(&version, &folder, &e.to_string());
        platform::warn(Window::NONE, &text);
    }
}

/// Looks for devices again, then reads each, each on a worker of its own,
/// posting `WM_REFRESHED` as each is done.
pub fn refresh() {
    devices::refresh();
}

/// A way for another thread to ask for [`refresh`], which starts from the
/// UI thread. Call this on the UI thread and hand the result over.
pub fn refresh_request() -> impl Fn() + Send + 'static {
    let target = with_app(|app| app.hwnd.post_target()).flatten();
    move || {
        if let Some(target) = target {
            win::post(target, WM_REFRESH, 0, 0);
        }
    }
}

/// The user picked another language: redraw the tooltip and the flyout.
/// The menu is built each time it opens. An error already shown
/// (`Snapshot.problem`, made in the old language) stays until the next read.
pub fn language_changed() {
    update_icon(NIM_MODIFY);
    flyout::redraw();
}

/// The user picked whose battery the icon shows.
pub fn icon_choice_changed(choice: IconShows) {
    with_app(|app| app.icon_shows = choice);
    update_icon(NIM_MODIFY);
}

/// The user confirmed "Remove rztray from this PC": rztray exits as on
/// Exit and removes what it left on the way ([`Ending::Remove`]). Posted,
/// so the settings window that asked is not closed under its own click.
#[cfg(not(feature = "demo"))]
pub fn remove_app() {
    REMOVAL_CONFIRMED.store(true, Ordering::SeqCst);
    post(WM_REMOVE, 0);
}

/// Opens the settings window, or brings it forward.
pub fn open_settings() {
    settings::open();
}

/// Whether a fullscreen game or presentation runs. The 60-second battery
/// read is skipped then, so the tray costs nothing while you play.
pub fn fullscreen_app() -> bool {
    sysshell::fullscreen()
}

/// Where the tray icon is on screen, if the shell says.
pub fn icon_rect() -> Option<Rect> {
    sysshell::icon_rect(with_app(|app| app.hwnd)?).map(Into::into)
}

/// Text on a coloured square, as an icon of `size` pixels; null when GDI
/// could not make it.
pub fn badge(text: &str, bg: Color, fg: Color, size: i32) -> HICON {
    sysicons::badge(text, bg.0, fg.0, size, |height, px| {
        gfx::make_font(height, px, FW_BOLD as i32, false)
    })
}

/// An icon of `size` pixels from straight alpha-red-green-blue pixels,
/// top row first; null when GDI could not make it.
fn icon_of(pixels: &[u32], size: i32) -> HICON {
    sysicons::from_pixels(pixels, size)
}

/// The tray icon's size in pixels.
fn icon_size() -> i32 {
    { win::metrics(SM_CXSMICON) }.max(16)
}

/// The charge in digits over a bar per device, for a dark or light taskbar.
fn battery_icon(levels: &devices::IconLevels, dark: bool, size: i32) -> HICON {
    icon_of(
        &trayicon::draw(size, levels.shown, &levels.bars, dark),
        size,
    )
}

/// Redraws the icon and tooltip from the devices' snapshots, when they
/// are not what the shell has ([`trayicon::redraws`]): this runs after
/// every device read, and most change nothing of the icon. Then no icon
/// is made, the theme is not read and the shell is not asked.
fn update_icon(action: u32) {
    let views = devices::views();
    let lines = devices::status_lines(&views);
    #[cfg(feature = "demo")]
    let lines = crate::demo::tooltip(lines);
    let tip = devices::tooltip(&lines, TIP_MAX);
    let size = icon_size();
    let stale = with_app(|app| {
        let next = trayicon::Shown {
            levels: devices::icon_levels(&views, app.icon_shows),
            dark: app.icon_dark,
            size,
            tip,
        };
        // Unknown until the shell took it: an update that crosses this
        // one (below) then draws too.
        let update = app.told.begin(&next, action == NIM_ADD)?;
        Some((app.hwnd, update, next))
    });
    let Some(Some((hwnd, update, mut next))) = stale else {
        return;
    };
    // The taskbar's mode: the digits are white on a dark one. Read now
    // that the icon is drawn anyway, should a change of it have gone by
    // without a `WM_SETTINGCHANGE` that names it.
    next.dark = platform::theme().dark;
    let new = battery_icon(&next.levels, next.dark, size);
    let old = with_app(|app| {
        app.icon_dark = next.dark;
        app.icon
    });
    // Not drawn (GDI out of resources): the previous icon stays.
    let icon = if new.is_null() {
        old.unwrap_or(HICON::NONE)
    } else {
        new
    };
    {
        // Not inside `with_app`: the shell is asked across processes, and
        // while that waits a message sent to the tray window runs `wndproc`,
        // which takes the app itself.
        let taken = hwnd
            .post_target()
            .is_some_and(|target| sysshell::notify_icon(target, action, icon, &next.tip, WM_TRAY));
        // The shell has it now, unless it was not drawn or not taken, or
        // an update that ran meanwhile gave the shell its own, or tried
        // to: which of the two it shows is not known, so one more follows
        // them and draws again.
        let crossed = with_app(|app| app.told.end(update, next, taken && !new.is_null()));
        if crossed == Some(true) {
            // No device has the id 0: only the icon is looked at again.
            post(WM_REFRESHED, 0);
        }
        if !new.is_null() {
            // Whatever is there now: an update that ran meanwhile put its own.
            let replaced = with_app(|app| std::mem::replace(&mut app.icon, new));
            match replaced {
                Some(previous) if !previous.is_null() => {
                    win::destroy_icon(previous);
                }
                Some(_) => {}
                // The app is gone: nobody keeps the icon.
                None => {
                    win::destroy_icon(new);
                }
            }
        }
    }
}

fn remove_icon() {
    // The shell is asked outside with_app, as in update_icon.
    let Some(hwnd) = with_app(|app| app.hwnd) else {
        return;
    };
    if let Some(target) = hwnd.post_target() {
        sysshell::notify_icon(target, NIM_DELETE, HICON::NONE, "", WM_TRAY);
    }
}

fn append(menu: &sysshell::Menu, flags: u32, id: usize, text: &str) {
    menu.append(flags, id, text);
}

fn show_menu(hwnd: HWND) {
    let views = devices::views();
    let text = crate::i18n::t();
    let menu = sysshell::Menu::popup();
    // The devices first: a row each, its name, that opens its settings;
    // without any device, a greyed line saying so. What was read of them
    // is in the tooltip and the flyout.
    let shown = devices::menu_devices(&views);
    if shown.is_empty() {
        append(
            &menu,
            MF_STRING | MF_GRAYED,
            0,
            &devices::tooltip(&[], TIP_MAX),
        );
    }
    for (i, v) in shown.iter().enumerate() {
        // An "&" would underline the next letter.
        let name = v.name().replace('&', "&&");
        append(&menu, MF_STRING, ID_DEVICE + i, &name);
    }
    // The units the rows are for: the menu runs its own loop, and the
    // devices may change under it.
    let rows: Vec<(devices::DevKey, DevId)> = shown.iter().map(|v| (v.key, v.id)).collect();
    append(&menu, MF_SEPARATOR, 0, "");
    if let update::Shown::Available(v) = update::status() {
        append(
            &menu,
            MF_STRING,
            ID_UPDATE,
            &crate::i18n::update_menu(&v.to_string()),
        );
    }
    append(&menu, MF_STRING, ID_SETTINGS, text.menu_settings);
    append(&menu, MF_STRING, ID_REFRESH, text.refresh);
    let auto = if platform::autostart_enabled() {
        MF_CHECKED
    } else {
        0
    };
    append(
        &menu,
        MF_STRING | auto,
        ID_AUTOSTART,
        text.start_with_windows,
    );
    append(&menu, MF_SEPARATOR, 0, "");
    append(&menu, MF_STRING, ID_EXIT, text.exit);

    let pt = win::cursor_pos();
    win::foreground(hwnd);
    let cmd = menu.track(hwnd, pt.x, pt.y);
    win::post_null(hwnd);
    drop(menu);
    // The ending may have begun while the menu was open.
    if ending::admits(WM_COMMAND, &Tray(hwnd)) {
        match cmd.checked_sub(ID_DEVICE).and_then(|i| rows.get(i)) {
            Some(&(key, id)) => settings::open_device(key, id),
            None => command(hwnd, cmd),
        }
    }
}

fn command(hwnd: HWND, cmd: usize) {
    match cmd {
        ID_SETTINGS => open_settings(),
        ID_UPDATE => settings::open_update(),
        ID_REFRESH => refresh(),
        ID_AUTOSTART => {
            if let Err(e) = platform::set_autostart(!platform::autostart_enabled()) {
                platform::warn(Window::from_window(hwnd), &e);
            }
            settings::autostart_changed();
        }
        ID_EXIT => {
            ending::handle(Ending::Exit, &mut Tray(hwnd));
        }
        _ => {}
    }
}

/// Stops taking work, for Exit and the end of the session: the flyout and
/// the settings window close (what is being typed there is kept, the
/// writes already sent still run, their reads stop), then no new writes
/// or reads start. The icon goes. False when it already ran.
fn stop_work(hwnd: HWND) -> bool {
    let now = rzsys::ui::tick_count();
    let first = with_app(|app| app.exiting.replace(app.exiting.unwrap_or(now)).is_none());
    // The battery history takes no read from here on. What it holds in
    // memory only goes to a worker as one more accepted write, so before
    // the gate closes below: the ending waits for it as for the others,
    // and drops it when the wait is over (`Host::seal`). Nothing when a
    // removal stopped it first. No file is touched on this thread.
    history::close();
    flyout::close();
    settings::close_window();
    devices::close();
    // No update swap starts any more; one in progress is waited for.
    #[cfg(not(feature = "demo"))]
    update::installing::stop_commits();
    {
        win::kill_timer(hwnd, TIMER_ID);
        win::kill_timer(hwnd, DEVICE_TIMER_ID);
        win::kill_timer(hwnd, RESUME_TIMER_ID);
        win::kill_timer(hwnd, UPDATE_TIMER_ID);
    }
    remove_icon();
    first == Some(true)
}

/// The tray window as an ending sees it ([`ending::Host`]).
struct Tray(HWND);

impl ending::Host for Tray {
    fn stop_work(&mut self) -> bool {
        stop_work(self.0)
    }
    fn exiting_since(&self) -> Option<u32> {
        with_app(|app| app.exiting).flatten()
    }
    fn now(&self) -> u32 {
        rzsys::ui::tick_count()
    }
    fn writes_pending(&self) -> usize {
        devices::writes_pending()
    }
    fn committing(&self) -> bool {
        #[cfg(not(feature = "demo"))]
        return update::installing::committing();
        #[cfg(feature = "demo")]
        false
    }
    fn seal(&mut self) {
        history::seal();
    }
    fn report_broken(&mut self, boxed: bool) {
        #[cfg(not(feature = "demo"))]
        update::installing::report_broken(boxed);
        #[cfg(feature = "demo")]
        let _ = boxed;
    }
    fn exit_timer(&mut self, on: bool) {
        {
            if on {
                let every = ending::EXIT_POLL.as_millis() as u32;
                win::timer(self.0, ending::EXIT_TIMER_ID, every);
            } else {
                win::kill_timer(self.0, ending::EXIT_TIMER_ID);
            }
        }
    }
    fn begin_removal(&mut self) {
        platform::stop_saving();
        crate::crashlog::stop();
        // Not in the demo, which has no history files.
        #[cfg(not(feature = "demo"))]
        history::stop();
        // Removed rztray does not start again, even after an install
        // whose restart was asked for just before.
        #[cfg(not(feature = "demo"))]
        RESTART.lock().unwrap_or_else(|e| e.into_inner()).take();
        with_app(|app| app.removing = true);
    }
    fn take_confirmation(&mut self) -> bool {
        REMOVAL_CONFIRMED.swap(false, Ordering::SeqCst)
    }
    fn take_removal(&mut self) -> bool {
        with_app(|app| std::mem::take(&mut app.removing)).unwrap_or(false)
    }
    fn remove(&mut self, report: bool) {
        // The demo build cannot get here (it never posts WM_REMOVE) and
        // has no way to the real registry or folder.
        #[cfg(not(feature = "demo"))]
        {
            let done = crate::removal::remove(&mut platform::RemovalSystem::new());
            // The session is ending: no message box.
            if !report {
                return;
            }
            let folder = crate::crashlog::data_dir().map_or_else(
                || r"%LOCALAPPDATA%\rztray".to_string(),
                |d| d.display().to_string(),
            );
            let text = crate::i18n::removal_report(&done, &folder, &platform::exe_dir());
            platform::notice(Window::NONE, &text, done.incomplete());
        }
        #[cfg(feature = "demo")]
        let _ = report;
    }
    fn destroy(&mut self) {
        win::destroy(self.0);
    }
    fn sleep(&mut self, d: Duration) {
        std::thread::sleep(d);
    }
}

fn concerns_us(message: &win::Msg) -> bool {
    match message.device_change() {
        win::DeviceChange::Interface(path) => devices::concerns(Arrival::Interface(&path)),
        win::DeviceChange::Volume => devices::concerns(Arrival::Volume),
        win::DeviceChange::Other => devices::concerns(Arrival::Other),
    }
}

struct TrayProc;
impl win::WindowProc for TrayProc {
    fn handle(hwnd: win::Hwnd, message: &win::Msg) -> LRESULT {
        wndproc(hwnd, message)
    }
}
fn wndproc(hwnd: HWND, message: &win::Msg) -> LRESULT {
    let (msg, wparam, lparam) = (message.id(), message.wparam(), message.lparam());
    let taskbar_created = with_app(|app| app.taskbar_created).unwrap_or(0);
    // Exit's ways: WM_CLOSE (from outside, `tools/build.sh --install`),
    // the exit timer and the end of the session.
    if let Some(e) = ending::ending_of(msg, wparam) {
        return ending::handle(e, &mut Tray(hwnd));
    }
    // Ending: the icon's clicks and the commands (a second rztray's
    // "open settings" too) open nothing.
    if !ending::admits(msg, &Tray(hwnd)) {
        return 0;
    }
    match msg {
        WM_TRAY => {
            match lparam as u32 {
                WM_LBUTTONUP => flyout::toggle(),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_REFRESHED => {
            update_icon(NIM_MODIFY);
            flyout::redraw();
            settings::device_refreshed(wparam as DevId);
            0
        }
        WM_DEVICES => {
            update_icon(NIM_MODIFY);
            flyout::redraw();
            settings::devices_changed();
            0
        }
        WM_REFRESH => {
            refresh();
            0
        }
        // Other programs broadcast this too: the theme is read only when
        // the message names it, and the icon redrawn only when the taskbar
        // went from dark to light or back, or its icons changed size.
        WM_SETTINGCHANGE => {
            let dark = trayicon::names_theme(message.setting_area().as_deref())
                .then(|| platform::theme().dark);
            let size = icon_size();
            let stale = |app: &mut App| {
                if app.exiting.is_some() {
                    return false;
                }
                let dark = dark.is_some_and(|d| std::mem::replace(&mut app.icon_dark, d) != d);
                dark || app.told.shown().is_some_and(|s| s.size != size)
            };
            if with_app(stale) == Some(true) {
                update_icon(NIM_MODIFY);
            }
            0
        }
        WM_REMOVE => {
            // Not if the end of the session took the confirmation first.
            if REMOVAL_CONFIRMED.swap(false, Ordering::SeqCst) {
                ending::handle(Ending::Remove, &mut Tray(hwnd));
            }
            0
        }
        WM_COMMAND => {
            command(hwnd, wparam & 0xffff);
            0
        }
        WM_DEVICECHANGE => {
            // Registered for HID devices and cameras (Windows tells of
            // ports and volumes unasked), of every vendor: only what can
            // be a device of ours counts. Restarting the timer waits
            // until the device has settled.
            if matches!(wparam as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE)
                && concerns_us(message)
            {
                win::timer(hwnd, DEVICE_TIMER_ID, DEVICE_SETTLE.as_millis() as u32);
            }
            1
        }
        WM_TIMER if wparam == DEVICE_TIMER_ID => {
            win::kill_timer(hwnd, DEVICE_TIMER_ID);
            devices::devices_changed();
            0
        }
        // The startup check. Not while a fullscreen game or presentation
        // runs: the next opening of the settings window checks then.
        WM_TIMER if wparam == UPDATE_TIMER_ID => {
            win::kill_timer(hwnd, UPDATE_TIMER_ID);
            if !fullscreen_app() {
                update::check(false);
            }
            0
        }
        WM_UPDATE_CHECKED => {
            update::checked();
            0
        }
        #[cfg(not(feature = "demo"))]
        WM_UPDATE_INSTALLED => {
            update::installing::installed();
            0
        }
        WM_TIMER if wparam == RESUME_TIMER_ID => {
            win::kill_timer(hwnd, RESUME_TIMER_ID);
            devices::resumed();
            0
        }
        // Back from sleep: what the tray shows was read before it. Read
        // once, nothing periodic.
        WM_POWERBROADCAST => {
            // Going to sleep: the battery history's runs end at their last
            // read, and what it holds in memory only goes to a worker
            // (a record or two per device); nothing is written here.
            if wparam as u32 == PBT_APMSUSPEND {
                history::suspend();
            }
            // Back: no run goes on across the sleep, however short.
            if wparam as u32 == PBT_APMRESUMEAUTOMATIC {
                history::resumed();
            }
            if wparam as u32 == PBT_APMRESUMEAUTOMATIC && devices::enumerated() {
                win::timer(hwnd, RESUME_TIMER_ID, RESUME_SETTLE.as_millis() as u32);
            }
            1
        }
        WM_TIMER => {
            if wparam == TIMER_ID {
                // An icon the shell did not take (or that could not be
                // made) is given again: a battery read that changes
                // nothing no longer comes by here to do it.
                let untold = |app: &mut App| app.exiting.is_none() && app.told.shown().is_none();
                if with_app(untold) == Some(true) {
                    update_icon(NIM_MODIFY);
                }
                if !fullscreen_app() {
                    devices::read_batteries();
                }
            }
            0
        }
        WM_DESTROY => {
            win::kill_timer(hwnd, TIMER_ID);
            win::kill_timer(hwnd, DEVICE_TIMER_ID);
            win::kill_timer(hwnd, UPDATE_TIMER_ID);
            let notifications = with_app(|app| std::mem::take(&mut app.notify));
            for notify in notifications.into_iter().flatten() {
                drop(notify);
            }
            HWND_FOR_WORKERS.set(None);
            remove_icon();
            win::quit();
            0
        }
        // Explorer restarted: the icon has to be added again.
        m if m != 0 && m == taskbar_created => {
            if with_app(|app| app.exiting.is_none()) == Some(true) {
                update_icon(NIM_ADD);
            }
            0
        }
        _ => win::def_proc(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a device read that changes nothing of the icon no longer
    /// costs, on this machine: reading the theme and making the icon
    /// (telling the shell comes on top, and is not timed: it needs the
    /// icon in the taskbar). Run the test exe on Windows with `--ignored
    /// --nocapture times_the_icon`.
    #[test]
    #[ignore = "times the theme read and the icon on this machine"]
    fn times_the_icon_work() {
        const RUNS: u32 = 200;
        let time = |name: &str, f: &dyn Fn()| {
            f();
            let start = std::time::Instant::now();
            for _ in 0..RUNS {
                f();
            }
            let us = start.elapsed().as_secs_f64() * 1e6 / f64::from(RUNS);
            println!("{name:<8} {us:8.1} us");
        };
        let battery = Some(rzproto::Battery {
            percent: 87,
            charging: false,
        });
        let levels = devices::IconLevels {
            shown: battery,
            bars: vec![battery],
        };
        time("theme", &|| {
            std::hint::black_box(platform::theme());
        });
        time("icon", &|| {
            let icon = battery_icon(&levels, true, icon_size());
            assert!(!icon.is_null());
            win::destroy_icon(icon);
        });
    }

    /// The icon as Windows draws it on a grey surface: the digits and the
    /// bar are there, and the pixels around them are left alone.
    #[test]
    fn the_icon_is_drawn_with_its_clear_pixels() {
        const SIZE: i32 = 16;
        const GREY: u32 = 0x0020_2020;
        let battery = Some(rzproto::Battery {
            percent: 87,
            charging: false,
        });
        {
            let icon = icon_of(&trayicon::draw(SIZE, battery, &[battery], true), SIZE);
            assert!(!icon.is_null());
            let surface = sysicons::render(icon, SIZE, GREY).expect("icon draws on a DIB");
            let at = |x: i32, y: i32| surface[(y * SIZE + x) as usize] & 0x00ff_ffff;
            // Clear above the digits and between them and the bar.
            assert_eq!(at(0, 0), GREY);
            assert_eq!(at(8, 11), GREY);
            // The 8's top left corner, and the bar under it.
            assert_eq!(at(1, 1), 0x00ff_ffff);
            assert_eq!(at(0, 12), 0x006c_cb5f);
            // The rest of the track is the ink at 28 % over the grey.
            assert_eq!(at(15, 12), 0x005e_5e5e);
            win::destroy_icon(icon);
        }
    }
}
