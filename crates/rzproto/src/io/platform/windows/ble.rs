//! The Win32 half of [`crate::io::ble`]: listing GATT services through
//! SetupDi and talking to one with the Bluetooth LE GATT API.

use std::io;
use std::time::Duration;

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};

use crate::catalog::Guid;
use crate::io::ble::*;

fn to_guid(g: Guid) -> GUID {
    GUID::from_u128(g.0)
}

/// An open GATT service: its write and notify characteristics.
pub struct GattService {
    handle: rzsys::dev::GattFile,
    write: rzsys::dev::GattCharacteristic,
    notify: rzsys::dev::GattCharacteristic,
    inbox: rzsys::dev::GattNotifications,
    /// Whether the notify characteristic's client configuration was
    /// set to notify.
    subscribed: bool,
}

impl Drop for GattService {
    fn drop(&mut self) {
        self.unlisten();
    }
}

fn not_found(what: &str, uuid: Guid) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("the device has no {what} {uuid}"),
    )
}

/// Opens a GATT service interface, finds `service` on it and its
/// characteristics `write` and `notify`. Sends nothing to the device.
pub fn open(path: &str, service: Guid, write: Guid, notify: Guid) -> io::Result<GattService> {
    let mut handle = rzsys::dev::GattFile::new(rzsys::dev::Handle::open_shared(
        path,
        GENERIC_READ | GENERIC_WRITE,
        0,
    )?)?;
    // From here the handle is closed on every return.
    let services = handle.gatt_services()?;
    let svc = services
        .iter()
        .find(|x| x.uuid() == service.0)
        .copied()
        .ok_or_else(|| not_found("GATT service", service))?;
    let chars = handle.gatt_characteristics(&svc)?;
    let find = |want: Guid| {
        chars
            .iter()
            .find(|c| c.uuid() == want.0)
            .copied()
            .ok_or_else(|| not_found("characteristic", want))
    };
    Ok(GattService {
        write: find(write)?,
        notify: find(notify)?,
        handle,
        inbox: rzsys::dev::GattNotifications::default(),
        subscribed: false,
    })
}

impl GattService {
    /// Sets the notify characteristic's client configuration to
    /// notify (or indicate, when it only indicates). Windows may do
    /// this itself on registration; doing it again is harmless.
    fn subscribe(&mut self) -> io::Result<()> {
        let notify = self.notify;
        let descs = self.handle.gatt_descriptors(&notify)?;
        let Some(cccd) = descs.iter().find(|d| d.is_client_configuration()) else {
            return Ok(());
        };
        self.handle.gatt_subscribe(cccd, notify.is_notifiable())
    }
}

impl GattIo for GattService {
    fn listen(&mut self) -> io::Result<()> {
        self.inbox.clear();
        if self.handle.is_listening() {
            return Ok(());
        }
        if !self.subscribed {
            self.subscribe()?;
            self.subscribed = true;
        }
        self.handle.gatt_register(&self.notify, &self.inbox)?;
        Ok(())
    }

    fn unlisten(&mut self) {
        self.handle.gatt_unregister();
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.handle.gatt_write(&self.write, bytes)
    }

    fn next(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        if !self.handle.is_listening() {
            return Ok(None);
        }
        Ok(self.inbox.next(timeout))
    }
}

/// The connected Razer devices' interfaces of one GATT service, and
/// whether every interface the system listed was read.
fn list(service: Guid) -> (Vec<RawService>, bool) {
    let class = to_guid(service);
    let Ok((found, complete)) = rzsys::dev::setup::interfaces(&class, true, |path, devinst| {
        parse_path(path).is_some_and(|p| RAZER_VIDS.contains(&p.vid))
            && !rzsys::dev::setup::disconnected(devinst)
    }) else {
        return (Vec::new(), false);
    };
    (
        found
            .into_iter()
            .map(|i| RawService {
                parsed: parse_path(&i.path).expect("accepted GATT path"),
                path: i.path,
                container: i.container.map(Guid),
            })
            .collect(),
        complete,
    )
}
/// The GATT services of connected Razer devices, for every service the
/// catalog names. Opens nothing: SetupDi only.
/// Whether every listing was read in full beside them.
pub fn services() -> (Vec<RawService>, bool) {
    let mut out = Vec::new();
    let mut complete = true;
    for &service in catalog_services() {
        let (found, read) = list(service);
        out.extend(found);
        complete &= read;
    }
    (out, complete)
}
