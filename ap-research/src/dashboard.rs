//! Builds the self-contained dashboard HTML from the database: the template in
//! assets/dashboard.html with all data embedded as JSON.

use anyhow::Result;
use chrono::NaiveDate;
use serde_json::{Value, json};

use crate::{config::Config, db::Db, time};

const TEMPLATE: &str = include_str!("../assets/dashboard.html");
const STALL_DAYS: i64 = 180;

/// STALLED: flagged by research, or stuck at MOU stage or earlier for 6+ months.
pub fn is_stalled(p: &Value, today: NaiveDate) -> bool {
    if p["status"].as_str() == Some("stalled") {
        return true;
    }
    let early = p["stage"].as_i64().is_some_and(|s| s <= 3);
    let old = p["stage_date"]
        .as_str()
        .and_then(|d| NaiveDate::parse_from_str(d.get(..10).unwrap_or(d), "%Y-%m-%d").ok())
        .is_some_and(|d| (today - d).num_days() >= STALL_DAYS);
    early && old && p["status"].as_str() == Some("active")
}

pub fn data(db: &Db) -> Result<Value> {
    let today = time::now_ist().date_naive();
    let mut projects = db.latest_projects()?;
    for p in &mut projects {
        p["stalled"] = json!(is_stalled(p, today));
    }
    // Stage funnel and stalled count as known at each snapshot.
    let history: Vec<Value> = db
        .stage_history()?
        .into_iter()
        .map(|h| {
            let snap = h["snapshot"].as_str().unwrap_or("").to_string();
            let day = NaiveDate::parse_from_str(&snap, "%Y-%m-%d").unwrap_or(today);
            let list = h["projects"].as_array().cloned().unwrap_or_default();
            let mut stages = [0u32; 8];
            for p in &list {
                if let Some(s) = p["stage"].as_i64().filter(|s| (1..=8).contains(s)) {
                    stages[s as usize - 1] += 1;
                }
            }
            json!({ "snapshot": snap, "stages": stages, "stalled": list.iter().filter(|p| is_stalled(p, day)).count() })
        })
        .collect();
    Ok(json!({
        "generated": time::now_ist().format("%Y-%m-%d %H:%M IST").to_string(),
        "runs": db.all_runs()?,
        "clusters": db.latest_clusters()?,
        "scores": db.latest_scores()?,
        "score_history": db.score_history()?,
        "projects": projects,
        "companies": db.latest_companies()?,
        "infrastructure": db.latest_infra()?,
        "land": db.land_history()?,
        "ideas": db.latest_ideas()?,
        "changes": db.recent_changes(20)?,
        "history": history,
    }))
}

/// JSON that is safe inside a <script> element.
fn embed(v: &Value) -> String {
    v.to_string().replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026")
}

pub fn render(db: &Db) -> Result<String> {
    Ok(TEMPLATE.replace("__AP_DATA__", &embed(&data(db)?)))
}

pub fn build(cfg: &Config, db: &Db) -> Result<()> {
    std::fs::create_dir_all(&cfg.www_dir)?;
    let tmp = cfg.www_dir.join("index.html.tmp");
    std::fs::write(&tmp, render(db)?)?;
    std::fs::rename(tmp, cfg.www_dir.join("index.html"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalled_rules() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        let p = |stage: i64, date: &str, status: &str| json!({"stage": stage, "stage_date": date, "status": status});
        assert!(is_stalled(&p(2, "2026-03-01", "active"), today));
        assert!(!is_stalled(&p(2, "2026-10-01", "active"), today));
        assert!(!is_stalled(&p(6, "2025-01-01", "active"), today));
        assert!(is_stalled(&p(6, "2026-11-01", "stalled"), today));
        assert!(!is_stalled(&p(2, "2025-01-01", "cancelled"), today));
    }

    #[test]
    fn embedded_json_cannot_close_the_script() {
        let s = embed(&json!({"x": "</script><script>alert(1)</script>"}));
        assert!(!s.contains("</script>"));
        assert_eq!(serde_json::from_str::<Value>(&s).unwrap()["x"], "</script><script>alert(1)</script>");
    }
}
