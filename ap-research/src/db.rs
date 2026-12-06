//! SQLite history database. Every row carries the run and snapshot date it came from, and
//! rows are only ever appended: the current state of anything is its most recent row.

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY,
    snapshot TEXT NOT NULL,          -- run date, YYYY-MM-DD (IST)
    started_at TEXT NOT NULL,
    finished_at TEXT,
    status TEXT NOT NULL,            -- running | ok | partial | failed
    stages TEXT NOT NULL DEFAULT '{}', -- JSON: stage -> ok | error message
    trigger TEXT NOT NULL            -- schedule | manual | retry
);
CREATE TABLE IF NOT EXISTS changes (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS clusters (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, cluster_id TEXT NOT NULL,
    name TEXT NOT NULL, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS cluster_scores (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, cluster_id TEXT NOT NULL,
    total REAL, verdict TEXT, policy_risk_pct INTEGER, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS projects (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, project_id TEXT NOT NULL,
    name TEXT NOT NULL, cluster_id TEXT, district TEXT, sector TEXT, stage INTEGER,
    stage_date TEXT, status TEXT, amount_cr REAL, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS ladder_steps (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, project_id TEXT NOT NULL,
    step INTEGER NOT NULL, step_date TEXT, source_url TEXT
);
CREATE TABLE IF NOT EXISTS companies (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, company_id TEXT NOT NULL,
    name TEXT NOT NULL, listed INTEGER, ticker TEXT, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS infrastructure (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, infra_id TEXT NOT NULL,
    name TEXT NOT NULL, status TEXT, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS land_prices (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, area_id TEXT NOT NULL,
    cluster_id TEXT, land_type TEXT, govt_value REAL, market_price REAL, unit TEXT,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS ideas (
    run_id INTEGER NOT NULL, snapshot TEXT NOT NULL, asset_class TEXT, bucket TEXT,
    name TEXT NOT NULL, risk_pct INTEGER, confidence TEXT, data TEXT NOT NULL
);
-- MOUs are projects that have reached the MOU step (2) of the verification ladder.
CREATE VIEW IF NOT EXISTS mous AS
    SELECT p.* FROM projects p
    WHERE EXISTS (SELECT 1 FROM ladder_steps l
                  WHERE l.project_id = p.project_id AND l.run_id = p.run_id AND l.step = 2);
CREATE INDEX IF NOT EXISTS projects_id ON projects(project_id);
CREATE INDEX IF NOT EXISTS clusters_id ON clusters(cluster_id);
CREATE INDEX IF NOT EXISTS companies_id ON companies(company_id);
";

pub struct Db {
    conn: Connection,
}

pub struct RunRow {
    pub started_at: String,
    pub stages: Value,
}

fn s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn f(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        conn.execute_batch(SCHEMA)?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    /// Schema upgrades for databases created by earlier versions.
    fn migrate(&self) -> Result<()> {
        let has_idea_id: bool = self.conn.query_row(
            "SELECT count(*) FROM pragma_table_info('ideas') WHERE name = 'idea_id'",
            [],
            |r| r.get::<_, i64>(0),
        )? > 0;
        if !has_idea_id {
            self.conn.execute_batch("ALTER TABLE ideas ADD COLUMN idea_id TEXT;")?;
            // Give ideas saved before the watchlist existed a stable id.
            let rows: Vec<(i64, String)> = {
                let mut st = self.conn.prepare("SELECT rowid, data FROM ideas")?;
                st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
            };
            for (rowid, data) in rows {
                let v: Value = serde_json::from_str(&data).unwrap_or(json!({}));
                self.conn.execute("UPDATE ideas SET idea_id = ?1 WHERE rowid = ?2", params![idea_key(&v), rowid])?;
            }
        }
        self.conn.execute_batch("CREATE INDEX IF NOT EXISTS ideas_id ON ideas(idea_id);")?;
        Ok(())
    }

    // ------------------------------------------------------------------ runs

    pub fn start_run(&self, snapshot: &str, started_at: &str, trigger: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO runs (snapshot, started_at, status, trigger) VALUES (?1, ?2, 'running', ?3)",
            params![snapshot, started_at, trigger],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn finish_run(&self, id: i64, finished_at: &str, status: &str, stages: &Value) -> Result<()> {
        self.conn.execute(
            "UPDATE runs SET finished_at = ?1, status = ?2, stages = ?3 WHERE id = ?4",
            params![finished_at, status, stages.to_string(), id],
        )?;
        Ok(())
    }

    /// Marks runs still `running` that started before `cutoff` (crashed or killed) as failed.
    pub fn fail_stale_runs(&self, now: &str, cutoff: &str) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE runs SET status = 'failed', finished_at = ?1,
                 stages = json_set(stages, '$.interrupted', 'process stopped mid-run')
             WHERE status = 'running' AND started_at < ?2",
            params![now, cutoff],
        )?)
    }

    /// Projects saved in `run` whose ladder stage moved up compared with their previous row.
    pub fn progressed(&self, run: i64) -> Result<Vec<Value>> {
        self.json_rows(&format!(
            "SELECT json_object('id', p.project_id, 'name', p.name, 'to', p.stage,
                 'from', (SELECT q.stage FROM projects q WHERE q.project_id = p.project_id
                          AND q.run_id < p.run_id ORDER BY q.rowid DESC LIMIT 1))
             FROM projects p
             WHERE p.rowid IN (SELECT max(rowid) FROM projects WHERE run_id = {run} GROUP BY project_id)"
        ))
        .map(|rows| {
            rows.into_iter()
                .filter(|r| matches!((r["from"].as_i64(), r["to"].as_i64()), (Some(a), Some(b)) if b > a))
                .collect()
        })
    }

    pub fn runs_since(&self, started_after: &str) -> Result<Vec<RunRow>> {
        let mut st = self.conn.prepare(
            "SELECT started_at, stages FROM runs WHERE started_at >= ?1 ORDER BY id",
        )?;
        let rows = st.query_map(params![started_after], |r| {
            Ok(RunRow {
                started_at: r.get(0)?,
                stages: serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(json!({})),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn is_running(&self) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM runs WHERE status = 'running' LIMIT 1", [], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Snapshot date of the last run that completed the discovery stage.
    pub fn last_discovery(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT max(snapshot) FROM runs WHERE json_extract(stages, '$.discover') = 'ok'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }

    pub fn all_runs(&self) -> Result<Vec<Value>> {
        self.json_rows(
            "SELECT json_object('id', id, 'snapshot', snapshot, 'started_at', started_at,
                 'finished_at', finished_at, 'status', status, 'trigger', trigger,
                 'stages', json(stages)) FROM runs ORDER BY id",
        )
    }

    // ------------------------------------------------------------------ writes

    pub fn add_change(&self, run: i64, snap: &str, v: &Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO changes (run_id, snapshot, data) VALUES (?1, ?2, ?3)",
            params![run, snap, v.to_string()],
        )?;
        Ok(())
    }

    pub fn add_cluster(&self, run: i64, snap: &str, v: &Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO clusters (run_id, snapshot, cluster_id, name, data) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![run, snap, s(v, "id"), s(v, "name"), v.to_string()],
        )?;
        Ok(())
    }

    pub fn add_score(&self, run: i64, snap: &str, cluster_id: &str, v: &Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO cluster_scores (run_id, snapshot, cluster_id, total, verdict, policy_risk_pct, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                run, snap, cluster_id, f(v, "total"), s(v, "verdict"),
                v.get("policy_continuity_risk_pct").and_then(Value::as_i64), v.to_string()
            ],
        )?;
        Ok(())
    }

    pub fn add_project(&self, run: i64, snap: &str, v: &Value) -> Result<()> {
        let id = s(v, "id");
        self.conn.execute(
            "INSERT INTO projects (run_id, snapshot, project_id, name, cluster_id, district, sector,
                 stage, stage_date, status, amount_cr, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                run, snap, id, s(v, "name"), s(v, "cluster_id"), s(v, "district"), s(v, "sector"),
                v.get("stage").and_then(Value::as_i64), s(v, "stage_date"), s(v, "status"),
                f(v, "amount_cr"), v.to_string()
            ],
        )?;
        for step in v.get("ladder").and_then(Value::as_array).into_iter().flatten() {
            self.conn.execute(
                "INSERT INTO ladder_steps (run_id, snapshot, project_id, step, step_date, source_url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    run, snap, id, step.get("step").and_then(Value::as_i64),
                    s(step, "date"), s(step, "source_url")
                ],
            )?;
        }
        Ok(())
    }

    pub fn add_company(&self, run: i64, snap: &str, v: &Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO companies (run_id, snapshot, company_id, name, listed, ticker, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                run, snap, s(v, "id"), s(v, "name"),
                v.get("listed").and_then(Value::as_bool), s(v, "ticker"), v.to_string()
            ],
        )?;
        Ok(())
    }

    pub fn add_infra(&self, run: i64, snap: &str, v: &Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO infrastructure (run_id, snapshot, infra_id, name, status, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![run, snap, s(v, "id"), s(v, "name"), s(v, "status"), v.to_string()],
        )?;
        Ok(())
    }

    pub fn add_land(&self, run: i64, snap: &str, cluster_id: &str, v: &Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO land_prices (run_id, snapshot, area_id, cluster_id, land_type, govt_value,
                 market_price, unit, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                run, snap, s(v, "id"), cluster_id, s(v, "land_type"), f(v, "govt_value"),
                f(v, "market_price"), s(v, "unit"), v.to_string()
            ],
        )?;
        Ok(())
    }

    pub fn add_idea(&self, run: i64, snap: &str, v: &Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO ideas (run_id, snapshot, asset_class, bucket, name, risk_pct, confidence, data, idea_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                run, snap, s(v, "asset_class"), s(v, "bucket"), s(v, "name"),
                v.get("risk_pct").and_then(Value::as_i64), s(v, "confidence"), v.to_string(), idea_key(v)
            ],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------------ reads

    fn json_rows(&self, sql: &str) -> Result<Vec<Value>> {
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    /// Latest row per entity, with `snapshot` and `first_seen` added.
    fn latest(&self, table: &str, key: &str) -> Result<Vec<Value>> {
        self.json_rows(&format!(
            "SELECT json_set(t.data, '$.snapshot', t.snapshot, '$.first_seen',
                 (SELECT min(snapshot) FROM {table} x WHERE x.{key} = t.{key}))
             FROM {table} t
             WHERE t.rowid IN (SELECT max(rowid) FROM {table} GROUP BY {key})
             ORDER BY t.{key}"
        ))
    }

    pub fn latest_clusters(&self) -> Result<Vec<Value>> {
        self.latest("clusters", "cluster_id")
    }
    pub fn latest_projects(&self) -> Result<Vec<Value>> {
        self.latest("projects", "project_id")
    }
    pub fn latest_companies(&self) -> Result<Vec<Value>> {
        self.latest("companies", "company_id")
    }
    pub fn latest_infra(&self) -> Result<Vec<Value>> {
        self.latest("infrastructure", "infra_id")
    }

    pub fn latest_scores(&self) -> Result<Vec<Value>> {
        self.json_rows(
            "SELECT json_set(data, '$.cluster_id', cluster_id, '$.snapshot', snapshot)
             FROM cluster_scores WHERE rowid IN (SELECT max(rowid) FROM cluster_scores GROUP BY cluster_id)",
        )
    }

    pub fn score_history(&self) -> Result<Vec<Value>> {
        self.json_rows(
            "SELECT json_object('cluster_id', cluster_id, 'snapshot', snapshot, 'total', total,
                 'verdict', verdict) FROM cluster_scores ORDER BY snapshot",
        )
    }

    /// Every land price row, for trend charts.
    pub fn land_history(&self) -> Result<Vec<Value>> {
        self.json_rows(
            "SELECT json_set(data, '$.snapshot', snapshot, '$.cluster_id', cluster_id)
             FROM land_prices ORDER BY snapshot",
        )
    }

    /// Ideas from the most recent run that produced any.
    /// The running watchlist: the latest review of every idea ever raised, with when it was
    /// first added, when it was last reviewed, and its risk/bucket history.
    pub fn watchlist(&self) -> Result<Vec<Value>> {
        let mut list = self.json_rows(
            "SELECT json_set(t.data, '$.id', t.idea_id, '$.snapshot', t.snapshot, '$.run_id', t.run_id,
                 '$.first_seen', (SELECT min(snapshot) FROM ideas x WHERE x.idea_id = t.idea_id))
             FROM ideas t
             WHERE t.rowid IN (SELECT max(rowid) FROM ideas GROUP BY idea_id)
             ORDER BY t.bucket, t.risk_pct",
        )?;
        for item in &mut list {
            let id = item["id"].as_str().unwrap_or("").to_string();
            let mut st = self.conn.prepare(
                "SELECT json_object('snapshot', snapshot, 'run_id', run_id, 'risk_pct', risk_pct,
                     'bucket', bucket, 'confidence', confidence,
                     'review', json_extract(data, '$.review'))
                 FROM ideas WHERE idea_id = ?1 ORDER BY rowid",
            )?;
            let history: Vec<Value> = st
                .query_map(params![id], |r| r.get::<_, String>(0))?
                .filter_map(|r| r.ok().and_then(|s| serde_json::from_str(&s).ok()))
                .collect();
            item["history"] = Value::Array(history);
        }
        Ok(list)
    }

    /// Ideas reviewed in one run (for the weekly email's "watchlist changes").
    pub fn ideas_for_run(&self, run: i64) -> Result<Vec<Value>> {
        self.json_rows(&format!(
            "SELECT json_set(data, '$.id', idea_id) FROM ideas WHERE run_id = {run} ORDER BY bucket, risk_pct"
        ))
    }

    pub fn changes_for_run(&self, run: i64) -> Result<Vec<Value>> {
        self.json_rows(&format!(
            "SELECT json_set(data, '$.snapshot', snapshot) FROM changes WHERE run_id = {run}"
        ))
    }

    pub fn recent_changes(&self, limit: usize) -> Result<Vec<Value>> {
        self.json_rows(&format!(
            "SELECT json_set(data, '$.snapshot', snapshot) FROM changes ORDER BY rowid DESC LIMIT {limit}"
        ))
    }

    /// Per snapshot: how many projects (as known at that snapshot) sit at each ladder stage,
    /// and how many are stalled. Used for funnel and stalled-over-time charts.
    pub fn stage_history(&self) -> Result<Vec<Value>> {
        let snaps: Vec<String> = {
            let mut st = self.conn.prepare("SELECT DISTINCT snapshot FROM projects ORDER BY snapshot")?;
            st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let mut out = Vec::new();
        for snap in snaps {
            let rows = self.json_rows(&format!(
                "SELECT json_object('stage', stage, 'stage_date', stage_date, 'status', status)
                 FROM projects WHERE rowid IN (
                     SELECT max(rowid) FROM projects WHERE snapshot <= '{snap}' GROUP BY project_id)"
            ))?;
            out.push(json!({ "snapshot": snap, "projects": rows }));
        }
        Ok(out)
    }

    /// Most recent snapshot in which each cluster was deep-dived (scored).
    pub fn last_deep_dive(&self, cluster_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT max(snapshot) FROM cluster_scores WHERE cluster_id = ?1",
                params![cluster_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }
}

/// Stable watchlist id for an idea: its own `id` if given, else the ticker for listed
/// instruments (first word of `instrument`), else its name.
pub fn idea_key(v: &Value) -> String {
    let slug = |x: &str| {
        let mut out = String::new();
        for c in x.trim().to_lowercase().chars() {
            if c.is_ascii_alphanumeric() {
                out.push(c);
            } else if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
        }
        out.trim_end_matches('-').chars().take(60).collect::<String>().trim_end_matches('-').to_string()
    };
    if let Some(id) = v.get("id").and_then(Value::as_str).map(slug).filter(|s| !s.is_empty()) {
        return id;
    }
    let class = v.get("asset_class").and_then(Value::as_str).unwrap_or("");
    let instrument = v.get("instrument").and_then(Value::as_str).unwrap_or("");
    if matches!(class, "stock" | "invit_reit") {
        if let Some(t) = instrument.split_whitespace().next().map(slug).filter(|s| !s.is_empty()) {
            return t;
        }
    }
    slug(v.get("name").and_then(Value::as_str).unwrap_or("idea"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idea_keys() {
        assert_eq!(idea_key(&json!({"id": "JSW Steel"})), "jsw-steel");
        assert_eq!(idea_key(&json!({"asset_class": "stock", "instrument": "BPCL (NSE+BSE)", "name": "x"})), "bpcl");
        assert_eq!(idea_key(&json!({"asset_class": "real_estate", "instrument": "plots", "name": "Penukonda plots"})), "penukonda-plots");
    }

    #[test]
    fn watchlist_keeps_old_ideas_and_tracks_history() {
        let db = Db { conn: Connection::open_in_memory().unwrap() };
        db.conn.execute_batch(SCHEMA).unwrap();
        db.migrate().unwrap();
        let idea = |id: &str, risk: i64, review: &str| json!({"id": id, "asset_class": "stock", "bucket": "steady",
            "name": id, "instrument": id, "risk_pct": risk, "confidence": "medium", "review": review});
        db.add_idea(1, "2026-12-06", &idea("bpcl", 40, "new")).unwrap();
        db.add_idea(1, "2026-12-06", &idea("sify", 65, "new")).unwrap();
        db.add_idea(2, "2026-12-13", &idea("bpcl", 30, "upgraded")).unwrap();
        let w = db.watchlist().unwrap();
        assert_eq!(w.len(), 2, "sify stays on the watchlist although run 2 did not mention it");
        let bpcl = w.iter().find(|i| i["id"] == "bpcl").unwrap();
        assert_eq!(bpcl["risk_pct"], 30);
        assert_eq!(bpcl["first_seen"], "2026-12-06");
        assert_eq!(bpcl["history"].as_array().unwrap().len(), 2);
        assert_eq!(db.ideas_for_run(2).unwrap().len(), 1);
    }
}
