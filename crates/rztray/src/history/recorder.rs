//! From battery reads to runs: one unit's history in memory.
//!
//! - A read that agrees with the last run, at most [`GAP`] after it,
//!   extends the run: the level is confirmed until then. The allowance
//!   is for timer ticks that came late, with nothing read in between.
//! - A read that failed, and anything else that breaks the reading off
//!   (the system sleeping, rztray closing, the device's links changing),
//!   ends the run at the last read that got through
//!   ([`Recorder::interrupt`]): the same level read again later is a new
//!   run after a gap ([`Run::gap`]), never one unchanged level.
//! - A new level counts once two reads in a row agree on it (a dongle
//!   may report one level too low or too high for a moment); the new run
//!   starts at the first of the two. Another charging state counts at
//!   once.
//! - After a gap nothing is extended: the next run starts with the first
//!   two reads that agree, and the distance between the runs is the gap.
//! - A clock that reads earlier than the history's end went backwards (or
//!   was ahead before). Nothing is recorded while it does ([`HOLD`]): a
//!   clock that is wrong for a moment (a dead clock battery until the
//!   time is synchronised, another system's time zone) costs no history.
//!   A clock that stays behind for an hour of reads is taken as right,
//!   and what the history holds after it is cut off ([`Effect::Cut`]):
//!   runs never overlap and never go back in time. Only what lies after
//!   the clock's time goes: runs that began at or after it, and the part
//!   after it of a run across it.
//! - Old runs are thinned ([`thin`]) so that a history stays small.

use super::{Run, DAY, GAP};

/// How long the clock may read earlier than the history's end before
/// the history gives way, in seconds.
pub const HOLD: i64 = 3600;

/// Runs that ended this long ago keep one point an hour, in seconds.
pub const FULL: i64 = 30 * DAY;

/// Runs that ended this long ago are dropped.
pub const KEEP: i64 = 365 * DAY;

/// One battery read that got through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub at: i64,
    pub level: u8,
    pub charging: bool,
}

impl Sample {
    fn agrees(&self, other: &Sample) -> bool {
        self.level == other.level && self.charging == other.charging
    }
}

/// What a read did to the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing to store: a first sighting, a read while the clock is
    /// behind, or one in the same second as the last.
    Nothing,
    /// The last run is confirmed until later.
    Confirmed,
    /// A run began.
    Changed,
    /// The end of the history was cut off: its file is written anew.
    Cut,
}

/// One unit's history, and what of its last reads is not a run yet.
#[derive(Debug, Default)]
pub struct Recorder {
    runs: Vec<Run>,
    /// A state seen by one read, waiting for the next to agree.
    pending: Option<Sample>,
    /// Since when the clock reads earlier than the history's end.
    hold_since: Option<i64>,
    /// The reading was broken off since the last run's last read: that
    /// run is not extended, and the next one begins after a gap.
    cut: bool,
}

