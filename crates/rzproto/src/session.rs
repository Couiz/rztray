//! An open device: its catalog entry, the channel collection, the
//! 90-byte report engine, the write-after-read ledger, read-only mode and an
//! optional trace of every frame (docs/protocol.md, section 5).
//!
//! Capability code ([`crate::cap`]) runs over a session. The rules live
//! here:
//!
//! - **Write-after-read.** On entries that are not verified, a write
//!   whose [`SettingKey`] was not read successfully first fails with
//!   [`Error::NotRead`] before any I/O, and the setting is read back after
//!   the write ([`Error::NotKept`] when the device answers with something
//!   else). Verified entries skip both, so their traffic is unchanged.
//!   The only exceptions are the writes the firmware gives no way to read
//!   back in full, each one an [`Unreadable`] (that type lists them all).
//!   They are of two kinds:
//!   - **No read-back at all** (every variant but
//!     [`Unreadable::FanSpeed`]): they go through
//!     [`Session::may_write_unreadable`], which still refuses them in
//!     read-only mode and, where the entry has a read that shows the
//!     device answers that family (the variant's gate), still needs it
//!     first; mute LEDs and the Macronix dongles' remote mode have no
//!     gate. Nothing is read back after them; their functions say so.
//!     Remote mode ([`Unreadable::RemoteMode`]) is the only one that
//!     goes out on its own, before each command of its family, reads
//!     included.
//!   - **Partly read back** ([`Unreadable::FanSpeed`]): the write goes
//!     through [`Session::may_write`] like any other, so its setting must
//!     be read first, and the part that has a read (the fan's manual
//!     mode) is read back with [`Session::kept`]. The part that has none
//!     (the speed) is not checked, and the function returns the variant
//!     to say so ([`crate::cap::fans::set_fan_checked`]).
//! - **Read-only mode.** Any request that is not a read (the 90-byte report: a
//!   command id without bit 7; the other families mark their requests)
//!   fails with [`Error::ReadOnly`] before I/O.
//!
//! The HID families other than the 90-byte report (docs/protocol.md, section 1.4) open
//! the collection their family file names ([`crate::proto::FamilyChannel`])
//! and send their requests through a [`Port`]: raw feature reports of any
//! id and length, output reports, and input reports read only while a
//! request waits for its answer. The rules above apply to them the same
//! way. A [`Port`] also reaches the entry's auxiliary collection
//! ([`Session::aux`]), for the families that use two.
//!
//! Entries with a serial transport open their device's COM port instead
//! ([`crate::io::serial`]): its packets go through a [`Port`] as output
//! and input reports. So do the writes and notifications of the
//! Bluetooth LE entries that talk the audio opcode set (the Kitty
//! headsets), whose session opens their GATT service
//! ([`crate::io::ble::GattReports`]). The other Bluetooth entries talk
//! the 8-byte-header GATT framing through a [`crate::BleSession`].

use std::any::Any;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::cap::{CapKind, SettingKey};
use crate::catalog::{
    BleFraming, Cap, Category, DeviceInfo, HidChannel, Link, P25Frame, Provenance,
    Status as EntryStatus, TidPolicy, Timing, TransportSpec,
};
use crate::io::{ble, duallink, serial, Collection, FeatureIo, Found, ReportIo, Shape, Shared};
use crate::ledger::{self, Ledger};
use crate::proto::p25::{Command, Report, Status, P25};
use crate::proto::{self, FamilyChannel};
use crate::{Error, Result};

/// Which way a frame went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// A request.
    Out,
    /// An answer.
    In,
}

/// Which kind of HID report a frame was, and how it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// A feature report: `HidD_SetFeature` out, `HidD_GetFeature` in.
    Feature,
    /// An output report written with `WriteFile`, or an input report
    /// read with `ReadFile`.
    Report,
    /// An output report sent with `HidD_SetOutputReport`, or an input
    /// report asked for with `HidD_GetInputReport`.
    Control,
}

/// One HID buffer as it went over the wire, report id first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub dir: Dir,
    pub via: Via,
    pub bytes: Vec<u8>,
}

/// `> 00...` and `< 00...` for feature reports; output and input reports
/// say how they went (`> out`, `< in`, `> set-out`, `< get-in`).
impl fmt::Display for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match (self.dir, self.via) {
            (Dir::Out, Via::Feature) => "> ",
            (Dir::In, Via::Feature) => "< ",
            (Dir::Out, Via::Report) => "> out ",
            (Dir::In, Via::Report) => "< in ",
            (Dir::Out, Via::Control) => "> set-out ",
            (Dir::In, Via::Control) => "< get-in ",
        })?;
        for b in &self.bytes {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Records the frames that pass through.
struct Tracing<'a> {
    io: &'a mut dyn FeatureIo,
    log: &'a mut Vec<Frame>,
}

impl FeatureIo for Tracing<'_> {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        self.log.push(Frame {
            dir: Dir::Out,
            via: Via::Feature,
            bytes: buf.to_vec(),
        });
        self.io.set_feature(buf)
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.io.get_feature(buf)?;
        self.log.push(Frame {
            dir: Dir::In,
            via: Via::Feature,
            bytes: buf.to_vec(),
        });
        Ok(())
    }

    fn feature_len(&self) -> Option<usize> {
        self.io.feature_len()
    }
}

/// The identity read sent to each candidate collection when several fit
/// and none is on the entry's interface: firmware, `00/81`, which is also
/// what Synapse sends when it opens a device.
pub const PROBE: Command = Command::new(0x00, 0x81, 2);

/// A stand-in entry for a Razer PID the catalog does not know, so `dump`
/// can send it the identity reads and the probe: the standard 90-byte report
/// frame with Synapse's rolling transaction id, untested, no
/// capabilities.
pub static UNKNOWN_P25: DeviceInfo = DeviceInfo {
    pid: 0,
    name: "Unknown Razer device",
    product: 0,
    category: Category::Other,
    link: Link::Wired,
    status: EntryStatus::FromSynapse,
    provenance: Provenance::Family,
    transport: TransportSpec::Hid {
        iface: None,
        channel: HidChannel::P25 {
            frame: P25Frame::STANDARD,
            tid: TidPolicy::Rolling { or: 0, wrap: 31 },
            timing: Timing::WIRED,
        },
        aux: None,
    },
    caps: &[],
    lock: None,
};

/// An open device.
pub struct Session {
    info: &'static DeviceInfo,
    pid: u16,
    link: Link,
    channel: Option<Collection>,
    /// Set on the devices of a DualLink dongle that carries two.
    shared: Option<Shared>,
    io: Box<dyn FeatureIo>,
    /// The 90-byte report engine; `None` on the other families' channels.
    p25: Option<P25>,
    aux: Aux,
    ledger: Arc<Ledger>,
    read_only: bool,
    trace: Option<Vec<Frame>>,
    /// The device lock, held while the session is open.
    _lock: Option<Box<dyn Any>>,
}

/// A session's auxiliary collection.
enum Aux {
    /// The entry names none.
    None,
    Open {
        /// `None` when the session was not opened from enumeration.
        collection: Option<Collection>,
        io: Box<dyn FeatureIo>,
    },
    /// The entry names one, but it is not there or did not open: why.
    Missing(String),
}

/// Opens one collection for feature reports.
pub type Opener<'a> = dyn FnMut(&Collection) -> Result<Box<dyn FeatureIo>> + 'a;

/// Opens one collection as a channel of a [`Shape`]: for output and input
/// reports when the shape has them.
pub type ShapedOpener<'a> = dyn FnMut(&Collection, &Shape) -> Result<Box<dyn FeatureIo>> + 'a;

impl Session {
    /// Opens an enumerated device through its catalog entry, holding the
    /// device's lock.
    pub fn open(found: &Found) -> Result<Session> {
        let info = found.info.ok_or_else(|| {
            Error::Unsupported(format!(
                "Razer device {:04X} is not in the catalog",
                found.pid
            ))
        })?;
        Session::open_as(found, info)
    }

    /// Opens an enumerated device as `info`, which may be another entry
    /// than its own (for example [`UNKNOWN_P25`] for a PID the catalog does
    /// not know).
    pub fn open_as(found: &Found, info: &'static DeviceInfo) -> Result<Session> {
        Session::open_locked(found, info, None)
    }

    /// [`Session::open`] for a read that may be called off: `cancel` is
    /// asked once the device's lock is held, before any probe or request
    /// ([`crate::io::lock::acquire_unless`]).
    pub fn open_unless(found: &Found, cancel: &dyn Fn() -> bool) -> Result<Session> {
        let info = found.info.ok_or_else(|| {
            Error::Unsupported(format!(
                "Razer device {:04X} is not in the catalog",
                found.pid
            ))
        })?;
        Session::open_locked(found, info, Some(cancel))
    }

