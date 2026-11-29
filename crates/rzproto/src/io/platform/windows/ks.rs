//! The Win32 half of [`crate::io::ks`]: listing video interfaces through
//! SetupDi and sending them `IOCTL_KS_PROPERTY`.

use std::io;
use std::mem::{offset_of, size_of};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Media::KernelStreaming as ks;
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;

use crate::catalog::Guid;
use crate::io::ks::*;

/// How long one property request may take.
const TIMEOUT_MS: u32 = 2000;

const fn same(a: GUID, b: Guid) -> bool {
    let v = b.0;
    a.data1 == (v >> 96) as u32
        && a.data2 == (v >> 80) as u16
        && a.data3 == (v >> 64) as u16
        && u64::from_be_bytes(a.data4) == v as u64
}

// The hand-written layouts and ids are windows-sys's.
const _: () = {
    assert!(size_of::<ks::KSPROPERTY_VIDEOPROCAMP_S>() == PROPERTY_LEN);
    assert!(size_of::<ks::KSPROPERTY_CAMERACONTROL_S>() == PROPERTY_LEN);
    assert!(offset_of!(ks::KSIDENTIFIER_0_0, Id) == 16);
    assert!(offset_of!(ks::KSIDENTIFIER_0_0, Flags) == 20);
    assert!(offset_of!(ks::KSPROPERTY_VIDEOPROCAMP_S, Value) == 24);
    assert!(offset_of!(ks::KSPROPERTY_VIDEOPROCAMP_S, Flags) == 28);
    assert!(offset_of!(ks::KSPROPERTY_VIDEOPROCAMP_S, Capabilities) == 32);
    assert!(offset_of!(ks::KSPROPERTY_CAMERACONTROL_S, Value) == 24);
    assert!(offset_of!(ks::KSPROPERTY_CAMERACONTROL_S, Flags) == 28);
    assert!(offset_of!(ks::KSPROPERTY_CAMERACONTROL_S, Capabilities) == 32);
    assert!(size_of::<ks::KSPROPERTY_DESCRIPTION>() == DESCRIPTION_LEN);
    assert!(offset_of!(ks::KSPROPERTY_DESCRIPTION, DescriptionSize) == 4);
    assert!(offset_of!(ks::KSPROPERTY_DESCRIPTION, MembersListCount) == 32);
    assert!(size_of::<ks::KSPROPERTY_MEMBERSHEADER>() == MEMBERS_HEADER_LEN);
    assert!(offset_of!(ks::KSPROPERTY_MEMBERSHEADER, Flags) == 12);
    assert!(size_of::<ks::KSPROPERTY_STEPPING_LONG>() == STEPPING_LEN);
    assert!(offset_of!(ks::KSPROPERTY_STEPPING_LONG, Bounds) == 8);
    assert!(ks::IOCTL_KS_PROPERTY == IOCTL_KS_PROPERTY);
    assert!(ks::KSPROPERTY_TYPE_GET == kind::GET);
    assert!(ks::KSPROPERTY_TYPE_SET == kind::SET);
    assert!(ks::KSPROPERTY_TYPE_BASICSUPPORT == kind::BASICSUPPORT);
    assert!(ks::KSPROPERTY_TYPE_DEFAULTVALUES == kind::DEFAULTVALUES);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_FLAGS_AUTO as u32 == FLAG_AUTO);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_FLAGS_MANUAL as u32 == FLAG_MANUAL);
    assert!(ks::KSPROPERTY_CAMERACONTROL_FLAGS_AUTO as u32 == FLAG_AUTO);
    assert!(ks::KSPROPERTY_CAMERACONTROL_FLAGS_MANUAL as u32 == FLAG_MANUAL);
    assert!(ks::KSPROPERTY_MEMBER_RANGES == MEMBER_RANGES);
    assert!(ks::KSPROPERTY_MEMBER_STEPPEDRANGES == MEMBER_STEPPEDRANGES);
    assert!(ks::KSPROPERTY_MEMBER_VALUES == MEMBER_VALUES);
    assert!(ks::KSPROPERTY_MEMBER_FLAG_DEFAULT == MEMBER_FLAG_DEFAULT);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_BRIGHTNESS as u32 == procamp::BRIGHTNESS);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_CONTRAST as u32 == procamp::CONTRAST);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_HUE as u32 == procamp::HUE);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_SATURATION as u32 == procamp::SATURATION);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_SHARPNESS as u32 == procamp::SHARPNESS);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_GAMMA as u32 == procamp::GAMMA);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_WHITEBALANCE as u32 == procamp::WHITEBALANCE);
    assert!(
        ks::KSPROPERTY_VIDEOPROCAMP_BACKLIGHT_COMPENSATION as u32
            == procamp::BACKLIGHT_COMPENSATION
    );
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_GAIN as u32 == procamp::GAIN);
    assert!(ks::KSPROPERTY_VIDEOPROCAMP_POWERLINE_FREQUENCY as u32 == procamp::POWERLINE_FREQUENCY);
    assert!(ks::KSPROPERTY_CAMERACONTROL_PAN as u32 == camctl::PAN);
    assert!(ks::KSPROPERTY_CAMERACONTROL_TILT as u32 == camctl::TILT);
    assert!(ks::KSPROPERTY_CAMERACONTROL_ZOOM as u32 == camctl::ZOOM);
    assert!(ks::KSPROPERTY_CAMERACONTROL_EXPOSURE as u32 == camctl::EXPOSURE);
    assert!(ks::KSPROPERTY_CAMERACONTROL_FOCUS as u32 == camctl::FOCUS);
    assert!(same(
        ks::PROPSETID_VIDCAP_VIDEOPROCAMP,
        PropSet::VideoProcAmp.guid()
    ));
    assert!(same(
        ks::PROPSETID_VIDCAP_CAMERACONTROL,
        PropSet::CameraControl.guid()
    ));
    assert!(same(ks::KSCATEGORY_VIDEO_CAMERA, KSCATEGORY_VIDEO_CAMERA));
    assert!(same(ks::KSCATEGORY_CAPTURE, KSCATEGORY_CAPTURE));
    assert!(same(ks::KSCATEGORY_VIDEO, KSCATEGORY_VIDEO));
};

