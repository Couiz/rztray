//! The AIO cooler ([`Cap::Aio`]): the modes the pump and the fans run,
//! each at a duty cycle that may be fixed above the entry's lowest, the
//! LED effect the pump cap and the fan strips store, with its colour and
//! direction, and the LED brightness of each, as `rzproto::cap::aio`
//! reads and writes them. The liquid temperature, the speeds, the error
//! bits and the cooler's versions are read with the page and shown as
//! they were then: nothing polls them. Curves are not here
//! (docs/devices.md, "Not done, by design").
//!
//! [`Cap::Aio`]: rzproto::catalog::Cap::Aio

use rzproto::cap::aio::{
    Brightness, Cooling, Direction, Errors, Fans, Info, LedEffect, LedMode, Params, Part, Pump, MAX,
};
use rzproto::catalog::Cap;
use rzproto::{CapKind, Rgb, SettingKey};

use super::{Edit, Scale};

/// The colour static starts with when the effect before had none.
pub const DEFAULT_COLOR: Rgb = Rgb(0, 255, 0);

/// Why picking a mode was refused ([`AioView::mode_refusal`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModeRefusal {
    /// The duty read is outside the range: the duty slider, which is live,
    /// sets the mode with a duty.
    UseSlider { duty: u8 },
    /// The duty read is outside the range and the mode is not one of the
    /// entry's, so the slider is off too: only `command` (rzctl, with the
    /// mode picked and a duty of the user's) sets both.
    UseRzctl { duty: u8, command: String },
}

/// What the window shows of the cooler; each is `None` until read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AioView {
    /// The entry's modes and LEDs; `None` without [`Cap::Aio`].
    pub params: Option<Params>,
    pub info: Option<Info>,
    pub pump: Option<Pump>,
    pub fans: Option<Fans>,
    pub errors: Option<Errors>,
    pub brightness: Option<Brightness>,
    /// The LED effect of the pump cap and of the fans, in [`Part::ALL`]
    /// order.
    pub leds: [Option<LedEffect>; 2],
}

/// The index of `part` in [`Part::ALL`].
fn at(part: Part) -> usize {
    match part {
        Part::Pump => 0,
        Part::Fans => 1,
    }
}

impl AioView {
    pub fn new(cap: Option<&Cap>) -> AioView {
        AioView {
            params: cap.and_then(Params::of),
            ..AioView::default()
        }
    }

    pub fn any_read(&self) -> bool {
        self.params.is_some()
            && (self.pump.is_some()
                || self.fans.is_some()
                || self.brightness.is_some()
                || self.leds.iter().any(Option::is_some))
    }

    /// The mode and duty set for `part`, when read.
    pub fn cooling(&self, part: Part) -> Option<Cooling> {
        match part {
            Part::Pump => self.pump.map(|p| p.set),
            Part::Fans => self.fans.map(|f| f.set),
        }
    }

    /// Which of the entry's modes `part` runs, by index; `None` for one
    /// the entry does not list.
    pub fn mode_index(&self, part: Part) -> Option<usize> {
        let c = self.cooling(part)?;
        self.params?.modes.iter().position(|m| m.id == c.mode)
    }

    /// The change to the entry's mode `i`, at the duty `part` runs now.
    /// `None` when that duty is outside the entry's range
    /// ([`AioView::bad_duty`]): it is never replaced by another.
    pub fn pick_mode(&self, part: Part, i: usize) -> Option<AioEdit> {
        let c = self.cooling(part)?;
        let p = self.params?;
        let m = p.modes.get(i)?;
        if !p.duty.contains(c.duty) {
            return None;
        }
        Some(AioEdit::Cooling(
            part,
            Cooling {
                mode: m.id,
                duty: c.duty,
            },
        ))
    }

    /// The duty `part` was read at, when it is outside the entry's range:
    /// a mode alone cannot be set then, only a mode with a duty.
    pub fn bad_duty(&self, part: Part) -> Option<u8> {
        let c = self.cooling(part)?;
        (!self.params?.duty.contains(c.duty)).then_some(c.duty)
    }

