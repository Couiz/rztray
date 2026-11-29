//! Bluetooth LE GATT (docs/protocol.md, section 1.5): finding paired Razer devices
//! that offer a vendor GATT service, and carrying bytes to and from it.
//!
//! The Win32 Bluetooth LE API (`BluetoothApis.dll`), not WinRT: Windows
//! registers every GATT service of a paired device as a device interface
//! whose class is the service's UUID. SetupDi finds those interfaces,
//! `CreateFile` opens one, `BluetoothGATTGetServices` and
//! `BluetoothGATTGetCharacteristics` name its characteristics,
//! `BluetoothGATTSetCharacteristicValue` writes and
//! `BluetoothGATTRegisterEvent` delivers the notifications. Notifications
//! are taken only while a request waits for its answer ([`GattIo::listen`]
//! before the request, [`GattIo::unlisten`] after): nothing listens in the
//! background.
//!
//! Only devices paired with Windows are found, and only while they are
//! connected. A device can be on Bluetooth and on a cable at once: the
//! GATT service then joins the device's HID collections when they share a
//! container, as a [`Collection`] with no usage and no report lengths
//! ([`is_ble_path`] tells it apart).
//!
//! The path parsing and the grouping are host-tested; the Windows code is
//! checked by clippy for the Windows target and untested on hardware.

use std::io;
use std::sync::OnceLock;
use std::time::Duration;

use super::{Collection, FeatureIo, Found, ReportIo, Shape};
use crate::catalog::{self, Guid, Link, TransportSpec};

/// The vendor ids Razer devices advertise over Bluetooth LE: its USB id
/// (`vid&02...`, source USB) and its Bluetooth SIG company id.
pub const RAZER_VIDS: [u16; 2] = [crate::VENDOR_ID, 0x068e];

/// Raw access to one GATT service: a write characteristic and a notify
/// characteristic.
pub trait GattIo {
    /// Starts taking the notify characteristic's notifications and drops
    /// any taken before.
    fn listen(&mut self) -> io::Result<()>;
    /// Stops taking them.
    fn unlisten(&mut self);
    /// Writes the write characteristic's value.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// The next notification, waiting up to `timeout`; `None` when none
    /// came. Only while listening.
    fn next(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>>;
}

/// What a GATT service's device interface path says:
/// `\\?\bthledevice#{52401523-f97c-7f90-0e7f-6c6f4e36db1c}_dev_vid&021532_pid&025b_rev&0001_d4a1b2c3e4f5#9&2a1c&0&0021#{52401523-f97c-7f90-0e7f-6c6f4e36db1c}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlePath {
    pub vid: u16,
    pub pid: u16,
    /// The service the interface is.
    pub service: Guid,
    /// The device's Bluetooth address, when the path has it.
    pub address: Option<u64>,
}

fn parse_guid(s: &str) -> Option<Guid> {
    let hex: String = s
        .strip_prefix('{')?
        .strip_suffix('}')?
        .chars()
        .filter(|&c| c != '-')
        .collect();
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok().map(Guid)
}

fn hex(s: &str, len: usize) -> Option<u64> {
    if s.len() != len || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}

/// Parses a GATT service interface path; `None` when it is not one or has
/// no vendor and product id.
pub fn parse_path(path: &str) -> Option<BlePath> {
    let lower = path.to_ascii_lowercase();
    let body = lower.strip_prefix(r"\\?\").unwrap_or(&lower);
    let mut parts = body.split('#');
    if parts.next()? != "bthledevice" {
        return None;
    }
    // `{service}_dev_vid&021532_pid&025b_rev&0001_<address>`.
    let id = parts.next()?;
    let end = id.find('}')? + 1;
    let service = parse_guid(&id[..end])?;
    let tokens: Vec<&str> = id[end..].split(['&', '_']).collect();
    let (mut vid, mut pid, mut address) = (None, None, None);
    for (i, t) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).copied().unwrap_or("");
        match *t {
            // The vendor id source (01 Bluetooth SIG, 02 USB), then the id.
            "vid" => vid = hex(next, 6).map(|v| v as u16),
            "pid" => pid = hex(next, 4).map(|v| v as u16),
            t if pid.is_some() && address.is_none() => address = hex(t, 12),
            _ => {}
        }
    }
    Some(BlePath {
        vid: vid?,
        pid: pid?,
        service,
        address,
    })
}

