//! Hardware lighting effects (`0f/02` set, `0f/82` get), as Synapse's
//! product 602 app and openrazer's extended-matrix commands encode them.
//!
//! The payload after `[storage, region]` is
//! `[effect, flags, rate, colour count, rgb...]`.

use std::fmt;
use std::str::FromStr;

use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

impl Rgb {
    /// Each channel times `percent` / 100, rounded up: how Synapse dims
    /// the colours of devices without a stored brightness. Above 100 %
    /// counts as 100 %.
    pub fn scaled(self, percent: u8) -> Rgb {
        let p = percent.min(100) as u32;
        let f = |c: u8| (c as u32 * p).div_ceil(100) as u8;
        Rgb(f(self.0), f(self.1), f(self.2))
    }
}

/// Parses `ff8000` or `#ff8000`.
impl FromStr for Rgb {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Rgb, String> {
        let hex = s.trim().trim_start_matches('#');
        let bad = || format!("invalid colour (want rrggbb): {s}");
        if hex.len() != 6 || !hex.is_ascii() {
            return Err(bad());
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
        Ok(Rgb(byte(0)?, byte(2)?, byte(4)?))
    }
}

/// Colours for breathing and starlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colors {
    One(Rgb),
    Two(Rgb, Rgb),
    Random,
}

impl Colors {
    fn flags(self) -> u8 {
        match self {
            Colors::One(_) => 1,
            Colors::Two(..) => 2,
            Colors::Random => 3,
        }
    }

    fn rgb(self) -> Vec<Rgb> {
        match self {
            Colors::One(a) => vec![a],
            Colors::Two(a, b) => vec![a, b],
            Colors::Random => vec![],
        }
    }

    fn scaled(self, percent: u8) -> Colors {
        match self {
            Colors::One(a) => Colors::One(a.scaled(percent)),
            Colors::Two(a, b) => Colors::Two(a.scaled(percent), b.scaled(percent)),
            Colors::Random => Colors::Random,
        }
    }

    fn decode(flags: u8, colors: &[Rgb]) -> Colors {
        match (flags, colors) {
            // Random shows no colour: whatever follows is not one of its
            // colours, so a cut or contradictory answer cannot read as a
            // one- or two-colour effect.
            (3, _) => Colors::Random,
            (1, [a, ..]) => Colors::One(*a),
            (2, [a, b, ..]) => Colors::Two(*a, *b),
            (_, [a, b, ..]) => Colors::Two(*a, *b),
            (_, [a]) => Colors::One(*a),
            _ => Colors::Random,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
}

impl Direction {
    // Synapse swaps the UI's value: the device's 2 runs to the left.
    fn code(self) -> u8 {
        match self {
            Direction::Right => 1,
            Direction::Left => 2,
        }
    }

    fn from_code(c: u8) -> Direction {
        if c == 2 {
            Direction::Left
        } else {
            Direction::Right
        }
    }
}

/// Three speeds, as Synapse offers them. Each effect turns them into its
/// own rate byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Slow,
    Medium,
    Fast,
}

impl Speed {
    pub const ALL: [(&'static str, Speed); 3] = [
        ("slow", Speed::Slow),
        ("medium", Speed::Medium),
        ("fast", Speed::Fast),
    ];

    pub fn name(self) -> &'static str {
        Speed::ALL
            .iter()
            .find(|(_, s)| *s == self)
            .map(|(n, _)| *n)
            .unwrap()
    }

    /// Wave: the frame period, lower is faster (75, 40, 15).
    fn wave_rate(self) -> u8 {
        match self {
            Speed::Slow => 75,
            Speed::Medium => 40,
            Speed::Fast => 15,
        }
    }

    fn from_wave_rate(r: u8) -> Speed {
        match r {
            0..=27 => Speed::Fast,
            28..=57 => Speed::Medium,
            _ => Speed::Slow,
        }
    }

    /// Reactive and starlight: how long a key stays lit, 3 the longest.
    fn fade_rate(self) -> u8 {
        match self {
            Speed::Slow => 3,
            Speed::Medium => 2,
            Speed::Fast => 1,
        }
    }

