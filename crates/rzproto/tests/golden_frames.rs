//! Golden frames: every report the mouse and keyboard code sends for a
//! scripted session, byte for byte.
//!
//! The fixture `golden/frames.txt` was captured from the code as it was
//! before the device catalog was added and must not change: a
//! difference means the verified devices would see other bytes. Each `set`
//! line is the 90-byte report that follows report id 0 in the HID feature
//! report, each `get` one read of the answer.
//!
//! To regenerate the fixture after a deliberate protocol change, run with
//! `RZPROTO_BLESS=1` and review the diff.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io;
use std::rc::Rc;

use rzproto::{
    Action, Button, Colors, Command, Device, DeviceMode, Direction, Dpi, DpiAction, DpiStages,
    DynamicSensitivity, Effect, Key, Keyboard, Layer, LedMode, Link, MouseButton, PowerAction,
    ProfileAction, Report, Rgb, Rotation, Speed, Status, Tracking, Transport, REPORT_LEN,
};

#[derive(Default)]
struct State {
    /// Data answered per (class, id); commands not listed echo the request.
    answers: HashMap<(u8, u8), Vec<u8>>,
    /// How many of the request's first argument bytes an answer keeps.
    echo: HashMap<(u8, u8), usize>,
    /// Status answered per (class, id) instead of OK.
    statuses: HashMap<(u8, u8), u8>,
    /// How many `busy` answers the next request gets first.
    busy: u32,
    pending: Option<Report>,
    /// Frames of the step in progress.
    frames: String,
    log: String,
}

/// A device that answers from `State` and logs every frame.
struct Scripted {
    link: Link,
    state: Rc<RefCell<State>>,
}

impl Transport for Scripted {
    fn set_feature(&mut self, report: &[u8; REPORT_LEN]) -> io::Result<()> {
        let mut s = self.state.borrow_mut();
        let mut line = String::from("set ");
        for b in report {
            write!(line, "{b:02x}").unwrap();
        }
        s.frames.push_str(&line);
        s.frames.push('\n');
        s.pending = Some(Report::from_bytes(report).expect("request has a valid CRC"));
        Ok(())
    }

    fn get_feature(&mut self) -> io::Result<[u8; REPORT_LEN]> {
        let mut s = self.state.borrow_mut();
        s.frames.push_str("get\n");
        let mut r = s.pending.clone().expect("get without a set");
        if s.busy > 0 {
            s.busy -= 1;
            r.status = Status::Busy;
            return Ok(r.to_bytes());
        }
        r.status = Status::from(s.statuses.get(&(r.class, r.id)).copied().unwrap_or(2));
        if let Some(a) = s.answers.get(&(r.class, r.id)) {
            let asked = r.args;
            r.args = [0; 80];
            r.args[..a.len()].copy_from_slice(a);
            let keep = s.echo.get(&(r.class, r.id)).copied().unwrap_or(0);
            r.args[..keep].copy_from_slice(&asked[..keep]);
        }
        Ok(r.to_bytes())
    }

    fn link(&self) -> Link {
        self.link
    }
}

struct Script {
    state: Rc<RefCell<State>>,
}

impl Script {
    fn new() -> Self {
        Script {
            state: Rc::default(),
        }
    }

    fn transport(&self, link: Link) -> Scripted {
        Scripted {
            link,
            state: self.state.clone(),
        }
    }

    fn answer(&self, class: u8, id: u8, data: &[u8]) {
        self.state
            .borrow_mut()
            .answers
            .insert((class, id), data.to_vec());
    }

    /// The answers to `class/id` start with the request's first `n`
    /// argument bytes, as the devices name the button or key asked for.
    fn echo(&self, class: u8, id: u8, n: usize) {
        self.state.borrow_mut().echo.insert((class, id), n);
    }

    fn status(&self, class: u8, id: u8, status: u8) {
        self.state.borrow_mut().statuses.insert((class, id), status);
    }

    fn clear_status(&self) {
        self.state.borrow_mut().statuses.clear();
    }

    fn busy(&self, n: u32) {
        self.state.borrow_mut().busy = n;
    }