    fn open_locked(
        found: &Found,
        info: &'static DeviceInfo,
        cancel: Option<&dyn Fn() -> bool>,
    ) -> Result<Session> {
        use crate::io::lock::{acquire_unless, lock_name_for, DeviceLock};
        // Checked before the lock is taken, and used once it is held.
        let engine = engine(info)?;
        check_guest(found, info)?;
        // A stand-in entry locks the device's own PID; both devices of a
        // DualLink dongle lock the dongle.
        let name = lock_name_for(found, info);
        let lock = acquire_unless(|| DeviceLock::acquire(&name), cancel)?;
        let open: &mut ShapedOpener<'_> = &mut |c, shape| match info.transport {
            TransportSpec::Serial { framing } => serial::open(&c.path, framing),
            TransportSpec::Ble { service, .. } => {
                use crate::proto::kitty;
                ble::open_reports(&c.path, service, kitty::WRITE, kitty::NOTIFY)
            }
            _ => crate::io::hid::open_channel(&c.path, shape),
        };
        let mut s = Session::open_engine(found, info, engine, open)?;
        s._lock = Some(Box::new(lock));
        Ok(s)
    }

    /// Opens an enumerated device as `info`, opening collections with
    /// `open`. Chooses the channel collection: one whose feature report
    /// fits the entry's frame, on the entry's interface when one is there
    /// (verified entries take only that one); else the only one that fits;
    /// else the first that answers an identity read ([`PROBE`]). Takes no
    /// lock: [`Session::open`] does.
    ///
    /// A guest on a DualLink dongle gets the collection its dongle would
    /// get, and opens only when its entry's transaction ids reach its kind
    /// of device through the dongle ([`duallink::reachable`]).
    ///
    /// Entries of the other HID families choose by their family's
    /// [`Shape`] the same way ([`Session::open_shaped`]).
    pub fn open_with(
        found: &Found,
        info: &'static DeviceInfo,
        open: &mut Opener<'_>,
    ) -> Result<Session> {
        Session::open_shaped(found, info, &mut |c, _| open(c))
    }

    /// [`Session::open_with`], with an opener that is told what each
    /// collection must offer.
    ///
    /// The other HID families take the collections that fit their
    /// family's [`Shape`] ([`Found::candidates`]: vendor usage pages and
    /// exact lengths first), the one on the entry's interface when there
    /// is one (verified entries only that one), else the only or best
    /// fit, or, when the family has a probe and several fit, the first
    /// that answers it. The entry's auxiliary collection, when it names
    /// one, is opened too; a missing one does not stop the session
    /// ([`Session::aux`] says why).
    pub fn open_shaped(
        found: &Found,
        info: &'static DeviceInfo,
        open: &mut ShapedOpener<'_>,
    ) -> Result<Session> {
        let engine = engine(info)?;
        check_guest(found, info)?;
        Session::open_engine(found, info, engine, open)
    }

    /// [`Session::open_shaped`] with the entry's engine, for a device
    /// that passed [`check_guest`].
    fn open_engine(
        found: &Found,
        info: &'static DeviceInfo,
        engine: Engine,
        open: &mut ShapedOpener<'_>,
    ) -> Result<Session> {
        let hint = match found.channel_entry() {
            Some(dongle) if found.is_guest() => dongle,
            _ => info,
        };
        let (channel, io, p25) = match engine {
            Engine::P25(mut p25) => {
                let shape = Shape::feature(p25.frame.buf_len() as u16).exact();
                let (c, io) = choose(found, hint, &mut p25, &mut |c| open(c, &shape))?;
                (c, io, Some(p25))
            }
            Engine::Family(fam) => {
                let (c, io) = choose_family(found, hint, &fam, open)?;
                (c, io, None)
            }
            Engine::Serial => {
                let c = serial::port_of(found).ok_or_else(|| {
                    Error::Unsupported(format!(
                        "{} has no COM port: Windows lists none for it",
                        found.name()
                    ))
                })?;
                (c.clone(), open(c, &serial::SHAPE)?, None)
            }
            Engine::Gatt => {
                let c = ble::service_of(found).ok_or_else(|| {
                    Error::Unsupported(format!(
                        "{} has no GATT service here; is it paired and connected?",
                        found.name()
                    ))
                })?;
                (c.clone(), open(c, &ble::SHAPE)?, None)
            }
        };
        let aux = open_aux(found, info, &channel, open);
        let ledger = ledger::for_device(&ledger::LedgerId::of_channel(found, &channel));
        Ok(Session {
            info,
            pid: found.pid,
            link: found.link,
            channel: Some(channel),
            shared: found.shared,
            io,
            p25,
            aux,
            ledger,
            read_only: false,
            trace: None,
            _lock: None,
        })
    }

    /// A session over an already open channel, with a ledger of its own.
    pub fn with_io(info: &'static DeviceInfo, link: Link, io: Box<dyn FeatureIo>) -> Result<Self> {
        let p25 = match engine(info)? {
            Engine::P25(p25) => Some(p25),
            Engine::Family(_) | Engine::Serial | Engine::Gatt => None,
        };
        Ok(Session::new(info, link, io, p25))
    }

    /// A session with a given 90-byte report engine (the legacy types choose
    /// their own transaction id).
    pub(crate) fn with_p25(
        info: &'static DeviceInfo,
        link: Link,
        io: Box<dyn FeatureIo>,
        p25: P25,
    ) -> Session {
        Session::new(info, link, io, Some(p25))
    }

    fn new(
        info: &'static DeviceInfo,
        link: Link,
        io: Box<dyn FeatureIo>,
        p25: Option<P25>,
    ) -> Session {
        Session {
            info,
            pid: info.pid,
            link,
            channel: None,
            shared: None,
            io,
            p25,
            aux: Aux::None,
            ledger: Arc::new(Ledger::default()),
            read_only: false,
            trace: None,
            _lock: None,
        }
    }

    /// The same session with `io` as its auxiliary collection (sessions
    /// built over an open channel, and tests).
    pub fn with_aux(mut self, io: Box<dyn FeatureIo>) -> Session {
        self.aux = Aux::Open {
            collection: None,
            io,
        };
        self
    }

    pub fn info(&self) -> &'static DeviceInfo {
        self.info
    }

    /// The connected PID (the entry's, except for a stand-in entry).
    pub fn pid(&self) -> u16 {
        self.pid
    }

    pub fn link(&self) -> Link {
        self.link
    }

    /// The collection commands go through, when opened from enumeration.
    pub fn channel(&self) -> Option<&Collection> {
        self.channel.as_ref()
    }

    /// The auxiliary collection, when it is open and the session was
    /// opened from enumeration.
    pub fn aux_collection(&self) -> Option<&Collection> {
        match &self.aux {
            Aux::Open { collection, .. } => collection.as_ref(),
            _ => None,
        }
    }

    /// Set when the device is one of two on a DualLink dongle.
    pub fn shared(&self) -> Option<Shared> {
        self.shared
    }

    /// Whether the entry is verified and the device is reached the way it
    /// was verified: a guest on another device's DualLink dongle never is.
    pub fn is_verified(&self) -> bool {
        self.info.is_verified() && !self.shared.is_some_and(|s| s.guest)
    }

    /// The entry's capability of `kind`, if it has one.
    pub fn has(&self, kind: CapKind) -> Option<&'static Cap> {
        self.info.caps.iter().find(|c| c.kind() == kind)
    }

    /// The 90-byte report channel, for raw commands (`rzctl raw`). Raw
    /// commands bypass the write-after-read rule but not read-only mode.
    /// Fails on the other families' sessions.
    ///
    /// Public for `rzctl raw` (and `tests/live_timing.rs`, which only
    /// reads). Nothing else may send through it: settings are written by
    /// the capability modules, which keep the rule.
    pub fn p25(&mut self) -> Result<P25Port<'_>> {
        if self.p25.is_none() {
            return Err(not_p25(self.info));
        }
        Ok(P25Port { s: self })
    }

    /// The 90-byte report engine: frame, transaction ids and timing. `None`
    /// on the other families' sessions.
    pub fn p25_engine(&self) -> Option<&P25> {
        self.p25.as_ref()
    }

    /// Raw report access to the channel collection, for the families
    /// other than the 90-byte report (and raw feature reports on any channel).
    ///
    /// A [`Port`] keeps read-only mode but not the write-after-read rule,
    /// which is the capability code's. It is public only because
    /// `tests/live_timing.rs` times a device's answers through
    /// [`Port::send`] and [`Port::get_feature`], with reads; the rest of a
    /// port is rzproto's own, and neither rzctl nor rztray sends through
    /// one.
    pub fn port(&mut self) -> Port<'_> {
        Port {
            io: self.io.as_mut(),
            log: self.trace.as_mut(),
            read_only: self.read_only,
        }
    }

    /// Raw report access to the entry's auxiliary collection (ARGB
    /// frames, laptop lighting frames, second endpoints). rzproto's own:
    /// a port does not keep the write-after-read rule.
    pub(crate) fn aux(&mut self) -> Result<Port<'_>> {
        let io = match &mut self.aux {
            Aux::Open { io, .. } => io.as_mut(),
            Aux::Missing(why) => return Err(Error::Unsupported(why.clone())),
            Aux::None => {
                return Err(Error::Unsupported(format!(
                    "{} has no auxiliary collection",
                    self.info.name
                )))
            }
        };
        Ok(Port {
            io,
            log: self.trace.as_mut(),
            read_only: self.read_only,
        })
    }

    /// Sends a 90-byte report request to the entry's auxiliary collection as a
    /// feature report, with the channel's frame and transaction ids, and
    /// does not wait for an answer: the laptops whose lighting frames go
    /// there (Synapse batches them and reads nothing back). Read-only mode
    /// refuses anything but reads, before I/O.
    pub(crate) fn send_aux(&mut self, cmd: Command, args: &[u8]) -> Result<()> {
        if self.read_only && !cmd.is_read() {
            return Err(Error::ReadOnly(format!("{cmd}")));
        }
        // No transaction id is used up when there is no collection.
        self.aux()?;
        let buf = match self.p25.as_mut() {
            Some(p25) => p25.request(cmd, args)?,
            None => return Err(not_p25(self.info)),
        };
        self.aux()?.send(SendAs::Feature, &buf, cmd.is_read())
    }

    /// Read-only mode: every request that is not a read fails before I/O.
    pub fn set_read_only(&mut self, on: bool) {
        self.read_only = on;
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Turns the frame trace on or off and returns the frames recorded
    /// since the last call.
    pub fn trace(&mut self, on: bool) -> Vec<Frame> {
        let frames = self.trace.take().unwrap_or_default();
        if on {
            self.trace = Some(Vec::new());
        }
        frames
    }

    /// The settings read successfully so far (shared by every session of
    /// this device in this process).
    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    // ---- the 90-byte report exchange --------------------------------------------

    /// Sends a request and waits for the matching response, whatever its
    /// status.
    pub(crate) fn exchange(&mut self, cmd: Command, args: &[u8]) -> Result<Report> {
        if self.read_only && !cmd.is_read() {
            return Err(Error::ReadOnly(format!("{cmd}")));
        }
        let Some(p25) = self.p25.as_mut() else {
            return Err(not_p25(self.info));
        };
        match &mut self.trace {
            Some(log) => p25.exchange(
                &mut Tracing {
                    io: self.io.as_mut(),
                    log,
                },
                cmd,
                args,
            ),
            None => p25.exchange(self.io.as_mut(), cmd, args),
        }
    }

    /// Sends a request and returns the response data, failing on any
    /// status but OK.
    pub(crate) fn command(&mut self, cmd: Command, args: &[u8]) -> Result<Vec<u8>> {
        let resp = self.exchange(cmd, args)?;
        if resp.status != Status::Ok {
            return Err(Error::Status {
                cmd,
                status: resp.status,
            });
        }
        Ok(resp.data().to_vec())
    }

    /// Like [`command`](Self::command), but checks the response is at
    /// least `len` bytes.
    pub(crate) fn query(&mut self, cmd: Command, args: &[u8], len: usize) -> Result<Vec<u8>> {
        let data = self.command(cmd, args)?;
        if data.len() < len {
            return Err(Error::Unexpected { cmd, data });
        }
        Ok(data)
    }

    // ---- the rules ------------------------------------------------------------
    //
    // They do not depend on the family: capability code of any family
    // reads under `reading`, checks `may_write` before a write and
    // confirms it with `kept`.

    /// The entry's capability of `kind`, else [`Error::Unsupported`].
    pub(crate) fn need(&self, kind: CapKind) -> Result<&'static Cap> {
        self.has(kind)
            .ok_or_else(|| Error::Unsupported(format!("{} has no {kind} setting", self.info.name)))
    }

    /// Runs a read of `key`: success records it in the ledger, failure
    /// removes it.
    pub(crate) fn reading<T>(
        &mut self,
        key: SettingKey,
        f: impl FnOnce(&mut Session) -> Result<T>,
    ) -> Result<T> {
        let r = f(self);
        match r {
            Ok(_) => self.ledger.record(key),
            Err(_) => self.ledger.forget(key),
        }
        r
    }

    /// Whether a write of `key` may go out: not in read-only mode, and on
    /// entries that are not verified only after a successful read.
    pub(crate) fn may_write(&self, key: SettingKey) -> Result<()> {
        if self.read_only {
            return Err(Error::ReadOnly(key.to_string()));
        }
        if !self.is_verified() && !self.ledger.has(key) {
            return Err(Error::NotRead(key.to_string()));
        }
        Ok(())
    }

    /// Before a write in the list of [`Unreadable`] that has no read-back
    /// at all (every variant but [`Unreadable::FanSpeed`], which goes
    /// through [`Self::may_write`]): refused in read-only mode, and on
    /// entries that are not verified when `gate` (a read that shows the
    /// device answers this family, named in the [`Unreadable`] variant)
    /// was not read successfully. Nothing is read back after.
    pub(crate) fn may_write_unreadable(
        &self,
        what: Unreadable,
        gate: Option<SettingKey>,
    ) -> Result<()> {
        if self.read_only {
            return Err(Error::ReadOnly(what.to_string()));
        }
        match gate {
            Some(key) if !self.is_verified() && !self.ledger.has(key) => {
                Err(Error::NotRead(key.to_string()))
            }
            _ => Ok(()),
        }
    }

    /// After a write on an entry that is not verified: reads the setting
    /// back and fails with [`Error::NotKept`] when it differs from `want`.
    /// Does nothing on verified entries.
    pub(crate) fn kept<T: PartialEq>(
        &mut self,
        key: SettingKey,
        want: T,
        read: impl FnOnce(&mut Session) -> Result<T>,
    ) -> Result<()> {
        if self.is_verified() {
            return Ok(());
        }
        if self.reading(key, read)? != want {
            return Err(Error::NotKept(key.to_string()));
        }
        Ok(())
    }
}

