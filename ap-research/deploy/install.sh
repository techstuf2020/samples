#!/usr/bin/env bash
# Installs or updates the AP investment research agent on Ubuntu (e.g. AWS EC2).
# Run from a clone of the repository, as the normal login user (ubuntu on EC2):
#   bash ap-research/deploy/install.sh
# Safe to run again: it rebuilds, updates the skill and keeps existing settings unless you
# choose to replace them. It also retires the old ap-investment-agent weekly timer.
set -euo pipefail

SRC="$(cd "$(dirname "$0")/.." && pwd)"
APP=/opt/ap-research
ENV_FILE=/etc/ap-research.env
OLD_ENV=/etc/ap-investment-agent.env
CLAUDE="$HOME/.local/bin/claude"
PORT=8090

step() { printf '\n==> %s\n' "$*"; }
ask() { read -rp "$1" "$2" < /dev/tty; }
ask_secret() { read -rsp "$1" "$2" < /dev/tty; echo; }

if [ "$(id -u)" -eq 0 ]; then
    echo "Run this as your normal user (ubuntu on EC2), not with sudo." >&2
    exit 1
fi

step "Checking disk space and memory"
free_mb=$(df -Pm "$HOME" | awk 'NR == 2 { print $4 }')
if [ "$free_mb" -lt 3000 ]; then
    echo "Only ${free_mb} MB of disk is free; building needs about 3 GB." >&2
    exit 1
fi
if [ -z "$(swapon --show)" ]; then
    sudo fallocate -l 2G /swapfile && sudo chmod 600 /swapfile
    sudo mkswap /swapfile > /dev/null && sudo swapon /swapfile
    grep -q '^/swapfile' /etc/fstab || echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab > /dev/null
fi

step "Installing build tools and Rust"
sudo apt-get update -qq
sudo apt-get install -y -qq build-essential curl sqlite3 > /dev/null
if ! command -v cargo > /dev/null && [ ! -x "$HOME/.cargo/bin/cargo" ]; then
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
# shellcheck source=/dev/null
. "$HOME/.cargo/env"

step "Building ap-research (5-15 minutes on a small machine)"
(cd "$SRC" && cargo build --release)
(cd "$SRC" && cargo test --release -q)

step "Installing Claude Code"
[ -x "$CLAUDE" ] || curl -fsSL https://claude.ai/install.sh | bash

configure=yes
if sudo test -f "$ENV_FILE"; then
    ask "Settings already exist in $ENV_FILE. Replace them? [y/N] " answer
    [[ "$answer" =~ ^[Yy] ]] || configure=no
fi

