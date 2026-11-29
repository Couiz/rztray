//! UVC cameras through kernel-streaming properties (docs/protocol.md, section 1.6).
//!
//! A webcam's standard controls are KS properties of its capture filter:
//! the UVC processing unit's (brightness, contrast, white balance...) in
//! the `VIDEOPROCAMP` set, the camera terminal's (exposure, focus, zoom,
//! pan, tilt) in the `CAMERACONTROL` set. They are read and written with
//! `IOCTL_KS_PROPERTY` through `DeviceIoControl` on the device interface
//! Windows registers for the camera in `KSCATEGORY_VIDEO_CAMERA`: a
//! `CreateFile` and an ioctl, no DirectShow, Media Foundation or COM.
//! usbvideo.sys turns each property into the UVC control request. Vendor
//! extension units (HDR, field of view, autoframing) are not here.
//!
//! The requests and answers are encoded here byte by byte, so the host
//! tests them. On Windows the layouts, ids and GUIDs are checked against
//! windows-sys's `Win32_Media_KernelStreaming` definitions at compile time.
//!
//! Layouts (x64, little-endian):
//!
//! - `KSPROPERTY_VIDEOPROCAMP_S` and `KSPROPERTY_CAMERACONTROL_S`, 40
//!   bytes: the property (`Set` GUID, 16 bytes; `Id`, 4; `Flags`, 4: the
//!   request type), then `Value` (i32), `Flags` (auto 1, manual 2),
//!   `Capabilities` (the flags the control takes) and 4 bytes of padding.
//!   The same structure is the request and the property data.
//! - A basic-support (or default-values) answer starts with a
//!   `KSPROPERTY_DESCRIPTION`, 40 bytes: access flags (get 1, set 2), the
//!   size of the whole answer, the value type's id (24 bytes) and the
//!   number of member lists. Each list follows: a
//!   `KSPROPERTY_MEMBERSHEADER` (16 bytes: kind, size of one member,
//!   count, flags) and its members. A stepped range is a
//!   `KSPROPERTY_STEPPING_LONG` (step, reserved, minimum, maximum); a list
//!   of values flagged "default" holds the default.

use std::io;

use crate::catalog::Guid;

/// `CTL_CODE(FILE_DEVICE_KS, 0, METHOD_NEITHER, FILE_ANY_ACCESS)`.
pub const IOCTL_KS_PROPERTY: u32 = 0x002f_0003;

/// The request types (`KSPROPERTY_TYPE_*`), also the access flags of a
/// description (get, set).
pub mod kind {
    pub const GET: u32 = 0x1;
    pub const SET: u32 = 0x2;
    pub const BASICSUPPORT: u32 = 0x200;
    pub const DEFAULTVALUES: u32 = 0x1_0000;
}

/// The value is set automatically by the camera.
pub const FLAG_AUTO: u32 = 0x1;
/// The value is the one written.
pub const FLAG_MANUAL: u32 = 0x2;

/// `KSPROPERTY_VIDEOPROCAMP_S` and `KSPROPERTY_CAMERACONTROL_S`.
pub const PROPERTY_LEN: usize = 40;
/// `KSPROPERTY_DESCRIPTION`.
pub const DESCRIPTION_LEN: usize = 40;
/// `KSPROPERTY_MEMBERSHEADER`.
pub const MEMBERS_HEADER_LEN: usize = 16;
/// `KSPROPERTY_STEPPING_LONG`.
pub const STEPPING_LEN: usize = 16;

pub(crate) const MEMBER_RANGES: u32 = 1;
pub(crate) const MEMBER_STEPPEDRANGES: u32 = 2;
pub(crate) const MEMBER_VALUES: u32 = 3;
pub(crate) const MEMBER_FLAG_DEFAULT: u32 = 1;

/// The largest basic-support answer read; real ones are under 100 bytes.
const MAX_DESCRIPTION: usize = 4096;

/// The property ids of the `VIDEOPROCAMP` set (`KSPROPERTY_VIDEOPROCAMP_*`).
pub mod procamp {
    pub const BRIGHTNESS: u32 = 0;
    pub const CONTRAST: u32 = 1;
    pub const HUE: u32 = 2;
    pub const SATURATION: u32 = 3;
    pub const SHARPNESS: u32 = 4;
    pub const GAMMA: u32 = 5;
    pub const WHITEBALANCE: u32 = 7;
    pub const BACKLIGHT_COMPENSATION: u32 = 8;
    pub const GAIN: u32 = 9;
    pub const POWERLINE_FREQUENCY: u32 = 13;
}

