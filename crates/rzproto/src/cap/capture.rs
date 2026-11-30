//! The Ripsaw HD capture card (report 0x5A): its audio mixer, the HDMI
//! input's status, and its firmware, serial number and edition.
//!
//! The card mixes five audio channels, each with a volume and a mute, in
//! the order its answers give them: the microphone plugged into it, its
//! speaker (headphone) output, the HDMI input's audio, the PC's audio
//! and the microphone as the PC hears it. Synapse's sliders are
//! percentages (its default is 80), so volumes are taken as 0..=100.
//! Mutes are written all five at once: [`set_mute`] reads them first, as
//! Synapse does, and changes only the one asked for.
//!
//! Before its first request to a device, a session sends Synapse's
//! "custom command init" report ([`ripsaw::INIT`]), once per device and
//! process. It is not a read: it is a fixed handshake (the chip vendor's
//! name) whose answer is not used. It carries no setting and no value,
//! and the card's reads need it, so it is marked as a read and read-only
//! sessions (a dump) send it too: the one request of a dump that is not
//! a read (docs/protocol.md, section 5). What it changes in the card
//! besides making it take the commands that follow is not known.
//!
//! The card is untested: a write needs a successful read first and is
//! read back afterwards (docs/protocol.md, section 5).
//!
//! Layouts: docs/protocol.md section 4.7, from Synapse's code; not
//! checked on hardware, in particular that answers carry their data from
//! byte 6 while requests put their arguments at byte 7.
//! [`SettingKey`] selectors: 1 the volumes, 2 the mutes, 3 the init
//! report (recorded once sent).

use std::fmt;

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, DeviceInfo, HidChannel, TransportSpec};
use crate::io::{Collection, Found};
use crate::proto::ripsaw::{self, cmd, LEN};
use crate::session::Session;
use crate::Result;

const VOLUMES: SettingKey = SettingKey::new(CapKind::Capture, 1);
const MUTES: SettingKey = SettingKey::new(CapKind::Capture, 2);
const INIT: SettingKey = SettingKey::new(CapKind::Capture, 3);

/// The highest volume.
pub const VOLUME_MAX: u8 = 100;

/// One of the card's five audio channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    /// The microphone plugged into the card.
    Mic,
    /// The speaker (headphone) output.
    Speaker,
    /// The HDMI input's audio.
    Hdmi,
    /// The PC's audio.
    Pc,
    /// The microphone as the PC hears it.
    PcMic,
}

impl Channel {
    /// Every channel, in the order of the card's answers.
    pub const ALL: [Channel; 5] = [
        Channel::Mic,
        Channel::Speaker,
        Channel::Hdmi,
        Channel::Pc,
        Channel::PcMic,
    ];

    /// The name in messages and on rzctl's command line.
    pub fn name(self) -> &'static str {
        match self {
            Channel::Mic => "mic",
            Channel::Speaker => "speaker",
            Channel::Hdmi => "hdmi",
            Channel::Pc => "pc",
            Channel::PcMic => "pc-mic",
        }
    }

    pub fn parse(w: &str) -> Option<Channel> {
        let w = w.to_ascii_lowercase();
        Channel::ALL.into_iter().find(|c| c.name() == w)
    }

    /// Its place in the card's answers and in the mutes it is sent.
    fn index(self) -> usize {
        self as usize
    }

    /// The command that sets its volume.
    fn set_volume_cmd(self) -> u8 {
        match self {
            Channel::Mic => cmd::MIC_VOLUME,
            Channel::Speaker => cmd::SPEAKER_VOLUME,
            Channel::Hdmi => cmd::HDMI_VOLUME,
            Channel::Pc => cmd::PC_VOLUME,
            Channel::PcMic => cmd::PC_MIC_VOLUME,
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The five volumes, in the order of [`Channel::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volumes(pub [u8; 5]);

impl Volumes {
    pub fn get(&self, c: Channel) -> u8 {
        self.0[c.index()]
    }
}

/// The five mutes, in the order of [`Channel::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mutes(pub [bool; 5]);

impl Mutes {
    pub fn get(&self, c: Channel) -> bool {
        self.0[c.index()]
    }

    pub fn set(&mut self, c: Channel, on: bool) {
        self.0[c.index()] = on;
    }
}

/// What the HDMI input receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HdmiInput {
    pub connected: bool,
    pub width: u16,
    pub height: u16,
    pub fps: u8,
}

/// `1920x1080 at 60 fps`, or `not connected`.
impl fmt::Display for HdmiInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.connected {
            return f.write_str("not connected");
        }
        write!(f, "{}x{} at {} fps", self.width, self.height, self.fps)
    }
}

