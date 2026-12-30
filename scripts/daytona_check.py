#!/usr/bin/env python3
"""Ultra-fast warm Daytona runner for Mango Harness `scripts/check.sh`.

Reuses a persistent Daytona sandbox backed by a pre-baked toolchain image,
syncs only changed/deleted workspace files (preserving unchanged mtimes so
Cargo incremental caches stay hot), serializes concurrent runs via `flock`,
and supports clean-room `--full` / `--release` verification in ephemeral
sandboxes that are always deleted on exit.
"""

from __future__ import annotations

import argparse
import getpass
import hashlib
import io
import json
import os
import re
import secrets
import shlex
import shutil
import signal
import stat
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCKERFILE_DIR = ROOT / "scripts" / "daytona"
DOCKERFILE_PATH = DOCKERFILE_DIR / "Dockerfile"
TOOLCHAIN_FILE = ROOT / "rust-toolchain.toml"
CACHE_DIR = Path(os.environ.get("XDG_CACHE_HOME") or (Path.home() / ".cache")) / "mango-harness-check"

BOOTSTRAP_VERSION = "3"
REMOTE_USER = "runner"
REMOTE_HOME = "/home/runner"
REMOTE_REPO = "/home/runner/repo"
REMOTE_PATH_ENV = (
    "/home/runner/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
)
SYNC_MISMATCH_EXIT = 42
SYNC_ACK_PREFIX = "__MH_SYNC_APPLIED__ "
MISMATCH_MARKER = "__MH_SYNC_MISMATCH_MANIFEST__"

DEFAULT_CPU = os.environ.get("MH_DAYTONA_CPU", "16")
DEFAULT_MEMORY = os.environ.get("MH_DAYTONA_MEMORY", "32768")
DEFAULT_DISK = os.environ.get("MH_DAYTONA_DISK", "32768")
DEFAULT_IDLE_TIMEOUT = os.environ.get("MH_DAYTONA_IDLE_TIMEOUT", "15m")
DEFAULT_LIFECYCLE_TIMEOUT = os.environ.get("MH_DAYTONA_LIFECYCLE_TIMEOUT", "24h")

# Inline remote Python script executed via `daytona sandbox exec --user runner`.
# Reads `<header-json>\n<gzip-tar-delta>` from stdin under an exclusive flock,
# verifies the expected base manifest digest (returning exit 42 + real remote
# manifest on mismatch), applies only changed/deleted paths without touching
# unchanged file mtimes, emits an explicit apply-ACK line, and runs the
# requested check command in the same exec.
REMOTE_SYNC_AND_RUN_PY = r"""
import fcntl, io, json, os, shutil, subprocess, sys, tarfile, time

REPO = os.path.realpath("/home/runner/repo")
LOCK_FILE = "/home/runner/.mh-check.lock"
MANIFEST_FILE = "/home/runner/.mh-sync-manifest.json"
DIGEST_FILE = "/home/runner/.mh-sync-digest"
MISMATCH_MARKER = "__MH_SYNC_MISMATCH_MANIFEST__"
SYNC_ACK_PREFIX = "__MH_SYNC_APPLIED__ "

stdin = sys.stdin.buffer
header_line = stdin.readline()
if not header_line:
    sys.stderr.write("remote sync: empty header\n")
    sys.exit(2)
header = json.loads(header_line.decode("utf-8"))
tar_bytes = stdin.read()

os.makedirs(REPO, exist_ok=True)
lock_fd = open(LOCK_FILE, "a")
try:
    fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
except BlockingIOError:
    sys.stderr.write("[daytona] waiting for another check holding the sandbox lock...\n")
    sys.stderr.flush()
    fcntl.flock(lock_fd, fcntl.LOCK_EX)

t0 = time.monotonic()
cur_digest = ""
if os.path.exists(DIGEST_FILE):
    with open(DIGEST_FILE, "r", encoding="utf-8") as f:
        cur_digest = f.read().strip()

expected_base = header.get("expected_base", "")
force_full = bool(header.get("force_full", False))

if not force_full and expected_base != cur_digest:
    manifest = {}
    if os.path.exists(MANIFEST_FILE):
        with open(MANIFEST_FILE, "r", encoding="utf-8") as f:
            manifest = json.load(f)
    sys.stdout.write(MISMATCH_MARKER + "\n")
    sys.stdout.write(json.dumps({"digest": cur_digest, "files": manifest}))
    sys.stdout.flush()
    sys.exit(42)

def normalize_rel(raw):
    rel = raw
    while rel.startswith("./"):
        rel = rel[2:]
    if not rel or rel.startswith("/") or "\\" in rel:
        raise ValueError(f"unsafe path: {raw}")
    parts = [p for p in rel.split("/") if p != ""]
    if not parts or any(p in (".", "..") for p in parts):
        raise ValueError(f"unsafe path: {raw}")
    return "/".join(parts)

def ensure_no_symlink_ancestors(full):
    cur = os.path.dirname(full)
    while cur != REPO:
        if os.path.commonpath([REPO, cur]) != REPO:
            raise ValueError(f"ancestor escapes repo: {cur}")
        if os.path.islink(cur):
            raise ValueError(f"symlink ancestor not allowed: {cur}")
        parent = os.path.dirname(cur)
        if parent == cur:
            raise ValueError(f"ancestor escaped root: {cur}")
        cur = parent

def safe_path(raw):
    rel = normalize_rel(raw)
    full = os.path.join(REPO, rel)
    if os.path.commonpath([REPO, full]) != REPO or full == REPO:
        raise ValueError(f"path escapes repo: {raw}")
    ensure_no_symlink_ancestors(full)
    return full

def validate_symlink_target(full, linkname):
    if os.path.isabs(linkname):
        raise ValueError(f"absolute symlink target not allowed: {linkname}")
    resolved = os.path.normpath(os.path.join(os.path.dirname(full), linkname))
    if os.path.commonpath([REPO, resolved]) != REPO:
        raise ValueError(f"symlink target escapes repo: {linkname}")

deleted = header.get("deleted", [])
for rel in deleted:
    full = safe_path(rel)
    if os.path.lexists(full):
        if os.path.isdir(full) and not os.path.islink(full):
            shutil.rmtree(full)
        else:
            os.unlink(full)
        parent = os.path.dirname(full)
        while parent != REPO and os.path.commonpath([REPO, parent]) == REPO:
            try:
                os.rmdir(parent)
            except OSError:
                break
            parent = os.path.dirname(parent)

applied = 0
if tar_bytes:
    with tarfile.open(fileobj=io.BytesIO(tar_bytes), mode="r:gz") as tf:
        for member in tf.getmembers():
            if member.isdir():
                continue
            full = safe_path(member.name)
            parent = os.path.dirname(full)
            os.makedirs(parent, exist_ok=True)
            ensure_no_symlink_ancestors(full)
            if os.path.lexists(full):
                if os.path.isdir(full) and not os.path.islink(full):
                    shutil.rmtree(full)
                else:
                    os.unlink(full)
            if member.issym():
                validate_symlink_target(full, member.linkname)
                os.symlink(member.linkname, full)
            elif member.isfile():
                src = tf.extractfile(member)
                assert src is not None
                with open(full, "wb") as dst:
                    shutil.copyfileobj(src, dst)
                os.chmod(full, member.mode & 0o777)
            else:
                raise ValueError(f"unsupported tar entry type for {member.name}")
            applied += 1

new_manifest = header.get("manifest")
new_digest = header.get("new_digest", "")
if new_manifest is not None:
    tmp_m = MANIFEST_FILE + ".tmp"
    with open(tmp_m, "w", encoding="utf-8") as f:
        json.dump(new_manifest, f, separators=(",", ":"))
    os.replace(tmp_m, MANIFEST_FILE)
    tmp_d = DIGEST_FILE + ".tmp"
    with open(tmp_d, "w", encoding="utf-8") as f:
        f.write(new_digest)
    os.replace(tmp_d, DIGEST_FILE)

sync_ms = int((time.monotonic() - t0) * 1000)
print(f"{SYNC_ACK_PREFIX}{new_digest}", flush=True)
if header.get("sync_only"):
    print(f"[daytona] synced {applied} changed, {len(deleted)} deleted in {sync_ms}ms", flush=True)
    sys.exit(0)

print(f"[daytona] remote apply: {applied} changed, {len(deleted)} deleted in {sync_ms}ms", flush=True)
cmd = header["cmd"]
env = os.environ.copy()
env.update(header.get("env", {}))
res = subprocess.run(cmd, cwd=REPO, env=env)
sys.exit(res.returncode)
"""


