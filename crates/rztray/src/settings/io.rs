//! What the window's workers send to a device: one load of its settings,
//! the keys in chunks, and the writes. Everything goes through a
//! [`Session`] and rzproto's capability modules, so the write-after-read
//! rule applies (docs/protocol.md, section 5): on untested devices a write needs a
//! successful read of its setting first, which the window's load provides.

mod accessory;

use std::sync::atomic::{AtomicBool, Ordering};

use rzproto::cap::audio::{self, Setting};
use rzproto::cap::laptop::ChargeLimit;
use rzproto::cap::thermal::FanControl;
use rzproto::cap::{analog, buttons, dongle, dpi, gamemode, identity, keys, polling, power};
use rzproto::cap::{laptop, profiles, scroll, sensor, thermal};
use rzproto::catalog::{
    AnalogMask, BrightnessKind, Cap, Category, KeysRead, LaptopMask, ScrollMask,
};
use rzproto::{Button, CapKind, DeviceMode, Error, Link, Session, Status};

use super::pages;
#[cfg(windows)]
use crate::devices::{self, DevKey};
#[cfg(windows)]
use crate::model::analog::PerKey;
use crate::model::analog::{from_mm, key_id, to_mm, AnalogEdit, AnalogView, Rapid};
use crate::model::audio::{AudioEdit, AudioView};
#[cfg(windows)]
use crate::model::buttons::LAYERS;
use crate::model::controller::{ControllerEdit, ControllerView};
use crate::model::keys::key_at;
#[cfg(windows)]
use crate::model::keys::{unread_map, KeyMap};
use crate::model::laptop::LaptopEdit;
use crate::model::lighting;
use crate::model::power::PowerEdit;
use crate::model::power_extras::{ExtrasEdit, ExtrasView};
use crate::model::scroll::{ScrollEdit, ScrollView};
use crate::model::sensor::SensorEdit;
use crate::model::thermal::ThermalEdit;
use crate::model::{Change, DeviceView};

/// Keys read per hold of the device, about half a second over a dongle:
/// writes, the flyout and rzctl get their turn in between.
const KEYS_PER_HOLD: usize = 16;

/// Whether an error means the device did not answer at all (gone, asleep,
/// busy, or another program talking to it), rather than refusing one
/// setting.
fn unanswered(e: &Error) -> bool {
    matches!(
        e,
        Error::Io(_)
            | Error::NotFound
            | Error::KeyboardNotFound
            | Error::Crc
            | Error::Mismatch { .. }
            | Error::TidMismatch { .. }
            | Error::Status {
                status: Status::Timeout | Status::Busy,
                ..
            }
    )
}

/// One setting's read: its value, or `None` when the device refused this
/// setting (its control is then hidden). A device that does not answer
/// fails the whole read.
fn opt<T>(r: rzproto::Result<T>) -> rzproto::Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if unanswered(&e) => Err(e),
        Err(_) => Ok(None),
    }
}

/// Reads the settings the window shows for the session's device, all but
/// the keys (those come in chunks, [`read_keys`]).
#[cfg_attr(windows, allow(dead_code))]
pub fn load(s: &mut Session) -> rzproto::Result<DeviceView> {
    load_until(s, &AtomicBool::new(false))
}

/// What a load stopped part way returns: nothing would show it.
fn stopped_error() -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::Interrupted,
        "the settings window closed",
    ))
}

/// Whether a load was called off (the window closed, the device left),
/// asked after each of its requests: the ones still to come are not sent,
/// and the load ends with an error nothing shows.
#[derive(Clone, Copy)]
pub(super) struct Stop<'a>(&'a dyn Fn() -> bool);

impl Stop<'_> {
    fn check(self) -> rzproto::Result<()> {
        match (self.0)() {
            true => Err(stopped_error()),
            false => Ok(()),
        }
    }

    /// [`opt`] of a request just sent, then whether to go on.
    fn opt<T>(self, r: rzproto::Result<T>) -> rzproto::Result<Option<T>> {
        let v = opt(r)?;
        self.check()?;
        Ok(v)
    }

    /// A request whose failure is no reason to fail the load, then
    /// whether to go on.
    fn ok<T>(self, r: rzproto::Result<T>) -> rzproto::Result<Option<T>> {
        self.check()?;
        Ok(r.ok())
    }
}

