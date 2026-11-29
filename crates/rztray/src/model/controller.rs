//! Controllers ([`Cap::Controller`]): the sticks' sensitivity, dead zones
//! and circularity, the triggers, the d-pad's diagonals and SOCD
//! cleaning, vibration, the safe / standard switch and the USB mode.
//! Which of them a controller has comes from its entry's
//! [`ControllerMask`], as in `rzproto::cap::controller`. The calibration
//! is not offered: rzproto only reads it.

use rzproto::cap::controller::{
    key, Deadzone, Setting, Side, Socd, Trigger, UsbMode, Vibration, MAX_VALUE, MAX_VIBRATION,
};
use rzproto::catalog::{Cap, ControllerMask};
use rzproto::SettingKey;

use super::Edit;

/// What a trigger switched to digital starts with when its digital
/// settings were not seen yet: Synapse's defaults.
pub const DIGITAL_DEFAULT: (u8, bool) = (0, false);

/// What a trigger switched to analog starts with when its range was not
/// seen yet: Synapse's default, the full travel.
pub const ANALOG_DEFAULT: (u8, u8) = (0, MAX_VALUE);

/// Where a side's values are in the view's pairs.
fn at(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

/// The settings of the trigger mode it is not in: rzproto reads only the
/// mode's own, so the other's are the last ones seen in the window, or
/// Synapse's defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerMemory {
    /// Start and end.
    pub analog: (u8, u8),
    /// Actuation point and rapid trigger.
    pub digital: (u8, bool),
}

impl Default for TriggerMemory {
    fn default() -> Self {
        TriggerMemory {
            analog: ANALOG_DEFAULT,
            digital: DIGITAL_DEFAULT,
        }
    }
}

impl TriggerMemory {
    fn remember(&mut self, t: Trigger) {
        match t {
            Trigger::Analog { start, end } => self.analog = (start, end),
            Trigger::Digital { actuation, rapid } => self.digital = (actuation, rapid),
        }
    }
}

/// The controller settings as the window shows them. A setting is `None`
/// until read; the pairs are left, right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControllerView {
    /// The entry's features; none without [`Cap::Controller`].
    pub features: ControllerMask,
    pub sensitivity: [Option<u8>; 2],
    pub deadzone: [Option<Deadzone>; 2],
    pub circular: [Option<bool>; 2],
    pub trigger: [Option<Trigger>; 2],
    pub memory: [TriggerMemory; 2],
    /// Whether the d-pad ignores its diagonals.
    pub diagonals: Option<bool>,
    pub socd: Option<Socd>,
    pub vibration: Option<Vibration>,
    /// Safe mode (else standard).
    pub safe: Option<bool>,
    pub usb_mode: Option<UsbMode>,
}

impl ControllerView {
    /// Nothing read yet, with the features of `cap`.
    pub fn new(cap: Option<&Cap>) -> ControllerView {
        let features = match cap {
            Some(Cap::Controller { features }) => *features,
            _ => ControllerMask::NONE,
        };
        ControllerView {
            features,
            ..ControllerView::default()
        }
    }

    pub fn has(&self, f: ControllerMask) -> bool {
        self.features.contains(f)
    }

    /// A trigger's setting, with what the other mode was set to.
    pub fn set_trigger(&mut self, side: Side, t: Option<Trigger>) {
        self.trigger[at(side)] = t;
        if let Some(t) = t {
            self.memory[at(side)].remember(t);
        }
    }

    pub fn sensitivity(&self, side: Side) -> Option<u8> {
        self.sensitivity[at(side)]
    }

    pub fn deadzone(&self, side: Side) -> Option<Deadzone> {
        self.deadzone[at(side)]
    }

    pub fn trigger(&self, side: Side) -> Option<Trigger> {
        self.trigger[at(side)]
    }

    /// Both sticks' circularity, once both were read (rzproto sets both
    /// at once): `Some(None)` when they differ.
    pub fn circularity(&self) -> Option<Option<bool>> {
        match self.circular {
            [Some(l), Some(r)] => Some((l == r).then_some(l)),
            _ => None,
        }
    }

    /// Whether any setting was read.
    pub fn any_read(&self) -> bool {
        self.sensitivity.iter().any(Option::is_some)
            || self.deadzone.iter().any(Option::is_some)
            || self.circularity().is_some()
            || self.trigger.iter().any(Option::is_some)
            || self.diagonals.is_some()
            || self.socd.is_some()
            || self.vibration.is_some()
            || self.safe.is_some()
            || self.usb_mode.is_some()
    }

