//! Parsing of HID device interface paths, so it can be tested on any host.
//!
//! USB: `\\?\hid#vid_1532&pid_00e5&mi_03&col01#8&1d6b0c2a&0&0000#{4d1e55b2-...}`.
//! Bluetooth LE (HID over GATT): `\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&021532_pid&025b_rev&0001_<address>&col01#...`.
//! Bluetooth classic: `\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&00021532_pid&025b&col01#...`.

/// What a device path says about its collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HidPath {
    pub vid: u16,
    pub pid: u16,
    /// The USB interface, `MI_NN`.
    pub mi: Option<u8>,
    /// The top-level collection, `COLNN`, when the interface has several.
    pub col: Option<u8>,
    /// A Bluetooth (LE or classic) path.
    pub bluetooth: bool,
}

fn hex(s: &str) -> Option<u16> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(s, 16).ok()
}

/// The last four hex digits of a vendor id token: `1532`, `021532`
/// (LE, vendor id source 2 = USB) or `00021532` (classic).
fn vendor(s: &str) -> Option<u16> {
    match s.len() {
        4 => hex(s),
        6 | 8 if s.bytes().all(|b| b.is_ascii_hexdigit()) => hex(&s[s.len() - 4..]),
        _ => None,
    }
}

/// Parses a HID device path. `None` when it has no vendor and product id.
pub fn parse(path: &str) -> Option<HidPath> {
    let lower = path.to_ascii_lowercase();
    // The device id is the part after `hid#`, up to the next `#`.
    let start = lower.find("hid#").map_or(0, |i| i + 4);
    let id = lower[start..].split('#').next().unwrap_or("");
    let bluetooth = id.starts_with('{');
    let tokens: Vec<&str> = id.split(['&', '_']).collect();
    let (mut vid, mut pid, mut mi, mut col) = (None, None, None, None);
    let mut i = 0;
    while i < tokens.len() {
        let next = tokens.get(i + 1).copied().unwrap_or("");
        match tokens[i] {
            "vid" if vid.is_none() => vid = vendor(next),
            "pid" if pid.is_none() => pid = hex(next).filter(|_| next.len() == 4),
            "mi" if mi.is_none() => mi = hex(next).filter(|_| next.len() == 2),
            // `col01`, or `col_01` in older paths.
            "col" if col.is_none() => col = hex(next).filter(|_| next.len() == 2),
            t if col.is_none() && t.len() == 5 && t.starts_with("col") => col = hex(&t[3..]),
            _ => {}
        }
        i += 1;
    }
    Some(HidPath {
        vid: vid?,
        pid: pid?,
        mi: mi.map(|v| v as u8),
        col: col.map(|v| v as u8),
        bluetooth,
    })
}

