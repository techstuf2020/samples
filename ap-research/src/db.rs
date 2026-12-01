//! SQLite history. Every research table carries a snapshot_date; rows are only ever
//! inserted (triggers reject UPDATE and DELETE), so each week is kept for trend charts.

use std::path::Path;

use anyhow::{Context, Result, bail};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use crate::analysis::{Flag, overall_score};
use crate::model::Research;

/// Tables that hold research history and must never change once written.
const HISTORY_TABLES: [&str; 15] = [
    "snapshots", "changes", "projects", "ladder_steps", "mous", "companies",
    "company_beneficiaries", "project_companies", "clusters", "cluster_scores",
    "infrastructure", "land_prices", "ideas", "data_gaps", "flags",
];

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS snapshots (
    snapshot_date TEXT PRIMARY KEY,          -- IST date of the run
    week_ending   TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    research_json TEXT NOT NULL,             -- the exact file that was validated
    report_md     TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS changes (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, pos INTEGER NOT NULL,
    text TEXT NOT NULL, sources TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, pos)
);
CREATE TABLE IF NOT EXISTS projects (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, key TEXT NOT NULL,
    name TEXT NOT NULL, sector TEXT NOT NULL, industry TEXT NOT NULL, cluster_key TEXT,
    district TEXT NOT NULL, investment_inr_cr REAL, investment_basis TEXT, jobs INTEGER,
    stage INTEGER NOT NULL, status TEXT NOT NULL, last_progress_date TEXT,
    notes TEXT NOT NULL, sources TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, key)
);
CREATE TABLE IF NOT EXISTS ladder_steps (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, project_key TEXT NOT NULL,
    stage INTEGER NOT NULL, step_date TEXT, source TEXT NOT NULL, note TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS mous (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, project_key TEXT NOT NULL,
    signed_date TEXT, signed_with TEXT, value_inr_cr REAL,
    stage INTEGER NOT NULL, last_progress_date TEXT, stalled INTEGER NOT NULL,
    PRIMARY KEY (snapshot_date, project_key)
);
CREATE TABLE IF NOT EXISTS companies (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, key TEXT NOT NULL,
    name TEXT NOT NULL, parent_group TEXT, listed INTEGER NOT NULL, exchange TEXT, ticker TEXT,
    sector TEXT NOT NULL, materiality TEXT NOT NULL, materiality_note TEXT NOT NULL,
    financial_health TEXT NOT NULL, sources TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, key)
);
CREATE TABLE IF NOT EXISTS company_beneficiaries (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, company_key TEXT NOT NULL,
    name TEXT NOT NULL, ticker TEXT, relation TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS project_companies (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, project_key TEXT NOT NULL,
    company_key TEXT NOT NULL, role TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS clusters (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, key TEXT NOT NULL,
    name TEXT NOT NULL, districts TEXT NOT NULL, sectors TEXT NOT NULL,
    overall_score REAL NOT NULL, policy_continuity_risk_pct INTEGER NOT NULL,
    verdict TEXT NOT NULL, verdict_reason TEXT NOT NULL, sources TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, key)
);
CREATE TABLE IF NOT EXISTS cluster_scores (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, cluster_key TEXT NOT NULL,
    dimension TEXT NOT NULL, score REAL NOT NULL, reason TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, cluster_key, dimension)
);
CREATE TABLE IF NOT EXISTS infrastructure (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, key TEXT NOT NULL,
    name TEXT NOT NULL, type TEXT NOT NULL, clusters TEXT NOT NULL, district TEXT NOT NULL,
    status TEXT NOT NULL, progress_pct REAL, expected_completion TEXT,
    notes TEXT NOT NULL, sources TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, key)
);
CREATE TABLE IF NOT EXISTS land_prices (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, key TEXT NOT NULL,
    area TEXT NOT NULL, district TEXT NOT NULL, cluster_key TEXT, property_type TEXT NOT NULL,
    unit TEXT NOT NULL, registration_value_inr REAL, market_price_low_inr REAL,
    market_price_high_inr REAL, price_basis TEXT, overpriced TEXT NOT NULL,
    legal_risks TEXT NOT NULL, risk_pct INTEGER NOT NULL, confidence TEXT NOT NULL,
    notes TEXT NOT NULL, sources TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, key)
);
CREATE TABLE IF NOT EXISTS ideas (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, pos INTEGER NOT NULL,
    kind TEXT NOT NULL, bucket TEXT NOT NULL, name TEXT NOT NULL, ticker TEXT, area_key TEXT,
    thesis TEXT NOT NULL, risk_pct INTEGER NOT NULL, confidence TEXT NOT NULL,
    linked_projects TEXT NOT NULL, sources TEXT NOT NULL,
    PRIMARY KEY (snapshot_date, pos)
);
CREATE TABLE IF NOT EXISTS data_gaps (
    snapshot_date TEXT NOT NULL REFERENCES snapshots, text TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS flags (                -- computed by the service, not by Claude
    snapshot_date TEXT NOT NULL REFERENCES snapshots, project_key TEXT NOT NULL,
    flag TEXT NOT NULL, detail TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS runs (                 -- run log; the only table that is updated
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scheduled_for TEXT, started_at TEXT NOT NULL, finished_at TEXT,
    attempt INTEGER NOT NULL, status TEXT NOT NULL, detail TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS projects_key ON projects(key);
CREATE INDEX IF NOT EXISTS land_key ON land_prices(key);
"#;

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.execute_batch(SCHEMA)?;
    for t in HISTORY_TABLES {
        conn.execute_batch(&format!(
            "CREATE TRIGGER IF NOT EXISTS {t}_no_update BEFORE UPDATE ON {t}
               BEGIN SELECT RAISE(ABORT, 'history is append-only: {t} rows cannot be changed'); END;
             CREATE TRIGGER IF NOT EXISTS {t}_no_delete BEFORE DELETE ON {t}
               BEGIN SELECT RAISE(ABORT, 'history is append-only: {t} rows cannot be deleted'); END;"
        ))?;
    }
    Ok(conn)
}

pub fn snapshot_exists(conn: &Connection, date: NaiveDate) -> Result<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM snapshots WHERE snapshot_date = ?", [date.to_string()], |_| Ok(()))
        .optional()?
        .is_some())
}

