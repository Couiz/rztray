//! The device catalog: one static entry per product id (PID), saying what
//! the device is, how to talk to it and which settings it has.
//!
//! The entries for the devices we own are written by hand in
//! [`verified`]; the rest are generated into [`gen`] by a tool that is not
//! part of this repository (docs/devices.md, "Untested devices"). Nothing
//! here reads files at run time: it is all `'static` data.

use std::fmt;

pub mod gen;
mod lookup;
pub mod verified;

pub use lookup::{all, by_pid, dual_link, links, products};

/// One product id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub pid: u16,
    /// The product name, as Razer writes it ("Razer Viper V4 Pro").
    pub name: &'static str,
    /// The PID that names the product, shared by its links (cable, dongle,
    /// Bluetooth).
    pub product: u16,
    pub category: Category,
    /// What this PID is: the device on a cable, its dongle or its
    /// Bluetooth link.
    pub link: Link,
    pub status: Status,
    pub provenance: Provenance,
    pub transport: TransportSpec,
    pub caps: &'static [Cap],
    /// The lock name this device used before the catalog (verified
    /// devices only), so old and new binaries still exclude each other.
    /// See [`crate::io::lock`].
    pub lock: Option<&'static str>,
}

impl DeviceInfo {
    pub fn is_verified(&self) -> bool {
        self.status == Status::Verified
    }

    /// The interface hint of a HID entry (`MI_NN`).
    pub fn iface(&self) -> Option<u8> {
        match self.transport {
            TransportSpec::Hid { iface, .. } => iface,
            _ => None,
        }
    }

    /// The 90-byte report channel, when the entry talks the 90-byte report over HID.
    pub fn p25(&self) -> Option<(P25Frame, TidPolicy, Timing)> {
        match self.transport {
            TransportSpec::Hid {
                channel: HidChannel::P25 { frame, tid, timing },
                ..
            } => Some((frame, tid, timing)),
            _ => None,
        }
    }

    /// Whether any of the entry's capabilities satisfies `f`.
    pub fn has(&self, f: impl Fn(&Cap) -> bool) -> bool {
        self.caps.iter().any(f)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Mouse,
    Keyboard,
    Keypad,
    Laptop,
    Mousemat,
    Dock,
    Dongle,
    Stand,
    Case,
    LightingKit,
    FanController,
    Cooler,
    Chair,
    Headset,
    Earbuds,
    Speaker,
    Microphone,
    Mixer,
    Controller,
    Camera,
    CaptureCard,
    Other,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Category::Mouse => "mouse",
            Category::Keyboard => "keyboard",
            Category::Keypad => "keypad",
            Category::Laptop => "laptop",
            Category::Mousemat => "mousemat",
            Category::Dock => "dock",
            Category::Dongle => "dongle",
            Category::Stand => "stand",
            Category::Case => "case",
            Category::LightingKit => "lighting kit",
            Category::FanController => "fan controller",
            Category::Cooler => "cooler",
            Category::Chair => "chair",
            Category::Headset => "headset",
            Category::Earbuds => "earbuds",
            Category::Speaker => "speaker",
            Category::Microphone => "microphone",
            Category::Mixer => "mixer",
            Category::Controller => "controller",
            Category::Camera => "camera",
            Category::CaptureCard => "capture card",
            Category::Other => "other",
        }
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How a PID reaches the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Link {
    Wired,
    /// A USB receiver (HyperSpeed, HyperPolling...).
    Dongle,
    Bluetooth,
}

impl Link {
    /// The name of [`Link::Dongle`] before the catalog. Kept while rzctl
    /// and rztray still use it.
    #[allow(non_upper_case_globals)]
    pub const Wireless: Link = Link::Dongle;
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Link::Wired => "wired",
            Link::Dongle => "wireless (HyperSpeed dongle)",
            Link::Bluetooth => "Bluetooth",
        })
    }
}

/// How far an entry can be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// We own it and every capability in its entry was checked on hardware.
    Verified,
    /// Facts from Synapse (and openrazer where Synapse is silent); not tried.
    FromSynapse,
}

/// How the facts were obtained; shown by `rzctl list` and `dump`, not used
/// for rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    /// Checked on the device.
    Hardware,
    /// Read from the product's own Synapse app.
    ProductApp,
    /// Inferred from its family, the lighting manifest or openrazer.
    Family,
}

