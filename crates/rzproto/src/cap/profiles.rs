//! Onboard profiles (class 05): the slots a device stores its settings
//! in, which of them hold a profile, and which one is in use.
//!
//! Layout: docs/protocol.md section 3.8. Every command takes the
//! profile id (the slot, 1..=[`Cap::Profiles`] `slots`) as its first
//! argument byte. Slot 1 is the default profile and always exists.
//!
//! | Cmd | Size | Args | What it does | Here |
//! |---|---|---|---|---|
//! | `05/8a` | 1 | → `[n]` | the number of slots the firmware supports | [`max`] |
//! | `05/80` | 1 | → `[n]` | how many slots hold a profile (the first byte of `05/81`) | not used |
//! | `05/81` | 80 | → `[count, ids...]` | the slots that hold a profile | [`list`] |
//! | `05/84` / `05/04` | 1 | `[id]` | the profile in use / switch to it | [`active`], [`set_active`] |
//! | `05/02` | 1 | `[id]` | creates profile `id`: the slot then appears in `05/81` | [`create`] |
//! | `05/03` | 1 | `[id]` | deletes profile `id` and frees its slot | [`delete`] |
//! | `05/0b` | 1 | `[id]` | resets profile `id` to the firmware defaults (Synapse uses it in place of deleting on the analog-v3 keyboards) | [`reset`] |
//! | `05/88` / `05/08` | chunk + 5 | `[id, off BE16, total BE16, bytes...]` | Synapse's 250-byte name block of a profile, in chunks of 64 | [`name`] reads it |
//! | `05/8c` / `05/0c` | 4 | `[id, r, g, b]` | profile colour; defined in Synapse's library, never called | not used |
//!
//! The name block is a GUID (16 bytes, the first three groups
//! little-endian), the UTF-8 name (100 bytes, NUL-padded), the owner (128
//! bytes) and 6 bytes of padding. Synapse writes it right after `05/02`
//! when it fills a slot, and never for slot 1. Writing it would mean
//! inventing Synapse's GUIDs, so only reads are here: a slot created by
//! [`create`] has no name, and Synapse may show it unnamed.
//!
//! Only on-device operations: nothing here keeps profiles on the host.
//! Settings that live in a profile (DPI, polling, scroll, keys...) are
//! written by their own capability; [`targets`] says which profiles a
//! setting goes to, the way Synapse does it.
//!
//! Selectors ([`SettingKey`]): 0 the profile in use, 1 the slot list.

use super::{invalid, CapKind, Readings, SettingKey};
use crate::catalog::Cap;
use crate::session::{Session, Unreadable};
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const PROFILE_CREATE: Command = Command::new(0x05, 0x02, 1);
    pub const PROFILE_DELETE: Command = Command::new(0x05, 0x03, 1);
    pub const PROFILE_ACTIVE_SET: Command = Command::new(0x05, 0x04, 1);
    pub const PROFILE_RESET: Command = Command::new(0x05, 0x0b, 1);
    pub const PROFILE_LIST_GET: Command = Command::new(0x05, 0x81, 80);
    pub const PROFILE_ACTIVE_GET: Command = Command::new(0x05, 0x84, 1);
    pub const PROFILE_MAX_GET: Command = Command::new(0x05, 0x8a, 1);

    /// `05/88` for a chunk of `len` bytes: the size byte is the chunk plus
    /// the 5-byte header, as Synapse sends it.
    pub const fn profile_name_get(len: u8) -> Command {
        Command::new(0x05, 0x88, len + 5)
    }
}

/// The chunk size of the name block (the 90-byte report).
const NAME_CHUNK: u8 = 64;
/// The name's place in the name block.
const NAME_AT: usize = 16;
const NAME_LEN: usize = 100;
/// What [`name`] reads: Synapse's first two chunks, which hold the GUID
/// and the name.
const NAME_READ: usize = 2 * NAME_CHUNK as usize;

// ---- encodings (no capability check) --------------------------------------------

/// The profile in use.
pub(crate) fn active_84(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::PROFILE_ACTIVE_GET, &[], 1)?[0])
}