/// Whether a device path is a GATT service (not a HID collection).
pub fn is_ble_path(path: &str) -> bool {
    parse_path(path).is_some()
}

/// A GATT service of a Razer device as enumeration sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawService {
    pub path: String,
    pub parsed: BlePath,
    pub container: Option<Guid>,
}

/// The services the catalog's Bluetooth entries talk through, each once.
/// Collected from the catalog once, then kept: every enumeration lists
/// each of them.
pub fn catalog_services() -> &'static [Guid] {
    static SERVICES: OnceLock<Vec<Guid>> = OnceLock::new();
    SERVICES.get_or_init(|| {
        let mut out: Vec<Guid> = Vec::new();
        for d in catalog::all() {
            if let TransportSpec::Ble { service, .. } = d.transport {
                if !out.contains(&service) {
                    out.push(service);
                }
            }
        }
        out
    })
}

/// The GATT service of an enumerated device, among its collections.
pub fn service_of(found: &Found) -> Option<&Collection> {
    found.collections.iter().find(|c| is_ble_path(&c.path))
}

/// Adds the GATT services of Razer devices to enumerated devices: a
/// service whose device's HID collections were enumerated already (same
/// PID and container) joins them; else it is a device of its own, over
/// Bluetooth. For a PID the catalog knows, only the service its entry
/// names counts.
pub(crate) fn add_services(found: &mut Vec<Found>, services: Vec<RawService>) {
    for s in services {
        let p = s.parsed;
        if !RAZER_VIDS.contains(&p.vid) {
            continue;
        }
        let info = catalog::by_pid(p.pid);
        if let Some(i) = info {
            match i.transport {
                TransportSpec::Ble { service, .. } if service == p.service => {}
                _ => continue,
            }
        }
        let collection = Collection {
            path: s.path,
            mi: None,
            col: None,
            usage_page: 0,
            usage: 0,
            input_len: 0,
            output_len: 0,
            feature_len: 0,
        };
        let same = found.iter_mut().find(|f| {
            f.pid == p.pid
                && f.container == s.container
                && f.shared.is_none()
                && s.container.is_some()
        });
        match same {
            Some(f) => {
                if !f.collections.iter().any(|c| c.path == collection.path) {
                    f.collections.push(collection);
                    f.collections.sort_by_key(|c| (c.mi, c.col, c.path.clone()));
                }
                f.link = Link::Bluetooth;
            }
            None => found.push(Found {
                info,
                pid: p.pid,
                link: Link::Bluetooth,
                container: s.container,
                collections: vec![collection],
                shared: None,
            }),
        }
    }
}

// ---- a GATT service as a session's channel ----------------------------------------

/// What a [`crate::Session`] asks of a GATT service: output and input
/// reports, which [`GattReports`] makes of its writes and notifications.
pub const SHAPE: Shape = Shape::output_input(1, 1);

/// A GATT service as a channel of output and input reports, so a
/// [`crate::Session`] and its [`crate::session::Port`] can carry a
/// family's frames over it: the Kitty headsets' audio opcodes
/// ([`crate::proto::kitty`]), whose frames have no report id.
///
/// An output report is one write of the write characteristic, as it is;
/// an input report is one notification. There are no feature reports.
/// Notifications are taken from a write until the next
/// [`flush`](ReportIo::flush): a request flushes before it writes and
/// again when its answer came (or did not), so nothing listens between
/// requests.
pub struct GattReports {
    io: Box<dyn GattIo>,
    listening: bool,
}