/// A GUID (container ids, Bluetooth service UUIDs), as one big-endian
/// number: `{8c7ed206-3f8a-4827-b3ab-ae9e1faefc6c}` is
/// `Guid(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Guid(pub u128);

/// Bluetooth service UUIDs are GUIDs.
pub type Uuid = Guid;

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = self.0;
        write!(
            f,
            "{{{:08x}-{:04x}-{:04x}-{:04x}-{:012x}}}",
            (v >> 96) as u32,
            (v >> 80) as u16,
            (v >> 64) as u16,
            (v >> 48) as u16,
            v & 0xffff_ffff_ffff
        )
    }
}

// ---- transport and channel ----------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportSpec {
    Hid {
        /// The interface (`MI_NN`) of the channel collection, when known.
        iface: Option<u8>,
        channel: HidChannel,
        /// A second collection some devices use (ARGB frames, laptop
        /// lighting frames).
        aux: Option<AuxChannel>,
    },
    Ble {
        service: Uuid,
        framing: BleFraming,
    },
    Uvc,
    Serial {
        framing: SerialFraming,
    },
    /// Known device we cannot drive: DLL-only, Wi-Fi, Loupedeck... The text
    /// says why.
    Unsupported(&'static str),
}

/// The wire family of a HID channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HidChannel {
    P25 {
        frame: P25Frame,
        tid: TidPolicy,
        timing: Timing,
    },
    P40 {
        io: ReportIo,
        report_id: u8,
        /// The device type of the default transaction id.
        dev_type: u8,
        /// None for the 64-byte class/id report default, `(dev_type << 5) | n` with `n`
        /// counting 1..=31. Some for classes with their own ids.
        tid: Option<TidPolicy>,
        timing: Timing,
    },
    /// The shared audio opcode set (`[opcode, dir, len, args...]`) in one
    /// of its framings.
    AudioOp {
        framing: OpFraming,
        /// The routing byte for commands meant for the headset: 0x80 when
        /// a dongle forwards them over the radio, 0x00 on the cable. None
        /// for framings without one.
        route: Option<u8>,
        /// None for framings without a transaction id (Macronix).
        tid: Option<TidPolicy>,
        timing: Timing,
    },
    /// Kraken 37-byte reports.
    Kraken37,
    /// Avnera feature report 0xFF.
    Avnera,
    /// Ripsaw HD capture card, report 0x5A.
    Ripsaw,
    /// Hanbo AIO cooler, 64-byte reports.
    Aio64,
    /// The Audio Mixer: output reports 3, 4, 7 and 0x13, state in input
    /// report 0x12.
    Mixer,
}

/// Which kind of HID report a channel uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportIo {
    /// `HidD_SetFeature` and `HidD_GetFeature`.
    Feature,
    /// Output reports out, input reports back.
    OutputInput,
}

/// The 90-byte report frame: `[report_id]` followed by `len` bytes of
/// `[status, tid, remaining(2), protocol, size, class, id, args..., crc,
/// reserved]`. See [`crate::proto::p25`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct P25Frame {
    /// 0 for most; 4 and 10 on controllers; 7, 8 and 16 on audio devices
    /// and chairs.
    pub report_id: u8,
    /// The report length after the report id: 90, or 64/65 for the short
    /// audio variants.
    pub len: u8,
    pub crc: CrcSpec,
    pub io: ReportIo,
}

/// The checksum: XOR of the report bytes `start..end`, stored at `at`
/// (offsets into the report, after the report id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrcSpec {
    pub start: u8,
    pub end: u8,
    pub at: u8,
}

/// Which commands a [`TidPolicy::PerGroup`] entry applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdMatch {
    /// Every command of a class.
    Class(u8),
    /// One command: class and id, exactly.
    Command(u8, u8),
}

/// How a device's transaction ids are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TidPolicy {
    /// One id for every request. The verified devices keep their tested
    /// values.
    Fixed(u8),
    /// Synapse's counter: `0, 1, ..., wrap - 1, 0, ...` (`wrap` 0 counts
    /// through 255), each sent as `counter | or` (`or` adds 0x80, 0xE0 or
    /// 0xF0 on some families). Answers must echo the id.
    Rolling { or: u8, wrap: u8 },
    /// A policy per command group, the first that matches, else the
    /// default. Each group has its own counter.
    PerGroup(&'static [(CmdMatch, TidPolicy)], &'static TidPolicy),
}

