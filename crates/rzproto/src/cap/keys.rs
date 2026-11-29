//! Keyboard and keypad key mapping (class 02), the three ways Synapse
//! does it (docs/protocol.md section 3.7):
//!
//! - `02/8d` reads one key and `02/0d` writes it: every onboard-memory
//!   keyboard but the analog ones.
//! - `02/9e` reads up to eight keys per request, and `02/0d` writes one:
//!   the third analog generation (Huntsman V3, HE boards, Reclusa, the
//!   Tartarus V2 Pro keypad).
//! - `02/92` reads and `02/12` writes one key with its two actuation
//!   bytes: the first analog generation (Huntsman V2 Analog, Huntsman Mini
//!   Analog).
//!
//! Key ids are the firmware's key-position numbers (see `Key`), the same
//! on every board; keypads add a few of their own ([`KEYPAD_KEYS`]). Which
//! keys a board has depends on its layout (`00/86`): [`device_keys`] takes
//! them from the catalog's key sets.

use super::{identity, invalid, unsupported, CapKind, Readings, SettingKey};
use crate::action::{Action, Layer};
use crate::catalog::gen::keysets;
use crate::catalog::{Cap, KeysRead, KeysWrite};
use crate::keyboard::{KbdLayout, Key};
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const KEY_SET: Command = Command::new(0x02, 0x0d, 10);
    pub const KEY_GET: Command = Command::new(0x02, 0x8d, 10);
    /// `[profile, (key, layer, 0 x7) x n]`, n up to [`super::BATCH`].
    pub const KEYS_GET: Command = Command::new(0x02, 0x9e, 80);
    /// `[profile, key, layer, press, release, fn, len, data]`. Synapse sends 10
    /// bytes, which leaves 3 for the action's data.
    pub const ANALOG_KEY_SET: Command = Command::new(0x02, 0x12, 10);
    pub const ANALOG_KEY_GET: Command = Command::new(0x02, 0x92, 10);
}

/// Keys per `02/9e` request.
pub const BATCH: usize = 8;
/// One key's record in `02/9e`: key, layer, function, length, 5 data bytes.
const RECORD: usize = 9;
/// The action data an analog-v1 key holds: 10 bytes less the 7 before it.
const V1_DATA: usize = 3;

/// Keys only keypads have, beyond the keyboard keys of [`Key::ALL`]
/// (Tartarus V2 Pro, from its product app): the Hypershift key, the
/// profile and keymap buttons and the thumbstick's button. They send no
/// key of their own (`usage` 0). The thumbstick's four directions are the
/// arrow keys' ids (`up`, `down`, `left`, `right`).
pub const KEYPAD_KEYS: [Key; 4] = [
    Key {
        name: "fn",
        id: 59,
        usage: 0,
    },
    Key {
        name: "profile-cycle",
        id: 217,
        usage: 0,
    },
    Key {
        name: "keymap-cycle",
        id: 218,
        usage: 0,
    },
    Key {
        name: "stick-button",
        id: 219,
        usage: 0,
    },
];

// ---- encodings (no capability check) --------------------------------------------

/// The action in a key record: function id, length, data.
fn action_at(cmd: crate::Command, d: &[u8], at: usize) -> Result<Action> {
    let (fn_id, len) = (d[at], d[at + 1] as usize);
    let data = d.get(at + 2..at + 2 + len).ok_or(Error::Unexpected {
        cmd,
        data: d.to_vec(),
    })?;
    Ok(Action::decode(fn_id, data))
}

/// Fails unless the answer `d` starts with what was asked for (the
/// profile, then the key): what another key holds must not be recorded,
/// or written back, as this one's.
///
/// The single-key answers are not held to the layer in their third byte:
/// the mouse's `02/8c`, the same layout, does not answer the layer there
/// (docs/protocol.md section 3.6), and no keyboard's Hypershift answer
/// was captured to say that keyboards do.
fn echoes(cmd: crate::Command, d: &[u8], asked: &[u8]) -> Result<()> {
    if !d.starts_with(asked) {
        return Err(Error::Unexpected {
            cmd,
            data: d.to_vec(),
        });
    }
    Ok(())
}

/// What key `key_id` does on `layer` in onboard profile `profile`.
pub(crate) fn key_8d(s: &mut Session, profile: u8, key_id: u8, layer: Layer) -> Result<Action> {
    let asked = [profile, key_id, layer as u8];
    let d = s.query(cmd::KEY_GET, &asked, 5)?;
    echoes(cmd::KEY_GET, &d, &asked[..2])?;
    action_at(cmd::KEY_GET, &d, 3)
}

fn check_action(action: &Action) -> Result<()> {
    if matches!(action, Action::Dpi(_)) {
        return invalid("DPI actions only work on the mouse");
    }
    if action.pad_input().is_some() {
        return invalid("controller inputs only work on controllers");
    }
    Ok(())
}

