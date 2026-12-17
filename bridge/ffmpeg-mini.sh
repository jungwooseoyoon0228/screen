#!/usr/bin/env bash
# Baut einmalig eine schlanke, statische FFmpeg-Version nur mit den Ton-Decodern, die AirPlay braucht
# (AAC inkl. AAC-ELD und ALAC). Ergebnis: $HOME/ffmpeg-mini (wird in airplay-bridge.exe fest eingebaut).
# Vorher brachte das FFmpeg-Paket von MSYS2 rund 70 DLLs (über 100 MB) mit ins Setup.
# Lizenz der schlanken Version: LGPL-2.1 (ohne GPL-Teile), Quelle: github.com/FFmpeg/FFmpeg, Tag unten.
set -e
VER=n7.1.1
# Bau-Kennung: ändern, wenn sich die Optionen unten ändern (erzwingt Neubau)
BUILD="$VER-2"
ziel="$HOME/ffmpeg-mini"
if [ -f "$ziel/lib/libavcodec.a" ] && [ "$(cat "$ziel/version.txt" 2>/dev/null)" = "$BUILD" ]; then
  exit 0
fi
echo "Baue schlanke FFmpeg-Version ($VER, nur Ton-Decoder) - einmalig, dauert 1-3 Minuten ..."
pacman -S --needed --noconfirm git make mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-pkgconf >/dev/null 2>&1
src="$HOME/ffmpeg-src"
rm -rf "$src"
git -c advice.detachedHead=false clone -q --depth 1 --branch "$VER" https://github.com/FFmpeg/FFmpeg.git "$src" 2>&1 | grep -v "kein Commit\|is not a commit" || true
cd "$src"
# Windows-Pfad als Prefix, damit gcc/pkgconf (native Windows-Programme) die Pfade in der .pc-Datei verstehen
./configure --prefix="$(cygpath -m "$ziel")" \
  --disable-everything --disable-programs --disable-doc --disable-network \
  --disable-avdevice --disable-avformat --disable-swscale --disable-swresample \
  --disable-postproc --disable-avfilter --disable-x86asm --disable-debug \
  --disable-autodetect --disable-iconv --disable-vaapi \
  --enable-decoder=aac,alac \
  --enable-static --disable-shared >/dev/null
make -j4 >/dev/null
rm -rf "$ziel"
make install >/dev/null
echo "$BUILD" > "$ziel/version.txt"
cd "$HOME"
rm -rf "$src"
echo "FFmpeg fertig: $ziel"
