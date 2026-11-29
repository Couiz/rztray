//! What the device is: model, link, firmware, serial and USB id, in rows
//! of a label and a value, last on Power & device.

use rzproto::Link;

use super::info;
use crate::gfx::rect;
use crate::i18n::t;
use crate::model::DeviceView;
use crate::settings::widgets::Ui;
use crate::settings::{right, L};

/// The title's room, and the room under the last row.
const HEAD: i32 = 42;
const FOOT: i32 = 12;

/// The rows: what is known of the device.
fn list(v: &DeviceView) -> Vec<info::Row> {
    let text = t();
    let id = &v.identity;
    let link = match v.info.link {
        Link::Wired => text.cable,
        // The two verified devices' dongles are HyperSpeed ones; others
        // are not known.
        Link::Dongle if v.info.is_verified() => text.hyperspeed_dongle,
        Link::Dongle => text.dongle,
        Link::Bluetooth => text.bluetooth,
    };
    // A value of its own row starts with a capital.
    let mut letters = link.chars();
    let link: String = letters
        .next()
        .map(|c| c.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    let mut rows = vec![
        (text.id_model.to_string(), v.info.name.to_string()),
        (text.id_link.to_string(), link),
    ];
    if let Some(fw) = id.firmware {
        rows.push((text.id_firmware.to_string(), fw.to_string()));
    }
    if let Some(fw) = id.dongle_firmware {
        rows.push((text.id_dongle_firmware.to_string(), fw.to_string()));
    }
    if let Some(serial) = &id.serial {
        rows.push((text.id_serial.to_string(), serial.to_string()));
    }
    rows.push((text.id_usb.to_string(), format!("1532:{:04X}", v.info.pid)));
    rows
}

/// The height of [`draw`].
pub fn height(ui: &Ui, v: &DeviceView) -> i32 {
    HEAD + info::rows_height(ui, &list(v)) + FOOT
}

/// The rows from `y`, under a separator unless they are `first` in the
/// card.
pub fn draw(ui: &Ui, v: &DeviceView, y: i32, first: bool) {
    if !first {
        ui.separator(y);
    }
    ui.text(
        t().about_device,
        rect(L + 20, y + 12, right() - 20, y + 36),
        14,
        600,
        ui.c.text,
    );
    info::rows(ui, y + HEAD, &list(v));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_painter;
    use crate::i18n::{self, Lang};
    use crate::settings::tests::view_of;

    /// The speaker and the Huntsman keyboard, whose page is only this.
    #[test]
    fn says_what_the_device_is_in_rows() {
        let _lang = i18n::lock_lang();
        for (pid, usb) in [(0x0532, "1532:0532"), (0x02cf, "1532:02CF")] {
            let info = rzproto::catalog::by_pid(pid).unwrap();
            let v = view_of(info).unwrap();
            let rows = list(&v);
            assert_eq!(rows[0], ("Model".to_string(), info.name.to_string()));
            assert_eq!(rows[1], ("Connection".to_string(), "Cable".to_string()));
            assert_eq!(
                rows.last().unwrap(),
                &("USB ID".to_string(), usb.to_string())
            );
            // The firmware and the serial number only once read.
            let id = &v.identity;
            let read = [id.firmware.is_some(), id.serial.is_some()];
            let read = read.iter().filter(|r| **r).count();
            assert_eq!(rows.len(), 3 + read, "{pid:04x}");
            let mut bare = v.clone();
            bare.identity.firmware = None;
            bare.identity.serial = None;
            assert_eq!(list(&bare).len(), 3);
            // One line a row: the card is as tall as its rows.
            let p = test_painter(96);
            let ui = Ui {
                p: &p,
                c: crate::gfx::colors(crate::gfx::Theme {
                    dark: true,
                    accent: crate::gfx::Color(0xd77800),
                }),
                hover: None,
                targets: Vec::new(),
                fields: Vec::new(),
                clip_top: 0,
                page_end: 0,
            };
            assert_eq!(height(&ui, &bare), HEAD + 3 * 28 + FOOT);
            i18n::set(Lang::Pl);
            let rows = list(&v);
            assert_eq!(rows[0].0, "Model");
            assert_eq!(rows[1], ("Połączenie".to_string(), "Kabel".to_string()));
            assert_eq!(rows.last().unwrap().0, "Identyfikator USB");
            i18n::set(Lang::En);
        }
    }
}
