import contextlib
import hashlib
import io
import json
import os
import plistlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import checks
import release

CERTIFICATE = b"certificate"
IDENTITY = hashlib.sha1(CERTIFICATE).hexdigest().upper()
PASSWORD = 'pa"ss\\word'
OLD_KEYCHAIN = "/Users/me/login.keychain-db"
EXTENSION = f"{checks.BUNDLE_ID}.Notifications"

STAND_IN = r'''#!{python}
import json, os, pathlib, plistlib, shutil, sys

tool, args = pathlib.Path(sys.argv[0]).name, sys.argv[1:]
root = pathlib.Path({root!r})
typed = sys.stdin.read() if args == ["-i"] else ""
with open(root / "calls", "a") as calls:
    calls.write(json.dumps([tool, args, typed]) + "\n")
if " ".join([tool, *args]).startswith(os.environ.get("FAIL", "never")):
    sys.exit("it failed")
search_list, keychain = root / "search-list", root / "keychain"

def after(flag):
    return pathlib.Path(args[args.index(flag) + 1])

if tool == "xcodebuild":
    archive = after("-archivePath")
    app = archive / "Products/Applications/MangoHarness.app"
    expanded_dsn = None
    if "-xcconfig" in args:
        raw_cfg = after("-xcconfig").read_text()
        (root / "xcconfig-captured").write_text(raw_cfg)
        # Simulate Xcode's xcconfig comment stripping (`//` starts a comment) and $(MH_SLASH) expansion.
        cfg_vars = {}
        for line in raw_cfg.splitlines():
            line = line.split("//", 1)[0].strip()
            if "=" in line:
                k, v = [part.strip() for part in line.split("=", 1)]
                for existing_k, existing_v in cfg_vars.items():
                    v = v.replace(f"$({existing_k})", existing_v)
                cfg_vars[k] = v
        expanded_dsn = cfg_vars.get("MH_SENTRY_DSN")
    for bundle, name in (app, {app!r}), (app / "PlugIns/Notifications.appex", {extension!r}):
        bundle.mkdir(parents=True)
        info = dict(CFBundleIdentifier=name)
        if bundle == app and expanded_dsn is not None and not os.environ.get("BREAK_DSN"):
            info["MHSentryDSN"] = expanded_dsn
        (bundle / "Info.plist").write_bytes(plistlib.dumps(info))
    for item in [name for name in os.environ.get("EMBEDDED_FRAMEWORKS", "").split(",") if name]:
        target = app / "Frameworks" / item
        if item.endswith(".framework"):
            target.mkdir(parents=True)
            (target / "Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": f"io.test.{target.stem}"}))
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(b"dylib")
    if not os.environ.get("NO_DSYM"):
        dwarf = archive / "dSYMs/MangoHarness.app.dSYM/Contents/Resources/DWARF/MangoHarness"
        dwarf.parent.mkdir(parents=True)
        dwarf.write_bytes(b"dwarf")
elif tool == "sentry-cli":
    (root / "sentry-env-captured").write_text(
        json.dumps(
            {
                key: os.environ.get(key)
                for key in ("SENTRY_ORG", "SENTRY_PROJECT", "SENTRY_AUTH_TOKEN", "SENTRY_URL")
                if key in os.environ
            }
        )
    )
elif args[0] == "cms":
    sys.stdout.write(after("-i").read_text())
elif args == ["-i"]:
    keychain.write_text("")
elif args[0] == "list-keychains" and "-s" in args:
    search_list.write_text("\n".join(args[args.index("-s") + 1 :]))
elif args[0] == "list-keychains":
    print("\n".join('    "%s"' % line for line in search_list.read_text().splitlines()))
elif args[0] == "find-identity":
    print("  1) {identity} \"Apple Distribution\"")
elif args[0] == "delete-keychain":
    keychain.unlink()
elif tool == "codesign" and "--force" in args:
    target = pathlib.Path(args[-1])
    if "--entitlements" in args:
        shutil.copy(after("--entitlements"), target / "signature")
    else:
        marker = target / "signature" if target.is_dir() else target.with_suffix(target.suffix + ".signature")
        marker.write_text(args[args.index("--sign") + 1])
elif tool == "codesign" and "-d" in args:
    sys.stdout.write((pathlib.Path(args[-1]) / "signature").read_text())
elif tool == "ditto" and args[0] == "-c":
    pathlib.Path(args[-1]).write_text("ipa")
elif tool == "xcrun":
    print(os.environ.get("ALTOOL", "No errors validating archive"), file=sys.stderr)
'''


class ReleaseTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        tools = self.dir / "tools"
        tools.mkdir()
        values = {
            "python": sys.executable,
            "root": str(self.dir),
            "app": checks.BUNDLE_ID,
            "extension": EXTENSION,
            "identity": IDENTITY,
        }
        script = STAND_IN
        for key, value in values.items():
            script = script.replace("{%s!r}" % key, repr(value)).replace("{%s}" % key, value)
        for tool in ("xcodebuild", "security", "codesign", "ditto", "xcrun", "sentry-cli"):
            (tools / tool).write_text(script)
            (tools / tool).chmod(0o755)
        self.path = f"{tools}{os.pathsep}{os.environ['PATH']}"
        (self.dir / "search-list").write_text(OLD_KEYCHAIN)
        (self.dir / "cert.pass").write_text(PASSWORD + "\n")
        (self.dir / "cert.p12").write_text("")
        (self.dir / "AuthKey.p8").write_text("")
        (self.dir / "asc.env").write_text("export ASC_KEY_ID=KEY\nASC_ISSUER_ID='ISSUER'\n")
        self.write_profile("app", checks.BUNDLE_ID, **{"aps-environment": "production"})
        self.write_profile("extension", EXTENSION)

    def write_profile(self, name, bundle_id, certificate=CERTIFICATE, **granted):
        entitlements = {
            "application-identifier": f"TEAM.{bundle_id}",
            "com.apple.developer.team-identifier": "TEAM",
            "beta-reports-active": True,
            "keychain-access-groups": ["TEAM.*"],
            **granted,
        }
        profile = {"Entitlements": entitlements, "DeveloperCertificates": [certificate]}
        (self.dir / f"{name}.mobileprovision").write_bytes(plistlib.dumps(profile))

    def release(self, *extra, icon=(), problems=(), profiles=("app", "extension"), **environment):
        command = ["release.py", "--version", checks.workspace_version(), "--build", "7"]
        for option, name in {
            "--out": "out",
            "--certificate": "cert.p12",
            "--certificate-password": "cert.pass",
            "--asc-key": "AuthKey.p8",
            "--asc-env": "asc.env",
        }.items():
            command += [option, str(self.dir / name)]
        for name in profiles:
            command += ["--profile", str(self.dir / f"{name}.mobileprovision")]
        output = io.StringIO()
        with (
            mock.patch.object(sys, "argv", [*command, *extra]),
            mock.patch.dict(os.environ, {"PATH": self.path, **environment}),
            mock.patch.object(checks, "icon", lambda: list(icon)),
            mock.patch.object(checks, "archived", lambda *_: list(problems)),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(output),
        ):
            try:
                release.main()
            except SystemExit as stopped:
                return f"{output.getvalue()}{stopped}"
        return output.getvalue()

    def calls(self, tool=""):
        path = self.dir / "calls"
        calls = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
        return [call for call in calls if call[0].startswith(tool)]

    def assert_clean(self):
        self.assertFalse((self.dir / "keychain").exists())
        self.assertEqual((self.dir / "search-list").read_text(), OLD_KEYCHAIN)

    def test_it_signs_the_extension_first_with_the_entitlements_of_each_profile(self):
        output = self.release()
        ipa = self.dir / f"out/MangoHarness-{checks.workspace_version()}-7.ipa"
        self.assertTrue(ipa.exists(), output)
        self.assertIn("validated by App Store Connect", output)
        signed = [Path(args[-1]) for _, args, _ in self.calls("codesign") if "--force" in args]
        self.assertEqual([path.name for path in signed], ["Notifications.appex", "MangoHarness.app"])
        for bundle, name in zip(signed, ("extension", "app")):
            profile = self.dir / f"{name}.mobileprovision"
            expected = plistlib.loads(profile.read_bytes())["Entitlements"]
            del expected["keychain-access-groups"]
            self.assertEqual(plistlib.loads((bundle / "signature").read_bytes()), expected)
            self.assertEqual((bundle / "embedded.mobileprovision").read_bytes(), profile.read_bytes())
        self.assert_clean()

    def test_embedded_frameworks_and_dylibs_are_signed_before_their_bundle(self):
        output = self.release(EMBEDDED_FRAMEWORKS="Sentry.framework,libhelper.dylib")
        self.assertIn("validated by App Store Connect", output)
        force_calls = [args for _, args, _ in self.calls("codesign") if "--force" in args]
        self.assertEqual(
            [Path(args[-1]).name for args in force_calls],
            ["Notifications.appex", "Sentry.framework", "libhelper.dylib", "MangoHarness.app"],
        )
        for args in force_calls[1:3]:
            self.assertNotIn("--entitlements", args)
            self.assertEqual(args[args.index("--sign") + 1], IDENTITY)
        app = self.dir / "out/MangoHarness.xcarchive/Products/Applications/MangoHarness.app"
        self.assertEqual((app / "Frameworks/Sentry.framework/signature").read_text(), IDENTITY)
        self.assertEqual((app / "Frameworks/libhelper.dylib.signature").read_text(), IDENTITY)
        self.assert_clean()

    def test_the_temporary_keychain_is_searched_while_signing(self):
        self.release()
        lists = [args for _, args, _ in self.calls("security") if "-s" in args]
        self.assertTrue(lists[0][-2].endswith("release.keychain-db"))
        self.assertEqual([args[-1] for args in lists], [OLD_KEYCHAIN, OLD_KEYCHAIN])

    def test_secrets_only_travel_through_the_standard_input(self):
        output = self.release()
        calls = self.calls()
        typed = "".join(call[2] for call in calls)
        self.assertIn(release.quoted(PASSWORD), typed)
        self.assertNotIn("ss\\word", output + json.dumps([call[1] for call in calls]))

    def test_a_password_with_two_lines_is_refused_without_showing_it(self):
        (self.dir / "cert.pass").write_text("Password:\nhunter2")
        output = self.release()
        self.assertIn("must hold only the password", output)
        self.assertNotIn("hunter2", output + json.dumps(self.calls()))

    def test_every_failure_cleans_the_keychain(self):
        for step in ("security find-identity", "codesign --force", "codesign -d", "security list-keychains -d user -s"):
            with self.subTest(step):
                self.setUp()
                output = self.release(FAIL=step)
                self.assertIn("failed", output)
                self.assertFalse((self.dir / "keychain").exists())
                self.assertEqual((self.dir / "search-list").read_text(), OLD_KEYCHAIN)

    def test_nothing_is_built_with_the_provisional_icon_or_a_wrong_profile(self):
        self.assertIn("provisional", self.release(icon=["the provisional icon"]))
        self.write_profile("app", checks.BUNDLE_ID, **{"aps-environment": "development"})
        self.assertIn("aps-environment", self.release())
        self.assertEqual(self.calls("xcodebuild"), [])

    def test_nothing_is_signed_when_a_check_fails(self):
        self.assertIn("contains kinal", self.release(problems=["MangoHarness: contains kinal"]))
        self.assertEqual(self.calls("codesign"), [])

    def test_every_bundle_needs_its_profile_and_the_certificate_in_it(self):
        self.assertIn(f"no profile for {EXTENSION}", self.release(profiles=["app"]))
        self.assertEqual(self.calls("codesign"), [])
        self.setUp()
        self.write_profile("extension", EXTENSION, certificate=b"another")
        self.assertIn("does not accept this certificate", self.release())
        self.assertEqual(self.calls("codesign"), [])
        self.assert_clean()

    def test_a_refusal_of_apple_is_a_failure_even_when_altool_says_it_went_well(self):
        output = self.release(ALTOOL="*** Error: Validation failed for 'x.ipa'")
        self.assertIn("App Store Connect refused the ipa", output)
        self.assertNotIn("validated by", output)

    def test_the_account_is_read_before_the_archive(self):
        (self.dir / "asc.env").write_text("ASC_KEY_ID=KEY\n")
        self.assertIn("ASC_ISSUER_ID", self.release())
        self.assertEqual(self.calls("xcodebuild"), [])

    def test_the_version_is_the_one_of_the_workspace(self):
        self.assertIn("the workspace is at version", self.release("--version", "9.9.9"))
        self.assertEqual(self.calls(), [])

    def test_dsyms_are_packaged_and_required(self):
        output = self.release()
        dsyms_zip = self.dir / f"out/MangoHarness-{checks.workspace_version()}-7.dSYMs.zip"
        self.assertTrue(dsyms_zip.exists(), output)

        self.setUp()
        failed = self.release(NO_DSYM="1")
        self.assertIn("MangoHarness.app.dSYM is missing", failed)
        self.assertEqual(self.calls("codesign"), [])

    def test_sentry_dsn_and_dsym_upload_keep_secrets_out_of_args_and_output(self):
        dsn = "https://supersecretdsnkey@o12345.ingest.us.sentry.io/999"
        token = "sntrys_secret_upload_token_value"
        (self.dir / "sentry.dsn").write_text(dsn + "\n")
        (self.dir / "sentry.env").write_text(
            f"SENTRY_ORG=mango\r\nSENTRY_PROJECT='ios'\r\nSENTRY_AUTH_TOKEN=\"{token}\"\r\n"
        )
        output = self.release(
            "--sentry-dsn", str(self.dir / "sentry.dsn"),
            "--sentry-env", str(self.dir / "sentry.env"),
        )
        self.assertIn("uploaded dSYMs to Sentry", output)
        captured_cfg = (self.dir / "xcconfig-captured").read_text()
        self.assertNotIn("//", captured_cfg)
        self.assertIn("$(MH_SLASH)$(MH_SLASH)", captured_cfg)
        self.assertEqual(
            json.loads((self.dir / "sentry-env-captured").read_text()),
            {"SENTRY_ORG": "mango", "SENTRY_PROJECT": "ios", "SENTRY_AUTH_TOKEN": token},
        )
        leaked = output + json.dumps([call[1] for call in self.calls()])
        self.assertNotIn("supersecretdsnkey", leaked)
        self.assertNotIn(token, leaked)

    def test_broken_dsn_expansion_and_missing_sentry_cli_fail_cleanly(self):
        dsn = "https://key@o12345.ingest.us.sentry.io/999"
        (self.dir / "sentry.dsn").write_text(dsn + "\n")
        failed = self.release("--sentry-dsn", str(self.dir / "sentry.dsn"), BREAK_DSN="1")
        self.assertIn("MHSentryDSN did not expand", failed)
        self.assertEqual(self.calls("codesign"), [])

        self.setUp()
        (self.dir / "tools/sentry-cli").unlink()
        (self.dir / "sentry.env").write_text("SENTRY_ORG=mango\nSENTRY_PROJECT=ios\nSENTRY_AUTH_TOKEN=tok\n")
        missing_cli = self.release("--sentry-env", str(self.dir / "sentry.env"))
        self.assertIn("sentry-cli is required", missing_cli)
        self.assertEqual(self.calls("xcodebuild"), [])

    def test_invalid_sentry_inputs_fail_before_archive(self):
        (self.dir / "sentry.dsn").write_text("http://not-https@sentry.io/1\n")
        self.assertIn("https Sentry DSN", self.release("--sentry-dsn", str(self.dir / "sentry.dsn")))
        self.assertEqual(self.calls("xcodebuild"), [])

        (self.dir / "sentry.env").write_text("SENTRY_ORG=mango\n")
        self.assertIn("SENTRY_PROJECT", self.release("--sentry-env", str(self.dir / "sentry.env")))
        self.assertEqual(self.calls("xcodebuild"), [])


if __name__ == "__main__":
    unittest.main()