/// The firmware version: major, minor, internal, reserved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Firmware(pub [u8; 4]);

/// `major.minor.internal`, then `.reserved` when it is not 0. Synapse
/// shows each byte as a character, so a byte that is a printable ASCII
/// character is shown as one, else as a number.
impl fmt::Display for Firmware {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts = if self.0[3] == 0 { 3 } else { 4 };
        for (i, &b) in self.0[..parts].iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            if b.is_ascii_graphic() {
                write!(f, "{}", b as char)?;
            } else {
                write!(f, "{b}")?;
            }
        }
        Ok(())
    }
}

/// Whether an entry talks the Ripsaw's report 0x5A.
pub fn is_ripsaw(info: &DeviceInfo) -> bool {
    matches!(
        info.transport,
        TransportSpec::Hid {
            channel: HidChannel::Ripsaw,
            ..
        }
    )
}

/// The collection a session of a Ripsaw link would most likely talk
/// through (the best fit for report 0x5A), for listings.
pub fn collection(f: &Found) -> Option<&Collection> {
    if !f.info.is_some_and(is_ripsaw) {
        return None;
    }
    f.candidates(&ripsaw::CHANNEL.shape).first().copied()
}

// ---- the requests -----------------------------------------------------------------

/// Sends a request (after the init report, the first time) and returns
/// the answer, data from byte 6.
fn send(s: &mut Session, cmd: u8, args: &[u8], read: bool) -> Result<[u8; LEN]> {
    ready(s)?;
    let req = ripsaw::request(cmd, args)?;
    ripsaw::exchange(&mut s.port(), &req, read)
}

fn get(s: &mut Session, cmd: u8) -> Result<[u8; LEN]> {
    send(s, cmd, &[], true)
}

/// Sends the init report unless this device had it already.
fn ready(s: &mut Session) -> Result<()> {
    if s.ledger().has(INIT) {
        return Ok(());
    }
    init(s)
}

/// Sends Synapse's "custom command init" report ([`ripsaw::INIT`]) now,
/// even when it went before. The other requests send it on their own the
/// first time; this is for a card that was replugged.
pub fn init(s: &mut Session) -> Result<()> {
    params(s)?;
    s.reading(INIT, |s| {
        // Marked as a read although it reads nothing, so that a
        // read-only session can read the card (the module documentation).
        ripsaw::exchange(&mut s.port(), &ripsaw::INIT, true).map(drop)
    })
}

fn volumes_0b(s: &mut Session) -> Result<Volumes> {
    let a = get(s, cmd::VOLUMES)?;
    let mut v = [0u8; 5];
    v.copy_from_slice(&ripsaw::data(&a)[..5]);
    Ok(Volumes(v))
}

fn mutes_26(s: &mut Session) -> Result<Mutes> {
    let a = get(s, cmd::MUTES)?;
    let mut m = [false; 5];
    for (m, &b) in m.iter_mut().zip(ripsaw::data(&a)) {
        *m = b != 0;
    }
    Ok(Mutes(m))
}

// ---- the session API ----------------------------------------------------------------

/// Checks the entry has the capability.
pub fn params(s: &Session) -> Result<()> {
    s.need(CapKind::Capture).map(drop)
}

/// The five volumes.
pub fn volumes(s: &mut Session) -> Result<Volumes> {
    params(s)?;
    s.reading(VOLUMES, volumes_0b)
}

/// Sets one channel's volume, 0..=[`VOLUME_MAX`]: the channel's own
/// command with the value in byte 7.
pub fn set_volume(s: &mut Session, c: Channel, volume: u8) -> Result<()> {
    params(s)?;
    if volume > VOLUME_MAX {
        return invalid(format!("volume must be 0..{VOLUME_MAX}"));
    }
    s.may_write(VOLUMES)?;
    send(s, c.set_volume_cmd(), &[volume], false)?;
    s.kept(VOLUMES, volume, |s| volumes_0b(s).map(|v| v.get(c)))
}

/// The five mutes.
pub fn mutes(s: &mut Session) -> Result<Mutes> {
    params(s)?;
    s.reading(MUTES, mutes_26)
}

/// Sets the five mutes at once: bytes 7..=11 in the order of
/// [`Channel::ALL`], 1 for muted.
pub fn set_mutes(s: &mut Session, m: Mutes) -> Result<()> {
    params(s)?;
    s.may_write(MUTES)?;
    let args = m.0.map(u8::from);
    send(s, cmd::SET_MUTES, &args, false)?;
    s.kept(MUTES, m, mutes_26)
}

