#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
usage: scripts/screens.sh [--out DIR] [BEFORE [AFTER]]

Renders every desktop scene, dark and light, for BEFORE and AFTER and compares them.
BEFORE and AFTER are a git revision, "." for the current tree, or a folder of PNG files
named <screen>-dark.png and <screen>-light.png. The default is origin/main against ".".

  scripts/screens.sh                                  what this tree changes on each screen
  scripts/screens.sh HEAD~1 HEAD                      what changed between two revisions
  scripts/screens.sh ~/mango-harness-prototype/shots  how close this tree is to the prototype

The app is in English, or in Spanish when one side is a folder, as the prototype is.
The images and report.md go to DIR, by default a new folder in ~/.cache/mango-harness/screens.
EOF
}

out=
refs=()
while [ $# -gt 0 ]; do
  case $1 in
    -h | --help) usage; exit ;;
    --out) out=${2:?--out needs a folder}; shift ;;
    -*) usage >&2; exit 2 ;;
    *) refs+=("$1") ;;
  esac
  shift
done
[ "${#refs[@]}" -le 2 ] || { usage >&2; exit 2; }
before=${refs[0]:-origin/main}
after=${refs[1]:-.}

folder() {
  mkdir -p "$1" && (cd "$1" && pwd -P)
}

command -v magick >/dev/null || { echo 'ImageMagick 7 (magick) is required.' >&2; exit 1; }

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
target=$(folder "${CARGO_TARGET_DIR:-$root/target}")
jobs=$(getconf _NPROCESSORS_ONLN)

export_dir=$target/screens
work=$(mktemp -d)
trap 'rm -rf "$work" "$export_dir"' EXIT

is_folder() {
  [ "$1" != . ] && [ -d "$1" ]
}

commit_of() {
  if [ "$1" = . ] || is_folder "$1"; then
    echo "$1"
  else
    git -C "$root" rev-parse --verify "$1^{commit}"
  fi
}

describe() {
  if [ "$1" = . ]; then
    echo "current tree at $(git -C "$root" describe --always --dirty)"
  elif is_folder "$1"; then
    echo "$1"
  else
    git -C "$root" log -1 --format='%h %s' "$1"
  fi
}

build() {
  (cd "$1" && cargo build --locked --package mango-harness-desktop --target-dir "$target")
  cp "$target/debug/mango-harness" "$work/app"
}

render() {
  local ref=$1 shots=$2
  if [ "$ref" = . ]; then
    build "$root"
  elif is_folder "$ref"; then
    cp "$ref"/*-{dark,light}.png "$shots"
    return
  else
    rm -rf "$export_dir"
    mkdir -p "$export_dir"
    git -C "$root" archive "$ref" | tar -xm -C "$export_dir"
    build "$export_dir"
    rm -r "$export_dir" "$target/debug/mango-harness"
  fi
  "$work/app" --list-scenes | xargs -P "$jobs" -I{} sh -c '
    case $2 in *-light) name=$2 ;; *) name=$2-dark ;; esac
    "$0" --demo --lang "$lang" --scene "$2" --snap "$1/$name.png" --settle >"$1/$name.log" 2>&1 || { cat "$1/$name.log" >&2; exit 255; }
    rm "$1/$name.log"
  ' "$work/app" "$shots" {}
}

compare() {
  local name=$1 changed pixels
  if [ ! -e "$out/before/$name.png" ]; then
    printf '%s\tonly in after\n' "$name"
  elif [ ! -e "$out/after/$name.png" ]; then
    printf '%s\tonly in before\n' "$name"
  else
    changed=$(magick compare -metric AE -fuzz "$fuzz" "$out/before/$name.png" "$out/after/$name.png" \
      "$out/diff/$name.png" 2>&1) || [ $? -eq 1 ] || { echo "$name: $changed" >&2; return 1; }
    pixels=$(magick identify -format '%[fx:w*h]' "$out/after/$name.png")
    awk -v name="$name" -v changed="${changed%% *}" -v pixels="$pixels" \
      'BEGIN { printf "%s\t%.4f %%\n", name, 100 * changed / pixels }'
  fi
}

fuzz=0 lang=en
if is_folder "$before" || is_folder "$after"; then
  fuzz=12% lang=es
fi
before=$(commit_of "$before")
after=$(commit_of "$after")
before_name=$(describe "$before")
after_name=$(describe "$after")

out=$(folder "${out:-$HOME/.cache/mango-harness/screens/$(date +%Y%m%d-%H%M%S)}")
[ -z "$(ls -A "$out")" ] || { echo "$out is not empty." >&2; exit 1; }
case $out/ in "$root"/*) rmdir "$out"; echo "$out is inside the repository." >&2; exit 1 ;; esac
mkdir "$out"/{before,after,diff}
export out fuzz lang

render "$before" "$out/before"
render "$after" "$out/after"

export -f compare
{
  echo "Before: $before_name"
  echo
  echo "After: $after_name"
  echo
  echo '| Screen | Changed pixels |'
  echo '|---|---|'
  (cd "$out" && ls before after) | sed -n 's/\.png$//p' | sort -u \
    | xargs -P "$jobs" -I{} bash -ec 'compare "$1"' _ {} \
    | sort -t "$(printf '\t')" -k2,2gr -k1,1 \
    | awk -F '\t' '{ printf "| %s | %s |\n", $1, $2 }'
} >"$out/report.md"
cat "$out/report.md"
printf '\n%s\n' "$out"
