#!/usr/bin/env python3
import argparse
import hashlib
import os
import plistlib
import re
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

import checks


def run(*command, stderr=subprocess.PIPE, **options):
    result = subprocess.run(
        [str(part) for part in command], stdout=subprocess.PIPE, stderr=stderr, **options
    )
    if result.returncode:
        output = (result.stdout + (result.stderr or b"")).decode(errors="replace").strip()
        sys.exit(f"{command[0]} {command[1]} failed\n{output[-4000:]}")
    return result.stdout


def stop_on(problems):
    problems = list(problems)
    if problems:
        sys.exit("\n".join(["This build cannot be released:", *(f"- {item}" for item in problems)]))


def read_profile(path):
    profile = plistlib.loads(run("security", "cms", "-D", "-i", path))
    granted = profile["Entitlements"]
    granted.pop("keychain-access-groups", None)
    team = granted["com.apple.developer.team-identifier"]
    bundle_id = granted["application-identifier"][len(team) + 1 :]
    signers = {hashlib.sha1(data).hexdigest().upper() for data in profile["DeveloperCertificates"]}
    return bundle_id, {"path": path, "entitlements": granted, "signers": signers}


def read_single_line(path, label):
    value = path.read_text().strip()
    if not value or "\n" in value:
        sys.exit(f"{path.name} must hold only a single-line {label}")
    return value


def read_sentry_dsn(path):
    dsn = read_single_line(path, "Sentry DSN")
    if not re.match(r"^https://[^@\s]+@[^/\s]+/\S+$", dsn):
        sys.exit(f"{path.name} does not look like an https Sentry DSN")
    return dsn


def read_sentry_env(path):
    found = {}
    for raw_line in path.read_text().splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        match = re.match(r"^(?:export\s+)?(\w+)=(.*)$", line)
        if not match:
            continue
        key, value = match.group(1), match.group(2).strip()
        if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
            value = value[1:-1]
        found[key] = value
    required = ("SENTRY_ORG", "SENTRY_PROJECT", "SENTRY_AUTH_TOKEN")
    for key in required:
        if not found.get(key):
            sys.exit(f"{path.name} has no {key}")
    env = {key: found[key] for key in required}
    if found.get("SENTRY_URL"):
        env["SENTRY_URL"] = found["SENTRY_URL"]
    return env


def format_sentry_xcconfig(dsn):
    # In Xcode .xcconfig files, `//` starts a comment even inside values; escape via a build variable.
    escaped = dsn.replace("//", "$(MH_SLASH)$(MH_SLASH)")
    return f"MH_SLASH = /\nMH_SENTRY_DSN = {escaped}\n"


def archive(version, build, derived_data, out, sentry_dsn=None):
    path = out / "MangoHarness.xcarchive"
    command = [
        "xcodebuild",
        "-project", checks.IOS / "MangoHarness.xcodeproj",
        "-scheme", "MangoHarness",
        "-configuration", "Release",
        "-destination", "generic/platform=iOS",
        "-derivedDataPath", derived_data,
        "-archivePath", path,
        f"MARKETING_VERSION={version}",
        f"CURRENT_PROJECT_VERSION={build}",
        "CODE_SIGNING_ALLOWED=NO",
    ]
    with tempfile.TemporaryDirectory() as config_dir:
        if sentry_dsn:
            xcconfig = Path(config_dir) / "sentry.xcconfig"
            xcconfig.write_text(format_sentry_xcconfig(sentry_dsn))
            command += ["-xcconfig", xcconfig]
        command.append("archive")
        with open(out / "archive.log", "wb") as log:
            code = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT).returncode
    if code:
        sys.exit(f"xcodebuild archive failed, see {log.name}")
    return path, next((path / "Products/Applications").glob("*.app"))


def quoted(value):
    return '"' + str(value).replace("\\", "\\\\").replace('"', '\\"') + '"'


def security(*commands):
    run("security", "-i", input="".join(f"{command}\n" for command in commands).encode())


