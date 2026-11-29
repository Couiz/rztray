//! ARGB controllers (the Chroma Addressable RGB Controller, the Chroma
//! Wireless ARGB Controller, the Soma Chroma): LED strips on numbered
//! ports. Settings go over the 90-byte report on interface 0; raw colour frames
//! go to the auxiliary collection on interface 1.
//!
//! Layouts: docs/protocol.md section 3.17.
//!
//! | Command | Arguments | Answer |
//! |---|---|---|
//! | `0f/88` | `[k]`, size `1 + 2k` | `[k, (port LED id, LEDs) x k]`: the LED count of each port |
//! | `0f/08` | `[k, (port LED id, LEDs) x k]` | |
//! | `00/b5` | `[3, k]`, size `2 + 2k` | `[type, k, u16 big-endian x k]`: the LEDs the controller detects on each port |
//! | `07/8e` | none | `[short, abnormal voltage, abnormal current]`; bits 0..5 of the last are ports 1..6, bit 7 all of them |
//! | `00/b7` | none | `[1]` when the external power supply is plugged in |
//! | `00/c4`, `00/44` | `[enabled]` | hardware auto-detection of the strips |
//!
//! Port `n` (1-based) is LED region `0x19 + n` (`0x1a` port 1 ... `0x1f`
//! port 6). Each port's colours are an ordinary class 0f effect on its
//! region ([`super::light0f`]): a static colour per port, or any effect
//! the controller stores. [`set_static`] and [`set_effect`] are the same
//! calls by port number.
//!
//! [`set_frame`] sets per-LED colours once: a raw report per port on the
//! auxiliary collection, `[report id, 0x04 (0x84 on the last port),
//! port, port, 0, last LED index, rgb...]`, 320 bytes after the id over
//! USB and 380 over the wireless dongles, the ports 5 ms apart. Before the
//! first frame each port is switched to the custom-frame effect (`0f/02`
//! effect 8), as Synapse does. The frame stays until something else is
//! set; nothing is sent again from the host (no software
//! animations, nothing in the background).
//!
//! Synapse refuses LED counts above the port's maximum (the lighting
//! matrix's width: 80 or 120) and, on the wired controller, more than 240
//! LEDs on all ports together; so do we.
//!
//! None of this has been tried on a controller yet. Open points:
//! whether the custom-frame effect is
//! needed before frames, whether LED counts persist, and the meaning of
//! the `00/b5` type byte. The force check `00/36` is left out: its answer
//! comes as a hardware event, which rzproto does not read.

use std::fmt;
use std::thread::sleep;
use std::time::Duration;

use super::{invalid, light0f, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, LightFamily, Link, TransportSpec};
use crate::effect::{Effect, Rgb};
use crate::proto::p25::Command;
use crate::session::{SendAs, Session, Unreadable};
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    /// Sent with size `1 + 2k`.
    pub const LED_COUNT_GET: Command = Command::new(0x0f, 0x88, 1);
    /// Sent with size `1 + 2k`.
    pub const LED_COUNT_SET: Command = Command::new(0x0f, 0x08, 1);
    /// Sent with size `2 + 2k`.
    pub const HW_INFO_GET: Command = Command::new(0x00, 0xb5, 2);
    pub const POWER_SECURITY_GET: Command = Command::new(0x07, 0x8e, 3);
    pub const EXT_POWER_GET: Command = Command::new(0x00, 0xb7, 1);
    pub const AUTO_DETECT_GET: Command = Command::new(0x00, 0xc4, 1);
    pub const AUTO_DETECT_SET: Command = Command::new(0x00, 0x44, 1);
}

/// The LED region of port 1; port `n` is `PORT_REGION + n - 1`.
pub const PORT_REGION: u8 = 0x1a;

/// The most ports a controller has (regions `0x1a..=0x1f`).
pub const MAX_PORTS: u8 = 6;

/// Synapse's limit on the LEDs of all ports together, on the wired
/// controller (the one with several ports per channel).
pub const WIRED_TOTAL_LEDS: u32 = 240;

/// The frame report's command byte, and the one of the last port's
/// report.
const FRAME: u8 = 0x04;
const FRAME_LAST: u8 = 0x84;
/// The frame report's bytes before the colours, after the report id.
const FRAME_HEADER: usize = 5;
/// The gap Synapse leaves between two ports' frames.
const FRAME_GAP: Duration = Duration::from_millis(5);

