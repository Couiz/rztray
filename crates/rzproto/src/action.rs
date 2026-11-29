//! Button and key assignments stored in the device (the mouse's `02/0c`
//! set, `02/8c` get; the keyboard's `02/0d`, `02/8d`).
//!
//! The payload after `[profile, button, layer]` is `[fn_id, len, data(5)]`.
//! Encodings come from Synapse's button mapping (the mouse's and the
//! keyboard's onboard-memory engine's, which share the fn ids).
//!
//! Controllers use the same command with fn id 16 and one data byte, the
//! firmware id of a controller input ([`PadInput`]). It is an
//! [`Action::Raw`] that prints and parses as `pad NAME`.

use std::fmt;
use std::str::FromStr;

use crate::keys;
use crate::Dpi;

/// Physical button ids on the Viper V4 Pro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button(pub u8);

impl Button {
    pub const LEFT: Button = Button(0x01);
    pub const RIGHT: Button = Button(0x02);
    pub const MIDDLE: Button = Button(0x03);
    pub const BACK: Button = Button(0x04);
    pub const FORWARD: Button = Button(0x05);
    pub const WHEEL_UP: Button = Button(0x09);
    pub const WHEEL_DOWN: Button = Button(0x0a);
    /// The DPI button under the mouse.
    pub const BOTTOM: Button = Button(0x60);

    pub const ALL: [(&'static str, Button); 8] = [
        ("left", Button::LEFT),
        ("right", Button::RIGHT),
        ("middle", Button::MIDDLE),
        ("back", Button::BACK),
        ("forward", Button::FORWARD),
        ("wheel-up", Button::WHEEL_UP),
        ("wheel-down", Button::WHEEL_DOWN),
        ("bottom", Button::BOTTOM),
    ];

    pub fn from_name(name: &str) -> Option<Button> {
        Button::ALL
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, b)| *b)
    }

    pub fn name(self) -> String {
        match Button::ALL.iter().find(|(_, b)| *b == self) {
            Some((n, _)) => n.to_string(),
            None => format!("0x{:02x}", self.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Normal = 0,
    Hypershift = 1,
}

/// Mouse button codes used as action data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left = 1,
    Right = 2,
    Middle = 3,
    Back = 4,
    Forward = 5,
    WheelUp = 9,
    WheelDown = 10,
    WheelLeft = 104,
    WheelRight = 105,
}

impl MouseButton {
    pub const ALL: [(&'static str, MouseButton); 9] = [
        ("left", MouseButton::Left),
        ("right", MouseButton::Right),
        ("middle", MouseButton::Middle),
        ("back", MouseButton::Back),
        ("forward", MouseButton::Forward),
        ("wheel-up", MouseButton::WheelUp),
        ("wheel-down", MouseButton::WheelDown),
        ("wheel-left", MouseButton::WheelLeft),
        ("wheel-right", MouseButton::WheelRight),
    ];

    pub fn from_code(code: u8) -> Option<MouseButton> {
        MouseButton::ALL
            .iter()
            .find(|(_, b)| *b as u8 == code)
            .map(|(_, b)| *b)
    }

    pub fn from_name(name: &str) -> Option<MouseButton> {
        MouseButton::ALL
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, b)| *b)
    }

    pub fn name(self) -> &'static str {
        MouseButton::ALL
            .iter()
            .find(|(_, b)| *b == self)
            .map(|(n, _)| *n)
            .unwrap()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiAction {
    Up,
    Down,
    CycleUp,
    CycleDown,
    /// Hold for this DPI ("sniper" / clutch).
    Clutch {
        x: u16,
        y: u16,
    },
}

/// Switching onboard profiles (keyboard, fn id 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileAction {
    Next,
    Previous,
    /// Switch to this slot (1..=4).
    Select(u8),
    CycleUp,
    CycleDown,
}

/// System power keys (keyboard, fn id 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Power,
    Sleep,
    Wake,
}

