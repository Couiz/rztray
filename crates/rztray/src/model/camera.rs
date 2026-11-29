//! The Camera page of a webcam ([`Cap::Camera`], docs/protocol.md section 1.6):
//! the standard UVC controls the camera reports, each with the range,
//! step and default the camera gives, and the automatic mode of white
//! balance, exposure and focus.
//!
//! A camera has no 90-byte report session: [`load`] and [`write`] go through
//! its [`CameraSession`], with the same rules (on untested cameras a write
//! needs a read of its control first, and is read back). A control whose
//! read failed is hidden; a camera that does not answer at all (another
//! app holds it) fails the whole read.
//!
//! [`Cap::Camera`]: rzproto::catalog::Cap::Camera

use rzproto::cap::camera::{CameraSession, Control, Setting, State};
use rzproto::io::ks::Range;
use rzproto::{CapKind, Error, SettingKey};

use super::{Change, DeviceView, Edit, Scale};

/// How a control is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A slider with its number field.
    Slider,
    /// A switch: a control with two values (backlight compensation is
    /// often 0 or 1).
    Switch,
    /// A row of choices: the anti-flicker frequencies (off, 50 Hz, 60 Hz,
    /// auto).
    Choice,
}

/// One control as read: its range and its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlView {
    pub control: Control,
    pub range: Range,
    pub state: State,
}

impl ControlView {
    /// What it is set to, as a write.
    pub fn setting(&self) -> Setting {
        if self.state.auto {
            Setting::Auto
        } else {
            Setting::Manual(self.state.value)
        }
    }

    /// Whether the camera lets it be written.
    pub fn settable(&self) -> bool {
        self.range.settable
    }

    /// Whether its value can be set by hand now: it can be written and
    /// is not on automatic.
    pub fn manual(&self) -> bool {
        self.settable() && !self.state.auto
    }

    pub fn shape(&self) -> Shape {
        let r = &self.range;
        if self.control == Control::PowerLineFrequency && r.min >= 0 && r.max <= 3 {
            Shape::Choice
        } else if r.max as i64 - r.min as i64 == 1 && r.step <= 1 {
            Shape::Switch
        } else {
            Shape::Slider
        }
    }

    /// The values a [`Shape::Choice`] offers, in order.
    pub fn choices(&self) -> Vec<i32> {
        let step = self.range.step.max(1) as usize;
        (self.range.min..=self.range.max).step_by(step).collect()
    }

    /// The slider: the camera's range, in its steps when they start on a
    /// multiple of the step (else in ones, and [`Self::snap`] puts the
    /// value on a step).
    pub fn scale(&self) -> Scale {
        // In i64: a step past i32::MAX is no i32, and i32::MIN % -1
        // overflows.
        let step = self.range.step.max(1) as i64;
        let on_step = (self.range.min as i64) % step == 0;
        Scale {
            min: self.range.min,
            max: self.range.max.max(self.range.min),
            step: match i32::try_from(step) {
                Ok(step) if on_step => step,
                _ => 1,
            },
            log: false,
        }
    }

    /// The value nearest `n` that the camera takes: in its range, on a
    /// step from its minimum.
    pub fn snap(&self, n: i32) -> i32 {
        let (min, max) = (
            self.range.min as i64,
            self.range.max.max(self.range.min) as i64,
        );
        let step = self.range.step.max(1) as i64;
        let top = min + (max - min) / step * step;
        let n = (n as i64).clamp(min, top);
        let k = (n - min + step / 2) / step;
        (min + k * step).min(top) as i32
    }

    /// What the camera starts with: automatic when it has an automatic
    /// mode, else its default value. `None` without a default.
    pub fn default_setting(&self) -> Option<Setting> {
        if self.state.can_auto {
            Some(Setting::Auto)
        } else {
            self.range.default.map(|d| Setting::Manual(self.snap(d)))
        }
    }
}

/// What the window shows of a camera: the controls it answered for, in
/// [`Control::ALL`] order. Empty until read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CameraView {
    pub controls: Vec<ControlView>,
}