/// The first byte of the `00/b5` request: what Synapse asks for the
/// ports' physical LEDs.
const HW_INFO_PORTS: u8 = 3;

/// The custom-frame effect of class 0f, `[8, 0, 0, 0]`.
fn custom_effect() -> Effect {
    Effect::Other {
        id: 8,
        data: vec![0, 0, 0],
    }
}

// ---- values ---------------------------------------------------------------------

/// What the controller detects on its ports (`00/b5`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HwInfo {
    /// The type byte, undecoded.
    pub kind: u8,
    /// The LEDs on each port, port 1 first; 0: nothing plugged in.
    pub leds: Vec<u16>,
}

/// The power protection state (`07/8e`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerSecurity {
    pub short: u8,
    pub voltage: u8,
    /// Bits 0..5: over-current on ports 1..6; bit 7: on all of them.
    pub current: u8,
}

impl PowerSecurity {
    /// Whether port `port` (1-based) has drawn too much current.
    pub fn over_current(self, port: u8) -> bool {
        (1..=MAX_PORTS).contains(&port) && self.current & (1 << (port - 1)) != 0
    }

    /// The over-current bit of the whole controller.
    pub fn global(self) -> bool {
        self.current & 0x80 != 0
    }

    /// Whether any protection has tripped. Synapse turns every port off
    /// while it has.
    pub fn tripped(self) -> bool {
        self.short != 0 || self.voltage != 0 || self.current != 0
    }
}

impl fmt::Display for PowerSecurity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.tripped() {
            return f.write_str("ok");
        }
        let mut parts = Vec::new();
        if self.short != 0 {
            parts.push(format!("short circuit ({})", self.short));
        }
        if self.voltage != 0 {
            parts.push(format!("abnormal voltage ({})", self.voltage));
        }
        let ports: Vec<String> = (1..=MAX_PORTS)
            .filter(|&p| self.over_current(p))
            .map(|p| p.to_string())
            .collect();
        if !ports.is_empty() {
            parts.push(format!("over-current on port {}", ports.join(", ")));
        }
        if self.global() {
            parts.push("over-current on the controller".into());
        }
        let other = self.current & 0x40;
        if other != 0 {
            parts.push(format!("current bits {:#04x}", self.current));
        }
        f.write_str(&parts.join("; "))
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// `c` with its data size set to `size`.
fn sized(c: Command, size: u8) -> Command {
    Command { size, ..c }
}

/// The LED counts of ports 1..=k, in the order the reply lists them (as
/// Synapse reads them: by position, not by the LED id beside each).
pub(crate) fn led_counts_88(s: &mut Session, k: u8) -> Result<Vec<u8>> {
    let c = sized(cmd::LED_COUNT_GET, 1 + 2 * k);
    let d = s.query(c, &[k], 1)?;
    let n = d[0] as usize;
    if n < k as usize || 1 + 2 * n > d.len() {
        return Err(Error::Unexpected { cmd: c, data: d });
    }
    Ok(d[1..1 + 2 * k as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[_, leds]| leds)
        .collect())
}

pub(crate) fn set_led_counts_08(s: &mut Session, counts: &[u8]) -> Result<()> {
    let k = counts.len() as u8;
    let mut args = vec![k];
    for (i, &n) in counts.iter().enumerate() {
        args.extend_from_slice(&[PORT_REGION + i as u8, n]);
    }
    s.command(sized(cmd::LED_COUNT_SET, 1 + 2 * k), &args)
        .map(drop)
}

pub(crate) fn hw_info_b5(s: &mut Session, k: u8) -> Result<HwInfo> {
    let c = sized(cmd::HW_INFO_GET, 2 + 2 * k);
    let d = s.query(c, &[HW_INFO_PORTS, k], 2)?;
    let n = d[1] as usize;
    if 2 + 2 * n > d.len() {
        return Err(Error::Unexpected { cmd: c, data: d });
    }
    Ok(HwInfo {
        kind: d[0],
        leds: d[2..2 + 2 * n]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| u16::from_be_bytes(b))
            .collect(),
    })
}

pub(crate) fn power_security_8e(s: &mut Session) -> Result<PowerSecurity> {
    let d = s.query(cmd::POWER_SECURITY_GET, &[], 3)?;
    Ok(PowerSecurity {
        short: d[0],
        voltage: d[1],
        current: d[2],
    })
}

pub(crate) fn external_power_b7(s: &mut Session) -> Result<bool> {
    Ok(s.query(cmd::EXT_POWER_GET, &[], 1)?[0] == 1)
}

