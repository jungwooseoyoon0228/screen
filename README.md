<p align="center">
  <img src="docs/logo.png" width="128" alt="SynqX logo">
</p>

<h1 align="center">SynqX</h1>

<p align="center">
  <b>Mirror your iPhone and Android screen to your computer (Windows, Linux) – smooth, with sound, inside a realistic device frame.</b>
</p>

<p align="center">
  <a href="https://github.com/eeemyn/SynqX/releases/latest"><img src="https://img.shields.io/github/v/release/eeemyn/SynqX?label=download&color=7c3aed" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-0078d4" alt="Windows | Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="GPL-3.0"></a>
  <img src="https://img.shields.io/badge/made%20with-Rust-dea584" alt="Rust">
</p>

<p align="center">
  <a href="#english">English</a> · <a href="#deutsch">Deutsch</a>
</p>

<p align="center">
  <img src="docs/bilder/demo.gif" width="300" alt="SynqX demo: waiting screen, settings, mini mode">
</p>

<p align="center">
  <img src="docs/bilder/start.png" width="19%" alt="Waiting screen">
  <img src="docs/bilder/einstellungen.png" width="19%" alt="Settings">
  <img src="docs/bilder/tastenkuerzel.png" width="19%" alt="Shortcuts">
  <img src="docs/bilder/android-koppeln.png" width="19%" alt="Pair Android">
  <img src="docs/bilder/tooltip.png" width="19%" alt="Sidebar with tooltip">
</p>

---

<a id="english"></a>
## English

SynqX (formerly *iPhoneSpiegel*) is a free, open-source screen mirroring app for Windows 10/11 and Linux.
Tap **Screen Mirroring** on your iPhone, or plug in your Android phone, and your screen appears in a
floating window that looks exactly like your phone. View only – no remote control.

### Features
- **Low latency** – hardware decoding on the GPU on Windows (Media Foundation + Direct3D 11), FFmpeg decoding on
  Linux, up to 120 fps, optional smoothing against Wi-Fi jitter, H.264 or H.265.
- **Sound** with volume control; the iPhone's volume buttons work too. The audio buffer adapts
  automatically to unstable Wi-Fi.
- **Exact frame for every iPhone** from iPhone 8 to iPhone 18 Pro Max (including the foldable iPhone Duo),
  with the real notch / Dynamic Island size and selectable case color.
- **Rotates automatically** with your phone; photos and videos fill the window.
- **Android via USB or Wi-Fi** – plug in the phone or pair once with a QR code. Picture and, from
  Android 11, sound.
- **iPhone via USB cable** – with Personal Hotspot, AirPlay runs over the cable instead of Wi-Fi.
- **Secure by default** – PIN on first connection, paired devices are remembered, only works in private networks.
- **Polished, minimal UI** in an Apple-like style with smooth spring animations, full screen, pause,
  tray icon and keyboard shortcuts.
- **Mini mode** – a small borderless window in a corner that shows only the picture, e.g. for a video on the side
  (Ctrl + M, shortcut adjustable).
- **Presentation mode** – for demos, screen recordings and presentations: the phone with its frame fills the screen,
  centered in front of a calm background (Dark, SynqX violet or Black). The side bar and the mouse pointer stay out of
  sight until you need them (Ctrl + P or Settings → Window, shortcut adjustable).
- **Easy start** – a short setup guide on first start checks the network and firewall for you; one click creates an
  **error report** (ZIP) you can send if something goes wrong.
- **Automatic updates** with one click. English and German.
- **Windows and Linux** – one release, two downloads, the same features.

