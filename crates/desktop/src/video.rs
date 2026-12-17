//! Dekodieren in einem eigenen Thread (Linux).
//!
//! Die Oberfläche schickt fällige Videopakete der Reihe nach hierher; der Thread dekodiert sie
//! mit FFmpeg, wandelt nach RGBA und legt immer nur das neueste Bild ab.
//! So bremst das Dekodieren nie das Zeichnen, und bei Rucklern stauen sich keine alten Bilder.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::{Color32, ColorImage};

pub enum Cmd {
    /// neuen Decoder anlegen (H.265 oder H.264); der alte wird verworfen
    Open { hevc: bool, epoch: u32 },
    /// Decoder schließen (Verbindung getrennt / zurückgesetzt)
    Close { epoch: u32 },
    Packet(Vec<u8>),
}

pub struct Frame {
    pub epoch: u32,
    pub width: u32,
    pub height: u32,
    pub image: ColorImage,
    /// Bereich ohne schwarze Ränder [x, y, Breite, Höhe] (für den Foto-Modus), höchstens alle 100 ms neu
    pub crop: Option<[f32; 4]>,
}

pub enum Note {
    Ready { epoch: u32, hevc: bool, hardware: bool },
    Failed { epoch: u32, hevc: bool, error: String },
    DecodeError(String),
}

#[derive(Default)]
pub struct Slot {
    pub frame: Option<Frame>,
    pub notes: Vec<Note>,
}

pub struct Worker {
    tx: Sender<Cmd>,
    pub slot: Arc<Mutex<Slot>>,
}

impl Worker {
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let slot: Arc<Mutex<Slot>> = Default::default();
        let s = slot.clone();
        let _ = std::thread::Builder::new().name("video".into()).spawn(move || run(rx, s, wake));
        Worker { tx, slot }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    /// neuestes Bild und Meldungen abholen
    pub fn take(&self) -> (Option<Frame>, Vec<Note>) {
        let mut s = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        (s.frame.take(), std::mem::take(&mut s.notes))
    }
}

fn run(rx: Receiver<Cmd>, slot: Arc<Mutex<Slot>>, wake: impl Fn()) {
    let mut dec: Option<decoder::Decoder> = None;
    let mut epoch = 0u32;
    let mut crop: Option<[f32; 4]> = None;
    let mut crop_at: Option<Instant> = None;
    let note = |n: Note| {
        slot.lock().unwrap_or_else(|e| e.into_inner()).notes.push(n);
        wake();
    };
    while let Ok(first) = rx.recv() {
        // alles nehmen, was schon wartet: bei einem Stau nur das letzte Bild umwandeln
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        let mut fresh = false;
        for cmd in batch {
            match cmd {
                Cmd::Open { hevc, epoch: e } => {
                    epoch = e;
                    dec = None;
                    fresh = false;
                    crop = None;
                    crop_at = None;
                    match decoder::Decoder::new(hevc) {
                        Ok(d) => {
                            note(Note::Ready { epoch, hevc: d.is_hevc(), hardware: d.hardware() });
                            dec = Some(d);
                        }
                        Err(error) => note(Note::Failed { epoch, hevc, error }),
                    }
                }
                Cmd::Close { epoch: e } => {
                    epoch = e;
                    dec = None;
                    fresh = false;
                    crop = None;
                }
                Cmd::Packet(data) => {
                    let Some(d) = dec.as_mut() else { continue };
                    match d.feed(&data) {
                        Ok(got) => fresh |= got,
                        Err(e) => note(Note::DecodeError(e)),
                    }
                }
            }
        }
        let Some(d) = dec.as_mut().filter(|_| fresh) else { continue };
        let scan = crop_at.is_none_or(|t| t.elapsed().as_millis() >= 100);
        let r = d.with_rgba(|rgba, w, h| {
            let found = if scan { scan_content(rgba, w, h) } else { None };
            let pixels: Vec<Color32> = rgba.chunks_exact(4).map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], 255)).collect();
            (ColorImage::new([w as usize, h as usize], pixels), w, h, found)
        });
        match r {
            Ok(Some((image, width, height, found))) => {
                if scan {
                    crop_at = Some(Instant::now());
                    if let Some(c) = found {
                        // kleine Schwankungen ignorieren, damit das Bild nicht zittert
                        let steady = crop.is_some_and(|old| old.iter().zip(c.iter()).all(|(a, b)| (a - b).abs() < 8.0));
                        if !steady {
                            crop = Some(c);
                        }
                    }
                }
                slot.lock().unwrap_or_else(|e| e.into_inner()).frame = Some(Frame { epoch, width, height, image, crop });
                wake();
            }
            Ok(None) => {}
            Err(e) => note(Note::DecodeError(e)),
        }
    }
}

/// Bereich mit Inhalt (nicht fast schwarz) in einem RGBA-Bild suchen: [x, y, Breite, Höhe]
pub fn scan_content(rgba: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    if rgba.len() < (w * h * 4) as usize {
        return None;
    }
    for y in (0..h).step_by(3) {
        let row = (y * w * 4) as usize;
        for x in (0..w).step_by(3) {
            let p = row + (x * 4) as usize;
            if rgba[p] > 18 || rgba[p + 1] > 18 || rgba[p + 2] > 18 {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x0 == u32::MAX || x1 <= x0 + 16 || y1 <= y0 + 16 {
        return None; // (fast) schwarz: bisherigen Ausschnitt beibehalten
    }
    Some([x0 as f32, y0 as f32, (x1 + 3).min(w) as f32 - x0 as f32, (y1 + 3).min(h) as f32 - y0 as f32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rand_erkennen() {
        // 100×60, schwarz, mit hellem Bereich x 20..80, y 10..50
        let (w, h) = (100u32, 60u32);
        let mut img = vec![0u8; (w * h * 4) as usize];
        for y in 10..50 {
            for x in 20..80 {
                let p = ((y * w + x) * 4) as usize;
                img[p] = 200;
            }
        }
        let c = scan_content(&img, w, h).unwrap();
        assert!((c[0] - 21.0).abs() <= 3.0 && (c[1] - 12.0).abs() <= 3.0, "{c:?}");
        assert!((c[2] - 60.0).abs() <= 4.0 && (c[3] - 40.0).abs() <= 4.0, "{c:?}");
        assert!(scan_content(&vec![0u8; (w * h * 4) as usize], w, h).is_none());
    }
}