    /// Logs a step: its name, the frames it sent and whether it succeeded.
    /// Only success is logged, not the value: the frames are what this
    /// test pins down, and the unit tests check the decoding.
    fn step<T>(&self, name: &str, r: rzproto::Result<T>) {
        let mut s = self.state.borrow_mut();
        let frames = std::mem::take(&mut s.frames);
        let result = if r.is_ok() { "ok" } else { "err" };
        writeln!(s.log, "## {name}\n{frames}-> {result}").unwrap();
    }

    fn log(&self) -> String {
        self.state.borrow().log.clone()
    }
}

/// Answers read from the user's mouse (see device.rs's live readout test).
fn mouse_answers(s: &Script) {
    s.answer(0x00, 0x87, &[1, 3, 1, 0]);
    s.answer(0x00, 0x93, &[1, 2, 0, 0]);
    s.answer(0x00, 0x82, b"XX0000T00001234\0\0\0\0\0\0\0");
    s.answer(0x00, 0x86, &[0, 0x80, 0]);
    s.answer(0x00, 0x84, &[0, 0]);
    s.answer(0x00, 0xc0, &[1, 2]);
    s.answer(0x07, 0x80, &[0, 0x92]);
    s.answer(0x07, 0x84, &[0, 1]);
    s.answer(0x07, 0x81, &[0x4d]);
    s.answer(0x07, 0x83, &[0x01, 0x2c]);
    s.answer(
        0x04,
        0x86,
        &[
            1, 2, 2, 1, 0x06, 0x40, 0x06, 0x40, 0, 0, 2, 0x0c, 0x80, 0x0c, 0x80, 0, 0,
        ],
    );
    s.answer(0x0b, 0x83, &[0, 4, 1]);
    s.answer(0x0b, 0x8b, &[0, 4, 4, 0]);
    s.answer(0x0b, 0x85, &[0, 4, 0, 2, 1, 0, 0, 0, 0, 0]);
    s.answer(0x0b, 0x94, &[1, 1, 0xfb]);
    s.answer(0x0b, 0x90, &[1, 1]);
    s.answer(0x0b, 0x91, &[1, 2]);
    s.answer(0x02, 0x8c, &[1, 0x60, 1, 6, 1, 6, 0, 0, 0, 0]);
    s.echo(0x02, 0x8c, 2);
    s.answer(0x07, 0x95, &[2, 1, 3]);
    s.answer(0x07, 0x96, &[4]);
}

