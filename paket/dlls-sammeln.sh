#!/usr/bin/env bash
# Sammelt alle DLLs aus MSYS2 (UCRT64), die airplay-bridge.exe braucht – rekursiv.
# Nutzt objdump statt ldd (ldd bleibt unter Windows manchmal hängen).
# Aufruf: bash paket/dlls-sammeln.sh <exe> <zielordner>
set -e
exe="$1"; ziel="$2"
bin=/ucrt64/bin
declare -A gesehen
warte=("$exe")
while [ ${#warte[@]} -gt 0 ]; do
  datei="${warte[0]}"; warte=("${warte[@]:1}")
  for dll in $(objdump -p "$datei" | awk '/DLL Name:/ {print $3}'); do
    klein="${dll,,}"
    [ -n "${gesehen[$klein]}" ] && continue
    gesehen[$klein]=1
    if [ -f "$bin/$dll" ]; then
      cp -f "$bin/$dll" "$ziel/"
      echo "  $dll"
      warte+=("$bin/$dll")
    fi
  done
done
