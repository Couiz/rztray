//! Power settings: sleep ([`Cap::Sleep`]), the low-battery threshold
//! ([`Cap::LowBattery`]) and backlight dimming ([`Cap::Dim`]).

use rzproto::catalog::{Cap, Span, TimeUnit};
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// How the entry stores the sleep time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepSpec {
    pub unit: TimeUnit,
    /// In `unit`.
    pub range: Span<u16>,
    /// Whether sleep can be turned off.
    pub toggle: bool,
}

impl SleepSpec {
    pub fn of(cap: &Cap) -> Option<SleepSpec> {
        match *cap {
            Cap::Sleep {
                unit,
                range,
                toggle,
                ..
            } => Some(SleepSpec {
                unit,
                range,
                toggle,
            }),
            _ => None,
        }
    }

    /// The range in whole minutes, as the window shows it.
    pub fn minutes(&self) -> (i32, i32) {
        let (lo, hi) = (self.range.min as i32, self.range.max as i32);
        match self.unit {
            TimeUnit::Seconds => (lo / 60, hi / 60),
            TimeUnit::Minutes => (lo, hi),
        }
    }

    /// A stored time in whole minutes (seconds rounded to the nearest
    /// minute), within [`Self::minutes`].
    pub fn shown(&self, v: u16) -> i32 {
        let (lo, hi) = self.minutes();
        let m = match self.unit {
            TimeUnit::Seconds => (v as i32 + 30) / 60,
            TimeUnit::Minutes => v as i32,
        };
        m.clamp(lo, hi)
    }

    /// The time to store for `n` minutes.
    pub fn value(&self, n: i32) -> u16 {
        let n = n.clamp(0, u16::MAX as i32) as u16;
        match self.unit {
            TimeUnit::Seconds => n.saturating_mul(60),
            TimeUnit::Minutes => n,
        }
    }
}

/// The power settings as the window shows them. A setting is `None` until
/// read, and its range `None` when the entry lacks it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerView {
    pub sleep_spec: Option<SleepSpec>,
    /// In the entry's unit; `Some(None)` when sleep is off.
    pub sleep: Option<Option<u16>>,
    /// Percent.
    pub low_battery_range: Option<Span<u8>>,
    pub low_battery: Option<u8>,
    /// Minutes.
    pub dim_range: Option<Span<u16>>,
    /// Minutes; `Some(None)` when dimming is off.
    pub dim: Option<Option<u16>>,
}

impl PowerView {
    /// Nothing read yet, with the ranges of `caps`.
    pub fn new(caps: &[Cap]) -> PowerView {
        let mut v = PowerView::default();
        for c in caps {
            match *c {
                Cap::Sleep { .. } => v.sleep_spec = SleepSpec::of(c),
                Cap::LowBattery { range, .. } => v.low_battery_range = Some(range),
                Cap::Dim { minutes, .. } => v.dim_range = Some(minutes),
                _ => {}
            }
        }
        v
    }
}

/// One power change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerEdit {
    /// In the entry's unit; `None` turns sleep off.
    Sleep(Option<u16>),
    /// Percent.
    LowBattery(u8),
    /// Minutes; `None` turns dimming off.
    Dim(Option<u16>),
}

impl PowerEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(match self {
            PowerEdit::Sleep(_) => CapKind::Sleep,
            PowerEdit::LowBattery(_) => CapKind::LowBattery,
            PowerEdit::Dim(_) => CapKind::Dim,
        })
    }
}

impl Edit for PowerEdit {
    type Target = PowerView;

    fn apply(&self, v: &mut PowerView) {
        match *self {
            PowerEdit::Sleep(m) => {
                if let Some(s) = v.sleep.as_mut() {
                    *s = m;
                }
            }
            PowerEdit::LowBattery(p) => {
                if let Some(s) = v.low_battery.as_mut() {
                    *s = p;
                }
            }
            PowerEdit::Dim(m) => {
                if let Some(s) = v.dim.as_mut() {
                    *s = m;
                }
            }
        }
    }

