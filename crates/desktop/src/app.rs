//! App-Zustand und Ablauf von SynqX für Linux.
//!
//! Entspricht `crates/app/src/main.rs` (Windows): gleiche Verbindungslogik (AirPlay-Dienst,
//! Android, H.265 per USB-Kabel, Glättung gegen WLAN-Ruckler, Foto-Modus, Mini-Modus),
//! nur Fenster, Grafik und Dekodieren laufen über egui/winit und FFmpeg.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use airplay::lang::{english, korean, lang, tr, tr3, Lang};
use egui::{pos2, vec2, CursorIcon, Event, Key, Pos2, Rect, ResizeDirection, TextureHandle, TextureOptions, Vec2, ViewportCommand};

use crate::menu::{self, Action, MenuState};
use crate::settings::{self, Settings};
use crate::ui::{self, Button, Hit, Layout, Shape, Style};
use crate::video::{self, Cmd, Note};
use crate::{anim, bericht, leistung, modelle, sys, update};

/// Ereignisse vom Android-Handy tragen diese Kennung statt der AirPlay-Generation
const ANDROID_GEN: u32 = u32::MAX;
/// kleinste Handybreite in Punkten
const MIN_PW: f32 = 90.0;
/// Präsentationsmodus: so lange steht der Hinweis „Esc zum Beenden“ (inkl. Ausblenden) …
const PRESENT_HINT_SECS: f32 = 2.5;
/// … und nach so vielen Sekunden Stillstand verschwindet der Mauszeiger
const PRESENT_CURSOR_SECS: f32 = 2.0;
/// Minimier-Animation: Dauer Ausblenden / Einblenden (Sekunden)
const MIN_OUT_SECS: f32 = 0.2;
const MIN_IN_SECS: f32 = 0.24;
/// Ohne Rückmeldung vom Fenstersystem (Wayland, kein Fenstermanager): so lange nach dem Minimieren
/// wieder normal zeichnen – ist das Fenster wirklich minimiert, sieht man davon nichts
const MIN_HIDDEN_SECS: f32 = 0.6;

struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    dur: f32,
}

impl Anim {
    fn value(&self) -> (f32, bool) {
        let t = (self.start.elapsed().as_secs_f32() / self.dur).min(1.0);
        // easeInOutCubic
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        (self.from + (self.to - self.from) * e, t >= 1.0)
    }
}

/// Alle Federn der Oberfläche (siehe ui::Fx)
struct FxSprings {
    hover: [anim::Spring; ui::NB],
    press: [anim::Spring; ui::NB],
    tl: anim::Spring,
    collapse: anim::Spring,
    pause: anim::Spring,
    volume: anim::Spring,
    menu: anim::Spring,
    video_in: anim::Spring,
    intro: anim::Spring,
    tip: anim::Spring,
}

impl FxSprings {
    fn new() -> Self {
        let z = anim::Spring::new(0.0);
        FxSprings {
            hover: [z; ui::NB],
            press: [z; ui::NB],
            tl: z,
            collapse: z,
            pause: z,
            volume: anim::Spring::new(0.8),
            menu: z,
            video_in: z,
            intro: z,
            tip: z,
        }
    }

    fn values(&self) -> ui::Fx {
        ui::Fx {
            hover: self.hover.map(|s| s.v),
            press: self.press.map(|s| s.v),
            tl: self.tl.v,
            collapse: self.collapse.v,
            pause: self.pause.v,
            volume: self.volume.v,
            menu: self.menu.v,
            video_in: self.video_in.v,
            intro: self.intro.v,
            tip: self.tip.v,
        }
    }
}

/// Sprache festlegen: Einstellung (1 = Deutsch, 2 = Englisch, 3 = Koreanisch), sonst die Systemsprache
/// (Deutsch für deutschsprachige Systeme, sonst Koreanisch – Englisch nur bei Auswahl).
pub fn apply_language(settings: &Settings) {
    let l = match settings.lang {
        1 => Lang::De,
        2 => Lang::En,
        3 => Lang::Ko,
        _ => {
            if sys::system_german() {
                Lang::De
            } else {
                Lang::Ko
            }
        }
    };
    airplay::lang::set_lang(l);
}

/// Zeile ins app.log schreiben (für Hintergrund-Threads)
pub fn log_line(dir: &std::path::Path, msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("app.log")) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "[{t}] {msg}");
    }
}

/// Rahmen für eine Modellkennung: exakte Maße und gespeicherte Farbe, sonst Bauform aus der Kennung.
pub fn model_shape(id: &str, settings: &Settings, aspect: f32) -> Shape {
    match modelle::finden(id) {
        Some(m) => {
            let color = settings
                .color_for(id)
                .and_then(|name| m.farben.iter().find(|f| f.name == name))
                .or(m.farben.first())
                .copied();
            Shape { style: m.style, aspect: m.aussen.aspect(), model: Some(m), inner: false, color }
        }
        None => Shape { style: Style::from_model(id), aspect, model: None, inner: false, color: None },
    }
}

// ---------------------------------------------------------------------------
// Tasten: egui-Tasten ↔ Windows-Tastencodes (so bleibt einstellungen.txt auf allen Systemen gleich)
// ---------------------------------------------------------------------------

const KEYS: &[(Key, u16)] = &[
    (Key::Backspace, 0x08),
    (Key::Tab, 0x09),
    (Key::Enter, 0x0D),
    (Key::Escape, 0x1B),
    (Key::Space, 0x20),
    (Key::PageUp, 0x21),
    (Key::PageDown, 0x22),
    (Key::End, 0x23),
    (Key::Home, 0x24),
    (Key::ArrowLeft, 0x25),
    (Key::ArrowUp, 0x26),
    (Key::ArrowRight, 0x27),
    (Key::ArrowDown, 0x28),
    (Key::Insert, 0x2D),
    (Key::Delete, 0x2E),
    (Key::Semicolon, 0xBA),
    (Key::Equals, 0xBB),
    (Key::Plus, 0xBB),
    (Key::Comma, 0xBC),
    (Key::Minus, 0xBD),
    (Key::Period, 0xBE),
    (Key::Slash, 0xBF),
    (Key::Backtick, 0xC0),
    (Key::OpenBracket, 0xDB),
    (Key::Backslash, 0xDC),
    (Key::CloseBracket, 0xDD),
    (Key::Quote, 0xDE),
];

pub fn vk_from_key(k: Key) -> Option<u16> {
    let name = k.name();
    // Buchstaben und Ziffern: Name ist genau ein Zeichen
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase() as u16);
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x6F + n);
        }
    }
    KEYS.iter().find(|(key, _)| *key == k).map(|(_, vk)| *vk)
}

fn vk_label(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x20 => tr("Leertaste", "Space").into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x09 => "Tab".into(),
        0x08 => "⌫".into(),
        0x21 => tr("Bild auf", "Page Up").into(),
        0x22 => tr("Bild ab", "Page Down").into(),
        0x23 => tr("Ende", "End").into(),
        0x24 => tr("Pos1", "Home").into(),
        0x25 => "←".into(),
        0x26 => "↑".into(),
        0x27 => "→".into(),
        0x28 => "↓".into(),
        0x2D => tr("Einfg", "Insert").into(),
        0x2E => tr("Entf", "Delete").into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("#{vk}"),
    }
}

/// Name eines Tastenkürzels für die Anzeige, z. B. „Strg + M“
pub fn key_name((mods, vk): (u8, u16)) -> String {
    let mut parts: Vec<String> = vec![];
    if mods & settings::MOD_CTRL != 0 {
        parts.push(tr("Strg", "Ctrl").into());
    }
    if mods & settings::MOD_SHIFT != 0 {
        parts.push(tr("Umschalt", "Shift").into());
    }
    if mods & settings::MOD_ALT != 0 {
        parts.push("Alt".into());
    }
    parts.push(vk_label(vk));
    parts.join(" + ")
}

/// Umschalttasten als Bits.
fn mods_bits(m: egui::Modifiers) -> u8 {
    (if m.ctrl { settings::MOD_CTRL } else { 0 }) | (if m.shift { settings::MOD_SHIFT } else { 0 }) | (if m.alt { settings::MOD_ALT } else { 0 })
}

/// Ist das Tastenkürzel schon vergeben (feste Kürzel der App oder `other`, das andere änderbare Kürzel)?
fn shortcut_taken(mods: u8, vk: u16, other: (u8, u16)) -> bool {
    let plain = mods & (settings::MOD_CTRL | settings::MOD_ALT) == 0;
    let ctrl = mods & settings::MOD_CTRL != 0 && mods & settings::MOD_ALT == 0;
    // belegt: Leertaste, F11, M, Enter, Tab, Rücktaste, Esc; Strg + 0, F, Komma, Q, W, H
    // sowie Strg + I (Leistungsanzeige) und Strg + T (immer im Vordergrund)
    (mods, vk) == other || (plain && matches!(vk, 0x20 | 0x7A | 0x4D | 0x0D | 0x09 | 0x08 | 0x1B)) || (ctrl && matches!(vk, 0x30 | 0x46 | 0xBC | 0x51 | 0x57 | 0x48 | 0x49 | 0x54))
}

/// Verschiebung/Skalierung des Inhalts bei der Minimier-Animation (`v` = 1 normal, 0 ganz minimiert):
/// schrumpft um die Mitte der Unterkante (Richtung Taskleiste) und rutscht dabei etwas nach unten (wie unter Windows)
fn minimize_transform(w: f32, h: f32, v: f32) -> egui::emath::TSTransform {
    let v = v.clamp(0.0, 1.0);
    let k = 0.8 + 0.2 * v;
    let dy = (1.0 - v) * h * 0.05;
    egui::emath::TSTransform::new(vec2((1.0 - k) * w / 2.0, (1.0 - k) * h + dy), k)
}

/// Fenster wurde ausgeblendet minimiert: woran wir das Wiederherstellen erkennen
struct MinHidden {
    at: Instant,
    /// das Fenstersystem hat „minimiert“ gemeldet (X11), dann auf „nicht mehr minimiert“ warten
    saw_min: bool,
    /// Fenster hat den Fokus verloren, dann auf die Rückkehr des Fokus warten
    saw_unfocus: bool,
}

fn resize_dir(e: u8) -> Option<ResizeDirection> {
    Some(match e {
        1 => ResizeDirection::West,
        2 => ResizeDirection::East,
        4 => ResizeDirection::North,
        8 => ResizeDirection::South,
        5 => ResizeDirection::NorthWest,
        6 => ResizeDirection::NorthEast,
        9 => ResizeDirection::SouthWest,
        10 => ResizeDirection::SouthEast,
        _ => return None,
    })
}

