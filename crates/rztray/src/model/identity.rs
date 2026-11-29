//! What identifies a device (firmware, serial, keyboard layout), and its
//! device mode ([`rzproto::catalog::Cap::DeviceMode`]): Synapse leaves
//! devices in its driver mode, where a keyboard waits for a program to
//! draw its lighting.

use rzproto::{CapKind, DeviceMode, Firmware, KbdLayout, SettingKey};

use super::Edit;

/// Identity reads; each `None` when it was not read or failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    pub firmware: Option<Firmware>,
    /// The dongle's own firmware, on dongle links.
    pub dongle_firmware: Option<Firmware>,
    pub serial: Option<String>,
    /// Keyboards: `[layout code, edition]` as `00/86` reports them, which
    /// pick the keyboard's picture.
    pub edition: Option<(u8, u8)>,
    /// Keyboards: which keys exist.
    pub layout: Option<KbdLayout>,
}

impl Identity {
    /// Stores what `00/86` answered: the codes and the layout they mean.
    pub fn set_edition(&mut self, codes: (u8, u8)) {
        self.edition = Some(codes);
        self.layout = Some(layout_of(codes.0));
    }
}

/// The physical layout a `00/86` layout code means, the same grouping as
/// rzproto's `KbdLayout` (Synapse's enum, `0x80 |` the same for Mac): 1
/// US, 2 Greek, 5 Russian, 8 Traditional Chinese, 11 Thai, 19 Hebrew and
/// 21 Ukrainian are ANSI (0 is not a keyboard), 9 Korean and 12 Japanese
/// have their own, everything else is ISO.
pub fn layout_of(code: u8) -> KbdLayout {
    match code & 0x7f {
        0 | 1 | 2 | 5 | 8 | 11 | 19 | 21 => KbdLayout::Ansi,
        9 => KbdLayout::Korean,
        12 => KbdLayout::Japanese,
        _ => KbdLayout::Iso,
    }
}

/// A device-mode change. rztray only ever writes [`DeviceMode::Normal`],
/// handing the device back from Synapse; the driver mode is what a failed
/// write shows again. Not undone: that would hand the device to a program
/// that is not there. The window keeps the mode as an
/// `Option<DeviceMode>`, `None` until read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeEdit(pub DeviceMode);

impl ModeEdit {
    pub fn key(&self) -> SettingKey {
        SettingKey::of(CapKind::DeviceMode)
    }
}

impl Edit for ModeEdit {
    type Target = Option<DeviceMode>;

    fn apply(&self, v: &mut Option<DeviceMode>) {
        if let Some(m) = v.as_mut() {
            *m = self.0;
        }
    }

    /// Unread: `self`, so there is nothing to change.
    fn current(&self, v: &Option<DeviceMode>) -> ModeEdit {
        ModeEdit(v.unwrap_or(self.0))
    }
}

/// Whether the device waits in Synapse's driver mode.
pub fn in_driver_mode(mode: Option<DeviceMode>) -> bool {
    mode == Some(DeviceMode::Driver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Write;

    #[test]
    fn failed_hand_back_shows_driver_mode_again() {
        let mut v = Some(DeviceMode::Driver);
        let change = ModeEdit(DeviceMode::Normal);
        let w = Write {
            before: change.current(&v),
            change,
        };
        change.apply(&mut v);
        assert!(!in_driver_mode(v));
        w.failed(&mut v);
        assert!(in_driver_mode(v));
    }

    #[test]
    fn unread_changes_nothing() {
        let mut v = None;
        let c = ModeEdit(DeviceMode::Normal);
        assert_eq!(c.current(&v), c);
        c.apply(&mut v);
        assert_eq!(v, None);
        assert!(!in_driver_mode(v));
        assert_eq!(c.key(), SettingKey::of(CapKind::DeviceMode));
    }

    #[test]
    fn layout_codes() {
        for code in [0, 1, 2, 5, 8, 11, 19, 21] {
            assert_eq!(layout_of(code), KbdLayout::Ansi, "{code}");
            assert_eq!(layout_of(0x80 | code), KbdLayout::Ansi, "{code}");
        }
        for code in [3, 4, 6, 7, 10, 13, 14, 15, 16, 17, 18] {
            assert_eq!(layout_of(code), KbdLayout::Iso, "{code}");
        }
        assert_eq!(layout_of(0x89), KbdLayout::Korean);
        assert_eq!(layout_of(12), KbdLayout::Japanese);
        let mut id = Identity::default();
        id.set_edition((6, 0));
        assert_eq!(
            (id.edition, id.layout),
            (Some((6, 0)), Some(KbdLayout::Iso))
        );
    }
}