/// [`load`], stopping between the device's requests once `stop` is set
/// (the window closed or the device left): the reads still to come are
/// not sent. A stopped load is an error.
pub fn load_until(s: &mut Session, stop: &AtomicBool) -> rzproto::Result<DeviceView> {
    let stopped = || stop.load(Ordering::Relaxed);
    let stop = Stop(&stopped);
    stop.check()?;
    load_parts(stop, s)
}

fn load_parts(stop: Stop, s: &mut Session) -> rzproto::Result<DeviceView> {
    let info = s.info();
    let mut v = DeviceView::new(info);
    let kinds = pages::kinds(info);
    let want = |k| kinds.contains(&k);

    v.identity.firmware = stop.opt(identity::firmware(s))?;
    // The dongle answers for itself; asked of mice, as before (the
    // keyboard was never asked). Not an answer is not a reason to fail.
    if s.link() == Link::Dongle && info.category == Category::Mouse {
        v.identity.dongle_firmware = stop.ok(identity::dongle_firmware(s))?;
    }
    v.identity.serial = stop.opt(identity::serial(s))?;
    if want(CapKind::Keys) || matches!(info.category, Category::Keyboard | Category::Keypad) {
        if let Some(e) = stop.opt(identity::edition(s))? {
            v.identity.set_edition(e);
        }
    }

    if want(CapKind::Dpi) {
        v.dpi.stages = stop.opt(dpi::stages(s))?;
    }
    if want(CapKind::Polling) {
        v.polling.hz = stop.opt(polling::rate(s))?;
    }
    if want(CapKind::Tracking) {
        v.sensor.tracking = stop.opt(sensor::tracking(s))?;
    }
    if want(CapKind::Rotation) {
        v.sensor.rotation = stop.opt(sensor::rotation(s))?;
    }
    if want(CapKind::DynamicSensitivity) {
        v.sensor.dynamic = stop.opt(sensor::dynamic_sensitivity(s))?;
    }
    if want(CapKind::Buttons) {
        let ids: Vec<Button> = v.buttons.buttons().collect();
        for &layer in v.buttons.layers() {
            for &b in &ids {
                let a = stop.opt(buttons::button(s, b, layer))?;
                v.buttons.set_read(layer, b, a);
            }
        }
    }
    if want(CapKind::Lighting) {
        let lit = v.lighting.brightness != BrightnessKind::None;
        let regions: Vec<u8> = v.lighting.regions.iter().map(|r| r.region.id).collect();
        for id in regions {
            let b = if lit {
                stop.opt(lighting::brightness(s, id))?
            } else {
                None
            };
            let e = stop.opt(lighting::effect(s, id))?;
            v.lighting.set_loaded(id, b, e);
        }
    }
    if want(CapKind::GameMode) {
        v.game_mode = stop.opt(gamemode::game_mode(s))?;
    }
    if want(CapKind::GameMode) && pages::has_selection(info) {
        // What game mode locks, in the active onboard profile.
        let g = &mut v.game_locks;
        g.slot = stop.opt(gamemode::active_slot(s))?;
        if let Some(slot) = g.slot {
            g.selection = stop.opt(gamemode::selection(s, slot))?;
            // Only some of these keyboards have combos: a missing answer
            // is not a reason to fail.
            g.combos = stop.ok(gamemode::combos(s, slot))?;
        }
    }
    if want(CapKind::Profiles) {
        load_profiles(stop, s, &mut v)?;
    }
    if want(CapKind::Keys) && info.caps.iter().any(|c| c.kind() == CapKind::Profiles) {
        v.keys.profile = match v.profiles.active {
            Some(p) => p,
            None if want(CapKind::Profiles) => 1,
            // The BlackWidow V3 Pro: its profile only picks the keys.
            None => stop.opt(profiles::active(s))?.unwrap_or(1),
        };
    }
    if want(CapKind::Sleep) {
        v.power.sleep = stop.opt(power::sleep(s))?;
    }
    if want(CapKind::Dim) {
        v.power.dim = stop.opt(power::dim(s))?;
    }
    if want(CapKind::LowBattery) {
        v.power.low_battery = stop.opt(power::low_battery(s))?;
    }
    if want(CapKind::DongleLeds) {
        v.dongle_leds = stop.opt(dongle::leds(s))?;
    }
    if want(CapKind::DeviceMode) {
        v.mode = stop.opt(identity::device_mode(s))?;
    }
    if want(CapKind::Thermal) {
        load_thermal(stop, s, &mut v)?;
    }
    if want(CapKind::ChargeLimit) {
        v.laptop.charge = stop.opt(laptop::charge_limit(s))?;
    }
    if want(CapKind::PowerBits) {
        v.laptop.power = stop.opt(laptop::power_bits(s))?;
    }
    if want(CapKind::LaptopMisc) {
        load_laptop_misc(stop, s, &mut v)?;
    }
    if want(CapKind::Scroll) {
        load_scroll(stop, s, &mut v.scroll)?;
    }
    load_extras(stop, s, &kinds, &mut v.extras)?;
    if want(CapKind::Analog) {
        // The profile the keys are read from, else the one in use.
        v.analog.profile = if want(CapKind::Keys) {
            v.keys.profile
        } else {
            v.profiles.active.unwrap_or(1)
        };
        load_analog(stop, s, &mut v.analog)?;
    }
    accessory::load(stop, s, &kinds, &mut v.accessory)?;
    if want(CapKind::Controller) {
        load_controller(stop, s, &mut v.controller)?;
    }
    if want(CapKind::Audio) {
        load_audio(stop, s, &mut v.audio)?;
    }
    Ok(v)
}