    /// Unread: `self`, so there is nothing to change or undo. Read as off
    /// is known: it can be turned on.
    fn current(&self, v: &PowerView) -> PowerEdit {
        match *self {
            PowerEdit::Sleep(m) => PowerEdit::Sleep(v.sleep.unwrap_or(m)),
            PowerEdit::LowBattery(p) => PowerEdit::LowBattery(v.low_battery.unwrap_or(p)),
            PowerEdit::Dim(m) => PowerEdit::Dim(v.dim.unwrap_or(m)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{History, Write, HISTORY_LIMIT};

    fn caps(pid: u16) -> &'static [Cap] {
        rzproto::catalog::by_pid(pid).unwrap().caps
    }

    fn mouse() -> PowerView {
        PowerView {
            sleep: Some(Some(300)),
            low_battery: Some(15),
            ..PowerView::new(caps(rzproto::PID_DONGLE))
        }
    }

    #[test]
    fn ranges_come_from_the_entry() {
        let m = PowerView::new(caps(rzproto::PID_WIRED));
        let spec = m.sleep_spec.unwrap();
        assert_eq!((spec.unit, spec.toggle), (TimeUnit::Seconds, false));
        let r = rzproto::SLEEP_RANGE;
        assert_eq!(
            spec.minutes(),
            (*r.start() as i32 / 60, *r.end() as i32 / 60)
        );
        let r = rzproto::LOW_BATTERY_RANGE;
        assert_eq!(m.low_battery_range, Some(Span::new(*r.start(), *r.end())));
        assert_eq!(m.dim_range, None, "the mouse does not dim");
        let k = PowerView::new(caps(rzproto::KBD_PID_DONGLE));
        let spec = k.sleep_spec.unwrap();
        assert_eq!((spec.unit, spec.toggle), (TimeUnit::Minutes, true));
        let r = rzproto::KBD_SLEEP_MINUTES;
        assert_eq!(spec.minutes(), (*r.start() as i32, *r.end() as i32));
        let r = rzproto::KBD_DIM_MINUTES;
        assert_eq!(k.dim_range, Some(Span::new(*r.start(), *r.end())));
        assert_eq!(PowerView::new(&[]), PowerView::default());
    }

    #[test]
    fn sleep_in_whole_minutes() {
        let spec = PowerView::new(caps(rzproto::PID_WIRED)).sleep_spec.unwrap();
        // Rounded to the nearest minute, within 1 to 15.
        for (s, m) in [
            (0, 1),
            (10, 1),
            (59, 1),
            (60, 1),
            (89, 1),
            (90, 2),
            (300, 5),
            (899, 15),
            (900, 15),
            (2000, 15),
        ] {
            assert_eq!(spec.shown(s), m, "{s} s");
        }
        assert_eq!(spec.value(5), 300);
        let kbd = PowerView::new(caps(rzproto::KBD_PID_WIRED))
            .sleep_spec
            .unwrap();
        assert_eq!(kbd.value(20), 20);
        assert_eq!(kbd.shown(20), 20);
        assert_eq!(kbd.shown(5), 15, "clamped to the range");
    }

    #[test]
    fn undo_and_redo() {
        let mut v = mouse();
        let mut h = History::<PowerEdit>::default();
        assert_eq!(h.apply(&mut v, PowerEdit::LowBattery(15)), None, "no-op");
        h.apply(&mut v, PowerEdit::Sleep(Some(600)));
        h.apply(&mut v, PowerEdit::LowBattery(20));
        assert_eq!(
            h.undo(&mut v),
            Some(Write {
                change: PowerEdit::LowBattery(15),
                before: PowerEdit::LowBattery(20),
            })
        );
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(PowerEdit::Sleep(Some(300)))
        );
        assert!(!h.can_undo());
        h.redo(&mut v);
        assert_eq!(v.sleep, Some(Some(600)));
        // A new change drops what was left to redo.
        h.apply(&mut v, PowerEdit::LowBattery(25));
        assert!(!h.can_redo());
    }

    #[test]
    fn history_is_bounded() {
        let mut v = mouse();
        let mut h = History::<PowerEdit>::default();
        for i in 0..150u8 {
            h.apply(&mut v, PowerEdit::LowBattery(5 + i % 2));
        }
        let mut n = 0;
        while h.undo(&mut v).is_some() {
            n += 1;
        }
        assert_eq!(n, HISTORY_LIMIT);
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = PowerView {
            dim: Some(None),
            ..PowerView::new(caps(rzproto::KBD_PID_WIRED))
        };
        let mut h = History::<PowerEdit>::default();
        assert_eq!(h.apply(&mut v, PowerEdit::Sleep(Some(15))), None);
        assert_eq!(h.apply(&mut v, PowerEdit::LowBattery(10)), None);
        assert_eq!(v.sleep, None);
        assert_eq!(v.low_battery, None);
        // Read as off is known: it can be turned on.
        let w = h.apply(&mut v, PowerEdit::Dim(Some(2))).unwrap();
        assert_eq!(w.before, PowerEdit::Dim(None));
        assert_eq!(v.dim, Some(Some(2)));
    }

    #[test]
    fn failed_write_shows_the_old_value() {
        let mut v = mouse();
        let mut h = History::<PowerEdit>::default();
        let w = h.apply(&mut v, PowerEdit::Sleep(Some(600))).unwrap();
        w.failed(&mut v);
        assert_eq!(v.sleep, Some(Some(300)), "back to what the device holds");
        // Latest wins: an earlier write failing does not undo a later
        // change to the same setting.
        let first = h.apply(&mut v, PowerEdit::LowBattery(20)).unwrap();
        h.apply(&mut v, PowerEdit::LowBattery(25)).unwrap();
        first.failed(&mut v);
        assert_eq!(v.low_battery, Some(25));
    }

    #[test]
    fn keys_name_each_capability() {
        assert_eq!(PowerEdit::Sleep(None).key(), SettingKey::of(CapKind::Sleep));
        assert_eq!(
            PowerEdit::LowBattery(5).key(),
            SettingKey::of(CapKind::LowBattery)
        );
        assert_eq!(PowerEdit::Dim(Some(1)).key(), SettingKey::of(CapKind::Dim));
    }
}