/// Writes a key's action. The caller checks the profile.
pub(crate) fn set_key_0d(
    s: &mut Session,
    profile: u8,
    key_id: u8,
    layer: Layer,
    action: &Action,
) -> Result<()> {
    check_action(action)?;
    let (fn_id, data) = action.encode();
    let mut args = vec![profile, key_id, layer as u8, fn_id, data.len() as u8];
    args.extend_from_slice(&data);
    s.command(cmd::KEY_SET, &args).map(drop)
}

/// What `ids` do on `layer` in `profile`, at most [`BATCH`] keys in one
/// `02/9e`, each key's own result. Like Synapse, asks once more when every
/// record's data is zero (its sign of a failed read). An answer for
/// another profile fails them all.
pub(crate) fn keys_9e(
    s: &mut Session,
    profile: u8,
    ids: &[u8],
    layer: Layer,
) -> Result<Vec<Result<Action>>> {
    assert!(!ids.is_empty() && ids.len() <= BATCH);
    let mut args = vec![profile];
    for &id in ids {
        args.extend_from_slice(&[id, layer as u8, 0, 0, 0, 0, 0, 0, 0]);
    }
    let want = 1 + RECORD * ids.len();
    let mut d = s.query(cmd::KEYS_GET, &args, want)?;
    let blank = |d: &[u8]| {
        d[1..want]
            .chunks(RECORD)
            .all(|r| r[4..].iter().all(|&b| b == 0))
    };
    if blank(&d) {
        d = s.query(cmd::KEYS_GET, &args, want)?;
    }
    echoes(cmd::KEYS_GET, &d, &[profile])?;
    let records: Vec<&[u8]> = d[1..want].chunks(RECORD).collect();
    Ok(ids
        .iter()
        .map(|&id| {
            let r = records
                .iter()
                .find(|r| r[0] == id && r[1] == layer as u8)
                .ok_or(Error::Unexpected {
                    cmd: cmd::KEYS_GET,
                    data: d.clone(),
                })?;
            action_at(cmd::KEYS_GET, r, 2)
        })
        .collect())
}

/// A key of an analog-v1 board: its action and its two actuation bytes,
/// which `02/12` always writes together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AnalogKey {
    pub action: Action,
    /// The actuation point (0..255 is 1.5 to
    /// 3.6 mm).
    pub thr_l: u8,
    /// The reset point, same scale.
    pub thr_h: u8,
}

pub(crate) fn key_92(s: &mut Session, profile: u8, key_id: u8, layer: Layer) -> Result<AnalogKey> {
    let asked = [profile, key_id, layer as u8];
    let d = s.query(cmd::ANALOG_KEY_GET, &asked, 7)?;
    echoes(cmd::ANALOG_KEY_GET, &d, &asked[..2])?;
    Ok(AnalogKey {
        action: action_at(cmd::ANALOG_KEY_GET, &d, 5)?,
        thr_l: d[3],
        thr_h: d[4],
    })
}

fn check_v1_action(action: &Action) -> Result<()> {
    check_action(action)?;
    if action.encode().1.len() > V1_DATA {
        return invalid(format!(
            "{action} does not fit: this keyboard keeps {V1_DATA} bytes of a key's action"
        ));
    }
    Ok(())
}

/// Writes a key of an analog-v1 board. The caller checks the profile.
pub(crate) fn set_key_12(
    s: &mut Session,
    profile: u8,
    key_id: u8,
    layer: Layer,
    key: &AnalogKey,
) -> Result<()> {
    check_v1_action(&key.action)?;
    let (fn_id, data) = key.action.encode();
    let mut args = vec![
        profile,
        key_id,
        layer as u8,
        key.thr_l,
        key.thr_h,
        fn_id,
        data.len() as u8,
    ];
    args.extend_from_slice(&data);
    s.command(cmd::ANALOG_KEY_SET, &args).map(drop)
}

// ---- the keys of a device -------------------------------------------------------

/// Whether the entry's key mapping is a keypad's.
fn is_keypad(s: &Session) -> bool {
    matches!(s.has(CapKind::Keys), Some(Cap::Keys { keypad: true, .. }))
}

/// Every key this kind of device can name: [`Key::ALL`], and on a keypad
/// [`KEYPAD_KEYS`] too.
pub fn known_keys(s: &Session) -> Vec<Key> {
    let extra: &[Key] = if is_keypad(s) { &KEYPAD_KEYS } else { &[] };
    Key::ALL.iter().chain(extra).copied().collect()
}

/// A key by name among [`known_keys`].
pub fn find_key(s: &Session, name: &str) -> Option<Key> {
    let name = name.to_ascii_lowercase();
    known_keys(s).into_iter().find(|k| k.name == name)
}

fn key_set(product: u16, edition: u8, layout: u8) -> Option<&'static [u8]> {
    let i = keysets::INDEX
        .binary_search_by_key(&(product, edition, layout), |&(p, e, l, _)| (p, e, l))
        .ok()?;
    Some(keysets::KEY_SETS[keysets::INDEX[i].3 as usize])
}