    /// Why picking the entry's mode `i` for `part` is refused: the duty
    /// read is outside the range ([`Self::bad_duty`]). `None` when it is
    /// not refused, or nothing was read. `pid` names the cooler in the
    /// rzctl command offered when the duty slider is off as well.
    pub fn mode_refusal(&self, pid: u16, part: Part, i: usize) -> Option<ModeRefusal> {
        let duty = self.bad_duty(part)?;
        if self.duty_live(part) {
            return Some(ModeRefusal::UseSlider { duty });
        }
        let mode = self.params?.modes.get(i)?.name;
        Some(ModeRefusal::UseRzctl {
            duty,
            command: format!("rzctl {pid:04x} aio {part} {mode} PERCENT"),
        })
    }

    /// The duty slider: [`rzproto::cap::aio::AIO_DUTY`].
    pub fn duty_scale(&self) -> Scale {
        match self.params {
            Some(p) => Scale::linear(p.min_duty() as i32, p.max_duty() as i32),
            None => Scale::linear(MAX as i32, MAX as i32),
        }
    }

    /// Whether `part`'s duty slider is live: it runs one of the entry's
    /// modes, which the duty is sent with.
    pub fn duty_live(&self, part: Part) -> bool {
        self.mode_index(part).is_some()
    }

    /// What `part`'s duty slider shows.
    pub fn duty(&self, part: Part) -> i32 {
        let s = self.duty_scale();
        self.cooling(part)
            .map_or(s.max, |c| c.duty as i32)
            .clamp(s.min, s.max)
    }

    /// The change a slider or typed duty `n` makes: `part`'s mode at that
    /// fixed duty.
    pub fn slide_duty(&self, part: Part, n: i32) -> Option<AioEdit> {
        if !self.duty_live(part) {
            return None;
        }
        let c = self.cooling(part)?;
        let s = self.duty_scale();
        Some(AioEdit::Cooling(
            part,
            Cooling {
                mode: c.mode,
                duty: n.clamp(s.min, s.max) as u8,
            },
        ))
    }

    /// The LED brightness of `part`, when read.
    pub fn brightness_of(&self, part: Part) -> Option<u8> {
        self.brightness.map(|b| b.of(part))
    }

    pub fn slide_brightness(&self, part: Part, n: i32) -> Option<AioEdit> {
        self.brightness_of(part)?;
        Some(AioEdit::Brightness(part, n.clamp(0, MAX as i32) as u8))
    }

    /// The LED effect of `part`, when read.
    pub fn led(&self, part: Part) -> Option<LedEffect> {
        self.leds[at(part)]
    }

    /// The change to effect `mode`, keeping the colour and the direction
    /// where the new effect takes them: static needs a colour (the one
    /// before, else green), breathing keeps random colours, wave and
    /// wheel turn clockwise unless they turned the other way.
    pub fn pick_effect(&self, part: Part, mode: LedMode) -> Option<AioEdit> {
        let now = self.led(part)?;
        if !LedMode::SETTABLE.contains(&mode) {
            return None;
        }
        let color = match mode {
            LedMode::Static => Some(now.color.unwrap_or(DEFAULT_COLOR)),
            LedMode::Breathing => now.color,
            _ => None,
        };
        let direction = match (mode.has_direction(), now.direction) {
            (false, _) => Direction::None,
            (true, Direction::None) => Direction::Clockwise,
            (true, d) => d,
        };
        Some(AioEdit::Leds(
            part,
            LedEffect {
                mode,
                color,
                direction,
            },
        ))
    }

    /// The change to colour `c` (static, or breathing in one colour).
    pub fn pick_color(&self, part: Part, c: Rgb) -> Option<AioEdit> {
        let now = self.led(part)?;
        now.mode.has_color().then_some(AioEdit::Leds(
            part,
            LedEffect {
                color: Some(c),
                ..now
            },
        ))
    }

