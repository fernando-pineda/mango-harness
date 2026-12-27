import hashlib
import json
import plistlib
import shutil
import tempfile
import unittest
from pathlib import Path

import checks

INFO = {
    "CFBundleIdentifier": checks.BUNDLE_ID,
    "CFBundleShortVersionString": "0.1.0",
    "CFBundleVersion": "7",
    "ITSAppUsesNonExemptEncryption": False,
    "UIDeviceFamily": [1],
    "NSAppTransportSecurity": {"NSExceptionDomains": {name: {} for name in checks.HTTP_DOMAINS}},
}


def unit(state="translated", value="Hola"):
    return {"stringUnit": {"state": state, "value": value}}


def entry(**spanish):
    return {"localizations": {"es": spanish or unit()}}


class ChecksTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        self.app = self.dir / "MangoHarness.app"
        self.app.mkdir()
        (self.app / "PrivacyInfo.xcprivacy").write_bytes(plistlib.dumps({}))
        self.write_info()

    def write_info(self, **changes):
        (self.app / "Info.plist").write_bytes(plistlib.dumps({**INFO, **changes}))

    def info(self):
        return list(checks.info(self.app, "0.1.0", "7"))

    def archived(self):
        return list(checks.archived(self.app, self.dir / "DerivedData", "0.1.0", "7", ["acme"], self.dir))

    def write_project(self):
        code = self.dir / "MangoHarness"
        code.mkdir()
        (code / "View.swift").write_text('let title = "Chat"\n')
        self.write_catalog("Localizable", {"Chat": entry()})
        self.write_catalog("InfoPlist", {"NSCameraUsageDescription": entry()})
        self.write_info(NSCameraUsageDescription="Scans the code")
        self.write_compiled({"Localizable": ["Chat"]})
        for language in checks.LANGUAGES:
            for name in ("Localizable.strings", "InfoPlist.strings"):
                path = self.app / f"{language}.lproj" / name
                path.parent.mkdir(exist_ok=True)
                path.write_bytes(plistlib.dumps({"Chat": "Chat"}))

    def write_catalog(self, table, strings):
        (self.dir / f"MangoHarness/{table}.xcstrings").write_text(json.dumps({"strings": strings}))

    def write_compiled(self, tables):
        path = self.dir / "DerivedData/View.stringsdata"
        path.parent.mkdir(exist_ok=True)
        keys = {table: [{"key": key} for key in found] for table, found in tables.items()}
        path.write_text(json.dumps({"tables": keys}))

    def test_a_good_app_passes_every_check(self):
        self.write_project()
        self.assertEqual(self.archived(), [])

    def test_every_check_reaches_the_archived_app(self):
        breaks = {
            "CFBundleVersion": lambda: self.write_info(CFBundleVersion="6", NSCameraUsageDescription="x"),
            "PrivacyInfo.xcprivacy is missing": (self.app / "PrivacyInfo.xcprivacy").unlink,
            "es.lproj/InfoPlist.strings is missing": lambda: (
                self.app / "es.lproj/InfoPlist.strings"
            ).unlink(),
            "'Chat' is not complete in es": lambda: self.write_catalog("Localizable", {"Chat": {}}),
            "'New' is in the code": lambda: self.write_compiled({"Localizable": ["Chat", "New"]}),
            "Other.xcstrings is missing": lambda: self.write_compiled({"Localizable": ["Chat"], "Other": ["a"]}),
            "'NSCameraUsageDescription' is in the code": lambda: self.write_catalog("InfoPlist", {}),
            "no list of the texts": lambda: shutil.rmtree(self.dir / "DerivedData"),
            "View.swift: a release build contains acme": lambda: (
                self.dir / "MangoHarness/View.swift"
            ).write_text('let title = "Acme"'),
            "MangoHarness: contains acme": lambda: (self.app / "MangoHarness").write_text("Acme portal"),
        }
        for expected, damage in breaks.items():
            with self.subTest(expected):
                shutil.rmtree(self.dir)
                self.app.mkdir(parents=True)
                (self.app / "PrivacyInfo.xcprivacy").write_bytes(plistlib.dumps({}))
                self.write_project()
                damage()
                found = self.archived()
                self.assertEqual(len(found), 1, found)
                self.assertIn(expected, found[0])

    def test_info_must_match_the_release(self):
        for key, value in {
            "CFBundleShortVersionString": "0.0.9",
            "CFBundleVersion": "6",
            "ITSAppUsesNonExemptEncryption": True,
            "CFBundleIdentifier": "app.other",
            "UIDeviceFamily": [1, 2],
        }.items():
            with self.subTest(key):
                self.write_info(**{key: value})
                self.assertEqual(len(self.info()), 1)
                self.assertIn(key, self.info()[0])

    def test_http_is_open_only_for_the_tailnet(self):
        for network in (
            {"NSAllowsArbitraryLoads": True},
            {"NSExceptionDomains": {**INFO["NSAppTransportSecurity"]["NSExceptionDomains"], "a.com": {}}},
        ):
            with self.subTest(network):
                self.write_info(NSAppTransportSecurity=network)
                self.assertEqual(len(self.info()), 1)

    def test_an_extension_has_the_same_version(self):
        extension = self.app / "PlugIns/Notifications.appex"
        extension.mkdir(parents=True)
        (extension / "Info.plist").write_bytes(plistlib.dumps({**INFO, "CFBundleVersion": "6"}))
        self.assertEqual(len(self.info()), 1)

    def test_private_names_are_found_in_every_encoding(self):
        for encoding in ("utf-8", "utf-16-le", "utf-16-be"):
            for padding in (b"\x01\x02", b"\x01\x02\x03"):
                for name in ("MUÑOZ", "kinal", "medstone", "aspire", "shield", "fernando", "pineda"):
                    with self.subTest(encoding=encoding, padding=padding, name=name):
                        data = padding + f"{name.title()} web".encode(encoding) + b"\xff"
                        (self.app / "MangoHarness").write_bytes(data)
                        found = list(checks.contents(self.app, ["muñoz"]))
                        self.assertEqual(found, [f"MangoHarness: contains {name.lower()}"])

    def test_private_names_are_found_in_compiled_texts(self):
        strings = self.app / "es.lproj/Localizable.strings"
        strings.parent.mkdir()
        strings.write_bytes(
            plistlib.dumps({"Shield": "Escudo", "Open": "Revisión de Medstone"}, fmt=plistlib.FMT_BINARY)
        )
        self.assertEqual(list(checks.contents(self.app)), ["es.lproj/Localizable.strings: contains medstone"])

    def test_demo_data_and_local_addresses_are_found(self):
        for text, found in {
            "MangoHarness.DemoScene": "demoscene",
            "ws://localhost:4870": "ws://localhost",
            "http://100.117.74.1:4870": "http://100.",
            "http://127.0.0.1": "http://127.",
            "http://10.0.0.4": "http://10.",
            "http://192.168.1.4": "http://192.168.",
            "wss://172.20.1.4": "wss://172.20.",
            "http://0.0.0.0:80": "http://0.0.0.0",
            "http://mac.local:4870": "http://mac.local",
            "https://mango.tail1234.ts.net": "mango.tail1234.ts.net",
        }.items():
            with self.subTest(text):
                (self.app / "MangoHarness").write_text(text)
                self.assertEqual(list(checks.contents(self.app)), [f"MangoHarness: contains {found}"])

    def test_more_names_can_be_given(self):
        (self.app / "MangoHarness").write_text("Acme portal")
        self.assertEqual(list(checks.contents(self.app)), [])
        self.assertEqual(len(list(checks.contents(self.app, ["acme"]))), 1)

    def test_sources_count_only_what_a_release_builds(self):
        folder = self.dir / "MangoHarness"
        folder.mkdir()
        view = folder / "View.swift"
        view.write_text('#if DEBUG\n    let demo = "Kinal"\n#endif\nlet kinal = "Chat"\n')
        self.assertEqual(list(checks.sources(ios=self.dir)), [])
        view.write_text('#if DEBUG\n    let a = "b"\n#else\n    let a = "Kinal"\n#endif\n')
        self.assertEqual(len(list(checks.sources(ios=self.dir))), 1)
        view.unlink()
        for folder, found in {"Shared": 1, "HarnessKit/Sources": 1, "HarnessKit/Tests": 0}.items():
            with self.subTest(folder):
                path = self.dir / folder / "Name.swift"
                path.parent.mkdir(parents=True)
                path.write_text('let title = "Kinal"\n')
                self.assertEqual(len(list(checks.sources(ios=self.dir))), found)
                path.unlink()

    def test_the_provisional_icon_stops_a_release(self):
        folder = self.dir / "MangoHarness/Assets.xcassets/AppIcon.appiconset"
        folder.mkdir(parents=True)
        self.assertEqual(len(list(checks.icon(self.dir))), 1)
        (folder / "icon.png").write_bytes(b"provisional")
        provisional = hashlib.sha256(b"provisional").hexdigest()
        self.assertNotEqual(provisional, checks.PROVISIONAL_ICON)
        self.assertEqual(len(list(checks.icon(self.dir, provisional))), 1)
        (folder / "icon.png").write_bytes(b"final")
        self.assertEqual(list(checks.icon(self.dir, provisional)), [])

    def test_every_text_needs_both_languages(self):
        def plural(**cases):
            return {"variations": {"plural": cases}}

        def counted(**cases):
            return entry(**unit(value="%#@n@"), substitutions={"n": plural(**cases)})

        cases = {
            "complete": (entry(), []),
            "format only": ({"shouldTranslate": False}, []),
            "no Spanish": ({}, ["es"]),
            "not reviewed": (entry(**unit("needs_review")), ["es"]),
            "empty": (entry(**unit(value="")), ["es"]),
            "a plural": (entry(**plural(one=unit(), other=unit())), []),
            "an empty plural": (entry(**plural(one=unit(), other=unit(value=""))), ["es"]),
            "a plural without one": (entry(**plural(other=unit())), ["es"]),
            "a count": (counted(one=unit(), other=unit()), []),
            "an empty count": (counted(one=unit(), other=unit("new", "")), ["es"]),
        }
        path = self.dir / "Localizable.xcstrings"
        for key, (value, missing) in cases.items():
            with self.subTest(key):
                path.write_text(json.dumps({"strings": {key: value}}))
                expected = [f"Localizable.xcstrings: {key!r} is not complete in {name}" for name in missing]
                self.assertEqual(list(checks.catalog(path)), expected)

    def test_the_profile_is_for_the_store(self):
        good = {"aps-environment": "production", "beta-reports-active": True, "get-task-allow": False}
        extension = {"beta-reports-active": True}
        self.assertEqual(list(checks.entitlements(checks.BUNDLE_ID, good)), [])
        self.assertEqual(list(checks.entitlements(f"{checks.BUNDLE_ID}.Notifications", extension)), [])
        for change in (
            {"aps-environment": "development"},
            {"aps-environment": None},
            {"get-task-allow": True},
            {"beta-reports-active": None},
        ):
            with self.subTest(change):
                self.assertEqual(len(list(checks.entitlements(checks.BUNDLE_ID, {**good, **change}))), 1)

    def test_the_version_comes_from_the_workspace(self):
        (self.dir / "Cargo.toml").write_text(
            '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "1.2.3"\n'
        )
        self.assertEqual(checks.workspace_version(self.dir), "1.2.3")

    def test_dynamic_uicolor_providers_must_be_nonisolated(self):
        folder = self.dir / "MangoHarness/Design"
        folder.mkdir(parents=True)
        path = folder / "Colors.swift"

        # Isolated func fails.
        path.write_text(
            "enum Palette {\n"
            "    static func bad() -> Color {\n"
            "        Color(UIColor { _ in .black })\n"
            "    }\n"
            "}\n"
        )
        found = list(checks.dynamic_colors(self.dir))
        self.assertEqual(len(found), 1)
        self.assertIn("nonisolated", found[0])

        # Stored property after a nonisolated func must still fail (scope does not leak).
        path.write_text(
            "enum Palette {\n"
            "    nonisolated static func good() -> Color {\n"
            "        Color(UIColor { _ in .black })\n"
            "    }\n"
            "    static let leaked = Color(UIColor { _ in .white })\n"
            "}\n"
        )
        found = list(checks.dynamic_colors(self.dir))
        self.assertEqual(len(found), 1)
        self.assertIn(":5:", found[0])

        # @MainActor method inside a nonisolated type must fail.
        path.write_text(
            "nonisolated enum Palette {\n"
            "    @MainActor static func isolatedOverride() -> Color {\n"
            "        Color(UIColor(dynamicProvider: { _ in .black }))\n"
            "    }\n"
            "}\n"
        )
        self.assertEqual(len(list(checks.dynamic_colors(self.dir))), 1)

        # Nonisolated helper passes.
        path.write_text(
            "enum Palette {\n"
            "    nonisolated static func good() -> Color {\n"
            "        Color(UIColor { _ in .black })\n"
            "    }\n"
            "}\n"
        )
        self.assertEqual(list(checks.dynamic_colors(self.dir)), [])

        # Verify the real repository iOS sources pass.
        self.assertEqual(list(checks.dynamic_colors()), [])

    def test_known_sentry_spotlight_default_url_is_allowed_only_in_main_binary(self):
        (self.app / "MangoHarness").write_text("SentryOptions http://localhost:8969/stream\0")
        self.assertEqual(list(checks.contents(self.app)), [])
        # Extended path must still fail.
        (self.app / "MangoHarness").write_text("http://localhost:8969/stream/extra")
        self.assertEqual(list(checks.contents(self.app)), ["MangoHarness: contains http://localhost"])
        # Non-binary files must still fail.
        (self.app / "MangoHarness").write_text("clean")
        (self.app / "Config.txt").write_text("http://localhost:8969/stream")
        self.assertEqual(list(checks.contents(self.app)), ["Config.txt: contains http://localhost"])
        (self.app / "Config.txt").unlink()
        (self.app / "MangoHarness").write_text("http://localhost:4870/v1/ws")
        self.assertEqual(list(checks.contents(self.app)), ["MangoHarness: contains http://localhost"])

    def test_dsyms_check_requires_app_dwarf(self):
        archive = self.dir / "MangoHarness.xcarchive"
        archive.mkdir()
        self.assertEqual(len(list(checks.dsyms(archive))), 1)
        dwarf = archive / "dSYMs/MangoHarness.app.dSYM/Contents/Resources/DWARF/MangoHarness"
        dwarf.parent.mkdir(parents=True)
        dwarf.write_bytes(b"dwarf-bytes")
        self.assertEqual(list(checks.dsyms(archive)), [])

    def test_async_swiftui_closures_and_uiimage_force_unwraps_are_caught(self):
        folder = self.dir / "MangoHarness/Design"
        folder.mkdir(parents=True)
        path = folder / "Glyph.swift"

        # Inline Canvas / Canvas(...) / containerRelativeFrame / alignmentGuide inside isolated View fail.
        path.write_text(
            "struct Bad: View {\n"
            "    var body: some View {\n"
            "        Canvas { ctx, size in _ = (ctx, size) }\n"
            "        Canvas(opaque: true) { ctx, size in _ = (ctx, size) }\n"
            "            .containerRelativeFrame(.horizontal) { w, _ in w * 0.8 }\n"
            "            .alignmentGuide(.top) { $0[.bottom] + 4 }\n"
            "    }\n"
            "}\n"
        )
        found = list(checks.async_swiftui_closures(self.dir))
        self.assertEqual(len(found), 4)

        # Force-unwrapped UIImage(named:) fails.
        path.write_text(
            "struct BadAvatar: View {\n"
            '    var body: some View { Image(UIImage(named: "agent-tito")!) }\n'
            "}\n"
        )
        found = list(checks.async_swiftui_closures(self.dir))
        self.assertEqual(len(found), 1)
        self.assertIn("UIImage", found[0])

        # Nonisolated renderer factories and functions pass.
        path.write_text(
            "struct Good: View {\n"
            "    var body: some View {\n"
            "        Canvas(renderer: Self.makeRenderer())\n"
            "            .containerRelativeFrame(.horizontal, Self.width)\n"
            "            .alignmentGuide(.top, computeValue: Self.guide)\n"
            "    }\n"
            "    nonisolated private static func makeRenderer() -> (inout GraphicsContext, CGSize) -> Void {\n"
            "        { _, _ in }\n"
            "    }\n"
            "    nonisolated private static func width(_ w: CGFloat, _: Axis) -> CGFloat { max(w, 0) }\n"
            "    nonisolated private static func guide(_ d: ViewDimensions) -> CGFloat { d[.bottom] + 4 }\n"
            "}\n"
        )
        self.assertEqual(list(checks.async_swiftui_closures(self.dir)), [])

        # Verify the real repository iOS sources pass.
        self.assertEqual(list(checks.async_swiftui_closures()), [])

    def test_async_notification_delegates_are_caught(self):
        folder = self.dir / "MangoHarness/App"
        folder.mkdir(parents=True)
        path = folder / "AppDelegate.swift"

        path.write_text(
            "extension AppDelegate: UNUserNotificationCenterDelegate {\n"
            "    nonisolated func userNotificationCenter(\n"
            "        _ center: UNUserNotificationCenter,\n"
            "        willPresent notification: UNNotification\n"
            "    ) async -> UNNotificationPresentationOptions { [] }\n"
            "    nonisolated func userNotificationCenter(\n"
            "        _ center: UNUserNotificationCenter,\n"
            "        didReceive response: UNNotificationResponse\n"
            "    ) async {}\n"
            "}\n"
        )
        found = list(checks.async_notification_delegates(self.dir))
        self.assertEqual(len(found), 2)
        self.assertIn("withCompletionHandler", found[0])

        path.write_text(
            "extension AppDelegate: UNUserNotificationCenterDelegate {\n"
            "    nonisolated func userNotificationCenter(\n"
            "        _ center: UNUserNotificationCenter,\n"
            "        didReceive response: UNNotificationResponse,\n"
            "        withCompletionHandler done: @escaping () -> Void\n"
            "    ) { done() }\n"
            "}\n"
        )
        self.assertEqual(list(checks.async_notification_delegates(self.dir)), [])

        # Verify the real repository iOS sources pass.
        self.assertEqual(list(checks.async_notification_delegates()), [])


if __name__ == "__main__":
    unittest.main()
