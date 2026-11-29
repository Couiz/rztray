//! Accessory fans ([`Cap::Fans`]): the PWM fan controller's channels, the
//! laptop cooling pad and the Core X V2, set to the firmware's own modes
//! or a fixed speed, as `rzproto::cap::fans` does. Curves Synapse drives
//! from host temperatures are not here (docs/devices.md, "Not done, by design").
//! The measured
//! speeds are read with the page and shown as they were then: nothing
//! polls them.
//!
//! [`Cap::Fans`]: rzproto::catalog::Cap::Fans

use rzproto::cap::fans::{FanSetting, FanSpeed, Params, PAD_RPM, PAD_RPM_STEP, PAD_SLOTS};
use rzproto::catalog::{Cap, FanKind, Span};
use rzproto::{CapKind, SettingKey, Unreadable};

use super::{Edit, Scale};

/// The PWM controller's duty cycle when a channel first goes manual.
pub const DEFAULT_DUTY: u8 = 50;
/// The Core X's fixed speeds go in these steps on the slider.
pub const COREX_RPM_STEP: u16 = 100;

/// One option of a fan's mode row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanChoice {
    /// A firmware preset, by [`rzproto::catalog::FanPreset::id`].
    Preset(u8),
    /// A fixed duty cycle (PWM) or speed (Core X).
    Manual,
    /// The cooling pad's fan off.
    Off,
    /// One of the cooling pad's slots, by index in [`PAD_SLOTS`].
    Slot(u8),
}

/// One fan as read: its id (Synapse's thermal id) and setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanRow {
    pub fan: u8,
    pub setting: Option<FanSetting>,
}

/// What the window shows of the fans; each is `None` until read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FansView {
    /// The entry's parameters; `None` without [`Cap::Fans`].
    pub params: Option<Params>,
    /// Every fan of the entry, in its order.
    pub rows: Vec<FanRow>,
    /// The measured speeds when the page was read (not the cooling pad).
    pub speeds: Option<Vec<FanSpeed>>,
    /// The Core X's fixed speed range (`0d/83`).
    pub range: Option<Span<u16>>,
    /// The fans whose last write was taken but its speed not read back
    /// (the Core X's fixed speed has no read): the window says so.
    pub unverified: Vec<u8>,
}

impl FansView {
    /// Nothing read yet, with the fans of `cap`.
    pub fn new(cap: Option<&Cap>) -> FansView {
        let params = cap.and_then(Params::of);
        FansView {
            params,
            rows: params
                .map(|p| {
                    p.fans
                        .iter()
                        .map(|&fan| FanRow { fan, setting: None })
                        .collect()
                })
                .unwrap_or_default(),
            speeds: None,
            range: None,
            unverified: Vec::new(),
        }
    }

    /// A write of `e` went through; `note` is what of it was not read
    /// back.
    pub fn written(&mut self, e: &FansEdit, note: Option<Unreadable>) {
        self.unverified.retain(|&f| f != e.fan);
        if note == Some(Unreadable::FanSpeed) {
            self.unverified.push(e.fan);
        }
    }

    /// Whether fan `fan`'s speed was written but not read back.
    pub fn speed_unverified(&self, fan: u8) -> bool {
        self.unverified.contains(&fan)
    }

    pub fn any_read(&self) -> bool {
        self.rows.iter().any(|r| r.setting.is_some())
            || self.speeds.as_ref().is_some_and(|s| !s.is_empty())
    }

    pub fn kind(&self) -> Option<FanKind> {
        self.params.map(|p| p.kind)
    }

    /// The setting of fan `fan`, when read.
    pub fn setting(&self, fan: u8) -> Option<FanSetting> {
        self.rows.iter().find(|r| r.fan == fan)?.setting
    }

    /// The measured speed of fan `fan`, when read.
    pub fn speed(&self, fan: u8) -> Option<u16> {
        self.speeds
            .as_ref()?
            .iter()
            .find(|s| s.fan == fan)
            .map(|s| s.rpm)
    }

    /// The options of a fan's mode row, in the order shown.
    pub fn choices(&self) -> Vec<FanChoice> {
        let Some(p) = self.params else {
            return Vec::new();
        };
        match p.kind {
            FanKind::Pwm => p
                .presets
                .iter()
                .map(|q| FanChoice::Preset(q.id))
                .chain([FanChoice::Manual])
                .collect(),
            // A fixed speed needs the range the Core X reports.
            FanKind::CoreX => p
                .presets
                .iter()
                .map(|q| FanChoice::Preset(q.id))
                .chain(self.range.map(|_| FanChoice::Manual))
                .collect(),
            FanKind::CoolingPad => [FanChoice::Off]
                .into_iter()
                .chain((0..PAD_SLOTS.len() as u8).map(FanChoice::Slot))
                .collect(),
        }
    }