/// The writes that are not read back in full, because the firmware has
/// no read for (part of) what they set, or none whose answer rzproto
/// knows ([`Unreadable::RemoteMode`]): the only exceptions to the
/// write-after-read rule (module documentation). All but
/// [`Unreadable::FanSpeed`] have no read-back at all and are sent through
/// [`Session::may_write_unreadable`]; `FanSpeed` is read back in part.
/// A read-only session refuses them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// Class 03's whole-device effect (`03/0a`), which has no read. Needs
    /// the class 03 probe first (the LED id list, or the main LED's
    /// brightness; [`crate::cap::light03`]), which is not a read of the
    /// effect.
    MatrixEffect,
    /// A custom lighting frame: per-LED colours sent once, which the
    /// device does not store and cannot return (class 03 rows, the
    /// Soma Pro's output reports, ARGB ports). Needs a read of the
    /// lighting effect, or the class 03 probe, first.
    Frame,
    /// A laptop's mute LEDs (`18/04`): no read command at all, and they
    /// only show the host's mute state. Need no read first.
    MuteLed,
    /// A controller's USB mode (`00/53`): the controller leaves the bus
    /// and comes back as another device, so the mode cannot be read back.
    /// Needs a read of the mode first.
    UsbMode,
    /// Resetting a profile to the firmware's defaults: nothing reads
    /// "the defaults". Needs a read of the profile list first.
    ProfileReset,
    /// The Core X V2's fixed fan speed (`0d/01`): `0d/81` answers a speed
    /// that need not be the one written, so only the manual mode is read
    /// back (partly read back: the write goes through
    /// [`Session::may_write`], so it needs a read of the fan's setting
    /// first).
    FanSpeed,
    /// The Macronix dongles' remote mode ("Set Remote Mode", `e1 01`;
    /// [`crate::proto::mxic`]), which puts the dongle under the host's
    /// control. Synapse sends it before every other command, reads
    /// included, and so does rzproto: it is the only write that goes out
    /// before a read. Needs no read first and is not read back: Synapse
    /// never sends "Get Remote Mode" (`e0`), and the layout of its answer
    /// is not known.
    RemoteMode,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Unreadable::MatrixEffect => "lighting effect (no read)",
            Unreadable::Frame => "lighting frame",
            Unreadable::MuteLed => "mute LED",
            Unreadable::UsbMode => "USB mode",
            Unreadable::ProfileReset => "profile reset",
            Unreadable::FanSpeed => "fixed fan speed",
            Unreadable::RemoteMode => "remote mode",
        })
    }
}

/// What a session drives its channel with.
enum Engine {
    P25(P25),
    /// A family other than the 90-byte report: its requests go through [`Port`].
    Family(FamilyChannel),
    /// A COM port: the family's packets go through [`Port`] too.
    Serial,
    /// A GATT service: writes and notifications go through [`Port`] as
    /// output and input reports.
    Gatt,
}

/// The engine an entry describes.
fn engine(info: &DeviceInfo) -> Result<Engine> {
    match info.transport {
        TransportSpec::Hid {
            channel: HidChannel::P25 { frame, tid, timing },
            ..
        } => {
            frame.check()?;
            Ok(Engine::P25(P25::new(frame, tid, timing)))
        }
        TransportSpec::Hid { channel, .. } => proto::family_channel(&channel)
            .map(Engine::Family)
            .ok_or_else(|| Error::Unsupported(format!("{}: unknown HID family", info.name))),
        TransportSpec::Serial { .. } => Ok(Engine::Serial),
        TransportSpec::Ble {
            framing: BleFraming::AudioOp,
            ..
        } => Ok(Engine::Gatt),
        TransportSpec::Unsupported(why) => Err(Error::Unsupported(format!("{}: {why}", info.name))),
        _ => Err(Error::Unsupported(format!(
            "{} does not talk over HID; not supported yet",
            info.name
        ))),
    }
}

fn not_p25(info: &DeviceInfo) -> Error {
    Error::Unsupported(format!("{} does not talk the 90-byte report", info.name))
}

/// A guest on a DualLink dongle opens only with an entry whose ids reach
/// it: requests with the wrong bit 7 would go to the other device.
fn check_guest(found: &Found, info: &DeviceInfo) -> Result<()> {
    if found.is_guest() && !duallink::reachable(info) {
        return Err(Error::Unsupported(format!(
            "{} cannot be reached through the dongle of {:04X}",
            info.name,
            found.usb_pid()
        )));
    }
    Ok(())
}

