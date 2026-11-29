//! The reads and writes of the OLED screen, docks, fans, chair haptics,
//! ARGB controllers, the AIO cooler and the capture card, through
//! `rzproto::cap::{oled, dock, fans, haptics, argb, aio, capture}`. What
//! a device only reports (charging state, paired devices, measured
//! speeds, the liquid temperature, the detected strips, the HDMI input)
//! is read with the page, once: nothing polls it.

use rzproto::cap::aio::Part;
use rzproto::cap::{aio, argb, capture, dock, fans, haptics, oled};
use rzproto::catalog::{DockMask, FanKind};
use rzproto::{CapKind, Session, Unreadable};

use super::Stop;
use crate::model::accessory::{AccessoryEdit, AccessoryView};
use crate::model::aio::{AioEdit, AioView};
use crate::model::argb::{ArgbEdit, ArgbView};
use crate::model::capture_card::{CaptureEdit, CaptureView};
use crate::model::dock::DockEdit;
use crate::model::haptics::HapticsEdit;
use crate::model::oled::OledEdit;

/// Reads the settings of those in `kinds` the entry has.
pub fn load(
    stop: Stop,
    s: &mut Session,
    kinds: &[CapKind],
    v: &mut AccessoryView,
) -> rzproto::Result<()> {
    let want = |k| kinds.contains(&k);
    if want(CapKind::Oled) {
        load_oled(stop, s, v)?;
    }
    if want(CapKind::Dock) {
        let d = &mut v.dock;
        let has = |f| d.features.contains(f);
        let (sync, effect, status, paired) = (
            has(DockMask::LED_SYNC),
            has(DockMask::CHARGING_EFFECT),
            has(DockMask::CHARGE_STATUS),
            has(DockMask::PAIRED),
        );
        if sync {
            d.led_sync = stop.opt(dock::led_sync(s))?;
        }
        if effect {
            d.charging_effect = stop.opt(dock::charging_effect(s))?;
        }
        if status {
            d.charge_status = stop.opt(dock::charge_status(s))?;
        }
        if paired {
            d.paired = stop.opt(dock::paired(s))?;
        }
    }
    if want(CapKind::Fans) {
        let f = &mut v.fans;
        for row in f.rows.iter_mut() {
            row.setting = stop.opt(fans::setting(s, row.fan))?;
        }
        if f.rows.iter().any(|r| r.setting.is_some()) {
            if f.kind() != Some(FanKind::CoolingPad) {
                f.speeds = stop.opt(fans::speeds(s))?;
            }
            if f.kind() == Some(FanKind::CoreX) {
                f.range = stop.opt(fans::rpm_range(s))?;
            }
        }
    }
    if want(CapKind::Haptics) {
        v.haptics.value = stop.opt(haptics::haptics(s))?;
    }
    if want(CapKind::Argb) {
        load_argb(stop, s, &mut v.argb)?;
    }
    if want(CapKind::Aio) {
        load_aio(stop, s, &mut v.aio)?;
    }
    if want(CapKind::Capture) {
        load_capture(stop, s, &mut v.capture)?;
    }
    Ok(())
}

/// The LED counts and auto-detection, and what the controller reports.
/// The ports' colours are the Lighting page's reads.
fn load_argb(stop: Stop, s: &mut Session, a: &mut ArgbView) -> rzproto::Result<()> {
    // From the entry: no request.
    a.max_leds = argb::max_leds(s)?;
    a.total = argb::total_leds(s)?;
    if let Some(c) = stop.opt(argb::led_counts(s))? {
        a.set_counts(&c);
    }
    a.auto_detect = stop.opt(argb::auto_detect(s))?;
    a.detected = stop.opt(argb::hw_info(s))?;
    a.power = stop.opt(argb::power_security(s))?;
    a.external_power = stop.opt(argb::external_power(s))?;
    Ok(())
}

/// The cooling modes, LEDs and brightness, and the temperature, speeds,
/// errors and versions as they are now.
fn load_aio(stop: Stop, s: &mut Session, a: &mut AioView) -> rzproto::Result<()> {
    a.pump = stop.opt(aio::pump(s))?;
    a.fans = stop.opt(aio::fans(s))?;
    a.brightness = stop.opt(aio::brightness(s))?;
    for (i, part) in Part::ALL.into_iter().enumerate() {
        a.leds[i] = stop.opt(aio::leds(s, part))?.map(|l| l.effect);
    }
    a.errors = stop.opt(aio::errors(s))?;
    a.info = stop.opt(aio::info(s))?;
    Ok(())
}

