//! Checks the service does itself, so they don't depend on Claude noticing:
//! STALLED MOUs, and week-over-week changes (NEW, PROGRESSED, SLIPPED, MISSING ...).

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::Serialize;

use crate::model::{Cluster, Project, Research, STAGES};

/// Six months without a ladder step.
pub const STALL_DAYS: i64 = 182;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Flag {
    pub project_key: String,
    pub flag: String,
    pub detail: String,
}

pub fn last_progress(p: &Project) -> Option<NaiveDate> {
    p.ladder.iter().filter_map(|s| s.date.as_deref().and_then(crate::model::date)).max()
}

pub fn overall_score(c: &Cluster) -> f64 {
    let n = c.scores.len().max(1) as f64;
    let avg = c.scores.values().map(|s| s.score).sum::<f64>() / n;
    (avg * 10.0).round() / 10.0
}

pub fn stage_name(stage: u8) -> &'static str {
    STAGES.get(stage.saturating_sub(1) as usize).copied().unwrap_or("?")
}

fn closed(p: &Project) -> bool {
    matches!(p.status.as_str(), "cancelled" | "relocated")
}

pub fn compute_flags(today: NaiveDate, cur: &Research, prev: Option<&Research>) -> Vec<Flag> {
    let mut out = Vec::new();
    let mut add = |k: &str, f: &str, d: String| out.push(Flag { project_key: k.into(), flag: f.into(), detail: d });
    let before: HashMap<&str, &Project> =
        prev.map(|r| r.projects.iter().map(|p| (p.key.as_str(), p)).collect()).unwrap_or_default();

    for p in &cur.projects {
        let old = before.get(p.key.as_str());
        match old {
            None if prev.is_some() => add(&p.key, "NEW", format!("{}: {}", p.name, stage_name(p.stage))),
            Some(o) if p.stage > o.stage => add(
                &p.key, "PROGRESSED",
                format!("{}: {} → {}", p.name, stage_name(o.stage), stage_name(p.stage)),
            ),
            Some(o) if p.stage < o.stage => add(
                &p.key, "SLIPPED",
                format!("{}: {} → {}", p.name, stage_name(o.stage), stage_name(p.stage)),
            ),
            _ => {}
        }
        if p.status == "slipped" && !old.is_some_and(|o| p.stage < o.stage || o.status == "slipped") {
            add(&p.key, "SLIPPED", format!("{}: reported as slipped. {}", p.name, p.notes));
        }
        if closed(p) && !old.is_some_and(|o| o.status == p.status) {
            add(&p.key, &p.status.to_uppercase(), format!("{}. {}", p.name, p.notes));
        }
        if !closed(p) && (2..=7).contains(&p.stage) {
            let last = last_progress(p);
            let idle = last.map(|d| (today - d).num_days());
            if let Some(days) = idle.filter(|&d| d >= STALL_DAYS) {
                add(&p.key, "STALLED", format!(
                    "{}: still at {} with no progress for {} months (last step {})",
                    p.name, stage_name(p.stage), days / 30, last.unwrap()
                ));
            } else if p.status == "stalled" {
                add(&p.key, "STALLED", format!("{}: reported as stalled at {}", p.name, stage_name(p.stage)));
            }
        }
    }
    if let Some(prev) = prev {
        let now: std::collections::HashSet<&str> = cur.projects.iter().map(|p| p.key.as_str()).collect();
        for p in &prev.projects {
            if !now.contains(p.key.as_str()) {
                add(&p.key, "MISSING", format!("{} was tracked last week but is missing now", p.name));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Research {
        crate::model::parse(include_str!("../testdata/sample_research.json")).unwrap()
    }

    #[test]
    fn stalled_mou_is_flagged() {
        let r = sample();
        let flags = compute_flags(NaiveDate::from_ymd_opt(2026, 11, 29).unwrap(), &r, None);
        let stalled: Vec<_> = flags.iter().filter(|f| f.flag == "STALLED").map(|f| f.project_key.as_str()).collect();
        assert_eq!(stalled, vec!["example-chemicals-old-mou"]);
        assert!(!flags.iter().any(|f| f.flag == "NEW"), "first week has nothing to compare with");
    }

    #[test]
    fn week_over_week() {
        let prev = sample();
        let mut cur = sample();
        cur.projects[1].stage = 3; // progressed
        cur.projects[3].stage = 5; // slipped
        cur.projects.remove(0); // missing
        let mut extra = cur.projects[0].clone();
        extra.key = "brand-new".into();
        cur.projects.push(extra);
        let f = compute_flags(NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(), &cur, Some(&prev));
        let has = |k: &str, fl: &str| f.iter().any(|x| x.project_key == k && x.flag == fl);
        assert!(has("example-data-centre-vizag", "PROGRESSED"));
        assert!(has("example-port-logistics-park", "SLIPPED"));
        assert!(has("example-solar-cells-naidupeta", "MISSING"));
        assert!(has("brand-new", "NEW"));
    }
}