    fn from_fade_rate(r: u8) -> Speed {
        match r {
            0 | 1 => Speed::Fast,
            2 => Speed::Medium,
            _ => Speed::Slow,
        }
    }
}

/// Ripple's and wheel's rate byte, as Synapse sends it: it offers no
/// speed for them.
const FIXED_RATE: u8 = 0x28;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Off,
    Static(Rgb),
    Breathing(Colors),
    Spectrum,
    Wave {
        direction: Direction,
        speed: Speed,
    },
    /// Keys light up when pressed and fade.
    Reactive {
        color: Rgb,
        speed: Speed,
    },
    Ripple(Rgb),
    Starlight {
        colors: Colors,
        speed: Speed,
    },
    /// A colour wheel turning in `direction`, at Synapse's one speed.
    Wheel(Direction),
    /// Frames sent by a program (Synapse's lighting engine).
    CustomFrame,
    /// An effect this crate does not model, with its raw bytes.
    Other {
        id: u8,
        data: Vec<u8>,
    },
}

mod id {
    pub const OFF: u8 = 0;
    pub const STATIC: u8 = 1;
    pub const BREATHING: u8 = 2;
    pub const SPECTRUM: u8 = 3;
    pub const WAVE: u8 = 4;
    pub const REACTIVE: u8 = 5;
    pub const RIPPLE: u8 = 6;
    pub const STARLIGHT: u8 = 7;
    pub const CUSTOM: u8 = 8;
    pub const WHEEL: u8 = 12;
}

/// The effect names rzctl takes, in the order a picker shows them.
pub const EFFECT_NAMES: [&str; 9] = [
    "off",
    "static",
    "breathing",
    "spectrum",
    "wave",
    "reactive",
    "ripple",
    "starlight",
    "wheel",
];

