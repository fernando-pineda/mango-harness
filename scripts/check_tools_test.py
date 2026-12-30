#!/usr/bin/env python3
"""Unit tests for fast check tooling (`daytona_check.py`, `run-py-tests.py`, `run-rust-tests.py`)."""

from __future__ import annotations

import importlib.util
import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent


def _load_module(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, SCRIPTS_DIR / filename)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


daytona_check = _load_module("daytona_check", "daytona_check.py")
run_rust_tests = _load_module("run_rust_tests", "run-rust-tests.py")


class DaytonaCheckTests(unittest.TestCase):
    def _remote_script_for(self, root: Path, repo: Path) -> str:
        return daytona_check.REMOTE_SYNC_AND_RUN_PY.replace("/home/runner/repo", str(repo)).replace(
            "/home/runner", str(root)
        )

    def test_sanitize_name_normalizes_and_bounds(self):
        self.assertEqual(daytona_check.sanitize_name("Fernando.Pineda_01"), "fernando-pineda-01")
        self.assertEqual(daytona_check.sanitize_name("!!!"), "user")
        self.assertLessEqual(len(daytona_check.sanitize_name("a" * 50)), 24)
        # Distinct long names must not collide on sandbox ID cache paths.
        p1 = daytona_check.sandbox_id_cache_path("very-long-sandbox-name-prefix-one")
        p2 = daytona_check.sandbox_id_cache_path("very-long-sandbox-name-prefix-two")
        self.assertNotEqual(p1, p2)

    def test_compute_image_name_reads_rust_toolchain(self):
        image_name, toolchain = daytona_check.compute_image_name()
        self.assertRegex(toolchain, r"^\d+\.\d+\.\d+$")
        self.assertRegex(image_name, r"^mh-check-base-[0-9a-f]{10}$")

    def test_remote_sync_preserves_dotfiles_deletes_and_emits_ack(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = root / "repo"
            repo.mkdir()
            script = self._remote_script_for(root, repo)

            buf = io.BytesIO()
            with tarfile.open(fileobj=buf, mode="w:gz") as tf:
                for name, data, mode in (
                    (".gitignore", b"/target\n", 0o644),
                    ("./.github/workflows/ci.yml", b"name: CI\n", 0o644),
                    ("sub/a.txt", b"hello world\n", 0o644),
                    ("run.sh", b"#!/bin/sh\necho ok\n", 0o755),
                ):
                    ti = tarfile.TarInfo(name)
                    ti.size = len(data)
                    ti.mode = mode
                    tf.addfile(ti, io.BytesIO(data))

                ti_sym = tarfile.TarInfo("sub/link.txt")
                ti_sym.type = tarfile.SYMTYPE
                ti_sym.linkname = "a.txt"
                tf.addfile(ti_sym)

            manifest1 = {
                ".gitignore": [0o644, "h0"],
                ".github/workflows/ci.yml": [0o644, "hc"],
                "sub/a.txt": [0o644, "h1"],
                "run.sh": [0o755, "h2"],
                "sub/link.txt": [0o120777, "link:a.txt"],
            }
            header1 = {
                "expected_base": "",
                "new_digest": "digest-1",
                "deleted": [],
                "manifest": manifest1,
                "cmd": ["true"],
                "env": {},
                "sync_only": True,
                "force_full": False,
            }
            payload1 = (json.dumps(header1) + "\n").encode() + buf.getvalue()
            res = subprocess.run([sys.executable, "-c", script], input=payload1, capture_output=True)
            self.assertEqual(res.returncode, 0, res.stderr.decode())
            self.assertTrue(res.stdout.decode().startswith("__MH_SYNC_APPLIED__ digest-1\n"))
            self.assertEqual((repo / ".gitignore").read_bytes(), b"/target\n")
            self.assertEqual((repo / ".github/workflows/ci.yml").read_bytes(), b"name: CI\n")
            self.assertFalse((repo / "gitignore").exists())
            self.assertEqual((repo / "sub/a.txt").read_bytes(), b"hello world\n")
            self.assertEqual(os.readlink(repo / "sub/link.txt"), "a.txt")
            self.assertTrue(os.access(repo / "run.sh", os.X_OK))
            mtime_a = (repo / "sub/a.txt").stat().st_mtime_ns

            # Stale expected_base returns exit 42 with actual remote manifest.
            header_stale = {**header1, "expected_base": "wrong-digest"}
            res_stale = subprocess.run(
                [sys.executable, "-c", script],
                input=(json.dumps(header_stale) + "\n").encode(),
                capture_output=True,
            )
            self.assertEqual(res_stale.returncode, 42)
            lines = res_stale.stdout.decode().splitlines()
            self.assertEqual(lines[0], "__MH_SYNC_MISMATCH_MANIFEST__")
            state = json.loads(lines[1])
            self.assertEqual(state["digest"], "digest-1")
            self.assertEqual(state["files"], manifest1)

            # Incremental delete removes run.sh without touching sub/a.txt mtime.
            manifest2 = {k: v for k, v in manifest1.items() if k != "run.sh"}
            header2 = {
                "expected_base": "digest-1",
                "new_digest": "digest-2",
                "deleted": ["run.sh"],
                "manifest": manifest2,
                "cmd": ["true"],
                "env": {},
                "sync_only": True,
                "force_full": False,
            }
            res2 = subprocess.run(
                [sys.executable, "-c", script],
                input=(json.dumps(header2) + "\n").encode(),
                capture_output=True,
            )
            self.assertEqual(res2.returncode, 0, res2.stderr.decode())
            self.assertFalse((repo / "run.sh").exists())
            self.assertEqual((repo / "sub/a.txt").stat().st_mtime_ns, mtime_a)

    def test_remote_sync_rejects_traversal_dot_delete_and_symlink_escape(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = root / "repo"
            repo.mkdir()
            outside = root / "outside.txt"
            outside.write_text("keep", encoding="utf-8")
            script = self._remote_script_for(root, repo)

            def run_sync(header: dict, tar_bytes: bytes = b"") -> subprocess.CompletedProcess:
                return subprocess.run(
                    [sys.executable, "-c", script],
                    input=(json.dumps(header) + "\n").encode() + tar_bytes,
                    capture_output=True,
                )

            base_header = {
                "expected_base": "",
                "new_digest": "d1",
                "deleted": [],
                "manifest": {},
                "cmd": ["true"],
                "env": {},
                "sync_only": True,
                "force_full": False,
            }

            # Reject deleting "." or "..".
            for bad_del in (".", "..", "../outside.txt", "/etc/passwd", "sub/../.."):
                res = run_sync({**base_header, "deleted": [bad_del]})
                self.assertNotEqual(res.returncode, 0, f"should reject delete {bad_del!r}")
                self.assertTrue(repo.exists())
                self.assertTrue(outside.exists())

            # Reject tar member traversal and absolute paths.
            for bad_name in ("../escape.txt", "/etc/passwd", "a/../../escape.txt"):
                buf = io.BytesIO()
                with tarfile.open(fileobj=buf, mode="w:gz") as tf:
                    ti = tarfile.TarInfo(bad_name)
                    ti.size = 1
                    tf.addfile(ti, io.BytesIO(b"x"))
                res = run_sync(base_header, buf.getvalue())
                self.assertNotEqual(res.returncode, 0, f"should reject tar member {bad_name!r}")

            # Reject symlink targeting outside repo.
            buf_sym = io.BytesIO()
            with tarfile.open(fileobj=buf_sym, mode="w:gz") as tf:
                ti = tarfile.TarInfo("badlink")
                ti.type = tarfile.SYMTYPE
                ti.linkname = "../outside.txt"
                tf.addfile(ti)
            res_sym = run_sync(base_header, buf_sym.getvalue())
            self.assertNotEqual(res_sym.returncode, 0)

            # Reject writing through an existing symlink directory inside repo.
            os.symlink(str(root), repo / "dirlink")
            buf_via = io.BytesIO()
            with tarfile.open(fileobj=buf_via, mode="w:gz") as tf:
                ti = tarfile.TarInfo("dirlink/pwned.txt")
                ti.size = 1
                tf.addfile(ti, io.BytesIO(b"x"))
            res_via = run_sync(base_header, buf_via.getvalue())
            self.assertNotEqual(res_via.returncode, 0)
            self.assertFalse((root / "pwned.txt").exists())

            # Reject hardlink tar member.
            buf_lnk = io.BytesIO()
            with tarfile.open(fileobj=buf_lnk, mode="w:gz") as tf:
                ti = tarfile.TarInfo("hardlink")
                ti.type = tarfile.LNKTYPE
                ti.linkname = "other"
                tf.addfile(ti)
            res_lnk = run_sync(base_header, buf_lnk.getvalue())
            self.assertNotEqual(res_lnk.returncode, 0)


class RunPyTestsTest(unittest.TestCase):
    def test_parallel_runner_reports_pass_fail_unexpected_success_and_import_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "ok_test.py").write_text(
                "import unittest\n"
                "class Ok(unittest.TestCase):\n"
                "    def test_one(self): self.assertEqual(1 + 1, 2)\n"
                "    def test_two(self): self.assertTrue(True)\n",
                encoding="utf-8",
            )
            res = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "run-py-tests.py"), str(root)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertIn("2 passed", res.stdout)

            # Unexpected success must fail.
            (root / "unexp_test.py").write_text(
                "import unittest\n"
                "class Unexp(unittest.TestCase):\n"
                "    @unittest.expectedFailure\n"
                "    def test_passes(self): self.assertTrue(True)\n",
                encoding="utf-8",
            )
            res_unexp = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "run-py-tests.py"), str(root)],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_unexp.returncode, 0)
            self.assertIn("UNEXPECTED SUCCESS", res_unexp.stderr)
            (root / "unexp_test.py").unlink()

            # Discovery / syntax error must report real error cleanly.
            (root / "broken_test.py").write_text("def broken(:\n", encoding="utf-8")
            res_broken = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "run-py-tests.py"), str(root)],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_broken.returncode, 0)
            self.assertIn("SyntaxError", res_broken.stderr)
            (root / "broken_test.py").unlink()

            # Assertion failure must fail and print traceback.
            (root / "bad_test.py").write_text(
                "import unittest\n"
                "class Bad(unittest.TestCase):\n"
                "    def test_fail(self): self.assertEqual(1, 2)\n",
                encoding="utf-8",
            )
            res_fail = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "run-py-tests.py"), str(root)],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_fail.returncode, 0)
            self.assertIn("AssertionError: 1 != 2", res_fail.stderr)


