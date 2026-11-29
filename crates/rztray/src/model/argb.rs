//! ARGB controllers ([`Cap::Argb`]): the LED count of each port, the
//! strips the controller detects, its power protection and external
//! power, and whether it detects its strips by itself, as
//! `rzproto::cap::argb` reads and writes them. The colour and effect of
//! each port are class 0f lighting on the port's region
//! ([`rzproto::cap::argb::PORT_REGION`]): they live in
//! [`super::lighting`], which the ARGB card shares with the Lighting
//! page. What the controller only reports is read with the page, once.
//!
//! [`Cap::Argb`]: rzproto::catalog::Cap::Argb

use rzproto::cap::argb::{HwInfo, PowerSecurity, MAX_PORTS, PORT_REGION};
use rzproto::catalog::Cap;
use rzproto::{CapKind, SettingKey};

use super::{Edit, Scale};

/// The most ports, as an array length.
pub const PORTS: usize = MAX_PORTS as usize;

/// rzproto's selectors under [`CapKind::Argb`]: the LED counts and the
/// auto-detection.
const LED_COUNTS: SettingKey = SettingKey::new(CapKind::Argb, 1);
const AUTO_DETECT: SettingKey = SettingKey::new(CapKind::Argb, 5);

/// What the window shows of an ARGB controller; each is `None` until
/// read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArgbView {
    /// The entry's ports; 0 without [`Cap::Argb`].
    pub ports: u8,
    /// The most LEDs one port takes, from the entry (set with the load).
    pub max_leds: u8,
    /// The limit on all ports together, when there is one.
    pub total: Option<u32>,
    /// The LED count of each port, port 1 first (`ports` of them used).
    pub counts: Option<[u8; PORTS]>,
    /// What the controller detects on its ports.
    pub detected: Option<HwInfo>,
    pub power: Option<PowerSecurity>,
    pub external_power: Option<bool>,
    pub auto_detect: Option<bool>,
}

impl ArgbView {
    /// Nothing read yet, with the ports of `cap`.
    pub fn new(cap: Option<&Cap>) -> ArgbView {
        let ports = match cap {
            Some(Cap::Argb { ports, .. }) => (*ports).min(MAX_PORTS),
            _ => 0,
        };
        ArgbView {
            ports,
            ..ArgbView::default()
        }
    }

    pub fn any_read(&self) -> bool {
        self.ports > 0
            && (self.counts.is_some()
                || self.detected.is_some()
                || self.power.is_some()
                || self.external_power.is_some()
                || self.auto_detect.is_some())
    }

    /// The ports, 1-based.
    pub fn port_numbers(&self) -> std::ops::RangeInclusive<u8> {
        1..=self.ports
    }

    /// The LED region of port `port` (1-based), where its colours are.
    pub fn region(port: u8) -> u8 {
        PORT_REGION + port.saturating_sub(1)
    }

    /// Stores the counts read, port 1 first.
    pub fn set_counts(&mut self, counts: &[u8]) {
        let mut a = [0; PORTS];
        for (d, s) in a.iter_mut().zip(counts) {
            *d = *s;
        }
        self.counts = Some(a);
    }

    /// The LED count of port `port`, when read.
    pub fn count(&self, port: u8) -> Option<u8> {
        if !self.port_numbers().contains(&port) {
            return None;
        }
        Some(self.counts?[port as usize - 1])
    }

    /// What the controller detects on port `port`, when read.
    pub fn detected(&self, port: u8) -> Option<u16> {
        let d = self.detected.as_ref()?;
        d.leds.get(port.checked_sub(1)? as usize).copied()
    }

    /// The most LEDs port `port` may take now: the port's maximum, less
    /// what the other ports leave of the limit on all of them together.
    pub fn port_max(&self, port: u8) -> u8 {
        let Some(counts) = self.counts else { return 0 };
        let mut max = self.max_leds as u32;
        if let Some(total) = self.total {
            let others: u32 = (1..=self.ports)
                .filter(|&p| p != port)
                .map(|p| counts[p as usize - 1] as u32)
                .sum();
            max = max.min(total.saturating_sub(others));
        }
        max as u8
    }

    /// The slider of port `port`.
    pub fn scale(&self, port: u8) -> Scale {
        Scale::linear(0, self.port_max(port) as i32)
    }

    /// What port `port`'s slider shows.
    pub fn value(&self, port: u8) -> i32 {
        self.count(port).map_or(0, i32::from)
    }

    /// The change `n` LEDs on port `port` makes, within what the port may
    /// take; `None` when the counts are not read.
    pub fn slide(&self, port: u8, n: i32) -> Option<ArgbEdit> {
        self.count(port)?;
        let mut counts = self.counts?;
        counts[port as usize - 1] = n.clamp(0, self.port_max(port) as i32) as u8;
        Some(ArgbEdit::Counts(counts))
    }

    /// The change that turns the auto-detection over.
    pub fn toggle_auto_detect(&self) -> Option<ArgbEdit> {
        Some(ArgbEdit::AutoDetect(!self.auto_detect?))
    }
}