impl GattReports {
    pub fn new(io: Box<dyn GattIo>) -> GattReports {
        GattReports {
            io,
            listening: false,
        }
    }
}

impl Drop for GattReports {
    fn drop(&mut self) {
        let _ = ReportIo::flush(self);
    }
}

fn no_reports(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!("a GATT service has no {what}"),
    )
}

impl FeatureIo for GattReports {
    fn set_feature(&mut self, _buf: &[u8]) -> io::Result<()> {
        Err(no_reports("feature reports"))
    }

    fn get_feature(&mut self, _buf: &mut [u8]) -> io::Result<()> {
        Err(no_reports("feature reports"))
    }

    fn reports(&mut self) -> Option<&mut dyn ReportIo> {
        Some(self)
    }
}

impl ReportIo for GattReports {
    /// Starts listening, when not yet, then writes.
    fn write_output(&mut self, buf: &[u8]) -> io::Result<()> {
        if !self.listening {
            self.io.listen()?;
            self.listening = true;
        }
        self.io.write(buf)
    }

    /// The same: GATT has one kind of write.
    fn set_output(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write_output(buf)
    }

    fn read_input(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        if !self.listening {
            return Ok(None);
        }
        self.io.next(timeout)
    }

    fn get_input(&mut self, _buf: &mut [u8]) -> io::Result<()> {
        Err(no_reports("input report to ask for"))
    }

    /// Stops listening, which drops what came.
    fn flush(&mut self) -> io::Result<()> {
        if self.listening {
            self.io.unlisten();
            self.listening = false;
        }
        Ok(())
    }
}

/// Opens a GATT service interface as a session's channel
/// ([`GattReports`]). Sends nothing to the device.
pub fn open_reports(
    path: &str,
    service: Guid,
    write: Guid,
    notify: Guid,
) -> crate::Result<Box<dyn FeatureIo>> {
    Ok(Box::new(GattReports::new(Box::new(open(
        path, service, write, notify,
    )?))))
}

// ---- a scripted device for tests --------------------------------------------------

#[cfg(any(test, feature = "fake"))]
pub mod fake {
    //! A fake device on the 8-byte-header GATT framing behind [`GattIo`]: canned answers per
    //! command, busy answers, silence, and a log of every write.

    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::catalog::ByteOrder;
    use crate::proto::p30::{self, Command, HEADER_LEN};

    #[derive(Default)]
    struct State {
        answers: HashMap<(u8, u8, u8), Vec<u8>>,
        statuses: HashMap<(u8, u8), u8>,
        /// Answers left to give "busy" before the real one.
        busy: u32,
        /// Requests left to leave unanswered.
        silent: u32,
        /// Answer the first-generation way: the header, then the data in
        /// notifications of 20 bytes.
        split: bool,
        order: Option<ByteOrder>,
        listening: bool,
        /// Writes not yet made into a request (the data of a split one).
        partial: Vec<u8>,
        writes: Vec<Vec<u8>>,
        queue: VecDeque<Vec<u8>>,
        listens: u32,
    }

    /// A fake GATT device. Clones share their state, so a test keeps one
    /// to script and inspect while a session owns another.
    #[derive(Clone, Default)]
    pub struct FakeGatt(Arc<Mutex<State>>);

    impl FakeGatt {
        fn st(&self) -> std::sync::MutexGuard<'_, State> {
            self.0.lock().unwrap_or_else(|e| e.into_inner())
        }

        /// The answer data to `cmd` with argument 1 `arg1`.
        pub fn answer(&self, cmd: Command, arg1: u8, data: &[u8]) {
            self.st()
                .answers
                .insert((cmd.class, cmd.id, arg1), data.to_vec());
        }

        /// Answers `cmd` with a status other than OK.
        pub fn status(&self, cmd: Command, status: u8) {
            self.st().statuses.insert((cmd.class, cmd.id), status);
        }

        /// The next `n` requests are answered "busy".
        pub fn busy(&self, n: u32) {
            self.st().busy = n;
        }

