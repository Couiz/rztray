//! Virtual COM ports (docs/protocol.md, section 1.7): the Kraken V3 Pro talks
//! over one instead of HID.
//!
//! Enumeration lists the present devices of the Ports setup class whose
//! USB vendor id is Razer's and whose PID the catalog drives over a
//! serial port, and adds each port to its device as a [`Collection`]
//! whose path is `\\.\COMn` and whose usage and report lengths are 0
//! ([`add_ports`]). It reads SetupDi and the registry only; no port is
//! opened.
//!
//! A session opens the port only when asked (`CreateFileW`, 115200 8N1,
//! DTR and RTS on) and closes it with the session. Nothing reads in the
//! background: bytes are read only while a request waits for its
//! answer, with `COMMTIMEOUTS` bounding each read. The port carries the
//! family's packets as [`ReportIo`] output and input reports, so the
//! family runs over [`crate::session::Port`] like the HID report
//! families: a packet written is an output report, and each packet cut
//! from the bytes read ([`Framer`], by the family's [`Split`]) is an
//! input report. The first byte of each packet stands where a report id
//! would.
//!
//! A COM port has one owner at a time: while Synapse (or another
//! program) has it open, opening it fails.

use crate::catalog::{self, Guid, SerialFraming, TransportSpec};
use crate::io::path::{self, HidPath};
use crate::io::{Collection, Found, Shape};

/// What a session asks of a serial port when it opens one: bytes both
/// ways. The opener of [`crate::Session::open_shaped`] gets it with the
/// port's [`Collection`]; HID openers never do.
pub const SHAPE: Shape = Shape::output_input(1, 1);

/// Where the next packet ends in the bytes read from a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    /// More bytes are needed.
    Need,
    /// The first `n` bytes do not start a packet: drop them.
    Skip(usize),
    /// The first `n` bytes are a whole packet.
    Packet(usize),
}

/// How a family cuts its byte stream into packets.
pub type Splitter = fn(&[u8]) -> Split;

/// The splitter of a framing.
pub fn splitter(framing: SerialFraming) -> Splitter {
    match framing {
        SerialFraming::Nxp => crate::proto::nxp::split,
    }
}

/// Cuts the bytes read from a port into packets.
pub struct Framer {
    buf: Vec<u8>,
    split: Splitter,
}

impl Framer {
    pub fn new(split: Splitter) -> Framer {
        Framer {
            buf: Vec::new(),
            split,
        }
    }

    /// Adds bytes read from the port.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole packet, dropping bytes that start none; `None`
    /// until one is complete.
    pub fn next_packet(&mut self) -> Option<Vec<u8>> {
        loop {
            match (self.split)(&self.buf) {
                Split::Need => return None,
                Split::Skip(n) => {
                    self.buf.drain(..n.clamp(1, self.buf.len()));
                }
                Split::Packet(n) => return Some(self.buf.drain(..n).collect()),
            }
        }
    }

    /// Drops what was read so far.
    pub fn clear(&mut self) {
        self.buf.clear();
    }
}

/// `COM5` and the like (`COM` and a number), in any case. It compares
/// bytes, so a name from the registry with non-ASCII text cannot panic.
pub fn is_port_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() > 3 && b[..3].eq_ignore_ascii_case(b"com") && b[3..].iter().all(u8::is_ascii_digit)
}

/// The path that opens a port: `\\.\COM5`. The prefix also opens ports
/// past COM9.
pub fn port_path(name: &str) -> String {
    format!(r"\\.\{name}")
}

