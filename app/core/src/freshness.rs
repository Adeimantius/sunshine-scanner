//! Data freshness, graded on a curve by collection age (PRD 6.8).
//!
//! Age is the time since the app last collected or successfully re-checked a value, not the
//! publisher's date and not the data period. Fresh within 7 days, current from 8 to 30 days,
//! aging from 31 to 90 days, and stale beyond that.

use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Freshness {
    Fresh,
    Current,
    Aging,
    Stale,
}

impl Freshness {
    pub fn label(self) -> &'static str {
        match self {
            Freshness::Fresh => "Fresh",
            Freshness::Current => "Current",
            Freshness::Aging => "Aging",
            Freshness::Stale => "Stale",
        }
    }
}

/// Whole days since collection (a clock that runs backwards counts as zero).
pub fn age_days(collected: DateTime<Utc>, now: DateTime<Utc>) -> i64 {
    (now - collected).num_days().max(0)
}

pub fn classify_days(days: i64) -> Freshness {
    match days {
        d if d <= 7 => Freshness::Fresh,
        d if d <= 30 => Freshness::Current,
        d if d <= 90 => Freshness::Aging,
        _ => Freshness::Stale,
    }
}

pub fn classify(collected: DateTime<Utc>, now: DateTime<Utc>) -> (Freshness, i64) {
    let days = age_days(collected, now);
    (classify_days(days), days)
}

pub fn describe_age(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "1 day ago".into(),
        n => format!("{n} days ago"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    #[test]
    fn grades_by_age_boundaries() {
        for (days, expected) in [
            (0, Freshness::Fresh),
            (7, Freshness::Fresh),
            (8, Freshness::Current),
            (30, Freshness::Current),
            (31, Freshness::Aging),
            (90, Freshness::Aging),
            (91, Freshness::Stale),
            (400, Freshness::Stale),
        ] {
            assert_eq!(classify_days(days), expected, "{days} days");
        }
    }

    #[test]
    fn a_weekly_scan_stays_fresh_until_the_next_scan() {
        let collected = Utc.with_ymd_and_hms(2026, 12, 6, 15, 0, 0).unwrap();
        let next_scan = collected + Duration::days(7);
        assert_eq!(classify(collected, next_scan).0, Freshness::Fresh);
        assert_eq!(
            classify(collected, next_scan + Duration::hours(23)).0,
            Freshness::Fresh
        );
        assert_eq!(
            classify(collected, next_scan + Duration::days(1)).0,
            Freshness::Current
        );
    }

    #[test]
    fn a_backwards_clock_is_not_negative_age() {
        let now = Utc.with_ymd_and_hms(2026, 12, 6, 15, 0, 0).unwrap();
        assert_eq!(age_days(now + Duration::days(2), now), 0);
    }

    #[test]
    fn describes_age_in_plain_words() {
        assert_eq!(describe_age(0), "today");
        assert_eq!(describe_age(1), "1 day ago");
        assert_eq!(describe_age(12), "12 days ago");
    }
}