pub(crate) fn auto_detect_c4(s: &mut Session) -> Result<bool> {
    Ok(s.query(cmd::AUTO_DETECT_GET, &[], 1)?[0] != 0)
}

pub(crate) fn set_auto_detect_44(s: &mut Session, on: bool) -> Result<()> {
    s.command(cmd::AUTO_DETECT_SET, &[on as u8]).map(drop)
}

/// One port's frame report, report id first: `width` LEDs, `row` and
/// black after it.
fn frame_report(
    report_id: u8,
    frame_len: u16,
    port: u8,
    last: bool,
    width: u8,
    row: &[Rgb],
) -> Vec<u8> {
    let mut b = vec![0u8; frame_len as usize + 1];
    b[0] = report_id;
    b[1] = if last { FRAME_LAST } else { FRAME };
    b[2] = port;
    b[3] = port;
    b[4] = 0;
    b[5] = width.saturating_sub(1);
    for (i, c) in row.iter().take(width as usize).enumerate() {
        let at = 1 + FRAME_HEADER + 3 * i;
        b[at..at + 3].copy_from_slice(&[c.0, c.1, c.2]);
    }
    b
}

// ---- the session API ------------------------------------------------------------

/// Selectors of [`SettingKey`]s under [`CapKind::Argb`].
mod sel {
    pub const LED_COUNTS: u32 = 1;
    pub const HW_INFO: u32 = 2;
    pub const POWER: u32 = 3;
    pub const EXT_POWER: u32 = 4;
    pub const AUTO_DETECT: u32 = 5;
}

fn key(sel: u32) -> SettingKey {
    SettingKey::new(CapKind::Argb, sel)
}

/// The entry's ports and frame length (after the report id).
fn params(s: &Session) -> Result<(u8, u16)> {
    match *s.need(CapKind::Argb)? {
        Cap::Argb { ports, frame_len } => Ok((ports.min(MAX_PORTS), frame_len)),
        _ => unreachable!(),
    }
}

/// How many ports the controller has.
pub fn ports(s: &Session) -> Result<u8> {
    Ok(params(s)?.0)
}

/// The LED region of port `port` (1-based).
pub fn port_region(s: &Session, port: u8) -> Result<u8> {
    let n = ports(s)?;
    if !(1..=n).contains(&port) {
        return invalid(format!("this controller has ports 1..={n}"));
    }
    Ok(PORT_REGION + port - 1)
}

/// The most LEDs a port takes: the width of the entry's lighting matrix,
/// at most what one frame report holds.
pub fn max_leds(s: &Session) -> Result<u8> {
    let (_, frame_len) = params(s)?;
    let fits = (frame_len as usize).saturating_sub(FRAME_HEADER) / 3;
    let matrix = s.info().caps.iter().find_map(|c| match c {
        Cap::Lighting {
            family: LightFamily::L0f,
            matrix: Some((_, cols)),
            ..
        } => Some(*cols as usize),
        _ => None,
    });
    Ok(matrix.unwrap_or(fits).min(fits).min(255) as u8)
}

/// The limit on the LEDs of all ports together, when there is one.
pub fn total_leds(s: &Session) -> Result<Option<u32>> {
    params(s)?;
    Ok((s.info().link == Link::Wired).then_some(WIRED_TOTAL_LEDS))
}

/// The LED count of each port, port 1 first.
pub fn led_counts(s: &mut Session) -> Result<Vec<u8>> {
    let n = ports(s)?;
    s.reading(key(sel::LED_COUNTS), |s| led_counts_88(s, n))
}

/// Checks a full set of LED counts against the entry.
fn check_counts(s: &Session, counts: &[u8]) -> Result<()> {
    let n = ports(s)?;
    if counts.len() != n as usize {
        return invalid(format!("give the LED counts of all {n} ports"));
    }
    let max = max_leds(s)?;
    if let Some(i) = counts.iter().position(|&c| c > max) {
        return invalid(format!(
            "port {} takes at most {max} LEDs, not {}",
            i + 1,
            counts[i]
        ));
    }
    let total: u32 = counts.iter().map(|&c| c as u32).sum();
    if let Some(limit) = total_leds(s)? {
        if total > limit {
            return invalid(format!(
                "at most {limit} LEDs on all ports together, not {total}"
            ));
        }
    }
    Ok(())
}