    /// Which of [`Self::choices`] `setting` is; `None` for a mode the
    /// window does not set (the cooling pad's smart modes).
    pub fn selected(&self, setting: FanSetting) -> Option<usize> {
        let want = match setting {
            FanSetting::Preset(id) => FanChoice::Preset(id),
            FanSetting::Duty(_) | FanSetting::Rpm(_) => FanChoice::Manual,
            FanSetting::Off => FanChoice::Off,
            FanSetting::Slot { slot, .. } => FanChoice::Slot(slot),
            FanSetting::Other(_) => return None,
        };
        self.choices().iter().position(|c| *c == want)
    }

    /// The change that picks `choice` for fan `fan`; `None` when it is
    /// not read or nothing would change.
    pub fn choose(&self, fan: u8, choice: FanChoice) -> Option<FansEdit> {
        let p = self.params?;
        let now = self.setting(fan)?;
        let setting = match (p.kind, choice) {
            (_, FanChoice::Preset(id)) => FanSetting::Preset(id),
            (FanKind::CoolingPad, FanChoice::Off) => FanSetting::Off,
            // A slot keeps the speed the slider shows.
            (FanKind::CoolingPad, FanChoice::Slot(i)) if (i as usize) < PAD_SLOTS.len() => {
                FanSetting::Slot {
                    slot: i,
                    rpm: self.slider_value(fan) as u16,
                }
            }
            (FanKind::Pwm, FanChoice::Manual) => match now {
                FanSetting::Duty(_) => now,
                _ => FanSetting::Duty(DEFAULT_DUTY),
            },
            (FanKind::CoreX, FanChoice::Manual) => match now {
                FanSetting::Rpm(_) => now,
                _ => FanSetting::Rpm(self.manual_rpm(fan)?),
            },
            _ => return None,
        };
        (setting != now).then_some(FansEdit { fan, setting })
    }

    /// The Core X's first fixed speed: the measured one, on a step within
    /// the range, else the top of the range.
    fn manual_rpm(&self, fan: u8) -> Option<u16> {
        let r = self.range?;
        Some(match self.speed(fan) {
            Some(rpm) if rpm > 0 => round_to(rpm as i32, COREX_RPM_STEP, r),
            _ => r.max,
        })
    }

    /// The slider of fan `fan`: the duty cycle, the cooling pad slot's
    /// speed or the Core X's fixed speed. `None` when the fan has none.
    pub fn scale(&self) -> Option<Scale> {
        let span = |r: Span<u16>, step: u16| Scale {
            min: r.min as i32,
            max: r.max as i32,
            step: step as i32,
            log: false,
        };
        match self.kind()? {
            FanKind::Pwm => Some(Scale::linear(0, 100)),
            FanKind::CoolingPad => Some(span(PAD_RPM, PAD_RPM_STEP)),
            FanKind::CoreX => self.range.map(|r| span(r, COREX_RPM_STEP)),
        }
    }

    /// Whether fan `fan`'s slider is live: in manual mode, or on one of
    /// the cooling pad's slots.
    pub fn slider_live(&self, fan: u8) -> bool {
        matches!(
            self.setting(fan),
            Some(FanSetting::Duty(_) | FanSetting::Rpm(_) | FanSetting::Slot { .. })
        ) && self.scale().is_some()
    }

    /// What fan `fan`'s slider shows: its value, or where it would start.
    pub fn slider_value(&self, fan: u8) -> i32 {
        let Some(scale) = self.scale() else {
            return 0;
        };
        let v = match self.setting(fan) {
            Some(FanSetting::Duty(p)) => p as i32,
            Some(FanSetting::Rpm(r) | FanSetting::Slot { rpm: r, .. }) => r as i32,
            _ => match self.kind() {
                Some(FanKind::Pwm) => DEFAULT_DUTY as i32,
                _ => scale.max,
            },
        };
        v.clamp(scale.min, scale.max)
    }

    /// The change a slider or typed number `n` makes to fan `fan`: the
    /// cooling pad's speeds go to the nearest step. `None` when the
    /// slider is not live.
    pub fn slide(&self, fan: u8, n: i32) -> Option<FansEdit> {
        if !self.slider_live(fan) {
            return None;
        }
        let scale = self.scale()?;
        let n = n.clamp(scale.min, scale.max);
        let span = Span::new(scale.min as u16, scale.max as u16);
        let setting = match self.setting(fan)? {
            FanSetting::Duty(_) => FanSetting::Duty(n as u8),
            FanSetting::Rpm(_) => FanSetting::Rpm(n as u16),
            FanSetting::Slot { slot, .. } => FanSetting::Slot {
                slot,
                rpm: round_to(n, PAD_RPM_STEP, span),
            },
            _ => return None,
        };
        Some(FansEdit { fan, setting })
    }
}