@contextmanager
def signing_identity(certificate, password_file):
    with tempfile.TemporaryDirectory() as folder:
        keychain = Path(folder) / "release.keychain-db"
        password = secrets.token_hex(24)
        certificate_password = password_file.read_text().strip()
        if "\n" in certificate_password:
            sys.exit(f"{password_file.name} must hold only the password")
        search_list = re.findall(r'"(.+)"', run("security", "list-keychains", "-d", "user").decode())
        try:
            security(
                f"create-keychain -p {password} {quoted(keychain)}",
                f"unlock-keychain -p {password} {quoted(keychain)}",
                f"import {quoted(certificate)} -k {quoted(keychain)} -f pkcs12"
                f" -P {quoted(certificate_password)} -T /usr/bin/codesign",
                f"set-key-partition-list -S apple-tool:,apple: -s -k {password} {quoted(keychain)}",
            )
            run("security", "list-keychains", "-d", "user", "-s", keychain, *search_list)
            found = run("security", "find-identity", "-p", "codesigning", keychain).decode()
            identities = set(re.findall(r"\b[0-9A-F]{40}\b", found))
            if len(identities) != 1:
                sys.exit(f"{certificate.name} has {len(identities)} signing identities, expected 1")
            yield identities.pop(), keychain
        finally:
            restore = ["security", "list-keychains", "-d", "user", "-s", *search_list]
            for command in (restore, ["security", "delete-keychain", str(keychain)]):
                subprocess.run(command, capture_output=True)


def sign_framework(path, identity, keychain):
    run("codesign", "--force", "--sign", identity, "--keychain", keychain, path)


def embedded_frameworks(app):
    found = []
    for root in [*sorted(app.glob("PlugIns/*.appex")), app]:
        frameworks_dir = root / "Frameworks"
        if not frameworks_dir.is_dir():
            continue
        for item in sorted(frameworks_dir.iterdir()):
            if item.suffix in (".framework", ".dylib"):
                found.append(item)
    return found


def sign(bundle, profile, identity, keychain):
    if identity not in profile["signers"]:
        sys.exit(f"{profile['path'].name} does not accept this certificate")
    (bundle / "embedded.mobileprovision").write_bytes(profile["path"].read_bytes())
    with tempfile.NamedTemporaryFile(suffix=".plist") as file:
        file.write(plistlib.dumps(profile["entitlements"]))
        file.flush()
        run(
            "codesign", "--force", "--sign", identity, "--keychain", keychain,
            "--entitlements", file.name, bundle,
        )
    signed = plistlib.loads(run("codesign", "-d", "--entitlements", "-", "--xml", bundle))
    if signed != profile["entitlements"]:
        sys.exit(f"{bundle.name} was not signed with the entitlements of its profile")


def package(app, ipa):
    with tempfile.TemporaryDirectory() as folder:
        payload = Path(folder) / "Payload"
        payload.mkdir()
        run("ditto", app, payload / app.name)
        run("ditto", "-c", "-k", "--norsrc", "--keepParent", payload, ipa)


def package_dsyms(archive_path, destination):
    dsyms_dir = archive_path / "dSYMs"
    run("ditto", "-c", "-k", "--norsrc", "--keepParent", dsyms_dir, destination)


def upload_dsyms(archive_path, sentry_env):
    env = {**os.environ, **sentry_env}
    run(
        "sentry-cli", "debug-files", "upload",
        archive_path / "dSYMs",
        env=env,
    )


def read_account(path):
    found = dict(re.findall(r"^(?:export )?(\w+)=[\"']?(.*?)[\"']?$", path.read_text(), re.M))
    try:
        return found["ASC_KEY_ID"], found["ASC_ISSUER_ID"]
    except KeyError as missing:
        sys.exit(f"{path.name} has no {missing}")


def validate(ipa, key, account):
    key_id, issuer = account
    output = run(
        "xcrun", "altool", "--validate-app", ipa, "--p8-file-path", key,
        "--api-key", key_id, "--api-issuer", issuer, stderr=subprocess.STDOUT,
    ).decode(errors="replace")
    if re.search(r"^\W*error\b", output, re.M | re.I):
        sys.exit(f"App Store Connect refused the ipa\n{output.strip()[-4000:]}")


