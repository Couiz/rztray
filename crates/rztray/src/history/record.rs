//! The history file: an 8-byte header, then 12-byte records, appended.
//!
//! ```text
//! header   "RZBH"  version (1)  record size (12)  0  0
//! record   kind (1: a run; 2: a run before which the reading was broken
//!                off, `Run::gap`)
//!          level (0..=100), bit 7 set while charging
//!          start        u32, little-endian: seconds since 1970, UTC
//!          confirmed    u32, little-endian: seconds from start to end
//!          checksum     u16, little-endian: CRC-16/CCITT-FALSE of the
//!                       ten bytes before it
//! ```
//!
//! A run is written when it begins and again, with a longer `confirmed`,
//! when it is confirmed until later: a record that repeats the start and
//! state of the run before it replaces it. Nothing in the file is ever
//! changed in place.
//!
//! Reading takes what it can ([`load`]): a record whose checksum is wrong
//! (a torn write, a damaged sector), whose kind is not known or that
//! would go back in time is skipped, and so is one that begins before
//! [`EARLIEST`]: a checksum of 16 bits passes by chance once in a while.
//! Reading knows no clock: a run is read whenever it says it was, for
//! the clock may be the one that is wrong (the recorder waits before it
//! lets go of a run that ends after its time, `recorder::HOLD`). And a
//! run that was read is never replaced or dropped by a record after it.
//! A known limit follows: bytes in the middle of a damaged file that
//! pass as a run far in the future make every real record after them
//! one that goes back in time, and the file written anew is without
//! them.
//! Records are read where they were written, in slots of twelve
//! bytes after the header, and never looked for anywhere else: bytes
//! that pass as a record are too easily found across two records. So
//! bytes at the end that fill no slot (a record cut short) are skipped,
//! and nothing may be appended after them: the store writes such a file
//! anew first. Whatever was skipped may have been a run after a gap, so
//! the next run read after it follows a gap ([`Run::gap`]): dropping a
//! record never joins what it kept apart.
//! A file with another header is not a history ([`Loaded::foreign`]: a
//! newer rztray's, left alone) or not one any more (damaged: replaced).

use super::Run;

pub const MAGIC: [u8; 4] = *b"RZBH";
pub const VERSION: u8 = 1;
/// The header's size.
pub const HEADER: usize = 8;
/// A record's size.
pub const SIZE: usize = 12;

/// 2024-01-01 UTC: no rztray recorded anything before it.
pub const EARLIEST: i64 = 1_704_067_200;

const KIND_RUN: u8 = 1;
/// A run that does not follow the one before it ([`Run::gap`]).
const KIND_RUN_AFTER_GAP: u8 = 2;
const CHARGING: u8 = 0x80;

pub fn header() -> [u8; HEADER] {
    let mut h = [0; HEADER];
    h[..4].copy_from_slice(&MAGIC);
    h[4] = VERSION;
    h[5] = SIZE as u8;
    h
}

/// CRC-16/CCITT-FALSE: polynomial 0x1021, start 0xFFFF. All zeroes (a
/// file's tail that was allocated and never written) do not pass.
fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xffffu16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                crc << 1 ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// The record of a run; `None` for one whose times the file cannot hold
/// (before 1970 or after 2106) or that is not a run (a level over 100,
/// an end before its start).
pub fn encode(r: &Run) -> Option<[u8; SIZE]> {
    let start = u32::try_from(r.start).ok()?;
    let confirmed = u32::try_from(r.end.checked_sub(r.start)?).ok()?;
    start.checked_add(confirmed)?;
    if r.level > 100 {
        return None;
    }
    let mut out = [0; SIZE];
    out[0] = if r.gap { KIND_RUN_AFTER_GAP } else { KIND_RUN };
    out[1] = r.level | if r.charging { CHARGING } else { 0 };
    out[2..6].copy_from_slice(&start.to_le_bytes());
    out[6..10].copy_from_slice(&confirmed.to_le_bytes());
    let crc = crc16(&out[..10]);
    out[10..].copy_from_slice(&crc.to_le_bytes());
    Some(out)
}

