import hashlib
import json
import plistlib
import re
from pathlib import Path

IOS = Path(__file__).resolve().parents[1]
BUNDLE_ID = "app.mango.harness.ios"
LANGUAGES = ("en", "es")
HTTP_DOMAINS = {"100.64.0.0/10", "ts.net"}
DEMO = ("demoscene", "demo.json")
NAMES = ("kinal", "medstone", "aspire", "shield", "fernando", "pineda")
AVATAR_SHAPES = {"Shield", "shield"}
KNOWN_SDK_LOCAL_URL = re.compile(
    r"http://localhost:8969/stream(?![A-Za-z0-9._~:/?#\[\]@!$&'()*+,;=-])"
)
PROVISIONAL_ICON = "ebd8580da87b7046c2feb0c28f0b7f8a944428b5fafb476bee53eb0bd65376f2"
LOCAL_ADDRESS = re.compile(
    r"(?:https?|wss?)://(?:localhost|0\.0\.0\.0|127\.|10\.|100\.|169\.254\.|172\.(?:1[6-9]|2\d|3[01])\."
    r"|192\.168\.|\[::1\]|[a-z0-9-]+\.local\b)|[a-z0-9-]+\.[a-z0-9-]+\.ts\.net",
    re.I,
)
ENCODINGS = (("utf-8", 0), ("utf-16-le", 0), ("utf-16-le", 1), ("utf-16-be", 0), ("utf-16-be", 1))
DEBUG_CODE = re.compile(r"^[ \t]*#if DEBUG\b.*?^[ \t]*#(?=else|endif)", re.M | re.S)
NOT_BUILT = {"Tests", ".build", "DerivedData"}
PLISTS = {".plist", ".strings", ".stringsdict", ".xcprivacy"}


def workspace_version(root=IOS.parents[1]):
    manifest = (root / "Cargo.toml").read_text()
    return re.search(r'^\[workspace\.package\][^\[]*?^version = "(.+?)"', manifest, re.M | re.S)[1]


def icon(ios=IOS, provisional=PROVISIONAL_ICON):
    folder = ios / "MangoHarness"
    pictures = list((folder / "Assets.xcassets/AppIcon.appiconset").glob("*.png"))
    if not pictures and not (folder / "AppIcon.icon").exists():
        yield "the app has no icon"
    for path in pictures:
        if hashlib.sha256(path.read_bytes()).hexdigest() == provisional:
            yield f"{path.name}: the app icon is still the provisional one"


def leaves(value):
    if isinstance(value, dict):
        for key, item in value.items():
            yield key
            yield from leaves(item)
    elif isinstance(value, list):
        for item in value:
            yield from leaves(item)
    elif isinstance(value, str):
        yield value


def texts(path):
    data = path.read_bytes()
    if path.suffix in PLISTS:
        yield from leaves(plistlib.loads(data))
        return
    for encoding, start in ENCODINGS:
        yield data[start:].decode(encoding, errors="replace")


def exposed(text, names, *, allow_sdk_urls=False):
    lowered = text.lower()
    found = [name for name in names if name in lowered and text not in AVATAR_SHAPES]
    checked = KNOWN_SDK_LOCAL_URL.sub("", text) if allow_sdk_urls else text
    address = LOCAL_ADDRESS.search(checked)
    return found + ([address[0]] if address else [])


def contents(app, names=()):
    names = (*DEMO, *NAMES, *names)
    main_binary = Path(app.stem)
    for path in sorted(app.rglob("*")):
        where = path.relative_to(app)
        if found := exposed(path.name, names):
            yield f"{where}: the file name has {', '.join(found)}"
        if path.is_file():
            allow_sdk = where == main_binary
            for found in sorted(
                {item for text in texts(path) for item in exposed(text, names, allow_sdk_urls=allow_sdk)}
            ):
                yield f"{where}: contains {found}"


SWIFT_STRINGS_AND_COMMENTS = re.compile(
    r"//[^\n]*|/\*.*?\*/|\"\"\"[\s\S]*?\"\"\"|\"(?:\\.|[^\"\\\n])*\"",
    re.S,
)
DYNAMIC_UICOLOR = re.compile(r"(?<!\bextension\s)\bUIColor(?:\.init)?\s*(?:\(\s*dynamicProvider\s*:|\{)")
INLINE_ASYNC_VIEW_CLOSURE = re.compile(
    r"\bCanvas(?:\s*\([^)]*\))?\s*\{|\.(?:containerRelativeFrame|alignmentGuide)\s*\([^)]*\)\s*\{"
)
FORCE_UNWRAPPED_UIIMAGE = re.compile(r"\bUIImage\s*\(\s*named\s*:[^)\n]*\)\s*!")
ASYNC_NOTIFICATION_DELEGATE = re.compile(
    r"\bfunc\s+userNotificationCenter\s*\([^)]*\)\s*async\b",
    re.S,
)
TYPE_KEYWORD = re.compile(r"\b(?:enum|struct|class|actor|extension)\b")
MEMBER_KEYWORD = re.compile(r"\b(?:func|init|var|let|subscript)\b")
NONISOLATED_DECL = re.compile(r"\bnonisolated\b(?!\s*\()")
MAINACTOR_DECL = re.compile(r"@MainActor\b")


