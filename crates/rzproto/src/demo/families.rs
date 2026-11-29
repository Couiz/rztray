//! What each transport and family of a simulated device is made of: the
//! collections (or interface, service, port) enumeration lists, and the
//! simulation behind each.

use super::p25::SimP25;
use super::{container, hid_raw, not_simulated, Device};
use crate::catalog::{BleFraming, Cap, DeviceInfo, HidChannel, OpFraming, TransportSpec};
use crate::io::ble::fake::FakeGatt;
use crate::io::ble::{GattIo, RawService};
use crate::io::fake::FakeHid;
use crate::io::ks::fake::{FakeCamera, FakeControl};
use crate::io::ks::{camctl, procamp, PropSet, RawCamera};
use crate::io::path::HidPath;
use crate::io::serial::RawPort;
use crate::io::{Collection, FeatureIo, Shape};
use crate::proto::{self, aio64, kitty, mxic, p40out};
use crate::Result;

/// What opening a simulated HID collection gets.
#[derive(Clone)]
pub(crate) enum Hid {
    P25(SimP25),
    Fake(FakeHid),
    /// A family the demo does not simulate: opening fails as if the
    /// device did not answer.
    Dead,
}

impl Hid {
    pub fn open(&self) -> Result<Box<dyn FeatureIo>> {
        match self {
            Hid::P25(p) => Ok(Box::new(p.clone())),
            Hid::Fake(f) => Ok(Box::new(f.clone())),
            Hid::Dead => Err(not_simulated()),
        }
    }
}

/// What opening a simulated GATT service gets.
#[derive(Clone)]
pub(crate) enum Gatt {
    P30(FakeGatt),
    Kitty(kitty::fake::Headset),
}

impl Gatt {
    pub fn open(&self) -> Box<dyn GattIo + Send> {
        match self {
            Gatt::P30(g) => Box::new(g.clone()),
            Gatt::Kitty(h) => Box::new(h.clone()),
        }
    }
}

/// Whether the demo has a simulation for the entry's family.
pub(crate) fn simulated(info: &DeviceInfo) -> bool {
    match info.transport {
        TransportSpec::Hid { channel, .. } => matches!(
            channel,
            HidChannel::P25 { .. }
                | HidChannel::Aio64
                | HidChannel::AudioOp {
                    framing: OpFraming::Mxic | OpFraming::MxicT1 | OpFraming::P40Out,
                    ..
                }
        ),
        TransportSpec::Uvc | TransportSpec::Ble { .. } => true,
        TransportSpec::Serial { .. } | TransportSpec::Unsupported(_) => false,
    }
}

fn collection(feature: u16, output: u16, input: u16, usage: (u16, u16)) -> Collection {
    Collection {
        path: String::new(),
        mi: None,
        col: None,
        usage_page: usage.0,
        usage: usage.1,
        input_len: input,
        output_len: output,
        feature_len: feature,
    }
}

/// The `n`th simulated device, as `info`'s transport needs it.
pub(crate) fn device(info: &'static DeviceInfo, n: u32) -> Device {
    let mut d = Device {
        info,
        hid: Vec::new(),
        camera: None,
        gatt: None,
        serial: None,
    };
    match info.transport {
        TransportSpec::Hid {
            iface,
            channel,
            aux,
        } => {
            let mi = iface.unwrap_or(0);
            let (c, sim) = match channel {
                HidChannel::P25 { frame, .. } => (
                    collection(frame.buf_len() as u16, 0, 0, (0x0001, 0x0002)),
                    Hid::P25(SimP25::new(info, frame)),
                ),
                other => {
                    let fam = proto::family_channel(&other).expect("a HID family");
                    let s = fam.shape;
                    (
                        collection(s.feature, s.output, s.input, s.usage.unwrap_or((0xff00, 1))),
                        family(info, other),
                    )
                }
            };
            d.hid.push((hid_raw(info, n, mi, 1, c), sim));
            if let Some(aux) = aux {
                // Frames sent to it go nowhere; reads echo what was set.
                let s = Shape::of_aux(&aux);
                let c = collection(s.feature, s.output, s.input, (0xff00, 2));
                d.hid.push((
                    hid_raw(info, n, aux.iface.unwrap_or(mi), 2, c),
                    Hid::Fake(FakeHid::new()),
                ));
            }
        }
        TransportSpec::Uvc => {
            let path = format!(
                r"\\?\usb#vid_1532&pid_{:04x}&mi_00#demo&{n}&0&0000#{{e5323777-f976-4f5b-9b55-b94699c46e44}}\global",
                info.pid
            );
            let parsed = crate::io::ks::parse_path(&path).expect("a parsable camera path");
            d.camera = Some((
                RawCamera {
                    path,
                    parsed,
                    container: Some(container(n)),
                },
                camera(),
            ));
        }
        TransportSpec::Ble { service, framing } => {
            let path = format!(
                r"\\?\bthledevice#{service}_dev_vid&021532_pid&{:04x}_rev&0001_d0a1b2c3d4{n:02x}#demo&{n}&0&0020#{service}",
                info.pid
            );
            if let Some(parsed) = crate::io::ble::parse_path(&path) {
                let gatt = match framing {
                    BleFraming::AudioOp => {
                        let h = kitty::fake::Headset::default();
                        for (op, v) in op_values(info) {
                            h.value(op, &v);
                        }
                        Gatt::Kitty(h)
                    }
                    BleFraming::P30 | BleFraming::P30Be => Gatt::P30(FakeGatt::default()),
                };
                d.gatt = Some((
                    RawService {
                        path,
                        parsed,
                        container: Some(container(n)),
                    },
                    gatt,
                ));
            }
        }
        TransportSpec::Serial { .. } => {
            d.serial = Some(RawPort {
                name: format!("COM{}", 200 + n),
                parsed: HidPath {
                    vid: crate::VENDOR_ID,
                    pid: info.pid,
                    mi: None,
                    col: None,
                    bluetooth: false,
                },
                container: Some(container(n)),
            });
        }
        TransportSpec::Unsupported(_) => {}
    }
    d
}

