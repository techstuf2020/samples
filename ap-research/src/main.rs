//! ap-research: weekly Andhra Pradesh investment research agent.
//!
//! Always-on service (systemd) that, every Sunday at 07:00 IST, runs Claude Code headless with
//! the ap-investment-research skill, checks and stores the results in SQLite (append-only
//! history), rebuilds the dashboard, writes a Markdown report and sends a Telegram summary.
//! It also serves the dashboard over HTTP with a password.

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => {
        eprintln!("{} {}", $crate::ist_now().format("%Y-%m-%d %H:%M:%S IST"), format!($($t)*))
    };
}

mod analysis;
mod claude;
mod config;
mod dashboard;
mod db;
mod job;
mod model;
mod schedule;
mod server;
mod telegram;

use std::{env, path::PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, FixedOffset, Utc};

pub fn ist_now() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&schedule::ist())
}

const HELP: &str = "\
ap-research: weekly Andhra Pradesh investment research agent

USAGE:
  ap-research serve                 Run the service: weekly schedule + dashboard server (systemd uses this)
  ap-research run-now [options]     Run the weekly job once, now
      --no-telegram                 Don't send; save a preview of the message in logs/
      --from-file <research.json>   Skip the Claude research and load this file (report.md beside it is used too)
      --publish-only                Rebuild the dashboard/report and resend Telegram for today's stored run
      --date YYYY-MM-DD             Store under this date instead of today (IST)
  ap-research validate <research.json>   Check a file against the format, without storing it
  ap-research dashboard [YYYY-MM-DD]     Rebuild a week's dashboard (default: latest)
  ap-research telegram-test         Send a test message to the configured chat
  ap-research status                Latest snapshot, next scheduled run, recent runs
  ap-research check                 Check settings, Claude Code, the skill and the database

Settings come from environment variables; see deploy/ap-research.env.example.";

fn main() {
    if let Err(e) = real_main() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn real_main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    if matches!(cmd, "help" | "-h" | "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let cfg = config::Config::from_env()?;
    match cmd {
        "serve" => serve(cfg),
        "run-now" => {
            let mut opts = job::Options { attempt: 1, ..Default::default() };
            let mut it = args.iter().skip(1);
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--no-telegram" => opts.no_telegram = true,
                    "--publish-only" => opts.resume_stored = true,
                    "--from-file" => opts.research_from = Some(PathBuf::from(it.next().context("--from-file needs a path")?)),
                    "--date" => opts.date = Some(model::date(it.next().context("--date needs YYYY-MM-DD")?).context("bad --date")?),
                    other => bail!("unknown option {other}\n\n{HELP}"),
                }
            }
            let msg = job::run(&cfg, &opts)?;
            println!("{msg}");
            Ok(())
        }
        "validate" => {
            let file = args.get(1).context("validate needs a path")?;
            let r = model::parse(&std::fs::read_to_string(file)?).map_err(anyhow::Error::msg)?;
            let errs = model::validate(&r);
            if errs.is_empty() {
                println!("OK: {} projects, {} companies, {} clusters, {} infrastructure, {} land, {} ideas",
                         r.projects.len(), r.companies.len(), r.clusters.len(), r.infrastructure.len(), r.land.len(), r.ideas.len());
                Ok(())
            } else {
                bail!("{} problems:\n- {}", errs.len(), errs.join("\n- "))
            }
        }
        "dashboard" => {
            let conn = db::open(&cfg.db_path)?;
            let date = match args.get(1) {
                Some(d) => model::date(d).context("date must be YYYY-MM-DD")?,
                None => db::latest_date(&conn)?.context("no research stored yet")?,
            };
            println!("{}", dashboard::write(&conn, &cfg.dashboards_dir(), date)?.display());
            Ok(())
        }
        "telegram-test" => {
            let t = cfg.telegram.as_ref().context("TELEGRAM_BOT_TOKEN and TELEGRAM_CHAT_ID are not set")?;
            telegram::send_plain(t, "AP research bot: test message. Weekly summaries will arrive here.")?;
            println!("sent");
            Ok(())
        }
        "status" => status(&cfg),
        "check" => check(&cfg),
        other => bail!("unknown command {other}\n\n{HELP}"),
    }
}

