#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 2 ]; then
  cat >&2 <<'USAGE'
usage: packaging/install.sh <mango-harnessd> <update-feed>

Installs the newest release of <update-feed> (a folder or an https address) for this user and
starts it as a service. <mango-harnessd> is any build of the daemon that knows the update key.
USAGE
  exit 2
fi

daemon=$1 feed=$2
here=$(cd "$(dirname "$0")" && pwd)
config=$HOME/.config/mango-harness/daemon.toml

case $feed in
  http://* | https://*) ;;
  *) feed=$(cd "$feed" && pwd) ;;
esac
setting="feed = \"$feed\""

mkdir -p "$(dirname "$config")"
touch "$config"
if ! grep -q '^\[update\]' "$config"; then
  printf '\n[update]\n%s\n' "$setting" >> "$config"
elif ! grep -qxF "$setting" "$config"; then
  echo "$config already has an [update] section with another feed, set it to: $setting" >&2
  exit 1
fi
exe=$("$daemon" install)

fill() {
  sed -e "s|@EXE@|$exe|g" -e "s|@HOME@|$HOME|g" "$1"
}

case $(uname -s) in
  Linux)
    units=$HOME/.config/systemd/user
    mkdir -p "$units"
    fill "$here/mango-harnessd.service" > "$units/mango-harnessd.service"
    systemctl --user daemon-reload
    systemctl --user enable --now mango-harnessd.service
    ;;
  Darwin)
    agent=$HOME/Library/LaunchAgents/dev.mango.harnessd.plist
    mkdir -p "$(dirname "$agent")" "$HOME/Library/Logs"
    fill "$here/dev.mango.harnessd.plist" > "$agent"
    launchctl bootout "gui/$(id -u)/dev.mango.harnessd" 2>/dev/null || true
    launchctl bootstrap "gui/$(id -u)" "$agent"
    ;;
esac
