#!/usr/bin/env python3
"""Run Python unittest suites in parallel across worker processes.

Discovers every test matching `*_test.py` under the target directory (identical
to `python3 -m unittest discover`) and executes each test case in parallel using
`ProcessPoolExecutor` so subprocess-heavy tests (like `apps/ios/release`) finish
in ~1-4s instead of ~15-19s.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import os
import sys
import time
import unittest
from pathlib import Path


def _walk_tests(suite: unittest.TestSuite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from _walk_tests(item)
        else:
            yield item


def _run_test_id(args: tuple[str, str]) -> dict:
    start_dir, test_id = args
    if start_dir not in sys.path:
        sys.path.insert(0, start_dir)
    suite = unittest.defaultTestLoader.loadTestsFromName(test_id)
    result = unittest.TestResult()
    t0 = time.monotonic()
    suite.run(result)
    dt = time.monotonic() - t0
    return {
        "id": test_id,
        "ok": result.wasSuccessful(),
        "dt": dt,
        "errors": [(str(t), tb) for t, tb in result.errors],
        "failures": [(str(t), tb) for t, tb in result.failures],
        "skipped": [(str(t), reason) for t, reason in result.skipped],
        "unexpected_successes": [str(t) for t in result.unexpectedSuccesses],
        "tests_run": result.testsRun,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Run unittest discovery in parallel.")
    parser.add_argument("start_dir", help="Directory to discover tests in.")
    parser.add_argument("-p", "--pattern", default="*_test.py", help="Filename pattern.")
    parser.add_argument("--jobs", type=int, default=None, help="Worker process count.")
    parser.add_argument("--serial", action="store_true", help="Run serially in one process.")
    args = parser.parse_args()

    start_dir = str(Path(args.start_dir).resolve())
    sys.path.insert(0, start_dir)

    t0 = time.monotonic()
    loader = unittest.TestLoader()
    suite = loader.discover(start_dir, pattern=args.pattern)

    if args.serial:
        runner = unittest.TextTestRunner(verbosity=1)
        res = runner.run(suite)
        return 0 if res.wasSuccessful() else 1

    # Surface test-discovery / module-import errors immediately with their real
    # tracebacks instead of passing `_FailedTest` IDs to worker processes.
    if loader.errors:
        for err in loader.errors:
            sys.stderr.write(f"\nDISCOVERY ERROR:\n{err}\n")
        return 1

    discovered = list(_walk_tests(suite))
    if not discovered:
        print(f"No tests discovered in {args.start_dir} matching {args.pattern}", file=sys.stderr)
        return 1

    failed_discovery = [t for t in discovered if type(t).__name__ == "_FailedTest"]
    if failed_discovery:
        res = unittest.TestResult()
        for t in failed_discovery:
            t.run(res)
        for test_name, tb in res.errors + res.failures:
            sys.stderr.write(f"\nDISCOVERY ERROR: {test_name}\n{tb}\n")
        return 1

    test_ids = [t.id() for t in discovered]
    workers = args.jobs or max(1, min(os.cpu_count() or 4, len(test_ids)))
    results: list[dict] = []
    with concurrent.futures.ProcessPoolExecutor(max_workers=workers) as pool:
        for res in pool.map(_run_test_id, [(start_dir, tid) for tid in test_ids]):
            results.append(res)

    dt = time.monotonic() - t0
    total_run = sum(r["tests_run"] for r in results)
    total_errors = sum(len(r["errors"]) for r in results)
    total_failures = sum(len(r["failures"]) for r in results)
    total_skipped = sum(len(r["skipped"]) for r in results)
    total_unexpected = sum(len(r["unexpected_successes"]) for r in results)
    all_ok = all(r["ok"] for r in results)

    for r in results:
        for test_name, tb in r["errors"]:
            sys.stderr.write(f"\nERROR: {test_name}\n{tb}\n")
        for test_name, tb in r["failures"]:
            sys.stderr.write(f"\nFAIL: {test_name}\n{tb}\n")
        for test_name in r["unexpected_successes"]:
            sys.stderr.write(f"\nUNEXPECTED SUCCESS: {test_name}\n")

    if not all_ok or total_errors or total_failures or total_unexpected:
        print(
            f"python tests: FAILED ({total_run} run, {total_failures} failed, "
            f"{total_errors} errors, {total_unexpected} unexpected successes, "
            f"{total_skipped} skipped in {dt:.2f}s)",
            file=sys.stderr,
        )
        return 1

    total_passed = total_run - total_skipped
    slowest = max(results, key=lambda r: r["dt"])
    skip_str = f", {total_skipped} skipped" if total_skipped else ""
    print(
        f"python tests: {total_passed} passed{skip_str} in {dt:.2f}s "
        f"(workers={workers}, slowest={slowest['id'].rsplit('.', 1)[-1]} {slowest['dt']:.2f}s)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
