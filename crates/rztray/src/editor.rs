//! Splits a button or key action into a type and a value text and joins
//! them back, for the button and key editors in the settings window. Plain
//! logic, tested on any host.

use rzproto::{Action, Button, DpiAction, MouseButton, ProfileAction};

/// Action types, by index; their names are `i18n::Strings::types`.
pub const TYPE_COUNT: usize = 11;
pub const MOUSE: usize = 0;
pub const KEY: usize = 1;
pub const MEDIA: usize = 2;
pub const DPI: usize = 3;
pub const DOUBLE_CLICK: usize = 4;
pub const MOUSE_TURBO: usize = 5;
pub const KEY_TURBO: usize = 6;
pub const DISABLED: usize = 7;
pub const PROFILE: usize = 8;
pub const POWER: usize = 9;
pub const HYPERSHIFT: usize = 10;

/// The types the mouse's button editor offers, in order.
pub const MOUSE_TYPES: [usize; 8] = [
    MOUSE,
    KEY,
    MEDIA,
    DPI,
    DOUBLE_CLICK,
    MOUSE_TURBO,
    KEY_TURBO,
    DISABLED,
];
/// The types the keyboard's key editor offers: no DPI, and the keyboard's
/// own profile, power and Hypershift keys.
pub const KEYBOARD_TYPES: [usize; 10] = [
    KEY,
    KEY_TURBO,
    MEDIA,
    MOUSE,
    MOUSE_TURBO,
    DOUBLE_CLICK,
    PROFILE,
    POWER,
    HYPERSHIFT,
    DISABLED,
];

/// Physical buttons in list order; their names are `i18n::Strings::buttons`.
pub const BUTTONS: [Button; 8] = [
    Button::LEFT,
    Button::RIGHT,
    Button::MIDDLE,
    Button::BACK,
    Button::FORWARD,
    Button::WHEEL_UP,
    Button::WHEEL_DOWN,
    Button::BOTTOM,
];

/// Why a button change needs a yes first, see [`click_warning`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClickWarning {
    /// No button would left-click or right-click any more.
    NoClick,
    /// The left button would stop left-clicking.
    LeftButton,
}

/// What the mouse ships with.
pub fn default_action(button: Button) -> Action {
    match button {
        Button::LEFT => Action::Mouse(MouseButton::Left),
        Button::RIGHT => Action::Mouse(MouseButton::Right),
        Button::MIDDLE => Action::Mouse(MouseButton::Middle),
        Button::BACK => Action::Mouse(MouseButton::Back),
        Button::FORWARD => Action::Mouse(MouseButton::Forward),
        Button::WHEEL_UP => Action::Mouse(MouseButton::WheelUp),
        Button::WHEEL_DOWN => Action::Mouse(MouseButton::WheelDown),
        _ => Action::Dpi(DpiAction::CycleUp),
    }
}

/// The editor's type index and value text. `None` for actions the editor
/// cannot build (macros and other raw functions).
pub fn split(action: &Action) -> (Option<usize>, String) {
    let text = action.to_string();
    let rest = |prefix: &str| text.strip_prefix(prefix).unwrap_or(&text).to_string();
    match action {
        Action::Mouse(b) => (Some(MOUSE), b.name().to_string()),
        Action::Key { .. } => (Some(KEY), rest("key ")),
        Action::Media(_) => (Some(MEDIA), rest("media ")),
        Action::Dpi(_) => (Some(DPI), rest("dpi-")),
        Action::DoubleClick => (Some(DOUBLE_CLICK), String::new()),
        Action::MouseTurbo { .. } => (Some(MOUSE_TURBO), rest("turbo ")),
        Action::KeyTurbo { .. } => (Some(KEY_TURBO), rest("turbo-key ")),
        Action::Disabled => (Some(DISABLED), String::new()),
        Action::Profile(ProfileAction::Select(n)) => (Some(PROFILE), n.to_string()),
        Action::Profile(_) => (Some(PROFILE), rest("profile-")),
        Action::Power(p) => (Some(POWER), p.name().to_string()),
        Action::Hypershift => (Some(HYPERSHIFT), String::new()),
        Action::Raw { .. } => (None, text),
    }
}

/// Builds an action from the editor fields.
pub fn join(kind: usize, value: &str) -> Result<Action, String> {
    let value = value.trim();
    let text = match kind {
        MOUSE => {
            return MouseButton::from_name(value)
                .map(Action::Mouse)
                .ok_or_else(|| format!("unknown mouse button: {value}"));
        }
        KEY => format!("key {value}"),
        MEDIA => format!("media {value}"),
        DPI => format!("dpi-{value}"),
        DOUBLE_CLICK => return Ok(Action::DoubleClick),
        MOUSE_TURBO => format!("turbo {value}"),
        KEY_TURBO => format!("turbo-key {value}"),
        DISABLED => return Ok(Action::Disabled),
        PROFILE if value.parse::<u8>().is_ok() => format!("profile {value}"),
        PROFILE => format!("profile-{value}"),
        POWER => format!("power {value}"),
        HYPERSHIFT => return Ok(Action::Hypershift),
        _ => return Err("pick an action type".into()),
    };
    text.parse()
}