/// Sets the LED count of every port, port 1 first (`0f/08`), and reads
/// them back on untested entries.
pub fn set_led_counts(s: &mut Session, counts: &[u8]) -> Result<()> {
    check_counts(s, counts)?;
    let k = key(sel::LED_COUNTS);
    s.may_write(k)?;
    set_led_counts_08(s, counts)?;
    let n = counts.len() as u8;
    s.kept(k, counts.to_vec(), |s| led_counts_88(s, n))
}

/// Sets the LED count of one port (1-based): reads them all, changes
/// that one and writes them all, as `0f/08` takes them.
pub fn set_port_leds(s: &mut Session, port: u8, leds: u8) -> Result<()> {
    port_region(s, port)?;
    let mut counts = led_counts(s)?;
    counts[port as usize - 1] = leds;
    set_led_counts(s, &counts)
}

/// What the controller detects on each port (`00/b5`). Read only.
pub fn hw_info(s: &mut Session) -> Result<HwInfo> {
    let n = ports(s)?;
    s.reading(key(sel::HW_INFO), |s| hw_info_b5(s, n))
}

/// The power protection state (`07/8e`). Read only.
pub fn power_security(s: &mut Session) -> Result<PowerSecurity> {
    params(s)?;
    s.reading(key(sel::POWER), power_security_8e)
}

/// Whether the external power supply is plugged in (`00/b7`). Read only.
pub fn external_power(s: &mut Session) -> Result<bool> {
    params(s)?;
    s.reading(key(sel::EXT_POWER), external_power_b7)
}

/// Whether the controller detects its strips by itself (`00/c4`).
pub fn auto_detect(s: &mut Session) -> Result<bool> {
    params(s)?;
    s.reading(key(sel::AUTO_DETECT), auto_detect_c4)
}

pub fn set_auto_detect(s: &mut Session, on: bool) -> Result<()> {
    params(s)?;
    let k = key(sel::AUTO_DETECT);
    s.may_write(k)?;
    set_auto_detect_44(s, on)?;
    s.kept(k, on, auto_detect_c4)
}

/// The effect of port `port` (1-based), as class 0f lighting stores it.
pub fn effect(s: &mut Session, port: u8) -> Result<Effect> {
    let region = port_region(s, port)?;
    light0f::effect(s, region)
}

/// Sets the effect of port `port` (1-based); the write-after-read rule
/// needs [`effect`] of the port first.
pub fn set_effect(s: &mut Session, port: u8, e: &Effect) -> Result<()> {
    let region = port_region(s, port)?;
    light0f::set_effect(s, region, e)
}

/// A static colour on port `port` (1-based).
pub fn set_static(s: &mut Session, port: u8, color: Rgb) -> Result<()> {
    set_effect(s, port, &Effect::Static(color))
}

/// The report id of the entry's auxiliary collection.
fn frame_report_id(s: &Session) -> u8 {
    match s.info().transport {
        TransportSpec::Hid { aux: Some(a), .. } => a.report_id,
        _ => 0,
    }
}

/// Sets per-LED colours once: `rows[p]` the colours of port `p + 1`, one
/// row per port, at most [`max_leds`] each (LEDs after a short row are
/// black). Each port is first read and, when it shows another effect,
/// switched to the custom-frame effect; then each port's frame goes to
/// the auxiliary collection, the last one marked as such. The frame is
/// not read back ([`Unreadable::Frame`]); the effects are.
pub fn set_frame(s: &mut Session, rows: &[Vec<Rgb>]) -> Result<()> {
    let (n, frame_len) = params(s)?;
    let width = max_leds(s)?;
    if rows.len() != n as usize {
        return invalid(format!("a frame has one row for each of the {n} ports"));
    }
    if let Some(i) = rows.iter().position(|r| r.len() > width as usize) {
        return invalid(format!(
            "port {} takes at most {width} LEDs, not {}",
            i + 1,
            rows[i].len()
        ));
    }
    s.may_write_unreadable(Unreadable::Frame, None)?;
    // Says why there is no frame collection before sending anything.
    s.aux()?;
    for port in 1..=n {
        let region = port_region(s, port)?;
        if light0f::effect(s, region)? == Effect::CustomFrame {
            continue;
        }
        let k = light0f::key(region, true);
        s.may_write(k)?;
        light0f::set_effect_02(s, region, &custom_effect())?;
        s.kept(k, Effect::CustomFrame, |s| light0f::effect_82(s, region))?;
    }
    let id = frame_report_id(s);
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            sleep(FRAME_GAP);
        }
        let last = i + 1 == rows.len();
        let b = frame_report(id, frame_len, i as u8, last, width, row);
        s.aux()?.send(SendAs::Feature, &b, false)?;
    }
    Ok(())
}

