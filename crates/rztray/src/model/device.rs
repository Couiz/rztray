//! One [`DeviceView`] per connected device and the [`Change`]s the window
//! makes to it. Undo and redo are [`super::History`] over [`Change`], one
//! per device.
//!
//! Each capability's state and edits live in its own file
//! (`model/<capability>.rs`); this file only puts them together. A
//! setting is `None` until read, and the window shows a control only when
//! its value has been read ([`DeviceView::shown`]): on devices we have not
//! tested, a setting appears once its read succeeded, and an edit to an
//! unread setting changes nothing.

use rzproto::catalog::{Cap, DeviceInfo};
use rzproto::{CapKind, DeviceMode, LedMode, SettingKey};

use super::accessory::{AccessoryEdit, AccessoryView};
use super::analog::{AnalogEdit, AnalogView};
use super::audio::{AudioEdit, AudioView};
use super::buttons::{ButtonEdit, ButtonsView};
use super::camera::{CameraEdit, CameraView};
use super::controller::{ControllerEdit, ControllerView};
use super::dongle::DongleEdit;
use super::dpi::{DpiEdit, DpiLimits, DpiView};
use super::gamemode::{GameLockEdit, GameLocks, GameModeEdit};
use super::identity::{Identity, ModeEdit};
use super::keys::{KeyEdit, KeysView};
use super::laptop::{LaptopEdit, LaptopView};
use super::lighting::{LightingEdit, LightingView};
use super::polling::{PollingEdit, PollingView};
use super::power::{PowerEdit, PowerView};
use super::power_extras::{ExtrasEdit, ExtrasView};
use super::profiles::{ProfileEdit, ProfilesView};
use super::scroll::{ScrollEdit, ScrollView};
use super::sensor::{SensorEdit, SensorView};
use super::thermal::{ThermalEdit, ThermalView};
use super::{Edit, Write};

/// One connected device as the settings window shows it: its catalog
/// entry and what has been read of each capability.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceView {
    pub info: &'static DeviceInfo,
    pub identity: Identity,
    pub dpi: DpiView,
    pub polling: PollingView,
    pub profiles: ProfilesView,
    pub sensor: SensorView,
    pub buttons: ButtonsView,
    pub power: PowerView,
    pub lighting: LightingView,
    /// `None` until read.
    pub game_mode: Option<bool>,
    /// What game mode locks, on keyboards with the firmware selection.
    pub game_locks: GameLocks,
    pub keys: KeysView,
    /// `None` until read.
    pub dongle_leds: Option<[LedMode; 3]>,
    /// `None` until read.
    pub mode: Option<DeviceMode>,
    /// Laptop fans and performance modes.
    pub thermal: ThermalView,
    /// Laptop charge limit, power bits and extras.
    pub laptop: LaptopView,
    pub scroll: ScrollView,
    /// Smart dimming, the indicator LED and what the device only reports.
    pub extras: ExtrasView,
    /// Analog and Hall-effect keys.
    pub analog: AnalogView,
    /// The OLED screen, docks, fans and chair haptics.
    pub accessory: AccessoryView,
    /// A controller's sticks, triggers, d-pad and modes.
    pub controller: ControllerView,
    /// A webcam's controls.
    pub camera: CameraView,
    /// Volume, EQ, sidetone and the other audio settings.
    pub audio: AudioView,
}

impl DeviceView {
    /// Nothing read yet: every setting hidden. Ranges, button lists and
    /// LED regions come from the entry.
    pub fn new(info: &'static DeviceInfo) -> DeviceView {
        let cap = |kind| info.caps.iter().find(|c| c.kind() == kind);
        DeviceView {
            info,
            identity: Identity::default(),
            dpi: DpiView {
                limits: cap(CapKind::Dpi).and_then(DpiLimits::of),
                stages: None,
            },
            polling: PollingView::new(cap(CapKind::Polling)),
            profiles: ProfilesView::new(cap(CapKind::Profiles)),
            sensor: SensorView::new(info.caps),
            buttons: ButtonsView::new(cap(CapKind::Buttons)),
            power: PowerView::new(info.caps),
            lighting: LightingView::new(info.caps),
            game_mode: None,
            game_locks: GameLocks::default(),
            keys: KeysView::new(cap(CapKind::Keys)),
            dongle_leds: None,
            mode: None,
            thermal: ThermalView::new(cap(CapKind::Thermal)),
            laptop: LaptopView::new(info.caps),
            scroll: ScrollView::new(cap(CapKind::Scroll)),
            extras: ExtrasView::default(),
            analog: AnalogView::new(cap(CapKind::Analog)),
            accessory: AccessoryView::new(info),
            controller: ControllerView::new(cap(CapKind::Controller)),
            camera: CameraView::default(),
            audio: AudioView::new(info),
        }
    }

