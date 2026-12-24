#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat >&2 <<'USAGE'
usage: packaging/release.sh --build <version> --update-key <secret-key> \
         --feed <feed-dir> --out <artifacts-dir> [options]

Builds a complete lockstep release:
  1. Linux x86_64 archive (mango-harness-<build>-linux-x86_64.tar.gz)
  2. macOS arm64 self-contained app, zip (mango-harness-<build>-macos-aarch64.zip),
     and signed/notarized/stapled DMG (mango-harness-<build>-macos-aarch64.dmg)
  3. Lockstep signed update feed (mh-bundle write -> <feed-dir>/bundle.json)
  4. Optional iOS TestFlight IPA (when --ios-build is passed)
  5. Optional GitHub release publication with tar.gz, zip, DMG and SHA256SUMS (--publish)

Options:
  --build <ver>               Release build version (e.g. 0.0.16)
  --mac <nomac | ssh-host>    macOS build target (default: nomac)
  --update-key <file>         Path to ed25519 update secret key file (never printed)
  --update-public-key <hex>   Public key hex (derived from --update-key if omitted)
  --feed <dir>                Lockstep update feed folder (e.g. ~/mango-harness-feed)
  --out <dir>                 Output folder for release archives (must not exist yet)
  --publish                   Create GitHub release v<build> with tar.gz, zip, DMG and SHA256SUMS
  --skip-feed                 Do not update <feed-dir> (useful for dry-run artifact builds)
  --ios-build <num>           Also build iOS IPA on --mac via apps/ios/release/release.py
  --ios-cert <file>           iOS distribution .p12 certificate
  --ios-cert-pass <file>      iOS distribution .p12 password file
  --ios-profile <file>        Provisioning profile (repeat per bundle id)
  --ios-asc-key <file>        App Store Connect .p8 key for IPA validation
  --ios-asc-env <file>        File with ASC_KEY_ID and ASC_ISSUER_ID
  --ios-sentry-dsn <file>     Optional file with https Sentry DSN for iOS crash reporting
  --ios-sentry-env <file>     Optional file with SENTRY_ORG, SENTRY_PROJECT, SENTRY_AUTH_TOKEN

macOS signing/notarization env vars (forwarded to packaging/macos/remote.sh):
  MH_SIGN_P12, MH_SIGN_P12_PASSWORD, MH_NOTARY_KEY, MH_NOTARY_KEY_ID, MH_NOTARY_ISSUER_ID
USAGE
  exit 2
}

build="" mac="nomac" update_key="" update_pub="" feed="" out=""
publish=0 skip_feed=0
ios_build="" ios_cert="" ios_cert_pass="" ios_asc_key="" ios_asc_env=""
ios_sentry_dsn="" ios_sentry_env=""
ios_profiles=()

while [ $# -gt 0 ]; do
  case $1 in
    --build) build=${2:?}; shift 2 ;;
    --mac) mac=${2:?}; shift 2 ;;
    --update-key) update_key=${2:?}; shift 2 ;;
    --update-public-key) update_pub=${2:?}; shift 2 ;;
    --feed) feed=${2:?}; shift 2 ;;
    --out) out=${2:?}; shift 2 ;;
    --publish) publish=1; shift ;;
    --skip-feed) skip_feed=1; shift ;;
    --ios-build) ios_build=${2:?}; shift 2 ;;
    --ios-cert) ios_cert=${2:?}; shift 2 ;;
    --ios-cert-pass) ios_cert_pass=${2:?}; shift 2 ;;
    --ios-profile) ios_profiles+=("${2:?}"); shift 2 ;;
    --ios-asc-key) ios_asc_key=${2:?}; shift 2 ;;
    --ios-asc-env) ios_asc_env=${2:?}; shift 2 ;;
    --ios-sentry-dsn) ios_sentry_dsn=${2:?}; shift 2 ;;
    --ios-sentry-env) ios_sentry_env=${2:?}; shift 2 ;;
    -h | --help) usage ;;
    *) echo "unknown option: $1" >&2; usage ;;
  esac
