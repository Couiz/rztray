//! The OLED screen and command dial ([`Cap::Oled`], the BlackWidow V4 Pro
//! 75%): the settings the firmware stores, as `rzproto::cap::oled` reads
//! and writes them. The screen language, low-power mode and the dial's
//! modes are shown, not set (see that module for why).
//!
//! [`Cap::Oled`]: rzproto::catalog::Cap::Oled

use rzproto::cap::oled::{
    DialActive, HomeScreen, Roller, Screensaver, Slots, ANIMATION_SLOTS, HOME_TIMES, IMAGE_SLOTS,
};
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// The home screens the window can switch to, in the order of its menu:
/// off, keyboard info, then the built-in animation and picture slots.
pub fn home_choices() -> Vec<HomeScreen> {
    let mut v = vec![HomeScreen::Off, HomeScreen::KeyboardInfo];
    v.extend((1..=ANIMATION_SLOTS).map(HomeScreen::Animation));
    v.extend((1..=IMAGE_SLOTS).map(HomeScreen::Image));
    v
}

/// The roller directions, in the order of `Strings::oled_rollers`.
pub const ROLLERS: [Roller; 2] = [Roller::Standard, Roller::Reverse];

/// The screensaver's items (0..2 on the wire).
pub const SCREENSAVER_ITEMS: u8 = 3;

/// What the window shows of the screen; each is `None` until read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OledView {
    pub home: Option<HomeScreen>,
    pub animations: Option<Slots>,
    pub images: Option<Slots>,
    /// Percent.
    pub brightness: Option<u8>,
    /// Seconds back to the home screen (0: never); `Err(code)` for a code
    /// Synapse does not know.
    pub home_time: Option<Result<u8, u8>>,
    /// Minutes to dim; 0: never.
    pub dim: Option<u8>,
    /// The battery warning in percent; 0: off.
    pub low_battery: Option<u8>,
    pub screensaver: Option<Screensaver>,
    pub roller: Option<Roller>,
    /// Read only: the language code.
    pub language: Option<u8>,
    /// Read only.
    pub low_power: Option<bool>,
    /// Read only.
    pub dial_active: Option<DialActive>,
}

impl OledView {
    /// Whether any setting was read.
    pub fn any_read(&self) -> bool {
        self.home.is_some()
            || self.animations.is_some()
            || self.images.is_some()
            || self.brightness.is_some()
            || self.home_time.is_some()
            || self.dim.is_some()
            || self.low_battery.is_some()
            || self.screensaver.is_some()
            || self.roller.is_some()
            || self.language.is_some()
            || self.low_power.is_some()
            || self.dial_active.is_some()
    }
}

/// `slots` with slot `n` (from 1) turned on or off. Turning off the last
/// one is allowed: the screen then has none of that kind to cycle.
pub fn toggled_slot(slots: Slots, n: u8) -> Slots {
    let mut list = slots.list();
    if slots.contains(n) {
        list.retain(|&s| s != n);
    } else {
        list.push(n);
    }
    Slots::of(&list, slots.count)
}

/// Where `seconds` is in [`HOME_TIMES`].
pub fn home_time_index(seconds: Result<u8, u8>) -> Option<usize> {
    let s = seconds.ok()?;
    HOME_TIMES.iter().position(|&t| t == s)
}

/// A home time code Synapse does not know, as an edit's value: a time
/// can replace it, but undoing that cannot write the code back (rzproto
/// refuses it).
pub const UNKNOWN_TIME: u8 = u8::MAX;

/// One change, by the setting it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OledEdit {
    Home(HomeScreen),
    Animations(Slots),
    Images(Slots),
    Brightness(u8),
    /// Seconds, one of [`HOME_TIMES`].
    HomeTime(u8),
    Dim(u8),
    LowBattery(u8),
    Screensaver(Screensaver),
    Roller(Roller),
}

impl OledEdit {
    /// The setting it changes, as `rzproto::cap::oled` numbers them.
    pub fn key(&self) -> SettingKey {
        SettingKey::new(
            CapKind::Oled,
            match self {
                OledEdit::Home(_) => 0,
                OledEdit::Animations(_) => 1,
                OledEdit::Images(_) => 2,
                OledEdit::Brightness(_) => 3,
                OledEdit::HomeTime(_) => 4,
                OledEdit::Dim(_) => 5,
                OledEdit::LowBattery(_) => 6,
                OledEdit::Screensaver(_) => 7,
                OledEdit::Roller(_) => 8,
            },
        )
    }
}

fn set<T>(slot: &mut Option<T>, v: T) {
    if let Some(s) = slot.as_mut() {
        *s = v;
    }
}

impl Edit for OledEdit {
    type Target = OledView;