/// How long to wait for an answer: `first_ms` after sending, then up to
/// `attempts` reads `step_ms` apart while the device answers "busy".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub first_ms: u16,
    pub step_ms: u16,
    pub attempts: u16,
}

impl Timing {
    /// On a cable.
    pub const WIRED: Timing = Timing {
        first_ms: 5,
        step_ms: 10,
        attempts: 100,
    };
    /// Through a dongle, which relays over the radio and answers "busy"
    /// until the device replies.
    pub const DONGLE: Timing = Timing {
        first_ms: 30,
        step_ms: 30,
        attempts: 50,
    };
    /// DualLink dongles (one receiver for a mouse and a keyboard).
    pub const DUALLINK: Timing = Timing {
        first_ms: 25,
        step_ms: 25,
        attempts: 60,
    };

    /// The default timing for a link.
    pub fn for_link(link: Link) -> Timing {
        match link {
            Link::Wired => Timing::WIRED,
            Link::Dongle | Link::Bluetooth => Timing::DONGLE,
        }
    }
}

/// A dongle that can carry two devices on its one channel collection: a
/// mouse and a keyboard (docs/protocol.md, section 1.8). Windows sees only the dongle's
/// PID, the master's; the two are told apart by the transaction id (the
/// keyboard's has bit 7 set). See [`crate::io::duallink`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DualLink {
    /// A HyperSpeed DualLink receiver. It names the devices paired to it
    /// (00/bf) and the primary one (00/c5); each is reached with the entry
    /// of its own dongle PID, which sets its transaction ids.
    HyperSpeed,
    /// A Turret receiver: always the Turret mouse (the dongle's own entry)
    /// and the keyboard of product `keyboard`, whose transaction ids are
    /// `0xF0 | n`.
    Turret { keyboard: u16 },
}

/// The second collection of ARGB controllers, and of the laptops that
/// take their custom lighting frames on another interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuxChannel {
    pub iface: Option<u8>,
    pub report_id: u8,
    pub len: u16,
    pub io: ReportIo,
}

/// Framing over Bluetooth LE GATT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BleFraming {
    /// The 8-byte-header GATT framing.
    P30,
    /// The audio opcode set (Kitty BT headsets).
    AudioOp,
    /// The 8-byte-header GATT framing with the length big-endian (Wireless Control Pod).
    P30Be,
}

/// Framing over a virtual COM port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SerialFraming {
    /// Kraken V3 Pro (NXP).
    Nxp,
}

/// Framing of the shared audio opcode set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpFraming {
    /// Plain opcode reports.
    Plain,
    /// Macronix "PA" framing, output report 2.
    Mxic,
    /// The Macronix framing of the first Barracuda dongles: output report
    /// 1, a shorter header.
    MxicT1,
    /// Routed audio output framing.
    P40Out,
}

// ---- capabilities -------------------------------------------------------------

/// An inclusive range of values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span<T> {
    pub min: T,
    pub max: T,
}

impl<T: PartialOrd + Copy> Span<T> {
    pub const fn new(min: T, max: T) -> Span<T> {
        Span { min, max }
    }

    pub fn contains(&self, v: T) -> bool {
        self.min <= v && v <= self.max
    }
}

