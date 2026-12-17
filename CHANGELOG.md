# Changelog / Änderungen

## 1.7.1
**English**
- **Fit to screen (Ctrl + F) now centers the phone** on the current monitor's work area (without the taskbar).
  Before, the window was centered, but because the side bar sits to the right of the phone, the phone itself ended up
  slightly left of the middle. The window now shifts so the phone is exactly in the middle, and the side bar still
  stays fully on screen (in landscape the phone may be a few pixels smaller for that). Reset window size (Ctrl + 0)
  centers the phone the same way. Presentation mode, full screen and mini mode are unchanged; they are still left
  first, as before.

**Deutsch**
- **An Bildschirm anpassen (Strg + F) setzt das Handy jetzt genau in die Mitte** der Arbeitsfläche des aktuellen
  Monitors (ohne Taskleiste). Bisher war das Fenster mittig, durch die Seitenleiste rechts neben dem Handy stand das
  Handy selbst aber etwas links von der Mitte. Jetzt rückt das Fenster so, dass das Handy genau mittig steht, und die
  Seitenleiste bleibt trotzdem ganz auf dem Bildschirm (quer kann das Handy dafür ein paar Pixel kleiner werden).
  Fenstergröße zurücksetzen (Strg + 0) zentriert das Handy genauso. Präsentationsmodus, Vollbild und Mini-Modus
  bleiben unverändert und werden wie bisher zuerst verlassen.

## 1.7.0
**English**
- **New: presentation mode** for demos, screen recordings and presentations (Ctrl + P, or Settings → Window). The phone
  keeps its device frame and floats large and centered on the whole screen in front of a calm background – Dark,
  SynqX (dark violet with a soft glow) or Black, chosen in the settings. The side bar only appears when the mouse
  reaches the right edge, the mouse pointer hides after 2 seconds and Esc exits. The shortcut can be changed like the
  mini mode shortcut.
- **New: minimize animation.** Minimizing (yellow button, taskbar) now shrinks and fades the window smoothly, and it
  grows back when restored. Turned off automatically when animations are switched off in Windows.
- Holding down a shortcut no longer toggles a mode on and off repeatedly.
- **New: performance overlay** (Ctrl + I or Settings → Picture, off by default): a small card in the corner of the
  picture shows frame rate, largest gap, buffer, codec, GPU/CPU decoding and resolution. Never shown in presentation mode.
- **New: always on top** (Ctrl + T or Settings → Window, off by default).
- **More robust:** the AirPlay service is restarted with growing pauses (2 s up to 30 s) instead of in a tight loop and
  a clear message appears after repeated crashes; a hung service is detected by a heartbeat and restarted; a stuck video
  decoder is rebuilt automatically; Android keeps retrying (and restarts ADB) instead of giving up, and a connection lost
  mid-stream is reported; sound no longer reopens in a tight loop when an output device fails right away.
- **Updates fixed for 1.6.0 users:** the first 1.6.0 download was later replaced by a newer build with the same
  version number, so SynqX 1.6.0 never offered it. This version has a new number, so every older version updates again.

**Deutsch**
- **Neu: Präsentationsmodus** für Vorführungen, Bildschirmaufnahmen und Präsentationen (Strg + P oder Einstellungen →
  Fenster). Das Handy behält seinen Gerätrahmen und steht groß und mittig auf dem ganzen Bildschirm vor einem ruhigen
  Hintergrund – Dunkel, SynqX (dunkles Violett mit weichem Lichtschein) oder Schwarz, wählbar in den Einstellungen.
  Die Seitenleiste erscheint nur, wenn die Maus an den rechten Rand kommt, der Mauszeiger verschwindet nach
  2 Sekunden, Esc beendet. Das Kürzel lässt sich wie das Mini-Modus-Kürzel ändern.
- **Neu: Animation beim Minimieren.** Beim Minimieren (gelber Knopf, Taskleiste) schrumpft das Fenster und blendet
  weich aus, beim Wiederherstellen wächst es zurück. Sind Animationen in Windows ausgeschaltet, entfällt sie.
