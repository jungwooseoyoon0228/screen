@echo off
REM Baut und startet SynqX (Entwicklerversion) (Release = fluessig und sparsam)
cd /d "%~dp0"
REM Android-Werkzeuge (adb, scrcpy-Server) beim ersten Mal herunterladen
call paket\android-holen.bat
cargo run --release
if errorlevel 1 pause
