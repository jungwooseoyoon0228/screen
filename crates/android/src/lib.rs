//! Android-Spiegelung per USB für SynqX.
//!
//! Nutzt den Server von [scrcpy](https://github.com/Genymobile/scrcpy) (Apache-2.0): Er wird per ADB
//! aufs Handy geschoben und schickt Bild (H.264) und Ton (PCM, ab Android 11) zurück.
//! Die Steuerung ist abgeschaltet (`control=false`): Es wird nur gespiegelt.
//!
//! Voraussetzung am Handy: Entwickleroptionen → „USB-Debugging“ an, PC einmal bestätigen.
//! Kabellos (ab Android 11): „Kabelloses Debugging“ an, einmal per QR-Code aus der App koppeln.
//! Danach findet die App das Handy im WLAN von selbst (mDNS über ADB) und verbindet sich.
//! Die Ereignisse sind dieselben wie bei AirPlay, damit die App Bild und Ton gleich behandelt.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use airplay::lang::tr;

pub use airplay::Event;

/// Muss genau zur mitgelieferten Datei `scrcpy-server` passen
pub const SERVER_VERSION: &str = "5.0.1";
const DEVICE_JAR: &str = "/data/local/tmp/synqx-scrcpy.jar";
const CODEC_H264: u32 = 0x6832_3634;
const CODEC_RAW: u32 = 0x0072_6177;

/// Pfade zu `adb.exe` und `scrcpy-server`
#[derive(Clone, Debug)]
pub struct Tools {
    pub adb: PathBuf,
    pub server: PathBuf,
}

/// Sucht `android\adb.exe` und `android\scrcpy-server` neben der App
/// (bzw. im Projektordner bei der Entwicklerversion).
pub fn find_tools(exe_dir: &Path) -> Option<Tools> {
    let mut dirs = vec![exe_dir.join("android")];
    if let Some(root) = exe_dir.parent().and_then(|p| p.parent()) {
        dirs.push(root.join("android"));
    }
    dirs.into_iter().find_map(|d| {
        let adb = d.join(if cfg!(windows) { "adb.exe" } else { "adb" });
        let server = d.join("scrcpy-server");
        (adb.exists() && server.exists()).then_some(Tools { adb, server })
    })
}

#[derive(Clone)]
pub struct Options {
    pub tools: Tools,
    pub max_fps: u32,
    /// längste Bildseite in Pixeln (0 = volle Auflösung)
    pub max_size: u32,
}

type Emit = Arc<dyn Fn(Event) + Send + Sync>;
type Pcm = Arc<dyn Fn(Vec<i16>) + Send + Sync>;
type Log = Arc<dyn Fn(&str) + Send + Sync>;
type Clock = fn() -> u64;

/// Stand des kabellosen Koppelns (für die Anzeige in der App)
#[derive(Clone, Debug, PartialEq)]
pub enum Pairing {
    None,
    /// QR-Code-Inhalt, wird angezeigt bis das Handy gekoppelt ist
    Waiting { qr: String, until: Instant },
    Done(String),
    Failed(String),
}

struct Shared {
    stop: AtomicBool,
    pairing: Mutex<Pairing>,
    /// laufende Verbindung: Seriennummer und Sockets (zum Abbrechen)
    current: Mutex<Option<(String, Vec<TcpStream>)>>,
    /// vom Nutzer getrennt: erst nach erneutem Einstecken wieder verbinden
    skip: Mutex<Option<String>>,
}

/// Wartet im Hintergrund auf Android-Handys und spiegelt das erste, das bereit ist.
pub struct Watcher {
    shared: Arc<Shared>,
    adb: PathBuf,
    started_server: Arc<AtomicBool>,
}

