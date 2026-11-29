//! What the settings window edits, as plain data: one [`DeviceView`] per
//! connected device, the [`Change`]s made to it, the undo [`History`] (one
//! per device), slider scales and dragging, the keyboard shortcuts and the
//! key-capture tables. No Win32 here, so it is tested on any host.
//!
//! [`device`] puts a device's view and its changes together; each
//! capability's view state and edits are in its own file ([`dpi`],
//! [`polling`], [`profiles`], [`sensor`], [`buttons`], [`keys`],
//! [`power`], [`lighting`], [`gamemode`], [`dongle`], [`identity`],
//! [`thermal`], [`laptop`], [`scroll`], [`power_extras`], [`analog`],
//! [`oled`], [`dock`], [`fans`], [`haptics`], [`argb`], [`aio`],
//! [`capture_card`], the last seven held together by [`accessory`],
//! [`controller`], [`camera`], [`audio`]); [`capture`] has the
//! key-capture tables. [`battery`] is not an edit: what the Battery card
//! works out of the battery history.

mod capture;

pub mod accessory;
pub mod aio;
pub mod analog;
pub mod argb;
pub mod audio;
pub mod battery;
pub mod buttons;
pub mod camera;
pub mod capture_card;
pub mod controller;
pub mod device;
pub mod dock;
pub mod dongle;
pub mod dpi;
pub mod fans;
pub mod gamemode;
pub mod haptics;
pub mod identity;
pub mod keys;
pub mod laptop;
pub mod lighting;
pub mod oled;
pub mod polling;
pub mod power;
pub mod power_extras;
pub mod profiles;
pub mod scroll;
pub mod sensor;
pub mod thermal;

pub use capture::*;
#[cfg(windows)]
pub use device::apply_once;
pub use device::{Change, DeviceView};

/// A setting change the window can undo: a [`Change`] to a device, and
/// each capability's own edits.
pub trait Edit: Clone + PartialEq {
    type Target;
    fn apply(&self, s: &mut Self::Target);
    /// The same setting with the value `s` holds, which undoes `self`.
    fn current(&self, s: &Self::Target) -> Self;
    /// Restore a failed write unless a later edit replaced this setting.
    fn restore_failed(&self, before: &Self, view: &mut Self::Target) {
        if self.current(view) == *self {
            before.apply(view);
        }
    }
}

/// A change to write to the device, with the value it replaces.
#[derive(Clone, Debug, PartialEq)]
pub struct Write<C = Change> {
    pub change: C,
    pub before: C,
}

impl<C: Edit> Write<C> {
    /// The write failed: show `before` again in `view`, unless a later
    /// change to the same setting already replaced `change` there.
    pub fn failed(&self, view: &mut C::Target) {
        self.change.restore_failed(&self.before, view);
    }
}

const HISTORY_LIMIT: usize = 100;

/// Undo and redo for changes made in the window. Each entry is
/// `(before, after)`.
pub struct History<C = Change> {
    undo: Vec<(C, C)>,
    redo: Vec<(C, C)>,
}