/// The key ids the catalog lists for a product (its wired PID), edition
/// and layout code (both from `00/86`; the Mac bit of the layout is
/// ignored). An edition without its own list falls back to edition 0, as
/// the keyboard pictures do.
pub fn layout_key_ids(product: u16, edition: u8, layout: u8) -> Option<&'static [u8]> {
    let layout = layout & 0x7f;
    key_set(product, edition, layout).or_else(|| key_set(product, 0, layout))
}

/// The keys of the connected keyboard or keypad, in [`known_keys`] order:
/// reads its layout and edition (`00/86`) and takes the catalog's key set
/// for them. A keypad has one layout, whatever it reports. Without a key
/// set, a keyboard gets the keys its layout family has
/// ([`KbdLayout::has`]) and a keypad every key it can name.
pub fn device_keys(s: &mut Session) -> Result<Vec<Key>> {
    s.need(CapKind::Keys)?;
    let (layout, edition) = identity::edition(s)?;
    let product = s.info().product;
    let ids = layout_key_ids(product, edition, layout).or_else(|| {
        if !is_keypad(s) {
            return None;
        }
        let first = keysets::INDEX.iter().find(|&&(p, ..)| p == product)?;
        Some(keysets::KEY_SETS[first.3 as usize])
    });
    let keys = known_keys(s);
    Ok(match ids {
        Some(ids) => keys.into_iter().filter(|k| ids.contains(&k.id)).collect(),
        None if is_keypad(s) => keys,
        None => {
            let family = KbdLayout::from_code(layout);
            keys.into_iter().filter(|&k| family.has(k)).collect()
        }
    })
}

// ---- the session API ------------------------------------------------------------

/// Selector: `profile << 16 | layer << 8 | key id`.
pub fn key(profile: u8, key_id: u8, layer: Layer) -> SettingKey {
    SettingKey::new(
        CapKind::Keys,
        (profile as u32) << 16 | (layer as u32) << 8 | key_id as u32,
    )
}

/// Checks the entry's encodings, the layer and the profile (1, or up to
/// the entry's [`Cap::Profiles`] slots), and returns how keys are read.
fn check(s: &Session, profile: u8, layer: Layer) -> Result<KeysRead> {
    let Cap::Keys {
        read,
        write,
        layers,
        ..
    } = *s.need(CapKind::Keys)?
    else {
        unreachable!()
    };
    match (read, write) {
        (KeysRead::Single8d | KeysRead::Batch9e, KeysWrite::Assign0d)
        | (KeysRead::Single92, KeysWrite::Analog12) => {}
        _ => return unsupported(format!("keys through {read:?} and {write:?}")),
    }
    if layer as u8 >= layers {
        return invalid("this device has no Hypershift layer");
    }
    let slots = match s.has(CapKind::Profiles) {
        Some(Cap::Profiles { slots }) => *slots,
        _ => 1,
    };
    if !(1..=slots).contains(&profile) {
        return invalid(format!("profile must be 1..={slots}"));
    }
    Ok(read)
}

/// One key's action, through the entry's read. No checks.
fn read_one(
    s: &mut Session,
    read: KeysRead,
    profile: u8,
    key_id: u8,
    layer: Layer,
) -> Result<Action> {
    match read {
        KeysRead::Single8d => key_8d(s, profile, key_id, layer),
        KeysRead::Single92 => key_92(s, profile, key_id, layer).map(|k| k.action),
        KeysRead::Batch9e => keys_9e(s, profile, &[key_id], layer)?.remove(0),
    }
}

pub fn key_action(s: &mut Session, profile: u8, key_id: u8, layer: Layer) -> Result<Action> {
    let read = check(s, profile, layer)?;
    s.reading(key(profile, key_id, layer), |s| {
        read_one(s, read, profile, key_id, layer)
    })
}

/// What each of `ids` does on `layer` in `profile`, each key's own
/// result: eight keys per request on boards that read with `02/9e`, one
/// at a time on the others. Fails as a whole only on the checks.
pub fn key_actions(
    s: &mut Session,
    profile: u8,
    ids: &[u8],
    layer: Layer,
) -> Result<Vec<Result<Action>>> {
    let read = check(s, profile, layer)?;
    let mut out = Vec::with_capacity(ids.len());
    if read != KeysRead::Batch9e {
        for &id in ids {
            out.push(s.reading(key(profile, id, layer), |s| {
                read_one(s, read, profile, id, layer)
            }));
        }
        return Ok(out);
    }
    for chunk in ids.chunks(BATCH) {
        let got = match keys_9e(s, profile, chunk, layer) {
            Ok(got) => got,
            Err(e) => chunk.iter().map(|_| Err(copy_error(&e))).collect(),
        };
        for (&id, r) in chunk.iter().zip(got) {
            out.push(s.reading(key(profile, id, layer), |_| r));
        }
    }
    Ok(out)
}

