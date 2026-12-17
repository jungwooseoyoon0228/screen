//! Update-Funktion: schaut beim Start auf GitHub nach einer neueren Version und installiert
//! sie auf Wunsch (Setup lädt still herunter, ersetzt die alte Version, startet die App neu).
//!
//! Für die Abfrage wird `curl` benutzt (Windows ab 10 1803 eingebaut, Linux fast immer),
//! damit die App keine eigene HTTP-Bibliothek braucht. Es werden nur Dateien aus den
//! Releases des eigenen Repos angenommen.
//!
//! Jede Plattform nimmt ihre eigene Datei aus dem Release:
//! - Windows: `SynqX-Setup-<v>.exe` (Setup läuft still und startet die App neu)
//! - Linux: `SynqX-<v>-linux-x86_64.AppImage` (AppImage wird ersetzt und neu gestartet)

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

/// Repo auf GitHub. Hieß früher „iPhoneSpiegel“: Solange es noch nicht umbenannt ist (oder GitHub
/// alte Adressen weiterleitet), wird auch dort gesucht.
const REPOS: [&str; 2] = ["eeemyn/SynqX", "eeemyn/iPhoneSpiegel"];
const AGENT: &str = "SynqX-Updater";

fn allowed(url: &str) -> bool {
    REPOS.iter().any(|r| url.starts_with(&format!("https://github.com/{r}/releases/download/")))
}
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// nichts Neues (oder noch nicht geprüft)
    None,
    /// neue Version verfügbar: (Version, Download-Adresse)
    Available(String, String),
    Downloading(String),
    /// Setup gestartet: App beendet sich
    Installing,
    Failed(String),
}

pub type Shared = Arc<Mutex<State>>;

#[cfg(windows)]
fn curl() -> Command {
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut c = Command::new(sys.join("System32").join("curl.exe"));
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

#[cfg(not(windows))]
fn curl() -> Command {
    // meist unter /usr/bin, sonst über PATH
    let p = std::path::Path::new("/usr/bin/curl");
    Command::new(if p.exists() { p.as_os_str() } else { std::ffi::OsStr::new("curl") })
}

/// Passt eine Datei aus dem Release zu dieser Plattform?
fn asset_fits(name: &str) -> bool {
    let name = name.to_lowercase();
    if cfg!(windows) {
        name.contains("setup") && name.ends_with(".exe")
    } else {
        name.ends_with(&format!("-linux-{}.appimage", std::env::consts::ARCH))
    }
}

/// "1.10.2" → [1, 10, 2]
fn parse(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.trim().parse().unwrap_or(0)).collect()
}

pub fn newer(remote: &str, local: &str) -> bool {
    let (r, l) = (parse(remote), parse(local));
    for i in 0..r.len().max(l.len()) {
        let (a, b) = (r.get(i).copied().unwrap_or(0), l.get(i).copied().unwrap_or(0));
        if a != b {
            return a > b;
        }
    }
    false
}

/// Wert eines einfachen JSON-Textfelds ab einer Position suchen: "key":"wert"
fn json_str(text: &str, key: &str, from: usize) -> Option<(String, usize)> {
    let pat = format!("\"{key}\"");
    let k = text[from..].find(&pat)? + from + pat.len();
    let rest = &text[k..];
    let colon = rest.find(':')?;
    let rest2 = rest[colon + 1..].trim_start();
    let start = rest2.strip_prefix('"')?;
    let end = start.find('"')?;
    let offset = text.len() - start.len() + end;
    Some((start[..end].replace("\\/", "/"), offset))
}

/// Neueste Version auf GitHub abfragen. Ok(None) = aktuell.
///
/// 한국어판: 여기서는 원본 저장소(eeemyn/SynqX)의 새 버전을 확인하지 않는다.
/// 원본 릴리스를 설치하면 한국어판이 독일어/영어판으로 덮어써지기 때문이다.
/// 자기 저장소에서 업데이트를 배포하려면 아래를 원래 구현으로 되돌리고 REPOS를 바꾸면 된다.
pub fn check() -> Result<Option<(String, String)>, String> {
    Ok(None)
}

