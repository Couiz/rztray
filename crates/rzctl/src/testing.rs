//! Test helpers: devices on rzproto's fake transport, and whole command
//! lines run against them.
//!
//! The tests here check that every invocation of the two-device rzctl
//! sends the verified mouse and keyboard exactly the requests the legacy
//! `Device` and `Keyboard` types send, and prints what it printed.

use rzproto::catalog::{by_pid, Guid};
use rzproto::io::ble::fake::FakeGatt;
use rzproto::io::ble::GattReports;
use rzproto::io::fake::{FakeDevice, FakeHid};
use rzproto::proto::kitty::fake::Headset;
use rzproto::{BleSession, Collection, DeviceInfo, FeatureIo, Found, Link, Session};

use crate::{CliResult, Host, Io};

/// A connected device: one 91-byte collection on its entry's interface
/// (an unknown PID's on MI_02), in container `container`.
pub fn found(pid: u16, container: u128) -> Found {
    let info = by_pid(pid);
    let link = info.map_or(Link::Wired, |i| i.link);
    let mi = info.and_then(|i| i.iface()).unwrap_or(2);
    Found {
        info,
        pid,
        link,
        container: Some(Guid(container)),
        collections: vec![Collection {
            path: format!(r"\\?\hid#vid_1532&pid_{pid:04x}&mi_{mi:02}#{container}#{{x}}"),
            mi: Some(mi),
            col: None,
            usage_page: 1,
            usage: 2,
            input_len: 0,
            output_len: 0,
            feature_len: if link == Link::Bluetooth { 0 } else { 91 },
        }],
        shared: None,
    }
}

/// A device connected over Bluetooth LE: its HID collection (as
/// [`found`]) and its GATT service (8-byte-header framing), in container `container`.
pub fn found_ble(pid: u16, container: u128) -> Found {
    let mut f = found(pid, container);
    f.collections.push(Collection {
        path: format!(
            r"\\?\bthledevice#{{52401523-f97c-7f90-0e7f-6c6f4e36db1c}}_dev_vid&021532_pid&{pid:04x}_rev&0001_aabbccddeeff#{container}#{{52401523-f97c-7f90-0e7f-6c6f4e36db1c}}"
        ),
        mi: None,
        col: None,
        usage_page: 0,
        usage: 0,
        input_len: 0,
        output_len: 0,
        feature_len: 0,
    });
    f
}

