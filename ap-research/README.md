# AP investment research agent

An always-on Rust service for an EC2 instance. Every **Sunday at 07:00 IST** it:

1. runs Claude Code headless (`claude -p`) with the
   [`ap-investment-research` skill](.claude/skills/ap-investment-research/SKILL.md). Claude
   researches the whole state and updates `research.json` (format:
   [format.md](.claude/skills/ap-investment-research/format.md)) and a narrative `report.md`;
2. **checks** the file: required fields, ranges, references between items, a source URL for
   every item. If anything fails, Claude gets the errors back and fixes them (up to two rounds);
3. **computes flags** itself: STALLED (stages 2-7 with no ladder step for 6 months), and,
   against last week, NEW, PROGRESSED, SLIPPED, CANCELLED, RELOCATED, MISSING;
4. **stores** the week in SQLite as a dated snapshot. History is append-only: triggers reject
   any UPDATE or DELETE on research tables;
5. rebuilds the **dashboard**: one self-contained HTML file with filters, charts and tables, where
   every row links to its sources. It also writes a Markdown copy of the report for the existing
   Flask `/ap-reports` page;
6. sends the **Telegram summary**: top 5 changes, MOUs that progressed, STALLED MOUs, stock ideas
   split steady (~80%) / higher risk (~20%) with risk % and confidence, land areas to watch, the
   dashboard link and the disclaimer.

The same process serves the dashboards over HTTP with a password. Failed runs are retried
(after 20 and 60 minutes). A run missed while the machine was off is caught up within 36
hours. After the last failed attempt you get a Telegram alert.

This is research, not investment advice.

## Install on EC2 (Ubuntu)

```bash
git clone -b claude/funny-wozniak-ca042k https://github.com/techstuf2020/samples.git ~/ap-src
bash ~/ap-src/ap-research/deploy/install.sh
```

The installer builds the program, reuses the Claude sign-in token of the old
`ap-investment-agent` (or runs `claude setup-token`), and asks for the Telegram bot token. It
finds your chat id after you message the bot. It generates the dashboard password, installs
the systemd service and **disables the old ap-investment-agent timer**. Old reports stay where
they are, and new ones go to the same folder, so `/ap-reports` keeps working.

Then:

1. **Open the port.** EC2 console › Security groups › add an inbound rule for TCP 8090, from
   "My IP" if possible. The dashboard uses HTTP basic auth over plain HTTP. That keeps casual
   visitors out but is not encrypted, so restrict the source IP, or put it behind HTTPS later.
2. **Test Telegram:** `~/ap-src/ap-research/deploy/apr telegram-test`
3. **Full trial run** (30-90 minutes; uses your Claude plan's usage):
   `~/ap-src/ap-research/deploy/apr run-now`. Add `--no-telegram` to save the message to
   `/opt/ap-research/logs/` instead of sending it.
4. Open `http://<ec2-ip>:8090/` and log in as `ap` with the password the installer printed.

After a successful trial, the service already waits for the next Sunday. Nothing else is needed.

To update later: `git -C ~/ap-src pull && bash ~/ap-src/ap-research/deploy/install.sh`
(answer N to keep your settings).

## Day to day

| Command | What it does |
|---|---|
| `deploy/apr status` | latest snapshot, next run, last 10 runs |
| `deploy/apr check` | checks settings, Claude Code, the skill, the database |
| `deploy/apr run-now [--no-telegram]` | run the weekly job now |
| `deploy/apr run-now --publish-only` | rebuild today's dashboard and resend Telegram |
| `deploy/apr dashboard [YYYY-MM-DD]` | rebuild one week's dashboard |
| `deploy/apr validate FILE` | check a research.json without storing it |
| `journalctl -u ap-research -f` | live log |

Files on the server (`/opt/ap-research`):

| Path | |
|---|---|
| `data/ap-research.db` | SQLite history (back this up) |
| `data/dashboards/` | `latest.html` and one file per week |
| `data/runs/<date>/` | the exact research.json and report.md Claude produced |
| `logs/` | Claude's output for each attempt, Telegram previews |
| `run/.claude/skills/` | the skill. Edit `SKILL.md` here or in the repo; reinstall copies the repo version |

Settings are in `/etc/ap-research.env`; see
[deploy/ap-research.env.example](deploy/ap-research.env.example). After editing, run
`sudo systemctl restart ap-research`.

## How Claude is limited

Claude runs in `/opt/ap-research/run` with web search/fetch, read tools and skills only. It has no
shell, and writes are allowed only inside that folder (permission mode `acceptEdits`). The
database is outside it, so only the service writes history, after checking the data. The
Telegram token and dashboard password are removed from Claude's environment. Web pages are
treated as data. The dashboard escapes all researched text and blocks every external request
(Content-Security-Policy).

## Database tables

`snapshots` (raw validated JSON and the report per week), `changes`, `projects`,
`ladder_steps`, `mous`, `companies`, `company_beneficiaries`, `project_companies`, `clusters`,
`cluster_scores`, `infrastructure`, `land_prices`, `ideas`, `data_gaps`, `flags`, and `runs`
(the run log, the only table that is updated). Every research row carries `snapshot_date`.

```bash
sqlite3 /opt/ap-research/data/ap-research.db \
  "SELECT snapshot_date, key, registration_value_inr, market_price_low_inr FROM land_prices ORDER BY key, snapshot_date"
```

## Development

```bash
cargo test
# full pipeline without Claude, using the fictional test data:
AP_HOME=/tmp/apr cargo run -- run-now --no-telegram --from-file testdata/sample_research.json
DASHBOARD_ADDR=127.0.0.1:8090 DASHBOARD_PASSWORD=change-me-please AP_HOME=/tmp/apr cargo run -- serve
```