/// The analog settings of the whole board; each key's come with the page
/// ([`read_analog`]). What every key was last set to at once is read
/// with rzproto's `ALL_KEYS`, which not every firmware may answer: any
/// failure there only hides the control.
fn load_analog(stop: Stop, s: &mut Session, a: &mut AnalogView) -> rzproto::Result<()> {
    let p = a.profile;
    if a.has(AnalogMask::ACTUATION) && a.sets_all() {
        a.actuation = stop
            .ok(analog::actuation(s, p, analog::ALL_KEYS))?
            .map(|x| from_mm(x.press));
    }
    if a.has(AnalogMask::RAPID_TRIGGER) {
        a.rapid = stop
            .ok(analog::rapid_trigger(s, p, analog::ALL_KEYS))?
            .map(Rapid::of);
    }
    if a.has(AnalogMask::CONTINUOUS_RAPID_TRIGGER) {
        a.continuous = stop.opt(analog::continuous_rapid_trigger(s, p))?;
    }
    if a.has(AnalogMask::SNAP_TAP) {
        a.snap_tap = stop.opt(analog::snap_tap(s, p))?;
    }
    if a.has(AnalogMask::DEAD_ZONE) {
        a.dead_zone = stop.opt(analog::dead_zone(s, p))?;
    }
    if a.has(AnalogMask::DUAL_KEY_PRIORITY) {
        a.dual_key = stop.opt(analog::dual_key(s, p))?;
    }
    Ok(())
}

/// Writes an analog change: every key first, then the keys listed, each
/// read back by rzproto.
fn write_analog(s: &mut Session, e: &AnalogEdit) -> rzproto::Result<()> {
    match e {
        AnalogEdit::Actuation { profile, all, keys } => {
            if let Some(a) = all {
                analog::set_actuation(s, *profile, analog::ALL_KEYS, to_mm(*a), None)?;
            }
            for &(i, a) in keys {
                analog::set_actuation(s, *profile, key_id(i), to_mm(a), None)?;
            }
            Ok(())
        }
        AnalogEdit::Rapid { profile, all, keys } => {
            if let Some(r) = all {
                analog::set_rapid_trigger(s, *profile, analog::ALL_KEYS, &r.to_rzproto())?;
            }
            for &(i, r) in keys {
                analog::set_rapid_trigger(s, *profile, key_id(i), &r.to_rzproto())?;
            }
            Ok(())
        }
        AnalogEdit::Continuous { profile, on } => {
            analog::set_continuous_rapid_trigger(s, *profile, *on)
        }
        AnalogEdit::SnapTap { profile, v } => analog::set_snap_tap(s, *profile, v),
        AnalogEdit::DeadZone { profile, level } => analog::set_dead_zone(s, *profile, *level),
        AnalogEdit::DualKey { profile, v } => analog::set_dual_key(s, *profile, v),
    }
}

