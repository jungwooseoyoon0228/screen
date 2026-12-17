//! Hängt der Decoder (nur noch Fehler, kein Bild mehr), wird er neu angelegt.
//!
//! Ein frischer Decoder braucht die Parameter-Sätze (SPS/PPS, bei H.265 auch VPS). Das iPhone schickt
//! sie nur am Anfang eines Videostroms (und nach dem Drehen), darum merkt sich `Recovery` die zuletzt
//! gesehenen und setzt sie vor das erste Paket für den neuen Decoder. Das Bild kommt dann mit dem
//! nächsten Schlüsselbild wieder.

use std::borrow::Cow;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct Recovery {
    /// Fehler in Folge (ohne fertiges Bild dazwischen) und seit wann
    errors: u32,
    since: Option<Instant>,
    /// letzter Neuaufbau
    reset_at: Option<Instant>,
    /// Neuaufbauten ohne ein einziges Bild dazwischen
    resets: u32,
    /// zuletzt gesehene Parameter-Sätze (Annex B, mit Startcodes)
    params: Option<Vec<u8>>,
    /// beim nächsten Paket die Parameter-Sätze voranstellen
    inject: bool,
}

impl Recovery {
    /// so viele Fehler in Folge …
    pub const ERRORS: u32 = 30;
    /// … über mindestens diese Zeit ohne ein Bild: Decoder hängt
    pub const STUCK: Duration = Duration::from_secs(3);
    /// höchstens so oft neu aufbauen
    pub const MIN_GAP: Duration = Duration::from_secs(10);
    /// ohne Bild höchstens so viele Neuaufbauten hintereinander (sonst bringt es nichts)
    pub const MAX_RESETS: u32 = 3;

    /// Neuer Videostrom / Verbindung getrennt: alles vergessen
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Paket vor dem Dekodieren ansehen (Parameter-Sätze merken) und bei Bedarf die gemerkten voranstellen
    pub fn prepare<'a>(&mut self, data: &'a [u8], hevc: bool) -> Cow<'a, [u8]> {
        let own = param_sets(data, hevc);
        let has_own = own.is_some();
        if own.is_some() {
            self.params = own;
        }
        if !std::mem::take(&mut self.inject) || has_own {
            return Cow::Borrowed(data);
        }
        match &self.params {
            Some(p) => {
                let mut v = Vec::with_capacity(p.len() + data.len());
                v.extend_from_slice(p);
                v.extend_from_slice(data);
                Cow::Owned(v)
            }
            None => Cow::Borrowed(data),
        }
    }

    /// Ein Bild kam fertig aus dem Decoder
    pub fn frame(&mut self) {
        self.errors = 0;
        self.since = None;
        self.resets = 0;
    }

    /// Dekodierfehler. true = Decoder hängt, bitte neu anlegen (danach wird beim nächsten Paket
    /// automatisch mit den gemerkten Parameter-Sätzen begonnen).
    pub fn error(&mut self, now: Instant) -> bool {
        self.errors = self.errors.saturating_add(1);
        let since = *self.since.get_or_insert(now);
        let stuck = self.errors >= Self::ERRORS && now.saturating_duration_since(since) >= Self::STUCK;
        let allowed = self.resets < Self::MAX_RESETS && self.reset_at.is_none_or(|t| now.saturating_duration_since(t) >= Self::MIN_GAP);
        if !(stuck && allowed) {
            return false;
        }
        self.errors = 0;
        self.since = None;
        self.reset_at = Some(now);
        self.resets += 1;
        self.inject = true;
        true
    }
}

/// NAL-Einheiten eines Annex-B-Pakets: (Startcode-Beginn, Nutzdaten-Beginn)
fn nal_starts(data: &[u8]) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut i = 0;
    std::iter::from_fn(move || {
        while i + 3 <= data.len() {
            if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
                let start = if i > 0 && data[i - 1] == 0 { i - 1 } else { i };
                let payload = i + 3;
                i = payload;
                return Some((start, payload));
            }
            i += 1;
        }
        None
    })
}

