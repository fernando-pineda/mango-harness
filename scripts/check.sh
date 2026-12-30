#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

ROOT=$(pwd)
MODE="parallel"
SCOPE="full"
CHANGED_BASE=""
SAW_LOCAL_FLAG=0

usage() {
  cat <<'EOF'
Usage: scripts/check.sh [options]

Default: run the full check gate (fmt, scripts-tests, iOS release tests,
clippy, all workspace Rust tests including mh-checks + doctests, and iOS
contract diff) with independent steps in parallel.

Options:
  --parallel             Run independent check steps concurrently (default on >=4 CPUs)
  --serial               Run every check step sequentially in one CARGO_TARGET_DIR
  --full                 Explicit full workspace gate (default)
  --changed [base-ref]   Opt-in fast inner loop: run changed-file fmt, full workspace
                         clippy, mh-checks, and Rust tests for crates affected vs
                         base-ref (default: origin/main, fallback HEAD). Defers
                         doctests to full mode; falls back to full on root/scripts changes.
  --daytona [args...]    Run on Daytona via scripts/check-daytona.sh (forwards remaining args)
  -h, --help             Show this help
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --parallel)
      MODE="parallel"
      SAW_LOCAL_FLAG=1
      shift
      ;;
    --serial)
      MODE="serial"
      SAW_LOCAL_FLAG=1
      shift
      ;;
    --full)
      SCOPE="full"
      SAW_LOCAL_FLAG=1
      shift
      ;;
    --changed)
      SCOPE="changed"
      SAW_LOCAL_FLAG=1
      if [ $# -ge 2 ] && [[ "$2" != --* ]]; then
        CHANGED_BASE="$2"
        shift 2
      else
        shift
      fi
      ;;
    --daytona)
      if [ "$SAW_LOCAL_FLAG" = "1" ]; then
        echo "Pass flags after --daytona (e.g. scripts/check.sh --daytona --serial)." >&2
        exit 2
      fi
      shift
      exec "$ROOT/scripts/check-daytona.sh" "$@"
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

cpus() {
  nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4
}

if [ "$MODE" = "parallel" ] && [ "$(cpus)" -lt 4 ] && [ -z "${MH_CHECK_FORCE_PARALLEL:-}" ]; then
  MODE="serial"
fi

BASE_TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
CONTRACT_TARGET="${BASE_TARGET}/ios-contract"
if [ "$MODE" = "parallel" ]; then
  CLIPPY_TARGET="${BASE_TARGET}/clippy"
else
  CLIPPY_TARGET="${BASE_TARGET}"
fi

# Prefer RAM-backed tmpfs (/dev/shm) for ephemeral test temp dirs (SQLite DBs,
# temp git repos, fixture dirs) when >= 1 GiB is free. Avoids heavy fsync latency
# on persistent network/block disks without leaving temp files behind.
CLEANUP_TMP_DIR=""
CLEANUP_LOG_DIR=""
ACTIVE_PIDS=()

stop_children() {
  local pid
  for pid in ${ACTIVE_PIDS[@]+"${ACTIVE_PIDS[@]}"}; do
    kill "$pid" 2>/dev/null || true
  done
  for pid in ${ACTIVE_PIDS[@]+"${ACTIVE_PIDS[@]}"}; do
    wait "$pid" 2>/dev/null || true
  done
  ACTIVE_PIDS=()
}

cleanup_check() {
  stop_children
  [ -n "${CLEANUP_LOG_DIR:-}" ] && rm -rf "$CLEANUP_LOG_DIR"
  [ -n "${CLEANUP_TMP_DIR:-}" ] && rm -rf "$CLEANUP_TMP_DIR"
}

on_signal() {
  local sig=$1
  trap - INT TERM EXIT
  cleanup_check
  exit $((128 + sig))
}

trap cleanup_check EXIT
trap 'on_signal 2' INT
trap 'on_signal 15' TERM

if [ -z "${TMPDIR:-}" ] && [ -d /dev/shm ] && [ -w /dev/shm ]; then
  shm_avail_kb=$(df -Pk /dev/shm 2>/dev/null | awk 'NR==2 {print $4}' || true)
  if [[ "${shm_avail_kb:-}" =~ ^[0-9]+$ ]] && [ "$shm_avail_kb" -ge 1048576 ]; then
    CLEANUP_TMP_DIR=$(mktemp -d /dev/shm/mh-check-XXXXXX)
    export TMPDIR="$CLEANUP_TMP_DIR"
  fi