/// Whether a collection's path is a COM port's, not a HID collection's.
pub fn is_port_path(path: &str) -> bool {
    path.strip_prefix(r"\\.\").is_some_and(is_port_name)
}

/// The port's name in a path: `COM5`.
pub fn port_name(path: &str) -> Option<&str> {
    path.strip_prefix(r"\\.\").filter(|n| is_port_name(n))
}

/// The COM port among a device's collections.
pub fn port_of(found: &Found) -> Option<&Collection> {
    found.collections.iter().find(|c| is_port_path(&c.path))
}

/// Vendor, product and interface from a device instance id:
/// `USB\VID_1532&PID_052C&MI_03\7&2A5F...`.
pub fn parse_instance_id(id: &str) -> Option<HidPath> {
    let mut parts = id.split('\\');
    let bus = parts.next()?;
    if !bus.eq_ignore_ascii_case("usb") {
        return None;
    }
    path::parse(parts.next()?).filter(|p| !p.bluetooth && p.col.is_none())
}

/// The port in a friendly name: `USB Serial Device (COM5)` gives `COM5`.
pub fn port_in_friendly_name(name: &str) -> Option<&str> {
    let open = name.rfind('(')?;
    let inner = name[open + 1..].strip_suffix(')')?;
    is_port_name(inner).then_some(inner)
}

/// A COM port of a Razer USB device, as enumeration sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawPort {
    /// `COM5`.
    pub name: String,
    pub parsed: HidPath,
    pub container: Option<Guid>,
}

/// Adds the COM ports of the devices the catalog drives over a serial
/// port (entries with [`TransportSpec::Serial`]) to enumerated devices.
/// A port whose device's HID collections were enumerated already (same
/// PID and container) is added to them; else it is a device of its own.
/// Other Razer ports are left out.
pub fn add_ports(found: &mut Vec<Found>, ports: Vec<RawPort>) {
    for port in ports {
        let pid = port.parsed.pid;
        let Some(info) =
            catalog::by_pid(pid).filter(|i| matches!(i.transport, TransportSpec::Serial { .. }))
        else {
            continue;
        };
        let collection = Collection {
            path: port_path(&port.name),
            mi: port.parsed.mi,
            col: None,
            usage_page: 0,
            usage: 0,
            input_len: 0,
            output_len: 0,
            feature_len: 0,
        };
        let same = found
            .iter_mut()
            .find(|f| f.pid == pid && f.container == port.container && f.shared.is_none());
        match same {
            Some(f) => {
                if !f.collections.iter().any(|c| c.path == collection.path) {
                    f.collections.push(collection);
                    f.collections.sort_by_key(|c| (c.mi, c.col, c.path.clone()));
                }
            }
            None => found.push(Found {
                info: Some(info),
                pid,
                link: info.link,
                container: port.container,
                collections: vec![collection],
                shared: None,
            }),
        }
    }
}

pub use super::platform::serial::{open, ports, SerialIo};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Category, Link};
    use crate::proto::nxp;

    #[test]
    fn port_names_and_paths() {
        assert!(is_port_name("COM5"));
        assert!(is_port_name("com12"));
        assert!(!is_port_name("COM"));
        assert!(!is_port_name("COM5a"));
        assert!(!is_port_name("LPT1"));
        // Byte 3 inside a multi-byte character must not panic.
        assert!(!is_port_name("Cé5x"));
        assert!(!is_port_name("éé"));
        assert!(!is_port_name("COMé"));
        assert_eq!(port_path("COM12"), r"\\.\COM12");
        assert!(is_port_path(r"\\.\COM12"));
        assert_eq!(port_name(r"\\.\COM12"), Some("COM12"));
        assert!(!is_port_path(r"\\?\hid#vid_1532&pid_052c&mi_03#7&1#{x}"));
        assert!(!is_port_path("COM5"));
        assert_eq!(
            port_in_friendly_name("USB Serial Device (COM5)"),
            Some("COM5")
        );
        assert_eq!(
            port_in_friendly_name("Périphérique série USB (COM14)"),
            Some("COM14")
        );
        assert_eq!(port_in_friendly_name("Razer (thing) device"), None);
        assert_eq!(port_in_friendly_name("USB Serial Device"), None);
        assert_eq!(port_in_friendly_name("Razer device (éé)"), None);
    }

    #[test]
    fn instance_ids() {
        let p = parse_instance_id(r"USB\VID_1532&PID_052C&MI_03\7&2A5F0C1&0&0003").unwrap();
        assert_eq!((p.vid, p.pid, p.mi), (0x1532, 0x052c, Some(3)));
        let p = parse_instance_id(r"USB\VID_1532&PID_052D\0123456789").unwrap();
        assert_eq!((p.pid, p.mi), (0x052d, None));
        assert_eq!(parse_instance_id(r"ACPI\PNP0501\1"), None);
        assert_eq!(parse_instance_id(r"FTDIBUS\VID_0403+PID_6001+A\0000"), None);
        assert_eq!(parse_instance_id(""), None);
    }

    #[test]
    fn framer_cuts_packets_across_reads() {
        let mut f = Framer::new(nxp::split);
        assert_eq!(f.next_packet(), None);
        // Noise, then an event in two reads, then the start of another.
        f.push(&[0x00, 0xff, 0x04, 0x0e]);
        assert_eq!(f.next_packet(), None);
        f.push(&[0x02, 0xaa, 0xbb, 0x04, 0x0e]);
        assert_eq!(f.next_packet(), Some(vec![0x04, 0x0e, 0x02, 0xaa, 0xbb]));
        assert_eq!(f.next_packet(), None);
        f.push(&[0x01, 0xcc]);
        assert_eq!(f.next_packet(), Some(vec![0x04, 0x0e, 0x01, 0xcc]));
        f.push(&[0x04, 0x0e]);
        f.clear();
        f.push(&[0x04, 0x0e, 0x00]);
        assert_eq!(f.next_packet(), Some(vec![0x04, 0x0e, 0x00]));
    }

    fn raw_port(name: &str, pid: u16, container: u128) -> RawPort {
        RawPort {
            name: name.into(),
            parsed: parse_instance_id(&format!(r"USB\VID_1532&PID_{pid:04X}&MI_03\7&1")).unwrap(),
            container: Some(Guid(container)),
        }
    }

    fn hid(pid: u16, container: u128) -> Found {
        Found {
            info: catalog::by_pid(pid),
            pid,
            link: catalog::by_pid(pid).map_or(Link::Wired, |i| i.link),
            container: Some(Guid(container)),
            collections: vec![Collection {
                path: format!(r"\\?\hid#vid_1532&pid_{pid:04x}&mi_04#7&1#{{x}}"),
                mi: Some(4),
                col: None,
                usage_page: 0x0c,
                usage: 1,
                input_len: 3,
                output_len: 0,
                feature_len: 0,
            }],
            shared: None,
        }
    }

    #[test]
    fn adds_the_ports_the_catalog_drives() {
        // The Kraken V3 Pro's dongle with a HID collection, its cable
        // without one, a Razer port the catalog does not drive over
        // serial (the mouse), and an unknown PID.
        let mut found = vec![hid(0x052c, 1)];
        add_ports(
            &mut found,
            vec![
                raw_port("COM5", 0x052c, 1),
                raw_port("COM7", 0x052d, 2),
                raw_port("COM8", 0x00e5, 3),
                raw_port("COM9", 0x0fff, 4),
            ],
        );
        assert_eq!(found.len(), 2);
        let dongle = &found[0];
        assert_eq!(dongle.collections.len(), 2);
        assert_eq!(port_of(dongle).unwrap().path, r"\\.\COM5");
        assert_eq!(port_of(dongle).unwrap().mi, Some(3));
        assert_eq!(dongle.link, Link::Dongle);
        let cable = &found[1];
        assert_eq!((cable.pid, cable.link), (0x052d, Link::Wired));
        assert_eq!(cable.category(), Some(Category::Headset));
        assert_eq!(cable.collections.len(), 1);
        assert_eq!(cable.channel(), None);
        // Enumerated twice, nothing doubles.
        let before = found.clone();
        add_ports(&mut found, vec![raw_port("COM5", 0x052c, 1)]);
        assert_eq!(found, before);
    }

    #[test]
    fn splitters_by_framing() {
        let s = splitter(SerialFraming::Nxp);
        assert_eq!(s(&nxp::LINK_STATE), Split::Packet(4));
    }
}