- Ein gedrückt gehaltenes Tastenkürzel schaltet einen Modus nicht mehr ständig an und aus.
- **Neu: Leistungsanzeige** (Strg + I oder Einstellungen → Bild, Standard aus): eine kleine Karte in der Bildecke zeigt
  Bildrate, größte Lücke, Puffer, Videoformat, Dekodierung per Grafikkarte/Prozessor und Auflösung. Im
  Präsentationsmodus nie sichtbar.
- **Neu: Immer im Vordergrund** (Strg + T oder Einstellungen → Fenster, Standard aus).
- **Robuster:** Der AirPlay-Dienst wird mit wachsenden Pausen (2 s bis 30 s) neu gestartet statt in einer Schleife,
  nach wiederholten Abstürzen erscheint ein klarer Hinweis; ein hängender Dienst wird per Lebenszeichen erkannt und neu
  gestartet; ein festgefahrener Video-Decoder wird automatisch neu angelegt; Android versucht es weiter (und startet ADB
  neu), statt aufzugeben, und ein Abbruch mitten im Spiegeln wird gemeldet; der Ton öffnet sich nicht mehr in einer
  Schleife neu, wenn ein Ausgabegerät sofort wieder ausfällt.
- **Updates für 1.6.0-Nutzer repariert:** Der erste 1.6.0-Download wurde später durch einen neueren Stand mit derselben
  Versionsnummer ersetzt, deshalb bot SynqX 1.6.0 ihn nie an. Diese Version hat eine neue Nummer, damit jede ältere
  Version wieder ein Update bekommt.

## 1.6.0 (13.12.2026)
**English**
- **New: SynqX for Linux.** Every release now contains two downloads: the Windows setup and a Linux AppImage
  (`SynqX-<version>-linux-x86_64.AppImage`, Ubuntu 22.04+, Debian 12+, Fedora 36+ and others). The Linux version works
  like the Windows version: iPhone over Wi-Fi or USB cable (Personal Hotspot), Android over USB or wireless pairing,
  the real device frame for every model, sound with volume control, smoothing against Wi-Fi stutter, photo/video mode,
  rotation, full screen, mini mode, the same settings and shortcuts and updates from GitHub – each app downloads its
  own file and replaces itself. On Linux the picture is decoded with FFmpeg.
- **iPhone Duo frame corrected (closed).** The bezel around the outer display was drawn about 5 mm wide all round,
  which made the closed phone look wrong. It now follows Apple's specifications (84.1 × 117.8 mm body, 5.4″ display
  with 1398 × 2034 pixels at 460 ppi): thin 2.75 mm bezel, the hinge on the left with a slightly wider metal strip and
  almost square screen corners on that side, large rounded corners on the right, the round camera hole in the top
  right corner (always visible, like on the real phone) and the buttons on the right edge. Open, the under-display
  camera is no longer drawn as a Dynamic Island.

**Deutsch**
- **Neu: SynqX für Linux.** Jedes Release enthält jetzt zwei Downloads: das Windows-Setup und ein Linux-AppImage
  (`SynqX-<Version>-linux-x86_64.AppImage`, Ubuntu ab 22.04, Debian ab 12, Fedora ab 36 u. a.). Die Linux-Version kann
  dasselbe wie die Windows-Version: iPhone per WLAN oder USB-Kabel (Persönlicher Hotspot), Android per USB oder
  kabellos, echter Gerätrahmen je Modell, Ton mit Lautstärkeregler, Glättung gegen WLAN-Ruckler, Foto-/Video-Modus,
  Drehen, Vollbild, Mini-Modus, dieselben Einstellungen und Tastenkürzel und Updates über GitHub – jede App lädt ihre
  eigene Datei und ersetzt sich selbst. Unter Linux wird das Bild mit FFmpeg dekodiert.
