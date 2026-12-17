@echo off
REM Laedt die Werkzeuge fuer Android-Spiegelung nach android\ (nicht im Git-Repo):
REM   adb.exe + DLLs  (Android SDK Platform-Tools von Google)
REM   scrcpy-server   (von github.com/Genymobile/scrcpy, Apache-2.0, Pruefsumme wird geprueft)
REM Wird von starten.bat und paket-bauen.bat aufgerufen. Ohne diese Dateien laeuft die App nur mit iPhone.
setlocal
cd /d "%~dp0.."
set "ZIEL=%CD%\android"
set "SCRCPY_VER=5.0.1"
set "SCRCPY_SHA=764eb6f79811d5211fe9df341120882ba9994c7a61b897d7bf3fb662e53bc536"
set "CURL=%SystemRoot%\System32\curl.exe"
set "TAR=%SystemRoot%\System32\tar.exe"
set "TMPD=%TEMP%\SynqX-android"
if not exist "%ZIEL%" mkdir "%ZIEL%"

if exist "%ZIEL%\adb.exe" goto adb_da
echo Android: lade ADB (Platform-Tools von Google) ...
if exist "%TMPD%" rmdir /s /q "%TMPD%"
mkdir "%TMPD%"
"%CURL%" -fsSL -o "%TMPD%\pt.zip" https://dl.google.com/android/repository/platform-tools-latest-windows.zip
if errorlevel 1 goto fehler
"%TAR%" -xf "%TMPD%\pt.zip" -C "%TMPD%"
if errorlevel 1 goto fehler
copy /y "%TMPD%\platform-tools\adb.exe" "%ZIEL%\" >nul || goto fehler
copy /y "%TMPD%\platform-tools\AdbWinApi.dll" "%ZIEL%\" >nul || goto fehler
copy /y "%TMPD%\platform-tools\AdbWinUsbApi.dll" "%ZIEL%\" >nul || goto fehler
copy /y "%TMPD%\platform-tools\NOTICE.txt" "%ZIEL%\NOTICE-platform-tools.txt" >nul
rmdir /s /q "%TMPD%"
:adb_da

REM scrcpy-Server: muss genau zur Version in der App passen (crates\android\src\lib.rs)
findstr /x /c:"%SCRCPY_VER%" "%ZIEL%\scrcpy-version.txt" >nul 2>&1
if not errorlevel 1 if exist "%ZIEL%\scrcpy-server" goto server_da
echo Android: lade scrcpy-Server %SCRCPY_VER% ...
"%CURL%" -fsSL -o "%ZIEL%\scrcpy-server.neu" https://github.com/Genymobile/scrcpy/releases/download/v%SCRCPY_VER%/scrcpy-server-v%SCRCPY_VER%
if errorlevel 1 goto fehler
certutil -hashfile "%ZIEL%\scrcpy-server.neu" SHA256 | findstr /i /c:"%SCRCPY_SHA%" >nul
if errorlevel 1 goto falsche_summe
move /y "%ZIEL%\scrcpy-server.neu" "%ZIEL%\scrcpy-server" >nul || goto fehler
> "%ZIEL%\scrcpy-version.txt" echo %SCRCPY_VER%
"%CURL%" -fsSL -o "%ZIEL%\LICENSE-scrcpy.txt" https://raw.githubusercontent.com/Genymobile/scrcpy/v%SCRCPY_VER%/LICENSE
:server_da
echo Android-Werkzeuge bereit.
exit /b 0

:falsche_summe
del "%ZIEL%\scrcpy-server.neu" >nul 2>&1
echo FEHLER: scrcpy-Server hat eine falsche Pruefsumme, wurde nicht uebernommen.
exit /b 1

:fehler
echo FEHLER: Android-Werkzeuge konnten nicht geladen werden (Internet?). Die App laeuft trotzdem mit iPhone.
exit /b 1
