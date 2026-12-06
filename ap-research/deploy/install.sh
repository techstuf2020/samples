#!/bin/bash
# Build and install ap-research on this machine (Ubuntu, user "ubuntu"). Run from ap-research/.
set -euo pipefail
. "$HOME/.cargo/env"
cargo build --release -j2
sudo install -d -o ubuntu -g ubuntu /opt/ap-research /opt/ap-research/data /opt/ap-research/www
sudo install -m 755 target/release/ap-research /opt/ap-research/ap-research
sudo rm -rf /opt/ap-research/.claude && sudo cp -r .claude /opt/ap-research/.claude
sudo chown -R ubuntu:ubuntu /opt/ap-research/.claude
sudo cp deploy/ap-research.service /etc/systemd/system/
sudo systemctl daemon-reload
echo "Installed. Start with: sudo systemctl enable --now ap-research"