/// The controller settings the entry has. The calibration is not read:
/// the window does not offer it.
fn load_controller(stop: Stop, s: &mut Session, v: &mut ControllerView) -> rzproto::Result<()> {
    use rzproto::cap::controller::{self as c, Side};
    use rzproto::catalog::ControllerMask as M;
    for (i, side) in Side::BOTH.into_iter().enumerate() {
        if v.has(M::SENSITIVITY) {
            v.sensitivity[i] = stop.opt(c::sensitivity(s, side))?;
        }
        if v.has(M::DEADZONE) {
            v.deadzone[i] = stop.opt(c::deadzone(s, side))?;
        }
        if v.has(M::CIRCULARITY) {
            v.circular[i] = stop.opt(c::circular(s, side))?;
        }
        if v.has(M::TRIGGERS) {
            let t = stop.opt(c::trigger(s, side))?;
            v.set_trigger(side, t);
        }
    }
    if v.has(M::DPAD) {
        v.diagonals = stop.opt(c::ignore_diagonals(s))?;
    }
    if v.has(M::SOCD) {
        v.socd = stop.opt(c::socd(s))?;
    }
    if v.has(M::VIBRATION) {
        v.vibration = stop.opt(c::vibration(s))?;
    }
    if v.has(M::MODE_SWITCH) {
        v.safe = stop.opt(c::safe_mode(s))?;
    }
    if v.has(M::USB_MODE) {
        v.usb_mode = stop.opt(c::usb_mode(s))?;
    }
    Ok(())
}

/// Writes a controller change.
fn write_controller(s: &mut Session, e: &ControllerEdit) -> rzproto::Result<()> {
    use rzproto::cap::controller as c;
    match *e {
        ControllerEdit::Sensitivity(side, n) => c::set_sensitivity(s, side, n),
        ControllerEdit::Deadzone(side, value, prevent_double) => {
            c::set_deadzone(s, side, value, prevent_double)
        }
        ControllerEdit::Circular([l, r]) if l == r => c::set_circular(s, l),
        ControllerEdit::Circular(_) => Err(Error::InvalidArgument(
            "the sticks are set circular or standard together".into(),
        )),
        ControllerEdit::Trigger(side, t) => c::set_trigger(s, side, t),
        ControllerEdit::Diagonals(on) => c::set_ignore_diagonals(s, on),
        ControllerEdit::Socd(m) => c::set_socd(s, m),
        ControllerEdit::Vibration(v) => match v.uniform() {
            Some(percent) => c::set_vibration(s, percent),
            None => Err(Error::InvalidArgument(
                "the motors vibrate at different strengths, which rztray cannot set".into(),
            )),
        },
        ControllerEdit::Safe(safe) => c::set_safe_mode(s, safe),
        ControllerEdit::UsbMode(m) => c::set_usb_mode(s, m),
    }
}

/// The onboard profiles: the one in use, then which slots hold one and
/// the names Synapse gave them.
fn load_profiles(stop: Stop, s: &mut Session, v: &mut DeviceView) -> rzproto::Result<()> {
    v.profiles.active = stop.opt(profiles::active(s))?;
    if v.profiles.active.is_none() {
        return Ok(());
    }
    v.profiles.filled = stop.opt(profiles::list(s))?;
    let filled = v.profiles.filled.clone().unwrap_or_default();
    // Slot 1 never has a name. Like rzctl, a failed name read is no
    // reason to fail the rest (some firmware may not keep names).
    for id in filled.into_iter().filter(|&id| id > 1) {
        let name = stop.ok(profiles::name(s, id))?.flatten();
        v.profiles.set_name(id, name);
    }
    Ok(())
}

/// The laptop's fans and performance modes, and the fan speed measured
/// now: read with the page only, never in the background.
fn load_thermal(stop: Stop, s: &mut Session, v: &mut DeviceView) -> rzproto::Result<()> {
    let t = &mut v.thermal;
    let Some(p) = t.params else { return Ok(()) };
    t.perf = stop.opt(thermal::perf(s))?;
    t.targets = stop.opt(thermal::fan_targets(s))?;
    t.speeds = stop.opt(thermal::fan_speeds(s))?;
    if p.custom_levels {
        t.levels = stop.opt(thermal::custom_levels(s))?;
    }
    if p.gpu_mode {
        t.gpu = stop.opt(thermal::gpu_mode(s))?;
    }
    Ok(())
}