fn serve(cfg: config::Config) -> Result<()> {
    let conn = db::open(&cfg.db_path)?;
    db::mark_interrupted(&conn)?;
    drop(conn);
    let next = schedule::next_slot(ist_now(), cfg.schedule_day, cfg.schedule_time);
    log!("ap-research started; weekly run {} {} IST, next {}", cfg.schedule_day, cfg.schedule_time.format("%H:%M"),
         schedule::slot_id(next));
    let sched_cfg = cfg.clone();
    std::thread::Builder::new().name("scheduler".into()).spawn(move || schedule::run_forever(sched_cfg))?;
    server::serve(&cfg)
}

fn status(cfg: &config::Config) -> Result<()> {
    let conn = db::open(&cfg.db_path)?;
    println!("database:        {}", cfg.db_path.display());
    println!("latest snapshot: {}", db::latest_date(&conn)?.map(|d| d.to_string()).unwrap_or("none yet".into()));
    let now = ist_now();
    let last = schedule::last_slot(now, cfg.schedule_day, cfg.schedule_time);
    println!("last slot:       {} ({})", schedule::slot_id(last),
             if db::slot_done(&conn, &schedule::slot_id(last), cfg.max_attempts)? { "done" } else { "not done" });
    println!("next slot:       {}", schedule::slot_id(schedule::next_slot(now, cfg.schedule_day, cfg.schedule_time)));
    println!("recent runs:");
    for r in db::recent_runs(&conn, 10)? {
        println!("  {r}");
    }
    Ok(())
}

fn check(cfg: &config::Config) -> Result<()> {
    let mut bad = 0;
    let mut line = |ok: bool, what: String| {
        println!("[{}] {what}", if ok { " ok " } else { "FAIL" });
        if !ok {
            bad += 1;
        }
    };
    line(cfg.skill_file().is_file(), format!("skill file {}", cfg.skill_file().display()));
    let claude = std::process::Command::new(&cfg.claude_bin).arg("--version").output();
    line(claude.as_ref().is_ok_and(|o| o.status.success()),
         format!("Claude Code ({}): {}", cfg.claude_bin,
                 claude.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|e| e.to_string())));
    line(env::var("CLAUDE_CODE_OAUTH_TOKEN").is_ok_and(|v| !v.is_empty()) || env::var("ANTHROPIC_API_KEY").is_ok_and(|v| !v.is_empty())
             || dirs_home().join(".claude/.credentials.json").exists(),
         "Claude sign-in (CLAUDE_CODE_OAUTH_TOKEN, or a logged-in claude)".into());
    line(db::open(&cfg.db_path).is_ok(), format!("database {}", cfg.db_path.display()));
    line(cfg.telegram.is_some(), "Telegram bot token and chat id set".into());
    line(cfg.dashboard_password.as_ref().is_some_and(|p| p.len() >= 12), "DASHBOARD_PASSWORD set (12+ characters)".into());
    line(cfg.dashboard_url.is_some(), format!("DASHBOARD_URL set ({})", cfg.dashboard_url.as_deref().unwrap_or("-")));
    match &cfg.report_dir {
        Some(d) => line(d.is_dir(), format!("REPORT_DIR {} (Markdown copy for the Flask /ap-reports page)", d.display())),
        None => println!("[ -- ] REPORT_DIR not set (no Markdown copy for the Flask page)"),
    }
    println!("[ -- ] schedule: every {} at {} IST; dashboard on {}", cfg.schedule_day,
             cfg.schedule_time.format("%H:%M"), cfg.dashboard_addr);
    if bad > 0 {
        bail!("{bad} checks failed");
    }
    Ok(())
}

fn dirs_home() -> PathBuf {
    env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("/root"))
}