    /// The trigger switched to digital or analog, with the values that
    /// mode had last; `None` when unread or already in that mode.
    pub fn trigger_mode(&self, side: Side, digital: bool) -> Option<ControllerEdit> {
        let now = self.trigger(side)?;
        if matches!(now, Trigger::Digital { .. }) == digital {
            return None;
        }
        let m = self.memory[at(side)];
        let t = if digital {
            Trigger::Digital {
                actuation: m.digital.0,
                rapid: m.digital.1,
            }
        } else {
            Trigger::Analog {
                start: m.analog.0,
                end: m.analog.1,
            }
        };
        Some(ControllerEdit::Trigger(side, t))
    }

    /// Both sticks circular or standard; `None` until both were read.
    pub fn set_circular(&self, on: bool) -> Option<ControllerEdit> {
        self.circularity()?;
        Some(ControllerEdit::Circular([on; 2]))
    }

    /// A digital trigger with rapid trigger turned on or off.
    pub fn toggle_rapid(&self, side: Side) -> Option<ControllerEdit> {
        match self.trigger(side)? {
            Trigger::Digital { actuation, rapid } => Some(ControllerEdit::Trigger(
                side,
                Trigger::Digital {
                    actuation,
                    rapid: !rapid,
                },
            )),
            Trigger::Analog { .. } => None,
        }
    }

    /// A stick's dead zone with "prevent double dead zone" turned on or
    /// off.
    pub fn toggle_prevent_double(&self, side: Side) -> Option<ControllerEdit> {
        let d = self.deadzone(side)?;
        Some(ControllerEdit::Deadzone(side, d.value, !d.prevent_double))
    }

    /// What a slider shows; `None` when its setting is unread or the
    /// trigger is in the other mode.
    pub fn value(&self, k: Knob) -> Option<i32> {
        let v = match k {
            Knob::Sensitivity(side) => self.sensitivity(side)?,
            Knob::Deadzone(side) => return self.deadzone(side).map(|d| d.value as i32),
            Knob::Start(side) | Knob::End(side) => match self.trigger(side)? {
                Trigger::Analog { start, end } => {
                    if matches!(k, Knob::Start(_)) {
                        start
                    } else {
                        end
                    }
                }
                _ => return None,
            },
            Knob::Actuation(side) => match self.trigger(side)? {
                Trigger::Digital { actuation, .. } => actuation,
                _ => return None,
            },
            // Motors at different strengths: the strongest (the window
            // lists each beside the slider).
            Knob::Vibration => self.vibration?.max(),
        };
        Some(v as i32)
    }

    /// The values a slider takes: 0..=[`MAX_VALUE`] (vibration
    /// 0..=[`MAX_VIBRATION`] %), and a trigger's range starts below its
    /// end.
    pub fn range(&self, k: Knob) -> (i32, i32) {
        let Some(side) = k.side() else {
            return (0, MAX_VIBRATION as i32);
        };
        let max = MAX_VALUE as i32;
        match (k, self.trigger(side)) {
            (Knob::Start(_), Some(Trigger::Analog { end, .. })) => (0, (end as i32 - 1).max(0)),
            (Knob::End(_), Some(Trigger::Analog { start, .. })) => {
                ((start as i32 + 1).min(max), max)
            }
            _ => (0, max),
        }
    }

    /// The change a slider or field set to `n` makes; `None` when its
    /// setting is unread or `n` is out of [`Self::range`].
    pub fn edit(&self, k: Knob, n: i32) -> Option<ControllerEdit> {
        let (min, max) = self.range(k);
        if !(min..=max).contains(&n) {
            return None;
        }
        self.value(k)?;
        let n8 = n as u8;
        Some(match k {
            Knob::Sensitivity(side) => ControllerEdit::Sensitivity(side, n8),
            Knob::Deadzone(side) => {
                let d = self.deadzone(side)?;
                ControllerEdit::Deadzone(side, n as u16, d.prevent_double)
            }
            Knob::Start(side) | Knob::End(side) => {
                let Trigger::Analog { start, end } = self.trigger(side)? else {
                    return None;
                };
                let t = if matches!(k, Knob::Start(_)) {
                    Trigger::Analog { start: n8, end }
                } else {
                    Trigger::Analog { start, end: n8 }
                };
                ControllerEdit::Trigger(side, t)
            }
            Knob::Actuation(side) => {
                let Trigger::Digital { rapid, .. } = self.trigger(side)? else {
                    return None;
                };
                ControllerEdit::Trigger(
                    side,
                    Trigger::Digital {
                        actuation: n8,
                        rapid,
                    },
                )
            }
            Knob::Vibration => ControllerEdit::Vibration(Vibration::all(n8)?),
        })
    }
}

