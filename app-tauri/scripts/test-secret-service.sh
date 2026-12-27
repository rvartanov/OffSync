#!/bin/bash
# Try the code for the Secret Service of Linux, against one of its own: another bus, another home folder.
# Nothing of the user is read or written. Needs gnome-keyring, libsecret-tools and dbus.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
test=$(cargo test -p offsync --offline --locked --no-run --message-format=json 2>/dev/null |
  python3 -c 'import json,sys; print([p["executable"] for p in map(json.loads, sys.stdin) if p.get("executable")][-1])')
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -m 700 "$work/run" "$work/home"
env -i PATH="$PATH" HOME="$work/home" XDG_RUNTIME_DIR="$work/run" XDG_DATA_HOME="$work/home/data" \
  OFFSYNC_TEST_SECRETS=own TEST="$test" dbus-run-session -- bash -euc '
    printf made-up | gnome-keyring-daemon --unlock --components=secrets >/dev/null
    printf from-before | secret-tool store --label=old service nl.megavibe.offsync username youtube target default application rust-keyring
    "$TEST" --ignored a_sign_in_is_kept
  '