- **iPhone-Duo-Rahmen korrigiert (zugeklappt).** Der Rand um den Außenbildschirm war rundum etwa 5 mm breit
  gezeichnet, dadurch sah das zugeklappte Handy falsch aus. Jetzt nach Apples technischen Daten (Gehäuse
  84,1 × 117,8 mm, 5,4″-Bildschirm mit 1398 × 2034 Pixeln bei 460 ppi): schmaler Rand von 2,75 mm, Scharnier links mit
  etwas breiterer Metallleiste und fast eckigen Bildschirmecken auf dieser Seite, rechts große runde Ecken, das runde
  Kameraloch oben rechts (immer sichtbar wie am echten Gerät) und die Tasten am rechten Rand. Aufgeklappt wird die
  Kamera unter dem Display nicht mehr als Dynamic Island gezeichnet.

## 1.5.1 (12.12.2026)
**English**
- **Fixed: iPhone via USB cable showed no picture** (iOS 27, e.g. iPhone 17 Pro). Over the cable (Personal Hotspot) the
  iPhone now only sends H.265 video, but SynqX offered H.265 only when it was chosen in the settings – the iPhone
  connected, no picture appeared and it gave up after about 30 seconds. Now SynqX offers H.265 automatically as soon as
  the iPhone is connected by cable (if Windows can play H.265, i.e. the HEVC Video Extensions are installed).
  If the iPhone still asks for H.265, SynqX switches over by itself and asks you to reconnect once.
  Without the HEVC Video Extensions the waiting screen now says what is missing instead of failing silently.

**Deutsch**
- **Behoben: iPhone per USB-Kabel zeigte kein Bild** (iOS 27, z. B. iPhone 17 Pro). Übers Kabel (Persönlicher Hotspot)
  schickt das iPhone jetzt nur noch H.265, SynqX bot H.265 aber nur an, wenn es in den Einstellungen gewählt war – das
  iPhone verband sich, es kam kein Bild und nach etwa 30 Sekunden brach es ab. Jetzt bietet SynqX H.265 automatisch an,
  sobald das iPhone per Kabel verbunden ist (wenn Windows H.265 abspielen kann, also die HEVC-Videoerweiterung
  installiert ist). Verlangt das iPhone trotzdem H.265, stellt SynqX selbst um und bittet einmal ums Neuverbinden.
  Ohne HEVC-Videoerweiterung sagt der Warte-Bildschirm jetzt, was fehlt, statt still zu scheitern.

## 1.5.0 (10.12.2026)
**English**
- **Mini mode:** SynqX shrinks to a small borderless window in a corner of the screen that shows only the picture –
  great for a video on the side while you keep working. Turn it on with the new button in the sidebar or
  **Ctrl + M** (the shortcut can be changed in Settings → Window → Mini mode). Move it by dragging, resize it at the
  edges or with Ctrl + mouse wheel, and double-click (or the button in its corner, or Esc) to return.
  It behaves like a normal window (not always on top). Size and position are remembered.
- **First-start guide:** three short steps – network set to “Private” (checked automatically), firewall rule (checked
  automatically) and how to connect on the iPhone. Can be opened again any time: Settings → Help.
- **Error report:** Settings → Help → *Create error report …* saves a ZIP with the logs and basic PC information on the
  desktop, ready to send. Pairing keys are never included.
- **Short Wi-Fi drop-outs:** when the iPhone stops answering for a few seconds, a hint “Connection interrupted – waiting
  …” appears and SynqX keeps the connection open; it continues by itself when the Wi-Fi is back (“Reconnected”).
  If the connection is lost, the waiting screen says so and how to reconnect.
- **iPhone via USB:** the waiting screen shows when the iPhone’s Personal Hotspot is connected by cable
  (“iPhone connected via USB”) – the picture then comes over the cable.
- Action entries in the settings use Apple’s system blue again; destructive entries stay red.
- Keyboard shortcuts: Ctrl shortcuts no longer fire with AltGr (e.g. AltGr + 0 for “}”), Alt shortcuts are possible.
- GitHub: installer is built automatically (GitHub Actions) with SHA256 checksum, issue templates, security policy.

