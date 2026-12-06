//! One weekly run: the research stages in order, then the dashboard and the email.

use anyhow::{Result, bail};
use chrono::{Duration, Utc};
use serde_json::{Map, Value};

use crate::{config::Config, dashboard, db::Db, email, research, time};

pub async fn run(cfg: &Config, stages: &[&str], trigger: &str, send_email: bool) -> Result<String> {
    let db = Db::open(&cfg.db_path)?;
    if db.is_running()? {
        bail!("a run is already in progress");
    }
    let snap = time::today_ist();
    let from = db.last_discovery()?.unwrap_or_else(|| {
        (time::now_ist().date_naive() - Duration::days(7)).format("%Y-%m-%d").to_string()
    });
    let run = db.start_run(&snap, &time::stamp(Utc::now()), trigger)?;
    eprintln!("run {run}: stages {stages:?}, period {from} to {snap}");

    let mut results = Map::new();
    for stage in stages {
        eprintln!("run {run}: stage {stage} started");
        let r = match *stage {
            "discover" => research::discover(cfg, &db, run, &snap, &from).await,
            "clusters" => research::clusters(cfg, &db, run, &snap).await,
            "ideas" => research::ideas(cfg, &db, run, &snap).await,
            other => Err(anyhow::anyhow!("unknown stage {other}")),
        };
        match r {
            Ok(msg) => {
                eprintln!("run {run}: stage {stage} ok: {msg}");
                results.insert((*stage).into(), "ok".into());
                results.insert(format!("{stage}_detail"), msg.into());
            }
            Err(e) => {
                eprintln!("run {run}: stage {stage} FAILED: {e:#}");
                results.insert((*stage).into(), Value::String(format!("error: {e:#}")));
            }
        }
    }
    let ok = stages.iter().filter(|s| results.get(**s).and_then(Value::as_str) == Some("ok")).count();
    let status = match ok {
        n if n == stages.len() => "ok",
        0 => "failed",
        _ => "partial",
    };
    db.finish_run(run, &time::stamp(Utc::now()), status, &Value::Object(results))?;
    eprintln!("run {run}: {status}");

    if let Err(e) = dashboard::build(cfg, &db) {
        eprintln!("run {run}: dashboard build failed: {e:#}");
    }
    if send_email && ok > 0 {
        match &cfg.smtp {
            Some(smtp) => match email::send_summary(cfg, smtp, &db, run).await {
                Ok(()) => eprintln!("run {run}: summary emailed"),
                Err(e) => eprintln!("run {run}: email failed: {e:#}"),
            },
            None => eprintln!("run {run}: SMTP not configured, no email"),
        }
    }
    Ok(status.into())
}