fn resize_cursor(e: u8) -> CursorIcon {
    match e {
        1 | 2 => CursorIcon::ResizeHorizontal,
        4 | 8 => CursorIcon::ResizeVertical,
        5 | 10 => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

pub struct App {
    ctx: egui::Context,
    /// Breite des Handy-Körpers im Hochformat, in Punkten
    phone_w: f32,
    landscape: bool,
    angle: f32,
    last_size: (u32, u32),
    /// Foto-/Video-Modus von iOS: sichtbarer Ausschnitt ohne schwarze Ränder
    crop: Option<[f32; 4]>,
    menu: Option<MenuState>,
    menu_ghost: Option<MenuState>,
    /// Rechteck der Menükarte (für die Trefferprüfung)
    menu_rect: Option<Rect>,
    net_last: u64,
    connect_at: Option<Instant>,
    net_gap: f32,
    jitter_ns: f64,
    media_mode: bool,
    manual_rot: bool,
    tip: Option<(Button, Instant)>,
    tip_btn: Option<Button>,
    pressed: Option<Button>,
    fx: FxSprings,
    audio_session: bool,
    stat_start: Instant,
    stat_frames: u32,
    stat_gap: f32,
    stat_last: Option<Instant>,
    rot_anim: Option<Anim>,
    paused: bool,
    fullscreen: bool,
    saved_pw: f32,
    /// Mitte des normalen Fensters vor Vollbild/Präsentation (das Fenstersystem meldet noch die alte Lage,
    /// wenn direkt danach der Mini-Modus kommt)
    normal_center: Option<Pos2>,
    collapsed: bool,
    volume: f32,
    muted: bool,
    hover: bool,
    mouse: Pos2,
    bar_alpha: f32,
    last_frame: Instant,
    // ---- Verbindung ----
    settings: Settings,
    shape: Shape,
    events: Receiver<(u32, airplay::Event)>,
    event_tx: Sender<(u32, airplay::Event)>,
    generation: u32,
    audio_at: Arc<AtomicU64>,
    /// Bilder, die auf ihren Anzeigezeitpunkt warten: (Aufnahme-ns, Ankunft-ns, Daten)
    vq: VecDeque<(u64, u64, Vec<u8>)>,
    offs: VecDeque<(u64, i64)>,
    bridge: Option<airplay::Bridge>,
    android: Option<android::Watcher>,
    android_on: bool,
    android_blocked: bool,
    notice: Option<String>,
    pair_qr: Option<(usize, Vec<bool>)>,
    pair_note: Option<(String, String, Instant)>,
    restart_at: Option<Instant>,
    /// Neustarts des AirPlay-Dienstes nach Abstürzen (wachsende Wartezeit)
    restarts: airplay::Restarts,
    player: audio::Player,
    // ---- Video ----
    worker: video::Worker,
    /// Zähler: Bilder eines alten Decoders werden verworfen
    epoch: u32,
    /// offener Decoder (H.265?) im Video-Thread
    dec_hevc: Option<bool>,
    /// Decoder bereit: (H.265, Hardware) – für die Leistungsanzeige
    dec_ready: Option<(bool, bool)>,
    decoder_used: bool,
    decoder_failed: bool,
    /// neues Bild, wird beim nächsten Zeichnen hochgeladen
    pending_frame: Option<video::Frame>,
    texture: Option<TextureHandle>,
    /// angezeigtes Bild (Breite, Höhe)
    video: Option<(u32, u32)>,
    decode_err_at: Option<Instant>,
    /// hängenden Decoder erkennen und neu anlegen
    dec_recovery: decoder::Recovery,
    pin: Option<(String, Instant)>,
    client_name: Option<String>,
    connected: bool,
    problem: Option<String>,
    update: update::Shared,
    stream_h265: bool,
    hevc_broken: bool,
    hevc_ok: bool,
    bridge_h265: bool,
    want_h265: bool,
    need_hevc: bool,
    h265_check: bool,
    awake: sys::Awake,
    // ---- Mini-Modus ----
    mini: bool,
    /// Mitte des Fensters vor dem Mini-Modus
    mini_saved: Option<Pos2>,
    mini_w: f32,
    // ---- Präsentationsmodus ----
    present: bool,
    /// Gehäusehöhe vor dem Präsentationsmodus (für die Rückkehr, bleibt auch bei anderem Modell richtig)
    present_saved_h: f32,
    /// Handybreite im Präsentationsmodus (gleitet weich bei Drehung / anderem Modell)
    present_pw: anim::Spring,
    /// Fenstergröße beim letzten Schritt (springt die Größe, springt auch das Handy mit)
    present_win: Vec2,
    /// Einschaltzeit für den kurzen Hinweis „Esc zum Beenden“
    present_hint: Option<Instant>,
    /// letzte Mausbewegung (Mauszeiger nach 2 s Stillstand ausblenden)
    present_mouse_at: Instant,
    /// Hintergrund als Textur: (Breite, Höhe in Pixeln, Stil)
    present_tex: Option<((usize, usize, u8), TextureHandle)>,
    // ---- Minimier-Animation ----
    /// laufende Animation (Ziel 0 = ausblenden und dann minimieren, 1 = nach dem Wiederherstellen einblenden)
    min_anim: Option<Anim>,
    /// aktuelle Sichtbarkeit des Inhalts (1 = normal)
    min_v: f32,
    /// ausgeblendet minimiert: warten aufs Wiederherstellen
    min_hidden: Option<MinHidden>,
    /// Ebenen-Verschiebung der Animation ist gesetzt (muss wieder entfernt werden)
    min_applied: bool,
    stalled: bool,
    lost: Option<(String, Instant)>,
    banner: Option<(String, Option<Instant>)>,
    // ---- Leistungsanzeige (Strg + I) ----
    /// zählt dekodierte Bilder und Lücken für die Anzeige
    perf: leistung::Meter,
    /// angezeigter Text (None = Anzeige gerade nicht sichtbar); nur bei geänderten Werten neu erzeugt
    perf_text: Option<String>,
    /// zuletzt angezeigte Messwerte
    perf_values: leistung::Werte,
    /// kurze Rückmeldung beim Umschalten (Text, bis wann), unten im Bild wie der Verbindungs-Hinweis
    toast: Option<(String, Instant)>,
    usb: Arc<AtomicBool>,
    usb_logged: bool,
    // ---- Fenster ----
    /// aktuelle Fenstergröße (Punkte)
    win: Vec2,
    /// Fensterrechteck auf dem Bildschirm (unter Wayland unbekannt)
    outer: Option<Rect>,
    monitor: Vec2,
    /// von uns angeforderte Fenstergröße, die noch nicht angekommen ist
    pending: Option<(Vec2, Instant)>,
    /// Fenster nach dem Ziehen auf das passende Seitenverhältnis bringen
    snap_at: Option<Instant>,
    /// Maustaste gedrückt: (Position, Treffer)
    press_at: Option<(Pos2, Hit)>,
    last_click: Option<(Instant, Pos2)>,
    started: bool,
    quitting: bool,
}

impl App {
    pub fn new(ctx: egui::Context, settings: Settings, phone_w: f32) -> Self {
        let (event_tx, events) = channel();
        let player = audio::Player::start();
        player.set_volume(settings.volume);
        let start_shape = settings.last_model.clone().map(|id| model_shape(&id, &settings, Shape::DEFAULT.aspect)).unwrap_or(Shape::DEFAULT);
        let wake_ctx = ctx.clone();
        let worker = video::Worker::start(move || wake_ctx.request_repaint());
        let hevc_ok = decoder::hevc_available();
        settings.log(&format!("Start ({}, H.265: {})", sys::os_version(), if hevc_ok { "ja" } else { "nein" }));
        Self {
            ctx,
            phone_w,
            landscape: false,
            angle: 0.0,
            last_size: (0, 0),
            crop: None,
            menu: None,
            menu_ghost: None,
            menu_rect: None,
            net_last: 0,
            connect_at: None,
            net_gap: 0.0,
            jitter_ns: 17_000_000.0,
            media_mode: false,
            manual_rot: false,
            tip: None,
            tip_btn: None,
            pressed: None,
            fx: FxSprings::new(),
            audio_session: false,
            stat_start: Instant::now(),
            stat_frames: 0,
            stat_gap: 0.0,
            stat_last: None,
            rot_anim: None,
            paused: false,
            fullscreen: false,
            saved_pw: 0.0,
            normal_center: None,
            collapsed: false,
            volume: settings.volume,
            muted: false,
            hover: false,
            mouse: pos2(-1.0, -1.0),
            bar_alpha: 1.0,
            last_frame: Instant::now(),
            shape: start_shape,
            settings,
            events,
            event_tx,
            generation: 0,
            audio_at: Default::default(),
            vq: VecDeque::new(),
            offs: VecDeque::new(),
            bridge: None,
            android: None,
            android_on: false,
            android_blocked: false,
            notice: None,
            pair_qr: None,
            pair_note: None,
            restart_at: None,
            restarts: Default::default(),
            player,
            worker,
            epoch: 0,
            dec_hevc: None,
            dec_ready: None,
            decoder_used: false,
            decoder_failed: false,
            pending_frame: None,
            texture: None,
            video: None,
            decode_err_at: None,
            dec_recovery: Default::default(),
            pin: None,
            client_name: None,
            connected: false,
            problem: None,
            update: Arc::new(Mutex::new(update::State::None)),
            stream_h265: false,
            hevc_broken: false,
            hevc_ok,
            bridge_h265: false,
            want_h265: false,
            need_hevc: false,
            h265_check: false,
            awake: sys::Awake::default(),
            mini: false,
            mini_saved: None,
            mini_w: 0.0,
            present: false,
            present_saved_h: 0.0,
            present_pw: anim::Spring::new(0.0),
            present_win: Vec2::ZERO,
            present_hint: None,
            present_mouse_at: Instant::now(),
            present_tex: None,
            min_anim: None,
            min_v: 1.0,
            min_hidden: None,
            min_applied: false,
            stalled: false,
            lost: None,
            banner: None,
            perf: leistung::Meter::default(),
            perf_text: None,
            perf_values: leistung::Werte::default(),
            toast: None,
            usb: Default::default(),
            usb_logged: false,
            win: Vec2::ZERO,
            outer: None,
            monitor: vec2(1440.0, 900.0),
            pending: None,
            snap_at: None,
            press_at: None,
            last_click: None,
            started: false,
            quitting: false,
        }
    }

    /// Erster Durchlauf: Dienste starten, Fenster passend setzen
    fn start(&mut self) {
        self.started = true;
        self.place_initial();
        self.start_bridge();
        self.start_android();
        let ctx = self.ctx.clone();
        sys::watch_usb(self.usb.clone(), move || ctx.request_repaint());
        if self.settings.updates {
            self.check_for_update();
        }
        if !self.settings.setup_done {
            self.open_setup();
        }
    }

    fn wake(&self) -> impl Fn() + Send + Sync + Clone + 'static {
        let ctx = self.ctx.clone();
        move || ctx.request_repaint()
    }

    fn layout(&self) -> Layout {
        let mut l = Layout::new(self.win.x, self.win.y, self.phone_w, self.shape, self.landscape, self.fullscreen, self.collapsed);
        l.menu = self.menu.is_some();
        l.update = self.video.is_none() && self.update_text().is_some();
        l.pair = self.pair_qr.is_some();
        if self.mini {
            l.set_mini();
        } else if self.present {
            l.set_present();
        }
        l
    }

    fn window_size_for(&self, landscape: bool) -> Vec2 {
        let (w, h) = Layout::window_size(self.phone_w, self.shape.ratio(), landscape);
        vec2(w.round(), h.round())
    }

    // -----------------------------------------------------------------------
    // Fenster
    // -----------------------------------------------------------------------

    /// Ursprung des Bildschirms, auf dem das Fenster liegt (geschätzt: gleich große Bildschirme nebeneinander)
    fn monitor_origin(&self) -> Pos2 {
        let c = self.outer.map(|r| r.center()).unwrap_or(pos2(self.monitor.x / 2.0, self.monitor.y / 2.0));
        pos2((c.x / self.monitor.x).floor() * self.monitor.x, (c.y / self.monitor.y).floor() * self.monitor.y)
    }

    /// nutzbare Fläche: Bildschirm ohne Leisten (geschätzt)
    fn work_area(&self) -> Rect {
        let o = self.monitor_origin();
        let (top, bottom) = (32.0, 48.0);
        Rect::from_min_max(pos2(o.x, o.y + top), pos2(o.x + self.monitor.x, o.y + self.monitor.y - bottom))
    }

    fn set_window(&mut self, size: Vec2, pos: Option<Pos2>) {
        let size = vec2(size.x.round().max(48.0), size.y.round().max(48.0));
        if let Some(p) = pos {
            self.ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(p.x.round(), p.y.round())));
            self.outer = Some(Rect::from_min_size(p, size));
        }
        if (size - self.win).length() > 0.5 {
            self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            self.pending = Some((size, Instant::now()));
        }
        self.ctx.request_repaint();
    }

    /// Fenstergröße ändern, Mittelpunkt bleibt
    fn resize_centered(&mut self, size: Vec2) {
        let pos = self.outer.map(|r| r.center() - size / 2.0);
        self.set_window(size, pos);
    }

    fn place_initial(&mut self) {
        let work = self.work_area();
        let fits_h = work.height();
        match self.settings.window {
            Some((_, _, pw)) => {
                self.phone_w = pw.clamp(120.0, 2000.0);
                let s = self.window_size_for(false);
                if s.y > fits_h {
                    self.phone_w *= fits_h * 0.9 / s.y;
                    let s = self.window_size_for(false);
                    self.resize_centered(s);
                } else if (s - self.win).length() > 0.5 {
                    self.resize_centered(s);
                }
            }
            None => {
                self.phone_w = (fits_h * 0.75) / self.shape.ratio();
                let s = self.window_size_for(false);
                self.set_window(s, Some(work.center() - s / 2.0));
            }
        }
    }

    /// Fenstergröße zurücksetzen: Handy ca. 75 % der Bildschirmhöhe, mittig
    fn reset_size(&mut self) {
        if self.mini {
            self.exit_mini();
        }
        if self.present {
            self.exit_present();
        }
        if self.fullscreen {
            self.toggle_fullscreen();
        }
        let work = self.work_area();
        let (ww, wh) = (work.width(), work.height());
        let r = self.shape.ratio();
        self.phone_w = if self.landscape { (ww * 0.7).min(wh * 0.75 * r) / r } else { (wh * 0.75) / r };
        let s = self.window_size_for(self.landscape);
        self.set_window(s, Some(Layout::centered_pos(work, s)));
        self.save_window();
        self.settings.log("Fenstergröße zurückgesetzt");
    }

    /// An Bildschirm anpassen: Handy so groß wie möglich, Handy genau mittig
    fn fit_screen(&mut self) {
        if self.mini {
            self.exit_mini();
        }
        if self.present {
            self.exit_present();
        }
        if self.fullscreen {
            self.toggle_fullscreen();
        }
        let work = self.work_area();
        // Handy genau in die Mitte der Arbeitsfläche, die Leiste rechts daneben
        self.phone_w = Layout::fit_phone_w(work.width(), work.height(), self.shape.ratio(), self.landscape);
        let s = self.window_size_for(self.landscape);
        let s = vec2(s.x.min(work.width()), s.y.min(work.height()));
        self.set_window(s, Some(Layout::centered_pos(work, s)));
        self.save_window();
        self.settings.log("An Bildschirm angepasst");
    }

    /// Fensterposition und Handygröße für den nächsten Start merken (immer hochkant gespeichert)
    fn save_window(&mut self) {
        if self.mini {
            self.save_mini();
        } else if !self.fullscreen && !self.present {
            // bei Vollbild/Präsentation bleibt die letzte normale Position gespeichert
            let s = self.window_size_for(false);
            let (x, y) = match self.outer {
                Some(r) => ((r.center().x - s.x / 2.0) as i32, (r.center().y - s.y / 2.0) as i32),
                None => (0, 0),
            };
            self.settings.window = Some((x, y, self.phone_w));
        }
        self.settings.volume = self.volume;
        self.settings.save();
    }

    fn toggle_rotation(&mut self) {
        if self.mini {
            self.landscape = !self.landscape;
            self.angle = if self.landscape { self.settings.turn } else { 0.0 };
            self.rot_anim = None;
            self.resize_mini();
            return;
        }
        self.landscape = !self.landscape;
        let to = if self.landscape { self.settings.turn } else { 0.0 };
        self.rot_anim = Some(Anim { from: self.angle, to, start: Instant::now(), dur: 0.32 });
        if !self.fullscreen && !self.present {
            // Während der Drehung: Fenster groß genug für beide Lagen
            let p = self.window_size_for(false);
            let l = self.window_size_for(true);
            self.resize_centered(p.max(l));
        }
    }

    fn toggle_fullscreen(&mut self) {
        if self.mini {
            self.exit_mini();
        }
        if self.present {
            // aus dem Präsentationsmodus direkt ins Vollbild: Fenster bleibt so groß, nur ohne Rahmen
            // (gemerkt bleibt die normale Handygröße)
            self.saved_pw = self.leave_present_state();
            self.fullscreen = true;
            self.settings.log("Präsentationsmodus aus (Vollbild)");
            return;
        }
        if self.fullscreen {
            self.fullscreen = false;
            if self.saved_pw > 0.0 {
                self.phone_w = self.saved_pw;
            }
            self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            if self.settings.topmost {
                self.apply_window_level();
            }
            // Größe nach dem Verlassen nochmal setzen (das Handy kann im Vollbild gedreht worden sein)
            let s = self.window_size_for(self.landscape);
            self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(s));
            self.pending = Some((s, Instant::now()));
            self.snap_at = Some(Instant::now() + Duration::from_millis(400));
        } else {
            self.saved_pw = self.phone_w;
            self.normal_center = self.outer.map(|r| r.center());
            self.fullscreen = true;
            self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        }
    }

    /// Fenster auf das Seitenverhältnis des Handys bringen (nach Größenänderung von Hand)
    fn snap_window(&mut self) {
        if self.fullscreen || self.present || self.rot_anim.is_some() {
            return;
        }
        let s = if self.mini {
            let (w, h) = Layout::mini_size(self.mini_w, self.shape.aspect, self.landscape);
            vec2(w, h)
        } else {
            self.window_size_for(self.landscape)
        };
        if (s - self.win).length() > 1.0 {
            // linke obere Ecke bleibt (wie beim Ziehen an der rechten unteren Ecke erwartet)
            let pos = self.outer.map(|r| r.min);
            self.set_window(s, pos);
        }
        if self.mini {
            self.save_mini();
        } else {
            self.save_window();
        }
    }

    // ---- Mini-Modus ----

    fn toggle_mini(&mut self) {
        if self.mini {
            self.exit_mini()
        } else {
            self.enter_mini()
        }
    }

    fn mini_size(&self) -> Vec2 {
        let (w, h) = Layout::mini_size(self.mini_w, self.shape.aspect, self.landscape);
        vec2(w.round(), h.round())
    }

    fn enter_mini(&mut self) {
        if self.mini {
            return;
        }
        // aus Vollbild/Präsentation: Mitte des normalen Fensters von vorher
        let center = if self.fullscreen || self.present { self.normal_center } else { None };
        if self.fullscreen {
            self.toggle_fullscreen();
        }
        if self.present {
            self.exit_present();
        }
        if self.menu.is_some() {
            self.close_menu();
        }
        self.cancel_pairing();
        if let Some(a) = self.rot_anim.take() {
            self.angle = a.to;
        }
        self.mini_saved = center.or(self.outer.map(|r| r.center()));
        self.mini = true;
        self.tip = None;
        self.tip_btn = None;
        self.pressed = None;
        let work = self.work_area();
        let aspect = self.shape.aspect.max(1.0);
        let pos = match self.settings.mini {
            Some((x, y, w)) => {
                self.mini_w = w;
                pos2(x as f32, y as f32)
            }
            None => {
                let wh = work.height();
                self.mini_w = if self.landscape { wh * 0.3 } else { wh * 0.4 / aspect }.max(80.0);
                let s = self.mini_size();
                pos2(work.right() - s.x - 16.0, work.bottom() - s.y - 16.0)
            }
        };
        let mut s = self.mini_size();
        if s.x > work.width() || s.y > work.height() {
            let k = (work.width() / s.x).min(work.height() / s.y);
            self.mini_w *= k;
            s = self.mini_size();
        }
        self.ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(48.0, 48.0)));
        self.set_window(s, Some(pos));
        self.save_mini();
        self.settings.log("Mini-Modus an");
    }

    fn exit_mini(&mut self) {
        if !self.mini {
            return;
        }
        self.save_mini();
        self.mini = false;
        self.ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(160.0, 200.0)));
        let s = self.window_size_for(self.landscape);
        let c = self.mini_saved.or(self.outer.map(|r| r.center()));
        self.set_window(s, c.map(|c| c - s / 2.0));
        self.settings.log("Mini-Modus aus");
    }

    /// Mini-Fenster an neue Größe/Lage anpassen; die Ecke, an der es klebt, bleibt stehen
    fn resize_mini(&mut self) {
        let work = self.work_area();
        let mut s = self.mini_size();
        if s.x > work.width() || s.y > work.height() {
            let k = (work.width() / s.x).min(work.height() / s.y);
            self.mini_w *= k;
            s = self.mini_size();
        }
        let pos = self.outer.map(|r| {
            let right = r.center().x > work.center().x;
            let bottom = r.center().y > work.center().y;
            pos2(if right { r.right() - s.x } else { r.left() }, if bottom { r.bottom() - s.y } else { r.top() })
        });
        self.set_window(s, pos);
    }

    fn save_mini(&mut self) {
        if self.mini {
            if let Some(r) = self.outer {
                self.settings.mini = Some((r.left() as i32, r.top() as i32, self.mini_w));
                self.settings.save();
            }
        }
    }

    // ---- Präsentationsmodus: ganzer Monitor, Handy mit Rahmen groß in der Mitte vor ruhigem Hintergrund
    // (für Vorführungen und Bildschirmaufnahmen). Leiste nur am rechten Rand, Mauszeiger blendet aus. ----

    fn toggle_present(&mut self) {
        if self.present {
            self.exit_present()
        } else {
            self.enter_present()
        }
    }

    fn enter_present(&mut self) {
        if self.present {
            return;
        }
        // Mitte des normalen Fensters merken (aus dem Mini-Modus die von vor dem Mini-Modus)
        if self.mini {
            self.normal_center = self.mini_saved.or(self.outer.map(|r| r.center()));
        } else if !self.fullscreen {
            self.normal_center = self.outer.map(|r| r.center());
        }
        // aus dem Mini-Modus: erst zur normalen Fenstergröße zurück (die stellt das Fenstersystem nachher wieder her)
        if self.mini {
            self.exit_mini();
        }
        if let Some(a) = self.rot_anim.take() {
            self.angle = a.to;
        }
        // Gehäusehöhe merken; aus dem Vollbild die von vorher (das Fenster ist schon monitorgroß)
        let pw = if self.fullscreen && self.saved_pw > 0.0 { self.saved_pw } else { self.phone_w };
        self.present_saved_h = pw * self.shape.ratio();
        let area = if self.fullscreen {
            self.fullscreen = false;
            self.win
        } else {
            self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
            self.monitor
        };
        self.present = true;
        self.tip = None;
        self.tip_btn = None;
        self.pressed = None;
        self.present_hint = Some(Instant::now());
        self.present_mouse_at = Instant::now();
        // Handygröße gleich passend zur erwarteten Fenstergröße (sonst gleitet sie hin)
        self.present_win = area;
        self.present_pw.snap(Layout::present_phone_w(area.x, area.y, self.shape.ratio(), self.landscape));
        self.phone_w = self.present_pw.v;
        self.settings.log("Präsentationsmodus an");
        self.ctx.request_repaint();
    }

    /// Präsentationsmodus abschalten (Zustand), gibt die normale Handybreite für die Rückkehr zurück.
    /// Das Fenster bleibt dabei unverändert (für den direkten Wechsel ins Vollbild).
    fn leave_present_state(&mut self) -> f32 {
        self.present = false;
        self.present_hint = None;
        self.present_tex = None;
        let pw = if self.present_saved_h > 0.0 { self.present_saved_h / self.shape.ratio() } else { self.phone_w };
        self.phone_w = pw;
        self.clamp_to_screen();
        self.ctx.request_repaint();
        self.phone_w
    }

    fn exit_present(&mut self) {
        if !self.present {
            return;
        }
        self.leave_present_state();
        // alte Größe passend zur aktuellen Lage und zum (evtl. neuen) Modell, alte Mitte (falls bekannt;
        // sonst stellt das Fenstersystem die Position her, z. B. unter Wayland)
        self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        if self.settings.topmost {
            self.apply_window_level();
        }
        let s = self.window_size_for(self.landscape);
        self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(s));
        if let Some(c) = self.normal_center {
            let p = c - s / 2.0;
            self.ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(p.x.round(), p.y.round())));
        }
        self.pending = Some((s, Instant::now()));
        self.snap_at = Some(Instant::now() + Duration::from_millis(400));
        self.settings.log("Präsentationsmodus aus");
    }

    /// Präsentationsmodus fortschreiben: Handygröße und Hinweis. Gibt zurück, ob noch etwas läuft.
    fn step_present(&mut self, dt: f32) -> bool {
        if !self.present {
            return false;
        }
        let mut busy = false;
        // Handy füllt die Höhe; bei Drehung oder anderem Modell gleitet die Größe mit,
        // bei neuer Fenstergröße (Vollbild kommt an, anderer Monitor) springt sie
        let target = Layout::present_phone_w(self.win.x, self.win.y, self.shape.ratio(), self.landscape);
        if (self.win - self.present_win).length() > 1.0 {
            self.present_win = self.win;
            self.present_pw.snap(target);
        } else {
            busy |= self.present_pw.step(target, dt, 0.36, 1.0);
        }
        self.phone_w = self.present_pw.v;
        if let Some(t) = self.present_hint {
            if t.elapsed().as_secs_f32() < PRESENT_HINT_SECS {
                busy = true;
            } else {
                self.present_hint = None;
            }
        }
        busy
    }

    /// Sekunden, bis der Mauszeiger ausgeblendet wird (None = gerade nicht nötig, 0 = jetzt ausblenden)
    fn present_cursor_wait(&self) -> Option<f32> {
        if !self.present || !self.hover || self.menu.is_some() || self.press_at.is_some() || self.layout().near_bar(self.mouse) {
            return None;
        }
        Some((PRESENT_CURSOR_SECS - self.present_mouse_at.elapsed().as_secs_f32()).max(0.0))
    }

    fn cursor_hidden(&self) -> bool {
        self.present_cursor_wait() == Some(0.0)
    }

    /// Deckkraft des Hinweises „Esc zum Beenden“: kurz einblenden, stehen lassen, weich ausblenden
    fn present_hint_alpha(&self) -> f32 {
        let Some(t) = self.present_hint.filter(|_| self.present) else { return 0.0 };
        let e = t.elapsed().as_secs_f32();
        (e / 0.25).min(1.0) * (1.0 - ((e - (PRESENT_HINT_SECS - 0.5)) / 0.5).clamp(0.0, 1.0))
    }

    /// Hintergrund-Textur passend zur Fenstergröße (in Pixeln, halbe Auflösung) und zum Stil bereitstellen.
    /// Wird nur bei neuer Größe/neuem Stil berechnet, sonst nur gezeichnet.
    fn present_texture(&mut self, ppp: f32) -> Option<egui::TextureId> {
        if !self.present {
            return None;
        }
        let w = ((self.win.x * ppp).round() as usize).div_ceil(2).max(1);
        let h = ((self.win.y * ppp).round() as usize).div_ceil(2).max(1);
        let key = (w, h, self.settings.present_bg.min(2));
        if self.present_tex.as_ref().is_none_or(|(k, _)| *k != key) {
            let img = ui::present_bg_image(w, h, key.2);
            self.present_tex = Some((key, self.ctx.load_texture("present-bg", img, TextureOptions::LINEAR)));
        }
        self.present_tex.as_ref().map(|(_, t)| t.id())
    }

    // -----------------------------------------------------------------------
    // Leistungsanzeige (Strg + I) und Immer im Vordergrund (Strg + T)
    // -----------------------------------------------------------------------

    /// Leistungsanzeige gerade sichtbar? Nur mit Videobild und nie im Präsentationsmodus (der ist für Aufnahmen)
    fn perf_visible(&self) -> bool {
        self.settings.perf_overlay && !self.present && self.video.is_some()
    }

    /// Leistungsanzeige fortschreiben: etwa zweimal pro Sekunde neue Werte, Text nur bei Änderung neu erzeugen
    fn step_perf(&mut self) {
        if self.toast.as_ref().is_some_and(|(_, until)| Instant::now() >= *until) {
            self.toast = None;
        }
        if !self.perf_visible() {
            self.perf_text = None;
            return;
        }
        let now = Instant::now();
        let mut v = self.perf_values;
        if self.perf_text.is_none() {
            // gerade eingeblendet: alte Messung verwerfen, sofort mit „– fps“ beginnen
            self.perf.reset();
            self.perf.tick(now);
            v.fps = None;
            v.gap_ms = None;
        } else if let Some((fps, gap)) = self.perf.tick(now) {
            v.fps = Some(fps);
            v.gap_ms = gap;
        }
        v.buffer_ms = self.smooth_ns() as f32 / 1e6;
        v.hevc = self.dec_ready.map(|(h, _)| h);
        v.hardware = self.dec_ready.map(|(_, hw)| hw);
        v.en = english();
        v.ko = korean();
        v.size = self.video.unwrap_or((0, 0));
        // Werte auf die angezeigte Genauigkeit runden: kleine Schwankungen erzeugen keinen neuen Text
        let shown = |x: Option<f32>| x.map(|x| x.round());
        let old = self.perf_values;
        let same = self.perf_text.is_some()
            && shown(v.fps) == shown(old.fps)
            && shown(v.gap_ms) == shown(old.gap_ms)
            && v.buffer_ms.round() == old.buffer_ms.round()
            && (v.hevc, v.hardware, v.size, v.en, v.ko) == (old.hevc, old.hardware, old.size, old.en, old.ko);
        if !same {
            self.perf_values = v;
            self.perf_text = Some(leistung::text(&v));
        }
    }

    /// Wartezeit bis zum nächsten Auffrischen der Leistungsanzeige bzw. Ausblenden der Rückmeldung
    fn perf_wait(&self) -> Option<Duration> {
        let toast = self.toast.as_ref().map(|(_, until)| until.saturating_duration_since(Instant::now()) + Duration::from_millis(1));
        let perf = self.perf_visible().then_some(leistung::INTERVAL);
        match (toast, perf) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Kurze Rückmeldung unten im Bild (und im offenen Menü)
    fn show_toast(&mut self, t: String) {
        self.note(t.clone());
        self.toast = Some((t, Instant::now() + Duration::from_millis(1600)));
    }

    fn set_perf_overlay(&mut self, on: bool) {
        if self.settings.perf_overlay == on {
            return;
        }
        self.settings.perf_overlay = on;
        self.settings.save();
        self.settings.log(if on { "Leistungsanzeige an" } else { "Leistungsanzeige aus" });
    }

    fn toggle_perf_overlay(&mut self) {
        let on = !self.settings.perf_overlay;
        self.set_perf_overlay(on);
        let mut t = if on { tr("Leistungsanzeige an", "Performance overlay on") } else { tr("Leistungsanzeige aus", "Performance overlay off") }.to_string();
        if on && self.present {
            t += tr(" (im Präsentationsmodus ausgeblendet)", " (hidden in presentation mode)");
        }
        self.show_toast(t);
    }

    /// Fensterebene setzen (immer im Vordergrund bzw. normal). Nach dem Verlassen von Vollbild/Präsentation
    /// erneut, falls der Fenstermanager sie dabei zurückgesetzt hat.
    fn apply_window_level(&self) {
        let level = if self.settings.topmost { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
        self.ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
    }

    fn set_topmost(&mut self, on: bool) {
        if self.settings.topmost == on {
            return;
        }
        self.settings.topmost = on;
        self.apply_window_level();
        self.settings.save();
        self.settings.log(if on { "Immer im Vordergrund an" } else { "Immer im Vordergrund aus" });
    }

    fn toggle_topmost(&mut self) {
        let on = !self.settings.topmost;
        self.set_topmost(on);
        self.show_toast(if on { tr("Immer im Vordergrund: an", "Always on top: on") } else { tr("Immer im Vordergrund: aus", "Always on top: off") }.into());
    }

    // ---- Minimier-Animation: Inhalt schrumpft Richtung Taskleiste und blendet aus, danach minimieren;
    // beim Wiederherstellen weich einblenden. Das Videobild läuft dabei normal weiter. ----

    /// Minimieren (gelber Knopf): mit kurzer Animation
    fn minimize(&mut self) {
        // läuft schon (z. B. Doppelklick auf den gelben Knopf) oder ist schon minimiert: nichts tun
        if self.min_hidden.is_some() || self.min_anim.as_ref().is_some_and(|a| a.to == 0.0) {
            return;
        }
        self.tip = None;
        self.pressed = None;
        // auch mitten im Einblenden: von der aktuellen Sichtbarkeit aus weiter
        self.min_anim = Some(Anim { from: self.min_v, to: 0.0, start: Instant::now(), dur: MIN_OUT_SECS });
        self.ctx.request_repaint();
    }

    /// Minimier-Animation fortschreiben. `vp` = Fensterzustand, `input` = Taste/Klick in diesem Bild.
    /// Gibt zurück, ob sie noch läuft.
    fn step_minimize(&mut self, minimized: Option<bool>, focused: Option<bool>, input: bool) -> bool {
        if let Some(h) = self.min_hidden.as_mut() {
            h.saw_min |= minimized == Some(true);
            h.saw_unfocus |= focused == Some(false);
            // wiederhergestellt? X11 meldet „nicht mehr minimiert“; sonst Fokus zurück, Eingabe oder Zeit abgelaufen
            // (Wayland sagt nie, ob minimiert – lieber wieder zeichnen als unsichtbar hängen bleiben)
            let back = if h.saw_min {
                minimized == Some(false)
            } else {
                (h.saw_unfocus && focused == Some(true)) || input || h.at.elapsed().as_secs_f32() > MIN_HIDDEN_SECS
            };
            if !back {
                return false;
            }
            self.min_hidden = None;
            self.min_anim = Some(Anim { from: self.min_v, to: 1.0, start: Instant::now(), dur: MIN_IN_SECS });
        }
        let Some(a) = &self.min_anim else { return false };
        let (v, done) = a.value();
        let to = a.to;
        self.min_v = v.clamp(0.0, 1.0);
        if !done {
            return true;
        }
        self.min_anim = None;
        if to == 0.0 {
            // ausgeblendet minimieren; kommt das Fenster zurück, blendet es wieder ein
            self.min_v = 0.0;
            self.min_hidden = Some(MinHidden { at: Instant::now(), saw_min: false, saw_unfocus: false });
            self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        } else {
            self.min_v = 1.0;
        }
        false
    }

    /// Skalierung der Minimier-Animation auf die Ebenen anwenden (Handy/Leiste und Menü)
    fn apply_minimize_fx(&mut self, ctx: &egui::Context, main: egui::LayerId) {
        if self.min_v >= 1.0 && !self.min_applied {
            return;
        }
        let t = if self.min_v >= 1.0 { egui::emath::TSTransform::IDENTITY } else { minimize_transform(self.win.x, self.win.y, self.min_v) };
        for layer in [main, menu::layer_id()] {
            ctx.set_transform_layer(layer, t);
        }
        self.min_applied = self.min_v < 1.0;
    }

    // -----------------------------------------------------------------------
    // Menü
    // -----------------------------------------------------------------------

    fn new_menu(&self) -> MenuState {
        MenuState { page: 0, name: self.settings.name.clone(), note: String::new(), capture: false, capture_present: false, step: 0 }
    }

    /// Gewählte Optionen für das Menü: die Einstellungen (wie unter Windows) plus Hintergrund der Präsentation
    fn menu_chosen(&self) -> [u8; menu::ROWS_N] {
        let mut c = [255u8; menu::ROWS_N];
        c[..9].copy_from_slice(&self.settings.menu_choices());
        c[9] = self.settings.present_bg.min(2);
        c[10] = self.settings.perf_overlay as u8;
        c[11] = self.settings.topmost as u8;
        c
    }

    fn close_menu(&mut self) {
        if self.menu.as_ref().is_some_and(|m| m.page == 2) && !self.settings.setup_done {
            self.settings.setup_done = true;
            self.settings.save();
            self.settings.log("Einrichtungshilfe abgeschlossen");
        }
        self.menu = None;
    }

    fn open_setup(&mut self) {
        if self.mini {
            self.exit_mini();
        }
        let mut m = self.menu.take().unwrap_or_else(|| self.new_menu());
        m.page = 2;
        m.step = 0;
        m.capture = false;
        m.capture_present = false;
        m.note = String::new();
        self.menu = Some(m);
        self.settings.log("Einrichtungshilfe geöffnet");
    }

    fn note(&mut self, t: impl Into<String>) {
        if let Some(m) = self.menu.as_mut() {
            m.note = t.into();
        }
    }

    fn menu_action(&mut self, a: Action) {
        if !matches!(a, Action::MiniKey | Action::PresentKey) {
            if let Some(m) = self.menu.as_mut().filter(|m| m.capture) {
                m.capture = false;
                m.capture_present = false;
                m.note = String::new();
            }
        }
        match a {
            Action::Close => self.close_menu(),
            Action::Name(n) => {
                self.settings.name = n;
                self.apply_settings(true);
            }
            Action::Choice(row, opt) => {
                let mut restart = true;
                match (row, opt) {
                    (0, 0) => self.settings.size = settings::AUTO_SIZE,
                    (0, 1) => self.settings.size = (1920, 1080),
                    (0, 2) => self.settings.size = (2560, 1440),
                    (1, 0) => self.settings.fps = 60,
                    (1, _) => self.settings.fps = 120,
                    (2, o) => {
                        restart = false;
                        self.settings.smooth = o;
                    }
                    (3, o) => {
                        restart = false;
                        self.settings.turn = if o == 0 { -90.0 } else { 90.0 };
                        if self.landscape {
                            let to = self.settings.turn;
                            self.rot_anim = Some(Anim { from: self.angle, to, start: Instant::now(), dur: 0.32 });
                        }
                    }
                    (4, o) => {
                        restart = false;
                        self.settings.media_rotate = o == 1;
                        self.last_size = (0, 0);
                    }
                    (5, o) => self.settings.pin = o == 0,
                    (6, o) => {
                        restart = false;
                        self.settings.updates = o == 0;
                        if self.settings.updates {
                            self.check_for_update();
                        }
                    }
                    (7, o) => self.settings.h265 = o == 1,
                    (8, o) => {
                        restart = false;
                        self.settings.lang = o;
                        apply_language(&self.settings);
                    }
                    (9, o) => {
                        restart = false;
                        self.settings.present_bg = o.min(2);
                    }
                    (10, o) => {
                        restart = false;
                        self.set_perf_overlay(o == 1);
                    }
                    (11, o) => {
                        restart = false;
                        self.set_topmost(o == 1);
                    }
                    _ => restart = false,
                }
                self.apply_settings(restart);
                if (row, opt) == (7, 1) && !self.hevc_ok {
                    self.note(tr("H.265 lässt sich auf diesem Computer nicht abspielen", "H.265 cannot be played on this computer"));
                }
            }
            Action::Color(j) => {
                if let Some(f) = self.shape.model.and_then(|m| m.farben.get(j)).copied() {
                    if let Some(id) = self.settings.last_model.clone() {
                        self.settings.set_color(&id, f.name);
                    }
                    self.set_shape(Shape { color: Some(f), ..self.shape });
                    self.apply_settings(false);
                }
            }
            Action::PairAndroid => match &self.android {
                Some(a) => {
                    let qr = a.start_pairing();
                    self.pair_qr = android::qr_matrix(&qr);
                    self.pair_note = None;
                    self.menu = None;
                    self.settings.log("Android: Koppeln per QR-Code gestartet");
                }
                None => self.note(tr("Android-Werkzeuge fehlen (adb). Bitte neu installieren", "Android tools missing (adb). Please reinstall")),
            },
            Action::FitScreen => self.fit_screen(),
            Action::ResetSize => self.reset_size(),
            Action::Page(p) => {
                if let Some(m) = self.menu.as_mut() {
                    m.page = p;
                }
            }
            Action::Forget => {
                let _ = std::fs::remove_file(self.settings.dir.join("gekoppelte_iphones.txt"));
                self.settings.log("gekoppelte iPhones vergessen");
                self.note(tr("Erledigt: beim nächsten Verbinden wieder PIN", "Done: PIN will be asked again on next connection"));
            }
            Action::OpenFile => sys::open(&self.settings.dir.join("einstellungen.txt")),
            Action::OpenFolder => sys::open(&self.settings.dir),
            Action::MiniKey | Action::PresentKey => {
                let present = a == Action::PresentKey;
                if let Some(m) = self.menu.as_mut() {
                    // nochmal auf dieselbe Zeile: Warten abbrechen; andere Zeile: dort warten
                    let same = m.capture && m.capture_present == present;
                    m.capture = !same;
                    m.capture_present = present && m.capture;
                    m.note = if m.capture { tr("Neues Kürzel drücken · Esc = abbrechen", "Press the new shortcut · Esc = cancel").into() } else { String::new() };
                }
            }
            Action::PresentStart => {
                self.close_menu();
                self.toggle_present();
            }
            Action::Setup => self.open_setup(),
            Action::Report => self.make_report(),
            Action::SetupBack => {
                if let Some(m) = self.menu.as_mut() {
                    m.step = m.step.saturating_sub(1);
                }
            }
            Action::SetupNext => {
                if self.menu.as_ref().is_some_and(|m| m.step + 1 >= menu::SETUP_STEPS) {
                    self.close_menu();
                } else if let Some(m) = self.menu.as_mut() {
                    m.step += 1;
                }
            }
        }
    }

    /// Neues Tastenkürzel für den Mini- bzw. Präsentationsmodus übernehmen (Abschnitt „Fenster“)
    fn capture_key(&mut self, vk: u16, mods: u8) {
        let Some(m) = self.menu.as_mut() else { return };
        if vk == 0x1B {
            m.capture = false;
            m.capture_present = false;
            m.note = String::new();
            return;
        }
        let present = m.capture_present;
        // das jeweils andere änderbare Kürzel ist ebenfalls belegt
        let other = if present { self.settings.mini_key } else { self.settings.present_key };
        let name = key_name((mods, vk));
        if shortcut_taken(mods, vk, other) {
            m.note = tr3(
                "{name} ist schon belegt – bitte ein anderes",
                "{name} is already used – choose another",
                "{name} 단축키는 이미 사용 중입니다 – 다른 키를 선택하세요",
            )
            .replace("{name}", &name);
            return;
        }
        m.capture = false;
        m.capture_present = false;
        let what = if present { tr("Präsentationsmodus", "Presentation mode") } else { tr("Mini-Modus", "Mini mode") };
        m.note = format!("{what}: {name}");
        if present {
            self.settings.present_key = (mods, vk);
        } else {
            self.settings.mini_key = (mods, vk);
        }
        self.settings.save();
        self.settings.log(&format!("Tastenkürzel {}: {name}", if present { "Präsentationsmodus" } else { "Mini-Modus" }));
    }

    fn cancel_pairing(&mut self) {
        if self.pair_qr.is_some() {
            self.settings.log("Android: Koppeln abgebrochen");
        }
        self.pair_qr = None;
        if let Some(a) = &self.android {
            a.cancel_pairing();
        }
    }

    fn apply_settings(&mut self, restart_bridge: bool) {
        self.settings.save();
        let note = if restart_bridge && self.connected {
            tr("Gespeichert. Bitte am iPhone neu verbinden.", "Saved. Please reconnect on the iPhone.")
        } else {
            tr("Gespeichert", "Saved")
        };
        if let Some(m) = self.menu.as_mut() {
            m.name = self.settings.name.clone();
            m.note = note.into();
        }
        if restart_bridge {
            self.bridge = None;
            self.on_disconnected();
            self.start_bridge();
        }
    }

    /// Fehlerbericht als ZIP auf dem Schreibtisch speichern und den Ordner zeigen
    fn make_report(&mut self) {
        let mut extra = vec![];
        extra.push(format!("System: {}", sys::os_version()));
        extra.push(format!("Bildschirm: {:.0}x{:.0} Punkte, Skalierung {:.0} %", self.monitor.x, self.monitor.y, self.ctx.pixels_per_point() * 100.0));
        extra.push(format!("iPhone per USB-Hotspot: {}", if self.usb.load(Ordering::Relaxed) { "ja" } else { "nein" }));
        extra.push(format!("Android-Werkzeuge: {}", if self.android.is_some() { "ja" } else { "nein" }));
        extra.push(format!("Verbunden: {} ({})", if self.connected { "ja" } else { "nein" }, self.client_name.as_deref().unwrap_or("-")));
        extra.push(format!("H.265 verfügbar: {}", if self.hevc_ok { "ja" } else { "nein" }));
        self.settings.log("Fehlerbericht wird erstellt");
        let note = match bericht::create(&self.settings.dir, &extra) {
            Ok(path) => {
                self.settings.log(&format!("Fehlerbericht gespeichert: {}", path.display()));
                if let Some(dir) = path.parent() {
                    sys::open(dir);
                }
                tr("Fehlerbericht auf dem Schreibtisch gespeichert", "Error report saved to the desktop").to_string()
            }
            Err(e) => {
                self.settings.log(&format!("Fehlerbericht fehlgeschlagen: {e}"));
                format!("{} {e}", tr("Fehlerbericht fehlgeschlagen:", "Error report failed:"))
            }
        };
        self.note(note);
    }

    fn press(&mut self, b: Button) {
        match b {
            Button::Minimize => self.minimize(),
            Button::Close => self.quit(),
            Button::Fullscreen => self.toggle_fullscreen(),
            Button::Pause => self.paused = !self.paused,
            Button::Volume => {
                self.muted = !self.muted;
                self.apply_volume();
            }
            Button::Settings => {
                if self.mini {
                    self.exit_mini();
                }
                if self.menu.is_some() {
                    self.close_menu();
                } else {
                    self.menu = Some(self.new_menu());
                }
            }
            Button::Mini => self.toggle_mini(),
            Button::Disconnect => {
                if self.android_on {
                    if let Some(a) = &self.android {
                        a.disconnect();
                    }
                    self.android_on = false;
                    self.on_disconnected();
                } else {
                    self.bridge = None;
                    self.on_disconnected();
                    self.start_bridge();
                }
            }
            Button::Collapse => self.collapsed = !self.collapsed,
            Button::Rotate => {
                if self.media_mode && self.rot_anim.is_none() {
                    self.manual_rot = true;
                    self.toggle_rotation();
                }
            }
        }
    }

    fn quit(&mut self) {
        if !self.quitting {
            self.quitting = true;
            self.save_window();
            self.ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    // -----------------------------------------------------------------------
    // Updates
    // -----------------------------------------------------------------------

    fn update_text(&self) -> Option<String> {
        let l = lang();
        match &*self.update.lock().ok()? {
            update::State::Available(v, _) => Some(match l {
                Lang::De => format!("Update auf {v} installieren"),
                Lang::En => format!("Install update {v}"),
                Lang::Ko => format!("업데이트 {v} 설치"),
            }),
            update::State::Downloading(v) => Some(match l {
                Lang::De => format!("Update {v} wird geladen …"),
                Lang::En => format!("Downloading update {v} …"),
                Lang::Ko => format!("업데이트 {v} 다운로드 중 …"),
            }),
            update::State::Installing => Some(tr("Update wird installiert …", "Installing update …").into()),
            update::State::Failed(_) => Some(tr("Update fehlgeschlagen – nochmal versuchen", "Update failed – try again").into()),
            update::State::None => None,
        }
    }

    fn check_for_update(&self) {
        let shared = self.update.clone();
        let wake = self.wake();
        let log_dir = self.settings.dir.clone();
        let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            let msg = match update::check() {
                Ok(Some((v, url))) => {
                    if let Ok(mut s) = shared.lock() {
                        *s = update::State::Available(v.clone(), url);
                    }
                    format!("Update verfügbar: {v} (installiert: {})", update::VERSION)
                }
                Ok(None) => format!("Version {} ist aktuell", update::VERSION),
                Err(e) => format!("Update-Prüfung: {e}"),
            };
            log_line(&log_dir, &msg);
            wake();
        });
    }

    fn start_update(&mut self) {
        let (url, version, failed) = match &*self.update.lock().unwrap_or_else(|e| e.into_inner()) {
            update::State::Available(v, u) => (Some(u.clone()), v.clone(), false),
            update::State::Failed(_) => (None, String::new(), true),
            _ => (None, String::new(), false),
        };
        let Some(url) = url else {
            if failed {
                if let Ok(mut s) = self.update.lock() {
                    *s = update::State::None;
                }
                self.check_for_update();
            }
            return;
        };
        if let Ok(mut s) = self.update.lock() {
            *s = update::State::Downloading(version.clone());
        }
        self.settings.log(&format!("Update {version} wird geladen"));
        let shared = self.update.clone();
        let wake = self.wake();
        let log_dir = self.settings.dir.clone();
        let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
            let (state, msg) = match update::download_and_run(&url) {
                Ok(()) => (update::State::Installing, "Update wird installiert, SynqX startet neu".to_string()),
                Err(e) => (update::State::Failed(e.clone()), format!("Update fehlgeschlagen: {e}")),
            };
            log_line(&log_dir, &msg);
            if let Ok(mut s) = shared.lock() {
                *s = state;
            }
            wake();
        });
    }

    // -----------------------------------------------------------------------
    // Verbindung
    // -----------------------------------------------------------------------

    fn start_android(&mut self) {
        let Some(tools) = android::find_tools(&sys::exe_dir()) else {
            self.settings.log("Android: adb/scrcpy-Server nicht mitgeliefert, Android aus");
            return;
        };
        let opts = android::Options {
            tools,
            max_fps: self.settings.fps,
            max_size: match self.settings.size {
                (1920, 1080) => 1920,
                (2560, 1440) => 2304,
                _ => 2160,
            },
        };
        let tx = Mutex::new(self.event_tx.clone());
        let wake = self.wake();
        let player = self.player.clone();
        let audio_at = self.audio_at.clone();
        let log_dir = self.settings.dir.clone();
        self.android = Some(android::Watcher::start(
            opts,
            sys::now_ns,
            move |ev| {
                if let Ok(tx) = tx.lock() {
                    let _ = tx.send((ANDROID_GEN, ev));
                }
                wake();
            },
            move |pcm| {
                audio_at.store(sys::now_ns(), Ordering::Relaxed);
                player.push(pcm)
            },
            move |msg| log_line(&log_dir, msg),
        ));
    }

    /// Soll der AirPlay-Dienst H.265 anbieten? (eingestellt, per USB-Kabel oder vom iPhone verlangt)
    fn offer_h265(&self) -> bool {
        let wanted = self.settings.h265 || self.want_h265 || self.usb.load(Ordering::Relaxed);
        wanted && !self.hevc_broken && self.hevc_ok
    }

    fn start_bridge(&mut self) {
        // ein (Neu-)Start ersetzt einen geplanten Neustart; der alte Dienst muss vorher weg (gleicher Port)
        self.restart_at = None;
        self.bridge = None;
        let Some(path) = airplay::find_bridge(&sys::exe_dir()) else {
            self.problem = Some(tr("AirPlay-Dienst (airplay-bridge) nicht gefunden.\nBitte neu installieren.", "AirPlay service (airplay-bridge) not found.\nPlease reinstall.").into());
            self.settings.log("airplay-bridge nicht gefunden");
            return;
        };
        let opts = airplay::Options {
            bridge: path,
            name: self.settings.name.clone(),
            data_dir: self.settings.dir.clone(),
            pin: self.settings.pin,
            size: self.settings.size,
            fps: self.settings.fps,
            h265: self.offer_h265(),
            debug: self.settings.debug_log,
            dll_dirs: vec![],
        };
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.settings.dir.join("airplay.log")).ok();
        self.generation += 1;
        let gen = self.generation;
        let tx = Mutex::new(self.event_tx.clone());
        let wake = self.wake();
        let wake2 = self.wake();
        let player = self.player.clone();
        let audio_at = self.audio_at.clone();
        let result = airplay::Bridge::start(
            &opts,
            log,
            move |ev| {
                if let Ok(tx) = tx.lock() {
                    let _ = tx.send((gen, ev));
                }
                wake();
            },
            move |pcm| {
                // Ton ohne Bild (z. B. Musik per AirPlay): Anzeige einmal aufwecken
                let now = sys::now_ns();
                let before = audio_at.swap(now, Ordering::Relaxed);
                if now.saturating_sub(before) > 2_000_000_000 {
                    wake2();
                }
                player.push(pcm)
            },
        );
        match result {
            Ok(b) => {
                self.bridge = Some(b);
                self.bridge_h265 = opts.h265;
                self.restarts.started(Instant::now());
                // nach wiederholten Abstürzen bleibt der Hinweis stehen, bis der Dienst bereit ist
                self.problem = self.restarts.notice().map(Into::into);
                self.settings.log(if opts.h265 { "AirPlay-Dienst gestartet (mit H.265)" } else { "AirPlay-Dienst gestartet" });
            }
            Err(e) => {
                self.problem = Some(format!("{} {e}", tr("AirPlay-Dienst startet nicht:", "AirPlay service does not start:")));
                self.settings.log(&format!("Start fehlgeschlagen: {e}"));
                self.schedule_bridge_restart();
            }
        }
    }

    /// AirPlay-Dienst abgestürzt, hängend beendet oder Start fehlgeschlagen: mit wachsender
    /// Wartezeit neu starten (2, 4, 8 … höchstens 30 s), damit keine schnelle Schleife entsteht.
    fn schedule_bridge_restart(&mut self) {
        let wait = self.restarts.failed(Instant::now());
        self.restart_at = Some(Instant::now() + wait);
        self.settings.log(&format!("AirPlay-Dienst: neuer Versuch in {} s ({}. Fehlschlag in Folge)", wait.as_secs(), self.restarts.fails()));
    }

    /// Der AirPlay-Dienst hat sich beendet (Lese-Thread meldet Exited)
    fn on_bridge_exited(&mut self, why: &str) {
        self.settings.log(&format!("AirPlay-Dienst beendet: {why}"));
        // absichtlich beendet (z. B. Umstellung auf H.265, Neustart schon geplant) oder App wird beendet
        let planned = self.bridge.is_none() && self.restart_at.is_some();
        if self.quitting || planned {
            return;
        }
        self.bridge = None;
        // ein gerade gespiegeltes Android-Handy hängt nicht am AirPlay-Dienst: nicht trennen
        if !self.android_on {
            self.on_disconnected();
        }
        self.schedule_bridge_restart();
        let note = self.restarts.notice().unwrap_or(tr("AirPlay-Dienst neu starten …", "Restarting AirPlay service …"));
        self.problem = Some(note.into());
    }

    fn apply_volume(&self) {
        self.player.set_volume(if self.muted { 0.0 } else { self.volume });
    }

    fn open_decoder(&mut self, hevc: bool) {
        self.epoch = self.epoch.wrapping_add(1);
        self.worker.send(Cmd::Open { hevc, epoch: self.epoch });
        self.dec_hevc = Some(hevc);
        self.dec_ready = None;
        self.decoder_used = false;
    }

    fn close_decoder(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.worker.send(Cmd::Close { epoch: self.epoch });
        self.dec_hevc = None;
        self.dec_ready = None;
        self.pending_frame = None;
    }

    fn on_disconnected(&mut self) {
        self.vq.clear();
        self.offs.clear();
        self.close_decoder();
        self.dec_recovery.clear();
        self.video = None;
        self.crop = None;
        self.last_size = (0, 0);
        self.media_mode = false;
        self.manual_rot = false;
        self.connected = false;
        self.audio_session = false;
        self.client_name = None;
        self.stream_h265 = false;
        self.decoder_failed = false;
        self.jitter_ns = 17_000_000.0;
        self.paused = false;
        self.stalled = false;
        self.banner = None;
        self.player.flush();
    }

    fn smooth_ns(&self) -> u64 {
        match self.settings.smooth {
            0 => 0,
            1 => self.jitter_ns as u64,
            _ => 40_000_000,
        }
    }

    fn adapt_jitter(&mut self) {
        let Some(base) = self.offs.iter().map(|(_, o)| *o).min() else { return };
        if self.offs.len() < 20 {
            return;
        }
        let mut late: Vec<i64> = self.offs.iter().map(|(_, o)| o - base).collect();
        late.sort_unstable();
        let p95 = late[(late.len() * 95 / 100).min(late.len() - 1)] as f64;
        let target = p95.clamp(8_000_000.0, 70_000_000.0);
        if target > self.jitter_ns {
            self.jitter_ns = target;
        } else {
            self.jitter_ns -= (self.jitter_ns - target) * 0.01;
        }
    }

    fn play_time(&self, remote: u64, arrival: u64) -> u64 {
        let d = self.smooth_ns();
        if d == 0 || remote == 0 {
            return arrival;
        }
        let Some(base) = self.offs.iter().map(|(_, o)| *o).min() else { return arrival };
        (remote as i64 + base).max(0) as u64 + d
    }

    fn next_due(&self) -> Option<u64> {
        self.vq.front().map(|(r, a, _)| self.play_time(*r, *a))
    }

    /// Fällige Pakete (in Reihenfolge) an den Video-Thread geben
    fn drain_video(&mut self) {
        let now = sys::now_ns();
        while let Some((remote, arrival, _)) = self.vq.front() {
            let due = self.play_time(*remote, *arrival) <= now || self.vq.len() > 8;
            if !due {
                break;
            }
            let Some((_, _, data)) = self.vq.pop_front() else { break };
            if self.dec_hevc.is_none() {
                if self.decoder_failed {
                    continue;
                }
                self.open_decoder(self.stream_h265);
            }
            self.decoder_used = true;
            // nach einem Neuaufbau des Decoders: gemerkte Parameter-Sätze voranstellen
            let with_params = match self.dec_recovery.prepare(&data, self.stream_h265) {
                std::borrow::Cow::Owned(v) => Some(v),
                std::borrow::Cow::Borrowed(_) => None,
            };
            let data = with_params.unwrap_or(data);
            self.worker.send(Cmd::Packet(data));
        }
    }

    fn count_frame(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.stat_last {
            self.stat_gap = self.stat_gap.max(now.duration_since(prev).as_secs_f32() * 1000.0);
        }
        self.stat_last = Some(now);
        self.stat_frames += 1;
        self.perf.frame(now);
        let el = self.stat_start.elapsed().as_secs_f32();
        if el >= 10.0 {
            self.settings.log(&format!(
                "Bildrate {:.0}/s, größte Lücke {:.0} ms (davon Netz/iPhone: {:.0} ms), Puffer {:.0} ms",
                self.stat_frames as f32 / el,
                self.stat_gap,
                self.net_gap,
                self.smooth_ns() as f64 / 1e6
            ));
            self.net_gap = 0.0;
            self.stat_start = now;
            self.stat_frames = 0;
            self.stat_gap = 0.0;
        }
    }

    /// Meldungen des Video-Threads und das neueste Bild abholen
    fn collect_video(&mut self) {
        let (frame, notes) = self.worker.take();
        for n in notes {
            match n {
                Note::Ready { epoch, hevc, hardware } if epoch == self.epoch => {
                    self.dec_ready = Some((hevc, hardware));
                    self.settings.log(&format!(
                        "Decoder bereit ({}, Hardware: {})",
                        if hevc { "H.265" } else { "H.264" },
                        if hardware { "ja" } else { "nein" }
                    ));
                }
                Note::Failed { epoch, hevc, error } if epoch == self.epoch => {
                    self.decoder_failed = true;
                    self.dec_hevc = None;
                    self.settings.log(&format!("Video-Decoder: {error}"));
                    if hevc {
                        self.settings.log("H.265 geht nicht, weiter mit H.264");
                        self.hevc_broken = true;
                        self.restart_at = Some(Instant::now() + Duration::from_millis(300));
                        self.bridge = None;
                        self.on_disconnected();
                        self.pair_note = Some((
                            tr("H.265 geht hier nicht", "H.265 does not work here").into(),
                            tr("Es wird H.264 benutzt. Bitte am iPhone neu verbinden.", "Using H.264 instead. Please reconnect on the iPhone.").into(),
                            Instant::now(),
                        ));
                    } else {
                        self.problem = Some(format!("Video-Decoder: {error}"));
                    }
                }
                Note::DecodeError(e) => {
                    // höchstens einmal pro Sekunde ins Protokoll
                    if self.decode_err_at.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                        self.decode_err_at = Some(Instant::now());
                        self.settings.log(&format!("Dekodierfehler: {e}"));
                    }
                    // nur noch Fehler, kein Bild: Decoder frisch anlegen (nicht nach einem fehlgeschlagenen Start)
                    if self.dec_hevc.is_some() && self.dec_recovery.error(Instant::now()) {
                        self.settings.log("Decoder hängt (seit Sekunden nur Fehler), wird neu angelegt");
                        self.open_decoder(self.stream_h265);
                    }
                }
                _ => {}
            }
        }
        if let Some(f) = frame.filter(|f| f.epoch == self.epoch) {
            self.dec_recovery.frame();
            self.count_frame();
            self.pending_frame = Some(f);
        }
    }

    /// Ereignisse vom iPhone/Android abarbeiten
    fn process_events(&mut self) {
        while let Ok((gen, ev)) = self.events.try_recv() {
            let from_android = gen == ANDROID_GEN;
            if gen != self.generation && !from_android {
                continue;
            }
            if from_android {
                match &ev {
                    airplay::Event::Notice(_) => {}
                    airplay::Event::Client { name, .. } if self.connected && !self.android_on => {
                        self.settings.log(&format!("Android-Handy {name} wartet: iPhone spiegelt gerade"));
                        self.android_blocked = true;
                        continue;
                    }
                    airplay::Event::Client { .. } => {
                        self.android_on = true;
                        self.pair_qr = None;
                    }
                    airplay::Event::Disconnected if self.android_blocked => {
                        self.android_blocked = false;
                        continue;
                    }
                    airplay::Event::Disconnected => self.android_on = false,
                    _ if self.android_blocked => continue,
                    _ => {}
                }
            } else if self.android_on
                && matches!(
                    ev,
                    airplay::Event::Client { .. }
                        | airplay::Event::Codec { .. }
                        | airplay::Event::Video { .. }
                        | airplay::Event::Connected
                        | airplay::Event::Disconnected
                        | airplay::Event::Reset
                        | airplay::Event::Volume(_)
                        | airplay::Event::NeedH265
                )
            {
                continue;
            }
            match ev {
                airplay::Event::Notice(n) => {
                    self.notice = n.filter(|t| !t.is_empty());
                    if let Some(a) = &self.android {
                        match a.pairing() {
                            android::Pairing::Done(t) | android::Pairing::Failed(t) => {
                                self.settings.log(&format!("Android: {t}"));
                                self.pair_note = Some((tr("Android kabellos", "Android wireless").into(), t, Instant::now()));
                                self.pair_qr = None;
                                a.cancel_pairing();
                            }
                            android::Pairing::None => self.pair_qr = None,
                            android::Pairing::Waiting { .. } => {}
                        }
                    }
                }
                airplay::Event::Ready(_) => self.problem = None,
                airplay::Event::NeedH265 => {
                    let can = !self.hevc_broken && self.hevc_ok;
                    if can && !self.bridge_h265 {
                        self.settings.log("iPhone verlangt H.265, AirPlay-Dienst startet mit H.265 neu");
                        self.want_h265 = true;
                        self.pair_note = Some((
                            tr("Umstellung auf H.265", "Switching to H.265").into(),
                            tr("Das iPhone schickt H.265. Bitte am iPhone neu verbinden.", "The iPhone sends H.265. Please reconnect on the iPhone.").into(),
                            Instant::now(),
                        ));
                    } else {
                        self.settings.log("iPhone verlangt H.265, das lässt sich auf diesem Computer nicht abspielen");
                        self.need_hevc = true;
                    }
                    self.bridge = None;
                    self.on_disconnected();
                    self.restart_at = Some(Instant::now() + Duration::from_millis(300));
                }
                airplay::Event::Connected => self.connected = true,
                airplay::Event::Stall(on) => {
                    if on && self.connected && !self.stalled {
                        self.settings.log("Verbindung stockt (keine Rückmeldung vom iPhone)");
                        let who = self.client_name.clone().unwrap_or_else(|| "iPhone".into());
                        let t = tr3(
                            "Verbindung unterbrochen – warte auf {who} …",
                            "Connection interrupted – waiting for {who} …",
                            "연결 중단됨 – {who} 응답을 기다리는 중…",
                        )
                        .replace("{who}", &who);
                        self.banner = Some((t, None));
                    } else if !on && self.stalled {
                        self.settings.log("Verbindung wieder da");
                        self.banner = Some((tr("Wieder verbunden", "Reconnected").into(), Some(Instant::now() + Duration::from_secs(2))));
                    }
                    self.stalled = on && self.connected;
                }
                airplay::Event::Disconnected => {
                    let lost = self.stalled.then(|| self.client_name.clone().unwrap_or_else(|| "iPhone".into()));
                    self.on_disconnected();
                    if let Some(who) = lost {
                        self.settings.log("Verbindung verloren (WLAN?), warte auf neue Verbindung");
                        self.lost = Some((who, Instant::now()));
                    }
                }
                airplay::Event::Reset => {
                    self.vq.clear();
                    self.offs.clear();
                    self.close_decoder();
                    self.video = None;
                }
                airplay::Event::Pin(p) => self.pin = Some((p, Instant::now())),
                airplay::Event::Client { model, name, .. } => {
                    self.settings.log(&format!("iPhone: {name} ({model})"));
                    self.lost = None;
                    if !from_android && self.usb.load(Ordering::Relaxed) {
                        self.settings.log("Verbindung über USB-Kabel (Persönlicher Hotspot)");
                    }
                    if !from_android && self.pair_qr.is_some() {
                        self.cancel_pairing();
                    }
                    self.client_name = Some(name);
                    self.connect_at = Some(Instant::now());
                    // Decoder schon jetzt anlegen (spart Zeit beim Verbinden)
                    if self.dec_hevc.is_none() {
                        self.open_decoder(false);
                    }
                    let shape = model_shape(&model, &self.settings, self.shape.aspect);
                    match shape.model {
                        Some(m) => self.settings.log(&format!("Modell erkannt: {} ({})", m.name, shape.color.map(|f| f.name).unwrap_or("-"))),
                        None => self.settings.log(&format!("Modell {model} nicht in der Liste, Rahmen nach Bauform")),
                    }
                    if self.settings.last_model.as_deref() != Some(model.as_str()) {
                        self.settings.last_model = Some(model.clone());
                        self.settings.save();
                    }
                    self.set_shape(shape);
                }
                airplay::Event::Codec { h265, .. } => {
                    self.stream_h265 = h265;
                    self.need_hevc = false;
                    self.decoder_failed = false;
                    self.settings.log(if h265 { "Videoformat: H.265" } else { "Videoformat: H.264" });
                    if self.dec_hevc != Some(h265) || self.decoder_used {
                        self.open_decoder(h265);
                    }
                }
                airplay::Event::Video { data, arrival_ns, remote_ns } => {
                    if self.net_last != 0 && arrival_ns > self.net_last {
                        self.net_gap = self.net_gap.max((arrival_ns - self.net_last) as f32 / 1e6);
                    }
                    self.net_last = arrival_ns;
                    let now = sys::now_ns();
                    let arrival = if now.abs_diff(arrival_ns) > 2_000_000_000 { now } else { arrival_ns };
                    if remote_ns != 0 {
                        self.offs.push_back((arrival, arrival as i64 - remote_ns as i64));
                        while self.offs.front().is_some_and(|(t, _)| arrival.saturating_sub(*t) > 2_000_000_000) {
                            self.offs.pop_front();
                        }
                    }
                    if self.settings.smooth == 1 {
                        self.adapt_jitter();
                    }
                    self.vq.push_back((remote_ns, arrival, data));
                }
                airplay::Event::Volume(v) => {
                    self.volume = v;
                    self.muted = v <= 0.0;
                    self.apply_volume();
                }
                airplay::Event::Exited(why) => self.on_bridge_exited(&why),
            }
        }
        if self.pair_note.as_ref().is_some_and(|(_, _, t)| t.elapsed() > Duration::from_secs(10)) {
            self.pair_note = None;
        }
        if matches!(&self.pin, Some((_, t)) if t.elapsed() > Duration::from_secs(120)) {
            self.pin = None;
        }
        self.drain_video();
        self.collect_video();
    }

    /// Kleinkram je Durchlauf: Hinweise ablaufen lassen, USB-Wechsel, Neustarts
    fn housekeeping(&mut self) {
        if self.banner.as_ref().is_some_and(|(_, until)| until.is_some_and(|t| Instant::now() >= t)) {
            self.banner = None;
        }
        if self.lost.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(600)) {
            self.lost = None;
        }
        let usb = self.usb.load(Ordering::Relaxed);
        if usb != self.usb_logged {
            self.usb_logged = usb;
            self.settings.log(if usb { "iPhone-Hotspot per USB-Kabel erkannt" } else { "USB-Hotspot nicht mehr da" });
            self.h265_check = true;
            if !usb {
                self.need_hevc = false;
            }
        }
        if self.h265_check && !self.connected && !self.android_on && self.bridge.is_some() && self.restart_at.is_none() {
            self.h265_check = false;
            let want = self.offer_h265();
            if want != self.bridge_h265 {
                self.settings.log(if want { "AirPlay-Dienst startet mit H.265 neu (USB-Kabel)" } else { "AirPlay-Dienst startet ohne H.265 neu" });
                self.bridge = None;
                self.start_bridge();
            }
        }
        // Während gespiegelt wird: kein Standby, kein Bildschirmschoner
        self.awake.set(self.video.is_some());
        if !self.connected && self.video.is_none() && self.landscape && self.rot_anim.is_none() {
            self.toggle_rotation();
        }
        if let Some(t) = self.restart_at {
            if Instant::now() >= t {
                self.restart_at = None;
                self.start_bridge();
            }
        }
        if matches!(&*self.update.lock().unwrap_or_else(|e| e.into_inner()), update::State::Installing) {
            self.quit();
        }
    }

    /// Neues Bild hochladen und Lage/Form daraus ableiten
    fn show_frame(&mut self, f: video::Frame) {
        if let Some(t) = self.connect_at.take() {
            self.settings.log(&format!("Erstes Bild {} ms nach der Verbindungsanfrage", t.elapsed().as_millis()));
        }
        self.pin = None;
        self.connected = true;
        self.lost = None;
        if self.menu.as_ref().is_some_and(|m| m.page == 2) {
            self.close_menu();
        }
        if self.paused && self.video.is_some() {
            return;
        }
        let (w, h) = (f.width, f.height);
        match &mut self.texture {
            Some(t) => t.set(f.image, TextureOptions::LINEAR),
            None => self.texture = Some(self.ctx.load_texture("video", f.image, TextureOptions::LINEAR)),
        }
        self.video = Some((w, h));
        let landscape = w > h;
        let aspect = w.max(h) as f32 / w.min(h).max(1) as f32;
        if self.last_size != (w, h) {
            self.last_size = (w, h);
            self.settings.log(&format!("Bildgröße {w}x{h} (Form {:.3}, Rahmen {:.3})", aspect, self.shape.aspect));
        }
        let faltbar = self.shape.model.and_then(|m| m.innen.map(|i| (m.aussen.aspect(), i.aspect())));
        if let Some((ao, ai)) = faltbar {
            let inner = (aspect - ai).abs() < (aspect - ao).abs();
            let soll = if inner { ai } else { ao };
            if (aspect - soll).abs() < 0.03 && (inner != self.shape.inner || (aspect - self.shape.aspect).abs() > 0.005) {
                self.settings.log(if inner { "iPhone aufgeklappt" } else { "iPhone zugeklappt" });
                self.set_shape(Shape { inner, aspect, ..self.shape });
            }
        } else if !landscape && aspect > 1.6 && (aspect - self.shape.aspect).abs() > 0.01 {
            self.set_shape(Shape { aspect, ..self.shape });
        }
        let tol = if faltbar.is_some() { 0.02 } else { 0.06 };
        let phone_shape = (aspect - self.shape.aspect).abs() < tol;
        self.media_mode = !phone_shape;
        if phone_shape {
            self.manual_rot = false;
            self.crop = None;
            if landscape != self.landscape && self.rot_anim.is_none() {
                self.toggle_rotation();
            }
        } else {
            if f.crop.is_some() {
                self.crop = f.crop;
            }
            if self.settings.media_rotate && !self.manual_rot && self.rot_anim.is_none() {
                if let Some([_, _, cw, ch]) = self.crop {
                    let r = cw / ch.max(1.0);
                    let want = if r > 1.15 { Some(true) } else if r < 0.87 { Some(false) } else { None };
                    if want.is_some_and(|w| w != self.landscape) {
                        self.toggle_rotation();
                    }
                }
            }
        }
    }

    fn clamp_to_screen(&mut self) {
        let work = self.work_area();
        let (w, h) = Layout::window_size(self.phone_w, self.shape.ratio(), self.landscape);
        let k = (work.height() / h).min(work.width() / w).min(1.0);
        if k < 1.0 {
            self.phone_w = (self.phone_w * k).max(MIN_PW);
        }
    }

    /// Neue Gehäuseform: Handyhöhe bleibt gleich, Fenster passt sich an
    fn set_shape(&mut self, shape: Shape) {
        let same_model = shape.model.map(|m| m.name) == self.shape.model.map(|m| m.name);
        if shape.style == self.shape.style && same_model && shape.inner == self.shape.inner && (shape.aspect - self.shape.aspect).abs() < 0.001 {
            self.shape = shape;
            return;
        }
        if same_model && shape.inner != self.shape.inner {
            // Faltbares iPhone auf-/zugeklappt: echte Größenverhältnisse (mm) beibehalten
            let old_mm = self.shape.display().map(|d| d.w).unwrap_or(1.0);
            let new_mm = shape.display().map(|d| d.w).unwrap_or(1.0);
            self.phone_w *= new_mm / old_mm;
            self.shape = shape;
        } else {
            let old_h = self.phone_w * self.shape.ratio();
            self.shape = shape;
            self.phone_w = old_h / shape.ratio();
        }
        self.clamp_to_screen();
        if self.mini {
            self.resize_mini();
        } else if !self.fullscreen && !self.present && self.rot_anim.is_none() {
            let s = self.window_size_for(self.landscape);
            self.resize_centered(s);
        }
    }

    // -----------------------------------------------------------------------
    // Eingaben
    // -----------------------------------------------------------------------

    fn click(&mut self, p: Pos2) {
        self.pressed = None;
        self.tip = None;
        let l = self.layout();
        if l.mini_exit_hit(p) {
            self.exit_mini();
        } else if l.update_rect().is_some_and(|r| r.contains(p)) {
            self.start_update();
        } else if let Some(b) = l.button_at(p) {
            self.press(b);
        } else if self.pair_qr.is_some() && self.menu.is_none() {
            self.cancel_pairing();
        }
    }

    fn double_click(&mut self) {
        if self.mini {
            self.exit_mini();
        } else {
            self.toggle_fullscreen();
        }
    }

    fn key(&mut self, vk: u16, mods: u8) {
        if self.menu.as_ref().is_some_and(|m| m.capture) {
            return self.capture_key(vk, mods);
        }
        let esc = vk == 0x1B;
        if esc && self.menu.as_ref().is_some_and(|m| m.page == 1) {
            if let Some(m) = self.menu.as_mut() {
                m.page = 0;
            }
            return;
        }
        if esc && self.menu.is_some() {
            return self.close_menu();
        }
        if esc && self.pair_qr.is_some() {
            return self.cancel_pairing();
        }
        if esc && self.mini {
            return self.exit_mini();
        }
        if esc && self.present {
            return self.exit_present();
        }
        if (mods, vk) == self.settings.mini_key {
            return self.toggle_mini();
        }
        if (mods, vk) == self.settings.present_key {
            return self.toggle_present();
        }
        if mods & settings::MOD_CTRL != 0 && mods & settings::MOD_ALT == 0 {
            match vk {
                0x30 => self.reset_size(),
                0x46 => self.fit_screen(),
                0xBC => self.press(Button::Settings),
                // Strg+Q beenden
                0x51 => self.quit(),
                // Strg + I: Leistungsanzeige, Strg + T: immer im Vordergrund
                0x49 => self.toggle_perf_overlay(),
                0x54 => self.toggle_topmost(),
                _ => {}
            }
            return;
        }
        if mods & (settings::MOD_CTRL | settings::MOD_ALT) == 0 {
            match vk {
                0x4D => {
                    self.muted = !self.muted;
                    self.apply_volume();
                }
                0x20 => self.paused = !self.paused,
                0x7A => self.toggle_fullscreen(),
                0x1B if self.fullscreen => self.toggle_fullscreen(),
                _ => {}
            }
        }
    }

    /// Mausrad: Strg = Fenster größer/kleiner, über 🔊 = Lautstärke
    fn wheel(&mut self, notches: f32, resize: bool) {
        if notches == 0.0 {
            return;
        }
        let k = 1.06f32.powf(notches);
        if resize && self.mini {
            self.mini_w = (self.mini_w * k).clamp(80.0, 4000.0);
            self.resize_mini();
            self.save_mini();
        } else if resize && !self.fullscreen && !self.present {
            let work = self.work_area();
            let max_h = work.height() - 56.0;
            let max_pw = if self.landscape { max_h } else { max_h / self.shape.ratio() };
            self.phone_w = (self.phone_w * k).clamp(MIN_PW, max_pw.max(MIN_PW));
            let s = self.window_size_for(self.landscape);
            self.resize_centered(s);
            self.save_window();
        } else if !resize && self.layout().button_at(self.mouse) == Some(Button::Volume) {
            self.volume = (self.volume + notches * 0.05).clamp(0.0, 1.0);
            self.muted = false;
            self.apply_volume();
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let (events, hover_pos, pressed, released, down, vp) = ctx.input(|i| {
            (i.events.clone(), i.pointer.hover_pos(), i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.primary_down(), i.viewport().clone())
        });
        if let Some(m) = vp.monitor_size.filter(|m| m.x > 100.0 && m.y > 100.0) {
            self.monitor = m;
        }
        if let Some(r) = vp.outer_rect {
            self.outer = Some(r);
        }
        if vp.close_requested() && !self.quitting {
            // Fenster vom System geschlossen (z. B. Abmelden): Zustand speichern
            self.quitting = true;
            self.save_window();
        }
        // Fenstergröße: von uns angefordert oder vom Benutzer gezogen?
        let size = ctx.content_rect().size();
        if (size - self.win).length() > 0.5 {
            let ours = self.pending.is_some_and(|(s, _)| (s - size).length() < 2.0);
            self.win = size;
            if ours {
                self.pending = None;
            } else if self.pending.is_none() && !self.fullscreen && !self.present && self.rot_anim.is_none() && self.started {
                if self.mini {
                    self.mini_w = size.x.min(size.y).max(40.0);
                } else {
                    self.phone_w = Layout::phone_w_from_window(size.x, size.y, self.shape.ratio(), self.landscape);
                }
                self.snap_at = Some(Instant::now() + Duration::from_millis(300));
            }
        }
        if self.pending.is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(800)) {
            self.pending = None;
        }
        if self.snap_at.is_some_and(|t| Instant::now() >= t) && !down {
            self.snap_at = None;
            self.snap_window();
        }

        // Maus
        let l = self.layout();
        match hover_pos {
            Some(p) => {
                if p != self.mouse {
                    self.present_mouse_at = Instant::now();
                }
                self.mouse = p;
                self.hover = true;
                let b = l.button_at(p);
                if b != self.tip.map(|(b, _)| b) {
                    self.tip = b.map(|b| (b, Instant::now()));
                }
            }
            None if self.hover && !down => {
                self.pressed = None;
                self.tip = None;
                self.hover = false;
                self.mouse = pos2(-1.0, -1.0);
            }
            None => {}
        }
        let over_menu = self.menu.is_some() && self.menu_rect.is_some_and(|r| r.contains(self.mouse));
        let hit = if over_menu { Hit::Client } else { l.hit_test(self.mouse, self.menu_rect.filter(|_| self.menu.is_some())) };
        match hit {
            Hit::Resize(e) => ctx.set_cursor_icon(resize_cursor(e)),
            _ if !over_menu && (l.button_at(self.mouse).is_some() || l.update_rect().is_some_and(|r| r.contains(self.mouse)) || l.mini_exit_hit(self.mouse)) => {
                ctx.set_cursor_icon(CursorIcon::PointingHand)
            }
            _ => {}
        }
        if pressed && self.hover && !over_menu {
            let p = self.mouse;
            match hit {
                Hit::Resize(e) => {
                    if let Some(d) = resize_dir(e) {
                        ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
                    }
                    self.press_at = None;
                }
                h => {
                    self.press_at = Some((p, h));
                    self.pressed = l.button_at(p);
                }
            }
        }
        // Ziehen am Handy: erst ab ein paar Punkten Bewegung, damit Doppelklick weiter geht
        if let Some((p0, Hit::Caption)) = self.press_at {
            if down && self.mouse.distance(p0) > 3.0 {
                self.press_at = None;
                self.last_click = None;
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                // Position nach dem Ziehen merken
                self.snap_at = Some(Instant::now() + Duration::from_millis(300));
            }
        }
        if released {
            if let Some((p0, h)) = self.press_at.take() {
                if self.mouse.distance(p0) <= 6.0 {
                    let double = self.last_click.is_some_and(|(t, q)| t.elapsed() < Duration::from_millis(450) && q.distance(p0) < 8.0);
                    if h == Hit::Caption && double {
                        self.last_click = None;
                        self.double_click();
                    } else {
                        self.last_click = Some((Instant::now(), p0));
                        self.click(p0);
                    }
                }
            }
            self.pressed = None;
        }

        // Tastatur und Mausrad
        for ev in events {
            match ev {
                Event::Key { key, pressed: true, repeat: false, modifiers, .. } => {
                    let capturing = self.menu.as_ref().is_some_and(|m| m.capture);
                    if typing && !capturing {
                        continue;
                    }
                    if let Some(vk) = vk_from_key(key) {
                        self.key(vk, mods_bits(modifiers));
                    }
                }
                Event::MouseWheel { unit, delta, modifiers, .. } if !over_menu => {
                    let notches = match unit {
                        egui::MouseWheelUnit::Line => delta.y,
                        egui::MouseWheelUnit::Page => delta.y * 3.0,
                        egui::MouseWheelUnit::Point => delta.y / 40.0,
                    };
                    self.wheel(notches, modifiers.ctrl);
                }
                _ => {}
            }
        }
    }

    // -----------------------------------------------------------------------
    // Animationen und Zeichnen
    // -----------------------------------------------------------------------

    /// Animationen fortschreiben. Gibt zurück, ob noch etwas läuft.
    fn animate(&mut self) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let mut busy = self.tip.is_some_and(|(_, t)| t.elapsed().as_secs_f32() < 0.7);
        busy |= self.step_present(dt);
        self.step_perf();
        if let Some(a) = &self.rot_anim {
            let (v, done) = a.value();
            self.angle = v;
            if done {
                self.rot_anim = None;
                if !self.fullscreen && !self.mini && !self.present {
                    let s = self.window_size_for(self.landscape);
                    self.resize_centered(s);
                }
            } else {
                busy = true;
            }
        }
        let l = self.layout();
        let hovered = if self.hover { l.button_at(self.mouse) } else { None };
        let f = &mut self.fx;
        for (i, b) in ui::BUTTONS.iter().enumerate() {
            busy |= f.hover[i].step((hovered == Some(*b)) as u8 as f32, dt, 0.28, 1.0);
            let down = self.pressed == Some(*b) && hovered == Some(*b);
            busy |= if down { f.press[i].step(1.0, dt, 0.16, 1.0) } else { f.press[i].step(0.0, dt, 0.34, 0.55) };
        }
        let tl = matches!(hovered, Some(Button::Close | Button::Minimize | Button::Fullscreen));
        busy |= f.tl.step(tl as u8 as f32, dt, 0.25, 1.0);
        busy |= f.collapse.step(self.collapsed as u8 as f32, dt, 0.42, 0.86);
        busy |= f.pause.step(self.paused as u8 as f32, dt, 0.32, 0.8);
        busy |= f.volume.step(if self.muted { 0.0 } else { self.volume }, dt, 0.25, 1.0);
        busy |= f.intro.step(1.0, dt, 0.6, 0.78);
        if self.video.is_some() {
            busy |= f.video_in.step(1.0, dt, 0.5, 1.0);
        } else {
            f.video_in.snap(0.0);
        }
        let open = self.menu.is_some();
        if let Some(m) = &self.menu {
            self.menu_ghost = Some(m.clone());
        }
        busy |= f.menu.step(open as u8 as f32, dt, if open { 0.42 } else { 0.24 }, if open { 0.8 } else { 1.0 });
        if !open && f.menu.v <= 0.01 {
            self.menu_ghost = None;
        }
        let tip_on = self.tip.is_some_and(|(_, t)| t.elapsed().as_secs_f32() > 0.5);
        if let Some((b, _)) = self.tip {
            if tip_on {
                self.tip_btn = Some(b);
            }
        }
        busy |= f.tip.step(tip_on as u8 as f32, dt, if tip_on { 0.28 } else { 0.18 }, 1.0);
        if !tip_on && f.tip.v <= 0.01 {
            self.tip_btn = None;
        }
        let near = self.fullscreen && l.near_bar(self.mouse);
        let target = if self.present {
            // Präsentationsmodus: Leiste nur, wenn die Maus an den rechten Rand kommt
            if self.hover && l.near_bar(self.mouse) { 1.0 } else { 0.0 }
        } else if self.hover && !self.fullscreen || near {
            1.0
        } else if self.fullscreen || self.mini {
            0.0
        } else {
            0.18
        };
        let diff = target - self.bar_alpha;
        if diff.abs() > 0.005 {
            self.bar_alpha += diff * (1.0 - (-dt * 10.0).exp());
            busy = true;
        } else {
            self.bar_alpha = target;
        }
        busy
    }

    fn message(&self) -> (String, String) {
        let last_audio = self.audio_at.load(Ordering::Relaxed);
        let audio_now = self.connected && sys::now_ns().saturating_sub(last_audio) < 2_000_000_000;
        let name = &self.settings.name;
        let l = lang();
        if let Some(p) = &self.problem {
            return (tr("Problem", "Problem").to_string(), p.clone());
        }
        if self.connected {
            let who = self.client_name.clone().unwrap_or_else(|| "iPhone".into());
            return if self.stalled {
                match l {
                    Lang::De => ("Verbindung unterbrochen".into(), format!("Warte auf {who} …\nIst das WLAN wieder da?")),
                    Lang::En => ("Connection interrupted".into(), format!("Waiting for {who} …\nIs the Wi-Fi back?")),
                    Lang::Ko => ("연결 중단됨".into(), format!("{who} 응답을 기다리는 중…\nWi-Fi가 다시 연결됐나요?")),
                }
            } else if audio_now {
                match l {
                    Lang::De => (format!("Ton von {who}"), "Es wird nur Ton übertragen".into()),
                    Lang::En => (format!("Audio from {who}"), "Only audio is being streamed".into()),
                    Lang::Ko => (format!("{who}의 소리"), "소리만 전송되고 있습니다".into()),
                }
            } else if self.audio_session {
                match l {
                    Lang::De => (format!("Verbunden mit {who}"), "Ton pausiert. Warte auf Bild oder Ton …".into()),
                    Lang::En => (format!("Connected to {who}"), "Audio paused. Waiting for picture or sound …".into()),
                    Lang::Ko => (format!("{who}에 연결됨"), "소리가 일시 정지되었습니다. 화면이나 소리를 기다리는 중…".into()),
                }
            } else {
                match l {
                    Lang::De => (format!("Verbinde mit {who} …"), "Gleich geht's los".into()),
                    Lang::En => (format!("Connecting to {who} …"), "Almost there".into()),
                    Lang::Ko => (format!("{who}에 연결하는 중…"), "거의 다 됐습니다".into()),
                }
            };
        }
        if let Some((title, t, _)) = self.pair_note.as_ref().filter(|(_, _, at)| at.elapsed() < Duration::from_secs(10)) {
            return (title.clone(), t.clone());
        }
        if let Some((who, _)) = self.lost.as_ref().filter(|_| self.bridge.is_some()) {
            return match l {
                Lang::De => ("Verbindung verloren".into(), format!("SynqX ist wieder bereit.\nAm {who}: Bildschirmsynchronisierung → {name}")),
                Lang::En => ("Connection lost".into(), format!("SynqX is ready again.\nOn {who}: Screen Mirroring → {name}")),
                Lang::Ko => ("연결 끊김".into(), format!("SynqX가 다시 준비되었습니다.\n{who}에서: 화면 미러링 → {name}")),
            };
        }
        if let Some(n) = &self.notice {
            return (tr("Android-Handy", "Android phone").to_string(), n.clone());
        }
        if self.bridge.is_some() && self.need_hevc {
            return match l {
                Lang::De => ("iPhone schickt H.265".into(), "Dieser Computer kann H.265 nicht abspielen.\nOhne Kabel per WLAN verbinden".into()),
                Lang::En => ("iPhone sends H.265".into(), "This computer cannot play H.265.\nConnect without cable over Wi-Fi".into()),
                Lang::Ko => ("iPhone이 H.265로 전송합니다".into(), "이 컴퓨터에서는 H.265를 재생할 수 없습니다.\n케이블 없이 Wi-Fi로 연결하세요".into()),
            };
        }
        if self.bridge.is_some() {
            let usb = self.usb.load(Ordering::Relaxed);
            return match (l, usb) {
                (Lang::De, false) => ("Warte auf iPhone …".into(), format!("Kontrollzentrum → Bildschirmsynchronisierung → {name}")),
                (Lang::En, false) => ("Waiting for iPhone …".into(), format!("Control Center → Screen Mirroring → {name}")),
                (Lang::Ko, false) => ("iPhone을 기다리는 중…".into(), format!("제어 센터 → 화면 미러링 → {name}")),
                (Lang::De, true) => ("iPhone per USB-Kabel erkannt".into(), format!("Kontrollzentrum → Bildschirmsynchronisierung → {name}\nDas Bild kommt übers Kabel")),
                (Lang::En, true) => ("iPhone connected via USB".into(), format!("Control Center → Screen Mirroring → {name}\nThe picture comes over the cable")),
                (Lang::Ko, true) => ("USB 케이블로 iPhone 연결됨".into(), format!("제어 센터 → 화면 미러링 → {name}\n화면은 케이블로 전송됩니다")),
            };
        }
        (tr("Starte …", "Starting …").to_string(), String::new())
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ppp = ui.ctx().pixels_per_point();
        let present_bg = self.present_texture(ppp);
        let layout = self.layout();
        let last_audio = self.audio_at.load(Ordering::Relaxed);
        if self.connected && self.video.is_none() && sys::now_ns().saturating_sub(last_audio) < 2_000_000_000 {
            self.audio_session = true;
        }
        let fx = self.fx.values();
        let state = ui::DrawState {
            fx,
            pair_qr: self.pair_qr.as_ref(),
            angle: self.angle,
            turn: self.settings.turn,
            landscape: self.landscape,
            paused: self.paused,
            volume: if self.muted { 0.0 } else { self.volume },
            muted: self.muted,
            bar_alpha: self.bar_alpha,
            can_rotate: self.media_mode,
            tooltip: self.tip_btn.map(|b| (b, fx.tip.clamp(0.0, 1.0))),
            fullscreen_on: self.fullscreen,
            video: self.video.and_then(|(w, h)| self.texture.as_ref().map(|t| (t.id(), w, h))),
            crop: self.crop,
            message: self.message(),
            pin: if self.video.is_none() { self.pin.as_ref().map(|p| p.0.clone()) } else { None },
            update: if self.video.is_none() { self.update_text() } else { None },
            update_hover: layout.update_rect().is_some_and(|r| r.contains(self.mouse)),
            pair_hover: self.pair_qr.is_some() && self.menu.is_none() && layout.pair_close_hit(self.mouse),
            // kurze Rückmeldung (Strg + I / Strg + T) vor dem Verbindungs-Hinweis
            banner: match &self.toast {
                Some((t, until)) if Instant::now() < *until => Some(t.clone()),
                _ => self.banner.as_ref().filter(|_| self.video.is_some()).map(|(t, _)| t.clone()),
            },
            mini_hover: layout.mini_exit_hit(self.mouse),
            mini_tip: format!("{} ({})", tr("Mini-Modus", "Mini mode"), key_name(self.settings.mini_key)),
            present_style: self.settings.present_bg,
            present_bg,
            present_hint: self.present_hint_alpha(),
            perf: self.perf_text.as_deref(),
        };
        // Minimier-Animation: alles weich ausblenden (die Skalierung kommt über die Ebenen, siehe apply_minimize_fx)
        let min_a = self.min_v.clamp(0.0, 1.0);
        ui.set_opacity(min_a);
        ui::draw(ui.painter(), &layout, &state, ppp);

        // Einstellungsmenü (beim Schließen weich ausblenden)
        let menu_a = fx.menu.clamp(0.0, 1.0);
        let open = self.menu.is_some();
        if open || (self.menu_ghost.is_some() && menu_a > 0.01) {
            let colors: Vec<(&str, u32)> = self.shape.model.map(|m| m.farben.iter().map(|f| (f.name, f.rand)).collect()).unwrap_or_default();
            let info = menu::Info {
                chosen: self.menu_chosen(),
                model: self.shape.model.map(|m| m.name),
                colors,
                color: self.shape.color.map(|f| f.name),
                mini_key: key_name(self.settings.mini_key),
                present_key: key_name(self.settings.present_key),
                present_on: self.present,
                airplay_name: self.settings.name.clone(),
                has_android: self.android.is_some(),
            };
            let area = layout.menu_area();
            let ctx = ui.ctx().clone();
            let mut st = if open { self.menu.take() } else { self.menu_ghost.clone() };
            if let Some(m) = st.as_mut() {
                let (acts, rect) = menu::show(&ctx, area, m, &info, if open { menu_a.max(0.05) } else { menu_a } * min_a);
                if open {
                    self.menu = st;
                    self.menu_rect = Some(rect);
                    for a in acts {
                        self.menu_action(a);
                    }
                }
            }
        } else {
            self.menu_rect = None;
        }
    }

    /// Wann neu gezeichnet werden muss
    fn schedule(&self, busy: bool) {
        if busy || self.pending_frame.is_some() {
            self.ctx.request_repaint();
            return;
        }
        let mut wait = Duration::from_secs(3600);
        if let Some(due) = self.next_due() {
            wait = wait.min(Duration::from_nanos(due.saturating_sub(sys::now_ns())));
        }
        if self.restart_at.is_some() || self.snap_at.is_some() || self.pending.is_some() {
            wait = wait.min(Duration::from_millis(100));
        }
        // ausgeblendet minimiert: regelmäßig nachsehen, ob das Fenster wieder da ist
        if self.min_hidden.is_some() {
            wait = wait.min(Duration::from_millis(150));
        }
        // Präsentationsmodus: rechtzeitig aufwachen, um den Mauszeiger auszublenden
        if let Some(s) = self.present_cursor_wait().filter(|s| *s > 0.0) {
            wait = wait.min(Duration::from_secs_f32(s + 0.02));
        }
        // Leistungsanzeige auffrischen, Rückmeldung rechtzeitig ausblenden
        if let Some(d) = self.perf_wait() {
            wait = wait.min(d);
        }
        if self.pin.is_some() || self.pair_note.is_some() || self.banner.is_some() || self.pair_qr.is_some() || (self.connected && self.video.is_none()) || self.update_text().is_some() {
            wait = wait.min(Duration::from_secs(1));
        }
        self.ctx.request_repaint_after(wait);
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.started {
            // Fenstergröße und Bildschirm kennen wir erst jetzt
            let (size, mon, outer) = ctx.input(|i| (i.viewport().inner_rect.map(|r| r.size()), i.viewport().monitor_size, i.viewport().outer_rect));
            self.win = size.unwrap_or_else(|| ctx.content_rect().size());
            if let Some(m) = mon.filter(|m| m.x > 100.0 && m.y > 100.0) {
                self.monitor = m;
            }
            self.outer = outer;
            self.start();
        }
        self.process_events();
        self.housekeeping();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_input(&ctx);
        if let Some(f) = self.pending_frame.take() {
            self.show_frame(f);
        }
        let mut busy = self.animate();
        // Minimier-Animation: Fensterzustand und Eingaben (Taste/Klick = Fenster ist sichtbar)
        let (minimized, focused, input) = ctx.input(|i| {
            let input = i.events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::PointerButton { pressed: true, .. }));
            (i.viewport().minimized, i.viewport().focused, input)
        });
        busy |= self.step_minimize(minimized, focused, input);
        self.draw(ui);
        self.apply_minimize_fx(&ctx, ui.layer_id());
        // Präsentationsmodus: Mauszeiger nach 2 s Stillstand ausblenden (kommt mit der nächsten Bewegung wieder)
        if self.cursor_hidden() {
            ctx.set_cursor_icon(CursorIcon::None);
        }
        self.schedule(busy);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.quitting = true;
        self.save_window();
        self.awake.set(false);
        self.bridge = None;
        self.settings.log("Beendet");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasten_wie_unter_windows() {
        assert_eq!(vk_from_key(Key::M), Some(0x4D));
        assert_eq!(vk_from_key(Key::Num0), Some(0x30));
        assert_eq!(vk_from_key(Key::F11), Some(0x7A));
        assert_eq!(vk_from_key(Key::Comma), Some(0xBC));
        assert_eq!(vk_from_key(Key::Space), Some(0x20));
        assert_eq!(vk_from_key(Key::Escape), Some(0x1B));
        // Standard-Kürzel für den Mini-Modus aus settings.rs
        assert_eq!(settings::MINI_KEY_DEFAULT, (settings::MOD_CTRL, vk_from_key(Key::M).unwrap()));
    }

    #[test]
    fn kuerzel_namen() {
        airplay::lang::set_english(true);
        let n = key_name((settings::MOD_CTRL | settings::MOD_SHIFT, 0x4D));
        assert!(n.ends_with("+ M"), "{n}");
        assert_eq!(vk_label(0x7A), "F11");
    }

    #[test]
    fn kuerzel_konflikte() {
        use settings::{MINI_KEY_DEFAULT, MOD_ALT, MOD_CTRL, MOD_SHIFT, PRESENT_KEY_ALT, PRESENT_KEY_DEFAULT};
        // das jeweils andere änderbare Kürzel ist belegt
        assert!(shortcut_taken(MOD_CTRL, 0x4D, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_CTRL, 0x50, PRESENT_KEY_DEFAULT));
        // feste Kürzel der App
        assert!(shortcut_taken(0, 0x20, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(0, 0x7A, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(0, 0x1B, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_CTRL, 0x46, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_CTRL, 0xBC, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_CTRL, 0x51, MINI_KEY_DEFAULT));
        // Standard-Kürzel stören sich und die festen Kürzel nicht
        assert!(!shortcut_taken(PRESENT_KEY_DEFAULT.0, PRESENT_KEY_DEFAULT.1, MINI_KEY_DEFAULT));
        assert!(!shortcut_taken(MINI_KEY_DEFAULT.0, MINI_KEY_DEFAULT.1, PRESENT_KEY_DEFAULT));
        assert!(!shortcut_taken(PRESENT_KEY_ALT.0, PRESENT_KEY_ALT.1, MINI_KEY_DEFAULT));
        assert!(!shortcut_taken(MOD_CTRL | MOD_SHIFT, 0x4D, MINI_KEY_DEFAULT));
        assert!(!shortcut_taken(MOD_ALT, 0x50, MINI_KEY_DEFAULT));
        // Strg + P ist auch unter Linux der Tastencode aus settings.rs
        assert_eq!(PRESENT_KEY_DEFAULT, (MOD_CTRL, vk_from_key(Key::P).unwrap()));
        // feste Kürzel Leistungsanzeige (Strg + I) und Immer im Vordergrund (Strg + T), Tastencodes wie unter Windows
        assert_eq!(settings::PERF_KEY, (MOD_CTRL, vk_from_key(Key::I).unwrap()));
        assert_eq!(settings::TOPMOST_KEY, (MOD_CTRL, vk_from_key(Key::T).unwrap()));
        for k in [settings::PERF_KEY, settings::TOPMOST_KEY] {
            assert!(shortcut_taken(k.0, k.1, MINI_KEY_DEFAULT));
            assert!(shortcut_taken(k.0, k.1, PRESENT_KEY_DEFAULT));
            assert!(![MINI_KEY_DEFAULT, PRESENT_KEY_DEFAULT, PRESENT_KEY_ALT].contains(&k));
        }
        assert!(!shortcut_taken(0, 0x49, MINI_KEY_DEFAULT));
        assert!(!shortcut_taken(MOD_ALT, 0x54, MINI_KEY_DEFAULT));
        // Tastenkürzel-Seite nennt beide
        let list = crate::menu::shortcuts("M", "P");
        assert!(list.iter().any(|(_, k)| k.ends_with(" + I")));
        assert!(list.iter().any(|(_, k)| k.ends_with(" + T")));
    }

    #[test]
    fn minimier_animation_transform() {
        // sichtbar: exakt unverändert
        assert_eq!(minimize_transform(800.0, 600.0, 1.0), egui::emath::TSTransform::IDENTITY);
        // ausgeblendet: kleiner, Mitte der Unterkante bleibt waagerecht stehen und rutscht nach unten
        let t = minimize_transform(800.0, 600.0, 0.0);
        assert!(t.scaling < 1.0 && t.scaling > 0.5);
        let p = t * pos2(400.0, 600.0);
        assert!((p.x - 400.0).abs() < 0.01 && p.y > 600.0);
    }

    #[test]
    fn fenster_richtungen() {
        assert_eq!(resize_dir(10), Some(ResizeDirection::SouthEast));
        assert_eq!(resize_dir(5), Some(ResizeDirection::NorthWest));
        assert_eq!(resize_dir(0), None);
    }
}
