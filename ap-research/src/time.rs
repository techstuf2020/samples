//! Time helpers. Run dates (snapshots) are IST calendar dates; timestamps are UTC.

use chrono::{DateTime, Datelike, Duration, NaiveTime, TimeZone, Utc};
use chrono_tz::{Asia::Kolkata, Tz};

pub fn now_ist() -> DateTime<Tz> {
    Utc::now().with_timezone(&Kolkata)
}

pub fn today_ist() -> String {
    now_ist().format("%Y-%m-%d").to_string()
}

pub fn stamp(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// The most recent weekly slot (weekday 0 = Sunday, IST) at or before `now`.
pub fn last_slot(now: DateTime<Utc>, weekday: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    let local = now.with_timezone(&Kolkata);
    let back = (7 + local.weekday().num_days_from_sunday() as i64 - weekday as i64) % 7;
    let day = local.date_naive() - Duration::days(back);
    let time = NaiveTime::from_hms_opt(hour, minute, 0).expect("valid run time");
    let mut slot = Kolkata.from_local_datetime(&day.and_time(time)).unwrap().with_timezone(&Utc);
    if slot > now {
        slot -= Duration::days(7);
    }
    slot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_is_latest_sunday_0630_ist() {
        // Sunday 6 Dec 2026 11:00 IST -> same day 06:30 IST (01:00 UTC)
        let now = Utc.with_ymd_and_hms(2026, 12, 6, 5, 30, 0).unwrap();
        assert_eq!(stamp(last_slot(now, 0, 6, 30)), "2026-12-06T01:00:00Z");
        // Sunday 05:00 IST, before the slot -> previous Sunday
        let early = Utc.with_ymd_and_hms(2026, 12, 5, 23, 30, 0).unwrap();
        assert_eq!(stamp(last_slot(early, 0, 6, 30)), "2026-11-29T01:00:00Z");
        // Wednesday -> last Sunday
        let wed = Utc.with_ymd_and_hms(2026, 12, 9, 10, 0, 0).unwrap();
        assert_eq!(stamp(last_slot(wed, 0, 6, 30)), "2026-12-06T01:00:00Z");
    }
}