    /// The entry's capability of `kind`.
    pub fn cap(&self, kind: CapKind) -> Option<&'static Cap> {
        self.info.caps.iter().find(|c| c.kind() == kind)
    }

    /// Whether the entry has a capability of `kind`.
    pub fn has(&self, kind: CapKind) -> bool {
        self.cap(kind).is_some()
    }

    /// Whether a value of `kind` has been read (for buttons, keys and
    /// lighting: any of them). Capabilities this model does not hold yet
    /// are never read.
    pub fn is_read(&self, kind: CapKind) -> bool {
        match kind {
            CapKind::Dpi => self.dpi.stages.is_some(),
            CapKind::Polling => self.polling.hz.is_some(),
            CapKind::Profiles => self.profiles.active.is_some(),
            CapKind::Tracking => self.sensor.tracking.is_some(),
            CapKind::Rotation => self.sensor.rotation.is_some(),
            CapKind::DynamicSensitivity => self.sensor.dynamic.is_some(),
            CapKind::Buttons => self.buttons.any_read(),
            CapKind::Keys => self.keys.read(),
            CapKind::Sleep => self.power.sleep.is_some(),
            CapKind::LowBattery => self.power.low_battery.is_some(),
            CapKind::Dim => self.power.dim.is_some(),
            CapKind::Lighting => !self.lighting.shown().is_empty(),
            CapKind::GameMode => self.game_mode.is_some() || self.game_locks.selection.is_some(),
            CapKind::DongleLeds => self.dongle_leds.is_some(),
            CapKind::DeviceMode => self.mode.is_some(),
            CapKind::Thermal => self.thermal.any_read(),
            CapKind::ChargeLimit => self.laptop.charge.is_some(),
            CapKind::PowerBits => self.laptop.power.is_some(),
            CapKind::LaptopMisc => self.laptop.misc_read(),
            CapKind::Scroll => self.scroll.any_read(),
            CapKind::SmartDimming
            | CapKind::IndicatorLed
            | CapKind::LowPowerState
            | CapKind::SidePlate
            | CapKind::WristRest => self.extras.is_read(kind),
            CapKind::Analog => self.analog.any_read(),
            CapKind::Controller => self.controller.any_read(),
            CapKind::Camera => self.camera.any_read(),
            CapKind::Audio => self.audio.any_read(),
            k => self.accessory.is_read(k).unwrap_or(false),
        }
    }

    /// Whether the window shows the controls of `kind`: the entry has it
    /// and its value was read.
    pub fn shown(&self, kind: CapKind) -> bool {
        self.has(kind) && self.is_read(kind)
    }
}

/// One setting change, scoped to a capability. [`Change::key`] names the
/// setting the way rzproto's write-after-read rule does.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Dpi(DpiEdit),
    Polling(PollingEdit),
    Profile(ProfileEdit),
    Sensor(SensorEdit),
    Button(ButtonEdit),
    /// One restore operation, including its undo and redo.
    Buttons(Vec<ButtonEdit>),
    Power(PowerEdit),
    Lighting(LightingEdit),
    GameMode(GameModeEdit),
    GameLock(GameLockEdit),
    Key(KeyEdit),
    DongleLeds(DongleEdit),
    Mode(ModeEdit),
    Thermal(ThermalEdit),
    Laptop(LaptopEdit),
    Scroll(ScrollEdit),
    Extras(ExtrasEdit),
    Analog(AnalogEdit),
    Accessory(AccessoryEdit),
    Controller(ControllerEdit),
    Camera(CameraEdit),
    Audio(AudioEdit),
}

