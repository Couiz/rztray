//! Webcams: the standard UVC controls through kernel-streaming
//! properties ([`crate::io::ks`], docs/protocol.md section 1.6).
//!
//! A camera has no 90-byte report channel, so it has no [`Session`]: a
//! [`CameraSession`] is its open video interface. The rules are the
//! session's: on entries that are not verified (every camera) a write
//! needs a successful read of the same control first and is read back
//! afterwards; a read-only session (the dump) sends only reads.
//!
//! Which controls: the entry's [`CameraMask`] names the ones Synapse
//! shows for the model, and they are always listed (with the error when
//! the camera lacks one). The other standard controls (gamma, backlight
//! compensation, power-line frequency, and sharpness and gain where the
//! mask lacks them) count when the camera gives a range for them: a UVC
//! camera says what it has. Vendor extension-unit controls (HDR, field of
//! view, autoframing) are not implemented.
//!
//! Values are in Windows' units: white balance in kelvin, exposure in log2
//! seconds (-5 is 1/32 s), pan and tilt in degrees, focus and zoom in the
//! camera's own steps; power-line frequency 0 off, 1 50 Hz, 2 60 Hz, 3
//! auto.
//!
//! Most cameras do not keep these settings: they go back to their
//! defaults when unplugged, and the next app that opens the camera may set
//! its own.
//!
//! [`SettingKey`] selector: 0x100 plus the property id for the processing
//! unit (`VIDEOPROCAMP`), 0x200 plus the id for the camera terminal
//! (`CAMERACONTROL`).

use std::any::Any;
use std::io;
use std::sync::Arc;

use super::{CapKind, Readings, SettingKey};
use crate::catalog::{CameraMask, Cap, DeviceInfo, TransportSpec};
use crate::io::ks::{self, camctl, procamp, PropSet, PropertyIo, Range};
use crate::io::Found;
use crate::ledger::{self, Ledger};
use crate::session::Session;
use crate::{Error, Result};

/// One standard control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Control {
    Brightness,
    Contrast,
    Saturation,
    Sharpness,
    Gamma,
    WhiteBalance,
    BacklightCompensation,
    Gain,
    PowerLineFrequency,
    Exposure,
    Focus,
    Zoom,
    Pan,
    Tilt,
}

impl Control {
    /// Every control, in the order they are listed: the image, then the
    /// lens.
    pub const ALL: [Control; 14] = [
        Control::Brightness,
        Control::Contrast,
        Control::Saturation,
        Control::Sharpness,
        Control::Gamma,
        Control::WhiteBalance,
        Control::BacklightCompensation,
        Control::Gain,
        Control::PowerLineFrequency,
        Control::Exposure,
        Control::Focus,
        Control::Zoom,
        Control::Pan,
        Control::Tilt,
    ];

