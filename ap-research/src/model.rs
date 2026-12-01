//! The research.json format Claude fills in each week (see the skill's format.md),
//! and the checks applied before anything is stored.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub const STAGES: [&str; 8] = [
    "Announced",
    "MOU signed",
    "Approved (cabinet / SIPB)",
    "Land allotted",
    "Clearances",
    "Construction started",
    "Partially operational",
    "Fully operational",
];

pub const SCORE_DIMENSIONS: [&str; 6] = [
    "global_demand",
    "competition",
    "committed_money",
    "execution",
    "infrastructure",
    "policy_continuity",
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Research {
    pub week_ending: String,
    #[serde(default)]
    pub top_changes: Vec<Change>,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub companies: Vec<Company>,
    #[serde(default)]
    pub clusters: Vec<Cluster>,
    #[serde(default)]
    pub infrastructure: Vec<Infra>,
    #[serde(default)]
    pub land: Vec<Land>,
    #[serde(default)]
    pub ideas: Vec<Idea>,
    #[serde(default)]
    pub data_gaps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub text: String,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub key: String,
    pub name: String,
    pub sector: String,
    #[serde(default)]
    pub industry: String,
    pub cluster: Option<String>,
    pub district: String,
    pub investment_inr_cr: Option<f64>,
    pub investment_basis: Option<String>,
    pub jobs: Option<i64>,
    pub stage: u8,
    pub status: String,
    pub mou: Option<Mou>,
    #[serde(default)]
    pub ladder: Vec<LadderStep>,
    #[serde(default)]
    pub companies: Vec<ProjectCompany>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mou {
    pub signed_date: Option<String>,
    pub signed_with: Option<String>,
    pub value_inr_cr: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LadderStep {
    pub stage: u8,
    pub date: Option<String>,
    pub source: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectCompany {
    pub key: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Company {
    pub key: String,
    pub name: String,
    pub parent_group: Option<String>,
    pub listed: bool,
    pub exchange: Option<String>,
    pub ticker: Option<String>,
    pub sector: String,
    pub materiality: String,
    #[serde(default)]
    pub materiality_note: String,
    #[serde(default)]
    pub financial_health: String,
    #[serde(default)]
    pub listed_beneficiaries: Vec<Beneficiary>,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Beneficiary {
    pub name: String,
    pub ticker: Option<String>,
    #[serde(default)]
    pub relation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cluster {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub districts: Vec<String>,
    #[serde(default)]
    pub sectors: Vec<String>,
    pub scores: std::collections::BTreeMap<String, Score>,
    pub policy_continuity_risk_pct: u8,
    pub verdict: String,
    #[serde(default)]
    pub verdict_reason: String,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    pub score: f64,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Infra {
    pub key: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub clusters: Vec<String>,
    #[serde(default)]
    pub district: String,
    pub status: String,
    pub progress_pct: Option<f64>,
    pub expected_completion: Option<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Land {
    pub key: String,
    pub area: String,
    pub district: String,
    pub cluster: Option<String>,
    pub property_type: String,
    pub unit: String,
    pub registration_value_inr: Option<f64>,
    pub market_price_low_inr: Option<f64>,
    pub market_price_high_inr: Option<f64>,
    pub price_basis: Option<String>,
    pub overpriced: String,
    #[serde(default)]
    pub legal_risks: Vec<String>,
    pub risk_pct: u8,
    pub confidence: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Idea {
    pub kind: String,
    pub bucket: String,
    pub name: String,
    pub ticker: Option<String>,
    pub area: Option<String>,
    pub thesis: String,
    pub risk_pct: u8,
    pub confidence: String,
    #[serde(default)]
    pub linked_projects: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Parses research.json; serde errors include the line and column.
pub fn parse(text: &str) -> Result<Research, String> {
    serde_json::from_str(text).map_err(|e| format!("research.json is not valid for the format: {e}"))
}

/// Returns every problem found (empty when the file is acceptable).
pub fn validate(r: &Research) -> Vec<String> {
    let mut errs = Vec::new();
    let mut e = |msg: String| errs.push(msg);

    if !is_date(&r.week_ending) {
        e(format!("week_ending {:?} is not YYYY-MM-DD", r.week_ending));
    }
    if r.top_changes.len() > 5 {
        e(format!("top_changes has {} items; at most 5", r.top_changes.len()));
    }
    for (i, c) in r.top_changes.iter().enumerate() {
        check_sources(&mut e, &format!("top_changes[{i}]"), &c.sources);
    }

    let project_keys = unique_keys(&mut e, "projects", r.projects.iter().map(|p| p.key.as_str()));
    let company_keys = unique_keys(&mut e, "companies", r.companies.iter().map(|c| c.key.as_str()));
    let cluster_keys = unique_keys(&mut e, "clusters", r.clusters.iter().map(|c| c.key.as_str()));
    let _ = unique_keys(&mut e, "infrastructure", r.infrastructure.iter().map(|c| c.key.as_str()));
    let land_keys = unique_keys(&mut e, "land", r.land.iter().map(|c| c.key.as_str()));

    for p in &r.projects {
        let at = format!("projects[{}]", p.key);
        if !(1..=8).contains(&p.stage) {
            e(format!("{at}: stage {} must be 1-8", p.stage));
        }
        one_of(&mut e, &at, "status", &p.status, &["active", "stalled", "slipped", "cancelled", "relocated"]);
        if let Some(b) = &p.investment_basis {
            one_of(&mut e, &at, "investment_basis", b, &["reported", "estimate"]);
        }
        if p.investment_inr_cr.is_some_and(|v| v < 0.0) {
            e(format!("{at}: investment_inr_cr is negative"));
        }
        if p.investment_inr_cr.is_some() && p.investment_basis.is_none() {
            e(format!("{at}: investment_inr_cr is set, so investment_basis must be reported or estimate"));
        }
        if let Some(c) = &p.cluster {
            if !cluster_keys.contains(c.as_str()) {
                e(format!("{at}: cluster {c:?} is not in clusters[]"));
            }
        }
        if let Some(m) = &p.mou {
            if let Some(d) = &m.signed_date {
                if !is_date(d) {
                    e(format!("{at}: mou.signed_date {d:?} is not YYYY-MM-DD"));
                }
            }
        }
        for s in &p.ladder {
            if !(1..=8).contains(&s.stage) {
                e(format!("{at}: ladder stage {} must be 1-8", s.stage));
            }
            if let Some(d) = &s.date {
                if !is_date(d) {
                    e(format!("{at}: ladder date {d:?} is not YYYY-MM-DD"));
                }
            }
            if !is_url(&s.source) {
                e(format!("{at}: ladder stage {} source {:?} is not an http(s) URL", s.stage, s.source));
            }
        }
        if !p.ladder.iter().any(|s| s.stage == p.stage) && p.status != "slipped" {
            e(format!("{at}: stage is {} but ladder has no step {} with evidence", p.stage, p.stage));
        }
        for c in &p.companies {
            if !company_keys.contains(c.key.as_str()) {
                e(format!("{at}: company {:?} is not in companies[]", c.key));
            }
        }
        check_sources(&mut e, &at, &p.sources);
    }

    for c in &r.companies {
        let at = format!("companies[{}]", c.key);
        one_of(&mut e, &at, "materiality", &c.materiality, &["high", "medium", "low", "unknown"]);
        if c.listed && (c.ticker.as_deref().unwrap_or("").is_empty() || c.exchange.is_none()) {
            e(format!("{at}: listed companies need exchange and ticker"));
        }
        if let Some(x) = &c.exchange {
            one_of(&mut e, &at, "exchange", x, &["NSE", "BSE", "NSE,BSE"]);
        }
        check_sources(&mut e, &at, &c.sources);
    }

    for c in &r.clusters {
        let at = format!("clusters[{}]", c.key);
        for d in SCORE_DIMENSIONS {
            match c.scores.get(d) {
                None => e(format!("{at}: scores.{d} is missing")),
                Some(s) if !(0.0..=10.0).contains(&s.score) => e(format!("{at}: scores.{d} must be 0-10")),
                Some(s) if s.reason.trim().is_empty() => e(format!("{at}: scores.{d} needs a reason")),
                _ => {}
            }
        }
        for k in c.scores.keys() {
            if !SCORE_DIMENSIONS.contains(&k.as_str()) {
                e(format!("{at}: unknown score {k:?}"));
            }
        }
        pct(&mut e, &at, "policy_continuity_risk_pct", c.policy_continuity_risk_pct);
        one_of(&mut e, &at, "verdict", &c.verdict, &["Strong", "Promising", "Speculative", "Avoid"]);
        check_sources(&mut e, &at, &c.sources);
    }

    for i in &r.infrastructure {
        let at = format!("infrastructure[{}]", i.key);
        one_of(&mut e, &at, "type", &i.kind,
               &["highway", "port", "airport", "rail", "power", "water", "corridor", "other"]);
        for c in &i.clusters {
            if !cluster_keys.contains(c.as_str()) {
                e(format!("{at}: cluster {c:?} is not in clusters[]"));
            }
        }
        if i.progress_pct.is_some_and(|v| !(0.0..=100.0).contains(&v)) {
            e(format!("{at}: progress_pct must be 0-100"));
        }
        check_sources(&mut e, &at, &i.sources);
    }

    for l in &r.land {
        let at = format!("land[{}]", l.key);
        one_of(&mut e, &at, "property_type", &l.property_type, &["agricultural", "plot", "commercial"]);
        one_of(&mut e, &at, "unit", &l.unit, &["sq_yd", "acre"]);
        one_of(&mut e, &at, "overpriced", &l.overpriced, &["yes", "no", "unclear"]);
        one_of(&mut e, &at, "confidence", &l.confidence, &["low", "medium", "high"]);
        if let Some(b) = &l.price_basis {
            one_of(&mut e, &at, "price_basis", b, &["registry", "listing", "news", "estimate"]);
        }
        if let (Some(lo), Some(hi)) = (l.market_price_low_inr, l.market_price_high_inr) {
            if lo > hi {
                e(format!("{at}: market_price_low_inr is above market_price_high_inr"));
            }
        }
        if let Some(c) = &l.cluster {
            if !cluster_keys.contains(c.as_str()) {
                e(format!("{at}: cluster {c:?} is not in clusters[]"));
            }
        }
        pct(&mut e, &at, "risk_pct", l.risk_pct);
        check_sources(&mut e, &at, &l.sources);
    }

    for (n, i) in r.ideas.iter().enumerate() {
        let at = format!("ideas[{n}] ({})", i.name);
        one_of(&mut e, &at, "kind", &i.kind, &["stock", "land"]);
        one_of(&mut e, &at, "bucket", &i.bucket, &["steady", "higher_risk"]);
        one_of(&mut e, &at, "confidence", &i.confidence, &["low", "medium", "high"]);
        pct(&mut e, &at, "risk_pct", i.risk_pct);
        if i.kind == "stock" && i.ticker.as_deref().unwrap_or("").is_empty() {
            e(format!("{at}: stock ideas need a ticker"));
        }
        if i.kind == "land" {
            match &i.area {
                Some(a) if land_keys.contains(a.as_str()) => {}
                _ => e(format!("{at}: land ideas need area set to a key in land[]")),
            }
        }
        for p in &i.linked_projects {
            if !project_keys.contains(p.as_str()) {
                e(format!("{at}: linked project {p:?} is not in projects[]"));
            }
        }
        check_sources(&mut e, &at, &i.sources);
    }
    errs
}

fn unique_keys<'a>(e: &mut impl FnMut(String), list: &str, keys: impl Iterator<Item = &'a str>) -> HashSet<&'a str> {
    let mut seen = HashSet::new();
    for k in keys {
        if !is_key(k) {
            e(format!("{list}: key {k:?} must be a lowercase slug (a-z, 0-9, -)"));
        }
        if !seen.insert(k) {
            e(format!("{list}: key {k:?} appears twice"));
        }
    }
    seen
}

fn one_of(e: &mut impl FnMut(String), at: &str, field: &str, value: &str, allowed: &[&str]) {
    if !allowed.contains(&value) {
        e(format!("{at}: {field} {value:?} must be one of {}", allowed.join(" | ")));
    }
}

fn pct(e: &mut impl FnMut(String), at: &str, field: &str, v: u8) {
    if v > 100 {
        e(format!("{at}: {field} must be 0-100"));
    }
}

fn check_sources(e: &mut impl FnMut(String), at: &str, sources: &[String]) {
    if sources.is_empty() {
        e(format!("{at}: needs at least one source URL"));
    }
    for s in sources {
        if !is_url(s) {
            e(format!("{at}: source {s:?} is not an http(s) URL"));
        }
    }
}

pub fn is_url(s: &str) -> bool {
    (s.starts_with("https://") || s.starts_with("http://"))
        && s.len() > 10
        && !s.chars().any(|c| c.is_whitespace() || c == '"' || c == '<' || c == '>')
}

pub fn is_key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 120 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn is_date(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

pub fn date(s: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample() -> Research {
        parse(include_str!("../testdata/sample_research.json")).expect("sample parses")
    }

    #[test]
    fn sample_is_valid() {
        let errs = validate(&sample());
        assert!(errs.is_empty(), "{errs:#?}");
    }

    #[test]
    fn catches_bad_references_and_ranges() {
        let mut r = sample();
        r.projects[0].cluster = Some("nowhere".into());
        r.projects[0].stage = 9;
        r.ideas[0].risk_pct = 120;
        r.companies[0].sources.clear();
        r.projects[1].key = r.projects[0].key.clone();
        let errs = validate(&r).join("\n");
        assert!(errs.contains("is not in clusters[]"), "{errs}");
        assert!(errs.contains("stage 9 must be 1-8"), "{errs}");
        assert!(errs.contains("risk_pct must be 0-100"), "{errs}");
        assert!(errs.contains("needs at least one source URL"), "{errs}");
        assert!(errs.contains("appears twice"), "{errs}");
    }

    #[test]
    fn rejects_unknown_fields() {
        assert!(parse(r#"{"week_ending":"2026-12-06","surprise":1}"#).is_err());
    }

    #[test]
    fn urls() {
        assert!(is_url("https://example.org/a"));
        assert!(!is_url("javascript:alert(1)"));
        assert!(!is_url("https://x.org/\"onmouseover"));
    }
}
