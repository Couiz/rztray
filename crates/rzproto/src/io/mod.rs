//! Transports and enumeration: finding every Razer device that is plugged
//! in, and the raw report I/O the protocols run over.

use std::fmt;
use std::io;
use std::time::Duration;

use crate::catalog::{
    self, AuxChannel, Category, DeviceInfo, Guid, HidChannel, Link, P25Frame, TransportSpec,
};
use crate::proto::p25::REPORT_LEN;
use crate::Result;

pub mod ble;
pub mod duallink;
pub mod events;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
pub mod ks;
pub mod lock;
pub mod path;
pub mod serial;

mod platform;

/// The Windows HID transport (`hid.dll`); on other systems only an
/// `open_channel` that fails.
pub use platform::hid;

/// Raw access to HID feature reports. `buf[0]` is the report id, the rest
/// the report; the buffer is as long as the collection's feature report.
/// Windows takes no shorter buffer, so [`crate::session::Port`] pads a
/// family's shorter report with zeros to
/// [`feature_len`](Self::feature_len).
pub trait FeatureIo {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()>;
    /// Reads the feature report whose id is in `buf[0]` into `buf`.
    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()>;
    /// The collection's feature report length (`HidP_GetCaps`, report id
    /// included), when it is known.
    fn feature_len(&self) -> Option<usize> {
        None
    }
    /// The same collection's output and input reports, when it was
    /// opened for them ([`ReportIo`]).
    fn reports(&mut self) -> Option<&mut dyn ReportIo> {
        None
    }
}

/// Raw access to the standard configuration feature report: the 90 bytes
/// after report id 0. The interface `Device` and `Keyboard` were written
/// against; [`FeatureIo`] carries any frame.
pub trait Transport {
    fn set_feature(&mut self, report: &[u8; REPORT_LEN]) -> io::Result<()>;
    fn get_feature(&mut self) -> io::Result<[u8; REPORT_LEN]>;
    /// Which link this transport talks over.
    fn link(&self) -> Link;
    /// The same transport with any report id and length, when it has that.
    fn feature_io(&mut self) -> Option<&mut dyn FeatureIo> {
        None
    }
}

/// Carries the standard frame over a [`Transport`].
pub(crate) struct Standard<'a, T: Transport + ?Sized>(pub &'a mut T);

fn not_standard() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "this transport only carries report 0 with 90 bytes",
    )
}

impl<T: Transport + ?Sized> FeatureIo for Standard<'_, T> {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        match buf.split_first() {
            Some((0, report)) => self
                .0
                .set_feature(report.try_into().map_err(|_| not_standard())?),
            _ => Err(not_standard()),
        }
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        if buf.len() != P25Frame::STANDARD.buf_len() || buf[0] != 0 {
            return Err(not_standard());
        }
        buf[1..].copy_from_slice(&self.0.get_feature()?);
        Ok(())
    }
}

/// One HID top-level collection of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub path: String,
    /// The USB interface (`MI_NN`); `None` on single-interface and
    /// Bluetooth devices.
    pub mi: Option<u8>,
    /// The collection number (`COLNN`) when the interface has several.
    pub col: Option<u8>,
    pub usage_page: u16,
    pub usage: u16,
    /// Report lengths from `HidP_GetCaps`, report id included; 0 when the
    /// collection has none of that kind.
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
}

/// One of the two devices on a DualLink dongle ([`duallink`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shared {
    /// The PID Windows enumerates: the dongle's (the master's).
    pub dongle: u16,
    /// The device is reached through another device's dongle: its entry
    /// is its own, its collections and lock are the dongle's.
    pub guest: bool,
    /// Whether the dongle names this device its primary (00/c5); `None`
    /// when it did not say.
    pub primary: Option<bool>,
}

/// A connected device: the collections of one PID in one container. A
/// DualLink dongle that carries two devices is two of these (see
/// [`duallink`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// `None`: a Razer PID the catalog does not know.
    pub info: Option<&'static DeviceInfo>,
    /// The device's PID. For a guest on a DualLink dongle that is the PID
    /// of its own dongle, not the one Windows enumerates.
    pub pid: u16,
    pub link: Link,
    /// Groups the collections of one physical device, so two identical
    /// mice are two devices. `None` when Windows did not say.
    pub container: Option<Guid>,
    /// Sorted by interface and collection.
    pub collections: Vec<Collection>,
    /// Set on both devices of a DualLink dongle that carries two.
    pub shared: Option<Shared>,
}