/// A number on the Controller page, set with a slider and a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    Sensitivity(Side),
    Deadzone(Side),
    /// Where an analog trigger's range starts.
    Start(Side),
    /// Where an analog trigger's range ends.
    End(Side),
    /// A digital trigger's actuation point.
    Actuation(Side),
    /// The vibration of all four motors, in percent.
    Vibration,
}

impl Knob {
    /// The stick or trigger; `None` for vibration.
    pub fn side(self) -> Option<Side> {
        match self {
            Knob::Sensitivity(s)
            | Knob::Deadzone(s)
            | Knob::Start(s)
            | Knob::End(s)
            | Knob::Actuation(s) => Some(s),
            Knob::Vibration => None,
        }
    }
}

/// One controller change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerEdit {
    Sensitivity(Side, u8),
    /// The dead zone and "prevent double dead zone"; the soft bumper and
    /// delta threshold become 0, as rzproto (and Synapse) write them.
    Deadzone(Side, u16, bool),
    /// Left and right, written to both sticks at once: the window only
    /// sets them alike. A mix (as read from a controller set elsewhere)
    /// cannot be written back.
    Circular([bool; 2]),
    Trigger(Side, Trigger),
    Diagonals(bool),
    Socd(Socd),
    /// Written as one percentage on all four motors; a mix (as read from
    /// a controller set elsewhere) cannot be written back.
    Vibration(Vibration),
    Safe(bool),
    /// Not undone: the controller leaves and comes back as another
    /// device ([`Self::undoable`]).
    UsbMode(UsbMode),
}

impl ControllerEdit {
    /// The setting it changes, as `rzproto::cap::controller` names them.
    pub fn key(&self) -> SettingKey {
        match *self {
            ControllerEdit::Sensitivity(side, _) => key(Setting::Sensitivity, side as u8),
            ControllerEdit::Deadzone(side, ..) => key(Setting::Deadzone, side as u8),
            ControllerEdit::Circular(_) => key(Setting::Circularity, 0),
            ControllerEdit::Trigger(side, _) => key(Setting::Trigger, side as u8),
            ControllerEdit::Diagonals(_) => key(Setting::Diagonals, 0),
            ControllerEdit::Socd(_) => key(Setting::Socd, 0),
            ControllerEdit::Vibration(_) => key(Setting::Vibration, 0),
            ControllerEdit::Safe(_) => key(Setting::SafeMode, 0),
            ControllerEdit::UsbMode(_) => key(Setting::UsbMode, 0),
        }
    }

    /// Whether it goes into the undo history: switching the USB mode
    /// does not, the controller is then another device.
    pub fn undoable(&self) -> bool {
        !matches!(self, ControllerEdit::UsbMode(_))
    }
}

impl Edit for ControllerEdit {
    type Target = ControllerView;