    /// Breathing in random colours, or in one (the last, else green).
    pub fn pick_random(&self, part: Part, random: bool, last: Option<Rgb>) -> Option<AioEdit> {
        let now = self.led(part)?;
        if now.mode != LedMode::Breathing {
            return None;
        }
        let color = if random {
            None
        } else {
            Some(now.color.or(last).unwrap_or(DEFAULT_COLOR))
        };
        Some(AioEdit::Leds(part, LedEffect { color, ..now }))
    }

    pub fn pick_direction(&self, part: Part, d: Direction) -> Option<AioEdit> {
        let now = self.led(part)?;
        (now.mode.has_direction() && d != Direction::None).then_some(AioEdit::Leds(
            part,
            LedEffect {
                direction: d,
                ..now
            },
        ))
    }
}

/// One change to the cooler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AioEdit {
    Cooling(Part, Cooling),
    Leds(Part, LedEffect),
    /// Percent.
    Brightness(Part, u8),
}

impl AioEdit {
    /// rzproto's selectors: 1 pump, 2 fans, 3 pump-cap LEDs, 4 fan LEDs,
    /// 5 brightness.
    pub fn key(&self) -> SettingKey {
        let sel = match *self {
            AioEdit::Cooling(p, _) => 1 + at(p) as u32,
            AioEdit::Leds(p, _) => 3 + at(p) as u32,
            AioEdit::Brightness(..) => 5,
        };
        SettingKey::new(CapKind::Aio, sel)
    }
}

impl Edit for AioEdit {
    type Target = AioView;

