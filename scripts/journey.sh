#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

export MANGO_HARNESS_VOXL=${MANGO_HARNESS_VOXL:-$PWD/target/bundle/voxl}
[ -x "$MANGO_HARNESS_VOXL" ] || { echo 'voxl is missing: run scripts/build-voxl.sh.' >&2; exit 1; }

cargo build --locked --bin mango-harnessd --bin mh --bin mh-fake-agent
cargo test --locked --package mh-checks --test journey -- --ignored