impl PowerAction {
    pub const ALL: [(&'static str, PowerAction); 3] = [
        ("power", PowerAction::Power),
        ("sleep", PowerAction::Sleep),
        ("wake", PowerAction::Wake),
    ];

    fn code(self) -> u8 {
        match self {
            PowerAction::Power => 129,
            PowerAction::Sleep => 130,
            PowerAction::Wake => 131,
        }
    }

    pub fn name(self) -> &'static str {
        PowerAction::ALL
            .iter()
            .find(|(_, p)| *p == self)
            .map(|(n, _)| *n)
            .unwrap()
    }
}

/// A controller input a controller button can be mapped to (fn id 16),
/// by its firmware id (docs/protocol.md section 3.6). The names are the Xbox
/// ones; the PlayStation names parse too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadInput(pub u8);

impl PadInput {
    pub const ALL: [(&'static str, PadInput); 35] = [
        ("m1", PadInput(16)),
        ("m2", PadInput(17)),
        ("m3", PadInput(18)),
        ("m4", PadInput(19)),
        ("m5", PadInput(20)),
        ("m6", PadInput(21)),
        ("a", PadInput(32)),
        ("b", PadInput(33)),
        ("x", PadInput(34)),
        ("y", PadInput(35)),
        ("lb", PadInput(36)),
        ("rb", PadInput(37)),
        ("lt", PadInput(38)),
        ("rt", PadInput(39)),
        ("l3", PadInput(40)),
        ("r3", PadInput(41)),
        ("dpad-up", PadInput(44)),
        ("dpad-down", PadInput(45)),
        ("dpad-left", PadInput(46)),
        ("dpad-right", PadInput(47)),
        ("view", PadInput(52)),
        ("menu", PadInput(53)),
        ("clutch-left", PadInput(55)),
        ("clutch-right", PadInput(56)),
        ("clutch", PadInput(58)),
        ("touchpad", PadInput(59)),
        ("share", PadInput(61)),
        ("ls-up", PadInput(128)),
        ("ls-down", PadInput(129)),
        ("ls-left", PadInput(130)),
        ("ls-right", PadInput(131)),
        ("rs-up", PadInput(132)),
        ("rs-down", PadInput(133)),
        ("rs-left", PadInput(134)),
        ("rs-right", PadInput(135)),
    ];

    /// PlayStation names of the same inputs.
    const ALIASES: [(&'static str, &'static str); 10] = [
        ("cross", "a"),
        ("circle", "b"),
        ("square", "x"),
        ("triangle", "y"),
        ("l1", "lb"),
        ("r1", "rb"),
        ("l2", "lt"),
        ("r2", "rt"),
        ("create", "view"),
        ("options", "menu"),
    ];

    pub fn from_name(name: &str) -> Option<PadInput> {
        let name = PadInput::ALIASES
            .iter()
            .find(|(a, _)| *a == name)
            .map_or(name, |(_, n)| n);
        PadInput::ALL
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, p)| *p)
    }

    pub fn name(self) -> Option<&'static str> {
        PadInput::ALL
            .iter()
            .find(|(_, p)| *p == self)
            .map(|(n, _)| *n)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Disabled,
    Mouse(MouseButton),
    /// Repeats the button `rate` times per second while held.
    MouseTurbo {
        button: MouseButton,
        rate: u16,
    },
    DoubleClick,
    /// A keyboard key. `modifiers` is the HID modifier bitmask, `usage` a HID
    /// keyboard usage id.
    Key {
        modifiers: u8,
        usage: u8,
    },
    KeyTurbo {
        modifiers: u8,
        usage: u8,
        rate: u16,
    },
    Dpi(DpiAction),
    /// A HID consumer-page usage (volume, media keys, ...).
    Media(u16),
    /// Keyboard only: switch onboard profiles.
    Profile(ProfileAction),
    /// Keyboard only: a system power key.
    Power(PowerAction),
    /// Keyboard only: hold for the Hypershift layer (what Fn does).
    Hypershift,
    /// Anything this crate does not model (macros, Windows shortcuts, ...).
    Raw {
        fn_id: u8,
        data: Vec<u8>,
    },
}

