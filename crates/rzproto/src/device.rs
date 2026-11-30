//! The Viper V4 Pro as a type of its own: the API rzctl and rztray were
//! written against, kept until they move to [`Session`].
//! Every command is encoded by the capability modules ([`crate::cap`]);
//! this type calls them without the capability check and the
//! write-after-read rule, which a verified entry skips anyway, so the
//! mouse sees exactly the bytes it always did. Every layout was checked
//! against Synapse captures or a live device; GET and SET layouts
//! sometimes differ.

use std::io;
use std::marker::PhantomData;

use crate::action::{Action, Button, Layer};
use crate::cap::power::SleepSpec;
use crate::cap::{buttons, dongle, dpi, identity, invalid, polling, power, sensor};
use crate::catalog::{self, Category, ChargeEnc, DeviceInfo, Rounding, Span, Timing};
use crate::io::{FeatureIo, Standard, Transport};
use crate::proto::p25::{Command, Report, P25, TRANSACTION_ID};
use crate::session::Session;
use crate::{Link, Result};

pub use crate::cap::dongle::LedMode;
pub use crate::cap::dpi::{Dpi, DpiStages};
pub use crate::cap::identity::{DeviceMode, Firmware};
pub use crate::cap::power::Battery;
pub use crate::cap::sensor::{
    DynamicSensitivity, Rotation, Tracking, LANDING_RANGE, LIFT_OFF_RANGE, TRACKING_RANGE,
};

pub const DPI_MIN: u16 = 100;
pub const DPI_MAX: u16 = 50_000;
pub const MAX_DPI_STAGES: usize = 5;
pub const POLLING_RATES: [u16; 6] = [125, 500, 1000, 2000, 4000, 8000];
pub const SLEEP_RANGE: std::ops::RangeInclusive<u16> = 60..=900;
pub const LOW_BATTERY_RANGE: std::ops::RangeInclusive<u8> = 5..=100;
pub const ROTATION_RANGE: std::ops::RangeInclusive<i8> = -44..=44;

/// The verified entry of a category on a link: the cable's PID on a
/// cable, else the dongle's (never the keyboard's Bluetooth PID, which
/// carries no feature reports).
pub(crate) fn verified_entry(category: Category, link: Link) -> &'static DeviceInfo {
    let pid = match (category, link) {
        (Category::Keyboard, Link::Wired) => crate::KBD_PID_WIRED,
        (Category::Keyboard, _) => crate::KBD_PID_DONGLE,
        (_, Link::Wired) => crate::PID_WIRED,
        (_, _) => crate::PID_DONGLE,
    };
    catalog::by_pid(pid).expect("the verified entries are in the catalog")
}

/// Carries a legacy [`Transport`] as feature reports: through its own
/// [`Transport::feature_io`] when it has one, else as the standard frame.
struct Legacy<T: Transport>(T);

impl<T: Transport> FeatureIo for Legacy<T> {
    fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        match self.0.feature_io() {
            Some(io) => io.set_feature(buf),
            None => Standard(&mut self.0).set_feature(buf),
        }
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        match self.0.feature_io() {
            Some(io) => io.get_feature(buf),
            None => Standard(&mut self.0).get_feature(buf),
        }
    }
}

/// The Viper V4 Pro over a [`Transport`]: the calls the mouse was verified
/// with, each one encoded by a capability module.
///
/// A `Device` talks to whatever its transport reaches as the verified
/// entry, so the write-after-read rule never applies to it, and
/// [`Device::exchange`] and [`Device::command`] send a request as given.
/// rztray and rzctl do not use it: they open the connected product's own
/// entry with [`Session::open`]. It is public for
/// `tests/golden_frames.rs` and rzctl's tests, which check the frames the
/// two verified products are sent, byte for byte.
pub struct Device<T: Transport> {
    session: Session,
    _transport: PhantomData<T>,
}