impl Found {
    /// The PID Windows enumerates: the dongle's on a DualLink dongle,
    /// else [`pid`](Self::pid).
    pub fn usb_pid(&self) -> u16 {
        self.shared.map_or(self.pid, |s| s.dongle)
    }

    /// Whether this device is reached through another device's dongle.
    pub fn is_guest(&self) -> bool {
        self.shared.is_some_and(|s| s.guest)
    }

    /// The entry whose interface hint picks the channel collection: the
    /// dongle's for a guest, so both devices of a DualLink dongle use the
    /// same one; else the device's own.
    pub fn channel_entry(&self) -> Option<&'static DeviceInfo> {
        match self.shared {
            Some(s) if s.guest => catalog::by_pid(s.dongle),
            _ => self.info,
        }
    }

    /// The catalog name, else the PID.
    pub fn name(&self) -> String {
        match self.info {
            Some(i) => i.name.to_string(),
            None => format!("Razer device {:04X}", self.pid),
        }
    }

    pub fn category(&self) -> Option<Category> {
        self.info.map(|i| i.category)
    }

    /// The collections whose feature report fits a 90-byte report frame.
    pub fn p25_candidates(&self, frame: &P25Frame) -> Vec<&Collection> {
        self.collections
            .iter()
            .filter(|c| c.feature_len as usize == frame.buf_len())
            .collect()
    }

    /// The collection to send 90-byte report commands through: one whose
    /// feature report fits the frame, on the entry's interface when it has
    /// one. Verified entries only take their own interface. Unknown PIDs
    /// get the first one that fits the standard frame.
    ///
    /// When several fit and none is on the hint, the first is returned;
    /// probing them with an identity read is up to the session. A guest
    /// on a DualLink dongle gets the dongle's ([`channel_entry`](Self::channel_entry)).
    pub fn channel(&self) -> Option<&Collection> {
        let (frame, iface, verified) = match self.channel_entry() {
            None => (P25Frame::STANDARD, None, false),
            Some(info) => match info.transport {
                TransportSpec::Hid {
                    channel: HidChannel::P25 { frame, .. },
                    iface,
                    ..
                } => (frame, iface, info.is_verified()),
                _ => return None,
            },
        };
        let fits = self.p25_candidates(&frame);
        if let Some(i) = iface {
            if let Some(c) = fits.iter().find(|c| c.mi == Some(i)) {
                return Some(c);
            }
            if verified {
                return None;
            }
        }
        fits.first().copied()
    }
}

/// A collection as enumeration sees it, before grouping.
#[derive(Clone, Debug)]
pub(crate) struct Raw {
    pub parsed: path::HidPath,
    pub collection: Collection,
    pub container: Option<Guid>,
    /// What tells the unit from another of its PID when Windows gave no
    /// container id: its USB device node ([`path::usb_unit`]). `None`
    /// with a container, and when there is no such node.
    pub unit: Option<String>,
}

/// Groups collections into devices: by PID and container, Razer's only.
/// Collections without a container id are grouped by their USB device
/// node instead, so two units of one PID are two devices then too; only
/// those with neither (Bluetooth) are all taken for one device. A camera's
/// video interface and a COM port without a container id still join the
/// first such device of their PID. Either way the reads of a device
/// without a container id are kept per collection
/// ([`crate::ledger::LedgerId::of_channel`]).
pub(crate) fn group(raw: Vec<Raw>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    // The unit of each device in `found`.
    let mut units: Vec<Option<String>> = Vec::new();
    for r in raw {
        if r.parsed.vid != crate::VENDOR_ID {
            continue;
        }
        let pid = r.parsed.pid;
        let unit = r.unit.filter(|_| r.container.is_none());
        let i = match (0..found.len())
            .find(|&i| found[i].pid == pid && found[i].container == r.container && units[i] == unit)
        {
            Some(i) => i,
            None => {
                let info = catalog::by_pid(pid);
                units.push(unit);
                found.push(Found {
                    info,
                    pid,
                    // Unknown USB PIDs could be a cable or a dongle; say
                    // wired until the catalog knows.
                    link: info.map_or(Link::Wired, |i| i.link),
                    container: r.container,
                    collections: Vec::new(),
                    shared: None,
                });
                found.len() - 1
            }
        };
        if r.parsed.bluetooth {
            found[i].link = Link::Bluetooth;
        }
        found[i].collections.push(r.collection);
    }
    for f in &mut found {
        f.collections.sort_by_key(|c| (c.mi, c.col, c.path.clone()));
    }
    // Devices without a container: in the order of their first paths,
    // whatever order the system listed them in.
    found.sort_by(|a, b| {
        let first = |f: &Found| f.collections.first().map(|c| c.path.clone());
        (a.pid, a.container)
            .cmp(&(b.pid, b.container))
            .then_with(|| first(a).cmp(&first(b)))
    });
    duallink::turret(found)
}