    /// The name rzctl takes and prints.
    pub fn name(self) -> &'static str {
        match self {
            Control::Brightness => "brightness",
            Control::Contrast => "contrast",
            Control::Saturation => "saturation",
            Control::Sharpness => "sharpness",
            Control::Gamma => "gamma",
            Control::WhiteBalance => "white-balance",
            Control::BacklightCompensation => "backlight",
            Control::Gain => "gain",
            Control::PowerLineFrequency => "power-line",
            Control::Exposure => "exposure",
            Control::Focus => "focus",
            Control::Zoom => "zoom",
            Control::Pan => "pan",
            Control::Tilt => "tilt",
        }
    }

    /// A control by its name or a common alias (`wb`, `anti-flicker`...).
    pub fn parse(word: &str) -> Option<Control> {
        let w = word.to_ascii_lowercase().replace('_', "-");
        let alias = match w.as_str() {
            "wb" | "whitebalance" => Some(Control::WhiteBalance),
            "backlight-compensation" | "blc" => Some(Control::BacklightCompensation),
            "powerline" | "power-line-frequency" | "anti-flicker" | "flicker" => {
                Some(Control::PowerLineFrequency)
            }
            _ => None,
        };
        alias.or_else(|| Control::ALL.into_iter().find(|c| c.name() == w))
    }

    /// The property set and id.
    pub fn property(self) -> (PropSet, u32) {
        use PropSet::{CameraControl as Cc, VideoProcAmp as Pa};
        match self {
            Control::Brightness => (Pa, procamp::BRIGHTNESS),
            Control::Contrast => (Pa, procamp::CONTRAST),
            Control::Saturation => (Pa, procamp::SATURATION),
            Control::Sharpness => (Pa, procamp::SHARPNESS),
            Control::Gamma => (Pa, procamp::GAMMA),
            Control::WhiteBalance => (Pa, procamp::WHITEBALANCE),
            Control::BacklightCompensation => (Pa, procamp::BACKLIGHT_COMPENSATION),
            Control::Gain => (Pa, procamp::GAIN),
            Control::PowerLineFrequency => (Pa, procamp::POWERLINE_FREQUENCY),
            Control::Exposure => (Cc, camctl::EXPOSURE),
            Control::Focus => (Cc, camctl::FOCUS),
            Control::Zoom => (Cc, camctl::ZOOM),
            Control::Pan => (Cc, camctl::PAN),
            Control::Tilt => (Cc, camctl::TILT),
        }
    }

    /// The catalog's bit for the control; `None` for the ones the catalog
    /// does not name (they count when the camera has them).
    pub fn mask(self) -> Option<CameraMask> {
        Some(match self {
            Control::Brightness => CameraMask::BRIGHTNESS,
            Control::Contrast => CameraMask::CONTRAST,
            Control::Saturation => CameraMask::SATURATION,
            Control::Sharpness => CameraMask::SHARPNESS,
            Control::Gain => CameraMask::GAIN,
            Control::WhiteBalance => CameraMask::WHITE_BALANCE,
            Control::Exposure => CameraMask::EXPOSURE,
            Control::Focus => CameraMask::FOCUS,
            Control::Zoom => CameraMask::ZOOM,
            Control::Pan | Control::Tilt => CameraMask::PAN_TILT,
            Control::Gamma | Control::BacklightCompensation | Control::PowerLineFrequency => {
                return None
            }
        })
    }

    /// The write-after-read key: see the module documentation.
    pub fn key(self) -> SettingKey {
        let (set, id) = self.property();
        let base = match set {
            PropSet::VideoProcAmp => 0x100,
            PropSet::CameraControl => 0x200,
        };
        SettingKey::new(CapKind::Camera, base + id)
    }

    /// A value with its unit: `4600 K`, `-5 (1/32 s)`, `10°`, `50 Hz`.
    pub fn format(self, v: i32) -> String {
        match self {
            Control::WhiteBalance => format!("{v} K"),
            Control::Exposure if (-30..=30).contains(&v) => {
                if v < 0 {
                    format!("{v} (1/{} s)", 1u32 << -v)
                } else {
                    format!("{v} ({} s)", 1u32 << v)
                }
            }
            Control::Pan | Control::Tilt => format!("{v}°"),
            Control::PowerLineFrequency => match v {
                0 => "off".into(),
                1 => "50 Hz".into(),
                2 => "60 Hz".into(),
                3 => "auto".into(),
                _ => v.to_string(),
            },
            _ => v.to_string(),
        }
    }
}

/// The controls an entry names, in [`Control::ALL`] order.
pub fn listed(cap: &Cap) -> Vec<Control> {
    let Cap::Camera { controls } = *cap else {
        return Vec::new();
    };
    Control::ALL
        .into_iter()
        .filter(|c| c.mask().is_some_and(|m| controls.contains(m)))
        .collect()
}

/// A write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// Let the camera set the control (white balance, exposure, focus).
    Auto,
    /// This value; turns the automatic mode off.
    Manual(i32),
}

/// A control's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub value: i32,
    /// The camera sets the control itself.
    pub auto: bool,
    /// The control has an automatic mode.
    pub can_auto: bool,
}

impl State {
    /// `auto (4600 K)`, `manual, 30`, or the value alone for controls
    /// without an automatic mode.
    pub fn describe(&self, c: Control) -> String {
        let v = c.format(self.value);
        match (self.can_auto, self.auto) {
            (_, true) => format!("auto ({v})"),
            (true, false) => format!("manual, {v}"),
            (false, false) => v,
        }
    }
}