/// Mutes or unmutes one channel: reads the five mutes and writes them
/// back with that one changed, as Synapse does.
pub fn set_mute(s: &mut Session, c: Channel, on: bool) -> Result<()> {
    let mut m = mutes(s)?;
    m.set(c, on);
    set_mutes(s, m)
}

/// What the HDMI input receives.
pub fn hdmi(s: &mut Session) -> Result<HdmiInput> {
    params(s)?;
    let a = get(s, cmd::HDMI_STATUS)?;
    let (connected, width, height, fps) = ripsaw::hdmi_status(&a);
    Ok(HdmiInput {
        connected,
        width,
        height,
        fps,
    })
}

pub fn firmware(s: &mut Session) -> Result<Firmware> {
    params(s)?;
    let a = get(s, cmd::FIRMWARE)?;
    let mut f = [0u8; 4];
    f.copy_from_slice(&ripsaw::data(&a)[..4]);
    Ok(Firmware(f))
}

/// The serial number: two reads of 7 and 8 characters.
pub fn serial(s: &mut Session) -> Result<String> {
    params(s)?;
    let high = get(s, cmd::SERIAL_HIGH)?;
    let low = get(s, cmd::SERIAL_LOW)?;
    Ok(ripsaw::serial(&high, &low))
}

/// The two edition bytes (their meaning is not known).
pub fn edition(s: &mut Session) -> Result<(u8, u8)> {
    params(s)?;
    let a = get(s, cmd::EDITION)?;
    let d = ripsaw::data(&a);
    Ok((d[0], d[1]))
}

/// `80 %` or `80 %, muted`.
pub fn describe(volume: u8, muted: bool) -> String {
    if muted {
        format!("{volume} %, muted")
    } else {
        format!("{volume} %")
    }
}