impl Watcher {
    pub fn start(
        opts: Options,
        now_ns: Clock,
        on_event: impl Fn(Event) + Send + Sync + 'static,
        on_pcm: impl Fn(Vec<i16>) + Send + Sync + 'static,
        log: impl Fn(&str) + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            pairing: Mutex::new(Pairing::None),
            current: Mutex::new(None),
            skip: Mutex::new(None),
        });
        let started_server = Arc::new(AtomicBool::new(false));
        let w = Watcher { shared: shared.clone(), adb: opts.tools.adb.clone(), started_server: started_server.clone() };
        let emit: Emit = Arc::new(on_event);
        let pcm: Pcm = Arc::new(on_pcm);
        let log: Log = Arc::new(log);
        let _ = std::thread::Builder::new()
            .name("android".into())
            .spawn(move || watch(opts, now_ns, shared, started_server, emit, pcm, log));
        w
    }

    /// Kabelloses Koppeln starten: gibt den Inhalt für den QR-Code zurück.
    /// Am Handy: Entwickleroptionen → Kabelloses Debugging → „Gerät über QR-Code koppeln“.
    pub fn start_pairing(&self) -> String {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64;
        let mix = |x: u64| x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29) ^ std::process::id() as u64;
        let name = format!("SynqX-{:06x}", mix(n) & 0xff_ffff);
        let pass = format!("{:010}", mix(n ^ 0x5555) % 10_000_000_000);
        let qr = format!("WIFI:T:ADB;S:{name};P:{pass};;");
        if let Ok(mut p) = self.shared.pairing.lock() {
            *p = Pairing::Waiting { qr: qr.clone(), until: Instant::now() + Duration::from_secs(180) };
        }
        qr
    }

    pub fn cancel_pairing(&self) {
        if let Ok(mut p) = self.shared.pairing.lock() {
            *p = Pairing::None;
        }
    }

    pub fn pairing(&self) -> Pairing {
        self.shared.pairing.lock().map(|p| p.clone()).unwrap_or(Pairing::None)
    }

    /// Laufende Spiegelung beenden; dasselbe Handy erst nach erneutem Einstecken wieder verbinden.
    pub fn disconnect(&self) {
        if let Ok(cur) = self.shared.current.lock() {
            if let Some((serial, socks)) = cur.as_ref() {
                if let Ok(mut s) = self.shared.skip.lock() {
                    *s = Some(serial.clone());
                }
                for s in socks {
                    let _ = s.shutdown(Shutdown::Both);
                }
            }
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Ok(cur) = self.shared.current.lock() {
            for s in cur.iter().flat_map(|(_, socks)| socks) {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
        // Den ADB-Dienst nur beenden, wenn ihn die App selbst gestartet hat
        // (sonst könnte das Setup bei einem Update adb.exe nicht ersetzen)
        if self.started_server.load(Ordering::SeqCst) {
            let _ = adb(&self.adb).arg("kill-server").output();
        }
    }
}

fn adb(path: &Path) -> Command {
    let mut c = Command::new(path);
    c.stdin(Stdio::null());
    // eingebautes mDNS von adb einschalten (findet gekoppelte Handys im WLAN zuverlässig, ohne Bonjour)
    c.env("ADB_MDNS_OPENSCREEN", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn run(cmd: &mut Command) -> io::Result<Output> {
    let out = cmd.output()?;
    if out.status.success() {
        Ok(out)
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(io::Error::other(if msg.is_empty() { format!("Fehlercode {:?}", out.status.code()) } else { msg }))
    }
}

/// Geräteliste direkt vom ADB-Dienst (Port 5037): (Seriennummer, Zustand)
fn list_devices() -> io::Result<Vec<(String, String)>> {
    let mut s = TcpStream::connect_timeout(&"127.0.0.1:5037".parse().unwrap(), Duration::from_millis(500))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    let req = "host:devices";
    s.write_all(format!("{:04x}{req}", req.len()).as_bytes())?;
    let mut status = [0u8; 4];
    s.read_exact(&mut status)?;
    if &status != b"OKAY" {
        return Err(io::Error::other("ADB antwortet nicht"));
    }
    let mut len = [0u8; 4];
    s.read_exact(&mut len)?;
    let n = usize::from_str_radix(std::str::from_utf8(&len).unwrap_or("0"), 16).unwrap_or(0);
    let mut body = vec![0u8; n];
    s.read_exact(&mut body)?;
    Ok(parse_devices(&String::from_utf8_lossy(&body)))
}

/// QR-Code als Raster (Kantenlänge, Module zeilenweise; true = schwarz)
pub fn qr_matrix(text: &str) -> Option<(usize, Vec<bool>)> {
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let n = qr.size();
    Some((n as usize, (0..n * n).map(|i| qr.get_module(i % n, i / n)).collect()))
}

/// Ein von ADB per mDNS gefundener Dienst: (Name, Art, Adresse)
fn mdns_services(adb_path: &Path) -> Vec<(String, String, String)> {
    let Ok(out) = adb(adb_path).args(["mdns", "services"]).output() else { return vec![] };
    parse_mdns(&String::from_utf8_lossy(&out.stdout))
}

fn parse_mdns(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() == 3 && f[1].starts_with("_adb-tls-")).then(|| (f[0].to_string(), f[1].trim_end_matches('.').to_string(), f[2].to_string()))
        })
        .collect()
}

/// Kabellos: koppeln (QR-Code) und gekoppelte Handys im WLAN verbinden
fn wireless(adb_path: &Path, shared: &Shared, devices: &[(String, String)], tried: &mut Vec<(String, Instant)>, emit: &Emit, log: &Log) {
    let pairing = shared.pairing.lock().map(|p| p.clone()).unwrap_or(Pairing::None);
    let services = mdns_services(adb_path);
    if let Pairing::Waiting { qr, until } = &pairing {
        if Instant::now() > *until {
            if let Ok(mut p) = shared.pairing.lock() {
                *p = Pairing::Failed(tr("Zeit abgelaufen. Bitte nochmal koppeln.", "Timed out. Please pair again.").into());
            }
            emit(Event::Notice(None));
        } else {
            let name = qr.split("S:").nth(1).and_then(|r| r.split(';').next()).unwrap_or("");
            let pass = qr.split("P:").nth(1).and_then(|r| r.split(';').next()).unwrap_or("");
            if let Some((_, _, addr)) = services.iter().find(|(n, t, _)| n == name && t.starts_with("_adb-tls-pairing")) {
                log(&format!("Android: koppeln mit {addr}"));
                let res = run(adb(adb_path).args(["pair", addr, pass]));
                let text = match &res {
                    Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
                    Err(e) => e.to_string(),
                };
                log(&format!("Android: {}", text.trim()));
                let new = if res.is_ok() && text.to_lowercase().contains("success") {
                    Pairing::Done(tr("Gekoppelt! Das Handy verbindet sich gleich.", "Paired! The phone will connect in a moment.").into())
                } else {
                    Pairing::Failed(tr("Koppeln fehlgeschlagen. Bitte nochmal versuchen.", "Pairing failed. Please try again.").into())
                };
                if let Ok(mut p) = shared.pairing.lock() {
                    *p = new;
                }
                emit(Event::Notice(None));
            }
        }
    }
    // gekoppelte Handys, die ADB per mDNS sieht, aber noch nicht verbunden sind
    tried.retain(|(_, t)| t.elapsed() < Duration::from_secs(30));
    for (name, kind, addr) in &services {
        if !kind.starts_with("_adb-tls-connect") {
            continue;
        }
        let connected = devices.iter().any(|(d, _)| d == addr || d.starts_with(name.as_str()));
        if connected || tried.iter().any(|(a, _)| a == addr) {
            continue;
        }
        tried.push((addr.clone(), Instant::now()));
        if let Ok(o) = adb(adb_path).args(["connect", addr]).output() {
            let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if text.contains("connected") && !text.contains("cannot") && !text.contains("failed") {
                log(&format!("Android kabellos: {text}"));
            }
        }
    }
}

fn parse_devices(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.to_string(), it.next()?.to_string()))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn watch(opts: Options, now_ns: Clock, shared: Arc<Shared>, started: Arc<AtomicBool>, emit: Emit, pcm: Pcm, log: Log) {
    // ADB-Dienst starten (läuft er schon, z. B. von Android Studio, wird er mitbenutzt)
    if let Err(e) = start_server(&opts.tools.adb, &started) {
        log(&format!("Android: ADB startet nicht ({e})"));
        return;
    }
    log("Android: ADB bereit");
    // ADB-Dienst verschwunden (z. B. „adb kill-server“ eines anderen Programms): neu starten, mit Wartezeit
    let mut adb_down = 0u32;
    let mut adb_retry = Instant::now();
    let mut notice: Option<String> = None;
    // Fehlversuche je Gerät: (Anzahl, nächster Versuch)
    let mut fails: Vec<(String, u32, Instant)> = vec![];
    let mut tried: Vec<(String, Instant)> = vec![];
    let mut tick = 0u32;
    while !shared.stop.load(Ordering::SeqCst) {
        let mut devices = match list_devices() {
            Ok(d) => {
                if adb_down > 0 {
                    log("Android: ADB wieder da");
                }
                adb_down = 0;
                d
            }
            Err(e) => {
                // selbst starten (nicht nebenbei durch ein anderes adb-Kommando), damit ihn die App beim
                // Beenden wieder stoppt und ein Update adb.exe ersetzen kann
                if shared.stop.load(Ordering::SeqCst) {
                    break; // App wird beendet (stoppt den Dienst gerade selbst)
                }
                if Instant::now() >= adb_retry {
                    adb_down += 1;
                    adb_retry = Instant::now() + retry_delay(adb_down);
                    log(&format!("Android: ADB antwortet nicht ({e}), starte neu (Versuch {adb_down})"));
                    if let Err(e) = start_server(&opts.tools.adb, &started) {
                        log(&format!("Android: ADB startet nicht ({e})"));
                    }
                }
                std::thread::sleep(Duration::from_millis(1500));
                continue;
            }
        };
        // kabellos: beim Koppeln jede Runde, sonst alle 4,5 s nach gekoppelten Handys schauen
        tick = tick.wrapping_add(1);
        let pairing = matches!(shared.pairing.lock().as_deref(), Ok(Pairing::Waiting { .. }));
        if pairing || tick % 3 == 1 {
            wireless(&opts.tools.adb, &shared, &devices, &mut tried, &emit, &log);
            devices = list_devices().unwrap_or(devices);
        }
        // vom Nutzer getrennt und inzwischen ausgesteckt → wieder erlauben
        if let Ok(mut skip) = shared.skip.lock() {
            if skip.as_ref().is_some_and(|s| !devices.iter().any(|(d, _)| d == s)) {
                *skip = None;
            }
        }
        // ausgesteckt (oder ADB neu gestartet): Fehlversuche vergessen, beim Wiederkommen gleich verbinden
        fails.retain(|(s, _, _)| devices.iter().any(|(d, _)| d == s));
        let now_notice = if devices.iter().any(|(_, st)| st == "unauthorized") {
            Some(tr("Android-Handy gefunden: Auf dem Handy „USB-Debugging zulassen“ bestätigen", "Android phone found: confirm “Allow USB debugging” on the phone").to_string())
        } else if fails.iter().any(|(_, n, _)| *n >= NOTICE_AFTER) {
            // bleibt stehen, solange das Handy dran ist und es nicht klappt (es wird weiter versucht)
            Some(tr("Android: Spiegeln klappt nicht. Handy entsperren und neu einstecken", "Android: mirroring failed. Unlock the phone and plug it in again").to_string())
        } else {
            None
        };
        if now_notice != notice {
            notice = now_notice.clone();
            emit(Event::Notice(now_notice));
        }
        let skip = shared.skip.lock().ok().and_then(|s| s.clone());
        let ready = devices.iter().find(|(d, st)| {
            st == "device" && skip.as_deref() != Some(d.as_str()) && !fails.iter().any(|(s, _, t)| s == d && Instant::now() < *t)
        });
        if let Some((serial, _)) = ready.cloned() {
            log(&format!("Android: verbinde mit {serial}"));
            match session(&opts, now_ns, &serial, &shared, &emit, &pcm, &log) {
                Ok(()) => {
                    log("Android: Verbindung beendet");
                    fails.retain(|(s, _, _)| *s != serial);
                }
                Err(e) => {
                    let n = fails.iter().find(|(s, _, _)| *s == serial).map(|f| f.1).unwrap_or(0) + 1;
                    let wait = retry_delay(n);
                    log(&format!("Android: {e} (Versuch {n}, nächster in {} s)", wait.as_secs()));
                    fails.retain(|(s, _, _)| *s != serial);
                    fails.push((serial.clone(), n, Instant::now() + wait));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
}

/// Ab so vielen Fehlversuchen in Folge gibt es einen Hinweis auf dem Warte-Bildschirm
const NOTICE_AFTER: u32 = 3;

/// Wartezeit nach dem n-ten Fehlversuch (n ab 1): 3 s, 6 s, 12 s, 24 s, dann alle 30 s.
/// Es wird weiter versucht (z. B. bis das Handy entsperrt ist), aber ohne Dauerlast.
fn retry_delay(n: u32) -> Duration {
    let secs = 3u64.saturating_mul(1u64 << n.saturating_sub(1).min(16));
    Duration::from_secs(secs.min(30))
}

/// `adb start-server`; merkt sich, ob die App den Dienst selbst gestartet hat (dann beim Beenden stoppen)
fn start_server(adb_path: &Path, started: &AtomicBool) -> io::Result<()> {
    let out = run(adb(adb_path).arg("start-server"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if text.contains("started successfully") {
        started.store(true, Ordering::SeqCst);
    }
    Ok(())
}

fn read_u32(s: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    s.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

/// Eine Spiegel-Sitzung. Ok = sauber beendet (getrennt/ausgesteckt), Err = kam nicht zustande.
#[allow(clippy::too_many_arguments)]
fn session(opts: &Options, now_ns: Clock, serial: &str, shared: &Shared, emit: &Emit, pcm: &Pcm, log: &Log) -> io::Result<()> {
    let tools = &opts.tools;
    run(adb(&tools.adb).args(["-s", serial, "push"]).arg(&tools.server).arg(DEVICE_JAR))?;
    let scid = (now_ns() as u32 ^ std::process::id().rotate_left(16)) & 0x7fff_ffff;
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let tunnel = format!("tcp:{port}");
    run(adb(&tools.adb).args(["-s", serial, "forward", &tunnel, &format!("localabstract:scrcpy_{scid:08x}")]))?;
    let mut child = ServerProcess(
        adb(&tools.adb)
            .args(["-s", serial, "shell"])
            .arg(format!("CLASSPATH={DEVICE_JAR}"))
            .args(["app_process", "/", "com.genymobile.scrcpy.Server", SERVER_VERSION])
            .arg(format!("scid={scid:08x}"))
            .args(["log_level=info", "tunnel_forward=true", "control=false", "video_codec=h264", "audio_codec=raw"])
            .arg(format!("max_fps={}", opts.max_fps))
            .arg(format!("max_size={}", opts.max_size))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?,
    );
    for pipe in [child.0.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.0.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>)]
        .into_iter()
        .flatten()
    {
        let log = log.clone();
        let _ = std::thread::Builder::new().name("android-log".into()).spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    log(&format!("[scrcpy] {}", line.trim()));
                }
            }
        });
    }
    let pretty = pretty_name(&tools.adb, serial);
    let mut shown = false;
    let result = stream(now_ns, serial, port, shared, emit, pcm, &mut child, pretty, &mut shown);
    if let Ok(mut cur) = shared.current.lock() {
        *cur = None;
    }
    drop(child);
    let _ = adb(&tools.adb).args(["-s", serial, "forward", "--remove", &tunnel]).output();
    // Die App hat das Handy schon angezeigt: immer abmelden, auch nach einem Fehler mitten im Strom
    // (sonst bliebe sie mit stehendem Bild „verbunden“)
    if shown {
        emit(Event::Disconnected);
    }
    result
}

/// Verkaufsname des Handys (z. B. „Xiaomi 14“ statt „23127PN0CG“), sonst Hersteller + Modell
fn pretty_name(adb_path: &Path, serial: &str) -> Option<String> {
    let out = adb(adb_path)
        .args(["-s", serial, "shell", "getprop ro.product.marketname; getprop ro.product.vendor.marketname; getprop ro.config.marketing_name; getprop ro.product.manufacturer; getprop ro.product.model"])
        .output()
        .ok()?;
    pick_name(&String::from_utf8_lossy(&out.stdout))
}

fn pick_name(text: &str) -> Option<String> {
    let l: Vec<&str> = text.lines().map(|s| s.trim()).collect();
    let get = |i: usize| l.get(i).copied().filter(|s| !s.is_empty());
    if let Some(n) = get(0).or(get(1)).or(get(2)) {
        return Some(n.to_string());
    }
    let model = get(4)?;
    match get(3) {
        Some(m) if !model.to_lowercase().starts_with(&m.to_lowercase()) => {
            let mut c = m.chars();
            let m = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
            Some(format!("{m} {model}"))
        }
        _ => Some(model.to_string()),
    }
}

/// beendet den Server-Prozess auf jeden Fall
struct ServerProcess(Child);
impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Sockets öffnen und Bild/Ton lesen. `shown` = die App bekam das Handy schon angezeigt (Client gemeldet).
/// Ok = getrennt/ausgesteckt, Err = kam nicht zustande oder kaputter Datenstrom.
#[allow(clippy::too_many_arguments)]
fn stream(
    now_ns: Clock,
    serial: &str,
    port: u16,
    shared: &Shared,
    emit: &Emit,
    pcm: &Pcm,
    child: &mut ServerProcess,
    pretty: Option<String>,
    shown: &mut bool,
) -> io::Result<()> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    // Der Server braucht kurz zum Starten: bis zu 10 s lang versuchen
    let mut video = None;
    for _ in 0..100 {
        if shared.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        if let Ok(Some(st)) = child.0.try_wait() {
            return Err(io::Error::other(format!("scrcpy-Server beendet ({st})")));
        }
        if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
            // Erstes Byte vom Handy: Server läuft wirklich (sonst nimmt nur ADB die Verbindung an)
            let mut dummy = [0u8; 1];
            if s.read_exact(&mut dummy).is_ok() {
                video = Some(s);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut video = video.ok_or_else(|| io::Error::other("scrcpy-Server meldet sich nicht"))?;
    let audio = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok();
    let _ = video.set_nodelay(true);
    if let Ok(mut cur) = shared.current.lock() {
        let mut socks: Vec<TcpStream> = video.try_clone().into_iter().collect();
        socks.extend(audio.as_ref().and_then(|a| a.try_clone().ok()));
        *cur = Some((serial.to_string(), socks));
    }
    let mut meta = [0u8; 64];
    video.set_read_timeout(Some(Duration::from_secs(10)))?;
    video.read_exact(&mut meta)?;
    let name = String::from_utf8_lossy(&meta).trim_end_matches('\0').trim().to_string();
    let codec = read_u32(&mut video)?;
    if codec != CODEC_H264 {
        return Err(io::Error::other(format!("Handy liefert kein H.264-Bild (Code {codec:#x})")));
    }
    video.set_read_timeout(None)?;
    emit(Event::Client {
        model: "Android".into(),
        name: pretty.unwrap_or(if name.is_empty() { tr("Android-Handy", "Android phone").into() } else { name }),
        device_id: serial.to_string(),
    });
    *shown = true;

    if let Some(a) = audio {
        let pcm = pcm.clone();
        let _ = std::thread::Builder::new().name("android-ton".into()).spawn(move || audio_loop(a, pcm));
    }

    let mut started = false;
    let mut config: Option<Vec<u8>> = None;
    let mut header = [0u8; 12];
    loop {
        if video.read_exact(&mut header).is_err() {
            return Ok(()); // getrennt, ausgesteckt oder Server beendet
        }
        if header[0] & 0x80 != 0 {
            // neue Aufnahme-Sitzung (z. B. Handy gedreht): Bildgröße
            let w = u32::from_be_bytes(header[4..8].try_into().unwrap());
            let h = u32::from_be_bytes(header[8..12].try_into().unwrap());
            if !started {
                started = true;
                emit(Event::Connected);
                emit(Event::Codec { h265: false, width: w.min(u16::MAX as u32) as u16, height: h.min(u16::MAX as u32) as u16 });
            }
            continue;
        }
        let pts_flags = u64::from_be_bytes(header[0..8].try_into().unwrap());
        let size = u32::from_be_bytes(header[8..12].try_into().unwrap()) as usize;
        if size > 32 << 20 {
            return Err(io::Error::other("ungültiges Paket vom Handy"));
        }
        let mut data = vec![0u8; size];
        if video.read_exact(&mut data).is_err() {
            return Ok(());
        }
        if pts_flags & (1 << 62) != 0 {
            config = Some(data); // SPS/PPS: vor das nächste Bild setzen
            continue;
        }
        if let Some(mut c) = config.take() {
            c.extend_from_slice(&data);
            data = c;
        }
        let pts_us = pts_flags & ((1 << 61) - 1);
        emit(Event::Video { arrival_ns: now_ns(), remote_ns: pts_us * 1000 + 1, data });
    }
}

/// Ton: PCM 48 kHz Stereo → 44,1 kHz (Format der Wiedergabe)
fn audio_loop(mut s: TcpStream, pcm: Pcm) {
    let Ok(codec) = read_u32(&mut s) else { return };
    if codec != CODEC_RAW {
        return; // 0 = Ton nicht möglich (Android unter 11)
    }
    let mut rs = Resampler::default();
    let mut header = [0u8; 12];
    loop {
        if s.read_exact(&mut header).is_err() {
            return;
        }
        let size = u32::from_be_bytes(header[8..12].try_into().unwrap()) as usize;
        if size > 4 << 20 {
            return;
        }
        let mut data = vec![0u8; size];
        if s.read_exact(&mut data).is_err() {
            return;
        }
        if u64::from_be_bytes(header[0..8].try_into().unwrap()) & (1 << 62) != 0 {
            continue;
        }
        let samples: Vec<i16> = data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let out = rs.process(&samples);
        if !out.is_empty() {
            pcm(out);
        }
    }
}

/// Lineares Umrechnen 48 kHz → 44,1 kHz (Stereo, verschachtelt)
#[derive(Default)]
struct Resampler {
    pos: f64,
    prev: [i16; 2],
}

impl Resampler {
    const STEP: f64 = 48_000.0 / 44_100.0;

    fn process(&mut self, input: &[i16]) -> Vec<i16> {
        let frames = input.len() / 2;
        if frames == 0 {
            return vec![];
        }
        // Bild 0 = letztes Bild des vorigen Pakets, danach die neuen
        let at = |i: usize, c: usize| -> f64 { if i == 0 { self.prev[c] as f64 } else { input[(i - 1) * 2 + c] as f64 } };
        let n = frames + 1;
        let mut out = Vec::with_capacity((frames as f64 / Self::STEP) as usize * 2 + 4);
        while self.pos + 1.0 < n as f64 {
            let i = self.pos as usize;
            let t = self.pos - i as f64;
            for c in 0..2 {
                out.push((at(i, c) * (1.0 - t) + at(i + 1, c) * t).round() as i16);
            }
            self.pos += Self::STEP;
        }
        self.pos -= (n - 1) as f64;
        self.prev = [input[(frames - 1) * 2], input[(frames - 1) * 2 + 1]];
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handyname() {
        assert_eq!(pick_name("Xiaomi 14\n\n\nXiaomi\n23127PN0CG\n").as_deref(), Some("Xiaomi 14"));
        assert_eq!(pick_name("\n\n\nsamsung\nSM-S918B\n").as_deref(), Some("Samsung SM-S918B"));
        assert_eq!(pick_name("\n\n\nGoogle\nPixel 8\n").as_deref(), Some("Google Pixel 8"));
        assert_eq!(pick_name("\n\n\nOnePlus\nOnePlus 12\n").as_deref(), Some("OnePlus 12"));
        assert_eq!(pick_name(""), None);
    }

    #[test]
    fn geraete_liste() {
        let d = parse_devices("R58M123\tdevice\nemulator-5554\tunauthorized\n");
        assert_eq!(d, vec![("R58M123".into(), "device".into()), ("emulator-5554".into(), "unauthorized".into())]);
    }

    #[test]
    fn mdns_liste() {
        let t = "List of discovered mdns services\nadb-R58M1-AbCd\t_adb-tls-connect._tcp\t192.168.2.50:37099\nSynqX-1a2b3c\t_adb-tls-pairing._tcp.\t192.168.2.50:41234\n";
        let m = parse_mdns(t);
        assert_eq!(m.len(), 2);
        assert_eq!(m[1], ("SynqX-1a2b3c".into(), "_adb-tls-pairing._tcp".into(), "192.168.2.50:41234".into()));
    }

    #[test]
    fn wartezeit_nach_fehlversuch() {
        let w: Vec<u64> = (1..=7).map(|n| retry_delay(n).as_secs()).collect();
        assert_eq!(w, vec![3, 6, 12, 24, 30, 30, 30]);
        assert_eq!(retry_delay(u32::MAX).as_secs(), 30);
    }

    #[test]
    fn umrechnen() {
        let mut r = Resampler::default();
        let mut total = 0;
        for _ in 0..100 {
            let input = vec![1000i16; 960 * 2]; // 20 ms bei 48 kHz
            total += r.process(&input).len() / 2;
        }
        // 2 s → 88 200 Bilder bei 44,1 kHz (±1)
        assert!((total as i64 - 88_200).abs() <= 2, "{total}");
    }
}