def _strip_swift_trivia(source):
    def blank(match):
        return "".join("\n" if ch == "\n" else " " for ch in match.group(0))

    return SWIFT_STRINGS_AND_COMMENTS.sub(blank, source)


def dynamic_colors(ios=IOS):
    """Ensure every dynamic UIColor provider in MainActor-by-default iOS targets is nonisolated.

    Under Swift 6 with SWIFT_DEFAULT_ACTOR_ISOLATION=MainActor, a UIColor(dynamicProvider:)
    closure defined inside an isolated function or property traps with _dispatch_assert_queue_fail
    when SwiftUI resolves it on ViewGraphDisplayLink.asyncThread.
    """
    for folder in ("MangoHarness", "Shared", "Notifications"):
        root = ios / folder
        if not root.exists():
            continue
        for path in sorted(root.rglob("*.swift")):
            where = path.relative_to(ios)
            cleaned = _strip_swift_trivia(path.read_text())
            # Track brace scopes as (is_nonisolated, is_type_scope)
            stack = [(False, False)]
            header = []
            paren_depth = 0
            for lineno, line in enumerate(cleaned.splitlines(), 1):
                for match in DYNAMIC_UICOLOR.finditer(line):
                    # Check if current scope or pending declaration header is nonisolated.
                    before = " ".join(header) + " " + line[: match.start()]
                    decl_nonisolated = bool(NONISOLATED_DECL.search(before)) and not bool(
                        MAINACTOR_DECL.search(before)
                    )
                    in_nonisolated = stack[-1][0] or decl_nonisolated
                    if not in_nonisolated:
                        yield (
                            f"{where}:{lineno}: dynamic UIColor provider must be inside a"
                            " nonisolated function or type"
                        )
                # Also handle multiline `UIColor(\n dynamicProvider:` / `UIColor\n {`
                if re.search(r"^\s*(?:dynamicProvider\s*:|\{)", line):
                    prev = " ".join(header[-2:]).rstrip()
                    if re.search(r"(?<!\bextension\s)\bUIColor(?:\.init)?\s*\(?$", prev):
                        if not stack[-1][0]:
                            yield (
                                f"{where}:{lineno}: dynamic UIColor provider must be inside a"
                                " nonisolated function or type"
                            )

                stripped = line.strip()
                if stripped and "{" not in stripped and "}" not in stripped:
                    if (
                        paren_depth > 0
                        or TYPE_KEYWORD.search(stripped)
                        or MEMBER_KEYWORD.search(stripped)
                        or NONISOLATED_DECL.search(stripped)
                        or MAINACTOR_DECL.search(stripped)
                        or stripped.endswith("(")
                    ):
                        header.append(stripped)
                    else:
                        header = []
                    paren_depth = max(0, paren_depth + stripped.count("(") - stripped.count(")"))
                    continue

                pos = 0
                for idx, ch in enumerate(line):
                    if ch == "(":
                        paren_depth += 1
                    elif ch == ")":
                        paren_depth = max(0, paren_depth - 1)
                    elif ch == "{":
                        prefix = " ".join(header) + " " + line[pos:idx]
                        is_member = bool(MEMBER_KEYWORD.search(prefix))
                        is_type = bool(TYPE_KEYWORD.search(prefix)) and not is_member
                        parent_iso = stack[-1][0]
                        if MAINACTOR_DECL.search(prefix):
                            next_iso = False
                        elif NONISOLATED_DECL.search(prefix):
                            next_iso = True
                        else:
                            next_iso = parent_iso
                        stack.append((next_iso, is_type))
                        header = []
                        pos = idx + 1
                    elif ch == "}":
                        if len(stack) > 1:
                            stack.pop()
                        header = []
                        pos = idx + 1