impl Change {
    /// The setting it changes.
    pub fn key(&self) -> SettingKey {
        match self {
            Change::Dpi(e) => e.key(),
            Change::Polling(e) => e.key(),
            Change::Profile(e) => e.key(),
            Change::Sensor(e) => e.key(),
            Change::Buttons(_) => SettingKey::of(CapKind::Buttons),
            Change::Button(e) => e.key(),
            Change::Power(e) => e.key(),
            Change::Lighting(e) => e.key(),
            Change::GameMode(e) => e.key(),
            Change::GameLock(e) => e.key(),
            Change::Key(e) => e.key(),
            Change::DongleLeds(e) => e.key(),
            Change::Mode(e) => e.key(),
            Change::Thermal(e) => e.key(),
            Change::Laptop(e) => e.key(),
            Change::Scroll(e) => e.key(),
            Change::Extras(e) => e.key(),
            Change::Analog(e) => e.key(),
            Change::Accessory(e) => e.key(),
            Change::Controller(e) => e.key(),
            Change::Camera(e) => e.key(),
            Change::Audio(e) => e.key(),
        }
    }

    pub fn kind(&self) -> CapKind {
        self.key().kind
    }

    /// Whether the tray icon, tooltip or flyout show this setting: the
    /// flyout's quick controls.
    pub fn in_snapshot(&self, info: Option<&DeviceInfo>) -> bool {
        matches!(
            self,
            Change::Dpi(_)
                | Change::Polling(_)
                | Change::GameMode(_)
                | Change::Lighting(LightingEdit::Brightness { .. })
                | Change::Thermal(ThermalEdit::Fans { .. } | ThermalEdit::Mixed { .. })
        ) || matches!(self, Change::Audio(e) if e.in_snapshot(info))
    }

    /// Whether it goes into the undo history. Leaving driver mode does
    /// not: undoing it would hand the device to a program that is not
    /// there. Nor does a controller's USB mode, after which it is
    /// another device.
    pub fn undoable(&self) -> bool {
        match self {
            Change::Mode(_) => false,
            Change::Controller(e) => e.undoable(),
            _ => true,
        }
    }
}

macro_rules! from_edit {
    ($($edit:ty => $variant:ident),* $(,)?) => {
        $(impl From<$edit> for Change {
            fn from(e: $edit) -> Change {
                Change::$variant(e)
            }
        })*
    };
}

from_edit!(
    DpiEdit => Dpi,
    PollingEdit => Polling,
    ProfileEdit => Profile,
    SensorEdit => Sensor,
    ButtonEdit => Button,
    PowerEdit => Power,
    LightingEdit => Lighting,
    GameModeEdit => GameMode,
    GameLockEdit => GameLock,
    KeyEdit => Key,
    DongleEdit => DongleLeds,
    ModeEdit => Mode,
    ThermalEdit => Thermal,
    LaptopEdit => Laptop,
    ScrollEdit => Scroll,
    ExtrasEdit => Extras,
    AnalogEdit => Analog,
    AccessoryEdit => Accessory,
    ControllerEdit => Controller,
    CameraEdit => Camera,
    AudioEdit => Audio,
);

impl Edit for Change {
    type Target = DeviceView;

    fn restore_failed(&self, before: &Self, view: &mut DeviceView) {
        if let (Change::Buttons(edits), Change::Buttons(old)) = (self, before) {
            for (edit, old) in edits.iter().zip(old) {
                edit.restore_failed(old, &mut view.buttons);
            }
        } else if self.current(view) == *self {
            before.apply(view);
        }
    }