/// The same error again, for each key of a request that failed.
pub(crate) fn copy_error(e: &Error) -> Error {
    match e {
        Error::Io(io) => Error::Io(std::io::Error::new(io.kind(), io.to_string())),
        Error::NotFound => Error::NotFound,
        Error::KeyboardNotFound => Error::KeyboardNotFound,
        Error::Crc => Error::Crc,
        &Error::Mismatch { sent, got } => Error::Mismatch { sent, got },
        &Error::TidMismatch { sent, tid, got } => Error::TidMismatch { sent, tid, got },
        &Error::Status { cmd, status } => Error::Status { cmd, status },
        Error::Unexpected { cmd, data } => Error::Unexpected {
            cmd: *cmd,
            data: data.clone(),
        },
        Error::InvalidArgument(m) => Error::InvalidArgument(m.clone()),
        Error::NotRead(m) => Error::NotRead(m.clone()),
        Error::Unsupported(m) => Error::Unsupported(m.clone()),
        Error::ReadOnly(m) => Error::ReadOnly(m.clone()),
        Error::NotKept(m) => Error::NotKept(m.clone()),
    }
}

pub fn set_key_action(
    s: &mut Session,
    profile: u8,
    key_id: u8,
    layer: Layer,
    action: &Action,
) -> Result<()> {
    let read = check(s, profile, layer)?;
    let k = key(profile, key_id, layer);
    if read == KeysRead::Single92 {
        check_v1_action(action)?;
        s.may_write(k)?;
        // 02/12 carries the key's actuation too: keep what it has. A read
        // like any other: one that fails takes the key out of the ledger.
        let cur = s.reading(k, |s| key_92(s, profile, key_id, layer))?;
        let new = AnalogKey {
            action: action.clone(),
            ..cur
        };
        set_key_12(s, profile, key_id, layer, &new)?;
        // Compare the bytes, not the decoded action: a turbo rate does
        // not always survive the trip through its period (36 reads back
        // as 37).
        let bytes = |k: &AnalogKey| (k.thr_l, k.thr_h, k.action.encode());
        let want = bytes(&new);
        return s.kept(k, want, |s| {
            key_92(s, profile, key_id, layer).map(|r| bytes(&r))
        });
    }
    check_action(action)?;
    s.may_write(k)?;
    set_key_0d(s, profile, key_id, layer, action)?;
    s.kept(k, action.encode(), |s| {
        read_one(s, read, profile, key_id, layer).map(|a| a.encode())
    })
}