/// A key or key-turbo action from a combination the user typed, like `f13`
/// or `ctrl + shift + f13`: the way to assign keys the keyboard lacks.
/// Key turbo takes `rate`.
pub fn typed_key(kind: usize, text: &str, rate: u16) -> Result<Action, String> {
    let combo: String = text.split_whitespace().collect();
    match join(KEY, &combo)? {
        Action::Key { modifiers, usage } if kind == KEY_TURBO => Ok(Action::KeyTurbo {
            modifiers,
            usage,
            rate,
        }),
        a => Ok(a),
    }
}

/// The value put in the editor when the user switches to this type.
pub fn initial_value(kind: usize) -> &'static str {
    match kind {
        MEDIA => "play-pause",
        DPI => "cycle-up",
        PROFILE => "cycle-up",
        POWER => "sleep",
        // Mouse, mouse turbo and the key types are built by `switch_to`.
        _ => "",
    }
}

/// The rate a key turbo starts with.
pub const KEY_TURBO_RATE: u16 = 20;
/// The rate a mouse turbo starts with.
pub const MOUSE_TURBO_RATE: u16 = 10;

/// `current` switched to action type `kind` on a button or key whose own
/// action is `home`, keeping what carries over: the keys between key and key
/// turbo, the button between mouse and mouse turbo. A mouse type from
/// anything else starts as the button's own click (Right stays a right
/// click), other switches from [`initial_value`]. `None` for a key or key
/// turbo from any other type: its keys are captured instead, so nothing is
/// written before they are known.
pub fn switch_to(current: &Action, kind: usize, home: &Action) -> Option<Action> {
    let own = match home {
        Action::Mouse(b) => *b,
        _ => MouseButton::Left,
    };
    let carried = match (current, kind) {
        (Action::Key { modifiers, usage }, KEY_TURBO) => Action::KeyTurbo {
            modifiers: *modifiers,
            usage: *usage,
            rate: KEY_TURBO_RATE,
        },
        (
            Action::KeyTurbo {
                modifiers, usage, ..
            },
            KEY,
        ) => Action::Key {
            modifiers: *modifiers,
            usage: *usage,
        },
        (Action::Mouse(button), MOUSE_TURBO) => Action::MouseTurbo {
            button: *button,
            rate: MOUSE_TURBO_RATE,
        },
        (Action::MouseTurbo { button, .. }, MOUSE) => Action::Mouse(*button),
        (_, MOUSE) => Action::Mouse(own),
        (_, MOUSE_TURBO) => Action::MouseTurbo {
            button: own,
            rate: MOUSE_TURBO_RATE,
        },
        (_, KEY | KEY_TURBO) => return None,
        _ => return join(kind, initial_value(kind)).ok(),
    };
    Some(carried)
}