// ---- formatting -----------------------------------------------------------------

/// `1: 60, 2: 0, 3: 30`.
pub fn format_counts<T: fmt::Display>(counts: &[T]) -> String {
    if counts.is_empty() {
        return "none".into();
    }
    counts
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{}: {c}", i + 1))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn format_hw_info(h: &HwInfo) -> String {
    format!("{} (type {})", format_counts(&h.leds), h.kind)
}

fn yes_no(b: bool) -> String {
    if b { "yes" } else { "no" }.to_string()
}

fn on_off(b: bool) -> String {
    if b { "on" } else { "off" }.to_string()
}

/// Reads the LED counts, the detected strips, the power protection, the
/// external power and the auto-detection. The ports' effects are the
/// lighting dump's.
pub fn dump(s: &mut Session, _cap: &Cap, out: &mut Readings) {
    out.read(s, "ARGB LED counts (0f/88)", |s| {
        led_counts(s).map(|c| format_counts(&c))
    });
    out.read(s, "ARGB detected LEDs (00/b5)", |s| {
        hw_info(s).map(|h| format_hw_info(&h))
    });
    out.read(s, "ARGB power protection (07/8e)", |s| {
        power_security(s).map(|p| p.to_string())
    });
    out.read(s, "ARGB external power (00/b7)", |s| {
        external_power(s).map(yes_no)
    });
    out.read(s, "ARGB auto-detect (00/c4)", |s| {
        auto_detect(s).map(on_off)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, FAST, TEST_MOUSE};
    use crate::catalog::{self, *};
    use crate::io::fake::{FakeDevice, FakeHid};
    use crate::session::{Dir, Via};

    static PORTS: [Region; 3] = [
        Region {
            id: 0x1a,
            name: "port-1",
        },
        Region {
            id: 0x1b,
            name: "port-2",
        },
        Region {
            id: 0x1c,
            name: "port-3",
        },
    ];

    /// A wired controller with three ports of 80 LEDs and 320-byte
    /// frames on MI_01.
    static TEST_ARGB: DeviceInfo = DeviceInfo {
        pid: 0xfff5,
        name: "Test ARGB",
        product: 0xfff5,
        category: Category::LightingKit,
        link: Link::Wired,
        status: Status::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                timing: FAST,
            },
            aux: Some(AuxChannel {
                iface: Some(1),
                report_id: 0,
                len: 320,
                io: ReportIo::Feature,
            }),
        },
        caps: &[
            Cap::Lighting {
                family: LightFamily::L0f,
                regions: &PORTS,
                effects: EffectMask::OFF
                    .with(EffectMask::STATIC)
                    .with(EffectMask::SPECTRUM)
                    .with(EffectMask::CUSTOM),
                brightness: BrightnessKind::Hw,
                matrix: Some((3, 80)),
            },
            Cap::Argb {
                ports: 3,
                frame_len: 320,
            },
        ],
        lock: None,
    };

    /// The same over a dongle: no limit on the total.
    static TEST_ARGB_DONGLE: DeviceInfo = DeviceInfo {
        pid: 0xfff6,
        link: Link::Dongle,
        ..TEST_ARGB
    };

    fn session(fake: &FakeDevice, frames: &FakeHid) -> Session {
        testing::session(&TEST_ARGB, fake).with_aux(Box::new(frames.clone()))
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn ports_and_limits_come_from_the_entry() {
        let fake = testing::fake();
        let s = testing::session(&TEST_ARGB, &fake);
        assert_eq!(ports(&s).unwrap(), 3);
        assert_eq!(port_region(&s, 1).unwrap(), 0x1a);
        assert_eq!(port_region(&s, 3).unwrap(), 0x1c);
        assert!(matches!(port_region(&s, 0), Err(Error::InvalidArgument(_))));
        assert!(matches!(port_region(&s, 4), Err(Error::InvalidArgument(_))));
        assert_eq!(max_leds(&s).unwrap(), 80);
        assert_eq!(total_leds(&s).unwrap(), Some(240));
        let d = testing::session(&TEST_ARGB_DONGLE, &fake);
        assert_eq!(total_leds(&d).unwrap(), None);

        let m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(ports(&m), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn led_counts_read_and_write() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x88, &[3, 0x1a, 60, 0x1b, 0, 0x1c, 30]);
        let mut s = testing::session(&TEST_ARGB, &fake);
        assert!(matches!(
            set_led_counts(&mut s, &[10, 10, 10]),
            Err(Error::NotRead(_))
        ));
        assert!(fake.sent().is_empty());
        assert_eq!(led_counts(&mut s).unwrap(), [60, 0, 30]);
        fake.answer(0x0f, 0x88, &[3, 0x1a, 80, 0x1b, 40, 0x1c, 0]);
        set_led_counts(&mut s, &[80, 40, 0]).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0f/88 [new] n=7 03000000000000",
                "0f/08 [new] n=7 031a501b281c00",
                "0f/88 [new] n=7 03000000000000",
            ]
        );
        // The controller keeps something else.
        assert!(matches!(
            set_led_counts(&mut s, &[80, 40, 10]),
            Err(Error::NotKept(_))
        ));

        // One port: read all, write all.
        fake.clear_log();
        fake.answer(0x0f, 0x88, &[3, 0x1a, 80, 0x1b, 40, 0x1c, 0]);
        let r = set_port_leds(&mut s, 3, 5);
        assert!(matches!(r, Err(Error::NotKept(_))));
        assert_eq!(fake.sent_lines()[1], "0f/08 [new] n=7 031a501b281c05");
    }

    #[test]
    fn led_counts_are_checked_before_sending() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x88, &[3, 0x1a, 0, 0x1b, 0, 0x1c, 0]);
        let mut s = testing::session(&TEST_ARGB, &fake);
        led_counts(&mut s).unwrap();
        fake.clear_log();
        for bad in [&[1, 2][..], &[81, 0, 0], &[80, 80, 81], &[1, 2, 3, 4]] {
            assert!(
                matches!(set_led_counts(&mut s, bad), Err(Error::InvalidArgument(_))),
                "{bad:?}"
            );
        }
        // 240 on all three is the limit of the wired controller: it goes
        // out (and the fake keeps zeros).
        assert!(matches!(
            set_led_counts(&mut s, &[80, 80, 80]),
            Err(Error::NotKept(_))
        ));
        assert_eq!(fake.sent().len(), 2);
        assert!(matches!(
            set_port_leds(&mut s, 4, 1),
            Err(Error::InvalidArgument(_))
        ));
        // A reply that lists fewer ports than asked for.
        fake.answer(0x0f, 0x88, &[2, 0x1a, 0, 0x1b, 0]);
        assert!(matches!(led_counts(&mut s), Err(Error::Unexpected { .. })));
        // The dongle has no limit on the total.
        let fake = testing::fake();
        fake.remember_writes(true);
        fake.answer(0x0f, 0x88, &[3, 0x1a, 0, 0x1b, 0, 0x1c, 0]);
        let mut d = testing::session(&TEST_ARGB_DONGLE, &fake);
        led_counts(&mut d).unwrap();
        // remember_writes stores 0f/08's arguments as 0f/88's answer.
        set_led_counts(&mut d, &[80, 80, 80]).unwrap();
        assert_eq!(led_counts(&mut d).unwrap(), [80, 80, 80]);
    }

    #[test]
    fn read_only_values() {
        let fake = testing::fake();
        fake.answer(0x00, 0xb5, &[1, 3, 0, 60, 0, 0, 0x01, 0x2c]);
        fake.answer(0x07, 0x8e, &[0, 0, 0x82]);
        fake.answer(0x00, 0xb7, &[1]);
        fake.answer(0x00, 0xc4, &[0]);
        let mut s = testing::session(&TEST_ARGB, &fake);
        let h = hw_info(&mut s).unwrap();
        assert_eq!(
            h,
            HwInfo {
                kind: 1,
                leds: vec![60, 0, 300]
            }
        );
        assert_eq!(format_hw_info(&h), "1: 60, 2: 0, 3: 300 (type 1)");
        let p = power_security(&mut s).unwrap();
        assert!(p.tripped() && p.global() && p.over_current(2));
        assert!(!p.over_current(1) && !p.over_current(0) && !p.over_current(7));
        assert_eq!(
            p.to_string(),
            "over-current on port 2; over-current on the controller"
        );
        assert_eq!(PowerSecurity::default().to_string(), "ok");
        assert_eq!(
            PowerSecurity {
                short: 1,
                voltage: 2,
                current: 0x41
            }
            .to_string(),
            "short circuit (1); abnormal voltage (2); over-current on port 1; current bits 0x41"
        );
        assert!(external_power(&mut s).unwrap());
        assert!(!auto_detect(&mut s).unwrap());
        assert_eq!(
            fake.sent_lines(),
            [
                "00/b5 [new] n=8 0303000000000000",
                "07/8e [new] n=3 000000",
                "00/b7 [new] n=1 00",
                "00/c4 [new] n=1 00",
            ]
        );
        // A count the reply cannot hold.
        let mut d = vec![0u8; 8];
        d[1] = 4;
        fake.answer(0x00, 0xb5, &d);
        assert!(matches!(hw_info(&mut s), Err(Error::Unexpected { .. })));
    }

    #[test]
    fn auto_detect_writes_after_a_read() {
        let fake = testing::fake();
        fake.answer(0x00, 0xc4, &[0]);
        let mut s = testing::session(&TEST_ARGB, &fake);
        assert!(matches!(
            set_auto_detect(&mut s, true),
            Err(Error::NotRead(_))
        ));
        assert!(!auto_detect(&mut s).unwrap());
        fake.remember_writes(true);
        set_auto_detect(&mut s, true).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/c4 [new] n=1 00",
                "00/44 [new] n=1 01",
                "00/c4 [new] n=1 00"
            ]
        );
        assert!(auto_detect(&mut s).unwrap());
        s.set_read_only(true);
        assert!(matches!(
            set_auto_detect(&mut s, false),
            Err(Error::ReadOnly(_))
        ));
    }

    #[test]
    fn static_colours_per_port() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x82, &[1, 0x1b, 3, 0, 0, 0]);
        let mut s = testing::session(&TEST_ARGB, &fake);
        assert!(matches!(
            set_static(&mut s, 2, Rgb(0xff, 0, 0)),
            Err(Error::NotRead(_))
        ));
        assert_eq!(effect(&mut s, 2).unwrap(), Effect::Spectrum);
        fake.remember_writes(true);
        set_static(&mut s, 2, Rgb(0xff, 0, 0)).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "0f/82 [new] n=80 011b".to_string() + &"00".repeat(78),
                "0f/02 [new] n=9 011b01000001ff0000".into(),
                "0f/82 [new] n=80 011b".to_string() + &"00".repeat(78),
            ]
        );
        assert!(matches!(
            set_static(&mut s, 4, Rgb(0, 0, 0)),
            Err(Error::InvalidArgument(_))
        ));
        // Stored effects other than a colour go the same way.
        set_effect(&mut s, 2, &Effect::Spectrum).unwrap();
    }

    #[test]
    fn frames_switch_to_custom_then_go_to_the_second_collection() {
        let fake = testing::fake();
        let frames = FakeHid::features_only();
        frames.lens(321, 0);
        let mut s = session(&fake, &frames);
        // Every port reads as static green.
        fake.answer(0x0f, 0x82, &[1, 0x1a, 1, 0, 0, 1, 0, 0xff, 0]);
        let red = Rgb(0xff, 0, 0);
        let rows = vec![vec![red; 80], vec![Rgb(0, 0, 0xff); 2], vec![]];
        let read = |r: &str| format!("0f/82 [new] n=80 01{r}{}", "00".repeat(78));
        // The switch to custom frames does not hold: no frame goes out.
        assert!(matches!(set_frame(&mut s, &rows), Err(Error::NotKept(_))));
        assert_eq!(
            fake.sent_lines(),
            [
                read("1a"),
                "0f/02 [new] n=6 011a08000000".into(),
                read("1a"),
            ]
        );
        assert!(frames.sent().is_empty());

        // Now it holds (the fake answers 0f/82 with the last 0f/02, so the
        // other ports read as custom already and are left alone).
        fake.clear_log();
        fake.remember_writes(true);
        set_frame(&mut s, &rows).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                read("1a"),
                "0f/02 [new] n=6 011a08000000".into(),
                read("1a"),
                read("1b"),
                read("1c"),
            ]
        );

        let sent = frames.sent();
        assert_eq!(sent.len(), 3);
        assert!(sent
            .iter()
            .all(|(via, b)| *via == Via::Feature && b.len() == 321));
        // [id, 04 (84 on the last port), port, port, 0, last index, rgb...]
        assert_eq!(hex(&sent[0].1[..6]), "00040000004f");
        assert_eq!(hex(&sent[0].1[6..246]), "ff0000".repeat(80));
        assert!(sent[0].1[246..].iter().all(|&b| b == 0));
        assert_eq!(hex(&sent[1].1[..12]), "00040101004f0000ff0000ff");
        assert!(sent[1].1[12..].iter().all(|&b| b == 0));
        assert_eq!(hex(&sent[2].1[..6]), "00840202004f");
        assert!(sent[2].1[6..].iter().all(|&b| b == 0));
        // Nothing is read from the frame collection.
        assert!(frames.frames().iter().all(|f| f.dir == Dir::Out));

        // A second frame needs no switch.
        fake.clear_log();
        frames.clear_log();
        set_frame(&mut s, &rows).unwrap();
        assert_eq!(fake.sent_lines(), [read("1a"), read("1b"), read("1c")]);
        assert_eq!(frames.sent().len(), 3);
    }

    #[test]
    fn frames_are_checked_before_sending() {
        let fake = testing::fake();
        let frames = FakeHid::features_only();
        let mut s = session(&fake, &frames);
        let row = |n| vec![Rgb(1, 2, 3); n];
        assert!(matches!(
            set_frame(&mut s, &[row(1), row(1)]),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_frame(&mut s, &[row(1), row(81), row(1)]),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        // Read-only sessions send nothing.
        s.set_read_only(true);
        assert!(matches!(
            set_frame(&mut s, &[row(1), row(1), row(1)]),
            Err(Error::ReadOnly(_))
        ));
        assert!(fake.sent().is_empty());
        assert!(frames.sent().is_empty());
        // Without the second collection nothing goes out either.
        let mut s = testing::session(&TEST_ARGB, &fake);
        assert!(matches!(
            set_frame(&mut s, &[row(1), row(1), row(1)]),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn read_only_dump() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x88, &[3, 0x1a, 60, 0x1b, 0, 0x1c, 30]);
        fake.answer(0x00, 0xb5, &[1, 3, 0, 60, 0, 0, 0, 30]);
        fake.answer(0x00, 0xb7, &[1]);
        let mut s = testing::session(&TEST_ARGB, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump(&mut s, &TEST_ARGB.caps[1], &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| format!("{}: {}", r.name, r.value.as_ref().unwrap()))
            .collect();
        assert_eq!(
            lines,
            [
                "ARGB LED counts (0f/88): 1: 60, 2: 0, 3: 30",
                "ARGB detected LEDs (00/b5): 1: 60, 2: 0, 3: 30 (type 1)",
                "ARGB power protection (07/8e): ok",
                "ARGB external power (00/b7): yes",
                "ARGB auto-detect (00/c4): off",
            ]
        );
        assert!(out.items.iter().all(|r| r.frames.len() == 2));
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
    }

    /// The three controllers in the catalog: ports, frame lengths and
    /// LED limits as the catalog gives them, and the frame
    /// collection on MI_01.
    #[test]
    fn catalog_controllers() {
        for (pid, n, len, max, total) in [
            (0x0f1f, 6, 320, 80, Some(240)),
            (0x0f2c, 3, 380, 120, None),
            (0x0f64, 2, 380, 80, None),
        ] {
            let info = catalog::by_pid(pid).unwrap();
            let fake = testing::fake();
            let s = testing::session(info, &fake);
            assert_eq!(ports(&s).unwrap(), n, "{pid:04x}");
            assert_eq!(params(&s).unwrap().1, len, "{pid:04x}");
            assert_eq!(max_leds(&s).unwrap(), max, "{pid:04x}");
            assert_eq!(total_leds(&s).unwrap(), total, "{pid:04x}");
            for p in 1..=n {
                let r = port_region(&s, p).unwrap();
                assert!(light0f::regions(&s).unwrap().iter().any(|x| x.id == r));
            }
            let TransportSpec::Hid { aux: Some(a), .. } = info.transport else {
                panic!("{pid:04x} has no frame collection");
            };
            assert_eq!((a.iface, a.report_id, a.len), (Some(1), 0, len));
            // A full frame fits one report.
            assert!(FRAME_HEADER + 3 * max as usize <= len as usize);
        }
    }

    #[test]
    fn frame_reports() {
        let b = frame_report(0, 380, 2, true, 120, &[Rgb(1, 2, 3)]);
        assert_eq!(b.len(), 381);
        assert_eq!(hex(&b[..9]), "008402020077010203");
    }
}
