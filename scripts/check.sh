#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

step() {
  local start=$SECONDS
  printf '\n== %s\n' "$*"
  "$@"
  printf -- '-- %s s\n' "$((SECONDS - start))"
}

ios_contract() (
  kept=apps/ios/HarnessKit/Tests/HarnessProtocolTests/Contract
  fresh=$(mktemp -d)
  trap 'rm -rf "$fresh"' EXIT
  cargo run --quiet --locked --manifest-path apps/ios/contract/Cargo.toml \
    --target-dir "${CARGO_TARGET_DIR:-target}/ios-contract" -- "$fresh"
  if ! diff -rq "$kept" "$fresh"; then
    echo 'The iOS contract is out of date: run apps/ios/contract/generate.sh and commit the result.' >&2
    exit 1
  fi
)

step cargo fmt --all --check
step cargo test --locked --package mh-checks
step python3 -m unittest discover -s apps/ios/release -p '*_test.py'
step cargo clippy --locked --workspace --all-targets -- -D warnings
step cargo test --locked --workspace --exclude mh-checks
step ios_contract
printf '\nAll checks passed in %s s\n' "$SECONDS"
