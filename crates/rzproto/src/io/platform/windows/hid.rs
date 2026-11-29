//! Windows HID transport over `hid.dll`. No Razer driver involved.

use std::io;
use std::time::Duration;

use windows_sys::Win32::Devices::HumanInterfaceDevice::HIDP_CAPS;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;

use crate::catalog::{self, Category, DeviceInfo, Guid, Link};
use crate::io::lock::{lock_name, lock_name_for, DeviceLock};
use crate::io::path::{self, HidPath};
use crate::io::{Collection, FeatureIo, Found, Raw, ReportIo, Shape, Transport};
use crate::proto::p25::{P25, REPORT_LEN};
use crate::{
    Device, Error, Keyboard, Result, KBD_PID_DONGLE, KBD_PID_WIRED, PID_DONGLE, PID_WIRED,
    VENDOR_ID,
};

/// Report ID 0 plus the 90-byte Razer report.
const FEATURE_LEN: usize = REPORT_LEN + 1;

/// An open collection's handle for feature reports. Holds no lock: a
/// [`crate::Session`] holds its device's.
pub struct HidIo {
    handle: rzsys::dev::Handle,
    /// The collection's feature report length, report id included.
    feature_len: usize,
}

impl FeatureIo for HidIo {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        self.handle.set_feature(buf)
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.handle.get_feature(buf)
    }

    fn feature_len(&self) -> Option<usize> {
        Some(self.feature_len)
    }
}

/// Opens a collection for feature reports, checking that its feature
/// report is `feature_len` bytes (report id included).
pub fn open_io(path: &str, feature_len: usize) -> crate::Result<Box<dyn FeatureIo>> {
    let handle = open_path(path).ok_or_else(io::Error::last_os_error)?;
    let io = HidIo {
        handle,
        feature_len,
    };
    match caps(&io.handle).map(|c| c.FeatureReportByteLength as usize) {
        Some(n) if n == feature_len => Ok(Box::new(io)),
        n => Err(Error::Unsupported(format!(
            "the collection's feature report is {} bytes, not {feature_len}",
            n.unwrap_or(0)
        ))),
    }
}

// ---- output and input reports (docs/protocol.md, section 1.4) ---------------------

/// How long a `WriteFile` of an output report may take before it is
/// cancelled: a device that does not take the report.
const WRITE_TIMEOUT_MS: u32 = 1000;

/// An open collection for output and input reports, and feature reports.
/// The handle is overlapped, so a read waits only as long as the request
/// allows and is cancelled after that; nothing reads in between. Holds
/// no lock: a [`crate::Session`] holds its device's.
///
/// The `HidD_*` calls go through the same handle. They wait for their
/// own completion, which is safe because no other I/O is ever pending on
/// it: each `ReadFile` and `WriteFile` has finished, or been cancelled
/// and finished, before its method returns.
pub struct HidReportIo {
    /// The handle and private event of the one overlapped I/O at a time.
    file: rzsys::dev::OverlappedFile,
    feature_len: usize,
    output_len: usize,
    input_len: usize,
}

impl HidReportIo {
    /// `buf`, padded with zeros to the collection's output report length:
    /// Windows takes output reports only at that length.
    fn padded(&self, buf: &[u8]) -> Vec<u8> {
        let mut out = buf.to_vec();
        if out.len() < self.output_len {
            out.resize(self.output_len, 0);
        }
        out
    }
}

impl FeatureIo for HidReportIo {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        self.file.set_feature(buf)
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.file.get_feature(buf)
    }

    fn feature_len(&self) -> Option<usize> {
        Some(self.feature_len)
    }

    fn reports(&mut self) -> Option<&mut dyn ReportIo> {
        Some(self)
    }
}

impl ReportIo for HidReportIo {
    fn write_output(&mut self, buf: &[u8]) -> io::Result<()> {
        let out = self.padded(buf);
        let n = self.file.write_overlapped(WRITE_TIMEOUT_MS, &out)?;
        match n {
            Some(_) => Ok(()),
            None => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the device did not take the output report",
            )),
        }
    }

    fn set_output(&mut self, buf: &[u8]) -> io::Result<()> {
        let out = self.padded(buf);
        self.file.set_output_report(&out)
    }

    fn read_input(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        if self.input_len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the collection has no input reports",
            ));
        }
        // ReadFile takes a buffer of the collection's input report length.
        let mut buf = vec![0u8; self.input_len];
        let ms = timeout.as_millis().min(u32::MAX as u128 - 1) as u32;
        let n = self.file.read_overlapped(ms, &mut buf)?;
        Ok(n.map(|n| {
            buf.truncate(n);
            buf
        }))
    }

    fn get_input(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.file.get_input_report(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush_hid()
    }

    fn input_len(&self) -> Option<usize> {
        Some(self.input_len)
    }
}