/// The most recent snapshot before `before` (or the latest overall), as stored.
pub fn previous(conn: &Connection, before: Option<NaiveDate>) -> Result<Option<(NaiveDate, Research)>> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT snapshot_date, research_json FROM snapshots
             WHERE ?1 IS NULL OR snapshot_date < ?1 ORDER BY snapshot_date DESC LIMIT 1",
            [before.map(|d| d.to_string())],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some((d, j)) => {
            let date = crate::model::date(&d).context("bad snapshot date in database")?;
            let research = crate::model::parse(&j).map_err(anyhow::Error::msg)?;
            Ok(Some((date, research)))
        }
    }
}

pub fn latest_date(conn: &Connection) -> Result<Option<NaiveDate>> {
    let d: Option<String> = conn.query_row("SELECT max(snapshot_date) FROM snapshots", [], |r| r.get(0))?;
    Ok(d.and_then(|d| crate::model::date(&d)))
}

fn j<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".into())
}

/// Stores one validated week in a single transaction: all of it or nothing.
pub fn import(
    conn: &mut Connection,
    date: NaiveDate,
    r: &Research,
    raw_json: &str,
    report_md: &str,
    flags: &[Flag],
) -> Result<()> {
    if snapshot_exists(conn, date)? {
        bail!("a snapshot for {date} is already stored; history is never overwritten");
    }
    let d = date.to_string();
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO snapshots VALUES (?, ?, datetime('now'), ?, ?)",
        params![d, r.week_ending, raw_json, report_md],
    )?;
    for (i, c) in r.top_changes.iter().enumerate() {
        tx.execute("INSERT INTO changes VALUES (?,?,?,?)", params![d, i, c.text, j(&c.sources)])?;
    }
    let stalled: std::collections::HashSet<&str> =
        flags.iter().filter(|f| f.flag == "STALLED").map(|f| f.project_key.as_str()).collect();
    for p in &r.projects {
        let last = crate::analysis::last_progress(p).map(|d| d.to_string());
        tx.execute(
            "INSERT INTO projects VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![d, p.key, p.name, p.sector, p.industry, p.cluster, p.district,
                    p.investment_inr_cr, p.investment_basis, p.jobs, p.stage, p.status, last,
                    p.notes, j(&p.sources)],
        )?;
        for s in &p.ladder {
            tx.execute("INSERT INTO ladder_steps VALUES (?,?,?,?,?,?)",
                       params![d, p.key, s.stage, s.date, s.source, s.note])?;
        }
        for c in &p.companies {
            tx.execute("INSERT INTO project_companies VALUES (?,?,?,?)", params![d, p.key, c.key, c.role])?;
        }
        if let Some(m) = &p.mou {
            tx.execute(
                "INSERT INTO mous VALUES (?,?,?,?,?,?,?,?)",
                params![d, p.key, m.signed_date, m.signed_with, m.value_inr_cr, p.stage, last,
                        stalled.contains(p.key.as_str())],
            )?;
        }
    }
    for c in &r.companies {
        tx.execute(
            "INSERT INTO companies VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            params![d, c.key, c.name, c.parent_group, c.listed, c.exchange, c.ticker, c.sector,
                    c.materiality, c.materiality_note, c.financial_health, j(&c.sources)],
        )?;
        for b in &c.listed_beneficiaries {
            tx.execute("INSERT INTO company_beneficiaries VALUES (?,?,?,?,?)",
                       params![d, c.key, b.name, b.ticker, b.relation])?;
        }
    }
    for c in &r.clusters {
        tx.execute(
            "INSERT INTO clusters VALUES (?,?,?,?,?,?,?,?,?,?)",
            params![d, c.key, c.name, j(&c.districts), j(&c.sectors), overall_score(c),
                    c.policy_continuity_risk_pct, c.verdict, c.verdict_reason, j(&c.sources)],
        )?;
        for (dim, s) in &c.scores {
            tx.execute("INSERT INTO cluster_scores VALUES (?,?,?,?,?)", params![d, c.key, dim, s.score, s.reason])?;
        }
    }
    for i in &r.infrastructure {
        tx.execute(
            "INSERT INTO infrastructure VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            params![d, i.key, i.name, i.kind, j(&i.clusters), i.district, i.status, i.progress_pct,
                    i.expected_completion, i.notes, j(&i.sources)],
        )?;
    }
    for l in &r.land {
        tx.execute(
            "INSERT INTO land_prices VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![d, l.key, l.area, l.district, l.cluster, l.property_type, l.unit,
                    l.registration_value_inr, l.market_price_low_inr, l.market_price_high_inr,
                    l.price_basis, l.overpriced, j(&l.legal_risks), l.risk_pct, l.confidence,
                    l.notes, j(&l.sources)],
        )?;
    }
    for (n, i) in r.ideas.iter().enumerate() {
        tx.execute(
            "INSERT INTO ideas VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            params![d, n, i.kind, i.bucket, i.name, i.ticker, i.area, i.thesis, i.risk_pct,
                    i.confidence, j(&i.linked_projects), j(&i.sources)],
        )?;
    }
    for g in &r.data_gaps {
        tx.execute("INSERT INTO data_gaps VALUES (?,?)", params![d, g])?;
    }
    for f in flags {
        tx.execute("INSERT INTO flags VALUES (?,?,?,?)", params![d, f.project_key, f.flag, f.detail])?;
    }
    tx.commit()?;
    Ok(())
}