/// An open camera filter. Opened for overlapped I/O, so a request that
/// hangs is cancelled after [`TIMEOUT_MS`].
pub struct KsIo {
    file: rzsys::dev::OverlappedFile,
}

/// Opens a camera's device interface for property requests. Opening
/// does not start the camera.
pub fn open(path: &str) -> io::Result<KsIo> {
    let handle =
        rzsys::dev::Handle::open_shared(path, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED)?;
    Ok(KsIo {
        file: rzsys::dev::OverlappedFile::new(handle)?,
    })
}

impl PropertyIo for KsIo {
    fn property(&mut self, request: &[u8], data: &mut [u8]) -> io::Result<usize> {
        self.file.ks_property(request, data, TIMEOUT_MS)
    }
}

/// The present interfaces of one class with Razer's vendor id in their
/// path, with their container ids, and whether every interface the
/// system listed was read.
fn list(class: &GUID) -> (Vec<RawCamera>, bool) {
    let Ok((found, complete)) = rzsys::dev::setup::interfaces(class, true, |path, _| {
        // Razer's only, told by the path before anything more is asked
        // about the interface ([`pick`] takes no other).
        parse_path(path).is_some_and(|p| p.vid == crate::VENDOR_ID)
    }) else {
        return (Vec::new(), false);
    };
    (
        found
            .into_iter()
            .map(|i| RawCamera {
                parsed: parse_path(&i.path).expect("accepted camera path"),
                path: i.path,
                container: i.container.map(Guid),
            })
            .collect(),
        complete,
    )
}
/// Every Razer camera's video interface, one per camera, and whether
/// every listing was read in full. Opens nothing: SetupDi only.
pub fn interfaces() -> (Vec<RawCamera>, bool) {
    let (camera, a) = list(&ks::KSCATEGORY_VIDEO_CAMERA);
    let (capture, b) = list(&ks::KSCATEGORY_CAPTURE);
    let (video, c) = list(&ks::KSCATEGORY_VIDEO);
    (pick(camera, capture, &video), a && b && c)
}