/// The property ids of the `CAMERACONTROL` set
/// (`KSPROPERTY_CAMERACONTROL_*`).
pub mod camctl {
    pub const PAN: u32 = 0;
    pub const TILT: u32 = 1;
    pub const ZOOM: u32 = 3;
    pub const EXPOSURE: u32 = 4;
    pub const FOCUS: u32 = 6;
}

/// The device interface classes a camera registers.
pub const KSCATEGORY_VIDEO_CAMERA: Guid = Guid(0xe5323777_f976_4f5b_9b55_b94699c46e44);
pub const KSCATEGORY_CAPTURE: Guid = Guid(0x65e8773d_8f56_11d0_a3b9_00a0c9223196);
pub const KSCATEGORY_VIDEO: Guid = Guid(0x6994ad05_93ef_11d0_a3cc_00a0c9223196);

/// The two property sets of the standard controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PropSet {
    /// `PROPSETID_VIDCAP_VIDEOPROCAMP`: the UVC processing unit.
    VideoProcAmp,
    /// `PROPSETID_VIDCAP_CAMERACONTROL`: the UVC camera terminal.
    CameraControl,
}

impl PropSet {
    pub const fn guid(self) -> Guid {
        match self {
            PropSet::VideoProcAmp => Guid(0xc6e13360_30ac_11d0_a18c_00a0c9118956),
            PropSet::CameraControl => Guid(0xc6e13370_30ac_11d0_a18c_00a0c9118956),
        }
    }
}

/// A GUID as it lies in memory: the first three fields little-endian, the
/// last eight bytes as written.
pub fn guid_bytes(g: Guid) -> [u8; 16] {
    let v = g.0;
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&((v >> 96) as u32).to_le_bytes());
    b[4..6].copy_from_slice(&((v >> 80) as u16).to_le_bytes());
    b[6..8].copy_from_slice(&((v >> 64) as u16).to_le_bytes());
    b[8..16].copy_from_slice(&(v as u64).to_be_bytes());
    b
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    u32_at(b, at).map(|v| v as i32)
}

/// One property request on a control: `KSPROPERTY_VIDEOPROCAMP_S` or
/// `KSPROPERTY_CAMERACONTROL_S` (the two have one layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub set: PropSet,
    pub id: u32,
    /// One of [`kind`].
    pub kind: u32,
    pub value: i32,
    /// [`FLAG_AUTO`] or [`FLAG_MANUAL`] on a write; 0 otherwise.
    pub flags: u32,
}

impl Request {
    pub fn new(set: PropSet, id: u32, kind: u32) -> Request {
        Request {
            set,
            id,
            kind,
            value: 0,
            flags: 0,
        }
    }

    pub fn encode(&self) -> [u8; PROPERTY_LEN] {
        let mut b = [0u8; PROPERTY_LEN];
        b[0..16].copy_from_slice(&guid_bytes(self.set.guid()));
        b[16..20].copy_from_slice(&self.id.to_le_bytes());
        b[20..24].copy_from_slice(&self.kind.to_le_bytes());
        b[24..28].copy_from_slice(&self.value.to_le_bytes());
        b[28..32].copy_from_slice(&self.flags.to_le_bytes());
        b
    }
}

/// A control's value as a GET answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub value: i32,
    /// [`FLAG_AUTO`] or [`FLAG_MANUAL`].
    pub flags: u32,
    /// The flags the control takes.
    pub caps: u32,
}

impl Value {
    /// Decodes the property data of a GET; `None` when it is short.
    pub fn decode(b: &[u8]) -> Option<Value> {
        Some(Value {
            value: i32_at(b, 24)?,
            flags: u32_at(b, 28)?,
            caps: u32_at(b, 32)?,
        })
    }

    pub fn auto(&self) -> bool {
        self.flags & FLAG_AUTO != 0
    }

    /// Whether the control can be left to the camera.
    pub fn can_auto(&self) -> bool {
        self.caps & FLAG_AUTO != 0
    }
}

/// A control's range, from basic support, and its default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub min: i32,
    pub max: i32,
    /// At least 1.
    pub step: u32,
    pub default: Option<i32>,
    /// Whether the control may be written (the description's access
    /// flags).
    pub settable: bool,
}

