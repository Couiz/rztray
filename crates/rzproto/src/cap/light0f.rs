//! Lighting class 0f ("extended matrix"): brightness and effect per LED
//! region, stored in variable storage, and the region and effect lists
//! the device reports.
//!
//! Layout: docs/protocol.md section 3.9. The effect encodings are in
//! [`crate::Effect`].
//!
//! | Command | Arguments | Answer |
//! |---|---|---|
//! | `0f/02`, `0f/82` | `[store, region, effect...]` | the same |
//! | `0f/04`, `0f/84` | `[store, region, value]`, 0..=255 | the same |
//! | `0f/80` | none | `[region, update rate, data type, x, y]` per region |
//! | `0f/81` | `[region]` | `[region, effect id...]` |
//!
//! Regions come from the catalog entry. Entries that list none (mouse
//! mats, docks, stands, cases...) have one region, 0 ("all"), and accept
//! the ids the device lists in `0f/80`; on untested devices the
//! write-after-read rule keeps writes to regions that answered a read.
//!
//! Brightness is of three kinds ([`BrightnessKind`]): stored by the
//! device (`0f/04`); applied by the host, which scales the effect's
//! colours instead ([`set_effect_scaled`]); or none.

use super::{from_percent_floor, invalid, to_percent, unsupported, CapKind, Readings, SettingKey};
use crate::catalog::{BrightnessKind, Cap, EffectMask, LightFamily, Region};
use crate::effect::{Effect, EFFECT_NAMES};
use crate::proto::p25::Command;
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const BRIGHTNESS_SET: Command = Command::new(0x0f, 0x04, 3);
    pub const BRIGHTNESS_GET: Command = Command::new(0x0f, 0x84, 3);
    pub const EFFECT_SET: Command = Command::new(0x0f, 0x02, 80);
    pub const EFFECT_GET: Command = Command::new(0x0f, 0x82, 80);
    pub const REGION_LIST: Command = Command::new(0x0f, 0x80, 80);
    pub const EFFECT_LIST: Command = Command::new(0x0f, 0x81, 80);
}

/// Variable storage: the live state (what openrazer calls `VARSTORE`).
const STORE: u8 = 0x01;

/// Region 0: every LED at once.
pub const ALL: Region = Region { id: 0, name: "all" };

static ALL_ONLY: [Region; 1] = [ALL];

/// The names of the region ids the catalog knows, as it writes
/// them.
const REGION_NAMES: &[(u8, &str)] = &[
    (0x00, "all"),
    (0x01, "scroll-wheel"),
    (0x02, "dpi"),
    (0x03, "battery"),
    (0x04, "logo"),
    (0x05, "backlight"),
    (0x0a, "underglow"),
    (0x0b, "side-stripe"),
    (0x0f, "dock"),
    (0x10, "right-side"),
    (0x11, "left-side"),
    (0x15, "fan"),
    (0x16, "mousemat"),
    (0x17, "mouse"),
    (0x19, "mute"),
    (0x1a, "port-1"),
    (0x1b, "port-2"),
    (0x1c, "port-3"),
    (0x1d, "port-4"),
    (0x1e, "port-5"),
    (0x1f, "port-6"),
    (0x20, "charging-1"),
    (0x21, "charging-2"),
    (0x22, "charging-3"),
];

/// The usual name of a region id.
pub fn region_name(id: u8) -> Option<&'static str> {
    REGION_NAMES.iter().find(|(i, _)| *i == id).map(|(_, n)| *n)
}

/// A region as the device lists it (`0f/80`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionInfo {
    pub id: u8,
    /// How often the region takes frames.
    pub update_rate: u8,
    /// The kind of frame data it takes.
    pub data_type: u8,
    /// Its LED array, `x` by `y`.
    pub x: u8,
    pub y: u8,
}