def log(msg: str) -> None:
    sys.stderr.write(f"[daytona-check] {msg}\n")
    sys.stderr.flush()


def sanitize_name(raw: str) -> str:
    cleaned = re.sub(r"[^a-z0-9-]+", "-", raw.lower()).strip("-")
    return cleaned[:24] or "user"


def default_sandbox_name() -> str:
    env_name = os.environ.get("MH_DAYTONA_SANDBOX")
    if env_name:
        return env_name
    user = sanitize_name(getpass.getuser())
    return f"mh-check-{user}"


def read_rust_toolchain() -> str:
    text = TOOLCHAIN_FILE.read_text(encoding="utf-8")
    m = re.search(r'channel\s*=\s*"([^"]+)"', text)
    if not m:
        raise RuntimeError(f"Could not parse channel from {TOOLCHAIN_FILE}")
    channel = m.group(1)
    if not re.fullmatch(r"[A-Za-z0-9._-]+", channel):
        raise RuntimeError(f"Invalid toolchain channel in {TOOLCHAIN_FILE}: {channel!r}")
    return channel


def compute_image_name() -> tuple[str, str]:
    toolchain = read_rust_toolchain()
    dockerfile_bytes = DOCKERFILE_PATH.read_bytes()
    h = hashlib.sha256()
    h.update(BOOTSTRAP_VERSION.encode())
    h.update(b"\0")
    h.update(toolchain.encode())
    h.update(b"\0")
    h.update(dockerfile_bytes)
    digest = h.hexdigest()[:10]
    return f"mh-check-base-{digest}", toolchain


def atomic_write_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=path.name + ".", suffix=".tmp", dir=str(path.parent))
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(text)
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def run_daytona(
    args: list[str],
    *,
    capture: bool = True,
    check: bool = True,
    input_bytes: bytes | None = None,
) -> subprocess.CompletedProcess:
    cmd = ["daytona", *args]
    res = subprocess.run(
        cmd,
        input=input_bytes,
        stdout=subprocess.PIPE if capture else None,
        stderr=subprocess.PIPE if capture else None,
    )
    if check and res.returncode != 0:
        err = (res.stderr or b"").decode("utf-8", errors="replace").strip()
        out = (res.stdout or b"").decode("utf-8", errors="replace").strip()
        detail = err or out or f"exit {res.returncode}"
        raise RuntimeError(f"`{' '.join(cmd)}` failed: {detail}")
    return res


def daytona_json(args: list[str], *, check: bool = True) -> dict | list | None:
    res = run_daytona([*args, "--output", "json"], capture=True, check=check)
    if res.returncode != 0:
        return None
    text = (res.stdout or b"").decode("utf-8", errors="replace").strip()
    if not text:
        return None
    return json.loads(text)


