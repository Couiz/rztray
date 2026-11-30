//! The shared audio opcode set: the commands Synapse sends to the
//! Macronix headsets (BlackShark V2 Pro 2023, Barracuda Pro and
//! Barracuda), the newer headsets in routed audio output reports
//! (Kraken V4, Kitty V3 Pro, BlackShark V3...) and the Kitty Bluetooth
//! headsets. The commands are the same in all three; only the framing
//! around them differs (docs/protocol.md section 4.3).
//!
//! A command is `[opcode, dir, len, args...]`: `dir` is 0 in a request
//! and 1 in its reply, `len` counts the bytes after the header. A read
//! asks with `[op, 0, 0]` and is answered with `[op, 1, n]` and `n` value
//! bytes. A write sends `[op, 0, n]` and `n` argument bytes and is
//! answered with `[op, 1, 1]` and one byte. A write's opcode is its
//! read's with bit 7 set, with exceptions (mic mute `55`/`e9`, the EQ
//! order and game/chat balance commands), so each command here names
//! both numbers.
//!
//! [`Framing`] is what a family adds: how a command travels and how its
//! reply is found among the input reports. This file has the commands and
//! their values; [`super::mxic`], [`super::p40out`] and [`super::kitty`]
//! the Macronix framing, the routed audio output reports and Bluetooth.
//!
//! From Synapse's code, not checked on hardware.

use std::fmt;

use super::FamilyChannel;
use crate::io::Shape;
use crate::session::Session;
use crate::{Error, Result};

/// The plain framing: no entry uses it yet. Assumed like the other
/// framings of the opcode set, 64-byte output and input reports.
pub(crate) const CHANNEL: FamilyChannel = FamilyChannel {
    name: "audio opcode reports",
    shape: Shape::output_input(64, 64),
    probe: None,
};

/// `dir` in a request.
pub const REQUEST: u8 = 0;
/// `dir` in a reply.
pub const REPLY: u8 = 1;
/// The header: opcode, dir, len.
pub const HEADER_LEN: usize = 3;
/// A reply length that only marks the reply: Synapse matches it in the
/// header, and the value is as long as the sub-frame that carries it.
pub const ANY_LEN: u8 = 255;

/// One command of the set: what a request carries and what its reply
/// holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub op: u8,
    /// Argument bytes in the request.
    pub args: u8,
    /// The reply header's length byte, and the value bytes in the
    /// reply: what a read returns; one byte, which Synapse does not look
    /// at, after most writes. [`ANY_LEN`] matches the header only, the
    /// value being as long as what came.
    pub reply: u8,
    /// Whether the command only reads. Read-only sessions send nothing
    /// else.
    pub read: bool,
    /// What the command reads or writes, for messages.
    pub name: &'static str,
}

impl Cmd {
    /// A read of `reply` bytes, without arguments.
    pub const fn get(op: u8, reply: u8, name: &'static str) -> Cmd {
        Cmd {
            op,
            args: 0,
            reply,
            read: true,
            name,
        }
    }

    /// A read that names what it reads with `args` bytes (an index).
    pub const fn get_with(op: u8, args: u8, reply: u8, name: &'static str) -> Cmd {
        Cmd {
            op,
            args,
            reply,
            read: true,
            name,
        }
    }

    /// A write of `args` bytes.
    pub const fn set(op: u8, args: u8, name: &'static str) -> Cmd {
        Cmd {
            op,
            args,
            reply: 1,
            read: false,
            name,
        }
    }

    /// The request's header, `[op, 0, args]`.
    pub const fn head(&self) -> [u8; 3] {
        [self.op, REQUEST, self.args]
    }

    /// The start of the reply's data that answers this command,
    /// `[op, 1, reply]`. Synapse matches all three bytes.
    pub const fn expect(&self) -> [u8; 3] {
        [self.op, REPLY, self.reply]
    }

    /// The whole request: header and arguments.
    pub fn request(&self, args: &[u8]) -> Result<Vec<u8>> {
        if args.len() != usize::from(self.args) {
            return Err(Error::InvalidArgument(format!(
                "{self} takes {} argument bytes, not {}",
                self.args,
                args.len()
            )));
        }
        let mut v = self.head().to_vec();
        v.extend_from_slice(args);
        Ok(v)
    }
}

/// `battery (21)`.
impl fmt::Display for Cmd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({:02x})", self.name, self.op)
    }
}

