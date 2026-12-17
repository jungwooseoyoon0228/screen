#!/usr/bin/env bash
# Builds the finished SynqX download for Linux:
#   paket/Ausgabe/SynqX-<version>-linux-x86_64.AppImage
# Used by the GitHub workflow; also works by hand on a Linux PC.
# Needs: Rust, git, cmake, ninja, pkg-config, curl and the packages listed in
# .github/workflows/build.yml (libssl-dev, libasound2-dev, nasm, ...).
#
# Baut den fertigen Download für Linux (AppImage). Wird vom GitHub-Workflow benutzt.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
os=$(uname -s)
version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
deps="${SYNQX_DEPS:-$HOME/synqx-deps}"
uxplay="${UXPLAY_DIR:-$HOME/UxPlay}"
out="$root/paket/Ausgabe"
dist="$root/paket/dist-unix"
jobs=$(nproc)
if [ "$os" != Linux ]; then
  echo "ERROR: this script builds the Linux version only (found: $os)"; exit 1
fi
echo "SynqX $version for $os"

echo
echo "[1/6] Static libraries (FFmpeg, libplist) ..."
SYNQX_DEPS="$deps" bash paket/unix-abhaengigkeiten.sh

echo
echo "[2/6] AirPlay service (airplay-bridge) ..."
commit=$(tr -d '[:space:]' < bridge/uxplay-commit.txt)
if [ ! -d "$uxplay/.git" ]; then
  git clone -q https://github.com/FDH2/UxPlay "$uxplay"
fi
git -C "$uxplay" -c advice.detachedHead=false checkout -q "$commit" 2>/dev/null || {
  git -C "$uxplay" fetch -q origin
  git -C "$uxplay" -c advice.detachedHead=false checkout -q "$commit"
}
ssl=(-DOPENSSL_USE_STATIC_LIBS=TRUE)
rm -rf bridge/build-unix
PKG_CONFIG_PATH="$deps/lib/pkgconfig" cmake -S bridge -B bridge/build-unix -G Ninja \
  -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$deps" \
  -DUXPLAY_DIR="$uxplay" -DFFMPEG_MINI="$deps" "${ssl[@]}" >/dev/null
ninja -C bridge/build-unix -j "$jobs" >/dev/null
bridge=bridge/build-unix/airplay-bridge
# Must not need any libraries apart from the operating system
if ldd "$bridge" | grep -v -e linux-vdso -e ld-linux -e 'lib\(c\|m\|dl\|pthread\|rt\|gcc_s\|resolv\)\.so'; then
  echo "ERROR: airplay-bridge links non-system libraries (see above)"; exit 1
fi

echo
echo "[3/6] App (Release) ..."
SYNQX_FFMPEG="$deps" cargo build --release -p synqx-desktop
app=target/release/synqx

echo
echo "[4/6] Android tools (adb + scrcpy server) ..."
SCRCPY_VER=5.0.1
SCRCPY_SHA=764eb6f79811d5211fe9df341120882ba9994c7a61b897d7bf3fb662e53bc536
adir="$root/android-unix"
mkdir -p "$adir"
# SYNQX_SKIP_ANDROID=1: package without Android support (only for local tests)
if [ "${SYNQX_SKIP_ANDROID:-}" = 1 ]; then
  echo "skipped"; touch "$adir/adb" "$adir/scrcpy-server"
elif [ ! -x "$adir/adb" ]; then
  tmp=$(mktemp -d)
  curl -fsSL -o "$tmp/pt.zip" "https://dl.google.com/android/repository/platform-tools-latest-linux.zip"
  unzip -q "$tmp/pt.zip" -d "$tmp"
  cp "$tmp/platform-tools/adb" "$adir/"
  cp "$tmp/platform-tools/NOTICE.txt" "$adir/NOTICE-platform-tools.txt"
  rm -rf "$tmp"
fi
if [ "${SYNQX_SKIP_ANDROID:-}" != 1 ] && { [ "$(cat "$adir/scrcpy-version.txt" 2>/dev/null)" != "$SCRCPY_VER" ] || [ ! -s "$adir/scrcpy-server" ]; }; then
  curl -fsSL -o "$adir/scrcpy-server.neu" "https://github.com/Genymobile/scrcpy/releases/download/v$SCRCPY_VER/scrcpy-server-v$SCRCPY_VER"
  sum=$(sha256sum "$adir/scrcpy-server.neu")
  if [ "${sum%% *}" != "$SCRCPY_SHA" ]; then
    rm -f "$adir/scrcpy-server.neu"; echo "ERROR: scrcpy-server checksum does not match"; exit 1
  fi
  mv "$adir/scrcpy-server.neu" "$adir/scrcpy-server"
  echo "$SCRCPY_VER" > "$adir/scrcpy-version.txt"
  curl -fsSL -o "$adir/LICENSE-scrcpy.txt" "https://raw.githubusercontent.com/Genymobile/scrcpy/v$SCRCPY_VER/LICENSE"
fi

echo
echo "[5/6] Licenses and source code (GPL) ..."
rm -rf "$dist"
mkdir -p "$dist/licenses" "$out"
cp "$uxplay/LICENSE" "$dist/licenses/LICENSE-UxPlay-GPL3.txt"
cp paket/LIESMICH.txt "$dist/licenses/" 2>/dev/null || true
git archive --format=zip -o "$dist/licenses/Quellcode-SynqX.zip" HEAD
git -C "$uxplay" archive --format=zip -o "$dist/licenses/Quellcode-UxPlay.zip" HEAD
{
  echo "SynqX $version"
  echo "airplay-bridge uses UxPlay (GPL-3.0, source included), FFmpeg $(cat "$deps/version.txt") (LGPL-2.1),"
  echo "libplist (LGPL-2.1) and OpenSSL (Apache-2.0). Android: adb (Apache-2.0), scrcpy-server (Apache-2.0)."
} > "$dist/licenses/THIRD-PARTY.txt"

echo
echo "[6/6] Package ..."
appdir="$dist/SynqX.AppDir"
mkdir -p "$appdir/usr/bin/android" "$appdir/usr/share/licenses/synqx"
cp "$app" "$appdir/usr/bin/synqx"
cp "$bridge" "$appdir/usr/bin/airplay-bridge"
cp "$adir/adb" "$adir/scrcpy-server" "$appdir/usr/bin/android/"
cp -R "$dist/licenses/." "$appdir/usr/share/licenses/synqx/"
cp paket/linux/synqx.desktop "$appdir/synqx.desktop"
cp crates/desktop/res/icon-256.png "$appdir/synqx.png"
cp paket/linux/AppRun "$appdir/AppRun"
chmod 755 "$appdir/AppRun" "$appdir/usr/bin/"* "$appdir/usr/bin/android/adb"
tool="$HOME/.cache/synqx/appimagetool-x86_64.AppImage"
if [ ! -x "$tool" ]; then
  mkdir -p "$(dirname "$tool")"
  curl -fsSL -o "$tool" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
  chmod 755 "$tool"
fi
file="$out/SynqX-$version-linux-x86_64.AppImage"
rm -f "$file"
# without FUSE (CI): let the tool unpack itself
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream "$appdir" "$file" >/dev/null

( cd "$out" && sha256sum "$(basename "$file")" > "$(basename "$file").sha256" )
echo
echo "DONE: $file ($(du -h "$file" | cut -f1))"
cat "$file.sha256"