impl From<ks::Value> for State {
    fn from(v: ks::Value) -> State {
        State {
            value: v.value,
            auto: v.auto(),
            can_auto: v.can_auto(),
        }
    }
}

/// A range for people: `0..255, default 128`, `2800..6500 K step 10`,
/// or the power-line choices.
pub fn describe_range(c: Control, r: &Range) -> String {
    let mut s = if c == Control::PowerLineFrequency && r.max as i64 - r.min as i64 <= 3 {
        (r.min..=r.max)
            .map(|v| c.format(v))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        let unit = match c {
            Control::WhiteBalance => " K",
            Control::Pan | Control::Tilt => "°",
            _ => "",
        };
        let mut s = format!("{}..{}{unit}", r.min, r.max);
        if r.step > 1 {
            s.push_str(&format!(" step {}", r.step));
        }
        s
    };
    if let Some(d) = r.default {
        s.push_str(&format!(", default {}", c.format(d)));
    }
    if !r.settable {
        s.push_str(", read only");
    }
    s
}

/// An open camera: its catalog entry, its video interface, the
/// write-after-read ledger and read-only mode.
pub struct CameraSession {
    info: &'static DeviceInfo,
    pid: u16,
    path: Option<String>,
    io: Box<dyn PropertyIo>,
    ledger: Arc<Ledger>,
    read_only: bool,
    /// The device lock, held while the session is open.
    _lock: Option<Box<dyn Any>>,
}

/// The entry of an enumerated camera, else why it is not one.
fn camera_entry(found: &Found) -> Result<&'static DeviceInfo> {
    match found.info {
        Some(i) if i.transport == TransportSpec::Uvc => Ok(i),
        Some(i) => Err(Error::Unsupported(format!("{} is not a camera", i.name))),
        None => Err(Error::Unsupported(format!(
            "Razer device {:04X} is not in the catalog",
            found.pid
        ))),
    }
}

/// The video interface among a camera's collections.
pub fn video_interface(found: &Found) -> Option<&crate::io::Collection> {
    found
        .collections
        .iter()
        .find(|c| ks::is_camera_path(&c.path))
}

/// Why opening the camera failed, in words.
fn opening(info: &DeviceInfo, e: io::Error) -> Error {
    if ks::is_busy(&e) {
        return Error::Io(io::Error::new(
            io::ErrorKind::ResourceBusy,
            format!(
                "Windows did not let us open the {}: another app may hold it, or the camera \
                 privacy setting keeps desktop apps out (Settings, Privacy & security, Camera)",
                info.name
            ),
        ));
    }
    Error::Io(e)
}

impl CameraSession {
    /// Opens an enumerated camera's video interface, holding the device's
    /// lock. Opening does not start the camera.
    pub fn open(found: &Found) -> Result<CameraSession> {
        CameraSession::open_locked(found, None)
    }

    /// [`CameraSession::open`] for work that may be called off: `cancel`
    /// is asked once the device's lock is held, before the video
    /// interface is opened ([`crate::io::lock::acquire_unless`]).
    pub fn open_unless(found: &Found, cancel: &dyn Fn() -> bool) -> Result<CameraSession> {
        CameraSession::open_locked(found, Some(cancel))
    }

    fn open_locked(found: &Found, cancel: Option<&dyn Fn() -> bool>) -> Result<CameraSession> {
        use crate::io::lock::DeviceLock;
        CameraSession::open_through(
            found,
            cancel,
            |name| Ok(Box::new(DeviceLock::acquire(name)?)),
            |info, path| Ok(Box::new(ks::open(path).map_err(|e| opening(info, e))?)),
        )
    }

