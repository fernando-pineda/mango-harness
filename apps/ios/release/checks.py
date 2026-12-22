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
AVATAR_SHAPES = {"Shield"}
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


def exposed(text, names):
    lowered = text.lower()
    found = [name for name in names if name in lowered and text not in AVATAR_SHAPES]
    address = LOCAL_ADDRESS.search(text)
    return found + ([address[0]] if address else [])


def contents(app, names=()):
    names = (*DEMO, *NAMES, *names)
    for path in sorted(app.rglob("*")):
        where = path.relative_to(app)
        if found := exposed(path.name, names):
            yield f"{where}: the file name has {', '.join(found)}"
        if path.is_file():
            for found in sorted({item for text in texts(path) for item in exposed(text, names)}):
                yield f"{where}: contains {found}"


def sources(names=(), ios=IOS):
    names = (*NAMES, *names)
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