def find_sandbox_by_name(name: str) -> dict | None:
    data = daytona_json(["sandbox", "list"])
    items = data.get("items", []) if isinstance(data, dict) else (data or [])
    for item in items:
        if item.get("name") == name and item.get("status") != "deleted":
            return item
    return None


def find_image_by_name(name: str) -> dict | None:
    data = daytona_json(["image", "list"])
    items = data.get("items", []) if isinstance(data, dict) else (data or [])
    for item in items:
        if item.get("name") == name:
            return item
    return None


def ensure_base_image() -> str | None:
    image_name, toolchain = compute_image_name()
    existing = find_image_by_name(image_name)
    if existing:
        status = existing.get("status") or existing.get("state") or "ready"
        if str(status).lower() in ("ready", "active", "available", "succeeded", "built", ""):
            return image_name
    log(f"building reusable Daytona base image `{image_name}` (Rust {toolchain} + apt + mold, one-time)...")
    t0 = time.monotonic()
    with tempfile.TemporaryDirectory() as tmp:
        ctx = Path(tmp)
        raw_df = DOCKERFILE_PATH.read_text(encoding="utf-8")
        dockerfile_text = re.sub(
            r"^ARG RUST_TOOLCHAIN=.*$",
            f"ARG RUST_TOOLCHAIN={toolchain}",
            raw_df,
            count=1,
            flags=re.MULTILINE,
        )
        (ctx / "Dockerfile").write_text(dockerfile_text, encoding="utf-8")
        res = run_daytona(
            ["image", "build", image_name, "--context", str(ctx), "--dockerfile", "Dockerfile", "--timeout", "15m"],
            capture=True,
            check=False,
        )
        if res.returncode != 0:
            err = (res.stderr or b"").decode("utf-8", errors="replace").strip()
            log(f"warning: base image build failed ({err}); falling back to runtime provisioning on daytona-base")
            return None
    log(f"base image `{image_name}` built in {time.monotonic() - t0:.1f}s")
    return image_name


def provision_fallback_sandbox(sbx_id: str, toolchain: str) -> None:
    log(f"provisioning fallback sandbox `{sbx_id}` (apt + mold + Rust {toolchain})...")
    t0 = time.monotonic()
    q_tc = shlex.quote(toolchain)
    script = f"""set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends -o Dpkg::Options::="--force-unsafe-io" \
  ca-certificates curl git build-essential pkg-config mold python3 zip unzip \
  libvulkan1 libwayland-dev libxkbcommon-dev mesa-vulkan-drivers \
  poppler-utils ffmpeg \
  libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-bad gstreamer1.0-libav \
  libasound2-dev libudev-dev >/dev/null
id -u {REMOTE_USER} >/dev/null 2>&1 || useradd -m -s /bin/bash {REMOTE_USER}
mkdir -p {REMOTE_REPO} {REMOTE_HOME}/.cargo
printf '[target.x86_64-unknown-linux-gnu]\\nrustflags = ["-C", "link-arg=-fuse-ld=mold"]\\n' > {REMOTE_HOME}/.cargo/config.toml
chown -R {REMOTE_USER}:{REMOTE_USER} {REMOTE_HOME}
su - {REMOTE_USER} -c '
  set -euo pipefail
  TC={q_tc}
  if [ ! -x "$HOME/.cargo/bin/rustup" ]; then
    curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain "$TC" --component rustfmt,clippy >/dev/null 2>&1
  else
    "$HOME/.cargo/bin/rustup" toolchain install "$TC" --component rustfmt,clippy --no-self-update >/dev/null 2>&1
    "$HOME/.cargo/bin/rustup" default "$TC" >/dev/null 2>&1
  fi
'
"""
    run_daytona(["sandbox", "exec", sbx_id, "--user", "root", "--timeout", "15m", "--", "bash", "-c", script], capture=False)
    log(f"fallback provisioning finished in {time.monotonic() - t0:.1f}s")


def ensure_remote_toolchain(sbx_id: str, toolchain: str) -> None:
    stamp_expected = f"v{BOOTSTRAP_VERSION}:{toolchain}"
    q_stamp = shlex.quote(stamp_expected)
    q_tc = shlex.quote(toolchain)
    check_cmd = (
        f'if [ "$(cat {REMOTE_HOME}/.mh-bootstrap-stamp 2>/dev/null)" = {q_stamp} ] '
        f'&& [ -x {REMOTE_HOME}/.cargo/bin/cargo ]; then exit 0; else exit 1; fi'
    )
    res = run_daytona(
        ["sandbox", "exec", sbx_id, "--timeout", "1m", "--", "bash", "-c", check_cmd],
        capture=True,
        check=False,
    )
    if res.returncode == 0:
        return
    probe = run_daytona(
        [
            "sandbox",
            "exec",
            sbx_id,
            "--user",
            "root",
            "--timeout",
            "1m",
            "--",
            "bash",
            "-c",
            f'id -u {REMOTE_USER} >/dev/null 2>&1 && command -v mold >/dev/null 2>&1 && command -v ffmpeg >/dev/null 2>&1 && command -v pdftoppm >/dev/null 2>&1 && command -v zip >/dev/null 2>&1',
        ],
        capture=True,
        check=False,
    )
    if probe.returncode != 0:
        provision_fallback_sandbox(sbx_id, toolchain)
    else:
        fix_tc = f"""set -euo pipefail
mkdir -p {REMOTE_REPO} {REMOTE_HOME}/.cargo
if [ ! -f {REMOTE_HOME}/.cargo/config.toml ]; then
  printf '[target.x86_64-unknown-linux-gnu]\\nrustflags = ["-C", "link-arg=-fuse-ld=mold"]\\n' > {REMOTE_HOME}/.cargo/config.toml
fi
export PATH="{REMOTE_HOME}/.cargo/bin:$PATH"
TC={q_tc}
if ! rustc --version 2>/dev/null | grep -Fq " $TC "; then
  rustup toolchain install "$TC" --component rustfmt,clippy --no-self-update >/dev/null 2>&1
  rustup default "$TC" >/dev/null 2>&1
fi
"""
        run_daytona(
            ["sandbox", "exec", sbx_id, "--user", REMOTE_USER, "--timeout", "10m", "--", "bash", "-c", fix_tc],
            capture=False,
        )

    run_daytona(
        [
            "sandbox",
            "exec",
            sbx_id,
            "--user",
            REMOTE_USER,
            "--timeout",
            "1m",
            "--",
            "bash",
            "-c",
            f'printf "%s\\n" {q_stamp} > {REMOTE_HOME}/.mh-bootstrap-stamp',
        ],
        capture=True,
    )


