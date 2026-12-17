# Security Policy / Sicherheit

## English

### Supported versions
Only the **latest release** of SynqX receives fixes. The app checks for updates at start and installs
them with one click.

### Reporting a vulnerability
Please **do not** open a public issue for security problems. Instead, report them privately:
**Security → Report a vulnerability** in this repository
([direct link](https://github.com/eeemyn/SynqX/security/advisories/new)).

Please include what an attacker could do, the steps to reproduce it and the SynqX version.
You will get an answer as soon as possible; SynqX is a hobby project, so please allow a few days.

### How SynqX protects you
- **PIN on first connection** – an iPhone has to enter the PIN shown on the PC once; paired devices are remembered
  (`%APPDATA%\SynqX\gekoppelte_iphones.txt`, can be cleared in the settings).
- **Private networks only** – the installer allows SynqX in the Windows Firewall for *private* networks only.
- **View only** – SynqX never controls the phone (Android: scrcpy runs with control disabled).
- **Updates only from this repository** – the updater accepts downloads from `github.com/eeemyn/SynqX` releases only.
  Every release lists the **SHA256 checksum** of the setup.
- **Error reports stay private** – the error report contains logs and basic PC information, but never the pairing
  keys (`server.pem`, `gekoppelte_iphones.txt`). It is only shared if you send it yourself.
- The setup is **not code-signed** (no paid certificate), so Windows SmartScreen shows “Unknown publisher”.
  Download it only from the [Releases](https://github.com/eeemyn/SynqX/releases/latest) page and compare the checksum:
  `Get-FileHash .\SynqX-Setup-x.y.z.exe` (PowerShell).

## Deutsch

### Unterstützte Versionen
Nur die **neueste Version** von SynqX bekommt Korrekturen. Die App sucht beim Start nach Updates und installiert
sie per Klick.

### Sicherheitslücke melden
Bitte **kein** öffentliches Issue für Sicherheitsprobleme anlegen, sondern vertraulich melden:
**Security → Report a vulnerability** in diesem Repo
([direkter Link](https://github.com/eeemyn/SynqX/security/advisories/new)).

Bitte beschreiben, was ein Angreifer tun könnte, wie es sich nachstellen lässt und welche SynqX-Version betroffen ist.
SynqX ist ein Hobbyprojekt – eine Antwort kann ein paar Tage dauern.

### So schützt SynqX dich
- **PIN beim ersten Verbinden** – ein iPhone muss einmal die PIN vom PC eingeben; gekoppelte Geräte werden gemerkt
  (in den Einstellungen löschbar).
- **Nur private Netzwerke** – das Setup gibt SynqX in der Windows-Firewall nur für *private* Netzwerke frei.
- **Nur anzeigen** – SynqX steuert das Handy nie (Android: scrcpy läuft ohne Steuerung).
- **Updates nur aus diesem Repo** – die Update-Funktion lädt nur Dateien aus den Releases von `github.com/eeemyn/SynqX`.
  Jedes Release nennt die **SHA256-Prüfsumme** des Setups.
- **Fehlerberichte bleiben privat** – sie enthalten Protokolle und Angaben zum PC, aber nie die Kopplungsschlüssel
  (`server.pem`, `gekoppelte_iphones.txt`), und werden nur verschickt, wenn du sie selbst verschickst.
- Das Setup ist **nicht signiert** (kein kostenpflichtiges Zertifikat), darum zeigt Windows „Unbekannter Herausgeber“.
  Nur über die [Releases](https://github.com/eeemyn/SynqX/releases/latest) herunterladen und die Prüfsumme vergleichen:
  `Get-FileHash .\SynqX-Setup-x.y.z.exe` (PowerShell).