impl CameraView {
    pub fn get(&self, c: Control) -> Option<&ControlView> {
        self.controls.iter().find(|v| v.control == c)
    }

    fn get_mut(&mut self, c: Control) -> Option<&mut ControlView> {
        self.controls.iter_mut().find(|v| v.control == c)
    }

    /// Whether any control was read.
    pub fn any_read(&self) -> bool {
        !self.controls.is_empty()
    }

    /// Sets control `c`; `None` when it was not read, cannot be written,
    /// or has no automatic mode to go to.
    pub fn set(&self, c: Control, to: Setting) -> Option<CameraEdit> {
        let v = self.get(c).filter(|v| v.settable())?;
        let to = match to {
            Setting::Auto if !v.state.can_auto => return None,
            Setting::Auto => Setting::Auto,
            Setting::Manual(n) => Setting::Manual(v.snap(n)),
        };
        Some(CameraEdit(vec![(c, to)]))
    }

    /// Turns the automatic mode of `c` on, or off at the value it shows.
    pub fn toggle_auto(&self, c: Control) -> Option<CameraEdit> {
        let v = self.get(c)?;
        let to = if v.state.auto {
            Setting::Manual(v.snap(v.state.value))
        } else {
            Setting::Auto
        };
        self.set(c, to)
    }

    /// Every control the camera lets us write back to what it starts
    /// with, as one change; `None` when all of them are there already.
    pub fn reset(&self) -> Option<CameraEdit> {
        let all: Vec<(Control, Setting)> = self
            .controls
            .iter()
            .filter(|v| v.settable())
            .filter_map(|v| Some((v.control, v.default_setting()?)))
            .filter(|(c, to)| self.get(*c).is_some_and(|v| v.setting() != *to))
            .collect();
        (!all.is_empty()).then_some(CameraEdit(all))
    }
}

/// A change to one control (a slider, a switch) or to several at once
/// (the reset), undone as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraEdit(pub Vec<(Control, Setting)>);

impl CameraEdit {
    /// The setting it changes, as rzproto names them: the first control's.
    pub fn key(&self) -> SettingKey {
        self.0
            .first()
            .map_or(SettingKey::of(CapKind::Camera), |(c, _)| c.key())
    }
}

impl Edit for CameraEdit {
    type Target = CameraView;

    fn apply(&self, v: &mut CameraView) {
        for &(c, to) in &self.0 {
            if let Some(cv) = v.get_mut(c) {
                match to {
                    Setting::Auto => cv.state.auto = true,
                    Setting::Manual(n) => {
                        cv.state.auto = false;
                        cv.state.value = n;
                    }
                }
            }
        }
    }

    /// Unread controls keep the value asked for: nothing to change or
    /// undo.
    fn current(&self, v: &CameraView) -> CameraEdit {
        CameraEdit(
            self.0
                .iter()
                .map(|&(c, to)| (c, v.get(c).map_or(to, ControlView::setting)))
                .collect(),
        )
    }
}

/// A value for its number field: `4600 K`, `1/32 s`, `10°`.
pub fn field_text(c: Control, n: i32) -> String {
    match c {
        Control::WhiteBalance => format!("{n} K"),
        // Windows gives exposure as log2 seconds: -5 is 1/32 s.
        Control::Exposure if (-16..0).contains(&n) => format!("1/{} s", 1u32 << -n),
        Control::Exposure if (0..=5).contains(&n) => format!("{} s", 1u32 << n),
        Control::Pan | Control::Tilt => format!("{n}°"),
        _ => n.to_string(),
    }
}

/// One control's read: `None` when the camera refused it (or lacks it),
/// an error when it did not answer at all.
fn opt<T>(r: rzproto::Result<T>) -> rzproto::Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e @ (Error::Io(_) | Error::NotFound)) => Err(e),
        Err(_) => Ok(None),
    }
}

/// Reads every control the camera has: its range, then its state. Only
/// reads, and only when the page is shown.
#[cfg(test)]
pub fn load(s: &mut CameraSession) -> rzproto::Result<CameraView> {
    load_until(s, &|| false)
}