### Installation (Windows)
1. Download `SynqX-Setup-x.y.z.exe` from the [**latest release**](https://github.com/eeemyn/SynqX/releases/latest) and run it.
   Each release lists the SHA256 checksum – check it with `Get-FileHash .\SynqX-Setup-x.y.z.exe` in PowerShell.
2. Put your phone and PC on the same home network. In Windows the network must be set to **Private**.
3. **iPhone:** Control Center → **Screen Mirroring** → **SynqX** → enter the PIN shown in the app window.

> [!NOTE]
> **“Windows protected your PC” / “Unknown publisher”?** That is expected. SynqX is a free hobby project and the
> setup is not signed with a paid code-signing certificate, so Microsoft Defender SmartScreen does not know it yet.
> Click **More info** → **Run anyway**. Only download the setup from this repository's
> [Releases](https://github.com/eeemyn/SynqX/releases/latest) page – the complete source code is public here.
>
> <img src="docs/bilder/smartscreen-en.png" width="600" alt="SmartScreen: click More info, then Run anyway">

### Installation (Linux)
1. Download `SynqX-x.y.z-linux-x86_64.AppImage` from the [**latest release**](https://github.com/eeemyn/SynqX/releases/latest)
   (x86_64; Ubuntu 22.04+, Debian 12+, Fedora 36+ and similar).
2. Make it executable and start it: `chmod +x SynqX-*.AppImage && ./SynqX-*.AppImage`
   (or file manager → Properties → *Allow executing file as program*). If it does not start, install FUSE
   (`sudo apt install libfuse2` on Ubuntu/Debian) or run it with `--appimage-extract-and-run`.
3. If a firewall is active, allow AirPlay: UDP 5353 (device discovery) and TCP/UDP 7000–7100, e.g.
   `sudo ufw allow 5353/udp && sudo ufw allow 7000:7100/tcp && sudo ufw allow 7000:7100/udp`.
4. **iPhone:** Control Center → **Screen Mirroring** → **SynqX**.

The transparent window around the phone needs a compositing desktop (GNOME, KDE Plasma, Cinnamon, Xfce with
compositing …). Settings and logs are in `~/.config/SynqX`.

<details>
<summary><b>iPhone via USB cable</b></summary>

**Windows:**
1. Install **Apple Devices** (Microsoft Store) or iTunes for the USB driver.
2. iPhone: Settings → **Personal Hotspot** → turn on "Allow Others to Join", then plug in the cable.
3. Set the new "iPhone" network to **Private** in Windows and connect via Screen Mirroring as usual.
4. Since iOS 27 the iPhone sends only H.265 over the cable. Windows needs the **HEVC Video Extensions**
   (Microsoft Store) for that; SynqX then switches to H.265 by itself.

**Linux:** turn on Personal Hotspot on the iPhone and plug in the cable – no extra driver needed (the `ipheth` driver
and `usbmuxd` are included in most distributions). H.265 works out of the box.
</details>

<details>
<summary><b>Android</b></summary>

1. Enable Developer options: Settings → About phone → tap **Build number** 7 times.
2. Settings → System → Developer options → turn on **USB debugging**.
3. Plug in the phone and confirm **"Allow USB debugging"**. The screen appears automatically.

**Wireless (Android 11+):** in SynqX open Settings → **Pair Android wirelessly**. On the phone:
Developer options → **Wireless debugging** → "Pair device with QR code" → scan the code in the app window.
</details>

### Controls
| Action | Result |
|---|---|
| Drag the phone | Move the window |
| Drag an edge or corner | Resize (keeps the shape) |
| Ctrl + mouse wheel | Bigger / smaller |
| Ctrl + F | Fit to screen (as big as possible, centered) |
| Ctrl + 0 | Reset window size |
| Ctrl + , | Settings |
| Ctrl + M | Mini mode on / off (double-click or Esc to return) |
| Ctrl + P | Presentation mode on / off (Esc to exit) |
| Ctrl + I | Performance overlay on / off (frame rate, gaps, buffer, decoder) |
| Ctrl + T | Always on top on / off |
| Space | Pause |
| M | Mute / unmute |
| F11 or double-click | Full screen (Esc to exit) |
| Mouse wheel over the speaker icon | Volume |

On Linux, **Ctrl + Q** quits.

### Troubleshooting
- **The iPhone doesn't find SynqX:** set the Windows network profile to **Private**
  (Settings → Network & Internet → your network). Phone and PC must be on the same network.
- **Stuttering picture or sound:** use 5 GHz Wi-Fi or a USB cable.
- **Something else?** Settings → Help → **Create error report …** saves a ZIP on your desktop. Please attach it to a
  [bug report](https://github.com/eeemyn/SynqX/issues/new/choose). Logs are in `%APPDATA%\SynqX` (Windows)
  or `~/.config/SynqX` (Linux).

### Building from source
Requirements: Windows 10/11 (x64), [Rust](https://rustup.rs), [MSYS2](https://www.msys2.org) in `C:\msys64`
and the [UxPlay sources](https://github.com/FDH2/UxPlay) in `C:\msys64\home\<user>\UxPlay`
(the commit used for releases is in `bridge/uxplay-commit.txt`).

```bat
REM 1. Build the AirPlay service (C, UxPlay protocol core) with MSYS2 UCRT64
bridge\bauen.bat
REM 2. Build and run the app (downloads adb + scrcpy-server on first run)
starten.bat
REM 3. Optional: build the installer (Inno Setup)
paket\paket-bauen.bat
```

**Linux:** Rust, git, cmake, ninja, pkg-config, curl and a C compiler (Ubuntu: `build-essential cmake ninja-build
pkg-config nasm libssl-dev libasound2-dev`). Then `bash paket/unix-bauen.sh` builds the static libraries once, the
AirPlay service, the app and the finished `.AppImage` in `paket/Ausgabe`. For development, `cargo run -p synqx-desktop` uses the
FFmpeg packages of the system (e.g. `libavcodec-dev libswscale-dev`) and `airplay-bridge` from `bridge/build-unix/` (built by the script).

| Part | Purpose |
|---|---|
| `bridge/` | `airplay-bridge.exe`: AirPlay receiver based on UxPlay, sends video, audio and events to the app |
| `crates/app` | Windows app: window, UI, device models, main loop (Win32, DirectComposition, Direct2D) |
| `crates/desktop` | Linux app: same logic and look with [egui](https://github.com/emilk/egui) (OpenGL); shares device models, settings and updates with `crates/app` |
| `crates/airplay` | Starts the AirPlay service and reads its messages |
| `crates/android` | Android mirroring via adb and scrcpy-server |
| `crates/decoder` | Video decoding: Windows Media Foundation (GPU); Linux FFmpeg |
| `crates/audio` | Audio output: WASAPI (Windows), [cpal](https://github.com/RustAudio/cpal) (Linux: ALSA/PulseAudio/PipeWire) |
| `paket/` | Windows installer (Inno Setup), `unix-bauen.sh` for the Linux AppImage |
| `.github/workflows/build.yml` | Builds both downloads on GitHub Actions and attaches them with their SHA256 checksums to one draft release |

### Credits
SynqX stands on the shoulders of these projects:
- [**UxPlay**](https://github.com/FDH2/UxPlay) by F. Duncanh and contributors – the AirPlay protocol core (GPL-3.0),
  based on [RPiPlay](https://github.com/FD-/RPiPlay) and [shairplay](https://github.com/juhovh/shairplay)
- [**scrcpy**](https://github.com/Genymobile/scrcpy) by Genymobile / Romain Vimont (Apache-2.0) – Android screen and audio capture
- [**Android SDK Platform-Tools**](https://developer.android.com/tools/releases/platform-tools) – `adb`
- [**FFmpeg**](https://ffmpeg.org) (LGPL-2.1) – audio decoding (AAC-ELD, AAC, ALAC), slim static build via `bridge/ffmpeg-mini.sh`;
  on Linux also video decoding (`paket/unix-abhaengigkeiten.sh`)
- [**egui / eframe**](https://github.com/emilk/egui), [winit](https://github.com/rust-windowing/winit) and
  [cpal](https://github.com/RustAudio/cpal) (MIT/Apache-2.0) – window, drawing and sound on Linux;
  [libplist](https://github.com/libimobiledevice/libplist) (LGPL-2.1), [AppImage](https://appimage.org) tools
- mDNS part of UxPlay (kgbook, LGPL-2.1) – adapted copy in `bridge/mdnsd`
- [**OpenSSL**](https://www.openssl.org), [llhttp](https://github.com/nodejs/llhttp), [windows-rs](https://github.com/microsoft/windows-rs),
  [MSYS2](https://www.msys2.org) and [Inno Setup](https://jrsoftware.org/isinfo.php)

Developed by [Emin](https://github.com/eeemyn) together with [Claude](https://claude.ai) by
[Anthropic](https://www.anthropic.com) (Claude Code).

### License
[GPL-3.0-or-later](LICENSE), because the AirPlay part is based on UxPlay (GPL-3.0). The installer and the AppImage
include the complete source code.

AirPlay and iPhone are trademarks of Apple Inc. Android is a trademark of Google LLC.
This project is not affiliated with Apple or Google.

---

<a id="deutsch"></a>
## Deutsch

SynqX (früher *iPhoneSpiegel*) ist eine kostenlose Open-Source-App für Windows 10/11 und Linux, die den Bildschirm
deines iPhones oder Android-Handys auf den Computer spiegelt. Am iPhone **Bildschirmsynchronisierung** antippen
oder das Android-Handy anstecken – das Bild erscheint in einem schwebenden Fenster, das genau wie dein
Handy aussieht. Nur anzeigen, keine Fernsteuerung.

### Funktionen
- **Geringe Verzögerung:** Dekodierung auf der Grafikkarte (Windows) bzw. mit FFmpeg (Linux), bis 120 Bilder/s, optionale
  Glättung gegen WLAN-Schwankungen, H.264 oder H.265.
- **Ton** mit Lautstärkeregler, die Lautstärketasten des iPhones steuern mit. Der Ton-Puffer passt sich
  automatisch an wackliges WLAN an.
- **Exakter Rahmen für jedes iPhone** ab iPhone 8 bis iPhone 18 Pro Max (auch das faltbare iPhone Duo),
  mit echter Notch/Dynamic Island und wählbarer Gehäusefarbe.
- **Dreht automatisch** mit; Fotos und Videos werden formatfüllend gezeigt.
- **Android per USB oder WLAN:** einstecken oder einmal per QR-Code koppeln. Bild und ab Android 11 auch Ton.
- **iPhone per USB-Kabel:** mit persönlichem Hotspot läuft AirPlay über das Kabel statt übers WLAN.
- **Sicher:** PIN beim ersten Verbinden, gekoppelte Geräte werden gemerkt, nur in privaten Netzwerken.
- **Schlichte Oberfläche im Apple-Stil** mit weichen Animationen, Vollbild, Pause, Tray-Symbol und Tastenkürzeln.
- **Mini-Modus:** kleines randloses Fenster in einer Ecke, das nur das Bild zeigt, z. B. für ein Video nebenbei
  (Strg + M, Kürzel änderbar).
- **Präsentationsmodus:** für Vorführungen, Bildschirmaufnahmen und Präsentationen – das Handy mit Rahmen steht groß
  und mittig vor einem ruhigen Hintergrund (Dunkel, SynqX-Violett oder Schwarz). Seitenleiste und Mauszeiger bleiben
  unsichtbar, bis man sie braucht (Strg + P oder Einstellungen → Fenster, Kürzel änderbar).
- **Einfacher Start:** Eine kurze Einrichtungshilfe prüft beim ersten Start Netzwerk und Firewall; per Klick entsteht
  ein **Fehlerbericht** (ZIP), den man bei Problemen schicken kann.
- **Automatische Updates** per Klick. Deutsch und Englisch.
- **Windows und Linux:** ein Release, zwei Downloads, dieselben Funktionen.

### Installieren (Windows)
1. Unter [**Releases**](https://github.com/eeemyn/SynqX/releases/latest) `SynqX-Setup-x.y.z.exe` herunterladen und starten.
   Jedes Release nennt die SHA256-Prüfsumme – prüfen mit `Get-FileHash .\SynqX-Setup-x.y.z.exe` in PowerShell.
2. Handy und PC ins selbe Heimnetz. Das Netzwerk muss in Windows auf **Privat** stehen.
3. **iPhone:** Kontrollzentrum → **Bildschirmsynchronisierung** → **SynqX** → PIN aus dem App-Fenster eingeben.

> [!NOTE]
> **„Der Computer wurde durch Windows geschützt“ / „Unbekannter Herausgeber“?** Das ist normal. SynqX ist ein
> kostenloses Hobbyprojekt, das Setup ist nicht mit einem kostenpflichtigen Code-Signing-Zertifikat signiert,
> deshalb kennt Microsoft Defender SmartScreen es noch nicht. Auf **Weitere Informationen** → **Trotzdem ausführen**
> klicken. Das Setup nur über die [Releases](https://github.com/eeemyn/SynqX/releases/latest) dieses Repos
> herunterladen – der komplette Quellcode ist hier öffentlich.
>
> <img src="docs/bilder/smartscreen-de.png" width="600" alt="SmartScreen: Weitere Informationen, dann Trotzdem ausführen">

### Installieren (Linux)
1. Unter [**Releases**](https://github.com/eeemyn/SynqX/releases/latest) `SynqX-x.y.z-linux-x86_64.AppImage`
   herunterladen (x86_64; Ubuntu ab 22.04, Debian ab 12, Fedora ab 36 u. Ä.).
2. Ausführbar machen und starten: `chmod +x SynqX-*.AppImage && ./SynqX-*.AppImage`
   (oder Dateimanager → Eigenschaften → *Datei als Programm ausführen*). Startet es nicht, FUSE installieren
   (`sudo apt install libfuse2` unter Ubuntu/Debian) oder mit `--appimage-extract-and-run` starten.
3. Ist eine Firewall aktiv, AirPlay freigeben: UDP 5353 (Gerätesuche) und TCP/UDP 7000–7100, z. B.
   `sudo ufw allow 5353/udp && sudo ufw allow 7000:7100/tcp && sudo ufw allow 7000:7100/udp`.
4. **iPhone:** Kontrollzentrum → **Bildschirmsynchronisierung** → **SynqX**.

Das durchsichtige Fenster um das Handy braucht einen Desktop mit Compositing (GNOME, KDE Plasma, Cinnamon, Xfce mit
Compositing …). Einstellungen und Protokolle liegen in `~/.config/SynqX`.

<details>
<summary><b>iPhone per USB-Kabel</b></summary>

**Windows:**
1. Am PC **„Apple-Geräte“** (Microsoft Store) oder iTunes installieren (USB-Treiber).
2. iPhone: Einstellungen → **Persönlicher Hotspot** → „Zugriff für andere erlauben“ an, Kabel anstecken.
3. Das neue Netzwerk „iPhone“ in Windows auf **Privat** stellen und wie gewohnt verbinden.
4. Seit iOS 27 schickt das iPhone übers Kabel nur H.265. Dafür braucht Windows die **HEVC-Videoerweiterung**
   (Microsoft Store); SynqX stellt dann selbst auf H.265 um.

**Linux:** am iPhone „Persönlicher Hotspot“ einschalten und Kabel anstecken – kein zusätzlicher Treiber nötig
(`ipheth` und `usbmuxd` sind bei den meisten Distributionen dabei). H.265 geht ohne Zusatz.
</details>

<details>
<summary><b>Android</b></summary>

1. Entwickleroptionen freischalten: Einstellungen → Über das Telefon → 7× auf **Build-Nummer** tippen.
2. Einstellungen → System → Entwickleroptionen → **USB-Debugging** einschalten.
3. Handy anstecken und **„USB-Debugging zulassen“** bestätigen. Das Bild erscheint von selbst.

**Kabellos (ab Android 11):** in SynqX Einstellungen → **Android kabellos koppeln**. Am Handy:
Entwickleroptionen → **Kabelloses Debugging** → „Gerät über QR-Code koppeln“ → Code im App-Fenster scannen.
</details>

### Bedienung
| Aktion | Wirkung |
|---|---|
| Handy ziehen | Fenster verschieben |
| Kante oder Ecke ziehen | Größe ändern (Form bleibt erhalten) |
| Strg + Mausrad | größer / kleiner |
| Strg + F | An Bildschirm anpassen (so groß wie möglich, mittig) |
| Strg + 0 | Fenstergröße zurücksetzen |
| Strg + , | Einstellungen |
| Strg + M | Mini-Modus an / aus (zurück per Doppelklick oder Esc) |
| Strg + P | Präsentationsmodus an / aus (Esc beendet) |
| Strg + I | Leistungsanzeige an / aus (Bildrate, Lücken, Puffer, Decoder) |
| Strg + T | Immer im Vordergrund an / aus |
| Leertaste | Pause |
| M | Ton an / aus |
| F11 oder Doppelklick | Vollbild (Esc beendet) |
| Mausrad über dem Lautsprecher-Symbol | Lautstärke |

Unter Linux beendet **Strg + Q** die App.

### Hilfe bei Problemen
- **Das iPhone findet SynqX nicht:** In Windows das Netzwerkprofil auf **Privat** stellen
  (Einstellungen → Netzwerk und Internet → dein Netzwerk). Handy und PC müssen im selben Netz sein.
- **Bild oder Ton ruckelt:** 5-GHz-WLAN oder USB-Kabel nutzen.
- **Etwas anderes?** Einstellungen → Hilfe → **Fehlerbericht erstellen …** legt eine ZIP auf den Desktop. Bitte an eine
  [Fehlermeldung](https://github.com/eeemyn/SynqX/issues/new/choose) anhängen. Protokolle liegen in `%APPDATA%\SynqX` (Windows)
  bzw. `~/.config/SynqX` (Linux).

Selbst bauen, Aufbau, Danksagungen und Lizenz: siehe den [englischen Teil](#english) oben.
