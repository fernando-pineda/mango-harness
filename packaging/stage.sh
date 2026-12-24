#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 3 ]; then
  cat >&2 <<'USAGE'
usage: packaging/stage.sh <build> <update-public-key> <out-folder>

Builds the release binaries for this machine, gets the pinned mcpjungle and, on Linux, voxl, and
gathers what one platform ships in <out-folder>, which must not exist yet. On macOS,
packaging/macos/build-app.sh turns the result into a signed app.
USAGE
  exit 2
fi

build=$1 key=$2 out=${3%/}
root=$(cd "$(dirname "$0")/.." && pwd)

if [ -e "$out" ]; then
  echo "$out already exists" >&2
  exit 1
fi

export MH_BUILD=$build MH_UPDATE_PUBLIC_KEY=$key
if [ "$(uname -s)" = Darwin ]; then
  MACOSX_DEPLOYMENT_TARGET=$(plutil -extract LSMinimumSystemVersion raw "$root/packaging/macos/Info.plist")
  export MACOSX_DEPLOYMENT_TARGET
fi
cargo build --manifest-path "$root/Cargo.toml" --locked --release \
  -p mh-daemon -p mango-harness-desktop -p mh-cli
cargo build --manifest-path "$root/Cargo.toml" --locked --release \
  -p mh-runtime --bin mh-session

target=${CARGO_TARGET_DIR:-$root/target}/release
programs=(mango-harnessd mango-harness mh mh-session mcpjungle)
notices=(mcpjungle.LICENSE)
"$root/scripts/fetch-mcpjungle.sh" "$target"
if [ "$(uname -s)" = Linux ]; then
  if [ -n "${MH_VOXL_CACHE:-}" ] && [ -x "$MH_VOXL_CACHE/voxl" ] \
    && [ -f "$MH_VOXL_CACHE/voxl.LICENSE" ] && [ -f "$MH_VOXL_CACHE/voxl.x264-COPYING" ]; then
    install -m 755 "$MH_VOXL_CACHE/voxl" "$target/voxl"
    install -m 644 "$MH_VOXL_CACHE/voxl.LICENSE" "$MH_VOXL_CACHE/voxl.x264-COPYING" "$target/"
    "$target/voxl" --version
  else
    "$root/scripts/build-voxl.sh" "$target"
  fi
  programs+=(voxl)
  notices+=(voxl.LICENSE voxl.x264-COPYING)
fi

partial=$out.partial
trap 'rm -rf "$partial"' EXIT
rm -rf "$partial"
mkdir -p "$partial/bin" "$partial/licenses"
for program in "${programs[@]}"; do
  install -m 755 "$target/$program" "$partial/bin/"
done
for notice in "${notices[@]}"; do
  install -m 644 "$target/$notice" "$partial/bin/"
done
if [ "$(uname -s)" = Linux ]; then
  install -D -m 644 "$root/packaging/mango-harness.desktop" "$partial/share/applications/mango-harness.desktop"
  install -D -m 644 "$root/packaging/icon.png" "$partial/share/icons/hicolor/512x512/apps/mango-harness.png"
fi
install -m 644 "$root/docs/third-party.md" "$root/apps/desktop/assets/fonts/Geist-OFL.txt" "$partial/licenses/"
mv "$partial" "$out"
ls -l "$out"/*