fi

# Compute affected scope when --changed is explicitly requested.
AFFECTED_PACKAGES=()
CHANGED_RS_FILES=()
RUN_IOS_RELEASE=1
RUN_IOS_CONTRACT=1

compute_changed_scope() {
  local plan
  plan=$(python3 - "$CHANGED_BASE" <<'PY'
import json, os, subprocess, sys

base_arg = sys.argv[1]
raw_env = os.environ.get("MH_CHANGED_FILES")
if raw_env is not None:
    changed = [line.strip() for line in raw_env.splitlines() if line.strip()]
    base_label = os.environ.get("MH_CHANGED_BASE", base_arg or "synced-diff")
else:
    base = base_arg
    if not base:
        if subprocess.run(["git", "rev-parse", "--verify", "--quiet", "origin/main"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
            base = "origin/main"
        else:
            base = "HEAD"
    base_label = base
    diff_raw = subprocess.check_output(["git", "diff", "--no-renames", "-z", "--name-only", base])
    untracked_raw = subprocess.check_output(["git", "ls-files", "-z", "--others", "--exclude-standard"])
    changed = sorted({
        p.decode("utf-8", errors="surrogateescape")
        for p in (diff_raw.split(b"\0") + untracked_raw.split(b"\0"))
        if p
    })

if not changed:
    print(json.dumps({"full": False, "base": base_label, "changed_count": 0, "packages": ["mh-checks"], "rs_files": [], "ios_release": False, "ios_contract": False}))
    sys.exit(0)

root_triggers = {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml"}
if any(p in root_triggers or p.startswith("scripts/") or p.startswith(".cargo/") for p in changed):
    print(json.dumps({"full": True, "base": base_label, "changed_count": len(changed), "reason": "workspace root or scripts changed"}))
    sys.exit(0)

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1"], text=True))
root_dir = os.path.realpath(meta["workspace_root"])
pkgs = meta["packages"]
pkg_dirs = {}
for p in pkgs:
    mdir = os.path.realpath(os.path.dirname(p["manifest_path"]))
    rel = os.path.relpath(mdir, root_dir).replace(os.sep, "/")
    pkg_dirs[p["name"]] = rel

# Build reverse dependency graph across workspace crates.
workspace_names = set(pkg_dirs.keys())
rev_deps = {name: set() for name in workspace_names}
for p in pkgs:
    pname = p["name"]
    for dep in p.get("dependencies", []):
        dname = dep["name"]
        if dname in workspace_names:
            rev_deps[dname].add(pname)

direct = set()
ios_release = False
ios_contract = False
for path in changed:
    if path.startswith("apps/ios/"):
        ios_release = True
        if "mango-harness-desktop" in workspace_names:
            # Desktop parity tests inspect Swift sources in apps/ios.
            direct.add("mango-harness-desktop")
    if path.startswith("apps/ios/contract/") or path.startswith("apps/ios/HarnessKit/Tests/HarnessProtocolTests/Contract"):
        ios_contract = True
    if path.startswith("packaging/") and "mh-update" in workspace_names:
        # mh-update packaging tests execute scripts under packaging/.
        direct.add("mh-update")
    for name, rel in pkg_dirs.items():
        if path == rel or path.startswith(rel + "/"):
            direct.add(name)

# Compute reverse transitive closure of affected Rust crates.
affected = set(direct)
stack = list(direct)
while stack:
    cur = stack.pop()
    for dep in rev_deps.get(cur, ()):
        if dep not in affected:
            affected.add(dep)
            stack.append(dep)

if "mh-protocol" in affected or "mh-fixtures" in affected:
    ios_contract = True

# mh-checks scans all apps/ and crates/ source literals; always include it.
affected.add("mh-checks")
rs_files = [p for p in changed if p.endswith(".rs") and os.path.isfile(os.path.join(root_dir, p))]

print(json.dumps({
    "full": False,
    "base": base_label,
    "changed_count": len(changed),
    "packages": sorted(affected),
    "rs_files": rs_files,
    "ios_release": ios_release,
    "ios_contract": ios_contract,
}))
PY
)
  local is_full
  is_full=$(python3 -c 'import json,sys; print("1" if json.loads(sys.argv[1])["full"] else "0")' "$plan")
  if [ "$is_full" = "1" ]; then
    local reason
    reason=$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]); print(f"{d['\''reason'\'']} ({d['\''changed_count'\'']} files vs {d['\''base'\'']})")' "$plan")
    printf '[changed mode] falling back to full workspace check: %s\n' "$reason"
    SCOPE="full"
    return
  fi

  AFFECTED_PACKAGES=()
  while IFS= read -r line; do
    [ -n "$line" ] && AFFECTED_PACKAGES+=("$line")
  done < <(python3 -c 'import json,sys; print("\n".join(json.loads(sys.argv[1])["packages"]))' "$plan")

  CHANGED_RS_FILES=()
  while IFS= read -r line; do
    [ -n "$line" ] && CHANGED_RS_FILES+=("$line")
  done < <(python3 -c 'import json,sys; print("\n".join(json.loads(sys.argv[1])["rs_files"]))' "$plan")

  RUN_IOS_RELEASE=$(python3 -c 'import json,sys; print("1" if json.loads(sys.argv[1])["ios_release"] else "0")' "$plan")
  RUN_IOS_CONTRACT=$(python3 -c 'import json,sys; print("1" if json.loads(sys.argv[1])["ios_contract"] else "0")' "$plan")
  local summary
  summary=$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]); print(f"{d['\''changed_count'\'']} files vs {d['\''base'\'']} -> packages={d['\''packages'\'']}, ios_release={d['\''ios_release'\'']}, ios_contract={d['\''ios_contract'\'']}")' "$plan")
  printf '[changed mode] %s\n' "$summary"
}

