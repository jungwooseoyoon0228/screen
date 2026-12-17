//! AirPlay-Empfang (WLAN) für SynqX.
//!
//! Startet das Hilfsprogramm `airplay-bridge.exe` (UxPlay-Protokollkern, siehe `bridge/`)
//! und liest dessen Nachrichten von stdout. Bild und Ereignisse gehen an `on_event`,
//! Ton (PCM) direkt an `on_pcm`, damit er nicht auf die Oberfläche warten muss.

use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Options {
    pub bridge: PathBuf,
    pub name: String,
    pub data_dir: PathBuf,
    pub pin: bool,
    pub size: (u32, u32),
    pub fps: u32,
    /// dem iPhone H.265 anbieten (nur wenn der PC es dekodieren kann)
    pub h265: bool,
    /// ausführliches Protokoll
    pub debug: bool,
    /// Zusätzliche Ordner für DLLs (z. B. C:\msys64\ucrt64\bin)
    pub dll_dirs: Vec<PathBuf>,
}

#[derive(Debug)]
pub enum Event {
    Ready(String),
    Client { model: String, name: String, device_id: String },
    Codec { h265: bool, width: u16, height: u16 },
    /// arrival_ns: Ankunft (QueryPerformanceCounter in ns), remote_ns: Aufnahmezeit am iPhone
    Video { arrival_ns: u64, remote_ns: u64, data: Vec<u8> },
    /// iPhone-Lautstärke 0..1
    Volume(f32),
    Connected,
    Disconnected,
    Pin(String),
    Reset,
    /// Hilfsprogramm beendet (Text = Grund)
    Exited(String),
    /// Hinweis für den Warte-Bildschirm (Android: z. B. „USB-Debugging bestätigen“), None = keiner
    Notice(Option<String>),
    /// Verbindung stockt: seit einigen Sekunden keine Rückmeldung vom iPhone (true) bzw. wieder da (false)
    Stall(bool),
    /// Das iPhone will H.265 schicken, der Dienst bietet es aber nicht an (z. B. per USB-Kabel ab iOS 27)
    NeedH265,
}

pub struct Bridge {
    child: Arc<Mutex<Child>>,
    _stdin: Option<ChildStdin>,
    watch: Arc<Watch>,
}

/// Lebenszeichen des Hilfsprogramms (Nachricht 13, alle 2 s aus seiner Hauptschleife)
#[derive(Default)]
struct Watch {
    /// Anzahl empfangener Lebenszeichen (0 = ältere Version ohne Lebenszeichen: nicht überwachen)
    beats: AtomicU32,
    /// Bridge wurde verworfen: Wächter beenden
    stop: AtomicBool,
    /// Wächter hat das hängende Hilfsprogramm beendet
    hung: AtomicBool,
}

/// So lange ohne Lebenszeichen gilt das Hilfsprogramm als hängend (in Sekunden-Takten des Wächters)
pub const HANG_SECS: u32 = 30;

/// Zählt Sekunden ohne neues Lebenszeichen. Gezählt wird in Takten statt mit der Uhr,
/// damit Standby/Ruhezustand (Uhr springt) keinen falschen Alarm auslöst.
#[derive(Debug, Default)]
struct Liveness {
    last: u32,
    quiet: u32,
}