done

[ -n "$build" ] && [ -n "$out" ] || usage
if [ "$skip_feed" -eq 0 ]; then
  [ -n "$update_key" ] && [ -n "$feed" ] || usage
fi

out=${out%/}
if [ -e "$out" ]; then
  echo "$out already exists" >&2
  exit 1
fi
mkdir -p "$(dirname "$out")"
out="$(cd "$(dirname "$out")" && pwd)/$(basename "$out")"
out_partial="$out.partial"

root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
ios_work=""
started_nomac=0

if [ "$mac" = nomac ]; then
  if ! command -v nomac >/dev/null 2>&1; then
    echo "nomac CLI is not installed or not on PATH" >&2
    exit 1
  fi
  # shellcheck disable=SC2029
  on_mac() { nomac ssh -- "$@"; }
else
  # shellcheck disable=SC2029
  on_mac() { ssh "$mac" "$@"; }
fi

nomac_state() {
  local raw
  raw=$(nomac status --json 2>/dev/null) || {
    echo "none"
    return 0
  }
  python3 -c '
import json, sys
text = sys.stdin.read().strip()
if not text:
    print("ready")
    raise SystemExit
try:
    data = json.loads(text)
except Exception:
    print("ready")
    raise SystemExit
state = (data.get("session") or {}).get("state") or data.get("state") or "unknown"
print(state)
' <<<"$raw"
}