impl Effect {
    /// `[effect, flags, rate, count, rgb...]`.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let with = |id: u8, flags: u8, rate: u8, colors: &[Rgb]| {
            let mut v = vec![id, flags, rate, colors.len() as u8];
            for c in colors {
                v.extend_from_slice(&[c.0, c.1, c.2]);
            }
            v
        };
        Ok(match self {
            Effect::Off => with(id::OFF, 0, 0, &[]),
            Effect::Static(c) => with(id::STATIC, 0, 0, &[*c]),
            Effect::Breathing(c) => with(id::BREATHING, c.flags(), 0, &c.rgb()),
            Effect::Spectrum => with(id::SPECTRUM, 0, 0, &[]),
            Effect::Wave { direction, speed } => {
                with(id::WAVE, direction.code(), speed.wave_rate(), &[])
            }
            Effect::Reactive { color, speed } => {
                with(id::REACTIVE, 0, speed.fade_rate(), &[*color])
            }
            Effect::Ripple(c) => with(id::RIPPLE, 0, FIXED_RATE, &[*c]),
            Effect::Starlight { colors, speed } => with(
                id::STARLIGHT,
                colors.flags(),
                speed.fade_rate(),
                &colors.rgb(),
            ),
            Effect::Wheel(direction) => with(id::WHEEL, direction.code(), FIXED_RATE, &[]),
            Effect::CustomFrame => {
                return Err(Error::InvalidArgument(
                    "custom frames come from a program, not a stored effect".into(),
                ))
            }
            Effect::Other { id, data } => {
                let mut v = vec![*id];
                v.extend_from_slice(data);
                v
            }
        })
    }

    /// Decodes `[effect, flags, rate, count, rgb...]`. `None` when `d`
    /// lacks bytes the effect needs: the header, or a colour the effect
    /// shows (a missing colour is never filled in, so a cut answer cannot
    /// read as a plausible effect). Colourless effects need the header
    /// only, whatever their count says.
    pub fn decode(d: &[u8]) -> Option<Effect> {
        let [effect, flags, rate, count, ..] = *d else {
            return None;
        };
        let count = usize::from(count);
        let present = (d.len() - 4) / 3;
        let colors: Vec<Rgb> = d[4..]
            .as_chunks::<3>()
            .0
            .iter()
            .take(count)
            .map(|c| Rgb(c[0], c[1], c[2]))
            .collect();
        // The colours the effect shows.
        let need = match effect {
            id::OFF | id::SPECTRUM | id::WAVE | id::WHEEL | id::CUSTOM => 0,
            id::STATIC | id::REACTIVE | id::RIPPLE => 1,
            id::BREATHING | id::STARLIGHT => match flags {
                1 => 1,
                2 => 2,
                3 => 0,
                _ => count.min(2),
            },
            // Not modelled: its raw bytes, all of them.
            _ => count,
        };
        if count < need || present < need {
            return None;
        }
        let first = colors.first().copied().unwrap_or(Rgb(0, 0, 0));
        Some(match effect {
            id::OFF => Effect::Off,
            id::STATIC => Effect::Static(first),
            id::BREATHING => Effect::Breathing(Colors::decode(flags, &colors)),
            id::SPECTRUM => Effect::Spectrum,
            id::WAVE => Effect::Wave {
                direction: Direction::from_code(flags),
                speed: Speed::from_wave_rate(rate),
            },
            id::REACTIVE => Effect::Reactive {
                color: first,
                speed: Speed::from_fade_rate(rate),
            },
            id::RIPPLE => Effect::Ripple(first),
            id::STARLIGHT => Effect::Starlight {
                colors: Colors::decode(flags, &colors),
                speed: Speed::from_fade_rate(rate),
            },
            id::WHEEL => Effect::Wheel(Direction::from_code(flags)),
            id::CUSTOM => Effect::CustomFrame,
            _ => Effect::Other {
                id: effect,
                data: d[1..4 + 3 * count].to_vec(),
            },
        })
    }

    /// The effect id on the wire, the first byte of [`encode`](Self::encode)
    /// (and the bit [`crate::catalog::EffectMask`] gives it).
    pub fn id(&self) -> u8 {
        match self {
            Effect::Off => id::OFF,
            Effect::Static(_) => id::STATIC,
            Effect::Breathing(_) => id::BREATHING,
            Effect::Spectrum => id::SPECTRUM,
            Effect::Wave { .. } => id::WAVE,
            Effect::Reactive { .. } => id::REACTIVE,
            Effect::Ripple(_) => id::RIPPLE,
            Effect::Starlight { .. } => id::STARLIGHT,
            Effect::Wheel(_) => id::WHEEL,
            Effect::CustomFrame => id::CUSTOM,
            Effect::Other { id, .. } => *id,
        }
    }

    /// The same effect with its colours dimmed to `percent` (see
    /// [`Rgb::scaled`]), for devices whose brightness the host applies.
    /// Random colours, effects without colours and unknown effects stay
    /// as they are.
    pub fn scaled(&self, percent: u8) -> Effect {
        match self {
            Effect::Static(c) => Effect::Static(c.scaled(percent)),
            Effect::Breathing(c) => Effect::Breathing(c.scaled(percent)),
            Effect::Reactive { color, speed } => Effect::Reactive {
                color: color.scaled(percent),
                speed: *speed,
            },
            Effect::Ripple(c) => Effect::Ripple(c.scaled(percent)),
            Effect::Starlight { colors, speed } => Effect::Starlight {
                colors: colors.scaled(percent),
                speed: *speed,
            },
            other => other.clone(),
        }
    }

    /// Its name in [`EFFECT_NAMES`], or `None` for custom and unknown ones.
    pub fn name(&self) -> Option<&'static str> {
        Some(match self {
            Effect::Off => "off",
            Effect::Static(_) => "static",
            Effect::Breathing(_) => "breathing",
            Effect::Spectrum => "spectrum",
            Effect::Wave { .. } => "wave",
            Effect::Reactive { .. } => "reactive",
            Effect::Ripple(_) => "ripple",
            Effect::Starlight { .. } => "starlight",
            Effect::Wheel(_) => "wheel",
            Effect::CustomFrame | Effect::Other { .. } => return None,
        })
    }

    /// The effect `name` with defaults Synapse uses, keeping `like`'s
    /// colours and speed where they fit.
    pub fn named(name: &str, like: &Effect) -> Option<Effect> {
        let (color, second, speed, direction) = like.parts();
        Some(match name {
            "off" => Effect::Off,
            "static" => Effect::Static(color),
            "breathing" => Effect::Breathing(match second {
                Some(b) => Colors::Two(color, b),
                None => Colors::One(color),
            }),
            "spectrum" => Effect::Spectrum,
            "wave" => Effect::Wave { direction, speed },
            "reactive" => Effect::Reactive { color, speed },
            "ripple" => Effect::Ripple(color),
            "starlight" => Effect::Starlight {
                colors: Colors::One(color),
                speed,
            },
            "wheel" => Effect::Wheel(direction),
            _ => return None,
        })
    }

    /// First colour, second colour, speed and direction, with defaults.
    fn parts(&self) -> (Rgb, Option<Rgb>, Speed, Direction) {
        const GREEN: Rgb = Rgb(0, 255, 0);
        let colors = |c: &Colors| match *c {
            Colors::One(a) => (a, None),
            Colors::Two(a, b) => (a, Some(b)),
            Colors::Random => (GREEN, None),
        };
        match self {
            Effect::Static(c) | Effect::Ripple(c) => (*c, None, Speed::Medium, Direction::Right),
            Effect::Breathing(c) => {
                let (a, b) = colors(c);
                (a, b, Speed::Medium, Direction::Right)
            }
            Effect::Starlight { colors: c, speed } => {
                let (a, b) = colors(c);
                (a, b, *speed, Direction::Right)
            }
            Effect::Reactive { color, speed } => (*color, None, *speed, Direction::Right),
            Effect::Wave { direction, speed } => (GREEN, None, *speed, *direction),
            Effect::Wheel(direction) => (GREEN, None, Speed::Medium, *direction),
            _ => (GREEN, None, Speed::Medium, Direction::Right),
        }
    }
}

