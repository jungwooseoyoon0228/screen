@echo off
REM Baut die fertige Installationsdatei für Freunde:
REM   paket\Ausgabe\SynqX-Setup-1.7.1.exe
REM Voraussetzungen wie beim Entwickeln: MSYS2 + UxPlay (Phase 1), Rust.
REM Inno Setup wird bei Bedarf automatisch per winget installiert.
setlocal
cd /d "%~dp0.."
set ROOT=%CD%
set MSYSTEM=UCRT64
set CHERE_INVOKING=1
set BASH=C:\msys64\usr\bin\bash.exe

echo.
echo [1/5] AirPlay-Dienst bauen ...
"%BASH%" -lc "pacman -S --needed --noconfirm mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-openssl >/dev/null && cd bridge && bash ffmpeg-mini.sh && cmake -G Ninja -B build -DCMAKE_BUILD_TYPE=Release -DUXPLAY_DIR=$HOME/UxPlay -DFFMPEG_MINI=$HOME/ffmpeg-mini >/dev/null && ninja -C build -j 4"
if errorlevel 1 goto fehler

echo.
echo [2/5] App bauen (Release) ...
REM Laufzeitbibliothek fest einbauen (Freunde brauchen kein Visual C++ Redistributable),
REM eigener Zielordner, damit starten.bat nicht jedes Mal neu bauen muss
set RUSTFLAGS=-C target-feature=+crt-static
set CARGO_TARGET_DIR=%ROOT%\target\paket
cargo build --release
if errorlevel 1 goto fehler

echo.
echo [3/5] Dateien zusammenstellen ...
if exist paket\dist rmdir /s /q paket\dist
mkdir paket\dist
copy /y target\paket\release\SynqX.exe paket\dist\ >nul || goto fehler
copy /y bridge\build\airplay-bridge.exe paket\dist\ >nul || goto fehler
REM alle DLLs, die der AirPlay-Dienst aus MSYS2 braucht (rekursiv, per objdump)
"%BASH%" -lc "bash paket/dlls-sammeln.sh bridge/build/airplay-bridge.exe paket/dist"
if errorlevel 1 goto fehler
"%BASH%" -lc "cp $HOME/UxPlay/LICENSE paket/dist/LICENSE.txt"
if errorlevel 1 goto fehler
copy /y paket\LIESMICH.txt paket\dist\ >nul
REM Korean readme (UTF-8)
copy /y paket\README_KO.txt paket\dist\ >nul
REM Android: adb + scrcpy-Server (werden bei Bedarf heruntergeladen)
call paket\android-holen.bat
if errorlevel 1 goto fehler
mkdir paket\dist\android
copy /y android\* paket\dist\android\ >nul || goto fehler

echo.
echo [4/5] Quellcode beilegen (GPL) ...
"%SystemRoot%\System32\tar.exe" -a -c -f paket\dist\Quellcode-SynqX.zip --exclude=target --exclude=build --exclude=dist --exclude=Ausgabe Cargo.toml Cargo.lock README.md README_KO.md crates bridge paket
if errorlevel 1 goto fehler
"%SystemRoot%\System32\tar.exe" -a -c -f paket\dist\Quellcode-UxPlay.zip --exclude=build -C C:\msys64\home\%USERNAME% UxPlay
if errorlevel 1 goto fehler

echo.
echo [5/5] Installer bauen ...
REM Hinweis: Programmpfad mit Klammern nie in if-Bloecken verwenden (cmd bricht sonst ab)
set "ISCC="
set "PF86=%ProgramFiles(x86)%"
call :finde_iscc
if defined ISCC goto iscc_da
echo Inno Setup fehlt, wird installiert ...
if defined CI choco install innosetup -y --no-progress
if not defined CI winget install -e --id JRSoftware.InnoSetup --silent --accept-package-agreements --accept-source-agreements
call :finde_iscc
if not defined ISCC goto kein_iscc
:iscc_da
"%ISCC%" /Q paket\SynqX.iss
if errorlevel 1 goto fehler

echo.
echo FERTIG: paket\Ausgabe\SynqX-Setup-1.7.1.exe
echo Diese eine Datei an deine Freunde schicken.
REM Auf GitHub (Actions, CI=true) kein Explorer und kein Warten auf Tastendruck
if not defined CI explorer paket\Ausgabe
if not defined CI pause
exit /b 0

:finde_iscc
if exist "%PF86%\Inno Setup 6\ISCC.exe" set "ISCC=%PF86%\Inno Setup 6\ISCC.exe"
if exist "%ProgramFiles%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if exist "%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
exit /b 0

:kein_iscc
echo Inno Setup konnte nicht gefunden werden.
echo Bitte von https://jrsoftware.org/isdl.php installieren und das Skript neu starten.
start "" https://jrsoftware.org/isdl.php
goto fehler

:fehler
echo.
echo FEHLER beim Bauen des Pakets. Bitte die Meldungen oben prüfen.
if not defined CI pause
exit /b 1
