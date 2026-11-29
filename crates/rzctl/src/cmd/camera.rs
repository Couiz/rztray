//! Webcams: `camera`.
//!
//! The standard UVC controls (brightness, contrast, white balance,
//! exposure, focus, zoom, pan, tilt...) through the camera's video
//! interface (rzproto's `cap::camera`). A camera has no 90-byte report
//! channel, so this verb opens a camera session instead of a [`Session`]
//! ([`run`], called by `cmd::run`).
//!
//! Every camera is untested: a control is read (and printed) before it is
//! written, and read back after. Most cameras forget these settings when
//! they are unplugged, and an app that opens the camera may set its own.

use rzproto::cap::camera::{self, CameraSession, Control, Setting};
use rzproto::catalog::TransportSpec;
use rzproto::{CapKind, Found, Session};

use super::{wrong, Verb};
use crate::{failed, outln, usage, CliError, CliResult, Host, Io};

pub const VERBS: &[Verb] = &[Verb {
    name: "camera",
    cap: Some(CapKind::Camera),
    args: "[CONTROL [VALUE | auto | manual | default]]",
    help: |c| {
        let names: Vec<&str> = c
            .map(camera::listed)
            .unwrap_or_default()
            .into_iter()
            .map(Control::name)
            .collect();
        let named = if names.is_empty() {
            String::new()
        } else {
            format!("{}, and ", names.join(" "))
        };
        format!(
            "webcam controls: {named}the other standard ones the camera has (gamma, \
             backlight, power-line...); auto for white balance, exposure and focus. Cameras \
             usually forget them when unplugged"
        )
    },
    run: not_a_session,
}];

/// `cmd::run` sends `camera` to [`run`]; a 90-byte report session never
/// gets it.
fn not_a_session(_: &mut Session, _: &[&str], _: &mut Io) -> CliResult {
    failed("camera controls go through the camera's video interface, not a HID channel")
}

/// Whether a link is a camera rzctl can open.
pub fn is_camera(f: &Found) -> bool {
    f.info.is_some_and(|i| i.transport == TransportSpec::Uvc)
}