    /// Takes the device's lock with `acquire`, asks `cancel`, then opens
    /// the video interface with `open`.
    fn open_through(
        found: &Found,
        cancel: Option<&dyn Fn() -> bool>,
        acquire: impl FnOnce(&str) -> Result<Box<dyn Any>>,
        open: impl FnOnce(&'static DeviceInfo, &str) -> Result<Box<dyn PropertyIo>>,
    ) -> Result<CameraSession> {
        use crate::io::lock::{acquire_unless, lock_name_for};
        let info = camera_entry(found)?;
        let path = video_interface(found)
            .ok_or_else(|| Error::Unsupported(format!("{} has no video interface", info.name)))?
            .path
            .clone();
        let name = lock_name_for(found, info);
        let lock = acquire_unless(|| acquire(&name), cancel)?;
        let io = open(info, &path)?;
        let mut s = CameraSession::open_with(found, io)?;
        s._lock = Some(lock);
        Ok(s)
    }

    /// An enumerated camera over `io`, sharing the device's ledger. Takes
    /// no lock: [`CameraSession::open`] does.
    pub fn open_with(found: &Found, io: Box<dyn PropertyIo>) -> Result<CameraSession> {
        let info = camera_entry(found)?;
        let video = video_interface(found);
        Ok(CameraSession {
            info,
            pid: found.pid,
            path: video.map(|c| c.path.clone()),
            io,
            // The ledger of the interface it talks through, when there is one.
            ledger: ledger::for_device(&match video {
                Some(c) => ledger::LedgerId::of_channel(found, c),
                None => ledger::LedgerId::of(found),
            }),
            read_only: false,
            _lock: None,
        })
    }

    /// A camera over `io`, with a ledger of its own.
    pub fn with_io(info: &'static DeviceInfo, io: Box<dyn PropertyIo>) -> CameraSession {
        CameraSession {
            info,
            pid: info.pid,
            path: None,
            io,
            ledger: Arc::new(Ledger::default()),
            read_only: false,
            _lock: None,
        }
    }

    pub fn info(&self) -> &'static DeviceInfo {
        self.info
    }

    pub fn pid(&self) -> u16 {
        self.pid
    }

    /// The video interface's path, when opened from enumeration.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn is_verified(&self) -> bool {
        self.info.is_verified()
    }

    /// Read-only mode: writes fail before any request.
    pub fn set_read_only(&mut self, on: bool) {
        self.read_only = on;
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// The controls the entry names.
    pub fn listed(&self) -> Vec<Control> {
        self.info.caps.iter().flat_map(listed).collect()
    }

    /// The controls to show: those the entry names, then the others the
    /// camera gives a range for (each asked once).
    pub fn controls(&mut self) -> Vec<Control> {
        self.controls_until(&|| false).unwrap_or_default()
    }

    /// [`CameraSession::controls`], asking `stop` before each request:
    /// `None`, with the rest not asked, once it says so.
    pub fn controls_until(&mut self, stop: &dyn Fn() -> bool) -> Option<Vec<Control>> {
        let named = self.listed();
        let mut out = named.clone();
        for c in Control::ALL {
            if named.contains(&c) {
                continue;
            }
            if stop() {
                return None;
            }
            if self.range(c).is_ok() {
                out.push(c);
            }
        }
        out.sort();
        Some(out)
    }

    fn fail(&self, c: Control, e: io::Error) -> Error {
        if ks::is_missing(&e) {
            Error::Unsupported(format!(
                "the {} has no {} control",
                self.info.name,
                c.name()
            ))
        } else if ks::is_busy(&e) {
            Error::Io(io::Error::new(
                io::ErrorKind::ResourceBusy,
                format!(
                    "the {} refused: another app is using the camera; close it and try again",
                    self.info.name
                ),
            ))
        } else if e.raw_os_error() == Some(87) {
            // ERROR_INVALID_PARAMETER: a value the camera does not take.
            Error::InvalidArgument(format!("the camera refused this {}", c.name()))
        } else {
            Error::Io(e)
        }
    }

    /// A control's range and default (basic support). A read.
    pub fn range(&mut self, c: Control) -> Result<Range> {
        let (set, id) = c.property();
        ks::range(self.io.as_mut(), set, id).map_err(|e| self.fail(c, e))
    }

    /// Reads a control. A success lets the control be written.
    pub fn get(&mut self, c: Control) -> Result<State> {
        let (set, id) = c.property();
        let r = ks::get(self.io.as_mut(), set, id).map_err(|e| self.fail(c, e));
        match r {
            Ok(_) => self.ledger.record(c.key()),
            Err(_) => self.ledger.forget(c.key()),
        }
        r.map(State::from)
    }

    /// Writes a control, after checking it against the camera's range. On
    /// untested cameras the control must have been read first, and is
    /// read back after.
    pub fn set(&mut self, c: Control, to: Setting) -> Result<()> {
        let what = format!("camera {}", c.name());
        if self.read_only {
            return Err(Error::ReadOnly(what));
        }
        if !self.is_verified() && !self.ledger.has(c.key()) {
            return Err(Error::NotRead(what));
        }
        let range = self.range(c)?;
        if !range.settable {
            return Err(Error::Unsupported(format!(
                "the {}'s {} cannot be set",
                self.info.name,
                c.name()
            )));
        }
        let (value, flags) = match to {
            Setting::Manual(v) => {
                if !range.allows(v) {
                    return Err(Error::InvalidArgument(format!(
                        "{} must be {}",
                        c.name(),
                        describe_range(
                            c,
                            &Range {
                                default: None,
                                ..range
                            }
                        )
                    )));
                }
                (v, ks::FLAG_MANUAL)
            }
            Setting::Auto => {
                let now = self.get(c)?;
                if !now.can_auto {
                    return Err(Error::InvalidArgument(format!(
                        "{} has no automatic mode on this camera",
                        c.name()
                    )));
                }
                (now.value, ks::FLAG_AUTO)
            }
        };
        let (set, id) = c.property();
        ks::set(self.io.as_mut(), set, id, value, flags).map_err(|e| self.fail(c, e))?;
        if self.is_verified() {
            return Ok(());
        }
        let back = self.get(c)?;
        let kept = match to {
            Setting::Auto => back.auto,
            Setting::Manual(v) => !back.auto && back.value == v,
        };
        if !kept {
            return Err(Error::NotKept(what));
        }
        Ok(())
    }
}