fn mouse_session(s: &Script, link: Link) {
    mouse_answers(s);
    let mut d = Device::new(s.transport(link));

    // Identity and power.
    s.step("firmware", d.firmware());
    s.step("dongle_firmware", d.dongle_firmware());
    s.step("serial", d.serial());
    s.step("edition", d.edition());
    s.step("device_mode", d.device_mode());
    s.step(
        "set_device_mode normal",
        d.set_device_mode(DeviceMode::Normal),
    );
    s.step(
        "set_device_mode driver",
        d.set_device_mode(DeviceMode::Driver),
    );
    s.step("battery", d.battery());
    s.step("sleep_timeout", d.sleep_timeout());
    s.step("set_sleep_timeout 300", d.set_sleep_timeout(300));
    s.step("set_sleep_timeout 900", d.set_sleep_timeout(900));
    s.step("set_sleep_timeout 30 (refused)", d.set_sleep_timeout(30));
    s.step("low_battery_threshold", d.low_battery_threshold());
    s.step(
        "set_low_battery_threshold 5",
        d.set_low_battery_threshold(5),
    );
    s.step(
        "set_low_battery_threshold 100",
        d.set_low_battery_threshold(100),
    );

    // Sensor.
    s.step("polling_rate", d.polling_rate());
    for hz in [125, 500, 1000, 2000, 4000, 8000] {
        s.step(&format!("set_polling_rate {hz}"), d.set_polling_rate(hz));
    }
    s.step("set_polling_rate 250 (refused)", d.set_polling_rate(250));
    s.step("dpi_stages", d.dpi_stages());
    s.step(
        "set_dpi_stages",
        d.set_dpi_stages(&DpiStages {
            active: 2,
            stages: vec![
                Dpi { x: 400, y: 400 },
                Dpi { x: 1234, y: 1234 },
                Dpi { x: 1600, y: 800 },
                Dpi { x: 100, y: 100 },
                Dpi { x: 50000, y: 50000 },
            ],
        }),
    );
    s.step("set_dpi 1600", d.set_dpi(Dpi { x: 1600, y: 1600 }));
    s.step("set_dpi 50 (refused)", d.set_dpi(Dpi { x: 50, y: 50 }));
    s.step("tracking asymmetric", d.tracking());
    s.answer(0x0b, 0x8b, &[0, 4, 1, 2]);
    s.step("tracking symmetric", d.tracking());
    s.answer(0x0b, 0x8b, &[0, 4, 2, 7]);
    s.step("tracking other", d.tracking());
    s.answer(0x0b, 0x83, &[0, 4, 0]);
    s.step("tracking disabled", d.tracking());
    for distance in 1..=3 {
        s.step(
            &format!("set_tracking symmetric {distance}"),
            d.set_tracking(Tracking::Symmetric { distance }),
        );
    }
    s.step(
        "set_tracking asymmetric",
        d.set_tracking(Tracking::Asymmetric {
            lift_off: 26,
            landing: 1,
        }),
    );
    s.step("set_tracking disabled", d.set_tracking(Tracking::Disabled));
    s.step("rotation", d.rotation());
    s.step(
        "set_rotation -44",
        d.set_rotation(Rotation {
            enabled: true,
            degrees: -44,
        }),
    );
    s.step(
        "set_rotation off",
        d.set_rotation(Rotation {
            enabled: false,
            degrees: 0,
        }),
    );
    s.step("dynamic_sensitivity", d.dynamic_sensitivity());
    s.answer(0x0b, 0x90, &[1, 0]);
    s.step("dynamic_sensitivity off", d.dynamic_sensitivity());
    for (name, mode) in DynamicSensitivity::NAMES {
        s.step(
            &format!("set_dynamic_sensitivity {name}"),
            d.set_dynamic_sensitivity(mode),
        );
    }

    // Buttons.
    s.step("button bottom", d.button(Button::BOTTOM, Layer::Normal));
    s.step(
        "button left hypershift",
        d.button(Button::LEFT, Layer::Hypershift),
    );
    let actions = [
        Action::Disabled,
        Action::Mouse(MouseButton::Left),
        Action::Mouse(MouseButton::WheelRight),
        Action::MouseTurbo {
            button: MouseButton::Back,
            rate: 15,
        },
        Action::DoubleClick,
        Action::Key {
            modifiers: 0x02,
            usage: 0x04,
        },
        Action::KeyTurbo {
            modifiers: 0,
            usage: 0x2c,
            rate: 20,
        },
        Action::Dpi(DpiAction::Up),
        Action::Dpi(DpiAction::Down),
        Action::Dpi(DpiAction::CycleUp),
        Action::Dpi(DpiAction::CycleDown),
        Action::Dpi(DpiAction::Clutch { x: 400, y: 800 }),
        Action::Media(0xe9),
        Action::Raw {
            fn_id: 7,
            data: vec![1],
        },
        Action::Profile(ProfileAction::Next),
    ];
    for (i, a) in actions.iter().enumerate() {
        let (button, layer) = if i % 2 == 0 {
            (Button::FORWARD, Layer::Normal)
        } else {
            (Button::WHEEL_DOWN, Layer::Hypershift)
        };
        s.step(&format!("set_button {a:?}"), d.set_button(button, layer, a));
    }

    // Dongle.
    s.step("dongle_leds", d.dongle_leds());
    s.step(
        "set_dongle_leds",
        d.set_dongle_leds([LedMode::Off, LedMode::DpiStage, LedMode::Other(7)]),
    );
    s.step("link_quality", d.link_quality());

    // Raw commands, as `rzctl raw` sends them.
    s.step("command 00/81", d.command(Command::new(0x00, 0x81, 2), &[]));
    s.step(
        "exchange 0f/04",
        d.exchange(Command::new(0x0f, 0x04, 3), &[1, 0, 0xff])
            .map(|r| r.status),
    );

    // Busy answers are polled again; failed statuses surface.
    s.busy(3);
    s.step("battery after busy", d.battery());
    s.status(0x07, 0x83, 5);
    s.step("sleep_timeout not supported", d.sleep_timeout());
    s.status(0x07, 0x83, 4);
    s.step("sleep_timeout timeout", d.sleep_timeout());
    s.clear_status();
}