cleanup() {
  rm -rf "$work" "$out_partial"
  if [ -n "$ios_work" ]; then
    on_mac "rm -rf $(printf '%q' "$ios_work")" >/dev/null 2>&1 || true
  fi
  if [ "$started_nomac" -eq 1 ]; then
    nomac stop --wait 60 >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

if [ -z "$update_pub" ]; then
  [ -n "$update_key" ] || { echo "--update-public-key or --update-key is required" >&2; exit 2; }
  update_pub=$(cargo run --quiet --locked --release --manifest-path "$root/Cargo.toml" \
    -p mh-update --bin mh-bundle -- pubkey "$update_key")
fi

if [ "$mac" = nomac ]; then
  state=$(nomac_state)
  if [ "$state" != ready ]; then
    if [ "$state" != provisioning ] && [ "$state" != starting ]; then
      started_nomac=1
    fi
    nomac start --wait 600 --idle-timeout 600
    state=$(nomac_state)
    if [ "$state" = provisioning ] || [ "$state" = starting ]; then
      nomac start --wait 600 --idle-timeout 600
      state=$(nomac_state)
    fi
    if [ "$state" != ready ]; then
      echo "nomac session did not become ready (state: $state)" >&2
      exit 1
    fi
  fi
fi

rm -rf "$out_partial"
mkdir -p "$out_partial"
linux_stage="$work/linux-x86_64"
macos_stage="$work/macos-aarch64"
linux_tar="$out_partial/mango-harness-$build-linux-x86_64.tar.gz"
macos_zip="$out_partial/mango-harness-$build-macos-aarch64.zip"
macos_dmg="$out_partial/mango-harness-$build-macos-aarch64.dmg"

"$root/packaging/stage.sh" "$build" "$update_pub" "$linux_stage"
"$root/packaging/macos/remote.sh" "$mac" "$build" "$update_pub" "$macos_stage" "$macos_dmg"

tar -C "$linux_stage" -czf "$linux_tar" .
(cd "$macos_stage" && zip -qry "$macos_zip" "Mango Harness.app" bin)

if [ "$skip_feed" -eq 0 ]; then
  cargo run --quiet --locked --release --manifest-path "$root/Cargo.toml" \
    -p mh-update --bin mh-bundle -- write "$update_key" "$build" "$feed" \
    "linux-x86_64=$linux_stage" "macos-aarch64=$macos_stage"
fi

if [ -n "$ios_build" ]; then
  [ -n "$ios_cert" ] && [ -n "$ios_cert_pass" ] && [ "${#ios_profiles[@]}" -gt 0 ] || {
    echo "--ios-build requires --ios-cert, --ios-cert-pass and at least one --ios-profile" >&2
    exit 2
  }
  ios_work=$(on_mac 'mktemp -d')
  ios_work_q=$(printf '%q' "$ios_work")
  git -C "$root" archive --format=tar HEAD | on_mac "tar -x -m -f - -C $ios_work_q"

  ios_secrets=$work/ios-secrets
  mkdir -p "$ios_secrets"
  idx=0
  stage_secret() {
    local src=$1
    local dest_name
    dest_name=$(printf '%02d-%s' "$idx" "$(basename "$src")")
    idx=$((idx + 1))
    cp "$src" "$ios_secrets/$dest_name"
    printf '%s' "$dest_name"
  }

  cert_name=$(stage_secret "$ios_cert")
  pass_name=$(stage_secret "$ios_cert_pass")
  ios_args=(
    --version "$build"
    --build "$ios_build"
    --out "$ios_work/ios-out"
    --certificate "@SECRETS@/$cert_name"
    --certificate-password "@SECRETS@/$pass_name"
  )
  for prof in "${ios_profiles[@]}"; do
    prof_name=$(stage_secret "$prof")
    ios_args+=(--profile "@SECRETS@/$prof_name")
  done
  if [ -n "$ios_asc_key" ] && [ -n "$ios_asc_env" ]; then
    asc_key_name=$(stage_secret "$ios_asc_key")
    asc_env_name=$(stage_secret "$ios_asc_env")
    ios_args+=(--asc-key "@SECRETS@/$asc_key_name" --asc-env "@SECRETS@/$asc_env_name")
  fi
  if [ -n "$ios_sentry_dsn" ]; then
    sentry_dsn_name=$(stage_secret "$ios_sentry_dsn")
    ios_args+=(--sentry-dsn "@SECRETS@/$sentry_dsn_name")
  fi
  if [ -n "$ios_sentry_env" ]; then
    sentry_env_name=$(stage_secret "$ios_sentry_env")
    ios_args+=(--sentry-env "@SECRETS@/$sentry_env_name")
  fi

  on_mac "cat >$ios_work_q/run-ios.sh" <<'IOSRUN'
set -euo pipefail
secrets=$(mktemp -d)
trap 'rm -rf "$secrets"' EXIT
tar -x -f - -C "$secrets"
args=()
for arg in "$@"; do
  args+=("${arg//@SECRETS@/$secrets}")
done
cd "$(dirname "$0")"
apps/ios/release/release.py "${args[@]}"
IOSRUN
  tar -c -f - -C "$ios_secrets" . |
    on_mac "bash $ios_work_q/run-ios.sh $(printf '%q ' "${ios_args[@]}")"
  ipa_name="MangoHarness-$build-$ios_build.ipa"
  dsyms_name="MangoHarness-$build-$ios_build.dSYMs.zip"
  on_mac "cat $(printf '%q' "$ios_work/ios-out/$ipa_name")" >"$out_partial/$ipa_name"
  on_mac "cat $(printf '%q' "$ios_work/ios-out/$dsyms_name")" >"$out_partial/$dsyms_name"
fi

(
  cd "$out_partial"
  shopt -s nullglob
  checksum_targets=(
    mango-harness-"$build"-*
    MangoHarness-"$build"-*.ipa
    MangoHarness-"$build"-*.dSYMs.zip
  )
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "${checksum_targets[@]}" >SHA256SUMS
  else
    shasum -a 256 "${checksum_targets[@]}" >SHA256SUMS
  fi
)

mv "$out_partial" "$out"

if [ "$publish" -eq 1 ]; then
  gh release create "v$build" \
    "$out/mango-harness-$build-linux-x86_64.tar.gz" \
    "$out/mango-harness-$build-macos-aarch64.zip" \
    "$out/mango-harness-$build-macos-aarch64.dmg" \
    "$out/SHA256SUMS" \
    --title "v$build" \
    --notes ""
fi

ls -lh "$out"