/// Chooses and opens the channel collection (see [`Session::open_with`]).
/// `info` is the entry whose interface hint applies.
fn choose(
    found: &Found,
    info: &DeviceInfo,
    p25: &mut P25,
    open: &mut Opener<'_>,
) -> Result<(Collection, Box<dyn FeatureIo>)> {
    let fits = found.p25_candidates(&p25.frame);
    let name = found.name();
    if fits.is_empty() {
        return Err(Error::Unsupported(format!(
            "{name} has no collection with a {}-byte feature report",
            p25.frame.buf_len()
        )));
    }
    if let Some(i) = info.iface() {
        if let Some(&c) = fits.iter().find(|c| c.mi == Some(i)) {
            return Ok((c.clone(), open(c)?));
        }
        if info.is_verified() {
            return Err(Error::Unsupported(format!(
                "{name} has no configuration collection on interface MI_{i:02}"
            )));
        }
    }
    if let [c] = fits.as_slice() {
        let c: &Collection = c;
        return Ok((c.clone(), open(c)?));
    }
    let mut last = None;
    for c in fits {
        let mut io = match open(c) {
            Ok(io) => io,
            Err(e) => {
                last = Some(e);
                continue;
            }
        };
        match p25.exchange(io.as_mut(), PROBE, &[]) {
            Ok(r) if r.status == Status::Ok => return Ok((c.clone(), io)),
            Ok(r) => {
                last = Some(Error::Status {
                    cmd: PROBE,
                    status: r.status,
                })
            }
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or(Error::NotFound))
}

/// Chooses and opens the channel collection of a family other than
/// the 90-byte report (see [`Session::open_shaped`]).
fn choose_family(
    found: &Found,
    info: &DeviceInfo,
    fam: &FamilyChannel,
    open: &mut ShapedOpener<'_>,
) -> Result<(Collection, Box<dyn FeatureIo>)> {
    let fits = found.candidates(&fam.shape);
    let name = found.name();
    let Some(&best) = fits.first() else {
        return Err(Error::Unsupported(format!(
            "{name} has no collection for {} ({})",
            fam.name, fam.shape
        )));
    };
    if let Some(i) = info.iface() {
        if let Some(&c) = fits.iter().find(|c| c.mi == Some(i)) {
            return Ok((c.clone(), open(c, &fam.shape)?));
        }
        if info.is_verified() {
            return Err(Error::Unsupported(format!(
                "{name} has no collection for {} on interface MI_{i:02}",
                fam.name
            )));
        }
    }
    let probe = match fam.probe {
        Some(p) if fits.len() > 1 => p,
        _ => return Ok((best.clone(), open(best, &fam.shape)?)),
    };
    let req = probe.request();
    let mut last = None;
    for c in fits {
        let mut io = match open(c, &fam.shape) {
            Ok(io) => io,
            Err(e) => {
                last = Some(e);
                continue;
            }
        };
        let mut accept = |r: &[u8]| -> Result<Verdict> {
            Ok(if (probe.accept)(r) {
                Verdict::Take
            } else {
                Verdict::Skip
            })
        };
        match run(io.as_mut(), None, &req, &mut accept) {
            Ok(_) => return Ok((c.clone(), io)),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or(Error::NotFound))
}

/// Opens the entry's auxiliary collection, when it names one: a
/// collection that fits it, other than the channel, on its interface when
/// there is one there (verified entries only that one).
fn open_aux(
    found: &Found,
    info: &DeviceInfo,
    channel: &Collection,
    open: &mut ShapedOpener<'_>,
) -> Aux {
    let TransportSpec::Hid { aux: Some(aux), .. } = info.transport else {
        return Aux::None;
    };
    let shape = Shape::of_aux(&aux);
    let fits: Vec<&Collection> = found
        .candidates(&shape)
        .into_iter()
        .filter(|c| c.path != channel.path)
        .collect();
    let on_hint = aux
        .iface
        .and_then(|i| fits.iter().copied().find(|c| c.mi == Some(i)));
    let pick = match on_hint {
        Some(c) => Some(c),
        None if aux.iface.is_some() && info.is_verified() => None,
        None => fits.first().copied(),
    };
    let Some(c) = pick else {
        return Aux::Missing(format!(
            "{} has no auxiliary collection ({shape})",
            found.name()
        ));
    };
    match open(c, &shape) {
        Ok(io) => Aux::Open {
            collection: Some(c.clone()),
            io,
        },
        Err(e) => Aux::Missing(format!(
            "the auxiliary collection of {} did not open: {e}",
            found.name()
        )),
    }
}

/// Raw 90-byte report access to a session: a request goes out as given,
/// without the write-after-read rule (read-only mode still holds). Public
/// for `rzctl raw`; see [`Session::p25`].
pub struct P25Port<'a> {
    s: &'a mut Session,
}

impl P25Port<'_> {
    /// Sends a request and waits for the matching response, whatever its
    /// status.
    pub fn exchange(&mut self, cmd: Command, args: &[u8]) -> Result<Report> {
        self.s.exchange(cmd, args)
    }

    /// The engine: frame, transaction ids and timing.
    pub fn engine(&self) -> &P25 {
        // `Session::p25` hands out a port only when the engine is there.
        self.s
            .p25
            .as_ref()
            .expect("a P25Port is only made over a 90-byte report session")
    }
}

// ---- the other HID families: raw reports (docs/protocol.md, section 1.4) ----------

/// How a request goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendAs {
    /// A feature report (`HidD_SetFeature`).
    Feature,
    /// An output report written with `WriteFile`.
    Output,
    /// An output report sent as a control transfer
    /// (`HidD_SetOutputReport`).
    SetOutput,
}

/// How the answer to a request comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyAs {
    /// No answer: the request is done when it is sent.
    None,
    /// The feature report `id`, `len` bytes with the id, read until the
    /// matcher takes it: `first_ms` after sending, then every `step_ms`,
    /// `attempts` reads at most.
    Feature { id: u8, len: usize },
    /// Input reports as they come (`ReadFile`), until the matcher takes
    /// one: at most `attempts` reports, within `first_ms + step_ms *
    /// attempts`. The input queue is flushed before the request goes out,
    /// so a stale report is never taken for the answer.
    Input,
    /// The input report `id`, `len` bytes with the id, asked for with
    /// `HidD_GetInputReport` and polled like a feature report.
    GetInput { id: u8, len: usize },
}

/// What a family's matcher says about an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The answer to this request.
    Take,
    /// Not it (another report, or "busy"): keep waiting.
    Skip,
}

/// One request of a family other than the 90-byte report.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// The report, id first.
    pub bytes: &'a [u8],
    pub send: SendAs,
    pub reply: ReplyAs,
    /// Whether the request only reads. Read-only sessions send nothing
    /// else.
    pub read: bool,
    pub timing: Timing,
}

/// A read that tells a family's collection from others that fit its
/// shape ([`FamilyChannel::probe`]). Probes are reads by definition.
#[derive(Clone, Copy)]
pub struct Probe {
    pub bytes: &'static [u8],
    pub send: SendAs,
    pub reply: ReplyAs,
    pub timing: Timing,
    /// Whether an answer is the one the family's collection gives.
    pub accept: fn(&[u8]) -> bool,
}

impl Probe {
    fn request(&self) -> Request<'static> {
        Request {
            bytes: self.bytes,
            send: self.send,
            reply: self.reply,
            read: true,
            timing: self.timing,
        }
    }
}

impl fmt::Debug for Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Probe")
            .field("bytes", &self.bytes)
            .field("send", &self.send)
            .field("reply", &self.reply)
            .field("timing", &self.timing)
            .finish_non_exhaustive()
    }
}

/// Raw report access to one collection of a session: feature reports of
/// any id and length, output and input reports. Every frame goes into
/// the session's trace, and read-only sessions send only what the family
/// marks as a read. Input reports are read only while a call waits for
/// them: nothing reads in the background.
///
/// The write-after-read rule is the capability code's, as on the 90-byte report
/// (`Session::reading`, `may_write` and `kept` work over any family).
pub struct Port<'a> {
    io: &'a mut dyn FeatureIo,
    log: Option<&'a mut Vec<Frame>>,
    read_only: bool,
}

impl Port<'_> {
    /// Whether the collection is open for output and input reports.
    pub fn has_reports(&mut self) -> bool {
        self.io.reports().is_some()
    }

    /// The collection's feature report length, report id included, when
    /// it is known: the longest of its feature reports, which may be
    /// longer than the family's.
    pub fn feature_len(&self) -> Option<usize> {
        self.io.feature_len()
    }

    /// Sends one report, id first. `read` marks a request that only
    /// reads. Windows takes reports only at the collection's length, so
    /// shorter ones are padded with zeros to it: feature reports here
    /// (the trace shows the padded report), output reports by the
    /// collection.
    ///
    /// Public for `tests/live_timing.rs` ([`Session::port`]).
    pub fn send(&mut self, how: SendAs, bytes: &[u8], read: bool) -> Result<()> {
        check(self.read_only, read, bytes)?;
        send(self.io, self.log.as_deref_mut(), how, bytes)
    }

    /// Gets the feature report `id`, `len` bytes with the id. The get
    /// asks for the collection's length when that is longer, and returns
    /// the first `len` bytes.
    pub fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>> {
        get(self.io, self.log.as_deref_mut(), Via::Feature, id, len)
    }

    /// Asks for the input report `id`, `len` bytes with the id
    /// (`HidD_GetInputReport`), padded like [`get_feature`](Self::get_feature).
    pub(crate) fn get_input(&mut self, id: u8, len: usize) -> Result<Vec<u8>> {
        get(self.io, self.log.as_deref_mut(), Via::Control, id, len)
    }

    /// The next input report, waiting up to `timeout`; `None` when none
    /// came.
    pub(crate) fn read_input(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        read_input(self.io, self.log.as_deref_mut(), timeout)
    }

    /// Drops the input reports queued so far.
    pub(crate) fn flush(&mut self) -> Result<()> {
        Ok(reports(self.io)?.flush()?)
    }

    /// Sends a request and waits for its answer as `req.reply` says,
    /// returning the report `matcher` took (id first; empty for
    /// [`ReplyAs::None`]). The matcher decides what answers the request
    /// (an echoed opcode or transaction id, a report id, not "busy");
    /// its errors end the request. No answer in time is an
    /// [`io::ErrorKind::TimedOut`] error.
    pub(crate) fn request(
        &mut self,
        req: &Request<'_>,
        mut matcher: impl FnMut(&[u8]) -> Result<Verdict>,
    ) -> Result<Vec<u8>> {
        check(self.read_only, req.read, req.bytes)?;
        run(self.io, self.log.as_deref_mut(), req, &mut matcher)
    }
}

/// `report 04: 20 02 00 30`, the first bytes of a report, for messages.
fn describe(bytes: &[u8]) -> String {
    let Some((id, rest)) = bytes.split_first() else {
        return "an empty report".into();
    };
    let mut s = format!("report {id:02x}");
    if !rest.is_empty() {
        s.push(':');
        for b in rest.iter().take(8) {
            s.push_str(&format!(" {b:02x}"));
        }
        if rest.len() > 8 {
            s.push_str(" ...");
        }
    }
    s
}