/// Why setting Normal-layer button `index` to `action` needs a yes first:
/// the left button, which still left-clicks, would stop, or no button
/// left-clicks or right-clicks
/// any more (the right button is the way back when the left one is
/// changed). `normal` holds the Normal layer's actions in [`BUTTONS`] order.
pub fn click_warning(normal: &[Action], index: usize, action: &Action) -> Option<ClickWarning> {
    if normal.get(index) == Some(action) {
        return None;
    }
    let clicks = |a: &Action| {
        matches!(
            a,
            Action::Mouse(MouseButton::Left) | Action::Mouse(MouseButton::Right)
        )
    };
    let any_click = normal
        .iter()
        .enumerate()
        .any(|(i, a)| clicks(if i == index { action } else { a }));
    if !any_click {
        Some(ClickWarning::NoClick)
    } else if index == 0
        && normal.first() == Some(&Action::Mouse(MouseButton::Left))
        && *action != Action::Mouse(MouseButton::Left)
    {
        Some(ClickWarning::LeftButton)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_join_round_trip() {
        let actions = [
            Action::Mouse(MouseButton::Back),
            Action::Key {
                modifiers: 0x01,
                usage: 0x06,
            },
            Action::Media(0x00e9),
            Action::Dpi(DpiAction::CycleUp),
            Action::Dpi(DpiAction::Clutch { x: 400, y: 400 }),
            Action::DoubleClick,
            Action::MouseTurbo {
                button: MouseButton::Left,
                rate: 10,
            },
            Action::KeyTurbo {
                modifiers: 0,
                usage: 0x2c,
                rate: 20,
            },
            Action::Disabled,
            Action::Profile(ProfileAction::CycleDown),
            Action::Profile(ProfileAction::Select(3)),
            Action::Power(rzproto::PowerAction::Wake),
            Action::Hypershift,
        ];
        for a in actions {
            let (kind, value) = split(&a);
            assert_eq!(join(kind.unwrap(), &value).unwrap(), a, "{a}");
        }
    }

    #[test]
    fn initial_values_are_valid() {
        for kind in 0..TYPE_COUNT {
            if ![MOUSE, KEY, MOUSE_TURBO, KEY_TURBO].contains(&kind) {
                assert!(join(kind, initial_value(kind)).is_ok(), "{kind}");
            }
        }
    }

    #[test]
    fn typed_keys() {
        assert_eq!(
            typed_key(KEY, "f13", 20),
            Ok(Action::Key {
                modifiers: 0,
                usage: 0x68
            })
        );
        assert_eq!(
            typed_key(KEY_TURBO, " Ctrl + Shift + F24 ", 15),
            Ok(Action::KeyTurbo {
                modifiers: 0x03,
                usage: 0x73,
                rate: 15
            })
        );
        assert!(typed_key(KEY, "ctrl+", 20).is_err());
        assert!(typed_key(KEY, "f25", 20).is_err());
        assert!(typed_key(KEY, "", 20).is_err());
    }

    #[test]
    fn switching_type_keeps_what_carries_over() {
        let (m, u) = (0x05, 0x68);
        let key = Action::Key {
            modifiers: m,
            usage: u,
        };
        let key_turbo = |rate| Action::KeyTurbo {
            modifiers: m,
            usage: u,
            rate,
        };
        assert_eq!(
            switch_to(&key, KEY_TURBO, &default_action(Button::LEFT)),
            Some(key_turbo(KEY_TURBO_RATE))
        );
        assert_eq!(
            switch_to(&key_turbo(35), KEY, &default_action(Button::LEFT)),
            Some(key.clone())
        );
        let back = Action::Mouse(MouseButton::Back);
        assert_eq!(
            switch_to(&back, MOUSE_TURBO, &default_action(Button::BACK)),
            Some(Action::MouseTurbo {
                button: MouseButton::Back,
                rate: MOUSE_TURBO_RATE,
            })
        );
        assert_eq!(
            switch_to(
                &Action::MouseTurbo {
                    button: MouseButton::Back,
                    rate: 3
                },
                MOUSE,
                &default_action(Button::BACK)
            ),
            Some(back.clone())
        );
        // Nothing to carry over: the type's initial value.
        assert_eq!(
            switch_to(&back, MEDIA, &default_action(Button::BACK)),
            join(MEDIA, initial_value(MEDIA)).ok()
        );
        // Keys are captured, not made up.
        assert_eq!(
            switch_to(&Action::Disabled, KEY_TURBO, &default_action(Button::LEFT)),
            None
        );
        // A mouse type starts as the button's own click.
        assert_eq!(
            switch_to(&key, MOUSE, &default_action(Button::RIGHT)),
            Some(Action::Mouse(MouseButton::Right))
        );
        assert_eq!(
            switch_to(
                &Action::Disabled,
                MOUSE_TURBO,
                &default_action(Button::BOTTOM)
            ),
            Some(Action::MouseTurbo {
                button: MouseButton::Left,
                rate: MOUSE_TURBO_RATE
            })
        );
        assert_eq!(
            switch_to(&key, MOUSE, &default_action(Button::LEFT)),
            Some(Action::Mouse(MouseButton::Left))
        );
        // A key from another type is captured, not made up.
        assert_eq!(switch_to(&back, KEY, &default_action(Button::BACK)), None);
        assert_eq!(
            switch_to(&key, DISABLED, &default_action(Button::LEFT)),
            Some(Action::Disabled)
        );
    }

    #[test]
    fn click_warnings() {
        let normal: Vec<Action> = BUTTONS.iter().map(|b| default_action(*b)).collect();
        let left = Action::Mouse(MouseButton::Left);
        let right = Action::Mouse(MouseButton::Right);
        assert_eq!(click_warning(&normal, 0, &left), None, "unchanged");
        assert_eq!(click_warning(&normal, 3, &Action::Disabled), None);
        let w = click_warning(&normal, 0, &Action::Disabled);
        assert_eq!(w, Some(ClickWarning::LeftButton));
        // Right still clicks somewhere else: only the left-button warning.
        assert_eq!(click_warning(&normal, 1, &Action::Disabled), None);
        let mut swapped = normal.clone();
        swapped[0] = right.clone();
        swapped[1] = Action::Disabled;
        // Removing the last click anywhere warns, on any button.
        let w = click_warning(&swapped, 0, &Action::Disabled);
        assert_eq!(w, Some(ClickWarning::NoClick));
        let mut only_back = normal.clone();
        only_back[0] = Action::Disabled;
        only_back[1] = Action::Disabled;
        only_back[3] = left.clone();
        assert!(click_warning(&only_back, 3, &Action::DoubleClick).is_some());
        // A click moved to another button is fine.
        assert_eq!(click_warning(&only_back, 4, &right), None);
        // Setting the left button back never asks.
        assert_eq!(click_warning(&swapped, 0, &left), None);
        // A left button that already doesn't click doesn't ask again.
        let mut remapped = normal.clone();
        remapped[0] = Action::Disabled;
        assert_eq!(click_warning(&remapped, 0, &Action::DoubleClick), None);
    }

    #[test]
    fn rejects_bad_values() {
        assert!(join(MOUSE, "thumb").is_err());
        assert!(join(KEY, "ctrl+").is_err());
        assert!(join(DPI, "sideways").is_err());
    }
}
