//! Weekly slots in India Standard Time (UTC+5:30, no daylight saving), plus the
//! scheduler loop that runs inside the service.

use std::time::Duration;

use chrono::{DateTime, Datelike, Duration as CDur, FixedOffset, NaiveTime, TimeZone, Weekday};

use crate::config::Config;
use crate::{db, job, telegram};

/// A run missed by more than this (machine off, service down) is skipped until next week.
pub const CATCH_UP: CDur = CDur::hours(36);

pub fn ist() -> FixedOffset {
    FixedOffset::east_opt(5 * 3600 + 1800).unwrap()
}

/// The most recent slot at or before `now`.
pub fn last_slot(now: DateTime<FixedOffset>, day: Weekday, time: NaiveTime) -> DateTime<FixedOffset> {
    let now = now.with_timezone(&ist());
    let back = (now.weekday().num_days_from_monday() + 7 - day.num_days_from_monday()) % 7;
    let date = now.date_naive() - CDur::days(back as i64);
    let slot = ist().from_local_datetime(&date.and_time(time)).unwrap();
    if slot > now { slot - CDur::days(7) } else { slot }
}

pub fn next_slot(now: DateTime<FixedOffset>, day: Weekday, time: NaiveTime) -> DateTime<FixedOffset> {
    last_slot(now, day, time) + CDur::days(7)
}

pub fn slot_id(slot: DateTime<FixedOffset>) -> String {
    slot.format("%Y-%m-%dT%H:%M+05:30").to_string()
}

/// Runs forever: does each week's slot (catching up after a reboot), retrying failures.
pub fn run_forever(cfg: Config) {
    loop {
        if let Err(e) = tick(&cfg) {
            log!("scheduler error: {e:#}");
            std::thread::sleep(Duration::from_secs(300));
        }
    }
}

fn tick(cfg: &Config) -> anyhow::Result<()> {
    let now = crate::ist_now();
    let slot = last_slot(now, cfg.schedule_day, cfg.schedule_time);
    let id = slot_id(slot);
    let conn = db::open(&cfg.db_path)?;
    if now - slot < CATCH_UP && !db::slot_done(&conn, &id, cfg.max_attempts)? {
        let attempt = db::slot_attempts(&conn, &id)? + 1;
        drop(conn);
        log!("weekly run for {id}: attempt {attempt} of {}", cfg.max_attempts);
        match job::run(cfg, &job::Options { slot: Some(id.clone()), attempt, resume_stored: true, ..Default::default() }) {
            Ok(msg) => log!("weekly run for {id} finished: {msg}"),
            Err(e) => {
                log!("weekly run for {id} failed (attempt {attempt}): {e:#}");
                if attempt >= cfg.max_attempts {
                    if let Some(t) = &cfg.telegram {
                        let _ = telegram::send_plain(t, &format!(
                            "AP research: this week's run failed {attempt} times and will try again next week. \
                             Last error: {}. Check with: journalctl -u ap-research -n 200",
                            format!("{e:#}").chars().take(600).collect::<String>()
                        ));
                    }
                } else {
                    let wait = cfg.retry_delay(attempt);
                    log!("retrying in {} minutes", wait.as_secs() / 60);
                    std::thread::sleep(wait);
                }
            }
        }
        return Ok(());
    }
    let next = next_slot(now, cfg.schedule_day, cfg.schedule_time);
    let wait = (next - now).to_std().unwrap_or(Duration::ZERO);
    // Sleep in short steps so clock changes and suspends don't push the run late.
    std::thread::sleep(wait.min(Duration::from_secs(600)).max(Duration::from_secs(1)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    #[test]
    fn slots() {
        let t = NaiveTime::from_hms_opt(7, 0, 0).unwrap();
        // 2026-12-06 is a Sunday.
        assert_eq!(slot_id(last_slot(at("2026-12-06T07:00:00+05:30"), Weekday::Sun, t)), "2026-12-06T07:00+05:30");
        assert_eq!(slot_id(last_slot(at("2026-12-06T06:59:00+05:30"), Weekday::Sun, t)), "2026-11-29T07:00+05:30");
        assert_eq!(slot_id(last_slot(at("2026-12-09T12:00:00+05:30"), Weekday::Sun, t)), "2026-12-06T07:00+05:30");
        // 01:00 UTC on Sunday is 06:30 IST: still before the slot.
        assert_eq!(slot_id(last_slot(at("2026-12-06T01:00:00Z"), Weekday::Sun, t)), "2026-11-29T07:00+05:30");
        assert_eq!(slot_id(next_slot(at("2026-12-06T08:00:00+05:30"), Weekday::Sun, t)), "2026-12-13T07:00+05:30");
    }
}
