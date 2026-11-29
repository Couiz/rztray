//! Laptop fans and performance modes ([`Cap::Thermal`]): the performance
//! mode, automatic or fixed fan speed, the custom mode's CPU and GPU
//! levels and the GPU mode. The measured fan speed is read with the rest
//! of the page and shown as it was then; nothing reads it again in the
//! background.
//!
//! Every laptop is untested (docs/devices.md, "Untested devices"), so each setting shows
//! only once its read succeeded.

use rzproto::cap::thermal::{
    mode, CustomLevels, FanControl, FanMode, FanSpeed, GpuMode, Params, Perf, RPM_STEP,
};
use rzproto::catalog::Cap;
use rzproto::{CapKind, SettingKey};

use super::{Edit, Scale};

/// The fans and performance modes as the window shows them. A value is
/// `None` until read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThermalView {
    /// The entry's modes, fan speed range and options; `None` without
    /// [`Cap::Thermal`].
    pub params: Option<Params>,
    /// Each fan's performance mode and whether it runs at a fixed speed.
    pub perf: Option<Perf>,
    /// The fixed speed of each fan, used while it is under manual control.
    pub targets: Option<Vec<FanSpeed>>,
    /// The measured speed of each fan, when the page was read. Read only.
    pub speeds: Option<Vec<FanSpeed>>,
    pub levels: Option<CustomLevels>,
    pub gpu: Option<GpuMode>,
}

impl ThermalView {
    /// Nothing read yet, with the parameters of `cap`.
    pub fn new(cap: Option<&Cap>) -> ThermalView {
        ThermalView {
            params: cap.and_then(Params::of),
            ..ThermalView::default()
        }
    }

    /// Whether any of it was read.
    pub fn any_read(&self) -> bool {
        self.perf.is_some()
            || self.targets.is_some()
            || self.speeds.is_some()
            || self.levels.is_some()
            || self.gpu.is_some()
    }

    /// The performance mode, when every fan is in the same one.
    pub fn mode(&self) -> Option<u8> {
        self.perf.as_ref()?.mode()
    }

    /// Whether the fans run at a fixed speed, when they all agree.
    pub fn manual(&self) -> Option<bool> {
        self.perf.as_ref()?.manual()
    }

    /// Whether the laptop is in the custom mode, where the CPU and GPU
    /// levels apply.
    pub fn custom(&self) -> bool {
        self.mode() == Some(mode::CUSTOM)
    }

    /// The fixed fan speed: the first fan's (they are set together).
    pub fn rpm(&self) -> Option<u16> {
        self.targets.as_ref()?.first().map(|f| f.rpm)
    }

    /// The fixed speed's slider, in steps of [`RPM_STEP`].
    pub fn rpm_scale(&self) -> Option<Scale> {
        let r = self.params?.rpm;
        Some(Scale {
            min: r.min as i32,
            max: r.max as i32,
            step: RPM_STEP as i32,
            log: false,
        })
    }

    /// A typed speed on the nearest step within the entry's range.
    pub fn round_rpm(&self, n: i32) -> Option<u16> {
        let s = self.rpm_scale()?;
        let stepped = (n + s.step / 2).div_euclid(s.step) * s.step;
        Some(stepped.clamp(s.min, s.max) as u16)
    }

    /// The fans' state as one edit: [`ThermalEdit::Fans`] while every fan
    /// has the same mode and control (and, when fixed, the same speed),
    /// else [`ThermalEdit::Mixed`], which no edit made in the window
    /// equals. `fallback` before the mode was read.
    fn fans(&self, fallback: &ThermalEdit) -> ThermalEdit {
        let Some(p) = self.perf.as_ref().filter(|p| !p.fans.is_empty()) else {
            return fallback.clone();
        };
        let rpms_differ = self
            .targets
            .as_ref()
            .and_then(|t| t.first().map(|f| t.iter().any(|g| g.rpm != f.rpm)))
            .unwrap_or(false);
        let (Some(mode), Some(manual)) = (p.mode(), p.manual()) else {
            return self.mixed();
        };
        if manual && rpms_differ {
            return self.mixed();
        }
        let control = if manual {
            let rpm = self.rpm().or(match fallback {
                ThermalEdit::Fans {
                    control: FanControl::Manual(r),
                    ..
                } => Some(*r),
                _ => None,
            });
            FanControl::Manual(rpm.unwrap_or(0))
        } else {
            FanControl::Auto
        };
        ThermalEdit::Fans { mode, control }
    }