def wake_or_create_sandbox(
    name: str,
    *,
    use_image: bool,
    cpu: str,
    memory: str,
    disk: str,
) -> tuple[str, bool]:
    """Return (sandbox_id, newly_created)."""
    toolchain = read_rust_toolchain()
    for _attempt in range(3):
        sbx = find_sandbox_by_name(name)
        if sbx is None:
            break
        sbx_id = sbx["id"]
        status = str(sbx.get("status") or "").lower()
        if status == "running":
            return sbx_id, False
        if status == "paused":
            t0 = time.monotonic()
            log(f"resuming paused warm sandbox `{name}` ({sbx_id})...")
            run_daytona(["sandbox", "resume", sbx_id, "--timeout", "5m"], capture=True)
            log(f"resumed in {time.monotonic() - t0:.2f}s")
            return sbx_id, False
        if status == "stopped":
            t0 = time.monotonic()
            log(f"starting stopped warm sandbox `{name}` ({sbx_id})...")
            run_daytona(["sandbox", "start", sbx_id, "--timeout", "5m"], capture=True)
            log(f"started in {time.monotonic() - t0:.2f}s")
            return sbx_id, False
        if status in ("pausing", "starting", "stopping", "resuming", "queued", "booting"):
            log(f"sandbox `{name}` is `{status}`; waiting...")
            run_daytona(["sandbox", "wait", sbx_id, "--timeout", "5m"], capture=True, check=False)
            time.sleep(1)
            continue
        if status in ("error", "failed", "deleted", "archived", "destroyed"):
            log(f"warm sandbox `{name}` is in terminal state `{status}`; recreating...")
            run_daytona(["sandbox", "delete", sbx_id, "--yes"], capture=True, check=False)
            break
        raise RuntimeError(
            f"warm sandbox `{name}` ({sbx_id}) is in unexpected state `{status}`; "
            f"run `scripts/check-daytona.sh --sandbox {name} --reset` to recreate it"
        )
    else:
        raise RuntimeError(f"warm sandbox `{name}` did not settle into a usable state after waiting")

    image = ensure_base_image() if use_image else None
    t0 = time.monotonic()
    cmd = [
        "sandbox",
        "create",
        "--name",
        name,
        "--persistent",
        "--cpu",
        cpu,
        "--cpu-max",
        cpu,
        "--memory",
        memory,
        "--memory-max",
        memory,
        "--disk",
        disk,
        "--lifecycle-timeout",
        DEFAULT_LIFECYCLE_TIMEOUT,
        "--on-lifecycle-timeout",
        "pause",
        "--idle-timeout",
        DEFAULT_IDLE_TIMEOUT,
        "--on-idle-timeout",
        "pause",
        "--label",
        "purpose=mango-harness-check",
    ]
    if image:
        cmd.extend(["--image", image])
    created = daytona_json(cmd)
    assert isinstance(created, dict)
    sbx_id = created["id"]
    log(
        f"created persistent warm sandbox `{name}` ({sbx_id}, {cpu}c/{memory}MiB, "
        f"image={image or 'daytona-base'}) in {time.monotonic() - t0:.1f}s"
    )
    if not image:
        ensure_remote_toolchain(sbx_id, toolchain)
    return sbx_id, True


def collect_local_manifest() -> tuple[dict[str, list], str]:
    """Return ({relpath: [mode_int, sha256_or_linktarget]}, manifest_digest)."""
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    stat_cache_file = CACHE_DIR / "stat-cache.json"
    stat_cache: dict[str, list] = {}
    if stat_cache_file.exists():
        try:
            stat_cache = json.loads(stat_cache_file.read_text(encoding="utf-8"))
        except Exception:
            stat_cache = {}

    raw = subprocess.check_output(
        ["git", "ls-files", "-z", "-co", "--exclude-standard"],
        cwd=ROOT,
    )
    paths = [p.decode("utf-8", errors="surrogateescape") for p in raw.split(b"\0") if p]

    manifest: dict[str, list] = {}
    new_stat_cache: dict[str, list] = {}
    for rel in sorted(set(paths)):
        full = ROOT / rel
        try:
            st = os.lstat(full)
        except FileNotFoundError:
            continue
        if stat.S_ISLNK(st.st_mode):
            target = os.readlink(full)
            manifest[rel] = [0o120777, f"link:{target}"]
            continue
        if not stat.S_ISREG(st.st_mode):
            continue
        mode = stat.S_IMODE(st.st_mode)
        cache_key = f"{ROOT}:{rel}"
        cached = stat_cache.get(cache_key)
        if cached and cached[0] == st.st_mtime_ns and cached[1] == st.st_size:
            digest = cached[2]
        else:
            h = hashlib.sha256()
            with open(full, "rb") as f:
                while True:
                    chunk = f.read(1 << 16)
                    if not chunk:
                        break
                    h.update(chunk)
            digest = h.hexdigest()
        new_stat_cache[cache_key] = [st.st_mtime_ns, st.st_size, digest]
        manifest[rel] = [mode, digest]

    try:
        atomic_write_text(stat_cache_file, json.dumps(new_stat_cache, separators=(",", ":")))
    except OSError:
        pass

    canonical = json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode("utf-8")
    manifest_digest = hashlib.sha256(canonical).hexdigest()[:24]
    return manifest, manifest_digest


