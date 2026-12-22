#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 2 ]; then
  cat >&2 <<'USAGE'
usage: packaging/macos/build-app.sh <build> <stage-folder>

Turns bin/mango-harness of a stage.sh folder into "Mango Harness.app" and signs every program in
the folder. These variables sign with a Developer ID and notarize:

  MH_SIGN_P12           the certificate, a .p12 file
  MH_SIGN_P12_PASSWORD  a file with its password
  MH_NOTARY_KEY         the App Store Connect key, a .p8 file
  MH_NOTARY_KEY_ID      the id of that key
  MH_NOTARY_ISSUER_ID   the issuer of that key

Without MH_SIGN_P12 the signature is ad-hoc. That is enough to try the app, but macOS forgets its
microphone permission on every update.
USAGE
  exit 2
fi

build=$1
stage=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
app="$stage/Mango Harness.app"
resources="$app/Contents/Resources"
work=$(mktemp -d)
keychain=$work/sign.keychain-db
searched=()

finish() {
  [ ! -e "$keychain" ] || security delete-keychain "$keychain" || true
  rm -rf "$work"
}
trap finish EXIT

mkdir -p "$app/Contents/MacOS" "$resources" "$work/icon.iconset"
mv "$stage/bin/mango-harness" "$app/Contents/MacOS/"
sed "s|@BUILD@|$build|g" "$here/Info.plist" >"$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
cp -R "$here/en.lproj" "$here/es.lproj" "$stage/licenses/" "$resources/"
for size in 16 32 128 256 512; do
  sips -z $size $size "$here/../icon.png" --out "$work/icon.iconset/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$here/../icon.png" --out "$work/icon.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil --convert icns --output "$resources/icon.icns" "$work/icon.iconset"

if [ -n "${MH_SIGN_P12:-}" ]; then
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
  identity=$(security find-identity -v -p codesigning "$keychain" | awk '/Developer ID Application/ { print $2; exit }')
  if [ -z "$identity" ]; then
    echo "$MH_SIGN_P12 has no valid Developer ID Application certificate" >&2
    exit 1
  fi
  sign=(codesign --force --timestamp --options runtime --keychain "$keychain" --sign "$identity")
else
  echo "MH_SIGN_P12 is not set, signing ad-hoc" >&2
  sign=(codesign --force --sign -)
fi

programs=()
for file in "$stage"/bin/*; do
  if [ -x "$file" ]; then
    programs+=("$file")
    "${sign[@]}" --identifier "app.mango.harness.$(basename "$file")" "$file"
  fi
done
"${sign[@]}" --entitlements "$here/entitlements.plist" "$app"

if [ -n "${MH_SIGN_P12:-}" ]; then
  ditto -c -k "$stage" "$work/release.zip"
  notary=(--key "$MH_NOTARY_KEY" --key-id "$MH_NOTARY_KEY_ID" --issuer "$MH_NOTARY_ISSUER_ID")
  xcrun notarytool submit "$work/release.zip" "${notary[@]}" --wait --output-format json >"$work/notary.json"
  if [ "$(plutil -extract status raw "$work/notary.json")" != Accepted ]; then
    xcrun notarytool log "$(plutil -extract id raw "$work/notary.json")" "${notary[@]}" >&2
    exit 1
  fi
  xcrun stapler staple "$app"
  spctl --assess --type execute --verbose "$app"
fi
codesign --verify --strict --verbose "${programs[@]}"
codesign --verify --deep --strict --verbose "$app"