/// `n` on the nearest multiple of `step` within `r`.
fn round_to(n: i32, step: u16, r: Span<u16>) -> u16 {
    let step = step as i32;
    let stepped = (n + step / 2).div_euclid(step) * step;
    // A range whose ends are off the steps keeps its ends.
    stepped.clamp(r.min as i32, r.max as i32) as u16
}

/// One fan's new setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FansEdit {
    pub fan: u8,
    pub setting: FanSetting,
}

impl FansEdit {
    /// The setting it changes: `rzproto::cap::fans` keys each fan by id.
    pub fn key(&self) -> SettingKey {
        SettingKey::new(CapKind::Fans, self.fan as u32)
    }
}

impl Edit for FansEdit {
    type Target = FansView;

    fn apply(&self, v: &mut FansView) {
        if let Some(s) = v
            .rows
            .iter_mut()
            .find(|r| r.fan == self.fan)
            .and_then(|r| r.setting.as_mut())
        {
            *s = self.setting;
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &FansView) -> FansEdit {
        FansEdit {
            fan: self.fan,
            setting: v.setting(self.fan).unwrap_or(self.setting),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn view(pid: u16) -> FansView {
        let info = rzproto::catalog::by_pid(pid).unwrap();
        FansView::new(info.caps.iter().find(|c| c.kind() == CapKind::Fans))
    }

    /// The PWM controller with fan 1 on quiet and fan 2 at 30 %.
    fn pwm() -> FansView {
        let mut v = view(0x0f3c);
        v.rows[0].setting = Some(FanSetting::Preset(5));
        v.rows[1].setting = Some(FanSetting::Duty(30));
        v
    }

    fn pad(setting: FanSetting) -> FansView {
        let mut v = view(0x0f43);
        v.rows[0].setting = Some(setting);
        v
    }

    fn corex() -> FansView {
        let mut v = view(0x0f51);
        v.rows[0].setting = Some(FanSetting::Preset(0));
        v.speeds = Some(vec![FanSpeed { fan: 6, rpm: 1234 }]);
        v
    }

    #[test]
    fn rows_follow_the_entry_and_hide_until_read() {
        let v = view(0x0f3c);
        assert_eq!(v.rows.len(), 8);
        assert_eq!(v.rows[0].fan, 5);
        assert!(!v.any_read());
        assert!(pwm().any_read());
        assert!(FansView::new(None).choices().is_empty());
    }

    #[test]
    fn pwm_presets_and_duty() {
        let v = pwm();
        assert_eq!(
            v.choices(),
            [
                FanChoice::Preset(5),
                FanChoice::Preset(6),
                FanChoice::Preset(7),
                FanChoice::Manual
            ]
        );
        assert_eq!(v.selected(FanSetting::Preset(5)), Some(0));
        assert_eq!(v.selected(FanSetting::Duty(30)), Some(3));
        assert_eq!(
            v.choose(5, FanChoice::Manual),
            Some(FansEdit {
                fan: 5,
                setting: FanSetting::Duty(DEFAULT_DUTY)
            })
        );
        // Already manual: nothing to do.
        assert_eq!(v.choose(6, FanChoice::Manual), None);
        assert_eq!(v.choose(5, FanChoice::Preset(5)), None);
        // An unread fan takes no change.
        assert_eq!(v.choose(7, FanChoice::Preset(6)), None);
        assert!(!v.slider_live(5) && v.slider_live(6));
        assert_eq!(v.slider_value(5), DEFAULT_DUTY as i32);
        assert_eq!(v.slider_value(6), 30);
        assert_eq!(v.slide(5, 80), None);
        assert_eq!(
            v.slide(6, 80),
            Some(FansEdit {
                fan: 6,
                setting: FanSetting::Duty(80)
            })
        );
    }

    #[test]
    fn cooling_pad_slots_and_speed() {
        let v = pad(FanSetting::Slot { slot: 1, rpm: 2200 });
        assert_eq!(
            v.choices(),
            [
                FanChoice::Off,
                FanChoice::Slot(0),
                FanChoice::Slot(1),
                FanChoice::Slot(2)
            ]
        );
        assert_eq!(v.selected(v.setting(5).unwrap()), Some(2));
        // Another slot keeps the current speed.
        assert_eq!(
            v.choose(5, FanChoice::Slot(0)),
            Some(FansEdit {
                fan: 5,
                setting: FanSetting::Slot { slot: 0, rpm: 2200 }
            })
        );
        // From off, a slot starts at the top of the range.
        assert_eq!(
            pad(FanSetting::Off).choose(5, FanChoice::Slot(2)),
            Some(FansEdit {
                fan: 5,
                setting: FanSetting::Slot { slot: 2, rpm: 2700 }
            })
        );
        assert_eq!(
            v.choose(5, FanChoice::Off).map(|e| e.setting),
            Some(FanSetting::Off)
        );
        let s = v.scale().unwrap();
        assert_eq!((s.min, s.max, s.step), (500, 2700, 50));
        // Typed speeds go to the nearest step, within the range.
        assert_eq!(
            v.slide(5, 123).map(|e| e.setting),
            Some(FanSetting::Slot { slot: 1, rpm: 500 })
        );
        assert_eq!(
            v.slide(5, 1234).map(|e| e.setting),
            Some(FanSetting::Slot { slot: 1, rpm: 1250 })
        );
        assert_eq!(
            v.slide(5, 1830).map(|e| e.setting),
            Some(FanSetting::Slot { slot: 1, rpm: 1850 })
        );
        assert_eq!(
            v.slide(5, 9000).map(|e| e.setting),
            Some(FanSetting::Slot { slot: 1, rpm: 2700 })
        );
        // Smart modes are shown, not selected; the slider waits.
        let smart = pad(FanSetting::Other(4));
        assert_eq!(smart.selected(FanSetting::Other(4)), None);
        assert!(!smart.slider_live(5));
        assert!(!pad(FanSetting::Off).slider_live(5));
    }

    #[test]
    fn a_slow_pad_keeps_its_speed_across_slots_and_undo() {
        // A speed read from the pad inside rzproto's limits is never
        // moved: not by a slot change, not by its undo.
        let mut v = pad(FanSetting::Slot { slot: 0, rpm: 1000 });
        assert_eq!(v.slider_value(5), 1000);
        let mut h = History::<FansEdit>::default();
        let e = v.choose(5, FanChoice::Slot(2)).unwrap();
        assert_eq!(e.setting, FanSetting::Slot { slot: 2, rpm: 1000 });
        let w = h.apply(&mut v, e).unwrap();
        assert_eq!(w.before.setting, FanSetting::Slot { slot: 0, rpm: 1000 });
        let p = v.params.unwrap();
        assert!(rzproto::cap::fans::check(&p, w.before.setting).is_ok());
        h.undo(&mut v);
        assert_eq!(v.setting(5), Some(FanSetting::Slot { slot: 0, rpm: 1000 }));
    }

    #[test]
    fn corex_needs_its_range_for_a_fixed_speed() {
        let mut v = corex();
        assert_eq!(v.choices(), [FanChoice::Preset(0)]);
        assert_eq!(v.scale(), None);
        assert_eq!(v.choose(6, FanChoice::Manual), None);
        v.range = Some(Span::new(800, 2400));
        assert_eq!(v.choices(), [FanChoice::Preset(0), FanChoice::Manual]);
        // From the measured speed, on a step.
        assert_eq!(
            v.choose(6, FanChoice::Manual).map(|e| e.setting),
            Some(FanSetting::Rpm(1200))
        );
        v.speeds = None;
        assert_eq!(
            v.choose(6, FanChoice::Manual).map(|e| e.setting),
            Some(FanSetting::Rpm(2400))
        );
        v.rows[0].setting = Some(FanSetting::Rpm(1500));
        assert_eq!(v.selected(FanSetting::Rpm(1500)), Some(1));
        assert!(v.slider_live(6));
        assert_eq!(v.slider_value(6), 1500);
        assert_eq!(
            v.slide(6, 1730).map(|e| e.setting),
            Some(FanSetting::Rpm(1730))
        );
    }

    #[test]
    fn edits_apply_and_undo() {
        let mut v = pwm();
        let mut h = History::<FansEdit>::default();
        let e = v.choose(5, FanChoice::Preset(7)).unwrap();
        assert_eq!(e.key(), SettingKey::new(CapKind::Fans, 5));
        let w = h.apply(&mut v, e).unwrap();
        assert_eq!(w.before.setting, FanSetting::Preset(5));
        assert_eq!(v.setting(5), Some(FanSetting::Preset(7)));
        h.undo(&mut v).unwrap();
        assert_eq!(v.setting(5), Some(FanSetting::Preset(5)));
        // An unread fan stays unread.
        let unread = FansEdit {
            fan: 9,
            setting: FanSetting::Duty(10),
        };
        assert!(h.apply(&mut v, unread).is_none());
        assert_eq!(v.setting(9), None);
    }
}
