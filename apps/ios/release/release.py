#!/usr/bin/env python3
import argparse
import hashlib
import plistlib
import re
import secrets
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


def archive(version, build, derived_data, out):
    path = out / "MangoHarness.xcarchive"
    with open(out / "archive.log", "wb") as log:
        code = subprocess.run(
            [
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
                "archive",
            ],
            stdout=log,
            stderr=subprocess.STDOUT,
        ).returncode
    if code:
        sys.exit(f"xcodebuild archive failed, see {log.name}")
    return next((path / "Products/Applications").glob("*.app"))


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
    profiles = dict(read_profile(path) for path in options.profile)
    problems = list(checks.icon())
    for bundle_id, profile in profiles.items():
        problems += checks.entitlements(bundle_id, profile["entitlements"])
    stop_on(problems)

    options.out.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as folder:
        derived_data = Path(folder)
        app = archive(options.version, options.build, derived_data, options.out)
        stop_on(checks.archived(app, derived_data, options.version, options.build, names))
    print(f"archived and checked {options.version} ({options.build})")

    bundles = {}
    for bundle in [*sorted(app.glob("PlugIns/*.appex")), app]:
        bundles[bundle] = checks.read_info(bundle)["CFBundleIdentifier"]
    stop_on([f"there is no profile for {item}" for item in bundles.values() if item not in profiles])
    with signing_identity(options.certificate, options.certificate_password) as (identity, keychain):
        for bundle, bundle_id in bundles.items():
            sign(bundle, profiles[bundle_id], identity, keychain)
    run("codesign", "--verify", "--deep", "--strict", app)
    print("signed", *bundles.values())

    ipa = options.out / f"MangoHarness-{options.version}-{options.build}.ipa"
    package(app, ipa)
    if account:
        validate(ipa, options.asc_key, account)
        print("validated by App Store Connect")
    print(ipa)


if __name__ == "__main__":
    main()