fn keyboard_answers(s: &Script) {
    s.answer(0x00, 0x87, &[1, 2, 0, 3]);
    s.answer(0x00, 0x82, b"XX0000F00000001\0\0\0\0\0\0\0");
    s.answer(0x00, 0x86, &[6, 0, 0]);
    s.answer(0x00, 0x84, &[3, 0]);
    s.answer(0x07, 0x80, &[0, 0xcc]);
    s.answer(0x07, 0x84, &[0, 1]);
    s.answer(0x07, 0x88, &[0, 1]);
    s.answer(0x07, 0x83, &[0x03, 0x84]);
    s.answer(0x07, 0x8b, &[0, 1, 0x00, 0x3c, 0x14]);
    s.answer(0x07, 0x81, &[0x26]);
    s.answer(0x0f, 0x84, &[1, 0, 0x4d]);
    s.answer(0x0f, 0x82, &[1, 0, 4, 1, 0x28, 0, 0, 0]);
    s.answer(0x03, 0x80, &[0, 8, 1]);
    s.answer(0x05, 0x84, &[2]);
    s.answer(0x05, 0x81, &[3, 1, 2, 4]);
    s.answer(0x02, 0x8d, &[1, 34, 0, 2, 2, 0, 0x09]);
    s.echo(0x02, 0x8d, 3);
}