pub fn flags_for(conn: &Connection, date: NaiveDate) -> Result<Vec<Flag>> {
    let mut st = conn.prepare("SELECT project_key, flag, detail FROM flags WHERE snapshot_date = ? ORDER BY rowid")?;
    let rows = st.query_map([date.to_string()], |r| {
        Ok(Flag { project_key: r.get(0)?, flag: r.get(1)?, detail: r.get(2)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// History series for the dashboard's trend charts.
pub fn history(conn: &Connection) -> Result<serde_json::Value> {
    let mut snaps = Vec::new();
    {
        let mut st = conn.prepare(
            "SELECT s.snapshot_date,
                    (SELECT count(*) FROM flags f WHERE f.snapshot_date = s.snapshot_date AND f.flag = 'STALLED'),
                    (SELECT count(*) FROM mous m WHERE m.snapshot_date = s.snapshot_date),
                    (SELECT count(*) FROM projects p WHERE p.snapshot_date = s.snapshot_date),
                    (SELECT coalesce(sum(investment_inr_cr), 0) FROM projects p
                       WHERE p.snapshot_date = s.snapshot_date AND p.stage >= 4
                         AND p.status NOT IN ('cancelled', 'relocated'))
             FROM snapshots s ORDER BY s.snapshot_date",
        )?;
        let rows = st.query_map([], |r| {
            Ok(json!({"date": r.get::<_, String>(0)?, "stalled": r.get::<_, i64>(1)?,
                      "mous": r.get::<_, i64>(2)?, "projects": r.get::<_, i64>(3)?,
                      "verified_inr_cr": r.get::<_, f64>(4)?}))
        })?;
        for r in rows {
            snaps.push(r?);
        }
    }
    let mut land = Vec::new();
    {
        let mut st = conn.prepare(
            "SELECT snapshot_date, key, area, unit, registration_value_inr, market_price_low_inr, market_price_high_inr
             FROM land_prices ORDER BY key, snapshot_date",
        )?;
        let rows = st.query_map([], |r| {
            Ok(json!({"date": r.get::<_, String>(0)?, "key": r.get::<_, String>(1)?,
                      "area": r.get::<_, String>(2)?, "unit": r.get::<_, String>(3)?,
                      "reg": r.get::<_, Option<f64>>(4)?, "lo": r.get::<_, Option<f64>>(5)?,
                      "hi": r.get::<_, Option<f64>>(6)?}))
        })?;
        for r in rows {
            land.push(r?);
        }
    }
    let mut scores = Vec::new();
    {
        let mut st = conn.prepare("SELECT snapshot_date, key, name, overall_score FROM clusters ORDER BY key, snapshot_date")?;
        let rows = st.query_map([], |r| {
            Ok(json!({"date": r.get::<_, String>(0)?, "key": r.get::<_, String>(1)?,
                      "name": r.get::<_, String>(2)?, "overall": r.get::<_, f64>(3)?}))
        })?;
        for r in rows {
            scores.push(r?);
        }
    }
    Ok(json!({"snapshots": snaps, "land": land, "cluster_scores": scores}))
}

pub fn report_md(conn: &Connection, date: NaiveDate) -> Result<String> {
    Ok(conn.query_row("SELECT report_md FROM snapshots WHERE snapshot_date = ?", [date.to_string()], |r| r.get(0))?)
}

// ---- run log ----

pub fn run_start(conn: &Connection, scheduled_for: Option<&str>, attempt: u32) -> Result<i64> {
    conn.execute(
        "INSERT INTO runs (scheduled_for, started_at, attempt, status) VALUES (?, datetime('now'), ?, 'running')",
        params![scheduled_for, attempt],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn run_finish(conn: &Connection, id: i64, status: &str, detail: &str) -> Result<()> {
    conn.execute(
        "UPDATE runs SET finished_at = datetime('now'), status = ?, detail = ? WHERE id = ?",
        params![status, detail, id],
    )?;
    Ok(())
}

/// Whether the scheduled slot already has a successful run, or used up its attempts.
pub fn slot_done(conn: &Connection, slot: &str, max_attempts: u32) -> Result<bool> {
    let (ok, tries): (i64, i64) = conn.query_row(
        "SELECT count(*) FILTER (WHERE status = 'ok'), count(*) FROM runs WHERE scheduled_for = ?",
        [slot],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(ok > 0 || tries >= max_attempts as i64)
}

pub fn slot_attempts(conn: &Connection, slot: &str) -> Result<u32> {
    let n: i64 = conn.query_row("SELECT count(*) FROM runs WHERE scheduled_for = ?", [slot], |r| r.get(0))?;
    Ok(n as u32)
}

/// Runs left as 'running' by a crash or reboot.
pub fn mark_interrupted(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE runs SET status = 'failed', finished_at = datetime('now'),
           detail = 'interrupted (service stopped or machine restarted)' WHERE status = 'running'",
        [],
    )?;
    Ok(())
}

pub fn recent_runs(conn: &Connection, n: u32) -> Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT id, coalesce(scheduled_for, 'manual'), started_at, coalesce(finished_at, '-'), attempt, status, detail
         FROM runs ORDER BY id DESC LIMIT ?",
    )?;
    let rows = st.query_map([n], |r| {
        Ok(format!(
            "#{} {} attempt {} started {} finished {} {}: {}",
            r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(4)?, r.get::<_, String>(2)?,
            r.get::<_, String>(3)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}
