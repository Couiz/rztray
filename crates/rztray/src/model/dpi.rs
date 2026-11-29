//! DPI ([`Cap::Dpi`]): the stage table, the limits the entry gives, and
//! stage editing.
//!
//! An entry with one DPI value (`DpiCmd::Single0405`) reads as a table of
//! one stage, and its limits allow one stage; the window shows it as one
//! DPI, without stages ([`DpiLimits::single`]).

use rzproto::catalog::{Cap, DpiCmd};
use rzproto::{CapKind, Dpi, DpiStages, SettingKey};

use super::{Edit, Scale};

/// What the entry allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DpiLimits {
    pub min: u16,
    pub max: u16,
    /// What the device accepts: values are multiples of it.
    pub step: u16,
    /// Whether X and Y can differ.
    pub xy: bool,
    /// The most stages the table holds.
    pub stages: u8,
    /// One DPI value (`04/05`) rather than a stage table (`04/06`).
    pub single: bool,
}

/// The finest step a DPI slider moves in; typed values may be finer.
const SLIDER_STEP: u16 = 50;

impl DpiLimits {
    /// The limits of a [`Cap::Dpi`]; `None` for other capabilities.
    pub fn of(cap: &Cap) -> Option<DpiLimits> {
        match *cap {
            Cap::Dpi {
                min,
                max,
                step,
                xy,
                stages,
                cmd,
            } => {
                let single = cmd == DpiCmd::Single0405;
                Some(DpiLimits {
                    min,
                    max,
                    step: step.max(1),
                    xy,
                    stages: if single { 1 } else { stages.max(1) },
                    single,
                })
            }
            _ => None,
        }
    }

    /// The slider: logarithmic, moving in the smallest multiple of the
    /// device's step that is at least 50 (50 on the Viper V4 Pro, which
    /// takes any value).
    pub fn scale(&self) -> Scale {
        let step = self.step.max(1);
        Scale {
            min: self.min as i32,
            max: self.max as i32,
            step: SLIDER_STEP.div_ceil(step) as i32 * step as i32,
            log: true,
        }
    }

    /// Whether a typed value can be written: within the range, and a
    /// whole number of steps from the minimum, as rzproto checks it.
    pub fn allows(&self, v: u16) -> bool {
        (self.min..=self.max).contains(&v) && (v - self.min).is_multiple_of(self.step.max(1))
    }
}

/// The DPI as the window shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DpiView {
    /// `None` when the entry has no DPI setting.
    pub limits: Option<DpiLimits>,
    /// `None` until read.
    pub stages: Option<DpiStages>,
}

/// One DPI change.
#[derive(Clone, Debug, PartialEq)]
pub enum DpiEdit {
    /// The whole table, with the active stage.
    Stages(DpiStages),
}

impl DpiEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(CapKind::Dpi)
    }
}

impl Edit for DpiEdit {
    type Target = DpiView;

