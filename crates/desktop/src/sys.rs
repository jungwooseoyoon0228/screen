//! Betriebssystem-Kleinkram für Linux: Uhr, nur eine Instanz, wach bleiben,
//! Dateien öffnen, Netzwerk (USB-Hotspot des iPhones), Systeminfo.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Monotone Uhr in ns – dieselbe wie in airplay-bridge (CLOCK_MONOTONIC), damit die Ankunftszeiten
/// der Bilder aus der Bridge direkt mit der Zeit in der App verglichen werden können.
pub fn now_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
    }
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Läuft SynqX schon? Hält eine Sperre auf `synqx.lock` im Datenordner, solange die App läuft.
/// Zwei Instanzen würden sich um den AirPlay-Empfang streiten.
pub fn already_running(dir: &Path) -> bool {
    use std::os::unix::io::IntoRawFd;
    let _ = std::fs::create_dir_all(dir);
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("synqx.lock")) else {
        return false;
    };
    let fd = f.into_raw_fd(); // bewusst offen lassen: gilt bis zum Beenden
    unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) != 0 }
}

/// Standby und Bildschirmschoner verhindern, solange gespiegelt wird.
#[derive(Default)]
pub struct Awake {
    child: Option<Child>,
}

impl Awake {
    pub fn set(&mut self, on: bool) {
        if on == self.child.is_some() {
            return;
        }
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
            return;
        }
        let mut cmd = Command::new("systemd-inhibit");
        cmd.args(["--what=idle:sleep", "--who=SynqX", "--why=iPhone wird gespiegelt", "--mode=block", "sleep", "infinity"]);
        self.child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false);
    }
}

/// Datei oder Ordner mit dem Standardprogramm öffnen
pub fn open(path: &Path) {
    let _ = Command::new("xdg-open").arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Ordner neben der App, in dem Bridge, Android-Werkzeuge usw. liegen
pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default()
}

/// Schreibtisch des Benutzers (für den Fehlerbericht)
pub fn desktop() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    // xdg-user-dir kennt den übersetzten Namen („Schreibtisch“)
    if let Ok(o) = Command::new("xdg-user-dir").arg("DESKTOP").output() {
        let p = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
        if p.is_dir() && p != home {
            return p;
        }
    }
    home.join("Desktop")
}

/// Betriebssystem in einer Zeile (für Protokoll und Fehlerbericht)
pub fn os_version() -> String {
    let pretty = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .unwrap_or_else(|| "Linux".into());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    format!("{pretty} (Kernel {}, {}, {session})", kernel.trim(), std::env::consts::ARCH)
}

/// Deutsch als Systemsprache? (LC_ALL / LC_MESSAGES / LANG)
pub fn system_german() -> bool {
    for v in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(l) = std::env::var(v) {
            if !l.is_empty() && l != "C" && l != "POSIX" {
                return l.to_lowercase().starts_with("de");
            }
        }
    }
    false
}

/// Fehlermeldung als Fenster zeigen, auch wenn die App selbst nicht starten konnte
pub fn alert(text: &str) {
    let tries: [(&str, Vec<&str>); 3] = [
        ("zenity", vec!["--error", "--title=SynqX", "--no-wrap", "--text", text]),
        ("kdialog", vec!["--title", "SynqX", "--error", text]),
        ("notify-send", vec!["SynqX", text]),
    ];
    for (prog, args) in tries {
        if Command::new(prog).args(&args).stdin(Stdio::null()).status().is_ok() {
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// Netzwerk: iPhone per USB-Kabel (Persönlicher Hotspot)
// ---------------------------------------------------------------------------

/// IPv4-Adressen je Netzwerkschnittstelle (nur aktive)
fn ipv4_addrs() -> Vec<(String, [u8; 4])> {
    let mut out = vec![];
    unsafe {
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut p = list;
        while !p.is_null() {
            let ifa = &*p;
            if !ifa.ifa_addr.is_null()
                && (*ifa.ifa_addr).sa_family as i32 == libc::AF_INET
                && ifa.ifa_flags & libc::IFF_UP as u32 != 0
            {
                let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                let ip = u32::from_be(sin.sin_addr.s_addr).to_be_bytes();
                let name = std::ffi::CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned();
                out.push((name, ip));
            }
            p = ifa.ifa_next;
        }
        libc::freeifaddrs(list);
    }
    out
}

/// Ist eine Schnittstelle das USB-Netz des iPhones?
/// Erkannt am Treiber „ipheth“.
fn usb_interfaces() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir("/sys/class/net") else { return vec![] };
    rd.flatten()
        .filter(|e| {
            std::fs::read_link(e.path().join("device").join("driver"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n == "ipheth"))
                .unwrap_or(false)
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// iPhone-Hotspot per USB-Kabel aktiv (Schnittstelle da und mit Adresse, keine 169.254.x.x)?
pub fn usb_hotspot() -> bool {
    let usb = usb_interfaces();
    if usb.is_empty() {
        return false;
    }
    ipv4_addrs().iter().any(|(n, ip)| usb.contains(n) && !(ip[0] == 169 && ip[1] == 254))
}

/// Prüft alle 3 s, ob das iPhone per USB-Kabel da ist. Bei einer Änderung wird `wake()` aufgerufen.
pub fn watch_usb(usb: Arc<AtomicBool>, wake: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("netz".into()).spawn(move || loop {
        let u = usb_hotspot();
        if usb.swap(u, Ordering::Relaxed) != u {
            wake();
        }
        std::thread::sleep(Duration::from_secs(3));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uhr_laeuft_vorwaerts() {
        let a = now_ns();
        std::thread::sleep(Duration::from_millis(2));
        assert!(now_ns() > a + 1_000_000);
    }

    #[test]
    fn netzwerk_abfrage_stuerzt_nicht_ab() {
        let _ = usb_hotspot();
        assert!(ipv4_addrs().iter().all(|(n, _)| !n.is_empty()));
    }

    #[test]
    fn nur_eine_instanz() {
        let dir = std::env::temp_dir().join(format!("synqx-test-{}", std::process::id()));
        assert!(!already_running(&dir));
        // gleiche Datei nochmal sperren (anderer Dateideskriptor) → gesperrt
        assert!(already_running(&dir));
        let _ = std::fs::remove_dir_all(dir);
    }
}
