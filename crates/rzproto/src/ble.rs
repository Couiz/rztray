//! An open Bluetooth LE device (docs/protocol.md, sections 1.5 and 4.9): its catalog entry,
//! its GATT service ([`crate::io::ble`]) and the 8-byte-header GATT framing
//! ([`crate::proto::p30`]).
//!
//! A device on Bluetooth has no HID channel, so it has no [`Session`]: a
//! [`BleSession`] is its open GATT service. The rules are the session's:
//! a read-only session (the dump) sends only reads, and successful reads
//! go into the device's ledger, so the write-after-read rule holds when
//! settings over Bluetooth come. For now it reads the basics: firmware,
//! serial number and battery.
//!
//! Each request listens for notifications, writes, waits for its answer
//! and stops listening: nothing listens in the background. A request
//! whose answer does not come, or comes "busy" or "failed", is sent once
//! more after 30 ms, as Synapse does.
//!
//! Every Bluetooth entry is untested: the framing follows Synapse's code,
//! not a device.
//!
//! [`Session`]: crate::Session

use std::any::Any;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::thread::sleep;
use std::time::Instant;

use crate::cap::identity::Firmware;
use crate::cap::power::Battery;
use crate::cap::{CapKind, SettingKey};
use crate::catalog::{Cap, DeviceInfo, Link, TransportSpec, Uuid};
use crate::io::ble::{self, GattIo};
use crate::io::Found;
use crate::ledger::{self, Ledger};
use crate::proto::p30::{self, cmd, Command, Feed, Framing, Pending, Reply, Request, Status};
use crate::session::Dir;
use crate::{Error, Result};

/// One GATT write or notification as it went over the air.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BleFrame {
    pub dir: Dir,
    pub bytes: Vec<u8>,
}