impl RegionInfo {
    /// The region with its usual name, `"unnamed"` when it has none.
    pub fn region(&self) -> Region {
        Region {
            id: self.id,
            name: region_name(self.id).unwrap_or("unnamed"),
        }
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// Brightness of `region`, 0..=100 %.
pub(crate) fn brightness_84(s: &mut Session, region: u8) -> Result<u8> {
    let d = s.query(cmd::BRIGHTNESS_GET, &[STORE, region], 3)?;
    Ok(to_percent(d[2]))
}

/// Synapse rounds down (`floor(pct * 255 / 100)`).
pub(crate) fn set_brightness_04(s: &mut Session, region: u8, percent: u8) -> Result<()> {
    if percent > 100 {
        return invalid("brightness must be 0..=100 %");
    }
    s.command(
        cmd::BRIGHTNESS_SET,
        &[STORE, region, from_percent_floor(percent)],
    )
    .map(drop)
}

pub(crate) fn effect_82(s: &mut Session, region: u8) -> Result<Effect> {
    let d = s.query(cmd::EFFECT_GET, &[STORE, region], 6)?;
    // A colour the answer's size leaves out is no read.
    match Effect::decode(&d[2..]) {
        Some(e) => Ok(e),
        None => Err(Error::Unexpected {
            cmd: cmd::EFFECT_GET,
            data: d,
        }),
    }
}

pub(crate) fn set_effect_02(s: &mut Session, region: u8, effect: &Effect) -> Result<()> {
    let mut args = vec![STORE, region];
    args.extend_from_slice(&effect.encode()?);
    let c = Command {
        size: args.len() as u8,
        ..cmd::EFFECT_SET
    };
    s.command(c, &args).map(drop)
}

/// The regions the device lists: five bytes each, as many as the answer's
/// size holds. All-zero records (padding) and repeats are skipped.
pub(crate) fn region_list_80(s: &mut Session) -> Result<Vec<RegionInfo>> {
    let d = s.command(cmd::REGION_LIST, &[])?;
    let mut out: Vec<RegionInfo> = Vec::new();
    for r in d.as_chunks::<5>().0 {
        if r.iter().all(|&b| b == 0) || out.iter().any(|o| o.id == r[0]) {
            continue;
        }
        out.push(RegionInfo {
            id: r[0],
            update_rate: r[1],
            data_type: r[2],
            x: r[3],
            y: r[4],
        });
    }
    Ok(out)
}

/// The effect ids `region` can show, as the device lists them. Repeats are
/// skipped.
pub(crate) fn effect_list_81(s: &mut Session, region: u8) -> Result<Vec<u8>> {
    let d = s.command(cmd::EFFECT_LIST, &[region])?;
    let mut out: Vec<u8> = Vec::new();
    for &id in d.get(1..).unwrap_or(&[]) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

// ---- the session API ------------------------------------------------------------

/// Selector: `part << 8 | region`, part 0 brightness, 1 effect.
pub fn key(region: u8, effect: bool) -> SettingKey {
    SettingKey::new(CapKind::Lighting, (effect as u32) << 8 | region as u32)
}

/// The entry's class 0f lighting (an entry may also list class 03
/// lighting for other LEDs).
fn cap(s: &Session) -> Result<&'static Cap> {
    s.need(CapKind::Lighting)?;
    s.info()
        .caps
        .iter()
        .find(|c| {
            matches!(
                c,
                Cap::Lighting {
                    family: LightFamily::L0f,
                    ..
                }
            )
        })
        .map_or_else(|| unsupported("class 03 lighting"), Ok)
}

struct Params {
    effects: EffectMask,
    brightness: BrightnessKind,
}

/// The parameters for `region`: one the entry lists, or any id when the
/// entry lists none.
fn params(s: &Session, region: u8) -> Result<Params> {
    let Cap::Lighting {
        regions,
        effects,
        brightness,
        ..
    } = *cap(s)?
    else {
        unreachable!()
    };
    if !regions.is_empty() && !regions.iter().any(|r| r.id == region) {
        return invalid(format!("this device has no LED region {region}"));
    }
    Ok(Params {
        effects,
        brightness,
    })
}

/// The entry's regions, when it has class 0f lighting; [`ALL`] alone when
/// it lists none.
pub fn regions(s: &Session) -> Result<&'static [Region]> {
    match cap(s)? {
        Cap::Lighting { regions: &[], .. } => Ok(&ALL_ONLY),
        Cap::Lighting { regions, .. } => Ok(regions),
        _ => unreachable!(),
    }
}

/// Whether the entry lists its regions (else any id the device lists
/// goes).
fn lists_regions(s: &Session) -> Result<bool> {
    Ok(matches!(cap(s)?, Cap::Lighting { regions, .. } if !regions.is_empty()))
}

/// The region a word names: one of the entry's by name or id; when the
/// entry lists none, also any usual name ([`region_name`]) or id.
pub fn find_region(s: &Session, word: &str) -> Result<Option<u8>> {
    let id: Option<u8> = word.parse().ok();
    let named = regions(s)?
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(word) || Some(r.id) == id);
    if let Some(r) = named {
        return Ok(Some(r.id));
    }
    if lists_regions(s)? {
        return Ok(None);
    }
    Ok(id.or_else(|| {
        REGION_NAMES
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(word))
            .map(|(i, _)| *i)
    }))
}