/// Read-only sessions send only reads.
fn check(read_only: bool, read: bool, bytes: &[u8]) -> Result<()> {
    if read_only && !read {
        return Err(Error::ReadOnly(describe(bytes)));
    }
    Ok(())
}

fn reports(io: &mut dyn FeatureIo) -> Result<&mut dyn ReportIo> {
    io.reports()
        .ok_or_else(|| Error::Unsupported("the collection is open for feature reports only".into()))
}

fn push(log: Option<&mut Vec<Frame>>, dir: Dir, via: Via, bytes: &[u8]) {
    if let Some(log) = log {
        log.push(Frame {
            dir,
            via,
            bytes: bytes.to_vec(),
        });
    }
}

fn send(
    io: &mut dyn FeatureIo,
    log: Option<&mut Vec<Frame>>,
    how: SendAs,
    bytes: &[u8],
) -> Result<()> {
    if bytes.is_empty() {
        return Err(Error::InvalidArgument("a report needs its id".into()));
    }
    let via = match how {
        SendAs::Feature => Via::Feature,
        SendAs::Output => Via::Report,
        SendAs::SetOutput => Via::Control,
    };
    // Windows takes a feature report only at the collection's length,
    // which may be longer than the family's (`Shape` fits any collection
    // at least that long).
    let mut padded = Vec::new();
    let bytes = match io.feature_len() {
        Some(n) if how == SendAs::Feature && bytes.len() < n => {
            padded.extend_from_slice(bytes);
            padded.resize(n, 0);
            &padded[..]
        }
        _ => bytes,
    };
    push(log, Dir::Out, via, bytes);
    match how {
        SendAs::Feature => io.set_feature(bytes)?,
        SendAs::Output => reports(io)?.write_output(bytes)?,
        SendAs::SetOutput => reports(io)?.set_output(bytes)?,
    }
    Ok(())
}

/// A get of a feature report (`Via::Feature`) or an input report
/// (`Via::Control`): `len` bytes, read through a buffer of the
/// collection's length when that is longer (Windows takes no shorter
/// one). The trace shows the whole buffer.
fn get(
    io: &mut dyn FeatureIo,
    log: Option<&mut Vec<Frame>>,
    via: Via,
    id: u8,
    len: usize,
) -> Result<Vec<u8>> {
    if len == 0 {
        return Err(Error::InvalidArgument("a report needs its id".into()));
    }
    let full = match via {
        Via::Control => reports(io)?.input_len(),
        _ => io.feature_len(),
    };
    let mut buf = vec![0u8; full.unwrap_or(0).max(len)];
    buf[0] = id;
    match via {
        Via::Control => reports(io)?.get_input(&mut buf)?,
        _ => io.get_feature(&mut buf)?,
    }
    push(log, Dir::In, via, &buf);
    buf.truncate(len);
    Ok(buf)
}

fn read_input(
    io: &mut dyn FeatureIo,
    log: Option<&mut Vec<Frame>>,
    timeout: Duration,
) -> Result<Option<Vec<u8>>> {
    let r = reports(io)?.read_input(timeout)?;
    if let Some(r) = &r {
        push(log, Dir::In, Via::Report, r);
    }
    Ok(r)
}

fn sleep_ms(ms: u16) {
    if ms > 0 {
        sleep(Duration::from_millis(ms.into()));
    }
}