/// The slots that hold a profile: `[count, ids...]`. An answer with
/// fewer ids than its count is no list (a missing id would make a filled
/// slot look empty).
pub(crate) fn list_81(s: &mut Session) -> Result<Vec<u8>> {
    let d = s.query(cmd::PROFILE_LIST_GET, &[], 1)?;
    let n = d[0] as usize;
    if d.len() < 1 + n {
        return Err(Error::Unexpected {
            cmd: cmd::PROFILE_LIST_GET,
            data: d,
        });
    }
    Ok(d[1..1 + n].to_vec())
}

/// The number of slots the firmware supports.
pub(crate) fn max_8a(s: &mut Session) -> Result<u8> {
    Ok(s.query(cmd::PROFILE_MAX_GET, &[], 1)?[0])
}

/// Switches to profile `id` (1..=`slots`) after checking, with a read of
/// the list, that it holds a profile.
pub(crate) fn set_active_04(s: &mut Session, slots: u8, id: u8) -> Result<()> {
    if !(1..=slots).contains(&id) {
        return invalid(format!("profile must be 1..={slots}"));
    }
    if !list_81(s)?.contains(&id) {
        return invalid(format!(
            "profile {id} is empty; Synapse has to fill it first"
        ));
    }
    s.command(cmd::PROFILE_ACTIVE_SET, &[id]).map(drop)
}

/// The first `len` bytes of profile `id`'s name block, read in chunks
/// (`05/88 [id, off BE16, 0, 0]`, answered `[id, off BE16, size BE16,
/// bytes...]`).
pub(crate) fn name_block_88(s: &mut Session, id: u8, len: usize) -> Result<Vec<u8>> {
    let mut block = Vec::with_capacity(len);
    while block.len() < len {
        let off = block.len() as u16;
        let n = NAME_CHUNK.min((len - block.len()) as u8);
        let c = cmd::profile_name_get(n);
        let [hi, lo] = off.to_be_bytes();
        let d = s.query(c, &[id, hi, lo, 0, 0], 5 + n as usize)?;
        block.extend_from_slice(&d[5..5 + n as usize]);
    }
    Ok(block)
}

/// The name in a name block: `None` when the slot has none (its GUID is
/// blank, all 00 or all ff, as Synapse checks) or it is not UTF-8.
/// Control characters are left out: the name goes to a console and a
/// window as it is, and one could start a terminal escape sequence.
pub(crate) fn decode_name(block: &[u8]) -> Option<String> {
    let guid = block.get(..NAME_AT)?;
    if guid.iter().all(|&b| b == 0) || guid.iter().all(|&b| b == 0xff) {
        return None;
    }
    let raw = &block[NAME_AT..block.len().min(NAME_AT + NAME_LEN)];
    let raw = &raw[..raw.iter().position(|&b| b == 0).unwrap_or(raw.len())];
    let name = std::str::from_utf8(raw).ok()?;
    Some(name.chars().filter(|c| !c.is_control()).collect())
}

// ---- the session API ------------------------------------------------------------

/// Selector 0: the profile in use.
const ACTIVE: SettingKey = SettingKey::new(CapKind::Profiles, 0);
/// Selector 1: the list of slots that hold a profile.
const LIST: SettingKey = SettingKey::new(CapKind::Profiles, 1);

/// The entry's slot count, else [`Error::Unsupported`].
pub fn slots(s: &Session) -> Result<u8> {
    let Cap::Profiles { slots } = *s.need(CapKind::Profiles)? else {
        unreachable!()
    };
    Ok(slots)
}

fn in_range(s: &Session, id: u8) -> Result<u8> {
    let slots = slots(s)?;
    if !(1..=slots).contains(&id) {
        return invalid(format!("profile must be 1..={slots}"));
    }
    Ok(slots)
}

/// The profile in use.
pub fn active(s: &mut Session) -> Result<u8> {
    slots(s)?;
    s.reading(ACTIVE, active_84)
}

/// The slots that hold a profile, in the device's order.
pub fn list(s: &mut Session) -> Result<Vec<u8>> {
    slots(s)?;
    s.reading(LIST, list_81)
}

/// The number of slots the firmware reports (`05/8a`). The entry's
/// [`slots`] is what the other calls check against; this one is for
/// diagnostics.
pub fn max(s: &mut Session) -> Result<u8> {
    slots(s)?;
    max_8a(s)
}

