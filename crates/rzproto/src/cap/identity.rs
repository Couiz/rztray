//! Identity (class 00): firmware, dongle firmware, serial, edition and
//! layout. Not a capability: every 90-byte report device has it. Also the
//! device mode (`00/04`, `00/84`), which is one ([`CapKind::DeviceMode`]).
//!
//! Layouts: docs/protocol.md section 3.1.

use std::fmt;

use super::{CapKind, Readings, SettingKey};
use crate::catalog::Link;
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const DEVICE_MODE_SET: Command = Command::new(0x00, 0x04, 2);
    pub const FIRMWARE_SHORT_GET: Command = Command::new(0x00, 0x81, 2);
    pub const SERIAL_GET: Command = Command::new(0x00, 0x82, 22);
    pub const DEVICE_MODE_GET: Command = Command::new(0x00, 0x84, 2);
    pub const EDITION_GET: Command = Command::new(0x00, 0x86, 3);
    pub const FIRMWARE_GET: Command = Command::new(0x00, 0x87, 4);
    pub const DONGLE_FIRMWARE_GET: Command = Command::new(0x00, 0x93, 4);
}

/// A firmware version. `00/81` only has the first two numbers; the others
/// are 0 then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Firmware(pub [u8; 4]);

impl fmt::Display for Firmware {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceMode {
    /// The device works on its own.
    Normal,
    /// Synapse's mode. Set by Synapse on connect.
    Driver,
    Other(u8),
}

impl DeviceMode {
    pub(crate) fn code(self) -> u8 {
        match self {
            DeviceMode::Normal => 0x00,
            DeviceMode::Driver => 0x03,
            DeviceMode::Other(c) => c,
        }
    }

    pub(crate) fn from_code(c: u8) -> DeviceMode {
        match c {
            0x00 => DeviceMode::Normal,
            0x03 => DeviceMode::Driver,
            c => DeviceMode::Other(c),
        }
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// Extended firmware, `00/87`.
pub(crate) fn firmware_87(s: &mut Session) -> Result<Firmware> {
    let d = s.query(cmd::FIRMWARE_GET, &[], 4)?;
    Ok(Firmware([d[0], d[1], d[2], d[3]]))
}

/// Short firmware, `00/81`: `[major, minor]`.
pub(crate) fn firmware_81(s: &mut Session) -> Result<Firmware> {
    let d = s.query(cmd::FIRMWARE_SHORT_GET, &[], 2)?;
    Ok(Firmware([d[0], d[1], 0, 0]))
}

/// The dongle's own firmware, `00/93`. Only answers over the dongle.
pub(crate) fn dongle_firmware_93(s: &mut Session) -> Result<Firmware> {
    let d = s.query(cmd::DONGLE_FIRMWARE_GET, &[], 4)?;
    Ok(Firmware([d[0], d[1], d[2], d[3]]))
}

/// The serial number, `00/82`: the printable ASCII before the first
/// NUL, as the other families read theirs. The string goes to a console
/// and a window as it is, so no other byte of the answer gets there (a
/// control character could start a terminal escape sequence).
pub(crate) fn serial_82(s: &mut Session) -> Result<String> {
    let d = s.query(cmd::SERIAL_GET, &[], 1)?;
    let end = d.iter().position(|&b| b == 0).unwrap_or(d.len());
    Ok(d[..end]
        .iter()
        .filter(|b| (32..127).contains(*b))
        .map(|&b| b as char)
        .collect())
}

/// `00/86` byte 1: 0 black, 128 white, others colour variants.
pub(crate) fn edition_86(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::EDITION_GET, &[], 3)?[1])
}

/// `00/86` byte 0: the keyboard layout code (see `KbdLayout`).
pub(crate) fn layout_86(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::EDITION_GET, &[], 1)?[0])
}

pub(crate) fn device_mode_84(s: &mut Session) -> Result<DeviceMode> {
    Ok(DeviceMode::from_code(
        s.query(cmd::DEVICE_MODE_GET, &[], 1)?[0],
    ))
}

pub(crate) fn set_device_mode_04(s: &mut Session, mode: DeviceMode) -> Result<()> {
    s.command(cmd::DEVICE_MODE_SET, &[mode.code(), 0]).map(drop)
}

// ---- the session API ------------------------------------------------------------

/// The firmware version. Verified devices answer `00/87`; others get
/// `00/87` and, when they refuse it, `00/81`.
pub fn firmware(s: &mut Session) -> Result<Firmware> {
    if s.is_verified() {
        return firmware_87(s);
    }
    match firmware_87(s) {
        Err(Error::Status { .. }) | Err(Error::Unexpected { .. }) => firmware_81(s),
        r => r,
    }
}