/// The USB device a collection is part of, among the instance ids of its
/// device node's ancestors (nearest first): the node of the device itself,
/// `USB\VID_1532&PID_00E5\<serial or port>`, above its interfaces'
/// (`...&MI_03\...`). Two units of one PID have two, and every collection
/// of a unit has the same one, so it stands in for a container id Windows
/// did not give. Lower case. `None` when no ancestor is one (Bluetooth).
pub fn usb_unit(ancestors: &[String], vid: u16, pid: u16) -> Option<String> {
    let device = format!("vid_{vid:04x}&pid_{pid:04x}");
    ancestors
        .iter()
        .map(|id| id.to_ascii_lowercase())
        .find(|id| {
            let mut parts = id.split('\\');
            parts.next() == Some("usb")
                && parts.next() == Some(device.as_str())
                && parts.next().is_some_and(|instance| !instance.is_empty())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "{4d1e55b2-f16f-11cf-88cb-001111000030}";

    #[test]
    fn the_usb_device_among_the_ancestors() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // A collection of a composite device: its interface, the device,
        // the hub.
        let composite = ids(&[
            r"USB\VID_1532&PID_00E5&MI_03\7&2A1C55F&0&0003",
            r"USB\VID_1532&PID_00E5\6&1F2E3D4C&0&2",
            r"USB\ROOT_HUB30\5&1A2B3C4D&0&0",
            r"PCI\VEN_8086&DEV_A36D\3&11583659&0&A0",
        ]);
        assert_eq!(
            usb_unit(&composite, 0x1532, 0x00e5).as_deref(),
            Some(r"usb\vid_1532&pid_00e5\6&1f2e3d4c&0&2")
        );
        // A device with one interface is the collection's parent.
        let single = ids(&[r"USB\VID_1532&PID_0E05\SN123", r"USB\ROOT_HUB30\5&1&0&0"]);
        assert_eq!(
            usb_unit(&single, 0x1532, 0x0e05).as_deref(),
            Some(r"usb\vid_1532&pid_0e05\sn123")
        );
        // Another PID's, an interface alone, Bluetooth: none.
        assert_eq!(usb_unit(&composite, 0x1532, 0x00e6), None);
        assert_eq!(usb_unit(&composite[..1], 0x1532, 0x00e5), None);
        let ble = ids(&[
            r"BTHLEDEVICE\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&021532_PID&025B_REV&0001_D4A1B2C3E4F5\9&2A1C&0&0020",
            r"BTHLE\DEV_D4A1B2C3E4F5\8&1&0&D4A1B2C3E4F5",
        ]);
        assert_eq!(usb_unit(&ble, 0x1532, 0x025b), None);
        assert_eq!(usb_unit(&[], 0x1532, 0x00e5), None);
    }

    #[test]
    fn usb_paths() {
        let p = parse(&format!(
            r"\\?\hid#vid_1532&pid_00e5&mi_03#8&1d6b0c2a&0&0000#{GUID}"
        ))
        .unwrap();
        assert_eq!(
            p,
            HidPath {
                vid: 0x1532,
                pid: 0x00e5,
                mi: Some(3),
                col: None,
                bluetooth: false
            }
        );
        let p = parse(&format!(
            r"\\?\HID#VID_1532&PID_025C&MI_02&Col05#9&2A1C55F&0&0004#{GUID}"
        ))
        .unwrap();
        assert_eq!(
            (p.vid, p.pid, p.mi, p.col),
            (0x1532, 0x025c, Some(2), Some(5))
        );
        assert!(!p.bluetooth);
        let p = parse(r"\\?\hid#vid_1532&pid_00e6&mi_00&col_0a#x#{g}").unwrap();
        assert_eq!(p.col, Some(10));
        // No interface: a device with a single one.
        let p = parse(&format!(r"\\?\hid#vid_046d&pid_c077#7&3a5b&0&0000#{GUID}")).unwrap();
        assert_eq!((p.vid, p.pid, p.mi, p.col), (0x046d, 0xc077, None, None));
    }

    #[test]
    fn bluetooth_paths() {
        let p = parse(&format!(
            r"\\?\hid#{{00001812-0000-1000-8000-00805f9b34fb}}_dev_vid&021532_pid&025b_rev&0001_d4a1b2c3e4f5&col03#9&2a1c&0&0002#{GUID}"
        ))
        .unwrap();
        assert_eq!(
            p,
            HidPath {
                vid: 0x1532,
                pid: 0x025b,
                mi: None,
                col: Some(3),
                bluetooth: true
            }
        );
        let p = parse(&format!(
            r"\\?\hid#{{00001124-0000-1000-8000-00805f9b34fb}}_vid&00021532_pid&025b&col01#8&1&0&0000#{GUID}"
        ))
        .unwrap();
        assert_eq!(
            (p.vid, p.pid, p.col, p.bluetooth),
            (0x1532, 0x025b, Some(1), true)
        );
    }

    #[test]
    fn ignores_the_interface_guid_and_junk() {
        // The class GUID after the last `#` must not be read as ids.
        assert_eq!(parse(&format!(r"\\?\hid#acpi0c50#3&1&0#{GUID}")), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse(r"\\?\hid#vid_15&pid_00e5#x"), None);
        assert_eq!(parse(r"\\?\hid#vid_1532&pid_zz12#x"), None);
        // Without the `hid#` prefix the whole string is the id.
        let p = parse("vid_1532&pid_00e5&mi_03").unwrap();
        assert_eq!((p.pid, p.mi), (0x00e5, Some(3)));
    }
}