/// Parameter-Sätze am Paketanfang (alles vor dem ersten Bild-Slice), wenn ein SPS dabei ist
fn param_sets(data: &[u8], hevc: bool) -> Option<Vec<u8>> {
    let mut sps = false;
    let mut first = None;
    let mut end = data.len();
    for (start, payload) in nal_starts(data) {
        let Some(&h) = data.get(payload) else { break };
        let (kind, is_sps, is_param) = if hevc {
            let t = (h >> 1) & 0x3f;
            (t, t == 33, matches!(t, 32..=34))
        } else {
            let t = h & 0x1f;
            (t, t == 7, matches!(t, 7 | 8))
        };
        // Zugriffs-Trenner/SEI vor den Parametern überspringen, beim ersten anderen NAL aufhören
        let skip = if hevc { matches!(kind, 35 | 39 | 40) } else { matches!(kind, 6 | 9) };
        if is_param {
            first.get_or_insert(start);
            sps |= is_sps;
        } else if !skip || first.is_some() {
            end = start;
            break;
        }
    }
    let first = first.filter(|_| sps)?;
    Some(data[first..end].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPS: [u8; 6] = [0, 0, 0, 1, 0x67, 0xaa];
    const PPS: [u8; 6] = [0, 0, 0, 1, 0x68, 0xbb];
    const IDR: [u8; 7] = [0, 0, 0, 1, 0x65, 1, 2];
    const P: [u8; 7] = [0, 0, 0, 1, 0x41, 3, 4];

    fn cat(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    #[test]
    fn parameter_finden() {
        let key = cat(&[&SPS, &PPS, &IDR]);
        assert_eq!(param_sets(&key, false), Some(cat(&[&SPS, &PPS])));
        assert_eq!(param_sets(&P, false), None);
        assert_eq!(param_sets(&cat(&[&SPS, &PPS]), false), Some(cat(&[&SPS, &PPS])));
        // Zugriffs-Trenner davor, 3-Byte-Startcodes
        let aud = [0, 0, 1, 0x09, 0xf0];
        let key3 = cat(&[&aud, &[0, 0, 1, 0x67, 0xaa], &[0, 0, 1, 0x68, 0xbb], &[0, 0, 1, 0x65, 9]]);
        assert_eq!(param_sets(&key3, false), Some(vec![0, 0, 1, 0x67, 0xaa, 0, 0, 1, 0x68, 0xbb]));
        // H.265: VPS 32, SPS 33, PPS 34, IDR 19
        let h = |t: u8| [0u8, 0, 0, 1, t << 1, 1, 7];
        let hkey = cat(&[&h(32), &h(33), &h(34), &h(19)]);
        assert_eq!(param_sets(&hkey, true), Some(cat(&[&h(32), &h(33), &h(34)])));
        assert_eq!(param_sets(&h(1), true), None);
        // Unsinn
        assert_eq!(param_sets(&[], false), None);
        assert_eq!(param_sets(&[0, 0, 1], false), None);
    }

    #[test]
    fn neuaufbau_nur_wenn_es_haengt() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        // viele Fehler in kurzer Zeit: noch kein Neuaufbau
        assert!((0..100).all(|_| !r.error(t0)));
        // erst nach 3 s ohne Bild
        assert!(r.error(t0 + Duration::from_secs(3)));
        // ein Bild setzt alles zurück
        r.frame();
        assert!(!r.error(t0 + Duration::from_secs(4)));
        // gleich wieder hängend: höchstens alle 10 s
        for i in 0..40 {
            assert!(!r.error(t0 + Duration::from_millis(4000 + i * 100)));
        }
        assert!(r.error(t0 + Duration::from_secs(13)));
    }

    #[test]
    fn hoechstens_drei_neuaufbauten_ohne_bild() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let mut n = 0;
        for s in 0..200u64 {
            for _ in 0..30 {
                if r.error(t0 + Duration::from_secs(s)) {
                    n += 1;
                }
            }
        }
        assert_eq!(n, Recovery::MAX_RESETS);
    }

    #[test]
    fn parameter_werden_vorangestellt() {
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let key = cat(&[&SPS, &PPS, &IDR]);
        assert_eq!(&*r.prepare(&key, false), &key[..]);
        assert_eq!(&*r.prepare(&P, false), &P[..]);
        (0..30).for_each(|_| {
            r.error(t0);
        });
        assert!(r.error(t0 + Duration::from_secs(5)));
        // erstes Paket für den neuen Decoder: mit Parametern, danach wieder unverändert
        assert_eq!(&*r.prepare(&P, false), &cat(&[&SPS, &PPS, &P])[..]);
        assert_eq!(&*r.prepare(&P, false), &P[..]);
    }
}
