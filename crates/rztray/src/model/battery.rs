//! What the Battery card shows of a battery history
//! ([`crate::history`]): the chart's lines for a rectangle and a range,
//! its time marks, the last charge, and what was used since. Plain
//! arithmetic over the runs, tested on any host.

use std::borrow::Cow;

use crate::gfx::Rect;
use crate::history::{Run, DAY};

/// How far back the chart looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Range {
    Day,
    #[default]
    Week,
    Month,
}

impl Range {
    /// In the order of `Strings::battery_ranges`.
    pub const ALL: [Range; 3] = [Range::Day, Range::Week, Range::Month];

    pub fn seconds(self) -> i64 {
        match self {
            Range::Day => DAY,
            Range::Week => 7 * DAY,
            Range::Month => 30 * DAY,
        }
    }

    pub fn index(self) -> usize {
        Range::ALL.iter().position(|r| *r == self).unwrap_or(0)
    }
}

/// The history as the card shows it at `now`, and all the card works
/// from (the chart, the last charge, the use since and the time left):
/// the runs that began by `now`, the last of them ending by `now`. What
/// comes after the present is not something that was read: the clock is
/// behind, or the run is wrong, and the history lets go of it after an
/// hour of reads (`history::recorder::HOLD`). Until then nothing is
/// drawn towards it and nothing is counted from it. For showing only:
/// the history itself is not changed, and it is copied only when its
/// last run has to be cut.
pub fn by(runs: &[Run], now: i64) -> Cow<'_, [Run]> {
    let seen = &runs[..runs.partition_point(|r| r.start <= now)];
    // Runs never overlap: only the last can end after `now`.
    match seen.last() {
        Some(last) if last.end > now => {
            let mut cut = seen.to_vec();
            if let Some(last) = cut.last_mut() {
                last.end = now;
            }
            Cow::Owned(cut)
        }
        _ => Cow::Borrowed(seen),
    }
}

// ---- the chart -------------------------------------------------------------

/// One stroke of the chart, in the units of the rectangle it was made
/// for.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub points: Vec<(f32, f32)>,
    /// Read while charging.
    pub charging: bool,
    /// Across a gap: nobody read the battery between its two ends.
    pub dashed: bool,
}

/// A point of the history: a time and a level.
type At = (i64, u8);

/// The lines of the chart of `runs` from `from` to `to` (seconds) in
/// `plot`: time left to right, 0 % at its bottom and 100 % at its top.
///
/// Every run is level from its start to its end: that is what the reads
/// said, for as long as they confirmed it. Only the time between two
/// runs is bridged, from the end of one to the start of the next: solid
/// when the next follows it (the level went from one to the other
/// between two reads), dashed across a gap (the two levels are known,
/// what happened between them is not). Nothing is drawn after the last
/// run: the chart ends where the data does. What falls outside the range
/// is cut at its edges.
pub fn lines(runs: &[Run], from: i64, to: i64, plot: Rect) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    if to <= from || plot.right <= plot.left || plot.bottom <= plot.top {
        return out;
    }
    let span = (to - from) as f32;
    let (w, h) = (
        (plot.right - plot.left) as f32,
        (plot.bottom - plot.top) as f32,
    );
    let place = |t: f32, level: f32| {
        (
            plot.left as f32 + t * w / span,
            plot.bottom as f32 - level * h / 100.0,
        )
    };
    let mut edge = |a: At, b: At, charging: bool, dashed: bool| {
        if b.0 < from || a.0 > to || b.0 < a.0 {
            return;
        }
        // Seconds from `from`; cut at the range's edges.
        let (t0, t1) = ((a.0 - from) as f32, (b.0 - from) as f32);
        let (l0, l1) = (f32::from(a.1), f32::from(b.1));
        // Two runs that touch: straight up or down from one to the other.
        let level_at = |t: f32, touching: f32| {
            if t1 > t0 {
                l0 + (l1 - l0) * (t - t0) / (t1 - t0)
            } else {
                touching
            }
        };
        let (c0, c1) = (t0.max(0.0), t1.min(span));
        let (p0, p1) = (place(c0, level_at(c0, l0)), place(c1, level_at(c1, l1)));
        match out.last_mut() {
            Some(line)
                if !dashed
                    && !line.dashed
                    && line.charging == charging
                    && line.points.last().is_some_and(|p| near(*p, p0, 0.01)) =>
            {
                // A run one read long, or two runs that touch: no step.
                if !near(p0, p1, 0.01) {
                    line.points.push(p1);
                }
            }
            _ => out.push(Line {
                points: vec![p0, p1],
                charging,
                dashed,
            }),
        }
    };
    // From the run before the first that reaches into the range: the
    // line may come in across the left edge.
    let first = runs.partition_point(|r| r.end < from).saturating_sub(1);
    for (i, r) in runs.iter().enumerate().skip(first) {
        if r.start > to {
            break;
        }
        edge((r.start, r.level), (r.end, r.level), r.charging, false);
        if let Some(next) = runs.get(i + 1) {
            let (charging, dashed) = if r.joins(next) {
                (r.charging, false)
            } else {
                (r.charging && next.charging, true)
            };
            edge((r.end, r.level), (next.start, next.level), charging, dashed);
        }
    }
    out.retain(|l| l.points.windows(2).any(|p| !near(p[0], p[1], 0.01)));
    for l in &mut out {
        thin_points(&mut l.points);
    }
    out
}