/// Sends `req` and waits for the answer `matcher` takes (see
/// [`Port::request`]). Checks nothing: the caller has.
fn run(
    io: &mut dyn FeatureIo,
    mut log: Option<&mut Vec<Frame>>,
    req: &Request<'_>,
    matcher: &mut dyn FnMut(&[u8]) -> Result<Verdict>,
) -> Result<Vec<u8>> {
    if req.reply == ReplyAs::Input {
        reports(io)?.flush()?;
    }
    send(io, log.as_deref_mut(), req.send, req.bytes)?;
    let t = req.timing;
    let tries = t.attempts.max(1);
    match req.reply {
        ReplyAs::None => return Ok(Vec::new()),
        ReplyAs::Feature { id, len } | ReplyAs::GetInput { id, len } => {
            let via = match req.reply {
                ReplyAs::Feature { .. } => Via::Feature,
                _ => Via::Control,
            };
            sleep_ms(t.first_ms);
            for i in 0..tries {
                if i > 0 {
                    sleep_ms(t.step_ms);
                }
                let r = get(io, log.as_deref_mut(), via, id, len)?;
                if matcher(&r)? == Verdict::Take {
                    return Ok(r);
                }
            }
        }
        ReplyAs::Input => {
            let wait = u64::from(t.first_ms) + u64::from(t.step_ms) * u64::from(tries);
            let deadline = Instant::now() + Duration::from_millis(wait);
            for _ in 0..tries {
                let left = deadline.saturating_duration_since(Instant::now());
                match read_input(io, log.as_deref_mut(), left)? {
                    Some(r) => {
                        if matcher(&r)? == Verdict::Take {
                            return Ok(r);
                        }
                    }
                    None => break,
                }
            }
        }
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::TimedOut,
        format!("no answer to {}", describe(req.bytes)),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::catalog::{by_pid, Guid};
    use crate::io::fake::FakeDevice;

    fn collection(path: &str, mi: u8, feature_len: u16) -> Collection {
        Collection {
            path: path.into(),
            mi: Some(mi),
            col: None,
            usage_page: 1,
            usage: 2,
            input_len: 0,
            output_len: 0,
            feature_len,
        }
    }

    fn found(info: Option<&'static DeviceInfo>, pid: u16, cols: Vec<Collection>) -> Found {
        Found {
            info,
            pid,
            link: Link::Wired,
            container: Some(Guid(7)),
            collections: cols,
            shared: None,
        }
    }

    /// Opens each path as its fake, and remembers which were opened.
    struct Bus {
        devices: Vec<(&'static str, FakeDevice)>,
        opened: Vec<String>,
    }

    impl Bus {
        fn open(&mut self, c: &Collection) -> Result<Box<dyn FeatureIo>> {
            self.opened.push(c.path.clone());
            let d = self.devices.iter().find(|(p, _)| *p == c.path).unwrap();
            Ok(Box::new(d.1.clone()))
        }
    }

    fn bus(devices: Vec<(&'static str, FakeDevice)>) -> Bus {
        Bus {
            devices,
            opened: vec![],
        }
    }

    #[test]
    fn takes_the_hinted_interface_without_probing() {
        // The test mouse names MI_03.
        let (a, b) = (testing::fake(), testing::fake());
        let f = found(
            Some(&TEST_MOUSE),
            TEST_MOUSE.pid,
            vec![collection("a", 0, 91), collection("b", 3, 91)],
        );
        let mut bus = bus(vec![("a", a.clone()), ("b", b.clone())]);
        let s = Session::open_with(&f, &TEST_MOUSE, &mut |c| bus.open(c)).unwrap();
        assert_eq!(s.channel().unwrap().path, "b");
        assert_eq!(bus.opened, ["b"]);
        assert!(a.frames().is_empty() && b.frames().is_empty());
    }

    #[test]
    fn without_a_container_a_read_does_not_pass_to_the_unit_that_is_left() {
        // Two test mice Windows gave no container id, listed as one
        // device: B's first collection, then A's and B's channels.
        let key = SettingKey::of(CapKind::Dpi);
        let paths = ["ledger-b0", "ledger-a3", "ledger-b3"];
        let mut f = found(
            Some(&TEST_MOUSE),
            TEST_MOUSE.pid,
            vec![
                collection(paths[0], 0, 91),
                collection(paths[1], 3, 91),
                collection(paths[2], 3, 91),
            ],
        );
        f.container = None;
        // The ledgers are the registry's: nothing prunes it meanwhile.
        let _registry = ledger::registry_test_lock();
        let mut bus = bus(paths.iter().map(|&p| (p, testing::fake())).collect());
        let a = Session::open_with(&f, &TEST_MOUSE, &mut |c| bus.open(c)).unwrap();
        assert_eq!(a.channel().unwrap().path, "ledger-a3");
        a.ledger().record(key);
        assert!(a.may_write(key).is_ok());
        // The next session through the same channel has the read, and an
        // enumeration that still lists the channel keeps its ledger.
        let again = Session::open_with(&f, &TEST_MOUSE, &mut |c| bus.open(c)).unwrap();
        assert_eq!(again.channel().unwrap().path, "ledger-a3");
        assert!(again.may_write(key).is_ok());
        let id = ledger::LedgerId::of_channel(&f, again.channel().unwrap());
        assert!(ledger::ids_of(std::slice::from_ref(&f)).contains(&id));
        // A is unplugged. The first path, which named the ledger before,
        // is still there; the session now talks to B, which was not read.
        let first = ledger::LedgerId::of(&f);
        f.collections.remove(1);
        assert_eq!(ledger::LedgerId::of(&f), first);
        assert!(!ledger::ids_of(std::slice::from_ref(&f)).contains(&id));
        let b = Session::open_with(&f, &TEST_MOUSE, &mut |c| bus.open(c)).unwrap();
        assert_eq!(b.channel().unwrap().path, "ledger-b3");
        assert!(!b.ledger().has(key));
        assert!(matches!(b.may_write(key), Err(Error::NotRead(_))));
        assert!(a.ledger().has(key));
    }

    #[test]
    fn probes_when_several_fit_and_none_is_hinted() {
        // Unknown PID: no hint. The first collection does not answer, the
        // second answers "not supported", the third answers.
        let silent = testing::fake();
        silent.fail_io(true);
        let refuses = testing::fake();
        refuses.status(0x00, 0x81, 5);
        let good = testing::fake();
        good.answer(0x00, 0x81, &[1, 2]);
        let f = found(
            None,
            0x0fff,
            vec![
                collection("silent", 0, 91),
                collection("none", 1, 0),
                collection("refuses", 2, 91),
                collection("good", 3, 91),
            ],
        );
        let mut bus = bus(vec![
            ("silent", silent.clone()),
            ("refuses", refuses.clone()),
            ("good", good.clone()),
        ]);
        let s = Session::open_with(&f, &UNKNOWN_P25, &mut |c| bus.open(c)).unwrap();
        assert_eq!(s.channel().unwrap().path, "good");
        assert_eq!(bus.opened, ["silent", "refuses", "good"]);
        assert_eq!(s.pid(), 0x0fff);
        // One identity GET each; rolling ids continue across candidates.
        let probe = good.sent();
        assert_eq!(probe.len(), 1);
        assert_eq!((probe[0].class, probe[0].id), (0x00, 0x81));
        assert_eq!(refuses.sent()[0].transaction_id, 1);
        assert_eq!(probe[0].transaction_id, 2);
    }

    #[test]
    fn one_candidate_is_taken_without_probing() {
        let only = testing::fake();
        let f = found(None, 0x0fff, vec![collection("only", 1, 91)]);
        let mut bus = bus(vec![("only", only.clone())]);
        let s = Session::open_with(&f, &UNKNOWN_P25, &mut |c| bus.open(c)).unwrap();
        assert_eq!(s.channel().unwrap().path, "only");
        assert!(only.frames().is_empty());
    }

    #[test]
    fn verified_entries_take_only_their_interface() {
        let info = by_pid(0x00e5).unwrap();
        let f = found(Some(info), 0x00e5, vec![collection("mi0", 0, 91)]);
        let mut bus = bus(vec![("mi0", testing::fake())]);
        assert!(matches!(
            Session::open_with(&f, info, &mut |c| bus.open(c)),
            Err(Error::Unsupported(_))
        ));
        assert!(bus.opened.is_empty());
    }

    #[test]
    fn no_collection_fits() {
        let f = found(None, 0x0fff, vec![collection("x", 0, 65)]);
        let mut bus = bus(vec![]);
        assert!(matches!(
            Session::open_with(&f, &UNKNOWN_P25, &mut |c| bus.open(c)),
            Err(Error::Unsupported(_))
        ));
        // Unsupported transports do not open.
        let bt = by_pid(0x025b).unwrap();
        assert!(matches!(
            Session::open_with(&f, bt, &mut |c| bus.open(c)),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn untested_entries_use_rolling_ids_that_must_echo() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE, &fake);
        for _ in 0..3 {
            s.query(Command::new(0x07, 0x80, 2), &[], 2).unwrap();
        }
        let tids: Vec<u8> = fake.sent().iter().map(|r| r.transaction_id).collect();
        assert_eq!(tids, [0, 1, 2]);
        fake.answer_tid(Some(0x55));
        assert!(matches!(
            s.query(Command::new(0x07, 0x80, 2), &[], 2),
            Err(Error::TidMismatch { got: 0x55, .. })
        ));
    }

    #[test]
    fn read_only_refuses_writes_before_io() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE, &fake);
        s.set_read_only(true);
        assert!(s.query(Command::new(0x07, 0x80, 2), &[], 2).is_ok());
        assert!(matches!(
            s.command(Command::new(0x07, 0x03, 2), &[1, 0x2c]),
            Err(Error::ReadOnly(_))
        ));
        assert!(matches!(
            s.p25()
                .unwrap()
                .exchange(Command::new(0x00, 0x04, 2), &[0, 0]),
            Err(Error::ReadOnly(_))
        ));
        assert_eq!(fake.sent().len(), 1);
        s.set_read_only(false);
        assert!(s.command(Command::new(0x07, 0x03, 2), &[1, 0x2c]).is_ok());
    }

    #[test]
    fn trace_records_both_directions() {
        let fake = testing::fake();
        fake.busy(1);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        s.query(Command::new(0x07, 0x80, 2), &[], 2).unwrap();
        assert!(s.trace(true).is_empty());
        s.query(Command::new(0x07, 0x80, 2), &[], 2).unwrap();
        let frames = s.trace(false);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].dir, Dir::Out);
        assert_eq!(frames[1].dir, Dir::In);
        assert_eq!(frames[0].bytes.len(), 91);
        assert_eq!(&frames[0].bytes[6..9], &[2, 0x07, 0x80]);
        assert!(frames[0].to_string().starts_with("> 00"));
        // Off: nothing more is kept.
        s.query(Command::new(0x07, 0x80, 2), &[], 2).unwrap();
        assert!(s.trace(false).is_empty());
    }

    // ---- the other HID families ---------------------------------------------------

    use crate::cap::testing::FAST;
    use crate::catalog::{AuxChannel, ReportIo as Kind};
    use crate::io::fake::{Answer, FakeHid};

    /// An untested headset of the Kraken 37-byte family on MI_03.
    static TEST_KRAKEN37: DeviceInfo = DeviceInfo {
        pid: 0xfff8,
        name: "Test Headset",
        product: 0xfff8,
        category: Category::Headset,
        link: Link::Wired,
        status: EntryStatus::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(3),
            channel: HidChannel::Kraken37,
            aux: None,
        },
        caps: &[],
        lock: None,
    };

    const fn p25_with_aux(iface: u8, aux: AuxChannel) -> TransportSpec {
        TransportSpec::Hid {
            iface: Some(iface),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                timing: FAST,
            },
            aux: Some(aux),
        }
    }

    /// An untested ARGB controller: the 90-byte report on MI_00, raw frames in
    /// the 320-byte feature report of MI_01.
    static TEST_ARGB: DeviceInfo = DeviceInfo {
        pid: 0xfff9,
        name: "Test ARGB",
        product: 0xfff9,
        category: Category::LightingKit,
        link: Link::Wired,
        status: EntryStatus::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: p25_with_aux(
            0,
            AuxChannel {
                iface: Some(1),
                report_id: 0,
                len: 320,
                io: Kind::Feature,
            },
        ),
        caps: &[],
        lock: None,
    };

    /// An untested laptop whose lighting frames go to a second 90-byte
    /// collection, the same shape as its channel.
    static TEST_LAPTOP: DeviceInfo = DeviceInfo {
        pid: 0xfffa,
        name: "Test Laptop",
        product: 0xfffa,
        category: Category::Laptop,
        link: Link::Wired,
        status: EntryStatus::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: p25_with_aux(
            2,
            AuxChannel {
                iface: Some(3),
                report_id: 0,
                len: 90,
                io: Kind::Feature,
            },
        ),
        caps: &[],
        lock: None,
    };

    fn report_col(path: &str, mi: u8, page: u16, output_len: u16, input_len: u16) -> Collection {
        Collection {
            path: path.into(),
            mi: Some(mi),
            col: None,
            usage_page: page,
            usage: 1,
            input_len,
            output_len,
            feature_len: 0,
        }
    }

    /// Opens each path as its fake and remembers what was asked for.
    struct HidBus {
        devices: Vec<(&'static str, FakeHid)>,
        opened: Vec<(String, Shape)>,
    }

    impl HidBus {
        fn new(devices: Vec<(&'static str, FakeHid)>) -> HidBus {
            HidBus {
                devices,
                opened: vec![],
            }
        }

        fn open(&mut self, c: &Collection, shape: &Shape) -> Result<Box<dyn FeatureIo>> {
            self.opened.push((c.path.clone(), *shape));
            let d = self.devices.iter().find(|(p, _)| *p == c.path).unwrap();
            Ok(Box::new(d.1.clone()))
        }

        fn paths(&self) -> Vec<&str> {
            self.opened.iter().map(|(p, _)| p.as_str()).collect()
        }
    }

    fn take_if(id: u8) -> impl FnMut(&[u8]) -> Result<Verdict> {
        move |r| {
            Ok(if r.first() == Some(&id) {
                Verdict::Take
            } else {
                Verdict::Skip
            })
        }
    }

    const FIRMWARE: Request<'static> = Request {
        bytes: &[0x04, 0x20, 0x02, 0x00, 0x30],
        send: SendAs::Output,
        reply: ReplyAs::Input,
        read: true,
        timing: FAST,
    };

    #[test]
    fn a_family_entry_opens_the_collection_its_shape_fits() {
        let fake = FakeHid::new();
        let f = found(
            Some(&TEST_KRAKEN37),
            TEST_KRAKEN37.pid,
            vec![
                report_col("mouse", 0, 0x0001, 2, 9),
                report_col("consumer", 3, 0x000c, 0, 3),
                report_col("vendor", 3, 0xff00, 37, 33),
            ],
        );
        let mut bus = HidBus::new(vec![("vendor", fake.clone())]);
        let mut s = Session::open_shaped(&f, &TEST_KRAKEN37, &mut |c, sh| bus.open(c, sh)).unwrap();
        assert_eq!(s.channel().unwrap().path, "vendor");
        assert_eq!(
            bus.opened,
            [("vendor".to_string(), Shape::output_input(37, 33))]
        );
        assert!(fake.frames().is_empty());
        // No 90-byte report here.
        assert!(s.p25_engine().is_none());
        assert!(matches!(s.p25(), Err(Error::Unsupported(_))));
        assert!(matches!(
            s.query(Command::new(0x00, 0x81, 2), &[], 2),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.frames().is_empty());
        // The plain opener works too, and nothing fits a feature-only bus.
        let f = found(
            Some(&TEST_KRAKEN37),
            TEST_KRAKEN37.pid,
            vec![collection("x", 3, 91)],
        );
        assert!(matches!(
            Session::open_with(&f, &TEST_KRAKEN37, &mut |_| unreachable!()),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn candidates_prefer_vendor_pages_and_exact_lengths() {
        let mut feature_only = collection("feature", 0, 65);
        feature_only.usage_page = 0xff00;
        let f = found(
            None,
            0x0fff,
            vec![
                report_col("consumer", 0, 0x000c, 64, 64),
                report_col("big", 1, 0xff00, 64, 64),
                report_col("exact", 2, 0xff00, 37, 33),
                report_col("short", 3, 0xff00, 36, 64),
                feature_only,
            ],
        );
        let paths = |shape: Shape| -> Vec<String> {
            f.candidates(&shape)
                .iter()
                .map(|c| c.path.clone())
                .collect()
        };
        assert_eq!(
            paths(Shape::output_input(37, 33)),
            ["exact", "big", "consumer"]
        );
        assert_eq!(paths(Shape::output_input(37, 33).exact()), ["exact"]);
        assert_eq!(
            paths(Shape::output_input(37, 33).with_usage(0x000c, 1)),
            ["consumer"]
        );
        assert_eq!(paths(Shape::feature(65)), ["feature"]);
        assert_eq!(
            Shape::output_input(37, 33)
                .with_usage(0xff00, 1)
                .to_string(),
            "output 37, input 33 bytes, usage ff00:0001"
        );
    }

    #[test]
    fn a_probe_picks_among_several_fits() {
        let fam = FamilyChannel {
            name: "test family",
            shape: Shape::output_input(37, 33),
            probe: Some(Probe {
                bytes: &[0x04, 0x20, 0x02, 0x00, 0x30],
                send: SendAs::Output,
                reply: ReplyAs::Input,
                timing: FAST,
                accept: |r| r.first() == Some(&0x05),
            }),
        };
        let dead = FakeHid::new();
        dead.fail_io(true);
        let other = FakeHid::new();
        other.respond(|_, _| vec![Answer::Input(vec![0x09, 0x01])]);
        let right = FakeHid::new();
        right.respond(|_, _| vec![Answer::Input(vec![0x05, 0x20, 0x01, 0x02])]);
        let f = found(
            None,
            0x0fff,
            vec![
                report_col("dead", 0, 0xff00, 37, 33),
                report_col("other", 1, 0xff00, 37, 33),
                report_col("right", 2, 0xff00, 37, 33),
            ],
        );
        let mut bus = HidBus::new(vec![
            ("dead", dead),
            ("other", other.clone()),
            ("right", right.clone()),
        ]);
        let (c, _) = choose_family(&f, &UNKNOWN_P25, &fam, &mut |c, sh| bus.open(c, sh)).unwrap();
        assert_eq!(c.path, "right");
        assert_eq!(bus.paths(), ["dead", "other", "right"]);
        assert_eq!(
            right.sent(),
            [(Via::Report, vec![0x04, 0x20, 0x02, 0x00, 0x30])]
        );
        assert_eq!(other.flushes(), 1);

        // Without a probe, the best fit is taken unasked.
        let fam = FamilyChannel { probe: None, ..fam };
        let mut bus = HidBus::new(vec![("dead", FakeHid::new())]);
        let (c, _) = choose_family(&f, &UNKNOWN_P25, &fam, &mut |c, sh| bus.open(c, sh)).unwrap();
        assert_eq!(c.path, "dead");
    }

    #[test]
    fn requests_flush_then_match_input_reports() {
        let fake = FakeHid::new();
        // A report that came in before the request: flushed.
        fake.answer(Answer::Input(vec![0x05, 0x20, 0xee]));
        fake.respond(|via, b| match (via, b[0]) {
            (Via::Report, 0x04) => vec![
                Answer::Input(vec![0x41, 0x01]),
                Answer::Input(vec![0x05, 0x20, 0xaa]),
            ],
            _ => vec![],
        });
        let mut s = Session::with_io(&TEST_KRAKEN37, Link::Wired, Box::new(fake.clone())).unwrap();
        s.trace(true);
        let r = s.port().request(&FIRMWARE, take_if(0x05)).unwrap();
        assert_eq!(r, [0x05, 0x20, 0xaa]);
        assert_eq!(fake.flushes(), 1);
        let frames = s.trace(false);
        let seen: Vec<(Dir, Via, u8)> = frames.iter().map(|f| (f.dir, f.via, f.bytes[0])).collect();
        assert_eq!(
            seen,
            [
                (Dir::Out, Via::Report, 0x04),
                (Dir::In, Via::Report, 0x41),
                (Dir::In, Via::Report, 0x05)
            ]
        );
        assert_eq!(frames[0].to_string(), "> out 0420020030");
        assert_eq!(frames[2].to_string(), "< in 0520aa");

        // No answer in time.
        fake.respond(|_, _| vec![Answer::Input(vec![0x41, 0x01])]);
        match s.port().request(&FIRMWARE, take_if(0x05)) {
            Err(Error::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::TimedOut),
            r => panic!("{:?}", r.map(|_| ())),
        }
        // A matcher's error ends the request.
        assert!(matches!(
            s.port().request(&FIRMWARE, |_| Err(Error::Crc)),
            Err(Error::Crc)
        ));
    }

    #[test]
    fn feature_requests_poll_until_the_matcher_takes() {
        let fake = FakeHid::features_only();
        // Busy twice (byte 1 set), then the answer.
        fake.respond(|via, b| {
            assert_eq!(via, Via::Feature);
            vec![
                Answer::Feature(vec![b[0], 1]),
                Answer::Feature(vec![b[0], 1]),
                Answer::Feature(vec![b[0], 0, 0x42]),
            ]
        });
        let mut s = Session::with_io(&TEST_KRAKEN37, Link::Wired, Box::new(fake.clone())).unwrap();
        let req = Request {
            bytes: &[0xff, 0x04, 0x12, 0xf1, 0x02, 0x05],
            send: SendAs::Feature,
            reply: ReplyAs::Feature { id: 0xff, len: 4 },
            read: true,
            timing: FAST,
        };
        let not_busy = |r: &[u8]| -> Result<Verdict> {
            Ok(if r[1] == 1 {
                Verdict::Skip
            } else {
                Verdict::Take
            })
        };
        let r = s.port().request(&req, not_busy).unwrap();
        assert_eq!(r, [0xff, 0, 0x42, 0]);
        let gets = fake.frames().iter().filter(|f| f.dir == Dir::In).count();
        assert_eq!(gets, 3);
        // Busy for longer than the timing allows (five reads).
        fake.respond(|_, b| vec![Answer::Feature(vec![b[0], 1])]);
        fake.clear_log();
        assert!(matches!(
            s.port().request(&req, not_busy),
            Err(Error::Io(_))
        ));
        assert_eq!(fake.frames().len(), 1 + FAST.attempts as usize);
        // Output reports need a collection opened for them.
        let mut p = s.port();
        assert!(!p.has_reports());
        assert!(matches!(
            p.send(SendAs::Output, &[0x04], true),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(
            p.request(&FIRMWARE, take_if(0x05)),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn polled_input_reports_and_control_output() {
        let fake = FakeHid::new();
        fake.respond(|via, b| match via {
            Via::Control => vec![Answer::GetInput(vec![b[0], 0x4f])],
            _ => vec![],
        });
        let mut s = Session::with_io(&TEST_KRAKEN37, Link::Wired, Box::new(fake.clone())).unwrap();
        let req = Request {
            bytes: &[0x02, 0x80, 0x06],
            send: SendAs::SetOutput,
            reply: ReplyAs::GetInput { id: 0x02, len: 4 },
            read: false,
            timing: FAST,
        };
        let r = s.port().request(&req, take_if(0x02)).unwrap();
        assert_eq!(r, [0x02, 0x4f, 0, 0]);
        assert_eq!(fake.sent(), [(Via::Control, vec![0x02, 0x80, 0x06])]);
        // No flush: polling does not use the input queue.
        assert_eq!(fake.flushes(), 0);
        let mut p = s.port();
        assert!(p.has_reports());
        assert_eq!(p.get_input(0x02, 3).unwrap(), [0x02, 0x4f, 0]);
        assert_eq!(p.read_input(Duration::ZERO).unwrap(), None);
        p.flush().unwrap();
        assert_eq!(fake.flushes(), 1);
    }

    #[test]
    fn read_only_ports_send_only_reads() {
        let fake = FakeHid::new();
        fake.respond(|via, b| match via {
            Via::Feature => vec![Answer::Feature(b.to_vec())],
            _ => vec![Answer::Input(vec![0x05])],
        });
        let mut s = Session::with_io(&TEST_KRAKEN37, Link::Wired, Box::new(fake.clone())).unwrap();
        s.set_read_only(true);
        let write = Request {
            bytes: &[0x04, 0x40, 0x01, 0x00, 0x30, 0x07],
            read: false,
            ..FIRMWARE
        };
        match s.port().request(&write, take_if(0x05)) {
            Err(Error::ReadOnly(what)) => assert_eq!(what, "report 04: 40 01 00 30 07"),
            r => panic!("{:?}", r.map(|_| ())),
        }
        assert!(matches!(
            s.port().send(SendAs::Feature, &[0x07, 0x01], false),
            Err(Error::ReadOnly(_))
        ));
        assert!(fake.sent().is_empty());
        assert_eq!(fake.flushes(), 0);
        // Reads go out, and gets are reads.
        assert_eq!(s.port().request(&FIRMWARE, take_if(0x05)).unwrap(), [0x05]);
        s.port().send(SendAs::Feature, &[0x07, 0x81], true).unwrap();
        assert_eq!(s.port().get_feature(0x07, 3).unwrap(), [0x07, 0x81, 0]);
        s.set_read_only(false);
        s.port().request(&write, take_if(0x05)).unwrap();
    }

    #[test]
    fn reports_are_padded_to_the_collections_length() {
        // A 17-byte feature report on a collection whose longest is 65,
        // and a 2-byte input report on one whose input reports are 33:
        // Windows (and the fake) take neither through a shorter buffer.
        let fake = FakeHid::new();
        fake.lens(65, 33);
        let mut raw = fake.clone();
        assert!(raw.set_feature(&[0x5a; 17]).is_err());
        assert!(raw.get_feature(&mut [0x5a; 17]).is_err());
        assert!(raw.get_input(&mut [0x06; 2]).is_err());
        assert!(fake.sent().is_empty());

        let mut s = Session::with_io(&TEST_KRAKEN37, Link::Wired, Box::new(fake.clone())).unwrap();
        assert_eq!(s.port().feature_len(), Some(65));
        s.trace(true);
        let mut req = [0u8; 17];
        req[..3].copy_from_slice(&[0x5a, 0x01, 0x02]);
        s.port().send(SendAs::Feature, &req, true).unwrap();
        let mut wire = req.to_vec();
        wire.resize(65, 0);
        assert_eq!(fake.sent(), [(Via::Feature, wire.clone())]);
        // The get reads the whole report and returns the family's part.
        assert_eq!(s.port().get_feature(0x5a, 17).unwrap(), req);
        let r = s
            .port()
            .request(
                &Request {
                    bytes: &req,
                    send: SendAs::Feature,
                    reply: ReplyAs::Feature { id: 0x5a, len: 17 },
                    ..FIRMWARE
                },
                take_if(0x5a),
            )
            .unwrap();
        assert_eq!(r, req);
        fake.answer(Answer::GetInput(vec![0x06, 0x09]));
        assert_eq!(s.port().get_input(0x06, 2).unwrap(), [0x06, 0x09]);
        // The trace shows what went over the wire.
        let trace = s.trace(false);
        assert_eq!(trace.len(), 5);
        assert!(trace[..4].iter().all(|f| f.bytes == wire));
        assert_eq!(trace[4].bytes.len(), 33);
        // A report as long as the collection's goes as it is.
        fake.clear_log();
        s.port().send(SendAs::Feature, &wire, true).unwrap();
        assert_eq!(fake.sent(), [(Via::Feature, wire)]);
        // Output reports are left to the collection, which pads them.
        fake.clear_log();
        s.port().send(SendAs::Output, &[0x04, 0x20], true).unwrap();
        assert_eq!(fake.sent(), [(Via::Report, vec![0x04, 0x20])]);
    }

    #[test]
    fn families_keep_the_write_after_read_rule() {
        let fake = FakeHid::new();
        // Answers each output report with an input report echoing it.
        fake.respond(|_, b| vec![Answer::Input(b.to_vec())]);
        let mut s = Session::with_io(&TEST_KRAKEN37, Link::Wired, Box::new(fake.clone())).unwrap();
        let key = SettingKey::new(CapKind::Audio, 2);
        assert!(matches!(s.may_write(key), Err(Error::NotRead(_))));
        let read = |s: &mut Session| -> Result<u8> {
            let r = s.port().request(
                &Request {
                    bytes: &[0x70, 0x81, 0x33],
                    ..FIRMWARE
                },
                take_if(0x70),
            )?;
            Ok(r[2])
        };
        assert_eq!(s.reading(key, read).unwrap(), 0x33);
        s.may_write(key).unwrap();
        s.kept(key, 0x33, read).unwrap();
        assert!(matches!(s.kept(key, 0x34, read), Err(Error::NotKept(_))));
        // A failed read forgets the key.
        fake.fail_io(true);
        assert!(s.reading(key, read).is_err());
        assert!(matches!(s.may_write(key), Err(Error::NotRead(_))));
    }

    #[test]
    fn unreadable_writes_keep_their_gate_and_read_only() {
        let fake = FakeHid::new();
        let mut s = Session::with_io(&TEST_KRAKEN37, Link::Wired, Box::new(fake.clone())).unwrap();
        let gate = SettingKey::new(CapKind::Audio, 3);
        assert!(matches!(
            s.may_write_unreadable(Unreadable::UsbMode, Some(gate)),
            Err(Error::NotRead(_))
        ));
        s.ledger().record(gate);
        s.may_write_unreadable(Unreadable::UsbMode, Some(gate))
            .unwrap();
        s.may_write_unreadable(Unreadable::MuteLed, None).unwrap();
        s.may_write_unreadable(Unreadable::RemoteMode, None)
            .unwrap();
        s.set_read_only(true);
        for what in [
            Unreadable::UsbMode,
            Unreadable::MuteLed,
            Unreadable::RemoteMode,
        ] {
            match s.may_write_unreadable(what, Some(gate)) {
                Err(Error::ReadOnly(m)) => assert_eq!(m, what.to_string()),
                r => panic!("{r:?}"),
            }
        }
    }

    #[test]
    fn the_auxiliary_collection_opens_beside_the_channel() {
        let main = testing::fake();
        let frames = FakeHid::features_only();
        let f = found(
            Some(&TEST_ARGB),
            TEST_ARGB.pid,
            vec![
                collection("main", 0, 91),
                collection("frames", 1, 321),
                collection("other", 2, 91),
            ],
        );
        let mut opened = vec![];
        let mut s = Session::open_shaped(&f, &TEST_ARGB, &mut |c, sh| {
            opened.push((c.path.clone(), *sh));
            Ok(match c.path.as_str() {
                "main" => Box::new(main.clone()) as Box<dyn FeatureIo>,
                _ => Box::new(frames.clone()),
            })
        })
        .unwrap();
        assert_eq!(
            opened,
            [
                ("main".to_string(), Shape::feature(91).exact()),
                ("frames".to_string(), Shape::feature(321))
            ]
        );
        assert_eq!(s.aux_collection().unwrap().path, "frames");
        s.trace(true);
        let mut frame = vec![0u8; 321];
        frame[1] = 0x04;
        s.aux()
            .unwrap()
            .send(SendAs::Feature, &frame, false)
            .unwrap();
        assert_eq!(frames.sent(), [(Via::Feature, frame.clone())]);
        // The channel still talks the 90-byte report.
        s.query(Command::new(0x00, 0x81, 2), &[], 2).unwrap();
        let trace = s.trace(false);
        assert_eq!(trace.len(), 3);
        assert_eq!(trace[0].bytes, frame);
        assert_eq!(main.frames().len(), 2);

        // Without it, the session opens and says why there is none.
        let f = found(
            Some(&TEST_ARGB),
            TEST_ARGB.pid,
            vec![collection("main", 0, 91)],
        );
        let mut s = Session::open_with(&f, &TEST_ARGB, &mut |_| {
            Ok(Box::new(main.clone()) as Box<dyn FeatureIo>)
        })
        .unwrap();
        assert!(s.aux_collection().is_none());
        match s.aux() {
            Err(Error::Unsupported(why)) => {
                assert!(why.contains("no auxiliary collection"), "{why}")
            }
            r => panic!("{}", r.is_ok()),
        }
        // An entry without one.
        let mut s = testing::session(&TEST_MOUSE, &main);
        assert!(matches!(s.aux(), Err(Error::Unsupported(_))));
        // Sessions over an open channel can be given one.
        let extra = FakeHid::new();
        let mut s = testing::session(&TEST_MOUSE, &main).with_aux(Box::new(extra.clone()));
        s.aux()
            .unwrap()
            .send(SendAs::Output, &[0x17, 1], true)
            .unwrap();
        assert_eq!(extra.sent(), [(Via::Report, vec![0x17, 1])]);
    }

    #[test]
    fn the_auxiliary_collection_is_never_the_channel() {
        // The laptop's frames collection has the channel's shape.
        let fake = testing::fake();
        let f = found(
            Some(&TEST_LAPTOP),
            TEST_LAPTOP.pid,
            vec![collection("main", 2, 91)],
        );
        let mut s = Session::open_with(&f, &TEST_LAPTOP, &mut |_| {
            Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
        })
        .unwrap();
        assert_eq!(s.channel().unwrap().path, "main");
        assert!(s.aux().is_err());
        let f = found(
            Some(&TEST_LAPTOP),
            TEST_LAPTOP.pid,
            vec![collection("main", 2, 91), collection("kbd", 3, 91)],
        );
        let s = Session::open_with(&f, &TEST_LAPTOP, &mut |_| {
            Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
        })
        .unwrap();
        assert_eq!(s.channel().unwrap().path, "main");
        assert_eq!(s.aux_collection().unwrap().path, "kbd");
    }

    #[test]
    fn catalog_entries_of_other_families_open() {
        // The Hanbo AIO cooler: 65-byte output and input reports on MI_00.
        let info = by_pid(0x0f35).unwrap();
        assert!(matches!(
            info.transport,
            TransportSpec::Hid {
                channel: HidChannel::Aio64,
                ..
            }
        ));
        let fake = FakeHid::new();
        let f = found(
            Some(info),
            info.pid,
            vec![report_col("aio", 0, 0xff00, 65, 65)],
        );
        let mut bus = HidBus::new(vec![("aio", fake)]);
        let s = Session::open_shaped(&f, info, &mut |c, sh| bus.open(c, sh)).unwrap();
        assert_eq!(s.channel().unwrap().path, "aio");
        assert_eq!(bus.opened[0].1, Shape::output_input(65, 65));
    }

    #[test]
    fn frames_say_how_they_went() {
        let f = |dir, via| Frame {
            dir,
            via,
            bytes: vec![0x02, 0xab],
        };
        assert_eq!(f(Dir::Out, Via::Feature).to_string(), "> 02ab");
        assert_eq!(f(Dir::In, Via::Feature).to_string(), "< 02ab");
        assert_eq!(f(Dir::Out, Via::Report).to_string(), "> out 02ab");
        assert_eq!(f(Dir::In, Via::Report).to_string(), "< in 02ab");
        assert_eq!(f(Dir::Out, Via::Control).to_string(), "> set-out 02ab");
        assert_eq!(f(Dir::In, Via::Control).to_string(), "< get-in 02ab");
    }
}
