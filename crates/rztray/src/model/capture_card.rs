//! The capture card ([`Cap::Capture`], the Ripsaw HD): the volume and
//! mute of each of its five audio channels, as `rzproto::cap::capture`
//! reads and writes them, and what its HDMI input receives and its
//! firmware, read with the page and shown as they were then.
//!
//! [`Cap::Capture`]: rzproto::catalog::Cap::Capture

use rzproto::cap::capture::{Channel, Firmware, HdmiInput, Mutes, Volumes, VOLUME_MAX};
use rzproto::catalog::Cap;
use rzproto::{CapKind, SettingKey};

use super::{Edit, Scale};

/// rzproto's selectors under [`CapKind::Capture`].
const VOLUMES: SettingKey = SettingKey::new(CapKind::Capture, 1);
const MUTES: SettingKey = SettingKey::new(CapKind::Capture, 2);

/// What the window shows of the card; each is `None` until read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureView {
    /// Whether the entry has [`Cap::Capture`].
    pub present: bool,
    pub volumes: Option<Volumes>,
    pub mutes: Option<Mutes>,
    pub hdmi: Option<HdmiInput>,
    pub firmware: Option<Firmware>,
}

impl CaptureView {
    pub fn new(cap: Option<&Cap>) -> CaptureView {
        CaptureView {
            present: matches!(cap, Some(Cap::Capture)),
            ..CaptureView::default()
        }
    }

    pub fn any_read(&self) -> bool {
        self.present && (self.volumes.is_some() || self.mutes.is_some())
    }

    /// The channels with a row: those whose volume or mute was read.
    pub fn channels(&self) -> Vec<Channel> {
        if !self.any_read() {
            return Vec::new();
        }
        Channel::ALL.to_vec()
    }

    pub fn volume(&self, c: Channel) -> Option<u8> {
        self.volumes.map(|v| v.get(c))
    }

    pub fn muted(&self, c: Channel) -> Option<bool> {
        self.mutes.map(|m| m.get(c))
    }

    pub fn scale() -> Scale {
        Scale::linear(0, VOLUME_MAX as i32)
    }

    /// The change a slider or typed volume `n` makes to channel `c`.
    pub fn slide(&self, c: Channel, n: i32) -> Option<CaptureEdit> {
        self.volume(c)?;
        Some(CaptureEdit::Volume(c, n.clamp(0, VOLUME_MAX as i32) as u8))
    }

    /// The change that mutes or unmutes channel `c`.
    pub fn toggle_mute(&self, c: Channel) -> Option<CaptureEdit> {
        Some(CaptureEdit::Mute(c, !self.muted(c)?))
    }
}

/// One change to the card's mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureEdit {
    Volume(Channel, u8),
    Mute(Channel, bool),
}

impl CaptureEdit {
    pub fn key(&self) -> SettingKey {
        match self {
            CaptureEdit::Volume(..) => VOLUMES,
            CaptureEdit::Mute(..) => MUTES,
        }
    }
}

impl Edit for CaptureEdit {
    type Target = CaptureView;

    fn apply(&self, v: &mut CaptureView) {
        match *self {
            CaptureEdit::Volume(c, n) => {
                if let Some(vol) = v.volumes.as_mut() {
                    vol.0[index(c)] = n;
                }
            }
            CaptureEdit::Mute(c, on) => {
                if let Some(m) = v.mutes.as_mut() {
                    m.set(c, on);
                }
            }
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &CaptureView) -> CaptureEdit {
        match *self {
            CaptureEdit::Volume(c, n) => CaptureEdit::Volume(c, v.volume(c).unwrap_or(n)),
            CaptureEdit::Mute(c, on) => CaptureEdit::Mute(c, v.muted(c).unwrap_or(on)),
        }
    }
}

/// Where channel `c` is in the card's answers.
fn index(c: Channel) -> usize {
    Channel::ALL.iter().position(|&x| x == c).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn view() -> CaptureView {
        let info = rzproto::catalog::by_pid(0x0d03).unwrap();
        CaptureView::new(info.caps.iter().find(|c| c.kind() == CapKind::Capture))
    }

    fn read() -> CaptureView {
        let mut v = view();
        v.volumes = Some(Volumes([80, 70, 60, 50, 40]));
        v.mutes = Some(Mutes([false, true, false, false, false]));
        v
    }

    #[test]
    fn hidden_until_read() {
        let v = view();
        assert!(v.present && !v.any_read());
        assert!(v.channels().is_empty());
        assert_eq!(v.slide(Channel::Mic, 10), None);
        assert_eq!(v.toggle_mute(Channel::Mic), None);
        assert!(!CaptureView::new(None).present);
        assert_eq!(read().channels(), Channel::ALL);
    }

    #[test]
    fn volumes_and_mutes() {
        let v = read();
        assert_eq!(v.volume(Channel::Hdmi), Some(60));
        assert_eq!(v.muted(Channel::Speaker), Some(true));
        assert_eq!(
            v.slide(Channel::Pc, 120),
            Some(CaptureEdit::Volume(Channel::Pc, 100))
        );
        assert_eq!(
            v.toggle_mute(Channel::Speaker),
            Some(CaptureEdit::Mute(Channel::Speaker, false))
        );
        assert_eq!(CaptureView::scale(), Scale::linear(0, 100));
    }

    #[test]
    fn edits_apply_and_undo() {
        let mut v = read();
        let mut h = History::<CaptureEdit>::default();
        let e = v.slide(Channel::PcMic, 10).unwrap();
        assert_eq!(e.key(), SettingKey::new(CapKind::Capture, 1));
        h.apply(&mut v, e).unwrap();
        assert_eq!(v.volume(Channel::PcMic), Some(10));
        let m = v.toggle_mute(Channel::Mic).unwrap();
        assert_eq!(m.key(), SettingKey::new(CapKind::Capture, 2));
        h.apply(&mut v, m).unwrap();
        assert_eq!(v.muted(Channel::Mic), Some(true));
        h.undo(&mut v).unwrap();
        h.undo(&mut v).unwrap();
        assert_eq!(v, read());
        let mut unread = view();
        assert!(h.apply(&mut unread, e).is_none());
    }
}