/// The laptop features the entry lists. The mute LEDs have no read.
fn load_laptop_misc(stop: Stop, s: &mut Session, v: &mut DeviceView) -> rzproto::Result<()> {
    let l = &mut v.laptop;
    if l.has(LaptopMask::FN_KEY) {
        l.fn_key = stop.opt(laptop::fn_key(s))?;
    }
    if l.has(LaptopMask::TOUCHPAD_LED) {
        l.touchpad_led = stop.opt(laptop::touchpad_led(s))?;
    }
    if l.has(LaptopMask::BOOT_ANIMATION) {
        l.boot_animation = stop.opt(laptop::boot_animation(s))?;
    }
    if l.has(LaptopMask::MINI_LED) {
        l.panel = stop.opt(laptop::panel_mode(s))?;
    }
    Ok(())
}

/// Sets the fans to `mode` and `control`, sending only what differs from
/// what the laptop holds now: a new mode (which runs the fans
/// automatically), then the fixed speed or the return to automatic.
fn write_fans(s: &mut Session, mode: u8, control: FanControl) -> rzproto::Result<()> {
    let now = thermal::perf(s)?;
    let same_mode = now.mode() == Some(mode);
    match control {
        FanControl::Auto if same_mode && now.manual() == Some(false) => Ok(()),
        // Keeps the mode, even one the entry does not list.
        FanControl::Auto if same_mode => thermal::set_fan(s, FanControl::Auto),
        FanControl::Auto => thermal::set_perf(s, mode),
        FanControl::Manual(_) => {
            if !same_mode {
                thermal::set_perf(s, mode)?;
            }
            thermal::set_fan(s, control)
        }
    }
}

fn write_thermal(s: &mut Session, e: &ThermalEdit) -> rzproto::Result<()> {
    match *e {
        ThermalEdit::Fans { mode, control } => write_fans(s, mode, control),
        // rzproto sets every fan together.
        ThermalEdit::Mixed { .. } => Err(Error::Unsupported(
            "fans in different modes or speeds cannot be set back".into(),
        )),
        ThermalEdit::Levels(l) => thermal::set_custom_levels(s, l),
        ThermalEdit::Gpu(g) => thermal::set_gpu_mode(s, g),
    }
}

fn write_laptop(s: &mut Session, e: &LaptopEdit) -> rzproto::Result<()> {
    match *e {
        LaptopEdit::ChargeLimit(mut l) => {
            // The byte carries a percentage even while the limit is off,
            // and rzproto wants it in range: an undo may bring back one
            // the laptop held outside it.
            if !l.enabled {
                let r = laptop::charge_limit_range(s)?;
                if !r.contains(l.percent) {
                    l.percent = ChargeLimit::DEFAULT_PERCENT.clamp(r.min, r.max);
                }
            }
            laptop::set_charge_limit(s, l)
        }
        LaptopEdit::PowerBit(bit, on) => laptop::set_power_bit(s, bit, on),
        LaptopEdit::FnKey(m) => laptop::set_fn_key(s, m),
        LaptopEdit::TouchpadLed(on) => laptop::set_touchpad_led(s, on),
        LaptopEdit::BootAnimation(on) => laptop::set_boot_animation(s, on),
        LaptopEdit::Panel(m) => laptop::set_panel_mode(s, m),
    }
}

/// The scroll settings the entry has. The levels are read only with
/// their switches.
fn load_scroll(stop: Stop, s: &mut Session, v: &mut ScrollView) -> rzproto::Result<()> {
    if !v.modes().is_empty() {
        v.mode = stop.opt(scroll::mode(s))?;
    }
    if !v.button_modes().is_empty() {
        v.enabled = stop.opt(scroll::enabled_modes(s))?;
    }
    if v.features.contains(ScrollMask::ACCELERATION) {
        v.acceleration = stop.opt(scroll::acceleration(s))?;
        if v.acceleration.is_some() {
            v.acceleration_level = stop.opt(scroll::acceleration_level(s))?;
        }
    }
    if v.features.contains(ScrollMask::SMART_REEL) {
        v.smart_reel = stop.opt(scroll::smart_reel(s))?;
        if v.smart_reel.is_some() {
            v.smart_reel_level = stop.opt(scroll::smart_reel_level(s))?;
        }
    }
    Ok(())
}

