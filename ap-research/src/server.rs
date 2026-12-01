//! Serves the dashboards over HTTP with a password (HTTP basic auth).
//!
//!   /               latest week
//!   /week/<date>    an earlier week
//!   /healthz        "ok" (no password; for monitoring)

use std::{io::Cursor, time::Duration};

use anyhow::{Result, bail};
use base64::Engine;
use tiny_http::{Header, Request, Response, Server};

use crate::config::Config;

type Resp = Response<Cursor<Vec<u8>>>;

pub fn serve(cfg: &Config) -> Result<()> {
    let loopback = cfg.dashboard_addr.starts_with("127.") || cfg.dashboard_addr.starts_with("localhost")
        || cfg.dashboard_addr.starts_with("[::1]");
    if cfg.dashboard_password.is_none() && !loopback {
        bail!("DASHBOARD_PASSWORD is not set; refusing to serve the dashboard on {} without one", cfg.dashboard_addr);
    }
    if cfg.dashboard_password.as_ref().is_some_and(|p| p.len() < 12) {
        bail!("DASHBOARD_PASSWORD must be at least 12 characters");
    }
    let server = Server::http(&cfg.dashboard_addr)
        .map_err(|e| anyhow::anyhow!("cannot listen on {}: {e}", cfg.dashboard_addr))?;
    log!("dashboard listening on http://{}/", cfg.dashboard_addr);
    for req in server.incoming_requests() {
        let resp = handle(cfg, &req);
        let _ = req.respond(resp);
    }
    Ok(())
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("valid header")
}

fn page(status: u16, ctype: &str, body: Vec<u8>) -> Resp {
    Response::from_data(body)
        .with_status_code(status)
        .with_header(header("Content-Type", ctype))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("X-Frame-Options", "DENY"))
        .with_header(header("Referrer-Policy", "no-referrer"))
        // The page loads nothing from elsewhere; this also stops researched text from calling out.
        .with_header(header(
            "Content-Security-Policy",
            "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; \
             base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ))
}

fn text(status: u16, body: &str) -> Resp {
    page(status, "text/plain; charset=utf-8", body.as_bytes().to_vec())
}

fn authorized(cfg: &Config, req: &Request) -> bool {
    let Some(pw) = &cfg.dashboard_password else { return true };
    let Some(h) = req.headers().iter().find(|h| h.field.equiv("Authorization")) else { return false };
    let Some(b64) = h.value.as_str().strip_prefix("Basic ") else { return false };
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else { return false };
    let expected = format!("{}:{}", cfg.dashboard_user, pw);
    constant_time_eq(&raw, expected.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0xff);
    }
    diff == 0
}

fn handle(cfg: &Config, req: &Request) -> Resp {
    let path = req.url().split('?').next().unwrap_or("/").to_string();
    if path == "/healthz" {
        return text(200, "ok");
    }
    if req.method() != &tiny_http::Method::Get && req.method() != &tiny_http::Method::Head {
        return text(405, "method not allowed");
    }
    if !authorized(cfg, req) {
        // Slow down password guessing.
        std::thread::sleep(Duration::from_millis(700));
        log!("dashboard: refused request for {path} from {:?}", req.remote_addr());
        return text(401, "password required")
            .with_header(header("WWW-Authenticate", "Basic realm=\"AP research\", charset=\"UTF-8\""));
    }
    let file = match path.as_str() {
        "/" | "/index.html" => "latest.html".to_string(),
        p => match p.strip_prefix("/week/") {
            Some(d) if crate::model::is_date(d) => format!("{d}.html"),
            _ => return text(404, "not found"),
        },
    };
    match std::fs::read(cfg.dashboards_dir().join(&file)) {
        Ok(body) => page(200, "text/html; charset=utf-8", body),
        Err(_) if file == "latest.html" => text(200, "No dashboard yet: it appears after the first weekly run."),
        Err(_) => text(404, "no dashboard for that week"),
    }
}

#[cfg(test)]
mod tests {
    use super::constant_time_eq;

    #[test]
    fn compare() {
        assert!(constant_time_eq(b"ap:secret", b"ap:secret"));
        assert!(!constant_time_eq(b"ap:secret", b"ap:secreT"));
        assert!(!constant_time_eq(b"ap:secret", b"ap:secret2"));
        assert!(!constant_time_eq(b"", b"x"));
    }
}
