//! Simulated devices, for showing rztray and rzctl without the hardware
//! (feature `demo`; never in release builds).
//!
//! [`start`] picks catalog entries by PID. From then on enumeration lists
//! only them, each with the collections, video interface, GATT service or
//! COM port its transport needs ([`crate::io::platform`] routes the
//! system calls here), and opening one gets a simulation instead of a
//! handle:
//!
//! - 90-byte report entries talk to [`p25::SimP25`]: plausible answers to the
//!   reads (battery, DPI stages, polling rate, lighting...) and writes
//!   that stick, so settings changed in the window read back.
//! - The other families use the simulations rzproto's tests use (the
//!   AIO cooler, the Macronix and routed-output headsets, the Kitty
//!   and Bluetooth devices on the 8-byte-header GATT framing, the camera), seeded with values.
//! - Families without a simulation (`families::simulated` is false) are
//!   listed, but their reads fail like a device that does not answer.
//!
//! Nothing here touches real devices: the device locks are this
//! process's own, so a real rztray or rzctl running beside the demo is
//! not held up.

use std::io;
use std::sync::{Condvar, Mutex, OnceLock};

use crate::catalog::{self, DeviceInfo, Guid, TransportSpec};
use crate::io::ble::{GattIo, RawService};
use crate::io::ks::{PropertyIo, RawCamera};
use crate::io::serial::RawPort;
use crate::io::{path, Collection, FeatureIo, Raw};
use crate::Result;

mod families;
pub mod p25;

/// One of each kind of device, together covering every settings page of
/// rztray: Performance, Sensor, Buttons, Lighting, Keys, Scroll, Analog,
/// Laptop, Audio, Controller, Camera, Accessory and Power & device.
pub const ALL_PAGES: &[u16] = &[
    0x00e2, // Basilisk V4 Pro (mouse: scroll wheel, sensor, buttons)
    0x02cf, // Huntsman V3 Pro 8KHz (analog keyboard)
    0x02b3, // BlackWidow V4 Pro 75% (keyboard with OLED dial)
    0x02eb, // Tartarus V2 Pro (keypad)
    0x02e0, // Blade 16 (laptop)
    0x057c, // BlackShark V3 X HyperSpeed (headset, the 90-byte report)
    0x0532, // Leviathan V2 (speaker)
    0x0a4c, // Wolverine V3 Pro (controller)
    0x0e05, // Kiyo Pro (camera)
    0x00a4, // Mouse Dock Pro (dock)
    0x0f1f, // Chroma Addressable RGB Controller (ARGB)
    0x0f35, // Hanbo AIO (cooler)
    0x0f3c, // PWM PC Fan Controller (fans)
    0x0f66, // Soma Pro (chair: haptics)
];

/// The named sets [`parse`] knows.
pub const PRESETS: &[(&str, &[u16])] = &[("all-pages", ALL_PAGES), ("audio", AUDIO)];

/// The headsets and speakers of each audio family the demo simulates.
pub const AUDIO: &[u16] = &[
    0x057c, // BlackShark V3 X HyperSpeed (the 90-byte report, class 18)
    0x0532, // Leviathan V2 (the 90-byte report, class 08)
    0x0555, // BlackShark V2 Pro (Macronix)
    0x0539, // Barracuda Pro (Macronix, first dongles)
    0x0576, // BlackShark V3 Pro (routed audio output reports)
];

/// Reads a device list: a preset's name, or PIDs in hex separated by
/// commas (`00E5,025A`), or both (`all-pages,00e5`).
pub fn parse(spec: &str) -> std::result::Result<Vec<u16>, String> {
    let mut out: Vec<u16> = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let pids: Vec<u16> = match PRESETS.iter().find(|(n, _)| n.eq_ignore_ascii_case(part)) {
            Some((_, pids)) => pids.to_vec(),
            None => {
                let hex = part.trim_start_matches("0x").trim_start_matches("0X");
                let pid = u16::from_str_radix(hex, 16)
                    .map_err(|_| format!("{part:?} is neither a PID in hex nor a preset"))?;
                if catalog::by_pid(pid).is_none() {
                    return Err(format!("{pid:04X} is not in the catalog"));
                }
                vec![pid]
            }
        };
        for p in pids {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    if out.is_empty() {
        return Err("no devices given".into());
    }
    Ok(out)
}

/// Starts the demo with these catalog PIDs (once per process; a second
/// call fails). Entries rzproto cannot talk to at all are refused.
pub fn start(pids: &[u16]) -> std::result::Result<(), String> {
    let mut devices = Vec::new();
    for (n, &pid) in pids.iter().enumerate() {
        let info =
            catalog::by_pid(pid).ok_or_else(|| format!("{pid:04X} is not in the catalog"))?;
        if let TransportSpec::Unsupported(why) = info.transport {
            return Err(format!("{} cannot be simulated: {why}", info.name));
        }
        devices.push(families::device(info, n as u32 + 1));
    }
    SIM.set(Sim { devices })
        .map_err(|_| "the demo has started already".to_string())
}

/// Whether the demo runs.
pub fn active() -> bool {
    SIM.get().is_some()
}

/// The simulated devices' entries, in the order given.
pub fn devices() -> Vec<&'static DeviceInfo> {
    SIM.get()
        .map(|s| s.devices.iter().map(|d| d.info).collect())
        .unwrap_or_default()
}

/// Whether rzproto can simulate the entry's family; the others are
/// listed but do not answer.
pub fn simulated(info: &DeviceInfo) -> bool {
    families::simulated(info)
}

// ---- the simulation ------------------------------------------------------------------

static SIM: OnceLock<Sim> = OnceLock::new();