impl Range {
    /// Whether `v` is in the range and on a step from the minimum.
    pub fn allows(&self, v: i32) -> bool {
        let step = self.step.max(1) as i64;
        v >= self.min && v <= self.max && (v as i64 - self.min as i64) % step == 0
    }
}

/// The access flags and the whole size from the description at the start
/// of a basic-support answer.
pub fn description(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < DESCRIPTION_LEN {
        return None;
    }
    Some((u32_at(b, 0)?, u32_at(b, 4)?))
}

/// What the member lists of a basic-support or default-values answer say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Members {
    /// Minimum, maximum and step of the first range.
    pub range: Option<(i32, i32, u32)>,
    /// The first value of a list flagged default.
    pub default: Option<i32>,
}

/// Walks the member lists after the description. Lists that run past the
/// answer end the walk, and a range whose minimum is above its maximum is
/// not a range.
pub fn members(b: &[u8]) -> Members {
    let mut m = Members::default();
    let count = u32_at(b, 32).unwrap_or(0);
    let mut at = DESCRIPTION_LEN;
    for _ in 0..count {
        let (Some(kind), Some(size), Some(n), Some(flags)) = (
            u32_at(b, at),
            u32_at(b, at + 4),
            u32_at(b, at + 8),
            u32_at(b, at + 12),
        ) else {
            break;
        };
        at += MEMBERS_HEADER_LEN;
        let len = (size as usize).saturating_mul(n as usize);
        let Some(data) = b.get(at..at.saturating_add(len)) else {
            break;
        };
        at += len;
        if n == 0 {
            continue;
        }
        let one = &data[..size as usize];
        match kind {
            MEMBER_STEPPEDRANGES if m.range.is_none() && one.len() >= STEPPING_LEN => {
                if let (Some(step), Some(min), Some(max)) =
                    (u32_at(one, 0), i32_at(one, 8), i32_at(one, 12))
                {
                    m.range = (min <= max).then_some((min, max, step.max(1)));
                }
            }
            MEMBER_RANGES if m.range.is_none() => {
                if let (Some(min), Some(max)) = (i32_at(one, 0), i32_at(one, 4)) {
                    m.range = (min <= max).then_some((min, max, 1));
                }
            }
            MEMBER_VALUES if m.default.is_none() && flags & MEMBER_FLAG_DEFAULT != 0 => {
                m.default = i32_at(one, 0);
            }
            _ => {}
        }
    }
    m
}

/// One `IOCTL_KS_PROPERTY`: a camera's filter, or a fake in tests.
pub trait PropertyIo {
    /// Sends `request` (the property) with `data` as the property data:
    /// read by the driver on a SET, filled in on the other requests.
    /// Returns how many bytes of `data` the driver filled in.
    fn property(&mut self, request: &[u8], data: &mut [u8]) -> io::Result<usize>;
}

fn bad_answer(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("the camera's answer to {what} is too short"),
    )
}

/// Reads a control: GET.
pub fn get(io: &mut dyn PropertyIo, set: PropSet, id: u32) -> io::Result<Value> {
    let req = Request::new(set, id, kind::GET).encode();
    let mut data = req;
    let n = io.property(&req, &mut data)?;
    Value::decode(&data[..n.min(PROPERTY_LEN)]).ok_or_else(|| bad_answer("a read"))
}

/// Writes a control: SET with `value` and [`FLAG_AUTO`] or
/// [`FLAG_MANUAL`].
pub fn set(
    io: &mut dyn PropertyIo,
    set: PropSet,
    id: u32,
    value: i32,
    flags: u32,
) -> io::Result<()> {
    let req = Request {
        set,
        id,
        kind: kind::SET,
        value,
        flags,
    }
    .encode();
    let mut data = req;
    io.property(&req, &mut data)?;
    Ok(())
}

/// A request whose answer is a description and its member lists: the
/// description alone first, for its size, then the whole answer.
fn described(io: &mut dyn PropertyIo, req: &Request) -> io::Result<(u32, Vec<u8>)> {
    let req = req.encode();
    let mut head = [0u8; DESCRIPTION_LEN];
    let n = io.property(&req, &mut head)?;
    let (access, size) =
        description(&head[..n.min(DESCRIPTION_LEN)]).ok_or_else(|| bad_answer("a range query"))?;
    let size = size as usize;
    if size <= DESCRIPTION_LEN {
        return Ok((access, head.to_vec()));
    }
    let mut full = vec![0u8; size.min(MAX_DESCRIPTION)];
    let n = io.property(&req, &mut full)?;
    full.truncate(n.min(full.len()));
    Ok((access, full))
}