**Deutsch**
- **Mini-Modus:** SynqX wird zu einem kleinen randlosen Fenster in einer Bildschirmecke, das nur das Bild zeigt –
  ideal für ein Video nebenbei. Einschalten mit dem neuen Knopf in der Seitenleiste oder **Strg + M** (Kürzel änderbar
  unter Einstellungen → Fenster → Mini-Modus). Verschieben durch Ziehen, Größe an den Kanten oder mit Strg + Mausrad,
  zurück per Doppelklick (oder Knopf in der Ecke bzw. Esc). Verhält sich wie ein normales Fenster (nicht immer im
  Vordergrund). Größe und Position werden gemerkt.
- **Einrichtungshilfe beim ersten Start:** drei kurze Schritte – Netzwerk auf „Privat“ (wird geprüft),
  Firewall-Freigabe (wird geprüft) und Verbinden am iPhone. Jederzeit wieder unter Einstellungen → Hilfe.
- **Fehlerbericht:** Einstellungen → Hilfe → *Fehlerbericht erstellen …* legt eine ZIP mit Protokollen und Angaben
  zum PC auf den Desktop, fertig zum Verschicken. Kopplungsschlüssel sind nie dabei.
- **Kurze WLAN-Aussetzer:** Meldet sich das iPhone ein paar Sekunden nicht, erscheint „Verbindung unterbrochen –
  warte …“ und SynqX hält die Verbindung offen; ist das WLAN wieder da, geht es von selbst weiter („Wieder verbunden“).
  Reißt die Verbindung ab, sagt der Warte-Bildschirm, wie man neu verbindet.
- **iPhone per USB:** Der Warte-Bildschirm zeigt an, wenn der Persönliche Hotspot per Kabel verbunden ist
  („iPhone per USB-Kabel erkannt“) – das Bild kommt dann übers Kabel.
- Aktionen in den Einstellungen wieder im Systemblau von Apple; rote Einträge bleiben rot.
- Tastenkürzel: Strg-Kürzel lösen nicht mehr bei AltGr aus (z. B. AltGr + 0 für „}“), Alt-Kürzel sind möglich.
- GitHub: Setup wird automatisch gebaut (GitHub Actions) mit SHA256-Prüfsumme, Vorlagen für Fehlermeldungen und Wünsche, Sicherheitsrichtlinie.

## 1.4.0 (09.12.2026) – SynqX
**English**
- **New name and icon: iPhoneSpiegel is now SynqX.** Existing installations update automatically; settings,
  paired iPhones and the AirPlay identity are taken over (`%APPDATA%\iPhoneSpiegel` → `%APPDATA%\SynqX`),
  the program moves from `…\iPhoneSpiegel` to `…\SynqX`, old shortcuts and firewall rules are replaced.
- More robust: only one instance runs at a time (a second start brings the open window to the front),
  crashes and start errors are written to `app.log`, and start errors are shown in a message.
- Updates are found under both the new and the old repository name.
- New: **Fit to screen** (Ctrl + F or in the settings) makes the phone as big as the screen allows.
- Waiting screen and accent color now use the SynqX colors (indigo → violet).
- Fixed: closing the window or “Quit” in the tray now ends the app immediately (before, it sometimes kept running
  in the background until the next mouse movement).
- Shortcuts (Ctrl + F, Ctrl + 0, Ctrl + ,) also work when Ctrl is released very quickly.
- Long words in the waiting text shrink instead of sticking out over the screen edge; the settings panel is fully opaque.
- README in English and German, new logo.

**Deutsch**
- **Neuer Name und neues Symbol: aus iPhoneSpiegel wird SynqX.** Bestehende Installationen werden normal
  aktualisiert; Einstellungen, gekoppelte iPhones und die AirPlay-Kennung werden übernommen, das Programm
  zieht nach `…\SynqX` um, alte Verknüpfungen und Firewall-Regeln werden ersetzt.
- Robuster: Es läuft nur noch eine Instanz (ein zweiter Start holt das offene Fenster nach vorne),
  Abstürze und Startfehler landen im `app.log`, Startfehler werden angezeigt.