/// Antwort von GitHub zur neuesten Version eines Repos
#[cfg_attr(not(test), allow(dead_code))]
fn latest(repo: &str) -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let out = curl()
        .args(["-sSfL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", "-A", AGENT])
        .arg(&url)
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("Abfrage fehlgeschlagen ({})", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Version und Setup-Datei aus der GitHub-Antwort lesen. Ok(None) = aktuell.
#[cfg_attr(not(test), allow(dead_code))]
fn pick(text: &str) -> Result<Option<(String, String)>, String> {
    let (tag, _) = json_str(text, "tag_name", 0).ok_or("keine Version gefunden")?;
    if !newer(&tag, VERSION) {
        return Ok(None);
    }
    // passende Setup-Datei unter den Anhängen suchen
    let mut pos = 0;
    while let Some((u, next)) = json_str(text, "browser_download_url", pos) {
        pos = next;
        let name = u.rsplit('/').next().unwrap_or("");
        if allowed(&u) && asset_fits(name) {
            return Ok(Some((tag.trim_start_matches(['v', 'V']).to_string(), u)));
        }
    }
    Err("neue Version ohne Setup-Datei".into())
}

/// Setup herunterladen und still starten. Gibt erst zurück, wenn das Setup läuft.
#[cfg(windows)]
pub fn download_and_run(url: &str) -> Result<(), String> {
    if !allowed(url) {
        return Err("unerwartete Download-Adresse".into());
    }
    let file = std::env::temp_dir().join("SynqX-Update.exe");
    let _ = std::fs::remove_file(&file);
    let st = curl()
        .args(["-sSfL", "--max-time", "600", "-A", AGENT, "-o"])
        .arg(&file)
        .arg(url)
        .status()
        .map_err(|e| format!("curl: {e}"))?;
    if !st.success() || std::fs::metadata(&file).map(|m| m.len() < 1_000_000).unwrap_or(true) {
        return Err("Download fehlgeschlagen".into());
    }
    // Still installieren; das Setup beendet die App, ersetzt alles und startet sie neu
    Command::new(&file)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"])
        .spawn()
        .map_err(|e| format!("Setup startet nicht: {e}"))?;
    Ok(())
}

/// Datei herunterladen (mindestens `min` Bytes, sonst Fehler)
#[cfg(not(windows))]
fn download(url: &str, file: &std::path::Path, min: u64) -> Result<(), String> {
    if !allowed(url) {
        return Err("unerwartete Download-Adresse".into());
    }
    let _ = std::fs::remove_file(file);
    let st = curl()
        .args(["-sSfL", "--max-time", "900", "-A", AGENT, "-o"])
        .arg(file)
        .arg(url)
        .status()
        .map_err(|e| format!("curl: {e}"))?;
    if !st.success() || std::fs::metadata(file).map(|m| m.len() < min).unwrap_or(true) {
        let _ = std::fs::remove_file(file);
        return Err("Download fehlgeschlagen".into());
    }
    Ok(())
}

/// Linux: neues AppImage neben das laufende laden, austauschen und neu starten.
/// Geht nur, wenn SynqX als AppImage läuft (Umgebungsvariable APPIMAGE).
#[cfg(unix)]
pub fn download_and_run(url: &str) -> Result<(), String> {
    let target = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .ok_or("SynqX läuft nicht als AppImage – bitte die neue Version von GitHub laden")?;
    let dir = target.parent().ok_or("Ordner des AppImage unbekannt")?;
    let tmp = dir.join(".SynqX-Update.AppImage");
    download(url, &tmp, 1_000_000)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    // Umbenennen ersetzt die Datei sofort; die laufende App behält ihre alte Kopie bis zum Beenden
    std::fs::rename(&tmp, &target).map_err(|e| format!("AppImage lässt sich nicht ersetzen: {e}"))?;
    let script = r#"
pid="$1"; app="$2"
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
"$app" >/dev/null 2>&1 &
"#;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("synqx-update")
        .arg(std::process::id().to_string())
        .arg(&target)
        .spawn()
        .map_err(|e| format!("Neustart nicht möglich: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versionen() {
        assert!(newer("v1.2.0", "1.1.0"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(!newer("v1.1.0", "1.1.0"));
        assert!(!newer("1.0.9", "1.1.0"));
    }

    #[test]
    fn json() {
        let t = r#"{"tag_name": "v9.2.0","assets":[{"name":"x","browser_download_url":"https://github.com/eeemyn/SynqX/releases/download/v9.2.0/SynqX-Setup-9.2.0.exe"}]}"#;
        assert_eq!(json_str(t, "tag_name", 0).unwrap().0, "v9.2.0");
        let (u, _) = json_str(t, "browser_download_url", 0).unwrap();
        assert!(u.ends_with("Setup-9.2.0.exe"));
        if cfg!(windows) {
            assert_eq!(pick(t).unwrap().unwrap().0, "9.2.0");
        }
        // alte Adresse (vor der Umbenennung) wird ebenfalls angenommen, fremde nicht
        assert!(allowed("https://github.com/eeemyn/iPhoneSpiegel/releases/download/v1/x-Setup.exe"));
        assert!(!allowed("https://github.com/someone/SynqX/releases/download/v1/x-Setup.exe"));
    }

    #[test]
    fn jede_plattform_nimmt_ihre_datei() {
        let base = "https://github.com/eeemyn/SynqX/releases/download/v9.2.0/";
        let t = format!(
            r#"{{"tag_name": "v9.2.0","assets":[
            {{"browser_download_url":"{base}SynqX-Setup-9.2.0.exe.sha256"}},
            {{"browser_download_url":"{base}SynqX-Setup-9.2.0.exe"}},
            {{"browser_download_url":"{base}SynqX-9.2.0-linux-x86_64.AppImage.sha256"}},
            {{"browser_download_url":"{base}SynqX-9.2.0-linux-x86_64.AppImage"}},
            {{"browser_download_url":"{base}SynqX-9.2.0-linux-aarch64.AppImage"}}]}}"#
        );
        let (v, u) = pick(&t).unwrap().unwrap();
        assert_eq!(v, "9.2.0");
        let want = if cfg!(windows) {
            "SynqX-Setup-9.2.0.exe".to_string()
        } else {
            format!("SynqX-9.2.0-linux-{}.AppImage", std::env::consts::ARCH)
        };
        assert_eq!(u, format!("{base}{want}"));
        // Release ohne Datei für diese Plattform: Fehler statt falscher Datei
        let only_win = format!(r#"{{"tag_name": "v9.2.0","assets":[{{"browser_download_url":"{base}SynqX-Setup-9.2.0.exe"}}]}}"#);
        assert_eq!(pick(&only_win).is_ok(), cfg!(windows));
    }
}