class RunRustTestsUnit(unittest.TestCase):
    def test_weight_key_schedules_heavy_binaries_first(self):
        items = [
            {"pkg": "mh-i18n", "name": "mh_i18n", "exe": Path("/t/mh_i18n")},
            {"pkg": "mango-harness-desktop", "name": "mango_harness", "exe": Path("/t/mango_harness")},
            {"pkg": "mh-runtime", "name": "providers", "exe": Path("/t/providers")},
        ]
        ordered = [i["name"] for i in sorted(items, key=run_rust_tests.weight_key)]
        self.assertEqual(ordered, ["mango_harness", "providers", "mh_i18n"])

    def test_parse_package_name_handles_all_cargo_formats(self):
        self.assertEqual(
            run_rust_tests.parse_package_name("path+file:///repo/crates/mh-update#0.0.30", None),
            "mh-update",
        )
        self.assertEqual(
            run_rust_tests.parse_package_name(
                "path+file:///repo/apps/desktop#mango-harness-desktop@0.0.30", None
            ),
            "mango-harness-desktop",
        )
        self.assertEqual(
            run_rust_tests.parse_package_name("mh-cli 0.0.30 (path+file:///repo/crates/mh-cli)", None),
            "mh-cli",
        )


if __name__ == "__main__":
    unittest.main()
