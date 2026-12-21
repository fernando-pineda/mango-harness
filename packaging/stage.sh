#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 3 ]; then
  cat >&2 <<'USAGE'
usage: packaging/stage.sh <build> <update-public-key> <out-folder> [bundled-binary]...

Builds the release binaries for this machine, downloads the pinned mcpjungle and gathers what one
platform ships in <out-folder>/bin. Pass the voxl binary as the last argument.
USAGE
  exit 2
fi

build=$1 key=$2 out=$3
shift 3
root=$(cd "$(dirname "$0")/.." && pwd)

export MH_BUILD=$build MH_UPDATE_PUBLIC_KEY=$key
cargo build --manifest-path "$root/Cargo.toml" --release -p mh-daemon -p mango-harness-desktop -p mh-cli

target=${CARGO_TARGET_DIR:-$root/target}/release
"$root/scripts/fetch-mcpjungle.sh" "$target"
mkdir -p "$out/bin"
install -m 755 "$target/mango-harnessd" "$target/mango-harness" "$target/mh" "$target/mcpjungle" "$@" "$out/bin/"
install -m 644 "$target/mcpjungle.LICENSE" "$out/bin/"
ls -l "$out/bin"
