//! What a device reports on its own: the hardware events of the 90-byte
//! report family (docs/protocol.md, section 1.11).
//!
//! A mouse whose DPI button was pressed says so in an input report, on a
//! collection beside its configuration collection. A [`Listener`] waits
//! for those reports: one blocked read per collection, which costs
//! nothing until the device sends one. Nothing is ever sent to the
//! device, and no device lock is taken.

use super::{Collection, Found};

pub use super::platform::events::{Listener, Stopper};

/// The report id of a hardware event.
const REPORT_ID: u8 = 0x05;
/// The event: the DPI changed.
const DPI_CHANGE: u8 = 0x02;
/// The length of the collection's input report, report id included.
const INPUT_LEN: u16 = 16;

/// A hardware event rzproto understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The device changed its DPI (its DPI button, a profile of its
    /// own): the DPI it uses now.
    Dpi { x: u16, y: u16 },
}

/// The event in an input report (`report[0]` is the report id); `None`
/// for any other report.
pub fn parse(report: &[u8]) -> Option<Event> {
    match report {
        [REPORT_ID, DPI_CHANGE, xh, xl, yh, yl, ..] => Some(Event::Dpi {
            x: u16::from_be_bytes([*xh, *xl]),
            y: u16::from_be_bytes([*yh, *yl]),
        }),
        _ => None,
    }
}

/// Whether hardware events may come in on `c`: a generic desktop
/// collection without a usage of its own, with 16-byte input reports.
fn fits(c: &Collection) -> bool {
    c.input_len == INPUT_LEN && c.usage_page == 0x0001 && c.usage == 0
}

impl Found {
    /// The collections a 90-byte report device may report its hardware
    /// events on. Several fit on one device (key reports come in on a
    /// collection of the same shape): a listener takes them all and
    /// [`parse`] tells the events apart. Empty for a device that talks
    /// another protocol, over Bluetooth, or through another device's
    /// dongle.
    pub fn event_collections(&self) -> Vec<&Collection> {
        if self.is_guest() || !self.info.is_some_and(|i| i.p25().is_some()) {
            return Vec::new();
        }
        self.collections.iter().filter(|c| fits(c)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::{group, path, Raw};

    #[test]
    fn a_dpi_change_names_the_new_dpi() {
        // As the Viper V4 Pro sent them through its dongle.
        let report = [
            0x05, 0x02, 0x06, 0x40, 0x06, 0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(parse(&report), Some(Event::Dpi { x: 1600, y: 1600 }));
        let report = [0x05, 0x02, 0x01, 0x90, 0x03, 0x20, 0, 0];
        assert_eq!(parse(&report), Some(Event::Dpi { x: 400, y: 800 }));
    }

    #[test]
    fn other_reports_are_no_event() {
        // Another event, a key report, a report cut short, nothing.
        assert_eq!(parse(&[0x05, 0x01, 0x02, 0, 0, 0, 0, 0]), None);
        assert_eq!(parse(&[0x04, 0x02, 0x06, 0x40, 0x06, 0x40]), None);
        assert_eq!(parse(&[0x05, 0x02, 0x06, 0x40, 0x06]), None);
        assert_eq!(parse(&[]), None);
    }

    fn raw(path: &str, usage: (u16, u16), input_len: u16, feature_len: u16) -> Raw {
        let parsed = path::parse(path).unwrap();
        Raw {
            parsed,
            collection: Collection {
                path: path.into(),
                mi: parsed.mi,
                col: parsed.col,
                usage_page: usage.0,
                usage: usage.1,
                input_len,
                output_len: 0,
                feature_len,
            },
            container: None,
            unit: None,
        }
    }

    #[test]
    fn events_come_in_beside_the_configuration_collection() {
        // The Viper V4 Pro's dongle, as Windows lists it.
        let found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_00e6&mi_00#a#{g}", (1, 2), 9, 0),
            raw(
                r"\\?\hid#vid_1532&pid_00e6&mi_01&col03#a#{g}",
                (0x0c, 1),
                16,
                0,
            ),
            raw(
                r"\\?\hid#vid_1532&pid_00e6&mi_01&col04#a#{g}",
                (1, 0x80),
                16,
                0,
            ),
            raw(
                r"\\?\hid#vid_1532&pid_00e6&mi_01&col05#a#{g}",
                (1, 0),
                16,
                0,
            ),
            raw(
                r"\\?\hid#vid_1532&pid_00e6&mi_01&col06#a#{g}",
                (1, 0),
                16,
                0,
            ),
            raw(r"\\?\hid#vid_1532&pid_00e6&mi_03#a#{g}", (0x0c, 1), 0, 91),
            raw(
                r"\\?\hid#vid_1532&pid_00e6&mi_04#a#{g}",
                (0xff13, 1),
                62,
                62,
            ),
        ]);
        let cols: Vec<Option<u8>> = found[0].event_collections().iter().map(|c| c.col).collect();
        assert_eq!(cols, [Some(5), Some(6)]);
    }

    #[test]
    fn a_device_of_another_protocol_has_no_event_collection() {
        // The Hanbo cooler: output and input reports, no 90-byte report.
        let found = group(vec![raw(
            r"\\?\hid#vid_1532&pid_0f35&mi_00#a#{g}",
            (1, 0),
            16,
            0,
        )]);
        assert!(found[0].info.is_some_and(|i| i.p25().is_none()));
        assert!(found[0].event_collections().is_empty());
    }
}