/// How the entry's brightness works.
pub fn brightness_kind(s: &Session) -> Result<BrightnessKind> {
    match cap(s)? {
        Cap::Lighting { brightness, .. } => Ok(*brightness),
        _ => unreachable!(),
    }
}

/// The effects the entry lists.
pub fn effects(s: &Session) -> Result<EffectMask> {
    match cap(s)? {
        Cap::Lighting { effects, .. } => Ok(*effects),
        _ => unreachable!(),
    }
}

/// The bit of an effect in [`EffectMask`], when it has one.
pub fn mask_of(e: &Effect) -> Option<EffectMask> {
    let id = e.id();
    if id < 32 {
        Some(EffectMask(1 << id))
    } else {
        None
    }
}

/// The names in [`EFFECT_NAMES`] that `mask` holds, in that order.
pub fn effect_names(mask: EffectMask) -> Vec<&'static str> {
    EFFECT_NAMES
        .iter()
        .copied()
        .filter(|n| {
            Effect::named(n, &Effect::Off)
                .and_then(|e| mask_of(&e))
                .is_some_and(|m| mask.contains(m))
        })
        .collect()
}

/// The regions the device lists (`0f/80`). A plain read: it records
/// nothing.
pub fn region_list(s: &mut Session) -> Result<Vec<RegionInfo>> {
    cap(s)?;
    region_list_80(s)
}

/// The effect ids the device lists for `region` (`0f/81`). A plain read.
pub fn effect_ids(s: &mut Session, region: u8) -> Result<Vec<u8>> {
    params(s, region)?;
    effect_list_81(s, region)
}

fn hw_brightness(s: &Session, p: &Params) -> Result<()> {
    match p.brightness {
        BrightnessKind::Hw => Ok(()),
        BrightnessKind::Software => Err(Error::Unsupported(format!(
            "{} keeps no brightness: the host scales the effect's colours",
            s.info().name
        ))),
        BrightnessKind::None => invalid("this device has no brightness setting"),
    }
}

/// Reads the brightness of `region`. On untested devices region 0 is read
/// as Synapse reads it: through the first region the device lists, or
/// region 0 itself when the list is empty or does not answer. (Synapse
/// tries region 1 then; region 0 is what the BlackWidow V3 Pro answers.)
fn read_brightness(s: &mut Session, region: u8) -> Result<u8> {
    let at = if region == 0 && !s.is_verified() {
        region_list_80(s)
            .ok()
            .and_then(|l| l.first().map(|r| r.id))
            .unwrap_or(0)
    } else {
        region
    };
    brightness_84(s, at)
}

pub fn brightness(s: &mut Session, region: u8) -> Result<u8> {
    let p = params(s, region)?;
    hw_brightness(s, &p)?;
    s.reading(key(region, false), |s| read_brightness(s, region))
}

