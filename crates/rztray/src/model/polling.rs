//! Polling rate ([`Cap::Polling`]).

use rzproto::catalog::Cap;
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// The polling rate as the window shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PollingView {
    /// The rates the entry offers in Hz, ascending; empty without
    /// [`Cap::Polling`].
    pub rates: &'static [u16],
    /// Hz; `None` until read.
    pub hz: Option<u16>,
}

impl PollingView {
    /// An unread rate for `cap`, or no polling setting for other
    /// capabilities.
    pub fn new(cap: Option<&Cap>) -> PollingView {
        let rates = match cap {
            Some(Cap::Polling { rates, .. }) => *rates,
            _ => &[],
        };
        PollingView { rates, hz: None }
    }
}

/// One polling-rate change, in Hz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollingEdit(pub u16);

impl PollingEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(CapKind::Polling)
    }
}

impl Edit for PollingEdit {
    type Target = PollingView;

    fn apply(&self, v: &mut PollingView) {
        if let Some(hz) = v.hz.as_mut() {
            *hz = self.0;
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &PollingView) -> PollingEdit {
        PollingEdit(v.hz.unwrap_or(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn viper() -> PollingView {
        let info = rzproto::catalog::by_pid(rzproto::PID_DONGLE).unwrap();
        PollingView::new(info.caps.iter().find(|c| matches!(c, Cap::Polling { .. })))
    }

    #[test]
    fn rates_come_from_the_entry() {
        let v = viper();
        assert_eq!(v.rates, &rzproto::POLLING_RATES[..]);
        assert!(PollingView::new(None).rates.is_empty());
        assert_eq!(v.hz, None, "unread");
    }

    #[test]
    fn undo_and_redo() {
        let mut v = PollingView {
            hz: Some(1000),
            ..viper()
        };
        let mut h = History::<PollingEdit>::default();
        assert_eq!(h.apply(&mut v, PollingEdit(1000)), None, "no-op");
        let w = h.apply(&mut v, PollingEdit(4000)).unwrap();
        assert_eq!((w.change, w.before), (PollingEdit(4000), PollingEdit(1000)));
        h.apply(&mut v, PollingEdit(8000));
        assert_eq!(h.undo(&mut v).map(|w| w.change), Some(PollingEdit(4000)));
        assert_eq!(h.undo(&mut v).map(|w| w.change), Some(PollingEdit(1000)));
        assert_eq!(v.hz, Some(1000));
        assert_eq!(h.redo(&mut v).map(|w| w.change), Some(PollingEdit(4000)));
        assert_eq!(v.hz, Some(4000));
    }

    #[test]
    fn unread_rate_changes_nothing() {
        let mut v = viper();
        let mut h = History::<PollingEdit>::default();
        assert_eq!(h.apply(&mut v, PollingEdit(4000)), None);
        assert_eq!(v.hz, None);
        assert!(!h.can_undo());
    }
}