impl<T: Transport + 'static> Device<T> {
    /// The mouse's channel: transaction id `0x1f` and the link's timing.
    pub fn new(transport: T) -> Self {
        Self::with_transaction_id(transport, TRANSACTION_ID)
    }

    /// A device that wants another transaction id than the mouse's `0x1f`
    /// (the BlackWidow V3 Pro uses `0x1f` on the cable but `0x9f` through
    /// its dongle).
    pub(crate) fn with_transaction_id(transport: T, transaction_id: u8) -> Self {
        let timing = Timing::for_link(transport.link());
        Self::with_p25(transport, P25::fixed(transaction_id, timing))
    }

    /// A device on a 90-byte report channel from the catalog. Frames other
    /// than the standard one need a transport with
    /// [`Transport::feature_io`].
    pub(crate) fn with_p25(transport: T, p25: P25) -> Self {
        let info = verified_entry(Category::Mouse, transport.link());
        Self::with_entry(transport, info, p25)
    }

    /// A device of a verified catalog entry.
    pub(crate) fn with_entry(transport: T, info: &'static DeviceInfo, p25: P25) -> Self {
        let link = transport.link();
        Device {
            session: Session::with_p25(info, link, Box::new(Legacy(transport)), p25),
            _transport: PhantomData,
        }
    }
}

impl<T: Transport> Device<T> {
    pub fn link(&self) -> Link {
        self.session.link()
    }

    /// The channel: frame, transaction ids and timing.
    pub fn p25(&self) -> &P25 {
        self.session
            .p25_engine()
            .expect("a Device is always built over the 90-byte report")
    }

