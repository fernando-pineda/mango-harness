#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 2 ]; then
  cat >&2 <<'USAGE'
usage: packaging/macos/build-dmg.sh <app-bundle> <out-dmg>

Packages a signed "Mango Harness.app" into a drag-and-drop macOS .dmg installer with an
Applications shortcut. Signs, notarizes and staples the .dmg when Developer ID credentials are set:

  MH_SIGN_P12 / MH_SIGN_P12_PASSWORD  (or pre-unlocked MH_SIGN_KEYCHAIN + MH_SIGN_IDENTITY)
  MH_NOTARY_KEY / MH_NOTARY_KEY_ID / MH_NOTARY_ISSUER_ID
USAGE
  exit 2
fi

app=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
out=$2
volname="Mango Harness"

if [ ! -d "$app" ] || [ ! -x "$app/Contents/MacOS/mango-harness" ]; then
  echo "$app is not a valid Mango Harness.app bundle" >&2
  exit 1
fi
if [ ! -x "$app/Contents/Helpers/mango-harnessd" ]; then
  echo "$app is missing bundled local daemon at Contents/Helpers/mango-harnessd" >&2
  exit 1
fi

work=$(mktemp -d)
keychain=$work/sign.keychain-db
own_keychain=0
searched=()
mount_point=""

finish() {
  if [ -n "$mount_point" ] && [ -d "$mount_point" ]; then
    hdiutil detach "$mount_point" -force >/dev/null 2>&1 || true
  fi
  if [ "$own_keychain" -eq 1 ]; then
    if [ "${#searched[@]}" -gt 0 ]; then
      security list-keychains -d user -s "${searched[@]}" >/dev/null 2>&1 || true
    fi
    [ ! -e "$keychain" ] || security delete-keychain "$keychain" || true
  fi
  rm -rf "$work"
}
trap finish EXIT

dmg_root=$work/root
mkdir -p "$dmg_root"
ditto "$app" "$dmg_root/Mango Harness.app"
ln -s /Applications "$dmg_root/Applications"

icon=$app/Contents/Resources/icon.icns
if [ -f "$icon" ]; then
  cp "$icon" "$dmg_root/.VolumeIcon.icns"
fi

rw_dmg=$work/rw.dmg
final_dmg=$work/out.dmg
hdiutil create \
  -volname "$volname" \
  -srcfolder "$dmg_root" \
  -fs HFS+ \
  -ov \
  -format UDRW \
  "$rw_dmg" >/dev/null

# Mark custom volume icon when SetFile is available (headless-safe, no Finder AppleScript).
if [ -f "$dmg_root/.VolumeIcon.icns" ] && command -v SetFile >/dev/null 2>&1; then
  mount_point=$work/mnt
  mkdir -p "$mount_point"
  hdiutil attach -readwrite -noverify -noautoopen -nobrowse -mountpoint "$mount_point" "$rw_dmg" >/dev/null
  SetFile -c icnC "$mount_point/.VolumeIcon.icns" || true
  SetFile -a C "$mount_point" || true
  hdiutil detach "$mount_point" >/dev/null
  mount_point=""
fi

hdiutil convert "$rw_dmg" -format UDZO -imagekey zlib-level=9 -ov -o "$final_dmg" >/dev/null

identity=${MH_SIGN_IDENTITY:-}
sign_keychain=${MH_SIGN_KEYCHAIN:-}
if [ -z "$identity" ] && [ -n "${MH_SIGN_P12:-}" ]; then
  while IFS= read -r line; do
    searched+=("$line")
  done < <(security list-keychains -d user | sed -e 's/^ *"//' -e 's/"$//')
  secret=$(uuidgen)
  security create-keychain -p "$secret" "$keychain"
  security set-keychain-settings "$keychain"
  security unlock-keychain -p "$secret" "$keychain"
  printf 'import %q -f pkcs12 -P %q -k %q -T /usr/bin/codesign\n' \
    "$MH_SIGN_P12" "$(cat "$MH_SIGN_P12_PASSWORD")" "$keychain" | security -i >/dev/null
  security set-key-partition-list -S apple-tool:,apple: -s -k "$secret" "$keychain" >/dev/null
  security list-keychains -d user -s "$keychain" ${searched[@]+"${searched[@]}"}
  own_keychain=1
  sign_keychain=$keychain
  identity=$(security find-identity -v -p codesigning "$keychain" | awk '/Developer ID Application/ { print $2; exit }')
  if [ -z "$identity" ]; then
    echo "$MH_SIGN_P12 has no valid Developer ID Application certificate" >&2
    exit 1
  fi
fi

if [ -n "$identity" ]; then
  codesign --force --timestamp --keychain "$sign_keychain" --sign "$identity" "$final_dmg"
  notary=(--key "$MH_NOTARY_KEY" --key-id "$MH_NOTARY_KEY_ID" --issuer "$MH_NOTARY_ISSUER_ID")
  xcrun notarytool submit "$final_dmg" "${notary[@]}" --wait --output-format json >"$work/notary-dmg.json"
  if [ "$(plutil -extract status raw "$work/notary-dmg.json")" != Accepted ]; then
    xcrun notarytool log "$(plutil -extract id raw "$work/notary-dmg.json")" "${notary[@]}" >&2
    exit 1
  fi
  xcrun stapler staple "$final_dmg"
  xcrun stapler validate "$final_dmg"
  codesign --verify --verbose "$final_dmg"
  spctl --assess --type open --context context:primary-signature --verbose "$final_dmg"
else
  echo "MH_SIGN_P12 is not set, leaving DMG ad-hoc (unsigned container; app inside is ad-hoc signed)" >&2
fi

mkdir -p "$(dirname "$out")"
mv -f "$final_dmg" "$out"
echo "$out"