/// A control's range and default: basic support, then the default values
/// when basic support does not carry the default.
pub fn range(io: &mut dyn PropertyIo, set: PropSet, id: u32) -> io::Result<Range> {
    let (access, answer) = described(io, &Request::new(set, id, kind::BASICSUPPORT))?;
    let m = members(&answer);
    let (min, max, step) = m.range.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the camera gave no range for the control",
        )
    })?;
    let mut default = m.default;
    if default.is_none() {
        // Optional: a camera without default values still has a range.
        if let Ok((_, d)) = described(io, &Request::new(set, id, kind::DEFAULTVALUES)) {
            default = members(&d).default;
        }
    }
    Ok(Range {
        min,
        max,
        step,
        default,
        settable: access & kind::SET != 0,
    })
}

// ---- device paths -----------------------------------------------------------------

/// What a camera's device interface path says:
/// `\\?\usb#vid_1532&pid_0e05&mi_00#6&2f7b1d&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\global`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraPath {
    pub vid: u16,
    pub pid: u16,
    /// The USB interface (`MI_NN`) of the video function.
    pub mi: Option<u8>,
    /// The device instance, lowercase: the same in every interface class
    /// the camera registers.
    pub instance: String,
    /// The interface class: the GUID after the instance.
    pub class: Option<Guid>,
}

fn parse_guid(s: &str) -> Option<Guid> {
    let hex: String = s
        .strip_prefix('{')?
        .strip_suffix('}')?
        .chars()
        .filter(|&c| c != '-')
        .collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok().map(Guid)
}

/// Parses a camera's device interface path; `None` when it has no vendor
/// and product id.
pub fn parse_path(path: &str) -> Option<CameraPath> {
    let lower = path.to_ascii_lowercase();
    let body = lower.strip_prefix(r"\\?\").unwrap_or(&lower);
    let parts: Vec<&str> = body.split('#').collect();
    // bus, device id, instance, class (with the reference string).
    let id = parts.get(1)?;
    let parsed = super::path::parse(id)?;
    let class = parts
        .get(3)
        .and_then(|c| parse_guid(c.split('\\').next().unwrap_or("")));
    Some(CameraPath {
        vid: parsed.vid,
        pid: parsed.pid,
        mi: parsed.mi,
        instance: parts[..parts.len().min(3)].join("#"),
        class,
    })
}

/// Whether a device path is a camera's video interface (not one of its
/// HID collections).
pub fn is_camera_path(path: &str) -> bool {
    parse_path(path).is_some_and(|p| {
        p.class.is_some_and(|c| {
            [
                KSCATEGORY_VIDEO_CAMERA,
                KSCATEGORY_CAPTURE,
                KSCATEGORY_VIDEO,
            ]
            .contains(&c)
        })
    })
}

/// A camera's video interface as enumeration sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawCamera {
    pub path: String,
    pub parsed: CameraPath,
    pub container: Option<Guid>,
}

/// Picks one interface per camera, Razer's only: each in
/// `KSCATEGORY_VIDEO_CAMERA`, and, for cameras Windows registered only in
/// the older classes, the one in `KSCATEGORY_CAPTURE` that is also in
/// `KSCATEGORY_VIDEO` (capture alone is also the microphone).
pub fn pick(
    camera: Vec<RawCamera>,
    capture: Vec<RawCamera>,
    video: &[RawCamera],
) -> Vec<RawCamera> {
    let mut out: Vec<RawCamera> = Vec::new();
    let is_video = |c: &RawCamera| video.iter().any(|v| v.parsed.instance == c.parsed.instance);
    for c in camera
        .into_iter()
        .chain(capture.into_iter().filter(|c| is_video(c)))
    {
        if c.parsed.vid != crate::VENDOR_ID
            || out.iter().any(|o| o.parsed.instance == c.parsed.instance)
        {
            continue;
        }
        out.push(c);
    }
    out
}