/// Sets the brightness the device stores (`0f/04`). Devices whose
/// brightness the host applies take it through [`set_effect_scaled`].
pub fn set_brightness(s: &mut Session, region: u8, percent: u8) -> Result<()> {
    let p = params(s, region)?;
    hw_brightness(s, &p)?;
    if percent > 100 {
        return invalid("brightness must be 0..=100 %");
    }
    let k = key(region, false);
    s.may_write(k)?;
    set_brightness_04(s, region, percent)?;
    s.kept(k, percent, |s| read_brightness(s, region))
}

pub fn effect(s: &mut Session, region: u8) -> Result<Effect> {
    params(s, region)?;
    s.reading(key(region, true), |s| effect_82(s, region))
}

pub fn set_effect(s: &mut Session, region: u8, effect: &Effect) -> Result<()> {
    let p = params(s, region)?;
    let encoded = effect.encode()?;
    // Verified entries list what they were checked with; untested ones
    // only get the effects the catalog names.
    if !s.is_verified() && !mask_of(effect).is_some_and(|m| p.effects.contains(m)) {
        return invalid(format!("this device does not list the {effect} effect"));
    }
    let k = key(region, true);
    s.may_write(k)?;
    set_effect_02(s, region, effect)?;
    s.kept(k, encoded, |s| effect_82(s, region)?.encode())
}

/// Sets `effect` with its colours dimmed to `percent`: the brightness of
/// devices whose host applies it ([`BrightnessKind::Software`]), as
/// Synapse does. The host keeps the undimmed colours; reading the effect
/// back gives the dimmed ones.
pub fn set_effect_scaled(s: &mut Session, region: u8, effect: &Effect, percent: u8) -> Result<()> {
    if percent > 100 {
        return invalid("brightness must be 0..=100 %");
    }
    set_effect(s, region, &effect.scaled(percent))
}

