//! Runs Claude Code headless (`claude -p`) for the weekly research.
//!
//! Claude runs inside the run folder with web tools, read tools and the skill. It may only
//! write files inside that folder (permission mode acceptEdits; there is no Bash tool), so it
//! cannot touch the database, which lives outside it.

use std::{
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};

use crate::config::Config;

const ALLOWED_TOOLS: &[&str] = &["WebSearch", "WebFetch", "Read", "Glob", "Grep", "Skill", "TodoWrite"];
/// Secrets the research run has no use for are removed from its environment.
const HIDDEN_ENV: &[&str] = &["TELEGRAM_BOT_TOKEN", "TELEGRAM_CHAT_ID", "DASHBOARD_PASSWORD"];

pub struct Outcome {
    pub session_id: Option<String>,
    pub result: String,
    pub cost_usd: Option<f64>,
}

/// `log_stem` names the log files, e.g. logs/2026-12-06-a1-research.
pub fn run(cfg: &Config, prompt: &str, resume: Option<&str>, log_stem: &Path) -> Result<Outcome> {
    let out_path = log_stem.with_extension("json");
    let err_path = log_stem.with_extension("stderr.log");
    let mut cmd = Command::new(&cfg.claude_bin);
    cmd.current_dir(cfg.run_dir())
        .arg("-p")
        .arg(prompt)
        .args(["--output-format", "json", "--permission-mode", "acceptEdits"])
        .arg("--allowedTools")
        .args(ALLOWED_TOOLS)
        .args(["--disallowedTools", "Bash"])
        .stdin(Stdio::null())
        .stdout(File::create(&out_path)?)
        .stderr(File::create(&err_path)?);
    if let Some(m) = &cfg.claude_model {
        cmd.args(["--model", m]);
    }
    if let Some(id) = resume {
        cmd.args(["--resume", id]);
    }
    for k in HIDDEN_ENV {
        cmd.env_remove(k);
    }

    log!("starting Claude Code ({}), log {}", if resume.is_some() { "resumed session" } else { "new session" },
         out_path.display());
    let started = Instant::now();
    let mut child = cmd.spawn().with_context(|| format!("starting {} (is Claude Code installed?)", cfg.claude_bin))?;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if started.elapsed() > cfg.claude_timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Claude Code did not finish within {} minutes and was stopped", cfg.claude_timeout.as_secs() / 60);
        }
        std::thread::sleep(Duration::from_secs(2));
    };
    log!("Claude Code finished in {} min with {status}", started.elapsed().as_secs() / 60);

    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
    let parsed: Option<serde_json::Value> = serde_json::from_str(stdout.trim()).ok();
    let is_error = parsed.as_ref().and_then(|v| v["is_error"].as_bool()).unwrap_or(false);
    if !status.success() || is_error || parsed.is_none() {
        let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
        let detail = parsed
            .as_ref()
            .and_then(|v| v["result"].as_str().map(str::to_string))
            .unwrap_or_else(|| tail(&stdout, 800));
        bail!("Claude Code failed ({status}): {} {}", detail.trim(), tail(&stderr, 800).trim());
    }
    let v = parsed.unwrap();
    Ok(Outcome {
        session_id: v["session_id"].as_str().map(str::to_string),
        result: v["result"].as_str().unwrap_or_default().to_string(),
        cost_usd: v["total_cost_usd"].as_f64(),
    })
}

fn tail(s: &str, n: usize) -> String {
    let start = s.len().saturating_sub(n);
    let start = (start..=s.len()).find(|&i| s.is_char_boundary(i)).unwrap_or(s.len());
    s[start..].to_string()
}
