#!/usr/bin/env bash
# Builds the static libraries SynqX needs on Linux, once, into $SYNQX_DEPS (default: ~/synqx-deps):
#   - FFmpeg (LGPL-2.1, no GPL parts): video decoders H.264/H.265 + audio AAC/ALAC + swscale
#   - libplist (LGPL-2.1), needed by the AirPlay protocol core (UxPlay)
# OpenSSL libcrypto (Apache-2.0) comes from the build system (static libcrypto.a, libssl-dev).
# Everything is linked statically, so the finished app needs no extra libraries on the target computer.
#
# Baut einmalig die statischen Bibliotheken für Linux nach $SYNQX_DEPS (Standard ~/synqx-deps).
# Alles wird fest eingebaut: Auf dem Zielrechner muss nichts zusätzlich installiert sein.
set -euo pipefail

FFMPEG_VER=n7.1.1
PLIST_VER=2.6.0
# Build id: change it when the options below change (forces a rebuild)
BUILD="ffmpeg-$FFMPEG_VER+plist-$PLIST_VER-1"

deps="${SYNQX_DEPS:-$HOME/synqx-deps}"
if [ -f "$deps/version.txt" ] && [ "$(cat "$deps/version.txt")" = "$BUILD" ]; then
  echo "Dependencies up to date: $deps"
  exit 0
fi

jobs=$(nproc)

src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
rm -rf "$deps"
mkdir -p "$deps"

echo "== FFmpeg $FFMPEG_VER =="
git -c advice.detachedHead=false clone -q --depth 1 --branch "$FFMPEG_VER" https://github.com/FFmpeg/FFmpeg.git "$src/ffmpeg"
(
  cd "$src/ffmpeg"
  ./configure --prefix="$deps" \
    --disable-everything --disable-programs --disable-doc --disable-network \
    --disable-avdevice --disable-avformat --disable-swresample --disable-postproc --disable-avfilter \
    --disable-debug --disable-autodetect --disable-iconv \
    --enable-pthreads --enable-swscale --enable-pic \
    --enable-decoder=aac,alac,h264,hevc \
    --enable-static --disable-shared >/dev/null
  make -j"$jobs" >/dev/null
  make install >/dev/null
)

echo "== libplist $PLIST_VER =="
curl -fsSL -o "$src/plist.tar.bz2" "https://github.com/libimobiledevice/libplist/releases/download/$PLIST_VER/libplist-$PLIST_VER.tar.bz2"
tar -xjf "$src/plist.tar.bz2" -C "$src"
(
  cd "$src/libplist-$PLIST_VER"
  ./configure --prefix="$deps" --enable-static --disable-shared --without-cython --without-tests --with-pic >/dev/null
  make -j"$jobs" >/dev/null
  make install >/dev/null
)

echo "$BUILD" > "$deps/version.txt"
echo "Dependencies ready: $deps"