/// Opens the first of `links` that is a camera and opens.
pub fn open(host: &mut dyn Host, links: &[&Found]) -> CliResult<CameraSession> {
    let mut last = None;
    for f in links.iter().filter(|f| is_camera(f)) {
        match host.open_camera(f) {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    Err(last.map_or_else(|| CliError::Failed("no camera to open".into()), Into::into))
}

/// `camera [CONTROL [VALUE]]` on the device's links.
pub fn run(host: &mut dyn Host, io: &mut Io, links: &[&Found], args: &[&str]) -> CliResult {
    let control = |w: &str| {
        Control::parse(w).ok_or_else(|| {
            let names: Vec<&str> = Control::ALL.iter().map(|c| c.name()).collect();
            CliError::Usage(format!(
                "unknown camera control: {w} (one of {})",
                names.join(" ")
            ))
        })
    };
    // Arguments first: a mistyped control opens nothing.
    match args {
        [] => {
            let mut cam = open(host, links)?;
            show_all(&mut cam, io);
            Ok(())
        }
        [name] => {
            let c = control(name)?;
            let mut cam = open(host, links)?;
            outln!(io, "{}", one(&mut cam, c)?);
            Ok(())
        }
        [name, value] => {
            let c = control(name)?;
            let want = parse(c, value)?;
            let mut cam = open(host, links)?;
            set(&mut cam, io, c, want)
        }
        _ => wrong("camera", args),
    }
}

/// What a value word asks for, before the camera is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    Auto,
    /// Automatic mode off, at the current value.
    Manual,
    Default,
    Value(i32),
}

fn parse(c: Control, w: &str) -> CliResult<Want> {
    let lower = w.to_ascii_lowercase();
    if c == Control::PowerLineFrequency {
        return match lower.trim_end_matches("hz") {
            "off" | "0" => Ok(Want::Value(0)),
            "50" => Ok(Want::Value(1)),
            "60" => Ok(Want::Value(2)),
            "auto" => Ok(Want::Value(3)),
            "default" => Ok(Want::Default),
            _ => usage(format!(
                "invalid power-line frequency: {w} (off, 50, 60, auto or default)"
            )),
        };
    }
    match lower.as_str() {
        "auto" => Ok(Want::Auto),
        "manual" => Ok(Want::Manual),
        "default" => Ok(Want::Default),
        v => v
            .trim_end_matches(['k', '°'])
            .parse()
            .map(Want::Value)
            .or_else(|_| usage(format!("invalid {}: {w}", c.name()))),
    }
}

/// One control: `white-balance  auto (4600 K)  (2800..6500 K step 10, default 4600 K)`.
fn one(cam: &mut CameraSession, c: Control) -> rzproto::Result<String> {
    let state = cam.get(c)?;
    let mut line = format!("{:<15}{}", c.name(), state.describe(c));
    if let Ok(r) = cam.range(c) {
        line.push_str(&format!("  ({})", camera::describe_range(c, &r)));
    }
    Ok(line)
}

/// Every control the camera shows, one line each; an error in place of a
/// control the camera refuses.
pub fn show_all(cam: &mut CameraSession, io: &mut Io) {
    for c in cam.controls() {
        match one(cam, c) {
            Ok(line) => outln!(io, "{line}"),
            Err(e) => outln!(io, "{:<15}? ({e})", c.name()),
        }
    }
}

fn set(cam: &mut CameraSession, io: &mut Io, c: Control, want: Want) -> CliResult {
    // The write-after-read rule needs the read; "manual" needs the value.
    let old = cam.get(c)?;
    if !cam.is_verified() {
        outln!(io, "was: {}", old.describe(c));
    }
    let to = match want {
        Want::Auto => Setting::Auto,
        Want::Manual => Setting::Manual(old.value),
        Want::Value(v) => Setting::Manual(v),
        Want::Default => match cam.range(c)?.default {
            Some(d) => Setting::Manual(d),
            None => return failed(format!("the camera gives no default for {}", c.name())),
        },
    };
    cam.set(c, to)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, FakeHost};
    use rzproto::cap::camera::CameraSession;
    use rzproto::catalog::Guid;
    use rzproto::io::fake::FakeDevice;
    use rzproto::io::ks::fake::{FakeCamera, FakeControl};
    use rzproto::io::ks::{camctl, procamp, PropSet};
    use rzproto::{Collection, DeviceInfo, Link};

    const KIYO_PRO: u16 = 0x0e05;

    fn camera_found(pid: u16, container: u128) -> Found {
        Found {
            info: rzproto::catalog::by_pid(pid),
            pid,
            link: Link::Wired,
            container: Some(Guid(container)),
            collections: vec![Collection {
                path: format!(
                    r"\\?\usb#vid_1532&pid_{pid:04x}&mi_00#{container}#{{e5323777-f976-4f5b-9b55-b94699c46e44}}\global"
                ),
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

    /// Fakes: HID devices, and cameras.
    struct Desk {
        hid: FakeHost,
        cams: Vec<(Found, FakeCamera)>,
    }

    impl Host for Desk {
        fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
            let mut all = self.hid.enumerate()?;
            all.extend(self.cams.iter().map(|(f, _)| f.clone()));
            Ok(all)
        }

        fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
            self.hid.open(found, info)
        }

        fn open_camera(&mut self, found: &Found) -> rzproto::Result<CameraSession> {
            let cam = self
                .cams
                .iter()
                .find(|(f, _)| f.pid == found.pid && f.container == found.container)
                .map(|(_, c)| c.clone())
                .ok_or(rzproto::Error::NotFound)?;
            CameraSession::open_with(found, Box::new(cam))
        }
    }

    /// The Kiyo Pro: brightness 128, white balance auto at 4600 K in steps
    /// of 10, focus manual at 30 in steps of 5, power line 60 Hz; no zoom.
    fn kiyo() -> FakeCamera {
        let f = FakeCamera::default();
        f.control(
            PropSet::VideoProcAmp,
            procamp::BRIGHTNESS,
            FakeControl::new(128, 0, 255),
        );
        f.control(
            PropSet::VideoProcAmp,
            procamp::CONTRAST,
            FakeControl::new(5, 0, 10),
        );
        f.control(
            PropSet::VideoProcAmp,
            procamp::SATURATION,
            FakeControl::new(64, 0, 128),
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

    /// The mouse on a cable and a Kiyo Pro in container `container` (each
    /// test its own, so their write-after-read ledgers stay apart).
    fn desk(container: u128) -> (Desk, FakeDevice, FakeCamera) {
        let mouse = testing::mouse_fake(Link::Wired);
        let cam = kiyo();
        let d = Desk {
            hid: FakeHost::new(vec![(testing::found(0x00e5, 1), mouse.clone())]),
            cams: vec![(camera_found(KIYO_PRO, container), cam.clone())],
        };
        (d, mouse, cam)
    }

    fn run(host: &mut Desk, line: &str) -> (CliResult, String) {
        let argv: Vec<&str> = line.split_whitespace().collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let r = crate::run(
            host,
            &mut Io {
                out: &mut out,
                err: &mut err,
            },
            &argv,
        );
        (r, String::from_utf8(out).unwrap())
    }

    fn ok(host: &mut Desk, line: &str) -> String {
        match run(host, line) {
            (Ok(()), out) => out,
            (Err(e), _) => panic!("{line}: {e:?}"),
        }
    }

    #[test]
    fn shows_every_control() {
        let (mut d, mouse, cam) = desk(0xc01);
        let out = ok(&mut d, "camera");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines,
            [
                "brightness     128  (0..255, default 128)",
                "contrast       5  (0..10, default 5)",
                "saturation     64  (0..128, default 64)",
                "white-balance  auto (4600 K)  (2800..6500 K step 10, default 4600 K)",
                "power-line     60 Hz  (off, 50 Hz, 60 Hz, default 60 Hz)",
                "focus          manual, 30  (0..255 step 5, default 30)",
                "zoom           ? (not supported: the Razer Kiyo Pro has no zoom control)",
            ]
        );
        // Reads only, and nothing to the mouse.
        assert!(cam.log().iter().all(|l| !l.starts_with("set")));
        assert!(mouse.sent().is_empty());
        // By selector too.
        assert_eq!(ok(&mut d, "2 camera"), out);
        assert_eq!(ok(&mut d, "-d kiyo camera"), out);
        assert_eq!(
            ok(&mut d, "camera wb"),
            "white-balance  auto (4600 K)  (2800..6500 K step 10, default 4600 K)\n"
        );
    }

    #[test]
    fn sets_controls_after_reading_them() {
        let (mut d, _, cam) = desk(0xc02);
        assert_eq!(ok(&mut d, "camera brightness 100"), "was: 128\n");
        assert_eq!(
            cam.log(),
            [
                "get procamp 0",
                "support procamp 0",
                "support procamp 0",
                "set procamp 0 100 manual",
                "get procamp 0"
            ]
        );
        assert_eq!(
            cam.get(PropSet::VideoProcAmp, procamp::BRIGHTNESS)
                .unwrap()
                .value,
            100
        );

        assert_eq!(ok(&mut d, "camera focus auto"), "was: manual, 30\n");
        assert!(cam.get(PropSet::CameraControl, camctl::FOCUS).unwrap().auto);
        assert_eq!(ok(&mut d, "camera focus 40"), "was: auto (30)\n");
        let focus = cam.get(PropSet::CameraControl, camctl::FOCUS).unwrap();
        assert_eq!((focus.value, focus.auto), (40, false));

        ok(&mut d, "camera white-balance manual");
        let wb = cam
            .get(PropSet::VideoProcAmp, procamp::WHITEBALANCE)
            .unwrap();
        assert_eq!((wb.value, wb.auto), (4600, false));
        ok(&mut d, "camera wb 5000k");
        ok(&mut d, "camera power-line 50");
        let pl = cam
            .get(PropSet::VideoProcAmp, procamp::POWERLINE_FREQUENCY)
            .unwrap();
        assert_eq!(pl.value, 1);
        ok(&mut d, "camera brightness default");
        assert_eq!(
            cam.get(PropSet::VideoProcAmp, procamp::BRIGHTNESS)
                .unwrap()
                .value,
            128
        );
    }

    #[test]
    fn refuses_bad_values() {
        let (mut d, _, cam) = desk(0xc03);
        for line in [
            "camera hdr 1",
            "camera brightness bright",
            "camera power-line 55",
            "camera focus 1 2",
        ] {
            let (r, _) = run(&mut d, line);
            assert!(matches!(r, Err(CliError::Usage(_))), "{line}: {r:?}");
        }
        // The camera's range and steps; auto where there is none.
        for line in [
            "camera brightness 300",
            "camera focus 42",
            "camera brightness auto",
            "camera power-line auto",
        ] {
            let (r, _) = run(&mut d, line);
            assert!(
                matches!(r, Err(CliError::Device(rzproto::Error::InvalidArgument(_)))),
                "{line}: {r:?}"
            );
        }
        let (r, _) = run(&mut d, "camera zoom 2");
        assert!(
            matches!(r, Err(CliError::Device(rzproto::Error::Unsupported(_)))),
            "{r:?}"
        );
        assert!(cam.log().iter().all(|l| !l.starts_with("set")));
    }

    #[test]
    fn a_busy_camera_is_reported() {
        let (mut d, _, cam) = desk(0xc04);
        cam.busy(true);
        let (r, _) = run(&mut d, "camera brightness 10");
        let Err(CliError::Device(e)) = r else {
            panic!("{r:?}")
        };
        assert!(e.to_string().contains("another app"), "{e}");
    }

    #[test]
    fn other_verbs_still_reach_the_mouse() {
        let (mut d, mouse, cam) = desk(0xc05);
        assert_eq!(ok(&mut d, "poll"), "4000 Hz\n");
        assert!(!mouse.sent().is_empty());
        assert!(cam.log().is_empty());
        // The camera has no 90-byte report verbs.
        let (r, _) = run(&mut d, "kiyo dpi");
        assert!(matches!(r, Err(CliError::Failed(_))), "{r:?}");
        // And the mouse no camera.
        let (r, _) = run(&mut d, "mouse camera");
        assert!(matches!(r, Err(CliError::Failed(_))), "{r:?}");
    }

    #[test]
    fn list_and_help_show_the_camera() {
        let (mut d, _, cam) = desk(0xc06);
        let out = ok(&mut d, "list");
        let line = out.lines().find(|l| l.contains("Kiyo")).unwrap();
        assert!(line.contains("0E05"), "{line}");
        assert!(line.contains("UVC MI_00"), "{line}");
        let help = ok(&mut d, "kiyo help");
        assert!(
            help.contains("camera [CONTROL [VALUE | auto | manual | default]]"),
            "{help}"
        );
        assert!(
            help.contains("brightness contrast saturation white-balance focus zoom"),
            "{help}"
        );
        assert!(!help.contains("raw "), "{help}");
        assert!(!help.contains("status"), "{help}");
        assert!(cam.log().is_empty());
    }

    #[test]
    fn status_without_a_mouse_shows_the_camera() {
        let cam = kiyo();
        let mut d = Desk {
            hid: FakeHost::new(vec![(
                testing::found(0x025c, 1),
                testing::kbd_fake(Link::Dongle),
            )]),
            cams: vec![(camera_found(KIYO_PRO, 0xc07), cam.clone())],
        };
        let out = ok(&mut d, "");
        assert!(out.contains("== #2 Razer Kiyo Pro =="), "{out}");
        assert!(out.contains("brightness     128"), "{out}");
    }
}