fn keyboard_session(s: &Script, link: Link) {
    keyboard_answers(s);
    let mut k = Keyboard::new(s.transport(link));

    s.step("firmware", k.firmware());
    s.step("serial", k.serial());
    s.step("layout", k.layout());
    s.step("device_mode", k.device_mode());
    s.step(
        "set_device_mode normal",
        k.set_device_mode(DeviceMode::Normal),
    );
    s.step("battery", k.battery());
    s.status(0x07, 0x84, 5);
    s.step("battery without charging status", k.battery());
    s.clear_status();
    s.step("sleep_minutes", k.sleep_minutes());
    s.answer(0x07, 0x88, &[0, 0]);
    s.step("sleep_minutes off", k.sleep_minutes());
    s.step("set_sleep_minutes 15", k.set_sleep_minutes(Some(15)));
    s.step("set_sleep_minutes 60", k.set_sleep_minutes(Some(60)));
    s.step("set_sleep_minutes off", k.set_sleep_minutes(None));
    s.step(
        "set_sleep_minutes 5 (refused)",
        k.set_sleep_minutes(Some(5)),
    );
    s.step("dim_minutes", k.dim_minutes());
    s.answer(0x07, 0x8b, &[0, 0, 0x00, 0x3c, 0x14]);
    s.step("dim_minutes off", k.dim_minutes());
    s.step("set_dim_minutes 2", k.set_dim_minutes(Some(2)));
    s.step("set_dim_minutes 15", k.set_dim_minutes(Some(15)));
    s.step("set_dim_minutes off", k.set_dim_minutes(None));
    s.step("low_battery_threshold", k.low_battery_threshold());
    s.step(
        "set_low_battery_threshold 5",
        k.set_low_battery_threshold(5),
    );
    s.step(
        "set_low_battery_threshold 24",
        k.set_low_battery_threshold(24),
    );

    // Lighting.
    s.step("brightness", k.brightness());
    for p in [0, 30, 100] {
        s.step(&format!("set_brightness {p}"), k.set_brightness(p));
    }
    s.step("effect", k.effect());
    let red = Rgb(0xff, 0, 0);
    let blue = Rgb(0, 0, 0xff);
    let effects = [
        Effect::Off,
        Effect::Static(red),
        Effect::Breathing(Colors::One(red)),
        Effect::Breathing(Colors::Two(red, blue)),
        Effect::Breathing(Colors::Random),
        Effect::Spectrum,
        Effect::Wave {
            direction: Direction::Left,
            speed: Speed::Slow,
        },
        Effect::Wave {
            direction: Direction::Right,
            speed: Speed::Fast,
        },
        Effect::Reactive {
            color: blue,
            speed: Speed::Medium,
        },
        Effect::Ripple(red),
        Effect::Starlight {
            colors: Colors::Two(red, blue),
            speed: Speed::Fast,
        },
        Effect::Wheel(Direction::Right),
        Effect::Other {
            id: 9,
            data: vec![1, 2, 3],
        },
        Effect::CustomFrame,
    ];
    for e in &effects {
        s.step(&format!("set_effect {e:?}"), k.set_effect(e));
    }

    // Game mode and LEDs.
    s.step("game_mode", k.game_mode());
    s.step("set_game_mode on", k.set_game_mode(true));
    s.step("set_game_mode off", k.set_game_mode(false));
    s.step("macro_led", k.macro_led());

    // Profiles.
    s.step("active_profile", k.active_profile());
    s.step("profiles", k.profiles());
    s.step("set_active_profile 4", k.set_active_profile(4));
    s.step("set_active_profile 3 (empty)", k.set_active_profile(3));

    // Keys.
    let f = Key::from_name("f").unwrap();
    let esc = Key::from_name("esc").unwrap();
    s.step("key f", k.key(1, f, Layer::Normal));
    s.step("key esc hypershift", k.key(4, esc, Layer::Hypershift));
    let actions = [
        Action::Disabled,
        Action::Key {
            modifiers: 0x01,
            usage: 0x06,
        },
        Action::Mouse(MouseButton::Middle),
        Action::Media(0xcd),
        Action::Profile(ProfileAction::Next),
        Action::Profile(ProfileAction::Previous),
        Action::Profile(ProfileAction::Select(3)),
        Action::Profile(ProfileAction::CycleUp),
        Action::Profile(ProfileAction::CycleDown),
        Action::Power(PowerAction::Power),
        Action::Power(PowerAction::Sleep),
        Action::Power(PowerAction::Wake),
        Action::Hypershift,
        Action::DoubleClick,
        Action::Dpi(DpiAction::Up),
    ];
    for (i, a) in actions.iter().enumerate() {
        let (profile, key, layer) = if i % 2 == 0 {
            (1, esc, Layer::Normal)
        } else {
            (2, f, Layer::Hypershift)
        };
        s.step(&format!("set_key {a:?}"), k.set_key(profile, key, layer, a));
    }

    // Raw commands through the underlying device.
    s.step(
        "device command 00/81",
        k.device().command(Command::new(0x00, 0x81, 2), &[]),
    );
}

fn session() -> String {
    let mut out = String::new();
    for (name, link) in [("wired", Link::Wired), ("wireless", Link::Wireless)] {
        let s = Script::new();
        mouse_session(&s, link);
        writeln!(out, "# mouse {name}\n{}", s.log()).unwrap();
        let s = Script::new();
        keyboard_session(&s, link);
        writeln!(out, "# keyboard {name}\n{}", s.log()).unwrap();
    }
    out
}

#[test]
fn verified_devices_send_the_golden_frames() {
    // Relative: cargo runs integration tests in the package directory. A
    // path baked in at compile time breaks when a test binary built in one
    // checkout is reused from a shared target dir by another.
    let path = "tests/golden/frames.txt";
    let got = session();
    if std::env::var_os("RZPROTO_BLESS").is_some() {
        let dir = std::path::Path::new(path).parent().unwrap();
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path)
        .expect("tests/golden/frames.txt is missing")
        .replace("\r\n", "\n");
    if got != want {
        // Point at the first difference rather than dumping both files.
        for (i, (g, w)) in got.lines().zip(want.lines()).enumerate() {
            assert_eq!(g, w, "golden frames differ at line {}", i + 1);
        }
        assert_eq!(
            got.lines().count(),
            want.lines().count(),
            "golden frames differ in length"
        );
    }
}
