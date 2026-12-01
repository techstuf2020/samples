//! The short Sunday summary, sent through the Telegram Bot API.

use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::analysis::Flag;
use crate::config::Telegram;
use crate::model::{Research, date};

pub const DISCLAIMER: &str =
    "Research, not investment advice. Facts are cited; ratings and ideas are opinions. Check sources before acting.";
const LIMIT: usize = 3900; // Telegram allows 4096 characters per message

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn more(lines: &mut Vec<String>, items: Vec<String>, max: usize) {
    let n = items.len();
    lines.extend(items.into_iter().take(max));
    if n > max {
        lines.push(format!("  <i>+{} more on the dashboard</i>", n - max));
    }
}

fn inr(v: f64) -> String {
    // Indian digit grouping: 12,34,567
    let s = format!("{}", v.round() as i64);
    let (neg, s) = s.strip_prefix('-').map(|s| (true, s)).unwrap_or((false, &s));
    let out = if s.len() <= 3 {
        s.to_string()
    } else {
        let (head, last3) = s.split_at(s.len() - 3);
        let mut parts = Vec::new();
        let mut h = head;
        while h.len() > 2 {
            parts.insert(0, &h[h.len() - 2..]);
            h = &h[..h.len() - 2];
        }
        if !h.is_empty() {
            parts.insert(0, h);
        }
        format!("{},{last3}", parts.join(","))
    };
    format!("{}₹{out}", if neg { "-" } else { "" })
}

/// Builds the HTML-formatted summary (Telegram's HTML subset).
pub fn summary(r: &Research, flags: &[Flag], dashboard_url: Option<&str>) -> String {
    let mut l: Vec<String> = Vec::new();
    let week = date(&r.week_ending).map(|d| d.format("%d %b %Y").to_string()).unwrap_or(r.week_ending.clone());
    l.push(format!("<b>AP investment research · week ending {}</b>", esc(&week)));

    l.push(String::new());
    l.push("<b>Top changes</b>".into());
    if r.top_changes.is_empty() {
        l.push("No significant changes found this week.".into());
    }
    for (i, c) in r.top_changes.iter().take(5).enumerate() {
        l.push(format!("{}. {}", i + 1, esc(&c.text)));
    }

    let is_mou = |k: &str| r.projects.iter().any(|p| p.key == k && p.mou.is_some());
    let of = |f: &str, mou_only: bool| -> Vec<String> {
        flags.iter()
            .filter(|x| x.flag == f && (!mou_only || is_mou(&x.project_key)))
            .map(|x| format!("• {}", esc(&x.detail)))
            .collect()
    };
    let progressed = of("PROGRESSED", true);
    l.push(String::new());
    l.push(format!("<b>MOUs that progressed</b> ({})", progressed.len()));
    if progressed.is_empty() {
        l.push("None this week.".into());
    }
    more(&mut l, progressed, 8);

    let stalled = of("STALLED", false);
    l.push(String::new());
    l.push(format!("<b>STALLED</b> (no progress 6+ months: {})", stalled.len()));
    if stalled.is_empty() {
        l.push("None.".into());
    }
    more(&mut l, stalled, 8);

    let mut warn: Vec<String> = Vec::new();
    for f in ["SLIPPED", "CANCELLED", "RELOCATED", "MISSING"] {
        warn.extend(flags.iter().filter(|x| x.flag == f).map(|x| format!("• {f}: {}", esc(&x.detail))));
    }
    if !warn.is_empty() {
        l.push(String::new());
        l.push("<b>Slipped, cancelled or moved</b>".into());
        more(&mut l, warn, 6);
    }

    let ticker_of = |name: &str, ticker: &Option<String>| {
        let exch = r.companies.iter()
            .find(|c| c.ticker.as_deref() == ticker.as_deref() && ticker.is_some())
            .and_then(|c| c.exchange.clone());
        match (exch, ticker) {
            (Some(e), Some(t)) => format!("{} ({}: {})", esc(name), esc(&e), esc(t)),
            (None, Some(t)) => format!("{} ({})", esc(name), esc(t)),
            _ => esc(name),
        }
    };
    for (bucket, title) in [("steady", "Stock ideas · steady (~80%)"), ("higher_risk", "Stock ideas · higher risk (~20%)")] {
        let items: Vec<String> = r.ideas.iter()
            .filter(|i| i.kind == "stock" && i.bucket == bucket)
            .map(|i| format!("• {} · risk {}% · confidence {}", ticker_of(&i.name, &i.ticker), i.risk_pct, i.confidence))
            .collect();
        l.push(String::new());
        l.push(format!("<b>{title}</b>"));
        if items.is_empty() {
            l.push("No ideas this week.".into());
        }
        more(&mut l, items, 6);
    }

    let land: Vec<String> = r.ideas.iter()
        .filter(|i| i.kind == "land")
        .map(|i| {
            let area = i.area.as_deref().and_then(|a| r.land.iter().find(|x| x.key == a));
            let mut s = format!("• {} · {} · risk {}% · confidence {}", esc(&i.name),
                                if i.bucket == "steady" { "steady" } else { "higher risk" }, i.risk_pct, i.confidence);
            if let Some(a) = area {
                let unit = if a.unit == "acre" { "acre" } else { "sq yd" };
                s.push_str(&format!(" · {}, {}", esc(&a.district), esc(&a.property_type)));
                match (a.registration_value_inr, a.market_price_low_inr, a.market_price_high_inr) {
                    (Some(g), Some(lo), Some(hi)) => s.push_str(&format!(" · govt {}/{unit} vs market {}–{}", inr(g), inr(lo), inr(hi))),
                    (Some(g), _, _) => s.push_str(&format!(" · govt {}/{unit}, market price not found", inr(g))),
                    _ => {}
                }
            }
            s
        })
        .collect();
    l.push(String::new());
    l.push("<b>Land / commercial to watch</b>".into());
    if land.is_empty() {
        l.push("No areas this week.".into());
    }
    more(&mut l, land, 6);

    l.push(String::new());
    match dashboard_url {
        Some(u) => l.push(format!("Dashboard: {}", esc(u))),
        None => l.push("Dashboard: set DASHBOARD_URL to include the link.".into()),
    }
    l.push(format!("<i>{DISCLAIMER}</i>"));
    l.join("\n")
}