    /// The session underneath, for the capability modules.
    pub(crate) fn session(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Sends a request and waits for the matching response, whatever its status.
    /// A raw command, outside the write-after-read rule: public for the
    /// frame tests only (see [`Device`]).
    pub fn exchange(&mut self, cmd: Command, args: &[u8]) -> Result<Report> {
        self.session.exchange(cmd, args)
    }

    /// Sends a request and returns the response data, failing on any status but OK.
    /// A raw command, like [`Device::exchange`].
    pub fn command(&mut self, cmd: Command, args: &[u8]) -> Result<Vec<u8>> {
        self.session.command(cmd, args)
    }

    // ---- identity ------------------------------------------------------------

    pub fn firmware(&mut self) -> Result<Firmware> {
        identity::firmware_87(&mut self.session)
    }

    /// The dongle's own firmware. Only answers over the dongle.
    pub fn dongle_firmware(&mut self) -> Result<Firmware> {
        identity::dongle_firmware_93(&mut self.session)
    }

    pub fn serial(&mut self) -> Result<String> {
        identity::serial_82(&mut self.session)
    }

    /// Edition id: 0 black, 128 white, others colour variants.
    pub fn edition(&mut self) -> Result<u8> {
        identity::edition_86(&mut self.session)
    }

    pub fn device_mode(&mut self) -> Result<DeviceMode> {
        identity::device_mode_84(&mut self.session)
    }

    pub fn set_device_mode(&mut self, mode: DeviceMode) -> Result<()> {
        identity::set_device_mode_04(&mut self.session, mode)
    }

    // ---- power ---------------------------------------------------------------

    pub fn battery(&mut self) -> Result<Battery> {
        power::battery_80(&mut self.session, ChargeEnc::Bool)
    }

    /// Idle time before the mouse sleeps, in seconds.
    pub fn sleep_timeout(&mut self) -> Result<u16> {
        // Without the auto-sleep switch there is always a time.
        Ok(power::sleep_83(&mut self.session, SleepSpec::MOUSE)?.unwrap_or_default())
    }

    pub fn set_sleep_timeout(&mut self, seconds: u16) -> Result<()> {
        if !SLEEP_RANGE.contains(&seconds) {
            return invalid(format!(
                "sleep timeout must be {}..={} seconds",
                SLEEP_RANGE.start(),
                SLEEP_RANGE.end()
            ));
        }
        power::set_sleep_03(&mut self.session, SleepSpec::MOUSE, Some(seconds))
    }

    /// Battery percentage at which the mouse enters low-power mode.
    pub fn low_battery_threshold(&mut self) -> Result<u8> {
        power::low_battery_81(&mut self.session)
    }

    pub fn set_low_battery_threshold(&mut self, percent: u8) -> Result<()> {
        if !LOW_BATTERY_RANGE.contains(&percent) {
            return invalid(format!(
                "low-battery threshold must be {}..={} %",
                LOW_BATTERY_RANGE.start(),
                LOW_BATTERY_RANGE.end()
            ));
        }
        power::set_low_battery_01(&mut self.session, Rounding::HalfUp, percent)
    }

    // ---- sensor --------------------------------------------------------------

    pub fn polling_rate(&mut self) -> Result<u16> {
        polling::rate_c0(&mut self.session)
    }

    pub fn set_polling_rate(&mut self, hz: u16) -> Result<()> {
        polling::set_rate_40(&mut self.session, &POLLING_RATES, hz)
    }

    pub fn dpi_stages(&mut self) -> Result<DpiStages> {
        dpi::stages_86(&mut self.session)
    }

    pub fn set_dpi_stages(&mut self, table: &DpiStages) -> Result<()> {
        let limits = dpi::Limits {
            min: DPI_MIN,
            max: DPI_MAX,
            stages: MAX_DPI_STAGES,
        };
        dpi::set_stages_06(&mut self.session, table, limits)
    }

    /// Replaces the stage table with a single stage, which is what Synapse
    /// does when you set one DPI value.
    pub fn set_dpi(&mut self, dpi: Dpi) -> Result<()> {
        self.set_dpi_stages(&DpiStages {
            active: 1,
            stages: vec![dpi],
        })
    }

    pub fn tracking(&mut self) -> Result<Tracking> {
        sensor::tracking_asym(&mut self.session)
    }

    /// Applies smart tracking the way Synapse does on this engine.
    pub fn set_tracking(&mut self, tracking: Tracking) -> Result<()> {
        sensor::set_tracking_asym(&mut self.session, tracking)
    }

    pub fn rotation(&mut self) -> Result<Rotation> {
        sensor::rotation_94(&mut self.session)
    }

    pub fn set_rotation(&mut self, r: Rotation) -> Result<()> {
        let range = Span::new(*ROTATION_RANGE.start(), *ROTATION_RANGE.end());
        sensor::set_rotation_14(&mut self.session, range, r)
    }

    pub fn dynamic_sensitivity(&mut self) -> Result<DynamicSensitivity> {
        sensor::dynamic_90(&mut self.session)
    }

    pub fn set_dynamic_sensitivity(&mut self, mode: DynamicSensitivity) -> Result<()> {
        sensor::set_dynamic_10(&mut self.session, mode)
    }

    // ---- buttons -------------------------------------------------------------

    pub fn button(&mut self, button: Button, layer: Layer) -> Result<Action> {
        buttons::button_8c(&mut self.session, button, layer)
    }

    pub fn set_button(&mut self, button: Button, layer: Layer, action: &Action) -> Result<()> {
        buttons::set_button_0c(&mut self.session, button, layer, action)
    }

    // ---- dongle --------------------------------------------------------------

    /// The three indicator LEDs on the dongle.
    pub fn dongle_leds(&mut self) -> Result<[LedMode; 3]> {
        dongle::leds_95(&mut self.session)
    }

    pub fn set_dongle_leds(&mut self, leds: [LedMode; 3]) -> Result<()> {
        dongle::set_leds_15(&mut self.session, leds)
    }

    /// Radio link quality as reported by the dongle (4 seen on a good link).
    pub fn link_quality(&mut self) -> Result<u8> {
        dongle::link_quality_96(&mut self.session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::fake::FakeDevice;
    use crate::proto::p25::REPORT_LEN;
    use crate::session::Dir;
    use crate::Error;

    fn fake(answers: &[((u8, u8), &[u8])]) -> FakeDevice {
        let f = FakeDevice::default();
        for ((class, id), data) in answers {
            f.answer(*class, *id, data);
        }
        f
    }

    #[test]
    fn decodes_live_readout() {
        // Responses read from a Viper V4 Pro.
        let fake = fake(&[
            ((0x00, 0x87), &[1, 3, 1, 0]),
            ((0x00, 0x82), b"XX0000T00001234\0\0\0\0\0\0\0"),
            ((0x00, 0xc0), &[1, 2]),
            ((0x07, 0x80), &[0, 0x92]),
            ((0x07, 0x84), &[0, 0]),
            ((0x07, 0x81), &[0x4d]),
            ((0x07, 0x83), &[0x01, 0x2c]),
            ((0x04, 0x86), &[1, 1, 1, 1, 0x06, 0x40, 0x06, 0x40, 0, 0]),
            ((0x0b, 0x83), &[0, 4, 1]),
            ((0x0b, 0x8b), &[0, 4, 4, 0]),
            ((0x0b, 0x85), &[0, 4, 0, 2, 1, 0, 0, 0, 0, 0]),
            ((0x0b, 0x94), &[1, 0, 0]),
            ((0x0b, 0x90), &[1, 0]),
            ((0x02, 0x8c), &[1, 0x60, 1, 6, 1, 6, 0, 0, 0, 0]),
            ((0x07, 0x95), &[2, 1, 3]),
        ]);
        let mut d = Device::new(fake);
        assert_eq!(d.firmware().unwrap().to_string(), "1.3.1.0");
        assert_eq!(d.serial().unwrap(), "XX0000T00001234");
        assert_eq!(d.polling_rate().unwrap(), 4000);
        assert_eq!(
            d.battery().unwrap(),
            Battery {
                percent: 57,
                charging: false
            }
        );
        assert_eq!(d.low_battery_threshold().unwrap(), 30);
        assert_eq!(d.sleep_timeout().unwrap(), 300);
        let stages = d.dpi_stages().unwrap();
        assert_eq!(
            stages,
            DpiStages {
                active: 1,
                stages: vec![Dpi { x: 1600, y: 1600 }]
            }
        );
        assert_eq!(
            d.tracking().unwrap(),
            Tracking::Asymmetric {
                lift_off: 3,
                landing: 2
            }
        );
        assert_eq!(
            d.rotation().unwrap(),
            Rotation {
                enabled: false,
                degrees: 0
            }
        );
        assert_eq!(d.dynamic_sensitivity().unwrap(), DynamicSensitivity::Off);
        assert_eq!(
            d.button(Button::BOTTOM, Layer::Normal).unwrap(),
            Action::Dpi(crate::action::DpiAction::CycleUp)
        );
        assert_eq!(
            d.dongle_leds().unwrap(),
            [LedMode::LinkQuality, LedMode::Battery, LedMode::PollingRate]
        );
    }

    #[test]
    fn encodes_writes_like_synapse() {
        let fake = FakeDevice::default();
        let mut d = Device::new(fake.clone());
        d.set_polling_rate(125).unwrap();
        d.set_low_battery_threshold(5).unwrap();
        d.set_sleep_timeout(300).unwrap();
        d.set_dpi_stages(&DpiStages {
            active: 1,
            stages: vec![Dpi { x: 400, y: 400 }, Dpi { x: 1234, y: 1234 }],
        })
        .unwrap();
        d.set_tracking(Tracking::Asymmetric {
            lift_off: 3,
            landing: 2,
        })
        .unwrap();
        d.set_rotation(Rotation {
            enabled: true,
            degrees: -5,
        })
        .unwrap();
        d.set_tracking(Tracking::Disabled).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/40 [new] n=2 0140",
                "07/01 [new] n=1 0d",
                "07/03 [new] n=2 012c",
                "04/06 [new] n=17 010102000190019000000104d204d20000",
                "0b/03 [new] n=3 000401",
                "0b/0b [new] n=4 00040400",
                "0b/05 [new] n=10 00040201000000000000",
                "0b/14 [new] n=3 0101fb",
                "0b/03 [new] n=3 000400",
            ]
        );
    }

    #[test]
    fn waits_out_busy() {
        let fake = fake(&[((0x07, 0x83), &[0x01, 0x2c])]);
        fake.busy(1);
        let mut d = Device::new(fake.clone());
        assert_eq!(d.sleep_timeout().unwrap(), 300);
        assert_eq!(fake.frames().len(), 3);
    }

    #[test]
    fn rejects_out_of_range() {
        let fake = FakeDevice::default();
        let mut d = Device::new(fake.clone());
        assert!(d.set_polling_rate(250).is_err());
        assert!(d
            .set_rotation(Rotation {
                enabled: true,
                degrees: 45
            })
            .is_err());
        assert!(d
            .set_tracking(Tracking::Asymmetric {
                lift_off: 3,
                landing: 3
            })
            .is_err());
        assert!(d.set_dpi(Dpi { x: 50, y: 50 }).is_err());
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn rejects_keyboard_only_actions() {
        use crate::action::{PowerAction, ProfileAction};
        let fake = FakeDevice::default();
        let mut d = Device::new(fake.clone());
        for a in [
            Action::Profile(ProfileAction::Next),
            Action::Power(PowerAction::Sleep),
            Action::Hypershift,
        ] {
            assert!(matches!(
                d.set_button(Button(1), Layer::Normal, &a),
                Err(Error::InvalidArgument(_))
            ));
        }
        assert!(fake.sent().is_empty());
        d.set_button(Button(1), Layer::Normal, &Action::DoubleClick)
            .unwrap();
        assert_eq!(fake.sent().len(), 1);
    }

    #[test]
    fn keeps_keyboard_functions_raw_on_the_mouse() {
        // A mouse button holding profile-next (fn 7), as Synapse can set it.
        let fake = fake(&[((0x02, 0x8c), &[1, 4, 0, 7, 1, 1])]);
        let mut d = Device::new(fake.clone());
        let a = d.button(Button(4), Layer::Normal).unwrap();
        assert_eq!(
            a,
            Action::Raw {
                fn_id: 7,
                data: vec![1]
            }
        );
        d.set_button(Button(4), Layer::Normal, &a).unwrap();
        assert_eq!(
            fake.sent_lines().last().unwrap(),
            "02/0c [new] n=10 01040007010100000000"
        );
    }

    /// A transport with only the legacy 90-byte interface.
    struct Plain(FakeDevice);

    impl Transport for Plain {
        fn set_feature(&mut self, report: &[u8; REPORT_LEN]) -> io::Result<()> {
            Transport::set_feature(&mut self.0, report)
        }

        fn get_feature(&mut self) -> io::Result<[u8; REPORT_LEN]> {
            Transport::get_feature(&mut self.0)
        }

        fn link(&self) -> Link {
            Link::Wired
        }
    }

    #[test]
    fn hid_buffers_are_report_id_0_and_the_report() {
        // Through the transport's own feature reports, and through the
        // 90-byte interface: the same buffers.
        let whole = fake(&[((0x07, 0x83), &[0x01, 0x2c])]);
        let plain = fake(&[((0x07, 0x83), &[0x01, 0x2c])]);
        fn run<T: Transport + 'static>(t: T) {
            let mut d = Device::new(t);
            d.set_polling_rate(125).unwrap();
            assert_eq!(d.sleep_timeout().unwrap(), 300);
        }
        run(whole.clone());
        run(Plain(plain.clone()));
        assert_eq!(whole.frames(), plain.frames());
        let frames = whole.frames();
        assert_eq!(frames.len(), 4);
        for (f, r) in frames
            .iter()
            .filter(|f| f.dir == Dir::Out)
            .zip(whole.sent())
        {
            assert_eq!(r.transaction_id, 0x1f);
            assert_eq!(f.bytes.len(), 91);
            assert_eq!(f.bytes[0], 0);
            assert_eq!(f.bytes[1..], r.to_bytes());
        }
    }
}