impl Recorder {
    /// A history loaded from its file: sorted, runs not overlapping.
    /// Whoever wrote it stopped reading since: its last run is over.
    pub fn new(runs: Vec<Run>) -> Recorder {
        Recorder {
            runs,
            cut: true,
            ..Recorder::default()
        }
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// Thins the old runs at `now` ([`thin`]); true when that changed
    /// them.
    pub fn thin(&mut self, now: i64) -> bool {
        thin(&mut self.runs, now)
    }

    /// Drops the oldest runs once there are more than `most`, down to
    /// three quarters of it (so that it does not happen with every run);
    /// true when it did.
    pub fn limit(&mut self, most: usize) -> bool {
        if self.runs.len() <= most {
            return false;
        }
        let keep = most - most / 4;
        self.runs.drain(..self.runs.len() - keep);
        true
    }

    /// The reading was broken off: a read failed, the system is about to
    /// sleep or back from it, or the reads come from other links now.
    /// The last run stays confirmed until its last read and no further,
    /// a level seen once is forgotten, and the next run needs its two
    /// reads and begins after a gap.
    pub fn interrupt(&mut self) {
        self.pending = None;
        self.cut = true;
    }

    /// Takes a read.
    pub fn sample(&mut self, s: Sample) -> Effect {
        // Not a level: as good as a read that failed.
        if s.level > 100 {
            self.interrupt();
            return Effect::Nothing;
        }
        let end = self.runs.last().map(|r| r.end);
        if end.is_some_and(|end| s.at < end) {
            return self.behind(s);
        }
        self.hold_since = None;
        // A sighting from before a clock change, or too old to count.
        let pending = self
            .pending
            .take()
            .filter(|p| p.at <= s.at && s.at - p.at <= GAP);
        let live = self
            .runs
            .last()
            .copied()
            .filter(|r| !self.cut && s.at - r.end <= GAP);
        match live {
            Some(r) if r.level == s.level && r.charging == s.charging => {
                if let Some(last) = self.runs.last_mut() {
                    last.end = s.at;
                }
                if s.at > r.end {
                    Effect::Confirmed
                } else {
                    Effect::Nothing
                }
            }
            // Plugged in or unplugged: at once.
            Some(r) if r.charging != s.charging => {
                self.start(s.at, s);
                Effect::Changed
            }
            _ => match pending {
                Some(p) if p.agrees(&s) => {
                    self.start(p.at, s);
                    Effect::Changed
                }
                _ => {
                    self.pending = Some(s);
                    Effect::Nothing
                }
            },
        }
    }

    /// A run of `s`'s state from `start` (never before the last run's
    /// end) until `s`; after a gap when the reading was broken off since
    /// the run before it.
    fn start(&mut self, start: i64, s: Sample) {
        let floor = self.runs.last().map_or(i64::MIN, |r| r.end);
        self.runs.push(Run {
            start: start.max(floor),
            end: s.at,
            level: s.level,
            charging: s.charging,
            gap: self.cut && !self.runs.is_empty(),
        });
        self.cut = false;
    }

    /// A read while the clock is behind the history's end.
    fn behind(&mut self, s: Sample) -> Effect {
        self.pending = None;
        match self.hold_since {
            Some(since) if s.at >= since && s.at - since >= HOLD => {
                self.hold_since = None;
                self.runs.retain(|r| r.start < s.at);
                if let Some(r) = self.runs.last_mut() {
                    r.end = r.end.min(s.at);
                }
                self.pending = Some(s);
                Effect::Cut
            }
            Some(since) if s.at >= since => Effect::Nothing,
            // The hold begins, or the clock went back once more.
            _ => {
                self.hold_since = Some(s.at);
                Effect::Nothing
            }
        }
    }
}

/// Keeps a history small: runs that ended more than [`KEEP`] before
/// `now` are dropped, and of those that ended more than [`FULL`] before
/// it, runs that follow each other without a gap, in the same charging
/// state and begun in the same hour become one, with the level of the
/// first: a point an hour. Gaps and the ends of charges stay where they
/// are. Ages count from `now`, never from a run: a run that lies after
/// the present (a record that is wrong, or a clock that is behind) makes
/// nothing old, and while the newest run ends after `now` nothing is
/// done at all: which of the two is wrong shows later. Does nothing the
/// second time. True when it changed the runs.
pub fn thin(runs: &mut Vec<Run>, now: i64) -> bool {
    if runs.last().is_none_or(|r| now < r.end) {
        return false;
    }
    let before = runs.len();
    runs.retain(|r| now.saturating_sub(r.end) <= KEEP);
    let mut out: Vec<Run> = Vec::with_capacity(runs.len());
    for r in runs.iter() {
        let old = now.saturating_sub(r.end) > FULL;
        match out.last_mut() {
            Some(last)
                if old
                    && last.charging == r.charging
                    && last.joins(r)
                    && last.start.div_euclid(3600) == r.start.div_euclid(3600) =>
            {
                last.end = r.end;
            }
            _ => out.push(*r),
        }
    }
    let changed = out.len() != before;
    *runs = out;
    changed
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn run(start: i64, end: i64, level: u8, charging: bool) -> Run {
        Run {
            start,
            end,
            level,
            charging,
            gap: false,
        }
    }

    /// A run before which the reading was broken off.
    pub fn gapped(start: i64, end: i64, level: u8, charging: bool) -> Run {
        Run {
            gap: true,
            ..run(start, end, level, charging)
        }
    }

    fn at(at: i64, level: u8) -> Sample {
        Sample {
            at,
            level,
            charging: false,
        }
    }

    fn plugged(at: i64, level: u8) -> Sample {
        Sample {
            at,
            level,
            charging: true,
        }
    }

    /// Feeds reads; the effects.
    fn feed(r: &mut Recorder, samples: &[Sample]) -> Vec<Effect> {
        samples.iter().map(|s| r.sample(*s)).collect()
    }

    const T: i64 = 1_800_000_000;

    #[test]
    fn two_reads_that_agree_start_a_run_at_the_first() {
        let mut r = Recorder::default();
        use Effect::*;
        assert_eq!(
            feed(&mut r, &[at(T, 57), at(T + 60, 57), at(T + 120, 57)]),
            [Nothing, Changed, Confirmed]
        );
        assert_eq!(r.runs(), [run(T, T + 120, 57, false)]);
        // The same second again: nothing to store.
        assert_eq!(r.sample(at(T + 120, 57)), Nothing);
    }

    #[test]
    fn one_odd_read_is_not_a_level() {
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57), at(T + 60, 57)]);
        // The dongle says 56 once, then 57 again.
        use Effect::*;
        assert_eq!(
            feed(&mut r, &[at(T + 120, 56), at(T + 180, 57)]),
            [Nothing, Confirmed]
        );
        assert_eq!(r.runs(), [run(T, T + 180, 57, false)]);
        // Twice: the level changed, when it was first seen.
        assert_eq!(
            feed(&mut r, &[at(T + 240, 56), at(T + 300, 56)]),
            [Nothing, Changed]
        );
        assert_eq!(
            r.runs(),
            [run(T, T + 180, 57, false), run(T + 240, T + 300, 56, false)]
        );
        // Three levels in a row agree on nothing.
        assert_eq!(
            feed(&mut r, &[at(T + 360, 55), at(T + 420, 54), at(T + 480, 53)]),
            [Nothing, Nothing, Nothing]
        );
        assert_eq!(r.runs().len(), 2);
    }

    #[test]
    fn charging_counts_at_once() {
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 40), at(T + 60, 40)]);
        assert_eq!(r.sample(plugged(T + 120, 40)), Effect::Changed);
        assert_eq!(r.sample(plugged(T + 180, 41)), Effect::Nothing);
        assert_eq!(r.sample(plugged(T + 240, 41)), Effect::Changed);
        assert_eq!(r.sample(at(T + 300, 41)), Effect::Changed);
        assert_eq!(
            r.runs(),
            [
                run(T, T + 60, 40, false),
                run(T + 120, T + 120, 40, true),
                run(T + 180, T + 240, 41, true),
                run(T + 300, T + 300, 41, false),
            ]
        );
    }

    #[test]
    fn a_long_silence_is_a_gap_not_an_unchanged_level() {
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57), at(T + 60, 57)]);
        // Two timer ticks that never came, no read that failed: one run.
        assert_eq!(r.sample(at(T + 60 + GAP, 57)), Effect::Confirmed);
        let end = T + 60 + GAP;
        // Five hours without a read: the same level is a new run.
        let later = end + 5 * 3600;
        assert_eq!(
            feed(&mut r, &[at(later, 57), at(later + 60, 57)]),
            [Effect::Nothing, Effect::Changed]
        );
        assert_eq!(
            r.runs(),
            [run(T, end, 57, false), run(later, later + 60, 57, false)]
        );
        assert!(!r.runs()[0].joins(&r.runs()[1]));
        // A sighting does not wait across a gap for its second read.
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57), at(T + GAP + 1, 57)]);
        assert!(r.runs().is_empty());
        assert_eq!(r.sample(at(T + GAP + 61, 57)), Effect::Changed);
        assert_eq!(r.runs(), [run(T + GAP + 1, T + GAP + 61, 57, false)]);
        // Charging after a gap needs its two reads like anything else.
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57), at(T + 60, 57)]);
        let later = T + 7200;
        assert_eq!(r.sample(plugged(later, 80)), Effect::Nothing);
        assert_eq!(r.sample(plugged(later + 60, 80)), Effect::Changed);
    }

    #[test]
    fn a_failed_read_ends_the_run_at_the_last_read_that_got_through() {
        // 57 % at T and T + 60, two reads that fail, 57 % again.
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57), at(T + 60, 57)]);
        r.interrupt();
        r.interrupt();
        // Not confirmed across them: the level is seen anew, and counts
        // with its second read.
        assert_eq!(
            feed(&mut r, &[at(T + 240, 57), at(T + 300, 57), at(T + 360, 57)]),
            [Effect::Nothing, Effect::Changed, Effect::Confirmed]
        );
        assert_eq!(
            r.runs(),
            [
                run(T, T + 60, 57, false),
                gapped(T + 240, T + 360, 57, false)
            ]
        );
        // A gap, although the runs are no further apart than late ticks
        // may be.
        assert!(r.runs()[1].start - r.runs()[0].end <= GAP);
        assert!(!r.runs()[0].joins(&r.runs()[1]));

        // One failed read between two levels, too.
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57), at(T + 60, 57)]);
        r.interrupt();
        feed(&mut r, &[at(T + 180, 56), at(T + 240, 56)]);
        assert_eq!(
            r.runs(),
            [
                run(T, T + 60, 57, false),
                gapped(T + 180, T + 240, 56, false)
            ]
        );
        // A level seen once before the failed read does not count with
        // one seen after it.
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57)]);
        r.interrupt();
        assert_eq!(r.sample(at(T + 120, 57)), Effect::Nothing);
        assert!(r.runs().is_empty());
        assert_eq!(r.sample(at(T + 180, 57)), Effect::Changed);
        // The first run of a history follows nothing: no gap to mark.
        assert_eq!(r.runs(), [run(T + 120, T + 180, 57, false)]);
        // Plugged in right after a failed read: two reads, like any level
        // after a gap.
        r.interrupt();
        assert_eq!(r.sample(plugged(T + 300, 57)), Effect::Nothing);
        assert_eq!(r.sample(plugged(T + 360, 57)), Effect::Changed);
        assert_eq!(r.runs()[1], gapped(T + 300, T + 360, 57, true));
        // Once it reads again, runs follow each other as before.
        feed(&mut r, &[plugged(T + 420, 58), plugged(T + 480, 58)]);
        assert_eq!(r.runs()[2], run(T + 420, T + 480, 58, true));
        assert!(r.runs()[1].joins(&r.runs()[2]));
    }

    #[test]
    fn a_loaded_history_goes_on_after_a_gap() {
        // rztray closed and started again within a minute: nobody read in
        // between, whatever the clock says.
        let mut r = Recorder::new(vec![run(T, T + 600, 57, false)]);
        assert_eq!(
            feed(&mut r, &[at(T + 630, 57), at(T + 690, 57)]),
            [Effect::Nothing, Effect::Changed]
        );
        assert_eq!(
            r.runs(),
            [
                run(T, T + 600, 57, false),
                gapped(T + 630, T + 690, 57, false)
            ]
        );
        // A history with nothing in it has nothing to go on from.
        let mut r = Recorder::new(Vec::new());
        feed(&mut r, &[at(T, 57), at(T + 60, 57)]);
        assert_eq!(r.runs(), [run(T, T + 60, 57, false)]);
    }

    #[test]
    fn more_runs_than_the_limit_lose_the_oldest() {
        let runs: Vec<Run> = (0..100)
            .map(|i| run(T + i * 60, T + i * 60, 50, i % 2 == 0))
            .collect();
        let mut r = Recorder::new(runs.clone());
        assert!(!r.limit(100));
        assert_eq!(r.runs().len(), 100);
        assert!(r.limit(40));
        // Down to three quarters, the newest kept.
        assert_eq!(r.runs(), &runs[70..]);
        assert!(!r.limit(40));
    }

    #[test]
    fn a_clock_that_goes_back_for_a_moment_costs_nothing() {
        let mut r = Recorder::default();
        feed(&mut r, &[at(T, 57), at(T + 60, 57)]);
        let before = r.runs().to_vec();
        // Years back (a dead clock battery), then right again.
        use Effect::*;
        assert_eq!(
            feed(&mut r, &[at(1_000, 57), at(1_060, 57), at(1_120, 56)]),
            [Nothing, Nothing, Nothing]
        );
        assert_eq!(r.runs(), before);
        assert_eq!(r.sample(at(T + 120, 57)), Confirmed);
        assert_eq!(r.runs(), [run(T, T + 120, 57, false)]);
        // A second back (a time correction): the next read goes on.
        assert_eq!(r.sample(at(T + 119, 57)), Nothing);
        assert_eq!(r.sample(at(T + 180, 57)), Confirmed);
    }

    #[test]
    fn a_clock_that_stays_back_cuts_the_history_after_an_hour() {
        let mut r = Recorder::default();
        feed(
            &mut r,
            &[at(T, 57), at(T + 60, 57), at(T + 120, 56), at(T + 180, 56)],
        );
        // A day ahead for a while: recorded as it came.
        let ahead = T + DAY;
        feed(&mut r, &[at(ahead, 55), at(ahead + 60, 55)]);
        assert_eq!(r.runs().len(), 3);
        // Back to the right time, and it stays there.
        let back = T + 90;
        let mut effects = Vec::new();
        for i in 0..=HOLD / 60 {
            effects.push(r.sample(at(back + i * 60, 55)));
        }
        assert_eq!(effects.pop(), Some(Effect::Cut));
        assert!(effects.iter().all(|e| *e == Effect::Nothing), "{effects:?}");
        // What was after the clock's time is gone, the run across it cut.
        let cut = back + HOLD;
        assert_eq!(
            r.runs(),
            [run(T, T + 60, 57, false), run(T + 120, T + 180, 56, false)]
        );
        assert!(r.runs().iter().all(|x| x.end <= cut));
        // And recording goes on from there.
        assert_eq!(r.sample(at(cut + 60, 55)), Effect::Changed);
        assert_eq!(r.runs().last(), Some(&run(cut, cut + 60, 55, false)));
        // Going back again during the hold starts the hour again.
        let mut r = Recorder::new(vec![run(T, T + 7200, 57, false)]);
        r.sample(at(T + 3000, 57));
        r.sample(at(T + 100, 57));
        assert_eq!(r.sample(at(T + HOLD, 57)), Effect::Nothing);
        assert_eq!(r.sample(at(T + 100 + HOLD, 57)), Effect::Cut);
        assert_eq!(r.runs(), [run(T, T + 100 + HOLD, 57, false)]);
    }

    #[test]
    fn runs_stay_sorted_and_apart_whatever_the_clock_does() {
        // A walk of the clock and the level, by a fixed generator.
        let mut r = Recorder::default();
        let (mut seed, mut now, mut level) = (0x2545_f491_4f6c_dd1du64, T, 80u8);
        for _ in 0..20_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            now += match seed % 200 {
                0 => -(((seed >> 8) % 100_000) as i64),
                1 => ((seed >> 8) % 100_000) as i64,
                2 => -1,
                _ => 60,
            };
            now = now.max(0);
            if seed.is_multiple_of(7) {
                level = (seed >> 16) as u8 % 101;
            }
            r.sample(Sample {
                at: now,
                level,
                charging: seed.is_multiple_of(11),
            });
        }
        let runs = r.runs();
        assert!(runs.len() > 100);
        for w in runs.windows(2) {
            assert!(w[0].start <= w[0].end && w[0].end <= w[1].start, "{w:?}");
        }
    }

    #[test]
    fn a_level_over_100_is_not_a_read() {
        let mut r = Recorder::default();
        assert_eq!(r.sample(at(T, 101)), Effect::Nothing);
        assert_eq!(r.sample(at(T + 60, 101)), Effect::Nothing);
        assert!(r.runs().is_empty());
    }

    #[test]
    fn old_runs_keep_a_point_an_hour() {
        let hour = 3600;
        let newest = T + 400 * DAY;
        let mut runs = Vec::new();
        // Older than a year: gone.
        runs.push(run(T, T + 60, 90, false));
        // Older than 30 days: a run every ten minutes for three hours,
        // then a gap, then a charge within one hour.
        let old = (T + 100 * DAY) / hour * hour;
        for i in 0..18 {
            runs.push(run(old + i * 600, old + i * 600 + 540, 80 - i as u8, false));
        }
        let charge = old + 10 * hour;
        runs.push(run(charge, charge + 600, 60, false));
        runs.push(run(charge + 660, charge + 1200, 61, true));
        runs.push(run(charge + 1260, charge + 1800, 70, true));
        runs.push(run(charge + 1860, charge + 2400, 70, false));
        // The last 30 days: untouched.
        let fresh = newest - DAY;
        for i in 0..6 {
            runs.push(run(
                fresh + i * 600,
                fresh + i * 600 + 540,
                50 - i as u8,
                false,
            ));
        }
        runs.push(run(newest - 60, newest, 44, false));

        // A clock that reads earlier than the newest run's end thins
        // and drops nothing, however far behind.
        for behind in [1, DAY, 100 * DAY, 400 * DAY, newest] {
            let mut waiting = runs.clone();
            assert!(!thin(&mut waiting, newest - behind), "{behind}");
            assert_eq!(waiting, runs, "{behind}");
        }
        let mut thinned = runs.clone();
        assert!(thin(&mut thinned, newest));
        assert_eq!(
            thinned[..3],
            [
                run(old, old + 3540, 80, false),
                run(old + hour, old + 2 * hour - 60, 74, false),
                run(old + 2 * hour, old + 3 * hour - 60, 68, false),
            ]
        );
        // The gap stays, and the charge keeps its beginning and end.
        assert_eq!(
            thinned[3..6],
            [
                run(charge, charge + 600, 60, false),
                run(charge + 660, charge + 1800, 61, true),
                run(charge + 1860, charge + 2400, 70, false),
            ]
        );
        assert_eq!(thinned[6..], runs[runs.len() - 7..]);
        // What is dropped or folded never joins what a gap kept apart:
        // a run after a gap stays one, however close and however old.
        let mut apart = vec![
            run(T, T + 60, 90, false),
            gapped(old, old + 60, 80, false),
            gapped(old + 120, old + 180, 80, false),
            run(old + 240, old + 300, 79, false),
            gapped(old + 360, old + 420, 79, false),
            run(newest - 60, newest, 44, false),
        ];
        assert!(thin(&mut apart, newest));
        assert_eq!(
            apart[..3],
            [
                gapped(old, old + 60, 80, false),
                gapped(old + 120, old + 300, 80, false),
                gapped(old + 360, old + 420, 79, false),
            ]
        );
        assert!(!apart[0].joins(&apart[1]) && !apart[1].joins(&apart[2]));
        // Once more changes nothing.
        let once = thinned.clone();
        assert!(!thin(&mut thinned, newest));
        assert_eq!(thinned, once);
        assert!(!thin(&mut Vec::new(), newest));
        // Ages count from the present, not from the newest run: 40 days
        // on, the last days are old too, and a year on all of it is.
        let mut later = runs.clone();
        assert!(thin(&mut later, newest + 40 * DAY));
        assert_eq!(later[6], run(fresh, fresh + 3540, 50, false));
        assert_eq!(later.len(), 8);
        assert!(thin(&mut later, newest + KEEP + 1));
        assert!(later.is_empty());
    }

    #[test]
    fn a_year_of_heavy_use_stays_small() {
        // Fourteen hours a day, a percent every 50 minutes, a charge at
        // 15 %: more than most mice are used.
        let mut r = Recorder::default();
        let (mut now, mut level, mut charging) = (T, 100u8, false);
        while now < T + 365 * DAY {
            now += 60;
            if now.rem_euclid(DAY) >= 14 * 3600 {
                continue;
            }
            r.sample(Sample {
                at: now,
                level,
                charging,
            });
            if charging {
                if now % 120 == 0 {
                    level += 1;
                }
                charging = level < 100;
            } else {
                if now % 3000 == 0 {
                    level -= 1;
                }
                charging = level <= 15;
            }
        }
        r.thin(now);
        let bytes = r.runs().len() * crate::history::record::SIZE;
        assert!(bytes < 100_000, "{bytes} bytes");
        assert!(r.runs().len() > 3_000);
    }
}