/// The readings of a dump: the init report, firmware, edition, the HDMI
/// input, the volumes and the mutes. Not the serial number, which
/// identity readings mask. Only reads.
pub fn dump(s: &mut Session, _cap: &Cap, out: &mut Readings) {
    out.read(s, "custom command init", |s| {
        let before = s.ledger().has(INIT);
        params(s)?;
        ready(s)?;
        Ok(if before { "sent before" } else { "sent" }.into())
    });
    out.read(s, "firmware", |s| firmware(s).map(|f| f.to_string()));
    out.read(s, "edition", |s| {
        edition(s).map(|(a, b)| format!("{a:02x} {b:02x}"))
    });
    out.read(s, "HDMI input", |s| hdmi(s).map(|h| h.to_string()));
    out.read(s, "volumes", |s| {
        volumes(s).map(|v| {
            let all: Vec<String> = Channel::ALL
                .iter()
                .map(|&c| format!("{c} {}", v.get(c)))
                .collect();
            all.join(", ")
        })
    });
    out.read(s, "mutes", |s| {
        mutes(s).map(|m| {
            let on: Vec<&str> = Channel::ALL
                .iter()
                .filter(|&&c| m.get(c))
                .map(|c| c.name())
                .collect();
            if on.is_empty() {
                "none".into()
            } else {
                on.join(", ")
            }
        })
    });
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::cap::testing::{self, TEST_MOUSE};
    use crate::catalog::{by_pid, Link};
    use crate::io::fake::{Answer, FakeHid};
    use crate::proto::ripsaw::{INIT as INIT_REPORT, REPORT_ID};
    use crate::session::Via;
    use crate::Error;

    fn ripsaw() -> &'static DeviceInfo {
        by_pid(0x0d03).expect("the Ripsaw HD")
    }

    /// What the fake card keeps.
    #[derive(Debug)]
    struct Card {
        volumes: [u8; 5],
        mutes: [u8; 5],
        /// Whether writes change anything.
        keeps: bool,
    }

    /// A fake card: answers each request with the next get of report
    /// 0x5A, from the state it keeps.
    fn card() -> (FakeHid, Arc<Mutex<Card>>) {
        let state = Arc::new(Mutex::new(Card {
            volumes: [80, 70, 60, 50, 40],
            mutes: [0, 1, 0, 0, 0],
            keeps: true,
        }));
        let fake = FakeHid::features_only();
        let st = state.clone();
        fake.respond(move |via, b| {
            assert_eq!(via, Via::Feature);
            assert_eq!(b.len(), LEN);
            assert_eq!(b[0], REPORT_ID);
            let mut c = st.lock().unwrap();
            let mut a = [0u8; LEN];
            a[0] = REPORT_ID;
            a[1] = b[1];
            let data: Vec<u8> = match b[1] {
                cmd::VOLUMES => c.volumes.to_vec(),
                cmd::MUTES => c.mutes.to_vec(),
                cmd::SPEAKER_VOLUME..=cmd::PC_MIC_VOLUME => {
                    // Speaker, mic, HDMI, PC, PC mic: the set order.
                    let i = [1, 0, 2, 3, 4][usize::from(b[1] - cmd::SPEAKER_VOLUME)];
                    if c.keeps {
                        c.volumes[i] = b[7];
                    }
                    Vec::new()
                }
                cmd::SET_MUTES => {
                    if c.keeps {
                        c.mutes.copy_from_slice(&b[7..12]);
                    }
                    Vec::new()
                }
                cmd::HDMI_STATUS => vec![1, 0x00, 0x0f, 0x70, 0x08, 30],
                cmd::FIRMWARE => vec![1, 2, 7, 0],
                cmd::SERIAL_HIGH => b"RHD2101".to_vec(),
                cmd::SERIAL_LOW => b"23456789".to_vec(),
                cmd::EDITION => vec![2, 0],
                _ => Vec::new(),
            };
            a[6..6 + data.len()].copy_from_slice(&data);
            vec![Answer::Feature(a.to_vec())]
        });
        (fake, state)
    }

    fn session(fake: &FakeHid) -> Session {
        Session::with_io(ripsaw(), Link::Wired, Box::new(fake.clone())).unwrap()
    }

    /// The commands sent, as their byte [1].
    fn cmds(fake: &FakeHid) -> Vec<u8> {
        fake.sent().iter().map(|(_, b)| b[1]).collect()
    }

    #[test]
    fn the_init_report_goes_once_before_the_first_request() {
        let (fake, _) = card();
        let mut s = session(&fake);
        let v = volumes(&mut s).unwrap();
        assert_eq!(v, Volumes([80, 70, 60, 50, 40]));
        assert_eq!(v.get(Channel::Speaker), 70);
        let sent = fake.sent();
        assert_eq!(sent[0].1, INIT_REPORT);
        assert_eq!(
            sent[1].1,
            [0x5a, 0x0b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        // Each request is a set, then a get of report 0x5A.
        let frames = fake.frames();
        assert_eq!(frames.len(), 4);
        assert!(frames.iter().all(|f| f.via == Via::Feature));
        mutes(&mut s).unwrap();
        hdmi(&mut s).unwrap();
        assert_eq!(cmds(&fake), [b'I', 0x0b, 0x26, 0x2d]);
        // Again on request.
        init(&mut s).unwrap();
        assert_eq!(fake.sent().last().unwrap().1, INIT_REPORT);
        // A failed init is sent again.
        fake.fail_io(true);
        assert!(init(&mut s).is_err());
        fake.fail_io(false);
        fake.clear_log();
        volumes(&mut s).unwrap();
        assert_eq!(cmds(&fake), [b'I', 0x0b]);
    }

    #[test]
    fn reads_decode_the_answers_from_byte_6() {
        let (fake, _) = card();
        let mut s = session(&fake);
        let m = mutes(&mut s).unwrap();
        assert_eq!(m, Mutes([false, true, false, false, false]));
        assert!(m.get(Channel::Speaker));
        assert_eq!(
            hdmi(&mut s).unwrap(),
            HdmiInput {
                connected: true,
                width: 3840,
                height: 2160,
                fps: 30
            }
        );
        assert_eq!(hdmi(&mut s).unwrap().to_string(), "3840x2160 at 30 fps");
        let fw = firmware(&mut s).unwrap();
        assert_eq!(fw, Firmware([1, 2, 7, 0]));
        assert_eq!(fw.to_string(), "1.2.7");
        assert_eq!(Firmware(*b"103\0").to_string(), "1.0.3");
        assert_eq!(Firmware([1, 0, 3, 4]).to_string(), "1.0.3.4");
        assert_eq!(serial(&mut s).unwrap(), "RHD210123456789");
        assert_eq!(edition(&mut s).unwrap(), (2, 0));
        assert_eq!(
            HdmiInput {
                connected: false,
                width: 0,
                height: 0,
                fps: 0
            }
            .to_string(),
            "not connected"
        );
    }

    #[test]
    fn a_volume_is_written_after_a_read_and_read_back() {
        let (fake, card) = card();
        let mut s = session(&fake);
        assert!(matches!(
            set_volume(&mut s, Channel::Hdmi, 30),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        volumes(&mut s).unwrap();
        assert!(matches!(
            set_volume(&mut s, Channel::Hdmi, 101),
            Err(Error::InvalidArgument(_))
        ));
        fake.clear_log();
        set_volume(&mut s, Channel::Hdmi, 30).unwrap();
        let sent = fake.sent();
        assert_eq!(
            sent[0].1,
            [0x5a, 0x0e, 0, 0, 0, 0, 0, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(sent[1].1[1], 0x0b);
        assert_eq!(card.lock().unwrap().volumes, [80, 70, 30, 50, 40]);
        // Each channel has its own command.
        for (c, id) in [
            (Channel::Mic, 0x0d),
            (Channel::Speaker, 0x0c),
            (Channel::Pc, 0x0f),
            (Channel::PcMic, 0x10),
        ] {
            fake.clear_log();
            set_volume(&mut s, c, 0).unwrap();
            assert_eq!(fake.sent()[0].1[1], id, "{c}");
        }
        assert_eq!(card.lock().unwrap().volumes, [0, 0, 30, 0, 0]);
        // A card that keeps another value.
        card.lock().unwrap().keeps = false;
        assert!(matches!(
            set_volume(&mut s, Channel::Pc, 100),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn a_mute_writes_all_five_after_reading_them() {
        let (fake, card) = card();
        let mut s = session(&fake);
        set_mute(&mut s, Channel::PcMic, true).unwrap();
        let sent = fake.sent();
        assert_eq!(cmds(&fake), [b'I', 0x26, 0x27, 0x26]);
        assert_eq!(sent[2].1[7..12], [0, 1, 0, 0, 1]);
        assert!(sent[2].1[12..].iter().all(|&b| b == 0));
        assert_eq!(card.lock().unwrap().mutes, [0, 1, 0, 0, 1]);
        fake.clear_log();
        set_mute(&mut s, Channel::Speaker, false).unwrap();
        assert_eq!(fake.sent()[1].1[7..12], [0, 0, 0, 0, 1]);
        // A card that keeps another value.
        card.lock().unwrap().keeps = false;
        assert!(matches!(
            set_mute(&mut s, Channel::Mic, true),
            Err(Error::NotKept(_))
        ));
    }

    #[test]
    fn read_only_sessions_send_only_reads() {
        let (fake, _) = card();
        let mut s = session(&fake);
        s.set_read_only(true);
        volumes(&mut s).unwrap();
        mutes(&mut s).unwrap();
        fake.clear_log();
        assert!(matches!(
            set_volume(&mut s, Channel::Mic, 10),
            Err(Error::ReadOnly(_))
        ));
        assert!(matches!(
            set_mute(&mut s, Channel::Mic, true),
            Err(Error::ReadOnly(_))
        ));
        // The mute's read went out, its write did not.
        assert_eq!(cmds(&fake), [0x26]);
    }

    #[test]
    fn dump_reads_only() {
        let (fake, card) = card();
        let mut s = session(&fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        super::dump(&mut s, &ripsaw().caps[0], &mut out);
        let lines: Vec<(&str, &str)> = out
            .items
            .iter()
            .map(|r| (r.name.as_str(), r.value.as_ref().unwrap().as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                ("custom command init", "sent"),
                ("firmware", "1.2.7"),
                ("edition", "02 00"),
                ("HDMI input", "3840x2160 at 30 fps"),
                ("volumes", "mic 80, speaker 70, hdmi 60, pc 50, pc-mic 40"),
                ("mutes", "speaker"),
            ]
        );
        // The init report's frames are in its reading.
        assert_eq!(out.items[0].frames[0].bytes, INIT_REPORT);
        assert_eq!(
            cmds(&fake),
            [b'I', 0x16, 0x1c, 0x2d, 0x0b, 0x26],
            "{card:?}"
        );
        let mut again = Readings::default();
        super::dump(&mut s, &ripsaw().caps[0], &mut again);
        assert_eq!(again.items[0].value.as_ref().unwrap(), "sent before");
    }

    #[test]
    fn what_the_entry_lacks_is_refused() {
        let fake = testing::fake();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(volumes(&mut m), Err(Error::Unsupported(_))));
        assert!(matches!(init(&mut m), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_mute(&mut m, Channel::Mic, true),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn channels_by_name() {
        for c in Channel::ALL {
            assert_eq!(Channel::parse(c.name()), Some(c));
        }
        assert_eq!(Channel::parse("PC-Mic"), Some(Channel::PcMic));
        assert_eq!(Channel::parse("master"), None);
        assert_eq!(describe(80, false), "80 %");
        assert_eq!(describe(0, true), "0 %, muted");
    }

    #[test]
    fn the_ripsaw_entry_talks_report_5a() {
        assert!(is_ripsaw(ripsaw()));
        assert!(!is_ripsaw(&TEST_MOUSE));
        assert_eq!(ripsaw().caps, &[Cap::Capture]);
    }
}