/// Every command of the set Synapse knows, by
/// the name of what it reads or writes. A `_SET` command's argument
/// layout is its `_GET`'s value layout unless it says otherwise.
pub mod cmd {
    use super::Cmd;

    // Identity.
    /// ASCII, 15 bytes.
    pub const SERIAL_GET: Cmd = Cmd::get(0x00, 15, "serial number");
    pub const EDITION_GET: Cmd = Cmd::get(0x01, 1, "edition");
    /// Six 4-byte versions: MC, DC, D2, DP, CT, AD.
    pub const FIRMWARE_GET: Cmd = Cmd::get(0x02, 24, "headset firmware");
    /// The product id, big-endian.
    pub const PRODUCT_GET: Cmd = Cmd::get(0x03, 2, "product id");
    pub const HARDWARE_ID_GET: Cmd = Cmd::get(0x04, 1, "hardware id");

    // Active noise cancellation: see [`super::Anc`].
    pub const ANC_GET: Cmd = Cmd::get(0x12, 1, "ANC read");
    pub const ANC_SET: Cmd = Cmd::set(0x92, 1, "ANC write");
    /// `[status, level]`, on the headsets with ANC levels.
    pub const ANC_LEVEL_GET: Cmd = Cmd::get(0x12, 2, "ANC and level read");
    /// The one write answered with two bytes, `[92 01 02 ..]`.
    pub const ANC_LEVEL_SET: Cmd = Cmd {
        op: 0x92,
        args: 2,
        reply: 2,
        read: false,
        name: "ANC and level write",
    };

    // Speaker EQ.
    /// The preset index: 0 default, 7 game, 8 music, 9 movie, 250..=254
    /// game titles, 255 custom on the Macronix headsets; 1 game, 2
    /// music, 3 movie on the first Barracuda dongles.
    pub const EQ_PRESET_GET: Cmd = Cmd::get(0x13, 1, "EQ preset read");
    pub const EQ_PRESET_SET: Cmd = Cmd::set(0x93, 1, "EQ preset write");
    /// Ten bands, one signed byte each, lowest frequency first.
    pub const EQ_BANDS_GET: Cmd = Cmd::get(0x15, 10, "EQ bands read");
    pub const EQ_BANDS_SET: Cmd = Cmd::set(0x95, 10, "EQ bands write");
    /// The bands of the EQ `[index]`: `[index, 10 bands]`.
    pub const EQ_INDEXED_BANDS_GET: Cmd = Cmd::get_with(0x15, 1, 11, "EQ bands of one EQ, read");
    pub const EQ_INDEXED_BANDS_SET: Cmd = Cmd::set(0x95, 11, "EQ bands of one EQ, write");
    /// The preset group: 0 default, 1 and 2.
    pub const EQ_GROUP_GET: Cmd = Cmd::get(0x1d, 1, "EQ preset group read");
    pub const EQ_GROUP_SET: Cmd = Cmd::set(0x9d, 1, "EQ preset group write");
    /// 0 or 1.
    pub const EQ_STATUS_GET: Cmd = Cmd::get(0x1e, 1, "EQ preset status read");
    pub const EQ_STATUS_SET: Cmd = Cmd::set(0x9e, 1, "EQ preset status write");
    /// Footstep EQ scaling: `[index, 10 bands]`.
    pub const FOOTSTEP_BANDS_GET: Cmd = Cmd::get(0x6b, 11, "footstep EQ read");
    pub const FOOTSTEP_BANDS_SET: Cmd = Cmd::set(0xeb, 11, "footstep EQ write");
    /// The cloud EQ list of `[index]`: `[index, prompt, enabled, active,
    /// cloud id, custom]`.
    pub const EQ_ORDER_GET: Cmd = Cmd::get_with(0x60, 1, 6, "EQ list read");
    pub const EQ_ORDER_SET: Cmd = Cmd::set(0xe0, 6, "EQ list write");
    /// 1 start, 2 stop.
    pub const EQ_ORDER_UPDATE: Cmd = Cmd::set(0xe1, 1, "EQ list update");

