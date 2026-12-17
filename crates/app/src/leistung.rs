//! Leistungsanzeige: kleine Statistik oben links im Handybild, um die Flüssigkeit zu prüfen
//! (Bildrate, größte Lücke zwischen zwei Bildern, Puffer, Videoformat, Decoder, Bildgröße).
//!
//! Gemeinsam für Windows (crates/app) und Linux (crates/desktop). Gezählt wird bei jedem dekodierten
//! Bild (billig: nur Zähler), ausgewertet etwa zweimal pro Sekunde. Der Text wird nur dann neu
//! erzeugt, wenn sich die angezeigten Werte ändern – die Bildrate bleibt davon unberührt.

use std::time::{Duration, Instant};

/// So oft werden die Werte aufgefrischt
pub const INTERVAL: Duration = Duration::from_millis(500);

/// Zählt Bilder und Lücken. Angezeigt wird jeweils der Durchschnitt der letzten beiden
/// Halbsekunden-Fenster (gleitend, ~1 s), damit die Zahl nicht ständig springt.
#[derive(Debug, Default)]
pub struct Meter {
    /// Beginn des laufenden Fensters
    start: Option<Instant>,
    frames: u32,
    /// größte Lücke im laufenden Fenster (ms)
    gap: f32,
    last: Option<Instant>,
    /// voriges Fenster: (Bilder, Dauer in s, größte Lücke in ms)
    prev: Option<(u32, f32, f32)>,
}

impl Meter {
    /// Ein Bild wurde dekodiert
    pub fn frame(&mut self, now: Instant) {
        if let Some(prev) = self.last {
            self.gap = self.gap.max(now.saturating_duration_since(prev).as_secs_f32() * 1000.0);
        }
        self.last = Some(now);
        self.frames += 1;
        self.start.get_or_insert(now);
    }

    /// Alles vergessen (z. B. beim Einschalten der Anzeige oder nach dem Trennen)
    pub fn reset(&mut self) {
        *self = Meter::default();
    }

    /// Fenster abschließen, sobald `INTERVAL` vorbei ist. Gibt dann (Bilder/s, größte Lücke in ms) zurück;
    /// die Lücke ist `None`, solange noch keine zwei Bilder kamen.
    pub fn tick(&mut self, now: Instant) -> Option<(f32, Option<f32>)> {
        let start = *self.start.get_or_insert(now);
        let el = now.saturating_duration_since(start);
        if el < INTERVAL {
            return None;
        }
        let el = el.as_secs_f32();
        let (pf, ps, pg) = self.prev.unwrap_or((0, 0.0, 0.0));
        let fps = (self.frames + pf) as f32 / (el + ps);
        let gap = self.gap.max(pg);
        let gap = (gap > 0.0).then_some(gap);
        self.prev = Some((self.frames, el, self.gap));
        self.start = Some(now);
        self.frames = 0;
        self.gap = 0.0;
        Some((fps, gap))
    }
}

/// Was angezeigt wird
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Werte {
    /// Bilder pro Sekunde (None = noch nicht gemessen)
    pub fps: Option<f32>,
    /// größte Lücke zwischen zwei Bildern (ms)
    pub gap_ms: Option<f32>,
    /// Puffer gegen WLAN-Schwankungen (ms, 0 = aus)
    pub buffer_ms: f32,
    /// H.265 (true) oder H.264 (false), None = Decoder noch nicht bereit
    pub hevc: Option<bool>,
    /// Decoder auf der Grafikkarte
    pub hardware: Option<bool>,
    /// Bildgröße des Videos
    pub size: (u32, u32),
    /// Text auf Englisch
    pub en: bool,
    /// Text auf Koreanisch
    pub ko: bool,
}