/// The run in a record; `None` for one that is damaged or not a run.
pub fn decode(slot: &[u8]) -> Option<Run> {
    let slot: &[u8; SIZE] = slot.try_into().ok()?;
    if crc16(&slot[..10]) != u16::from_le_bytes([slot[10], slot[11]]) {
        return None;
    }
    let gap = match slot[0] {
        KIND_RUN => false,
        KIND_RUN_AFTER_GAP => true,
        _ => return None,
    };
    let level = slot[1] & !CHARGING;
    let start = u32::from_le_bytes([slot[2], slot[3], slot[4], slot[5]]);
    let confirmed = u32::from_le_bytes([slot[6], slot[7], slot[8], slot[9]]);
    let end = start.checked_add(confirmed)?;
    (level <= 100).then_some(Run {
        start: i64::from(start),
        end: i64::from(end),
        level,
        charging: slot[1] & CHARGING != 0,
        gap,
    })
}

/// A history file as read.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// Sorted, never overlapping.
    pub runs: Vec<Run>,
    /// The records the file holds, good or not.
    pub records: usize,
    /// Something was skipped: the file is worth writing anew.
    pub damaged: bool,
    /// Another version's file: not read, and not to be written.
    pub foreign: bool,
}

/// Adds a record's run to a history being read: it replaces the last run
/// when it repeats its start and state (confirmed until later), follows
/// it when it begins at or after its end, and is refused (false)
/// otherwise. `broken` says that something was dropped since the last
/// run that was added: the next run added then follows a gap, whatever
/// its record says, for what was dropped may have been the run after
/// one. It stays set through records that only confirm the last run.
fn apply(runs: &mut Vec<Run>, mut r: Run, broken: &mut bool) -> bool {
    let first = runs.is_empty();
    match runs.last_mut() {
        Some(last) if same(last, &r) => {
            last.end = last.end.max(r.end);
            true
        }
        Some(last) if r.start < last.end => false,
        _ => {
            // A first run follows nothing, as in the recorder.
            r.gap |= *broken && !first;
            *broken = false;
            runs.push(r);
            true
        }
    }
}

/// Whether two records are of one run: the same start and state.
fn same(a: &Run, b: &Run) -> bool {
    a.start == b.start && a.level == b.level && a.charging == b.charging
}

/// Reads a history file's bytes. Never fails: see the module.
pub fn load(bytes: &[u8]) -> Loaded {
    let mut out = Loaded::default();
    if bytes.is_empty() {
        return out;
    }
    if bytes.len() < HEADER || bytes[..4] != MAGIC {
        out.damaged = true;
        return out;
    }
    if bytes[4] != VERSION || usize::from(bytes[5]) != SIZE {
        out.foreign = true;
        return out;
    }
    let body = &bytes[HEADER..];
    out.records = body.len() / SIZE;
    let mut broken = false;
    let (slots, rest) = body.as_chunks::<SIZE>();
    // A record cut short at the end.
    out.damaged = !rest.is_empty();
    for slot in slots {
        let kept = decode(slot)
            .filter(|r| r.start >= EARLIEST)
            .is_some_and(|r| apply(&mut out.runs, r, &mut broken));
        if !kept {
            broken = true;
            out.damaged = true;
        }
    }
    out
}