/// What a load stopped part way returns: nothing would show it.
fn stopped() -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::Interrupted,
        "the settings window closed",
    ))
}

/// [`load`], asking `stop` before each request, the queries for which
/// controls the camera has included: once it says so (the window closed,
/// the device left), the requests still to come are not sent and the
/// load ends with an error nothing shows.
pub fn load_until(s: &mut CameraSession, stop: &dyn Fn() -> bool) -> rzproto::Result<CameraView> {
    let check = || if stop() { Err(stopped()) } else { Ok(()) };
    let mut v = CameraView::default();
    let controls = s.controls_until(stop).ok_or_else(stopped)?;
    for control in controls {
        check()?;
        let Some(range) = opt(s.range(control))? else {
            continue;
        };
        check()?;
        let Some(state) = opt(s.get(control))? else {
            continue;
        };
        v.controls.push(ControlView {
            control,
            range,
            state,
        });
    }
    Ok(v)
}

/// The window's view of a camera: its entry and its controls.
pub fn load_view(s: &mut CameraSession, stop: &dyn Fn() -> bool) -> rzproto::Result<DeviceView> {
    let mut v = DeviceView::new(s.info());
    v.camera = load_until(s, stop)?;
    Ok(v)
}

/// Writes a change, every control of it even when one fails (a reset
/// sets what it can); the first error is returned.
pub fn write(s: &mut CameraSession, e: &CameraEdit) -> rzproto::Result<()> {
    let mut first = Ok(());
    for &(c, to) in &e.0 {
        if let Err(err) = s.set(c, to) {
            if first.is_ok() {
                first = Err(err);
            }
        }
    }
    first
}