/// Keeps of the points that share half a unit of width the first, the
/// lowest, the highest and the last, in their order: a month of reads
/// draws the same with a few points a pixel as with all of them.
fn thin_points(points: &mut Vec<(f32, f32)>) {
    if points.len() <= 8 {
        return;
    }
    let column = |p: &(f32, f32)| (p.0 * 2.0).floor() as i64;
    let mut out = Vec::with_capacity(points.len().min(4096));
    let mut i = 0;
    while i < points.len() {
        let col = column(&points[i]);
        let mut end = i;
        let (mut low, mut high) = (i, i);
        while end < points.len() && column(&points[end]) == col {
            if points[end].1 < points[low].1 {
                low = end;
            }
            if points[end].1 > points[high].1 {
                high = end;
            }
            end += 1;
        }
        let mut keep = [i, low, high, end - 1];
        keep.sort_unstable();
        for (n, k) in keep.iter().enumerate() {
            if n == 0 || keep[n - 1] != *k {
                out.push(points[*k]);
            }
        }
        i = end;
    }
    *points = out;
}

fn near(a: (f32, f32), b: (f32, f32), by: f32) -> bool {
    (a.0 - b.0).abs() <= by && (a.1 - b.1).abs() <= by
}

/// What `runs` say of the moment `at`: the level then and whether it
/// charged, inside a run or between two that follow one another (the
/// earlier one's, until the read that showed the next). `None` where
/// nobody read the battery: in a gap, before the first run and after
/// the last.
pub fn at(runs: &[Run], at: i64) -> Option<(u8, bool)> {
    let after = runs.partition_point(|r| r.start <= at);
    let run = runs.get(after.checked_sub(1)?)?;
    let known = at <= run.end || runs.get(after).is_some_and(|next| run.joins(next));
    known.then_some((run.level, run.charging))
}

/// The runs of `runs` a chart from `from` on shows or draws a line
/// from: those that end in it, and the one before them.
pub fn from(runs: &[Run], from: i64) -> &[Run] {
    &runs[runs.partition_point(|r| r.end < from).saturating_sub(1)..]
}

/// Whether a read of `runs` falls between `from` and `to`.
pub fn any_in(runs: &[Run], from: i64, to: i64) -> bool {
    runs.iter().any(|r| r.end >= from && r.start <= to)
}

/// A mark on the chart's time axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub x: f32,
    /// Its time, in seconds since the epoch, UTC.
    pub at: i64,
}

/// The time marks of a chart from `from` to `to` in `plot`, at least
/// `apart` units from each other: at whole hours for a day (every hour,
/// or every 2, 3, 4, 6 or 12), at midnights otherwise (every day, or
/// every 2, 5, 7, 10 or 15), counted in local time (`offset` seconds
/// east of UTC, now).
pub fn ticks(range: Range, from: i64, to: i64, plot: Rect, apart: i32, offset: i32) -> Vec<Tick> {
    let steps: &[i64] = match range {
        Range::Day => &[3600, 2 * 3600, 3 * 3600, 4 * 3600, 6 * 3600, 12 * 3600],
        Range::Week | Range::Month => &[DAY, 2 * DAY, 5 * DAY, 7 * DAY, 10 * DAY, 15 * DAY],
    };
    let width = i64::from(plot.right - plot.left);
    if to <= from || width <= 0 {
        return Vec::new();
    }
    let span = to - from;
    let step = steps
        .iter()
        .copied()
        .find(|s| s * width >= i64::from(apart) * span)
        .unwrap_or(steps[steps.len() - 1]);
    let offset = i64::from(offset);
    let mut local = (from + offset).div_euclid(step) * step;
    if local < from + offset {
        local += step;
    }
    let mut out = Vec::new();
    while local <= to + offset {
        let at = local - offset;
        out.push(Tick {
            x: plot.left as f32 + (at - from) as f32 / span as f32 * width as f32,
            at,
        });
        local += step;
    }
    out
}