def dsyms(archive_path):
    """Verify the xcarchive includes dSYM bundles for crash symbolication."""
    dwarf = archive_path / "dSYMs/MangoHarness.app.dSYM/Contents/Resources/DWARF/MangoHarness"
    if not dwarf.is_file() or dwarf.stat().st_size == 0:
        yield "MangoHarness.app.dSYM is missing from the archive"


def async_swiftui_closures(ios=IOS):
    """Ensure SwiftUI closures invoked during async display updates are nonisolated.

    Under Swift 6 with SWIFT_DEFAULT_ACTOR_ISOLATION=MainActor, inline `Canvas { ... }`,
    `.containerRelativeFrame(...) { ... }`, and `.alignmentGuide(...) { ... }` closures
    defined inside isolated View bodies inherit `@MainActor` isolation and can trap on
    ViewGraphDisplayLink.asyncThread. Pass a `nonisolated` function/factory instead.
    """
    for folder in ("MangoHarness", "Shared", "Notifications"):
        root = ios / folder
        if not root.exists():
            continue
        for path in sorted(root.rglob("*.swift")):
            where = path.relative_to(ios)
            cleaned = _strip_swift_trivia(path.read_text())
            stack = [(False, False)]
            header = []
            paren_depth = 0
            for lineno, line in enumerate(cleaned.splitlines(), 1):
                if FORCE_UNWRAPPED_UIIMAGE.search(line):
                    yield f"{where}:{lineno}: avoid force-unwrapping UIImage(named:)"
                for match in INLINE_ASYNC_VIEW_CLOSURE.finditer(line):
                    before = " ".join(header) + " " + line[: match.start()]
                    decl_nonisolated = bool(NONISOLATED_DECL.search(before)) and not bool(
                        MAINACTOR_DECL.search(before)
                    )
                    in_nonisolated = stack[-1][0] or decl_nonisolated
                    if not in_nonisolated:
                        yield (
                            f"{where}:{lineno}: SwiftUI closure must use a nonisolated"
                            " function or factory instead of an isolated trailing closure"
                        )
                stripped = line.strip()
                if stripped and "{" not in stripped and "}" not in stripped:
                    if (
                        paren_depth > 0
                        or TYPE_KEYWORD.search(stripped)
                        or MEMBER_KEYWORD.search(stripped)
                        or NONISOLATED_DECL.search(stripped)
                        or MAINACTOR_DECL.search(stripped)
                        or stripped.endswith("(")
                    ):
                        header.append(stripped)
                    else:
                        header = []
                    paren_depth = max(0, paren_depth + stripped.count("(") - stripped.count(")"))
                    continue
                pos = 0
                for idx, ch in enumerate(line):
                    if ch == "(":
                        paren_depth += 1
                    elif ch == ")":
                        paren_depth = max(0, paren_depth - 1)
                    elif ch == "{":
                        prefix = " ".join(header) + " " + line[pos:idx]
                        is_member = bool(MEMBER_KEYWORD.search(prefix))
                        is_type = bool(TYPE_KEYWORD.search(prefix)) and not is_member
                        parent_iso = stack[-1][0]
                        if MAINACTOR_DECL.search(prefix):
                            next_iso = False
                        elif NONISOLATED_DECL.search(prefix):
                            next_iso = True
                        else:
                            next_iso = parent_iso
                        stack.append((next_iso, is_type))
                        header = []
                        pos = idx + 1
                    elif ch == "}":
                        if len(stack) > 1:
                            stack.pop()
                        header = []
                        pos = idx + 1


def async_notification_delegates(ios=IOS):
    """Ensure UNUserNotificationCenterDelegate uses completion handlers on main thread.

    A `nonisolated func userNotificationCenter(...) async` wrapper in Swift 6 hops back
    to the cooperative thread pool after `await MainActor.run` and invokes UIKit's
    Objective-C completion handler off the main thread, aborting inside
    `-[UIApplication _performBlockAfterCATransactionCommitSynchronizes:]`.
    """
    for folder in ("MangoHarness", "Shared", "Notifications"):
        root = ios / folder
        if not root.exists():
            continue
        for path in sorted(root.rglob("*.swift")):
            where = path.relative_to(ios)
            cleaned = _strip_swift_trivia(path.read_text())
            for match in ASYNC_NOTIFICATION_DELEGATE.finditer(cleaned):
                lineno = cleaned.count("\n", 0, match.start()) + 1
                yield (
                    f"{where}:{lineno}: UNUserNotificationCenterDelegate method must use"
                    " withCompletionHandler on the main thread instead of async"
                )


