//! Einstellungen und Datenordner (%APPDATA%\SynqX, früher %APPDATA%\iPhoneSpiegel).
//!
//! `einstellungen.txt` (wird beim ersten Start angelegt):
//!   name=SynqX                Name, der am iPhone in der Liste erscheint
//!   aufloesung=auto           gemeldete Bildschirmgröße (auto = 2160x2160, max = 2880x2880, damit das iPhone
//!                             hochkant und quer in hoher Auflösung sendet)
//!   fps=120                   maximale Bildrate (das iPhone schickt so viel, wie es kann)
//!   pin=an                    beim ersten Verbinden PIN abfragen (an/aus)
//!   drehrichtung=rechts       Richtung, in die sich der Rahmen bei Querformat dreht (links/rechts)
//!   glaettung=auto            Puffer gegen WLAN-Schwankungen (aus/auto/stark), auto passt sich an
//!   fotos_drehen=an           Fotos/Videos im Querformat quer anzeigen (an/aus)
//!   protokoll=normal          „ausführlich“ schreibt alles vom AirPlay-Dienst mit (Fehlersuche)
//!   fenster=x,y,breite        zuletzt benutzte Fensterposition (wird automatisch gespeichert)
//!   videoformat=h264          h265 = schärferes Bild (braucht die HEVC-Videoerweiterung von Microsoft)
//!   sprache=auto             auto (Windows-Sprache bzw. Sprache aus dem Setup), de, en oder ko
//!   updates=an               beim Start nach neuen Versionen suchen (GitHub), an/aus
//!   modell=iPhone18,1         zuletzt verbundenes iPhone (Rahmen passt schon beim Start)
//!   farbe_iphone18,1=Silber   gewählte Gehäusefarbe je Modell (im Menü wählbar)
//!   mini_taste=1,77           Tastenkürzel für den Mini-Modus: Umschalttasten (1 Strg, 2 Umschalt, 4 Alt), Tastencode
//!   mini_fenster=x,y,breite   zuletzt benutzte Position/Größe des Mini-Fensters (automatisch)
//!   praesentation_taste=1,80  Tastenkürzel für den Präsentationsmodus (wie mini_taste, Standard Strg + P)
//!   praesentation_hintergrund=dunkel   Hintergrund im Präsentationsmodus: dunkel, synqx oder schwarz
//!   leistungsanzeige=aus      kleine Statistik oben links im Bild (Bildrate, Lücken, Puffer …), an/aus (Strg + I)
//!   vordergrund=aus           Fenster immer im Vordergrund, an/aus (Strg + T)
//!   einrichtung=fertig        Einrichtungshilfe wurde schon gezeigt

use std::fs;
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Settings {
    pub dir: PathBuf,
    pub name: String,
    pub size: (u32, u32),
    pub fps: u32,
    pub pin: bool,
    /// Querlage: -90 (links herum) oder 90 (rechts herum)
    pub turn: f32,
    /// Glättung: 0 = aus, 1 = auto (passt sich an), 2 = stark
    pub smooth: u8,
    /// Fotos/Videos im Querformat auch quer anzeigen
    pub media_rotate: bool,
    /// Fensterposition und Handybreite (x, y, Breite in Pixeln)
    pub window: Option<(i32, i32, f32)>,
    /// ausführliches Protokoll des AirPlay-Dienstes (zur Fehlersuche)
    pub debug_log: bool,
    /// Lautstärke der App (0..1), wird beim Beenden gespeichert
    pub volume: f32,
    /// zuletzt verbundenes iPhone (Modellkennung, z. B. "iPhone18,1")
    pub last_model: Option<String>,
    /// Gehäusefarbe je Modellkennung (Kennung klein geschrieben, Farbname)
    pub colors: Vec<(String, String)>,
    /// beim Start auf GitHub nach einer neuen Version suchen
    pub updates: bool,
    /// dem iPhone H.265 anbieten
    pub h265: bool,
    /// Sprache: 0 = automatisch, 1 = Deutsch, 2 = Englisch, 3 = Koreanisch
    pub lang: u8,
    /// Tastenkürzel Mini-Modus: (Umschalttasten-Bits, virtueller Tastencode)
    pub mini_key: (u8, u16),
    /// Mini-Fenster: (x, y, kurze Seite in Pixeln)
    pub mini: Option<(i32, i32, f32)>,
    /// Tastenkürzel Präsentationsmodus: (Umschalttasten-Bits, virtueller Tastencode)
    pub present_key: (u8, u16),
    /// Hintergrund im Präsentationsmodus: 0 = dunkel, 1 = SynqX (lila), 2 = schwarz
    pub present_bg: u8,
    /// Leistungsanzeige oben links im Bild (Strg + I)
    pub perf_overlay: bool,
    /// Fenster immer im Vordergrund (Strg + T)
    pub topmost: bool,
    /// Einrichtungshilfe schon gezeigt (bzw. bestehende Installation)
    pub setup_done: bool,
}