/// Every Razer HID device that is plugged in, known or not. Opens each
/// collection with access 0, which sends nothing to the device. Cameras
/// the catalog knows join with their video interface, and devices
/// connected over Bluetooth LE with their GATT service.
///
/// The keyboard on a Turret receiver is listed after the receiver's mouse
/// (the catalog says it is there). The second device on a HyperSpeed
/// DualLink dongle is not: only asking the dongle tells, which
/// [`enumerate_paired`] does. Cameras get their video interface and
/// serial devices their COM port ([`serial::add_ports`]) as one more
/// collection.
pub fn enumerate() -> Result<Vec<Found>> {
    Ok(enumeration()?.found)
}

/// What [`enumeration`] found, and whether the pass was complete.
#[derive(Clone, Debug)]
pub struct Enumeration {
    pub found: Vec<Found>,
    /// False when any source could not be read in full: a HID interface
    /// the system listed, a HID collection's capabilities, or a camera,
    /// COM port or Bluetooth listing. A device that is still connected
    /// may then be missing from `found` (or lack its descriptors), so its
    /// absence says nothing.
    pub complete: bool,
}

/// [`enumerate`], saying whether every source was read in full.
pub fn enumeration() -> Result<Enumeration> {
    Ok(assemble(
        hid::collections()?,
        ks::interfaces(),
        serial::ports(),
        ble::services(),
    ))
}

/// One enumeration from what each source listed, each with whether it was
/// read in full: complete only when every one was. Cameras join with
/// their video interface, serial devices with their COM port, and the
/// paired Razer devices connected over Bluetooth LE with the GATT service
/// the catalog names ([`ble`]): SetupDi only, nothing is sent.
fn assemble(
    (raw, hid): (Vec<Raw>, bool),
    (cameras, cams): (Vec<ks::RawCamera>, bool),
    (ports, coms): (Vec<serial::RawPort>, bool),
    (services, gatt): (Vec<ble::RawService>, bool),
) -> Enumeration {
    let mut found = group(raw);
    add_cameras(&mut found, cameras);
    serial::add_ports(&mut found, ports);
    ble::add_services(&mut found, services);
    Enumeration {
        found,
        complete: hid && cams && coms && gatt,
    }
}

/// [`enumerate`], then asks each HyperSpeed DualLink dongle which devices
/// it carries ([`duallink::discover`]: 00/bf and 00/c5, reads only, under
/// the dongle's lock) and lists the second one after it.
pub fn enumerate_paired() -> Result<Vec<Found>> {
    Ok(duallink::discover(enumerate()?, &mut |f| {
        crate::Session::open(f)
    }))
}