/// Smart dimming, the indicator light and what the device reports, of
/// those in `kinds`.
fn load_extras(
    stop: Stop,
    s: &mut Session,
    kinds: &[CapKind],
    v: &mut ExtrasView,
) -> rzproto::Result<()> {
    let want = |k| kinds.contains(&k);
    if want(CapKind::SmartDimming) {
        v.smart_dimming = stop.opt(power::smart_dimming(s))?;
    }
    if want(CapKind::IndicatorLed) {
        v.indicator = stop.opt(dongle::indicator(s))?;
    }
    if want(CapKind::LowPowerState) {
        v.low_power = stop.opt(power::low_power_state(s))?;
    }
    if want(CapKind::SidePlate) {
        v.side_plate = stop.opt(power::side_plate(s))?;
    }
    if want(CapKind::WristRest) {
        v.wrist_rest = stop.opt(power::wrist_rest(s))?;
    }
    Ok(())
}

/// The audio settings the entry's family has, each on its own: one the
/// device refuses stays hidden.
fn load_audio(stop: Stop, s: &mut Session, v: &mut AudioView) -> rzproto::Result<()> {
    for what in v.settings.clone() {
        match what {
            Setting::Level(l) => *v.level_mut(l) = stop.opt(audio::level(s, l))?,
            Setting::Switch(w) => *v.switch_mut(w) = stop.opt(audio::switch(s, w))?,
            Setting::EqPreset => v.preset = stop.opt(audio::eq_preset(s))?,
            Setting::EqBands => v.bands = stop.opt(audio::eq_bands(s))?,
            Setting::AutoOff => v.auto_off = stop.opt(audio::auto_off(s))?,
            Setting::Anc => v.anc = stop.opt(audio::anc(s))?,
        }
    }
    Ok(())
}

fn write_audio(s: &mut Session, e: &AudioEdit) -> rzproto::Result<()> {
    match *e {
        AudioEdit::Level(l, n) => audio::set_level(s, l, n),
        AudioEdit::Switch(w, on) => audio::set_switch(s, w, on),
        AudioEdit::EqPreset(id) => audio::set_eq_preset(s, id),
        AudioEdit::EqBands(b) => audio::set_eq_bands(s, &b),
        AudioEdit::AutoOff(a) => audio::set_auto_off(s, a),
        AudioEdit::Anc(a) => audio::set_anc(s, a),
    }
}

/// Writes a queued change, retaining acknowledged button assignments on failure.
#[cfg(any(windows, test))]
pub fn write_pending(
    s: &mut Session,
    w: &mut crate::model::Write,
) -> rzproto::Result<Option<rzproto::Unreadable>> {
    if let (Change::Buttons(edits), Change::Buttons(before)) = (&w.change, &mut w.before) {
        write_buttons(s, edits, before).map(|()| None)
    } else {
        write_checked(s, &w.change)
    }
}

/// Writes one change, and says what of it was not read back (only a
/// Core X's fixed fan speed so far).
pub fn write_checked(
    s: &mut Session,
    change: &Change,
) -> rzproto::Result<Option<rzproto::Unreadable>> {
    match change {
        Change::Accessory(e) => accessory::write_checked(s, e),
        _ => write(s, change).map(|()| None),
    }
}

/// Writes a group in order, recording each acknowledged assignment for recovery.
fn write_buttons(
    s: &mut Session,
    edits: &[crate::model::buttons::ButtonEdit],
    before: &mut [crate::model::buttons::ButtonEdit],
) -> rzproto::Result<()> {
    for (edit, old) in edits.iter().zip(before.iter_mut()) {
        buttons::set_button(s, edit.button, edit.layer, &edit.action)?;
        *old = edit.clone();
    }
    Ok(())
}

