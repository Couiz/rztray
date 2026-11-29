//! The Battery card on Power & device: its labels, and the dates and
//! durations under the chart, formatted here in both languages.

use super::{lang, t, Lang};
use crate::crashlog::civil_from_days;
use crate::model::battery::{Charge, Use};

/// Adds this area's texts to the table; see `all_strings!`.
macro_rules! battery_strings {
    ($next:ident [$($areas:tt)*] $($entries:tt)*) => {
        $next! { [$($areas)*] $($entries)*
            battery_title: &'static str = "Battery", "Bateria";
            /// In `model::battery::Range::ALL` order.
            battery_ranges: [&'static str; 3] =
                ["24 hours", "7 days", "30 days"],
                ["24 godziny", "7 dni", "30 dni"];
            /// The chart's lines: on battery, charging, a gap.
            battery_legend: [&'static str; 3] =
                ["On battery", "Charging", "No data"],
                ["Na baterii", "Ładowanie", "Brak danych"];
            battery_collecting: &'static str = "Collecting data…", "Zbieranie danych…";
            battery_no_data: &'static str =
                "No data in this range", "Brak danych w tym zakresie";
            last_charge: &'static str = "Last charge", "Ostatnie ładowanie";
            since_charge: &'static str = "Since the last charge", "Od ostatniego ładowania";
            since_records: &'static str = "Since the first record", "Od pierwszego zapisu";
            charge_none: &'static str = "Not recorded yet", "Jeszcze nie zapisano";
            charging_now: &'static str = "Charging", "Ładowanie";
        }
    };
}

const MONTHS: [(&str, &str); 12] = [
    ("Jan", "sty"),
    ("Feb", "lut"),
    ("Mar", "mar"),
    ("Apr", "kwi"),
    ("May", "maj"),
    ("Jun", "cze"),
    ("Jul", "lip"),
    ("Aug", "sie"),
    ("Sep", "wrz"),
    ("Oct", "paź"),
    ("Nov", "lis"),
    ("Dec", "gru"),
];

/// The time of day of `local` (seconds since 1970 on the local clock):
/// "14:05", in both languages.
pub fn clock_text(local: i64) -> String {
    let of_day = local.rem_euclid(86_400);
    format!("{:02}:{:02}", of_day / 3600, of_day % 3600 / 60)
}

/// The day of `local`: "9 Nov", "9 lis".
pub fn day_text(local: i64) -> String {
    let (_, month, day) = civil_from_days(local.div_euclid(86_400));
    let (en, pl) = MONTHS[(month as usize).clamp(1, 12) - 1];
    match lang() {
        Lang::En => format!("{day} {en}"),
        Lang::Pl => format!("{day} {pl}"),
    }
}

/// "9 Nov, 14:05".
pub fn day_time_text(local: i64) -> String {
    format!("{}, {}", day_text(local), clock_text(local))
}

/// How long `secs` is, in its two largest units: "12 min", "5 h 20 min",
/// "3 d 4 h"; a unit that is zero is left out.
pub fn span_text(secs: i64) -> String {
    let en = lang() == Lang::En;
    let secs = secs.max(0);
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    let hours = |h: i64| {
        if en {
            format!("{h} h")
        } else {
            format!("{h} godz.")
        }
    };
    let days = |d: i64| match (en, d) {
        (true, _) => format!("{d} d"),
        (false, 1) => "1 dzień".to_string(),
        (false, _) => format!("{d} dni"),
    };
    let parts: Vec<String> = if d > 0 {
        vec![days(d), hours(h)]
    } else if h > 0 {
        vec![hours(h), format!("{m} min")]
    } else if m > 0 {
        return format!("{m} min");
    } else if en {
        return "under a minute".into();
    } else {
        return "poniżej minuty".into();
    };
    // "3 d", not "3 d 0 h".
    if (d > 0 && h == 0) || (d == 0 && m == 0) {
        parts[0].clone()
    } else {
        parts.join(" ")
    }
}

/// [`span_text`] of an estimate, as roughly as it is known: whole days
/// from two days on, whole hours from two hours on, five minutes below.
fn about_text(secs: i64) -> String {
    let to = |unit: i64| (secs + unit / 2) / unit * unit;
    span_text(match secs {
        s if s >= 2 * 86_400 => to(86_400),
        s if s >= 2 * 3600 => to(3600),
        _ => to(300).max(300),
    })
}

/// The Last charge line; `local` turns a time into the local clock's.
/// A charge read from beginning to end has its duration; one that went on
/// while nobody read the battery was over "by" its end.
pub fn charge_text(c: &Charge, local: impl Fn(i64) -> i64) -> String {
    let en = lang() == Lang::En;
    let levels = format!("{}% \u{2192} {}%", c.from, c.to);
    if c.ongoing {
        let now = t().charging_now;
        return if c.whole {
            let since = day_time_text(local(c.start));
            if en {
                format!("{now} since {since} \u{b7} {levels}")
            } else {
                format!("{now} od {since} \u{b7} {levels}")
            }
        } else {
            format!("{now} \u{b7} {levels}")
        };
    }
    let end = day_time_text(local(c.end));
    match (c.whole, en) {
        (true, _) => format!(
            "{end} \u{b7} {levels} \u{b7} {}",
            span_text(c.end - c.start)
        ),
        (false, true) => format!("by {end} \u{b7} {levels}"),
        (false, false) => format!("do {end} \u{b7} {levels}"),
    }
}

/// The line under Last charge: how long ago, what was used, and how long
/// the rest lasts at that rate once that can be told.
pub fn use_text(u: &Use, now: i64) -> String {
    let en = lang() == Lang::En;
    match *u {
        Use::Charging => t().charging_now.to_string(),
        Use::Since { at, used, left, .. } => {
            let mut out = if en {
                format!("{} \u{b7} {used}% used", span_text(now - at))
            } else {
                format!("{} \u{b7} zużyto {used}%", span_text(now - at))
            };
            if let Some(left) = left {
                out.push_str(&if en {
                    format!(" \u{b7} about {} left", about_text(left))
                } else {
                    format!(" \u{b7} zostało ok. {}", about_text(left))
                });
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{lock_lang, set};
    use super::*;

    /// 2026-11-09 22:14:30.
    const WHEN: i64 = 1_794_262_470;

    #[test]
    fn dates_and_times_in_both_languages() {
        let _lang = lock_lang();
        set(Lang::En);
        assert_eq!(day_time_text(WHEN), "9 Nov, 22:14");
        assert_eq!(day_text(WHEN + 22 * 86_400), "1 Dec");
        assert_eq!(clock_text(0), "00:00");
        assert_eq!(clock_text(-60), "23:59");
        set(Lang::Pl);
        assert_eq!(day_time_text(WHEN), "9 lis, 22:14");
        assert_eq!(day_text(WHEN - 40 * 86_400), "30 wrz");
    }

    #[test]
    fn durations_in_both_languages() {
        let _lang = lock_lang();
        let cases = [
            (-5, "under a minute", "poniżej minuty"),
            (59, "under a minute", "poniżej minuty"),
            (60, "1 min", "1 min"),
            (3599, "59 min", "59 min"),
            (3600, "1 h", "1 godz."),
            (5 * 3600 + 20 * 60, "5 h 20 min", "5 godz. 20 min"),
            (86_400, "1 d", "1 dzień"),
            (86_400 + 3600, "1 d 1 h", "1 dzień 1 godz."),
            (3 * 86_400 + 4 * 3600 + 59 * 60, "3 d 4 h", "3 dni 4 godz."),
            (30 * 86_400, "30 d", "30 dni"),
        ];
        for (secs, en, pl) in cases {
            set(Lang::En);
            assert_eq!(span_text(secs), en);
            set(Lang::Pl);
            assert_eq!(span_text(secs), pl);
        }
    }

    #[test]
    fn the_last_charge_says_what_is_known() {
        let _lang = lock_lang();
        let whole = Charge {
            start: WHEN - 6300,
            end: WHEN,
            from: 20,
            to: 100,
            whole: true,
            ongoing: false,
        };
        // An hour east of UTC.
        let local = |t: i64| t + 3600;
        set(Lang::En);
        assert_eq!(
            charge_text(&whole, local),
            "9 Nov, 23:14 · 20% → 100% · 1 h 45 min"
        );
        let unseen = Charge {
            whole: false,
            ..whole
        };
        assert_eq!(charge_text(&unseen, local), "by 9 Nov, 23:14 · 20% → 100%");
        let now = Charge {
            ongoing: true,
            ..whole
        };
        assert_eq!(
            charge_text(&now, local),
            "Charging since 9 Nov, 21:29 · 20% → 100%"
        );
        let found = Charge {
            ongoing: true,
            whole: false,
            ..whole
        };
        assert_eq!(charge_text(&found, local), "Charging · 20% → 100%");
        set(Lang::Pl);
        assert_eq!(
            charge_text(&whole, local),
            "9 lis, 23:14 · 20% → 100% · 1 godz. 45 min"
        );
        assert_eq!(charge_text(&unseen, local), "do 9 lis, 23:14 · 20% → 100%");
        assert_eq!(
            charge_text(&now, local),
            "Ładowanie od 9 lis, 21:29 · 20% → 100%"
        );
    }

    #[test]
    fn the_use_since_says_the_time_left_only_when_known() {
        let _lang = lock_lang();
        let since = |left| Use::Since {
            at: WHEN,
            charged: true,
            used: 23,
            left,
        };
        let now = WHEN + 3 * 86_400 + 4 * 3600;
        set(Lang::En);
        assert_eq!(use_text(&since(None), now), "3 d 4 h · 23% used");
        assert_eq!(
            use_text(&since(Some(9 * 86_400 + 1800)), now),
            "3 d 4 h · 23% used · about 9 d left"
        );
        assert_eq!(use_text(&Use::Charging, now), "Charging");
        // An estimate is not said to the minute.
        for (left, text) in [
            (15 * 3600 + 35 * 60, "about 16 h left"),
            (86_400 + 3 * 3600 + 20 * 60, "about 1 d 3 h left"),
            (47 * 3600 + 40 * 60, "about 2 d left"),
            (2 * 86_400 + 13 * 3600, "about 3 d left"),
            (3600 + 22 * 60, "about 1 h 20 min left"),
            (60, "about 5 min left"),
        ] {
            assert!(
                use_text(&since(Some(left)), now).ends_with(text),
                "{left}: {}",
                use_text(&since(Some(left)), now)
            );
        }
        set(Lang::Pl);
        assert_eq!(
            use_text(&since(Some(9 * 86_400 + 1800)), now),
            "3 dni 4 godz. · zużyto 23% · zostało ok. 9 dni"
        );
        assert_eq!(use_text(&Use::Charging, now), "Ładowanie");
    }
}
