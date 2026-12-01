//! One weekly run: research → check → store → dashboard → report → Telegram.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use chrono::{Datelike, Duration, NaiveDate};

use crate::{analysis, claude, config::Config, dashboard, db, model, telegram};

const PROMPT: &str = include_str!("prompt.md");
/// How many times Claude is asked to fix a research.json that fails the checks.
const REPAIR_ROUNDS: usize = 2;

#[derive(Default, Debug)]
pub struct Options {
    pub slot: Option<String>,
    pub attempt: u32,
    /// Skip the research and use this research.json (and report.md beside it, if any).
    pub research_from: Option<PathBuf>,
    pub no_telegram: bool,
    /// If this date is already stored (e.g. Telegram failed last attempt), only publish it again.
    pub resume_stored: bool,
    pub date: Option<NaiveDate>,
}

pub fn run(cfg: &Config, opts: &Options) -> Result<String> {
    let _lock = Lock::take(&cfg.home.join("run.lock"))?;
    let conn = db::open(&cfg.db_path)?;
    let run_id = db::run_start(&conn, opts.slot.as_deref(), opts.attempt.max(1))?;
    let result = run_inner(cfg, opts);
    let (status, detail) = match &result {
        Ok(m) => ("ok", m.clone()),
        Err(e) => ("failed", format!("{e:#}")),
    };
    db::run_finish(&conn, run_id, status, &detail.chars().take(2000).collect::<String>())?;
    result
}

fn run_inner(cfg: &Config, opts: &Options) -> Result<String> {
    let mut conn = db::open(&cfg.db_path)?;
    let today = opts.date.unwrap_or_else(|| crate::ist_now().date_naive());
    let week_ending = today - Duration::days(today.weekday().num_days_from_sunday() as i64);
    fs::create_dir_all(cfg.logs_dir())?;

    if db::snapshot_exists(&conn, today)? {
        if !opts.resume_stored {
            bail!("research for {today} is already stored. Use `run-now --publish-only` to rebuild and resend it");
        }
        log!("research for {today} is already stored; publishing it again");
        return publish(cfg, &conn, today, opts);
    }

    let prev = db::previous(&conn, Some(today))?;
    let (research, raw, report) = match &opts.research_from {
        Some(file) => {
            let raw = fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
            let report = fs::read_to_string(file.with_file_name("report.md"))
                .unwrap_or_else(|_| "_No narrative report was supplied for this run._\n".into());
            let r = model::parse(&raw).map_err(anyhow::Error::msg)?;
            let errs = model::validate(&r);
            if !errs.is_empty() {
                bail!("{} problems in {}:\n- {}", errs.len(), file.display(), errs.join("\n- "));
            }
            (r, raw, report)
        }
        None => research(cfg, &conn, today, week_ending, prev.as_ref(), opts.attempt.max(1))?,
    };

    let flags = analysis::compute_flags(today, &research, prev.as_ref().map(|(_, r)| r));
    let period = period_label(prev.as_ref().map(|(d, _)| *d), today);
    let report_md = compose_report(cfg, &period, &report, &flags);
    db::import(&mut conn, today, &research, &raw, &report_md, &flags)?;
    log!("stored snapshot {today}: {} projects, {} companies, {} clusters, {} flags",
         research.projects.len(), research.companies.len(), research.clusters.len(), flags.len());

    // Keep the exact files of this run next to the database.
    let archive = cfg.archive_dir().join(today.to_string());
    fs::create_dir_all(&archive)?;
    fs::write(archive.join("research.json"), &raw)?;
    fs::write(archive.join("report.md"), &report)?;

    publish(cfg, &conn, today, opts)
}

/// Dashboard, Markdown report for the Flask page, and Telegram.
fn publish(cfg: &Config, conn: &rusqlite::Connection, date: NaiveDate, opts: &Options) -> Result<String> {
    let path = dashboard::write(conn, &cfg.dashboards_dir(), date)?;
    log!("dashboard written to {}", path.display());

    if let Some(dir) = &cfg.report_dir {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let file = dir.join(format!("{date}.md"));
        fs::write(&file, db::report_md(conn, date)?).with_context(|| format!("writing {}", file.display()))?;
        log!("report written to {}", file.display());
    }

    let (_, research) = db::previous(conn, date.succ_opt())?.context("snapshot vanished")?;
    let flags = db::flags_for(conn, date)?;
    let msg = telegram::summary(&research, &flags, cfg.dashboard_url.as_deref());
    match (&cfg.telegram, opts.no_telegram) {
        (Some(t), false) => {
            telegram::send(t, &msg)?;
            log!("Telegram summary sent");
        }
        (None, false) => log!("Telegram is not configured; summary not sent"),
        (_, true) => {
            let preview = cfg.logs_dir().join(format!("{date}-telegram-preview.html"));
            fs::write(&preview, &msg)?;
            log!("Telegram skipped (--no-telegram); preview saved to {}", preview.display());
        }
    }
    Ok(format!(
        "{date}: {} projects, {} flags, {} ideas; dashboard {}",
        research.projects.len(), flags.len(), research.ideas.len(), path.display()
    ))
}