def remote_cache_path(sbx_id: str) -> Path:
    return CACHE_DIR / f"remote-{sbx_id}.json"


def load_cached_remote(sbx_id: str) -> tuple[str, dict[str, list]]:
    path = remote_cache_path(sbx_id)
    if not path.exists():
        return "", {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return str(data.get("digest", "")), dict(data.get("files", {}))
    except Exception:
        return "", {}


def save_cached_remote(sbx_id: str, digest: str, files: dict[str, list]) -> None:
    try:
        atomic_write_text(
            remote_cache_path(sbx_id),
            json.dumps({"digest": digest, "files": files}, separators=(",", ":")),
        )
    except OSError:
        pass


def build_delta_tar(changed_paths: list[str]) -> bytes:
    if not changed_paths:
        return b""
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz", compresslevel=1) as tf:
        for rel in changed_paths:
            full = ROOT / rel
            st = os.lstat(full)
            info = tarfile.TarInfo(name=rel)
            if stat.S_ISLNK(st.st_mode):
                info.type = tarfile.SYMTYPE
                info.linkname = os.readlink(full)
                tf.addfile(info)
            else:
                info.size = st.st_size
                info.mode = stat.S_IMODE(st.st_mode)
                with open(full, "rb") as f:
                    tf.addfile(info, f)
    return buf.getvalue()


def compute_changed_files_local(base_ref: str | None) -> tuple[str, list[str]]:
    base = base_ref
    if not base:
        probe = subprocess.run(
            ["git", "rev-parse", "--verify", "--quiet", "origin/main"],
            cwd=ROOT,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        base = "origin/main" if probe.returncode == 0 else "HEAD"
    diff_raw = subprocess.check_output(["git", "diff", "--no-renames", "-z", "--name-only", base], cwd=ROOT)
    untracked_raw = subprocess.check_output(["git", "ls-files", "-z", "--others", "--exclude-standard"], cwd=ROOT)
    files = sorted({
        p.decode("utf-8", errors="surrogateescape")
        for p in (diff_raw.split(b"\0") + untracked_raw.split(b"\0"))
        if p
    })
    return base, files


def sandbox_id_cache_path(name: str) -> Path:
    suffix = hashlib.sha256(name.encode("utf-8")).hexdigest()[:8]
    return CACHE_DIR / f"sbx-id-{sanitize_name(name)}-{suffix}.txt"


def load_cached_sandbox_id(name: str) -> str | None:
    path = sandbox_id_cache_path(name)
    if not path.exists():
        return None
    val = path.read_text(encoding="utf-8").strip()
    return val or None


def save_cached_sandbox_id(name: str, sbx_id: str) -> None:
    try:
        atomic_write_text(sandbox_id_cache_path(name), sbx_id + "\n")
    except OSError:
        pass


def clear_cached_sandbox_id(name: str) -> None:
    try:
        sandbox_id_cache_path(name).unlink(missing_ok=True)
    except OSError:
        pass


def _is_sandbox_unavailable_error(err_text: str) -> bool:
    lower = err_text.lower()
    if "traceback (most recent call last)" in lower or "remote sync:" in lower:
        return False
    markers = (
        "not running",
        "paused",
        "stopped",
        "not found",
        "404",
        "sandbox",
        "unavailable",
        "connection refused",
        "deleted",
    )
    return any(m in lower for m in markers)


def sync_and_exec(
    sbx_id: str,
    cmd: list[str],
    *,
    extra_env: dict[str, str] | None = None,
    sync_only: bool = False,
    timeout: str = "15m",
    return_transport_error: bool = False,
    expect_empty_remote: bool = False,
    active_proc_holder: list[subprocess.Popen] | None = None,
) -> tuple[int, bool] | int:
    t_local = time.monotonic()
    local_manifest, local_digest = collect_local_manifest()
    expected_digest, remote_files = load_cached_remote(sbx_id)

    for attempt in range(2):
        # If we have no local cache for an existing sandbox (e.g. fresh machine
        # connecting to a warm sandbox), probe the remote manifest first with a
        # 0-byte tar instead of uploading the full repo only to hit exit 42.
        probing_existing = attempt == 0 and not expected_digest and not expect_empty_remote
        if probing_existing:
            changed: list[str] = []
            deleted: list[str] = []
            tar_bytes = b""
            send_expected = "__PROBE_REMOTE_MANIFEST__"
        else:
            changed = [p for p, meta in local_manifest.items() if remote_files.get(p) != meta]
            deleted = [p for p in remote_files.keys() if p not in local_manifest]
            tar_bytes = build_delta_tar(changed)
            send_expected = expected_digest
        local_ms = int((time.monotonic() - t_local) * 1000)

        if probing_existing:
            log(f"probing existing sandbox manifest (scan {local_ms}ms)...")
        elif attempt == 0:
            kb = len(tar_bytes) / 1024.0
            log(
                f"sync plan: {len(changed)} changed ({kb:.1f} KiB), {len(deleted)} deleted "
                f"(scan {local_ms}ms)"
            )
        else:
            kb = len(tar_bytes) / 1024.0
            log(f"resynced against actual sandbox state: {len(changed)} changed ({kb:.1f} KiB), {len(deleted)} deleted")

        header = {
            "expected_base": send_expected,
            "new_digest": local_digest,
            "deleted": deleted,
            "manifest": local_manifest,
            "cmd": cmd,
            "env": {"PATH": REMOTE_PATH_ENV, **(extra_env or {})},
            "sync_only": sync_only,
            "force_full": False,
        }
        payload = (json.dumps(header, separators=(",", ":")) + "\n").encode("utf-8") + tar_bytes

        exec_args = [
            "daytona",
            "sandbox",
            "exec",
            sbx_id,
            "--user",
            REMOTE_USER,
            "--cwd",
            REMOTE_HOME,
            "--timeout",
            timeout,
            "--env",
            f"PATH={REMOTE_PATH_ENV}",
            "--",
            "python3",
            "-u",
            "-c",
            REMOTE_SYNC_AND_RUN_PY,
        ]

        # Stream stdout live while writing stdin on a dedicated thread (prevents
        # pipe deadlocks if the CLI writes stderr before draining stdin).
        capture_err = return_transport_error or probing_existing
        proc = subprocess.Popen(
            exec_args,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE if capture_err else None,
        )
        if active_proc_holder is not None:
            active_proc_holder.clear()
            active_proc_holder.append(proc)
        assert proc.stdin is not None and proc.stdout is not None

        def _feed_stdin() -> None:
            try:
                assert proc.stdin is not None
                proc.stdin.write(payload)
                proc.stdin.close()
            except BrokenPipeError:
                pass

        writer = threading.Thread(target=_feed_stdin, daemon=True)
        writer.start()

        err_chunks: list[bytes] = []

        def _drain_stderr() -> None:
            if proc.stderr is None:
                return
            while True:
                chunk = proc.stderr.read(4096)
                if not chunk:
                    break
                err_chunks.append(chunk)

        err_reader = threading.Thread(target=_drain_stderr, daemon=True)
        err_reader.start()

        first_line = proc.stdout.readline()
        if first_line.strip() == MISMATCH_MARKER.encode("utf-8"):
            rest = proc.stdout.read()
            writer.join(timeout=5)
            err_reader.join(timeout=5)
            proc.wait()
            if attempt == 1:
                raise RuntimeError("Sandbox sync manifest mismatch persisted after resync")
            remote_state = json.loads(rest.decode("utf-8"))
            expected_digest = str(remote_state.get("digest", ""))
            remote_files = dict(remote_state.get("files", {}))
            save_cached_remote(sbx_id, expected_digest, remote_files)
            continue

        sync_acked = False
        saw_remote_output = bool(first_line)
        ack_prefix_bytes = SYNC_ACK_PREFIX.encode("utf-8")
        if first_line:
            if first_line.startswith(ack_prefix_bytes):
                acked_digest = first_line[len(ack_prefix_bytes):].decode("utf-8", errors="replace").strip()
                sync_acked = acked_digest == local_digest
            else:
                sys.stdout.buffer.write(first_line)
                sys.stdout.buffer.flush()
        while True:
            chunk = proc.stdout.read(4096)
            if not chunk:
                break
            saw_remote_output = True
            sys.stdout.buffer.write(chunk)
            sys.stdout.buffer.flush()

        writer.join(timeout=5)
        err_reader.join(timeout=5)
        rc = proc.wait()
        if active_proc_holder is not None:
            active_proc_holder.clear()

        err_bytes = b"".join(err_chunks)
        err_text = err_bytes.decode("utf-8", errors="replace")
        if rc != 0 and not saw_remote_output and return_transport_error and _is_sandbox_unavailable_error(err_text):
            return rc, True
        if err_bytes:
            sys.stderr.buffer.write(err_bytes)
            sys.stderr.buffer.flush()
        if sync_acked:
            save_cached_remote(sbx_id, local_digest, local_manifest)
        if rc != SYNC_MISMATCH_EXIT:
            return (rc, False) if return_transport_error else rc

    return (1, False) if return_transport_error else 1


def warm_up_sandbox(sbx_id: str) -> None:
    """Warm cargo registry + target dirs in short phased execs to avoid SSE timeouts."""
    log("syncing workspace and warming cargo caches (one-time per fresh warm sandbox)...")
    t0 = time.monotonic()
    rc = sync_and_exec(sbx_id, ["true"], sync_only=True, timeout="10m", expect_empty_remote=True)
    if rc != 0:
        raise RuntimeError(f"initial sync failed with exit {rc}")

    phases = [
        ("fetch crates", "cargo fetch --locked", True),
        (
            "build rust test targets",
            "cargo test --locked --workspace --no-run && scripts/fetch-mcpjungle.sh target/debug >/dev/null",
            False,
        ),
        (
            "warm clippy cache",
            "CARGO_TARGET_DIR=target/clippy cargo clippy --locked --workspace --all-targets -- -D warnings || true",
            False,
        ),
        (
            "warm ios-contract cache",
            "cargo build --quiet --locked --manifest-path apps/ios/contract/Cargo.toml --target-dir target/ios-contract",
            False,
        ),
    ]
    for label, shell_cmd, required in phases:
        tp = time.monotonic()
        log(f"bootstrap phase: {label}...")
        res = run_daytona(
            [
                "sandbox",
                "exec",
                sbx_id,
                "--user",
                REMOTE_USER,
                "--cwd",
                REMOTE_REPO,
                "--timeout",
                "10m",
                "--env",
                f"PATH={REMOTE_PATH_ENV}",
                "--",
                "bash",
                "-euo",
                "pipefail",
                "-c",
                shell_cmd,
            ],
            capture=False,
            check=False,
        )
        log(f"bootstrap phase `{label}` finished (rc={res.returncode}) in {time.monotonic() - tp:.1f}s")
        if required and res.returncode != 0:
            raise RuntimeError(f"required bootstrap phase `{label}` failed with exit {res.returncode}")
    log(f"warm sandbox bootstrap complete in {time.monotonic() - t0:.1f}s")


def run_clean_room_full(
    *,
    use_image: bool,
    cpu: str,
    memory: str,
    disk: str,
    serial: bool,
) -> int:
    """Create an ephemeral non-persistent sandbox, run full check.sh, and always delete it."""
    toolchain = read_rust_toolchain()
    image = ensure_base_image() if use_image else None
    ephemeral_name = f"mh-full-{int(time.time())}-{os.getpid()}-{secrets.token_hex(2)}"
    t0 = time.monotonic()

    cmd = [
        "sandbox",
        "create",
        "--name",
        ephemeral_name,
        "--cpu",
        cpu,
        "--cpu-max",
        cpu,
        "--memory",
        memory,
        "--memory-max",
        memory,
        "--disk",
        disk,
        "--lifecycle-timeout",
        "1h",
        "--on-lifecycle-timeout",
        "delete",
        "--label",
        "purpose=mango-harness-full-check",
    ]
    if image:
        cmd.extend(["--image", image])

    created = daytona_json(cmd)
    assert isinstance(created, dict)
    sbx_id = created["id"]
    log(
        f"created ephemeral clean-room sandbox `{ephemeral_name}` ({sbx_id}, "
        f"image={image or 'daytona-base'}) in {time.monotonic() - t0:.1f}s"
    )

    cleaned = False
    active_proc: list[subprocess.Popen] = []

    def cleanup() -> None:
        nonlocal cleaned
        if cleaned:
            return
        cleaned = True
        for proc in list(active_proc):
            try:
                proc.terminate()
                proc.wait(timeout=3)
            except Exception:
                try:
                    proc.kill()
                except Exception:
                    pass
        log(f"deleting ephemeral sandbox `{sbx_id}`...")
        res = run_daytona(["sandbox", "delete", sbx_id, "--yes"], capture=True, check=False)
        if res.returncode != 0:
            err = (res.stderr or b"").decode("utf-8", errors="replace").strip()
            log(f"warning: failed to delete ephemeral sandbox `{sbx_id}`: {err}")
        try:
            remote_cache_path(sbx_id).unlink(missing_ok=True)
        except OSError:
            pass

    handled_sigs = [s for s in (signal.SIGINT, signal.SIGTERM, getattr(signal, "SIGHUP", None)) if s is not None]
    prev_handlers = {s: signal.getsignal(s) for s in handled_sigs}

    def handle_sig(signum, _frame):
        for s in handled_sigs:
            signal.signal(s, signal.SIG_IGN)
        cleanup()
        sys.exit(128 + signum)

    for s in handled_sigs:
        signal.signal(s, handle_sig)
    try:
        if not image:
            ensure_remote_toolchain(sbx_id, toolchain)
        check_cmd = ["scripts/check.sh", "--serial" if serial else "--parallel"]
        rc = sync_and_exec(
            sbx_id,
            check_cmd,
            timeout="20m",
            expect_empty_remote=True,
            active_proc_holder=active_proc,
        )
        assert isinstance(rc, int)
        log(f"clean-room full check finished (rc={rc}) in {time.monotonic() - t0:.1f}s total")
        return rc
    finally:
        for s, handler in prev_handlers.items():
            signal.signal(s, handler)
        cleanup()


def cmd_status(name: str) -> int:
    image_name, toolchain = compute_image_name()
    img = find_image_by_name(image_name)
    sbx = find_sandbox_by_name(name)
    print(f"Toolchain:   {toolchain}")
    print(f"Base image:  {image_name} ({'present' if img else 'not built yet'})")
    if not sbx:
        print(f"Sandbox:     {name} (not created)")
        return 0
    sbx_id = sbx["id"]
    print(
        f"Sandbox:     {name} ({sbx_id}) status={sbx.get('status')} "
        f"cpu={sbx.get('cpu')} mem={sbx.get('memory_mib')}MiB disk={sbx.get('disk_mib')}MiB "
        f"region={sbx.get('region_id')}"
    )
    if str(sbx.get("status", "")).lower() == "running":
        res = run_daytona(
            [
                "sandbox",
                "exec",
                sbx_id,
                "--user",
                REMOTE_USER,
                "--timeout",
                "30s",
                "--",
                "bash",
                "-c",
                "du -sh /home/runner/repo/target /home/runner/.cargo 2>/dev/null || true; df -h / | tail -n 1",
            ],
            capture=True,
            check=False,
        )
        if res.returncode == 0 and res.stdout:
            print(res.stdout.decode("utf-8", errors="replace").strip())
    return 0


def cmd_pause(name: str) -> int:
    sbx = find_sandbox_by_name(name)
    if not sbx:
        log(f"warm sandbox `{name}` does not exist")
        return 0
    sbx_id = sbx["id"]
    if str(sbx.get("status", "")).lower() == "paused":
        log(f"warm sandbox `{name}` ({sbx_id}) is already paused")
        return 0
    t0 = time.monotonic()
    run_daytona(["sandbox", "pause", sbx_id, "--timeout", "5m"], capture=True)
    log(f"paused `{name}` ({sbx_id}) in {time.monotonic() - t0:.1f}s")
    return 0


def cmd_clean(name: str, *, clean_image: bool) -> int:
    sbx = find_sandbox_by_name(name)
    if sbx:
        sbx_id = sbx["id"]
        run_daytona(["sandbox", "delete", sbx_id, "--yes"], capture=True)
        remote_cache_path(sbx_id).unlink(missing_ok=True)
        clear_cached_sandbox_id(name)
        log(f"deleted warm sandbox `{name}` ({sbx_id})")
    else:
        clear_cached_sandbox_id(name)
        log(f"warm sandbox `{name}` not found")
    if clean_image:
        image_name, _ = compute_image_name()
        img = find_image_by_name(image_name)
        if img:
            res = run_daytona(["image", "delete", image_name, "--yes"], capture=True, check=False)
            if res.returncode == 0:
                log(f"deleted base image `{image_name}`")
            else:
                err = (res.stderr or b"").decode("utf-8", errors="replace").strip()
                log(f"note: kept shared base image `{image_name}` ({err})")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="scripts/check-daytona.sh",
        description="Run Mango Harness checks on Daytona with warm incremental caching.",
    )
    parser.add_argument("--sandbox", default=default_sandbox_name(), help="Persistent warm sandbox name.")
    parser.add_argument("--cpu", default=DEFAULT_CPU, help=f"Sandbox CPU cores (default {DEFAULT_CPU}).")
    parser.add_argument("--memory", default=DEFAULT_MEMORY, help=f"Sandbox memory MiB (default {DEFAULT_MEMORY}).")
    parser.add_argument("--disk", default=DEFAULT_DISK, help=f"Sandbox disk MiB (default {DEFAULT_DISK}).")
    parser.add_argument("--no-image", action="store_true", help="Skip pre-baked Daytona image; provision on daytona-base.")
    parser.add_argument("--serial", action="store_true", help="Pass --serial to scripts/check.sh.")
    parser.add_argument(
        "--changed",
        nargs="?",
        const="",
        default=None,
        metavar="BASE_REF",
        help="Opt-in fast inner loop: full clippy + affected-crate tests vs BASE_REF (default origin/main).",
    )
    parser.add_argument(
        "--full",
        "--release",
        "--ephemeral",
        dest="full_clean",
        action="store_true",
        help="Clean-room full check in a fresh ephemeral sandbox (always deleted after).",
    )
    parser.add_argument("--bootstrap", action="store_true", help="Create/warm the persistent sandbox without running checks.")
    parser.add_argument("--reset", action="store_true", help="Delete and recreate the persistent warm sandbox.")
    parser.add_argument("--status", action="store_true", help="Show warm sandbox and base image status.")
    parser.add_argument("--pause", action="store_true", help="Pause the warm sandbox now.")
    parser.add_argument("--clean", action="store_true", help="Delete the persistent warm sandbox and local sync cache.")
    parser.add_argument("--clean-image", action="store_true", help="With --clean, also delete the pre-baked Daytona base image.")
    args = parser.parse_args()

    if args.full_clean and args.changed is not None:
        parser.error("--full cannot be combined with --changed")

    if not shutil.which("daytona"):
        log("error: `daytona` CLI not found in PATH")
        return 1

    if args.status:
        return cmd_status(args.sandbox)
    if args.pause:
        return cmd_pause(args.sandbox)
    if args.clean:
        return cmd_clean(args.sandbox, clean_image=args.clean_image)
    if args.full_clean:
        return run_clean_room_full(
            use_image=not args.no_image,
            cpu=args.cpu,
            memory=args.memory,
            disk=args.disk,
            serial=args.serial,
        )

    if args.reset:
        cmd_clean(args.sandbox, clean_image=False)

    t0 = time.monotonic()
    check_cmd = ["scripts/check.sh", "--serial" if args.serial else "--parallel"]
    extra_env: dict[str, str] = {}
    if args.changed is not None:
        base_ref = args.changed or None
        base_label, changed_files = compute_changed_files_local(base_ref)
        check_cmd.append("--changed")
        extra_env["MH_CHANGED_FILES"] = "\n".join(changed_files)
        extra_env["MH_CHANGED_BASE"] = base_label

    # Fast path: try executing directly on the cached warm sandbox ID without an
    # extra `daytona sandbox list` round-trip. Falls back cleanly if paused/missing.
    if not args.bootstrap and not args.reset:
        cached_id = load_cached_sandbox_id(args.sandbox)
        if cached_id:
            rc, transport_err = sync_and_exec(
                cached_id,
                check_cmd,
                extra_env=extra_env,
                timeout="15m",
                return_transport_error=True,
            )
            if not transport_err:
                log(f"end-to-end warm check finished (rc={rc}) in {time.monotonic() - t0:.2f}s")
                return rc
            log(f"cached sandbox `{cached_id}` unavailable (paused/stopped/gone); checking state...")

    sbx_id, newly_created = wake_or_create_sandbox(
        args.sandbox,
        use_image=not args.no_image,
        cpu=args.cpu,
        memory=args.memory,
        disk=args.disk,
    )
    save_cached_sandbox_id(args.sandbox, sbx_id)
    if newly_created:
        warm_up_sandbox(sbx_id)
        if args.bootstrap:
            log(f"bootstrap total: {time.monotonic() - t0:.1f}s")
            return 0
    elif args.bootstrap:
        ensure_remote_toolchain(sbx_id, read_rust_toolchain())
        warm_up_sandbox(sbx_id)
        log(f"bootstrap total: {time.monotonic() - t0:.1f}s")
        return 0

    rc = sync_and_exec(sbx_id, check_cmd, extra_env=extra_env, timeout="15m")
    assert isinstance(rc, int)
    log(f"end-to-end warm check finished (rc={rc}) in {time.monotonic() - t0:.2f}s")
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
