@echo off
REM Baut airplay-bridge.exe (AirPlay-Empfang) mit MSYS2 UCRT64.
REM Voraussetzung: MSYS2 in C:\msys64 und UxPlay in C:\msys64\home\%USERNAME%\UxPlay (aus Phase 1)
cd /d "%~dp0"
set MSYSTEM=UCRT64
set CHERE_INVOKING=1
C:\msys64\usr\bin\bash.exe -lc "pacman -S --needed --noconfirm mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-openssl >/dev/null && bash ffmpeg-mini.sh && cmake -G Ninja -B build -DCMAKE_BUILD_TYPE=Release -DUXPLAY_DIR=$HOME/UxPlay -DFFMPEG_MINI=$HOME/ffmpeg-mini && ninja -C build -j 4"
if errorlevel 1 (
  echo.
  echo FEHLER beim Bauen. Bitte die Meldungen oben prüfen.
) else (
  echo.
  echo FERTIG: bridge\build\airplay-bridge.exe
)
pause
