//! The short weekly summary email: top changes, MOUs that progressed or stalled, the 80/20
//! idea set with risk and confidence, land areas to watch, and a link to the dashboard.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use anyhow::Result;
use lettre::message::MultiPart;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde_json::Value;

use crate::{config::{Config, Smtp}, dashboard, db::Db, time};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn txt<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// The instance's current public IP from EC2 instance metadata (IMDSv2), if available.
fn ec2_public_ip() -> Option<String> {
    let req = |r: &str| -> Option<String> {
        let mut s = TcpStream::connect_timeout(&"169.254.169.254:80".parse().ok()?, Duration::from_secs(2)).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        s.write_all(r.as_bytes()).ok()?;
        let mut out = String::new();
        s.read_to_string(&mut out).ok()?;
        let (head, body) = out.split_once("\r\n\r\n")?;
        head.starts_with("HTTP/1.1 200").then(|| body.trim().to_string())
    };
    let token = req("PUT /latest/api/token HTTP/1.1\r\nHost: 169.254.169.254\r\n\
                     X-aws-ec2-metadata-token-ttl-seconds: 60\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
    req(&format!("GET /latest/meta-data/public-ipv4 HTTP/1.1\r\nHost: 169.254.169.254\r\n\
                  X-aws-ec2-metadata-token: {token}\r\nConnection: close\r\n\r\n"))
}

pub fn dashboard_url(cfg: &Config) -> String {
    if let Some(u) = &cfg.dashboard_url {
        return u.clone();
    }
    let port = cfg.bind.rsplit(':').next().unwrap_or("5000");
    let host = ec2_public_ip().unwrap_or_else(|| "localhost".into());
    format!("http://{host}:{port}/ap/")
}

pub fn summary_html(cfg: &Config, db: &Db, run: i64) -> Result<String> {
    let mut h = String::new();
    let url = dashboard_url(cfg);
    h.push_str(&format!(
        "<h2>AP investment research: week of {}</h2><p><a href=\"{u}\">Open the dashboard</a></p>",
        time::today_ist(), u = esc(&url)
    ));

    h.push_str("<h3>Top changes this week</h3><ol>");
    let changes = db.changes_for_run(run)?;
    if changes.is_empty() {
        h.push_str("<li>No changes recorded in this run.</li>");
    }
    for c in changes.iter().take(5) {
        h.push_str(&format!("<li><b>{}</b>: {}</li>", esc(txt(c, "headline")), esc(txt(c, "detail"))));
    }
    h.push_str("</ol>");

    h.push_str("<h3>Projects that moved up the ladder</h3><ul>");
    let progressed = db.progressed(run)?;
    if progressed.is_empty() {
        h.push_str("<li>None this week.</li>");
    }
    for p in &progressed {
        h.push_str(&format!(
            "<li>{}: stage {} → {}</li>",
            esc(txt(p, "name")), p["from"], p["to"]
        ));
    }
    h.push_str("</ul>");

    let today = time::now_ist().date_naive();
    let stalled: Vec<Value> = db.latest_projects()?.into_iter().filter(|p| dashboard::is_stalled(p, today)).collect();
    h.push_str(&format!("<h3>STALLED MOUs and projects ({})</h3><ul>", stalled.len()));
    for p in stalled.iter().take(10) {
        h.push_str(&format!(
            "<li>{} ({}), stage {} since {}</li>",
            esc(txt(p, "name")), esc(txt(p, "investor")), p["stage"],
            esc(p["stage_date"].as_str().unwrap_or("unknown"))
        ));
    }
    if stalled.len() > 10 {
        h.push_str("<li>… see the dashboard for the full list</li>");
    }
    h.push_str("</ul>");

    // Watchlist changes in this run.
    let reviewed = db.ideas_for_run(run)?;
    h.push_str("<h3>Watchlist changes this week</h3><ul>");
    let mut any = false;
    for (review, label) in [("new", "Added"), ("upgraded", "Upgraded"), ("downgraded", "Downgraded"), ("drop", "Dropped")] {
        for i in reviewed.iter().filter(|i| txt(i, "review") == review) {
            any = true;
            h.push_str(&format!(
                "<li><b>{label}: {}</b> ({}), risk {}%, confidence {}. {}</li>",
                esc(txt(i, "name")), esc(txt(i, "instrument")), i["risk_pct"],
                esc(txt(i, "confidence")), esc(txt(i, "change_note"))
            ));
        }
    }
    if !any {
        h.push_str("<li>No changes: every idea reviewed was kept as it was.</li>");
    }
    h.push_str("</ul>");

    // The full active watchlist, split 80/20, then land.
    let active: Vec<Value> = db.watchlist()?.into_iter().filter(|i| txt(i, "review") != "drop").collect();
    let steady = active.iter().filter(|i| txt(i, "bucket") == "steady").count();
    h.push_str(&format!(
        "<p>Active watchlist: {} ideas, {steady} steady / {} higher-risk (target about 80/20).</p>",
        active.len(), active.len() - steady
    ));
    let line = |i: &Value| {
        format!(
            "<li><b>{}</b> ({}): risk {}%, confidence {}. <i>Last reviewed {}.</i></li>",
            esc(txt(i, "name")), esc(txt(i, "instrument")), i["risk_pct"],
            esc(txt(i, "confidence")), esc(txt(i, "snapshot"))
        )
    };
    for (bucket, title) in [("steady", "Steady (about 80%)"), ("higher_risk", "Higher risk (about 20%)")] {
        h.push_str(&format!("<h3>{title}</h3><ul>"));
        let list: Vec<&Value> =
            active.iter().filter(|i| txt(i, "bucket") == bucket && txt(i, "asset_class") != "real_estate").collect();
        if list.is_empty() {
            h.push_str("<li>None.</li>");
        }
        list.into_iter().for_each(|i| h.push_str(&line(i)));
        h.push_str("</ul>");
    }
    h.push_str("<h3>Land and commercial areas to watch</h3><ul>");
    let land: Vec<&Value> = active.iter().filter(|i| txt(i, "asset_class") == "real_estate").collect();
    if land.is_empty() {
        h.push_str("<li>None.</li>");
    }
    land.into_iter().for_each(|i| h.push_str(&line(i)));
    h.push_str("</ul><p><i>Research only, not investment advice. Verify every figure in the linked sources on the dashboard before acting.</i></p>");
    Ok(h)
}

pub async fn send_summary(cfg: &Config, smtp: &Smtp, db: &Db, run: i64) -> Result<()> {
    let html = summary_html(cfg, db, run)?;
    let text = format!("Weekly AP investment research is ready: {}\n\nResearch only, not investment advice.", dashboard_url(cfg));
    let msg = Message::builder()
        .from(smtp.username.parse()?)
        .to(smtp.to.parse()?)
        .subject(format!("AP investment research: week of {}", time::today_ist()))
        .multipart(MultiPart::alternative_plain_html(text, html))?;
    AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host)?
        .credentials(Credentials::new(smtp.username.clone(), smtp.password.clone()))
        .build()
        .send(msg)
        .await?;
    Ok(())
}