if [ "$configure" = yes ]; then
    step "Claude sign-in"
    token=""
    if sudo test -f "$OLD_ENV"; then
        token=$(sudo sed -n 's/^CLAUDE_CODE_OAUTH_TOKEN=//p' "$OLD_ENV" | head -1)
        [ -n "$token" ] && echo "Reusing the Claude token from the old agent ($OLD_ENV)."
    fi
    if [ -z "$token" ]; then
        echo "A link appears below. Open it, sign in to Claude and approve; copy the long token it prints."
        "$CLAUDE" setup-token < /dev/tty
        ask_secret "Paste the token (hidden): " token
        token="${token//[[:space:]]/}"
    fi
    if ! CLAUDE_CODE_OAUTH_TOKEN="$token" "$CLAUDE" -p "Reply with OK" > /dev/null 2>&1; then
        echo "Claude did not accept the token. Run 'claude setup-token' and this installer again." >&2
        exit 1
    fi
    echo "Claude sign-in works."

    step "Telegram"
    echo "1. In Telegram, message @BotFather, send /newbot and follow the steps; it gives you a token."
    ask_secret "Paste the bot token (hidden): " tg_token
    tg_token="${tg_token//[[:space:]]/}"
    echo "2. Open your new bot in Telegram and send it any message (e.g. hi), then press Enter here."
    ask "" _
    chat_id=$(curl -fsS "https://api.telegram.org/bot${tg_token}/getUpdates" \
        | python3 -c 'import json,sys; r=json.load(sys.stdin).get("result",[]); ids=[u[k]["chat"]["id"] for u in r for k in ("message","channel_post") if k in u]; print(ids[-1] if ids else "")' || true)
    if [ -z "$chat_id" ]; then
        ask "Could not find the chat automatically. Enter the chat id: " chat_id
    else
        echo "Found chat id $chat_id."
    fi

    step "Dashboard"
    password=$(head -c 18 /dev/urandom | base64 | tr -d '/+=' | cut -c1-20)
    ip=$(TOKEN=$(curl -fsS -m 2 -X PUT http://169.254.169.254/latest/api/token -H 'X-aws-ec2-metadata-token-ttl-seconds: 60' 2>/dev/null) \
         && curl -fsS -m 2 -H "X-aws-ec2-metadata-token: $TOKEN" http://169.254.169.254/latest/meta-data/public-ipv4 2>/dev/null || true)
    ask "Public address for the dashboard link [${ip:-your-ec2-ip}]: " addr
    addr="${addr:-$ip}"

    sudo install -m 600 /dev/null "$ENV_FILE"
    {
        echo "CLAUDE_CODE_OAUTH_TOKEN=$token"
        echo "TELEGRAM_BOT_TOKEN=$tg_token"
        echo "TELEGRAM_CHAT_ID=$chat_id"
        echo "DASHBOARD_ADDR=0.0.0.0:$PORT"
        echo "DASHBOARD_USER=ap"
        echo "DASHBOARD_PASSWORD=$password"
        echo "DASHBOARD_URL=http://$addr:$PORT/"
    } | sudo tee "$ENV_FILE" > /dev/null
    unset token tg_token
    echo
    echo "Dashboard login:  user ap   password $password"
    echo "(Stored in $ENV_FILE; read it later with: sudo grep DASHBOARD_PASSWORD $ENV_FILE)"
fi

step "Installing the service"
sudo mkdir -p "$APP/run" /opt/ap-investment-agent/reports
sudo install -m 755 "$SRC/target/release/ap-research" "$APP/"
sudo rm -rf "$APP/run/.claude"
sudo cp -r "$SRC/.claude" "$APP/run/"
sudo chown -R "$USER" "$APP" /opt/ap-investment-agent/reports
sed -e "s/^User=ubuntu/User=$USER/" -e "s#/home/ubuntu#$HOME#" "$SRC/deploy/ap-research.service" \
    | sudo tee /etc/systemd/system/ap-research.service > /dev/null

if systemctl list-unit-files ap-investment-agent.timer > /dev/null 2>&1; then
    echo "Retiring the old ap-investment-agent timer (its reports stay where they are)."
    sudo systemctl disable --now ap-investment-agent.timer 2> /dev/null || true
fi

sudo systemctl daemon-reload
sudo systemctl enable ap-research.service > /dev/null
sudo systemctl restart ap-research.service

step "Checking the setup"
sleep 2
"$SRC/deploy/apr" check || true
curl -fsS "http://127.0.0.1:$PORT/healthz" > /dev/null && echo "Dashboard server is up on port $PORT."

cat <<MSG

All set. Next steps:
  1. EC2 console > Security groups > inbound rule: TCP $PORT from "My IP" (not 0.0.0.0/0 if you can avoid it).
  2. Send a Telegram test:   $SRC/deploy/apr telegram-test
  3. Full trial run now (30-90 min, uses your Claude plan; sends the Telegram summary):
                             $SRC/deploy/apr run-now
     Add --no-telegram to only save a preview.
  4. Status and logs:        $SRC/deploy/apr status      journalctl -u ap-research -f
The weekly run then happens every Sunday at 07:00 IST.
MSG
