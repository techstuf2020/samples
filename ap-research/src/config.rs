//! Settings, read from environment variables (set in the systemd unit and env file).

use std::{env, path::PathBuf};

pub struct Config {
    pub db_path: PathBuf,
    pub www_dir: PathBuf,
    /// Working directory for Claude Code; holds .claude/skills/ap-investment-research.
    pub work_dir: PathBuf,
    pub claude_bin: String,
    pub bind: String,
    /// Where the Jyotish chart app listens (local only); served publicly under /chart/.
    pub chart_upstream: String,
    pub stage_timeout_secs: u64,
    /// Weekly slot in IST: weekday (0 = Sunday) and time.
    pub run_weekday: u32,
    pub run_hour: u32,
    pub run_minute: u32,
    pub dashboard_url: Option<String>,
    pub smtp: Option<Smtp>,
}

pub struct Smtp {
    pub host: String,
    pub username: String,
    pub password: String,
    pub to: String,
}

fn var(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let base = PathBuf::from(var("AP_HOME").unwrap_or_else(|| ".".into()));
        let (hour, minute) = match var("RUN_TIME_IST").as_deref().unwrap_or("06:30").split_once(':') {
            Some((h, m)) => (h.parse()?, m.parse()?),
            None => anyhow::bail!("RUN_TIME_IST must look like 06:30"),
        };
        let smtp = match (var("SMTP_USERNAME"), var("SMTP_PASSWORD"), var("REPORT_TO")) {
            (Some(username), Some(password), Some(to)) => Some(Smtp {
                host: var("SMTP_HOST").unwrap_or_else(|| "smtp.gmail.com".into()),
                username,
                password,
                to,
            }),
            _ => None,
        };
        Ok(Self {
            db_path: var("DB_PATH").map(PathBuf::from).unwrap_or_else(|| base.join("data/ap.db")),
            www_dir: var("WWW_DIR").map(PathBuf::from).unwrap_or_else(|| base.join("www")),
            work_dir: base,
            claude_bin: var("CLAUDE_BIN").unwrap_or_else(|| "claude".into()),
            bind: var("BIND").unwrap_or_else(|| "0.0.0.0:5000".into()),
            chart_upstream: var("CHART_UPSTREAM").unwrap_or_else(|| "http://127.0.0.1:5001".into()),
            stage_timeout_secs: var("STAGE_TIMEOUT_MIN").map(|m| m.parse::<u64>()).transpose()?.unwrap_or(45) * 60,
            run_weekday: var("RUN_WEEKDAY").map(|d| d.parse()).transpose()?.unwrap_or(0),
            run_hour: hour,
            run_minute: minute,
            dashboard_url: var("DASHBOARD_URL"),
            smtp,
        })
    }
}
