//! Fehlerbericht (Linux): packt die Protokolle und ein paar Angaben zum Rechner in eine
//! ZIP-Datei auf dem Schreibtisch – wie unter Windows (crates/app/src/bericht.rs).
//!
//! Enthalten: app.log, airplay.log (auch die älteren .alt.log), einstellungen.txt und info.txt.
//! NICHT enthalten: gekoppelte_iphones.txt und server.pem (Schlüssel) – die bleiben privat.

use std::fs;
use std::path::{Path, PathBuf};

const FILES: [&str; 5] = ["app.log", "airplay.log", "app.alt.log", "airplay.alt.log", "einstellungen.txt"];

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

/// ZIP ohne Kompression („stored“) aus (Name, Inhalt). `dos` = (Zeit, Datum) im DOS-Format.
pub fn zip(entries: &[(String, Vec<u8>)], dos: (u16, u16)) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let n = name.as_bytes();
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&dos.0.to_le_bytes());
        out.extend_from_slice(&dos.1.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(n.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(n);
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&dos.0.to_le_bytes());
        central.extend_from_slice(&dos.1.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(n.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0u8; 12]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Ortszeit (Jahr, Monat, Tag, Stunde, Minute, Sekunde)
fn local_time() -> (u16, u16, u16, u16, u16, u16) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (
            (tm.tm_year + 1900) as u16,
            (tm.tm_mon + 1) as u16,
            tm.tm_mday as u16,
            tm.tm_hour as u16,
            tm.tm_min as u16,
            tm.tm_sec as u16,
        )
    }
}

/// Bericht erstellen. `extra` = weitere Zeilen für info.txt. Gibt den Pfad der ZIP-Datei zurück.
pub fn create(data_dir: &Path, extra: &[String]) -> std::io::Result<PathBuf> {
    let (y, mo, d, h, mi, s) = local_time();
    let stamp = format!("{y:04}-{mo:02}-{d:02}_{h:02}-{mi:02}");
    let mut info = format!(
        "{}\n{} {y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}\nSynqX: {}\nSystem: {}\n",
        airplay::lang::tr3("SynqX-Fehlerbericht", "SynqX error report", "SynqX 오류 보고서"),
        airplay::lang::tr3("Erstellt:", "Created:", "생성:"),
        crate::update::VERSION,
        crate::sys::os_version()
    );
    for l in extra {
        info.push_str(l);
        info.push('\n');
    }
    let mut entries = vec![("info.txt".to_string(), info.into_bytes())];
    for f in FILES {
        if let Ok(data) = fs::read(data_dir.join(f)) {
            entries.push((f.to_string(), data));
        }
    }
    let dos_time = (h << 11) | (mi << 5) | (s / 2);
    let dos_date = (y.saturating_sub(1980) << 9) | (mo << 5) | d;
    let bytes = zip(&entries, (dos_time, dos_date));
    let mut dir = crate::sys::desktop();
    if !dir.is_dir() {
        dir = data_dir.to_path_buf();
    }
    let path = dir.join(format!("{}-{stamp}.zip", airplay::lang::tr3("SynqX-Fehlerbericht", "SynqX-error-report", "SynqX-오류보고서")));
    fs::write(&path, bytes)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_ist_lesbar() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let z = zip(&[("a.txt".into(), b"hallo".to_vec())], (0, 0));
        assert_eq!(&z[..4], &[0x50, 0x4b, 0x03, 0x04]);
        let end = z.len() - 22;
        assert_eq!(&z[end..end + 4], &[0x50, 0x4b, 0x05, 0x06]);
    }

    #[test]
    fn bericht_ohne_schluessel() {
        let dir = std::env::temp_dir().join(format!("synqx-bericht-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("app.log"), "log").unwrap();
        fs::write(dir.join("server.pem"), "GEHEIM").unwrap();
        let p = create(&dir, &[]).unwrap();
        let bytes = fs::read(&p).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("app.log") && !text.contains("GEHEIM"));
        let _ = fs::remove_file(p);
        let _ = fs::remove_dir_all(dir);
    }
}
