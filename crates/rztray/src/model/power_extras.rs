//! The rest of Power & device: smart dimming ([`Cap::SmartDimming`]), a
//! keyboard's indicator LED ([`Cap::IndicatorLed`]), and what the device
//! only reports: its low-power state ([`Cap::LowPowerState`]), a Naga's
//! side plate ([`Cap::SidePlate`]) and a keyboard's wrist rest
//! ([`Cap::WristRest`]).
//!
//! [`Cap::SmartDimming`]: rzproto::catalog::Cap::SmartDimming
//! [`Cap::IndicatorLed`]: rzproto::catalog::Cap::IndicatorLed
//! [`Cap::LowPowerState`]: rzproto::catalog::Cap::LowPowerState
//! [`Cap::SidePlate`]: rzproto::catalog::Cap::SidePlate
//! [`Cap::WristRest`]: rzproto::catalog::Cap::WristRest

use rzproto::cap::dongle::IndicatorMode;
use rzproto::cap::power::{DimLevel, SidePlate, SmartDimming, WristRest};
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// The smart dimming levels the window offers, in the order it shows
/// them: half, a quarter, off (Synapse's 50 %, 25 % and 0 %).
pub const DIM_LEVELS: [DimLevel; 3] = [DimLevel::Half, DimLevel::Quarter, DimLevel::Off];

/// The indicator LED's modes, in `IndicatorMode::NAMES` order.
pub const INDICATOR_MODES: [IndicatorMode; 3] = [
    IndicatorMode::Connection,
    IndicatorMode::BatteryLevel,
    IndicatorMode::BatteryWarning,
];

/// What the window shows of these settings; each is `None` until read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExtrasView {
    pub smart_dimming: Option<SmartDimming>,
    pub indicator: Option<IndicatorMode>,
    /// Read only.
    pub low_power: Option<bool>,
    /// Read only.
    pub side_plate: Option<SidePlate>,
    /// Read only.
    pub wrist_rest: Option<WristRest>,
}

impl ExtrasView {
    /// Whether the value of `kind` was read.
    pub fn is_read(&self, kind: CapKind) -> bool {
        match kind {
            CapKind::SmartDimming => self.smart_dimming.is_some(),
            CapKind::IndicatorLed => self.indicator.is_some(),
            CapKind::LowPowerState => self.low_power.is_some(),
            CapKind::SidePlate => self.side_plate.is_some(),
            CapKind::WristRest => self.wrist_rest.is_some(),
            _ => false,
        }
    }
}

/// Where `level` is in [`DIM_LEVELS`]; `None` for a level Synapse does
/// not send.
pub fn dim_index(level: DimLevel) -> Option<usize> {
    DIM_LEVELS.iter().position(|l| *l == level)
}

/// Where `mode` is in [`INDICATOR_MODES`].
pub fn indicator_index(mode: IndicatorMode) -> Option<usize> {
    INDICATOR_MODES.iter().position(|m| *m == mode)
}

/// One change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtrasEdit {
    SmartDimming(SmartDimming),
    Indicator(IndicatorMode),
}

impl ExtrasEdit {
    /// The setting it changes, as rzproto names them.
    pub fn key(&self) -> SettingKey {
        match self {
            // rzproto's key carries the profile it writes, 1.
            ExtrasEdit::SmartDimming(_) => SettingKey::new(CapKind::SmartDimming, 1),
            ExtrasEdit::Indicator(_) => SettingKey::of(CapKind::IndicatorLed),
        }
    }
}

impl Edit for ExtrasEdit {
    type Target = ExtrasView;

    fn apply(&self, v: &mut ExtrasView) {
        match *self {
            ExtrasEdit::SmartDimming(d) => {
                if let Some(s) = v.smart_dimming.as_mut() {
                    *s = d;
                }
            }
            ExtrasEdit::Indicator(m) => {
                if let Some(s) = v.indicator.as_mut() {
                    *s = m;
                }
            }
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &ExtrasView) -> ExtrasEdit {
        match *self {
            ExtrasEdit::SmartDimming(d) => ExtrasEdit::SmartDimming(v.smart_dimming.unwrap_or(d)),
            ExtrasEdit::Indicator(m) => ExtrasEdit::Indicator(v.indicator.unwrap_or(m)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn dimming(enabled: bool, level: DimLevel) -> ExtrasEdit {
        ExtrasEdit::SmartDimming(SmartDimming { enabled, level })
    }

    #[test]
    fn orders_follow_rzproto() {
        for (i, (_, m)) in IndicatorMode::NAMES.iter().enumerate() {
            assert_eq!(INDICATOR_MODES[i], *m);
            assert_eq!(indicator_index(*m), Some(i));
        }
        for (_, l) in DimLevel::NAMES {
            assert!(dim_index(l).is_some(), "{l:?}");
        }
        assert_eq!(dim_index(DimLevel::Other(9)), None);
        assert_eq!(indicator_index(IndicatorMode::Other(0)), None);
    }

    #[test]
    fn undo_and_redo() {
        let mut v = ExtrasView {
            smart_dimming: Some(SmartDimming {
                enabled: false,
                level: DimLevel::Half,
            }),
            indicator: Some(IndicatorMode::Connection),
            ..ExtrasView::default()
        };
        let mut h = History::<ExtrasEdit>::default();
        assert_eq!(h.apply(&mut v, dimming(false, DimLevel::Half)), None);
        h.apply(&mut v, dimming(true, DimLevel::Half));
        h.apply(&mut v, dimming(true, DimLevel::Quarter));
        h.apply(&mut v, ExtrasEdit::Indicator(IndicatorMode::BatteryWarning));
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(ExtrasEdit::Indicator(IndicatorMode::Connection))
        );
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(dimming(true, DimLevel::Half))
        );
        h.redo(&mut v);
        assert_eq!(
            v.smart_dimming,
            Some(SmartDimming {
                enabled: true,
                level: DimLevel::Quarter,
            })
        );
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = ExtrasView::default();
        let mut h = History::<ExtrasEdit>::default();
        assert_eq!(h.apply(&mut v, dimming(true, DimLevel::Off)), None);
        assert_eq!(
            h.apply(&mut v, ExtrasEdit::Indicator(IndicatorMode::BatteryLevel)),
            None
        );
        assert_eq!(v, ExtrasView::default());
    }

    #[test]
    fn read_only_values_count_as_read() {
        let mut v = ExtrasView::default();
        for k in [
            CapKind::SmartDimming,
            CapKind::IndicatorLed,
            CapKind::LowPowerState,
            CapKind::SidePlate,
            CapKind::WristRest,
        ] {
            assert!(!v.is_read(k), "{k}");
        }
        v.side_plate = Some(SidePlate::TwelveButtons);
        v.wrist_rest = Some(WristRest {
            attached: true,
            powered: None,
        });
        v.low_power = Some(false);
        assert!(v.is_read(CapKind::SidePlate));
        assert!(v.is_read(CapKind::WristRest));
        assert!(v.is_read(CapKind::LowPowerState));
        assert!(!v.is_read(CapKind::Sleep));
        assert_eq!(
            ExtrasEdit::Indicator(IndicatorMode::Connection).key(),
            SettingKey::of(CapKind::IndicatorLed)
        );
        assert_eq!(
            dimming(true, DimLevel::Off).key().kind,
            CapKind::SmartDimming
        );
    }
}