    // Mic.
    /// 0 default, 1 mic boost, 2 broadcast, 3 conference, 255 custom.
    pub const MIC_EQ_PRESET_GET: Cmd = Cmd::get(0x16, 1, "mic EQ preset read");
    pub const MIC_EQ_PRESET_SET: Cmd = Cmd::set(0x96, 1, "mic EQ preset write");
    /// Ten bands of 0..=10; Synapse maps its -10..=10 onto them in
    /// pairs ([`super::mic_band`]).
    pub const MIC_EQ_BANDS_GET: Cmd = Cmd::get(0x17, 10, "mic EQ bands read");
    pub const MIC_EQ_BANDS_SET: Cmd = Cmd::set(0x97, 10, "mic EQ bands write");
    /// 0 unmuted, 1 muted. The write is `e9`, not `d5`.
    pub const MIC_MUTE_GET: Cmd = Cmd::get(0x55, 1, "mic mute read");
    pub const MIC_MUTE_SET: Cmd = Cmd::set(0xe9, 1, "mic mute write");
    /// 0 off, 1 low, 2 high.
    pub const MIC_MODE_GET: Cmd = Cmd::get(0x56, 1, "mic mode read");
    pub const MIC_MODE_SET: Cmd = Cmd::set(0xd6, 1, "mic mode write");
    pub const MIC_GAIN_GET: Cmd = Cmd::get(0x57, 1, "mic gain read");
    pub const MIC_GAIN_SET: Cmd = Cmd::set(0xd7, 1, "mic gain write");

    // Sidetone: hearing one's own mic.
    /// 0 or 1.
    pub const SIDETONE_GET: Cmd = Cmd::get(0x18, 1, "sidetone read");
    pub const SIDETONE_SET: Cmd = Cmd::set(0x98, 1, "sidetone write");
    /// 0..=15. Synapse shows `ceil(raw / 15 * 100)` % and writes
    /// `floor(% / 100 * 15)`.
    pub const SIDETONE_LEVEL_GET: Cmd = Cmd::get(0x19, 1, "sidetone level read");
    pub const SIDETONE_LEVEL_SET: Cmd = Cmd::set(0x99, 1, "sidetone level write");

    // Power and link.
    /// 0 disconnected, 1 connected (the headset is on).
    pub const WIRELESS_GET: Cmd = Cmd::get(0x20, 1, "wireless link");
    /// Percent.
    pub const BATTERY_GET: Cmd = Cmd::get(0x21, 1, "battery");
    /// 0 not charging, 1 charging, 2 charging failed.
    pub const CHARGING_GET: Cmd = Cmd::get(0x2a, 1, "charging");
    /// Turning off without sound: the time, 0 when off. Synapse writes
    /// its minutes.
    pub const AUTO_OFF_GET: Cmd = Cmd::get(0x2c, 1, "auto off read");
    pub const AUTO_OFF_SET: Cmd = Cmd::set(0xac, 1, "auto off write");
    /// 0 range, 1 ultra-low latency.
    pub const HYPERSPEED_GET: Cmd = Cmd::get(0x5f, 1, "HyperSpeed mode read");
    pub const HYPERSPEED_SET: Cmd = Cmd::set(0xdf, 1, "HyperSpeed mode write");

    // Notifications and buttons.
    /// 0 or 1.
    pub const DND_GET: Cmd = Cmd::get(0x27, 1, "do not disturb read");
    pub const DND_SET: Cmd = Cmd::set(0xa7, 1, "do not disturb write");
    /// `[prompt]` -> `[prompt, on]`.
    pub const VOICE_PROMPT_GET: Cmd = Cmd::get_with(0x65, 1, 2, "voice prompt read");
    /// `[prompt, on]`.
    pub const VOICE_PROMPT_SET: Cmd = Cmd::set(0xe5, 2, "voice prompt write");
    /// What an incoming Bluetooth call does: 0 nothing, 1 lower the
    /// volume, 2 mute.
    pub const BT_CALL_GET: Cmd = Cmd::get(0x5d, 1, "Bluetooth call action read");
    pub const BT_CALL_SET: Cmd = Cmd::set(0xdd, 1, "Bluetooth call action write");
    /// 0 game/chat, 1 sidetone, 2 footstep, 3 Bluetooth volume, 47 none.
    pub const ROLLER_GET: Cmd = Cmd::get(0x6a, 1, "roller function read");
    pub const ROLLER_SET: Cmd = Cmd::set(0xea, 1, "roller function write");
    /// 0 EQ switch, 1 sidetone toggle.
    pub const BUTTON_GET: Cmd = Cmd::get(0xe3, 1, "button function read");
    pub const BUTTON_SET: Cmd = Cmd::set(0xe2, 1, "button function write");
    /// 0..=20: 0 game 100 % and chat 0 %, 10 both 100 %, 20 game 0 %
    /// and chat 100 %. Synapse's table gives the read the voice prompt
    /// write's number, `e5`.
    pub const BALANCE_GET: Cmd = Cmd::get(0xe5, 1, "game/chat balance read");
    pub const BALANCE_SET: Cmd = Cmd::set(0xe4, 1, "game/chat balance write");

