//! Builds the self-contained weekly dashboard from the database.

use std::path::Path;

use anyhow::{Context, Result};
use chrono::NaiveDate;
use rusqlite::Connection;
use serde_json::json;

use crate::{db, model::STAGES, telegram::DISCLAIMER};

const TEMPLATE: &str = include_str!("dashboard.html");

pub fn render(conn: &Connection, date: NaiveDate) -> Result<String> {
    let (_, research) = db::previous(conn, date.succ_opt())?
        .filter(|(d, _)| *d == date)
        .with_context(|| format!("no snapshot stored for {date}"))?;
    let mut weeks: Vec<String> = conn
        .prepare("SELECT snapshot_date FROM snapshots ORDER BY snapshot_date DESC")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    weeks.dedup();
    let data = json!({
        "snapshot_date": date.to_string(),
        "generated_at": crate::ist_now().format("%Y-%m-%d %H:%M IST").to_string(),
        "stages": STAGES,
        "research": research,
        "flags": db::flags_for(conn, date)?,
        "history": db::history(conn)?,
        "weeks": weeks,
        "week_base": "/week/",
        "disclaimer": DISCLAIMER,
    });
    // Escaping '<' keeps "</script>" in any researched text from closing the data block.
    let data = serde_json::to_string(&data)?.replace('<', "\\u003c");
    Ok(TEMPLATE.replace("/*__DATA__*/", &data))
}

/// Writes dashboards/<date>.html and dashboards/latest.html (atomically).
pub fn write(conn: &Connection, dir: &Path, date: NaiveDate) -> Result<std::path::PathBuf> {
    std::fs::create_dir_all(dir)?;
    let html = render(conn, date)?;
    let path = dir.join(format!("{date}.html"));
    atomic_write(&path, html.as_bytes())?;
    if db::latest_date(conn)? == Some(date) {
        atomic_write(&dir.join("latest.html"), html.as_bytes())?;
    }
    Ok(path)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