struct Sim {
    devices: Vec<Device>,
}

/// One simulated device: what enumeration lists for it, and what opening
/// each of those gets.
pub(crate) struct Device {
    pub info: &'static DeviceInfo,
    pub hid: Vec<(Raw, families::Hid)>,
    pub camera: Option<(RawCamera, crate::io::ks::fake::FakeCamera)>,
    pub gatt: Option<(RawService, families::Gatt)>,
    pub serial: Option<RawPort>,
}

/// The container id of the `n`th device.
pub(crate) fn container(n: u32) -> Guid {
    Guid(0xdead_0000_0000_0000_0000_0000_0000_0000 | n as u128)
}

/// A HID collection of the `n`th device.
pub(crate) fn hid_raw(info: &DeviceInfo, n: u32, mi: u8, col: u8, c: Collection) -> Raw {
    let path = format!(
        r"\\?\hid#vid_1532&pid_{:04x}&mi_{mi:02x}&col{col:02x}#demo&{n}&0&0000#{{4d1e55b2-f16f-11cf-88cb-001111000030}}",
        info.pid
    );
    let parsed = path::parse(&path).expect("a parsable path");
    Raw {
        parsed,
        collection: Collection {
            path,
            mi: parsed.mi,
            col: parsed.col,
            ..c
        },
        container: Some(container(n)),
        unit: None,
    }
}

/// The collections, or `None` when the demo does not run.
pub(crate) fn hid_collections() -> Option<Vec<Raw>> {
    let sim = SIM.get()?;
    Some(
        sim.devices
            .iter()
            .flat_map(|d| d.hid.iter().map(|(r, _)| r.clone()))
            .collect(),
    )
}

/// Opens a simulated collection; `None` when the demo does not run.
pub(crate) fn open_hid(path: &str) -> Option<Result<Box<dyn FeatureIo>>> {
    let sim = SIM.get()?;
    let hid = sim
        .devices
        .iter()
        .flat_map(|d| d.hid.iter())
        .find(|(r, _)| r.collection.path == path);
    Some(match hid {
        Some((_, h)) => h.open(),
        None => Err(not_here()),
    })
}

pub(crate) fn cameras() -> Option<Vec<RawCamera>> {
    let sim = SIM.get()?;
    Some(
        sim.devices
            .iter()
            .filter_map(|d| d.camera.as_ref().map(|(r, _)| r.clone()))
            .collect(),
    )
}

pub(crate) fn open_camera(path: &str) -> Option<io::Result<Box<dyn PropertyIo + Send>>> {
    let sim = SIM.get()?;
    let cam = sim
        .devices
        .iter()
        .filter_map(|d| d.camera.as_ref())
        .find(|(r, _)| r.path == path);
    Some(match cam {
        Some((_, c)) => Ok(Box::new(c.clone())),
        None => Err(io::Error::new(io::ErrorKind::NotFound, "no such camera")),
    })
}

pub(crate) fn ble_services() -> Option<Vec<RawService>> {
    let sim = SIM.get()?;
    Some(
        sim.devices
            .iter()
            .filter_map(|d| d.gatt.as_ref().map(|(r, _)| r.clone()))
            .collect(),
    )
}

pub(crate) fn open_gatt(path: &str) -> Option<io::Result<Box<dyn GattIo + Send>>> {
    let sim = SIM.get()?;
    let gatt = sim
        .devices
        .iter()
        .filter_map(|d| d.gatt.as_ref())
        .find(|(r, _)| r.path == path);
    Some(match gatt {
        Some((_, g)) => Ok(g.open()),
        None => Err(io::Error::new(io::ErrorKind::NotFound, "no such service")),
    })
}

pub(crate) fn serial_ports() -> Option<Vec<RawPort>> {
    let sim = SIM.get()?;
    Some(
        sim.devices
            .iter()
            .filter_map(|d| d.serial.clone())
            .collect(),
    )
}

pub(crate) fn open_serial(_path: &str) -> Option<Result<Box<dyn FeatureIo>>> {
    SIM.get()?;
    Some(Err(not_simulated()))
}

fn not_here() -> crate::Error {
    crate::Error::Io(io::Error::new(
        io::ErrorKind::NotFound,
        "no such simulated collection",
    ))
}

/// What a family without a simulation answers: nothing.
pub(crate) fn not_simulated() -> crate::Error {
    crate::Error::Io(io::Error::new(
        io::ErrorKind::TimedOut,
        "the demo does not simulate this device's protocol",
    ))
}

// ---- locks ----------------------------------------------------------------------------

static HELD: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FREED: Condvar = Condvar::new();

/// A device lock of this process only, held while the demo runs.
pub struct DemoLock(String);

/// Takes the lock `name`, waiting while another thread of this process
/// holds it; `None` when the demo does not run.
pub(crate) fn lock(name: &str) -> Option<DemoLock> {
    SIM.get()?;
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    while held.iter().any(|h| h == name) {
        held = FREED.wait(held).unwrap_or_else(|e| e.into_inner());
    }
    held.push(name.to_string());
    Some(DemoLock(name.to_string()))
}

impl Drop for DemoLock {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        held.retain(|h| *h != self.0);
        FREED.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_device_lists() {
        assert_eq!(parse("00e5, 025A").unwrap(), [0x00e5, 0x025a]);
        assert_eq!(parse("0x00E5,00e5").unwrap(), [0x00e5]);
        let all = parse("all-pages,00e5").unwrap();
        assert_eq!(all.len(), ALL_PAGES.len() + 1);
        assert!(parse("").is_err());
        assert!(parse("zz").is_err());
        assert!(parse("ffff").is_err());
    }
}