        /// The next `n` requests get no answer.
        pub fn silent(&self, n: u32) {
            self.st().silent = n;
        }

        /// Answers in several notifications, as first-generation firmware.
        pub fn split(&self, on: bool) {
            self.st().split = on;
        }

        /// The Control Pod variant: lengths big-endian.
        pub fn big_endian(&self) {
            self.st().order = Some(ByteOrder::Big);
        }

        /// Every write so far, as hex.
        pub fn writes(&self) -> Vec<String> {
            self.st()
                .writes
                .iter()
                .map(|w| w.iter().map(|b| format!("{b:02x}")).collect())
                .collect()
        }

        pub fn is_listening(&self) -> bool {
            self.st().listening
        }

        /// How many times a session started listening.
        pub fn listens(&self) -> u32 {
            self.st().listens
        }
    }

    impl State {
        fn order(&self) -> ByteOrder {
            self.order.unwrap_or(ByteOrder::Little)
        }

        fn respond(&mut self, req: &[u8]) {
            let (tid, class, id, arg1) = (req[0], req[4], req[5], req[7]);
            if self.silent > 0 {
                self.silent -= 1;
                return;
            }
            let header = |status: u8, len: usize, order: ByteOrder| {
                let b = (len as u32).to_le_bytes();
                let len = match order {
                    ByteOrder::Little => [b[0], b[1], b[2]],
                    ByteOrder::Big => [b[2], b[1], b[0]],
                };
                vec![tid, len[0], len[1], len[2], 0, 0, 0, status]
            };
            let order = self.order();
            if self.busy > 0 {
                self.busy -= 1;
                self.queue.push_back(header(1, 0, order));
                return;
            }
            if let Some(&s) = self.statuses.get(&(class, id)) {
                self.queue.push_back(header(s, 0, order));
                return;
            }
            let Some(data) = self.answers.get(&(class, id, arg1)).cloned() else {
                self.queue.push_back(header(5, 0, order));
                return;
            };
            let mut first = header(2, data.len(), order);
            if self.split {
                self.queue.push_back(first);
                for c in data.chunks(p30::CHUNK_LEN) {
                    self.queue.push_back(c.to_vec());
                }
            } else {
                first.extend_from_slice(&data);
                self.queue.push_back(first);
            }
        }
    }

    impl GattIo for FakeGatt {
        fn listen(&mut self) -> io::Result<()> {
            let mut s = self.st();
            s.listening = true;
            s.listens += 1;
            s.queue.clear();
            Ok(())
        }

        fn unlisten(&mut self) {
            self.st().listening = false;
        }

        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            let mut s = self.st();
            s.writes.push(bytes.to_vec());
            // A header, or the data that completes the request before it.
            let mut buf = std::mem::take(&mut s.partial);
            buf.extend_from_slice(bytes);
            if buf.len() < HEADER_LEN {
                return Ok(());
            }
            let want = HEADER_LEN + p30::data_len(s.order(), &buf);
            if buf.len() < want {
                s.partial = buf;
                return Ok(());
            }
            if s.listening {
                s.respond(&buf);
            }
            Ok(())
        }

        fn next(&mut self, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
            let mut s = self.st();
            if !s.listening {
                return Ok(None);
            }
            Ok(s.queue.pop_front())
        }
    }
}

// ---- the system half (io::platform) ------------------------------------------------