/// `> write 0000000000810000` and `< notify 0004...`.
impl fmt::Display for BleFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.dir {
            Dir::Out => "> write ",
            Dir::In => "< notify ",
        })?;
        for b in &self.bytes {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// The battery setting in the ledger, as on the 90-byte report.
const BATTERY: SettingKey = SettingKey::of(CapKind::Battery);

/// The entry and 8-byte-header GATT framing of a device, else why it has none.
fn ble_entry(
    info: Option<&'static DeviceInfo>,
    pid: u16,
) -> Result<(&'static DeviceInfo, Uuid, Framing)> {
    let info = info.ok_or_else(|| {
        Error::Unsupported(format!("Razer device {pid:04X} is not in the catalog"))
    })?;
    match info.transport {
        TransportSpec::Ble { service, framing } => match p30::framing(framing) {
            Some(f) => Ok((info, service, f)),
            None => Err(Error::Unsupported(format!(
                "{} talks the audio opcode set over Bluetooth, not the 8-byte-header framing",
                info.name
            ))),
        },
        _ => Err(Error::Unsupported(format!(
            "{} does not talk over Bluetooth LE",
            info.name
        ))),
    }
}

/// Whether rzproto can open this entry over Bluetooth LE (the 8-byte-header GATT framing or
/// its big-endian variant).
pub fn talks(info: &DeviceInfo) -> bool {
    matches!(info.transport, TransportSpec::Ble { framing, .. } if p30::framing(framing).is_some())
}

/// An open Bluetooth LE device.
pub struct BleSession {
    info: &'static DeviceInfo,
    pid: u16,
    service: Uuid,
    framing: Framing,
    /// The GATT service's path, when opened from enumeration.
    path: Option<String>,
    io: Box<dyn GattIo>,
    /// The last transaction id sent.
    tid: u8,
    /// The battery to ask for (`05/80`'s first), once asked.
    battery_id: Option<u8>,
    ledger: Arc<Ledger>,
    read_only: bool,
    trace: Option<Vec<BleFrame>>,
    /// The device lock, held while the session is open.
    _lock: Option<Box<dyn Any>>,
}

impl BleSession {
    /// Opens an enumerated device's GATT service, holding the device's
    /// lock. Opening sends nothing.
    pub fn open(found: &Found) -> Result<BleSession> {
        BleSession::open_locked(found, None)
    }

    /// [`BleSession::open`] for a read that may be called off: `cancel` is
    /// asked once the device's lock is held, before the GATT service is
    /// opened ([`crate::io::lock::acquire_unless`]).
    pub fn open_unless(found: &Found, cancel: &dyn Fn() -> bool) -> Result<BleSession> {
        BleSession::open_locked(found, Some(cancel))
    }

    fn open_locked(found: &Found, cancel: Option<&dyn Fn() -> bool>) -> Result<BleSession> {
        use crate::io::lock::DeviceLock;
        BleSession::open_through(
            found,
            cancel,
            |name| Ok(Box::new(DeviceLock::acquire(name)?)),
            |path, service, framing| {
                Ok(Box::new(ble::open(
                    path,
                    service,
                    framing.write,
                    framing.notify,
                )?))
            },
        )
    }

    /// Takes the device's lock with `acquire`, asks `cancel`, then opens
    /// the GATT service with `open`.
    fn open_through(
        found: &Found,
        cancel: Option<&dyn Fn() -> bool>,
        acquire: impl FnOnce(&str) -> Result<Box<dyn Any>>,
        open: impl FnOnce(&str, Uuid, Framing) -> Result<Box<dyn GattIo>>,
    ) -> Result<BleSession> {
        use crate::io::lock::{acquire_unless, lock_name_for};
        let (info, service, framing) = ble_entry(found.info, found.pid)?;
        let path = ble::service_of(found)
            .ok_or_else(|| {
                Error::Unsupported(format!(
                    "{} has no {} GATT service here; is it paired and connected?",
                    info.name, framing.name
                ))
            })?
            .path
            .clone();
        let name = lock_name_for(found, info);
        let lock = acquire_unless(|| acquire(&name), cancel)?;
        let io = open(&path, service, framing)?;
        let mut s = BleSession::open_with(found, io)?;
        s._lock = Some(lock);
        Ok(s)
    }

    /// An enumerated device over `io`, sharing the device's ledger. Takes
    /// no lock: [`BleSession::open`] does.
    pub fn open_with(found: &Found, io: Box<dyn GattIo>) -> Result<BleSession> {
        let (info, service, framing) = ble_entry(found.info, found.pid)?;
        let mut s = BleSession::new(info, service, framing, io);
        s.pid = found.pid;
        let service = ble::service_of(found);
        s.path = service.map(|c| c.path.clone());
        // The ledger of the collection it talks through, when there is one.
        s.ledger = ledger::for_device(&match service {
            Some(c) => ledger::LedgerId::of_channel(found, c),
            None => ledger::LedgerId::of(found),
        });
        Ok(s)
    }

    /// A device over `io`, with a ledger of its own.
    pub fn with_io(info: &'static DeviceInfo, io: Box<dyn GattIo>) -> Result<BleSession> {
        let (info, service, framing) = ble_entry(Some(info), info.pid)?;
        Ok(BleSession::new(info, service, framing, io))
    }

    fn new(
        info: &'static DeviceInfo,
        service: Uuid,
        framing: Framing,
        io: Box<dyn GattIo>,
    ) -> BleSession {
        BleSession {
            info,
            pid: info.pid,
            service,
            framing,
            path: None,
            io,
            // The first request gets 0.
            tid: p30::TID_WRAP - 1,
            battery_id: None,
            ledger: Arc::new(Ledger::default()),
            read_only: false,
            trace: None,
            _lock: None,
        }
    }

    pub fn info(&self) -> &'static DeviceInfo {
        self.info
    }

    pub fn pid(&self) -> u16 {
        self.pid
    }

    pub fn link(&self) -> Link {
        Link::Bluetooth
    }

    /// The GATT service.
    pub fn service(&self) -> Uuid {
        self.service
    }

    pub fn framing(&self) -> &Framing {
        &self.framing
    }

    /// The GATT service's path, when opened from enumeration.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn is_verified(&self) -> bool {
        self.info.is_verified()
    }

    /// The entry's capability of `kind`, if it has one.
    pub fn has(&self, kind: CapKind) -> Option<&'static Cap> {
        self.info.caps.iter().find(|c| c.kind() == kind)
    }

    /// Read-only mode: every request that is not a read fails before it
    /// is sent.
    pub fn set_read_only(&mut self, on: bool) {
        self.read_only = on;
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// Turns the trace on or off and returns what it recorded since the
    /// last call.
    pub fn trace(&mut self, on: bool) -> Vec<BleFrame> {
        let frames = self.trace.take().unwrap_or_default();
        if on {
            self.trace = Some(Vec::new());
        }
        frames
    }

    fn log(&mut self, dir: Dir, bytes: &[u8]) {
        if let Some(t) = &mut self.trace {
            t.push(BleFrame {
                dir,
                bytes: bytes.to_vec(),
            });
        }
    }

    fn next_tid(&mut self) -> u8 {
        self.tid = (self.tid + 1) % p30::TID_WRAP;
        self.tid
    }

    // ---- requests ----------------------------------------------------------

    /// Sends a request and returns the answer's data, failing on any
    /// status but OK. Raw access: the caller checks what it sends; a
    /// read-only session sends only reads.
    pub(crate) fn request(
        &mut self,
        cmd: Command,
        arg0: u8,
        arg1: u8,
        data: &[u8],
    ) -> Result<Vec<u8>> {
        if self.read_only && !cmd.is_read() {
            return Err(Error::ReadOnly(format!("{cmd}")));
        }
        let mut last = None;
        for attempt in 0..p30::ATTEMPTS {
            if attempt > 0 {
                sleep(p30::RETRY_GAP);
            }
            let req = Request {
                tid: self.next_tid(),
                cmd,
                arg0,
                arg1,
                data: data.to_vec(),
            };
            self.io.listen()?;
            let r = self.exchange(&req);
            self.io.unlisten();
            match r? {
                Some(Reply {
                    status: Status::Ok,
                    data,
                    ..
                }) => return Ok(data),
                Some(Reply { status, .. }) if status.unsupported() => {
                    return Err(Error::Unsupported(format!(
                        "{} does not take {cmd} over Bluetooth ({status})",
                        self.info.name
                    )))
                }
                Some(Reply { status, .. }) if status.retry() => {
                    last = Some(io::Error::other(format!(
                        "{cmd}: the device answered {status}"
                    )))
                }
                Some(Reply { status, .. }) => {
                    return Err(Error::Io(io::Error::other(format!(
                        "{cmd}: the device answered {status}"
                    ))))
                }
                None => {
                    last = Some(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("{cmd}: no answer over Bluetooth LE"),
                    ))
                }
            }
        }
        Err(Error::Io(
            last.unwrap_or_else(|| io::Error::other("no attempt")),
        ))
    }

    /// Writes one request and waits for its answer; `None` when it did
    /// not come in time.
    fn exchange(&mut self, req: &Request) -> Result<Option<Reply>> {
        for w in req.writes(&self.framing) {
            self.log(Dir::Out, &w);
            self.io.write(&w)?;
        }
        let mut pending = Pending::new(req.tid, self.framing.order);
        let deadline = Instant::now() + self.framing.timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let Some(packet) = self.io.next(left)? else {
                break;
            };
            self.log(Dir::In, &packet);
            if let Feed::Done(r) = pending.feed(&packet) {
                return Ok(Some(r));
            }
        }
        Ok(pending.give_up())
    }

    // ---- the basics ---------------------------------------------------------

    /// The firmware version, `00/81`.
    pub fn firmware(&mut self) -> Result<Firmware> {
        let d = self.request(cmd::FIRMWARE, 0, 0, &[])?;
        if d.len() < 2 {
            return Err(short(cmd::FIRMWARE, &d));
        }
        let at = |i: usize| d.get(i).copied().unwrap_or(0);
        Ok(Firmware([at(0), at(1), at(2), at(3)]))
    }

    /// The serial number, `01/83`.
    pub fn serial(&mut self) -> Result<String> {
        let d = self.request(cmd::SERIAL, 0, 0, &[])?;
        Ok(p30::serial(&d))
    }

    /// The battery Synapse asks for: the first of `05/80`'s list, else 1.
    fn battery_id(&mut self) -> u8 {
        if let Some(id) = self.battery_id {
            return id;
        }
        let id = match self.request(cmd::BATTERY_LIST, 0, 1, &[]) {
            Ok(list) => list.first().copied().unwrap_or(1),
            Err(_) => 1,
        };
        self.battery_id = Some(id);
        id
    }

    /// The battery level (`05/81`) and whether it charges (`05/85`; a
    /// failed charging read only loses the charging mark). Needs the
    /// entry's battery capability.
    pub fn battery(&mut self) -> Result<Battery> {
        if self.has(CapKind::Battery).is_none() {
            return Err(Error::Unsupported(format!(
                "{} has no battery setting",
                self.info.name
            )));
        }
        let r = self.read_battery();
        match r {
            Ok(_) => self.ledger.record(BATTERY),
            Err(_) => self.ledger.forget(BATTERY),
        }
        r
    }

    fn read_battery(&mut self) -> Result<Battery> {
        let id = self.battery_id();
        let level = self.request(cmd::BATTERY, 0, id, &[])?;
        let Some(&level) = level.first() else {
            return Err(short(cmd::BATTERY, &level));
        };
        let charging = self
            .request(cmd::CHARGING, 0, id, &[])
            .ok()
            .and_then(|d| d.first().copied())
            .is_some_and(p30::is_charging);
        Ok(Battery {
            percent: p30::battery_percent(level),
            charging,
        })
    }
}