/// Switches to profile `id`, which must hold a profile.
pub fn set_active(s: &mut Session, id: u8) -> Result<()> {
    let slots = in_range(s, id)?;
    s.may_write(ACTIVE)?;
    set_active_04(s, slots, id)?;
    s.kept(ACTIVE, id, active_84)
}

/// The name Synapse gave profile `id`, `None` when it has none. Slot 1
/// never has one and is not read.
pub fn name(s: &mut Session, id: u8) -> Result<Option<String>> {
    in_range(s, id)?;
    if id == 1 {
        return Ok(None);
    }
    Ok(decode_name(&name_block_88(s, id, NAME_READ)?))
}

/// Whether profile `id` holds a profile, read back after a write.
fn holds(id: u8) -> impl FnOnce(&mut Session) -> Result<bool> {
    move |s| list_81(s).map(|l| l.contains(&id))
}

/// Creates profile `id` (2..=slots) in an empty slot. The firmware fills
/// it with its defaults; it gets no name (see the module docs).
pub fn create(s: &mut Session, id: u8) -> Result<()> {
    in_range(s, id)?;
    if id == 1 {
        return invalid("profile 1 always exists");
    }
    s.may_write(LIST)?;
    if list_81(s)?.contains(&id) {
        return invalid(format!("profile {id} already exists"));
    }
    s.command(cmd::PROFILE_CREATE, &[id])?;
    s.kept(LIST, true, holds(id))
}

/// Deletes profile `id` (2..=slots), which must not be the one in use.
pub fn delete(s: &mut Session, id: u8) -> Result<()> {
    in_range(s, id)?;
    if id == 1 {
        return invalid("profile 1 cannot be deleted");
    }
    s.may_write(LIST)?;
    if !list_81(s)?.contains(&id) {
        return invalid(format!("profile {id} is empty"));
    }
    if active_84(s)? == id {
        return invalid(format!(
            "profile {id} is in use; switch to another one first"
        ));
    }
    s.command(cmd::PROFILE_DELETE, &[id])?;
    s.kept(LIST, false, holds(id))
}

/// Resets profile `id`, which must hold a profile, to the firmware's
/// defaults. Synapse only sends this to the analog-v3 keyboards; others
/// may answer "not supported". Nothing reads the
/// defaults back ([`Unreadable::ProfileReset`]).
pub fn reset(s: &mut Session, id: u8) -> Result<()> {
    in_range(s, id)?;
    s.may_write_unreadable(Unreadable::ProfileReset, Some(LIST))?;
    if !list_81(s)?.contains(&id) {
        return invalid(format!("profile {id} is empty"));
    }
    s.command(cmd::PROFILE_RESET, &[id]).map(drop)
}

/// The profiles a per-profile setting (DPI, polling, scroll...) is
/// written to when profile `active` is in use: profile 1, and the active
/// one when that is another, as Synapse does.
pub fn targets_for(active: u8) -> Vec<u8> {
    if active > 1 {
        vec![1, active]
    } else {
        vec![1]
    }
}

/// [`targets_for`] the profile in use. Without [`Cap::Profiles`], or
/// with a single slot, it is `[1]` and nothing is sent; else it reads the
/// profile in use (`05/84`). A device that answers that read with an
/// error status gets `[1]`, as in Synapse; I/O errors are returned.
pub fn targets(s: &mut Session) -> Result<Vec<u8>> {
    match s.has(CapKind::Profiles) {
        Some(Cap::Profiles { slots }) if *slots > 1 => {}
        _ => return Ok(vec![1]),
    }
    match active(s) {
        Ok(p) => Ok(targets_for(p)),
        Err(Error::Status { .. }) => Ok(vec![1]),
        Err(e) => Err(e),
    }
}

/// The name block's command, for the dump's frame masking.
pub(crate) const NAME_CMD: (u8, u8) = (0x05, 0x88);
/// Where the block's bytes start in an answer to [`NAME_CMD`], after
/// `[id, off BE16, size BE16]`.
pub(crate) const NAME_DATA_AT: usize = 5;

/// Masks bytes of a name block for a dump: every byte but 0 becomes `*`.
/// The block holds what the owner typed into Synapse (the profile's name
/// and the start of the owner field) and Synapse's GUID of the profile.
pub(crate) fn mask_block(bytes: &mut [u8]) {
    for b in bytes.iter_mut().filter(|b| **b != 0) {
        *b = b'*';
    }
}