/// Umschalttasten für Tastenkürzel
pub const MOD_CTRL: u8 = 1;
pub const MOD_SHIFT: u8 = 2;
pub const MOD_ALT: u8 = 4;
/// Standard für den Mini-Modus: Strg + M
pub const MINI_KEY_DEFAULT: (u8, u16) = (MOD_CTRL, 0x4D);
/// Standard für den Präsentationsmodus: Strg + P
pub const PRESENT_KEY_DEFAULT: (u8, u16) = (MOD_CTRL, 0x50);
/// Ersatz, falls Strg + P schon für den Mini-Modus vergeben ist: Strg + Umschalt + P
pub const PRESENT_KEY_ALT: (u8, u16) = (MOD_CTRL | MOD_SHIFT, 0x50);
/// Feste Kürzel: Leistungsanzeige (Strg + I) und Immer im Vordergrund (Strg + T)
pub const PERF_KEY: (u8, u16) = (MOD_CTRL, 0x49);
pub const TOPMOST_KEY: (u8, u16) = (MOD_CTRL, 0x54);
/// Namen der Hintergründe im Präsentationsmodus (Index = `Settings::present_bg`)
pub const PRESENT_BG_NAMES: [&str; 3] = ["dunkel", "synqx", "schwarz"];

/// Schalter „an“ (an/ein/ja/1/on/true), alles andere ist aus
fn is_on(v: &str) -> bool {
    matches!(v.to_lowercase().as_str(), "an" | "ein" | "ja" | "1" | "on" | "true" | "yes")
}

/// Tastenkürzel aus „Umschalttasten,Tastencode“ lesen (z. B. „1,77“ = Strg + M)
fn parse_key(v: &str) -> Option<(u8, u16)> {
    let (m, k) = v.split_once(',')?;
    let (m, k) = (m.trim().parse::<u8>().ok()?, k.trim().parse::<u16>().ok()?);
    (k > 0 && k < 256).then_some((m & (MOD_CTRL | MOD_SHIFT | MOD_ALT), k))
}

/// Quadratisch: Das iPhone passt sein Bild in diese Fläche ein, hochkant wie quer.
pub const AUTO_SIZE: (u32, u32) = (2160, 2160);

const DEFAULT: &str = "# Einstellungen für SynqX (nach Änderung App neu starten)\n\
name=SynqX\n\
aufloesung=auto\n\
fps=120\n\
pin=an\n\
drehrichtung=rechts\n\
glaettung=auto\n\
fotos_drehen=an\n";

/// Ordner für Einstellungen und Protokolle (darin der Unterordner „SynqX“):
/// Windows %APPDATA%, Linux $XDG_CONFIG_HOME bzw. ~/.config
pub fn config_base() -> PathBuf {
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"))
}