    // Lighting.
    /// `[effect, colours...]`: 0 off, 1 static, 2 breathing, 3 spectrum,
    /// 4 wave, 8 custom, 9 fire, 10 audio-reactive, 12 wheel, 13
    /// starlight, 255 on. Synapse expects a reply length of 255
    /// ([`super::ANY_LEN`]), and writes as many bytes as the effect has.
    pub const CHROMA_EFFECT_GET: Cmd = Cmd::get(0x40, super::ANY_LEN, "lighting effect read");
    /// 0..=255.
    pub const CHROMA_BRIGHTNESS_GET: Cmd = Cmd::get(0x41, 1, "brightness read");
    pub const CHROMA_BRIGHTNESS_SET: Cmd = Cmd::set(0xc1, 1, "brightness write");
    pub const CHROMA_WDL_GET: Cmd = Cmd::get(0x43, 1, "lighting WDL read");
    pub const CHROMA_WDL_SET: Cmd = Cmd::set(0xc3, 1, "lighting WDL write");
    pub const FORCE_CHROMA_GET: Cmd = Cmd::get(0xe7, 1, "lighting control read");
    pub const FORCE_CHROMA_SET: Cmd = Cmd::set(0xe8, 1, "lighting control write");
    /// 0 off, 1..=3 modes, 255 on.
    pub const DONGLE_LED_GET: Cmd = Cmd::get(0x66, 1, "dongle LED read");
    pub const DONGLE_LED_SET: Cmd = Cmd::set(0xe6, 1, "dongle LED write");
}

/// The chroma effect write's opcode; its length is the effect's.
pub const OP_CHROMA_EFFECT_SET: u8 = 0xc0;
/// The Macronix dongles' remote mode, read and written with the bare
/// opcode (no dir or len): see [`super::mxic`].
pub const OP_REMOTE_GET: u8 = 0xe0;
pub const OP_REMOTE_SET: u8 = 0xe1;
/// Factory reset. Named so it is known; rzproto never sends it.
pub const OP_FACTORY_RESET: u8 = 0xef;

/// The record ids of the reports a headset sends by itself (a button
/// pressed, the battery changed): the opcodes of the matching reads.
/// Not used: nothing reads in the background.
pub mod event {
    pub const ANC: u8 = 0x12;
    pub const EQ_PRESET: u8 = 0x13;
    pub const SIDETONE: u8 = 0x18;
    pub const WIRELESS: u8 = 0x20;
    pub const BATTERY: u8 = 0x21;
    pub const CHARGING: u8 = 0x2a;
    pub const MIC_MUTE: u8 = 0x55;
}

// ---- values -----------------------------------------------------------------------

/// Active noise cancellation, one byte (the status of [`cmd::ANC_GET`],
/// either byte of [`cmd::ANC_LEVEL_GET`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anc {
    Off,
    /// On, at level 1..=10.
    Level(u8),
    /// Ambient (transparency) mode.
    Ambient,
    Other(u8),
}

impl Anc {
    pub const MAX_LEVEL: u8 = 10;

    pub fn from_code(b: u8) -> Anc {
        match b {
            0 => Anc::Off,
            1..=10 => Anc::Level(b),
            255 => Anc::Ambient,
            b => Anc::Other(b),
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Anc::Off => 0,
            Anc::Level(l) | Anc::Other(l) => l,
            Anc::Ambient => 255,
        }
    }
}

impl fmt::Display for Anc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Anc::Off => f.write_str("off"),
            Anc::Level(l) => write!(f, "on, level {l}"),
            Anc::Ambient => f.write_str("ambient"),
            Anc::Other(b) => write!(f, "{b:#04x}"),
        }
    }
}

/// The charging state of [`cmd::CHARGING_GET`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charging {
    No,
    Yes,
    Failed,
    Other(u8),
}

impl Charging {
    pub fn from_code(b: u8) -> Charging {
        match b {
            0 => Charging::No,
            1 => Charging::Yes,
            2 => Charging::Failed,
            b => Charging::Other(b),
        }
    }
}

/// A custom EQ band in dB as the Macronix headsets carry it: the low
/// byte of the signed value (two's complement).
pub fn band_byte(db: i8) -> u8 {
    db as u8
}