/// The Windows error codes that mean the camera is busy or kept from us.
pub fn is_busy(e: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_BUSY,
    // ERROR_DEVICE_IN_USE.
    matches!(e.raw_os_error(), Some(5 | 32 | 170 | 2404)) || e.kind() == io::ErrorKind::ResourceBusy
}

/// The Windows error codes that mean the camera has no such control.
pub fn is_missing(e: &io::Error) -> bool {
    // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, ERROR_NOT_FOUND,
    // ERROR_SET_NOT_FOUND.
    matches!(e.raw_os_error(), Some(1 | 50 | 1168 | 1170))
}

/// A basic-support answer: the description, one stepped range and, with
/// `default`, a list holding the default. What usbvideo.sys answers.
pub fn support_answer(min: i32, max: i32, step: u32, default: Option<i32>) -> Vec<u8> {
    let lists = 1 + default.is_some() as u32;
    let size = DESCRIPTION_LEN
        + MEMBERS_HEADER_LEN
        + STEPPING_LEN
        + default.map_or(0, |_| MEMBERS_HEADER_LEN + 4);
    let mut b = Vec::with_capacity(size);
    let mut put = |v: u32| b.extend_from_slice(&v.to_le_bytes());
    put(kind::GET | kind::SET);
    put(size as u32);
    // The value type's id: not read.
    for _ in 0..6 {
        put(0);
    }
    put(lists);
    put(0);
    for v in [MEMBER_STEPPEDRANGES, STEPPING_LEN as u32, 1, 0] {
        put(v);
    }
    put(step);
    put(0);
    put(min as u32);
    put(max as u32);
    if let Some(d) = default {
        for v in [MEMBER_VALUES, 4, 1, MEMBER_FLAG_DEFAULT] {
            put(v);
        }
        put(d as u32);
    }
    b
}

/// A scripted fake camera for tests (feature `fake`; always on in
/// rzproto's own tests). Clones share one camera.
#[cfg(any(test, feature = "fake"))]
pub mod fake {
    use std::collections::BTreeMap;
    use std::io;
    use std::sync::{Arc, Mutex, MutexGuard};

    use super::*;