- Updates werden unter dem neuen und dem alten Repo-Namen gefunden.
- Neu: **An Bildschirm anpassen** (Strg + F oder in den Einstellungen) macht das Handy so groß wie der Bildschirm erlaubt.
- Warte-Bildschirm und Akzentfarbe in den SynqX-Farben (Indigo → Violett).
- Behoben: Fenster schließen bzw. „Beenden“ im Tray beendet die App sofort (vorher lief sie manchmal im
  Hintergrund weiter, bis die Maus bewegt wurde).
- Tastenkürzel (Strg + F, Strg + 0, Strg + ,) greifen auch, wenn Strg sehr schnell losgelassen wird.
- Lange Wörter im Warte-Text werden verkleinert statt über den Displayrand zu ragen; Einstellungen sind ganz deckend.

## 1.3.3 (09.12.2026)
- **Ton bei wackligem WLAN:** anpassender Ton-Puffer. Reißt der Ton ab, wird der Puffer größer (bis 300 ms)
  statt ständig zu knacken; bei gutem Netz schrumpft er wieder auf 40 ms
- Einstellungen und Android-Koppeln fast deckend: der Warte-Text scheint nicht mehr durch
- README: Bilder „Tastenkürzel“ und „Android koppeln“ neu aufgenommen

## 1.3.2 (09.12.2026)
- Android kabellos koppeln: × reagiert beim ersten Klick (vorher galt das Display als Fläche zum Fenster-Ziehen)
  und leuchtet beim Drüberfahren auf; Abbrechen wird im Log vermerkt

## 1.3.1 (09.12.2026)
- Android kabellos koppeln: Anleitung wird jetzt umgebrochen und ist ganz lesbar (quer: Text neben dem QR-Code)
- Koppeln lässt sich per Klick aufs Handy oder × abbrechen und schließt sich automatisch, wenn sich ein iPhone verbindet
- Einstellungen: Zurück-Pfeil auf der Seite „Tastenkürzel“ reagiert jetzt überall (vorher nur der Text);
  lange Namen auf der Seite „Tastenkürzel“ werden nicht mehr abgeschnitten
- README mit Bildern der App (ohne verbundenes Handy)

## 1.3.0 (09.12.2026)
- **Neues Aussehen im Apple-Stil:** Einstellungen wie bei iOS (Abschnitte, Karten, Segment-Auswahl, Schalter),
  Seitenleiste als Glas-Kapsel mit Ampel-Knöpfen (Schließen, Minimieren, Vollbild), runde Symbole.
  Schrift: SF Pro, falls auf dem PC installiert, sonst Segoe UI Variable
- **Animationen wie bei Apple (Federn):** Seitenleiste mit weichem Hover, Knöpfe federn beim Drücken,
  Pause ⇄ Play überblendet, Ein-/Ausklappen als fließende Kapsel, Hinweise gleiten herein. Einstellungen
  öffnen und schließen wie ein iOS-Blatt, Schalter und Segment-Auswahl gleiten. Das Handy erscheint beim
  Start mit leichtem Aufzoomen, das erste Bild blendet weich ein
- **Fenstergröße zurücksetzen** in den Einstellungen und per Strg + 0; neue Seite „Tastenkürzel“ in den
  Einstellungen; Strg + , öffnet die Einstellungen, M schaltet den Ton an/aus
- **Android:** Bildgröße wie beim iPhone (max. 2160, passt zum Windows-Decoder auch bei sehr hochauflösenden
  Handys), Verkaufsname des Handys statt Modellnummer, zuverlässigeres Finden im WLAN
- **Englisch:** App und Setup gibt es jetzt auf Deutsch und Englisch. Die Sprache wird automatisch aus
  dem Setup bzw. der Windows-Sprache übernommen und lässt sich in den Einstellungen ändern
- **Setup viel kleiner:** FFmpeg wird nur noch mit den Ton-Decodern (AAC/ALAC) fest eingebaut statt mit
  rund 70 DLLs aus MSYS2