/// One change to an ARGB controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgbEdit {
    /// Every port's LED count, port 1 first: `0f/08` takes them all.
    Counts([u8; PORTS]),
    AutoDetect(bool),
}

impl ArgbEdit {
    pub fn key(&self) -> SettingKey {
        match self {
            ArgbEdit::Counts(_) => LED_COUNTS,
            ArgbEdit::AutoDetect(_) => AUTO_DETECT,
        }
    }
}

impl Edit for ArgbEdit {
    type Target = ArgbView;

    fn apply(&self, v: &mut ArgbView) {
        match *self {
            ArgbEdit::Counts(c) => {
                if let Some(now) = v.counts.as_mut() {
                    *now = c;
                }
            }
            ArgbEdit::AutoDetect(on) => {
                if let Some(now) = v.auto_detect.as_mut() {
                    *now = on;
                }
            }
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &ArgbView) -> ArgbEdit {
        match *self {
            ArgbEdit::Counts(c) => ArgbEdit::Counts(v.counts.unwrap_or(c)),
            ArgbEdit::AutoDetect(on) => ArgbEdit::AutoDetect(v.auto_detect.unwrap_or(on)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn view(pid: u16) -> ArgbView {
        let info = rzproto::catalog::by_pid(pid).unwrap();
        ArgbView::new(info.caps.iter().find(|c| c.kind() == CapKind::Argb))
    }

    /// The wired controller: six ports of up to 80 LEDs, 240 together.
    fn wired() -> ArgbView {
        let mut v = view(0x0f1f);
        v.max_leds = 80;
        v.total = Some(240);
        v.set_counts(&[60, 80, 0, 30, 0, 40]);
        v
    }

    #[test]
    fn ports_follow_the_entry_and_hide_until_read() {
        assert_eq!(view(0x0f1f).ports, 6);
        assert_eq!(view(0x0f2c).ports, 3);
        assert_eq!(view(0x0f64).ports, 2);
        assert_eq!(ArgbView::new(None).ports, 0);
        let v = view(0x0f2c);
        assert!(!v.any_read());
        assert_eq!(v.count(1), None);
        assert_eq!(v.slide(1, 10), None);
        assert_eq!(v.toggle_auto_detect(), None);
        assert!(wired().any_read());
        assert_eq!(ArgbView::region(1), 0x1a);
        assert_eq!(ArgbView::region(6), 0x1f);
    }

    #[test]
    fn counts_stay_within_each_port_and_the_total() {
        let v = wired();
        assert_eq!(v.count(2), Some(80));
        assert_eq!(v.count(7), None);
        // 210 on the other ports: port 3 may take 30 more at most.
        assert_eq!(v.port_max(3), 30);
        assert_eq!(v.scale(3), Scale::linear(0, 30));
        assert_eq!(v.port_max(2), 80);
        let Some(ArgbEdit::Counts(c)) = v.slide(3, 50) else {
            panic!("an edit");
        };
        assert_eq!(c, [60, 80, 30, 30, 0, 40]);
        // Without a total limit (the wireless controllers) only the port's.
        let mut w = view(0x0f2c);
        w.max_leds = 120;
        w.set_counts(&[120, 120, 0]);
        assert_eq!(w.port_max(3), 120);
        assert_eq!(
            w.slide(3, 300),
            Some(ArgbEdit::Counts([120, 120, 120, 0, 0, 0]))
        );
    }

    #[test]
    fn detected_strips_by_port() {
        let mut v = wired();
        assert_eq!(v.detected(1), None);
        v.detected = Some(HwInfo {
            kind: 1,
            leds: vec![60, 0, 12],
        });
        assert_eq!(v.detected(1), Some(60));
        assert_eq!(v.detected(3), Some(12));
        assert_eq!(v.detected(4), None);
        assert_eq!(v.detected(0), None);
    }

    #[test]
    fn edits_apply_and_undo() {
        let mut v = wired();
        v.auto_detect = Some(false);
        let mut h = History::<ArgbEdit>::default();
        let e = v.slide(1, 10).unwrap();
        assert_eq!(e.key(), SettingKey::new(CapKind::Argb, 1));
        h.apply(&mut v, e).unwrap();
        assert_eq!(v.count(1), Some(10));
        let t = v.toggle_auto_detect().unwrap();
        assert_eq!(t, ArgbEdit::AutoDetect(true));
        assert_eq!(t.key(), SettingKey::new(CapKind::Argb, 5));
        h.apply(&mut v, t).unwrap();
        assert_eq!(v.auto_detect, Some(true));
        h.undo(&mut v).unwrap();
        h.undo(&mut v).unwrap();
        assert_eq!(v.count(1), Some(60));
        assert_eq!(v.auto_detect, Some(false));
        // Unread counts stay unread.
        let mut unread = view(0x0f2c);
        assert!(h.apply(&mut unread, e).is_none());
        assert_eq!(unread.counts, None);
    }
}