    /// One control of the fake camera.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct FakeControl {
        pub value: i32,
        pub auto: bool,
        pub can_auto: bool,
        pub min: i32,
        pub max: i32,
        pub step: u32,
        pub default: Option<i32>,
    }

    impl FakeControl {
        /// A manual-only control at `value` in `min..=max`, step 1, with
        /// `value` as its default.
        pub fn new(value: i32, min: i32, max: i32) -> FakeControl {
            FakeControl {
                value,
                auto: false,
                can_auto: false,
                min,
                max,
                step: 1,
                default: Some(value),
            }
        }

        /// The same with an automatic mode, on or off.
        pub fn auto(self, on: bool) -> FakeControl {
            FakeControl {
                auto: on,
                can_auto: true,
                ..self
            }
        }

        pub fn step(self, step: u32) -> FakeControl {
            FakeControl { step, ..self }
        }
    }

    #[derive(Debug, Default)]
    struct State {
        controls: BTreeMap<(PropSet, u32), FakeControl>,
        /// Every request refused as by a camera another app holds.
        busy: bool,
        /// SETs are accepted but change nothing.
        ignore_sets: bool,
        log: Vec<String>,
    }

    /// A fake camera: it answers the controls it was given, and "not
    /// found" for the others. Every request is logged.
    #[derive(Clone, Debug, Default)]
    pub struct FakeCamera {
        state: Arc<Mutex<State>>,
    }

    fn set_name(set: PropSet) -> &'static str {
        match set {
            PropSet::VideoProcAmp => "procamp",
            PropSet::CameraControl => "camctl",
        }
    }

    impl FakeCamera {
        fn s(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(|e| e.into_inner())
        }

        pub fn control(&self, set: PropSet, id: u32, c: FakeControl) {
            self.s().controls.insert((set, id), c);
        }

        /// The control as the camera holds it now.
        pub fn get(&self, set: PropSet, id: u32) -> Option<FakeControl> {
            self.s().controls.get(&(set, id)).copied()
        }

        pub fn busy(&self, on: bool) {
            self.s().busy = on;
        }

        pub fn ignore_sets(&self, on: bool) {
            self.s().ignore_sets = on;
        }

        /// The requests so far: `get procamp 0`, `set camctl 6 30 manual`,
        /// `support procamp 13`, `defaults procamp 13`.
        pub fn log(&self) -> Vec<String> {
            self.s().log.clone()
        }

        pub fn clear_log(&self) {
            self.s().log.clear();
        }
    }

    impl PropertyIo for FakeCamera {
        fn property(&mut self, request: &[u8], data: &mut [u8]) -> io::Result<usize> {
            let mut s = self.s();
            let field = |at: usize| u32::from_le_bytes(request[at..at + 4].try_into().unwrap());
            let set = [PropSet::VideoProcAmp, PropSet::CameraControl]
                .into_iter()
                .find(|p| request[..16] == guid_bytes(p.guid()))
                .ok_or_else(|| io::Error::from_raw_os_error(1170))?;
            let (id, kind, value, flags) = (field(16), field(20), field(24) as i32, field(28));
            let what = match kind {
                kind::GET => "get",
                kind::SET => "set",
                kind::BASICSUPPORT => "support",
                kind::DEFAULTVALUES => "defaults",
                _ => "?",
            };
            let mut line = format!("{what} {} {id}", set_name(set));
            if kind == kind::SET {
                let mode = if flags == FLAG_AUTO { "auto" } else { "manual" };
                line.push_str(&format!(" {value} {mode}"));
            }
            s.log.push(line);
            if s.busy {
                return Err(io::Error::from_raw_os_error(170));
            }
            let ignore = s.ignore_sets;
            let Some(c) = s.controls.get_mut(&(set, id)) else {
                return Err(io::Error::from_raw_os_error(1168));
            };
            let answer = match kind {
                kind::GET => {
                    let mut b = request[..PROPERTY_LEN].to_vec();
                    b[24..28].copy_from_slice(&c.value.to_le_bytes());
                    let flags = if c.auto { FLAG_AUTO } else { FLAG_MANUAL };
                    b[28..32].copy_from_slice(&flags.to_le_bytes());
                    let caps = FLAG_MANUAL | if c.can_auto { FLAG_AUTO } else { 0 };
                    b[32..36].copy_from_slice(&caps.to_le_bytes());
                    b
                }
                kind::SET => {
                    if !ignore {
                        c.auto = flags & FLAG_AUTO != 0;
                        if !c.auto {
                            c.value = value;
                        }
                    }
                    return Ok(data.len());
                }
                kind::BASICSUPPORT => support_answer(c.min, c.max, c.step, c.default),
                _ => match c.default {
                    Some(d) => support_answer(d, d, 1, Some(d)),
                    None => return Err(io::Error::from_raw_os_error(1168)),
                },
            };
            let n = data.len().min(answer.len());
            data[..n].copy_from_slice(&answer[..n]);
            Ok(n)
        }
    }
}