/// A whole file holding `runs`; those the file cannot hold are left out.
pub fn image(runs: &[Run]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + runs.len() * SIZE);
    out.extend_from_slice(&header());
    for r in runs {
        if let Some(rec) = encode(r) {
            out.extend_from_slice(&rec);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::recorder::tests::{gapped, run};
    use super::*;

    const T: i64 = 1_800_000_000;

    fn sample_runs() -> Vec<Run> {
        vec![
            run(T, T + 600, 57, false),
            run(T + 660, T + 660, 57, true),
            gapped(T + 720, T + 4000, 58, true),
            run(T + 90_000, T + 90_060, 100, false),
        ]
    }

    #[test]
    fn a_run_after_a_broken_off_reading_reads_back_as_one() {
        let close = [
            run(T, T + 60, 57, false),
            gapped(T + 180, T + 240, 57, false),
        ];
        let l = load(&image(&close));
        assert_eq!(l.runs, close);
        assert!(!l.runs[0].joins(&l.runs[1]));
        // Confirmed until later: still after a gap.
        let mut file = image(&close);
        file.extend(encode(&gapped(T + 180, T + 3600, 57, false)).unwrap());
        assert_eq!(load(&file).runs[1], gapped(T + 180, T + 3600, 57, false));
        // A kind this version does not know is skipped.
        let mut other = encode(&run(T, T + 60, 57, false)).unwrap();
        other[0] = 3;
        let crc = crc16(&other[..10]);
        other[10..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(decode(&other), None);
    }

    #[test]
    fn a_history_reads_back_as_written() {
        let runs = sample_runs();
        let file = image(&runs);
        assert_eq!(file.len(), HEADER + 4 * SIZE);
        assert_eq!(&file[..6], b"RZBH\x01\x0c");
        let l = load(&file);
        assert_eq!(l.runs, runs);
        assert_eq!((l.records, l.damaged, l.foreign), (4, false, false));
        assert_eq!(load(&[]), Loaded::default());
        assert_eq!(load(&header()), Loaded::default());
    }

    #[test]
    fn the_checksum_is_the_ccitt_one() {
        assert_eq!(crc16(b"123456789"), 0x29b1);
        assert_ne!(crc16(&[0; 10]), 0);
        assert_eq!(decode(&[0; SIZE]), None);
        assert_eq!(decode(&[0xff; SIZE]), None);
    }

    #[test]
    fn a_run_written_again_is_confirmed_until_later() {
        let mut file = image(&[run(T, T + 60, 57, false)]);
        file.extend(encode(&run(T, T + 3600, 57, false)).unwrap());
        file.extend(encode(&run(T, T + 7200, 57, false)).unwrap());
        file.extend(encode(&run(T + 7260, T + 7320, 56, false)).unwrap());
        // An older copy after a newer one takes nothing back.
        file.extend(encode(&run(T + 7260, T + 7260, 56, false)).unwrap());
        let l = load(&file);
        assert_eq!(
            l.runs,
            [
                run(T, T + 7200, 57, false),
                run(T + 7260, T + 7320, 56, false)
            ]
        );
        assert_eq!((l.records, l.damaged), (5, false));
        // The same second, another state: two runs.
        let mut file = image(&[run(T, T, 57, false)]);
        file.extend(encode(&run(T, T + 60, 57, true)).unwrap());
        assert_eq!(load(&file).runs.len(), 2);
    }

    #[test]
    fn a_torn_tail_is_skipped() {
        let runs = sample_runs();
        let file = image(&runs);
        for cut in 1..SIZE {
            let l = load(&file[..file.len() - cut]);
            assert_eq!(l.runs, runs[..3], "{cut} bytes short");
            assert!(l.damaged && !l.foreign);
        }
        // Space allocated and never written.
        let mut padded = file.clone();
        padded.extend_from_slice(&[0; 4096]);
        let l = load(&padded);
        assert_eq!(l.runs, runs);
        assert!(l.damaged);
    }

    #[test]
    fn a_damaged_record_is_skipped_and_the_rest_read() {
        let runs = sample_runs();
        let clean = image(&runs);
        // Every single flipped bit of the second record is noticed.
        for byte in 0..SIZE {
            for bit in 0..8 {
                let mut file = clean.clone();
                file[HEADER + SIZE + byte] ^= 1 << bit;
                let l = load(&file);
                assert!(l.damaged, "byte {byte} bit {bit}");
                assert_eq!(l.runs, [runs[0], runs[2], runs[3]], "byte {byte} bit {bit}");
            }
        }
        // Garbage of any length is never fatal.
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for len in 0..200 {
            let junk: Vec<u8> = (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    (seed >> 56) as u8
                })
                .collect();
            let l = load(&junk);
            assert!(l.runs.is_empty());
            let mut after = clean.clone();
            after.extend_from_slice(&junk);
            assert_eq!(load(&after).runs, runs, "{len} bytes of junk after");
        }
    }

    #[test]
    fn records_that_go_back_in_time_are_refused() {
        let mut file = image(&[run(T, T + 600, 57, false)]);
        // Checksums right, times wrong: overlapping, then before.
        file.extend(encode(&run(T + 300, T + 900, 56, false)).unwrap());
        file.extend(encode(&run(T - 900, T - 300, 80, false)).unwrap());
        file.extend(encode(&run(T + 600, T + 700, 56, false)).unwrap());
        let l = load(&file);
        assert_eq!(
            l.runs,
            [
                run(T, T + 600, 57, false),
                gapped(T + 600, T + 700, 56, false)
            ]
        );
        assert!(l.damaged);
        for w in l.runs.windows(2) {
            assert!(w[0].end <= w[1].start);
        }
    }

    #[test]
    fn a_dropped_record_never_joins_the_runs_around_it() {
        // 57 % until T + 60, a read that failed, 57 % from T + 120 after
        // a gap, and on from T + 240.
        let a = run(T, T + 60, 57, false);
        let b = gapped(T + 120, T + 180, 57, false);
        let c = run(T + 240, T + 300, 57, false);
        let clean = image(&[a, b, c]);
        assert_eq!(load(&clean).runs, [a, b, c]);
        let after_gap = [a, gapped(T + 240, T + 300, 57, false)];
        let check = |file: &[u8], what: &str| {
            let l = load(file);
            assert_eq!(l.runs, after_gap, "{what}");
            assert!(l.damaged, "{what}");
            assert!(!l.runs[0].joins(&l.runs[1]), "{what}");
            // Written anew, the gap is in the file.
            let again = load(&image(&l.runs));
            assert_eq!(again.runs, after_gap, "{what}");
            assert!(!again.damaged, "{what}");
        };
        // The record of the run after the gap is damaged.
        let mut file = clean.clone();
        file[HEADER + SIZE + 7] ^= 0x04;
        check(&file, "a wrong checksum");
        // It is of a kind this version does not know.
        let mut file = clean.clone();
        file[HEADER + SIZE] = 3;
        let crc = crc16(&file[HEADER + SIZE..HEADER + SIZE + 10]);
        file[HEADER + 2 * SIZE - 2..HEADER + 2 * SIZE].copy_from_slice(&crc.to_le_bytes());
        check(&file, "an unknown kind");
        // A record that goes back in time is dropped in its place.
        let mut file = image(&[a]);
        file.extend(encode(&run(T - 900, T - 300, 80, false)).unwrap());
        file.extend(encode(&c).unwrap());
        check(&file, "out of order");
        // The gap waits through records that only confirm the run
        // before, and marks one run only.
        let mut file = image(&[a]);
        file.extend_from_slice(&[0xff; SIZE]);
        file.extend(encode(&a).unwrap());
        file.extend(encode(&c).unwrap());
        file.extend(encode(&run(T + 360, T + 420, 56, false)).unwrap());
        let l = load(&file);
        assert_eq!(l.runs[..2], after_gap);
        assert_eq!(l.runs[2], run(T + 360, T + 420, 56, false));
        // Nothing before the first run: it follows nothing.
        let mut file = header().to_vec();
        file.extend_from_slice(&[0xff; SIZE]);
        file.extend(encode(&a).unwrap());
        assert_eq!(load(&file).runs, [a]);
    }

    #[test]
    fn records_are_read_in_their_slots_only() {
        // A record cut short and records after it (the store never
        // appends to such a file: it writes it anew first): what follows
        // is not looked for byte by byte, and nothing made up is read.
        let runs = sample_runs();
        for cut in 1..SIZE {
            let mut file = image(&runs[..1]);
            file.extend_from_slice(&encode(&runs[1]).unwrap()[..cut]);
            for r in &runs[2..] {
                file.extend(encode(r).unwrap());
            }
            let l = load(&file);
            assert_eq!(l.runs, runs[..1], "{cut} bytes");
            assert!(l.damaged);
        }
    }

    /// A review's bytes: a byte of garbage, two bytes of a record cut
    /// short and a whole record. The twelve bytes from the second on
    /// pass the checksum as 26 % from 2030 on.
    const OVERLAP: [u8; 15] = [
        0xff, 0x01, 0x1a, 0x01, 0x37, 0x79, 0x71, 0x54, 0x65, 0x3c, 0x00, 0x00, 0x00, 0xb5, 0x31,
    ];

    #[test]
    fn a_record_found_across_two_others_is_not_read() {
        let made_up = run(1_903_769_345, 1_907_727_445, 26, false);
        assert_eq!(decode(&OVERLAP[1..13]), Some(made_up));
        let real = decode(&OVERLAP[3..]).unwrap();
        assert_eq!((real.level, real.start), (55, 1_700_032_889));
        let before = run(EARLIEST + 600, EARLIEST + 1200, 57, false);
        let mut file = image(&[before]);
        file.extend_from_slice(&OVERLAP);
        let l = load(&file);
        assert_eq!(l.runs, [before]);
        assert!(l.damaged);
        // In a slot of its own it is read: nothing here tells it from a
        // run recorded while the clock was ahead. The recorder lets go
        // of it after its hour.
        let mut file = image(&[before]);
        file.extend_from_slice(&OVERLAP[1..]);
        let l = load(&file);
        assert_eq!(l.runs, [before, made_up]);
        assert!(l.damaged);
    }

    #[test]
    fn records_with_times_that_cannot_be_right_are_refused() {
        let ok = run(T, T + 60, 57, false);
        // Not before 2024; the run after it is the first, which follows
        // nothing.
        let first = run(EARLIEST, EARLIEST + 60, 57, false);
        let old = run(EARLIEST - 1, EARLIEST + 60, 57, false);
        assert_eq!(load(&image(&[first])).runs, [first]);
        let l = load(&image(&[old, ok]));
        assert_eq!(l.runs, [ok]);
        assert!(l.damaged);
        // No time is too late for a record: no clock is asked.
        let far = run(2_208_988_800, i64::from(u32::MAX), 57, false);
        let l = load(&image(&[ok, far]));
        assert_eq!(l.runs, [ok, far]);
        assert!(!l.damaged);
    }

    #[test]
    fn a_run_read_is_never_replaced_by_a_record_after_it() {
        // A review's file: a run, one two days later, and the first
        // written once more after it.
        let a = run(T, T + 60, 80, false);
        let b = run(T + 172_800, T + 172_860, 70, false);
        let mut file = image(&[a, b]);
        file.extend(encode(&a).unwrap());
        let l = load(&file);
        assert_eq!(l.runs, [a, b]);
        assert!(l.damaged);
        // Written anew, both are in the file.
        let again = load(&image(&l.runs));
        assert_eq!(again.runs, [a, b]);
        assert!(!again.damaged);
        // A record that overlaps a run and ends earlier takes nothing
        // from it either.
        let long = run(T + 120, T + 172_800, 79, false);
        let mut file = image(&[a, long]);
        file.extend(encode(&run(T + 600, T + 900, 26, false)).unwrap());
        let l = load(&file);
        assert_eq!(l.runs, [a, long]);
        assert!(l.damaged);
        // The known limit: bytes that pass as a run until 2040, in a
        // slot between real records. The records after them go back in
        // time and are refused, and a file written anew is without them.
        let c = run(T + 240, T + 300, 55, false);
        let far = 2_208_988_800;
        for made_up in [run(far, far + 600, 26, false), run(T + 100, far, 26, false)] {
            let l = load(&image(&[a, made_up, c]));
            assert_eq!(l.runs, [a, made_up], "{made_up:?}");
            assert!(l.damaged);
        }
    }

    #[test]
    fn other_files_are_told_apart() {
        // A later version's file is left alone.
        let mut newer = image(&sample_runs());
        newer[4] = 2;
        let l = load(&newer);
        assert!(l.foreign && l.runs.is_empty());
        let mut wider = image(&sample_runs());
        wider[5] = 16;
        assert!(load(&wider).foreign);
        // Not a history at all: to be replaced.
        for junk in [&b"RZB"[..], b"hello, world", b"\0\0\0\0\0\0\0\0\0\0"] {
            let l = load(junk);
            assert!(l.damaged && !l.foreign && l.runs.is_empty());
        }
    }

    #[test]
    fn what_the_file_cannot_hold_is_not_written() {
        assert!(encode(&run(-1, 10, 50, false)).is_none());
        assert!(encode(&run(10, 5, 50, false)).is_none());
        assert!(encode(&run(10, 20, 101, false)).is_none());
        assert!(encode(&run(u32::MAX as i64, u32::MAX as i64 + 1, 50, false)).is_none());
        assert!(encode(&run(0, u32::MAX as i64, 100, true)).is_some());
        assert_eq!(image(&[run(-5, 5, 50, false)]), header());
    }
}