fn show_list(l: &[RegionInfo]) -> String {
    if l.is_empty() {
        return "none".into();
    }
    l.iter()
        .map(|r| {
            format!(
                "{} {} (rate {}, type {}, {}x{})",
                r.id,
                r.region().name,
                r.update_rate,
                r.data_type,
                r.x,
                r.y
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Reads the regions' brightness and effect. On untested devices also the
/// region list and each region's effect list, and when the entry lists no
/// regions, every region the device lists.
pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Cap::Lighting {
        regions: listed,
        brightness: kind,
        ..
    } = *cap
    else {
        return;
    };
    let mut regions: Vec<Region> = if listed.is_empty() {
        vec![ALL]
    } else {
        listed.to_vec()
    };
    let untested = !s.is_verified();
    if untested {
        let mut found = Vec::new();
        out.read(s, "regions (0f/80)", |s| {
            let l = region_list_80(s)?;
            let text = show_list(&l);
            found = l;
            Ok(text)
        });
        if listed.is_empty() {
            for r in found {
                if !regions.iter().any(|x| x.id == r.id) {
                    regions.push(r.region());
                }
            }
        }
    }
    for r in regions {
        if kind == BrightnessKind::Hw {
            out.read(s, format!("brightness {} ({})", r.name, r.id), |s| {
                brightness(s, r.id).map(|p| format!("{p} %"))
            });
        }
        out.read(s, format!("effect {} ({})", r.name, r.id), |s| {
            effect(s, r.id).map(|e| format!("{e:?}"))
        });
        if untested {
            out.read(s, format!("effects {} ({}) (0f/81)", r.name, r.id), |s| {
                effect_ids(s, r.id).map(|ids| format!("{ids:?}"))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_KBD, TEST_MOUSE, TEST_MOUSE_VERIFIED};
    use crate::catalog::*;
    use crate::effect::{Colors, Rgb};
    use crate::Error;

    const fn rolling() -> TransportSpec {
        TransportSpec::Hid {
            iface: Some(0),
            channel: HidChannel::P25 {
                frame: P25Frame::STANDARD,
                tid: TidPolicy::Rolling { or: 0, wrap: 31 },
                timing: testing::FAST,
            },
            aux: None,
        }
    }

    /// An untested mouse mat: no regions in the entry.
    static TEST_MAT: DeviceInfo = DeviceInfo {
        pid: 0xfff2,
        name: "Test Mat",
        product: 0xfff2,
        category: Category::Mousemat,
        link: Link::Wired,
        status: Status::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: rolling(),
        caps: &[Cap::Lighting {
            family: LightFamily::L0f,
            regions: &[],
            effects: EffectMask::OFF
                .with(EffectMask::STATIC)
                .with(EffectMask::SPECTRUM),
            brightness: BrightnessKind::Hw,
            matrix: Some((1, 15)),
        }],
        lock: None,
    };

    /// An untested mouse whose brightness the host applies.
    static TEST_SOFT: DeviceInfo = DeviceInfo {
        pid: 0xfff3,
        name: "Test Soft",
        product: 0xfff3,
        category: Category::Mouse,
        link: Link::Wired,
        status: Status::FromSynapse,
        provenance: Provenance::ProductApp,
        transport: rolling(),
        caps: &[Cap::Lighting {
            family: LightFamily::L0f,
            regions: &[
                Region {
                    id: 1,
                    name: "scroll-wheel",
                },
                Region {
                    id: 4,
                    name: "logo",
                },
            ],
            effects: EffectMask::OFF
                .with(EffectMask::STATIC)
                .with(EffectMask::BREATHING),
            brightness: BrightnessKind::Software,
            matrix: Some((1, 2)),
        }],
        lock: None,
    };

    #[test]
    fn regions_and_effects_from_the_entry() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x84, &[1, 4, 0x80]);
        fake.answer(0x0f, 0x82, &[1, 4, 0, 0, 0, 0]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        // TEST_MOUSE: regions 1 and 4, off and static only.
        assert!(matches!(
            brightness(&mut s, 0),
            Err(Error::InvalidArgument(_))
        ));
        assert_eq!(brightness(&mut s, 4).unwrap(), 50);
        assert_eq!(effect(&mut s, 4).unwrap(), Effect::Off);
        assert!(matches!(
            set_effect(&mut s, 4, &Effect::Spectrum),
            Err(Error::InvalidArgument(_))
        ));
        fake.remember_writes(true);
        set_effect(&mut s, 4, &Effect::Static(Rgb(1, 2, 3))).unwrap();
        set_brightness(&mut s, 4, 30).unwrap();
        assert_eq!(
            fake.sent_lines()[2..],
            [
                "0f/02 [new] n=9 010401000001010203".to_string(),
                "0f/82 [new] n=80 0104".to_string() + &"00".repeat(78),
                "0f/04 [new] n=3 01044c".to_string(),
                "0f/84 [new] n=3 010400".to_string(),
            ]
        );
        // Region 1 was not read.
        assert!(matches!(
            set_brightness(&mut s, 1, 30),
            Err(Error::NotRead(_))
        ));
        assert_eq!(regions(&s).unwrap(), TEST_MOUSE_REGIONS);
        assert_eq!(find_region(&s, "LOGO").unwrap(), Some(4));
        assert_eq!(find_region(&s, "1").unwrap(), Some(1));
        // Names the entry does not list are not taken.
        assert_eq!(find_region(&s, "underglow").unwrap(), None);
        assert_eq!(find_region(&s, "10").unwrap(), None);
    }

    const TEST_MOUSE_REGIONS: &[Region] = &[
        Region {
            id: 1,
            name: "scroll wheel",
        },
        Region {
            id: 4,
            name: "logo",
        },
    ];

    #[test]
    fn an_effect_answer_without_its_colour_is_no_read() {
        let fake = testing::fake();
        // Static, one colour declared, but the answer's size ends before
        // its RGB bytes.
        let cut = [1, 4, 1, 0, 0, 1];
        fake.answer_exact(0x0f, 0x82, &cut);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        let green = Effect::Static(Rgb(0, 0xff, 0));
        assert!(matches!(effect(&mut s, 4), Err(Error::Unexpected { .. })));
        assert!(matches!(
            set_effect(&mut s, 4, &green),
            Err(Error::NotRead(_))
        ));
        // A whole read allows the write, but a cut read-back does not
        // verify it.
        fake.answer(0x0f, 0x82, &[1, 4, 0, 0, 0, 0]);
        assert_eq!(effect(&mut s, 4).unwrap(), Effect::Off);
        fake.answer_exact(0x0f, 0x82, &cut);
        assert!(set_effect(&mut s, 4, &green).is_err());
    }

    #[test]
    fn verified_entries_take_any_effect_and_no_extra_reads() {
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        set_effect(&mut s, 1, &Effect::Spectrum).unwrap();
        set_brightness(&mut s, 1, 100).unwrap();
        assert_eq!(
            fake.sent_lines(),
            ["0f/02 [new] n=6 010103000000", "0f/04 [new] n=3 0101ff",]
        );
    }

    #[test]
    fn keyboard_backlight() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x82, &[1, 0, 3, 0, 0, 0]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(effect(&mut s, 0).unwrap(), Effect::Spectrum);
        assert_eq!(regions(&s).unwrap().len(), 1);
    }

    #[test]
    fn region_list() {
        let fake = testing::fake();
        // Two regions, a repeat and padding.
        let mut list = vec![5, 0x10, 1, 22, 6, 4, 0x10, 2, 1, 1, 5, 0, 0, 0, 0];
        list.resize(80, 0);
        fake.answer(0x0f, 0x80, &list);
        fake.answer(0x0f, 0x81, &[5, 0, 1, 3, 1]);
        let mut s = testing::session(&TEST_KBD, &fake);
        let l = super::region_list(&mut s).unwrap();
        assert_eq!(
            l,
            [
                RegionInfo {
                    id: 5,
                    update_rate: 0x10,
                    data_type: 1,
                    x: 22,
                    y: 6
                },
                RegionInfo {
                    id: 4,
                    update_rate: 0x10,
                    data_type: 2,
                    x: 1,
                    y: 1
                },
            ]
        );
        assert_eq!(l[0].region().name, "backlight");
        assert_eq!(effect_ids(&mut s, 0).unwrap(), [0, 1, 3]);
        assert_eq!(
            fake.sent_lines(),
            [
                "0f/80 [new] n=80 ".to_string() + &"00".repeat(80),
                "0f/81 [new] n=80 00".to_string() + &"00".repeat(79),
            ]
        );
    }

    #[test]
    fn untested_region_0_brightness_reads_the_first_listed_region() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x80, &[5, 0x10, 1, 22, 6]);
        fake.answer(0x0f, 0x84, &[1, 5, 0x80]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(brightness(&mut s, 0).unwrap(), 50);
        fake.remember_writes(true);
        set_brightness(&mut s, 0, 40).unwrap();
        let lines = fake.sent_lines();
        let list = "0f/80 [new] n=80 ".to_string() + &"00".repeat(80);
        assert_eq!(
            lines,
            [
                list.clone(),
                "0f/84 [new] n=3 010500".to_string(),
                "0f/04 [new] n=3 010066".to_string(),
                list,
                "0f/84 [new] n=3 010500".to_string(),
            ]
        );

        // No list: region 0 itself.
        let fake = testing::fake();
        fake.status(0x0f, 0x80, 5);
        fake.answer(0x0f, 0x84, &[1, 0, 0xff]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(brightness(&mut s, 0).unwrap(), 100);
        assert_eq!(fake.sent_lines()[1], "0f/84 [new] n=3 010000");
    }

    #[test]
    fn entries_without_regions_take_region_0_and_listed_ids() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x80, &[0x16, 0x10, 1, 15, 1]);
        fake.answer(0x0f, 0x82, &[1, 0x16, 3, 0, 0, 0]);
        fake.answer(0x0f, 0x84, &[1, 0x16, 0xff]);
        let mut s = testing::session(&TEST_MAT, &fake);
        assert_eq!(regions(&s).unwrap(), [ALL]);
        assert_eq!(find_region(&s, "mousemat").unwrap(), Some(0x16));
        assert_eq!(find_region(&s, "all").unwrap(), Some(0));
        assert_eq!(find_region(&s, "22").unwrap(), Some(22));
        assert_eq!(find_region(&s, "nose").unwrap(), None);
        assert_eq!(brightness(&mut s, 0).unwrap(), 100);
        assert_eq!(effect(&mut s, 0x16).unwrap(), Effect::Spectrum);
        fake.clear_log();
        set_effect(&mut s, 0x16, &Effect::Static(Rgb(0xff, 0, 0))).unwrap_err();
        // The read-back answered spectrum, so the device did not keep it;
        // the request went out as encoded.
        assert_eq!(fake.sent_lines()[0], "0f/02 [new] n=9 011601000001ff0000");
        // A region that was never read cannot be written.
        assert!(matches!(
            set_effect(&mut s, 0x17, &Effect::Off),
            Err(Error::NotRead(_))
        ));
        // Wave is not in the mask.
        assert!(matches!(
            set_effect(
                &mut s,
                0,
                &Effect::Wave {
                    direction: crate::Direction::Left,
                    speed: crate::Speed::Fast
                }
            ),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn software_brightness_scales_the_colours() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x82, &[1, 4, 1, 0, 0, 1, 0xff, 0x80, 0x40]);
        let mut s = testing::session(&TEST_SOFT, &fake);
        assert_eq!(brightness_kind(&s).unwrap(), BrightnessKind::Software);
        // No stored brightness: nothing is sent.
        assert!(matches!(brightness(&mut s, 4), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_brightness(&mut s, 4, 50),
            Err(Error::Unsupported(_))
        ));
        assert!(fake.sent().is_empty());
        effect(&mut s, 4).unwrap();
        fake.clear_log();
        fake.remember_writes(true);
        let base = Effect::Breathing(Colors::One(Rgb(0xff, 0x80, 0x40)));
        set_effect_scaled(&mut s, 4, &base, 50).unwrap();
        assert_eq!(fake.sent_lines()[0], "0f/02 [new] n=9 010402010001804020");
        assert!(matches!(
            set_effect_scaled(&mut s, 4, &base, 101),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn effect_names_follow_the_mask() {
        assert_eq!(
            effect_names(
                EffectMask::OFF
                    .with(EffectMask::WHEEL)
                    .with(EffectMask::CUSTOM)
            ),
            ["off", "wheel"]
        );
        assert_eq!(mask_of(&Effect::Spectrum), Some(EffectMask::SPECTRUM));
        assert_eq!(
            mask_of(&Effect::Other {
                id: 194,
                data: vec![]
            }),
            None
        );
    }

    #[test]
    fn dump_lists_regions_on_untested_devices_only() {
        let fake = testing::fake();
        fake.answer(0x0f, 0x80, &[0x16, 0x10, 1, 15, 1, 0x17, 0x10, 1, 1, 1]);
        let mut s = testing::session(&TEST_MAT, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump(&mut s, &TEST_MAT.caps[0], &mut out);
        let names: Vec<&str> = out.items.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "regions (0f/80)",
                "brightness all (0)",
                "effect all (0)",
                "effects all (0) (0f/81)",
                "brightness mousemat (22)",
                "effect mousemat (22)",
                "effects mousemat (22) (0f/81)",
                "brightness mouse (23)",
                "effect mouse (23)",
                "effects mouse (23) (0f/81)",
            ]
        );
        assert_eq!(
            out.items[0].value.as_ref().unwrap(),
            "22 mousemat (rate 16, type 1, 15x1), 23 mouse (rate 16, type 1, 1x1)"
        );
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));

        // Verified: the entry's regions, no lists.
        let fake = testing::fake();
        let mut s = testing::session(&TEST_MOUSE_VERIFIED, &fake);
        let mut out = Readings::default();
        let cap = s.has(CapKind::Lighting).unwrap();
        dump(&mut s, cap, &mut out);
        let ids: Vec<(u8, u8)> = fake.sent().iter().map(|r| (r.class, r.id)).collect();
        assert_eq!(
            ids,
            [(0x0f, 0x84), (0x0f, 0x82), (0x0f, 0x84), (0x0f, 0x82)]
        );
    }
}
