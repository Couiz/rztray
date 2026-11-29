//! The sensor: tracking ([`Cap::Tracking`]), rotation ([`Cap::Rotation`])
//! and dynamic sensitivity ([`Cap::DynamicSensitivity`]).

use rzproto::catalog::{Cap, Span};
use rzproto::{CapKind, DynamicSensitivity, Rotation, SettingKey, Tracking};

use super::Edit;

/// The sensor settings as the window shows them. Each is `None` until
/// read (and stays so when the entry lacks it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SensorView {
    pub tracking: Option<Tracking>,
    pub rotation: Option<Rotation>,
    /// Degrees; `None` without [`Cap::Rotation`].
    pub rotation_range: Option<Span<i8>>,
    pub dynamic: Option<DynamicSensitivity>,
}

impl SensorView {
    /// Nothing read yet, with the rotation range of `caps`.
    pub fn new(caps: &[Cap]) -> SensorView {
        SensorView {
            rotation_range: caps.iter().find_map(|c| match c {
                Cap::Rotation { range } => Some(*range),
                _ => None,
            }),
            ..SensorView::default()
        }
    }
}

/// One sensor change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorEdit {
    Tracking(Tracking),
    Rotation(Rotation),
    Dynamic(DynamicSensitivity),
}

impl SensorEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(match self {
            SensorEdit::Tracking(_) => CapKind::Tracking,
            SensorEdit::Rotation(_) => CapKind::Rotation,
            SensorEdit::Dynamic(_) => CapKind::DynamicSensitivity,
        })
    }
}

/// Sets `slot` to `v` when it was read.
fn set<T: Copy>(slot: &mut Option<T>, v: T) {
    if let Some(s) = slot.as_mut() {
        *s = v;
    }
}

impl Edit for SensorEdit {
    type Target = SensorView;

    fn apply(&self, v: &mut SensorView) {
        match *self {
            SensorEdit::Tracking(t) => set(&mut v.tracking, t),
            SensorEdit::Rotation(r) => set(&mut v.rotation, r),
            SensorEdit::Dynamic(d) => set(&mut v.dynamic, d),
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &SensorView) -> SensorEdit {
        match *self {
            SensorEdit::Tracking(t) => SensorEdit::Tracking(v.tracking.unwrap_or(t)),
            SensorEdit::Rotation(r) => SensorEdit::Rotation(v.rotation.unwrap_or(r)),
            SensorEdit::Dynamic(d) => SensorEdit::Dynamic(v.dynamic.unwrap_or(d)),
        }
    }
}

/// The landing distance kept below `lift_off`.
pub fn landing_below(lift_off: u8, landing: u8) -> u8 {
    landing.clamp(1, lift_off.saturating_sub(1).max(1))
}

/// The tracking distances to return to when switching between symmetric
/// and asymmetric tracking. The window keeps one per device, across reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiftMemory {
    /// The symmetric distance.
    pub distance: u8,
    /// Lift-off and landing.
    pub lift: (u8, u8),
}

impl Default for LiftMemory {
    fn default() -> Self {
        LiftMemory {
            distance: 2,
            lift: (3, 2),
        }
    }
}

impl LiftMemory {
    /// Remembers the distances of `t`, read or written.
    pub fn remember(&mut self, t: &Tracking) {
        match *t {
            Tracking::Symmetric { distance } => self.distance = distance,
            Tracking::Asymmetric { lift_off, landing } => self.lift = (lift_off, landing),
            Tracking::Disabled | Tracking::Other { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{History, Write};

    fn view() -> SensorView {
        let info = rzproto::catalog::by_pid(rzproto::PID_WIRED).unwrap();
        SensorView {
            tracking: Some(Tracking::Symmetric { distance: 2 }),
            rotation: Some(Rotation {
                enabled: false,
                degrees: 0,
            }),
            dynamic: Some(DynamicSensitivity::Off),
            ..SensorView::new(info.caps)
        }
    }

    #[test]
    fn rotation_range_comes_from_the_entry() {
        let v = view();
        let r = rzproto::ROTATION_RANGE;
        assert_eq!(v.rotation_range, Some(Span::new(*r.start(), *r.end())));
        assert_eq!(SensorView::new(&[]), SensorView::default());
    }

    #[test]
    fn undo_and_redo() {
        let mut v = view();
        let mut h = History::<SensorEdit>::default();
        let asym = Tracking::Asymmetric {
            lift_off: 5,
            landing: 3,
        };
        h.apply(&mut v, SensorEdit::Tracking(asym));
        h.apply(&mut v, SensorEdit::Dynamic(DynamicSensitivity::Natural));
        let turned = Rotation {
            enabled: true,
            degrees: -5,
        };
        h.apply(&mut v, SensorEdit::Rotation(turned));
        assert_eq!(v.rotation, Some(turned));
        assert_eq!(
            h.undo(&mut v),
            Some(Write {
                change: SensorEdit::Rotation(Rotation {
                    enabled: false,
                    degrees: 0
                }),
                before: SensorEdit::Rotation(turned),
            })
        );
        h.undo(&mut v);
        assert_eq!(v.dynamic, Some(DynamicSensitivity::Off));
        assert_eq!(v.tracking, Some(asym), "only the last two undone");
        h.redo(&mut v);
        assert_eq!(v.dynamic, Some(DynamicSensitivity::Natural));
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = SensorView {
            rotation: None,
            ..view()
        };
        let mut h = History::<SensorEdit>::default();
        let r = Rotation {
            enabled: true,
            degrees: 10,
        };
        assert_eq!(h.apply(&mut v, SensorEdit::Rotation(r)), None);
        assert_eq!(v.rotation, None);
        // The others still change.
        assert!(h
            .apply(&mut v, SensorEdit::Dynamic(DynamicSensitivity::Jump))
            .is_some());
    }

    #[test]
    fn keys_name_each_capability() {
        let r = Rotation {
            enabled: true,
            degrees: 1,
        };
        assert_eq!(
            SensorEdit::Rotation(r).key(),
            SettingKey::of(CapKind::Rotation)
        );
        assert_eq!(
            SensorEdit::Tracking(Tracking::Disabled).key(),
            SettingKey::of(CapKind::Tracking)
        );
        assert_eq!(
            SensorEdit::Dynamic(DynamicSensitivity::Off).key(),
            SettingKey::of(CapKind::DynamicSensitivity)
        );
    }

    #[test]
    fn lift_memory() {
        let mut m = LiftMemory::default();
        m.remember(&Tracking::Asymmetric {
            lift_off: 9,
            landing: 4,
        });
        m.remember(&Tracking::Disabled);
        assert_eq!(
            m,
            LiftMemory {
                distance: 2,
                lift: (9, 4)
            }
        );
        m.remember(&Tracking::Symmetric { distance: 3 });
        assert_eq!(m.distance, 3);
        assert_eq!(m.lift, (9, 4), "kept for switching back");
        assert_eq!(landing_below(3, 5), 2);
        assert_eq!(landing_below(2, 1), 1);
        assert_eq!(landing_below(9, 4), 4);
    }
}