if [ "$SCOPE" = "changed" ]; then
  compute_changed_scope
fi

step_fmt() {
  if [ "$SCOPE" = "changed" ]; then
    if [ "${#CHANGED_RS_FILES[@]}" -eq 0 ]; then
      return 0
    fi
    rustfmt --edition 2024 --check "${CHANGED_RS_FILES[@]}"
  else
    cargo fmt --all --check
  fi
}

step_scripts_tests() {
  python3 -m unittest -q scripts/check_tools_test.py
}

step_ios_release() {
  if [ "$MODE" = "serial" ]; then
    python3 "$ROOT/scripts/run-py-tests.py" --serial "$ROOT/apps/ios/release"
  else
    python3 "$ROOT/scripts/run-py-tests.py" "$ROOT/apps/ios/release"
  fi
}

step_clippy() {
  # Always pass --workspace so Cargo keeps a single unified feature graph in
  # CLIPPY_TARGET; unchanged crates stay cached (~0.3s) and never trigger a
  # dependency rebuild when switching between --changed and full mode.
  CARGO_TARGET_DIR="$CLIPPY_TARGET" cargo clippy --locked --workspace --all-targets -- -D warnings
}

step_rust_tests() {
  local args=(python3 "$ROOT/scripts/run-rust-tests.py" --target-dir "$BASE_TARGET")
  if [ "$MODE" = "serial" ]; then
    args+=(--serial)
  fi
  if [ "$SCOPE" = "changed" ]; then
    local pkg
    for pkg in ${AFFECTED_PACKAGES[@]+"${AFFECTED_PACKAGES[@]}"}; do
      args+=(--run-only-package "$pkg")
    done
    # Doctests are verified by full checks; skip per-package --doc here because
    # passing `-p` to `cargo test --doc` changes Cargo feature unification.
    args+=(--no-doc)
  fi
  "${args[@]}"
}

step_ios_contract() (
  kept=apps/ios/HarnessKit/Tests/HarnessProtocolTests/Contract
  fresh=$(mktemp -d)
  trap 'rm -rf "$fresh"' EXIT
  cargo run --quiet --locked --manifest-path apps/ios/contract/Cargo.toml \
    --target-dir "$CONTRACT_TARGET" -- "$fresh"
  if ! diff -rq "$kept" "$fresh"; then
    echo 'The iOS contract is out of date: run apps/ios/contract/generate.sh and commit the result.' >&2
    exit 1
  fi
)