impl fmt::Display for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let colors = |c: &Colors| match c {
            Colors::One(a) => a.to_string(),
            Colors::Two(a, b) => format!("{a} {b}"),
            Colors::Random => "random".into(),
        };
        let dir = |d: &Direction| match d {
            Direction::Left => "left",
            Direction::Right => "right",
        };
        match self {
            Effect::Off => f.write_str("off"),
            Effect::Static(c) => write!(f, "static {c}"),
            Effect::Breathing(c) => write!(f, "breathing {}", colors(c)),
            Effect::Spectrum => f.write_str("spectrum"),
            Effect::Wave { direction, speed } => {
                write!(f, "wave {} {}", dir(direction), speed.name())
            }
            Effect::Reactive { color, speed } => write!(f, "reactive {color} {}", speed.name()),
            Effect::Ripple(c) => write!(f, "ripple {c}"),
            Effect::Starlight { colors: c, speed } => {
                write!(f, "starlight {} {}", colors(c), speed.name())
            }
            Effect::Wheel(direction) => write!(f, "wheel {}", dir(direction)),
            Effect::CustomFrame => f.write_str("custom (frames from a program)"),
            Effect::Other { id, data } => write!(f, "effect {id} {data:02x?}"),
        }
    }
}

/// Parses what [`Display`](fmt::Display) prints, e.g. `static ff0000`,
/// `breathing random`, `wave left fast`, `starlight 00ff00 slow`. Speed and
/// direction may be left out.
impl FromStr for Effect {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Effect, String> {
        let words: Vec<&str> = s.split_whitespace().collect();
        let (&name, args) = words.split_first().ok_or("empty effect")?;
        let mut speed = Speed::Medium;
        let mut direction = Direction::Right;
        let mut colors = Vec::new();
        let mut random = false;
        for a in args {
            match *a {
                "left" => direction = Direction::Left,
                "right" => direction = Direction::Right,
                "random" => random = true,
                w => match Speed::ALL.iter().find(|(n, _)| *n == w) {
                    Some((_, sp)) => speed = *sp,
                    None => colors.push(w.parse::<Rgb>()?),
                },
            }
        }
        let need = |n: usize| -> std::result::Result<(), String> {
            if colors.len() < n {
                Err(format!("{name} needs a colour, e.g. {name} 00ff00"))
            } else {
                Ok(())
            }
        };
        let many = || -> std::result::Result<Colors, String> {
            Ok(match (random, colors.as_slice()) {
                (true, _) | (false, []) => Colors::Random,
                (false, [a]) => Colors::One(*a),
                (false, [a, b]) => Colors::Two(*a, *b),
                _ => return Err(format!("{name} takes at most two colours")),
            })
        };
        let effect = match name {
            "off" => Effect::Off,
            "static" => {
                need(1)?;
                Effect::Static(colors[0])
            }
            "breathing" => Effect::Breathing(many()?),
            "spectrum" => Effect::Spectrum,
            "wave" => Effect::Wave { direction, speed },
            "reactive" => {
                need(1)?;
                Effect::Reactive {
                    color: colors[0],
                    speed,
                }
            }
            "ripple" => {
                need(1)?;
                Effect::Ripple(colors[0])
            }
            "starlight" => Effect::Starlight {
                colors: many()?,
                speed,
            },
            "wheel" => Effect::Wheel(direction),
            other => return Err(format!("unknown effect: {other}")),
        };
        let max = match effect {
            Effect::Static(_) | Effect::Reactive { .. } | Effect::Ripple(_) => 1,
            Effect::Breathing(_) | Effect::Starlight { .. } => 2,
            _ => 0,
        };
        if colors.len() > max {
            return Err(format!("too many colours for {name}"));
        }
        Ok(effect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(v: &[u8]) -> String {
        v.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn encodes_like_synapse() {
        let red = Rgb(0xff, 0, 0);
        let cases = [
            (Effect::Static(red), "01000001ff0000"),
            (Effect::Breathing(Colors::One(red)), "02010001ff0000"),
            (
                Effect::Breathing(Colors::Two(red, Rgb(0, 0, 0xff))),
                "02020002ff00000000ff",
            ),
            (Effect::Breathing(Colors::Random), "02030000"),
            (Effect::Spectrum, "03000000"),
            (
                Effect::Wave {
                    direction: Direction::Right,
                    speed: Speed::Medium,
                },
                "04012800",
            ),
            (
                Effect::Wave {
                    direction: Direction::Left,
                    speed: Speed::Fast,
                },
                "04020f00",
            ),
            (
                Effect::Reactive {
                    color: red,
                    speed: Speed::Slow,
                },
                "05000301ff0000",
            ),
            (Effect::Ripple(red), "06002801ff0000"),
            (Effect::Wheel(Direction::Right), "0c012800"),
            (Effect::Wheel(Direction::Left), "0c022800"),
            (
                Effect::Starlight {
                    colors: Colors::Random,
                    speed: Speed::Fast,
                },
                "07030100",
            ),
            (Effect::Off, "00000000"),
        ];
        for (e, want) in cases {
            let bytes = e.encode().unwrap();
            assert_eq!(hex(&bytes), want, "{e}");
            assert_eq!(Effect::decode(&bytes).as_ref(), Some(&e), "{e}");
        }
    }

    #[test]
    fn missing_colours_are_no_effect() {
        // Static, reactive, ripple: one colour, declared and present.
        assert_eq!(Effect::decode(&[1, 0, 0, 1]), None);
        assert_eq!(Effect::decode(&[1, 0, 0, 0, 1, 2, 3]), None);
        assert_eq!(Effect::decode(&[1, 0, 0, 1, 1, 2]), None);
        assert_eq!(Effect::decode(&[5, 0, 0, 1]), None);
        assert_eq!(Effect::decode(&[6, 0, 0x28, 1]), None);
        // Breathing: as many as its flags name.
        assert_eq!(Effect::decode(&[2, 1, 0, 1]), None);
        assert_eq!(Effect::decode(&[2, 2, 0, 2, 1, 2, 3]), None);
        assert_eq!(
            Effect::decode(&[2, 3, 0, 0]),
            Some(Effect::Breathing(Colors::Random))
        );
        // Random flags with colours after them (two declared, one there)
        // stay random: the stray colour is not read as the effect's.
        assert_eq!(
            Effect::decode(&[2, 3, 0, 2, 0xff, 0, 0]),
            Some(Effect::Breathing(Colors::Random))
        );
        assert!(matches!(
            Effect::decode(&[7, 3, 0x28, 2, 0xff, 0, 0]),
            Some(Effect::Starlight {
                colors: Colors::Random,
                ..
            })
        ));
        // Not modelled: all the bytes its count names.
        assert_eq!(Effect::decode(&[0x20, 0, 0, 1, 1, 2]), None);
        // The header is needed; colourless effects need nothing more,
        // whatever their count says.
        assert_eq!(Effect::decode(&[3, 0, 0]), None);
        assert_eq!(Effect::decode(&[3, 0, 0, 1]), Some(Effect::Spectrum));
        assert_eq!(Effect::decode(&[0, 0, 0, 0]), Some(Effect::Off));
    }

    #[test]
    fn wheel_ignores_the_rate() {
        // Synapse always sends 0x28; another program may not.
        assert_eq!(
            Effect::decode(&[0x0c, 0x02, 0x0f, 0x00]),
            Some(Effect::Wheel(Direction::Left))
        );
        assert_eq!(
            "wheel left fast".parse::<Effect>().unwrap(),
            Effect::Wheel(Direction::Left)
        );
    }

    #[test]
    fn parses_what_display_prints() {
        for text in [
            "off",
            "static ff8000",
            "breathing random",
            "breathing 00ff00 0000ff",
            "spectrum",
            "wave left fast",
            "reactive ffffff slow",
            "ripple 00ffff",
            "starlight 00ff00 medium",
            "wheel left",
        ] {
            let e: Effect = text.parse().unwrap();
            assert_eq!(e.to_string(), text);
        }
        assert_eq!(
            "wave".parse::<Effect>().unwrap().to_string(),
            "wave right medium"
        );
        for bad in ["", "static", "static red", "glow", "static 112233 445566"] {
            assert!(bad.parse::<Effect>().is_err(), "{bad}");
        }
    }

    #[test]
    fn ids_are_the_first_byte() {
        for name in EFFECT_NAMES {
            let e = Effect::named(name, &Effect::Off).unwrap();
            assert_eq!(e.id(), e.encode().unwrap()[0], "{name}");
        }
        assert_eq!(Effect::CustomFrame.id(), 8);
        let other = Effect::Other {
            id: 9,
            data: vec![0, 0, 0],
        };
        assert_eq!(other.id(), 9);
    }

    #[test]
    fn scales_colours_rounding_up() {
        assert_eq!(Rgb(0xff, 0x80, 0x01).scaled(50), Rgb(0x80, 0x40, 0x01));
        assert_eq!(Rgb(0xff, 0x80, 0x01).scaled(0), Rgb(0, 0, 0));
        assert_eq!(Rgb(0xff, 0x80, 0x01).scaled(100), Rgb(0xff, 0x80, 0x01));
        assert_eq!(Rgb(0xff, 0x80, 0x01).scaled(200), Rgb(0xff, 0x80, 0x01));
        let (a, b) = (Rgb(200, 100, 0), Rgb(0, 0, 255));
        let cases = [
            (Effect::Static(a), Effect::Static(Rgb(50, 25, 0))),
            (
                Effect::Breathing(Colors::Two(a, b)),
                Effect::Breathing(Colors::Two(Rgb(50, 25, 0), Rgb(0, 0, 64))),
            ),
            (
                Effect::Breathing(Colors::Random),
                Effect::Breathing(Colors::Random),
            ),
            (
                Effect::Reactive {
                    color: b,
                    speed: Speed::Fast,
                },
                Effect::Reactive {
                    color: Rgb(0, 0, 64),
                    speed: Speed::Fast,
                },
            ),
            (Effect::Ripple(a), Effect::Ripple(Rgb(50, 25, 0))),
            (
                Effect::Starlight {
                    colors: Colors::One(b),
                    speed: Speed::Slow,
                },
                Effect::Starlight {
                    colors: Colors::One(Rgb(0, 0, 64)),
                    speed: Speed::Slow,
                },
            ),
            (Effect::Spectrum, Effect::Spectrum),
            (
                Effect::Wheel(Direction::Left),
                Effect::Wheel(Direction::Left),
            ),
        ];
        for (e, want) in cases {
            assert_eq!(e.scaled(25), want, "{e}");
        }
    }

    #[test]
    fn keeps_colours_when_switching() {
        let e = Effect::Static(Rgb(1, 2, 3));
        assert_eq!(
            Effect::named("reactive", &e),
            Some(Effect::Reactive {
                color: Rgb(1, 2, 3),
                speed: Speed::Medium
            })
        );
        for name in EFFECT_NAMES {
            assert_eq!(Effect::named(name, &e).unwrap().name(), Some(name));
        }
    }
}