/// Opens a collection as a channel of `shape`, checking that it fits.
/// Channels with output or input reports get an overlapped handle
/// ([`HidReportIo`]); feature-only channels a plain one, and the exact
/// 90-byte report frame goes through [`open_io`], as before.
pub fn open_channel(path: &str, shape: &Shape) -> crate::Result<Box<dyn FeatureIo>> {
    if !shape.reports() && shape.exact && shape.usage.is_none() {
        return open_io(path, shape.feature as usize);
    }
    let unfit = |c: Option<HIDP_CAPS>| {
        let c = c.unwrap_or_default();
        Error::Unsupported(format!(
            "the collection has feature {}, output {}, input {} bytes, usage {:04x}:{:04x}; the channel needs {shape}",
            c.FeatureReportByteLength,
            c.OutputReportByteLength,
            c.InputReportByteLength,
            c.UsagePage,
            c.Usage
        ))
    };
    let fits = |c: &HIDP_CAPS| {
        shape.fits_lens(
            c.FeatureReportByteLength,
            c.OutputReportByteLength,
            c.InputReportByteLength,
            (c.UsagePage, c.Usage),
        )
    };
    if !shape.reports() {
        let handle = open_path(path).ok_or_else(io::Error::last_os_error)?;
        let mut io = HidIo {
            handle,
            feature_len: 0,
        };
        return match caps(&io.handle) {
            Some(c) if fits(&c) => {
                // Longer than the family's report, maybe: the port pads.
                io.feature_len = c.FeatureReportByteLength as usize;
                Ok(Box::new(io))
            }
            c => Err(unfit(c)),
        };
    }
    let handle = open_path_flags(path, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED)
        .or_else(|| open_path_flags(path, 0, FILE_FLAG_OVERLAPPED))
        .ok_or_else(io::Error::last_os_error)?;
    let file = rzsys::dev::OverlappedFile::new(handle)?;
    let mut io = HidReportIo {
        file,
        feature_len: 0,
        output_len: 0,
        input_len: 0,
    };
    match io.file.hid_caps() {
        Some(c) if fits(&c) => {
            io.feature_len = c.FeatureReportByteLength as usize;
            io.output_len = c.OutputReportByteLength as usize;
            io.input_len = c.InputReportByteLength as usize;
            Ok(Box::new(io))
        }
        c => Err(unfit(c)),
    }
}

/// An open configuration collection, holding its device's lock.
pub struct HidTransport {
    io: HidIo,
    link: Link,
    path: String,
    feature_len: usize,
    _lock: DeviceLock,
}

impl HidTransport {
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The collection's feature report length, report id included.
    pub fn feature_len(&self) -> usize {
        self.feature_len
    }
}

impl FeatureIo for HidTransport {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        self.io.set_feature(buf)
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.io.get_feature(buf)
    }

    fn feature_len(&self) -> Option<usize> {
        Some(self.feature_len)
    }
}

impl Transport for HidTransport {
    fn set_feature(&mut self, report: &[u8; REPORT_LEN]) -> io::Result<()> {
        let mut buf = [0u8; FEATURE_LEN];
        buf[1..].copy_from_slice(report);
        FeatureIo::set_feature(self, &buf)
    }

    fn get_feature(&mut self) -> io::Result<[u8; REPORT_LEN]> {
        let mut buf = [0u8; FEATURE_LEN];
        FeatureIo::get_feature(self, &mut buf)?;
        let mut out = [0u8; REPORT_LEN];
        out.copy_from_slice(&buf[1..]);
        Ok(out)
    }

    fn link(&self) -> Link {
        self.link
    }

    fn feature_io(&mut self) -> Option<&mut dyn FeatureIo> {
        Some(self)
    }
}

// ---- the old API: the two verified devices ---------------------------------------

/// Opens the mouse, preferring the cable over the dongle.
pub fn open() -> Result<Device<HidTransport>> {
    // Only a missing cable falls back: a lock timeout on it stays an error.
    match open_pid(PID_WIRED) {
        Err(Error::NotFound) => open_pid(PID_DONGLE),
        r => r,
    }
}