pub use super::platform::ble::{open, services, GattService};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::p30;

    const P30_CLASS: &str = "{52401523-f97c-7f90-0e7f-6c6f4e36db1c}";

    fn path(pid: u16, vid: &str, addr: &str) -> String {
        format!(
            r"\\?\BTHLEDevice#{P30_CLASS}_Dev_VID&{vid}_PID&{pid:04X}_REV&0001_{addr}#9&2a1c&0&0021#{P30_CLASS}"
        )
    }

    fn raw(pid: u16, container: u128) -> RawService {
        let p = path(pid, "021532", "d4a1b2c3e4f5");
        RawService {
            parsed: parse_path(&p).unwrap(),
            path: p,
            container: (container != 0).then_some(Guid(container)),
        }
    }

    #[test]
    fn parses_gatt_service_paths() {
        let p = parse_path(&path(0x025b, "021532", "d4a1b2c3e4f5")).unwrap();
        assert_eq!(
            p,
            BlePath {
                vid: 0x1532,
                pid: 0x025b,
                service: p30::SERVICE,
                address: Some(0xd4a1_b2c3_e4f5),
            }
        );
        // The Bluetooth SIG vendor id source.
        let p = parse_path(&path(0x00b5, "01068E", "aabbccddeeff")).unwrap();
        assert_eq!((p.vid, p.pid), (0x068e, 0x00b5));
        // A 16-bit service (the Control Pod's).
        let pod = r"\\?\bthledevice#{0000fd65-0000-1000-8000-00805f9b34fb}_dev_vid&021532_pid&0566_rev&0100_112233445566#a&b&0&0010#{0000fd65-0000-1000-8000-00805f9b34fb}";
        let p = parse_path(pod).unwrap();
        assert_eq!((p.pid, p.service), (0x0566, p30::CONTROL_POD_SERVICE));
        // HID collections and cameras are not services.
        assert!(!is_ble_path(
            r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&021532_pid&025b_rev&0001_d4a1b2c3e4f5&col01#9&2a1c&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
        ));
        assert!(!is_ble_path(
            r"\\?\hid#vid_1532&pid_00e5&mi_03#8&1&0&0000#{x}"
        ));
        assert!(parse_path(r"\\?\bthledevice#{nope}_dev_vid&021532_pid&025b#x#{y}").is_none());
    }

    #[test]
    fn the_catalog_names_its_services() {
        let s = catalog_services();
        assert!(s.contains(&p30::SERVICE));
        assert!(s.contains(&p30::CONTROL_POD_SERVICE));
    }

    #[test]
    fn services_join_their_devices_or_stand_alone() {
        // The keyboard over Bluetooth: its HID collections were found.
        let hid = Found {
            info: catalog::by_pid(0x025b),
            pid: 0x025b,
            link: Link::Bluetooth,
            container: Some(Guid(7)),
            collections: vec![Collection {
                path: r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&021532_pid&025b_rev&0001_d4a1b2c3e4f5&col01#x#{g}".into(),
                mi: None,
                col: Some(1),
                usage_page: 1,
                usage: 6,
                input_len: 9,
                output_len: 2,
                feature_len: 0,
            }],
            shared: None,
        };
        let mut found = vec![hid];
        add_services(
            &mut found,
            vec![
                raw(0x025b, 7),
                // A mouse over Bluetooth without HID collections here.
                raw(0x0076, 9),
                // Another vendor.
                RawService {
                    parsed: BlePath {
                        vid: 0x046d,
                        ..parse_path(&path(0x1234, "02046d", "aabbccddeeff")).unwrap()
                    },
                    path: path(0x1234, "02046d", "aabbccddeeff"),
                    container: Some(Guid(3)),
                },
                // A PID the catalog knows for another service: left out.
                raw(0x00e5, 4),
            ],
        );
        assert_eq!(found.len(), 2);
        let kbd = &found[0];
        assert_eq!(kbd.collections.len(), 2);
        assert!(service_of(kbd).is_some());
        assert_eq!(kbd.link, Link::Bluetooth);
        let mouse = &found[1];
        assert_eq!(mouse.pid, 0x0076);
        assert_eq!(mouse.link, Link::Bluetooth);
        assert_eq!(mouse.category(), mouse.info.map(|i| i.category));
        assert_eq!(mouse.container, Some(Guid(9)));
        assert_eq!(mouse.channel(), None);
        // Enumerated twice, nothing doubles.
        let before = found.clone();
        add_services(&mut found, vec![raw(0x025b, 7)]);
        assert_eq!(found, before);
    }
}