/// Splits on line boundaries so no message passes Telegram's limit.
pub fn split(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    for line in text.lines() {
        let line: String = line.chars().take(LIMIT).collect();
        let cur = parts.last_mut().unwrap();
        if cur.len() + line.len() + 1 > LIMIT && !cur.is_empty() {
            parts.push(String::new());
        }
        let cur = parts.last_mut().unwrap();
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(&line);
    }
    parts
}

pub fn send(t: &Telegram, html: &str) -> Result<()> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).build();
    let url = format!("https://api.telegram.org/bot{}/sendMessage", t.token);
    for part in split(html) {
        let mut last_err = None;
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(5 * attempt));
            }
            let res = agent.post(&url).send_json(serde_json::json!({
                "chat_id": t.chat_id, "text": part, "parse_mode": "HTML",
                "disable_web_page_preview": true,
            }));
            match res {
                Ok(_) => {
                    last_err = None;
                    break;
                }
                // Never log the URL: it contains the bot token.
                Err(ureq::Error::Status(code, resp)) => {
                    let body = resp.into_string().unwrap_or_default();
                    last_err = Some(format!("Telegram answered {code}: {}", body.chars().take(300).collect::<String>()));
                    if code == 400 || code == 401 || code == 403 || code == 404 {
                        break; // bad token, chat id or message: retrying won't help
                    }
                }
                Err(e) => last_err = Some(format!("could not reach Telegram: {}", e.kind())),
            }
        }
        if let Some(e) = last_err {
            bail!("{e}");
        }
    }
    Ok(())
}

pub fn send_plain(t: &Telegram, text: &str) -> Result<()> {
    send(t, &esc(text)).context("sending Telegram message")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indian_grouping() {
        assert_eq!(inr(4500.0), "₹4,500");
        assert_eq!(inr(2500000.0), "₹25,00,000");
        assert_eq!(inr(999.0), "₹999");
    }

    #[test]
    fn summary_has_all_sections_and_escapes() {
        let mut r = crate::model::parse(include_str!("../testdata/sample_research.json")).unwrap();
        r.top_changes[0].text = "A <b>bold</b> & claim".into();
        let flags = crate::analysis::compute_flags(chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap(), &r, None);
        let s = summary(&r, &flags, Some("http://example.org:8090/"));
        for part in ["Top changes", "MOUs that progressed", "STALLED", "steady (~80%)", "higher risk (~20%)",
                     "Land / commercial to watch", "Dashboard: http://example.org:8090/", "not investment advice"] {
            assert!(s.contains(part), "missing {part}:\n{s}");
        }
        assert!(s.contains("A &lt;b&gt;bold&lt;/b&gt; &amp; claim"));
        assert!(s.contains("EXSOLAR") && s.contains("risk 35%"));
        assert!(s.contains("govt ₹4,500/sq yd vs market ₹9,000–₹12,000"));
    }

    #[test]
    fn splits_long_text() {
        let long = (0..500).map(|i| format!("line {i} with some words")).collect::<Vec<_>>().join("\n");
        let parts = split(&long);
        assert!(parts.len() > 1 && parts.iter().all(|p| p.len() <= LIMIT));
    }
}