/// Writes one change.
pub fn write(s: &mut Session, change: &Change) -> rzproto::Result<()> {
    use crate::model::dongle::DongleEdit;
    use crate::model::dpi::DpiEdit;
    use crate::model::gamemode::GameModeEdit;
    use crate::model::identity::ModeEdit;
    use crate::model::lighting::LightingEdit;
    use crate::model::polling::PollingEdit;
    use crate::model::profiles::ProfileEdit;
    match change {
        Change::Dpi(DpiEdit::Stages(t)) => dpi::set_stages(s, t),
        Change::Polling(PollingEdit(hz)) => polling::set_rate(s, *hz),
        Change::Profile(ProfileEdit(id)) => profiles::set_active(s, *id),
        Change::Sensor(SensorEdit::Tracking(t)) => sensor::set_tracking(s, *t),
        Change::Sensor(SensorEdit::Rotation(r)) => sensor::set_rotation(s, *r),
        Change::Sensor(SensorEdit::Dynamic(d)) => sensor::set_dynamic_sensitivity(s, *d),
        Change::Buttons(es) => write_buttons(s, es, &mut es.clone()),
        Change::Button(e) => buttons::set_button(s, e.button, e.layer, &e.action),
        Change::Power(PowerEdit::Sleep(v)) => power::set_sleep(s, *v),
        Change::Power(PowerEdit::LowBattery(p)) => power::set_low_battery(s, *p),
        Change::Power(PowerEdit::Dim(m)) => power::set_dim(s, *m),
        Change::Lighting(LightingEdit::Brightness { region, percent }) => {
            lighting::set_brightness(s, *region, *percent)
        }
        Change::Lighting(LightingEdit::Effect { region, effect }) => {
            lighting::set_effect(s, *region, effect)
        }
        // Back to an effect that was never known: nothing to restore.
        Change::Lighting(LightingEdit::Unread { .. }) => Ok(()),
        Change::GameMode(GameModeEdit(on)) => gamemode::set_game_mode(s, *on),
        Change::GameLock(e) => gamemode::set_selection(s, e.slot, e.selection),
        Change::Key(e) => {
            let id = key_at(e.index).map_or(0, |k| k.id);
            keys::set_key_action(s, e.profile, id, e.layer, &e.action)
        }
        Change::Analog(e) => write_analog(s, e),
        Change::DongleLeds(DongleEdit(l)) => dongle::set_leds(s, *l),
        Change::Thermal(e) => write_thermal(s, e),
        Change::Laptop(e) => write_laptop(s, e),
        Change::Mode(ModeEdit(DeviceMode::Normal)) => {
            identity::set_device_mode(s, DeviceMode::Normal)
        }
        Change::Scroll(ScrollEdit::Mode(m)) => scroll::set_mode(s, *m),
        Change::Scroll(ScrollEdit::Enabled(e)) => scroll::set_enabled_modes(s, &e.modes()),
        Change::Scroll(ScrollEdit::Acceleration(on)) => scroll::set_acceleration(s, *on),
        Change::Scroll(ScrollEdit::SmartReel(on)) => scroll::set_smart_reel(s, *on),
        Change::Extras(ExtrasEdit::SmartDimming(d)) => power::set_smart_dimming(s, *d),
        Change::Extras(ExtrasEdit::Indicator(m)) => dongle::set_indicator(s, *m),
        Change::Accessory(e) => accessory::write(s, e),
        Change::Controller(e) => write_controller(s, e),
        // A camera's controls go through its video interface.
        Change::Camera(_) => Err(Error::Unsupported(
            "camera controls go through the camera's video interface".into(),
        )),
        Change::Audio(e) => write_audio(s, e),
        // Only Synapse drives a device; rztray never hands one over.
        Change::Mode(_) => Err(Error::InvalidArgument(
            "rztray does not set driver mode".into(),
        )),
    }
}

/// Reads `present` keys (by [`key_at`] index) on the first `layers`
/// layers of onboard profile `profile`, a few at a time (eight a request
/// on boards that read with `02/9e`): between the holds other threads get
/// the device, and `between` gets the keys read so far (to run writes
/// queued meanwhile and patch what they changed). A key the device
/// refuses stays unread. `None` when `stop` was set in between. The device
/// is `b.id`, under link generation `b.gen`: one that left, or whose
/// links changed since, is not read, even if another unit has its `key`.
#[cfg(windows)]
pub fn read_keys(
    (key, b): (DevKey, devices::Bound),
    category: Option<Category>,
    profile: u8,
    present: &[usize],
    layers: u8,
    stop: &AtomicBool,
    mut between: impl FnMut(&mut KeyMap),
) -> Option<Result<KeyMap, String>> {
    let mut map = unread_map();
    for (l, &layer) in LAYERS.iter().take(layers.clamp(1, 2) as usize).enumerate() {
        for chunk in present.chunks(KEYS_PER_HOLD) {
            between(&mut map);
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            devices::let_others_in(key);
            let list = &mut map[l];
            let stopped = || stop.load(Ordering::Relaxed);
            let read = devices::with_device(b, Some(&stopped), category, |s| {
                if batch(s) {
                    return read_batch(s, profile, chunk, layer, list);
                }
                for &i in chunk {
                    if let (Some(k), Some(slot)) = (key_at(i), list.get_mut(i)) {
                        *slot = opt(keys::key_action(s, profile, k.id, layer))?;
                    }
                }
                Ok(())
            });
            if let Err(e) = read {
                // Called off while it waited for the device: nothing shows it.
                return (!stopped()).then_some(Err(e));
            }
        }
    }
    Some(Ok(map))
}