/// Writes a change of the settings window to a camera: only camera
/// changes go there.
pub fn write_change(s: &mut CameraSession, change: &Change) -> rzproto::Result<()> {
    match change {
        Change::Camera(e) => write(s, e),
        _ => Err(Error::Unsupported(format!(
            "a camera has no {} setting",
            change.kind()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::catalog::by_pid;
    use rzproto::io::ks::fake::{FakeCamera, FakeControl};
    use rzproto::io::ks::{camctl, procamp, PropSet};

    const KIYO_PRO: u16 = 0x0e05;

    /// A Kiyo Pro: brightness 128 (default 128), white balance on auto at
    /// 4600 K, focus by hand at 30 in steps of 5, anti-flicker 60 Hz,
    /// backlight compensation off; no zoom, saturation or contrast.
    fn camera() -> FakeCamera {
        let f = FakeCamera::default();
        f.control(
            PropSet::VideoProcAmp,
            procamp::BRIGHTNESS,
            FakeControl::new(128, 0, 255),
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
            PropSet::VideoProcAmp,
            procamp::BACKLIGHT_COMPENSATION,
            FakeControl::new(0, 0, 1),
        );
        f.control(
            PropSet::CameraControl,
            camctl::FOCUS,
            FakeControl::new(30, 0, 255).step(5).auto(false),
        );
        f
    }

    fn session(f: &FakeCamera) -> CameraSession {
        CameraSession::with_io(by_pid(KIYO_PRO).unwrap(), Box::new(f.clone()))
    }

    fn loaded(f: &FakeCamera) -> (CameraSession, CameraView) {
        let mut s = session(f);
        let v = load(&mut s).unwrap();
        (s, v)
    }

    #[test]
    fn loads_what_the_camera_answers() {
        let f = camera();
        let (_, v) = loaded(&f);
        let names: Vec<Control> = v.controls.iter().map(|c| c.control).collect();
        assert_eq!(
            names,
            [
                Control::Brightness,
                Control::WhiteBalance,
                Control::BacklightCompensation,
                Control::PowerLineFrequency,
                Control::Focus,
            ],
            "listed controls the camera lacks are hidden, extra ones it has shown"
        );
        let wb = v.get(Control::WhiteBalance).unwrap();
        assert!(wb.state.auto && wb.state.can_auto);
        assert_eq!(
            (wb.range.min, wb.range.max, wb.range.step),
            (2800, 6500, 10)
        );
        assert!(!wb.manual(), "on automatic: the slider rests");
        assert!(v.get(Control::Focus).unwrap().manual());
        // Only reads.
        assert!(
            f.log().iter().all(|l| !l.starts_with("set")),
            "{:?}",
            f.log()
        );
    }

    #[test]
    fn a_busy_camera_fails_the_read() {
        let f = camera();
        f.busy(true);
        let mut s = session(&f);
        let Err(Error::Io(e)) = load(&mut s) else {
            panic!("a busy camera must fail the read")
        };
        assert_eq!(e.kind(), std::io::ErrorKind::ResourceBusy);
    }

    #[test]
    fn shapes() {
        let f = camera();
        let (_, v) = loaded(&f);
        let shape = |c| v.get(c).unwrap().shape();
        assert_eq!(shape(Control::Brightness), Shape::Slider);
        assert_eq!(shape(Control::PowerLineFrequency), Shape::Choice);
        assert_eq!(
            v.get(Control::PowerLineFrequency).unwrap().choices(),
            [0, 1, 2]
        );
        assert_eq!(shape(Control::BacklightCompensation), Shape::Switch);
        assert_eq!(shape(Control::Focus), Shape::Slider);
    }

    #[test]
    fn values_snap_to_the_cameras_steps() {
        let cv = ControlView {
            control: Control::WhiteBalance,
            range: Range {
                min: 2805,
                max: 6500,
                step: 10,
                default: Some(4605),
                settable: true,
            },
            state: State {
                value: 4605,
                auto: false,
                can_auto: false,
            },
        };
        assert_eq!(cv.snap(4600), 4605);
        assert_eq!(cv.snap(4611), 4615);
        assert_eq!(cv.snap(1000), 2805);
        assert_eq!(cv.snap(9000), 6495, "the last step under the maximum");
        assert_eq!(cv.scale().step, 1, "the steps do not start on a multiple");
        for n in [2805, 3000, 4609, 6499] {
            assert!(cv.range.allows(cv.snap(n)), "{n}");
        }
        let f = camera();
        let (_, v) = loaded(&f);
        let focus = v.get(Control::Focus).unwrap();
        assert_eq!(
            focus.scale(),
            Scale {
                min: 0,
                max: 255,
                step: 5,
                log: false
            }
        );
        assert_eq!(
            v.set(Control::Focus, Setting::Manual(42)),
            Some(CameraEdit(vec![(Control::Focus, Setting::Manual(40))]))
        );
    }

    #[test]
    fn extreme_ranges_do_not_overflow() {
        let cv = ControlView {
            control: Control::Brightness,
            range: Range {
                min: i32::MIN,
                max: 0,
                step: u32::MAX,
                default: None,
                settable: true,
            },
            state: State {
                value: 0,
                auto: false,
                can_auto: false,
            },
        };
        assert_eq!(cv.shape(), Shape::Slider);
        assert_eq!(cv.scale().step, 1, "a step past i32::MAX is drawn in ones");
        assert_eq!(cv.snap(0), i32::MIN);
        let wide = ControlView {
            range: Range {
                max: i32::MAX,
                step: 1,
                ..cv.range
            },
            ..cv
        };
        assert_eq!(wide.shape(), Shape::Slider);
        assert_eq!(wide.scale().step, 1);
        // 0..=i32::MAX in twos: the slider's right end is the maximum
        // (the step past it does not wrap to the minimum), and snapped it
        // is the last step.
        let even = ControlView {
            range: Range {
                min: 0,
                max: i32::MAX,
                step: 2,
                ..cv.range
            },
            ..cv
        };
        let scale = even.scale();
        assert_eq!(scale.step, 2);
        assert_eq!(scale.value(0.0), 0);
        assert_eq!(scale.value(1.0), i32::MAX);
        assert_eq!(even.snap(scale.value(1.0)), i32::MAX - 1);
    }

    #[test]
    fn edits_undo_and_redo() {
        let f = camera();
        let (_, mut v) = loaded(&f);
        let mut h: History<CameraEdit> = History::default();
        // Turning auto off keeps the value the camera chose.
        let e = v.toggle_auto(Control::WhiteBalance).unwrap();
        assert_eq!(e.0, [(Control::WhiteBalance, Setting::Manual(4600))]);
        let w = h.apply(&mut v, e).unwrap();
        assert_eq!(w.before.0, [(Control::WhiteBalance, Setting::Auto)]);
        assert!(!v.get(Control::WhiteBalance).unwrap().state.auto);
        let e = v.set(Control::WhiteBalance, Setting::Manual(5000)).unwrap();
        assert!(h.apply(&mut v, e).is_some());
        assert_eq!(v.get(Control::WhiteBalance).unwrap().state.value, 5000);
        h.undo(&mut v).unwrap();
        assert_eq!(
            v.get(Control::WhiteBalance).unwrap().setting(),
            Setting::Manual(4600)
        );
        let w = h.undo(&mut v).unwrap();
        assert_eq!(w.change.0, [(Control::WhiteBalance, Setting::Auto)]);
        assert!(v.get(Control::WhiteBalance).unwrap().state.auto);
        // Nothing to change: no write.
        let e = v.set(Control::Brightness, Setting::Manual(128)).unwrap();
        assert!(h.apply(&mut v, e).is_none());
        // No automatic mode, a control not read: nothing.
        assert_eq!(v.set(Control::Brightness, Setting::Auto), None);
        assert_eq!(v.set(Control::Zoom, Setting::Manual(1)), None);
        assert_eq!(v.toggle_auto(Control::Brightness), None);
    }

    #[test]
    fn read_only_controls_are_not_set() {
        let mut v = CameraView::default();
        v.controls.push(ControlView {
            control: Control::Gain,
            range: Range {
                min: 0,
                max: 100,
                step: 1,
                default: Some(0),
                settable: false,
            },
            state: State {
                value: 50,
                auto: false,
                can_auto: false,
            },
        });
        assert!(!v.get(Control::Gain).unwrap().manual());
        assert_eq!(v.set(Control::Gain, Setting::Manual(10)), None);
        assert_eq!(v.reset(), None);
    }

    #[test]
    fn reset_goes_back_to_defaults_in_one_change() {
        let f = camera();
        let (mut s, mut v) = loaded(&f);
        // Only focus is off its default: it has an automatic mode.
        assert_eq!(v.reset().unwrap().0, [(Control::Focus, Setting::Auto)]);
        let mut h: History<CameraEdit> = History::default();
        let e = v.set(Control::Brightness, Setting::Manual(200)).unwrap();
        let w = h.apply(&mut v, e).unwrap();
        write(&mut s, &w.change).unwrap();
        let e = v.toggle_auto(Control::WhiteBalance).unwrap();
        let w = h.apply(&mut v, e).unwrap();
        write(&mut s, &w.change).unwrap();
        let reset = v.reset().unwrap();
        assert_eq!(
            reset.0,
            [
                (Control::Brightness, Setting::Manual(128)),
                (Control::WhiteBalance, Setting::Auto),
                (Control::Focus, Setting::Auto),
            ],
            "brightness to its default, the automatic modes back on"
        );
        let w = h.apply(&mut v, reset).unwrap();
        f.clear_log();
        write(&mut s, &w.change).unwrap();
        assert_eq!(
            f.get(PropSet::VideoProcAmp, procamp::BRIGHTNESS)
                .unwrap()
                .value,
            128
        );
        assert!(
            f.get(PropSet::VideoProcAmp, procamp::WHITEBALANCE)
                .unwrap()
                .auto
        );
        assert!(f.get(PropSet::CameraControl, camctl::FOCUS).unwrap().auto);
        // One undo brings all three back.
        let w = h.undo(&mut v).unwrap();
        assert_eq!(w.change.0.len(), 3);
        write(&mut s, &w.change).unwrap();
        assert_eq!(
            f.get(PropSet::VideoProcAmp, procamp::BRIGHTNESS)
                .unwrap()
                .value,
            200
        );
        assert!(!f.get(PropSet::CameraControl, camctl::FOCUS).unwrap().auto);
    }

    #[test]
    fn writes_go_through_the_session_rules() {
        let f = camera();
        // Not read: rzproto refuses, nothing is sent.
        let mut s = session(&f);
        let e = CameraEdit(vec![(Control::Brightness, Setting::Manual(10))]);
        assert!(matches!(write(&mut s, &e), Err(Error::NotRead(_))));
        assert!(f.log().is_empty());
        // Read by the load: written, then read back.
        let (mut s, _) = loaded(&f);
        f.clear_log();
        write_change(&mut s, &Change::Camera(e)).unwrap();
        assert!(f.log().contains(&"set procamp 0 10 manual".to_string()));
        assert_eq!(f.log().last().unwrap(), "get procamp 0");
        // Other changes never reach a camera.
        let other = Change::Polling(crate::model::polling::PollingEdit(1000));
        assert!(matches!(
            write_change(&mut s, &other),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn a_failed_control_does_not_stop_the_others() {
        let f = camera();
        let (mut s, _) = loaded(&f);
        let e = CameraEdit(vec![
            (Control::Zoom, Setting::Manual(1)),
            (Control::Brightness, Setting::Manual(10)),
        ]);
        assert!(write(&mut s, &e).is_err());
        assert_eq!(
            f.get(PropSet::VideoProcAmp, procamp::BRIGHTNESS)
                .unwrap()
                .value,
            10
        );
    }

    #[test]
    fn field_texts() {
        assert_eq!(field_text(Control::WhiteBalance, 4600), "4600 K");
        assert_eq!(field_text(Control::Exposure, -5), "1/32 s");
        assert_eq!(field_text(Control::Exposure, 0), "1 s");
        assert_eq!(field_text(Control::Exposure, 1), "2 s");
        assert_eq!(field_text(Control::Exposure, -20), "-20");
        assert_eq!(field_text(Control::Pan, -10), "-10°");
        assert_eq!(field_text(Control::Zoom, 3), "3");
    }

    #[test]
    fn a_camera_load_stops_between_its_requests() {
        let f = camera();
        let mut s = session(&f);
        // The window closes once the first request went.
        let full = {
            let mut s = session(&f);
            load_view(&mut s, &|| false).unwrap();
            let n = f.log().len();
            f.clear_log();
            n
        };
        let listed = std::cell::Cell::new(None);
        let stopped_at = std::cell::Cell::new(None);
        let stop = || {
            let sent = f.log().len();
            let stop = match listed.get() {
                None => {
                    listed.set(Some(sent));
                    false
                }
                Some(n) => sent > n,
            };
            if stop && stopped_at.get().is_none() {
                stopped_at.set(Some(sent));
            }
            stop
        };
        assert!(load_view(&mut s, &stop).is_err());
        // Nothing went after the stop, and the rest was never asked.
        assert_eq!(Some(f.log().len()), stopped_at.get(), "{:?}", f.log());
        assert!(f.log().len() < full);
        // Stopped after two requests, while the camera says which
        // controls it has: no third.
        f.clear_log();
        let mut s = session(&f);
        assert!(load_view(&mut s, &|| f.log().len() >= 2).is_err());
        assert_eq!(f.log().len(), 2, "{:?}", f.log());
        // Stopped before it starts (the pane went while the device was
        // opened): nothing at all is sent.
        f.clear_log();
        let mut s = session(&f);
        assert!(load_view(&mut s, &|| true).is_err());
        assert!(f.log().is_empty(), "{:?}", f.log());
    }

    #[test]
    fn the_view_shows_the_camera_once_read() {
        let f = camera();
        let mut s = session(&f);
        let v = load_view(&mut s, &|| false).unwrap();
        assert!(v.shown(CapKind::Camera));
        assert!(!DeviceView::new(by_pid(KIYO_PRO).unwrap()).shown(CapKind::Camera));
        let e: Change = v.camera.set(Control::Focus, Setting::Auto).unwrap().into();
        assert_eq!(e.kind(), CapKind::Camera);
        assert!(!e.in_snapshot(None));
        assert_eq!(e.key(), Control::Focus.key());
    }
}