def sources(names=(), ios=IOS):
    names = (*NAMES, *names)
    yield from dynamic_colors(ios)
    yield from async_swiftui_closures(ios)
    yield from async_notification_delegates(ios)
    for path in sorted(ios.rglob("*.swift")):
        where = path.relative_to(ios)
        if NOT_BUILT & set(where.parts):
            continue
        code = DEBUG_CODE.sub("", path.read_text())
        literals = re.findall(r'"(?:[^"\\\n]|\\.)*"', code)
        for found in sorted({item for text in literals for item in exposed(text.strip('"'), names)}):
            yield f"{where}: a release build contains {found}"


def read_info(bundle):
    return plistlib.loads((bundle / "Info.plist").read_bytes())


def info(app, version, build):
    plist = read_info(app)
    expected = {
        "CFBundleIdentifier": BUNDLE_ID,
        "CFBundleShortVersionString": version,
        "CFBundleVersion": build,
        "ITSAppUsesNonExemptEncryption": False,
        "UIDeviceFamily": [1],
    }
    for key, value in expected.items():
        if plist.get(key) != value:
            yield f"Info.plist: {key} is {plist.get(key)!r}, expected {value!r}"
    network = plist.get("NSAppTransportSecurity", {})
    if set(network) != {"NSExceptionDomains"} or set(network["NSExceptionDomains"]) != HTTP_DOMAINS:
        yield f"Info.plist: http is allowed for something else than {sorted(HTTP_DOMAINS)}"
    if not (app / "PrivacyInfo.xcprivacy").is_file():
        yield "PrivacyInfo.xcprivacy is missing"
    for bundle in app.glob("PlugIns/*.appex"):
        extension = read_info(bundle)
        for key in ("CFBundleShortVersionString", "CFBundleVersion"):
            if extension.get(key) != expected[key]:
                yield f"{bundle.name}: {key} is {extension.get(key)!r}, expected {expected[key]!r}"


def is_complete(localization):
    if "stringUnit" in localization:
        unit = localization["stringUnit"]
        if unit["state"] != "translated" or not unit["value"]:
            return False
    variations = localization.get("variations", {})
    if "plural" in variations and not {"one", "other"} <= set(variations["plural"]):
        return False
    parts = [case for cases in variations.values() for case in cases.values()]
    parts += localization.get("substitutions", {}).values()
    return ("stringUnit" in localization or bool(parts)) and all(map(is_complete, parts))


def catalog(path, compiled=()):
    strings = json.loads(path.read_text())["strings"]
    for key in sorted(set(compiled) - set(strings)):
        yield f"{path.name}: {key!r} is in the code and not in the catalog"
    for key, entry in strings.items():
        if entry.get("shouldTranslate") is False:
            continue
        localizations = entry.get("localizations", {})
        for language in LANGUAGES:
            if language == "en" and language not in localizations:
                continue
            if not is_complete(localizations.get(language, {})):
                yield f"{path.name}: {key!r} is not complete in {language}"


def compiled_keys(derived_data):
    keys = {}
    for path in derived_data.rglob("*.stringsdata"):
        for table, entries in json.loads(path.read_text()).get("tables", {}).items():
            keys.setdefault(table, set()).update(entry["key"] for entry in entries)
    return keys


def catalogs(app, compiled, ios=IOS):
    usage = {key for key in read_info(app) if re.fullmatch(r"NS\w+UsageDescription", key)}
    compiled = {**compiled, "InfoPlist": usage | compiled.get("InfoPlist", set())}
    paths = {path.stem: path for path in (ios / "MangoHarness").glob("*.xcstrings")}
    for table in sorted(set(compiled) - set(paths)):
        yield f"{table}.xcstrings is missing"
    for table, path in sorted(paths.items()):
        yield from catalog(path, compiled.get(table, ()))


def languages(app):
    for language in LANGUAGES:
        for name in ("Localizable.strings", "InfoPlist.strings"):
            if not (app / f"{language}.lproj" / name).is_file():
                yield f"{language}.lproj/{name} is missing"


def archived(app, derived_data, version, build, names=(), ios=IOS):
    compiled = compiled_keys(derived_data)
    if not compiled:
        yield "the build left no list of the texts in the code"
    yield from info(app, version, build)
    yield from languages(app)
    yield from catalogs(app, compiled, ios)
    yield from sources(names, ios)
    yield from contents(app, names)


def entitlements(bundle_id, granted):
    if granted.get("get-task-allow") or not granted.get("beta-reports-active"):
        yield f"{bundle_id}: the profile is not for the App Store"
    if bundle_id == BUNDLE_ID and granted.get("aps-environment") != "production":
        yield f"{bundle_id}: aps-environment is {granted.get('aps-environment')!r}"
