//! ap-research: always-on Andhra Pradesh investment research service.
//!
//!   ap-research serve                 dashboard server + weekly scheduler (systemd runs this)
//!   ap-research run [STAGE...]        run now (all stages, or e.g. `run discover`); emails the summary
//!   ap-research run --no-email ...    same, without the email
//!   ap-research dashboard             rebuild the dashboard from the database
//!   ap-research summary               print the latest run's email summary (HTML)

mod config;
mod dashboard;
mod db;
mod email;
mod research;
mod runner;
mod schedule;
mod time;
mod web;

use anyhow::{Result, bail};

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let cfg = config::Config::from_env()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str).unwrap_or("serve") {
        "serve" => {
            let db = db::Db::open(&cfg.db_path)?;
            dashboard::build(&cfg, &db)?;
            drop(db);
            tokio::select! {
                r = web::serve(&cfg) => r?,
                _ = schedule::run_forever(&cfg) => {}
                _ = tokio::signal::ctrl_c() => eprintln!("stopping"),
            }
        }
        "run" => {
            let send_email = !args.iter().any(|a| a == "--no-email");
            let mut stages: Vec<&str> = args[1..].iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
            if stages.is_empty() {
                stages = research::STAGES.to_vec();
            }
            if let Some(bad) = stages.iter().find(|s| !research::STAGES.contains(s)) {
                bail!("unknown stage {bad}; stages are {:?}", research::STAGES);
            }
            let status = runner::run(&cfg, &stages, "manual", send_email).await?;
            println!("run finished: {status}");
        }
        "dashboard" => {
            dashboard::build(&cfg, &db::Db::open(&cfg.db_path)?)?;
            println!("wrote {}", cfg.www_dir.join("index.html").display());
        }
        "summary" => {
            let db = db::Db::open(&cfg.db_path)?;
            let run = db.all_runs()?.last().and_then(|r| r["id"].as_i64()).unwrap_or(0);
            println!("{}", email::summary_html(&cfg, &db, run)?);
        }
        other => bail!("unknown command {other}; use serve, run, dashboard or summary"),
    }
    Ok(())
}
