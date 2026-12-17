//! Video-Dekodierung unter Linux: FFmpeg über `shim.c`.
//!
//! Gleiche Aufgabe wie `mf.rs` unter Windows: eine Zugriffseinheit (Annex B) rein, neuestes Bild raus.
//! Hier liegt das Bild als RGBA im Speicher (die Oberfläche lädt es als Textur hoch).

use std::ffi::{c_char, c_int, CStr};

#[repr(C)]
struct Raw {
    _p: [u8; 0],
}

extern "C" {
    fn synqx_dec_open(hevc: c_int, use_hw: c_int, err: *mut c_char, errlen: c_int) -> *mut Raw;
    fn synqx_dec_close(d: *mut Raw);
    fn synqx_dec_hw(d: *const Raw) -> c_int;
    fn synqx_dec_decode(d: *mut Raw, data: *const u8, len: c_int, err: *mut c_char, errlen: c_int) -> c_int;
    fn synqx_dec_rgba(d: *mut Raw, out: *mut *const u8, w: *mut c_int, h: *mut c_int, err: *mut c_char, errlen: c_int) -> c_int;
    fn synqx_dec_hevc_available() -> c_int;
}

/// Fertiges Bild: RGBA, 4 Bytes je Pixel, ohne Zeilen-Ränder
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct Decoder {
    raw: *mut Raw,
    hevc: bool,
}

// Der Decoder wird nur von einem Thread zur Zeit benutzt.
unsafe impl Send for Decoder {}

fn err_text(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

/// Ob H.265 dekodiert werden kann (FFmpeg ist fest eingebaut: ja, sofern mit HEVC gebaut)
pub fn hevc_available() -> bool {
    unsafe { synqx_dec_hevc_available() != 0 }
}

impl Decoder {
    pub fn new_h264() -> Result<Self, String> {
        Self::new(false)
    }

    /// Decoder für H.264 (`hevc` = false) oder H.265 (`hevc` = true).
    /// Dekodiert in Software (FFmpeg).
    pub fn new(hevc: bool) -> Result<Self, String> {
        let mut err = [0 as c_char; 256];
        let raw = unsafe { synqx_dec_open(hevc as c_int, 1, err.as_mut_ptr(), err.len() as c_int) };
        if raw.is_null() {
            let mut e = err_text(&err);
            if e.is_empty() {
                e = airplay::lang::tr3("Decoder startet nicht", "Decoder does not start", "디코더가 시작되지 않습니다").into();
            }
            return Err(e);
        }
        Ok(Self { raw, hevc })
    }

    pub fn hardware(&self) -> bool {
        unsafe { synqx_dec_hw(self.raw) != 0 }
    }

    pub fn is_hevc(&self) -> bool {
        self.hevc
    }

    /// Eine Zugriffseinheit (ein Bild, Annex B) dekodieren.
    /// Gibt das neueste fertige Bild zurück (oder None, wenn noch keins fertig ist).
    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Frame>, String> {
        if !self.feed(data)? {
            return Ok(None);
        }
        self.rgba()
    }

    /// Nur dekodieren, ohne nach RGBA umzuwandeln. Gibt zurück, ob ein neues Bild fertig ist.
    /// (Stauen sich Pakete, wird nur das letzte Bild umgewandelt – das spart viel Zeit.)
    pub fn feed(&mut self, data: &[u8]) -> Result<bool, String> {
        let mut err = [0 as c_char; 256];
        let len = c_int::try_from(data.len()).map_err(|_| airplay::lang::tr3("Paket zu groß", "Packet too large", "패킷이 너무 큽니다").to_string())?;
        let r = unsafe { synqx_dec_decode(self.raw, data.as_ptr(), len, err.as_mut_ptr(), err.len() as c_int) };
        if r < 0 {
            return Err(err_text(&err));
        }
        Ok(r > 0)
    }

    /// Zuletzt dekodiertes Bild als RGBA (Deckkraft immer 255)
    pub fn rgba(&mut self) -> Result<Option<Frame>, String> {
        self.with_rgba(|rgba, width, height| Frame { width, height, rgba: rgba.to_vec() })
    }

    /// Zuletzt dekodiertes Bild als RGBA ausleihen (ohne Kopie): `f(rgba, breite, höhe)`
    pub fn with_rgba<T>(&mut self, f: impl FnOnce(&[u8], u32, u32) -> T) -> Result<Option<T>, String> {
        let mut err = [0 as c_char; 256];
        let mut p: *const u8 = std::ptr::null();
        let (mut w, mut h) = (0 as c_int, 0 as c_int);
        let r = unsafe { synqx_dec_rgba(self.raw, &mut p, &mut w, &mut h, err.as_mut_ptr(), err.len() as c_int) };
        if r < 0 {
            return Err(err_text(&err));
        }
        if r == 0 || p.is_null() || w <= 0 || h <= 0 {
            return Ok(None);
        }
        let n = w as usize * h as usize * 4;
        let rgba = unsafe { std::slice::from_raw_parts(p, n) };
        Ok(Some(f(rgba, w as u32, h as u32)))
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { synqx_dec_close(self.raw) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_startet() {
        assert!(Decoder::new(false).is_ok());
        assert!(hevc_available());
        assert!(Decoder::new(true).is_ok());
        // Unsinn darf nicht abstürzen
        let mut d = Decoder::new(false).unwrap();
        let _ = d.decode(&[0, 0, 0, 1, 0x65, 1, 2, 3]);
        assert!(d.decode(&[]).unwrap().is_none());
    }
}
