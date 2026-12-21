#!/usr/bin/env bash
set -euo pipefail

VERSION=0.4.7

usage() {
  echo "usage: $0 [destination-dir] [Linux_x86_64|Linux_arm64|Darwin_x86_64|Darwin_arm64]" >&2
  exit 2
}

root=$(cd "$(dirname "$0")/.." && pwd)
dest=${1:-${CARGO_TARGET_DIR:-$root/target}/debug}
arch=$(uname -m)
[ "$arch" = aarch64 ] && arch=arm64
platform=${2:-$(uname -s)_$arch}

case $platform in
  Linux_x86_64) sha256=43bf2d5b0faa26e267619b8c6a34cc6b97710e1486f9e23db63ddd1c2b4b766c ;;
  Linux_arm64) sha256=8b095bf3b5281da64f2829f39aab2eea41ee56b6879b83b5b0fa3e8e17098771 ;;
  Darwin_x86_64) sha256=e674fc1db3e6b84fd94c3f1903648e5c0c1819db484314fdf828b18581bc71ce ;;
  Darwin_arm64) sha256=e6d35056d9c56c5b01f5440143d7105165cea57c844f5e8e4f721f215823c1a5 ;;
  *) usage ;;
esac

stamp=$dest/.mcpjungle-version
if [ -x "$dest/mcpjungle" ] && [ "$(cat "$stamp" 2>/dev/null)" = "$VERSION $platform" ]; then
  echo "$dest/mcpjungle"
  exit 0
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl --fail --silent --show-error --location --retry 3 --output "$work/archive.tar.gz" \
  "https://github.com/mcpjungle/MCPJungle/releases/download/$VERSION/mcpjungle_$platform.tar.gz"
if command -v sha256sum >/dev/null; then
  actual=$(sha256sum "$work/archive.tar.gz" | cut -d ' ' -f 1)
else
  actual=$(shasum -a 256 "$work/archive.tar.gz" | cut -d ' ' -f 1)
fi
if [ "$actual" != "$sha256" ]; then
  echo "checksum mismatch for mcpjungle_$platform.tar.gz: $actual" >&2
  exit 1
fi

tar -xzf "$work/archive.tar.gz" -C "$work" mcpjungle LICENSE
mkdir -p "$dest"
install -m 644 "$work/LICENSE" "$dest/mcpjungle.LICENSE"
install -m 755 "$work/mcpjungle" "$dest/mcpjungle.new"
mv -f "$dest/mcpjungle.new" "$dest/mcpjungle"
echo "$VERSION $platform" >"$stamp"
echo "$dest/mcpjungle"
