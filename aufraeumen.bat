@echo off
chcp 65001 >nul
REM Räumt Build-Dateien auf, um Speicher freizugeben. Alles hier wird beim nächsten Bauen neu erzeugt.
REM Quellcode, Einstellungen, gekoppelte iPhones und das neueste Setup bleiben erhalten.
cd /d "%~dp0"
echo.
echo Das wird geloescht:
echo   - target\                    Rust-Build (wird bei starten.bat / paket-bauen.bat neu gebaut, dauert ein paar Minuten)
echo   - bridge\build\              AirPlay-Dienst-Build (bridge\bauen.bat baut ihn neu)
echo   - paket\dist\                Zwischenordner fuer das Setup
echo   - alte Setups in paket\Ausgabe (nur das neueste bleibt)
echo   - Cargo-Downloadcache        (%USERPROFILE%\.cargo\registry\cache)
echo   - MSYS2-Paketcache und der alte UxPlay-Testbuild aus Phase 1 (UxPlay-Quellcode bleibt)
echo.
choice /m "Jetzt aufraeumen"
if errorlevel 2 goto :eof

if exist target (
  echo Loesche target ...
  rmdir /s /q target
)
if exist bridge\build (
  echo Loesche bridge\build ...
  rmdir /s /q bridge\build
)
if exist paket\dist (
  echo Loesche paket\dist ...
  rmdir /s /q paket\dist
)
if exist paket\Ausgabe (
  echo Loesche alte Setups ...
  set "NEUESTES="
  for /f "delims=" %%f in ('dir /b /o-d "paket\Ausgabe\*-Setup-*.exe" 2^>nul') do (
    if not defined NEUESTES (set "NEUESTES=%%f") else (del /q "paket\Ausgabe\%%f")
  )
  del /q "paket\Ausgabe\Release-Text-*.md" 2>nul
)
if exist "%USERPROFILE%\.cargo\registry\cache" (
  echo Loesche Cargo-Downloadcache ...
  rmdir /s /q "%USERPROFILE%\.cargo\registry\cache"
)
if exist C:\msys64\usr\bin\bash.exe (
  echo Leere MSYS2-Paketcache ...
  C:\msys64\usr\bin\bash.exe -lc "pacman -Scc --noconfirm >/dev/null 2>&1; rm -rf $HOME/UxPlay/build"
)
echo.
echo FERTIG. Speicher ist freigegeben.
pause