/// Reading every key takes many requests, so a dump reads two on profile
/// 1 to show the format: Esc and A (ids 110 and 31) on a keyboard, 1 and
/// W (ids 2 and 18) on a keypad.
pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Cap::Keys { layers, keypad, .. } = *cap else {
        return;
    };
    let shown: [(&str, u8); 2] = if keypad {
        [("1", 2), ("w", 18)]
    } else {
        [("esc", 110), ("a", 31)]
    };
    for (name, id) in shown {
        for layer in [Layer::Normal, Layer::Hypershift] {
            if layer as u8 >= layers {
                continue;
            }
            out.read(s, format!("key {name} ({id}) {layer:?}"), |s| {
                key_action(s, 1, id, layer).map(|a| a.to_string())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;
    use crate::action::MouseButton;
    use crate::cap::testing::{self, TEST_KBD};
    use crate::catalog::{all, by_pid, DeviceInfo, Guid, P25Frame};
    use crate::io::fake::FakeDevice;
    use crate::io::{Collection, FeatureIo, Found};
    use crate::proto::p25::{Report, Status};
    use crate::session::Dir;
    use crate::Link;

    /// A keyboard that reads 8 keys at a time (third analog generation).
    static BATCH_KBD: DeviceInfo = DeviceInfo {
        pid: 0xfff2,
        product: 0xfff2,
        caps: &[
            Cap::Profiles { slots: 5 },
            Cap::Keys {
                read: KeysRead::Batch9e,
                write: KeysWrite::Assign0d,
                layers: 2,
                keypad: false,
            },
        ],
        ..TEST_KBD
    };

    /// A keyboard that reads one key at a time, with a Hypershift layer.
    static SINGLE_KBD: DeviceInfo = DeviceInfo {
        pid: 0xfff4,
        product: 0xfff4,
        caps: &[
            Cap::Profiles { slots: 5 },
            Cap::Keys {
                read: KeysRead::Single8d,
                write: KeysWrite::Assign0d,
                layers: 2,
                keypad: false,
            },
        ],
        ..TEST_KBD
    };

    /// A first-generation analog keyboard.
    static V1_KBD: DeviceInfo = DeviceInfo {
        pid: 0xfff3,
        product: 0xfff3,
        caps: &[
            Cap::Profiles { slots: 4 },
            Cap::Keys {
                read: KeysRead::Single92,
                write: KeysWrite::Analog12,
                layers: 2,
                keypad: false,
            },
        ],
        ..TEST_KBD
    };

    /// Answers `02/9e` from the request: each key sends the HID usage
    /// equal to its id. Echoes everything else.
    #[derive(Default)]
    struct Batch {
        pending: Option<Report>,
    }

    impl FeatureIo for Batch {
        fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
            self.pending = Some(P25Frame::STANDARD.decode(buf).unwrap());
            Ok(())
        }

        fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
            let mut r = self.pending.take().unwrap();
            r.status = Status::Ok;
            if (r.class, r.id) == (0x02, 0x9e) {
                for rec in r.args[1..1 + RECORD * BATCH].chunks_mut(RECORD) {
                    let id = rec[0];
                    if id != 0 {
                        rec[2..6].copy_from_slice(&[2, 2, 0, id]);
                    }
                }
            }
            buf.copy_from_slice(&P25Frame::STANDARD.encode(&r).unwrap());
            Ok(())
        }
    }

    /// A request as the fake's log prints it, `args` padded to `size`.
    fn line(head: &str, args: &[u8], size: usize) -> String {
        let mut a = args.to_vec();
        a.resize(size, 0);
        let hex: String = a.iter().map(|b| format!("{b:02x}")).collect();
        format!("{head} n={size} {hex}")
    }

    fn usage(u: u8) -> Action {
        Action::Key {
            modifiers: 0,
            usage: u,
        }
    }

    #[test]
    fn profiles_and_layers_from_the_entry() {
        let fake = testing::fake();
        fake.answer(0x02, 0x8d, &[1, 34, 0, 2, 2, 0, 0x09]);
        let mut s = testing::session(&TEST_KBD, &fake);
        // TEST_KBD: three profiles, no Hypershift layer.
        assert!(key_action(&mut s, 4, 34, Layer::Normal).is_err());
        assert!(key_action(&mut s, 1, 34, Layer::Hypershift).is_err());
        assert!(fake.sent().is_empty());
        assert_eq!(
            key_action(&mut s, 1, 34, Layer::Normal).unwrap(),
            Action::Key {
                modifiers: 0,
                usage: 0x09
            }
        );
        assert!(matches!(
            set_key_action(&mut s, 2, 34, Layer::Normal, &Action::Disabled),
            Err(Error::NotRead(_))
        ));
        fake.remember_writes(true);
        set_key_action(&mut s, 1, 34, Layer::Normal, &Action::Disabled).unwrap();
        assert_eq!(
            fake.sent_lines()[1],
            "02/0d [new] n=10 01220000000000000000"
        );
    }

    #[test]
    fn single_reads_go_one_key_per_request() {
        let fake = testing::fake();
        fake.answer(0x02, 0x8d, &[1, 31, 0, 2, 2, 0, 0x04]);
        let mut s = testing::session(&TEST_KBD, &fake);
        let got = key_actions(&mut s, 1, &[31, 31], Layer::Normal).unwrap();
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|r| *r.as_ref().unwrap() == usage(0x04)));
        assert_eq!(
            fake.sent_lines(),
            [
                "02/8d [new] n=10 011f0000000000000000",
                "02/8d [new] n=10 011f0000000000000000",
            ]
        );
    }

    #[test]
    fn batch_reads_eight_keys_per_request() {
        let mut s = Session::with_io(&BATCH_KBD, Link::Wired, Box::new(Batch::default())).unwrap();
        s.trace(true);
        let ids: Vec<u8> = (1..=10).collect();
        let got = key_actions(&mut s, 2, &ids, Layer::Hypershift).unwrap();
        let want: Vec<Action> = ids.iter().map(|&id| usage(id)).collect();
        assert_eq!(
            got.into_iter().map(|r| r.unwrap()).collect::<Vec<_>>(),
            want
        );
        let sent: Vec<String> = s
            .trace(false)
            .iter()
            .filter(|f| f.dir == Dir::Out)
            .map(|f| format!("{:?}", P25Frame::STANDARD.decode(&f.bytes).unwrap()))
            .collect();
        let mut first = vec![2];
        for id in 1..=8 {
            first.extend_from_slice(&[id, 1, 0, 0, 0, 0, 0, 0, 0]);
        }
        let mut second = vec![2];
        for id in 9..=10 {
            second.extend_from_slice(&[id, 1, 0, 0, 0, 0, 0, 0, 0]);
        }
        assert_eq!(
            sent,
            [
                line("02/9e [new]", &first, 80),
                line("02/9e [new]", &second, 80)
            ]
        );
        // Every key read is in the ledger.
        for &id in &ids {
            assert!(s.ledger().has(key(2, id, Layer::Hypershift)));
        }
    }

    #[test]
    fn batch_records_are_matched_by_id() {
        let fake = testing::fake();
        // Esc and A, both disabled: every record's data is zero, so the
        // keys are asked for again, once.
        fake.answer(
            0x02,
            0x9e,
            &[1, 110, 0, 0, 0, 0, 0, 0, 0, 0, 31, 0, 0, 0, 0, 0, 0, 0, 0],
        );
        let mut s = testing::session(&BATCH_KBD, &fake);
        let got = key_actions(&mut s, 1, &[110, 31], Layer::Normal).unwrap();
        assert!(got.iter().all(|r| *r.as_ref().unwrap() == Action::Disabled));
        assert_eq!(fake.sent().len(), 2);
        // Records come back in any order; a key without its record fails
        // alone and is not in the ledger.
        fake.clear_log();
        fake.answer(
            0x02,
            0x9e,
            &[
                1, 31, 0, 2, 2, 0, 0x04, 0, 0, 0, 110, 0, 2, 2, 0, 0x29, 0, 0, 0,
            ],
        );
        let got = key_actions(&mut s, 1, &[110, 31, 50], Layer::Normal).unwrap();
        assert_eq!(*got[0].as_ref().unwrap(), usage(0x29));
        assert_eq!(*got[1].as_ref().unwrap(), usage(0x04));
        assert!(matches!(got[2], Err(Error::Unexpected { .. })));
        assert_eq!(fake.sent().len(), 1);
        assert!(s.ledger().has(key(1, 31, Layer::Normal)));
        assert!(!s.ledger().has(key(1, 50, Layer::Normal)));
        // A refused request fails each of its keys.
        fake.status(0x02, 0x9e, 5);
        let got = key_actions(&mut s, 1, &[110, 31], Layer::Normal).unwrap();
        assert!(got.iter().all(|r| matches!(r, Err(Error::Status { .. }))));
        assert!(!s.ledger().has(key(1, 31, Layer::Normal)));
    }

    #[test]
    fn batch_boards_write_with_0d_and_read_back_with_9e() {
        let fake = testing::fake();
        fake.answer(0x02, 0x9e, &[1, 31, 0, 2, 2, 0, 0x04]);
        let mut s = testing::session(&BATCH_KBD, &fake);
        let esc = usage(0x29);
        assert!(matches!(
            set_key_action(&mut s, 1, 31, Layer::Normal, &esc),
            Err(Error::NotRead(_))
        ));
        assert_eq!(key_action(&mut s, 1, 31, Layer::Normal).unwrap(), usage(4));
        assert_eq!(fake.sent_lines(), [line("02/9e [new]", &[1, 31], 80)]);
        fake.clear_log();
        // The fake still answers A: the write is not kept.
        assert!(matches!(
            set_key_action(&mut s, 1, 31, Layer::Normal, &esc),
            Err(Error::NotKept(_))
        ));
        assert_eq!(
            fake.sent_lines(),
            [
                "02/0d [new] n=10 011f0002020029000000".to_string(),
                line("02/9e [new]", &[1, 31], 80),
            ]
        );
    }

    #[test]
    fn analog_v1_keys_keep_their_actuation() {
        let fake = testing::fake();
        fake.answer(0x02, 0x92, &[1, 31, 0, 0x40, 0x30, 2, 2, 0, 0x04]);
        let mut s = testing::session(&V1_KBD, &fake);
        assert_eq!(key_action(&mut s, 1, 31, Layer::Normal).unwrap(), usage(4));
        assert_eq!(fake.sent_lines(), ["02/92 [new] n=10 011f0000000000000000"]);
        fake.clear_log();
        fake.remember_writes(true);
        set_key_action(&mut s, 1, 31, Layer::Normal, &Action::Media(0xe9)).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                // The actuation bytes, the new action with them, the read
                // back.
                "02/92 [new] n=10 011f0000000000000000",
                "02/12 [new] n=10 011f0040300a0200e900",
                "02/92 [new] n=10 011f0000000000000000",
            ]
        );
        // An action with four data bytes does not fit: nothing is sent.
        fake.clear_log();
        let turbo = Action::KeyTurbo {
            modifiers: 0,
            usage: 4,
            rate: 10,
        };
        assert!(matches!(
            set_key_action(&mut s, 1, 31, Layer::Normal, &turbo),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn analog_v1_read_back_compares_bytes() {
        let fake = testing::fake();
        fake.answer(0x02, 0x92, &[1, 31, 0, 0x40, 0x30, 2, 2, 0, 0x04]);
        let mut s = testing::session(&V1_KBD, &fake);
        key_action(&mut s, 1, 31, Layer::Normal).unwrap();
        fake.clear_log();
        fake.remember_writes(true);
        // 1000 / 36 = 27 ms, which reads back as 1000 / 27 = 37 a second:
        // the device kept what was sent all the same.
        let turbo = Action::MouseTurbo {
            button: MouseButton::Left,
            rate: 36,
        };
        set_key_action(&mut s, 1, 31, Layer::Normal, &turbo).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "02/92 [new] n=10 011f0000000000000000",
                "02/12 [new] n=10 011f0040300e0301001b",
                "02/92 [new] n=10 011f0000000000000000",
            ]
        );
    }

    #[test]
    fn an_answer_for_another_key_is_no_read() {
        let a = key(1, 31, Layer::Normal);
        let esc = usage(0x29);
        // A third byte that is not the layer asked for is no reason to
        // refuse a single-key answer.
        let fake = testing::fake();
        fake.answer(0x02, 0x8d, &[1, 31, 1, 2, 2, 0, 0x04]);
        fake.answer(0x02, 0x92, &[1, 31, 1, 0x40, 0x30, 2, 2, 0, 0x04]);
        for info in [&SINGLE_KBD, &V1_KBD] {
            let mut s = testing::session(info, &fake);
            assert_eq!(key_action(&mut s, 1, 31, Layer::Normal).unwrap(), usage(4));
        }
        // The profile and the key, each wrong in turn.
        for sel in [[2, 31, 0], [1, 32, 0]] {
            let answer = |tail: &[u8]| [&sel[..], tail].concat();
            // One key per request.
            let fake = testing::fake();
            fake.answer(0x02, 0x8d, &answer(&[2, 2, 0, 0x04]));
            let mut s = testing::session(&SINGLE_KBD, &fake);
            assert!(matches!(
                key_action(&mut s, 1, 31, Layer::Normal),
                Err(Error::Unexpected { .. })
            ));
            assert!(!s.ledger().has(a));
            assert!(matches!(
                set_key_action(&mut s, 1, 31, Layer::Normal, &esc),
                Err(Error::NotRead(_))
            ));
            // The read-back of a write must name the key too.
            fake.answer(0x02, 0x8d, &[1, 31, 0, 2, 2, 0, 0x04]);
            key_action(&mut s, 1, 31, Layer::Normal).unwrap();
            fake.answer(0x02, 0x8d, &answer(&[2, 2, 0, 0x29]));
            assert!(matches!(
                set_key_action(&mut s, 1, 31, Layer::Normal, &esc),
                Err(Error::Unexpected { .. })
            ));
            assert!(!s.ledger().has(a));

            // Analog v1: the actuation of another key is not written to
            // this one. Nothing goes out after the read.
            let fake = testing::fake();
            fake.answer(0x02, 0x92, &[1, 31, 0, 0x40, 0x30, 2, 2, 0, 0x04]);
            let mut s = testing::session(&V1_KBD, &fake);
            key_action(&mut s, 1, 31, Layer::Normal).unwrap();
            fake.answer(0x02, 0x92, &answer(&[0x99, 0x88, 2, 2, 0, 0x04]));
            fake.clear_log();
            assert!(matches!(
                set_key_action(&mut s, 1, 31, Layer::Normal, &esc),
                Err(Error::Unexpected { .. })
            ));
            assert_eq!(fake.sent_lines(), ["02/92 [new] n=10 011f0000000000000000"]);
            // The read that failed took the key out of the ledger.
            assert!(!s.ledger().has(a));
            assert!(matches!(
                key_action(&mut s, 1, 31, Layer::Normal),
                Err(Error::Unexpected { .. })
            ));
        }
        // The batch read: a record for the key asked, of another profile.
        let fake = testing::fake();
        fake.answer(0x02, 0x9e, &[2, 31, 0, 2, 2, 0, 0x04]);
        let mut s = testing::session(&BATCH_KBD, &fake);
        let got = key_actions(&mut s, 1, &[31], Layer::Normal).unwrap();
        assert!(matches!(got[0], Err(Error::Unexpected { .. })));
        assert!(!s.ledger().has(a));
    }

    #[test]
    fn keypads_name_their_own_keys() {
        let pad = by_pid(0x02eb).unwrap();
        let fake = testing::fake();
        // The Tartarus V2 Pro has one layout (0); any code finds it.
        fake.answer(0x00, 0x86, &[1, 0, 0]);
        let mut s = testing::session(pad, &fake);
        let names: Vec<&str> = device_keys(&mut s)
            .unwrap()
            .iter()
            .map(|k| k.name)
            .collect();
        assert_eq!(
            names,
            [
                "grave",
                "1",
                "2",
                "3",
                "4",
                "5",
                "tab",
                "q",
                "w",
                "e",
                "r",
                "t",
                "i",
                "capslock",
                "a",
                "s",
                "d",
                "f",
                "g",
                "lshift",
                "z",
                "x",
                "c",
                "v",
                "b",
                "lctrl",
                "space",
                "left",
                "up",
                "down",
                "right",
                "fn",
                "profile-cycle",
                "keymap-cycle",
                "stick-button",
            ]
        );
        assert_eq!(find_key(&s, "Profile-Cycle").unwrap().id, 217);
        let kbd = testing::session(&BATCH_KBD, &testing::fake());
        assert!(find_key(&kbd, "profile-cycle").is_none());
        assert_eq!(find_key(&kbd, "esc").unwrap().id, 110);
        // Keypad keys read like the others; a mouse button is an action.
        fake.answer(0x02, 0x9e, &[1, 217, 0, 1, 1, 4]);
        assert_eq!(
            key_action(&mut s, 1, 217, Layer::Normal).unwrap(),
            Action::Mouse(MouseButton::from_code(4).unwrap())
        );
    }

    #[test]
    fn keyboards_read_the_keys_of_their_layout() {
        let he = by_pid(0x02e4).unwrap();
        let fake = testing::fake();
        let mut s = testing::session(he, &fake);
        let names = |s: &mut Session| -> Vec<&'static str> {
            device_keys(s).unwrap().iter().map(|k| k.name).collect()
        };
        // US, and US for Mac: a 65% board, no F-keys, no numpad.
        for code in [1, 0x81] {
            fake.answer(0x00, 0x86, &[code, 0, 0]);
            let us = names(&mut s);
            assert!(us.contains(&"esc") && us.contains(&"backslash"), "{us:?}");
            assert!(!us.contains(&"f1") && !us.contains(&"kp-1"), "{us:?}");
            assert!(!us.contains(&"non-us-hash"), "{us:?}");
        }
        // German: the ISO keys instead of the backslash.
        fake.answer(0x00, 0x86, &[3, 0, 0]);
        let de = names(&mut s);
        assert!(de.contains(&"non-us-hash") && de.contains(&"non-us-backslash"));
        assert!(!de.contains(&"backslash"));
        // A layout without a key set: the keys of its layout family.
        fake.answer(0x00, 0x86, &[30, 0, 0]);
        let other = names(&mut s);
        assert!(other.contains(&"kp-1") && other.contains(&"non-us-hash"));
        assert!(!other.contains(&"yen"));
    }

    #[test]
    fn key_sets_of_the_verified_keyboard_match_its_layouts() {
        // The BlackWidow V3 Pro's key sets agree with the layout rules of
        // its hand-drawn picture.
        let ids = |layout: KbdLayout| -> Vec<u8> {
            let mut v: Vec<u8> = Key::ALL
                .iter()
                .filter(|&&k| layout.has(k))
                .map(|k| k.id)
                .collect();
            v.sort();
            v
        };
        assert_eq!(
            layout_key_ids(0x025a, 0, 1),
            Some(&ids(KbdLayout::Ansi)[..])
        );
        assert_eq!(layout_key_ids(0x025a, 0, 3), Some(&ids(KbdLayout::Iso)[..]));
        // An edition without its own key sets takes edition 0's.
        assert_eq!(layout_key_ids(0x025a, 128, 3), layout_key_ids(0x025a, 0, 3));
        assert_eq!(layout_key_ids(0x025a, 0, 30), None);
    }

    #[test]
    fn every_key_set_names_known_keys() {
        for set in keysets::KEY_SETS {
            assert!(set.windows(2).all(|w| w[0] < w[1]));
            for id in *set {
                assert!(
                    Key::ALL.iter().chain(&KEYPAD_KEYS).any(|k| k.id == *id),
                    "{id}"
                );
            }
        }
        assert!(keysets::INDEX
            .windows(2)
            .all(|w| (w[0].0, w[0].1, w[0].2) < (w[1].0, w[1].1, w[1].2)));
        // Every board with a key mapping has key sets.
        for d in all() {
            if d.has(|c| matches!(c, Cap::Keys { .. })) {
                assert!(
                    keysets::INDEX.iter().any(|e| e.0 == d.product),
                    "{:04x}",
                    d.pid
                );
            }
        }
    }

    fn collection(mi: u8) -> Collection {
        Collection {
            path: format!("mi{mi}"),
            mi: Some(mi),
            col: None,
            usage_page: 1,
            usage: 2,
            input_len: 0,
            output_len: 0,
            feature_len: 91,
        }
    }

    #[test]
    fn mi_03_boards_open_their_interface() {
        // Interface 3 boards take their MI_03 collection without probing,
        // even when MI_02 has a feature report of the same size; interface
        // 2 boards take MI_02.
        for (pid, mi) in [(0x0266, 3), (0x02e4, 3), (0x02eb, 3), (0x0227, 2)] {
            let info = by_pid(pid).unwrap();
            assert_eq!(info.iface(), Some(mi), "{pid:04x}");
            let found = Found {
                info: Some(info),
                pid,
                link: Link::Wired,
                container: Some(Guid(1)),
                collections: vec![collection(1), collection(2), collection(3)],
                shared: None,
            };
            let fake = FakeDevice::default();
            let mut opened = Vec::new();
            let s = Session::open_with(&found, info, &mut |c| {
                opened.push(c.path.clone());
                Ok(Box::new(fake.clone()) as Box<dyn FeatureIo>)
            })
            .unwrap();
            assert_eq!(s.channel().unwrap().mi, Some(mi), "{pid:04x}");
            assert_eq!(opened, [format!("mi{mi}")]);
            assert!(fake.sent().is_empty());
        }
    }
}