/// One reading per control for a dump: its state and range, or the
/// error. Sends only reads.
pub fn readings(s: &mut CameraSession, out: &mut Readings) {
    for c in s.controls() {
        let value = s.get(c).and_then(|st| {
            let range = s.range(c)?;
            Ok(format!(
                "{} ({})",
                st.describe(c),
                describe_range(c, &range)
            ))
        });
        out.items.push(super::Reading {
            name: c.name().to_string(),
            value,
            frames: Vec::new(),
        });
    }
}

/// The dump of this capability over a 90-byte report session: a camera has
/// none, so it says where the controls are read. Sends nothing.
pub fn dump(_s: &mut Session, cap: &Cap, out: &mut Readings) {
    out.items.push(super::Reading {
        name: cap.kind().name().to_string(),
        value: Err(Error::Unsupported(
            "camera controls are read through the camera's video interface".into(),
        )),
        frames: Vec::new(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{by_pid, Guid, Link};
    use crate::io::ks::fake::{FakeCamera, FakeControl};
    use crate::io::Collection;

    const KIYO_PRO: u16 = 0x0e05;
    const KIYO_V2_PRO: u16 = 0x0e0a;

    /// A Kiyo Pro: brightness 128, white balance auto at 4600 K, focus
    /// manual at 30 in steps of 5, power line 60 Hz; no zoom.
    fn camera() -> FakeCamera {
        let f = FakeCamera::default();
        f.control(
            PropSet::VideoProcAmp,
            procamp::BRIGHTNESS,
            FakeControl::new(128, 0, 255),
        );
        f.control(
            PropSet::VideoProcAmp,
            procamp::CONTRAST,
            FakeControl::new(128, 0, 255),
        );
        f.control(
            PropSet::VideoProcAmp,
            procamp::WHITEBALANCE,
            FakeControl::new(4600, 2800, 6500).step(10).auto(true),
        );
        f.control(
            PropSet::VideoProcAmp,
            procamp::POWERLINE_FREQUENCY,
            FakeControl::new(2, 0, 2),
        );
        f.control(
            PropSet::CameraControl,
            camctl::FOCUS,
            FakeControl::new(30, 0, 255).step(5).auto(false),
        );
        f
    }

    fn session(pid: u16, f: &FakeCamera) -> CameraSession {
        CameraSession::with_io(by_pid(pid).unwrap(), Box::new(f.clone()))
    }

    #[test]
    fn names_ids_and_keys() {
        for c in Control::ALL {
            assert_eq!(Control::parse(c.name()), Some(c));
        }
        assert_eq!(Control::parse("WB"), Some(Control::WhiteBalance));
        assert_eq!(
            Control::parse("anti-flicker"),
            Some(Control::PowerLineFrequency)
        );
        assert_eq!(Control::parse("white_balance"), Some(Control::WhiteBalance));
        assert_eq!(Control::parse("hdr"), None);
        assert_eq!(Control::Focus.property(), (PropSet::CameraControl, 6));
        assert_eq!(
            Control::Focus.key(),
            SettingKey::new(CapKind::Camera, 0x206)
        );
        assert_eq!(Control::Gain.key(), SettingKey::new(CapKind::Camera, 0x109));
        let keys: std::collections::HashSet<_> = Control::ALL.iter().map(|c| c.key()).collect();
        assert_eq!(keys.len(), Control::ALL.len());
    }

    #[test]
    fn formats_values() {
        assert_eq!(Control::WhiteBalance.format(4600), "4600 K");
        assert_eq!(Control::Exposure.format(-5), "-5 (1/32 s)");
        assert_eq!(Control::Exposure.format(0), "0 (1 s)");
        assert_eq!(Control::Exposure.format(2), "2 (4 s)");
        assert_eq!(Control::Exposure.format(-40), "-40");
        assert_eq!(Control::Pan.format(-10), "-10°");
        assert_eq!(Control::PowerLineFrequency.format(1), "50 Hz");
        assert_eq!(Control::Brightness.format(128), "128");
        let r = Range {
            min: 0,
            max: 2,
            step: 1,
            default: Some(2),
            settable: true,
        };
        assert_eq!(
            describe_range(Control::PowerLineFrequency, &r),
            "off, 50 Hz, 60 Hz, default 60 Hz"
        );
        let r = Range {
            min: 2800,
            max: 6500,
            step: 10,
            default: Some(4600),
            settable: true,
        };
        assert_eq!(
            describe_range(Control::WhiteBalance, &r),
            "2800..6500 K step 10, default 4600 K"
        );
        // A span past i32: no overflow, and not listed value by value.
        let r = Range {
            min: i32::MIN,
            max: 0,
            step: 1,
            default: None,
            settable: true,
        };
        assert_eq!(
            describe_range(Control::PowerLineFrequency, &r),
            "-2147483648..0"
        );
        let st = State {
            value: 4600,
            auto: true,
            can_auto: true,
        };
        assert_eq!(st.describe(Control::WhiteBalance), "auto (4600 K)");
        let st = State { auto: false, ..st };
        assert_eq!(st.describe(Control::WhiteBalance), "manual, 4600 K");
    }

    #[test]
    fn the_catalog_names_the_listed_controls() {
        let f = camera();
        let s = session(KIYO_PRO, &f);
        assert_eq!(
            s.listed(),
            [
                Control::Brightness,
                Control::Contrast,
                Control::Saturation,
                Control::WhiteBalance,
                Control::Focus,
                Control::Zoom
            ]
        );
        let v2 = session(KIYO_V2_PRO, &f);
        assert!(v2.listed().contains(&Control::Sharpness));
        assert!(v2.listed().contains(&Control::Pan) && v2.listed().contains(&Control::Tilt));
        assert!(!v2.listed().contains(&Control::Gamma));
    }

    #[test]
    fn controls_add_what_the_camera_has() {
        let f = camera();
        let mut s = session(KIYO_PRO, &f);
        // Power-line frequency is not in the entry but the camera has it;
        // the listed ones stay even when the camera lacks them (zoom).
        assert_eq!(
            s.controls(),
            [
                Control::Brightness,
                Control::Contrast,
                Control::Saturation,
                Control::WhiteBalance,
                Control::PowerLineFrequency,
                Control::Focus,
                Control::Zoom
            ]
        );
        // Only range queries were sent.
        assert!(f.log().iter().all(|l| l.starts_with("support")));
    }

    #[test]
    fn reads_values_and_ranges() {
        let f = camera();
        let mut s = session(KIYO_PRO, &f);
        assert_eq!(
            s.get(Control::WhiteBalance).unwrap(),
            State {
                value: 4600,
                auto: true,
                can_auto: true
            }
        );
        let r = s.range(Control::Focus).unwrap();
        assert_eq!((r.min, r.max, r.step, r.default), (0, 255, 5, Some(30)));
        assert!(matches!(s.get(Control::Zoom), Err(Error::Unsupported(_))));
        assert_eq!(
            f.log(),
            [
                "get procamp 7",
                "support camctl 6",
                "support camctl 6",
                "get camctl 3"
            ]
        );
    }

    #[test]
    fn writes_after_a_read_and_reads_back() {
        let f = camera();
        let mut s = session(KIYO_PRO, &f);
        // Not read yet: nothing is sent.
        assert!(matches!(
            s.set(Control::Focus, Setting::Manual(40)),
            Err(Error::NotRead(_))
        ));
        assert!(f.log().is_empty());

        s.get(Control::Focus).unwrap();
        f.clear_log();
        s.set(Control::Focus, Setting::Manual(40)).unwrap();
        assert_eq!(
            f.log(),
            [
                "support camctl 6",
                "support camctl 6",
                "set camctl 6 40 manual",
                "get camctl 6"
            ]
        );
        assert_eq!(
            f.get(PropSet::CameraControl, camctl::FOCUS).unwrap().value,
            40
        );

        // Off the camera's steps or range: refused before the write.
        f.clear_log();
        for v in [42, 260, -5] {
            assert!(matches!(
                s.set(Control::Focus, Setting::Manual(v)),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(f.log().iter().all(|l| !l.starts_with("set")));

        // Auto: the current value goes with the flag.
        s.set(Control::Focus, Setting::Auto).unwrap();
        assert!(f.get(PropSet::CameraControl, camctl::FOCUS).unwrap().auto);
        assert!(f.log().contains(&"set camctl 6 40 auto".to_string()));

        // A manual value turns auto off.
        s.set(Control::Focus, Setting::Manual(35)).unwrap();
        let now = f.get(PropSet::CameraControl, camctl::FOCUS).unwrap();
        assert_eq!((now.value, now.auto), (35, false));

        // No automatic mode: refused.
        s.get(Control::Brightness).unwrap();
        assert!(matches!(
            s.set(Control::Brightness, Setting::Auto),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn a_write_the_camera_does_not_keep_fails() {
        let f = camera();
        f.ignore_sets(true);
        let mut s = session(KIYO_PRO, &f);
        s.get(Control::Brightness).unwrap();
        assert!(matches!(
            s.set(Control::Brightness, Setting::Manual(100)),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn read_only_sends_no_write() {
        let f = camera();
        let mut s = session(KIYO_PRO, &f);
        s.get(Control::Brightness).unwrap();
        s.set_read_only(true);
        f.clear_log();
        assert!(matches!(
            s.set(Control::Brightness, Setting::Manual(100)),
            Err(Error::ReadOnly(_))
        ));
        assert!(f.log().is_empty());
    }

    #[test]
    fn a_busy_camera_says_so() {
        let f = camera();
        f.busy(true);
        let mut s = session(KIYO_PRO, &f);
        let Err(Error::Io(e)) = s.get(Control::Brightness) else {
            panic!()
        };
        assert_eq!(e.kind(), io::ErrorKind::ResourceBusy);
        assert!(e.to_string().contains("another app"), "{e}");
        // The failed read does not let a write through.
        f.busy(false);
        assert!(matches!(
            s.set(Control::Brightness, Setting::Manual(1)),
            Err(Error::NotRead(_))
        ));
    }

    fn found(pid: u16, path: &str) -> Found {
        Found {
            info: by_pid(pid),
            pid,
            link: Link::Wired,
            container: Some(Guid(0xca3e_0001)),
            collections: vec![Collection {
                path: path.into(),
                mi: Some(0),
                col: None,
                usage_page: 0,
                usage: 0,
                input_len: 0,
                output_len: 0,
                feature_len: 0,
            }],
            shared: None,
        }
    }

    #[test]
    fn control_discovery_stops_before_and_between_its_requests() {
        let f = camera();
        let mut s = session(KIYO_PRO, &f);
        // Stopped before it starts: nothing is asked.
        assert_eq!(s.controls_until(&|| true), None);
        assert!(f.log().is_empty(), "{:?}", f.log());
        // Stopped once two queries went: no third.
        let stop = || f.log().len() >= 2;
        assert_eq!(s.controls_until(&stop), None);
        assert_eq!(f.log().len(), 2, "{:?}", f.log());
        // Not stopped: as `controls`.
        f.clear_log();
        let all = s.controls_until(&|| false).unwrap();
        let sent = f.log().len();
        f.clear_log();
        assert_eq!(s.controls(), all);
        assert_eq!(f.log().len(), sent);
    }

    #[test]
    fn a_camera_open_called_off_while_it_waited_for_the_lock_opens_nothing() {
        use std::cell::Cell;
        let path = r"\?\usb#vid_1532&pid_0e05&mi_00#6&a&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\global";
        let found = found(KIYO_PRO, path);
        let f = camera();
        let (off, opened) = (Cell::new(false), Cell::new(false));
        // The lock comes free only after the pane closed (rzctl held it).
        let open = |off_now: bool| {
            off.set(false);
            opened.set(false);
            CameraSession::open_through(
                &found,
                Some(&|| off.get()),
                |_| {
                    off.set(off_now);
                    Ok(Box::new(()))
                },
                |_, _| {
                    opened.set(true);
                    Ok(Box::new(f.clone()))
                },
            )
        };
        let r = open(true);
        assert!(
            matches!(r, Err(Error::Io(ref e)) if e.kind() == io::ErrorKind::Interrupted),
            "{:?}",
            r.err()
        );
        assert!(!opened.get(), "the video interface is not opened");
        assert!(f.log().is_empty());
        // Not called off: opened as before.
        let s = open(false).unwrap();
        assert!(opened.get());
        assert_eq!(s.path(), Some(path));
    }

    #[test]
    fn opens_enumerated_cameras_only() {
        let path = r"\\?\usb#vid_1532&pid_0e05&mi_00#6&a&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\global";
        let f = camera();
        let s = CameraSession::open_with(&found(KIYO_PRO, path), Box::new(f.clone())).unwrap();
        assert_eq!(s.path(), Some(path));
        assert_eq!(s.pid(), KIYO_PRO);
        assert!(matches!(
            CameraSession::open_with(&found(0x00e5, path), Box::new(f.clone())),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(
            CameraSession::open_with(&found(0x0fff, path), Box::new(f)),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn readings_read_everything_and_write_nothing() {
        let f = camera();
        let mut s = session(KIYO_PRO, &f);
        s.set_read_only(true);
        let mut r = Readings::default();
        readings(&mut s, &mut r);
        let lines: Vec<String> = r
            .items
            .iter()
            .map(|i| match &i.value {
                Ok(v) => format!("{}: {v}", i.name),
                Err(e) => format!("{}: error: {e}", i.name),
            })
            .collect();
        assert_eq!(lines[0], "brightness: 128 (0..255, default 128)");
        assert_eq!(
            lines[3],
            "white-balance: auto (4600 K) (2800..6500 K step 10, default 4600 K)"
        );
        assert_eq!(
            lines[4],
            "power-line: 60 Hz (off, 50 Hz, 60 Hz, default 60 Hz)"
        );
        assert!(
            lines[2].starts_with("saturation: error: not supported"),
            "{lines:?}"
        );
        assert!(f.log().iter().all(|l| !l.starts_with("set")));
    }
}
