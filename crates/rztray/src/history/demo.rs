//! The demo's battery history: made up, never read from or written to a
//! file. Five weeks of a device used through the day: it drains while in
//! use, is not read at night (gaps), was away for two days, and is
//! charged when it gets low, every third time while nobody watched. It
//! ends now, at the level the simulated devices report.

use super::{Run, DAY, GAP};

/// What rzproto's simulated devices answer for their battery, in percent.
const LEVEL: f32 = 80.0;

/// The level a charge starts at.
const LOW: f32 = 16.0;

/// A history that ends at `now`; `seed` moves its hours, so that two
/// devices do not show the same line.
pub fn runs(seed: u64, now: i64) -> Vec<Run> {
    let shift = (seed % 5) as i64 * 3600;
    // Walked back in time from now: the level rises while in use, and
    // falls through a charge.
    let mut reads: Vec<(i64, u8, bool)> = Vec::new();
    let (mut level, mut charging, mut charges) = (LEVEL, false, 0);
    let mut t = now;
    while t >= now - 35 * DAY {
        let hour = (t + shift).rem_euclid(DAY) / 3600;
        let ago = now - t;
        let away = (9 * DAY..11 * DAY).contains(&ago);
        // The last hours always, so that the line reaches the right edge.
        let in_use = ago < 3 * 3600 || ((9..23).contains(&hour) && !away);
        if in_use {
            reads.push((t, level.round().clamp(0.0, 100.0) as u8, charging));
        }
        if charging {
            level -= 100.0 / 85.0;
            if level <= LOW {
                level = LOW;
                charging = false;
            }
        } else {
            level += if in_use {
                100.0 / (64.0 * 60.0)
            } else {
                100.0 / (900.0 * 60.0)
            };
            if level >= 100.0 {
                charges += 1;
                // Every third charge off the PC: found full in the morning.
                if charges % 3 == 2 {
                    level = LOW;
                    t -= 9 * 3600;
                } else {
                    level = 100.0;
                    charging = true;
                }
            }
        }
        t -= 60;
    }
    let mut out: Vec<Run> = Vec::new();
    for &(t, level, charging) in reads.iter().rev() {
        match out.last_mut() {
            Some(r) if r.level == level && r.charging == charging && t - r.end <= GAP => r.end = t,
            _ => out.push(Run {
                start: t,
                end: t,
                level,
                charging,
                gap: false,
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_history_is_a_valid_one_with_charges_and_gaps() {
        let now = 1_800_000_000;
        for seed in [0, 7, u64::MAX] {
            let runs = runs(seed, now);
            assert!(runs.len() > 300, "{}", runs.len());
            for w in runs.windows(2) {
                assert!(w[0].start <= w[0].end && w[0].end <= w[1].start, "{w:?}");
            }
            assert!(runs.iter().all(|r| r.level <= 100));
            assert!(runs.iter().any(|r| r.charging));
            assert!(runs.windows(2).any(|w| !w[0].joins(&w[1])));
            // It ends now, on battery, at the simulated devices' level.
            let last = runs.last().unwrap();
            assert_eq!((last.end, last.level, last.charging), (now, 80, false));
            // Charges seen and unseen, and enough since the last for an
            // estimate.
            let charges = crate::model::battery::charges(&runs);
            assert!(charges.len() >= 4, "{charges:?}");
            assert!(charges.iter().any(|c| c.whole) && charges.iter().any(|c| !c.whole));
            assert!(matches!(
                crate::model::battery::usage(&runs, now),
                Some(crate::model::battery::Use::Since {
                    charged: true,
                    left: Some(_),
                    ..
                })
            ));
        }
        assert_ne!(runs(1, now), runs(2, now));
    }
}