pub use super::platform::ks::{interfaces, open, KsIo};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_lie_in_memory_order() {
        assert_eq!(
            guid_bytes(PropSet::VideoProcAmp.guid()),
            [
                0x60, 0x33, 0xe1, 0xc6, 0xac, 0x30, 0xd0, 0x11, 0xa1, 0x8c, 0x00, 0xa0, 0xc9, 0x11,
                0x89, 0x56
            ]
        );
    }

    #[test]
    fn encodes_requests() {
        // Focus, manual, 30: a SET on the camera terminal.
        let b = Request {
            set: PropSet::CameraControl,
            id: camctl::FOCUS,
            kind: kind::SET,
            value: 30,
            flags: FLAG_MANUAL,
        }
        .encode();
        assert_eq!(b.len(), 40);
        assert_eq!(&b[0..4], &[0x70, 0x33, 0xe1, 0xc6]);
        assert_eq!(&b[16..24], &[6, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(&b[24..32], &[30, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(&b[32..], &[0; 8]);
        // Exposure -5 (1/32 s): the value is signed.
        let b = Request {
            value: -5,
            ..Request::new(PropSet::CameraControl, camctl::EXPOSURE, kind::BASICSUPPORT)
        }
        .encode();
        assert_eq!(
            &b[16..28],
            &[4, 0, 0, 0, 0, 2, 0, 0, 0xfb, 0xff, 0xff, 0xff]
        );
        let b = Request::new(
            PropSet::VideoProcAmp,
            procamp::POWERLINE_FREQUENCY,
            kind::DEFAULTVALUES,
        )
        .encode();
        assert_eq!(&b[16..24], &[13, 0, 0, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn decodes_values() {
        let mut b = [0u8; 40];
        b[24..28].copy_from_slice(&4600i32.to_le_bytes());
        b[28] = 1;
        b[32] = 3;
        let v = Value::decode(&b).unwrap();
        assert_eq!(
            v,
            Value {
                value: 4600,
                flags: 1,
                caps: 3
            }
        );
        assert!(v.auto() && v.can_auto());
        assert_eq!(Value::decode(&b[..35]), None);
    }

    fn support(min: i32, max: i32, step: u32, default: Option<i32>) -> Vec<u8> {
        let b = support_answer(min, max, step, default);
        assert_eq!(b.len(), if default.is_some() { 92 } else { 72 });
        b
    }

    #[test]
    fn decodes_basic_support() {
        let b = support(-11, -2, 1, Some(-6));
        assert_eq!(description(&b), Some((3, 92)));
        assert_eq!(
            members(&b),
            Members {
                range: Some((-11, -2, 1)),
                default: Some(-6)
            }
        );
        // A plain range, and a step of 0 read as 1.
        let mut b = support(0, 255, 0, None);
        assert_eq!(members(&b).range, Some((0, 255, 1)));
        b[40..44].copy_from_slice(&MEMBER_RANGES.to_le_bytes());
        b[56..64].copy_from_slice(&[0, 0, 0, 0, 0xff, 0, 0, 0]);
        assert_eq!(members(&b).range, Some((0, 255, 1)));
        // Cut short: what is there is read, the rest ignored.
        let b = support(0, 100, 5, Some(50));
        assert_eq!(members(&b[..80]).default, None);
        assert_eq!(members(&b[..80]).range, Some((0, 100, 5)));
        assert_eq!(description(&b[..39]), None);
        // Only the description: no lists.
        assert_eq!(members(&b[..40]), Members::default());
        // A minimum above the maximum is no range; extreme ones are kept.
        assert_eq!(members(&support(5, 4, 1, None)).range, None);
        assert_eq!(
            members(&support(i32::MIN, 0, u32::MAX, None)).range,
            Some((i32::MIN, 0, u32::MAX))
        );
    }

    #[test]
    fn ranges_allow_steps() {
        let r = Range {
            min: 2800,
            max: 6500,
            step: 10,
            default: None,
            settable: true,
        };
        assert!(r.allows(2800) && r.allows(4610) && r.allows(6500));
        assert!(!r.allows(4615) && !r.allows(2790) && !r.allows(6510));
        let r = Range {
            min: i32::MIN,
            max: i32::MAX,
            step: 1,
            ..r
        };
        assert!(r.allows(i32::MIN) && r.allows(i32::MAX));
    }

    /// Answers like a camera: a description of `support` bytes, read in
    /// two steps.
    struct Answer {
        support: Vec<u8>,
        defaults: Option<Vec<u8>>,
        requests: Vec<(u32, usize)>,
    }

    impl PropertyIo for Answer {
        fn property(&mut self, request: &[u8], data: &mut [u8]) -> io::Result<usize> {
            let kind = u32::from_le_bytes(request[20..24].try_into().unwrap());
            self.requests.push((kind, data.len()));
            let src = match kind {
                kind::BASICSUPPORT => &self.support,
                kind::DEFAULTVALUES => match &self.defaults {
                    Some(d) => d,
                    None => return Err(io::Error::from_raw_os_error(1168)),
                },
                _ => unreachable!(),
            };
            let n = data.len().min(src.len());
            data[..n].copy_from_slice(&src[..n]);
            Ok(n)
        }
    }

    #[test]
    fn reads_a_range_in_two_steps() {
        let mut a = Answer {
            support: support(0, 255, 1, Some(128)),
            defaults: None,
            requests: vec![],
        };
        let r = range(&mut a, PropSet::VideoProcAmp, procamp::BRIGHTNESS).unwrap();
        assert_eq!(
            r,
            Range {
                min: 0,
                max: 255,
                step: 1,
                default: Some(128),
                settable: true
            }
        );
        assert_eq!(
            a.requests,
            [(kind::BASICSUPPORT, 40), (kind::BASICSUPPORT, 92)]
        );

        // No default in basic support: the default values are asked for.
        let mut a = Answer {
            support: support(0, 3, 1, None),
            defaults: Some(support(0, 0, 0, Some(2))),
            requests: vec![],
        };
        let r = range(&mut a, PropSet::VideoProcAmp, procamp::POWERLINE_FREQUENCY).unwrap();
        assert_eq!(r.default, Some(2));
        assert_eq!(
            a.requests.iter().map(|r| r.0).collect::<Vec<_>>(),
            [
                kind::BASICSUPPORT,
                kind::BASICSUPPORT,
                kind::DEFAULTVALUES,
                kind::DEFAULTVALUES
            ]
        );
        // Without default values the range still reads.
        let mut a = Answer {
            support: support(0, 3, 1, None),
            defaults: None,
            requests: vec![],
        };
        assert_eq!(
            range(&mut a, PropSet::VideoProcAmp, 13).unwrap().default,
            None
        );
    }

    const CAMERA: &str = r"\\?\USB#VID_1532&PID_0E05&MI_00#6&2F7B1D&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\GLOBAL";

    #[test]
    fn parses_camera_paths() {
        let p = parse_path(CAMERA).unwrap();
        assert_eq!((p.vid, p.pid, p.mi), (0x1532, 0x0e05, Some(0)));
        assert_eq!(p.instance, "usb#vid_1532&pid_0e05&mi_00#6&2f7b1d&0&0000");
        assert_eq!(p.class, Some(KSCATEGORY_VIDEO_CAMERA));
        assert!(is_camera_path(CAMERA));
        // A camera without interfaces, in the capture class.
        let p = parse_path(
            r"\\?\usb#vid_1532&pid_0e03#5&1a&0&2#{65e8773d-8f56-11d0-a3b9-00a0c9223196}\global",
        )
        .unwrap();
        assert_eq!(
            (p.pid, p.mi, p.class),
            (0x0e03, None, Some(KSCATEGORY_CAPTURE))
        );
        // A HID collection is not a camera interface.
        let hid =
            r"\\?\hid#vid_1532&pid_0e05&mi_03#7&1&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert!(!is_camera_path(hid));
        assert_eq!(parse_path(r"\\?\swd#mmdevapi#{0.0.1.00000000}"), None);
        assert_eq!(parse_path(""), None);
    }

    fn raw(path: &str) -> RawCamera {
        RawCamera {
            path: path.into(),
            parsed: parse_path(path).unwrap(),
            container: None,
        }
    }

    #[test]
    fn picks_one_interface_per_camera() {
        let cam = |pid: &str, inst: &str, class: &str| {
            raw(&format!(
                r"\\?\usb#vid_{pid}&mi_00#{inst}#{{{class}}}\global"
            ))
        };
        const VIDEO_CAMERA: &str = "e5323777-f976-4f5b-9b55-b94699c46e44";
        const CAPTURE: &str = "65e8773d-8f56-11d0-a3b9-00a0c9223196";
        const VIDEO: &str = "6994ad05-93ef-11d0-a3cc-00a0c9223196";
        let picked = pick(
            vec![
                cam("1532&pid_0e05", "a", VIDEO_CAMERA),
                cam("046d&pid_085e", "b", VIDEO_CAMERA),
            ],
            vec![
                // The Kiyo Pro again, its microphone, an older camera.
                cam("1532&pid_0e05", "a", CAPTURE),
                cam("1532&pid_0e05", "m", CAPTURE),
                cam("1532&pid_0e03", "c", CAPTURE),
            ],
            &[
                cam("1532&pid_0e05", "a", VIDEO),
                cam("1532&pid_0e03", "c", VIDEO),
            ],
        );
        let got: Vec<(u16, &str)> = picked
            .iter()
            .map(|c| (c.parsed.pid, c.parsed.instance.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (0x0e05, "usb#vid_1532&pid_0e05&mi_00#a"),
                (0x0e03, "usb#vid_1532&pid_0e03&mi_00#c")
            ]
        );
        assert_eq!(picked[0].parsed.class, Some(KSCATEGORY_VIDEO_CAMERA));
    }

    #[test]
    fn error_codes() {
        assert!(is_busy(&io::Error::from_raw_os_error(170)));
        assert!(is_busy(&io::Error::from_raw_os_error(5)));
        assert!(!is_busy(&io::Error::from_raw_os_error(1168)));
        assert!(is_missing(&io::Error::from_raw_os_error(1168)));
        assert!(is_missing(&io::Error::from_raw_os_error(1170)));
        assert!(!is_missing(&io::Error::from_raw_os_error(87)));
    }
}