impl Liveness {
    /// Ein Takt (ca. 1 s) mit dem aktuellen Zählerstand. true = hängt.
    fn tick(&mut self, beats: u32) -> bool {
        if beats == 0 {
            return false; // noch nie ein Lebenszeichen: ältere Version oder startet gerade
        }
        if beats != self.last {
            self.last = beats;
            self.quiet = 0;
            return false;
        }
        self.quiet += 1;
        self.quiet >= HANG_SECS
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.watch.stop.store(true, Ordering::SeqCst);
        // stdin schließen → Hilfsprogramm beendet sich sauber; sonst hart beenden
        self._stdin.take();
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..20 {
            if let Ok(Some(_)) = child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Bridge {
    pub fn start<E, P>(opts: &Options, log: Option<std::fs::File>, on_event: E, on_pcm: P) -> io::Result<Self>
    where
        E: Fn(Event) + Send + 'static,
        P: Fn(Vec<i16>) + Send + 'static,
    {
        let mut cmd = Command::new(&opts.bridge);
        // Name zusätzlich als UTF-8-Hex: Windows übergibt Befehlszeilen an C-Programme in der
        // ANSI-Codepage, Umlaute würden sonst in der AirPlay-Liste falsch erscheinen.
        let hex: String = opts.name.bytes().map(|b| format!("{b:02x}")).collect();
        cmd.arg("--name")
            .arg(&opts.name)
            .arg("--name-hex")
            .arg(hex)
            .arg("--data")
            .arg(&opts.data_dir)
            .arg("--size")
            .arg(format!("{}x{}", opts.size.0, opts.size.1))
            .arg("--fps")
            .arg(opts.fps.to_string());
        if opts.pin {
            cmd.arg("--pin");
        }
        if opts.h265 {
            cmd.arg("--h265");
        }
        if opts.debug {
            cmd.arg("--debug");
        }
        if !opts.dll_dirs.is_empty() {
            let mut paths: Vec<PathBuf> = opts.dll_dirs.clone();
            if let Some(p) = std::env::var_os("PATH") {
                paths.extend(std::env::split_paths(&p));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
        match log {
            Some(f) => cmd.stderr(Stdio::from(f)),
            None => cmd.stderr(Stdio::null()),
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take();
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("keine Ausgabe vom Hilfsprogramm"));
        };
        let child = Arc::new(Mutex::new(child));
        let watch: Arc<Watch> = Default::default();
        let w = watch.clone();
        let reader = std::thread::Builder::new().name("airplay".into()).spawn(move || {
            let result = read_loop(stdout, &on_event, &on_pcm, &w.beats);
            // vom Wächter beendet: der Abbruch kann auch mitten in einer Nachricht kommen (dann Err)
            let reason = match result {
                _ if w.hung.load(Ordering::SeqCst) => format!("hängt (seit {HANG_SECS} s keine Lebenszeichen), beendet"),
                Ok(()) => "beendet".to_string(),
                Err(e) => e.to_string(),
            };
            on_event(Event::Exited(reason));
        });
        // Bridge erst jetzt bauen: schlägt der Thread-Start fehl, beendet Drop das Hilfsprogramm
        let bridge = Self { child: child.clone(), _stdin: stdin, watch: watch.clone() };
        reader?;
        // Wächter: hängt das Hilfsprogramm (lebt, schickt aber keine Lebenszeichen mehr), wird es beendet.
        // Der Lese-Thread meldet dann Exited, und die App startet den Dienst neu.
        std::thread::Builder::new().name("airplay-waechter".into()).spawn(move || {
            let mut live = Liveness::default();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if watch.stop.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(mut c) = child.lock() else { return };
                if !matches!(c.try_wait(), Ok(None)) {
                    return; // schon beendet
                }
                if live.tick(watch.beats.load(Ordering::SeqCst)) {
                    watch.hung.store(true, Ordering::SeqCst);
                    let _ = c.kill();
                    return;
                }
            }
        })?;
        Ok(bridge)
    }
}

fn read_loop<R: Read>(r: R, on_event: &dyn Fn(Event), on_pcm: &dyn Fn(Vec<i16>), beats: &AtomicU32) -> io::Result<()> {
    let mut r = BufReader::with_capacity(1 << 20, r);
    let mut hdr = [0u8; 5];
    loop {
        if let Err(e) = r.read_exact(&mut hdr) {
            if e.kind() == io::ErrorKind::UnexpectedEof {
                return Ok(());
            }
            return Err(e);
        }
        let len = u32::from_le_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
        if len > 64 << 20 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Nachricht zu groß"));
        }
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf)?;
        match hdr[0] {
            1 => {
                let mut parts = buf.split(|b| *b == 0).map(|s| String::from_utf8_lossy(s).into_owned());
                let model = parts.next().unwrap_or_default();
                let name = parts.next().unwrap_or_default();
                let device_id = parts.next().unwrap_or_default();
                on_event(Event::Client { model, name, device_id });
            }
            2 if len >= 5 => on_event(Event::Codec {
                h265: buf[0] != 0,
                width: u16::from_le_bytes([buf[1], buf[2]]),
                height: u16::from_le_bytes([buf[3], buf[4]]),
            }),
            3 if len >= 16 => {
                let t = u64::from_le_bytes(buf[..8].try_into().unwrap());
                let r = u64::from_le_bytes(buf[8..16].try_into().unwrap());
                buf.drain(..16);
                on_event(Event::Video { arrival_ns: t, remote_ns: r, data: buf });
            }
            4 => {
                let pcm = buf.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
                on_pcm(pcm);
            }
            5 if len >= 4 => on_event(Event::Volume(f32::from_le_bytes(buf[..4].try_into().unwrap()))),
            6 => on_event(Event::Connected),
            7 => on_event(Event::Disconnected),
            8 => on_event(Event::Pin(String::from_utf8_lossy(&buf).into_owned())),
            9 => on_event(Event::Reset),
            10 => on_event(Event::Ready(String::from_utf8_lossy(&buf).into_owned())),
            11 if len >= 1 => on_event(Event::Stall(buf[0] != 0)),
            12 => on_event(Event::NeedH265),
            // Lebenszeichen (nur für den Wächter, kein Ereignis); nie 0 werden lassen
            13 => {
                let _ = beats.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |b| Some(b.wrapping_add(1).max(1)));
            }
            _ => {}
        }
    }
}

