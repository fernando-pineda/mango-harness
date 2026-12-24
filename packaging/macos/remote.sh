#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 4 ] || [ $# -gt 5 ]; then
  cat >&2 <<'USAGE'
usage: packaging/macos/remote.sh <nomac | ssh-host> <build> <update-public-key> <out-folder> [dmg-out]

Builds the macOS part of a release from the current commit on a Mac (either the nomac cloud Mac
service when the first argument is "nomac", or an SSH host) and brings it back to <out-folder>.
When [dmg-out] (or MH_DMG_OUT) is provided, also builds, signs, notarizes and staples the
drag-and-drop .dmg installer and copies it back to [dmg-out].

It takes the variables of build-app.sh. The files they name are only on that Mac while it signs,
in a private temporary folder that goes away also when a step fails.
USAGE
  exit 2
fi

host=$1 build=$2 key=$3 out=${4%/}
dmg_out=${5:-${MH_DMG_OUT:-}}
partial=$out.partial
dmg_partial=${dmg_out:+$dmg_out.partial}
root=$(cd "$(dirname "$0")/../.." && pwd)
started_nomac=0
work=""

if [ -e "$out" ]; then
  echo "$out already exists" >&2
  exit 1
fi
if [ -n "$dmg_out" ] && [ -e "$dmg_out" ]; then
  echo "$dmg_out already exists" >&2
  exit 1
fi

if [ "$host" = nomac ]; then
  if ! command -v nomac >/dev/null 2>&1; then
    echo "nomac CLI is not installed or not on PATH" >&2
    exit 1
  fi
  # shellcheck disable=SC2029
  on_mac() { nomac ssh -- "$@"; }
else
  # shellcheck disable=SC2029
  on_mac() { ssh "$host" "$@"; }
fi

nomac_state() {
  local raw
  raw=$(nomac status --json 2>/dev/null) || {
    echo "none"
    return 0
  }
  python3 -c '
import json, sys
text = sys.stdin.read().strip()
if not text:
    print("ready")
    raise SystemExit
try:
    data = json.loads(text)
except Exception:
    print("ready")
    raise SystemExit
state = (data.get("session") or {}).get("state") or data.get("state") or "unknown"
print(state)
' <<<"$raw"
}

cleanup() {
  rm -rf "$partial" ${dmg_partial:+"$dmg_partial"}
  if [ -n "$work" ]; then
    on_mac "rm -rf $(printf '%q' "$work")" >/dev/null 2>&1 || true
  fi
  if [ "$started_nomac" -eq 1 ]; then
    nomac stop --wait 60 >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

if [ "$host" = nomac ]; then
  state=$(nomac_state)
  if [ "$state" != ready ]; then
    if [ "$state" != provisioning ] && [ "$state" != starting ]; then
      started_nomac=1
    fi
    nomac start --wait 600 --idle-timeout 600
    state=$(nomac_state)
    if [ "$state" = provisioning ] || [ "$state" = starting ]; then
      nomac start --wait 600 --idle-timeout 600
      state=$(nomac_state)
    fi
    if [ "$state" != ready ]; then
      echo "nomac session did not become ready (state: $state)" >&2
      exit 1
    fi
  fi
fi

work=$(on_mac 'mktemp -d')
work_q=$(printf '%q' "$work")
git -C "$root" archive --format=tar HEAD | on_mac "tar -x -m -f - -C $work_q"

on_mac "bash -s -- $(printf '%q ' "$work" "$build" "$key")" <<'BUILD'
set -euo pipefail
export PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$HOME/Library/Caches/mango-harness-build
command -v cargo >/dev/null ||
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
cd "$1"
packaging/stage.sh "$2" "$3" stage
BUILD

remote_dmg=""
if [ -n "$dmg_out" ]; then
  remote_dmg="$work/mango-harness-$build-macos-aarch64.dmg"
fi

if [ -n "${MH_SIGN_P12:-}" ]; then
  on_mac "cat >$work_q/sign.sh" <<'SIGN'
set -euo pipefail
secrets=$(mktemp -d)
trap 'rm -rf "$secrets"' EXIT
tar -x -f - -C "$secrets"
export MH_SIGN_P12=$secrets/$2 MH_SIGN_P12_PASSWORD=$secrets/$3 MH_NOTARY_KEY=$secrets/$4
export MH_NOTARY_KEY_ID=$5 MH_NOTARY_ISSUER_ID=$6
cd "$(dirname "$0")"
if [ -n "${7:-}" ]; then
  packaging/macos/build-app.sh "$1" stage "$7"
else
  packaging/macos/build-app.sh "$1" stage
fi
SIGN
  files=() names=()
  for file in "$MH_SIGN_P12" "$MH_SIGN_P12_PASSWORD" "$MH_NOTARY_KEY"; do
    names+=("$(basename "$file")")
    files+=(-C "$(cd "$(dirname "$file")" && pwd)" "$(basename "$file")")
  done
  tar -c -h -f - "${files[@]}" |
    on_mac "bash $work_q/sign.sh $(printf '%q ' "$build" "${names[@]}" "$MH_NOTARY_KEY_ID" "$MH_NOTARY_ISSUER_ID" "$remote_dmg")"
else
  if [ -n "$remote_dmg" ]; then
    on_mac "cd $work_q && packaging/macos/build-app.sh $(printf '%q' "$build") stage $(printf '%q' "$remote_dmg")"
  else
    on_mac "cd $work_q && packaging/macos/build-app.sh $(printf '%q' "$build") stage"
  fi
fi

rm -rf "$partial"
mkdir -p "$partial"
on_mac "COPYFILE_DISABLE=1 tar --no-mac-metadata -c -f - -C $work_q/stage ." | tar -x -f - -C "$partial"

if [ -n "$dmg_out" ]; then
  mkdir -p "$(dirname "$dmg_out")"
  rm -f "$dmg_partial"
  on_mac "cat $(printf '%q' "$remote_dmg")" >"$dmg_partial"
  if [ ! -s "$dmg_partial" ]; then
    echo "remote DMG $remote_dmg is missing or empty" >&2
    exit 1
  fi
fi

mv "$partial" "$out"
if [ -n "$dmg_out" ]; then
  mv "$dmg_partial" "$dmg_out"
fi