/// The readings of a dump. A profile's name is the owner's own text, so
/// only its length is shown, as `*`; the dump masks the name block in the
/// raw frames too ([`mask_block`]).
pub fn dump(s: &mut Session, _cap: &Cap, out: &mut Readings) {
    out.read(s, "max profiles", |s| max(s).map(|n| n.to_string()));
    out.read(s, "active profile", |s| active(s).map(|p| p.to_string()));
    let mut filled = Vec::new();
    out.read(s, "profiles", |s| {
        filled = list(s)?;
        Ok(format!("{filled:?}"))
    });
    for id in filled.into_iter().filter(|&id| id != 1) {
        out.read(s, format!("profile {id} name"), |s| match name(s, id) {
            Ok(Some(n)) => Ok("*".repeat(n.chars().count())),
            Ok(None) => Ok("(none)".into()),
            // A cut answer is printed with its bytes.
            Err(Error::Unexpected { cmd, mut data }) => {
                mask_block(data.get_mut(NAME_DATA_AT..).unwrap_or_default());
                Err(Error::Unexpected { cmd, data })
            }
            Err(e) => Err(e),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_KBD, TEST_MOUSE};

    #[test]
    fn switches_to_filled_slots_only() {
        let fake = testing::fake();
        fake.answer(0x05, 0x84, &[1]);
        fake.answer(0x05, 0x81, &[2, 1, 2]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(active(&mut s).unwrap(), 1);
        assert!(matches!(
            set_active(&mut s, 4),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            set_active(&mut s, 3),
            Err(Error::InvalidArgument(_))
        ));
        fake.answer(0x05, 0x84, &[2]);
        set_active(&mut s, 2).unwrap();
        assert_eq!(
            fake.sent_lines()[2..],
            [
                format!("05/81 [new] n=80 {}", "00".repeat(80)).as_str(),
                "05/04 [new] n=1 02",
                "05/84 [new] n=1 00",
            ]
        );
    }

    #[test]
    fn reads_the_list_the_maximum_and_the_active_profile() {
        let fake = testing::fake();
        fake.answer(0x05, 0x8a, &[3]);
        fake.answer(0x05, 0x81, &[3, 1, 3, 2]);
        fake.answer(0x05, 0x84, &[3]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(max(&mut s).unwrap(), 3);
        assert_eq!(list(&mut s).unwrap(), [1, 3, 2]);
        assert_eq!(active(&mut s).unwrap(), 3);
        assert_eq!(
            fake.sent_lines(),
            [
                "05/8a [new] n=1 00".to_string(),
                format!("05/81 [new] n=80 {}", "00".repeat(80)),
                "05/84 [new] n=1 00".to_string(),
            ]
        );
        // An empty list.
        fake.answer(0x05, 0x81, &[0]);
        assert!(list(&mut s).unwrap().is_empty());
        // Devices without the capability send nothing.
        fake.clear_log();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(list(&mut m), Err(Error::Unsupported(_))));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn reads_names_in_chunks() {
        let fake = testing::fake();
        // The answer echoes id and offset; the fake gives the same bytes
        // to every chunk, which is enough for a name inside the first.
        let mut a = vec![2, 0, 0, 0, 64];
        a.extend_from_slice(&[0x11; 16]);
        a.extend_from_slice("FPS é".as_bytes());
        fake.answer(0x05, 0x88, &a);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(name(&mut s, 2).unwrap().as_deref(), Some("FPS é"));
        assert_eq!(
            fake.sent_lines(),
            [
                "05/88 [new] n=69 0200000000".to_string() + &"00".repeat(64),
                "05/88 [new] n=69 0200400000".to_string() + &"00".repeat(64),
            ]
        );
        // Slot 1 has no name block and is not read.
        fake.clear_log();
        assert_eq!(name(&mut s, 1).unwrap(), None);
        assert!(fake.sent().is_empty());
        assert!(matches!(name(&mut s, 4), Err(Error::InvalidArgument(_))));
    }

    #[test]
    fn decodes_names() {
        let mut block = vec![0u8; 116];
        assert_eq!(decode_name(&block), None, "blank GUID");
        block[..16].fill(0xff);
        assert_eq!(decode_name(&block), None, "erased GUID");
        block[0] = 0x12;
        assert_eq!(decode_name(&block).as_deref(), Some(""));
        block[16..21].copy_from_slice(b"Work\0");
        block[21..25].copy_from_slice(b"junk");
        assert_eq!(decode_name(&block).as_deref(), Some("Work"));
        // Control characters (C0, DEL and C1) are dropped; other
        // characters outside ASCII stay.
        let odd = "\x1b[2JGry\u{9b}\t \u{7f}é\0";
        block[16..16 + odd.len()].copy_from_slice(odd.as_bytes());
        assert_eq!(decode_name(&block).as_deref(), Some("[2JGry é"));
        // A name that fills its 100 bytes has no NUL.
        block[16..116].fill(b'a');
        assert_eq!(decode_name(&block).unwrap().len(), 100);
        block[16] = 0xff;
        assert_eq!(decode_name(&block), None, "not UTF-8");
        assert_eq!(decode_name(&block[..10]), None, "short");
    }

    /// TEST_KBD, verified: no read-before-write, no read back.
    static VERIFIED_KBD: crate::catalog::DeviceInfo = crate::catalog::DeviceInfo {
        status: crate::catalog::Status::Verified,
        lock: Some("test-kbd"),
        ..TEST_KBD
    };

    fn list_line() -> String {
        format!("05/81 [new] n=80 {}", "00".repeat(80))
    }

    type Op = fn(&mut Session, u8) -> Result<()>;

    #[test]
    fn refuses_slot_changes_that_cannot_work() {
        let fake = testing::fake();
        fake.answer(0x05, 0x81, &[2, 1, 2]);
        fake.answer(0x05, 0x84, &[2]);
        let mut s = testing::session(&TEST_KBD, &fake);

        // The write-after-read rule: the list first.
        for f in [create as Op, delete, reset] {
            assert!(matches!(f(&mut s, 2), Err(Error::NotRead(_))));
        }
        assert!(fake.sent().is_empty());
        list(&mut s).unwrap();

        // Ranges and slot states: refused without a write.
        for (what, f, id) in [
            ("create 1", create as Op, 1),
            ("create 4", create, 4),
            ("create a filled slot", create, 2),
            ("delete 1", delete, 1),
            ("delete an empty slot", delete, 3),
            ("delete the active profile", delete, 2),
            ("reset an empty slot", reset, 3),
            ("reset 0", reset, 0),
        ] {
            let r = f(&mut s, id);
            assert!(matches!(r, Err(Error::InvalidArgument(_))), "{what}: {r:?}");
        }
        assert!(
            fake.sent().iter().all(|r| r.id & 0x80 != 0),
            "a refused change wrote"
        );
    }

    #[test]
    fn a_list_shorter_than_its_count_is_no_list() {
        let fake = testing::fake();
        fake.answer_exact(0x05, 0x81, &[2, 1]);
        fake.answer(0x05, 0x84, &[1]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert!(matches!(list(&mut s), Err(Error::Unexpected { .. })));
        // Slot 2 is not taken for empty: no create goes out.
        assert!(matches!(create(&mut s, 2), Err(Error::NotRead(_))));

        // After a full read, a cut list is neither a read-back that
        // shows slot 2 gone nor a list in which it is free.
        fake.answer_exact(0x05, 0x81, &[2, 1, 2]);
        assert_eq!(list(&mut s).unwrap(), [1, 2]);
        fake.answer_exact(0x05, 0x81, &[2, 1]);
        assert!(matches!(delete(&mut s, 2), Err(Error::Unexpected { .. })));
        assert!(matches!(create(&mut s, 2), Err(Error::Unexpected { .. })));
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));
        // A properly encoded empty list is a list.
        fake.answer_exact(0x05, 0x81, &[0]);
        assert_eq!(list(&mut s).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn creates_deletes_and_resets_slots() {
        // Untested: each change is checked against the list and read back.
        // The fake keeps answering the old list, so the read back reports
        // that the device did not keep the change.
        let fake = testing::fake();
        fake.answer(0x05, 0x81, &[2, 1, 3]);
        fake.answer(0x05, 0x84, &[1]);
        let mut s = testing::session(&TEST_KBD, &fake);
        list(&mut s).unwrap();
        let l = list_line();
        for (f, id, want) in [
            (create as Op, 2, "05/02 [new] n=1 02"),
            (delete, 3, "05/03 [new] n=1 03"),
        ] {
            fake.clear_log();
            assert!(matches!(f(&mut s, id), Err(Error::NotKept(_))), "{want}");
            let mut sent = vec![l.as_str()];
            if want.starts_with("05/03") {
                sent.push("05/84 [new] n=1 00");
            }
            sent.extend([want, l.as_str()]);
            assert_eq!(fake.sent_lines(), sent);
        }
        // Reset has nothing to read back.
        fake.clear_log();
        reset(&mut s, 3).unwrap();
        assert_eq!(fake.sent_lines(), [l.as_str(), "05/0b [new] n=1 03"]);

        // Verified: the same requests without the read back.
        let fake = testing::fake();
        fake.answer(0x05, 0x81, &[2, 1, 3]);
        fake.answer(0x05, 0x84, &[1]);
        let mut s = testing::session(&VERIFIED_KBD, &fake);
        create(&mut s, 2).unwrap();
        delete(&mut s, 3).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                l.as_str(),
                "05/02 [new] n=1 02",
                l.as_str(),
                "05/84 [new] n=1 00",
                "05/03 [new] n=1 03",
            ]
        );
    }

    #[test]
    fn writes_go_to_profile_1_and_the_active_one() {
        assert_eq!(targets_for(0), [1]);
        assert_eq!(targets_for(1), [1]);
        assert_eq!(targets_for(3), [1, 3]);

        let fake = testing::fake();
        fake.answer(0x05, 0x84, &[3]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert_eq!(targets(&mut s).unwrap(), [1, 3]);
        assert_eq!(fake.sent_lines(), ["05/84 [new] n=1 00"]);
        // The read counts for the write-after-read rule.
        assert!(s.ledger().has(ACTIVE));

        // A device that does not report it: profile 1, as in Synapse.
        fake.status(0x05, 0x84, 3);
        assert_eq!(targets(&mut s).unwrap(), [1]);
        // A device that does not answer: the error.
        fake.fail_io(true);
        assert!(matches!(targets(&mut s), Err(Error::Io(_))));

        // Without the capability: profile 1, nothing sent.
        let fake = testing::fake();
        let mut m = testing::session(&TEST_MOUSE, &fake);
        assert_eq!(targets(&mut m).unwrap(), [1]);
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn dumps_the_slots_and_their_names() {
        let fake = testing::fake();
        fake.answer(0x05, 0x8a, &[3]);
        fake.answer(0x05, 0x81, &[2, 1, 2]);
        fake.answer(0x05, 0x84, &[2]);
        let mut a = vec![2, 0, 0, 0, 64];
        a.extend_from_slice(&[0x11; 16]);
        a.extend_from_slice(b"Work");
        fake.answer(0x05, 0x88, &a);
        let mut s = testing::session(&TEST_KBD, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        let cap = s.has(CapKind::Profiles).unwrap();
        dump(&mut s, cap, &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| format!("{}: {}", r.name, r.value.as_deref().unwrap()))
            .collect();
        assert_eq!(
            lines,
            [
                "max profiles: 3",
                "active profile: 2",
                "profiles: [1, 2]",
                "profile 2 name: ****",
            ]
        );
        assert!(fake.sent().iter().all(|r| r.id & 0x80 != 0));

        // An answer cut short is an error that prints its bytes: the
        // block's are masked there too, the header's are not.
        fake.answer_exact(0x05, 0x88, &a[..5 + 16 + 4]);
        let mut out = Readings::default();
        dump(&mut s, cap, &mut out);
        let e = out.items[3].value.as_ref().unwrap_err().to_string();
        assert!(e.starts_with("05/88: unexpected response [02, 00, 00, 00, 40, 2a, "));
        assert!(!e.contains("11") && !e.contains("57"), "{e}");
    }

    #[test]
    fn masks_name_blocks() {
        let mut b = *b"\x11\xffWork\0\0\x01";
        mask_block(&mut b);
        assert_eq!(&b, b"******\0\0*");
        mask_block(&mut []);
    }
}