// ---- charges ---------------------------------------------------------------

/// A level that rose this much with no read saying "charging" was a
/// charge all the same: one rztray did not watch (the PC was off), or a
/// device that does not say. Less is noise, or a battery recovering.
pub const RISE: u8 = 5;

/// One charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charge {
    /// When it began, as far as known: the first read that showed it.
    pub start: i64,
    /// When it ended, as far as known: the first read that showed it over.
    pub end: i64,
    /// The level before and after.
    pub from: u8,
    pub to: u8,
    /// Read from beginning to end without a gap: its times are the
    /// charge's, and `end - start` is how long it took.
    pub whole: bool,
    /// Still charging at the history's end.
    pub ongoing: bool,
}

/// The charges in `runs`, oldest first: stretches read as charging, with
/// the level before them; and levels that rose by [`RISE`] or more
/// between reads on battery, for a charge nobody watched.
pub fn charges(runs: &[Run]) -> Vec<Charge> {
    let mut out = Vec::new();
    // The charge that is open, and whether a read said "charging" in it.
    let mut open: Option<(Charge, bool)> = None;
    let mut close = |c: (Charge, bool), ongoing: bool| {
        let (mut c, flagged) = c;
        if flagged || c.to >= c.from.saturating_add(RISE) {
            c.ongoing = ongoing && flagged;
            out.push(c);
        }
    };
    for (i, r) in runs.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| runs[j]);
        let joined = prev.is_some_and(|p| p.joins(r));
        if r.charging {
            match &mut open {
                Some((c, flagged)) => {
                    c.whole &= joined;
                    c.to = c.to.max(r.level);
                    c.end = r.end;
                    *flagged = true;
                }
                None => {
                    open = Some((
                        Charge {
                            start: r.start,
                            end: r.end,
                            // The level just before, or before a gap in
                            // which it began.
                            from: prev.map_or(r.level, |p| p.level.min(r.level)),
                            to: r.level,
                            whole: joined,
                            ongoing: false,
                        },
                        true,
                    ));
                }
            }
            continue;
        }
        match (open.take(), prev) {
            // Unplugged: over by this read, or somewhere in the gap
            // before it, where it may have gone on.
            (Some((mut c, true)), Some(p)) if p.charging => {
                if joined {
                    c.end = r.start;
                } else {
                    c.whole = false;
                    if r.level > c.to {
                        c.to = r.level;
                        c.end = r.start;
                    }
                }
                close((c, true), false);
            }
            (climb, Some(p)) if r.level > p.level => {
                let (mut c, flagged) = climb.unwrap_or((
                    Charge {
                        start: p.end,
                        end: r.start,
                        from: p.level,
                        to: r.level,
                        whole: true,
                        ongoing: false,
                    },
                    false,
                ));
                c.whole &= joined;
                c.to = r.level;
                c.end = r.start;
                open = Some((c, flagged));
            }
            (Some(c), Some(p)) if r.level < p.level => close(c, false),
            (kept, _) => open = kept,
        }
    }
    if let Some(c) = open {
        close(c, true);
    }
    out
}

// ---- since the last charge -------------------------------------------------

/// How many times the level must have gone down since the last charge
/// before a time left is worked out from it.
pub const POINTS: usize = 10;

/// What was used since the last charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// Charging now: nothing is being used.
    Charging,
    Since {
        /// Since when: the end of the last charge, or the first read of
        /// the history when it holds no charge.
        at: i64,
        /// Whether `at` is the end of a charge.
        charged: bool,
        /// Percent used since.
        used: u8,
        /// Seconds the rest lasts at that rate; `None` until there is
        /// enough to tell ([`left`]).
        left: Option<i64>,
    },
}

/// What was used since the last charge in `runs`, at `now`; `None` for
/// an empty history.
#[cfg_attr(not(test), allow(dead_code))]
pub fn usage(runs: &[Run], now: i64) -> Option<Use> {
    usage_since(runs, charges(runs).pop(), now)
}