    fn apply(&self, v: &mut DeviceView) {
        match self {
            Change::Dpi(e) => e.apply(&mut v.dpi),
            Change::Polling(e) => e.apply(&mut v.polling),
            Change::Profile(e) => e.apply(&mut v.profiles),
            Change::Sensor(e) => e.apply(&mut v.sensor),
            Change::Buttons(es) => es.iter().for_each(|e| e.apply(&mut v.buttons)),
            Change::Button(e) => e.apply(&mut v.buttons),
            Change::Power(e) => e.apply(&mut v.power),
            Change::Lighting(e) => e.apply(&mut v.lighting),
            Change::GameMode(e) => e.apply(&mut v.game_mode),
            Change::GameLock(e) => e.apply(&mut v.game_locks),
            Change::Key(e) => e.apply(&mut v.keys),
            Change::DongleLeds(e) => e.apply(&mut v.dongle_leds),
            Change::Mode(e) => e.apply(&mut v.mode),
            Change::Thermal(e) => e.apply(&mut v.thermal),
            Change::Laptop(e) => e.apply(&mut v.laptop),
            Change::Scroll(e) => e.apply(&mut v.scroll),
            Change::Extras(e) => e.apply(&mut v.extras),
            Change::Analog(e) => e.apply(&mut v.analog),
            Change::Accessory(e) => e.apply(&mut v.accessory),
            Change::Controller(e) => e.apply(&mut v.controller),
            Change::Camera(e) => e.apply(&mut v.camera),
            Change::Audio(e) => e.apply(&mut v.audio),
        }
    }

    /// A setting that was not read answers with `self`: there is nothing
    /// to change or undo.
    fn current(&self, v: &DeviceView) -> Change {
        match self {
            Change::Dpi(e) => Change::Dpi(e.current(&v.dpi)),
            Change::Polling(e) => Change::Polling(e.current(&v.polling)),
            Change::Profile(e) => Change::Profile(e.current(&v.profiles)),
            Change::Sensor(e) => Change::Sensor(e.current(&v.sensor)),
            Change::Buttons(es) => {
                Change::Buttons(es.iter().map(|e| e.current(&v.buttons)).collect())
            }
            Change::Button(e) => Change::Button(e.current(&v.buttons)),
            Change::Power(e) => Change::Power(e.current(&v.power)),
            Change::Lighting(e) => Change::Lighting(e.current(&v.lighting)),
            Change::GameMode(e) => Change::GameMode(e.current(&v.game_mode)),
            Change::GameLock(e) => Change::GameLock(e.current(&v.game_locks)),
            Change::Key(e) => Change::Key(e.current(&v.keys)),
            Change::DongleLeds(e) => Change::DongleLeds(e.current(&v.dongle_leds)),
            Change::Mode(e) => Change::Mode(e.current(&v.mode)),
            Change::Thermal(e) => Change::Thermal(e.current(&v.thermal)),
            Change::Laptop(e) => Change::Laptop(e.current(&v.laptop)),
            Change::Scroll(e) => Change::Scroll(e.current(&v.scroll)),
            Change::Extras(e) => Change::Extras(e.current(&v.extras)),
            Change::Analog(e) => Change::Analog(e.current(&v.analog)),
            Change::Accessory(e) => Change::Accessory(e.current(&v.accessory)),
            Change::Controller(e) => Change::Controller(e.current(&v.controller)),
            Change::Camera(e) => Change::Camera(e.current(&v.camera)),
            Change::Audio(e) => Change::Audio(e.current(&v.audio)),
        }
    }
}

