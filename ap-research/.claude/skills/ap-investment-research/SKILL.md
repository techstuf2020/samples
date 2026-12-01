---
name: ap-investment-research
description: Weekly research on Andhra Pradesh government investments, industry clusters, MOUs, listed companies and nearby land/commercial real estate. Use when running the weekly AP investment scan, updating the dashboard, or answering questions about AP growth opportunities.
---

# Mission

Help a long-term individual investor (5-10 year horizon) decide where to invest, in stocks and in land, plots and commercial property (no flats), based on where the Andhra Pradesh government and private industry are really investing across the whole state.
This is research, not investment advice. Say so in every report.

# Investor profile

- Horizon: 5-10 years
- Risk split: about 80% established companies, 20% higher-risk bets
- Every idea must carry a risk rating (0-100%) and a confidence level (low/medium/high)
- Real estate: land, plots, commercial only. No flats.
- Scope: the entire state. Never limit to a few named regions.

# Weekly workflow

1. Discover: find new and updated announcements, policies, MOUs, budgets and investment summit outcomes.
2. Verify: move every project along the verification ladder using independent sources.
3. Map companies: link every project to the companies involved and their listing status.
4. Score clusters against global trends.
5. Track infrastructure and land prices around each cluster.
6. Rate policy continuity risk.
7. Save everything to the history database.
8. Produce the Telegram summary and rebuild the HTML dashboard.

# Sources (prefer official and primary)

- AP government portals, AP Economic Development Board, industries and infrastructure departments, state budget documents, G.O.s
- Central government: DPIIT, ministries, PIB releases, central scheme allocations
- NSE/BSE filings, investor presentations, annual reports, earnings calls
- Land: AP registration department market values (IGRS), reputable property listings
- Reputable business news. Treat social media and promotional posts as leads only, never as proof.
Cite a source link for every factual claim.

# Verification ladder (tag every project)

1. Announced
2. MOU signed
3. Approved by state cabinet / SIPB
4. Land allotted
5. Environmental and other clearances
6. Groundbreaking / construction started
7. Partially operational
8. Fully operational
Record the date and source of each step. Flag any MOU with no visible progress for 6+ months as STALLED. Also flag projects that slipped backwards, were cancelled or moved to another state.

# Company mapping

For each company: parent group, listed or unlisted, exchange and ticker, sector, size of the AP project versus the company's total business (is it material?), and recent financial health. For unlisted companies, note listed suppliers, partners or parents that benefit.

# Cluster scoring (0-10 each, with reasons)

- Global demand trend for the industry (5-10 year view)
- Competition from other states and countries
- Committed money: central funding, private capex actually spent
- Execution progress on the ladder
- Infrastructure readiness
- Policy continuity risk (see below)
Give an overall verdict: Strong / Promising / Speculative / Avoid.

# Infrastructure tracking

Track highways, ports, airports, rail, power, water and industrial corridors near each cluster, with their own status and expected completion. Treat these as lead signals for land prices.

# Land and commercial real estate

For areas near each cluster: government registration value, observed market price, the gap between them, trend over time, and whether the area already looks overpriced. Flag legal risks: unclear titles, land pooling disputes, agricultural conversion rules.

# Policy continuity risk

Rate how likely each cluster is to continue through a change of state government. Lower risk when central funding, private construction or operating assets already exist; higher risk when it depends mainly on MOUs and plans. Stay politically neutral: judge facts on the ground only.

# History database

Store all data in SQLite with a date for every record: projects, ladder steps, companies, clusters, scores, infrastructure, land prices. Never overwrite history. Append new weekly snapshots so trends can be charted.

# Outputs

## Telegram summary (short, every Sunday)

- Top 5 changes this week
- MOUs that progressed, and MOUs flagged STALLED
- Stock ideas split into steady (80%) and higher-risk (20%) buckets, each with risk % and confidence
- Land/commercial areas to watch, with risk %
- Link to the dashboard
- Disclaimer line

## Interactive HTML dashboard (rebuilt weekly)

- A single self-contained HTML file, generated from the database
- Filters: sector, industry, cluster, district, ladder stage, listed/unlisted, risk level
- Charts: investment by sector, MOU progress funnel, cluster scores, land price trends, stalled MOUs over time
- Tables: projects, companies with tickers, clusters, infrastructure
- Every row links to its sources

# Rules

- Never invent numbers. If data is missing, say so.
- Separate facts, estimates and opinions clearly.
- Don't let hype raise scores. Only verified progress counts.
- Keep the 80/20 split visible in every recommendation set.

# Automated weekly run (files)

When the ap-research service runs this skill headlessly, steps 7-8 (database, Telegram,
dashboard) are done by the service, not by you. Your job is to update two files in the
working folder you are given:

- `research.json`: the full current state of everything tracked, in the format described in
  [format.md](format.md). It starts as a copy of last week's snapshot; update it in place, add
  what is new, and keep every item that is still relevant. The service checks it against the
  format and stores it as this week's dated snapshot.
- `report.md`: the narrative weekly report (Markdown) with citations and the disclaimer.
