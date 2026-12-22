#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 4 ]; then
  cat >&2 <<'USAGE'
usage: packaging/macos/remote.sh <ssh-host> <build> <update-public-key> <out-folder>

Builds the macOS part of a release from the current commit on another Mac and brings it back to
<out-folder>. It takes the variables of build-app.sh. The files they name are only on that Mac while
it signs, in a private temporary folder that goes away also when a step fails.
USAGE
  exit 2
fi

host=$1 build=$2 key=$3 out=${4%/}
partial=$out.partial
root=$(cd "$(dirname "$0")/../.." && pwd)

if [ -e "$out" ]; then
  echo "$out already exists" >&2
  exit 1
fi

# shellcheck disable=SC2029
on_mac() { ssh "$host" "$@"; }

work=$(on_mac 'mktemp -d')
trap 'rm -rf "$partial"; on_mac "rm -rf $work"' EXIT
git -C "$root" archive --format=tar HEAD | on_mac "tar -x -m -f - -C $work"

on_mac "bash -s -- $(printf '%q ' "$work" "$build" "$key")" <<'BUILD'
set -euo pipefail
export PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$HOME/Library/Caches/mango-harness-build
command -v cargo >/dev/null ||
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
cd "$1"
packaging/stage.sh "$2" "$3" stage
BUILD

if [ -n "${MH_SIGN_P12:-}" ]; then
  on_mac "cat >$work/sign.sh" <<'SIGN'
set -euo pipefail
secrets=$(mktemp -d)
trap 'rm -rf "$secrets"' EXIT
tar -x -f - -C "$secrets"
export MH_SIGN_P12=$secrets/$2 MH_SIGN_P12_PASSWORD=$secrets/$3 MH_NOTARY_KEY=$secrets/$4
export MH_NOTARY_KEY_ID=$5 MH_NOTARY_ISSUER_ID=$6
cd "$(dirname "$0")"
packaging/macos/build-app.sh "$1" stage
SIGN
  files=() names=()
  for file in "$MH_SIGN_P12" "$MH_SIGN_P12_PASSWORD" "$MH_NOTARY_KEY"; do
    names+=("$(basename "$file")")
    files+=(-C "$(cd "$(dirname "$file")" && pwd)" "$(basename "$file")")
  done
  tar -c -h -f - "${files[@]}" |
    on_mac "bash $work/sign.sh $(printf '%q ' "$build" "${names[@]}" "$MH_NOTARY_KEY_ID" "$MH_NOTARY_ISSUER_ID")"
else
  on_mac "cd $work && packaging/macos/build-app.sh $(printf '%q' "$build") stage"
fi

rm -rf "$partial"
mkdir -p "$partial"
on_mac "COPYFILE_DISABLE=1 tar --no-mac-metadata -c -f - -C $work/stage ." | tar -x -f - -C "$partial"
mv "$partial" "$out"