    fn apply(&self, v: &mut DpiView) {
        let DpiEdit::Stages(t) = self;
        if let Some(s) = v.stages.as_mut() {
            *s = t.clone();
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &DpiView) -> DpiEdit {
        let DpiEdit::Stages(t) = self;
        DpiEdit::Stages(v.stages.as_ref().unwrap_or(t).clone())
    }
}

/// A clutch DPI with X set to `n`. Y follows when it was the same as X,
/// and otherwise keeps its own value.
pub fn clutch_x(x: u16, y: u16, n: u16) -> (u16, u16) {
    (n, if x == y { n } else { y })
}

/// A stage table with one stage added at the end (or `None` when full):
/// double the last one, or 800 in an empty table, within the limits. The
/// active stage stays the same (stage 1 if there was none), so adding a
/// stage never changes the DPI in use.
pub fn add_stage(t: &DpiStages, limits: &DpiLimits) -> Option<DpiStages> {
    if t.stages.len() >= limits.stages as usize {
        return None;
    }
    let mut t = t.clone();
    let fit = |v: u16| v.clamp(limits.min, limits.max);
    let next = match t.stages.last() {
        Some(d) => Dpi {
            x: fit(d.x.saturating_mul(2)),
            y: fit(d.y.saturating_mul(2)),
        },
        None => Dpi {
            x: fit(800),
            y: fit(800),
        },
    };
    t.stages.push(next);
    t.active = t.active.max(1);
    Some(t)
}

/// A stage table without stage `i` (or `None` if it is the last one left),
/// keeping the same stage active where it can.
pub fn remove_stage(t: &DpiStages, i: usize) -> Option<DpiStages> {
    if t.stages.len() <= 1 || i >= t.stages.len() {
        return None;
    }
    let mut t = t.clone();
    t.stages.remove(i);
    let active = t.active as usize;
    t.active = if active > i + 1 {
        active - 1
    } else {
        active.min(t.stages.len())
    }
    .max(1) as u8;
    Some(t)
}

/// Whether any stage has an X different from its Y. The window then shows
/// separate X and Y, so a Y of its own is never hidden and overwritten.
pub fn xy_differ(t: &DpiStages) -> bool {
    t.stages.iter().any(|d| d.x != d.y)
}

/// The index of the active stage in `t.stages`, clamped into the table.
pub fn active_index(t: &DpiStages) -> usize {
    (t.active.max(1) as usize - 1).min(t.stages.len().saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{self, History};
    use rzproto::catalog::DpiCmd;

    fn viper() -> DpiLimits {
        let info = rzproto::catalog::by_pid(rzproto::PID_WIRED).unwrap();
        info.caps.iter().find_map(DpiLimits::of).unwrap()
    }

    fn table() -> DpiStages {
        DpiStages {
            active: 2,
            stages: vec![Dpi { x: 400, y: 400 }, Dpi { x: 800, y: 800 }],
        }
    }

    fn view() -> DpiView {
        DpiView {
            limits: Some(viper()),
            stages: Some(table()),
        }
    }

    #[test]
    fn verified_limits_give_todays_slider() {
        let l = viper();
        assert_eq!(l.scale(), Scale::DPI);
        assert_eq!(l.stages as usize, rzproto::MAX_DPI_STAGES);
        assert!(
            l.allows(825),
            "typed values need not be on the slider's steps"
        );
        assert!(!l.allows(50) && !l.allows(50_050));
        let coarse = DpiLimits {
            min: 200,
            max: 16_000,
            step: 100,
            xy: false,
            stages: 1,
            single: false,
        };
        assert_eq!(coarse.scale().step, 100);
        assert!(!coarse.allows(850) && coarse.allows(900));
        assert_eq!(DpiLimits { step: 30, ..coarse }.scale().step, 60);
        let single = Cap::Dpi {
            min: 100,
            max: 6400,
            step: 0,
            xy: false,
            stages: 0,
            cmd: DpiCmd::Single0405,
        };
        let l = DpiLimits::of(&single).unwrap();
        assert_eq!((l.step, l.stages), (1, 1), "never zero");
        assert!(l.single && !viper().single);
        assert_eq!(DpiLimits::of(&Cap::DynamicSensitivity), None);
    }

    fn limits_of(pid: u16) -> DpiLimits {
        let info = rzproto::catalog::by_pid(pid).unwrap();
        info.caps.iter().find_map(DpiLimits::of).unwrap()
    }

    #[test]
    fn untested_limits_come_from_the_entry() {
        // Razer Mamba Elite: one DPI value, 04/05.
        let l = limits_of(0x0046);
        assert!(l.single && l.xy);
        assert_eq!((l.min, l.max, l.step, l.stages), (100, 16_000, 50, 1));
        assert_eq!(l.scale().step, 50);
        assert!(l.allows(850) && !l.allows(825));
        // Every entry: a slider within its range, and stages only where
        // the entry keeps a table.
        for d in rzproto::catalog::all() {
            for cap in d.caps {
                let Some(l) = DpiLimits::of(cap) else {
                    continue;
                };
                let s = l.scale();
                assert!(s.min >= 1 && s.min < s.max, "{}", d.name);
                assert!((s.step as u16).is_multiple_of(l.step), "{}", d.name);
                for p in [0.0, 0.3, 0.5, 1.0] {
                    assert!(l.allows(s.value(p) as u16), "{} slider at {p}", d.name);
                }
                assert!(l.allows(l.min) && l.allows(l.min + l.step), "{}", d.name);
                assert!(!l.allows(l.min - 1) && !l.allows(l.max + 1), "{}", d.name);
                let Cap::Dpi { cmd, stages, .. } = *cap else {
                    unreachable!()
                };
                match cmd {
                    DpiCmd::Single0405 => assert_eq!((l.single, l.stages), (true, 1)),
                    DpiCmd::Stages0406 => {
                        assert_eq!((l.single, l.stages), (false, stages.max(1)))
                    }
                }
            }
        }
    }

    #[test]
    fn steps_count_from_the_minimum() {
        // As rzproto checks them: 250 is a step of 100 from 150.
        let l = DpiLimits {
            min: 150,
            max: 1000,
            step: 100,
            xy: false,
            stages: 1,
            single: true,
        };
        assert!(l.allows(250) && l.allows(150) && !l.allows(200));
    }

    #[test]
    fn undo_and_redo() {
        let mut v = view();
        let mut h = History::<DpiEdit>::default();
        assert_eq!(h.apply(&mut v, DpiEdit::Stages(table())), None, "no-op");
        let added = add_stage(&table(), &viper()).unwrap();
        let w = h.apply(&mut v, DpiEdit::Stages(added.clone())).unwrap();
        assert_eq!(w.before, DpiEdit::Stages(table()));
        assert_eq!(v.stages.as_ref(), Some(&added));
        h.undo(&mut v);
        assert_eq!(v.stages, Some(table()));
        h.redo(&mut v);
        assert_eq!(v.stages, Some(added));
    }

    #[test]
    fn unread_stages_change_nothing() {
        let mut v = DpiView {
            limits: Some(viper()),
            stages: None,
        };
        let mut h = History::<DpiEdit>::default();
        assert_eq!(h.apply(&mut v, DpiEdit::Stages(table())), None);
        assert_eq!(v.stages, None);
        // A failed write does not make an unread table appear.
        let w = model::Write {
            change: DpiEdit::Stages(table()),
            before: DpiEdit::Stages(add_stage(&table(), &viper()).unwrap()),
        };
        w.failed(&mut v);
        assert_eq!(v.stages, None);
    }

    #[test]
    fn stage_editing() {
        let l = viper();
        let t = table();
        let added = add_stage(&t, &l).unwrap();
        assert_eq!(added.stages.last(), Some(&Dpi { x: 1600, y: 1600 }));
        assert_eq!(added.active, 2, "adding keeps the active stage");
        let removed = remove_stage(&added, 0).unwrap();
        assert_eq!(removed.stages.len(), 2);
        assert_eq!(removed.active, 1, "the active stage moved down one");
        assert_eq!(removed.stages[0], Dpi { x: 800, y: 800 });
        let removed = remove_stage(&t, 1).unwrap();
        assert_eq!(removed.active, 1);
        assert!(remove_stage(&removed, 0).is_none(), "keeps one stage");
        assert!(remove_stage(&t, 2).is_none(), "no such stage");
        let mut full = t.clone();
        while let Some(n) = add_stage(&full, &l) {
            full = n;
        }
        assert_eq!(full.stages.len(), rzproto::MAX_DPI_STAGES);
        assert_eq!(full.active, t.active, "still the same stage at five");
        assert_eq!(full.stages.last(), Some(&Dpi { x: 6400, y: 6400 }));
        let empty = DpiStages {
            active: 0,
            stages: Vec::new(),
        };
        let first = add_stage(&empty, &l).unwrap();
        assert_eq!(first.stages, vec![Dpi { x: 800, y: 800 }]);
        assert_eq!(first.active, 1);
        assert_eq!(clutch_x(400, 600, 800), (800, 600));
        assert_eq!(clutch_x(400, 400, 800), (800, 800));
    }

    #[test]
    fn stages_stay_within_the_limits() {
        let l = DpiLimits {
            min: 1000,
            max: 3000,
            step: 1,
            xy: false,
            stages: 3,
            single: false,
        };
        let empty = DpiStages {
            active: 0,
            stages: Vec::new(),
        };
        let t = add_stage(&empty, &l).unwrap();
        assert_eq!(
            t.stages,
            vec![Dpi { x: 1000, y: 1000 }],
            "800 raised to the minimum"
        );
        let t = add_stage(&t, &l).unwrap();
        let t = add_stage(&t, &l).unwrap();
        assert_eq!(t.stages[2], Dpi { x: 3000, y: 3000 }, "doubling capped");
        assert_eq!(add_stage(&t, &l), None, "three at most");
    }

    #[test]
    fn active_stage_index() {
        let mut t = table();
        assert_eq!(active_index(&t), 1);
        t.active = 0;
        assert_eq!(active_index(&t), 0);
        t.active = 9;
        assert_eq!(active_index(&t), 1);
        assert!(!xy_differ(&t));
        t.stages[0].y = 500;
        assert!(xy_differ(&t));
    }
}
