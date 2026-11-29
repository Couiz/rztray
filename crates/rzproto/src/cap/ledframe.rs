//! Lighting frames sent as an output report on a second collection: the
//! Soma Pro.
//!
//! The chair's settings go over the 90-byte report in feature report 16 on
//! interface 2 (usage page 0x0C, usage 1); its stored effects and
//! brightness are ordinary class 0f lighting ([`super::light0f`]). Per-LED
//! colours go elsewhere: one output report (`WriteFile`) on the vendor
//! collection of the same interface (usage page 0xFF14, usage 1), the
//! entry's auxiliary collection:
//!
//! ```text
//! [0x17, 00 84 00 01 00 57, rgb x 176, 0...]   781 bytes, report id included
//! ```
//!
//! The header is the one Synapse writes before every frame; what its
//! bytes mean is not known (0x57 is not the LED count). The colours start
//! at byte 7, one RGB triple per LED of the 1 x 176 lighting matrix, and
//! the rest of the report is zero. Nothing comes back.
//!
//! [`set_static`] sends one frame of one colour, [`set_frame`] one of
//! per-LED colours. Each is sent once: nothing is resent or animated from
//! the host (no software animations, nothing in the background).
//! Synapse does not switch the chair to the custom-frame effect before
//! frames (its class skips `0f/02` effect 8 for this chair), so neither
//! do we.
//!
//! Untested on a chair: a frame needs a successful read of the lighting
//! effect first (the write-after-read rule, docs/protocol.md section 5), and it
//! cannot be read back (docs/protocol.md section 3.17). Open points: the
//! header's meaning, and whether the chair keeps a frame or falls back to
//! its stored effect after a while.

use super::{invalid, light0f};
use crate::catalog::{AuxChannel, Cap, DeviceInfo, LightFamily, ReportIo, TransportSpec};
use crate::effect::Rgb;
use crate::session::{SendAs, Session, Unreadable};
use crate::{Error, Result};

/// The bytes after the report id and before the colours.
pub const HEADER: [u8; 6] = [0x00, 0x84, 0x00, 0x01, 0x00, 0x57];

/// Where an entry's frames go and how many LEDs they hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// The output report's id.
    pub report_id: u8,
    /// The report's length after the id.
    pub len: u16,
    /// The LEDs a frame sets: the lighting matrix's.
    pub leds: u16,
}

impl Params {
    /// The entry's frame: an auxiliary collection that takes output
    /// reports, beside class 0f lighting with a matrix.
    pub fn of(info: &DeviceInfo) -> Option<Params> {
        let TransportSpec::Hid {
            aux:
                Some(AuxChannel {
                    report_id,
                    len,
                    io: ReportIo::OutputInput,
                    ..
                }),
            ..
        } = info.transport
        else {
            return None;
        };
        let (rows, cols) = info.caps.iter().find_map(|c| match *c {
            Cap::Lighting {
                family: LightFamily::L0f,
                matrix: Some(m),
                ..
            } => Some(m),
            _ => None,
        })?;
        let room = len.saturating_sub(HEADER.len() as u16) / 3;
        let leds = (rows as u16 * cols as u16).min(room);
        (leds > 0).then_some(Params {
            report_id,
            len,
            leds,
        })
    }

    /// The output report of a frame, report id first: `colors` on the
    /// first LEDs, black on the rest.
    pub fn report(&self, colors: &[Rgb]) -> Vec<u8> {
        let mut b = vec![0u8; self.len as usize + 1];
        b[0] = self.report_id;
        b[1..=HEADER.len()].copy_from_slice(&HEADER);
        for (i, c) in colors.iter().take(self.leds as usize).enumerate() {
            let at = 1 + HEADER.len() + 3 * i;
            b[at..at + 3].copy_from_slice(&[c.0, c.1, c.2]);
        }
        b
    }
}

/// Whether the entry takes lighting frames this way.
pub fn has_frames(info: &DeviceInfo) -> bool {
    Params::of(info).is_some()
}

/// The session's frame parameters, else [`Error::Unsupported`].
pub fn params(s: &Session) -> Result<Params> {
    Params::of(s.info())
        .ok_or_else(|| Error::Unsupported(format!("{} takes no lighting frames", s.info().name)))
}

/// Sets per-LED colours once: `colors[i]` on LED `i`, at most
/// [`Params::leds`] of them; the LEDs after them go black. Needs a read of
/// the lighting effect first ([`light0f::effect`] of region 0) on
/// untested entries; the frame is not read back ([`Unreadable::Frame`]).
pub fn set_frame(s: &mut Session, colors: &[Rgb]) -> Result<()> {
    let p = params(s)?;
    if colors.is_empty() || colors.len() > p.leds as usize {
        return invalid(format!("a frame has 1..{} colours", p.leds));
    }
    // Says why there is no frame collection before anything else.
    s.aux()?;
    s.may_write_unreadable(Unreadable::Frame, Some(light0f::key(light0f::ALL.id, true)))?;
    let b = p.report(colors);
    s.aux()?.send(SendAs::Output, &b, false)
}