def arguments():
    parser = argparse.ArgumentParser(description="Archive, check, sign and package the iPhone app.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--build", required=True)
    parser.add_argument("--out", required=True, type=Path, help="a new folder for the archive and the ipa")
    parser.add_argument("--certificate", required=True, type=Path, help="distribution certificate, .p12")
    parser.add_argument("--certificate-password", required=True, type=Path, help="file with its password")
    parser.add_argument("--profile", required=True, type=Path, action="append", help="one per bundle id")
    parser.add_argument("--names", type=Path, help="file with more names the app must not contain")
    parser.add_argument("--asc-key", type=Path, help="App Store Connect key, .p8, to validate the ipa")
    parser.add_argument("--asc-env", type=Path, help="file with ASC_KEY_ID and ASC_ISSUER_ID")
    parser.add_argument("--sentry-dsn", type=Path, help="file with https Sentry DSN for crash reporting")
    parser.add_argument("--sentry-env", type=Path, help="file with SENTRY_ORG, SENTRY_PROJECT, SENTRY_AUTH_TOKEN to upload dSYMs")
    options = parser.parse_args()
    if options.out.exists():
        parser.error(f"{options.out} already exists")
    if bool(options.asc_key) != bool(options.asc_env):
        parser.error("--asc-key and --asc-env go together")
    if options.version != checks.workspace_version():
        parser.error(f"the workspace is at version {checks.workspace_version()}")
    return options


def main():
    options = arguments()
    for name in (signal.SIGTERM, signal.SIGHUP, signal.SIGQUIT):
        signal.signal(name, lambda *_: sys.exit("interrupted"))
    names = [line.strip().lower() for line in options.names.open() if line.strip()] if options.names else ()
    account = read_account(options.asc_env) if options.asc_env else None
    sentry_dsn = read_sentry_dsn(options.sentry_dsn) if options.sentry_dsn else None
    sentry_env = read_sentry_env(options.sentry_env) if options.sentry_env else None
    if sentry_env and not shutil.which("sentry-cli"):
        sys.exit("sentry-cli is required on PATH when --sentry-env is given")
    profiles = dict(read_profile(path) for path in options.profile)
    problems = list(checks.icon())
    for bundle_id, profile in profiles.items():
        problems += checks.entitlements(bundle_id, profile["entitlements"])
    stop_on(problems)

    options.out.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as folder:
        derived_data = Path(folder)
        archive_path, app = archive(
            options.version, options.build, derived_data, options.out, sentry_dsn=sentry_dsn
        )
        dsn_problems = []
        if sentry_dsn and checks.read_info(app).get("MHSentryDSN") != sentry_dsn:
            dsn_problems.append("Info.plist: MHSentryDSN did not expand to the configured Sentry DSN")
        stop_on(
            [
                *checks.dsyms(archive_path),
                *dsn_problems,
                *checks.archived(app, derived_data, options.version, options.build, names),
            ]
        )
    print(f"archived and checked {options.version} ({options.build})")

    bundles = {}
    for bundle in [*sorted(app.glob("PlugIns/*.appex")), app]:
        bundles[bundle] = checks.read_info(bundle)["CFBundleIdentifier"]
    stop_on([f"there is no profile for {item}" for item in bundles.values() if item not in profiles])
    with signing_identity(options.certificate, options.certificate_password) as (identity, keychain):
        for framework in embedded_frameworks(app):
            sign_framework(framework, identity, keychain)
        for bundle, bundle_id in bundles.items():
            sign(bundle, profiles[bundle_id], identity, keychain)
    run("codesign", "--verify", "--deep", "--strict", app)
    print("signed", *bundles.values())

    ipa = options.out / f"MangoHarness-{options.version}-{options.build}.ipa"
    dsyms_zip = options.out / f"MangoHarness-{options.version}-{options.build}.dSYMs.zip"
    package(app, ipa)
    package_dsyms(archive_path, dsyms_zip)
    if account:
        validate(ipa, options.asc_key, account)
        print("validated by App Store Connect")
    if sentry_env:
        upload_dsyms(archive_path, sentry_env)
        print("uploaded dSYMs to Sentry")
    print(ipa)
    print(dsyms_zip)


if __name__ == "__main__":
    main()