/// What a headset of the audio opcode set answers its reads with, by
/// opcode: 80 % and not charging, its first EQ preset with a small bass
/// boost in the custom bands, sidetone on at level 8 of 15, auto off
/// after 15 minutes.
fn op_values(info: &DeviceInfo) -> Vec<(u8, Vec<u8>)> {
    let preset = info
        .caps
        .iter()
        .find_map(|c| match c {
            Cap::Audio { eq_presets, .. } => eq_presets.first().map(|p| p.id),
            _ => None,
        })
        .unwrap_or(0);
    vec![
        (0x21, vec![80]),
        (0x2a, vec![0]),
        (0x13, vec![preset]),
        (0x15, vec![4, 3, 2, 1, 0, 0, 0, 1, 2, 1]),
        (0x18, vec![1]),
        (0x19, vec![8]),
        (0x2c, vec![15]),
        (0x27, vec![15]),
    ]
}

/// The simulation of a HID family other than the 90-byte report.
fn family(info: &DeviceInfo, channel: HidChannel) -> Hid {
    match channel {
        HidChannel::Aio64 => {
            let aio = aio64::fake::FakeAio::new();
            aio.keep_writes(true);
            Hid::Fake(aio.hid.clone())
        }
        HidChannel::AudioOp { framing, .. } => match framing {
            OpFraming::Mxic | OpFraming::MxicT1 => {
                let v = if framing == OpFraming::Mxic {
                    mxic::Mxic::Pa
                } else {
                    mxic::Mxic::T1
                };
                let h = mxic::fake::Headset::new(v);
                for (op, v) in op_values(info) {
                    h.value(op, &v);
                }
                Hid::Fake(h.hid())
            }
            OpFraming::P40Out => {
                let h = p40out::fake::Headset::new();
                for (op, v) in op_values(info) {
                    h.value(op, &v);
                }
                Hid::Fake(h.hid())
            }
            OpFraming::Plain => Hid::Dead,
        },
        _ => Hid::Dead,
    }
}

/// A webcam with the controls most Kiyos have.
fn camera() -> FakeCamera {
    let f = FakeCamera::default();
    let amp = |id, c| f.control(PropSet::VideoProcAmp, id, c);
    amp(procamp::BRIGHTNESS, FakeControl::new(128, 0, 255));
    amp(procamp::CONTRAST, FakeControl::new(128, 0, 255));
    amp(procamp::SATURATION, FakeControl::new(140, 0, 255));
    amp(procamp::SHARPNESS, FakeControl::new(128, 0, 255));
    amp(procamp::GAIN, FakeControl::new(0, 0, 255));
    amp(
        procamp::WHITEBALANCE,
        FakeControl::new(4600, 2000, 7500).step(10).auto(true),
    );
    amp(procamp::POWERLINE_FREQUENCY, FakeControl::new(2, 0, 2));
    amp(procamp::BACKLIGHT_COMPENSATION, FakeControl::new(0, 0, 1));
    let cam = |id, c| f.control(PropSet::CameraControl, id, c);
    cam(camctl::ZOOM, FakeControl::new(100, 100, 500));
    cam(camctl::PAN, FakeControl::new(0, -36000, 36000).step(3600));
    cam(camctl::TILT, FakeControl::new(0, -36000, 36000).step(3600));
    cam(camctl::EXPOSURE, FakeControl::new(-6, -11, -2).auto(true));
    cam(
        camctl::FOCUS,
        FakeControl::new(30, 0, 255).step(5).auto(true),
    );
    f
}