/// [`usage`] for whoever has the last charge of `runs` already
/// (`charges(runs).pop()`): the charges are not looked for again.
pub fn usage_since(runs: &[Run], charge: Option<Charge>, now: i64) -> Option<Use> {
    let last = runs.last()?;
    if charge.is_some_and(|c| c.ongoing) {
        return Some(Use::Charging);
    }
    let (at, level, charged) = match charge {
        Some(c) => (c.end, c.to, true),
        None => (runs[0].start, runs[0].level, false),
    };
    let since = &runs[runs.partition_point(|r| r.start < at)..];
    Some(Use::Since {
        at,
        charged,
        used: level.saturating_sub(last.level),
        left: left(since, at, level, now),
    })
}

/// How long the battery lasts from its last read, at the average rate
/// since `at`, when it stood at `level`: wall-clock time, idle hours and
/// nights included, as they will be again. Only once the level went down
/// [`POINTS`] times over at least an hour, and while the last read is no
/// older than a day: less would be a guess.
fn left(since: &[Run], at: i64, level: u8, now: i64) -> Option<i64> {
    let last = since.last()?;
    let mut low = level;
    let mut points = 0;
    for r in since {
        if r.level < low {
            low = r.level;
            points += 1;
        }
    }
    let used = i64::from(level.saturating_sub(last.level));
    let took = last.end - at;
    (points >= POINTS && used > 0 && took >= 3600 && now - last.end <= DAY)
        .then(|| i64::from(last.level) * took / used)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::rect;

    fn run(start: i64, end: i64, level: u8, charging: bool) -> Run {
        Run {
            start,
            end,
            level,
            charging,
            gap: false,
        }
    }

    /// A history that goes down one percent every `every` seconds from
    /// `level`, read all the time.
    fn drain(start: i64, level: u8, steps: u8, every: i64) -> Vec<Run> {
        (0..=steps)
            .map(|i| {
                let t = start + i64::from(i) * every;
                run(t, t + every - 60, level - i, false)
            })
            .collect()
    }

    const T: i64 = 1_800_000_000;
    const PLOT: Rect = Rect {
        left: 100,
        top: 10,
        right: 500,
        bottom: 210,
    };

    #[test]
    fn a_run_after_the_present_is_not_shown() {
        // A day of reads, then a run years ahead (a record that is
        // wrong, or a clock that is behind) at a higher level.
        let mut runs = drain(T, 80, 12, 3600);
        let now = runs[12].end + 600;
        let seen = runs.clone();
        runs.push(run(now + 1, now + 600, 95, false));
        runs.push(run(T + 1000 * DAY, T + 1001 * DAY, 99, true));
        assert_eq!(by(&runs, now), seen);
        // Nothing to cut: the history itself, not a copy.
        assert!(matches!(by(&seen, now), Cow::Borrowed(_)));
        assert!(matches!(by(&runs, now), Cow::Borrowed(_)));
        // Nothing is drawn towards it, and nothing counted from it.
        let shown = lines(&by(&runs, now), now - DAY, now, PLOT);
        assert_eq!(shown, lines(&seen, now - DAY, now, PLOT));
        assert!(shown.iter().all(|l| !l.dashed));
        assert!(lines(&runs, now - DAY, now, PLOT).iter().any(|l| l.dashed));
        assert_eq!(charges(&by(&runs, now)), []);
        assert_eq!(usage(&by(&runs, now), now), usage(&seen, now));
        // A run that began by now and ends after it stays, cut at now.
        let across = [run(now - 600, now + 600, 50, false)];
        assert_eq!(by(&across, now)[..], [run(now - 600, now, 50, false)]);
        assert!(matches!(by(&across, now), Cow::Owned(_)));
        assert_eq!(by(&across, now - 601)[..], []);
        assert_eq!(by(&[], now)[..], []);
        // The use since the last charge is the same whoever found the
        // charge.
        let charged = [
            run(T, T + 600, 40, false),
            run(T + 600, T + 4200, 90, true),
            run(T + 4200, T + 4800, 89, false),
        ];
        let last = charges(&charged).pop();
        assert!(last.is_some());
        assert_eq!(
            usage_since(&charged, last, T + 4800),
            usage(&charged, T + 4800)
        );
        assert_eq!(usage_since(&[], None, now), None);
    }

    #[test]
    fn a_run_that_ends_after_the_present_counts_until_now() {
        // A review's history: a percent down every ten minutes from
        // 100 %, and the last run confirmed until a hundred days on.
        let mut runs: Vec<Run> = (0..11)
            .map(|i| run(T + i * 600, T + i * 600 + 540, 100 - i as u8, false))
            .collect();
        runs[10].end = T + 100 * DAY;
        let now = T + 6600;
        let seen = by(&runs, now);
        // The last read is of now: its age is zero, never negative.
        assert_eq!(now - seen.last().unwrap().end, 0);
        assert_eq!(seen[..10], runs[..10]);
        // 10 % in 6600 s, 90 % left: 16.5 hours, not 900 days.
        assert_eq!(
            usage(&seen, now),
            Some(Use::Since {
                at: T,
                charged: false,
                used: 10,
                left: Some(59_400),
            })
        );
        // The stored history is as it was.
        assert_eq!(runs[10].end, T + 100 * DAY);
    }

    #[test]
    fn ranges_are_a_day_a_week_and_a_month() {
        assert_eq!(Range::ALL.map(Range::seconds), [DAY, 7 * DAY, 30 * DAY]);
        assert_eq!(Range::ALL.map(Range::index), [0, 1, 2]);
        assert_eq!(Range::default(), Range::Week);
    }

    #[test]
    fn levels_and_times_land_in_the_rectangle() {
        // 100 % from the left edge to the middle, then 0 % at the right.
        let runs = [
            run(T, T + 5000, 100, false),
            run(T + 5000, T + 10_000, 0, false),
        ];
        let l = lines(&runs, T, T + 10_000, PLOT);
        // Each run level for as long as it lasted; they touch, so the
        // line goes straight down between them.
        assert_eq!(
            l,
            [Line {
                points: vec![(100.0, 10.0), (300.0, 10.0), (300.0, 210.0), (500.0, 210.0)],
                charging: false,
                dashed: false,
            }]
        );
        // Any rectangle: the same shape, scaled.
        let wide = lines(&runs, T, T + 10_000, rect(0, 0, 2000, 50));
        assert_eq!(
            wide[0].points,
            [(0.0, 0.0), (1000.0, 0.0), (1000.0, 50.0), (2000.0, 50.0)]
        );
        assert!(lines(&runs, T, T + 10_000, rect(0, 0, 0, 50)).is_empty());
        assert!(lines(&runs, T, T, PLOT).is_empty());
        assert!(lines(&[], T, T + 10_000, PLOT).is_empty());
    }

    #[test]
    fn a_confirmed_level_is_drawn_level_until_its_last_read() {
        // 80 % read for an hour, then 79 % a minute later.
        let runs = [
            run(T, T + 3600, 80, false),
            run(T + 3660, T + 3720, 79, false),
        ];
        let l = lines(&runs, T, T + 7200, PLOT);
        assert_eq!(l.len(), 1);
        assert!(!l[0].dashed);
        let p = &l[0].points;
        let close = |a: (f32, f32), b: (f32, f32)| near(a, b, 0.01);
        assert_eq!(p.len(), 4, "{p:?}");
        // Still 80 % at the end of the hour, not on its way down.
        assert!(
            close(p[0], (100.0, 50.0)) && close(p[1], (300.0, 50.0)),
            "{p:?}"
        );
        // The step takes the minute between the two reads, no more.
        assert!(close(p[2], (100.0 + 3660.0 / 18.0, 52.0)), "{p:?}");
        assert!(close(p[3], (100.0 + 3720.0 / 18.0, 52.0)), "{p:?}");
        // Halfway through the hour the line is at 80 %, whatever follows.
        for w in p.windows(2) {
            if w[0].0 <= 200.0 && w[1].0 >= 200.0 {
                assert_eq!((w[0].1, w[1].1), (50.0, 50.0));
            }
        }
        // The same two runs with the reading broken off between them:
        // each as confirmed, the minute between them dashed.
        let broken = [
            runs[0],
            Run {
                gap: true,
                ..runs[1]
            },
        ];
        let l = lines(&broken, T, T + 7200, PLOT);
        let kinds: Vec<bool> = l.iter().map(|l| l.dashed).collect();
        assert_eq!(kinds, [false, true, false]);
        assert!(close(l[0].points[1], (300.0, 50.0)));
        assert!(close(l[1].points[0], (300.0, 50.0)));
        assert!(close(l[1].points[1], (100.0 + 3660.0 / 18.0, 52.0)));
    }

    #[test]
    fn a_moment_has_the_level_read_then_or_none() {
        let runs = [
            run(T, T + 600, 80, false),
            // Follows it: a minute between two reads.
            run(T + 660, T + 1200, 79, true),
            // After a gap.
            run(T + 5000, T + 5000, 60, false),
        ];
        assert_eq!(at(&runs, T - 1), None);
        assert_eq!(at(&runs, T), Some((80, false)));
        assert_eq!(at(&runs, T + 600), Some((80, false)));
        // Between two reads: still what the earlier one said.
        assert_eq!(at(&runs, T + 630), Some((80, false)));
        assert_eq!(at(&runs, T + 660), Some((79, true)));
        assert_eq!(at(&runs, T + 1200), Some((79, true)));
        assert_eq!(at(&runs, T + 1201), None);
        assert_eq!(at(&runs, T + 4999), None);
        assert_eq!(at(&runs, T + 5000), Some((60, false)));
        assert_eq!(at(&runs, T + 5001), None);
        assert_eq!(at(&[], T), None);
        // What a chart from a time on needs: the run before it too.
        assert_eq!(from(&runs, T + 601), &runs[..]);
        assert_eq!(from(&runs, T + 1201), &runs[1..]);
        assert_eq!(from(&runs, T + 9000), &runs[2..]);
        assert_eq!(from(&[], T), &[]);
    }

    #[test]
    fn a_gap_is_dashed_between_the_two_known_levels() {
        let runs = [
            run(T, T + 2000, 80, false),
            run(T + 6000, T + 8000, 60, false),
        ];
        let l = lines(&runs, T, T + 10_000, PLOT);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].points, [(100.0, 50.0), (180.0, 50.0)]);
        assert!(!l[0].dashed);
        // From where the level was last confirmed to where it is known
        // again.
        assert_eq!(l[1].points, [(180.0, 50.0), (340.0, 90.0)]);
        assert!(l[1].dashed && !l[1].charging);
        assert_eq!(l[2].points, [(340.0, 90.0), (420.0, 90.0)]);
        assert!(!l[2].dashed);
        // Nothing after the last read: the chart ends with the data.
        let right = l
            .iter()
            .flat_map(|l| &l.points)
            .map(|p| p.0)
            .fold(0.0, f32::max);
        assert_eq!(right, 420.0);
    }

    #[test]
    fn charging_is_a_line_of_its_own() {
        let runs = [
            run(T, T + 1000, 20, false),
            run(T + 1060, T + 2000, 20, true),
            run(T + 2060, T + 3000, 60, true),
            run(T + 3060, T + 4000, 61, false),
        ];
        let l = lines(&runs, T, T + 4000, PLOT);
        let kinds: Vec<(bool, bool)> = l.iter().map(|l| (l.charging, l.dashed)).collect();
        assert_eq!(kinds, [(false, false), (true, false), (false, false)]);
        // They meet: each begins where the one before ends.
        for w in l.windows(2) {
            assert_eq!(w[0].points.last(), w[1].points.first());
        }
        // A gap with charging on both sides is dashed in its colour.
        let runs = [
            run(T, T + 1000, 20, true),
            run(T + 3000, T + 4000, 90, true),
        ];
        let l = lines(&runs, T, T + 4000, PLOT);
        assert!(l[1].dashed && l[1].charging);
    }

    #[test]
    fn what_is_outside_the_range_is_cut_at_its_edges() {
        // From 100 % to 0 % across twice the range, centred on it.
        let runs = [
            run(T - 5000, T - 5000, 100, false),
            run(T + 15_000, T + 15_000, 0, false),
        ];
        let l = lines(&runs, T, T + 10_000, PLOT);
        assert_eq!(l.len(), 1);
        assert!(l[0].dashed);
        assert_eq!(l[0].points, [(100.0, 60.0), (500.0, 160.0)]);
        // Runs wholly before or after it draw nothing.
        let old = [run(T - 9000, T - 8000, 50, false)];
        assert!(lines(&old, T, T + 10_000, PLOT).is_empty());
        let future = [run(T + 20_000, T + 30_000, 50, false)];
        assert!(lines(&future, T, T + 10_000, PLOT).is_empty());
        assert!(!any_in(&old, T, T + 10_000) && !any_in(&future, T, T + 10_000));
        assert!(any_in(&runs[..1], T - 5000, T));
        // Every point stays inside, whatever the history.
        let mut seed = 7u64;
        let mut t = T - 50_000;
        let mut runs = Vec::new();
        while t < T + 50_000 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let len = (seed >> 40) as i64 % 900;
            runs.push(run(
                t,
                t + len,
                (seed >> 20) as u8 % 101,
                seed.is_multiple_of(5),
            ));
            t += len + (seed >> 50) as i64 % 400;
        }
        let l = lines(&runs, T, T + 10_000, PLOT);
        assert!(l.len() > 5);
        for p in l.iter().flat_map(|l| &l.points) {
            assert!((100.0..=500.0).contains(&p.0), "{p:?}");
            assert!((10.0..=210.0).contains(&p.1), "{p:?}");
        }
    }

    #[test]
    fn a_month_of_reads_stays_a_few_points_a_pixel() {
        // A run a minute for 30 days.
        let runs: Vec<Run> = (0..30 * 1440)
            .map(|i| run(T + i * 60, T + i * 60 + 59, 50 + (i % 2) as u8, false))
            .collect();
        let l = lines(&runs, T, T + 30 * DAY, PLOT);
        let points: usize = l.iter().map(|l| l.points.len()).sum();
        assert!(points < 8 * 400 + 10, "{points}");
        assert!(points > 400);
        // Still from edge to edge, between the two levels.
        let all: Vec<(f32, f32)> = l.iter().flat_map(|l| l.points.clone()).collect();
        assert!(all[0].0 <= 100.5 && all[all.len() - 1].0 >= 499.5);
        assert!(
            all.iter().all(|p| p.1 == 110.0 || p.1 == 108.0),
            "{:?}",
            &all[..4]
        );
    }

    #[test]
    fn time_marks_fall_on_local_hours_and_midnights() {
        // 2027-01-14 10:30:00 UTC.
        let now = 1_799_922_600;
        let day = ticks(Range::Day, now - DAY, now, PLOT, 60, 3600);
        // 400 units for 24 hours: every 4 hours, on local hours.
        assert_eq!(day.len(), 6);
        for t in &day {
            assert_eq!((t.at + 3600).rem_euclid(4 * 3600), 0);
            assert!((100.0..=500.0).contains(&t.x));
        }
        // More room, more marks.
        let wide = ticks(Range::Day, now - DAY, now, rect(0, 0, 2400, 10), 60, 3600);
        assert_eq!(wide.len(), 24);
        // A week: every midnight, local.
        let week = ticks(Range::Week, now - 7 * DAY, now, PLOT, 50, -5 * 3600);
        assert_eq!(week.len(), 7);
        for t in &week {
            assert_eq!((t.at - 5 * 3600).rem_euclid(DAY), 0);
        }
        // A month in the same room: every fifth day.
        let month = ticks(Range::Month, now - 30 * DAY, now, PLOT, 50, 0);
        assert_eq!(month.len(), 6);
        assert!(month.windows(2).all(|w| w[1].at - w[0].at == 5 * DAY));
        // No room at all: the widest step, never a division by zero.
        assert!(ticks(Range::Month, now - 30 * DAY, now, rect(0, 0, 1, 1), 50, 0).len() <= 2);
        assert!(ticks(Range::Day, now, now, PLOT, 50, 0).is_empty());
    }

    #[test]
    fn a_watched_charge_has_its_levels_and_its_time() {
        let mut runs = drain(T, 30, 10, 3000);
        let plug = runs.last().unwrap().end + 60;
        runs.push(run(plug, plug + 600, 20, true));
        runs.push(run(plug + 660, plug + 3000, 60, true));
        runs.push(run(plug + 3060, plug + 5400, 100, true));
        // Still charging: the last charge is this one.
        assert_eq!(
            charges(&runs),
            [Charge {
                start: plug,
                end: plug + 5400,
                from: 20,
                to: 100,
                whole: true,
                ongoing: true,
            }]
        );
        assert_eq!(usage(&runs, plug + 5400), Some(Use::Charging));
        // Unplugged a minute later.
        runs.push(run(plug + 5460, plug + 6000, 100, false));
        let c = charges(&runs);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].start, c[0].end), (plug, plug + 5460));
        assert_eq!((c[0].from, c[0].to), (20, 100));
        assert!(c[0].whole && !c[0].ongoing);
    }

    #[test]
    fn a_charge_nobody_watched_is_known_by_its_levels() {
        // Down to 22 %, the PC off overnight, 100 % in the morning.
        let mut runs = drain(T, 30, 8, 3000);
        let off = runs.last().unwrap().end;
        runs.push(run(off + 40_000, off + 41_000, 100, false));
        assert_eq!(
            charges(&runs),
            [Charge {
                start: off,
                end: off + 40_000,
                from: 22,
                to: 100,
                whole: false,
                ongoing: false,
            }]
        );
        // Plugged in, then the PC went off: it went on unseen.
        let mut runs = drain(T, 30, 8, 3000);
        let plug = runs.last().unwrap().end + 60;
        runs.push(run(plug, plug + 600, 22, true));
        runs.push(run(plug + 40_000, plug + 41_000, 100, false));
        let c = charges(&runs);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].from, c[0].to, c[0].whole), (22, 100, false));
        assert_eq!((c[0].start, c[0].end), (plug, plug + 40_000));
        // Found charging after a gap: it began in the gap, from the
        // level before it.
        let mut runs = drain(T, 30, 8, 3000);
        let back = runs.last().unwrap().end + 20_000;
        runs.push(run(back, back + 600, 70, true));
        let c = charges(&runs);
        assert_eq!((c[0].from, c[0].to), (22, 70));
        assert!(!c[0].whole && c[0].ongoing);
    }

    #[test]
    fn a_small_rise_is_not_a_charge() {
        // A battery that recovers a little while it rests.
        let mut runs = drain(T, 60, 5, 3000);
        let rest = runs.last().unwrap().end + 30_000;
        runs.push(run(rest, rest + 600, 55 + RISE - 1, false));
        runs.extend(drain(rest + 660, 55 + RISE - 2, 3, 3000));
        assert_eq!(charges(&runs), []);
        // A device that never says "charging": a percent at a time, read
        // all the while, is a charge once it adds up.
        let mut runs = drain(T, 30, 5, 3000);
        let up = runs.last().unwrap().end + 60;
        for i in 0..40 {
            runs.push(run(up + i * 120, up + i * 120 + 60, 26 + i as u8, false));
        }
        let top = runs.last().unwrap().end + 60;
        runs.extend(drain(top, 64, 3, 3000));
        let c = charges(&runs);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].from, c[0].to, c[0].whole), (25, 65, true));
        assert!(!c[0].ongoing);
    }

    #[test]
    fn the_last_of_several_charges_counts() {
        let mut runs = Vec::new();
        let mut t = T;
        for cycle in 0..3u8 {
            let d = drain(t, 100, 80, 3000);
            t = d.last().unwrap().end + 60;
            runs.extend(d);
            runs.push(run(t, t + 5000 + i64::from(cycle), 20, true));
            t += 5100;
        }
        let c = charges(&runs);
        assert_eq!(c.len(), 3);
        assert!(c[2].ongoing && !c[1].ongoing);
        assert!(c.windows(2).all(|w| w[0].end <= w[1].start));
    }

    #[test]
    fn use_since_the_last_charge_and_the_time_left() {
        // Charged to 100 %, then 25 % used in 25 hours, read throughout.
        let mut runs = vec![
            run(T - 4000, T - 3660, 40, false),
            run(T - 3600, T - 60, 100, true),
        ];
        runs.extend(drain(T, 100, 25, 3600));
        let end = runs.last().unwrap().end;
        // 75 % left at a percent an hour: about 75 hours.
        let Some(Use::Since {
            at,
            charged,
            used,
            left,
        }) = usage(&runs, end + 60)
        else {
            panic!("no use");
        };
        assert_eq!((at, charged, used), (T, true, 25));
        let left = left.unwrap();
        assert!((74 * 3600..=79 * 3600).contains(&left), "{left}");
        // The last read a day old: not said any more.
        match usage(&runs, end + DAY + 1) {
            Some(Use::Since { left, .. }) => assert_eq!(left, None),
            other => panic!("{other:?}"),
        }
        // Nine points are not enough.
        let few = &runs[..2 + POINTS];
        match usage(few, few.last().unwrap().end) {
            Some(Use::Since { used, left, .. }) => assert_eq!((used, left), (9, None)),
            other => panic!("{other:?}"),
        }
        match usage(&runs[..3 + POINTS], runs[2 + POINTS].end) {
            Some(Use::Since { used, left, .. }) => {
                assert_eq!(used, 10);
                assert!(left.is_some());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn nights_and_gaps_count_as_time() {
        // Ten percent a day, read eight hours of each: the estimate is in
        // days of the same use, not in hours of reads.
        let mut runs = Vec::new();
        for day in 0..3i64 {
            for i in 0..10i64 {
                let t = T + day * DAY + i * 2880;
                runs.push(run(t, t + 2820, (100 - day * 10 - i) as u8, false));
            }
        }
        let end = runs.last().unwrap().end;
        match usage(&runs, end) {
            Some(Use::Since {
                at,
                charged,
                used,
                left: Some(left),
            }) => {
                assert_eq!((at, charged, used), (T, false, 29));
                // 71 % at 29 % in 2.3 days: five to six days.
                assert!((5 * DAY..=6 * DAY).contains(&left), "{left}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(usage(&[], T), None);
        // No charge, nothing used yet.
        assert_eq!(
            usage(&[run(T, T + 60, 80, false)], T + 60),
            Some(Use::Since {
                at: T,
                charged: false,
                used: 0,
                left: None
            })
        );
    }
}