/// Prepares ./work, runs Claude, and has it fix the file until it passes the checks.
fn research(
    cfg: &Config,
    conn: &rusqlite::Connection,
    today: NaiveDate,
    week_ending: NaiveDate,
    prev: Option<&(NaiveDate, model::Research)>,
    attempt: u32,
) -> Result<(model::Research, String, String)> {
    if !cfg.skill_file().is_file() {
        bail!("skill not found at {} (run deploy/install.sh, or copy .claude/ into {})",
              cfg.skill_file().display(), cfg.run_dir().display());
    }
    let work = cfg.work_dir();
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;

    let mut start = prev.map(|(_, r)| r.clone()).unwrap_or_default();
    start.week_ending = week_ending.to_string();
    start.top_changes.clear();
    fs::write(work.join("research.json"), serde_json::to_string_pretty(&start)?)?;
    let prev_flags = match prev {
        Some((d, _)) => db::flags_for(conn, *d)?,
        None => vec![],
    };
    fs::write(work.join("previous_flags.json"), serde_json::to_string_pretty(&prev_flags)?)?;
    fs::write(work.join("report.md"), "")?;

    let (previous_line, research_line, period) = match prev {
        Some((d, _)) => (
            format!("The last stored snapshot is from {d}."),
            "It already holds the last snapshot, with week_ending updated and top_changes emptied.".to_string(),
            format!("since {d}"),
        ),
        None => (
            "There is no earlier snapshot: this is the first run, so build the initial picture.".to_string(),
            "It is empty apart from week_ending.".to_string(),
            "in the last 12 months (first run), plus anything older that is still in progress".to_string(),
        ),
    };
    let prompt = PROMPT
        .replace("{today}", &today.to_string())
        .replace("{week_ending}", &week_ending.to_string())
        .replace("{previous_line}", &previous_line)
        .replace("{research_line}", &research_line)
        .replace("{period}", &period);

    let stem = |part: &str| cfg.logs_dir().join(format!("{today}-a{attempt}-{part}"));
    let out = claude::run(cfg, &prompt, None, &stem("research"))?;
    log!("Claude: {} (cost {:?} USD)", out.result.lines().last().unwrap_or(""), out.cost_usd);
    let session = out.session_id;

    for round in 0..=REPAIR_ROUNDS {
        let raw = fs::read_to_string(work.join("research.json")).context("work/research.json is missing")?;
        let errs = match model::parse(&raw) {
            Ok(r) => {
                let errs = model::validate(&r);
                if errs.is_empty() {
                    let report = fs::read_to_string(work.join("report.md")).unwrap_or_default();
                    if report.trim().is_empty() {
                        vec!["work/report.md is empty: write the narrative report".to_string()]
                    } else {
                        return Ok((r, raw, report));
                    }
                } else {
                    errs
                }
            }
            Err(e) => vec![e],
        };
        log!("research.json check found {} problems (round {round})", errs.len());
        if round == REPAIR_ROUNDS || session.is_none() {
            bail!("research.json still fails the checks:\n- {}", errs.iter().take(30).cloned().collect::<Vec<_>>().join("\n- "));
        }
        let fix = format!(
            "The service checked work/research.json and work/report.md and found these problems:\n- {}\n\n\
             Fix them in place. Do not delete valid items to make errors go away: if a source cannot \
             be found, set the number to null or remove only the unsupported claim. Reply DONE when fixed.",
            errs.iter().take(60).cloned().collect::<Vec<_>>().join("\n- ")
        );
        claude::run(cfg, &fix, session.as_deref(), &stem(&format!("fix{}", round + 1)))?;
    }
    unreachable!()
}

fn period_label(prev: Option<NaiveDate>, today: NaiveDate) -> String {
    let from = prev.unwrap_or(today - Duration::days(7));
    format!("{} to {}", from.format("%d %b %Y"), today.format("%d %b %Y"))
}

/// The Markdown copy (stored in the database and shown on the Flask /ap-reports page).
fn compose_report(cfg: &Config, period: &str, body: &str, flags: &[analysis::Flag]) -> String {
    let mut s = format!("# Andhra Pradesh investment report\n\n_{period}_\n\n> {}\n\n", telegram::DISCLAIMER);
    if let Some(u) = &cfg.dashboard_url {
        s.push_str(&format!("**Interactive dashboard:** [{u}]({u})\n\n"));
    }
    if !flags.is_empty() {
        s.push_str("## Flags computed by the service\n\n");
        for f in flags {
            s.push_str(&format!("- **{}**: {}\n", f.flag, f.detail.replace('\n', " ")));
        }
        s.push('\n');
    }
    // Drop a leading H1 if Claude added one anyway.
    let body = body.trim_start();
    let body = if body.starts_with("# ") { body.split_once('\n').map(|x| x.1).unwrap_or("") } else { body };
    s.push_str(body.trim());
    s.push('\n');
    s
}

/// Stops a manual run and the scheduled run from overlapping.
struct Lock(PathBuf);

impl Lock {
    fn take(path: &Path) -> Result<Self> {
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        if let Ok(pid) = fs::read_to_string(path) {
            let alive = Path::new(&format!("/proc/{}", pid.trim())).exists();
            if alive && pid.trim() != std::process::id().to_string() {
                bail!("another run is in progress (pid {}); wait for it to finish", pid.trim());
            }
            let _ = fs::remove_file(path);
        }
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(path)
            .context("another run started at the same moment")?;
        std::io::Write::write_all(&mut f, std::process::id().to_string().as_bytes())?;
        Ok(Self(path.to_path_buf()))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