mod fn_id {
    pub const OFF: u8 = 0;
    pub const BUTTON: u8 = 1;
    pub const KEY: u8 = 2;
    pub const DPI: u8 = 6;
    pub const PROFILE: u8 = 7;
    pub const POWER: u8 = 9;
    pub const MEDIA: u8 = 10;
    pub const DOUBLE_CLICK: u8 = 11;
    pub const HYPERSHIFT: u8 = 12;
    pub const KEY_TURBO: u8 = 13;
    pub const BUTTON_TURBO: u8 = 14;
    pub const CONTROLLER: u8 = 16;
}

fn period_ms(rate: u16) -> u16 {
    1000 / rate.max(1)
}

fn rate_from_period(hi: u8, lo: u8) -> u16 {
    let ms = u16::from_be_bytes([hi, lo]).max(1);
    1000 / ms
}

impl Action {
    /// A controller button mapped to a controller input (fn id 16).
    pub fn pad(input: PadInput) -> Action {
        Action::Raw {
            fn_id: fn_id::CONTROLLER,
            data: vec![input.0],
        }
    }

    /// The controller input of a fn id 16 action.
    pub fn pad_input(&self) -> Option<PadInput> {
        match self {
            Action::Raw { fn_id, data } if *fn_id == fn_id::CONTROLLER && data.len() == 1 => {
                Some(PadInput(data[0]))
            }
            _ => None,
        }
    }

    /// `(fn_id, data)` as stored in the mouse.
    pub fn encode(&self) -> (u8, Vec<u8>) {
        match *self {
            Action::Disabled => (fn_id::OFF, vec![]),
            Action::Mouse(b) => (fn_id::BUTTON, vec![b as u8]),
            Action::MouseTurbo { button, rate } => {
                let [hi, lo] = period_ms(rate).to_be_bytes();
                (fn_id::BUTTON_TURBO, vec![button as u8, hi, lo])
            }
            Action::DoubleClick => (fn_id::DOUBLE_CLICK, vec![1]),
            Action::Key { modifiers, usage } => (fn_id::KEY, vec![modifiers, usage]),
            Action::KeyTurbo {
                modifiers,
                usage,
                rate,
            } => {
                let [hi, lo] = period_ms(rate).to_be_bytes();
                (fn_id::KEY_TURBO, vec![modifiers, usage, hi, lo])
            }
            Action::Dpi(d) => match d {
                DpiAction::Up => (fn_id::DPI, vec![1]),
                DpiAction::Down => (fn_id::DPI, vec![2]),
                DpiAction::CycleUp => (fn_id::DPI, vec![6]),
                DpiAction::CycleDown => (fn_id::DPI, vec![7]),
                DpiAction::Clutch { x, y } => {
                    let [xh, xl] = x.to_be_bytes();
                    let [yh, yl] = y.to_be_bytes();
                    (fn_id::DPI, vec![5, xh, xl, yh, yl])
                }
            },
            Action::Media(usage) => (fn_id::MEDIA, usage.to_be_bytes().to_vec()),
            Action::Profile(p) => match p {
                ProfileAction::Next => (fn_id::PROFILE, vec![1]),
                ProfileAction::Previous => (fn_id::PROFILE, vec![2]),
                ProfileAction::Select(id) => (fn_id::PROFILE, vec![3, id]),
                ProfileAction::CycleUp => (fn_id::PROFILE, vec![4]),
                ProfileAction::CycleDown => (fn_id::PROFILE, vec![5]),
            },
            Action::Power(p) => (fn_id::POWER, vec![p.code()]),
            Action::Hypershift => (fn_id::HYPERSHIFT, vec![1]),
            Action::Raw { fn_id, ref data } => (fn_id, data.clone()),
        }
    }