fn short(cmd: Command, data: &[u8]) -> Error {
    Error::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{cmd}: unexpected answer {data:02x?}"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{self, Guid};
    use crate::io::ble::fake::FakeGatt;
    use crate::io::Collection;

    /// The first Bluetooth entry on the 8-byte-header GATT framing with a
    /// battery.
    fn entry() -> &'static DeviceInfo {
        catalog::all()
            .find(|d| talks(d) && d.caps.iter().any(|c| c.kind() == CapKind::Battery))
            .expect("a Bluetooth entry with a battery")
    }

    fn session(fake: &FakeGatt) -> BleSession {
        BleSession::with_io(entry(), Box::new(fake.clone())).unwrap()
    }

    fn fake() -> FakeGatt {
        let f = FakeGatt::default();
        f.answer(cmd::FIRMWARE, 0, &[1, 2, 3, 0]);
        f.answer(cmd::SERIAL, 0, b"XX0000T00001234\0");
        f.answer(cmd::BATTERY_LIST, 1, &[1]);
        f.answer(cmd::BATTERY, 1, &[0x92]);
        f.answer(cmd::CHARGING, 1, &[1]);
        f
    }

    #[test]
    fn reads_the_basics() {
        let f = fake();
        let mut s = session(&f);
        assert_eq!(s.firmware().unwrap().to_string(), "1.2.3.0");
        assert_eq!(s.serial().unwrap(), "XX0000T00001234");
        assert_eq!(
            s.battery().unwrap(),
            Battery {
                percent: 57,
                charging: true
            }
        );
        assert!(s.ledger().has(BATTERY));
        assert_eq!(
            f.writes(),
            [
                "0000000000810000",
                "0100000001830000",
                // The battery list, then battery 1 and its charging.
                "0200000005800001",
                "0300000005810001",
                "0400000005850001",
            ]
        );
        // Each request listened only while it waited.
        assert_eq!(f.listens(), 5);
        assert!(!f.is_listening());
        // The battery id is asked once.
        s.battery().unwrap();
        assert_eq!(f.writes().len(), 7);
    }

    #[test]
    fn answers_split_over_notifications() {
        let f = fake();
        f.split(true);
        let mut s = session(&f);
        s.trace(true);
        assert_eq!(s.serial().unwrap(), "XX0000T00001234");
        let frames: Vec<String> = s.trace(false).iter().map(|f| f.to_string()).collect();
        assert_eq!(
            frames,
            [
                "> write 0000000001830000",
                "< notify 0010000000000002",
                "< notify 58583030303054303030303132333400",
            ]
        );
    }

    #[test]
    fn retries_once_when_busy_or_silent() {
        let f = fake();
        f.busy(1);
        let mut s = session(&f);
        assert_eq!(s.firmware().unwrap().0, [1, 2, 3, 0]);
        assert_eq!(f.writes(), ["0000000000810000", "0100000000810000"]);

        let f = fake();
        f.silent(1);
        let mut s = session(&f);
        assert!(s.firmware().is_ok());
        assert_eq!(f.writes().len(), 2);

        // Twice silent: no answer.
        let f = fake();
        f.silent(2);
        let mut s = session(&f);
        match s.firmware() {
            Err(Error::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::TimedOut),
            r => panic!("{r:?}"),
        }
        assert!(!f.is_listening());
    }

    #[test]
    fn statuses_become_errors() {
        let f = fake();
        f.status(cmd::SERIAL, 5);
        f.status(cmd::FIRMWARE, 4);
        let mut s = session(&f);
        assert!(matches!(s.serial(), Err(Error::Unsupported(_))));
        assert!(matches!(s.firmware(), Err(Error::Io(_))));
        // Only once: "no response" is not retried.
        assert_eq!(f.writes().len(), 2);
        // A failed charging read loses only the charging mark; a failed
        // level read fails the battery and leaves the ledger.
        f.status(cmd::CHARGING, 3);
        assert!(!s.battery().unwrap().charging);
        f.status(cmd::BATTERY, 5);
        assert!(s.battery().is_err());
        assert!(!s.ledger().has(BATTERY));
    }

    #[test]
    fn read_only_sessions_send_only_reads() {
        let f = fake();
        let mut s = session(&f);
        s.set_read_only(true);
        assert!(matches!(
            s.request(Command::new(0x01, 0x02), 0, 0, &[3, 0]),
            Err(Error::ReadOnly(_))
        ));
        assert!(f.writes().is_empty());
        assert!(s.firmware().is_ok());
    }

    #[test]
    fn transaction_ids_roll_over_at_31() {
        let f = fake();
        let mut s = session(&f);
        for _ in 0..32 {
            s.firmware().unwrap();
        }
        let w = f.writes();
        assert!(w[30].starts_with("1e"));
        assert!(w[31].starts_with("00"));
    }

    #[test]
    fn opens_only_8_byte_header_entries() {
        let f = FakeGatt::default();
        // A wired entry, and a headset that talks the audio opcode set.
        let wired = catalog::by_pid(0x00e5).unwrap();
        assert!(matches!(
            BleSession::with_io(wired, Box::new(f.clone())),
            Err(Error::Unsupported(_))
        ));
        let kitty = catalog::all()
            .find(|d| {
                matches!(
                    d.transport,
                    TransportSpec::Ble {
                        framing: catalog::BleFraming::AudioOp,
                        ..
                    }
                )
            })
            .unwrap();
        assert!(!talks(kitty));
        assert!(BleSession::with_io(kitty, Box::new(f.clone())).is_err());
        // The Control Pod: big-endian lengths.
        let pod = catalog::by_pid(0x0566).unwrap();
        assert!(talks(pod));
        f.big_endian();
        f.answer(cmd::FIRMWARE, 0, &[1, 0]);
        let mut s = BleSession::with_io(pod, Box::new(f.clone())).unwrap();
        assert_eq!(s.firmware().unwrap().to_string(), "1.0.0.0");
        assert!(s.battery().is_err());
    }

    #[test]
    fn opens_an_enumerated_device() {
        let info = entry();
        let path = format!(
            r"\\?\bthledevice#{{52401523-f97c-7f90-0e7f-6c6f4e36db1c}}_dev_vid&021532_pid&{:04x}_rev&0001_aabbccddeeff#a#{{52401523-f97c-7f90-0e7f-6c6f4e36db1c}}",
            info.pid
        );
        let found = Found {
            info: Some(info),
            pid: info.pid,
            link: Link::Bluetooth,
            container: Some(Guid(0xb1e)),
            collections: vec![Collection {
                path: path.clone(),
                mi: None,
                col: None,
                usage_page: 0,
                usage: 0,
                input_len: 0,
                output_len: 0,
                feature_len: 0,
            }],
            shared: None,
        };
        // Called off while it waited for the device's lock (rztray exits
        // while rzctl holds it): the service is not opened.
        let (off, opened) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
        let open = |off_now: bool| {
            off.set(false);
            opened.set(false);
            BleSession::open_through(
                &found,
                Some(&|| off.get()),
                |_| {
                    off.set(off_now);
                    Ok(Box::new(()))
                },
                |_, _, _| {
                    opened.set(true);
                    Ok(Box::new(fake()))
                },
            )
        };
        let r = open(true);
        assert!(
            matches!(r, Err(Error::Io(ref e)) if e.kind() == std::io::ErrorKind::Interrupted),
            "{:?}",
            r.err()
        );
        assert!(!opened.get(), "the service is not opened");
        assert!(open(false).is_ok() && opened.get());
        let f = fake();
        let mut s = BleSession::open_with(&found, Box::new(f.clone())).unwrap();
        assert_eq!(s.path(), Some(path.as_str()));
        assert_eq!(s.link(), Link::Bluetooth);
        // The ledger is the device's (nothing prunes the registry between
        // the read and the second session).
        let _registry = ledger::registry_test_lock();
        s.battery().unwrap();
        let again = BleSession::open_with(&found, Box::new(f)).unwrap();
        assert!(again.ledger().has(BATTERY));
    }
}