/// The mixer, then the HDMI input and the firmware.
fn load_capture(stop: Stop, s: &mut Session, c: &mut CaptureView) -> rzproto::Result<()> {
    c.volumes = stop.opt(capture::volumes(s))?;
    c.mutes = stop.opt(capture::mutes(s))?;
    c.hdmi = stop.opt(capture::hdmi(s))?;
    c.firmware = stop.opt(capture::firmware(s))?;
    Ok(())
}

fn load_oled(stop: Stop, s: &mut Session, v: &mut AccessoryView) -> rzproto::Result<()> {
    let o = &mut v.oled;
    o.home = stop.opt(oled::home_screen(s))?;
    o.animations = stop.opt(oled::animations(s))?;
    o.images = stop.opt(oled::images(s))?;
    o.brightness = stop.opt(oled::brightness(s))?;
    o.home_time = stop.opt(oled::home_time(s))?;
    o.dim = stop.opt(oled::dim(s))?;
    o.low_battery = stop.opt(oled::low_battery(s))?;
    o.screensaver = stop.opt(oled::screensaver(s))?;
    o.roller = stop.opt(oled::roller(s))?;
    o.language = stop.opt(oled::language(s))?;
    o.low_power = stop.opt(oled::low_power(s))?;
    o.dial_active = stop.opt(oled::dial_active(s))?;
    Ok(())
}

/// Writes one change, and says what of it was not read back: a fixed
/// fan speed on the Core X.
pub fn write_checked(s: &mut Session, e: &AccessoryEdit) -> rzproto::Result<Option<Unreadable>> {
    match *e {
        AccessoryEdit::Fans(f) => fans::set_fan_checked(s, Some(f.fan), f.setting),
        _ => write(s, e).map(|()| None),
    }
}

/// Writes one change ([`write_checked`] says what was not read back).
pub fn write(s: &mut Session, e: &AccessoryEdit) -> rzproto::Result<()> {
    match *e {
        AccessoryEdit::Oled(o) => match o {
            OledEdit::Home(h) => oled::set_home_screen(s, h),
            OledEdit::Animations(v) => oled::set_animations(s, &v.list()),
            OledEdit::Images(v) => oled::set_images(s, &v.list()),
            OledEdit::Brightness(p) => oled::set_brightness(s, p),
            OledEdit::HomeTime(t) => oled::set_home_time(s, t),
            OledEdit::Dim(m) => oled::set_dim(s, m),
            OledEdit::LowBattery(p) => oled::set_low_battery(s, p),
            OledEdit::Screensaver(v) => oled::set_screensaver(s, v),
            OledEdit::Roller(r) => oled::set_roller(s, r),
        },
        AccessoryEdit::Dock(DockEdit::LedSync(on)) => dock::set_led_sync(s, on),
        AccessoryEdit::Dock(DockEdit::ChargingEffect(on)) => dock::set_charging_effect(s, on),
        AccessoryEdit::Fans(f) => fans::set_fan_checked(s, Some(f.fan), f.setting).map(drop),
        AccessoryEdit::Haptics(HapticsEdit(h)) => haptics::set_haptics(s, h),
        AccessoryEdit::Argb(ArgbEdit::Counts(c)) => {
            let n = argb::ports(s)? as usize;
            argb::set_led_counts(s, &c[..n.min(c.len())])
        }
        AccessoryEdit::Argb(ArgbEdit::AutoDetect(on)) => argb::set_auto_detect(s, on),
        AccessoryEdit::Aio(AioEdit::Cooling(part, c)) => aio::set_cooling(s, part, c),
        AccessoryEdit::Aio(AioEdit::Leds(part, e)) => aio::set_leds(s, part, e),
        AccessoryEdit::Aio(AioEdit::Brightness(part, n)) => aio::set_brightness(s, part, n),
        AccessoryEdit::Capture(CaptureEdit::Volume(ch, n)) => capture::set_volume(s, ch, n),
        AccessoryEdit::Capture(CaptureEdit::Mute(ch, on)) => capture::set_mute(s, ch, on),
    }
}