- Videos/Fotos (z. B. Instagram-Storys) ragen nicht mehr mit eckigen Ecken über den Handy-Rahmen
- Auflösung „Maximal“ wieder entfernt: iOS schickt trotzdem höchstens 2160 Zeilen (getestet mit iPhone 16 Pro Max),
  sie war also gleich „Auto“

## 1.2.0 (09.12.2026)
- **iPhone per USB-Kabel (Test):** Persönlicher Hotspot an, Kabel dran – die App meldet sich jetzt auf
  allen Netzwerkkarten an und bevorzugt die USB-Verbindung (weniger Ruckeln als WLAN)
- **Android per USB (Test):** Android-Handy mit eingeschaltetem USB-Debugging anstecken, es wird
  automatisch gespiegelt (Bild, ab Android 11 auch Ton). Nutzt den scrcpy-Server, ohne Steuerung
- **Android kabellos (Test):** Einmal per QR-Code aus dem Menü koppeln (Kabelloses Debugging,
  ab Android 11), danach verbindet sich das Handy im WLAN von selbst
- PC geht beim Spiegeln nicht mehr in den Standby, Bildschirmschoner bleibt aus
- Hinweis im Warte-Bildschirm, wenn das Netzwerk in Windows auf „Öffentlich“ steht
  (dann findet das iPhone den PC meist nicht)
- **Pause repariert:** Das Bild bleibt jetzt wirklich stehen (vorher lief es weiter)
- Glättung „Auto“ (statt „Leicht“): Der Puffer passt sich den WLAN-Schwankungen an, weniger Ruckeln
- Setup entfernt alte Firewall-Regeln der App (auch Blockier-Regeln einer weggeklickten Windows-Nachfrage)
- **Notch in echter Größe je Modell:** iPhone 13/14/16e haben jetzt die schmalere Notch (vorher sah sie aus wie beim
  iPhone 11), XR/11 die etwas größere, mit runden Übergängen wie am echten Gerät
- **Auflösung „Maximal“:** das iPhone kann in voller Bildschirmauflösung senden (z. B. 1206×2622 statt 994×2160)
- H.265: Bildgröße wird dem Decoder mitgegeben (Microsofts H.265-Decoder verlangt sie); geht H.265 trotzdem nicht,
  wechselt die App automatisch auf H.264
- H.265 als Videoformat wählbar (Menü → Videoformat), schärferes Bild bei gleicher Datenmenge.
  Braucht die HEVC-Videoerweiterung von Microsoft; ohne sie bleibt die App automatisch bei H.264

## 1.1.0 (09.12.2026)
- **Update-Funktion:** Die App sucht beim Start nach einer neuen Version und installiert sie per Klick
  (lädt das Setup, ersetzt die alte Version, startet neu). Abschaltbar im Menü
- Neues Setup ersetzt die alte Version sauber im selben Ordner, Einstellungen bleiben erhalten
- Exakter Rahmen für jedes iPhone ab iPhone 8 bis iPhone 18 Pro Max, inklusive iPhone Duo (faltbar, zu-/aufgeklappt)
- Gehäusefarbe im Einstellungsmenü wählbar, je Modell gemerkt; letztes iPhone wird schon beim Start gezeichnet
- Größe an allen Kanten und Ecken ziehbar, dazu Strg + Mausrad
- Vollbild verlassen nach dem Drehen stellt die richtige Größe wieder her
- Schnelleres Verbinden (Decoder wird nur einmal angelegt)
- Fotos/Videos: Rand-Erkennen ohne Ruckeln
- Fensterposition wird sofort gespeichert, Tray-Symbol übersteht Explorer-Neustarts
- Umlaute im AirPlay-Namen werden richtig angezeigt

## 1.0.0 (09.12.2026)
- Erste Version: Spiegeln per AirPlay mit Ton, Hardware-Dekodierung, automatisches Drehen,
  Foto-/Video-Modus, Einstellungsmenü, Glättung, PIN-Kopplung, Tray, Installer