/// Opens the mouse's configuration collection (MI_03) of one product id.
pub fn open_pid(pid: u16) -> Result<Device<HidTransport>> {
    let info = verified(pid, Category::Mouse).ok_or(Error::NotFound)?;
    let (transport, p25) = open_entry(info).ok_or(Error::NotFound)??;
    Ok(Device::with_entry(transport, info, p25))
}

/// Opens the BlackWidow V3 Pro, preferring the cable over the dongle.
pub fn open_keyboard() -> Result<Keyboard<HidTransport>> {
    match open_keyboard_pid(KBD_PID_WIRED) {
        Err(Error::KeyboardNotFound) => open_keyboard_pid(KBD_PID_DONGLE),
        r => r,
    }
}

/// Opens the keyboard's configuration collection (MI_02) of one product id.
pub fn open_keyboard_pid(pid: u16) -> Result<Keyboard<HidTransport>> {
    let info = verified(pid, Category::Keyboard).ok_or(Error::KeyboardNotFound)?;
    let (transport, p25) = open_entry(info).ok_or(Error::KeyboardNotFound)??;
    Ok(Keyboard::with_entry(transport, info, p25))
}

/// A verified 90-byte report entry of `category`.
fn verified(pid: u16, category: Category) -> Option<&'static DeviceInfo> {
    catalog::by_pid(pid).filter(|i| i.is_verified() && i.category == category && i.p25().is_some())
}

/// Opens an entry's channel collection by its interface, as before the
/// catalog: the first collection on that interface whose feature report
/// fits the frame. `None` when there is none; an error when the lock could
/// not be taken.
fn open_entry(info: &'static DeviceInfo) -> Option<Result<(HidTransport, P25)>> {
    let (frame, tid, timing) = info.p25()?;
    let mi = info.iface()?;
    let paths = match interfaces(false) {
        Ok((p, _)) => p,
        Err(e) => return Some(Err(e)),
    };
    let candidates: Vec<String> = paths
        .into_iter()
        .filter(|(_, p, ..)| !p.bluetooth && p.pid == info.pid && p.mi == Some(mi))
        .map(|(path, ..)| path)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let lock = match DeviceLock::acquire(&lock_name(info)) {
        Ok(l) => l,
        Err(e) => return Some(Err(e)),
    };
    let t = open_collection(candidates, frame.buf_len(), info.link, lock)?;
    Some(Ok((t, P25::new(frame, tid, timing))))
}

/// The first of `paths` that opens and has a feature report of
/// `feature_len` bytes.
fn open_collection(
    paths: Vec<String>,
    feature_len: usize,
    link: Link,
    lock: DeviceLock,
) -> Option<HidTransport> {
    for path in paths {
        let Some(handle) = open_path(&path) else {
            continue;
        };
        if caps(&handle).map(|c| c.FeatureReportByteLength as usize) == Some(feature_len) {
            return Some(HidTransport {
                io: HidIo {
                    handle,
                    feature_len,
                },
                link,
                path,
                feature_len,
                _lock: lock,
            });
        }
    }
    None
}

// ---- the catalog API ------------------------------------------------------------

/// Opens the channel collection of an enumerated device, holding its lock,
/// and the 90-byte report channel its entry describes.
pub fn open_found(found: &Found) -> Result<(HidTransport, P25)> {
    let info = found.info.ok_or_else(|| {
        Error::Unsupported(format!(
            "Razer device {:04X} is not in the catalog",
            found.pid
        ))
    })?;
    let (frame, tid, timing) = info.p25().ok_or_else(|| {
        Error::Unsupported(format!("{} does not talk the 90-byte report", info.name))
    })?;
    if found.is_guest() && !crate::io::duallink::reachable(info) {
        return Err(Error::Unsupported(format!(
            "{} cannot be reached through the dongle of {:04X}",
            info.name,
            found.usb_pid()
        )));
    }
    // A guest on a DualLink dongle gets the dongle's collection and lock.
    let channel = found.channel().ok_or_else(|| {
        Error::Unsupported(format!("{} has no configuration collection", info.name))
    })?;
    let lock = DeviceLock::acquire(&lock_name_for(found, info))?;
    let t = open_collection(
        vec![channel.path.clone()],
        frame.buf_len(),
        found.link,
        lock,
    )
    .ok_or(Error::NotFound)?;
    Ok((t, P25::new(frame, tid, timing)))
}