/// A Kitty Bluetooth headset: only its GATT service, Razer's 128-bit one
/// for these headsets, in container `container`.
pub fn found_kitty(pid: u16, container: u128) -> Found {
    let svc = "{416d656c-2d52-617a-6572-424c4501f40a}";
    Found {
        info: by_pid(pid),
        pid,
        link: Link::Bluetooth,
        container: Some(Guid(container)),
        collections: vec![Collection {
            path: format!(
                r"\\?\bthledevice#{svc}_dev_vid&021532_pid&{pid:04x}_rev&0001_aabbccddeeff#{container}#{svc}"
            ),
            mi: None,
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

/// Devices on fakes. Every link of a test product shares one fake unless
/// the test gives it its own. The devices of the families other than
/// the 90-byte report are on raw report fakes ([`FakeHost::with_hid`]). Devices
/// on Bluetooth answer through the GATT fake of their PID, the Kitty
/// headsets through their headset fake.
pub struct FakeHost {
    pub devices: Vec<(Found, FakeDevice)>,
    /// Enumerated links whose open returns NotFound, keyed by PID and container.
    pub fail_open: Vec<(u16, Option<Guid>)>,
    pub hids: Vec<(Found, FakeHid)>,
    pub gatt: Vec<(u16, FakeGatt)>,
    pub kitty: Vec<(u16, Headset)>,
}

impl FakeHost {
    pub fn new(devices: Vec<(Found, FakeDevice)>) -> FakeHost {
        FakeHost {
            devices,
            fail_open: Vec::new(),
            hids: Vec::new(),
            gatt: Vec::new(),
            kitty: Vec::new(),
        }
    }

    /// Adds a device whose collections are all `fake`.
    pub fn with_hid(mut self, found: Found, fake: FakeHid) -> FakeHost {
        self.hids.push((found, fake));
        self
    }
}

impl Host for FakeHost {
    fn enumerate(&mut self) -> rzproto::Result<Vec<Found>> {
        let hids = self.hids.iter().map(|(f, _)| f.clone());
        Ok(self
            .devices
            .iter()
            .map(|(f, _)| f.clone())
            .chain(hids)
            .collect())
    }

    fn open(&mut self, found: &Found, info: &'static DeviceInfo) -> rzproto::Result<Session> {
        if self.fail_open.contains(&(found.pid, found.container)) {
            return Err(rzproto::Error::NotFound);
        }
        if let Some((_, hs)) = self.kitty.iter().find(|(pid, _)| *pid == found.pid) {
            return Session::open_shaped(found, info, &mut |_, _| {
                let io = GattReports::new(Box::new(hs.clone()));
                Ok(Box::new(io) as Box<dyn FeatureIo>)
            });
        }
        let hid = self
            .hids
            .iter()
            .find(|(f, _)| f.pid == found.pid && f.container == found.container);
        if let Some((_, fake)) = hid {
            return Session::open_shaped(found, info, &mut |_, _| {
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            });
        }
        // Both devices of a DualLink dongle are on the dongle's fake.
        let fake = self
            .devices
            .iter()
            .find(|(f, _)| f.pid == found.usb_pid() && f.container == found.container)
            .map(|(_, d)| d.clone())
            .ok_or(rzproto::Error::NotFound)?;
        Session::open_with(found, info, &mut |_| {
            Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
        })
    }

    fn open_ble(&mut self, found: &Found) -> rzproto::Result<BleSession> {
        let fake = self
            .gatt
            .iter()
            .find(|(pid, _)| *pid == found.pid)
            .map(|(_, g)| g.clone())
            .ok_or_else(|| {
                rzproto::Error::Unsupported(format!("{} has no GATT fake", found.name()))
            })?;
        BleSession::open_with(found, Box::new(fake))
    }
}

/// What a command line printed.
pub struct Ran {
    pub result: CliResult,
    pub out: String,
    pub err: String,
}

pub fn run(host: &mut FakeHost, line: &str) -> Ran {
    let argv: Vec<&str> = line.split_whitespace().collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let result = crate::run(
        host,
        &mut Io {
            out: &mut out,
            err: &mut err,
        },
        &argv,
    );
    Ran {
        result,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

/// The mouse's answers: firmware, serial, battery 57 %, stages 800 and
/// 1600* , 4000 Hz, 300 s, 15 %, tracking 2, -5°, natural, the forward
/// button, dongle LEDs, normal mode.
pub fn mouse_fake(link: Link) -> FakeDevice {
    let f = FakeDevice::default();
    f.set_link(link);
    f.answer(0x00, 0x87, &[1, 3, 1, 0]);
    f.answer(0x00, 0x93, &[1, 2, 0, 0]);
    f.answer(0x00, 0x82, b"XX0000T00001234\0");
    f.answer(0x07, 0x80, &[0, 0x92]);
    f.answer(0x07, 0x84, &[0, 0]);
    f.answer(
        0x04,
        0x86,
        &[
            1, 2, 2, 1, 0x03, 0x20, 0x03, 0x20, 0, 0, 2, 0x06, 0x40, 0x06, 0x40, 0, 0,
        ],
    );
    f.answer(0x00, 0xc0, &[1, 2]);
    f.answer(0x07, 0x83, &[0x01, 0x2c]);
    f.answer(0x07, 0x81, &[0x26]);
    f.answer(0x0b, 0x83, &[0, 4, 1]);
    f.answer(0x0b, 0x8b, &[0, 4, 1, 1]);
    f.answer(0x0b, 0x94, &[1, 1, 0xfb]);
    f.answer(0x0b, 0x90, &[1, 1]);
    f.answer(0x0b, 0x91, &[1, 1]);
    // Every button answers as the forward one, under its own id.
    f.answer(0x02, 0x8c, &[1, 5, 0, 1, 1, 5]);
    f.echo(0x02, 0x8c, 2);
    f.answer(0x07, 0x95, &[1, 2, 3]);
    f.answer(0x00, 0x84, &[0, 0]);
    f
}

/// The keyboard's answers: ANSI, 57 % charging, 50 %, spectrum, game
/// mode on, sleep 15 min, dim 2 min, 5 %, profile 1 of 1 and 2.
pub fn kbd_fake(link: Link) -> FakeDevice {
    let f = FakeDevice::default();
    f.set_link(link);
    f.answer(0x00, 0x87, &[1, 2, 0, 0]);
    f.answer(0x00, 0x82, b"XX0000F00000002\0");
    f.answer(0x00, 0x86, &[1, 0, 0]);
    f.answer(0x07, 0x80, &[0, 0x92]);
    f.answer(0x07, 0x84, &[0, 1]);
    f.answer(0x0f, 0x84, &[1, 0, 0x80]);
    f.answer(0x0f, 0x82, &[1, 0, 3, 0, 0, 0]);
    f.answer(0x03, 0x80, &[0, 8, 1]);
    f.answer(0x07, 0x88, &[0, 1]);
    f.answer(0x07, 0x83, &[0x03, 0x84]);
    f.answer(0x07, 0x8b, &[0, 1, 0, 0x78, 0x14]);
    f.answer(0x07, 0x81, &[0x0d]);
    f.answer(0x05, 0x84, &[1]);
    f.answer(0x05, 0x81, &[2, 1, 2]);
    f.answer(0x00, 0x84, &[0, 0]);
    // Every key answers Esc, under its own id and layer.
    f.answer(0x02, 0x8d, &[1, 30, 0, 2, 2, 0, 0x29]);
    f.echo(0x02, 0x8d, 3);
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CliError;
    use rzproto::catalog::{Cap, DpiCmd, PollingCmd, Status};
    use rzproto::{
        Action, Button, Command, Device, Dpi, DpiStages, DynamicSensitivity, Keyboard, Layer,
        LedMode, Rotation, Tracking,
    };

    /// The mouse on a cable, its dongle, and the keyboard's dongle; each
    /// on a fake of its own.
    fn desk() -> (FakeHost, FakeDevice, FakeDevice, FakeDevice) {
        let (m, d, k) = (
            mouse_fake(Link::Wired),
            mouse_fake(Link::Dongle),
            kbd_fake(Link::Dongle),
        );
        let host = FakeHost::new(vec![
            (found(0x025c, 3), k.clone()),
            (found(0x00e6, 2), d.clone()),
            (found(0x00e5, 1), m.clone()),
        ]);
        (host, m, d, k)
    }

    fn ok(host: &mut FakeHost, line: &str) -> String {
        let r = run(host, line);
        if let Err(e) = r.result {
            panic!("{line}: {e:?}");
        }
        r.out
    }

    /// The requests the legacy mouse type sends for `f`.
    fn legacy_mouse(link: Link, f: impl FnOnce(&mut Device<FakeDevice>)) -> Vec<String> {
        let fake = mouse_fake(link);
        let mut d = Device::new(fake.clone());
        f(&mut d);
        fake.sent_lines()
    }

    fn legacy_kbd(link: Link, f: impl FnOnce(&mut Keyboard<FakeDevice>)) -> Vec<String> {
        let fake = kbd_fake(link);
        let mut k = Keyboard::new(fake.clone());
        f(&mut k);
        fake.sent_lines()
    }

    type MouseCase = (&'static str, Box<dyn Fn(&mut Device<FakeDevice>)>);

    #[test]
    fn mouse_commands_send_what_they_always_sent() {
        let stages = |v: &[u16], active| DpiStages {
            active,
            stages: v.iter().map(|&x| Dpi { x, y: x }).collect(),
        };
        let cases: Vec<MouseCase> = vec![
            ("dpi", Box::new(|d| drop(d.dpi_stages()))),
            (
                "dpi 1600",
                Box::new(|d| drop(d.set_dpi(Dpi { x: 1600, y: 1600 }))),
            ),
            (
                "dpi 1600x800",
                Box::new(|d| drop(d.set_dpi(Dpi { x: 1600, y: 800 }))),
            ),
            (
                "stages 400 800 1600",
                Box::new(move |d| {
                    drop(d.dpi_stages());
                    drop(d.set_dpi_stages(&stages(&[400, 800, 1600], 2)));
                }),
            ),
            (
                "stage 1",
                Box::new(move |d| {
                    drop(d.dpi_stages());
                    drop(d.set_dpi_stages(&stages(&[800, 1600], 1)));
                }),
            ),
            ("poll", Box::new(|d| drop(d.polling_rate()))),
            ("poll 1000", Box::new(|d| drop(d.set_polling_rate(1000)))),
            ("sleep 300", Box::new(|d| drop(d.set_sleep_timeout(300)))),
            ("sleep 5m", Box::new(|d| drop(d.set_sleep_timeout(300)))),
            ("sleep", Box::new(|d| drop(d.sleep_timeout()))),
            (
                "low-battery 15%",
                Box::new(|d| drop(d.set_low_battery_threshold(15))),
            ),
            (
                "tracking 2",
                Box::new(|d| drop(d.set_tracking(Tracking::Symmetric { distance: 2 }))),
            ),
            (
                "tracking 3/2",
                Box::new(|d| {
                    drop(d.set_tracking(Tracking::Asymmetric {
                        lift_off: 3,
                        landing: 2,
                    }))
                }),
            ),
            (
                "tracking off",
                Box::new(|d| drop(d.set_tracking(Tracking::Disabled))),
            ),
            (
                "rotation -5",
                Box::new(|d| {
                    drop(d.set_rotation(Rotation {
                        enabled: true,
                        degrees: -5,
                    }))
                }),
            ),
            (
                "rotation off",
                Box::new(|d| {
                    drop(d.set_rotation(Rotation {
                        enabled: false,
                        degrees: 0,
                    }))
                }),
            ),
            (
                "dynamic natural",
                Box::new(|d| drop(d.set_dynamic_sensitivity(DynamicSensitivity::Natural))),
            ),
            (
                "button",
                Box::new(|d| {
                    for (_, b) in Button::ALL {
                        drop(d.button(b, Layer::Normal));
                    }
                }),
            ),
            (
                "button forward key ctrl+c",
                Box::new(|d| {
                    let a: Action = "key ctrl+c".parse().unwrap();
                    drop(d.set_button(Button::FORWARD, Layer::Normal, &a));
                }),
            ),
            (
                "button bottom dpi-cycle-up --hypershift",
                Box::new(|d| {
                    let a: Action = "dpi-cycle-up".parse().unwrap();
                    drop(d.set_button(Button::BOTTOM, Layer::Hypershift, &a));
                }),
            ),
            (
                "mode normal",
                Box::new(|d| drop(d.set_device_mode(rzproto::DeviceMode::Normal))),
            ),
            (
                "raw 00 81 02",
                Box::new(|d| drop(d.exchange(Command::new(0, 0x81, 2), &[]))),
            ),
            (
                "--wired",
                Box::new(|d| {
                    drop(d.firmware());
                    drop(d.serial());
                    drop(d.battery());
                    drop(d.dpi_stages());
                    drop(d.polling_rate());
                    drop(d.sleep_timeout());
                    drop(d.low_battery_threshold());
                    drop(d.tracking());
                    drop(d.rotation());
                    drop(d.dynamic_sensitivity());
                    drop(d.device_mode());
                }),
            ),
        ];
        for (line, legacy) in cases {
            let (mut host, m, d, k) = desk();
            ok(&mut host, line);
            assert_eq!(
                m.sent_lines(),
                legacy_mouse(Link::Wired, legacy),
                "rzctl {line}"
            );
            assert!(d.sent().is_empty() && k.sent().is_empty(), "rzctl {line}");
        }
    }

    #[test]
    fn dongle_commands_send_what_they_always_sent() {
        // LEDs only exist on the dongle, which the cable no longer hides.
        let (mut host, m, d, _) = desk();
        ok(&mut host, "leds battery link polling");
        assert!(m.sent().is_empty());
        assert_eq!(
            d.sent_lines(),
            legacy_mouse(Link::Dongle, |d| drop(d.set_dongle_leds([
                LedMode::Battery,
                LedMode::LinkQuality,
                LedMode::PollingRate
            ])))
        );

        // The status through the dongle.
        let (mut host, _, d, _) = desk();
        let out = ok(&mut host, "--wireless");
        assert_eq!(
            d.sent_lines(),
            legacy_mouse(Link::Dongle, |d| {
                drop(d.firmware());
                drop(d.dongle_firmware());
                drop(d.serial());
                drop(d.battery());
                drop(d.dpi_stages());
                drop(d.polling_rate());
                drop(d.sleep_timeout());
                drop(d.low_battery_threshold());
                drop(d.tracking());
                drop(d.rotation());
                drop(d.dynamic_sensitivity());
                drop(d.dongle_leds());
                drop(d.device_mode());
            })
        );
        assert!(out.starts_with("connection     wireless (HyperSpeed dongle)\n"));
        assert!(out.contains("\ndongle fw      1.2.0.0\n"), "{out}");
        assert!(
            out.contains("\ndongle leds    battery link polling\n"),
            "{out}"
        );
    }

    #[test]
    fn mouse_status_prints_what_it_always_printed() {
        let (mut host, ..) = desk();
        let out = ok(&mut host, "");
        assert_eq!(
            out,
            "\
connection     wired
firmware       1.3.1.0
serial         XX0000T00001234
battery        57%
dpi stages     800 1600*
polling        4000 Hz
sleep          300 s
low battery    15%
tracking       2 (symmetric)
rotation       -5°
dynamic sens.  natural
device mode    normal
"
        );
        // Single values.
        for (line, want) in [
            ("battery", "57%\n"),
            ("dpi", "1600\n"),
            ("stages", "800 1600*\n"),
            ("poll", "4000 Hz\n"),
            ("sleep", "300 s\n"),
            ("low-battery", "15%\n"),
            ("tracking", "2 (symmetric)\n"),
            ("rotation", "-5°\n"),
            ("dynamic", "natural\n"),
            ("button forward", "forward\n"),
            ("leds", "battery link polling\n"),
            ("mode", "normal\n"),
            ("raw 00 81 02", "00/81 [ok] n=2 0000\n"),
        ] {
            let (mut host, ..) = desk();
            assert_eq!(ok(&mut host, line), want, "rzctl {line}");
        }
    }

    type KbdCase = (&'static str, Box<dyn Fn(&mut Keyboard<FakeDevice>)>);

    #[test]
    fn keyboard_commands_send_what_they_always_sent() {
        let cases: Vec<KbdCase> = vec![
            ("kbd brightness", Box::new(|k| drop(k.brightness()))),
            (
                "kbd brightness 40",
                Box::new(|k| drop(k.set_brightness(40))),
            ),
            ("kbd effect", Box::new(|k| drop(k.effect()))),
            (
                "kbd effect static ff8000",
                Box::new(|k| drop(k.set_effect(&"static ff8000".parse().unwrap()))),
            ),
            (
                "kbd effect wave left fast",
                Box::new(|k| drop(k.set_effect(&"wave left fast".parse().unwrap()))),
            ),
            (
                "kbd game-mode on",
                Box::new(|k| drop(k.set_game_mode(true))),
            ),
            ("kbd game-mode", Box::new(|k| drop(k.game_mode()))),
            (
                "kbd sleep 15",
                Box::new(|k| drop(k.set_sleep_minutes(Some(15)))),
            ),
            (
                "kbd sleep 15min",
                Box::new(|k| drop(k.set_sleep_minutes(Some(15)))),
            ),
            (
                "kbd sleep 1200s",
                Box::new(|k| drop(k.set_sleep_minutes(Some(20)))),
            ),
            (
                "kbd sleep off",
                Box::new(|k| drop(k.set_sleep_minutes(None))),
            ),
            ("kbd sleep", Box::new(|k| drop(k.sleep_minutes()))),
            ("kbd dim 2", Box::new(|k| drop(k.set_dim_minutes(Some(2))))),
            ("kbd dim off", Box::new(|k| drop(k.set_dim_minutes(None)))),
            (
                "kbd low-battery 10",
                Box::new(|k| drop(k.set_low_battery_threshold(10))),
            ),
            ("kbd profile 2", Box::new(|k| drop(k.set_active_profile(2)))),
            ("kbd profile", Box::new(|k| drop(k.active_profile()))),
            (
                "kbd key capslock key esc",
                Box::new(|k| {
                    let p = k.active_profile().unwrap();
                    let a: Action = "key esc".parse().unwrap();
                    drop(k.set_key(
                        p,
                        rzproto::Key::from_name("capslock").unwrap(),
                        Layer::Normal,
                        &a,
                    ));
                }),
            ),
            (
                "kbd key f9 media play-pause --hypershift --profile 2",
                Box::new(|k| {
                    let a: Action = "media play-pause".parse().unwrap();
                    drop(k.set_key(
                        2,
                        rzproto::Key::from_name("f9").unwrap(),
                        Layer::Hypershift,
                        &a,
                    ));
                }),
            ),
            (
                "kbd key a",
                Box::new(|k| {
                    let p = k.active_profile().unwrap();
                    drop(k.key(p, rzproto::Key::from_name("a").unwrap(), Layer::Normal));
                }),
            ),
            (
                "kbd mode normal",
                Box::new(|k| drop(k.set_device_mode(rzproto::DeviceMode::Normal))),
            ),
            (
                "kbd raw 00 86 03",
                Box::new(|k| drop(k.device().exchange(Command::new(0, 0x86, 3), &[]))),
            ),
            ("kbd keys", Box::new(|_| {})),
            (
                "kbd",
                Box::new(|k| {
                    drop(k.firmware());
                    drop(k.serial());
                    drop(k.layout());
                    drop(k.battery());
                    drop(k.brightness());
                    drop(k.effect());
                    drop(k.game_mode());
                    drop(k.sleep_minutes());
                    drop(k.dim_minutes());
                    drop(k.low_battery_threshold());
                    drop(k.active_profile());
                    drop(k.profiles());
                    drop(k.device_mode());
                }),
            ),
        ];
        for (line, legacy) in cases {
            let (mut host, m, d, k) = desk();
            ok(&mut host, line);
            assert_eq!(
                k.sent_lines(),
                legacy_kbd(Link::Dongle, legacy),
                "rzctl {line}"
            );
            assert!(m.sent().is_empty() && d.sent().is_empty(), "rzctl {line}");
        }
        // Commands only the keyboard has find it without kbd.
        let (mut host, m, _, k) = desk();
        ok(&mut host, "brightness 40");
        assert!(m.sent().is_empty());
        assert_eq!(
            k.sent_lines(),
            legacy_kbd(Link::Dongle, |k| drop(k.set_brightness(40)))
        );
    }

    #[test]
    fn keyboard_status_prints_what_it_always_printed() {
        let (mut host, ..) = desk();
        assert_eq!(
            ok(&mut host, "kbd"),
            "\
connection     wireless (HyperSpeed dongle)
firmware       1.2.0.0
serial         XX0000F00000002
layout         ansi
battery        57% (charging)
brightness     50%
effect         spectrum
game mode      on
sleep          15 min
dim            2 min
low battery    5%
profile        1
profiles       1 2
device mode    normal
"
        );
        for (line, want) in [
            ("kbd brightness", "50%\n"),
            ("kbd effect", "spectrum\n"),
            ("kbd game-mode", "on\n"),
            ("kbd sleep", "15 min\n"),
            ("kbd dim", "2 min\n"),
            ("kbd low-battery", "5%\n"),
            ("kbd profile", "1\n"),
            ("kbd key a", "key esc\n"),
            ("keyboard mode", "normal\n"),
        ] {
            let (mut host, ..) = desk();
            assert_eq!(ok(&mut host, line), want, "rzctl {line}");
        }
        let (mut host, ..) = desk();
        let keys = ok(&mut host, "kbd keys");
        assert!(keys.starts_with("esc f1 f2"), "{keys}");
    }

    #[test]
    fn errors_keep_their_messages() {
        let msg = |line: &str| {
            let (mut host, ..) = desk();
            match run(&mut host, line).result {
                Err(CliError::Usage(m)) => format!("usage: {m}"),
                Err(CliError::Device(e)) => format!("device: {e}"),
                Err(CliError::Failed(m)) => format!("failed: {m}"),
                Ok(()) => "ok".into(),
            }
        };
        assert_eq!(
            msg("sleep 30"),
            "device: sleep timeout must be 60..=900 seconds"
        );
        assert_eq!(msg("kbd sleep 5"), "device: sleep must be 15..=60 minutes");
        assert_eq!(msg("kbd dim 20"), "device: dimming must be 1..=15 minutes");
        assert_eq!(msg("sleep off"), "usage: invalid seconds: off");
        assert_eq!(msg("dpi 60000"), "device: DPI must be 100..=50000");
        assert_eq!(
            msg("poll 300"),
            "device: polling rate must be one of [125, 500, 1000, 2000, 4000, 8000] Hz"
        );
        assert_eq!(
            msg("low-battery 1"),
            "device: low-battery threshold must be 5..=100 %"
        );
        assert_eq!(
            msg("rotation 50"),
            "device: rotation must be -44..=44 degrees"
        );
        assert_eq!(msg("tracking 4"), "device: tracking distance must be 1..=3");
        assert_eq!(msg("dynamic fast"), "usage: unknown mode: fast");
        assert_eq!(msg("button nose off"), "usage: unknown button: nose");
        assert_eq!(msg("leds a b c"), "usage: unknown LED mode: a");
        assert_eq!(
            msg("kbd brightness 101"),
            "device: brightness must be 0..=100 %"
        );
        assert_eq!(msg("kbd profile 5"), "device: profile must be 1..=4");
        assert_eq!(
            msg("kbd profile 3"),
            "device: profile 3 is empty; Synapse has to fill it first"
        );
        assert_eq!(
            msg("kbd key f9 off --profile 5"),
            "usage: profile must be 1..4"
        );
        assert_eq!(msg("kbd key nose off"), "usage: unknown key: nose");
        assert_eq!(
            msg("kbd game-mode maybe"),
            "usage: unknown command or wrong arguments: game-mode maybe"
        );
        assert_eq!(
            msg("stage"),
            "usage: unknown command or wrong arguments: stage"
        );
        assert_eq!(
            msg("frobnicate"),
            "usage: unknown command or device: frobnicate"
        );
        assert_eq!(
            msg("kbd dpi 800"),
            "failed: Razer BlackWidow V3 Pro has no DPI setting"
        );
    }

    /// An untested mouse with the DPI stage table and HyperPolling.
    fn untested_mouse() -> &'static DeviceInfo {
        rzproto::catalog::all()
            .find(|d| {
                d.status == Status::FromSynapse
                    && d.iface().is_some()
                    && d.has(|c| matches!(c, Cap::Dpi { cmd: DpiCmd::Stages0406, step: 50, min: 100, .. }))
                    && d.has(|c| matches!(c, Cap::Polling { cmd: PollingCmd::Hyper40, rates } if rates.contains(&1000)))
            })
            .expect("the catalog has an untested mouse with DPI stages")
    }

    #[test]
    fn untested_devices_are_read_before_writing() {
        let info = untested_mouse();
        let fake = mouse_fake(info.link);
        fake.remember_writes(true);
        let mut host = FakeHost::new(vec![(found(info.pid, 1), fake.clone())]);
        let r = run(&mut host, "dpi 1600");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 1600\n");
        let ids: Vec<(u8, u8)> = fake.sent().iter().map(|r| (r.class, r.id)).collect();
        // Read, the active profile (it has onboard profiles), write, read
        // back.
        assert_eq!(ids, [(4, 0x86), (5, 0x84), (4, 0x06), (4, 0x86)]);

        fake.clear_log();
        let r = run(&mut host, "poll 1000");
        assert!(r.result.is_ok(), "{:?}", r.result);
        assert_eq!(r.out, "was: 4000 Hz\n");

        // raw bypasses the rule, and says so.
        let r = run(&mut host, "raw 00 81 02");
        assert!(r.result.is_ok());
        assert!(r.err.starts_with("warning: "), "{}", r.err);

        // More argument bytes than a report holds: an error, not a panic,
        // and nothing goes out.
        fake.clear_log();
        let line = format!("raw 00 02 50{}", " 01".repeat(81));
        let r = run(&mut host, &line);
        assert!(
            matches!(
                r.result,
                Err(CliError::Device(rzproto::Error::InvalidArgument(_)))
            ),
            "{:?}",
            r.result
        );
        assert!(fake.sent().is_empty());

        // A read that fails stops the write.
        fake.clear_log();
        fake.status(0x04, 0x86, 5);
        let r = run(&mut host, "dpi 800");
        assert!(matches!(r.result, Err(CliError::Device(_))));
        assert_eq!(fake.sent().len(), 1);
    }

    #[test]
    fn plain_rzctl_shows_every_device_without_a_mouse() {
        let k = kbd_fake(Link::Dongle);
        let mut host = FakeHost::new(vec![
            (found(0x025c, 1), k),
            (found(0x0fff, 2), FakeDevice::default()),
        ]);
        let out = ok(&mut host, "");
        assert!(
            out.starts_with("== #1 Razer BlackWidow V3 Pro ==\nconnection"),
            "{out}"
        );
        assert!(
            out.contains("\n\n== #2 Razer device 0FFF ==\nconnection     wired\n"),
            "{out}"
        );
    }

    #[test]
    fn devices_rzctl_cannot_talk_to_say_why() {
        // The Leviathan V2 over Bluetooth: no protocol is known.
        let mut host = FakeHost::new(vec![(found(0x054c, 1), FakeDevice::default())]);
        let out = ok(&mut host, "");
        assert!(
            out.starts_with("== #1 Razer Leviathan V2 ==\nnot supported: "),
            "{out}"
        );
        let r = run(&mut host, "raw 00 81 02");
        assert!(
            matches!(&r.result, Err(CliError::Failed(m)) if m == "no connected Razer device is one rzctl can talk to yet"),
            "{:?}",
            r.result
        );
        let r = run(&mut host, "speaker raw 00 81 02");
        assert!(
            matches!(r.result, Err(CliError::Device(_))),
            "{:?}",
            r.result
        );
    }

    /// The keyboard over Bluetooth: firmware 1.2, 57 %, charging.
    fn kbd_gatt() -> FakeGatt {
        use rzproto::proto::p30::cmd;
        let g = FakeGatt::default();
        g.answer(cmd::FIRMWARE, 0, &[1, 2, 0, 0]);
        g.answer(cmd::SERIAL, 0, b"XX0000F00000002\0");
        g.answer(cmd::BATTERY_LIST, 1, &[1]);
        g.answer(cmd::BATTERY, 1, &[0x92]);
        g.answer(cmd::CHARGING, 1, &[1]);
        g
    }

    #[test]
    fn bluetooth_devices_answer_status_and_battery() {
        let g = kbd_gatt();
        let mut host = FakeHost::new(vec![(found_ble(0x025b, 1), FakeDevice::default())]);
        host.gatt.push((0x025b, g.clone()));
        assert_eq!(
            ok(&mut host, ""),
            "== #1 Razer BlackWidow V3 Pro ==\n\
             connection     Bluetooth\n\
             firmware       1.2.0.0\n\
             serial         XX0000F00000002\n\
             battery        57% (charging)\n"
        );
        assert_eq!(ok(&mut host, "battery"), "57% (charging)\n");
        assert_eq!(ok(&mut host, "kbd battery"), "57% (charging)\n");
        assert!(ok(&mut host, "kbd status").starts_with("connection     Bluetooth\n"));
        // Only reads went out: every command id has bit 7.
        assert!(g
            .writes()
            .iter()
            .all(|w| u8::from_str_radix(&w[10..12], 16).unwrap() & 0x80 != 0));
        assert!(!g.is_listening());
        // The rest needs the cable or the dongle.
        let r = run(&mut host, "kbd raw 00 81 02");
        assert!(
            matches!(&r.result, Err(CliError::Failed(m)) if m.starts_with("raw is not available over Bluetooth")),
            "{:?}",
            r.result
        );
        let r = run(&mut host, "kbd brightness 40");
        assert!(
            matches!(r.result, Err(CliError::Failed(_))),
            "{:?}",
            r.result
        );
        assert!(ok(&mut host, "kbd help").contains("battery"));

        // The same keyboard through its dongle as well: commands use that.
        let k = kbd_fake(Link::Dongle);
        let mut host = FakeHost::new(vec![
            (found_ble(0x025b, 1), FakeDevice::default()),
            (found(0x025c, 2), k.clone()),
        ]);
        host.gatt.push((0x025b, kbd_gatt()));
        assert_eq!(ok(&mut host, "battery"), "57% (charging)\n");
        assert_eq!(k.sent().len(), 2);
        // Asked for the Bluetooth link, the battery is read over it.
        assert_eq!(ok(&mut host, "025b battery"), "57% (charging)\n");
        assert_eq!(k.sent().len(), 2);
    }

    /// A Kraken BT Kitty Edition: firmware 1.4, 64 %, charging; the
    /// default EQ, flat bands, auto off after 5 minutes.
    fn kitty_headset() -> Headset {
        let hs = Headset::default();
        hs.value(0x02, &[1, 4, 0, 0]);
        hs.value(0x00, b"KITTY0123456789");
        hs.value(0x21, &[64]);
        hs.value(0x29, &[1]);
        hs.value(0x13, &[0]);
        hs.value(0x15, &[5; 10]);
        hs.value(0x27, &[1]);
        hs
    }

    #[test]
    fn kitty_headsets_answer_over_bluetooth() {
        let hs = kitty_headset();
        let mut host = FakeHost::new(vec![(found_kitty(0x0530, 1), FakeDevice::default())]);
        host.kitty.push((0x0530, hs.clone()));
        assert_eq!(ok(&mut host, "battery"), "64% (charging)\n");
        assert_eq!(
            ok(&mut host, "audio"),
            "EQ preset      default\n\
             EQ bands       0 0 0 0 0 0 0 0 0 0\n\
             auto off       on, 5 min\n"
        );
        // Each command as Synapse writes it, alone in its write.
        assert_eq!(
            hs.commands(),
            ["21 00 00", "29 00 00", "13 00 00", "15 00 00", "27 00 00"]
        );
        assert_eq!(ok(&mut host, "eq bass-boost"), "was: default\n");
        assert_eq!(hs.get(0x13), Some(vec![3]));
        ok(&mut host, "eq-bands -5 0 0 0 0 0 0 0 0 5");
        assert_eq!(hs.get(0x15), Some(vec![0, 5, 5, 5, 5, 5, 5, 5, 5, 10]));
        ok(&mut host, "auto-off 30");
        assert_eq!(hs.get(0x27), Some(vec![3]));
        // A time the headset does not have: refused before sending.
        hs.commands();
        let r = run(&mut host, "auto-off 20");
        assert!(
            matches!(
                r.result,
                Err(CliError::Device(rzproto::Error::InvalidArgument(_)))
            ),
            "{:?}",
            r.result
        );
        assert!(!hs.commands().iter().any(|c| c.starts_with("a7")));
        assert!(!hs.is_listening());

        // Without a selector: its own identity commands.
        assert!(
            ok(&mut host, "").starts_with(
                "== #1 Razer Kraken BT Kitty Edition ==\n\
                 connection     Bluetooth\n\
                 firmware       1.4.0.0\n\
                 serial         KITTY0123456789\n\
                 battery        64% (charging)\n"
            ),
            "{}",
            ok(&mut host, "")
        );
        let list = ok(&mut host, "list");
        assert!(
            list.contains("0530  Bluetooth  untested  GATT, Kitty audio opcodes"),
            "{list}"
        );
        let help = ok(&mut host, "0530 help");
        assert!(
            help.contains(
                "hardware EQ preset: default amplified vocals bass-boost enhanced-clarity custom"
            ),
            "{help}"
        );
        assert!(help.contains("turn off after 5..60 minutes"), "{help}");
        assert!(help.contains("status"), "{help}");

        hs.commands();
        let dump = ok(&mut host, "dump");
        assert!(
            dump.contains("== 1532:0530 Razer Kraken BT Kitty Edition (Bluetooth)"),
            "{dump}"
        );
        assert!(dump.contains("  EQ preset: bass-boost\n"), "{dump}");
        assert!(dump.contains("  serial: ***********6789\n"), "{dump}");
        assert!(hs.commands().iter().all(|c| c.ends_with("00 00")));
    }

    #[test]
    fn lists_devices() {
        let mut devices = vec![
            (found(0x00e5, 1), mouse_fake(Link::Wired)),
            (found(0x00e6, 2), mouse_fake(Link::Dongle)),
            (found_ble(0x025b, 3), FakeDevice::default()),
            (found(0x0fff, 4), FakeDevice::default()),
        ];
        devices.push((found(untested_mouse().pid, 5), FakeDevice::default()));
        let mut host = FakeHost::new(devices);
        let out = ok(&mut host, "list");
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].starts_with("#  device"), "{out}");
        let viper = lines
            .iter()
            .position(|l| l.contains("Razer Viper V4 Pro"))
            .unwrap();
        let l = lines[viper];
        assert!(l.contains("00E5  wired"), "{out}");
        assert!(l.contains("verified"), "{out}");
        assert!(l.ends_with("MI_03"), "{out}");
        assert!(
            lines[viper + 1].trim_start().starts_with("00E6  dongle"),
            "{out}"
        );
        let untested = lines
            .iter()
            .find(|l| l.contains(untested_mouse().name))
            .unwrap();
        assert!(untested.contains("untested"), "{out}");
        // Mice first, numbered from 1; then the keyboard; then the rest.
        assert!(lines[1].starts_with("1  "), "{out}");
        assert!(lines[4].starts_with("3  Razer BlackWidow V3 Pro"), "{out}");
        assert!(
            lines[4].ends_with("025B  Bluetooth  untested  GATT, 8-byte header"),
            "{out}"
        );
        assert!(lines[5].starts_with("4  Razer device 0FFF"), "{out}");
        assert!(lines[5].contains("unknown"), "{out}");

        let mut empty = FakeHost::new(vec![]);
        assert_eq!(ok(&mut empty, "list"), "no Razer device is connected\n");
    }

    #[test]
    fn device_help_shows_the_entrys_ranges() {
        let (mut host, m, ..) = desk();
        let out = ok(&mut host, "mouse help");
        assert!(
            out.starts_with("Razer Viper V4 Pro: 00E5 (cable), 00E6 (dongle)\n"),
            "{out}"
        );
        assert!(
            out.contains(
                "
  sleep [TIME]                 idle time before sleep, 60..900 seconds (also 5m, 300s)
"
            ),
            "{out}"
        );
        assert!(
            out.contains("poll [HZ]                    polling rate: 125 500 1000 2000 4000 8000"),
            "{out}"
        );
        assert!(out.contains("leds [MODE MODE MODE]        dongle LEDs: off battery link polling dpi (dongle only)"), "{out}");
        assert!(!out.contains("brightness"), "{out}");
        assert!(!out.contains("Untested"), "{out}");
        assert!(m.sent().is_empty());
        assert_eq!(ok(&mut host, "help mouse"), out);

        let out = ok(&mut host, "kbd help");
        assert!(
            out.contains("15..60 minutes (also 5m, 300s); off turns it off"),
            "{out}"
        );
        assert!(
            out.contains("profile [N]                  onboard profile in use, 1..4"),
            "{out}"
        );
        assert!(!out.contains("dpi"), "{out}");

        let mut host = FakeHost::new(vec![(
            found(untested_mouse().pid, 1),
            FakeDevice::default(),
        )]);
        let out = ok(&mut host, "1 help");
        assert!(out.contains("Untested"), "{out}");
        assert!(out.contains("in steps of 50"), "{out}");

        // Without a selector: the usage text.
        let (mut host, ..) = desk();
        assert_eq!(ok(&mut host, "help"), crate::help::USAGE);
        assert_eq!(ok(&mut host, "--help"), crate::help::USAGE);
    }

    #[test]
    fn dumps_read_only() {
        let (mut host, m, d, k) = desk();
        let out = ok(&mut host, "dump");
        assert!(out.starts_with("rzctl "), "{out}");
        assert!(out.contains("\nrzproto dump, "), "{out}");
        assert!(out.contains("== 1532:00E5 Razer Viper V4 Pro"), "{out}");
        assert!(
            out.contains("== 1532:025C Razer BlackWidow V3 Pro"),
            "{out}"
        );
        assert!(out.contains("serial: ***********1234"), "{out}");
        for fake in [&m, &d, &k] {
            assert!(!fake.sent().is_empty());
            assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0), "a dump wrote");
        }

        // One device, to a file, with the full serial.
        let (mut host, m, d, k) = desk();
        let path = std::env::temp_dir().join(format!("rzctl-dump-test-{}.txt", std::process::id()));
        let p = path.to_str().unwrap();
        let out = ok(&mut host, &format!("dump kbd --full-serial --out {p}"));
        assert_eq!(out, format!("wrote {p}\n"));
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(text.contains("serial: XX0000F00000002"), "{text}");
        assert!(!text.contains("Viper"), "{text}");
        assert!(m.sent().is_empty() && d.sent().is_empty() && !k.sent().is_empty());
    }

    /// A Viper V3 Pro dongle (00C1) that also carries a BlackWidow V4
    /// Low-profile HyperSpeed (whose own dongle is 02C9).
    fn duallink_desk() -> (FakeHost, FakeDevice) {
        let fake = FakeDevice::default();
        fake.answer(0x00, 0xbf, &[2, 1, 0x00, 0xc1, 1, 0x02, 0xc9]);
        fake.answer(0x00, 0xc5, &[1, 0x00, 0xc1]);
        fake.answer(0x07, 0x80, &[0, 0x92]);
        (FakeHost::new(vec![(found(0x00c1, 1), fake.clone())]), fake)
    }

    #[test]
    fn lists_both_devices_of_a_duallink_dongle() {
        let (mut host, fake) = duallink_desk();
        let out = ok(&mut host, "list");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 3, "{out}");
        assert!(lines[1].starts_with("1  Razer Viper V3 Pro "), "{out}");
        assert!(
            lines[1].contains("00C1  dongle (DualLink primary)"),
            "{out}"
        );
        assert!(lines[1].ends_with("MI_00"), "{out}");
        assert!(
            lines[2].starts_with("2  Razer BlackWidow V4 Low-profile HyperSpeed "),
            "{out}"
        );
        assert!(
            lines[2].contains("02C9  dongle (DualLink secondary)"),
            "{out}"
        );
        assert!(lines[2].ends_with("MI_00 of 00C1"), "{out}");
        // The dongle was asked with reads only, with the mouse's ids.
        let asked: Vec<(u8, u8, u8)> = fake
            .sent()
            .iter()
            .map(|r| (r.class, r.id, r.transaction_id))
            .collect();
        assert_eq!(asked, [(0x00, 0xbf, 0), (0x00, 0xc5, 1)]);
    }

    #[test]
    fn selectors_reach_both_devices_of_a_duallink_dongle() {
        // Each command asks the dongle first, then talks to the device:
        // the keyboard with bit 7 set, the mouse without.
        let after_asking = |fake: &FakeDevice| -> Vec<(u8, u8, u8)> {
            fake.sent()
                .iter()
                .skip(2)
                .map(|r| (r.class, r.id, r.transaction_id))
                .collect()
        };
        for sel in ["02c9", "kbd", "2", "blackwidow"] {
            let (mut host, fake) = duallink_desk();
            ok(&mut host, &format!("{sel} battery"));
            let sent = after_asking(&fake);
            assert!(!sent.is_empty(), "{sel}");
            assert!(
                sent.iter().all(|&(c, _, t)| c == 0x07 && t & 0x80 != 0),
                "{sel}: {sent:?}"
            );
        }
        for sel in ["00c1", "mouse", "1"] {
            let (mut host, fake) = duallink_desk();
            ok(&mut host, &format!("{sel} battery"));
            let sent = after_asking(&fake);
            assert!(!sent.is_empty(), "{sel}");
            assert!(
                sent.iter().all(|&(c, _, t)| c == 0x07 && t & 0x80 == 0),
                "{sel}: {sent:?}"
            );
        }
    }

    #[test]
    fn a_turret_receiver_lists_its_keyboard() {
        // rzproto's enumeration adds the keyboard; nothing is asked.
        let fake = FakeDevice::default();
        fake.answer(0x07, 0x80, &[0, 0x92]);
        let both = rzproto::io::duallink::turret(vec![found(0x0904, 1)]);
        let mut host = FakeHost::new(both.into_iter().map(|f| (f, fake.clone())).collect());
        let out = ok(&mut host, "list");
        assert!(fake.sent().is_empty(), "{out}");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 3, "{out}");
        assert!(
            lines[1].starts_with("1  Razer Turret Mouse Xbox One Edition"),
            "{out}"
        );
        assert!(
            lines[2].starts_with("2  Razer Turret Keyboard Xbox One Edition"),
            "{out}"
        );
        assert!(lines[2].contains("0904  dongle (DualLink)"), "{out}");
        ok(&mut host, "kbd battery");
        let tids: Vec<u8> = fake.sent().iter().map(|r| r.transaction_id).collect();
        assert!(
            !tids.is_empty() && tids.iter().all(|t| t & 0xf0 == 0xf0),
            "{tids:?}"
        );
    }

    #[test]
    fn selectors_reach_their_device() {
        let (mut host, m, d, k) = desk();
        ok(&mut host, "00e6 dpi");
        assert!(m.sent().is_empty() && k.sent().is_empty() && !d.sent().is_empty());

        let (mut host, m, d, k) = desk();
        ok(&mut host, "-d 2 battery");
        assert!(m.sent().is_empty() && d.sent().is_empty() && !k.sent().is_empty());

        let (mut host, m, ..) = desk();
        ok(&mut host, "viper poll");
        assert_eq!(m.sent().len(), 1);

        let (mut host, ..) = desk();
        let r = run(&mut host, "headset battery");
        assert!(matches!(r.result, Err(CliError::Failed(_))));
    }

    /// Two same-model mice on cables, plus B's dongle. Distinct fakes
    /// make a command sent to the wrong unit visible.
    fn two_mice() -> (FakeHost, FakeDevice, FakeDevice, FakeDevice) {
        let (a, b, dongle_b) = (
            mouse_fake(Link::Wired),
            mouse_fake(Link::Wired),
            mouse_fake(Link::Dongle),
        );
        let host = FakeHost::new(vec![
            (found(0x00e5, 1), a.clone()),
            (found(0x00e5, 2), b.clone()),
            (found(0x00e6, 3), dongle_b.clone()),
        ]);
        (host, a, b, dongle_b)
    }

    #[test]
    fn same_model_units_do_not_share_wireless_writes() {
        for selector in ["1", "2"] {
            let (mut host, a, b, dongle_b) = two_mice();
            let r = run(&mut host, &format!("{selector} --wireless dpi 1600"));
            assert!(
                matches!(r.result, Err(CliError::Failed(_))),
                "{:?}",
                r.result
            );
            assert!(a.sent().is_empty() && b.sent().is_empty() && dongle_b.sent().is_empty());
        }

        // Either cable still reaches only the numbered unit.
        for selector in ["1", "2"] {
            let (mut host, a, b, dongle_b) = two_mice();
            ok(&mut host, &format!("{selector} dpi 1600"));
            let (selected, other) = if selector == "1" { (&a, &b) } else { (&b, &a) };
            assert_eq!(
                selected.sent_lines(),
                legacy_mouse(Link::Wired, |d| drop(d.set_dpi(Dpi { x: 1600, y: 1600 })))
            );
            assert!(other.sent().is_empty() && dongle_b.sent().is_empty());
        }

        // The dongle is still selectable explicitly as its own row.
        for selector in ["3", "00e6"] {
            let (mut host, a, b, dongle_b) = two_mice();
            ok(&mut host, &format!("{selector} --wireless dpi 1600"));
            assert!(a.sent().is_empty() && b.sent().is_empty());
            assert_eq!(
                dongle_b.sent_lines(),
                legacy_mouse(Link::Dongle, |d| drop(d.set_dpi(Dpi { x: 1600, y: 1600 })))
            );
        }
    }

    #[test]
    fn same_model_units_do_not_fall_back_after_open_failure() {
        for selector in ["1", "2"] {
            let (mut host, a, b, dongle_b) = two_mice();
            let container = selector.parse::<u128>().unwrap();
            host.fail_open.push((0x00e5, Some(Guid(container))));
            let r = run(&mut host, &format!("{selector} dpi 1600"));
            assert!(
                matches!(r.result, Err(CliError::Device(rzproto::Error::NotFound))),
                "{:?}",
                r.result
            );
            assert!(a.sent().is_empty() && b.sent().is_empty() && dongle_b.sent().is_empty());
        }
    }

    #[test]
    fn unambiguous_links_still_fall_back_after_open_failure() {
        let (mut host, m, d, k) = desk();
        host.fail_open.push((0x00e5, Some(Guid(1))));
        ok(&mut host, "1 dpi 1600");
        assert!(m.sent().is_empty() && k.sent().is_empty());
        assert_eq!(
            d.sent_lines(),
            legacy_mouse(Link::Dongle, |d| drop(d.set_dpi(Dpi { x: 1600, y: 1600 })))
        );
    }
}