/// Applies `c` to `v` outside the history (a change that is not
/// [`Change::undoable`]); returns what to write, `None` when it changes
/// nothing.
pub fn apply_once(v: &mut DeviceView, c: Change) -> Option<Write<Change>> {
    let before = c.current(v);
    if before == c {
        return None;
    }
    c.apply(v);
    Some(Write { change: c, before })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::profiles::ProfileEdit;
    use crate::model::History;
    use rzproto::{
        Action, Button, Dpi, DpiStages, Effect, KbdLayout, Key, Layer, Link, MouseButton, Rotation,
        Tracking,
    };

    fn entry(pid: u16) -> &'static DeviceInfo {
        rzproto::catalog::by_pid(pid).unwrap()
    }

    /// The mouse on its dongle, everything read.
    fn mouse() -> DeviceView {
        let mut v = DeviceView::new(entry(rzproto::PID_DONGLE));
        v.dpi.stages = Some(DpiStages {
            active: 2,
            stages: vec![Dpi { x: 400, y: 400 }, Dpi { x: 800, y: 800 }],
        });
        v.polling.hz = Some(1000);
        v.sensor.tracking = Some(Tracking::Symmetric { distance: 2 });
        v.sensor.rotation = Some(Rotation {
            enabled: false,
            degrees: 0,
        });
        v.sensor.dynamic = Some(rzproto::DynamicSensitivity::Off);
        let buttons: Vec<Button> = v.buttons.buttons().collect();
        for layer in [Layer::Normal, Layer::Hypershift] {
            for &b in &buttons {
                v.buttons
                    .set_read(layer, b, Some(Action::Mouse(MouseButton::Left)));
            }
        }
        v.power.sleep = Some(Some(300));
        v.power.low_battery = Some(15);
        v.dongle_leds = Some([LedMode::Battery, LedMode::Off, LedMode::Off]);
        v
    }

    /// The keyboard on its cable, everything but the keys read.
    fn keyboard() -> DeviceView {
        let mut v = DeviceView::new(entry(rzproto::KBD_PID_WIRED));
        v.identity.layout = Some(KbdLayout::Iso);
        v.lighting.set_read(0, Some(50), Some(Effect::Spectrum));
        v.game_mode = Some(false);
        v.power.sleep = Some(None);
        v.power.dim = Some(Some(5));
        v.power.low_battery = Some(10);
        v.mode = Some(DeviceMode::Driver);
        v
    }

    fn polling(hz: u16) -> Change {
        PollingEdit(hz).into()
    }

    fn sleep(s: u16) -> Change {
        PowerEdit::Sleep(Some(s)).into()
    }

    fn low_battery(p: u8) -> Change {
        PowerEdit::LowBattery(p).into()
    }

    #[test]
    fn a_new_view_hides_everything() {
        for d in rzproto::catalog::all() {
            let v = DeviceView::new(d);
            for c in d.caps {
                assert!(!v.shown(c.kind()), "{} {}", d.name, c.kind());
            }
        }
        let v = DeviceView::new(entry(rzproto::PID_WIRED));
        assert_eq!(v.info.link, Link::Wired);
        assert!(v.has(CapKind::Dpi) && !v.has(CapKind::Lighting));
        assert!(!v.has(CapKind::DongleLeds), "on the cable");
    }

    #[test]
    fn controls_appear_once_read() {
        let mut v = keyboard();
        assert!(v.shown(CapKind::Lighting) && v.shown(CapKind::GameMode));
        assert!(v.shown(CapKind::Sleep) && v.shown(CapKind::Dim));
        assert!(!v.shown(CapKind::Keys), "keys come later");
        assert!(!v.shown(CapKind::Dpi), "no such capability");
        v.game_mode = None;
        assert!(!v.shown(CapKind::GameMode), "its read failed");
        v.keys.map = Some(crate::model::keys::unread_map());
        assert!(v.shown(CapKind::Keys));
        let m = mouse();
        for kind in [
            CapKind::Dpi,
            CapKind::Polling,
            CapKind::Tracking,
            CapKind::Rotation,
            CapKind::DynamicSensitivity,
            CapKind::Buttons,
            CapKind::Sleep,
            CapKind::LowBattery,
            CapKind::DongleLeds,
        ] {
            assert!(m.shown(kind), "{kind}");
        }
        assert!(!m.shown(CapKind::Battery), "not a window setting");
        assert!(!m.shown(CapKind::DeviceMode), "not read on the mouse");
    }

    #[test]
    fn undo_and_redo() {
        let mut v = mouse();
        let mut h = History::<Change>::default();
        assert_eq!(h.apply(&mut v, polling(1000)), None, "no-op");
        assert_eq!(
            h.apply(&mut v, polling(4000)),
            Some(Write {
                change: polling(4000),
                before: polling(1000),
            })
        );
        h.apply(&mut v, sleep(600));
        assert_eq!(
            h.undo(&mut v),
            Some(Write {
                change: sleep(300),
                before: sleep(600),
            })
        );
        assert_eq!(v.power.sleep, Some(Some(300)));
        assert_eq!(h.undo(&mut v).map(|w| w.change), Some(polling(1000)));
        assert_eq!(v.polling.hz, Some(1000));
        assert!(!h.can_undo());
        assert_eq!(
            h.redo(&mut v),
            Some(Write {
                change: polling(4000),
                before: polling(1000),
            })
        );
        // A new change drops what was left to redo.
        h.apply(&mut v, low_battery(20));
        assert!(!h.can_redo());
        assert_eq!(v, {
            let mut e = mouse();
            e.polling.hz = Some(4000);
            e.power.low_battery = Some(20);
            e
        });
    }

    #[test]
    fn one_history_per_device() {
        let (mut m, mut k) = (mouse(), keyboard());
        let (mut hm, mut hk) = (History::<Change>::default(), History::<Change>::default());
        hm.apply(&mut m, low_battery(20));
        hk.apply(&mut k, low_battery(20));
        hk.apply(&mut k, GameModeEdit(true).into());
        assert_eq!(hm.undo(&mut m).map(|w| w.change), Some(low_battery(15)));
        assert!(!hm.can_undo());
        assert_eq!(k.power.low_battery, Some(20), "the keyboard is untouched");
        assert_eq!(
            hk.undo(&mut k).map(|w| w.change),
            Some(GameModeEdit(false).into())
        );
        assert_eq!(hk.undo(&mut k).map(|w| w.change), Some(low_battery(10)));
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = DeviceView::new(entry(rzproto::PID_WIRED));
        let before = v.clone();
        let mut h = History::<Change>::default();
        let changes: Vec<Change> = vec![
            polling(4000),
            sleep(600),
            low_battery(20),
            SensorEdit::Tracking(Tracking::Disabled).into(),
            DpiEdit::Stages(DpiStages {
                active: 1,
                stages: vec![Dpi { x: 800, y: 800 }],
            })
            .into(),
            ButtonEdit {
                layer: Layer::Normal,
                button: Button::LEFT,
                action: Action::Disabled,
            }
            .into(),
            // Capabilities the mouse lacks.
            GameModeEdit(true).into(),
            LightingEdit::Brightness {
                region: 0,
                percent: 10,
            }
            .into(),
            DongleEdit([LedMode::Off; 3]).into(),
        ];
        for c in changes {
            assert_eq!(h.apply(&mut v, c.clone()), None, "{c:?}");
        }
        assert_eq!(v, before);
        assert!(!h.can_undo());
    }

    #[test]
    fn failed_write_shows_the_old_value() {
        let mut v = mouse();
        let mut h = History::<Change>::default();
        let w = h.apply(&mut v, sleep(600)).unwrap();
        w.failed(&mut v);
        assert_eq!(
            v.power.sleep,
            Some(Some(300)),
            "back to what the mouse holds"
        );
        // Latest wins: an earlier write failing does not undo a later
        // change to the same setting.
        let first = h.apply(&mut v, low_battery(20)).unwrap();
        h.apply(&mut v, low_battery(25)).unwrap();
        first.failed(&mut v);
        assert_eq!(v.power.low_battery, Some(25));
        // Undo reports what it replaces too.
        let w = h.undo(&mut v).unwrap();
        assert_eq!(w.change, low_battery(20));
        assert_eq!(w.before, low_battery(25));
        w.failed(&mut v);
        assert_eq!(v.power.low_battery, Some(25));
    }

    #[test]
    fn leaving_driver_mode_is_not_undone() {
        let mut v = keyboard();
        let c: Change = ModeEdit(DeviceMode::Normal).into();
        assert!(!c.undoable());
        assert!(Change::from(GameModeEdit(true)).undoable());
        let w = apply_once(&mut v, c.clone()).unwrap();
        assert_eq!(w.before, ModeEdit(DeviceMode::Driver).into());
        assert_eq!(v.mode, Some(DeviceMode::Normal));
        assert_eq!(apply_once(&mut v, c), None, "already normal");
        w.failed(&mut v);
        assert_eq!(v.mode, Some(DeviceMode::Driver));
    }

    /// A laptop with fans, a charge limit and laptop game mode, read.
    fn laptop() -> DeviceView {
        use rzproto::cap::laptop::ChargeLimit;
        use rzproto::cap::thermal::{FanMode, FanSpeed, Perf};
        let info = rzproto::catalog::all()
            .find(|i| {
                [CapKind::Thermal, CapKind::ChargeLimit, CapKind::GameMode]
                    .iter()
                    .all(|&k| i.caps.iter().any(|c| c.kind() == k))
            })
            .expect("the laptops table has such a laptop");
        let mut v = DeviceView::new(info);
        v.thermal.perf = Some(Perf {
            fans: vec![FanMode {
                fan: 1,
                mode: 0,
                manual: false,
            }],
        });
        v.thermal.targets = Some(vec![FanSpeed { fan: 1, rpm: 0 }]);
        v.laptop.charge = Some(ChargeLimit {
            enabled: true,
            percent: 80,
        });
        v.game_mode = Some(false);
        v
    }

    #[test]
    fn laptop_settings_appear_once_read_and_undo() {
        let mut v = laptop();
        assert!(v.shown(CapKind::Thermal) && v.shown(CapKind::ChargeLimit));
        assert!(v.shown(CapKind::GameMode));
        assert!(!v.shown(CapKind::PowerBits), "not read");
        let fresh = DeviceView::new(v.info);
        assert!(!fresh.shown(CapKind::Thermal) && !fresh.shown(CapKind::ChargeLimit));
        let mut h = History::<Change>::default();
        let mode = v.thermal.params.unwrap().modes.last().unwrap().id;
        let perf: Change = v.thermal.set_mode(mode).unwrap().into();
        assert!(perf.in_snapshot(None), "the flyout shows the mode");
        h.apply(&mut v, perf);
        let charge = v.laptop.toggle_charge().unwrap();
        assert!(!Change::from(charge).in_snapshot(None));
        h.apply(&mut v, charge.into());
        h.apply(&mut v, GameModeEdit(true).into());
        assert_eq!(v.thermal.mode(), Some(mode));
        assert_eq!(v.laptop.charge.map(|l| l.enabled), Some(false));
        assert_eq!(
            h.undo(&mut v).map(|w| w.change.kind()),
            Some(CapKind::GameMode)
        );
        assert_eq!(
            h.undo(&mut v).map(|w| w.change.kind()),
            Some(CapKind::ChargeLimit)
        );
        assert_eq!(
            h.undo(&mut v).map(|w| w.change.kind()),
            Some(CapKind::Thermal)
        );
        assert_eq!(v, laptop());
        // The verified devices have none of it.
        let m = mouse();
        assert!(!m.has(CapKind::Thermal) && m.thermal.params.is_none());
        assert_eq!(m.laptop, crate::model::laptop::LaptopView::default());
    }

    #[test]
    fn audio_settings_appear_once_read_and_undo() {
        use rzproto::cap::audio::{Level, Switch};
        // BlackShark V3 X: a class-18 headset on the 90-byte report.
        let mut v = DeviceView::new(entry(0x057c));
        assert!(v.has(CapKind::Audio) && !v.shown(CapKind::Audio));
        let mut h = History::<Change>::default();
        let on: Change = AudioEdit::Switch(Switch::Sidetone, true).into();
        assert_eq!(h.apply(&mut v, on.clone()), None, "unread");
        v.audio.sidetone = Some(false);
        v.audio.sidetone_level = Some(20);
        assert!(v.shown(CapKind::Audio));
        assert!(on.in_snapshot(None) && on.undoable(), "the flyout shows it");
        assert_eq!(on.kind(), CapKind::Audio);
        h.apply(&mut v, on);
        let level: Change = AudioEdit::Level(Level::Sidetone, 60).into();
        assert!(!level.in_snapshot(None));
        h.apply(&mut v, level);
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(AudioEdit::Level(Level::Sidetone, 20).into())
        );
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(AudioEdit::Switch(Switch::Sidetone, false).into())
        );
        assert_eq!(v.audio.sidetone, Some(false));
        // The verified devices have none of it.
        assert!(!mouse().has(CapKind::Audio) && !mouse().shown(CapKind::Audio));
    }

    #[test]
    fn profiles_on_an_untested_mouse() {
        // Razer Lancehead: four onboard profiles, polling 00/05.
        let mut v = DeviceView::new(entry(0x0059));
        assert_eq!(v.profiles.slots, 4);
        assert!(v.has(CapKind::Profiles) && !v.shown(CapKind::Profiles));
        let mut h = History::<Change>::default();
        assert_eq!(h.apply(&mut v, ProfileEdit(2).into()), None, "unread");
        v.profiles.active = Some(1);
        v.profiles.filled = Some(vec![1, 2]);
        v.polling.hz = Some(500);
        assert!(v.shown(CapKind::Profiles) && v.shown(CapKind::Polling));
        let c: Change = ProfileEdit(2).into();
        assert!(c.undoable() && !c.in_snapshot(None));
        assert_eq!(c.key(), SettingKey::new(CapKind::Profiles, 0));
        assert_eq!(c.kind(), CapKind::Profiles);
        let w = h.apply(&mut v, c).unwrap();
        assert_eq!(w.before, ProfileEdit(1).into());
        assert_eq!(v.profiles.active, Some(2));
        h.apply(&mut v, polling(125));
        assert_eq!(h.undo(&mut v).map(|w| w.change), Some(polling(500)));
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(ProfileEdit(1).into())
        );
        assert_eq!(v.profiles.active, Some(1));
        // A failed switch shows the profile still in use.
        let w = h.apply(&mut v, ProfileEdit(2).into()).unwrap();
        w.failed(&mut v);
        assert_eq!(v.profiles.active, Some(1));
    }

    #[test]
    fn one_dpi_value_on_an_untested_mouse() {
        // Razer Mamba Elite: 04/05, 100 to 16000 in steps of 50.
        let mut v = DeviceView::new(entry(0x0046));
        let l = v.dpi.limits.unwrap();
        assert!(l.single && l.stages == 1);
        assert_eq!(v.polling.rates, &[125, 500, 1000]);
        let one = |x| DpiStages {
            active: 1,
            stages: vec![Dpi { x, y: x }],
        };
        v.dpi.stages = Some(one(800));
        assert!(v.shown(CapKind::Dpi));
        assert!(!v.shown(CapKind::Profiles), "the entry has none");
        let mut h = History::<Change>::default();
        let w = h.apply(&mut v, DpiEdit::Stages(one(1600)).into()).unwrap();
        assert_eq!(w.before, DpiEdit::Stages(one(800)).into());
        assert!(w.change.in_snapshot(None));
        assert_eq!(
            crate::model::dpi::add_stage(&one(800), &l),
            None,
            "one only"
        );
    }

    #[test]
    fn keys_and_snapshot() {
        let key = |c: Change| c.key();
        assert_eq!(key(polling(1)), SettingKey::of(CapKind::Polling));
        assert_eq!(key(sleep(1)).kind, CapKind::Sleep);
        let k = KeyEdit {
            profile: 2,
            layer: Layer::Normal,
            index: 0,
            action: Action::Disabled,
        };
        assert_eq!(
            key(k.into()),
            rzproto::cap::keys::key(2, Key::ALL[0].id, Layer::Normal)
        );
        assert!(polling(1).in_snapshot(None));
        assert!(Change::from(GameModeEdit(true)).in_snapshot(None));
        let bright = LightingEdit::Brightness {
            region: 0,
            percent: 1,
        };
        let effect = LightingEdit::Effect {
            region: 0,
            effect: Effect::Off,
        };
        assert!(Change::from(bright).in_snapshot(None));
        assert!(!Change::from(effect).in_snapshot(None));
        assert!(!sleep(1).in_snapshot(None));
    }

    #[test]
    fn analog_keys_show_once_read() {
        use crate::model::analog::AnalogEdit;
        // The Huntsman V3 Pro.
        let mut v = DeviceView::new(entry(0x02a6));
        assert!(v.has(CapKind::Analog) && !v.shown(CapKind::Analog));
        v.analog.dead_zone = Some(5);
        assert!(v.shown(CapKind::Analog));
        let mut h = History::<Change>::default();
        let c: Change = AnalogEdit::DeadZone {
            profile: 1,
            level: 8,
        }
        .into();
        assert_eq!(c.kind(), CapKind::Analog);
        assert!(c.undoable() && !c.in_snapshot(None));
        let w = h.apply(&mut v, c).unwrap();
        assert_eq!(v.analog.dead_zone, Some(8));
        w.failed(&mut v);
        assert_eq!(v.analog.dead_zone, Some(5));
        // The mouse has none.
        assert!(!DeviceView::new(entry(rzproto::PID_WIRED)).has(CapKind::Analog));
    }
}
