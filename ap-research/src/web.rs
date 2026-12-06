//! Everything on one port, by path:
//!   /         home page linking both apps
//!   /ap/      AP research dashboard (a self-contained HTML file rebuilt after each run)
//!   /chart/   Jyotish chart app, forwarded to its own server on a local-only port
//!   /health   liveness check

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{any, get},
};

use crate::config::Config;

const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
img-src data:; base-uri 'none'; form-action 'none'";

const HOME: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>Research Apps</title>
<style>
:root{--bg:#f5f4f0;--panel:#fff;--ink:#1d1c19;--muted:#6a655c;--line:#e3ded3;--accent:#9a4a17}
@media (prefers-color-scheme: dark){:root{--bg:#14130f;--panel:#1e1c17;--ink:#ebe6da;--muted:#a39d90;--line:#36322a;--accent:#e08a4f}}
body{margin:0;background:var(--bg);color:var(--ink);font:15px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}
main{max-width:760px;margin:0 auto;padding:40px 16px}
h1{font-size:22px;margin:0 0 20px}
a.card{display:block;background:var(--panel);border:1px solid var(--line);border-radius:12px;padding:18px;margin-bottom:14px;color:var(--ink);text-decoration:none}
a.card:hover{border-color:var(--accent)}
a.card b{font-size:17px;color:var(--accent)}
a.card span{display:block;color:var(--muted);margin-top:4px}
</style></head><body><main><h1>Research apps</h1>
<a class="card" href="/ap/"><b>AP Investment Research</b><span>Where Andhra Pradesh is investing: clusters, projects, companies, land and the weekly 80/20 idea set. Research only, not investment advice.</span></a>
<a class="card" href="/chart/"><b>Jyotish Chart</b><span>Sidereal (Lahiri) birth chart, nakshatras and Vimshottari dasha.</span></a>
</main></body></html>"#;

const CHART_OFF: &str = "<!doctype html><meta charset=utf-8><title>Jyotish Chart</title>\
<p style='font-family:sans-serif;padding:20px'>The Jyotish chart app is switched off at the moment. \
<a href='/'>Back</a></p>";

#[derive(Clone)]
struct AppState {
    dashboard: std::path::PathBuf,
    chart_upstream: String,
    http: reqwest::Client,
}

async fn dashboard(State(st): State<AppState>) -> Response {
    match tokio::fs::read_to_string(&st.dashboard).await {
        Ok(html) => ([(header::CACHE_CONTROL, "no-cache"), (header::CONTENT_SECURITY_POLICY, CSP)], Html(html))
            .into_response(),
        Err(_) => Html(
            "<!doctype html><meta charset=utf-8><title>AP Research</title>\
             <p style='font-family:sans-serif;padding:20px'>The dashboard appears after the first research run.</p>",
        )
        .into_response(),
    }
}

/// Headers that belong to one connection and must not be forwarded.
fn hop_by_hop(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection" | "keep-alive" | "proxy-authenticate" | "proxy-authorization" | "te" | "trailer"
            | "transfer-encoding" | "upgrade" | "host" | "content-length"
    )
}

fn copy_headers(from: &HeaderMap) -> HeaderMap {
    from.iter().filter(|(k, _)| !hop_by_hop(k)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Forwards /chart/... unchanged to the chart app (which knows it lives under /chart).
async fn chart(State(st): State<AppState>, req: Request) -> Response {
    let path = req.uri().path_and_query().map(|p| p.as_str()).unwrap_or("/chart/").to_string();
    let (parts, body) = req.into_parts();
    let Ok(body) = to_bytes(body, 2 * 1024 * 1024).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, "request too large").into_response();
    };
    let upstream = st
        .http
        .request(parts.method, format!("{}{path}", st.chart_upstream))
        .headers(copy_headers(&parts.headers))
        .body(body)
        .send()
        .await;
    match upstream {
        Ok(resp) => {
            let status = resp.status();
            let headers = copy_headers(resp.headers());
            match resp.bytes().await {
                Ok(bytes) => {
                    let mut out = Response::new(Body::from(bytes));
                    *out.status_mut() = status;
                    *out.headers_mut() = headers;
                    out
                }
                Err(_) => (StatusCode::BAD_GATEWAY, "chart app response failed").into_response(),
            }
        }
        Err(e) if e.is_connect() => (StatusCode::SERVICE_UNAVAILABLE, Html(CHART_OFF)).into_response(),
        Err(_) => (StatusCode::BAD_GATEWAY, "chart app did not respond").into_response(),
    }
}

pub fn router(cfg: &Config) -> Router {
    let state = AppState {
        dashboard: cfg.www_dir.join("index.html"),
        chart_upstream: cfg.chart_upstream.trim_end_matches('/').to_string(),
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .expect("http client"),
    };
    Router::new()
        .route("/", get(|| async { Html(HOME) }))
        .route("/ap", get(|| async { Redirect::permanent("/ap/") }))
        .route("/ap/", get(dashboard))
        .route("/chart", get(|| async { Redirect::permanent("/chart/") }))
        .route("/chart/", any(chart))
        .route("/chart/{*rest}", any(chart))
        .route("/health", get(|| async { "ok" }))
        .with_state(state)
}

pub async fn serve(cfg: &Config) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(&cfg.bind).await?;
    eprintln!("serving on http://{} (/ap/ dashboard, /chart/ -> {})", cfg.bind, cfg.chart_upstream);
    axum::serve(listener, router(cfg)).await?;
    Ok(())
}
