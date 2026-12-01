//! Settings come from environment variables (on the server: /etc/ap-research.env,
//! loaded by systemd). Secrets are never written to code or logs.

use std::{env, path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail};
use chrono::{NaiveTime, Weekday};

#[derive(Clone, Debug)]
pub struct Telegram {
    pub token: String,
    pub chat_id: String,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Everything the service owns lives here (default /opt/ap-research).
    pub home: PathBuf,
    pub db_path: PathBuf,
    pub claude_bin: String,
    pub claude_model: Option<String>,
    pub claude_timeout: Duration,
    pub telegram: Option<Telegram>,
    pub dashboard_addr: String,
    pub dashboard_user: String,
    pub dashboard_password: Option<String>,
    /// Link put in the Telegram message, e.g. http://203.0.113.10:8090/
    pub dashboard_url: Option<String>,
    /// Markdown copy of each report for the Flask /ap-reports page.
    pub report_dir: Option<PathBuf>,
    pub schedule_day: Weekday,
    pub schedule_time: NaiveTime,
    pub max_attempts: u32,
    pub retry_delays: Vec<Duration>,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let home = PathBuf::from(var("AP_HOME").unwrap_or_else(|| "/opt/ap-research".into()));
        let db_path = var("AP_DB").map(PathBuf::from).unwrap_or_else(|| home.join("data/ap-research.db"));
        let telegram = match (var("TELEGRAM_BOT_TOKEN"), var("TELEGRAM_CHAT_ID")) {
            (Some(token), Some(chat_id)) => Some(Telegram { token, chat_id }),
            (None, None) => None,
            _ => bail!("set both TELEGRAM_BOT_TOKEN and TELEGRAM_CHAT_ID, or neither"),
        };
        let (schedule_day, schedule_time) = parse_schedule(&var("SCHEDULE").unwrap_or_else(|| "Sun 07:00".into()))?;
        let retry_delays = var("RETRY_MINUTES")
            .unwrap_or_else(|| "20,60".into())
            .split(',')
            .map(|m| m.trim().parse::<u64>().map(|m| Duration::from_secs(m * 60)))
            .collect::<Result<Vec<_>, _>>()
            .context("RETRY_MINUTES must be comma-separated minutes, e.g. 20,60")?;
        Ok(Self {
            db_path,
            claude_bin: var("CLAUDE_BIN").unwrap_or_else(|| "claude".into()),
            claude_model: var("CLAUDE_MODEL"),
            claude_timeout: Duration::from_secs(
                var("CLAUDE_TIMEOUT_MIN").map(|v| v.parse()).transpose().context("CLAUDE_TIMEOUT_MIN")?.unwrap_or(240) * 60,
            ),
            telegram,
            dashboard_addr: var("DASHBOARD_ADDR").unwrap_or_else(|| "0.0.0.0:8090".into()),
            dashboard_user: var("DASHBOARD_USER").unwrap_or_else(|| "ap".into()),
            dashboard_password: var("DASHBOARD_PASSWORD"),
            dashboard_url: var("DASHBOARD_URL"),
            report_dir: var("REPORT_DIR").map(PathBuf::from),
            schedule_day,
            schedule_time,
            max_attempts: var("MAX_ATTEMPTS").map(|v| v.parse()).transpose().context("MAX_ATTEMPTS")?.unwrap_or(3),
            retry_delays,
            home,
        })
    }

    /// The folder Claude Code runs in: holds .claude/skills and the week's work files.
    pub fn run_dir(&self) -> PathBuf {
        self.home.join("run")
    }
    pub fn work_dir(&self) -> PathBuf {
        self.run_dir().join("work")
    }
    pub fn skill_file(&self) -> PathBuf {
        self.run_dir().join(".claude/skills/ap-investment-research/SKILL.md")
    }
    pub fn dashboards_dir(&self) -> PathBuf {
        self.home.join("data/dashboards")
    }
    pub fn archive_dir(&self) -> PathBuf {
        self.home.join("data/runs")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.home.join("logs")
    }
    pub fn retry_delay(&self, after_attempt: u32) -> Duration {
        let i = (after_attempt as usize).saturating_sub(1);
        self.retry_delays.get(i).or(self.retry_delays.last()).copied().unwrap_or(Duration::from_secs(1200))
    }
}

fn var(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// "Sun 07:00" (IST).
pub fn parse_schedule(s: &str) -> Result<(Weekday, NaiveTime)> {
    let (d, t) = s.trim().split_once(' ').context("SCHEDULE must look like \"Sun 07:00\"")?;
    let day: Weekday = d.parse().map_err(|_| anyhow::anyhow!("SCHEDULE day {d:?} is not a weekday"))?;
    let time = NaiveTime::parse_from_str(t.trim(), "%H:%M").context("SCHEDULE time must be HH:MM")?;
    Ok((day, time))
}