/// One colour on every LED, once.
pub fn set_static(s: &mut Session, color: Rgb) -> Result<()> {
    let p = params(s)?;
    set_frame(s, &vec![color; p.leds as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::catalog::{by_pid, HidChannel, Link};
    use crate::io::fake::{FakeDevice, FakeHid};
    use crate::session::Via;
    use crate::Error;

    const SOMA_PRO: u16 = 0x0f66;

    fn soma() -> &'static DeviceInfo {
        by_pid(SOMA_PRO).expect("the Soma Pro")
    }

    /// The Soma Pro over report 16, its frame collection on `frames`.
    fn session(frames: &FakeHid) -> (Session, FakeDevice) {
        let info = soma();
        let TransportSpec::Hid {
            channel: HidChannel::P25 { frame, .. },
            ..
        } = info.transport
        else {
            panic!("the Soma Pro talks the 90-byte report over HID");
        };
        let fake = FakeDevice::new(frame);
        fake.set_link(Link::Dongle);
        fake.answer(0x0f, 0x82, &[1, 0, 1, 0, 0, 1, 0, 0xff, 0]);
        let s = Session::with_io(info, Link::Dongle, Box::new(fake.clone()))
            .unwrap()
            .with_aux(Box::new(frames.clone()));
        (s, fake)
    }

    #[test]
    fn the_soma_pro_takes_176_leds_in_report_0x17() {
        let p = Params::of(soma()).unwrap();
        assert_eq!(
            p,
            Params {
                report_id: 0x17,
                len: 780,
                leds: 176
            }
        );
        let b = p.report(&[Rgb(1, 2, 3), Rgb(4, 5, 6)]);
        assert_eq!(b.len(), 781);
        assert_eq!(b[..13], [0x17, 0, 0x84, 0, 1, 0, 0x57, 1, 2, 3, 4, 5, 6]);
        assert!(b[13..].iter().all(|&x| x == 0));
        // More colours than LEDs: the extra ones are left out.
        let b = p.report(&vec![Rgb(9, 9, 9); 300]);
        assert_eq!(b.len(), 781);
        assert!(b[7..7 + 3 * 176].iter().all(|&x| x == 9));
        assert!(b[7 + 3 * 176..].iter().all(|&x| x == 0));
    }

    #[test]
    fn only_the_soma_pro_has_frames() {
        let with: Vec<u16> = crate::catalog::all()
            .filter(|d| has_frames(d))
            .map(|d| d.pid)
            .collect();
        assert_eq!(with, [SOMA_PRO]);
        // The verified devices and the ARGB controllers (feature-report
        // frames) are not among them.
        for pid in [
            crate::PID_WIRED,
            crate::PID_DONGLE,
            crate::KBD_PID_WIRED,
            crate::KBD_PID_DONGLE,
            0x0f1f,
        ] {
            assert!(!has_frames(by_pid(pid).unwrap()), "{pid:04x}");
        }
    }

    #[test]
    fn a_static_frame_goes_once_after_an_effect_read() {
        let frames = FakeHid::new();
        let (mut s, fake) = session(&frames);
        let red = Rgb(0xff, 0, 0);
        // Nothing read yet: nothing goes out.
        assert!(matches!(set_static(&mut s, red), Err(Error::NotRead(_))));
        assert!(frames.sent().is_empty());
        light0f::effect(&mut s, 0).unwrap();
        set_static(&mut s, red).unwrap();
        let sent = frames.sent();
        assert_eq!(sent.len(), 1);
        let (via, b) = &sent[0];
        assert_eq!(*via, Via::Report);
        assert_eq!(b.len(), 781);
        assert_eq!(b[..7], [0x17, 0, 0x84, 0, 1, 0, 0x57]);
        for i in 0..176 {
            assert_eq!(b[7 + 3 * i..10 + 3 * i], [0xff, 0, 0], "LED {i}");
        }
        assert!(b[7 + 3 * 176..].iter().all(|&x| x == 0));
        // The settings went over report 16; no effect was set.
        let lines = fake.sent_lines();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("0f/82 "), "{lines:?}");
        assert!(fake.frames().iter().all(|f| f.bytes[0] == 0x10));
    }

    #[test]
    fn frames_are_checked_before_sending() {
        let frames = FakeHid::new();
        let (mut s, _) = session(&frames);
        light0f::effect(&mut s, 0).unwrap();
        for n in [0, 177] {
            assert!(matches!(
                set_frame(&mut s, &vec![Rgb(1, 1, 1); n]),
                Err(Error::InvalidArgument(_))
            ));
        }
        s.set_read_only(true);
        assert!(matches!(
            set_static(&mut s, Rgb(1, 1, 1)),
            Err(Error::ReadOnly(_))
        ));
        assert!(frames.sent().is_empty());
        s.set_read_only(false);
        set_frame(&mut s, &[Rgb(0, 0, 0xff)]).unwrap();
        let b = &frames.sent()[0].1;
        assert_eq!(b[7..10], [0, 0, 0xff]);
        assert!(b[10..].iter().all(|&x| x == 0));
    }

    #[test]
    fn no_collection_or_no_frames_is_said() {
        // The Soma Pro without its frame collection.
        let info = soma();
        let fake = FakeDevice::new(info.p25().unwrap().0);
        fake.answer(0x0f, 0x82, &[1, 0, 1, 0, 0, 1, 0, 0xff, 0]);
        let mut s = Session::with_io(info, Link::Dongle, Box::new(fake.clone())).unwrap();
        light0f::effect(&mut s, 0).unwrap();
        fake.clear_log();
        match set_static(&mut s, Rgb(1, 2, 3)) {
            Err(Error::Unsupported(why)) => {
                assert!(why.contains("no auxiliary collection"), "{why}")
            }
            r => panic!("{r:?}"),
        }
        assert!(fake.sent().is_empty());
        // A device without frames.
        let fake = testing::fake();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(
            set_static(&mut m, Rgb(1, 2, 3)),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
    }
}