/// Text der Anzeige (zwei Zeilen), z. B. „120 fps · Lücke 12 ms · Puffer 40 ms“ und „H.265 · GPU · 1170×2532“
pub fn text(w: &Werte) -> String {
    let en = w.en;
    let ko = w.ko;
    let fps = match w.fps {
        Some(f) => format!("{:.0} fps", f.max(0.0)),
        None => "– fps".to_string(),
    };
    let gap = match w.gap_ms {
        Some(g) => format!("{:.0} ms", g.max(0.0)),
        None => "–".to_string(),
    };
    let buffer = if w.buffer_ms < 0.5 {
        (if ko { "끔" } else if en { "off" } else { "aus" }).to_string()
    } else {
        format!("{:.0} ms", w.buffer_ms)
    };
    let (gap_l, buf_l) = if ko {
        ("간격", "버퍼")
    } else if en {
        ("gap", "buffer")
    } else {
        ("Lücke", "Puffer")
    };
    let mut second: Vec<String> = vec![];
    if let Some(h) = w.hevc {
        second.push(if h { "H.265" } else { "H.264" }.into());
    }
    if let Some(hw) = w.hardware {
        second.push(if hw { "GPU" } else { "CPU" }.into());
    }
    if w.size.0 > 0 && w.size.1 > 0 {
        second.push(format!("{}×{}", w.size.0, w.size.1));
    }
    let first = format!("{fps} · {gap_l} {gap} · {buf_l} {buffer}");
    if second.is_empty() {
        first
    } else {
        format!("{first}\n{}", second.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_deutsch_und_englisch() {
        let w = Werte { fps: Some(119.6), gap_ms: Some(12.4), buffer_ms: 40.0, hevc: Some(true), hardware: Some(true), size: (1170, 2532), en: false, ko: false };
        assert_eq!(text(&w), "120 fps · Lücke 12 ms · Puffer 40 ms\nH.265 · GPU · 1170×2532");
        assert_eq!(text(&Werte { en: true, ..w }), "120 fps · gap 12 ms · buffer 40 ms\nH.265 · GPU · 1170×2532");
        assert_eq!(text(&Werte { ko: true, ..w }), "120 fps · 간격 12 ms · 버퍼 40 ms\nH.265 · GPU · 1170×2532");
        let w = Werte { fps: Some(60.0), gap_ms: None, buffer_ms: 0.0, hevc: Some(false), hardware: Some(false), size: (1080, 2400), en: false, ko: false };
        assert_eq!(text(&w), "60 fps · Lücke – · Puffer aus\nH.264 · CPU · 1080×2400");
        assert_eq!(text(&Werte { en: true, ..w }), "60 fps · gap – · buffer off\nH.264 · CPU · 1080×2400");
        assert_eq!(text(&Werte { ko: true, ..w }), "60 fps · 간격 – · 버퍼 끔\nH.264 · CPU · 1080×2400");
        // noch nichts gemessen, Decoder unbekannt: nur die erste Zeile
        assert_eq!(text(&Werte::default()), "– fps · Lücke – · Puffer aus");
    }

    #[test]
    fn messung_gleitend() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut m = Meter::default();
        // vor Ablauf des Fensters kein Ergebnis
        assert_eq!(m.tick(t0), None);
        // 100 Bilder/s für 0,5 s, eine Lücke von 30 ms
        let mut t = 0;
        for i in 0..50 {
            t += if i == 20 { 30 } else { 10 };
            m.frame(ms(t));
        }
        assert_eq!(m.tick(ms(400)), None);
        let (fps, gap) = m.tick(ms(500)).unwrap();
        assert!((fps - 100.0).abs() < 0.01, "{fps}");
        assert!((gap.unwrap() - 30.0).abs() < 0.5);
        // nächstes Fenster ohne Bilder: Mittel über beide Fenster, Lücke bleibt noch stehen
        let (fps, gap) = m.tick(ms(1000)).unwrap();
        assert!((fps - 50.0).abs() < 0.01, "{fps}");
        assert!((gap.unwrap() - 30.0).abs() < 0.5);
        // danach ist das alte Fenster vergessen
        let (fps, gap) = m.tick(ms(1500)).unwrap();
        assert_eq!(fps, 0.0);
        assert_eq!(gap, None);
        m.reset();
        assert_eq!(m.tick(ms(1600)), None);
    }
}