/// Whether a device interface that came or went can change what
/// [`enumeration`] finds, by its path as a device notification names it.
/// Each kind of path is read by the parser its listing uses: a HID
/// collection's (on USB, Bluetooth LE or classic, which spell the vendor
/// id differently: [`path`]), a GATT service's ([`ble::parse_path`]) and
/// any other interface's as a camera's ([`ks::parse_path`]). One of
/// another vendor cannot. A path that names no vendor is not told apart:
/// it can.
///
/// Both of [`ble::RAZER_VIDS`] count on every kind: a device that names
/// the second one over Bluetooth LE is found through its GATT service,
/// which comes with its HID collections.
pub fn concerns(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let bus = lower.strip_prefix(r"\\?\").unwrap_or(&lower);
    let vid = if bus.starts_with("hid#") {
        path::parse(path).map(|p| p.vid)
    } else if bus.starts_with("bthledevice#") {
        ble::parse_path(path).map(|p| p.vid)
    } else {
        ks::parse_path(path).map(|p| p.vid)
    };
    vid.is_none_or(|v| ble::RAZER_VIDS.contains(&v))
}

// ---- output and input reports (docs/protocol.md, section 1.4) ---------------------

/// Raw access to a collection's HID output and input reports, for the
/// families that send output reports and answer with input reports
/// (audio chips, the AIO cooler, ARGB frames). `buf[0]` is the report
/// id in both directions.
///
/// Nothing reads in the background: input reports are read only while a
/// request waits for its answer ([`crate::session::Port::request`]).
/// Windows queues the ones that come in between; [`flush`](Self::flush)
/// drops them before a request.
pub trait ReportIo {
    /// Sends an output report with `WriteFile`: over the interrupt OUT
    /// endpoint, or as a control transfer when the device has none.
    fn write_output(&mut self, buf: &[u8]) -> io::Result<()>;
    /// Sends an output report as a control transfer
    /// (`HidD_SetOutputReport`), for families that need SET_REPORT.
    fn set_output(&mut self, buf: &[u8]) -> io::Result<()>;
    /// The next input report (`ReadFile`), waiting up to `timeout`.
    /// `None` when none came in time.
    fn read_input(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>>;
    /// Asks the device for the input report whose id is in `buf[0]`
    /// (`HidD_GetInputReport`), for families that poll a status report.
    /// Like a feature report's, `buf` must be as long as the collection's
    /// input report ([`input_len`](Self::input_len)).
    fn get_input(&mut self, buf: &mut [u8]) -> io::Result<()>;
    /// Drops the input reports queued so far (`HidD_FlushQueue`).
    fn flush(&mut self) -> io::Result<()>;
    /// The collection's input report length (report id included), when
    /// it is known.
    fn input_len(&self) -> Option<usize> {
        None
    }
}

/// What a channel collection must offer: report lengths as
/// `HidP_GetCaps` gives them (report id included; the longest report of
/// each kind), and the usage when a family names one. A length of 0
/// means the channel does not need that kind of report.
///
/// A collection fits when it has at least the lengths asked for (the
/// families' lengths come from Synapse's code, not from descriptors), or
/// exactly them when [`exact`](Self::exact) is set (the 90-byte report
/// frame).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub feature: u16,
    pub output: u16,
    pub input: u16,
    /// Usage page and usage.
    pub usage: Option<(u16, u16)>,
    pub exact: bool,
}

impl Shape {
    /// Feature reports of `len` bytes.
    pub const fn feature(len: u16) -> Shape {
        Shape {
            feature: len,
            output: 0,
            input: 0,
            usage: None,
            exact: false,
        }
    }

    /// Output reports of `output` bytes and input reports of `input`.
    pub const fn output_input(output: u16, input: u16) -> Shape {
        Shape {
            feature: 0,
            output,
            input,
            usage: None,
            exact: false,
        }
    }

    /// The same, on collections of this usage page and usage only.
    pub const fn with_usage(self, page: u16, usage: u16) -> Shape {
        Shape {
            usage: Some((page, usage)),
            ..self
        }
    }

    /// The same, with the lengths exact.
    pub const fn exact(self) -> Shape {
        Shape {
            exact: true,
            ..self
        }
    }

    /// An auxiliary channel's collection: its report after the id byte.
    pub const fn of_aux(aux: &AuxChannel) -> Shape {
        let len = aux.len.saturating_add(1);
        match aux.io {
            catalog::ReportIo::Feature => Shape::feature(len),
            catalog::ReportIo::OutputInput => Shape::output_input(len, 0),
        }
    }

    /// Whether the channel uses output or input reports, so its handle
    /// must be opened for them.
    pub const fn reports(&self) -> bool {
        self.output > 0 || self.input > 0
    }

    /// Whether a collection with these lengths and usage fits.
    pub fn fits_lens(&self, feature: u16, output: u16, input: u16, usage: (u16, u16)) -> bool {
        let ok = |need: u16, have: u16| {
            need == 0
                || if self.exact {
                    have == need
                } else {
                    have >= need
                }
        };
        ok(self.feature, feature)
            && ok(self.output, output)
            && ok(self.input, input)
            && self.usage.is_none_or(|u| u == usage)
    }

    /// Whether `c` fits.
    pub fn fits(&self, c: &Collection) -> bool {
        self.fits_lens(
            c.feature_len,
            c.output_len,
            c.input_len,
            (c.usage_page, c.usage),
        )
    }

    /// Whether `c` has exactly the lengths asked for.
    fn is_exact(&self, c: &Collection) -> bool {
        let eq = |need: u16, have: u16| need == 0 || have == need;
        eq(self.feature, c.feature_len)
            && eq(self.output, c.output_len)
            && eq(self.input, c.input_len)
    }
}

/// `feature 65, output 37, input 33 bytes`: the kinds it needs.
impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        for (name, len) in [
            ("feature", self.feature),
            ("output", self.output),
            ("input", self.input),
        ] {
            if len > 0 {
                parts.push(format!("{name} {len}"));
            }
        }
        if parts.is_empty() {
            parts.push("any".into());
        }
        write!(f, "{} bytes", parts.join(", "))?;
        if let Some((page, usage)) = self.usage {
            write!(f, ", usage {page:04x}:{usage:04x}")?;
        }
        Ok(())
    }
}