/// Whether the session's device reads its keys eight at a time (`02/9e`).
fn batch(s: &Session) -> bool {
    matches!(
        s.has(CapKind::Keys),
        Some(Cap::Keys {
            read: KeysRead::Batch9e,
            ..
        })
    )
}

/// Reads keys `chunk` (by [`key_at`] index) into `list`, eight to a
/// request.
fn read_batch(
    s: &mut Session,
    profile: u8,
    chunk: &[usize],
    layer: rzproto::Layer,
    list: &mut [Option<rzproto::Action>],
) -> rzproto::Result<()> {
    let keys: Vec<(usize, u8)> = chunk
        .iter()
        .filter_map(|&i| Some((i, key_at(i)?.id)))
        .collect();
    let ids: Vec<u8> = keys.iter().map(|k| k.1).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let Some(got) = opt(keys::key_actions(s, profile, &ids, layer))? else {
        return Ok(());
    };
    for (&(i, _), r) in keys.iter().zip(got) {
        if let Some(slot) = list.get_mut(i) {
            *slot = opt(r)?;
        }
    }
    Ok(())
}

/// How many keys' actuation and rapid trigger are read per hold of the
/// device: as many as for the key read on the first analog generation
/// (one request a key), two actuation requests' worth on the others (15
/// keys a request, 13 for rapid trigger).
pub fn analog_per_hold(a: &AnalogView) -> usize {
    if a.sets_all() {
        2 * analog::ACTUATION_BATCH
    } else {
        KEYS_PER_HOLD
    }
}

/// Reads the actuation and rapid trigger of `present` keys (by [`key_at`]
/// index) in onboard profile `profile`, `per_hold` at a time, as
/// [`read_keys`] does. `None` when `stop` was set in between.
#[cfg(windows)]
pub fn read_analog(
    (key, b): (DevKey, devices::Bound),
    category: Option<Category>,
    profile: u8,
    present: &[usize],
    per_hold: usize,
    stop: &AtomicBool,
    mut between: impl FnMut(&mut PerKey),
) -> Option<Result<PerKey, String>> {
    let mut map = PerKey::unread();
    for chunk in present.chunks(per_hold.max(1)) {
        between(&mut map);
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        devices::let_others_in(key);
        let keys: Vec<(usize, u8)> = chunk
            .iter()
            .filter_map(|&i| Some((i, key_at(i)?.id)))
            .collect();
        let ids: Vec<u8> = keys.iter().map(|k| k.1).collect();
        let m = &mut map;
        let stopped = || stop.load(Ordering::Relaxed);
        let read = devices::with_device(b, Some(&stopped), category, |s| {
            let f = analog::features(s)?;
            if f.contains(AnalogMask::ACTUATION) {
                if let Some(got) = opt(analog::actuations(s, profile, &ids))? {
                    for (&(i, _), r) in keys.iter().zip(got) {
                        m.actuation[i] = opt(r)?.map(|a| from_mm(a.press));
                    }
                }
            }
            if f.contains(AnalogMask::RAPID_TRIGGER) {
                if let Some(got) = opt(analog::rapid_triggers(s, profile, &ids))? {
                    for (&(i, _), r) in keys.iter().zip(got) {
                        m.rapid[i] = opt(r)?.map(Rapid::of);
                    }
                }
            }
            Ok(())
        });
        if let Err(e) = read {
            return (!stopped()).then_some(Err(e));
        }
    }
    Some(Ok(map))
}