    pub fn decode(fn_id: u8, data: &[u8]) -> Action {
        let raw = || Action::Raw {
            fn_id,
            data: data.to_vec(),
        };
        match (fn_id, data) {
            (fn_id::OFF, _) => Action::Disabled,
            (fn_id::BUTTON, [b]) => MouseButton::from_code(*b).map_or_else(raw, Action::Mouse),
            (fn_id::BUTTON_TURBO, [b, hi, lo]) => match MouseButton::from_code(*b) {
                Some(button) => Action::MouseTurbo {
                    button,
                    rate: rate_from_period(*hi, *lo),
                },
                None => raw(),
            },
            (fn_id::DOUBLE_CLICK, _) => Action::DoubleClick,
            (fn_id::KEY, [m, u]) => Action::Key {
                modifiers: *m,
                usage: *u,
            },
            (fn_id::KEY_TURBO, [m, u, hi, lo]) => Action::KeyTurbo {
                modifiers: *m,
                usage: *u,
                rate: rate_from_period(*hi, *lo),
            },
            (fn_id::DPI, [1]) => Action::Dpi(DpiAction::Up),
            (fn_id::DPI, [2]) => Action::Dpi(DpiAction::Down),
            (fn_id::DPI, [6]) => Action::Dpi(DpiAction::CycleUp),
            (fn_id::DPI, [7]) => Action::Dpi(DpiAction::CycleDown),
            (fn_id::DPI, [5, xh, xl, yh, yl]) => Action::Dpi(DpiAction::Clutch {
                x: u16::from_be_bytes([*xh, *xl]),
                y: u16::from_be_bytes([*yh, *yl]),
            }),
            (fn_id::MEDIA, [hi, lo]) => Action::Media(u16::from_be_bytes([*hi, *lo])),
            (fn_id::PROFILE, [1]) => Action::Profile(ProfileAction::Next),
            (fn_id::PROFILE, [2]) => Action::Profile(ProfileAction::Previous),
            (fn_id::PROFILE, [3, id]) => Action::Profile(ProfileAction::Select(*id)),
            (fn_id::PROFILE, [4]) => Action::Profile(ProfileAction::CycleUp),
            (fn_id::PROFILE, [5]) => Action::Profile(ProfileAction::CycleDown),
            (fn_id::POWER, [c]) => PowerAction::ALL
                .iter()
                .find(|(_, p)| p.code() == *c)
                .map_or_else(raw, |(_, p)| Action::Power(*p)),
            (fn_id::HYPERSHIFT, _) => Action::Hypershift,
            _ => raw(),
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::Disabled => f.write_str("off"),
            Action::Mouse(b) => f.write_str(b.name()),
            Action::MouseTurbo { button, rate } => write!(f, "turbo {} {rate}", button.name()),
            Action::DoubleClick => f.write_str("double-click"),
            Action::Key { modifiers, usage } => {
                write!(f, "key {}", keys::format_combo(*modifiers, *usage))
            }
            Action::KeyTurbo {
                modifiers,
                usage,
                rate,
            } => {
                write!(
                    f,
                    "turbo-key {} {rate}",
                    keys::format_combo(*modifiers, *usage)
                )
            }
            Action::Dpi(DpiAction::Up) => f.write_str("dpi-up"),
            Action::Dpi(DpiAction::Down) => f.write_str("dpi-down"),
            Action::Dpi(DpiAction::CycleUp) => f.write_str("dpi-cycle-up"),
            Action::Dpi(DpiAction::CycleDown) => f.write_str("dpi-cycle-down"),
            Action::Dpi(DpiAction::Clutch { x, y }) if x == y => write!(f, "dpi-clutch {x}"),
            Action::Dpi(DpiAction::Clutch { x, y }) => write!(f, "dpi-clutch {x}x{y}"),
            Action::Media(u) => match keys::media_name(*u) {
                Some(n) => write!(f, "media {n}"),
                None => write!(f, "media 0x{u:04x}"),
            },
            Action::Profile(ProfileAction::Next) => f.write_str("profile-next"),
            Action::Profile(ProfileAction::Previous) => f.write_str("profile-previous"),
            Action::Profile(ProfileAction::Select(id)) => write!(f, "profile {id}"),
            Action::Profile(ProfileAction::CycleUp) => f.write_str("profile-cycle-up"),
            Action::Profile(ProfileAction::CycleDown) => f.write_str("profile-cycle-down"),
            Action::Power(p) => write!(f, "power {}", p.name()),
            Action::Hypershift => f.write_str("hypershift"),
            Action::Raw { fn_id, data } => match self.pad_input().and_then(|p| p.name()) {
                Some(name) => write!(f, "pad {name}"),
                None => write!(f, "raw fn={fn_id} data={data:02x?}"),
            },
        }
    }
}