impl Settings {
    /// Alten Datenordner übernehmen (umbenennen; klappt das nicht, z. B. weil eine Datei offen ist,
    /// werden die Dateien kopiert). Wichtig sind einstellungen.txt, gekoppelte_iphones.txt und
    /// server.pem (Schlüssel, mit dem das iPhone den PC wiedererkennt).
    fn take_over(old: &std::path::Path, new: &std::path::Path) -> bool {
        if fs::rename(old, new).is_ok() {
            return true;
        }
        if fs::create_dir_all(new).is_err() {
            return false;
        }
        if let Ok(rd) = fs::read_dir(old) {
            for e in rd.flatten() {
                if e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    let _ = fs::copy(e.path(), new.join(e.file_name()));
                }
            }
        }
        true
    }

    pub fn load() -> Self {
        let base = config_base();
        let dir = base.join("SynqX");
        // Umbenennung iPhoneSpiegel → SynqX: Einstellungen, gekoppelte iPhones und Farben mitnehmen
        let old = base.join("iPhoneSpiegel");
        if !dir.exists() && old.is_dir() && Self::take_over(&old, &dir) {
            let f = dir.join("einstellungen.txt");
            if let Ok(t) = fs::read_to_string(&f) {
                let t = t.replace("Einstellungen für iPhoneSpiegel", "Einstellungen für SynqX");
                // nur den alten Standardnamen ersetzen, einen selbst gewählten Namen behalten
                let t = t.lines().map(|l| if l.trim() == "name=iPhoneSpiegel" { "name=SynqX" } else { l }).collect::<Vec<_>>().join("\n") + "\n";
                let _ = fs::write(&f, t);
            }
        }
        let _ = fs::create_dir_all(&dir);
        // Protokolle klein halten: über 5 MB → in .alt.log verschieben
        for name in ["airplay.log", "app.log"] {
            let f = dir.join(name);
            if fs::metadata(&f).map(|m| m.len() > 5 << 20).unwrap_or(false) {
                let _ = fs::rename(&f, dir.join(name.replace(".log", ".alt.log")));
            }
        }
        let file = dir.join("einstellungen.txt");
        let fresh = !file.exists();
        if fresh {
            let _ = fs::write(&file, DEFAULT);
        }
        let mut text = fs::read_to_string(&file).unwrap_or_else(|_| DEFAULT.to_string());
        // Alte Standardwerte (vor 09.12.2026) auf die neuen umstellen
        if text.contains("aufloesung=1920x1080") && text.contains("fps=60") && !text.contains("drehrichtung") {
            text = text
                .replace("aufloesung=1920x1080", "aufloesung=auto")
                .replace("fps=60", "fps=120");
            text.push_str("drehrichtung=rechts\n");
            let _ = fs::write(&file, &text);
        }
        Self::parse(dir, &text, fresh)
    }

    /// Inhalt von `einstellungen.txt` auswerten (fehlende oder unbekannte Schlüssel = Standardwerte)
    fn parse(dir: PathBuf, text: &str, fresh: bool) -> Self {
        let mut s = Settings { dir, name: "SynqX".into(), size: AUTO_SIZE, fps: 120, pin: true, turn: 90.0, smooth: 1, media_rotate: true, window: None, debug_log: false, volume: 0.8, last_model: None, colors: Vec::new(), updates: true, h265: false, lang: 0, mini_key: MINI_KEY_DEFAULT, mini: None, present_key: PRESENT_KEY_DEFAULT, present_bg: 0, perf_overlay: false, topmost: false, setup_done: false };
        // Bestehende Installation (Datei schon von einer älteren Version gespeichert, die „einrichtung“ noch
        // nicht kannte): keine Einrichtungshilfe mehr. Neue Versionen schreiben immer einrichtung=fertig/offen.
        let mut setup_seen = !fresh && text.contains("lautstaerke=");
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim().to_lowercase().as_str() {
                "name" if !v.is_empty() => s.name = v.chars().take(40).collect(),
                "aufloesung" if v.eq_ignore_ascii_case("auto") => s.size = AUTO_SIZE,
                "aufloesung" if v.eq_ignore_ascii_case("max") || v.eq_ignore_ascii_case("maximal") => s.size = AUTO_SIZE, // „Maximal“ gab es kurz in 1.2.0, iOS sendet trotzdem höchstens 2160 Zeilen
                "aufloesung" => {
                    if let Some((w, h)) = v.split_once(['x', 'X']) {
                        if let (Ok(w), Ok(h)) = (w.trim().parse(), h.trim().parse()) {
                            s.size = (w, h);
                        }
                    }
                }
                "fps" => s.fps = v.parse().unwrap_or(60).clamp(15, 120),
                "pin" => s.pin = !matches!(v.to_lowercase().as_str(), "aus" | "off" | "nein" | "0"),
                "drehrichtung" => {
                    s.turn = if matches!(v.to_lowercase().as_str(), "links" | "left") { -90.0 } else { 90.0 }
                }
                "glaettung" => {
                    s.smooth = match v.to_lowercase().as_str() {
                        "aus" | "0" => 0,
                        "stark" | "2" => 2,
                        _ => 1,
                    }
                }
                "lautstaerke" => s.volume = v.parse::<f32>().map(|x| x / 100.0).unwrap_or(0.8).clamp(0.0, 1.0),
                "protokoll" => s.debug_log = v.to_lowercase().starts_with("ausf"),
                "videoformat" => s.h265 = v.to_lowercase().replace('.', "").contains("265") || v.eq_ignore_ascii_case("hevc"),
                "sprache" | "language" => {
                    s.lang = match v.to_lowercase().as_str() {
                        "de" | "deutsch" | "german" => 1,
                        "en" | "englisch" | "english" => 2,
                        "ko" | "koreanisch" | "korean" | "한국어" | "ko-kr" => 3,
                        _ => 0,
                    }
                }
                "updates" => s.updates = !matches!(v.to_lowercase().as_str(), "aus" | "nein" | "0"),
                "modell" if v.starts_with("iPhone") => s.last_model = Some(v.to_string()),
                k if k.starts_with("farbe_") && !v.is_empty() => s.colors.push((k["farbe_".len()..].to_string(), v.to_string())),
                "fotos_drehen" => s.media_rotate = !matches!(v.to_lowercase().as_str(), "aus" | "nein" | "0"),
                "einrichtung" => setup_seen = v.eq_ignore_ascii_case("fertig"),
                "mini_taste" => {
                    if let Some(k) = parse_key(v) {
                        s.mini_key = k;
                    }
                }
                "praesentation_taste" => {
                    if let Some(k) = parse_key(v) {
                        s.present_key = k;
                    }
                }
                "praesentation_hintergrund" => {
                    if let Some(i) = PRESENT_BG_NAMES.iter().position(|n| n.eq_ignore_ascii_case(v)) {
                        s.present_bg = i as u8;
                    }
                }
                "leistungsanzeige" => s.perf_overlay = is_on(v),
                "vordergrund" => s.topmost = is_on(v),
                "mini_fenster" => {
                    let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if p.len() == 3 && p[2] > 40.0 {
                        s.mini = Some((p[0] as i32, p[1] as i32, p[2]));
                    }
                }
                "fenster" => {
                    let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if p.len() == 3 && p[2] > 50.0 {
                        s.window = Some((p[0] as i32, p[1] as i32, p[2]));
                    }
                }
                _ => {}
            }
        }
        s.setup_done = setup_seen;
        // änderbare Kürzel dürfen die festen Kürzel (Strg + I, Strg + T) nicht verdecken
        if [PERF_KEY, TOPMOST_KEY].contains(&s.mini_key) {
            s.mini_key = MINI_KEY_DEFAULT;
        }
        if [PERF_KEY, TOPMOST_KEY].contains(&s.present_key) {
            s.present_key = PRESENT_KEY_DEFAULT;
        }
        // beide Kürzel gleich (z. B. Mini-Modus auf Strg + P gelegt): Präsentationsmodus weicht aus
        if s.present_key == s.mini_key {
            s.present_key = if s.mini_key == PRESENT_KEY_DEFAULT { PRESENT_KEY_ALT } else { PRESENT_KEY_DEFAULT };
        }
        s
    }

    /// Alle Werte in `einstellungen.txt` schreiben (vom Einstellungsmenü aus)
    pub fn save(&self) {
        let _ = fs::write(self.dir.join("einstellungen.txt"), self.to_text());
    }

    /// Inhalt für `einstellungen.txt`
    fn to_text(&self) -> String {
        let size = match self.size {
            AUTO_SIZE => "auto".to_string(),
            (w, h) => format!("{w}x{h}"),
        };
        let text = format!(
            "# Einstellungen für SynqX (werden auch im Menü in der App geändert)\n\
             name={}\naufloesung={}\nfps={}\npin={}\ndrehrichtung={}\nglaettung={}\nfotos_drehen={}\nlautstaerke={}\n{}",
            self.name,
            size,
            self.fps,
            if self.pin { "an" } else { "aus" },
            if self.turn < 0.0 { "links" } else { "rechts" },
            ["aus", "auto", "stark"][self.smooth.min(2) as usize],
            if self.media_rotate { "an" } else { "aus" },
            (self.volume * 100.0).round() as i32,
            self.window.map(|(x, y, w)| format!("fenster={x},{y},{w:.0}\n")).unwrap_or_default()
        );
        let mut text = if self.debug_log { text + "protokoll=ausführlich\n" } else { text };
        if !self.updates {
            text += "updates=aus\n";
        }
        if self.h265 {
            text += "videoformat=h265\n";
        }
        text += match self.lang {
            1 => "sprache=de\n",
            2 => "sprache=en\n",
            3 => "sprache=ko\n",
            _ => "sprache=auto\n",
        };
        if let Some(m) = &self.last_model {
            text += &format!("modell={m}\n");
        }
        if self.mini_key != MINI_KEY_DEFAULT {
            text += &format!("mini_taste={},{}\n", self.mini_key.0, self.mini_key.1);
        }
        if let Some((x, y, w)) = self.mini {
            text += &format!("mini_fenster={x},{y},{w:.0}\n");
        }
        if self.present_key != PRESENT_KEY_DEFAULT {
            text += &format!("praesentation_taste={},{}\n", self.present_key.0, self.present_key.1);
        }
        text += &format!("praesentation_hintergrund={}\n", PRESENT_BG_NAMES[self.present_bg.min(2) as usize]);
        text += if self.perf_overlay { "leistungsanzeige=an\n" } else { "leistungsanzeige=aus\n" };
        text += if self.topmost { "vordergrund=an\n" } else { "vordergrund=aus\n" };
        text += if self.setup_done { "einrichtung=fertig\n" } else { "einrichtung=offen\n" };
        for (id, name) in &self.colors {
            text += &format!("farbe_{id}={name}\n");
        }
        text
    }

    /// Ausgewählte Optionen für das Menü (Reihenfolge wie `ui::MENU_ROWS`)
    pub fn menu_choices(&self) -> [u8; 9] {
        let res = match self.size {
            AUTO_SIZE => 0,
            (1920, 1080) => 1,
            (2560, 1440) => 2,
            _ => 255,
        };
        let fps = if self.fps >= 120 { 1 } else if self.fps == 60 { 0 } else { 255 };
        [
            res,
            fps,
            self.smooth.min(2),
            if self.turn < 0.0 { 0 } else { 1 },
            self.media_rotate as u8,
            if self.pin { 0 } else { 1 },
            if self.updates { 0 } else { 1 },
            self.h265 as u8,
            self.lang.min(3),
        ]
    }

    /// gespeicherte Gehäusefarbe für ein Modell
    pub fn color_for(&self, id: &str) -> Option<&str> {
        let id = id.to_lowercase();
        self.colors.iter().find(|(k, _)| *k == id).map(|(_, v)| v.as_str())
    }

    pub fn set_color(&mut self, id: &str, name: &str) {
        let id = id.to_lowercase();
        self.colors.retain(|(k, _)| *k != id);
        self.colors.push((id, name.to_string()));
    }

    pub fn log(&self, msg: &str) {
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(self.dir.join("app.log")) {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(f, "[{t}] {msg}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Settings {
        Settings::parse(PathBuf::from("."), text, false)
    }

    #[test]
    fn praesentation_standardwerte() {
        // ältere Datei ohne die neuen Schlüssel: Standardwerte
        let s = parse(DEFAULT);
        assert_eq!(s.present_key, PRESENT_KEY_DEFAULT);
        assert_eq!(s.present_bg, 0);
        assert_eq!(s.mini_key, MINI_KEY_DEFAULT);
    }

    #[test]
    fn praesentation_lesen_und_schreiben() {
        let mut s = parse(DEFAULT);
        s.present_key = (MOD_ALT | MOD_SHIFT, 0x70);
        s.present_bg = 1;
        s.mini_key = (MOD_CTRL, 0x4B);
        let t = s.to_text();
        assert!(t.contains("praesentation_taste=6,112\n"));
        assert!(t.contains("praesentation_hintergrund=synqx\n"));
        let r = parse(&t);
        assert_eq!(r.present_key, (MOD_ALT | MOD_SHIFT, 0x70));
        assert_eq!(r.present_bg, 1);
        assert_eq!(r.mini_key, (MOD_CTRL, 0x4B));
        // Standard-Kürzel wird nicht geschrieben, der Hintergrund immer
        s.present_key = PRESENT_KEY_DEFAULT;
        s.present_bg = 2;
        let t = s.to_text();
        assert!(!t.contains("praesentation_taste"));
        assert_eq!(parse(&t).present_bg, 2);
        assert_eq!(parse(&t).present_key, PRESENT_KEY_DEFAULT);
    }

    #[test]
    fn praesentation_ungueltige_werte() {
        let s = parse("praesentation_taste=1,0\npraesentation_hintergrund=bunt\n");
        assert_eq!(s.present_key, PRESENT_KEY_DEFAULT);
        assert_eq!(s.present_bg, 0);
        let s = parse("praesentation_taste=x\npraesentation_hintergrund=SynqX\n");
        assert_eq!(s.present_key, PRESENT_KEY_DEFAULT);
        assert_eq!(s.present_bg, 1);
        // unbekannte Umschalt-Bits werden ausgefiltert
        assert_eq!(parse("praesentation_taste=255,80\n").present_key, (MOD_CTRL | MOD_SHIFT | MOD_ALT, 0x50));
    }

    #[test]
    fn leistungsanzeige_und_vordergrund() {
        // ältere Datei ohne die Schlüssel: beides aus
        let s = parse(DEFAULT);
        assert!(!s.perf_overlay);
        assert!(!s.topmost);
        // lesen und schreiben
        let mut s = parse("leistungsanzeige=an\nvordergrund=AN\n");
        assert!(s.perf_overlay);
        assert!(s.topmost);
        let t = s.to_text();
        assert!(t.contains("leistungsanzeige=an\n") && t.contains("vordergrund=an\n"));
        let r = parse(&t);
        assert!(r.perf_overlay && r.topmost);
        s.perf_overlay = false;
        s.topmost = false;
        let t = s.to_text();
        assert!(t.contains("leistungsanzeige=aus\n") && t.contains("vordergrund=aus\n"));
        let r = parse(&t);
        assert!(!r.perf_overlay && !r.topmost);
        // unbekannte Werte = aus
        let s = parse("leistungsanzeige=vielleicht\nvordergrund=\n");
        assert!(!s.perf_overlay && !s.topmost);
    }

    #[test]
    fn feste_kuerzel_nicht_ueberdeckt() {
        // Mini-/Präsentations-Kürzel von Hand auf Strg + I bzw. Strg + T gelegt: zurück auf den Standard
        let s = parse("mini_taste=1,73\npraesentation_taste=1,84\n");
        assert_eq!(s.mini_key, MINI_KEY_DEFAULT);
        assert_eq!(s.present_key, PRESENT_KEY_DEFAULT);
        let s = parse("mini_taste=1,84\npraesentation_taste=1,73\n");
        assert_eq!(s.mini_key, MINI_KEY_DEFAULT);
        assert_eq!(s.present_key, PRESENT_KEY_DEFAULT);
        // mit Umschalt bleiben sie erlaubt
        let s = parse("mini_taste=3,73\n");
        assert_eq!(s.mini_key, (MOD_CTRL | MOD_SHIFT, 0x49));
        // Standard-Kürzel weichen den festen nicht aus
        for k in [MINI_KEY_DEFAULT, PRESENT_KEY_DEFAULT, PRESENT_KEY_ALT] {
            assert!(![PERF_KEY, TOPMOST_KEY].contains(&k));
        }
    }

    #[test]
    fn praesentation_kuerzel_kollidiert_nicht_mit_mini() {
        // Mini-Modus wurde früher auf Strg + P gelegt: Präsentation weicht auf Strg + Umschalt + P aus
        let s = parse("mini_taste=1,80\n");
        assert_eq!(s.mini_key, PRESENT_KEY_DEFAULT);
        assert_eq!(s.present_key, PRESENT_KEY_ALT);
        // beide gleich gesetzt (Datei von Hand geändert): Präsentation zurück auf den Standard
        let s = parse("mini_taste=3,80\npraesentation_taste=3,80\n");
        assert_eq!(s.present_key, PRESENT_KEY_DEFAULT);
        assert_ne!(s.present_key, s.mini_key);
    }

    #[test]
    fn sprache_koreanisch() {
        // 3 = 한국어; schreiben und wieder lesen
        let mut s = parse(DEFAULT);
        assert_eq!(s.lang, 0);
        s.lang = 3;
        let t = s.to_text();
        assert!(t.contains("sprache=ko\n"));
        assert_eq!(parse(&t).lang, 3);
        assert_eq!(s.menu_choices()[8], 3);
        // „ko“, „ko-kr“ und „한국어“ werden angenommen, Unbekanntes = automatisch
        assert_eq!(parse("sprache=ko-kr\n").lang, 3);
        assert_eq!(parse("sprache=한국어\n").lang, 3);
        assert_eq!(parse("sprache=english\n").lang, 2);
        assert_eq!(parse("sprache=was\n").lang, 0);
    }
}