/// Every Razer HID collection: parsed path, usage and report lengths
/// (opened with access 0, which sends nothing), and container id. False
/// beside them when an interface the system listed could not be read (a
/// device may be missing), or a collection could not be opened or its
/// capabilities queried (its lengths are zero, and it may be the one the
/// device is talked to through: the pass is retried).
pub(crate) fn collections() -> Result<(Vec<Raw>, bool)> {
    let mut out = Vec::new();
    let (interfaces, mut complete) = interfaces(true)?;
    for (path, parsed, container, unit) in interfaces {
        let caps = open_path_with(&path, 0).and_then(|h| caps(&h));
        complete &= caps.is_some();
        let caps = caps.unwrap_or_default();
        out.push(Raw {
            parsed,
            collection: Collection {
                path,
                mi: parsed.mi,
                col: parsed.col,
                usage_page: caps.UsagePage,
                usage: caps.Usage,
                input_len: caps.InputReportByteLength,
                output_len: caps.OutputReportByteLength,
                feature_len: caps.FeatureReportByteLength,
            },
            container,
            unit,
        });
    }
    Ok((out, complete))
}

fn open_path_with(path: &str, access: u32) -> Option<rzsys::dev::Handle> {
    open_path_flags(path, access, 0)
}

pub(super) fn open_path_flags(path: &str, access: u32, flags: u32) -> Option<rzsys::dev::Handle> {
    rzsys::dev::Handle::open_shared(path, access, flags).ok()
}
/// Opens for reading and writing, else with access 0 (feature reports
/// still work on collections Windows keeps for itself).
fn open_path(path: &str) -> Option<rzsys::dev::Handle> {
    open_path_with(path, GENERIC_READ | GENERIC_WRITE).or_else(|| open_path_with(path, 0))
}

pub(super) fn caps(handle: &rzsys::dev::Handle) -> Option<HIDP_CAPS> {
    handle.hid_caps()
}

/// Path, parsed path and (when `containers`) container id of every
/// present HID collection with Razer's vendor id, and whether every
/// interface the system listed was read (false when a detail query or the
/// listing itself failed part way).
///
/// A collection Windows gave no container id for gets its USB device
/// node's instance id instead ([`path::usb_unit`]: read from the device
/// tree, nothing is sent), so two units of one PID stay two devices.
#[allow(clippy::type_complexity)]
fn interfaces(
    containers: bool,
) -> Result<(Vec<(String, HidPath, Option<Guid>, Option<String>)>, bool)> {
    let (found, complete) =
        rzsys::dev::setup::interfaces(&rzsys::dev::setup::hid_class(), containers, |path, _| {
            path::parse(path).is_some_and(|p| p.vid == VENDOR_ID)
        })?;
    Ok((
        found
            .into_iter()
            .map(|i| {
                let parsed = path::parse(&i.path).expect("accepted HID path");
                let unit = if containers && i.container.is_none() {
                    let ancestors = rzsys::dev::setup::ancestor_ids(i.devinst);
                    path::usb_unit(&ancestors, parsed.vid, parsed.pid)
                } else {
                    None
                };
                (i.path, parsed, i.container.map(Guid), unit)
            })
            .collect(),
        complete,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The USB device node of every Razer HID collection plugged in, as
    /// it stands in for a missing container id: read-only (SetupDi and
    /// the device tree). Collections of one container must share one. Run
    /// the test exe on Windows with `--ignored --nocapture usb_units`.
    #[test]
    #[ignore = "reads the device tree of this machine"]
    fn usb_units_follow_the_containers() {
        let (found, _) =
            rzsys::dev::setup::interfaces(&rzsys::dev::setup::hid_class(), true, |path, _| {
                path::parse(path).is_some_and(|p| p.vid == VENDOR_ID)
            })
            .unwrap();
        let mut units: Vec<(Option<u128>, u16, Option<String>)> = Vec::new();
        for i in found {
            let parsed = path::parse(&i.path).unwrap();
            let ancestors = rzsys::dev::setup::ancestor_ids(i.devinst);
            let unit = path::usb_unit(&ancestors, parsed.vid, parsed.pid);
            println!("{:04x} {:?} {unit:?}", parsed.pid, parsed.mi);
            if !parsed.bluetooth {
                assert!(unit.is_some(), "{ancestors:?}");
            }
            units.push((i.container, parsed.pid, unit));
        }
        for (container, pid, unit) in &units {
            for (c, p, u) in &units {
                if container.is_some() && p == pid {
                    assert_eq!(c == container, u == unit, "{pid:04x}");
                }
            }
        }
    }
}