    /// Each fan's mode, control and fixed speed as they are now.
    fn mixed(&self) -> ThermalEdit {
        ThermalEdit::Mixed {
            fans: self.perf.as_ref().map_or_else(Vec::new, |p| p.fans.clone()),
            targets: self.targets.clone(),
        }
    }

    /// Switches to performance mode `id`, with the fans automatic (what
    /// Synapse does on a mode change); `None` before the mode was read.
    pub fn set_mode(&self, id: u8) -> Option<ThermalEdit> {
        self.perf.as_ref()?;
        Some(ThermalEdit::Fans {
            mode: id,
            control: FanControl::Auto,
        })
    }

    /// Changes how the fans run, keeping the mode; `None` before the mode
    /// was read.
    pub fn set_control(&self, control: FanControl) -> Option<ThermalEdit> {
        let f = self.perf.as_ref()?.fans.first()?;
        Some(ThermalEdit::Fans {
            mode: f.mode,
            control,
        })
    }

    /// Fixed speed on or off. On starts at the speed last set (or the
    /// slowest the entry allows); `None` before the speeds were read.
    /// Fans that disagree show the switch off, so it turns them all on.
    pub fn toggle_manual(&self) -> Option<ThermalEdit> {
        self.perf.as_ref()?.fans.first()?;
        if self.manual() == Some(true) {
            return self.set_control(FanControl::Auto);
        }
        let range = self.params?.rpm;
        let rpm = self
            .rpm()
            .filter(|r| range.contains(*r) && r.is_multiple_of(RPM_STEP))
            .unwrap_or(range.min);
        self.targets.as_ref()?;
        self.set_control(FanControl::Manual(rpm))
    }
}

/// One change to the fans or the performance mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThermalEdit {
    /// Every fan's mode and control together, so undo brings back both. A
    /// mode change on its own runs the fans automatically.
    Fans {
        mode: u8,
        control: FanControl,
    },
    /// Fans that differ in mode, control or fixed speed, as read: only
    /// ever the value an edit replaces. The window sets every fan
    /// together, so writing it back (an undo) is refused and the fans
    /// stay as the edit left them.
    Mixed {
        fans: Vec<FanMode>,
        targets: Option<Vec<FanSpeed>>,
    },
    /// The custom mode's CPU and GPU levels.
    Levels(CustomLevels),
    Gpu(GpuMode),
}

impl ThermalEdit {
    /// The setting, with rzproto's selectors: 0 the mode and fan control,
    /// 2 the custom levels, 3 the GPU mode.
    pub fn key(&self) -> SettingKey {
        SettingKey::new(
            CapKind::Thermal,
            match self {
                ThermalEdit::Fans { .. } | ThermalEdit::Mixed { .. } => 0,
                ThermalEdit::Levels(_) => 2,
                ThermalEdit::Gpu(_) => 3,
            },
        )
    }
}

impl Edit for ThermalEdit {
    type Target = ThermalView;