    fn apply(&self, v: &mut AioView) {
        match *self {
            AioEdit::Cooling(Part::Pump, c) => {
                if let Some(p) = v.pump.as_mut() {
                    p.set = c;
                }
            }
            AioEdit::Cooling(Part::Fans, c) => {
                if let Some(f) = v.fans.as_mut() {
                    f.set = c;
                }
            }
            AioEdit::Leds(part, e) => {
                if let Some(now) = v.leds[at(part)].as_mut() {
                    *now = e;
                }
            }
            AioEdit::Brightness(part, n) => {
                if let Some(b) = v.brightness.as_mut() {
                    match part {
                        Part::Pump => b.pump = n,
                        Part::Fans => b.fans = n,
                    }
                }
            }
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &AioView) -> AioEdit {
        match *self {
            AioEdit::Cooling(part, c) => AioEdit::Cooling(part, v.cooling(part).unwrap_or(c)),
            AioEdit::Leds(part, e) => AioEdit::Leds(part, v.led(part).unwrap_or(e)),
            AioEdit::Brightness(part, n) => {
                AioEdit::Brightness(part, v.brightness_of(part).unwrap_or(n))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn view() -> AioView {
        let info = rzproto::catalog::by_pid(0x0f35).unwrap();
        AioView::new(info.caps.iter().find(|c| c.kind() == CapKind::Aio))
    }

    /// The pump on normal at 50 %, the fans on quiet at 30 %, the cap
    /// static red and the fans on a wave.
    fn read() -> AioView {
        let mut v = view();
        let c = |mode, duty| Cooling { mode, duty };
        v.pump = Some(Pump {
            connected: true,
            set: c(2, 50),
            actual: c(2, 49),
            liquid: 315,
            rpm: 2412,
        });
        v.fans = Some(Fans {
            count: 3,
            detected: true,
            set: c(1, 30),
            actual: c(1, 30),
            rpm: 840,
        });
        v.brightness = Some(Brightness { pump: 80, fans: 60 });
        v.leds = [
            Some(LedEffect {
                mode: LedMode::Static,
                color: Some(Rgb(255, 0, 0)),
                direction: Direction::None,
            }),
            Some(LedEffect {
                mode: LedMode::Wave,
                color: None,
                direction: Direction::Anticlockwise,
            }),
        ];
        v
    }

    #[test]
    fn hidden_until_read() {
        let v = view();
        assert!(v.params.is_some() && !v.any_read());
        assert_eq!(v.pick_mode(Part::Pump, 0), None);
        assert_eq!(v.slide_duty(Part::Pump, 60), None);
        assert_eq!(v.pick_effect(Part::Fans, LedMode::Off), None);
        assert_eq!(v.slide_brightness(Part::Fans, 10), None);
        assert!(read().any_read());
        assert!(!AioView::new(None).any_read());
    }

    #[test]
    fn modes_and_fixed_duty() {
        let v = read();
        assert_eq!(v.mode_index(Part::Pump), Some(1));
        assert_eq!(v.mode_index(Part::Fans), Some(0));
        // Another mode keeps the duty set now.
        let duty = v.duty(Part::Pump) as u8;
        assert_eq!(
            v.pick_mode(Part::Pump, 2),
            Some(AioEdit::Cooling(Part::Pump, Cooling { mode: 3, duty }))
        );
        assert_eq!(v.pick_mode(Part::Pump, 3), None);
        assert_eq!(v.bad_duty(Part::Pump), None);
        // The entry's range: never below 20 %.
        assert_eq!(v.duty_scale(), Scale::linear(20, 100));
        assert_eq!(v.duty(Part::Fans), 30);
        assert_eq!(
            v.slide_duty(Part::Fans, 5),
            Some(AioEdit::Cooling(Part::Fans, Cooling { mode: 1, duty: 20 }))
        );
        assert_eq!(
            v.slide_duty(Part::Pump, 75),
            Some(AioEdit::Cooling(Part::Pump, Cooling { mode: 2, duty: 75 }))
        );
        // A mode the entry does not list takes no duty of its own.
        let mut other = read();
        other.pump.as_mut().unwrap().set.mode = 0;
        assert_eq!(other.mode_index(Part::Pump), None);
        assert!(!other.duty_live(Part::Pump));
        assert_eq!(other.slide_duty(Part::Pump, 60), None);
    }

    #[test]
    fn mode_alone_never_makes_up_a_duty() {
        // A duty outside the entry's range (a bad read) is not clamped
        // into a write: picking a mode is refused.
        for duty in [0, 19, 101] {
            let mut v = read();
            v.pump.as_mut().unwrap().set.duty = duty;
            assert_eq!(v.pick_mode(Part::Pump, 2), None, "duty {duty}");
            assert_eq!(v.bad_duty(Part::Pump), Some(duty));
        }
        // At the range's ends the duty is kept as it is.
        let mut v = read();
        v.pump.as_mut().unwrap().set.duty = 20;
        assert_eq!(
            v.pick_mode(Part::Pump, 2),
            Some(AioEdit::Cooling(Part::Pump, Cooling { mode: 3, duty: 20 }))
        );
        assert_eq!(v.mode_refusal(0x0f35, Part::Pump, 2), None);
    }

    #[test]
    fn a_refused_mode_points_at_a_live_control() {
        // A known mode: the slider is live and sets mode and duty.
        let mut v = read();
        v.pump.as_mut().unwrap().set.duty = 0;
        assert!(v.duty_live(Part::Pump));
        assert_eq!(
            v.mode_refusal(0x0f35, Part::Pump, 2),
            Some(ModeRefusal::UseSlider { duty: 0 })
        );
        // An unknown mode (0) with duty 0: the slider is off as well, so
        // the way out is rzctl with the mode picked and a duty of the
        // user's; no duty is made up.
        v.pump.as_mut().unwrap().set.mode = 0;
        assert!(!v.duty_live(Part::Pump));
        assert_eq!(v.pick_mode(Part::Pump, 2), None);
        assert_eq!(
            v.mode_refusal(0x0f35, Part::Pump, 2),
            Some(ModeRefusal::UseRzctl {
                duty: 0,
                command: "rzctl 0f35 aio pump performance PERCENT".into()
            })
        );
        // An unknown mode at a duty in range: the mode is simply set.
        v.pump.as_mut().unwrap().set.duty = 50;
        assert_eq!(v.mode_refusal(0x0f35, Part::Pump, 0), None);
        assert!(v.pick_mode(Part::Pump, 0).is_some());
    }

    #[test]
    fn effects_keep_what_they_can() {
        let v = read();
        // Static to breathing keeps the colour; to spectrum drops it.
        let Some(AioEdit::Leds(_, e)) = v.pick_effect(Part::Pump, LedMode::Breathing) else {
            panic!("an edit");
        };
        assert_eq!(e.color, Some(Rgb(255, 0, 0)));
        let Some(AioEdit::Leds(_, e)) = v.pick_effect(Part::Pump, LedMode::Spectrum) else {
            panic!("an edit");
        };
        assert_eq!(e, LedEffect::plain(LedMode::Spectrum));
        // A wave keeps its direction into the wheel; static gets green.
        let Some(AioEdit::Leds(_, e)) = v.pick_effect(Part::Fans, LedMode::Wheel) else {
            panic!("an edit");
        };
        assert_eq!(e.direction, Direction::Anticlockwise);
        let Some(AioEdit::Leds(_, e)) = v.pick_effect(Part::Fans, LedMode::Static) else {
            panic!("an edit");
        };
        assert_eq!(
            (e.color, e.direction),
            (Some(DEFAULT_COLOR), Direction::None)
        );
        // Host frames cannot be picked.
        assert_eq!(v.pick_effect(Part::Fans, LedMode::Custom), None);
        // Colours only where the effect takes one, directions likewise.
        assert!(v.pick_color(Part::Pump, Rgb(0, 0, 255)).is_some());
        assert_eq!(v.pick_color(Part::Fans, Rgb(0, 0, 255)), None);
        assert!(v.pick_direction(Part::Fans, Direction::Clockwise).is_some());
        assert_eq!(v.pick_direction(Part::Pump, Direction::Clockwise), None);
        assert_eq!(v.pick_direction(Part::Fans, Direction::None), None);
        // Breathing in one colour or random.
        let mut b = read();
        b.leds[0] = Some(LedEffect::plain(LedMode::Breathing));
        let Some(AioEdit::Leds(_, e)) = b.pick_random(Part::Pump, false, Some(Rgb(1, 2, 3))) else {
            panic!("an edit");
        };
        assert_eq!(e.color, Some(Rgb(1, 2, 3)));
        assert_eq!(read().pick_random(Part::Pump, true, None), None, "static");
    }

    #[test]
    fn edits_apply_and_undo() {
        let mut v = read();
        let mut h = History::<AioEdit>::default();
        let e = v.slide_duty(Part::Pump, 70).unwrap();
        assert_eq!(e.key(), SettingKey::new(CapKind::Aio, 1));
        h.apply(&mut v, e).unwrap();
        assert_eq!(v.duty(Part::Pump), 70);
        let b = v.slide_brightness(Part::Fans, 10).unwrap();
        assert_eq!(b.key(), SettingKey::new(CapKind::Aio, 5));
        h.apply(&mut v, b).unwrap();
        assert_eq!(v.brightness_of(Part::Fans), Some(10));
        assert_eq!(v.brightness_of(Part::Pump), Some(80));
        let l = v.pick_effect(Part::Fans, LedMode::Off).unwrap();
        assert_eq!(l.key(), SettingKey::new(CapKind::Aio, 4));
        h.apply(&mut v, l).unwrap();
        assert_eq!(v.led(Part::Fans).map(|e| e.mode), Some(LedMode::Off));
        for _ in 0..3 {
            h.undo(&mut v).unwrap();
        }
        assert_eq!(v, read());
        // Nothing read, nothing changed.
        let mut unread = view();
        assert!(h.apply(&mut unread, e).is_none());
        assert_eq!(unread.pump, None);
    }
}