impl<C> Default for History<C> {
    fn default() -> Self {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<C: Edit> History<C> {
    /// Applies `c` to `s` and records it; returns what to write. `None`
    /// when it changes nothing.
    pub fn apply(&mut self, s: &mut C::Target, c: C) -> Option<Write<C>> {
        let before = c.current(s);
        if before == c {
            return None;
        }
        c.apply(s);
        if self.undo.len() == HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push((before.clone(), c.clone()));
        self.redo.clear();
        Some(Write { change: c, before })
    }

    /// Reverts the last change in `s`; returns what to write.
    pub fn undo(&mut self, s: &mut C::Target) -> Option<Write<C>> {
        let (before, after) = self.undo.pop()?;
        let replaced = before.current(s);
        before.apply(s);
        self.redo.push((before.clone(), after));
        Some(Write {
            change: before,
            before: replaced,
        })
    }

    /// Repeats the last undone change in `s`; returns what to write.
    pub fn redo(&mut self, s: &mut C::Target) -> Option<Write<C>> {
        let (before, after) = self.redo.pop()?;
        let replaced = after.current(s);
        after.apply(s);
        self.undo.push((before, after.clone()));
        Some(Write {
            change: after,
            before: replaced,
        })
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

/// A slider's value range. Logarithmic sliders give low values more room
/// (DPI: 400 and 800 are far apart, 30000 and 30400 are not).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub log: bool,
}

impl Scale {
    /// The Viper V4 Pro's DPI slider ([`dpi::DpiLimits::scale`] gives each
    /// device's).
    #[cfg(test)]
    pub const DPI: Scale = Scale {
        min: rzproto::DPI_MIN as i32,
        max: rzproto::DPI_MAX as i32,
        step: 50,
        log: true,
    };

    pub const fn linear(min: i32, max: i32) -> Scale {
        Scale {
            min,
            max,
            step: 1,
            log: false,
        }
    }

    /// Where `v` sits on the track, 0.0 to 1.0.
    pub fn pos(&self, v: i32) -> f64 {
        if self.max <= self.min {
            return 0.0;
        }
        let v = v.clamp(self.min, self.max) as f64;
        let (lo, hi) = (self.min as f64, self.max as f64);
        if self.log {
            (v / lo).ln() / (hi / lo).ln()
        } else {
            (v - lo) / (hi - lo)
        }
    }

    /// The value at track position `p` (0.0 to 1.0), on a step.
    pub fn value(&self, p: f64) -> i32 {
        let p = p.clamp(0.0, 1.0);
        let (lo, hi) = (self.min as f64, self.max as f64);
        let v = if self.log {
            lo * (hi / lo).powf(p)
        } else {
            lo + (hi - lo) * p
        };
        // In i64: the step past the top of a range that ends near
        // i32::MAX is no i32 (it would wrap to the other end).
        let step = i64::from(self.step.max(1));
        let stepped = (v / step as f64).round() as i64 * step;
        let (min, max) = (i64::from(self.min), i64::from(self.max.max(self.min)));
        stepped.clamp(min, max) as i32
    }

    /// Where the knob for `v` sits on a track from `x0` to `x1`.
    pub fn knob(&self, x0: i32, x1: i32, v: i32) -> i32 {
        x0 + ((x1 - x0) as f64 * self.pos(v)).round() as i32
    }

    /// The value under `x` on a track from `x0` to `x1`.
    pub fn at(&self, x0: i32, x1: i32, x: i32) -> i32 {
        self.value((x - x0) as f64 / (x1 - x0).max(1) as f64)
    }
}

/// A slider being dragged, along a track from `x0` to `x1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub scale: Scale,
    pub x0: i32,
    pub x1: i32,
    /// The value when the button went down.
    pub start: i32,
    /// The value now.
    pub value: i32,
    press_x: i32,
    /// How far right of the knob's centre the press landed, when it landed
    /// on the knob; the knob then moves with the pointer and does not jump.
    grab: Option<i32>,
}

impl Drag {
    /// A press at `x` on a slider showing `value`. On the knob (within
    /// `radius` of its centre) the value stays; elsewhere on the track it
    /// jumps to the point pressed.
    pub fn press(scale: Scale, x0: i32, x1: i32, value: i32, x: i32, radius: i32) -> Drag {
        let off = x - scale.knob(x0, x1, value);
        let grab = (off.abs() <= radius).then_some(off);
        let mut d = Drag {
            scale,
            x0,
            x1,
            start: value,
            value,
            press_x: x,
            grab,
        };
        if grab.is_none() {
            d.value = scale.at(x0, x1, x);
        }
        d
    }

    /// The pointer moved to `x`.
    pub fn move_to(&mut self, x: i32) {
        self.value = match self.grab {
            // Back where it was pressed: the value it started with, even
            // one off the slider's steps (a typed 825 DPI).
            Some(_) if x == self.press_x => self.start,
            Some(off) => self.scale.at(self.x0, self.x1, x - off),
            None => self.scale.at(self.x0, self.x1, x),
        };
    }

    /// The value to write on release; `None` if it is the one it started
    /// with.
    pub fn result(&self) -> Option<i32> {
        (self.value != self.start).then_some(self.value)
    }
}

/// What a key press in the settings window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Undo,
    Redo,
    Reload,
    Close,
}

/// The shortcut for virtual key `vk` with the modifiers held. Alt rules
/// out Ctrl+Z and Ctrl+Y: AltGr (Ctrl+Alt) types characters on those keys
/// in some layouts. Esc closes only on its own (Alt+Esc switches windows).
pub fn shortcut(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    const VK_Y: u16 = 0x59;
    const VK_Z: u16 = 0x5a;
    const VK_F5: u16 = 0x74;
    const VK_ESCAPE: u16 = 0x1b;
    match vk {
        VK_Z if ctrl && !alt && shift => Some(Shortcut::Redo),
        VK_Z if ctrl && !alt => Some(Shortcut::Undo),
        VK_Y if ctrl && !alt => Some(Shortcut::Redo),
        VK_F5 => Some(Shortcut::Reload),
        VK_ESCAPE if !ctrl && !shift && !alt => Some(Shortcut::Close),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_at_the_ends_of_extreme_ranges() {
        // A camera's range can run to i32::MAX in steps of 2: the last
        // step is past it, and the end is the maximum, not the minimum.
        let s = Scale {
            min: 0,
            max: i32::MAX,
            step: 2,
            log: false,
        };
        assert_eq!(s.value(0.0), 0);
        assert_eq!(s.value(1.0), i32::MAX);
        let s = Scale {
            min: i32::MIN,
            max: i32::MAX,
            step: 2,
            log: false,
        };
        assert_eq!(s.value(0.0), i32::MIN);
        assert_eq!(s.value(1.0), i32::MAX);
        assert_eq!(s.value(0.5), 0);
        let s = Scale {
            min: -7,
            max: 7,
            step: 2,
            log: false,
        };
        assert_eq!((s.value(0.0), s.value(1.0)), (-7, 7));
    }

    #[test]
    fn scales_round_trip() {
        let s = Scale::DPI;
        assert_eq!(s.value(0.0), 100);
        assert_eq!(s.value(1.0), 50_000);
        for v in [400, 800, 1600, 3200, 26_000] {
            assert_eq!(s.value(s.pos(v)), v, "{v}");
        }
        assert_eq!(s.value(s.pos(825)), 850, "rounds to a 50 step");
        let r = Scale::linear(-44, 44);
        assert_eq!(r.value(0.5), 0);
        assert_eq!(r.value(r.pos(-5)), -5);
        assert_eq!(r.pos(100), 1.0, "clamped");
    }

    #[test]
    fn slider_drag() {
        let dpi = Scale::DPI;
        let (x0, x1) = (0, 400);
        // A press on the knob changes nothing, even off the 50 steps.
        let kx = dpi.knob(x0, x1, 825);
        let mut d = Drag::press(dpi, x0, x1, 825, kx + 3, 9);
        assert_eq!(d.value, 825);
        assert_eq!(d.result(), None);
        d.move_to(kx + 3);
        assert_eq!(d.result(), None, "a move to the same spot");
        // It drags from where it was grabbed, not from the knob's centre.
        d.move_to(kx + 3 + 40);
        assert_eq!(d.value, dpi.at(x0, x1, kx + 40));
        assert!(d.result().is_some());
        d.move_to(kx + 3);
        assert_eq!(d.result(), None, "back to the start");
        // A press on the bare track jumps to that point.
        let d = Drag::press(dpi, x0, x1, 800, x1, 9);
        assert_eq!(d.result(), Some(50_000));
        // 90 s of sleep shows as 2 min; a press on its knob writes nothing.
        let viper = rzproto::catalog::by_pid(rzproto::PID_WIRED).unwrap();
        let spec = viper.caps.iter().find_map(power::SleepSpec::of).unwrap();
        let (lo, hi) = spec.minutes();
        let sleep = Scale::linear(lo, hi);
        let n = spec.shown(90);
        assert_eq!(n, 2);
        let d = Drag::press(sleep, x0, x1, n, sleep.knob(x0, x1, n), 9);
        assert_eq!(d.result(), None);
    }

    #[test]
    fn shortcuts() {
        use Shortcut::*;
        assert_eq!(shortcut(0x5a, true, false, false), Some(Undo));
        assert_eq!(shortcut(0x5a, true, true, false), Some(Redo));
        assert_eq!(shortcut(0x59, true, false, false), Some(Redo));
        assert_eq!(shortcut(0x5a, true, false, true), None, "altgr+z");
        assert_eq!(shortcut(0x59, true, false, true), None, "altgr+y");
        assert_eq!(shortcut(0x5a, false, false, false), None);
        assert_eq!(shortcut(0x74, false, false, false), Some(Reload));
        assert_eq!(shortcut(0x1b, false, false, false), Some(Close));
        assert_eq!(shortcut(0x1b, false, false, true), None, "alt+esc");
        assert_eq!(shortcut(0x1b, true, false, false), None, "ctrl+esc");
    }
}