pub fn band_db(b: u8) -> i8 {
    b as i8
}

/// A mic EQ band: Synapse's -10..=10 onto the device's 0..=10, about
/// two steps per value (`-10` -> 0, `-9, -8` -> 1, ... `9, 10` -> 10).
pub fn mic_band(level: i8) -> u8 {
    let l = level.clamp(-10, 10) + 10;
    ((l + 1) / 2) as u8
}

// ---- framings ---------------------------------------------------------------------

/// One request to a [`Framing`].
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// The command's header: `[op, dir, len]` ([`Cmd::head`]), or a
    /// framing's bare command (Macronix remote mode, `[e1]`).
    pub head: &'a [u8],
    pub args: &'a [u8],
    /// The start of the reply's data that answers the request
    /// ([`Cmd::expect`]); `None` when nothing is waited for.
    pub expect: Option<&'a [u8]>,
    /// Whether the request only reads.
    pub read: bool,
}

/// How a family carries the opcode set: one per wire format.
pub trait Framing: Sync {
    /// The framing, in messages.
    fn name(&self) -> &'static str;

    /// Sends a request on the session's channel and returns its reply's
    /// data after `req.expect` (empty when it expects none). No answer,
    /// or none that matches, is an [`std::io::ErrorKind::TimedOut`]
    /// error. Read-only sessions send only reads. The write-after-read
    /// rule is the caller's: only the capability modules call this.
    fn exchange(&self, s: &mut Session, req: &Request<'_>) -> Result<Vec<u8>>;
}

/// Sends `cmd` with `args` and returns its reply's value: the bytes after
/// the reply's header, at least `cmd.reply` of them (more when the
/// framing's sub-frame carries more; any number for [`ANY_LEN`]).
pub(crate) fn send(f: &dyn Framing, s: &mut Session, cmd: Cmd, args: &[u8]) -> Result<Vec<u8>> {
    let req = cmd.request(args)?;
    let (head, args) = req.split_at(HEADER_LEN);
    let expect = cmd.expect();
    let v = f.exchange(
        s,
        &Request {
            head,
            args,
            expect: Some(&expect),
            read: cmd.read,
        },
    )?;
    if cmd.reply != ANY_LEN && v.len() < usize::from(cmd.reply) {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{cmd}: {} value bytes in the reply, {} expected",
                v.len(),
                cmd.reply
            ),
        )));
    }
    Ok(v)
}

/// A read's value, exactly `cmd.reply` bytes (all that came for
/// [`ANY_LEN`]).
pub(crate) fn get(f: &dyn Framing, s: &mut Session, cmd: Cmd) -> Result<Vec<u8>> {
    get_with(f, s, cmd, &[])
}

/// A read that names what it reads (an index).
pub(crate) fn get_with(f: &dyn Framing, s: &mut Session, cmd: Cmd, args: &[u8]) -> Result<Vec<u8>> {
    let mut v = send(f, s, cmd, args)?;
    if cmd.reply != ANY_LEN {
        v.truncate(usize::from(cmd.reply));
    }
    Ok(v)
}

/// A read of one byte.
pub(crate) fn get_byte(f: &dyn Framing, s: &mut Session, cmd: Cmd) -> Result<u8> {
    Ok(get(f, s, cmd)?[0])
}