    fn apply(&self, v: &mut ThermalView) {
        match *self {
            ThermalEdit::Mixed {
                ref fans,
                ref targets,
            } => {
                if let Some(p) = v.perf.as_mut() {
                    p.fans.clone_from(fans);
                }
                if let (Some(now), Some(t)) = (v.targets.as_mut(), targets) {
                    now.clone_from(t);
                }
            }
            ThermalEdit::Fans { mode, control } => {
                let Some(p) = v.perf.as_mut() else { return };
                for f in &mut p.fans {
                    f.mode = mode;
                    f.manual = matches!(control, FanControl::Manual(_));
                }
                if let (FanControl::Manual(rpm), Some(t)) = (control, v.targets.as_mut()) {
                    for f in t {
                        f.rpm = rpm;
                    }
                }
            }
            ThermalEdit::Levels(l) => {
                if let Some(now) = v.levels.as_mut() {
                    *now = l;
                }
            }
            ThermalEdit::Gpu(g) => {
                if let Some(now) = v.gpu.as_mut() {
                    *now = g;
                }
            }
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &ThermalView) -> ThermalEdit {
        match self {
            ThermalEdit::Fans { .. } | ThermalEdit::Mixed { .. } => v.fans(self),
            ThermalEdit::Levels(_) => v.levels.map_or_else(|| self.clone(), ThermalEdit::Levels),
            ThermalEdit::Gpu(_) => v.gpu.map_or_else(|| self.clone(), ThermalEdit::Gpu),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::cap::thermal::{FanMode, Level};

    /// A laptop with the custom levels and the GPU switch.
    fn blade() -> &'static rzproto::DeviceInfo {
        rzproto::catalog::all()
            .find(|i| matches!(i.caps.iter().find_map(Params::of), Some(p) if p.custom_levels && p.gpu_mode))
            .expect("the laptops table has such a laptop")
    }

    fn read() -> ThermalView {
        let info = blade();
        let mut v = ThermalView::new(info.caps.iter().find(|c| c.kind() == CapKind::Thermal));
        let fans = |mode, manual| Perf {
            fans: [1, 2].map(|fan| FanMode { fan, mode, manual }).to_vec(),
        };
        v.perf = Some(fans(mode::BALANCED, false));
        v.targets = Some(vec![
            FanSpeed { fan: 1, rpm: 0 },
            FanSpeed { fan: 2, rpm: 0 },
        ]);
        v.levels = Some(CustomLevels {
            cpu: Level::Medium,
            gpu: Level::High,
        });
        v.gpu = Some(GpuMode::Optimus);
        v
    }

    #[test]
    fn a_new_view_has_the_entry_but_nothing_read() {
        let v = ThermalView::new(blade().caps.iter().find(|c| c.kind() == CapKind::Thermal));
        assert!(v.params.is_some() && !v.any_read());
        assert_eq!(v.mode(), None);
        assert_eq!(v.set_mode(mode::CUSTOM), None, "mode not read");
        assert_eq!(v.toggle_manual(), None);
        assert!(ThermalView::new(None).params.is_none());
    }

    #[test]
    fn a_mode_change_runs_the_fans_automatically_and_undoes_both() {
        let mut v = read();
        let mut h = History::<ThermalEdit>::default();
        let manual = v.toggle_manual().unwrap();
        let min = v.params.unwrap().rpm.min;
        assert_eq!(
            manual,
            ThermalEdit::Fans {
                mode: mode::BALANCED,
                control: FanControl::Manual(min),
            },
            "an unset speed starts at the slowest allowed"
        );
        h.apply(&mut v, manual.clone());
        assert_eq!(v.manual(), Some(true));
        assert_eq!(v.rpm(), Some(min));
        let custom = v.set_mode(mode::CUSTOM).unwrap();
        let w = h.apply(&mut v, custom).unwrap();
        assert_eq!(w.before, manual);
        assert!(v.custom());
        assert_eq!(v.manual(), Some(false));
        // Undo brings back the mode and the fixed speed.
        assert_eq!(h.undo(&mut v).map(|w| w.change), Some(manual.clone()));
        assert_eq!((v.mode(), v.manual()), (Some(mode::BALANCED), Some(true)));
        assert_eq!(
            v.toggle_manual(),
            Some(ThermalEdit::Fans {
                mode: mode::BALANCED,
                control: FanControl::Auto
            })
        );
        assert_eq!(h.apply(&mut v, manual), None, "no-op");
    }

    /// Fan 1 in `a` and fan 2 in `b`.
    fn split(v: &mut ThermalView, a: (u8, bool), b: (u8, bool)) {
        v.perf = Some(Perf {
            fans: vec![
                FanMode {
                    fan: 1,
                    mode: a.0,
                    manual: a.1,
                },
                FanMode {
                    fan: 2,
                    mode: b.0,
                    manual: b.1,
                },
            ],
        });
    }

    #[test]
    fn fans_in_different_modes_can_all_be_put_in_one() {
        let mut v = read();
        split(&mut v, (mode::BALANCED, false), (mode::GAMING, false));
        let mixed = v.clone();
        assert_eq!(v.mode(), None);
        let mut h = History::<ThermalEdit>::default();
        // Fan 1 is already balanced, but fan 2 is not: it is a change.
        let balanced = v.set_mode(mode::BALANCED).unwrap();
        let w = h.apply(&mut v, balanced).expect("not a no-op");
        assert!(matches!(w.before, ThermalEdit::Mixed { .. }));
        assert_eq!((v.mode(), v.manual()), (Some(mode::BALANCED), Some(false)));
        // Undo brings back each fan's own mode.
        let u = h.undo(&mut v).unwrap();
        assert_eq!(u.change, w.before);
        assert_eq!(v, mixed);
        // The refused write shows the fans as they were left.
        u.failed(&mut v);
        assert_eq!((v.mode(), v.manual()), (Some(mode::BALANCED), Some(false)));
    }

    #[test]
    fn fans_with_different_controls_can_be_made_automatic() {
        let mut v = read();
        split(&mut v, (mode::BALANCED, false), (mode::BALANCED, true));
        assert_eq!((v.mode(), v.manual()), (Some(mode::BALANCED), None));
        let mut h = History::<ThermalEdit>::default();
        let auto = v.set_mode(mode::BALANCED).unwrap();
        assert!(h.apply(&mut v, auto).is_some(), "not a no-op");
        assert_eq!(v.manual(), Some(false));
        // The switch shows off while they disagree, so it turns them on.
        split(&mut v, (mode::BALANCED, true), (mode::BALANCED, false));
        let on = v.toggle_manual().unwrap();
        assert!(matches!(
            on,
            ThermalEdit::Fans {
                control: FanControl::Manual(_),
                ..
            }
        ));
        assert!(h.apply(&mut v, on).is_some());
        assert_eq!(v.manual(), Some(true));
    }

    #[test]
    fn fixed_speeds_that_differ_are_not_one_speed() {
        let mut v = read();
        split(&mut v, (mode::BALANCED, true), (mode::BALANCED, true));
        let r = v.params.unwrap().rpm;
        v.targets = Some(vec![
            FanSpeed { fan: 1, rpm: r.min },
            FanSpeed {
                fan: 2,
                rpm: r.min + RPM_STEP,
            },
        ]);
        let mut h = History::<ThermalEdit>::default();
        let same = v.set_control(FanControl::Manual(r.min)).unwrap();
        assert!(h.apply(&mut v, same).is_some(), "fan 2 changes");
        assert_eq!(
            v.targets
                .as_ref()
                .unwrap()
                .iter()
                .map(|f| f.rpm)
                .collect::<Vec<_>>(),
            [r.min, r.min]
        );
    }

    #[test]
    fn speeds_round_to_the_entry() {
        let v = read();
        let r = v.params.unwrap().rpm;
        assert_eq!(v.round_rpm(r.min as i32 + 49), Some(r.min));
        assert_eq!(v.round_rpm(r.min as i32 + 50), Some(r.min + 100));
        assert_eq!(v.round_rpm(0), Some(r.min), "clamped");
        assert_eq!(v.round_rpm(99_999), Some(r.max));
        assert_eq!(v.rpm_scale().unwrap().step, 100);
    }

    #[test]
    fn levels_and_gpu() {
        let mut v = read();
        let mut h = History::<ThermalEdit>::default();
        let l = CustomLevels {
            cpu: Level::Extreme,
            gpu: Level::Low,
        };
        h.apply(&mut v, ThermalEdit::Levels(l));
        h.apply(&mut v, ThermalEdit::Gpu(GpuMode::Dgpu));
        assert_eq!((v.levels, v.gpu), (Some(l), Some(GpuMode::Dgpu)));
        h.undo(&mut v);
        h.undo(&mut v);
        assert_eq!(v, read());
        assert_eq!(ThermalEdit::Gpu(GpuMode::Dgpu).key().sel, 3);
        assert_eq!(ThermalEdit::Levels(l).key().sel, 2);
        assert_eq!(
            v.set_mode(1).unwrap().key(),
            SettingKey::of(CapKind::Thermal)
        );
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = ThermalView::new(blade().caps.iter().find(|c| c.kind() == CapKind::Thermal));
        let before = v.clone();
        let mut h = History::<ThermalEdit>::default();
        for e in [
            ThermalEdit::Fans {
                mode: mode::CUSTOM,
                control: FanControl::Auto,
            },
            ThermalEdit::Levels(CustomLevels {
                cpu: Level::Low,
                gpu: Level::Low,
            }),
            ThermalEdit::Gpu(GpuMode::Dgpu),
        ] {
            assert_eq!(h.apply(&mut v, e.clone()), None, "{e:?}");
        }
        assert_eq!(v, before);
    }
}
