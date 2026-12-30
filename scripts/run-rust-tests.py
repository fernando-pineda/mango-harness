#!/usr/bin/env python3
"""Run Rust workspace tests with parallel binary execution and zero coverage loss.

Builds test binaries once via `cargo test --no-run --message-format=json`, then
executes all compiled test binaries concurrently while each binary runs its own
tests in-process (avoiding per-test process-spawn overhead on large binaries
such as `mango-harness-desktop`). Also runs workspace doctests so coverage
matches `cargo test --workspace` exactly.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Schedule heavier binaries first so long-running suites start immediately and
# do not form a tail at the end of the parallel wave.
HEAVY_HINTS = (
    "mango_harness",
    "providers",
    "chief",
    "agents",
    "gateway",
    "credentials",
    "background",
    "watchers",
    "logins",
    "sync",
    "mh_checks",
)

RESULT_RE = re.compile(
    r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; \d+ filtered out"
)


def weight_key(item: dict) -> tuple[int, str, str]:
    pkg, name, exe = item["pkg"], item["name"], item["exe"]
    haystack = f"{pkg}:{name}:{exe.name}"
    for idx, hint in enumerate(HEAVY_HINTS):
        if hint in haystack:
            return (idx, pkg, name)
    return (len(HEAVY_HINTS), pkg, name)


def parse_package_name(pkg_id: str, manifest_path: str | None) -> str:
    # Cargo package_id formats:
    # - "path+file:///.../crates/mh-update#0.0.30"
    # - "path+file:///.../apps/desktop#mango-harness-desktop@0.0.30"
    # - "mh-update 0.0.30 (path+file://...)"
    if "#" in pkg_id:
        before, after = pkg_id.rsplit("#", 1)
        if "@" in after:
            return after.split("@", 1)[0]
        if "/" in before:
            return before.rsplit("/", 1)[-1]
    if " " in pkg_id:
        return pkg_id.split(" ", 1)[0]
    if manifest_path:
        return Path(manifest_path).parent.name
    return pkg_id


def build_binaries(
    packages: list[str],
    exclude: list[str],
    target_dir: str | None,
) -> tuple[list[dict], dict[str, dict[str, str]], float]:
    cmd = ["cargo", "test", "--locked", "--no-run", "--message-format=json-render-diagnostics"]
    if packages:
        for pkg in packages:
            cmd.extend(["-p", pkg])
    else:
        cmd.append("--workspace")
        for pkg in exclude:
            cmd.extend(["--exclude", pkg])

    env = os.environ.copy()
    if target_dir:
        env["CARGO_TARGET_DIR"] = target_dir

    t0 = time.monotonic()
    proc = subprocess.Popen(
        cmd,
        cwd=ROOT,
        env=env,
        stdout=subprocess.PIPE,
        stderr=None,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    assert proc.stdout is not None
    binaries: list[dict] = []
    bin_exes: dict[str, dict[str, str]] = {}
    seen: set[Path] = set()
    for line in proc.stdout:
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get("reason") != "compiler-artifact":
            continue
        exe = msg.get("executable")
        if not exe:
            continue
        profile = msg.get("profile") or {}
        target = msg.get("target") or {}
        pkg_id = str(msg.get("package_id") or "")
        manifest_path = msg.get("manifest_path")
        pkg_name = parse_package_name(pkg_id, manifest_path)
        manifest_dir = Path(manifest_path).parent if manifest_path else ROOT
        if not profile.get("test"):
            if "bin" in (target.get("kind") or []):
                tname = str(target.get("name") or "")
                if tname:
                    bin_exes.setdefault(pkg_name, {})[f"CARGO_BIN_EXE_{tname}"] = exe
            continue
        exe_path = Path(exe)
        if exe_path in seen:
            continue
        seen.add(exe_path)
        binaries.append(
            {
                "pkg": pkg_name,
                "name": str(target.get("name") or exe_path.name),
                "exe": exe_path,
                "manifest_dir": manifest_dir,
            }
        )

    rc = proc.wait()
    elapsed = time.monotonic() - t0
    if rc != 0:
        sys.exit(rc)
    binaries.sort(key=weight_key)
    return binaries, bin_exes, elapsed


def prefetch_mcpjungle(binaries: list[dict]) -> None:
    connector_bins = [item["exe"] for item in binaries if item["pkg"] == "mh-connectors"]
    if not connector_bins:
        return
    # Match crates/mh-connectors/tests/support/mod.rs (`exe.parent().parent()`).
    dest = connector_bins[0].parent.parent
    script = ROOT / "scripts" / "fetch-mcpjungle.sh"
    res = subprocess.run(
        [str(script), str(dest)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if res.returncode != 0:
        sys.stderr.write(res.stdout)
        sys.stderr.write(res.stderr)
        sys.exit(res.returncode)


def run_one_binary(
    item: dict,
    bin_exes: dict[str, dict[str, str]],
    test_threads: int | None,
) -> dict:
    pkg, name, exe, manifest_dir = item["pkg"], item["name"], item["exe"], item["manifest_dir"]
    cmd = [str(exe), "--quiet"]
    if test_threads is not None:
        cmd.extend(["--test-threads", str(test_threads)])
    env = os.environ.copy()
    env["CARGO_MANIFEST_DIR"] = str(manifest_dir)
    env["CARGO_PKG_NAME"] = pkg
    env.update(bin_exes.get(pkg, {}))
    t0 = time.monotonic()
    res = subprocess.run(
        cmd,
        cwd=manifest_dir,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    dt = time.monotonic() - t0
    combined = (res.stdout or "") + (res.stderr or "")
    passed = failed = ignored = 0
    for m in RESULT_RE.finditer(combined):
        passed += int(m.group(1))
        failed += int(m.group(2))
        ignored += int(m.group(3))
    return {
        "pkg": pkg,
        "name": name,
        "exe": str(exe),
        "rc": res.returncode,
        "dt": dt,
        "passed": passed,
        "failed": failed,
        "ignored": ignored,
        "output": combined,
    }


def run_doctests(
    packages: list[str],
    exclude: list[str],
    target_dir: str | None,
) -> dict:
    cmd = ["cargo", "test", "--locked", "--doc", "--quiet"]
    if packages:
        for pkg in packages:
            cmd.extend(["-p", pkg])
    else:
        cmd.append("--workspace")
        for pkg in exclude:
            cmd.extend(["--exclude", pkg])

    env = os.environ.copy()
    if target_dir:
        env["CARGO_TARGET_DIR"] = target_dir

    t0 = time.monotonic()
    res = subprocess.run(
        cmd,
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    dt = time.monotonic() - t0
    combined = (res.stdout or "") + (res.stderr or "")
    passed = failed = ignored = 0
    for m in RESULT_RE.finditer(combined):
        passed += int(m.group(1))
        failed += int(m.group(2))
        ignored += int(m.group(3))
    return {
        "pkg": "workspace",
        "name": "doc-tests",
        "rc": res.returncode,
        "dt": dt,
        "passed": passed,
        "failed": failed,
        "ignored": ignored,
        "output": combined,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Build and run Rust test binaries in parallel.")
    parser.add_argument("-p", "--package", action="append", default=[], help="Package to build and test (repeatable).")
    parser.add_argument(
        "--run-only-package",
        action="append",
        default=[],
        help="Build with workspace feature unification, then execute only these packages' test binaries.",
    )
    parser.add_argument("--exclude", action="append", default=[], help="Package to exclude (repeatable).")
    parser.add_argument("--target-dir", default=os.environ.get("CARGO_TARGET_DIR"), help="Cargo target dir.")
    parser.add_argument("--jobs", type=int, default=None, help="Max concurrent test binaries.")
    parser.add_argument("--serial", action="store_true", help="Run test binaries sequentially.")
    parser.add_argument("--no-doc", action="store_true", help="Skip doctests.")
    args = parser.parse_args()

    t_start = time.monotonic()
    binaries, bin_exes, build_s = build_binaries(args.package, args.exclude, args.target_dir)
    if args.run_only_package:
        allowed = set(args.run_only_package)
        binaries = [item for item in binaries if item["pkg"] in allowed]
    if not binaries:
        print("No Rust test binaries found.", file=sys.stderr)
        return 1

    prefetch_mcpjungle(binaries)

    cpus = os.cpu_count() or 4
    if args.serial:
        jobs = 1
        heavy_threads = None
        connector_threads = None
        default_threads = None
    else:
        # Balance binary-level and in-binary concurrency:
        # - mango-harness-desktop (490 CPU-bound render tests) uses full CPU width.
        # - mh-connectors binaries spawn mcpjungle Go + SQLite processes per test,
        #   so capping them at 8 keeps them fast (~1.5s in tmpfs) without thrashing.
        # - Other binaries (mh-runtime, mh-daemon, unit crates) run cleanly at cpus//4.
        jobs = args.jobs or max(4, min(14, max(4, cpus // 2), len(binaries)))
        heavy_threads = cpus
        connector_threads = min(8, max(4, cpus // 4))
        default_threads = max(4, min(12, cpus // 4))

    def threads_for(item: dict) -> int | None:
        if args.serial:
            return None
        if "mango_harness" in item["exe"].name or item["pkg"] == "mango-harness-desktop":
            return heavy_threads
        if item["pkg"] == "mh-connectors":
            return connector_threads
        return default_threads

    doc_packages = args.run_only_package or args.package

    t_run = time.monotonic()
    results: list[dict] = []
    doc_result: dict | None = None

    if jobs == 1:
        for item in binaries:
            results.append(run_one_binary(item, bin_exes, threads_for(item)))
        if not args.no_doc:
            doc_result = run_doctests(doc_packages, args.exclude, args.target_dir)
    else:
        with concurrent.futures.ThreadPoolExecutor(max_workers=jobs + (0 if args.no_doc else 1)) as pool:
            doc_fut = (
                None
                if args.no_doc
                else pool.submit(run_doctests, doc_packages, args.exclude, args.target_dir)
            )
            futs = [pool.submit(run_one_binary, item, bin_exes, threads_for(item)) for item in binaries]
            for fut in concurrent.futures.as_completed(futs):
                results.append(fut.result())
            if doc_fut is not None:
                doc_result = doc_fut.result()

    run_s = time.monotonic() - t_run
    total_s = time.monotonic() - t_start

    failures = [r for r in results if r["rc"] != 0]
    if doc_result is not None and doc_result["rc"] != 0:
        failures.append(doc_result)

    for fail in failures:
        sys.stderr.write(f"\n--- FAILED: {fail['pkg']}::{fail['name']} ({fail['dt']:.2f}s) ---\n")
        sys.stderr.write(fail["output"])
        if not fail["output"].endswith("\n"):
            sys.stderr.write("\n")

    total_passed = sum(r["passed"] for r in results) + (doc_result["passed"] if doc_result else 0)
    total_failed = sum(r["failed"] for r in results) + (doc_result["failed"] if doc_result else 0)
    total_ignored = sum(r["ignored"] for r in results) + (doc_result["ignored"] if doc_result else 0)
    slowest = sorted(results, key=lambda r: r["dt"], reverse=True)[:3]
    slow_str = ", ".join(f"{r['pkg']}/{r['name']} {r['dt']:.2f}s" for r in slowest)
    doc_str = f", doc {doc_result['dt']:.2f}s" if doc_result else ""
    print(
        f"rust tests: {total_passed} passed, {total_failed} failed, {total_ignored} ignored "
        f"across {len(binaries)} binaries (build {build_s:.2f}s, run {run_s:.2f}s, total {total_s:.2f}s"
        f"{doc_str}; slowest: {slow_str})"
    )
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