/// Bit sets of optional features; the bits of each are named next to the
/// capability that uses them.
macro_rules! mask {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $flag:ident = $bit:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub struct $name(pub u32);

        impl $name {
            pub const NONE: $name = $name(0);
            $($(#[$fm])* pub const $flag: $name = $name(1 << $bit);)*

            pub const fn contains(self, other: $name) -> bool {
                self.0 & other.0 == other.0
            }

            pub const fn with(self, other: $name) -> $name {
                $name(self.0 | other.0)
            }
        }

        impl std::ops::BitOr for $name {
            type Output = $name;
            fn bitor(self, other: $name) -> $name {
                self.with(other)
            }
        }
    };
}

mask!(
    /// Lighting effects a region can show, by effect id (see
    /// [`crate::Effect`]).
    EffectMask {
        OFF = 0,
        STATIC = 1,
        BREATHING = 2,
        SPECTRUM = 3,
        WAVE = 4,
        REACTIVE = 5,
        RIPPLE = 6,
        STARLIGHT = 7,
        CUSTOM = 8,
        WHEEL = 12,
    }
);

mask!(
    /// Scroll wheel features.
    ScrollMask {
        /// Tactile or free spin with 02/14.
        MODE = 0,
        /// Scroll acceleration 02/16 and its level 02/22.
        ACCELERATION = 1,
        /// Smart reel 02/17 and its threshold 02/23.
        SMART_REEL = 2,
        /// HaptiCore scroll: the enabled modes 15/0b. Implied by the
        /// ScrollModeV2 bits.
        HAPTIC = 3,
        /// ScrollModeV2: tactile.
        TACTILE_V2 = 4,
        /// ScrollModeV2: free spin.
        FREE_SPIN_V2 = 5,
        /// ScrollModeV2: micro steps.
        MICRO_V2 = 6,
    }
);

mask!(
    /// Analog and Hall-effect key features.
    AnalogMask {
        ACTUATION = 0,
        RAPID_TRIGGER = 1,
        CONTINUOUS_RAPID_TRIGGER = 2,
        SNAP_TAP = 3,
        DEAD_ZONE = 4,
        DUAL_KEY_PRIORITY = 5,
    }
);

mask!(
    /// OLED settings (class 17).
    OledMask {}
);

mask!(
    /// Laptop extras.
    LaptopMask {
        FN_KEY = 0,
        TOUCHPAD_LED = 1,
        MUTE_LEDS = 2,
        BOOT_ANIMATION = 3,
        MINI_LED = 4,
    }
);

mask!(
    /// Dock and charger features.
    DockMask {
        /// 00/bb: the charging state of the docked device.
        CHARGE_STATUS = 0,
        /// 03/0f, 03/8f: the dock's LED follows the docked device.
        LED_SYNC = 1,
        /// 03/10, 03/90: the charging lighting effect on or off.
        CHARGING_EFFECT = 2,
        /// 00/bf: the devices paired with the receiver inside (read only).
        PAIRED = 3,
    }
);

mask!(
    /// Controller settings (class 0c and 00/53, `cap::controller`).
    ControllerMask {
        /// 0c/05, 0c/85: the sticks' dead zones.
        DEADZONE = 0,
        /// 0c/02, 0c/82: the sticks' sensitivity.
        SENSITIVITY = 1,
        /// 0c/15, 0c/95 trigger mode, 0c/13, 0c/93 analog range, 0c/16,
        /// 0c/96 digital (hair) trigger.
        TRIGGERS = 2,
        /// 0c/1b, 0c/9b: SOCD cleaning of the d-pad.
        SOCD = 3,
        /// 0c/17, 0c/97: ignore the d-pad's diagonals.
        DPAD = 4,
        /// 0c/06, 0c/86: vibration strength of the four motors.
        VIBRATION = 5,
        /// 0c/1c, 0c/9c: the safe / standard switch.
        MODE_SWITCH = 6,
        /// 0c/12, 0c/92: the sticks' circularity.
        CIRCULARITY = 7,
        /// 00/53, 00/d3: how the controller enumerates (HID, Xbox,
        /// XInput).
        USB_MODE = 8,
    }
);

mask!(
    /// Audio operations.
    AudioMask {
        SIDETONE = 0,
        MIC_MUTE = 1,
        ANC = 2,
        EQ_PRESET = 3,
        CUSTOM_EQ = 4,
        VOLUME = 5,
        AUTO_OFF = 6,
        VOICE_PROMPTS = 7,
    }
);

mask!(
    /// UVC processing-unit and camera-terminal controls.
    CameraMask {
        BRIGHTNESS = 0,
        CONTRAST = 1,
        SATURATION = 2,
        SHARPNESS = 3,
        GAIN = 4,
        WHITE_BALANCE = 5,
        EXPOSURE = 6,
        FOCUS = 7,
        ZOOM = 8,
        PAN_TILT = 9,
    }
);

/// How the charging state (07/84) is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeEnc {
    /// 0 or 1.
    Bool,
    /// 0..=6: 1 charging, 4 fast charging, 5 full, 6 at the charge limit.
    Enum,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeUnit {
    Seconds,
    Minutes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Big,
    Little,
}

/// How a percentage becomes a byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    Ceil,
    HalfUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiCmd {
    /// The stage table, 04/06 and 04/86.
    Stages0406,
    /// One value, 04/05 and 04/85.
    Single0405,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollingCmd {
    /// 00/05: one byte, 1000 / rate.
    Legacy05,
    /// 00/0e: per profile.
    Profile0e,
    /// 00/40: HyperPolling, 8000 / rate.
    Hyper40,
}

/// Smart tracking implementations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackingEngine {
    /// Smart tracking with a symmetric or asymmetric lift-off and landing
    /// distance (the Viper V4 Pro's).
    AsymmetricLift,
    /// The older engine: state, lift setting, configuration.
    LiftSetting,
    Pixart,
    /// The PixArt 3349 engine (state and configuration only).
    Pixart3349,
    SmartPixart,
    Philips,
}

/// A physical button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonDef {
    pub id: u8,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysRead {
    /// One key per request, 02/8d.
    Single8d,
    /// Several keys per request, 02/9e.
    Batch9e,
    /// One key per request with its actuation, 02/92 (the read of 02/12).
    Single92,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysWrite {
    /// 02/0d.
    Assign0d,
    /// 02/12, analog keyboards.
    Analog12,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightFamily {
    /// Class 0f (extended matrix effects).
    L0f,
    /// Class 03 (standard effects).
    L03,
    /// Class 03 on a single LED.
    L03Single,
    /// Class 03 on laptop keyboards: a custom frame is sent row by row
    /// (03/0b), then shown with 03/0a.
    Laptop03,
    /// Class 03 on laptop keyboards whose firmware shows a custom frame as
    /// its rows (03/0b) arrive, without 03/0a.
    Laptop03Direct,
    /// As [`LightFamily::Laptop03Direct`], with the frame rows sent to the
    /// entry's auxiliary collection ([`AuxChannel`]); the other commands
    /// stay on the main one.
    Laptop03Batch,
}

/// An LED region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub id: u8,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrightnessKind {
    /// Stored by the device.
    Hw,
    /// Scaled into the colours by the host.
    Software,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameModeCmd {
    /// The game-mode LED, 03/00 LED 8.
    Led0300,
    /// 00/5a and 00/5d.
    Selection5a,
    /// 00/08 on laptops.
    Laptop08,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DongleLedKind {
    /// Three indicator LEDs, 07/15 and 07/95.
    Three0715,
    /// One indicator LED, 07/10.
    Single0710,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalogUnits {
    OneByte,
    TwoByte,
}

/// A laptop performance mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerfMode {
    pub id: u8,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanKind {
    Pwm,
    CoolingPad,
    CoreX,
}

/// A fixed fan mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanPreset {
    pub id: u8,
    pub name: &'static str,
}

/// A cooling mode of the Hanbo AIO's pump or fans: the id the firmware
/// runs, and our name for it. It is sent with a duty cycle of the user's
/// choice within `cap::aio::AIO_DUTY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AioMode {
    pub id: u8,
    pub name: &'static str,
}

/// A hardware EQ preset: the id the device stores, and our name for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EqPreset {
    pub id: u8,
    pub name: &'static str,
}

/// One setting or group of settings, with what the code needs to encode
/// its commands and what the UI needs to draw it (docs/devices.md, "Capability families").
///
/// Identity (firmware, serial, edition) is not a capability: every
/// 90-byte report device has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// 07/80, 07/84 on the 90-byte report and the 64-byte class/id reports; on the other audio
    /// families their own battery and charging reads (`charge` is then
    /// `Bool`).
    Battery { charge: ChargeEnc },
    /// 07/03, 07/83; 07/08 when `toggle` (auto sleep on/off).
    Sleep {
        unit: TimeUnit,
        range: Span<u16>,
        toggle: bool,
        order: ByteOrder,
    },
    /// 07/01, 07/81, in percent.
    LowBattery { range: Span<u8>, round: Rounding },
    /// 07/0b: dim the backlight after `minutes`, to `level`.
    Dim { minutes: Span<u16>, level: u8 },
    /// 07/13.
    SmartDimming,
    /// 07/95 with one byte.
    LowPowerState,
    /// 04/06, 04/86, 04/05, 04/85.
    Dpi {
        min: u16,
        max: u16,
        step: u16,
        xy: bool,
        stages: u8,
        cmd: DpiCmd,
    },
    /// 00/05, 00/0e, 00/40 and their reads; `rates` in Hz, ascending.
    Polling {
        cmd: PollingCmd,
        rates: &'static [u16],
    },
    /// 0b/03, 0b/05, 0b/0b.
    Tracking { engine: TrackingEngine },
    /// 0b/14, in degrees.
    Rotation { range: Span<i8> },
    /// 0b/10, 0b/11.
    DynamicSensitivity,
    /// 02/0c, 02/8c.
    Buttons {
        ids: &'static [ButtonDef],
        hypershift: bool,
        side_plate: bool,
    },
    /// 02/0d, 02/8d, 02/9e, 02/12.
    Keys {
        read: KeysRead,
        write: KeysWrite,
        layers: u8,
        keypad: bool,
    },
    /// 05/81, 05/84, 05/04, 05/02, 05/03.
    Profiles { slots: u8 },
    /// Class 0f or 03 lighting. `matrix` is (rows, columns) for per-key
    /// devices.
    Lighting {
        family: LightFamily,
        regions: &'static [Region],
        effects: EffectMask,
        brightness: BrightnessKind,
        matrix: Option<(u8, u8)>,
    },
    /// 03/00 LED 8, 00/5a, 00/5d or 00/08.
    GameMode { cmd: GameModeCmd },
    /// 07/15, 07/95, 07/10.
    DongleLeds { kind: DongleLedKind },
    /// 07/10.
    IndicatorLed,
    /// 07/96.
    LinkQuality,
    /// 02/14, 02/16, 02/17, 02/22, 02/23, 02/30, 15/0b.
    Scroll { features: ScrollMask },
    /// 02/19, 02/1a, 02/20, 02/27, 02/2c, 02/28, 02/31.
    Analog {
        units: AnalogUnits,
        /// The deepest raw point a key takes, in `units` (45864 = 2.8 mm
        /// on the low-profile Huntsman, 65520 or 65535 = 4.0 mm on the
        /// other two-byte boards). `None` on boards without actuation
        /// settings.
        travel: Option<u16>,
        features: AnalogMask,
        /// The raw bottom dead zone levels `02/28` is sent, shallow to
        /// deep: only these, not the numbers between them; `Some` with
        /// [`AnalogMask::DEAD_ZONE`] only.
        dead_zone: Option<&'static [u8]>,
    },
    /// Class 17.
    Oled { features: OledMask },
    /// 00/b9 (read only).
    SidePlate,
    /// 00/b7 (read only).
    WristRest,
    /// 0d/80, 0d/02, 0d/01, 0d/88, 0d/07, 0d/09.
    Thermal {
        fans: u8,
        modes: &'static [PerfMode],
        rpm: Span<u16>,
        custom_levels: bool,
        gpu_mode: bool,
    },
    /// 07/12, 07/92, in percent.
    ChargeLimit { range: Span<u8> },
    /// 07/0f, 07/8f.
    PowerBits { mask: u32 },
    /// 02/06, 00/59, 18/04, 0f/18, 0d/0e.
    LaptopMisc { features: LaptopMask },
    /// 00/bb, 03/0f, 03/10, 00/bf.
    Dock { features: DockMask },
    /// Auxiliary channel frames, 0f/08, 0f/88, 00/b5, 07/8e.
    Argb { ports: u8, frame_len: u16 },
    /// Class 0d variants.
    Fans {
        kind: FanKind,
        fans: &'static [u8],
        /// The firmware presets; none on the cooling pad, whose slots
        /// take a speed of the user's.
        presets: &'static [FanPreset],
    },
    /// 16/25: the intensity level numbers the firmware takes.
    Haptics { levels: Span<u8> },
    /// The Hanbo AIO's 64-byte commands: pump and fan modes,
    /// liquid temperature and speeds, pump-cap and fan LEDs.
    Aio {
        modes: &'static [AioMode],
        /// LEDs on the pump cap.
        pump_leds: u8,
        /// Fan LED strips, and LEDs on each.
        fan_strips: u8,
        fan_leds: u8,
    },
    /// Class 0c, 00/53.
    Controller { features: ControllerMask },
    /// Per audio family.
    Audio {
        ops: AudioMask,
        eq_presets: &'static [EqPreset],
    },
    /// Kernel-streaming properties.
    Camera { controls: CameraMask },
    /// Ripsaw report 0x5A.
    Capture,
    /// 00/04, 00/84: read, and set back to normal only.
    DeviceMode,
}
