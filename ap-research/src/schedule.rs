//! Weekly scheduler. Every few minutes it checks whether this week's slot has been covered by
//! a successful run of every stage; if not, it runs the missing stages, retrying with growing
//! gaps (30 min, 2 h, 6 h: long enough for Claude Pro usage limits to reset). A slot missed
//! while the machine was off is caught up after boot.

use std::time::Duration as StdDuration;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

use crate::{config::Config, db::Db, research::STAGES, runner, time};

const BACKOFF_MIN: [i64; 4] = [0, 30, 120, 360];

/// Stages still to do for the slot, and whether another attempt is due now.
fn due(cfg: &Config, now: DateTime<Utc>) -> Result<Option<(Vec<&'static str>, &'static str)>> {
    let slot = time::last_slot(now, cfg.run_weekday, cfg.run_hour, cfg.run_minute);
    let db = Db::open(&cfg.db_path)?;
    // Runs can take up to 3 stages x the stage timeout; older "running" rows are leftovers.
    let cutoff = now - Duration::seconds(3 * cfg.stage_timeout_secs as i64 + 1800);
    db.fail_stale_runs(&time::stamp(now), &time::stamp(cutoff))?;
    if db.is_running()? {
        return Ok(None);
    }
    let runs = db.runs_since(&time::stamp(slot))?;
    let missing: Vec<&str> = STAGES
        .iter()
        .copied()
        .filter(|s| !runs.iter().any(|r| r.stages.get(*s).and_then(|v| v.as_str()) == Some("ok")))
        .collect();
    if missing.is_empty() || runs.len() >= BACKOFF_MIN.len() {
        return Ok(None);
    }
    if let Some(last) = runs.last() {
        let started = DateTime::parse_from_rfc3339(&last.started_at)?.with_timezone(&Utc);
        if now - started < Duration::minutes(BACKOFF_MIN[runs.len()]) {
            return Ok(None);
        }
    }
    Ok(Some((missing, if runs.is_empty() { "schedule" } else { "retry" })))
}

pub async fn run_forever(cfg: &Config) {
    loop {
        match due(cfg, Utc::now()) {
            Ok(Some((stages, trigger))) => {
                eprintln!("scheduler: starting {trigger} run for {stages:?}");
                if let Err(e) = runner::run(cfg, &stages, trigger, true).await {
                    eprintln!("scheduler: run error: {e:#}");
                }
            }
            Ok(None) => {}
            Err(e) => eprintln!("scheduler: {e:#}"),
        }
        tokio::time::sleep(StdDuration::from_secs(300)).await;
    }
}
