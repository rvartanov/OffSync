#!/bin/bash
# Installeer shokz-sync + interface in ~/.local/share/shokz-sync en
# laad de launchd-agents. PYTHON wijst naar een venv met ytmusicapi.
set -euo pipefail
SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="$HOME/.local/share/shokz-sync"
PYTHON="${PYTHON:-$HOME/.local/share/applemusic-ytsync/venv/bin/python}"
mkdir -p "$DEST" "$HOME/.config/shokz-sync" "$HOME/Library/LaunchAgents"
cp "$SRC/shokz-sync.py" "$SRC/interface.py" "$DEST/"
cp -R "$SRC/static" "$SRC/i18n" "$SRC/brand" "$DEST/"
[ -f "$HOME/.config/shokz-sync/config.json" ] || cp "$SRC/config.example.json" "$HOME/.config/shokz-sync/config.json"
for name in nl.megavibe.shokz-sync nl.megavibe.shokz-sync-interface; do
  sed -e "s|__PYTHON__|$PYTHON|g" -e "s|__INSTALL_DIR__|$DEST|g" -e "s|__HOME__|$HOME|g" \
    "$SRC/launchd/$name.plist" > "$HOME/Library/LaunchAgents/$name.plist"
  launchctl bootout "gui/$(id -u)/$name" 2>/dev/null || true
  launchctl bootstrap "gui/$(id -u)" "$HOME/Library/LaunchAgents/$name.plist"
done
echo "Interface: http://localhost:8766"