/// Neustarts des AirPlay-Dienstes nach einem Absturz: wachsende Wartezeit (2, 4, 8, 16, 30 s),
/// zurückgesetzt, sobald der Dienst eine Weile stabil lief. So entsteht keine schnelle Schleife,
/// wenn der Dienst sofort wieder abstürzt, und im Hintergrund wird trotzdem weiter versucht.
#[derive(Debug, Default)]
pub struct Restarts {
    /// Fehlschläge in Folge
    fails: u32,
    /// Start des laufenden Dienstes
    since: Option<Instant>,
}

impl Restarts {
    /// So lange muss der Dienst laufen, damit der Zähler wieder bei null beginnt
    pub const STABLE: Duration = Duration::from_secs(60);
    /// Ab so vielen Fehlschlägen in Folge gibt es einen Hinweis auf dem Warte-Bildschirm
    pub const NOTICE_AFTER: u32 = 3;

    /// Dienst wurde gestartet
    pub fn started(&mut self, now: Instant) {
        self.since = Some(now);
    }

    /// Dienst abgestürzt oder Start fehlgeschlagen: Wartezeit bis zum nächsten Versuch
    pub fn failed(&mut self, now: Instant) -> Duration {
        if self.since.take().is_some_and(|t| now.saturating_duration_since(t) >= Self::STABLE) {
            self.fails = 0;
        }
        self.fails = self.fails.saturating_add(1);
        backoff(self.fails)
    }

    /// Fehlschläge in Folge
    pub fn fails(&self) -> u32 {
        self.fails
    }

    /// Hinweis für den Warte-Bildschirm, solange es wiederholt nicht klappt
    pub fn notice(&self) -> Option<&'static str> {
        (self.fails >= Self::NOTICE_AFTER).then(|| {
            lang::tr(
                "Der AirPlay-Dienst stürzt wiederholt ab und wird im Hintergrund neu gestartet.\nHilft das nicht: PC neu starten oder SynqX neu installieren.",
                "The AirPlay service keeps crashing and is restarted in the background.\nIf this persists, restart the PC or reinstall SynqX.",
            )
        })
    }
}

/// Wartezeit vor dem n-ten Versuch (n ab 1): 2 s, 4 s, 8 s, 16 s, dann höchstens 30 s
pub fn backoff(n: u32) -> Duration {
    let secs = 2u64.saturating_mul(1u64 << n.saturating_sub(1).min(16));
    Duration::from_secs(secs.min(30))
}

/// Sucht `airplay-bridge(.exe)`: neben der App, oder im Projektordner `bridge/build`
/// (Linux: `bridge/build-unix` aus `paket/unix-bauen.sh`).
pub fn find_bridge(exe_dir: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "airplay-bridge.exe" } else { "airplay-bridge" };
    let mut candidates = vec![exe_dir.join(name)];
    // target/release/SynqX.exe → Projektordner ist zwei Ebenen höher
    if let Some(root) = exe_dir.parent().and_then(|p| p.parent()) {
        if !cfg!(windows) {
            candidates.push(root.join("bridge").join("build-unix").join(name));
        }
        candidates.push(root.join("bridge").join("build").join(name));
    }
    candidates.into_iter().find(|p| p.exists())
}

/// Sprache der Oberfläche (Deutsch, Englisch oder Koreanisch), für alle Teile der App
pub mod lang {
    use std::sync::atomic::{AtomicU8, Ordering};

