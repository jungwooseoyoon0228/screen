//! Fehlerbericht: packt die Protokolle und ein paar Angaben zum PC in eine ZIP-Datei auf dem Desktop,
//! damit Freunde sie bei Problemen einfach schicken können.
//!
//! Enthalten: app.log, airplay.log (auch die älteren .alt.log), einstellungen.txt und info.txt
//! (SynqX-Version, Windows-Version, Grafikkarte, Monitor, Netzwerk).
//! NICHT enthalten: gekoppelte_iphones.txt und server.pem (Schlüssel, mit dem das iPhone den PC
//! wiedererkennt) – die bleiben privat.

use std::fs;
use std::path::{Path, PathBuf};

use windows::core::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// Dateien aus dem Datenordner, die in den Bericht dürfen
const FILES: [&str; 5] = ["app.log", "airplay.log", "app.alt.log", "airplay.alt.log", "einstellungen.txt"];

// ---------------------------------------------------------------------------
// Minimaler ZIP-Schreiber (ohne Kompression, „stored“). Reicht für Protokolle und
// wird von Windows, Linux und jedem Entpacker gelesen.
// ---------------------------------------------------------------------------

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

/// ZIP aus (Name, Inhalt) bauen. `dos` = Datum/Uhrzeit im DOS-Format (Zeit, Datum).
pub fn zip(entries: &[(String, Vec<u8>)], dos: (u16, u16)) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let n = name.as_bytes();
        let size = data.len() as u32;
        // lokaler Kopf (Bit 11 = Dateiname in UTF-8)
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
        // Eintrag im Inhaltsverzeichnis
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
        central.extend_from_slice(&[0u8; 8]); // Extra, Kommentar, Disk, interne Attribute
        central.extend_from_slice(&0u32.to_le_bytes()); // externe Attribute
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

// ---------------------------------------------------------------------------
// Angaben zum PC
// ---------------------------------------------------------------------------

/// Text aus HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion lesen
fn reg_text(name: &str) -> Option<String> {
    unsafe {
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        let r = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        );
        if r.is_err() {
            return None;
        }
        let n = (len as usize / 2).saturating_sub(1).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string())
    }
}

fn windows_version() -> String {
    let product = reg_text("ProductName").unwrap_or_else(|| "Windows".into());
    let display = reg_text("DisplayVersion").unwrap_or_default();
    let build: u32 = reg_text("CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
    // Windows 11 meldet sich in der Registry noch als „Windows 10“ (Build ab 22000 = Windows 11)
    let product = if build >= 22000 { product.replace("Windows 10", "Windows 11") } else { product };
    format!("{product} {display} (Build {build})")
}

fn desktop() -> PathBuf {
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Desktop")).unwrap_or_else(|| PathBuf::from("."))
}

/// Bericht erstellen. `extra` = weitere Zeilen für info.txt (Grafikkarte, Monitor …).
/// Gibt den Pfad der ZIP-Datei zurück.
pub fn create(data_dir: &Path, extra: &[String]) -> std::io::Result<PathBuf> {
    let t = unsafe { GetLocalTime() };
    let stamp = format!("{:04}-{:02}-{:02}_{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
    let mut info = format!(
        "{}\r\n{} {:04}-{:02}-{:02} {:02}:{:02}:{:02}\r\nSynqX: {}\r\nWindows: {}\r\n",
        airplay::lang::tr3("SynqX-Fehlerbericht", "SynqX error report", "SynqX 오류 보고서"),
        airplay::lang::tr3("Erstellt:", "Created:", "생성:"),
        t.wYear,
        t.wMonth,
        t.wDay,
        t.wHour,
        t.wMinute,
        t.wSecond,
        crate::update::VERSION,
        windows_version()
    );
    for l in extra {
        info.push_str(l);
        info.push_str("\r\n");
    }
    let mut entries = vec![("info.txt".to_string(), info.into_bytes())];
    for f in FILES {
        if let Ok(d) = fs::read(data_dir.join(f)) {
            entries.push((f.to_string(), d));
        }
    }
    // DOS-Zeit: Bits Stunde/Minute/Sekunde÷2 bzw. Jahr−1980/Monat/Tag
    let dos_time = (t.wHour << 11) | (t.wMinute << 5) | (t.wSecond / 2);
    let dos_date = (t.wYear.saturating_sub(1980) << 9) | (t.wMonth << 5) | t.wDay;
    let bytes = zip(&entries, (dos_time, dos_date));
    let mut dir = desktop();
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
    fn crc_bekannt() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn zip_aufbau() {
        let z = zip(&[("a.txt".into(), b"hallo".to_vec()), ("b.txt".into(), vec![])], (0, 0x21));
        assert_eq!(&z[..4], &[0x50, 0x4b, 0x03, 0x04]);
        let end = &z[z.len() - 22..];
        assert_eq!(&end[..4], &[0x50, 0x4b, 0x05, 0x06]);
        assert_eq!(u16::from_le_bytes([end[10], end[11]]), 2);
    }
}