now_ms() {
  python3 -c 'import time; print(int(time.monotonic() * 1000))'
}

fmt_ms() {
  python3 -c 'import sys; print(f"{int(sys.argv[1]) / 1000:.2f}s")' "$1"
}

run_serial() {
  local t_all
  t_all=$(now_ms)
  run_one_serial() {
    local name=$1
    shift
    local t0
    t0=$(now_ms)
    printf '\n== %s\n' "$name"
    "$@"
    printf -- '-- %s (%s)\n' "$name" "$(fmt_ms "$(($(now_ms) - t0))")"
  }

  run_one_serial "fmt" step_fmt
  if [ "$SCOPE" = "full" ]; then
    run_one_serial "scripts-tests" step_scripts_tests
  fi
  if [ "$RUN_IOS_RELEASE" = "1" ]; then
    run_one_serial "ios-release" step_ios_release
  fi
  run_one_serial "clippy" step_clippy
  run_one_serial "rust-tests" step_rust_tests
  if [ "$RUN_IOS_CONTRACT" = "1" ]; then
    run_one_serial "ios-contract" step_ios_contract
  fi
  printf '\nAll checks passed in %s\n' "$(fmt_ms "$(($(now_ms) - t_all))")"
}

run_parallel() {
  local t_all log_dir
  t_all=$(now_ms)
  log_dir=$(mktemp -d)
  CLEANUP_LOG_DIR="$log_dir"

  local names=()
  ACTIVE_PIDS=()

  launch() {
    local name=$1
    shift
    names+=("$name")
    (
      local t0 rc
      t0=$(now_ms)
      set +e
      "$@" >"$log_dir/$name.log" 2>&1
      rc=$?
      set -e
      echo "$(($(now_ms) - t0))" >"$log_dir/$name.ms"
      echo "$rc" >"$log_dir/$name.rc"
      exit "$rc"
    ) &
    ACTIVE_PIDS+=($!)
  }

  launch "fmt" step_fmt
  if [ "$SCOPE" = "full" ]; then
    launch "scripts-tests" step_scripts_tests
  fi
  if [ "$RUN_IOS_RELEASE" = "1" ]; then
    launch "ios-release" step_ios_release
  fi
  launch "clippy" step_clippy
  launch "rust-tests" step_rust_tests
  if [ "$RUN_IOS_CONTRACT" = "1" ]; then
    launch "ios-contract" step_ios_contract
  fi

  local failed=0
  local pid
  for pid in "${ACTIVE_PIDS[@]}"; do
    if ! wait "$pid"; then
      failed=1
    fi
  done
  ACTIVE_PIDS=()

  printf '\n== Check summary (%s, %s)\n' "$SCOPE" "$MODE"
  for name in "${names[@]}"; do
    local rc ms status
    rc=$(cat "$log_dir/$name.rc" 2>/dev/null || echo 1)
    ms=$(cat "$log_dir/$name.ms" 2>/dev/null || echo 0)
    if [ "$rc" = "0" ]; then
      status="PASS"
    else
      status="FAIL"
    fi
    printf '  %-14s %-4s %s\n' "$name" "$status" "$(fmt_ms "$ms")"
    if [ "$rc" = "0" ] && { [ "$name" = "rust-tests" ] || [ "$name" = "ios-release" ]; }; then
      tail -n 1 "$log_dir/$name.log" | sed 's/^/    /'
    fi
  done

  if [ "$failed" != "0" ]; then
    for name in "${names[@]}"; do
      local rc
      rc=$(cat "$log_dir/$name.rc" 2>/dev/null || echo 1)
      if [ "$rc" != "0" ]; then
        printf '\n=== FAILED STEP: %s ===\n' "$name" >&2
        cat "$log_dir/$name.log" >&2
      fi
    done
    printf '\nChecks failed in %s\n' "$(fmt_ms "$(($(now_ms) - t_all))")" >&2
    exit 1
  fi

  printf '\nAll checks passed in %s\n' "$(fmt_ms "$(($(now_ms) - t_all))")"
}

if [ "$MODE" = "serial" ]; then
  run_serial
else
  run_parallel
fi