/// A write. Its reply's one byte is not checked: Synapse does not look
/// at it, and what it means is not known.
pub(crate) fn set(f: &dyn Framing, s: &mut Session, cmd: Cmd, args: &[u8]) -> Result<()> {
    send(f, s, cmd, args).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_are_reads_with_bit_7_but_for_the_exceptions() {
        let pairs = [
            (cmd::ANC_GET, cmd::ANC_SET),
            (cmd::ANC_LEVEL_GET, cmd::ANC_LEVEL_SET),
            (cmd::EQ_PRESET_GET, cmd::EQ_PRESET_SET),
            (cmd::EQ_BANDS_GET, cmd::EQ_BANDS_SET),
            (cmd::EQ_GROUP_GET, cmd::EQ_GROUP_SET),
            (cmd::EQ_STATUS_GET, cmd::EQ_STATUS_SET),
            (cmd::FOOTSTEP_BANDS_GET, cmd::FOOTSTEP_BANDS_SET),
            (cmd::MIC_EQ_PRESET_GET, cmd::MIC_EQ_PRESET_SET),
            (cmd::MIC_EQ_BANDS_GET, cmd::MIC_EQ_BANDS_SET),
            (cmd::MIC_MODE_GET, cmd::MIC_MODE_SET),
            (cmd::MIC_GAIN_GET, cmd::MIC_GAIN_SET),
            (cmd::SIDETONE_GET, cmd::SIDETONE_SET),
            (cmd::SIDETONE_LEVEL_GET, cmd::SIDETONE_LEVEL_SET),
            (cmd::AUTO_OFF_GET, cmd::AUTO_OFF_SET),
            (cmd::HYPERSPEED_GET, cmd::HYPERSPEED_SET),
            (cmd::DND_GET, cmd::DND_SET),
            (cmd::BT_CALL_GET, cmd::BT_CALL_SET),
            (cmd::ROLLER_GET, cmd::ROLLER_SET),
            (cmd::CHROMA_BRIGHTNESS_GET, cmd::CHROMA_BRIGHTNESS_SET),
            (cmd::CHROMA_WDL_GET, cmd::CHROMA_WDL_SET),
            (cmd::DONGLE_LED_GET, cmd::DONGLE_LED_SET),
        ];
        for (g, s) in pairs {
            assert_eq!(s.op, g.op | 0x80, "{g}");
            assert!(g.read && !s.read);
            // A write's arguments have its read's value layout.
            assert_eq!(s.args, g.reply, "{s}");
        }
        assert_eq!(cmd::CHROMA_EFFECT_GET.op | 0x80, OP_CHROMA_EFFECT_SET);
        assert_eq!((cmd::MIC_MUTE_GET.op, cmd::MIC_MUTE_SET.op), (0x55, 0xe9));
        assert_eq!(cmd::BATTERY_GET.op, event::BATTERY);
    }

    #[test]
    fn requests_and_replies() {
        assert_eq!(cmd::BATTERY_GET.request(&[]).unwrap(), [0x21, 0, 0]);
        assert_eq!(cmd::BATTERY_GET.expect(), [0x21, 1, 1]);
        assert_eq!(cmd::FIRMWARE_GET.expect(), [0x02, 1, 24]);
        assert_eq!(cmd::SERIAL_GET.expect(), [0x00, 1, 15]);
        assert_eq!(
            cmd::SIDETONE_LEVEL_SET.request(&[9]).unwrap(),
            [0x99, 0, 1, 9]
        );
        assert_eq!(cmd::SIDETONE_LEVEL_SET.expect(), [0x99, 1, 1]);
        // The one write whose reply is two bytes long.
        assert_eq!(
            cmd::ANC_LEVEL_SET.request(&[1, 4]).unwrap(),
            [0x92, 0, 2, 1, 4]
        );
        assert_eq!(cmd::ANC_LEVEL_SET.expect(), [0x92, 1, 2]);
        assert_eq!(cmd::CHROMA_EFFECT_GET.expect(), [0x40, 1, 0xff]);
        assert_eq!(
            cmd::VOICE_PROMPT_GET.request(&[0]).unwrap(),
            [0x65, 0, 1, 0]
        );
        assert_eq!(cmd::VOICE_PROMPT_GET.expect(), [0x65, 1, 2]);
        assert_eq!(
            cmd::EQ_INDEXED_BANDS_GET.request(&[1]).unwrap(),
            [0x15, 0, 1, 1]
        );
        assert!(matches!(
            cmd::EQ_BANDS_SET.request(&[0; 9]),
            Err(Error::InvalidArgument(_))
        ));
        assert_eq!(cmd::BATTERY_GET.to_string(), "battery (21)");
    }

    #[test]
    fn values() {
        for (b, a) in [
            (0, Anc::Off),
            (1, Anc::Level(1)),
            (10, Anc::Level(10)),
            (255, Anc::Ambient),
            (11, Anc::Other(11)),
        ] {
            assert_eq!(Anc::from_code(b), a);
            assert_eq!(a.code(), b);
        }
        assert_eq!(Anc::Level(4).to_string(), "on, level 4");
        assert_eq!(Charging::from_code(1), Charging::Yes);
        assert_eq!(Charging::from_code(2), Charging::Failed);
        for (db, b) in [(0, 0x00), (6, 0x06), (-1, 0xff), (-6, 0xfa)] {
            assert_eq!(band_byte(db), b);
            assert_eq!(band_db(b), db);
        }
        let mapped: Vec<u8> = (-10..=10).map(mic_band).collect();
        assert_eq!(
            mapped,
            [0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10]
        );
    }
}