/// The dongle's firmware, on dongle links.
pub fn dongle_firmware(s: &mut Session) -> Result<Firmware> {
    if s.link() != Link::Dongle {
        return Err(Error::Unsupported("dongle firmware: not a dongle".into()));
    }
    dongle_firmware_93(s)
}

pub fn serial(s: &mut Session) -> Result<String> {
    serial_82(s)
}

/// `[layout, edition]` from `00/86`.
pub fn edition(s: &mut Session) -> Result<(u8, u8)> {
    let d = s.query(cmd::EDITION_GET, &[], 3)?;
    Ok((d[0], d[1]))
}

const MODE: SettingKey = SettingKey::of(CapKind::DeviceMode);

pub fn device_mode(s: &mut Session) -> Result<DeviceMode> {
    s.need(CapKind::DeviceMode)?;
    s.reading(MODE, device_mode_84)
}

/// Sets the device mode. Untested devices may only be set back to
/// normal (docs/devices.md, "Untested devices").
pub fn set_device_mode(s: &mut Session, mode: DeviceMode) -> Result<()> {
    s.need(CapKind::DeviceMode)?;
    if !s.is_verified() && mode != DeviceMode::Normal {
        return super::invalid("untested devices can only be set back to normal mode");
    }
    s.may_write(MODE)?;
    set_device_mode_04(s, mode)?;
    s.kept(MODE, mode, device_mode_84)
}

/// Masks all but the last four characters of a serial number.
pub fn mask_serial(serial: &str) -> String {
    let n = serial.chars().count();
    serial
        .chars()
        .enumerate()
        .map(|(i, c)| if i + 4 < n { '*' } else { c })
        .collect()
}

/// The identity readings of a dump: firmware, dongle firmware on dongles,
/// serial (masked unless `full_serial`), layout and edition.
pub fn dump(s: &mut Session, out: &mut Readings, full_serial: bool) {
    out.read(s, "firmware (00/87)", |s| {
        firmware_87(s).map(|f| f.to_string())
    });
    out.read(s, "firmware (00/81)", |s| {
        firmware_81(s).map(|f| {
            let [a, b, _, _] = f.0;
            format!("{a}.{b}")
        })
    });
    if s.link() == Link::Dongle {
        out.read(s, "dongle firmware (00/93)", |s| {
            dongle_firmware_93(s).map(|f| f.to_string())
        });
    }
    out.read(s, "serial", |s| {
        serial_82(s).map(|v| if full_serial { v } else { mask_serial(&v) })
    });
    out.read(s, "layout and edition", |s| {
        edition(s).map(|(layout, edition)| format!("layout {layout}, edition {edition}"))
    });
}

/// The device-mode reading of a dump.
pub(crate) fn dump_mode(s: &mut Session, out: &mut Readings) {
    out.read(s, "device mode", |s| {
        device_mode(s).map(|m| format!("{m:?}"))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE, TEST_MOUSE_VERIFIED};

    #[test]
    fn falls_back_to_the_short_firmware_on_untested_devices() {
        let fake = testing::fake();
        fake.status(0x00, 0x87, 5);
        fake.answer(0x00, 0x81, &[2, 7]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(firmware(&mut s).unwrap(), Firmware([2, 7, 0, 0]));
        assert_eq!(fake.sent().len(), 2);

        let fake = testing::fake();
        fake.status(0x00, 0x87, 5);
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        assert!(firmware(&mut s).is_err());
        assert_eq!(fake.sent().len(), 1);
    }

    #[test]
    fn untested_devices_only_go_back_to_normal_mode() {
        let fake = testing::fake();
        fake.answer(0x00, 0x84, &[3, 0]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(device_mode(&mut s).unwrap(), DeviceMode::Driver);
        assert!(matches!(
            set_device_mode(&mut s, DeviceMode::Driver),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_device_mode(&mut s, DeviceMode::Normal).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/84 [new] n=2 0000",
                "00/04 [new] n=2 0000",
                "00/84 [new] n=2 0000"
            ]
        );
    }

    #[test]
    fn serials_are_printable_ascii() {
        let fake = testing::fake();
        fake.answer(0x00, 0x82, b"XX0000T00001234\0junk");
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(serial(&mut s).unwrap(), "XX0000T00001234");
        // An escape sequence, a C1 control and bytes that are no UTF-8
        // are dropped, not passed on.
        fake.answer(0x00, 0x82, b"\x1b[2JXX\x9b00\xff\x7f\t12 34\0");
        assert_eq!(serial(&mut s).unwrap(), "[2JXX0012 34");
    }

    #[test]
    fn masks_serials() {
        assert_eq!(mask_serial("XX0000T00001234"), "***********1234");
        assert_eq!(mask_serial("ab"), "ab");
        assert_eq!(mask_serial(""), "");
    }
}
