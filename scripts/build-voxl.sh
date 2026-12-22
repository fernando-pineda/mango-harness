#!/usr/bin/env bash
set -euo pipefail

VOXL_REV=02d6bbc0aa933c8578194f30af9d97e98cc1f378
X264_REV=b35605ace3ddf7c1a5d67a2eb553f034aef41d55
LIBYUV_REV=a8bf30eb8139e64ec2379d6a1e33e6a2a1879317
OPUS_VERSION=1.5.2
OPUS_SHA256=65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1
ESBUILD_VERSION=0.28.2
RUST_TOOLCHAIN=1.99.1

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
out=${1:-$root/target/bundle}
work=${VOXL_WORK_DIR:-$root/target/voxl-build}
jobs=${JOBS:-3}
prefix=$work/prefix

for tool in git curl make gcc g++ clang nasm pkg-config npm cargo; do
  command -v "$tool" >/dev/null || {
    echo "build-voxl: missing $tool (see docs/browser.md)" >&2
    exit 1
  }
done

mkdir -p "$work" "$out" "$prefix/lib/pkgconfig" "$prefix/include"

stale() {
  [ "$(cat "$prefix/$1.pin" 2>/dev/null || true)" != "$2" ]
}

pin() {
  echo "$2" >"$prefix/$1.pin"
}

checkout() {
  local dir=$work/$1 url=$2 rev=$3
  [ -d "$dir/.git" ] || git init -q "$dir"
  if [ "$(git -C "$dir" rev-parse -q --verify HEAD || true)" != "$rev" ]; then
    git -C "$dir" fetch -q --depth 1 "$url" "$rev"
  fi
  git -C "$dir" checkout -q -f "$rev"
  git -C "$dir" clean -qfdx -e target
}

checkout voxl https://github.com/tembo/voxl "$VOXL_REV"
git -C "$work/voxl" apply "$root"/crates/mh-browser/patches/voxl/*.patch
printf '\n[workspace]\n' >>"$work/voxl/Cargo.toml"

if stale x264 "$X264_REV $VOXL_REV"; then
  checkout x264 https://code.videolan.org/videolan/x264.git "$X264_REV"
  git -C "$work/x264" apply "$work"/voxl/patches/x264/*.patch
  (
    cd "$work/x264"
    ./configure --prefix="$prefix" --enable-static --enable-pic --disable-cli --disable-opencl
    make -j"$jobs"
    make install-lib-static
  )
  pin x264 "$X264_REV $VOXL_REV"
fi

if stale libyuv "$LIBYUV_REV"; then
  checkout libyuv https://chromium.googlesource.com/libyuv/libyuv "$LIBYUV_REV"
  make -C "$work/libyuv" -f linux.mk -j"$jobs" libyuv.a \
    CFLAGS="-O2 -fPIC -Iinclude" CXXFLAGS="-O2 -fPIC -Iinclude"
  cp "$work/libyuv/libyuv.a" "$prefix/lib/"
  cat >"$prefix/lib/pkgconfig/libyuv.pc" <<EOF
Name: libyuv
Description: YUV conversion
Version: 0
Libs: -L$prefix/lib -lyuv
Cflags: -I$prefix/include
EOF
  pin libyuv "$LIBYUV_REV"
fi

if stale opus "$OPUS_VERSION"; then
  curl -sfL "https://downloads.xiph.org/releases/opus/opus-$OPUS_VERSION.tar.gz" -o "$work/opus.tar.gz"
  echo "$OPUS_SHA256  $work/opus.tar.gz" | sha256sum -c -
  rm -rf "$work/opus-$OPUS_VERSION"
  tar -xzf "$work/opus.tar.gz" -C "$work"
  (
    cd "$work/opus-$OPUS_VERSION"
    ./configure --prefix="$prefix" --disable-shared --enable-static --with-pic --disable-doc --disable-extra-programs
    make -j"$jobs"
    make install
  )
  pin opus "$OPUS_VERSION"
fi

if stale esbuild "$ESBUILD_VERSION"; then
  npm install --silent --no-save --prefix "$work/esbuild" "esbuild@$ESBUILD_VERSION"
  pin esbuild "$ESBUILD_VERSION"
fi

target=$(uname -m)-unknown-linux-gnu
(
  cd "$work/voxl"
  PKG_CONFIG_PATH=$prefix/lib/pkgconfig \
    PKG_CONFIG_ALL_STATIC=1 \
    ESBUILD=$work/esbuild/node_modules/.bin/esbuild \
    RUSTFLAGS="-C target-feature=+crt-static -C relocation-model=static" \
    CARGO_PROFILE_RELEASE_DEBUG=0 \
    CARGO_PROFILE_RELEASE_STRIP=symbols \
    CARGO_TARGET_DIR=$work/voxl/target \
    cargo "+$RUST_TOOLCHAIN" build --release --locked --no-default-features --target "$target" -j "$jobs"
)

install -m 755 "$work/voxl/target/$target/release/voxl" "$out/voxl"
for part in voxl/LICENSE libyuv/LICENSE "opus-$OPUS_VERSION/COPYING"; do
  printf '%s\n\n' "${part%%/*}"
  cat "$work/$part"
  echo
done >"$out/voxl.LICENSE"
cp "$work/x264/COPYING" "$out/voxl.x264-COPYING"
"$out/voxl" --version