/// Usage pages 0xFF00..=0xFFFF are vendor-defined: where Razer's
/// configuration collections are.
fn is_vendor_page(page: u16) -> bool {
    page >= 0xff00
}

impl Found {
    /// The collections that fit `shape`, best first: vendor-defined
    /// usage pages before the others, exact lengths before larger ones,
    /// then in collection order. Choosing among them (interface hint,
    /// probe) is up to the session.
    pub fn candidates(&self, shape: &Shape) -> Vec<&Collection> {
        let mut fits: Vec<&Collection> =
            self.collections.iter().filter(|c| shape.fits(c)).collect();
        fits.sort_by_key(|c| (!is_vendor_page(c.usage_page), !shape.is_exact(c)));
        fits
    }
}

// ---- cameras (docs/protocol.md, section 1.6) ---------------------------------------

/// Adds the video interfaces of the cameras the catalog knows (entries
/// with [`TransportSpec::Uvc`]) to enumerated devices. A camera's
/// interface is a [`Collection`] whose usage and report lengths are 0;
/// [`ks::is_camera_path`] tells it from a HID collection. A camera whose
/// HID collections were enumerated already (same PID and container) gets
/// its video interface added to them; else it is a device of its own, on
/// a cable. Unknown Razer cameras are left out.
pub(crate) fn add_cameras(found: &mut Vec<Found>, cameras: Vec<ks::RawCamera>) {
    for cam in cameras {
        let pid = cam.parsed.pid;
        let Some(info) = catalog::by_pid(pid).filter(|i| i.transport == TransportSpec::Uvc) else {
            continue;
        };
        let collection = Collection {
            path: cam.path,
            mi: cam.parsed.mi,
            col: None,
            usage_page: 0,
            usage: 0,
            input_len: 0,
            output_len: 0,
            feature_len: 0,
        };
        let same = found
            .iter_mut()
            .find(|f| f.pid == pid && f.container == cam.container && f.shared.is_none());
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
                link: Link::Wired,
                container: cam.container,
                collections: vec![collection],
                shared: None,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(path: &str, container: u128, feature_len: u16) -> Raw {
        let parsed = path::parse(path).unwrap();
        Raw {
            parsed,
            collection: Collection {
                path: path.into(),
                mi: parsed.mi,
                col: parsed.col,
                usage_page: 0x0001,
                usage: 0x0002,
                input_len: 0,
                output_len: 0,
                feature_len,
            },
            container: (container != 0).then_some(Guid(container)),
            unit: None,
        }
    }

    #[test]
    fn units_without_a_container_are_told_apart_by_their_usb_device() {
        let of = |path: &str, unit: &str| Raw {
            unit: Some(unit.into()),
            ..raw(path, 0, 91)
        };
        // Two identical mice, as the system lists them: interleaved.
        let found = group(vec![
            of(r"\\?\hid#vid_1532&pid_00e5&mi_03#b3#{g}", "usb-b"),
            of(r"\\?\hid#vid_1532&pid_00e5&mi_00#a0#{g}", "usb-a"),
            of(r"\\?\hid#vid_1532&pid_00e5&mi_00#b0#{g}", "usb-b"),
            of(r"\\?\hid#vid_1532&pid_00e5&mi_03#a3#{g}", "usb-a"),
        ]);
        let paths = |f: &Found| -> Vec<String> {
            f.collections
                .iter()
                .map(|c| c.path[32..34].to_string())
                .collect()
        };
        assert_eq!(found.len(), 2);
        assert_eq!(paths(&found[0]), ["a0", "a3"]);
        assert_eq!(paths(&found[1]), ["b0", "b3"]);
        assert!(found.iter().all(|f| f.container.is_none()));
        // With a container id, it alone groups.
        let mut one = of(r"\\?\hid#vid_1532&pid_00e5&mi_03#a3#{g}", "usb-x");
        one.container = Some(Guid(1));
        let found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_00e5&mi_00#a0#{g}", 1, 0),
            one,
        ]);
        assert_eq!(found.len(), 1);
        // With neither, the collections of a PID are one device.
        let found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_00e5&mi_00#a0#{g}", 0, 0),
            raw(r"\\?\hid#vid_1532&pid_00e5&mi_03#b3#{g}", 0, 91),
        ]);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn an_enumeration_is_complete_only_when_every_source_was() {
        let hid = || vec![raw(r"\\?\hid#vid_1532&pid_00e5&mi_03#a#{g}", 1, 91)];
        let pass = |h, c, p, b| assemble((hid(), h), (vec![], c), (vec![], p), (vec![], b));
        let all = pass(true, true, true, true);
        assert!(all.complete);
        assert_eq!(all.found.len(), 1);
        // Any source that failed part way (a camera, COM port or Bluetooth
        // listing, a HID interface or its capabilities) makes the pass
        // partial. Once only the HID listing counted, and a camera missed
        // by a failed listing was removed and its ledger pruned.
        let partial = [
            pass(false, true, true, true),
            pass(true, false, true, true),
            pass(true, true, false, true),
            pass(true, true, true, false),
        ];
        for e in partial {
            assert!(!e.complete);
            assert_eq!(e.found.len(), 1, "what was read is still listed");
        }
    }

    /// How long each source of an enumeration takes on this machine:
    /// read-only (SetupDi, and Razer's HID collections opened with access
    /// 0). Run the test exe on Windows with `--ignored --nocapture
    /// enumeration_sources`.
    #[cfg(windows)]
    #[test]
    #[ignore = "times the real enumeration on this machine"]
    fn times_the_enumeration_sources() {
        const RUNS: u32 = 20;
        fn time(name: &str, mut f: impl FnMut()) {
            f();
            let start = std::time::Instant::now();
            for _ in 0..RUNS {
                f();
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(RUNS);
            println!("{name:<12} {ms:8.3} ms");
        }
        time("hid", || drop(hid::collections()));
        time("cameras", || drop(ks::interfaces()));
        time("ports", || drop(serial::ports()));
        time("bluetooth", || drop(ble::services()));
        time("all", || drop(enumeration()));
        let e = enumeration().unwrap();
        println!("{} devices, complete: {}", e.found.len(), e.complete);
    }

    #[test]
    fn a_notification_concerns_the_paths_enumeration_takes() {
        const HID: &str = "{4d1e55b2-f16f-11cf-88cb-001111000030}";
        const CAMERA: &str = r"{e5323777-f976-4f5b-9b55-b94699c46e44}\global";
        const SERVICE: &str = "{52401523-f97c-7f90-0e7f-6c6f4e36db1c}";
        // The HID collections the listing takes: on USB, and over
        // Bluetooth LE and classic, which spell the vendor id differently.
        let ours = [
            format!(r"\\?\hid#vid_1532&pid_00e5&mi_03#8&1d6b0c2a&0&0000#{HID}"),
            format!(r"\\?\HID#VID_1532&PID_025C&MI_02&Col05#9&2A1C55F&0&0004#{HID}"),
            format!(
                r"\\?\hid#{{00001812-0000-1000-8000-00805f9b34fb}}_dev_vid&021532_pid&025b_rev&0001_d4a1b2c3e4f5&col03#9&2a1c&0&0002#{HID}"
            ),
            format!(
                r"\\?\hid#{{00001124-0000-1000-8000-00805f9b34fb}}_vid&00021532_pid&025b&col01#8&1&0&0000#{HID}"
            ),
        ];
        for p in &ours {
            assert_eq!(path::parse(p).map(|p| p.vid), Some(crate::VENDOR_ID), "{p}");
            assert!(concerns(p), "{p}");
        }
        // The same device naming Razer's Bluetooth SIG id: its HID
        // collections are not listed, its GATT service is.
        let sig = format!(
            r"\\?\hid#{{00001812-0000-1000-8000-00805f9b34fb}}_dev_vid&01068e_pid&00b5_rev&0001_aabbccddeeff&col01#9&2a1c&0&0000#{HID}"
        );
        assert!(concerns(&sig));
        // A camera's video interface and a GATT service, as their
        // listings read them.
        let camera = format!(r"\\?\USB#VID_1532&PID_0E05&MI_00#6&2F7B1D&0&0000#{CAMERA}");
        assert_eq!(ks::parse_path(&camera).unwrap().vid, crate::VENDOR_ID);
        assert!(concerns(&camera));
        for vid in ["021532", "01068E"] {
            let service = format!(
                r"\\?\BTHLEDevice#{SERVICE}_Dev_VID&{vid}_PID&025b_REV&0001_d4a1b2c3e4f5#9&2a1c&0&0021#{SERVICE}"
            );
            let parsed = ble::parse_path(&service).unwrap();
            assert!(ble::RAZER_VIDS.contains(&parsed.vid));
            assert!(concerns(&service), "{service}");
        }
        // Other vendors' devices: a mouse, a controller over Bluetooth, a
        // webcam, a GATT service.
        let theirs = [
            format!(r"\\?\hid#vid_046d&pid_c077#7&3a5b&0&0000#{HID}"),
            format!(
                r"\\?\hid#{{00001124-0000-1000-8000-00805f9b34fb}}_vid&0002054c_pid&09cc&col01#8&1&0&0000#{HID}"
            ),
            format!(
                r"\\?\hid#{{00001812-0000-1000-8000-00805f9b34fb}}_dev_vid&02045e_pid&0b13_rev&0509_aabbccddeeff&col01#9&1&0&0000#{HID}"
            ),
            format!(r"\\?\usb#vid_046d&pid_085c&mi_00#7&1&0&0000#{CAMERA}"),
            format!(
                r"\\?\bthledevice#{SERVICE}_dev_vid&02045e_pid&0b13_rev&0509_aabbccddeeff#9&1&0&0021#{SERVICE}"
            ),
        ];
        for p in &theirs {
            assert!(!concerns(p), "{p}");
        }
        // No vendor in the path (or a spelling the parsers do not know):
        // not told apart, so it counts.
        let unknown = [
            format!(r"\\?\hid#acpi0c50#3&1&0#{HID}"),
            format!(r"\\?\hid#vid_15320&pid_00e5#x#{HID}"),
            format!(r"\\?\root#image#0000#{CAMERA}"),
            format!(r"\\?\bthledevice#{SERVICE}_dev_vid&1532_pid&025b#x#{SERVICE}"),
            String::new(),
            "COM5".to_string(),
        ];
        for p in &unknown {
            assert!(concerns(p), "{p}");
        }
    }

    #[test]
    fn groups_by_pid_and_container() {
        let found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_00e5&mi_03#a#{g}", 1, 91),
            raw(r"\\?\hid#vid_1532&pid_00e5&mi_00#a#{g}", 1, 0),
            raw(r"\\?\hid#vid_046d&pid_c077#a#{g}", 9, 0),
            // A second, identical mouse.
            raw(r"\\?\hid#vid_1532&pid_00e5&mi_03#b#{g}", 2, 91),
            raw(r"\\?\hid#vid_1532&pid_0fff&mi_01&col02#c#{g}", 3, 91),
            raw(r"\\?\hid#vid_1532&pid_0fff&mi_01&col01#c#{g}", 3, 0),
        ]);
        assert_eq!(found.len(), 3);
        let a = &found[0];
        assert_eq!((a.pid, a.container), (0x00e5, Some(Guid(1))));
        assert_eq!(a.link, Link::Wired);
        assert_eq!(a.info.unwrap().pid, 0x00e5);
        assert_eq!(
            a.collections.iter().map(|c| c.mi).collect::<Vec<_>>(),
            [Some(0), Some(3)]
        );
        assert_eq!(found[1].container, Some(Guid(2)));
        let unknown = &found[2];
        assert!(unknown.info.is_none());
        assert_eq!(unknown.name(), "Razer device 0FFF");
        assert_eq!(unknown.collections[0].col, Some(1));
    }

    #[test]
    fn bluetooth_paths_make_a_bluetooth_link() {
        let found = group(vec![raw(
            r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&021532_pid&025b_rev&0001_aabbccddeeff&col01#x#{g}",
            0,
            0,
        )]);
        assert_eq!(found[0].link, Link::Bluetooth);
        assert_eq!(found[0].container, None);
        assert_eq!(found[0].info.unwrap().pid, 0x025b);
        assert_eq!(found[0].channel(), None);
    }

    #[test]
    fn a_turret_receiver_is_two_devices() {
        let found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_0904&mi_00#a#{g}", 1, 91),
            raw(r"\\?\hid#vid_1532&pid_0904&mi_01#a#{g}", 1, 0),
        ]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].category(), Some(Category::Mouse));
        assert_eq!(found[1].category(), Some(Category::Keyboard));
        assert!(found[1].is_guest());
        assert_eq!(found[1].usb_pid(), 0x0904);
        assert_eq!(found[0].collections, found[1].collections);
        assert_eq!(found[0].channel(), found[1].channel());
        assert_eq!(found[1].channel().unwrap().mi, Some(0));
    }

    #[test]
    fn picks_the_channel_collection() {
        // The mouse: MI_03 with the 91-byte feature report.
        let found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_00e6&mi_00&col01#a#{g}", 1, 91),
            raw(r"\\?\hid#vid_1532&pid_00e6&mi_03#a#{g}", 1, 91),
            raw(r"\\?\hid#vid_1532&pid_00e6&mi_02#a#{g}", 1, 0),
        ]);
        assert_eq!(found[0].channel().unwrap().mi, Some(3));
        assert_eq!(found[0].p25_candidates(&P25Frame::STANDARD).len(), 2);

        // A verified device without its interface has no channel.
        let found = group(vec![raw(r"\\?\hid#vid_1532&pid_025a&mi_00#a#{g}", 1, 91)]);
        assert_eq!(found[0].channel(), None);

        // An unknown PID: the first collection that fits the standard frame.
        let found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_0fff&mi_00#a#{g}", 1, 0),
            raw(r"\\?\hid#vid_1532&pid_0fff&mi_02#a#{g}", 1, 91),
        ]);
        assert_eq!(found[0].channel().unwrap().mi, Some(2));
    }

    struct Fixed {
        last: Option<[u8; REPORT_LEN]>,
    }

    impl Transport for Fixed {
        fn set_feature(&mut self, report: &[u8; REPORT_LEN]) -> io::Result<()> {
            self.last = Some(*report);
            Ok(())
        }

        fn get_feature(&mut self) -> io::Result<[u8; REPORT_LEN]> {
            Ok(self.last.unwrap())
        }

        fn link(&self) -> Link {
            Link::Wired
        }
    }

    #[test]
    fn standard_adapter_carries_only_the_standard_frame() {
        let mut t = Fixed { last: None };
        let mut io = Standard(&mut t);
        let mut buf = [0u8; 91];
        buf[1] = 7;
        io.set_feature(&buf).unwrap();
        let mut back = [0u8; 91];
        io.get_feature(&mut back).unwrap();
        assert_eq!(back, buf);
        buf[0] = 4;
        assert!(io.set_feature(&buf).is_err());
        assert!(io.set_feature(&[0u8; 65]).is_err());
        assert!(io.get_feature(&mut [0u8; 65]).is_err());
    }

    #[test]
    fn adds_the_cameras_the_catalog_knows() {
        let cam = |path: &str, container: u128| ks::RawCamera {
            path: path.into(),
            parsed: ks::parse_path(path).unwrap(),
            container: Some(Guid(container)),
        };
        const CLASS: &str = r"{e5323777-f976-4f5b-9b55-b94699c46e44}\global";
        let kiyo_pro = format!(r"\\?\usb#vid_1532&pid_0e05&mi_00#6&a&0&0000#{CLASS}");
        let ultra = format!(r"\\?\usb#vid_1532&pid_0e08&mi_00#6&b&0&0000#{CLASS}");
        let unknown = format!(r"\\?\usb#vid_1532&pid_0fff&mi_00#6&c&0&0000#{CLASS}");
        // The mouse, and the Kiyo Pro Ultra with a HID collection of its own.
        let mut found = group(vec![
            raw(r"\\?\hid#vid_1532&pid_00e5&mi_03#a#{g}", 1, 91),
            raw(r"\\?\hid#vid_1532&pid_0e08&mi_03#b#{g}", 2, 0),
        ]);
        add_cameras(
            &mut found,
            vec![cam(&kiyo_pro, 3), cam(&ultra, 2), cam(&unknown, 4)],
        );
        assert_eq!(found.len(), 3);
        let u = &found[1];
        assert_eq!(u.pid, 0x0e08);
        assert_eq!(u.collections.len(), 2);
        assert_eq!(u.collections[0].mi, Some(0));
        assert!(ks::is_camera_path(&u.collections[0].path));
        assert!(!ks::is_camera_path(&u.collections[1].path));
        assert_eq!(u.channel(), None);
        let pro = &found[2];
        assert_eq!((pro.pid, pro.link), (0x0e05, Link::Wired));
        assert_eq!(pro.category(), Some(Category::Camera));
        assert_eq!(pro.collections[0].path, kiyo_pro);
        assert_eq!(pro.container, Some(Guid(3)));
        // Enumerated twice, nothing doubles.
        let before = found.clone();
        add_cameras(&mut found, vec![cam(&kiyo_pro, 3)]);
        assert_eq!(found, before);
    }
}