    /// Unterstützte Sprachen
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
    pub enum Lang {
        #[default]
        De = 0,
        En = 1,
        Ko = 2,
    }

    static LANG: AtomicU8 = AtomicU8::new(Lang::De as u8);

    pub fn set_lang(l: Lang) {
        LANG.store(l as u8, Ordering::Relaxed);
    }

    /// Nur Deutsch/Englisch umschalten (alte Aufrufstelle)
    pub fn set_english(on: bool) {
        set_lang(if on { Lang::En } else { Lang::De });
    }

    pub fn lang() -> Lang {
        match LANG.load(Ordering::Relaxed) {
            1 => Lang::En,
            2 => Lang::Ko,
            _ => Lang::De,
        }
    }

    pub fn english() -> bool {
        lang() == Lang::En
    }

    pub fn korean() -> bool {
        lang() == Lang::Ko
    }

    /// Text in der eingestellten Sprache: Deutsch/Englisch direkt, Koreanisch über die Tabelle
    /// (Schlüssel ist der englische Text).
    pub fn tr(de: &'static str, en: &'static str) -> &'static str {
        match lang() {
            Lang::De => de,
            Lang::En => en,
            Lang::Ko => ko_text(en).unwrap_or(en),
        }
    }

    /// Text in drei Sprachen – für Texte, die es bisher nur auf Deutsch/Englisch gab.
    pub fn tr3(de: &'static str, en: &'static str, ko: &'static str) -> &'static str {
        match lang() {
            Lang::De => de,
            Lang::En => en,
            Lang::Ko => ko,
        }
    }

    /// Locale-Kennung für Schriftlayout (DirectWrite)
    pub fn locale() -> &'static str {
        match lang() {
            Lang::De => "de-de",
            Lang::En => "en-us",
            Lang::Ko => "ko-kr",
        }
    }

    /// Koreanische Fassung zu einem englischen Text; None = nicht übersetzt
    fn ko_text(en: &str) -> Option<&'static str> {
        Some(match en {
            " (hidden in presentation mode)" => " (프레젠테이션 모드에서는 숨김)",
            "! Firewall rule missing – please reinstall SynqX" => "! 방화벽 허용이 없습니다 – SynqX를 다시 설치해 주세요",
            "1  Network set to “Private”" => "1  네트워크를 ‘개인’으로",
            "1  Same network" => "1  같은 네트워크",
            "2  Allow in the firewall" => "2  방화벽에서 허용",
            "2  Firewall" => "2  방화벽",
            "3  Connect on the iPhone" => "3  iPhone에서 연결",
            "AirPlay service (airplay-bridge) not found.\nPlease reinstall." => "AirPlay 서비스(airplay-bridge)를 찾을 수 없습니다.\n다시 설치해 주세요.",
            "AirPlay service (airplay-bridge.exe) not found.\nPlease reinstall." => "AirPlay 서비스(airplay-bridge.exe)를 찾을 수 없습니다.\n다시 설치해 주세요.",
            "AirPlay service does not start:" => "AirPlay 서비스가 시작되지 않습니다:",
            "Always on top" => "항상 위에",
            "Always on top on / off" => "항상 위에 켜기 / 끄기",
            "Always on top: off" => "항상 위에: 끔",
            "Always on top: on" => "항상 위에: 켬",
            "Android phone" => "Android 휴대폰",
            "Android phone found: confirm “Allow USB debugging” on the phone" => "Android 휴대폰을 찾았습니다. 휴대폰에서 ‘USB 디버깅 허용’을 확인하세요",
            "Android tools missing (adb). Please reinstall" => "Android 도구(adb)가 없습니다. 다시 설치해 주세요",
            "Android wireless" => "Android 무선",
            "Android: mirroring failed. Unlock the phone and plug it in again" => "Android: 화면 미러링에 실패했습니다. 휴대폰 잠금을 해제하고 다시 연결하세요",
            "Android: plug in via USB or pair wirelessly in Settings." => "Android: USB로 연결하거나 설정에서 무선으로 페어링하세요.",
            "Back" => "뒤로",
            "Behavior" => "동작",
            "Bigger / smaller" => "크게 / 작게",
            "Case color" => "케이스 색상",
            "Check for updates" => "업데이트 확인",
            "Checking …" => "확인 중 …",
            "Collapse bar" => "도구 막대 접기",
            "Connections" => "연결",
            "Create error report …" => "오류 보고서 만들기 …",
            "Ctrl" => "Ctrl",
            "Ctrl + ," => "Ctrl + ,",
            "Ctrl + 0" => "Ctrl + 0",
            "Ctrl + F" => "Ctrl + F",
            "Ctrl + I" => "Ctrl + I",
            "Ctrl + T" => "Ctrl + T",
            "Ctrl + Wheel" => "Ctrl + 마우스 휠",
            "Delete" => "Delete",
            "Device" => "기기",
            "Disconnect" => "연결 끊기",
            "Done" => "완료",
            "Done: PIN will be asked again on next connection" => "완료: 다음 연결 때 다시 PIN을 묻습니다",
            "Double-click" => "더블클릭",
            "End" => "End",
            "Enter this PIN on the iPhone" => "iPhone에 이 PIN을 입력하세요",
            "Error report failed:" => "오류 보고서 만들기 실패:",
            "Error report saved to the desktop" => "오류 보고서를 바탕 화면에 저장했습니다",
            "Exit full screen (Esc)" => "전체 화면 종료 (Esc)",
            "Exit full screen / presentation / menu" => "전체 화면 / 프레젠테이션 / 메뉴 나가기",
            "Exit mini mode" => "미니 모드 나가기",
            "Exit pres." => "종료",
            "Exit presentation" => "프레젠테이션 종료",
            "Expand bar" => "도구 막대 펼치기",
            "F11 · Double-click" => "F11 · 더블클릭",
            "Fit to screen" => "화면에 맞추기",
            "Forget paired iPhones" => "페어링된 iPhone 삭제",
            "Frame:" => "프레임:",
            "Full screen" => "전체 화면",
            "Full screen (F11)" => "전체 화면 (F11)",
            "H.265 cannot be played on this computer" => "이 컴퓨터에서는 H.265를 재생할 수 없습니다",
            "H.265 does not work here" => "여기서는 H.265를 사용할 수 없습니다",
            "H.265 needs the HEVC Video Extensions from the Microsoft Store" => "H.265를 쓰려면 Microsoft Store의 ‘HEVC 비디오 확장’이 필요합니다",
            "Help" => "도움말",
            "Home" => "Home",
            "If a firewall is active (e.g. ufw or firewalld), AirPlay needs ports 5353/UDP (discovery), 7000–7100/TCP and UDP.\n\nExample ufw:\nsudo ufw allow 5353/udp\nsudo ufw allow 7000:7100/tcp\nsudo ufw allow 7000:7100/udp" => "방화벽(예: ufw 또는 firewalld)이 활성화되어 있으면 AirPlay에 다음 포트가 필요합니다: 5353/UDP(기기 검색), 7000–7100/TCP 및 UDP.\n\nufw 예:\nsudo ufw allow 5353/udp\nsudo ufw allow 7000:7100/tcp\nsudo ufw allow 7000:7100/udp",
            "Insert" => "Insert",
            "Installing update …" => "업데이트 설치 중 …",
            "Keyboard shortcuts" => "키보드 단축키",
            "Matches your iPhone once it is connected" => "연결되면 iPhone에 맞춰집니다",
            "Mini mode" => "미니 모드",
            "Mini mode on / off" => "미니 모드 켜기 / 끄기",
            "Mini mode shortcut" => "미니 모드 단축키",
            "Minimize" => "최소화",
            "Mute / unmute" => "소리 끄기 / 켜기",
            "Name" => "이름",
            "Next" => "다음",
            "On the phone: Settings → Developer options → Wireless debugging → “Pair device with QR code” and scan this code.\n\nPhone and PC must be on the same Wi-Fi.\n\nEsc or click = cancel" => "휴대폰에서: 설정 → 개발자 옵션 → 무선 디버깅 → ‘QR 코드로 기기 페어링’을 열고 이 코드를 스캔하세요.\n\n휴대폰과 PC가 같은 Wi-Fi에 있어야 합니다.\n\nEsc 또는 클릭 = 취소",
            "On the phone: Settings → Developer options → Wireless debugging → “Pair device with QR code” and scan this code.\n\nPhone and computer must be on the same Wi-Fi.\n\nEsc or click = cancel" => "휴대폰에서: 설정 → 개발자 옵션 → 무선 디버깅 → ‘QR 코드로 기기 페어링’을 열고 이 코드를 스캔하세요.\n\n휴대폰과 컴퓨터가 같은 Wi-Fi에 있어야 합니다.\n\nEsc 또는 클릭 = 취소",
            "Open firewall settings" => "방화벽 설정 열기",
            "Open log folder" => "로그 폴더 열기",
            "Open network settings" => "네트워크 설정 열기",
            "Open settings file" => "설정 파일 열기",
            "PIN on first connection" => "첫 연결 시 PIN",
            "Page Down" => "Page Down",
            "Page Up" => "Page Up",
            "Pair Android wirelessly" => "Android 무선 페어링",
            "Pair Android wirelessly …" => "Android 무선 페어링 …",
            "Paired! The phone will connect in a moment." => "페어링되었습니다! 잠시 후 휴대폰이 연결됩니다.",
            "Pairing failed. Please try again." => "페어링에 실패했습니다. 다시 시도해 주세요.",
            "Pause (Space)" => "일시 정지 (스페이스바)",
            "Pause / resume" => "일시 정지 / 재생",
            "Performance overlay" => "성능 표시",
            "Performance overlay off" => "성능 표시 끔",
            "Performance overlay on" => "성능 표시 켬",
            "Performance overlay on / off" => "성능 표시 켜기 / 끄기",
            "Picture" => "화면",
            "Presentation" => "프레젠테이션",
            "Presentation mode" => "프레젠테이션 모드",
            "Presentation mode on / off" => "프레젠테이션 모드 켜기 / 끄기",
            "Press Esc to exit" => "종료하려면 Esc",
            "Press keys …" => "키를 누르세요 …",
            "Press the new shortcut · Esc = cancel" => "새 단축키를 누르세요 · Esc = 취소",
            "Problem" => "문제",
            "Quit" => "종료",
            "Reconnected" => "다시 연결됨",
            "Reset window size" => "창 크기 초기화",
            "Restarting AirPlay service …" => "AirPlay 서비스 다시 시작하는 중 …",
            "Resume (Space)" => "다시 재생 (스페이스바)",
            "Rotate" => "회전",
            "Rotate (photos/videos only)" => "회전 (사진/동영상만)",
            "Rotate photos & videos to fit" => "사진 및 동영상 화면에 맞게 회전",
            "Saved" => "저장됨",
            "Saved. Please reconnect on the iPhone." => "저장되었습니다. iPhone에서 다시 연결해 주세요.",
            "Settings" => "설정",
            "Setup" => "초기 설정",
            "Setup guide" => "초기 설정 가이드",
            "Shift" => "Shift",
            "Shortcuts" => "단축키",
            "Show" => "보이기",
            "Show setup guide" => "초기 설정 가이드 보기",
            "So the iPhone can find this PC, the network must be set to “Private” in Windows. Windows Settings → Network & internet → Properties → Private network." => "iPhone이 이 PC를 찾으려면 Windows에서 네트워크가 ‘개인’으로 설정되어 있어야 합니다. Windows 설정 → 네트워크 및 인터넷 → 속성 → 개인 네트워크.",
            "Sound off · Mouse wheel: volume" => "소리 끔 · 마우스 휠: 볼륨",
            "Sound on · Mouse wheel: volume" => "소리 켬 · 마우스 휠: 볼륨",
            "Space" => "스페이스바",
            "Starting …" => "시작하는 중 …",
            "Switching to H.265" => "H.265로 전환 중",
            "SynqX could not start." => "SynqX를 시작할 수 없습니다.",
            "SynqX could not start:" => "SynqX를 시작할 수 없습니다:",
            "SynqX is already running." => "SynqX가 이미 실행 중입니다.",
            "The AirPlay service keeps crashing and is restarted in the background.\nIf this persists, restart the PC or reinstall SynqX." => "AirPlay 서비스가 반복해서 종료되어 백그라운드에서 다시 시작하고 있습니다.\n계속되면 PC를 다시 시작하거나 SynqX를 다시 설치해 주세요.",
            "The iPhone sends H.265. Please reconnect on the iPhone." => "iPhone이 H.265로 전송하고 있습니다. iPhone에서 다시 연결해 주세요.",
            "The installer allows SynqX in the Windows Firewall for private networks. If Windows still asks, choose “Allow”." => "설치 프로그램이 Windows 방화벽에서 SynqX가 개인 네트워크에 접근하도록 허용합니다. Windows가 그래도 묻는다면 ‘허용’을 선택하세요.",
            "Timed out. Please pair again." => "시간이 초과되었습니다. 다시 페어링해 주세요.",
            "Update failed – try again" => "업데이트 실패 – 다시 시도",
            "Using H.264 instead. Please reconnect on the iPhone." => "대신 H.264를 사용합니다. iPhone에서 다시 연결해 주세요.",
            "Volume" => "볼륨",
            "Wheel" => "마우스 휠",
            "Wheel on 🔊" => "🔊 위에서 휠",
            "Window" => "창",
            "iPhone and computer must be on the same Wi-Fi (or the iPhone on a USB cable with “Personal Hotspot” turned on).\n\nGuest Wi-Fi and some company networks block device discovery." => "iPhone과 컴퓨터가 같은 Wi-Fi에 있어야 합니다(또는 iPhone이 ‘개인용 핫스팟’이 켜진 상태로 USB 케이블에 연결).\n\n게스트 Wi-Fi와 일부 회사 네트워크는 기기 검색을 차단합니다.",
            "‹ Back" => "‹ 뒤로",
            "✓ Firewall rule is in place" => "✓ 방화벽 허용이 설정되어 있습니다",
            "✓ Your network is set to “Private”" => "✓ 네트워크가 ‘개인’으로 설정되어 있습니다",
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wartezeit_waechst() {
        let w: Vec<u64> = (1..=7).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(w, vec![2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(backoff(0).as_secs(), 2);
        assert_eq!(backoff(u32::MAX).as_secs(), 30);
    }

    #[test]
    fn neustarts_zaehlen_und_zuruecksetzen() {
        let t0 = Instant::now();
        let mut r = Restarts::default();
        r.started(t0);
        assert_eq!(r.failed(t0 + Duration::from_secs(1)).as_secs(), 2);
        r.started(t0 + Duration::from_secs(3));
        assert_eq!(r.failed(t0 + Duration::from_secs(4)).as_secs(), 4);
        assert!(r.notice().is_none());
        // Start schlägt fehl (kein started dazwischen): zählt weiter
        assert_eq!(r.failed(t0 + Duration::from_secs(9)).as_secs(), 8);
        assert_eq!(r.fails(), 3);
        assert!(r.notice().is_some());
        // lief eine Minute stabil: wieder von vorn
        r.started(t0 + Duration::from_secs(20));
        assert_eq!(r.failed(t0 + Duration::from_secs(90)).as_secs(), 2);
        assert_eq!(r.fails(), 1);
        assert!(r.notice().is_none());
    }

    #[test]
    fn haenger_erkennung() {
        let mut l = Liveness::default();
        // ohne Lebenszeichen (alte Version): nie Alarm
        assert!((0..100).all(|_| !l.tick(0)));
        // regelmäßige Lebenszeichen: kein Alarm
        assert!((1..100).all(|b| !l.tick(b)));
        // Lebenszeichen bleiben aus: erst nach HANG_SECS Takten
        let b = 99;
        assert!((1..HANG_SECS).all(|_| !l.tick(b)));
        assert!(l.tick(b));
    }

    #[test]
    fn sprache_de_en_ko() {
        use lang::{set_lang, tr, tr3, Lang};
        set_lang(Lang::De);
        assert_eq!(tr("Einstellungen", "Settings"), "Einstellungen");
        set_lang(Lang::En);
        assert_eq!(tr("Einstellungen", "Settings"), "Settings");
        set_lang(Lang::Ko);
        assert_eq!(tr("Einstellungen", "Settings"), "설정");
        assert_eq!(tr3("a", "b", "다"), "다");
        // unbekannter Text fällt auf Englisch zurück
        assert_eq!(tr("unbekannt", "unknown text"), "unknown text");
        set_lang(Lang::De);
    }

    #[test]
    fn lebenszeichen_wird_gezaehlt() {
        let beats = AtomicU32::new(0);
        let mut msgs = vec![];
        for _ in 0..3 {
            msgs.extend_from_slice(&[13, 0, 0, 0, 0]);
        }
        msgs.extend_from_slice(&[6, 0, 0, 0, 0]);
        let n = std::cell::Cell::new(0);
        read_loop(&msgs[..], &|e| if matches!(e, Event::Connected) { n.set(n.get() + 1) }, &|_| {}, &beats).unwrap();
        assert_eq!(beats.load(Ordering::SeqCst), 3);
        assert_eq!(n.get(), 1);
    }
}
