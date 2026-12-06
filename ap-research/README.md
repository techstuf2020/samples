# ap-research

An always-on Rust service that researches where Andhra Pradesh's government and private
industry are really investing, and what that means for a long-term investor: listed stocks,
ETFs, InvITs/REITs, land and commercial property, metals, commodities and infrastructure.

Research only, not investment advice.

## What it does

Every Sunday at 06:30 IST it runs Claude Code headless (`claude -p`) with the
[`ap-investment-research` skill](.claude/skills/ap-investment-research/SKILL.md), in stages:

| Stage | What Claude researches | Saved as |
|---|---|---|
| `discover` | Statewide scan: new and updated projects, MOUs, approvals, policies, budgets; verification ladder updates; the list of development clusters; the 5 top changes | projects, ladder steps, clusters, changes |
| `clusters` | Deep dive into the 2 clusters most due (never-scored first): six-factor score and verdict, policy continuity risk, infrastructure, land and commercial prices, projects | cluster scores, infrastructure, land prices, projects |
| `ideas` | Company mapping (listing, ticker, materiality, financial health, listed beneficiaries of unlisted investors) and the 80/20 idea set across asset classes with risk % and confidence | companies, ideas |

That is about 4 Claude calls a week, sized for a Claude Pro plan. Each call must return JSON
matching a schema (`--json-schema`); the service checks it (ids, http(s) links only) and appends
it to SQLite. Nothing is overwritten: every row carries its run and snapshot date, and the
current state of anything is its latest row, so trends can be charted.

After each run it rebuilds the dashboard (one self-contained HTML file) and emails a short
summary: top changes, projects that moved up the ladder, STALLED MOUs, steady (80%) and
higher-risk (20%) ideas with risk and confidence, land areas to watch, and the dashboard link.

If a stage fails it retries the missing stages after 30 minutes, 2 hours and 6 hours (long
enough for Pro usage limits to reset). A slot missed while the machine was off runs after boot.

## Dashboard

Served at `http://<server>:5000/`. Filters: sector, industry, cluster, district, ladder stage,
listed/unlisted, risk level. Charts: investment by sector, MOU progress funnel, cluster scores,
land price trends, stalled MOUs over time. Tables: ideas, clusters, projects, companies with
tickers, infrastructure, land, runs. Every row links to its sources.

## Commands

```bash
ap-research serve                 # dashboard + scheduler (what systemd runs)
ap-research run                   # run every stage now and email the summary
ap-research run discover --no-email
ap-research dashboard             # rebuild the dashboard from the database
ap-research summary               # print the latest run's email summary (HTML)
```

For a manual run on the server, load the same environment as the service:

```bash
sudo systemd-run --unit ap-manual --wait --collect -p User=ubuntu -p WorkingDirectory=/opt/ap-research \
  -p EnvironmentFile=/etc/ap-investment-agent.env -E AP_HOME=/opt/ap-research \
  -E CLAUDE_BIN=/home/ubuntu/.local/bin/claude -E HOME=/home/ubuntu /opt/ap-research/ap-research run
journalctl -u ap-manual -f
```

## Settings (environment)

| Variable | Default | Meaning |
|---|---|---|
| `AP_HOME` | `.` | Folder with `.claude/skills`, `data/ap.db` and `www/` |
| `CLAUDE_CODE_OAUTH_TOKEN` | | Claude sign-in token (`claude setup-token`) |
| `CLAUDE_BIN` | `claude` | Claude Code binary |
| `BIND` | `0.0.0.0:5000` | Dashboard address |
| `RUN_WEEKDAY`, `RUN_TIME_IST` | `0`, `06:30` | Weekly slot (0 = Sunday) |
| `STAGE_TIMEOUT_MIN` | `45` | Time limit per Claude call |
| `SMTP_USERNAME`, `SMTP_PASSWORD`, `REPORT_TO`, `SMTP_HOST` | | Gmail sender, App Password, recipient; no email if unset |
| `DASHBOARD_URL` | EC2 public IP | Link used in the email |

## Install

```bash
./deploy/install.sh
sudo systemctl enable --now ap-research
```

Data stays on the server (`/opt/ap-research/data/ap.db`); it is not committed.

## Limits

- Land registration values (IGRS) and property portals often block automated access, so land
  data has gaps; they are shown as blanks, never estimated.
- Market data comes from public pages; every figure carries its date and source.
- Claude Pro usage limits apply; a run that hits them is retried later in the week.