    fn apply(&self, v: &mut ControllerView) {
        fn set<T>(slot: &mut Option<T>, value: T) {
            if let Some(s) = slot.as_mut() {
                *s = value;
            }
        }
        match *self {
            ControllerEdit::Sensitivity(side, n) => set(&mut v.sensitivity[at(side)], n),
            ControllerEdit::Deadzone(side, value, prevent_double) => set(
                &mut v.deadzone[at(side)],
                Deadzone {
                    value,
                    prevent_double,
                    soft_bumper: 0,
                    delta: 0,
                },
            ),
            ControllerEdit::Circular([l, r]) => {
                if v.circularity().is_some() {
                    v.circular = [Some(l), Some(r)];
                }
            }
            ControllerEdit::Trigger(side, t) => {
                if v.trigger(side).is_some() {
                    v.set_trigger(side, Some(t));
                }
            }
            ControllerEdit::Diagonals(on) => set(&mut v.diagonals, on),
            ControllerEdit::Socd(m) => set(&mut v.socd, m),
            ControllerEdit::Vibration(x) => set(&mut v.vibration, x),
            ControllerEdit::Safe(on) => set(&mut v.safe, on),
            ControllerEdit::UsbMode(m) => set(&mut v.usb_mode, m),
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &ControllerView) -> ControllerEdit {
        use ControllerEdit as E;
        match *self {
            E::Sensitivity(side, n) => E::Sensitivity(side, v.sensitivity(side).unwrap_or(n)),
            E::Deadzone(side, value, prevent) => match v.deadzone(side) {
                Some(d) => E::Deadzone(side, d.value, d.prevent_double),
                None => E::Deadzone(side, value, prevent),
            },
            E::Circular(both) => match v.circular {
                [Some(l), Some(r)] => E::Circular([l, r]),
                _ => E::Circular(both),
            },
            E::Trigger(side, t) => E::Trigger(side, v.trigger(side).unwrap_or(t)),
            E::Diagonals(on) => E::Diagonals(v.diagonals.unwrap_or(on)),
            E::Socd(m) => E::Socd(v.socd.unwrap_or(m)),
            E::Vibration(x) => E::Vibration(v.vibration.unwrap_or(x)),
            E::Safe(on) => E::Safe(v.safe.unwrap_or(on)),
            E::UsbMode(m) => E::UsbMode(v.usb_mode.unwrap_or(m)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::CapKind;
    use Side::*;

    fn view(pid: u16) -> ControllerView {
        let info = rzproto::catalog::by_pid(pid).unwrap();
        ControllerView::new(info.caps.iter().find(|c| c.kind() == CapKind::Controller))
    }

    fn dz(value: u16) -> Deadzone {
        Deadzone {
            value,
            prevent_double: true,
            soft_bumper: 0,
            delta: 0,
        }
    }

    fn analog(start: u8, end: u8) -> Trigger {
        Trigger::Analog { start, end }
    }

    fn digital(actuation: u8, rapid: bool) -> Trigger {
        Trigger::Digital { actuation, rapid }
    }

    /// Wolverine V4 Pro: every setting but the safe / standard switch.
    fn wolverine() -> ControllerView {
        let mut v = view(0x0a74);
        v.sensitivity = [Some(50), Some(40)];
        v.deadzone = [Some(dz(7)), Some(dz(9))];
        v.circular = [Some(false), Some(false)];
        v.set_trigger(Left, Some(analog(10, 90)));
        v.set_trigger(Right, Some(digital(30, true)));
        v.diagonals = Some(false);
        v.socd = Some(Socd::Last);
        v.vibration = Vibration::all(50);
        v.usb_mode = Some(UsbMode::Hid);
        v
    }

    #[test]
    fn features_come_from_the_entry() {
        let w = view(0x0a74);
        assert!(w.has(ControllerMask::USB_MODE) && w.has(ControllerMask::VIBRATION));
        assert!(!w.has(ControllerMask::MODE_SWITCH));
        assert!(!w.any_read());
        // Kitsune: SOCD and the safe / standard switch only.
        let k = view(0x1013);
        assert_eq!(
            k.features,
            ControllerMask::SOCD.with(ControllerMask::MODE_SWITCH)
        );
        // The verified devices are no controllers.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            assert_eq!(view(pid), ControllerView::default(), "{pid:04x}");
        }
    }

    #[test]
    fn sliders_follow_the_setting() {
        let v = wolverine();
        assert_eq!(v.value(Knob::Sensitivity(Left)), Some(50));
        assert_eq!(v.value(Knob::Sensitivity(Right)), Some(40));
        assert_eq!(v.value(Knob::Deadzone(Left)), Some(7));
        assert_eq!(v.value(Knob::Start(Left)), Some(10));
        assert_eq!(v.value(Knob::End(Left)), Some(90));
        assert_eq!(v.value(Knob::Actuation(Left)), None, "analog");
        assert_eq!(v.value(Knob::Actuation(Right)), Some(30));
        assert_eq!(v.value(Knob::Start(Right)), None, "digital");
        assert_eq!(view(0x0a74).value(Knob::Sensitivity(Left)), None);
        // The range starts below its end.
        assert_eq!(v.range(Knob::Start(Left)), (0, 89));
        assert_eq!(v.range(Knob::End(Left)), (11, 100));
        assert_eq!(v.range(Knob::Deadzone(Left)), (0, 100));
        assert_eq!(v.edit(Knob::Start(Left), 90), None);
        assert_eq!(v.edit(Knob::Sensitivity(Left), 101), None);
        assert_eq!(
            v.edit(Knob::Sensitivity(Left), 60),
            Some(ControllerEdit::Sensitivity(Left, 60))
        );
        assert_eq!(
            v.edit(Knob::End(Left), 60),
            Some(ControllerEdit::Trigger(Left, analog(10, 60)))
        );
        assert_eq!(
            v.edit(Knob::Actuation(Right), 5),
            Some(ControllerEdit::Trigger(Right, digital(5, true)))
        );
        assert_eq!(v.edit(Knob::Actuation(Left), 5), None, "analog");
        assert_eq!(
            v.edit(Knob::Deadzone(Right), 12),
            Some(ControllerEdit::Deadzone(Right, 12, true))
        );
        assert_eq!(view(0x0a74).edit(Knob::Deadzone(Left), 12), None);
    }

    #[test]
    fn a_trigger_switches_mode_with_its_last_values() {
        let mut v = wolverine();
        let mut h = History::<ControllerEdit>::default();
        assert_eq!(v.trigger_mode(Left, false), None, "already analog");
        // Never seen digital: Synapse's defaults.
        let e = v.trigger_mode(Left, true).unwrap();
        assert_eq!(e, ControllerEdit::Trigger(Left, digital(0, false)));
        h.apply(&mut v, e);
        let e = v.edit(Knob::Actuation(Left), 40).unwrap();
        h.apply(&mut v, e);
        // Back to analog: the range it had.
        let e = v.trigger_mode(Left, false).unwrap();
        assert_eq!(e, ControllerEdit::Trigger(Left, analog(10, 90)));
        h.apply(&mut v, e);
        // And digital again: the actuation point set before.
        assert_eq!(
            v.trigger_mode(Left, true),
            Some(ControllerEdit::Trigger(Left, digital(40, false)))
        );
        // Undo restores the whole trigger.
        h.undo(&mut v);
        assert_eq!(v.trigger(Left), Some(digital(40, false)));
        // Analog never seen on the right: the full travel.
        assert_eq!(
            v.trigger_mode(Right, false),
            Some(ControllerEdit::Trigger(Right, analog(0, 100)))
        );
    }

    #[test]
    fn toggles_flip_one_part() {
        let v = wolverine();
        assert_eq!(
            v.toggle_rapid(Right),
            Some(ControllerEdit::Trigger(Right, digital(30, false)))
        );
        assert_eq!(v.toggle_rapid(Left), None, "analog");
        assert_eq!(
            v.toggle_prevent_double(Left),
            Some(ControllerEdit::Deadzone(Left, 7, false))
        );
    }

    #[test]
    fn circularity_sets_both_sticks() {
        let mut v = wolverine();
        let mut h = History::<ControllerEdit>::default();
        let e = v.set_circular(true).unwrap();
        assert_eq!(e, ControllerEdit::Circular([true; 2]));
        let w = h.apply(&mut v, e).unwrap();
        assert_eq!(w.before, ControllerEdit::Circular([false; 2]));
        assert_eq!(v.circularity(), Some(Some(true)));
        h.undo(&mut v);
        assert_eq!(v.circular, [Some(false); 2]);
        // A mix shows nothing selected, and either choice is a change.
        v.circular = [Some(true), Some(false)];
        assert_eq!(v.circularity(), Some(None));
        let w = h.apply(&mut v, ControllerEdit::Circular([true; 2]));
        assert_eq!(
            w.map(|w| w.before),
            Some(ControllerEdit::Circular([true, false]))
        );
        // Only one read: hidden, and nothing changes.
        v.circular = [Some(true), None];
        assert_eq!(v.circularity(), None);
        assert_eq!(v.set_circular(false), None);
        assert_eq!(h.apply(&mut v, ControllerEdit::Circular([false; 2])), None);
    }

    #[test]
    fn a_dead_zone_write_clears_the_soft_bumper() {
        let mut v = wolverine();
        v.deadzone[0] = Some(Deadzone {
            soft_bumper: 3,
            delta: 2,
            ..dz(7)
        });
        ControllerEdit::Deadzone(Left, 10, false).apply(&mut v);
        assert_eq!(
            v.deadzone(Left),
            Some(Deadzone {
                value: 10,
                prevent_double: false,
                soft_bumper: 0,
                delta: 0
            })
        );
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = view(0x0a74);
        let before = v.clone();
        let mut h = History::<ControllerEdit>::default();
        for e in [
            ControllerEdit::Sensitivity(Left, 3),
            ControllerEdit::Deadzone(Right, 3, false),
            ControllerEdit::Circular([true; 2]),
            ControllerEdit::Trigger(Left, analog(1, 2)),
            ControllerEdit::Diagonals(true),
            ControllerEdit::Socd(Socd::Off),
            ControllerEdit::Vibration(Vibration([0; 4])),
            ControllerEdit::Safe(true),
            ControllerEdit::UsbMode(UsbMode::Xbox),
        ] {
            assert_eq!(h.apply(&mut v, e), None, "{e:?}");
        }
        assert_eq!(v, before);
        assert_eq!(v.trigger_mode(Left, true), None);
        assert_eq!(v.toggle_rapid(Left), None);
        assert_eq!(v.toggle_prevent_double(Left), None);
    }

    #[test]
    fn the_rest_undo_and_redo() {
        let mut v = wolverine();
        let mut h = History::<ControllerEdit>::default();
        h.apply(&mut v, ControllerEdit::Socd(Socd::Neutral));
        h.apply(&mut v, ControllerEdit::Diagonals(true));
        let e = v.edit(Knob::Vibration, 42).unwrap();
        assert_eq!(e, ControllerEdit::Vibration(Vibration([42; 4])));
        h.apply(&mut v, e);
        assert_eq!(v.value(Knob::Vibration), Some(42));
        h.undo(&mut v);
        assert_eq!(v.value(Knob::Vibration), Some(50));
        h.undo(&mut v);
        h.undo(&mut v);
        assert_eq!((v.socd, v.diagonals), (Some(Socd::Last), Some(false)));
        h.redo(&mut v);
        assert_eq!(v.socd, Some(Socd::Neutral));
    }

    #[test]
    fn vibration_is_any_percentage_shown_as_read() {
        let mut v = wolverine();
        assert_eq!(v.range(Knob::Vibration), (0, 100));
        assert_eq!(v.edit(Knob::Vibration, 101), None);
        assert_eq!(
            v.edit(Knob::Vibration, 1),
            Some(ControllerEdit::Vibration(Vibration([1; 4])))
        );
        // A value between Synapse's steps stays as read.
        v.vibration = Some(Vibration([20; 4]));
        assert_eq!(v.value(Knob::Vibration), Some(20));
        // Motors at different strengths: the slider shows the strongest.
        v.vibration = Some(Vibration([17, 17, 0, 0]));
        assert_eq!(v.value(Knob::Vibration), Some(17));
        assert_eq!(view(0x0a74).value(Knob::Vibration), None);
    }

    #[test]
    fn keys_follow_rzproto() {
        assert_eq!(
            ControllerEdit::Sensitivity(Right, 1).key(),
            key(Setting::Sensitivity, 2)
        );
        assert_eq!(
            ControllerEdit::Trigger(Left, digital(0, false)).key(),
            key(Setting::Trigger, 1)
        );
        assert_eq!(
            ControllerEdit::Socd(Socd::Off).key().kind,
            CapKind::Controller
        );
        assert_ne!(
            ControllerEdit::Sensitivity(Left, 1).key(),
            ControllerEdit::Sensitivity(Right, 1).key()
        );
        assert!(!ControllerEdit::UsbMode(UsbMode::Xbox).undoable());
        assert!(ControllerEdit::Safe(true).undoable());
    }

    #[test]
    fn the_page_shows_once_read() {
        use crate::model::{Change, DeviceView};
        let mut v = DeviceView::new(rzproto::catalog::by_pid(0x0a74).unwrap());
        assert!(v.has(CapKind::Controller) && !v.shown(CapKind::Controller));
        let mut h = History::<Change>::default();
        let diag = |on| Change::from(ControllerEdit::Diagonals(on));
        assert_eq!(h.apply(&mut v, diag(true)), None);
        v.controller.diagonals = Some(false);
        assert!(v.shown(CapKind::Controller));
        let w = h.apply(&mut v, diag(true)).unwrap();
        assert_eq!(w.before, diag(false));
        assert_eq!(w.change.kind(), CapKind::Controller);
        assert!(!w.change.in_snapshot(None));
        assert!(w.change.undoable());
        assert!(!Change::from(ControllerEdit::UsbMode(UsbMode::Xbox)).undoable());
    }
}