/// Parses the syntax [`Display`](fmt::Display) prints, e.g. `key ctrl+c`,
/// `turbo left 10`, `dpi-clutch 400`, `media volume-up`, `back`.
impl FromStr for Action {
    type Err = String;

    fn from_str(s: &str) -> Result<Action, String> {
        let words: Vec<&str> = s.split_whitespace().collect();
        let arg = |i: usize| {
            words
                .get(i)
                .copied()
                .ok_or_else(|| "missing argument for the action".to_string())
        };
        let combo =
            |s: &str| keys::parse_combo(s).ok_or_else(|| format!("unknown key combination: {s}"));
        let button =
            |s: &str| MouseButton::from_name(s).ok_or_else(|| format!("unknown mouse button: {s}"));
        let rate = |s: &str| s.parse::<u16>().map_err(|_| format!("invalid rate: {s}"));
        let (action, used) = match *words.first().ok_or("empty action")? {
            "off" => (Action::Disabled, 1),
            "double-click" => (Action::DoubleClick, 1),
            "key" => {
                let (modifiers, usage) = combo(arg(1)?)?;
                (Action::Key { modifiers, usage }, 2)
            }
            "turbo" => (
                Action::MouseTurbo {
                    button: button(arg(1)?)?,
                    rate: rate(arg(2)?)?,
                },
                3,
            ),
            "turbo-key" => {
                let (modifiers, usage) = combo(arg(1)?)?;
                (
                    Action::KeyTurbo {
                        modifiers,
                        usage,
                        rate: rate(arg(2)?)?,
                    },
                    3,
                )
            }
            "dpi-up" => (Action::Dpi(DpiAction::Up), 1),
            "dpi-down" => (Action::Dpi(DpiAction::Down), 1),
            "dpi-cycle-up" => (Action::Dpi(DpiAction::CycleUp), 1),
            "dpi-cycle-down" => (Action::Dpi(DpiAction::CycleDown), 1),
            "dpi-clutch" => {
                let Dpi { x, y } = arg(1)?.parse()?;
                (Action::Dpi(DpiAction::Clutch { x, y }), 2)
            }
            "media" => {
                let name = arg(1)?;
                let usage =
                    keys::media_usage(name).ok_or_else(|| format!("unknown media key: {name}"))?;
                (Action::Media(usage), 2)
            }
            "profile-next" => (Action::Profile(ProfileAction::Next), 1),
            "profile-previous" => (Action::Profile(ProfileAction::Previous), 1),
            "profile-cycle-up" => (Action::Profile(ProfileAction::CycleUp), 1),
            "profile-cycle-down" => (Action::Profile(ProfileAction::CycleDown), 1),
            "profile" => {
                let id = arg(1)?;
                match id.parse::<u8>() {
                    Ok(n @ 1..=4) => (Action::Profile(ProfileAction::Select(n)), 2),
                    _ => return Err(format!("profile must be 1..4: {id}")),
                }
            }
            "power" => {
                let name = arg(1)?;
                let p = PowerAction::ALL
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, p)| *p)
                    .ok_or_else(|| format!("unknown power key: {name}"))?;
                (Action::Power(p), 2)
            }
            "hypershift" => (Action::Hypershift, 1),
            "pad" => {
                let name = arg(1)?;
                let input = PadInput::from_name(name)
                    .ok_or_else(|| format!("unknown controller input: {name}"))?;
                (Action::pad(input), 2)
            }
            other => (Action::Mouse(button(other)?), 1),
        };
        if let Some(extra) = words.get(used) {
            return Err(format!("unexpected argument: {extra}"));
        }
        Ok(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_captured_bytes() {
        // Synapse: Forward -> F, `02/0c 01 05 00 02 02 00 09`.
        assert_eq!(
            Action::Key {
                modifiers: 0,
                usage: 0x09
            }
            .encode(),
            (2, vec![0, 0x09])
        );
        // Device default for the bottom button: DPI cycle up.
        assert_eq!(Action::decode(6, &[6]), Action::Dpi(DpiAction::CycleUp));
        assert_eq!(Action::decode(1, &[1]), Action::Mouse(MouseButton::Left));
    }

    #[test]
    fn round_trips() {
        let actions = [
            Action::Disabled,
            Action::Mouse(MouseButton::Back),
            Action::MouseTurbo {
                button: MouseButton::Left,
                rate: 10,
            },
            Action::DoubleClick,
            Action::Key {
                modifiers: 0x05,
                usage: 0x06,
            },
            Action::KeyTurbo {
                modifiers: 0,
                usage: 0x2c,
                rate: 20,
            },
            Action::Dpi(DpiAction::Clutch { x: 400, y: 400 }),
            Action::Media(0x00e9),
            Action::Profile(ProfileAction::Select(3)),
            Action::Profile(ProfileAction::CycleDown),
            Action::Power(PowerAction::Sleep),
            Action::Hypershift,
        ];
        for a in actions {
            let (id, data) = a.encode();
            assert_eq!(Action::decode(id, &data), a);
        }
    }

    #[test]
    fn parses_what_display_prints() {
        for text in [
            "off",
            "back",
            "double-click",
            "key ctrl+shift+t",
            "turbo left 10",
            "turbo-key space 20",
            "dpi-cycle-up",
            "dpi-clutch 400",
            "dpi-clutch 400x800",
            "media volume-up",
            "profile-cycle-up",
            "profile 2",
            "power sleep",
            "hypershift",
            "pad a",
            "pad dpad-left",
            "pad rs-right",
        ] {
            let action: Action = text.parse().unwrap();
            assert_eq!(action.to_string(), text);
        }
    }

    #[test]
    fn rejects_bad_actions() {
        for text in [
            "",
            "key ctrl+nope",
            "back extra",
            "turbo left",
            "profile 5",
            "power off",
            "pad",
            "pad start",
            "pad a b",
        ] {
            assert!(text.parse::<Action>().is_err(), "{text}");
        }
    }

    #[test]
    fn parses_dpi() {
        assert_eq!("1600".parse(), Ok(Dpi { x: 1600, y: 1600 }));
        assert_eq!("800x400".parse(), Ok(Dpi { x: 800, y: 400 }));
        assert!("fast".parse::<Dpi>().is_err());
    }

    #[test]
    fn controller_inputs() {
        // A controller button mapped to Cross: fn 16, the firmware id.
        let a: Action = "pad cross".parse().unwrap();
        assert_eq!(a.encode(), (16, vec![32]));
        assert_eq!(a.to_string(), "pad a");
        assert_eq!(Action::decode(16, &[32]), a);
        assert_eq!(a.pad_input(), Some(PadInput(32)));
        for (name, p) in PadInput::ALL {
            assert_eq!(PadInput::from_name(name), Some(p));
            assert_eq!(Action::pad(p).to_string(), format!("pad {name}"));
        }
        // An id we do not name stays raw.
        assert_eq!(Action::decode(16, &[99]).to_string(), "raw fn=16 data=[63]");
        assert_eq!(Action::Mouse(MouseButton::Left).pad_input(), None);
    }
}