    fn apply(&self, v: &mut OledView) {
        match *self {
            OledEdit::Home(h) => set(&mut v.home, h),
            OledEdit::Animations(s) => set(&mut v.animations, s),
            OledEdit::Images(s) => set(&mut v.images, s),
            OledEdit::Brightness(p) => set(&mut v.brightness, p),
            OledEdit::HomeTime(t) => set(&mut v.home_time, Ok(t)),
            OledEdit::Dim(m) => set(&mut v.dim, m),
            OledEdit::LowBattery(p) => set(&mut v.low_battery, p),
            OledEdit::Screensaver(s) => set(&mut v.screensaver, s),
            OledEdit::Roller(r) => set(&mut v.roller, r),
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &OledView) -> OledEdit {
        match *self {
            OledEdit::Home(h) => OledEdit::Home(v.home.unwrap_or(h)),
            OledEdit::Animations(s) => OledEdit::Animations(v.animations.unwrap_or(s)),
            OledEdit::Images(s) => OledEdit::Images(v.images.unwrap_or(s)),
            OledEdit::Brightness(p) => OledEdit::Brightness(v.brightness.unwrap_or(p)),
            OledEdit::HomeTime(t) => OledEdit::HomeTime(match v.home_time {
                Some(Ok(now)) => now,
                Some(Err(_)) => UNKNOWN_TIME,
                None => t,
            }),
            OledEdit::Dim(m) => OledEdit::Dim(v.dim.unwrap_or(m)),
            OledEdit::LowBattery(p) => OledEdit::LowBattery(v.low_battery.unwrap_or(p)),
            OledEdit::Screensaver(s) => OledEdit::Screensaver(v.screensaver.unwrap_or(s)),
            OledEdit::Roller(r) => OledEdit::Roller(v.roller.unwrap_or(r)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn read() -> OledView {
        OledView {
            home: Some(HomeScreen::Animation(2)),
            animations: Some(Slots::of(&[1, 2], ANIMATION_SLOTS)),
            images: Some(Slots::of(&[], IMAGE_SLOTS)),
            brightness: Some(75),
            home_time: Some(Ok(10)),
            dim: Some(1),
            low_battery: Some(20),
            screensaver: Some(Screensaver { on: true, item: 0 }),
            roller: Some(Roller::Standard),
            ..OledView::default()
        }
    }

    #[test]
    fn the_menu_holds_only_screens_rzproto_sets() {
        let c = home_choices();
        assert_eq!(c.len(), 2 + 6 + 10);
        assert!(c.iter().all(|h| h.settable()));
        assert_eq!(c[2], HomeScreen::Animation(1));
        assert_eq!(c[17], HomeScreen::Image(10));
    }

    #[test]
    fn slots_toggle_and_may_all_go() {
        let s = Slots::of(&[1, 3], ANIMATION_SLOTS);
        assert_eq!(toggled_slot(s, 2).list(), [1, 2, 3]);
        assert_eq!(toggled_slot(s, 3).list(), [1]);
        let one = Slots::of(&[4], IMAGE_SLOTS);
        assert!(toggled_slot(one, 4).list().is_empty());
        assert_eq!(toggled_slot(one, 4).count, IMAGE_SLOTS);
    }

    #[test]
    fn home_times_by_index() {
        assert_eq!(home_time_index(Ok(0)), Some(0));
        assert_eq!(home_time_index(Ok(20)), Some(4));
        assert_eq!(home_time_index(Ok(7)), None);
        assert_eq!(home_time_index(Err(9)), None);
        // A code Synapse does not know can still be replaced.
        let mut v = read();
        v.home_time = Some(Err(9));
        let mut h = History::<OledEdit>::default();
        let w = h.apply(&mut v, OledEdit::HomeTime(5)).unwrap();
        assert_eq!(w.before, OledEdit::HomeTime(UNKNOWN_TIME));
        assert_eq!(v.home_time, Some(Ok(5)));
    }

    #[test]
    fn edits_apply_and_undo() {
        let mut v = read();
        let mut h = History::<OledEdit>::default();
        let w = h.apply(&mut v, OledEdit::Brightness(40)).unwrap();
        assert_eq!(w.before, OledEdit::Brightness(75));
        assert_eq!(v.brightness, Some(40));
        h.apply(&mut v, OledEdit::Home(HomeScreen::Off)).unwrap();
        h.apply(&mut v, OledEdit::HomeTime(0)).unwrap();
        assert_eq!(v.home_time, Some(Ok(0)));
        h.undo(&mut v).unwrap();
        h.undo(&mut v).unwrap();
        assert_eq!(v.home, Some(HomeScreen::Animation(2)));
        assert_eq!(v.home_time, Some(Ok(10)));
        assert!(h
            .apply(&mut v, OledEdit::Roller(Roller::Standard))
            .is_none());
        assert_eq!(OledEdit::Roller(Roller::Reverse).key().sel, 8);
        assert_eq!(OledEdit::Brightness(1).key().kind, CapKind::Oled);
    }

    #[test]
    fn unread_settings_stay_hidden_and_unchanged() {
        let mut v = OledView::default();
        assert!(!v.any_read());
        let mut h = History::<OledEdit>::default();
        assert!(h.apply(&mut v, OledEdit::Dim(5)).is_none());
        assert_eq!(v.dim, None);
        v.language = Some(0);
        assert!(v.any_read());
    }
}
