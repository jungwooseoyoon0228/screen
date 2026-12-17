//! SynqX – spiegelt iPhone (AirPlay) und Android (scrcpy) auf den Windows-PC.
//!
//! Ein rahmenloses, transparentes Fenster zeigt ein schwebendes iPhone (Rahmen passend
//! zum erkannten Modell) mit gläserner, minimalistischer Seitenleiste rechts.
//! Das Bild kommt von `airplay-bridge.exe` (UxPlay-Protokollkern), wird auf der
//! Grafikkarte dekodiert und ohne Umweg über DirectComposition angezeigt.
//!
//! Bedienung:
//!   Leertaste  Pause an/aus
//!   F11 / Doppelklick aufs Handy   Vollbild an/aus,  Esc  Vollbild/Präsentation/Menü verlassen
//!   Strg + P (änderbar)  Präsentationsmodus: Handy mit Rahmen mittig vor ruhigem Hintergrund, Esc beendet ihn
//!   Strg + I  Leistungsanzeige an/aus,  Strg + T  immer im Vordergrund an/aus
//!   Mausrad über dem Lautsprecher  Lautstärke,  Klick darauf  stumm
//!   Schieberegler-Symbol  Einstellungsmenü;  Tray-Symbol  Anzeigen/Einstellungen/Beenden

#![windows_subsystem = "windows"]

mod anim;
mod bericht;
mod leistung;
mod modelle;
mod netz;
mod settings;
mod ui;
mod update;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use airplay::lang::{english, korean, lang, tr, tr3, Lang};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, CreateWaitableTimerExW, SetEvent, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::*;

use settings::Settings;
use ui::{Button, Layout, Shape, Style};

/// Eingaben, die die Fensterprozedur sammelt und die Hauptschleife abarbeitet.
/// So wird der App-Zustand nie innerhalb der Fensterprozedur verändert
/// (SetWindowPos ruft die Prozedur verschachtelt auf).
#[derive(Clone, Copy, Debug)]
enum Input {
    MouseMove(f32, f32),
    MouseLeave,
    /// Maustaste gedrückt (für die Drück-Animation der Knöpfe)
    Down(f32, f32),
    Click(f32, f32),
    /// Mausrad, und ob Strg dabei gehalten war
    Wheel(f32, f32, i16, bool),
    /// Taste, die beim Drücken gehaltenen Umschalttasten (settings::MOD_CTRL | MOD_SHIFT | MOD_ALT) und ob es
    /// eine automatische Tastenwiederholung ist (Taste wird gehalten, lparam Bit 30)
    Key(u16, u8, bool),
    Char(u16),
    DoubleClickPhone,
    Resized,
    /// Verschieben/Größe ändern beendet: Position merken
    MoveEnd,
    /// Explorer neu gestartet: Tray-Symbol wieder anlegen
    TrayReadd,
    /// Bildschirmauflösung / Monitore geändert
    DisplayChanged,
    DpiChanged(u32, RECT),
    Close,
    TrayShow,
    TraySettings,
    /// Minimieren über die Taskleiste / das Fenstermenü (mit Animation)
    Minimize,
}

thread_local! {
    static INPUTS: RefCell<Vec<Input>> = const { RefCell::new(Vec::new()) };
    /// Aktuelles Layout (Kopie) für Hit-Tests und Seitenverhältnis in der Fensterprozedur.
    static LAYOUT: Cell<Option<Layout>> = const { Cell::new(None) };
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    /// Größe ändern per Maus: (Kanten-Bits, Mausposition beim Start, Fensterrechteck beim Start)
    static RESIZE: Cell<Option<(u8, POINT, RECT)>> = const { Cell::new(None) };
    /// Nachricht „TaskbarCreated“ (Explorer neu gestartet)
    static TASKBAR_MSG: Cell<u32> = const { Cell::new(0) };
    /// Präsentationsmodus: Mauszeiger ausgeblendet, solange er an dieser Stelle steht
    static CURSOR_HIDDEN: Cell<Option<POINT>> = const { Cell::new(None) };
    /// Minimier-Animation: vorbereitetes Ausblenden fürs Wiederherstellen (siehe `hide_for_restore`)
    static RESTORE_FADE: RefCell<Option<RestoreFade>> = const { RefCell::new(None) };
    /// … von der Fensterprozedur ausgeführt: dieser Deckkraft-Effekt liegt jetzt auf dem Visual
    static RESTORE_HIDDEN: RefCell<Option<IDCompositionEffectGroup>> = const { RefCell::new(None) };
}

/// Fenster ist nach der Minimier-Animation minimiert und für die Taskleisten-Vorschau / Alt + Tab wieder normal
/// sichtbar. Damit es beim Wiederherstellen nicht kurz voll aufblitzt und dann erst einblendet, setzt die
/// Fensterprozedur das Visual schon auf unsichtbar, bevor Windows das Fenster wieder zeigt (die Hauptschleife
/// blendet danach weich ein).
struct RestoreFade {
    dcomp: IDCompositionDevice,
    visual: IDCompositionVisual,
    effect: IDCompositionEffectGroup,
    w: f32,
    h: f32,
}

/// Aus der Fensterprozedur (Fenster ist noch minimiert und wird gleich wiederhergestellt): Inhalt sofort
/// unsichtbar und klein stellen. Nur einmal je Minimieren; die Hauptschleife übernimmt den Zustand
/// (`App::adopt_restore_hide`) und blendet ein, sobald das Fenster nicht mehr minimiert ist – bleibt es doch
/// minimiert, macht sie es nach kurzer Zeit wieder sichtbar. So bleibt nichts unsichtbar hängen.
unsafe fn hide_for_restore() {
    let Some(f) = RESTORE_FADE.with(|c| c.borrow_mut().take()) else { return };
    let _ = (|| -> Result<()> {
        f.effect.SetOpacity2(0.0)?;
        f.visual.SetEffect(&f.effect)?;
        f.visual.SetTransform2(&window_fx_matrix(f.w, f.h, 0.0))?;
        f.dcomp.Commit()
    })();
    // auch wenn ein Schritt fehlschlug: die Hauptschleife setzt das Visual danach in jedem Fall wieder sauber
    RESTORE_HIDDEN.with(|c| *c.borrow_mut() = Some(f.effect));
}

/// Mauszeiger ausblenden (Präsentationsmodus, Maus steht still). Bewegt sich die Maus, kommt er wieder.
unsafe fn hide_cursor() {
    // Position nicht lesbar (z. B. gesperrter Bildschirm): trotzdem als ausgeblendet merken, sonst versucht es
    // die Hauptschleife alle 50 ms erneut. Die nächste echte Mausbewegung zeigt den Zeiger wieder.
    let mut p = POINT::default();
    if GetCursorPos(&mut p).is_err() {
        p = POINT::default();
    }
    CURSOR_HIDDEN.with(|c| c.set(Some(p)));
    SetCursor(None);
}

/// Mauszeiger wieder zeigen (falls er ausgeblendet war)
unsafe fn show_cursor() {
    if CURSOR_HIDDEN.with(|c| c.take()).is_some() {
        if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
            SetCursor(Some(c));
        }
    }
}

fn cursor_hidden() -> bool {
    CURSOR_HIDDEN.with(|c| c.get()).is_some()
}

/// Verschiebung/Skalierung des Fensterinhalts bei der Minimier-Animation (`v` = 1 normal, 0 ganz minimiert):
/// schrumpft um die Mitte der Unterkante (Richtung Taskleiste) und rutscht dabei etwas nach unten
fn window_fx_matrix(w: f32, h: f32, v: f32) -> windows_numerics::Matrix3x2 {
    let v = v.clamp(0.0, 1.0);
    let k = 0.8 + 0.2 * v;
    let dy = (1.0 - v) * h * 0.05;
    windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: (1.0 - k) * w / 2.0, M32: (1.0 - k) * h + dy }
}

/// Sind Fenster-Animationen in Windows eingeschaltet? (Einstellungen → Barrierefreiheit → Animationseffekte
/// bzw. „Animation beim Minimieren und Maximieren“). Sonst wird ohne Animation minimiert.
unsafe fn window_animations() -> bool {
    let mut client: i32 = 1;
    let client_ok = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut client as *mut i32 as *mut core::ffi::c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok();
    let mut ai = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 1 };
    let ai_ok = SystemParametersInfoW(SPI_GETANIMATION, ai.cbSize, Some(&mut ai as *mut ANIMATIONINFO as *mut core::ffi::c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok();
    // Abfrage fehlgeschlagen: wie bisher animieren
    (!client_ok || client != 0) && (!ai_ok || ai.iMinAnimate != 0)
}

/// Ist das Tastenkürzel schon vergeben (feste Kürzel der App oder `other`, das andere änderbare Kürzel)?
fn shortcut_taken(mods: u8, vk: u16, other: (u8, u16)) -> bool {
    let k = VIRTUAL_KEY(vk);
    let plain = mods & (settings::MOD_CTRL | settings::MOD_ALT) == 0;
    let ctrl = mods & settings::MOD_CTRL != 0 && mods & settings::MOD_ALT == 0;
    let alt = mods & settings::MOD_ALT != 0;
    (mods, vk) == other
        || (plain && matches!(k, VK_SPACE | VK_F11 | VK_M | VK_RETURN | VK_TAB | VK_BACK | VK_ESCAPE))
        || (ctrl && matches!(k, VK_0 | VK_NUMPAD0 | VK_F | VK_OEM_COMMA | VK_I | VK_T))
        || (alt && matches!(k, VK_F4 | VK_SPACE | VK_TAB))
}

/// Kanten-Bits (1 links, 2 rechts, 4 oben, 8 unten) → WMSZ_*
fn wmsz(e: u8) -> u32 {
    match e {
        1 => WMSZ_LEFT,
        2 => WMSZ_RIGHT,
        4 => WMSZ_TOP,
        8 => WMSZ_BOTTOM,
        5 => WMSZ_TOPLEFT,
        6 => WMSZ_TOPRIGHT,
        9 => WMSZ_BOTTOMLEFT,
        _ => WMSZ_BOTTOMRIGHT,
    }
}

/// Mauszeiger für eine Kante/Ecke
fn resize_cursor(e: u8) -> PCWSTR {
    match e {
        1 | 2 => IDC_SIZEWE,
        4 | 8 => IDC_SIZENS,
        5 | 10 => IDC_SIZENWSE,
        _ => IDC_SIZENESW,
    }
}

/// Fensterrechteck so anpassen, dass das Handy seine Form behält. `edge` ist die gezogene
/// Kante (WMSZ_*), die gegenüberliegende Seite bleibt stehen. Bei Ecken entscheidet
/// `by_height`, ob die Höhe oder die Breite die Größe vorgibt.
fn fit_rect(l: &Layout, edge: u32, by_height: bool, r: &mut RECT) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let ratio = l.shape.ratio();
    let vertical_only = edge == WMSZ_TOP || edge == WMSZ_BOTTOM;
    let horizontal_only = edge == WMSZ_LEFT || edge == WMSZ_RIGHT;
    let use_h = vertical_only || (!horizontal_only && by_height);
    let (nw, nh) = if l.mini {
        // Mini-Fenster: nur der Bildschirm, kurze Seite aus der gezogenen Kante
        let a = l.shape.aspect.max(1.0);
        let short = match (use_h, l.landscape) {
            (true, false) => h / a,
            (true, true) => h,
            (false, false) => w,
            (false, true) => w / a,
        };
        Layout::mini_size(short.max(48.0), a, l.landscape)
    } else {
        let pw = if use_h {
            Layout::phone_w_from_window(l.scale, f32::MAX, h, ratio, l.landscape)
        } else {
            Layout::phone_w_from_window(l.scale, w, f32::MAX, ratio, l.landscape)
        };
        Layout::window_size(l.scale, pw, ratio, l.landscape)
    };
    let (nw, nh) = (nw.round() as i32, nh.round() as i32);
    if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        r.left = r.right - nw;
    } else if horizontal_only || !vertical_only {
        r.right = r.left + nw;
    } else {
        // nur oben/unten gezogen: Breite gleichmäßig um die Mitte ändern
        let cx = (r.left + r.right) / 2;
        r.left = cx - nw / 2;
        r.right = r.left + nw;
    }
    if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        r.top = r.bottom - nh;
    } else if horizontal_only {
        // nur links/rechts gezogen: Höhe gleichmäßig um die Mitte ändern
        let cy = (r.top + r.bottom) / 2;
        r.top = cy - nh / 2;
        r.bottom = r.top + nh;
    } else {
        r.bottom = r.top + nh;
    }
}

const WM_MOUSELEAVE: u32 = 0x02A3;

/// Präsentationsmodus: so lange steht der Hinweis „Esc zum Beenden“ (inkl. Ausblenden) …
const PRESENT_HINT_SECS: f32 = 2.5;
/// … und nach so vielen Sekunden Stillstand verschwindet der Mauszeiger
const PRESENT_CURSOR_SECS: f32 = 2.0;
/// Minimier-Animation: so lange nach dem Minimieren bleibt der Inhalt unsichtbar (Windows' eigene
/// Minimier-Animation zeigt sonst kurz das volle Fenster), danach ist er für die Vorschau wieder normal
const MIN_RESET_MS: u64 = 600;

/// Monotone Uhr in Nanosekunden (QueryPerformanceCounter, wie in airplay-bridge)
/// Ereignisse vom Android-Handy tragen diese Kennung statt der AirPlay-Generation
const ANDROID_GEN: u32 = u32::MAX;

fn qpc_ns() -> u64 {
    let (mut c, mut f) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    let f = f.max(1) as u64;
    let c = c.max(0) as u64;
    (c / f) * 1_000_000_000 + (c % f) * 1_000_000_000 / f
}

/// App-Symbol zur Laufzeit zeichnen: kleines iPhone mit Farbverlauf und Dynamic Island
unsafe fn make_icon(size: i32) -> HICON {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let Ok(color) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else { return HICON::default() };
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
    let s = size as f32;
    // Abstand zu einem abgerundeten Rechteck (negativ = innen)
    let sdf = |x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32| {
        let qx = (x - cx).abs() - (hw - r);
        let qy = (y - cy).abs() - (hh - r);
        let ox = qx.max(0.0);
        let oy = qy.max(0.0);
        (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
    };
    let (cx, cy, hw, hh, r) = (s / 2.0, s / 2.0, s * 0.27, s * 0.46, s * 0.12);
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d_body = sdf(fx, fy, cx, cy, hw, hh, r);
            let d_screen = sdf(fx, fy, cx, cy, hw - s * 0.045, hh - s * 0.045, r * 0.75);
            let d_island = sdf(fx, fy, cx, cy - hh + s * 0.1, s * 0.08, s * 0.03, s * 0.03);
            let a_body = (0.5 - d_body).clamp(0.0, 1.0);
            let a_screen = (0.5 - d_screen).clamp(0.0, 1.0);
            let a_island = (0.5 - d_island).clamp(0.0, 1.0);
            // Rahmen hellgrau, Bildschirm Verlauf lila → petrol, Island schwarz
            let t = (fy / s).clamp(0.0, 1.0);
            let scr = [0x2b as f32 * (1.0 - t) + 0x0b as f32 * t, 0x1f as f32 * (1.0 - t) + 0x5d as f32 * t, 0x5c as f32 * (1.0 - t) + 0x7a as f32 * t];
            let frame = [0xd8 as f32, 0xda as f32, 0xde as f32];
            let mut c = [0f32; 3];
            for i in 0..3 {
                c[i] = frame[i] * (1.0 - a_screen) + scr[i] * a_screen;
                c[i] *= 1.0 - a_island;
            }
            let a = a_body;
            // vormultipliziertes BGRA
            px[(y * size + x) as usize] = ((a * 255.0) as u32) << 24
                | ((c[0] * a) as u32) << 16
                | ((c[1] * a) as u32) << 8
                | (c[2] * a) as u32;
        }
    }
    let mask = CreateBitmap(size, size, 1, 1, None);
    let info = ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&info).unwrap_or_default();
    let _ = DeleteObject(color.into());
    let _ = DeleteObject(mask.into());
    icon
}

/// App-Symbol aus der .exe (Ressource 1, Emins Icon). Ersatz: zur Laufzeit gezeichnetes Symbol.
unsafe fn app_icon(size: i32) -> HICON {
    if let Ok(inst) = GetModuleHandleW(None) {
        #[allow(clippy::manual_dangling_ptr)] // MAKEINTRESOURCE(1)
        let id = PCWSTR(1usize as *const u16);
        if let Ok(h) = LoadImageW(Some(inst.into()), id, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
            return HICON(h.0);
        }
    }
    make_icon(size)
}

const WM_TRAY: u32 = WM_APP + 1;
const TRAY_SHOW: usize = 1;
const TRAY_SETTINGS: usize = 2;
const TRAY_QUIT: usize = 3;

fn push(i: Input) {
    INPUTS.with(|q| q.borrow_mut().push(i));
}

/// Datenordner für Absturzmeldungen (gleicher Ort wie in settings.rs)
fn data_dir() -> std::path::PathBuf {
    std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from(".")).join("SynqX")
}

fn main() -> Result<()> {
    // Absturz: Ursache ins app.log schreiben, damit sie sich später finden lässt
    std::panic::set_hook(Box::new(|info| {
        let wo = info.location().map(|l| format!(" ({}:{})", l.file(), l.line())).unwrap_or_default();
        let was = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        log_line(&data_dir(), &format!("ABSTURZ{wo}: {was}"));
    }));
    // Sprache schon vor dem Start festlegen, damit auch eine frühe Fehlermeldung
    // (z. B. Grafiktreiber fehlt) in der eingestellten Sprache erscheint.
    apply_language(&Settings::load());
    let r = run_app();
    if let Err(e) = &r {
        // Fehler beim Start (z. B. Grafiktreiber): melden statt still zu verschwinden
        log_line(&data_dir(), &format!("Fehler: {e}"));
        let text: Vec<u16> = format!("{}\n\n{e}\0", tr("SynqX konnte nicht starten.", "SynqX could not start.")).encode_utf16().collect();
        unsafe {
            MessageBoxW(None, PCWSTR(text.as_ptr()), w!("SynqX"), MB_OK | MB_ICONERROR);
        }
    }
    r
}

/// Läuft SynqX schon? Dann dieses Fenster nach vorne holen und true zurückgeben.
/// Zwei Instanzen würden sich um den AirPlay-Empfang streiten.
unsafe fn already_running() -> bool {
    let m = CreateMutexW(None, true, w!("Local\\SynqX-Instanz"));
    if m.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
        if let Ok(h) = FindWindowW(w!("SynqXWindow"), None) {
            let _ = ShowWindow(h, SW_SHOW);
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
        return true;
    }
    // Handle bewusst offen lassen: gilt bis zum Beenden der App
    false
}

fn run_app() -> Result<()> {
    unsafe {
        if already_running() {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        decoder::startup()?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("SynqXWindow");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);

        // Startgröße wird nach dem Erzeugen anhand der DPI gesetzt.
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            class,
            w!("SynqX"),
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            400,
            800,
            None,
            None,
            Some(instance),
            None,
        )?;

        let mut app = App::new(hwnd)?;
        app.place_initial()?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        if app.settings.topmost {
            app.apply_topmost();
        }
        TASKBAR_MSG.with(|m| m.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
        app.tray(true);
        // Fenster-/Taskleisten-Symbol
        let big = app_icon(GetSystemMetrics(SM_CXICON).max(32));
        let small = app_icon(GetSystemMetrics(SM_CXSMICON).max(16));
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(big.0 as isize)));
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(small.0 as isize)));
        app.start_bridge();
        app.start_android();
        let wake = app.wake.0 as isize;
        netz::watch(app.public_net.clone(), app.usb.clone(), move || {
            let _ = SetEvent(HANDLE(wake as *mut core::ffi::c_void));
        });
        if app.settings.updates {
            app.check_for_update();
        }
        // erster Start: Einrichtungshilfe zeigen
        if !app.settings.setup_done {
            app.open_setup();
        }
        app.run()
    }
}

// ---------------------------------------------------------------------------
// Grafik
// ---------------------------------------------------------------------------

struct Gfx {
    d3d: ID3D11Device,
    swapchain: IDXGISwapChain1,
    dc: ID2D1DeviceContext,
    dcomp: IDCompositionDevice,
    _target: Option<IDCompositionTarget>,
    visual: IDCompositionVisual,
    /// Deckkraft des ganzen Fensters (nur während der Minimier-Animation gesetzt)
    effect: Option<IDCompositionEffectGroup>,
    dwrite: IDWriteFactory,
    width: u32,
    height: u32,
}

impl Gfx {
    unsafe fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let mut d3d: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d3d),
            None,
            None,
        )?;
        let d3d = d3d.unwrap();
        let dxgi_device: IDXGIDevice = d3d.cast()?;
        if let Ok(d1) = d3d.cast::<IDXGIDevice1>() {
            // höchstens 1 Bild in der Warteschlange → geringe Verzögerung
            let _ = d1.SetMaximumFrameLatency(1);
        }
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let swapchain = factory.CreateSwapChainForComposition(&dxgi_device, &desc, None)?;

        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
        let dc = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
        let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
        let visual = dcomp.CreateVisual()?;
        visual.SetContent(&swapchain)?;
        target.SetRoot(&visual)?;
        dcomp.Commit()?;

        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

        let gfx = Self {
            d3d,
            swapchain,
            dc,
            dcomp,
            _target: Some(target),
            visual,
            effect: None,
            dwrite,
            width: width.max(1),
            height: height.max(1),
        };
        gfx.bind_target()?;
        Ok(gfx)
    }

    unsafe fn bind_target(&self) -> Result<()> {
        let surface: IDXGISurface = self.swapchain.GetBuffer(0)?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let bitmap = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
        self.dc.SetTarget(&bitmap);
        Ok(())
    }

    /// Ganzes Fenster per DirectComposition verkleinern und ausblenden (Minimier-Animation), ohne neu zu zeichnen.
    /// `v` = 1: unverändert (Einheitsmatrix, kein Effekt), 0: klein, nach unten gerutscht und unsichtbar.
    unsafe fn set_window_fx(&mut self, v: f32) -> Result<()> {
        let v = v.clamp(0.0, 1.0);
        if v >= 1.0 {
            // exakt wie vorher: keine Verschiebung/Skalierung, Deckkraft-Effekt wieder entfernen
            self.visual.SetTransform2(&windows_numerics::Matrix3x2::identity())?;
            if self.effect.take().is_some() {
                self.visual.SetEffect(None)?;
            }
        } else {
            self.visual.SetTransform2(&window_fx_matrix(self.width as f32, self.height as f32, v))?;
            let e = match &self.effect {
                Some(e) => e.clone(),
                None => {
                    let e = self.dcomp.CreateEffectGroup()?;
                    self.visual.SetEffect(&e)?;
                    self.effect = Some(e.clone());
                    e
                }
            };
            e.SetOpacity2(v)?;
        }
        self.dcomp.Commit()
    }

    unsafe fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        if width == self.width && height == self.height {
            return Ok(());
        }
        self.dc.SetTarget(None);
        self.swapchain.ResizeBuffers(
            0,
            width,
            height,
            DXGI_FORMAT_UNKNOWN,
            DXGI_SWAP_CHAIN_FLAG(0),
        )?;
        self.width = width;
        self.height = height;
        self.bind_target()
    }
}

// ---------------------------------------------------------------------------
// App-Zustand
// ---------------------------------------------------------------------------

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
    seg: [anim::Spring; ui::MENU_N],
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
            seg: [z; ui::MENU_N],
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
            seg: self.seg.map(|s| s.v),
            tip: self.tip.v,
        }
    }
}

/// Einrichtungshilfe: (Netzwerk privat?, Name des öffentlichen Netzes, Firewall-Freigabe da?)
type SetupCheck = std::sync::Arc<std::sync::Mutex<(Option<bool>, String, Option<bool>)>>;

pub struct App {
    hwnd: HWND,
    gfx: Gfx,
    scale: f32,
    /// Breite des Handy-Körpers im Hochformat, in Pixeln.
    phone_w: f32,
    landscape: bool,
    angle: f32,
    /// zuletzt gesehene Bildgröße (für das Log)
    last_size: (u32, u32),
    /// Foto-/Video-Modus von iOS: sichtbarer Ausschnitt ohne schwarze Ränder
    crop: Option<[f32; 4]>,
    /// offenes Einstellungsmenü
    menu: Option<ui::MenuState>,
    /// Netz-Statistik: Ankunftszeit des letzten Videopakets (ns) und größte Lücke (ms)
    net_last: u64,
    /// Zeitpunkt der Verbindungsanfrage (für „erstes Bild nach … ms“)
    connect_at: Option<Instant>,
    net_gap: f32,
    /// Glättung „Auto“: aktueller Puffer in ns, passt sich den WLAN-Schwankungen an
    jitter_ns: f64,
    crop_at: Option<Instant>,
    /// iOS zeigt ein Foto/Video formatfüllend (Haltung unbekannt)
    media_mode: bool,
    /// im Foto-Modus von Hand gedreht: nicht automatisch zurückdrehen
    manual_rot: bool,
    /// Knopf unter der Maus und seit wann (für den Hinweistext)
    tip: Option<(Button, Instant)>,
    /// zuletzt gezeigter Hinweis (bleibt beim Ausblenden stehen)
    tip_btn: Option<Button>,
    /// Knopf, auf dem die Maustaste gerade gedrückt ist
    pressed: Option<Button>,
    /// letzter Zustand des Menüs, damit es beim Schließen weich ausblenden kann
    menu_ghost: Option<ui::MenuState>,
    menu_was_open: bool,
    fx: FxSprings,
    /// in dieser Verbindung kam schon Ton ohne Bild
    audio_session: bool,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    /// Kopie fürs Rand-Erkennen läuft noch auf der Grafikkarte (Ergebnis beim nächsten Mal abholen)
    crop_pending: bool,
    /// Statistik fürs Log: Bilder und größte Lücke
    stat_start: Instant,
    stat_frames: u32,
    stat_gap: f32,
    stat_last: Option<Instant>,
    rot_anim: Option<Anim>,
    paused: bool,
    fullscreen: bool,
    saved_rect: RECT,
    /// Handybreite vor dem Vollbild
    saved_pw: f32,
    collapsed: bool,
    volume: f32,
    muted: bool,
    hover: bool,
    mouse: (f32, f32),
    bar_alpha: f32,
    last_frame: Instant,
    running: bool,
    // ---- Verbindung ----
    settings: Settings,
    shape: Shape,
    /// (Generation, Ereignis): Ereignisse eines alten, beendeten Dienstes werden ignoriert
    events: Receiver<(u32, airplay::Event)>,
    event_tx: std::sync::mpsc::Sender<(u32, airplay::Event)>,
    generation: u32,
    wake: HANDLE,
    /// genauer Wecker für die gleichmäßige Bildausgabe
    timer: HANDLE,
    /// letzter Ton vom iPhone (QPC-ns)
    audio_at: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Bilder, die auf ihren Anzeigezeitpunkt warten: (Aufnahme-ns, Ankunft-ns, Daten)
    vq: VecDeque<(u64, u64, Vec<u8>)>,
    /// Laufzeit-Messungen (Ankunft, Ankunft − Aufnahme) der letzten 2 s
    offs: VecDeque<(u64, i64)>,
    bridge: Option<airplay::Bridge>,
    /// wartet auf Android-Handys per USB (nur wenn adb + scrcpy-Server mitgeliefert sind)
    android: Option<android::Watcher>,
    /// gerade wird ein Android-Handy gespiegelt
    android_on: bool,
    /// Android-Handy wartet, weil gerade ein iPhone spiegelt
    android_blocked: bool,
    /// Hinweis für den Warte-Bildschirm (z. B. USB-Debugging bestätigen)
    notice: Option<String>,
    /// Android kabellos koppeln: QR-Code, solange gekoppelt wird
    pair_qr: Option<(usize, Vec<bool>)>,
    /// Ergebnis des Koppelns (wird ein paar Sekunden gezeigt)
    /// kurzer Hinweis (Titel, Text), wird 10 s auf dem Warte-Bildschirm gezeigt
    pair_note: Option<(String, String, Instant)>,
    restart_at: Option<Instant>,
    /// Neustarts des AirPlay-Dienstes nach Abstürzen (wachsende Wartezeit)
    restarts: airplay::Restarts,
    player: audio::Player,
    decoder: Option<decoder::Decoder>,
    /// der Decoder hat schon Daten bekommen
    decoder_used: bool,
    /// hängenden Decoder erkennen und neu anlegen
    dec_recovery: decoder::Recovery,
    video: Option<Video>,
    pin: Option<(String, Instant)>,
    client_name: Option<String>,
    connected: bool,
    problem: Option<String>,
    dirty: bool,
    /// Update-Status (wird vom Hintergrund-Thread gesetzt)
    update: update::Shared,
    /// Netzwerk steht auf „Öffentlich“ (wird vom Hintergrund-Thread gesetzt)
    public_net: netz::Shared,
    /// das iPhone sendet H.265
    stream_h265: bool,
    /// Bildgröße laut Videostrom (für den H.265-Decoder)
    stream_size: (u32, u32),
    /// H.265 ließ sich auf diesem PC nicht abspielen: bis zum Neustart nur noch H.264 anbieten
    hevc_broken: bool,
    /// der laufende AirPlay-Dienst bietet H.265 an
    bridge_h265: bool,
    /// das iPhone hat in dieser Sitzung H.265 verlangt: ab jetzt immer anbieten
    want_h265: bool,
    /// das iPhone verlangt H.265, das lässt sich hier aber nicht abspielen (Hinweis auf dem Warte-Bildschirm)
    need_hevc: bool,
    /// USB-Kabel ein-/ausgesteckt: prüfen, ob der Dienst mit/ohne H.265 neu starten muss
    h265_check: bool,
    /// Decoder ließ sich für diesen Videostrom nicht anlegen (nicht bei jedem Bild neu versuchen)
    decoder_failed: bool,
    /// Standby/Bildschirmschoner gerade gesperrt
    awake: bool,
    // ---- Mini-Modus ----
    mini: bool,
    /// Fensterrechteck vor dem Mini-Modus (Mitte wird beim Zurückkehren wieder benutzt)
    mini_saved: (RECT, f32),
    /// kurze Seite des Bildschirms im Mini-Fenster (Pixel)
    mini_w: f32,
    // ---- Präsentationsmodus ----
    present: bool,
    /// Fensterrechteck und Gehäusehöhe vor dem Präsentationsmodus (für die Rückkehr)
    present_saved: (RECT, f32),
    /// Handybreite im Präsentationsmodus (gleitet weich bei Drehung / anderem Modell)
    present_pw: anim::Spring,
    /// Einschaltzeit für den kurzen Hinweis „Esc zum Beenden“
    present_hint: Option<Instant>,
    /// letzte Mausbewegung (Mauszeiger nach 2 s Stillstand ausblenden)
    present_mouse_at: Instant,
    /// Hintergrund ließ sich für diese Größe/diesen Stil nicht vorbereiten (Breite, Höhe, Stil):
    /// nicht bei jedem Bild erneut versuchen, bei neuer Größe/neuem Stil oder neuer Grafik aber schon
    present_bg_failed: Option<(u32, u32, u8)>,
    /// Monitor/DPI änderte sich, während das Fenster minimiert war: beim Wiederherstellen neu einpassen
    present_refit: bool,
    // ---- Leistungsanzeige (Strg + I) ----
    /// zählt dekodierte Bilder und Lücken für die Anzeige
    perf: leistung::Meter,
    /// angezeigter Text (None = Anzeige gerade nicht sichtbar); nur bei geänderten Werten neu erzeugt
    perf_text: Option<String>,
    /// zuletzt angezeigte Messwerte
    perf_values: leistung::Werte,
    /// kurze Rückmeldung beim Umschalten (Text, bis wann), unten im Bild wie der Verbindungs-Hinweis
    toast: Option<(String, Instant)>,
    // ---- Minimier-Animation ----
    /// laufende Animation (Ziel 0 = ausblenden und dann minimieren, 1 = nach dem Wiederherstellen einblenden)
    min_anim: Option<Anim>,
    /// aktuelle Sichtbarkeit des Fensters (1 = normal)
    min_v: f32,
    /// Fenster ist ausgeblendet minimiert: beim Wiederherstellen einblenden
    min_hidden: bool,
    /// minimiert mit unsichtbarem Inhalt: ab hier wieder sichtbar machen (Taskleisten-Vorschau, Alt + Tab)
    min_reset_at: Option<Instant>,
    // ---- Verbindung unterbrochen / wiederhergestellt ----
    /// das iPhone meldet sich gerade nicht (WLAN kurz weg?)
    stalled: bool,
    /// Verbindung ging unerwartet verloren: (Gerätename, seit wann)
    lost: Option<(String, Instant)>,
    /// kurzer Hinweis unten im Bild: (Text, bis wann; None = bis auf Weiteres)
    banner: Option<(String, Option<Instant>)>,
    /// iPhone-Hotspot per USB-Kabel gefunden (wird vom Netz-Thread gesetzt)
    usb: std::sync::Arc<std::sync::atomic::AtomicBool>,
    usb_logged: bool,
    /// Einrichtungshilfe: Prüfergebnisse aus dem Hintergrund (Netz privat, Name, Firewall)
    setup_check: SetupCheck,
    /// zuletzt gesehener Netzwerk-Status (Einrichtungshilfe prüft bei einer Änderung neu)
    setup_net_seen: Option<String>,
}

struct Video {
    bitmap: ID2D1Bitmap1,
    texture: ID3D11Texture2D,
    width: u32,
    height: u32,
}

/// Sprache festlegen: Einstellung (1 = Deutsch, 2 = Englisch, 3 = Koreanisch), sonst die Sprache
/// aus dem Setup (sprache.txt neben der exe), sonst die Windows-Sprache.
/// Koreanische Fassung: deutsches Windows → Deutsch, alles andere (auch koreanisches Windows)
/// → Koreanisch. Englisch gibt es nur bei ausdrücklicher Auswahl in der App.
fn apply_language(settings: &Settings) {
    let l = match settings.lang {
        1 => Lang::De,
        2 => Lang::En,
        3 => Lang::Ko,
        _ => {
            let from_setup = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("sprache.txt")))
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|t| t.trim().to_lowercase());
            match from_setup.as_deref() {
                Some("de") => Lang::De,
                Some("ko") => Lang::Ko,
                // LANG_GERMAN = 0x07 (Deutschland, Österreich, Schweiz, …); „en“ aus dem Setup
                // wird bewusst nicht übernommen: ohne Auswahl in der App startet die Fassung
                // auf Koreanisch, außer das Windows ist deutschsprachig.
                _ => {
                    let win = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff;
                    if win == 0x07 {
                        Lang::De
                    } else {
                        Lang::Ko
                    }
                }
            }
        }
    };
    airplay::lang::set_lang(l);
}

impl App {
    unsafe fn new(hwnd: HWND) -> Result<Self> {
        let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
        let gfx = Gfx::new(hwnd, 400, 800)?;
        let settings = Settings::load();
        apply_language(&settings);
        settings.log("Start");
        {
            // Bildwiederholrate des Hauptmonitors (wichtig für gleichmäßiges Scrollen)
            let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
            if EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() {
                settings.log(&format!("Monitor: {}x{} mit {} Hz", dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency));
            }
        }
        let (event_tx, events) = channel();
        let wake = CreateEventW(None, false, false, None)?;
        let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0))?;
        let player = audio::Player::start();
        let settings_volume = settings.volume;
        // zuletzt verbundenes iPhone: Rahmen gleich beim Start passend zeichnen
        let start_shape = settings.last_model.clone().map(|id| model_shape(&id, &settings, Shape::DEFAULT.aspect)).unwrap_or(Shape::DEFAULT);
        player.set_volume(settings.volume);
        Ok(Self {
            hwnd,
            gfx,
            scale,
            phone_w: 300.0 * scale,
            landscape: false,
            angle: 0.0,
            last_size: (0, 0),
            crop: None,
            menu: None,
            net_last: 0,
            connect_at: None,
            net_gap: 0.0,
            jitter_ns: 17_000_000.0,
            crop_at: None,
            media_mode: false,
            manual_rot: false,
            tip: None,
            tip_btn: None,
            pressed: None,
            menu_ghost: None,
            menu_was_open: false,
            fx: FxSprings::new(),
            audio_session: false,
            staging: None,
            crop_pending: false,
            stat_start: Instant::now(),
            stat_frames: 0,
            stat_gap: 0.0,
            stat_last: None,
            rot_anim: None,
            paused: false,
            fullscreen: false,
            saved_rect: RECT::default(),
            saved_pw: 0.0,
            collapsed: false,
            volume: settings_volume,
            muted: false,
            hover: false,
            mouse: (-1.0, -1.0),
            bar_alpha: 1.0,
            last_frame: Instant::now(),
            running: true,
            settings,
            shape: start_shape,
            events,
            event_tx,
            generation: 0,
            wake,
            timer,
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
            decoder: None,
            decoder_used: false,
            dec_recovery: Default::default(),
            video: None,
            pin: None,
            client_name: None,
            connected: false,
            problem: None,
            dirty: true,
            update: std::sync::Arc::new(std::sync::Mutex::new(update::State::None)),
            public_net: std::sync::Arc::new(std::sync::Mutex::new(None)),
            stream_h265: false,
            stream_size: (0, 0),
            hevc_broken: false,
            bridge_h265: false,
            want_h265: false,
            need_hevc: false,
            h265_check: false,
            decoder_failed: false,
            awake: false,
            mini: false,
            mini_saved: (RECT::default(), 0.0),
            mini_w: 0.0,
            present: false,
            present_saved: (RECT::default(), 0.0),
            present_pw: anim::Spring::new(0.0),
            present_hint: None,
            present_mouse_at: Instant::now(),
            present_bg_failed: None,
            present_refit: false,
            perf: leistung::Meter::default(),
            perf_text: None,
            perf_values: leistung::Werte::default(),
            toast: None,
            min_anim: None,
            min_v: 1.0,
            min_hidden: false,
            min_reset_at: None,
            stalled: false,
            lost: None,
            banner: None,
            usb: Default::default(),
            usb_logged: false,
            setup_check: Default::default(),
            setup_net_seen: None,
        })
    }

    fn layout(&self) -> Layout {
        let (w, h) = (self.gfx.width as f32, self.gfx.height as f32);
        let mut l = Layout::new(w, h, self.scale, self.phone_w, self.shape, self.landscape, self.fullscreen, self.collapsed);
        l.menu = self.menu.is_some();
        l.menu_page = self.menu.as_ref().or(self.menu_ghost.as_ref()).map(|m| m.page).unwrap_or(0);
        l.menu_step = self.menu.as_ref().or(self.menu_ghost.as_ref()).map(|m| m.step).unwrap_or(0);
        l.update = self.video.is_none() && self.update_text().is_some();
        l.pair = self.pair_qr.is_some();
        if self.mini {
            l.set_mini();
        } else if self.present {
            l.set_present();
        }
        l
    }

    /// Fenstergröße für ein Format (ohne Animation).
    fn window_size_for(&self, landscape: bool) -> (i32, i32) {
        let (w, h) = Layout::window_size(self.scale, self.phone_w, self.shape.ratio(), landscape);
        (w.round() as i32, h.round() as i32)
    }

    /// Fenstergröße zurücksetzen: Handy ca. 75 % der Bildschirmhöhe, Handy mittig auf dem aktuellen Monitor
    unsafe fn reset_size(&mut self) -> Result<()> {
        if self.mini {
            self.exit_mini()?;
        }
        if self.present {
            self.exit_present()?;
        }
        if self.fullscreen {
            self.toggle_fullscreen()?;
        }
        let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let (ww, wh) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
        self.phone_w = if self.landscape { (ww * 0.7).min(wh * 0.75 * self.shape.ratio()) / self.shape.ratio() } else { (wh * 0.75) / self.shape.ratio() };
        let (w, h) = self.window_size_for(self.landscape);
        let (x, y) = Layout::centered_pos(self.scale, (work.left, work.top, work.right, work.bottom), w, h);
        SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        self.apply_pending_resize()?;
        self.save_window();
        self.settings.log("Fenstergröße zurückgesetzt");
        self.dirty = true;
        Ok(())
    }

    /// An Bildschirm anpassen: Handy so groß wie möglich, ganz auf dem aktuellen Monitor, Handy genau mittig
    unsafe fn fit_screen(&mut self) -> Result<()> {
        if self.mini {
            self.exit_mini()?;
        }
        if self.present {
            self.exit_present()?;
        }
        if self.fullscreen {
            self.toggle_fullscreen()?;
        }
        let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let (ww, wh) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
        // Handy genau in die Mitte der Arbeitsfläche (ohne Taskleiste), die Leiste rechts daneben
        self.phone_w = Layout::fit_phone_w(self.scale, ww, wh, self.shape.ratio(), self.landscape);
        let (w, h) = self.window_size_for(self.landscape);
        let (w, h) = (w.min(work.right - work.left), h.min(work.bottom - work.top));
        let (x, y) = Layout::centered_pos(self.scale, (work.left, work.top, work.right, work.bottom), w, h);
        SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        self.apply_pending_resize()?;
        self.save_window();
        self.settings.log("An Bildschirm angepasst");
        self.dirty = true;
        Ok(())
    }

    unsafe fn place_initial(&mut self) -> Result<()> {
        // Handyhöhe ca. 75 % der Arbeitsfläche.
        let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let work_h = (work.bottom - work.top) as f32;
        self.phone_w = (work_h * 0.75) / self.shape.ratio();
        let (mut w, mut h) = self.window_size_for(false);
        let mut x = work.left + ((work.right - work.left) - w) / 2;
        let mut y = work.top + ((work.bottom - work.top) - h) / 2;
        // Zuletzt benutzte Position/Größe, falls sie noch auf einem Monitor liegt
        if let Some((sx, sy, pw)) = self.settings.window {
            let phone_w = pw.clamp(120.0, 2000.0);
            let old = self.phone_w;
            self.phone_w = phone_w;
            let (nw, nh) = self.window_size_for(false);
            let center = POINT { x: sx + nw / 2, y: sy + nh / 2 };
            let m = MonitorFromPoint(center, MONITOR_DEFAULTTONULL);
            if !m.is_invalid() {
                (x, y, w, h) = (sx, sy, nw, nh);
                // Monitor inzwischen kleiner (andere Auflösung)? Dann passend verkleinern.
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(m, &mut mi).as_bool() {
                    let wh = (mi.rcWork.bottom - mi.rcWork.top) as f32;
                    if nh as f32 > wh {
                        self.phone_w *= wh * 0.9 / nh as f32;
                        let (fw, fh) = self.window_size_for(false);
                        (w, h) = (fw, fh);
                        x = center.x - fw / 2;
                        y = mi.rcWork.top + ((mi.rcWork.bottom - mi.rcWork.top) - fh) / 2;
                    }
                }
            } else {
                self.phone_w = old;
            }
        }
        SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        self.apply_pending_resize()?;
        Ok(())
    }

    unsafe fn apply_pending_resize(&mut self) -> Result<()> {
        let mut rc = RECT::default();
        GetClientRect(self.hwnd, &mut rc)?;
        self.gfx.resize((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32)?;
        LAYOUT.with(|l| l.set(Some(self.layout())));
        Ok(())
    }

    /// Grafik nach Treiber-Neustart, Standby o. Ä. neu aufbauen
    unsafe fn recover_graphics(&mut self) {
        self.settings.log("Grafik wird neu aufgebaut");
        self.gfx._target = None; // Fenster für die neue Darstellung freigeben
        let (w, h) = (self.gfx.width, self.gfx.height);
        match Gfx::new(self.hwnd, w, h) {
            Ok(g) => {
                self.gfx = g;
                // vorbereitetes Ausblenden gehört zum alten Gerät; hatte die Fensterprozedur schon ausgeblendet,
                // gilt das Fenster als unsichtbar (wird gleich wieder eingeblendet)
                RESTORE_FADE.with(|c| c.borrow_mut().take());
                if RESTORE_HIDDEN.with(|c| c.borrow_mut().take()).is_some() {
                    self.min_v = 0.0;
                    self.min_anim = None;
                    self.min_hidden = true;
                }
                // Minimier-Animation: neues Visual gleich auf den aktuellen Stand, damit nichts aufblitzt
                if self.min_v < 1.0 {
                    if let Err(e) = self.gfx.set_window_fx(self.min_v) {
                        self.settings.log(&format!("Minimier-Animation: {e}"));
                    }
                } else if self.min_hidden && IsIconic(self.hwnd).as_bool() {
                    self.arm_restore_fade();
                }
                // Präsentations-Hintergrund hing am alten Gerät: neu berechnen
                ui::release_present_bg();
                self.present_bg_failed = None;
                self.decoder = None;
                self.video = None;
                self.staging = None;
                self.crop_pending = false;
                self.dirty = true;
                // Ohne Schlüsselbild kann der neue Decoder nicht weitermachen: Verbindung neu aufbauen
                if self.connected {
                    self.bridge = None;
                    self.on_disconnected();
                    self.start_bridge();
                }
            }
            Err(e) => self.settings.log(&format!("Grafik-Neuaufbau fehlgeschlagen: {e}")),
        }
    }

    /// Ein Durchlauf der Hauptschleife
    unsafe fn step(&mut self) -> Result<()> {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                self.running = false;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !self.running {
            return Ok(());
        }
        self.adopt_restore_hide();
        let inputs: Vec<Input> = INPUTS.with(|q| std::mem::take(&mut *q.borrow_mut()));
        for i in inputs {
            self.handle(i)?;
            self.dirty = true;
        }
        // Fenster geschlossen / Beenden: sofort raus, nicht erst zeichnen und warten
        if !self.running {
            return Ok(());
        }
        let new_frame = self.process_events()?;
        self.housekeeping();
        // Während gespiegelt wird: kein Standby, kein Bildschirmschoner
        let want_awake = self.video.is_some();
        if want_awake != self.awake {
            self.awake = want_awake;
            let flags = if want_awake { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
            SetThreadExecutionState(flags);
        }
        // Update-Setup läuft: App beenden, damit es die Dateien ersetzen kann
        if matches!(&*self.update.lock().unwrap_or_else(|e| e.into_inner()), update::State::Installing) {
            self.running = false;
            return Ok(());
        }
        // Nach dem Trennen wieder hochkant
        if !self.connected && self.video.is_none() && self.landscape && self.rot_anim.is_none() {
            self.toggle_rotation()?;
        }
        if let Some(t) = self.restart_at {
            if Instant::now() >= t {
                self.restart_at = None;
                self.start_bridge();
            }
        }

        if IsIconic(self.hwnd).as_bool() {
            // Minimiert (auch mitten in der Minimier-Animation, z. B. per Win + D): beim
            // Wiederherstellen weich einblenden statt die Animation fortzusetzen
            if self.min_anim.take().is_some() || self.min_v < 1.0 {
                self.min_hidden = true;
            }
            let mut timeout = INFINITE;
            if self.min_v < 1.0 {
                // Inhalt ist noch unsichtbar: sobald Windows' eigene Minimier-Animation vorbei ist, wieder normal
                // zeigen, sonst sind Taskleisten-Vorschau und Alt + Tab leer. Beim Wiederherstellen blendet
                // `hide_for_restore` rechtzeitig aus, danach wird weich eingeblendet.
                let now = Instant::now();
                let at = *self.min_reset_at.get_or_insert(now + Duration::from_millis(MIN_RESET_MS));
                if now >= at {
                    self.min_reset_at = None;
                    self.set_min_v(1.0);
                    self.arm_restore_fade();
                } else {
                    timeout = ((at - now).as_millis() as u32).saturating_add(1);
                }
            }
            // geplanter Neustart des AirPlay-Dienstes (Absturz/Hänger) auch minimiert rechtzeitig ausführen
            if let Some(t) = self.restart_at {
                timeout = timeout.min((t.saturating_duration_since(Instant::now()).as_millis() as u32).saturating_add(1));
            }
            // Minimiert: nichts zeichnen, nur auf Nachrichten/Videodaten warten.
            self.wait(timeout);
            return Ok(());
        }

        // Monitor/DPI hatte sich im minimierten Zustand geändert: Präsentation jetzt neu einpassen
        if self.present_refit {
            self.present_refit = false;
            if self.present {
                self.present_fit()?;
            }
        }

        let busy = self.update()?;
        if busy || self.dirty || new_frame {
            self.render(new_frame)?;
            self.dirty = false;
        }
        if !busy {
            // Nichts animiert: schlafen bis Eingabe oder neues Bild vom iPhone.
            let timeout = if self.restart_at.is_some() {
                250
            } else if self.pin.is_some() || self.pair_note.is_some() || self.banner.is_some() || (self.connected && self.video.is_none()) {
                1000 // Warte-Bildschirm regelmäßig auffrischen (PIN, „nur Ton“)
            } else {
                INFINITE
            };
            // Präsentationsmodus: rechtzeitig aufwachen, um den Mauszeiger auszublenden
            let timeout = match self.present_cursor_wait() {
                Some(ms) => timeout.min(ms.max(50)),
                None => timeout,
            };
            // Leistungsanzeige auffrischen, Rückmeldung rechtzeitig ausblenden
            let timeout = match self.perf_wait() {
                Some(ms) => timeout.min(ms),
                None => timeout,
            };
            self.wait(timeout);
        }
        Ok(())
    }

    unsafe fn run(&mut self) -> Result<()> {
        let mut errors: Vec<Instant> = vec![];
        while self.running {
            if let Err(e) = self.step() {
                // Fehler nicht die ganze App beenden lassen: protokollieren und weitermachen
                self.settings.log(&format!("Fehler: {e}"));
                let code = e.code();
                if code == DXGI_ERROR_DEVICE_REMOVED || code == DXGI_ERROR_DEVICE_RESET || code == D2DERR_RECREATE_TARGET {
                    self.recover_graphics();
                }
                errors.retain(|t| t.elapsed() < Duration::from_secs(5));
                errors.push(Instant::now());
                if errors.len() > 20 {
                    // Fehler-Schleife: kurz durchatmen statt die CPU zu belasten
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
        self.save_window();
        self.tray(false);
        Ok(())
    }

    /// Kleinkram je Durchlauf: Hinweise ablaufen lassen, USB-Wechsel protokollieren, Prüfergebnisse übernehmen
    fn housekeeping(&mut self) {
        if self.banner.as_ref().is_some_and(|(_, until)| until.is_some_and(|t| Instant::now() >= t)) {
            self.banner = None;
            self.dirty = true;
        }
        if self.lost.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(600)) {
            self.lost = None;
            self.dirty = true;
        }
        let usb = self.usb.load(std::sync::atomic::Ordering::Relaxed);
        if usb != self.usb_logged {
            self.usb_logged = usb;
            self.settings.log(if usb { "iPhone-Hotspot per USB-Kabel erkannt" } else { "USB-Hotspot nicht mehr da" });
            self.h265_check = true;
            if !usb {
                self.need_hevc = false;
            }
            self.dirty = true;
        }
        // Per USB-Kabel schickt das iPhone (ab iOS 27) nur H.265: Dienst passend neu starten,
        // aber nie mitten in einer Verbindung (dann beim nächsten Durchlauf nach dem Trennen)
        if self.h265_check && !self.connected && !self.android_on && self.bridge.is_some() && self.restart_at.is_none() {
            self.h265_check = false;
            let want = self.offer_h265();
            if want != self.bridge_h265 {
                self.settings.log(if want { "AirPlay-Dienst startet mit H.265 neu (USB-Kabel)" } else { "AirPlay-Dienst startet ohne H.265 neu" });
                self.bridge = None;
                self.start_bridge();
            }
        }
        if self.menu.as_ref().is_some_and(|m| m.page == 2) {
            // Netzwerk in Windows umgestellt (der Netz-Thread meldet das): gleich neu prüfen
            let net = self.public_net.lock().ok().and_then(|n| n.clone());
            if net != self.setup_net_seen {
                self.setup_net_seen = net;
                self.start_setup_check();
            }
        }
        if let Some(m) = self.menu.as_mut().filter(|m| m.page == 2) {
            if let Ok(c) = self.setup_check.lock() {
                if (m.net_ok, &m.net_name, m.fw_ok) != (c.0, &c.1, c.2) {
                    m.net_ok = c.0;
                    m.net_name = c.1.clone();
                    m.fw_ok = c.2;
                    self.dirty = true;
                }
            }
        }
    }

    /// Fensterposition und Handygröße für den nächsten Start merken (immer hochkant gespeichert)
    unsafe fn save_window(&mut self) {
        // Bei Vollbild/Präsentation/minimiert bleibt die letzte normale Position gespeichert
        let mut rc = RECT::default();
        if self.mini {
            self.save_mini();
        } else if !self.fullscreen && !self.present && !IsIconic(self.hwnd).as_bool() && GetWindowRect(self.hwnd, &mut rc).is_ok() {
            // auf Hochformat umrechnen, Mittelpunkt bleibt
            let (w, h) = self.window_size_for(false);
            let cx = (rc.left + rc.right) / 2;
            let cy = (rc.top + rc.bottom) / 2;
            self.settings.window = Some((cx - w / 2, cy - h / 2, self.phone_w));
        }
        self.settings.volume = self.volume;
        self.settings.save();
    }

    /// Tray-Symbol hinzufügen oder entfernen
    unsafe fn tray(&self, add: bool) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: app_icon(GetSystemMetrics(SM_CXSMICON).max(16)),
            ..Default::default()
        };
        let tip: Vec<u16> = "SynqX".encode_utf16().collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &nid);
    }

    /// Fenster aus dem Tray wieder anzeigen
    unsafe fn show_from_tray(&mut self) {
        let _ = ShowWindow(self.hwnd, if IsIconic(self.hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(self.hwnd);
        self.dirty = true;
    }

    /// Animationen fortschreiben. Gibt zurück, ob noch etwas läuft.
    unsafe fn update(&mut self) -> Result<bool> {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let mut busy = false;
        // Hinweistext einblenden (nach 0,5 s)
        if self.tip.is_some_and(|(_, t)| t.elapsed().as_secs_f32() < 0.7) {
            busy = true;
        }

        if let Some(anim) = &self.rot_anim {
            let (v, done) = anim.value();
            self.angle = v;
            if done {
                self.rot_anim = None;
                if !self.fullscreen && !self.mini && !self.present {
                    // Endgröße des Fensters setzen, Mittelpunkt bleibt.
                    let (w, h) = self.window_size_for(self.landscape);
                    self.resize_window_centered(w, h)?;
                }
            } else {
                busy = true;
            }
        }

        busy |= self.step_fx(dt);
        busy |= self.step_present(dt);
        self.step_perf();
        busy |= self.step_minimize();

        let target = if self.present {
            // Präsentationsmodus: Leiste nur, wenn die Maus an den rechten Rand kommt
            if self.hover && !cursor_hidden() && self.layout().near_bar(self.mouse) { 1.0 } else { 0.0 }
        } else if self.hover || self.fullscreen && self.layout().near_bar(self.mouse) {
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
        Ok(busy)
    }

    /// Federn der Oberfläche fortschreiben (Apple-artige Animationen). Gibt zurück, ob noch etwas läuft.
    fn step_fx(&mut self, dt: f32) -> bool {
        let l = self.layout();
        let hovered = if self.hover { l.button_at(self.mouse.0, self.mouse.1) } else { None };
        let f = &mut self.fx;
        let mut busy = false;
        for (i, b) in ui::BUTTONS_ALL.iter().enumerate() {
            busy |= f.hover[i].step((hovered == Some(*b)) as u8 as f32, dt, 0.28, 1.0);
            let down = self.pressed == Some(*b) && hovered == Some(*b);
            // runter schnell, beim Loslassen leicht federnd zurück
            busy |= if down { f.press[i].step(1.0, dt, 0.16, 1.0) } else { f.press[i].step(0.0, dt, 0.34, 0.55) };
        }
        let tl = matches!(hovered, Some(Button::Close | Button::Minimize | Button::Fullscreen));
        busy |= f.tl.step(tl as u8 as f32, dt, 0.25, 1.0);
        busy |= f.collapse.step(self.collapsed as u8 as f32, dt, 0.42, 0.86);
        busy |= f.pause.step(self.paused as u8 as f32, dt, 0.32, 0.8);
        busy |= f.volume.step(if self.muted { 0.0 } else { self.volume }, dt, 0.25, 1.0);
        busy |= f.intro.step(1.0, dt, 0.6, 0.78);
        // Videobild: beim ersten Bild einblenden, beim Trennen sofort zurück
        if self.video.is_some() {
            busy |= f.video_in.step(1.0, dt, 0.5, 1.0);
        } else {
            f.video_in.snap(0.0);
        }
        // Menü: beim Öffnen Schieber sofort richtig setzen, beim Schließen weich ausblenden
        let open = self.menu.is_some();
        if let Some(m) = &self.menu {
            if !self.menu_was_open {
                for (i, c) in m.chosen.iter().enumerate() {
                    if *c != 255 {
                        f.seg[i].snap(*c as f32);
                    }
                }
            }
            for (i, c) in m.chosen.iter().enumerate() {
                if *c != 255 {
                    busy |= f.seg[i].step(*c as f32, dt, 0.32, 0.78);
                }
            }
            self.menu_ghost = Some(m.clone());
        }
        self.menu_was_open = open;
        busy |= f.menu.step(open as u8 as f32, dt, if open { 0.42 } else { 0.24 }, if open { 0.8 } else { 1.0 });
        if !open && f.menu.v <= 0.01 {
            self.menu_ghost = None;
        }
        // Hinweis: nach 0,5 s Verweilen einblenden, sonst weich ausblenden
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
        busy
    }

    unsafe fn resize_window_centered(&mut self, w: i32, h: i32) -> Result<()> {
        let mut rc = RECT::default();
        GetWindowRect(self.hwnd, &mut rc)?;
        let cx = (rc.left + rc.right) / 2;
        let cy = (rc.top + rc.bottom) / 2;
        SetWindowPos(
            self.hwnd,
            None,
            cx - w / 2,
            cy - h / 2,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW,
        )?;
        self.apply_pending_resize()?;
        // Sofort neu zeichnen, damit das Handy beim Verschieben des Fensters nicht kurz springt
        self.render(false)
    }

    unsafe fn toggle_rotation(&mut self) -> Result<()> {
        if self.mini {
            // Mini-Fenster: ohne Dreh-Animation, Fenster nimmt sofort das neue Format an
            self.landscape = !self.landscape;
            self.angle = if self.landscape { self.settings.turn } else { 0.0 };
            self.rot_anim = None;
            return self.resize_mini();
        }
        self.landscape = !self.landscape;
        let to = if self.landscape { self.settings.turn } else { 0.0 };
        self.rot_anim = Some(Anim { from: self.angle, to, start: Instant::now(), dur: 0.32 });
        if !self.fullscreen && !self.present {
            // Während der Drehung: Fenster groß genug für beide Lagen.
            let (pw, ph) = self.window_size_for(false);
            let (lw, lh) = self.window_size_for(true);
            self.resize_window_centered(pw.max(lw), ph.max(lh))?;
        }
        Ok(())
    }

    unsafe fn toggle_fullscreen(&mut self) -> Result<()> {
        if self.mini {
            // aus dem Mini-Modus direkt ins Vollbild
            self.exit_mini()?;
        }
        if self.present {
            // aus dem Präsentationsmodus direkt ins Vollbild (gemerkt wird die normale Fenstergröße)
            self.exit_present()?;
        }
        if self.fullscreen {
            self.fullscreen = false;
            // Alte Größe und Mitte wiederherstellen, passend zur aktuellen Lage
            // (das Handy kann im Vollbild gedreht worden sein)
            let r = self.saved_rect;
            if self.saved_pw > 0.0 {
                self.phone_w = self.saved_pw;
            }
            let (w, h) = self.window_size_for(self.landscape);
            let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            SetWindowPos(self.hwnd, None, cx - w / 2, cy - h / 2, w, h, SWP_NOZORDER)?;
        } else {
            GetWindowRect(self.hwnd, &mut self.saved_rect)?;
            self.saved_pw = self.phone_w;
            let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            let r = mi.rcMonitor;
            self.fullscreen = true;
            SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER)?;
        }
        self.apply_pending_resize()
    }

    unsafe fn handle(&mut self, input: Input) -> Result<()> {
        match input {
            Input::MouseMove(x, y) => {
                if (x, y) != self.mouse {
                    self.present_mouse_at = Instant::now();
                }
                self.mouse = (x, y);
                self.hover = true;
                let l = self.layout();
                if let Some(m) = self.menu.as_mut() {
                    m.hovered = l.menu_at(x, y);
                }
                let b = l.button_at(x, y);
                if b != self.tip.map(|(b, _)| b) {
                    self.tip = b.map(|b| (b, Instant::now()));
                }
            }
            Input::MouseLeave => {
                self.pressed = None;
                self.tip = None;
                self.hover = false;
                self.mouse = (-1.0, -1.0);
            }
            Input::Down(x, y) => {
                self.pressed = self.layout().button_at(x, y);
                self.dirty = true;
            }
            Input::Click(x, y) => {
                self.pressed = None;
                self.tip = None;
                let l = self.layout();
                if l.mini_exit_hit(x, y) {
                    self.exit_mini()?;
                } else if l.update_rect().is_some_and(|r| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
                    self.start_update();
                } else if let Some(b) = l.button_at(x, y) {
                    self.press(b)?;
                } else if self.pair_qr.is_some() && self.menu.is_none() {
                    // Klick aufs Handy (QR-Code, ×, daneben) bricht das Koppeln ab
                    self.cancel_pairing();
                } else if self.menu.is_some() {
                    match l.menu_at(x, y) {
                        Some(h) => self.menu_press(h)?,
                        None => {
                            // Klick neben das Namensfeld beendet die Eingabe
                            self.finish_name_edit(true);
                        }
                    }
                }
            }
            Input::Char(c) => {
                if let Some(m) = self.menu.as_mut().filter(|m| m.editing) {
                    match c {
                        8 => {
                            m.name.pop();
                        }
                        13 => self.finish_name_edit(true),
                        27 => self.finish_name_edit(false),
                        c if c >= 32 => {
                            if let Some(ch) = char::from_u32(c as u32) {
                                if m.name.chars().count() < 40 && ch != ',' {
                                    m.name.push(ch);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Input::Key(..) if self.menu.as_ref().is_some_and(|m| m.editing) => {}
            // Gehaltene Taste: Umschalter (Esc, Mini-/Präsentations-Kürzel, Neues Kürzel aufnehmen) nur einmal auslösen,
            // sonst schaltet die Tastenwiederholung ständig hin und her
            Input::Key(vk, mods, false) if self.menu.as_ref().is_some_and(|m| m.capture) => self.capture_key(vk, mods),
            Input::Key(_, _, true) if self.menu.as_ref().is_some_and(|m| m.capture) => {}
            Input::Key(vk, _, true) if VIRTUAL_KEY(vk) == VK_ESCAPE => {}
            Input::Key(vk, mods, true) if (mods, vk) == self.settings.mini_key || (mods, vk) == self.settings.present_key => {}
            Input::Key(vk, _, _) if self.menu.as_ref().is_some_and(|m| m.page == 1) && VIRTUAL_KEY(vk) == VK_ESCAPE => {
                if let Some(m) = self.menu.as_mut() {
                    m.page = 0;
                }
            }
            Input::Key(vk, _, _) if self.menu.is_some() && VIRTUAL_KEY(vk) == VK_ESCAPE => self.close_menu(),
            Input::Key(vk, _, _) if self.pair_qr.is_some() && VIRTUAL_KEY(vk) == VK_ESCAPE => self.cancel_pairing(),
            Input::Key(vk, _, _) if self.mini && VIRTUAL_KEY(vk) == VK_ESCAPE => self.exit_mini()?,
            Input::Key(vk, _, _) if self.present && VIRTUAL_KEY(vk) == VK_ESCAPE => self.exit_present()?,
            // eigenes Tastenkürzel für den Mini-Modus (in den Einstellungen änderbar)
            Input::Key(vk, mods, _) if (mods, vk) == self.settings.mini_key => self.toggle_mini()?,
            // eigenes Tastenkürzel für den Präsentationsmodus (in den Einstellungen änderbar)
            Input::Key(vk, mods, _) if (mods, vk) == self.settings.present_key => self.toggle_present()?,
            Input::Wheel(_, _, delta, true) if self.mini => {
                // Strg + Mausrad im Mini-Fenster: größer/kleiner
                let k = 1.06f32.powf(delta as f32 / 120.0);
                self.mini_w = (self.mini_w * k).clamp(80.0 * self.scale, 4000.0);
                self.resize_mini()?;
                self.save_mini();
            }
            Input::Wheel(x, y, delta, true) if !self.fullscreen && !self.present => {
                // Strg + Mausrad: Fenster samt Handy größer/kleiner
                let _ = (x, y);
                let k = 1.06f32.powf(delta as f32 / 120.0);
                let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(mon, &mut mi);
                let max_h = (mi.rcWork.bottom - mi.rcWork.top) as f32 - 56.0 * self.scale;
                let max_pw = if self.landscape { max_h } else { max_h / self.shape.ratio() };
                self.phone_w = (self.phone_w * k).clamp(90.0 * self.scale, max_pw.max(90.0 * self.scale));
                let (w, h) = self.window_size_for(self.landscape);
                self.resize_window_centered(w, h)?;
                self.save_window();
            }
            Input::Wheel(x, y, delta, _) => {
                if self.layout().button_at(x, y) == Some(Button::Volume) {
                    self.volume = (self.volume + delta as f32 / 120.0 * 0.05).clamp(0.0, 1.0);
                    self.muted = false;
                    self.apply_volume();
                }
            }
            Input::Key(vk, mods, repeat) if mods & settings::MOD_CTRL != 0 && mods & settings::MOD_ALT == 0 => match VIRTUAL_KEY(vk) {
                // Strg + 0: Fenstergröße zurücksetzen, Strg + F: an Bildschirm anpassen, Strg + Komma: Einstellungen
                VK_0 | VK_NUMPAD0 => self.reset_size()?,
                VK_F => self.fit_screen()?,
                // öffnet/schließt das Menü: gehalten nur einmal
                VK_OEM_COMMA if !repeat => self.press(Button::Settings)?,
                // Strg + I: Leistungsanzeige, Strg + T: immer im Vordergrund (Umschalter: gehalten nur einmal)
                VK_I if !repeat => self.toggle_perf_overlay(),
                VK_T if !repeat => self.toggle_topmost(),
                _ => {}
            },
            // Umschalter (stumm, Pause, Vollbild) reagieren nicht auf die Tastenwiederholung
            Input::Key(vk, mods, false) if mods & (settings::MOD_CTRL | settings::MOD_ALT) == 0 => match VIRTUAL_KEY(vk) {
                VK_M => {
                    self.muted = !self.muted;
                    self.apply_volume();
                }
                VK_SPACE => self.toggle_pause()?,
                VK_F11 => self.toggle_fullscreen()?,
                VK_ESCAPE if self.fullscreen => self.toggle_fullscreen()?,
                _ => {}
            },
            Input::Key(..) => {}
            Input::DoubleClickPhone if self.mini => self.exit_mini()?,
            Input::DoubleClickPhone => self.toggle_fullscreen()?,
            Input::Resized if self.mini => {
                // Mini-Fenster vom Benutzer größer/kleiner gezogen
                let mut rc = RECT::default();
                GetClientRect(self.hwnd, &mut rc)?;
                let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
                self.mini_w = w.min(h).max(40.0);
                self.apply_pending_resize()?;
            }
            Input::Resized => {
                if !self.fullscreen && !self.present && self.rot_anim.is_none() {
                    // Größe vom Benutzer geändert: Handybreite aus Fenstergröße ableiten.
                    let mut rc = RECT::default();
                    GetClientRect(self.hwnd, &mut rc)?;
                    self.phone_w = Layout::phone_w_from_window(
                        self.scale,
                        (rc.right - rc.left) as f32,
                        (rc.bottom - rc.top) as f32,
                        self.shape.ratio(),
                        self.landscape,
                    );
                }
                self.apply_pending_resize()?;
            }
            Input::DpiChanged(dpi, r) => {
                let old = self.scale;
                self.scale = dpi as f32 / 96.0;
                self.phone_w *= self.scale / old;
                self.mini_w *= self.scale / old;
                if self.present {
                    // Präsentationsmodus: wieder den ganzen Monitor füllen (die Handygröße folgt von selbst);
                    // minimiert erst beim Wiederherstellen (kein SetWindowPos auf ein minimiertes Fenster)
                    self.present_saved.1 *= self.scale / old;
                    if IsIconic(self.hwnd).as_bool() {
                        self.present_refit = true;
                    } else {
                        self.present_fit()?;
                    }
                } else {
                    SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE)?;
                    self.apply_pending_resize()?;
                }
            }
            Input::DisplayChanged => {
                if self.present {
                    if IsIconic(self.hwnd).as_bool() {
                        self.present_refit = true;
                    } else {
                        self.present_fit()?;
                    }
                }
            }
            Input::MoveEnd if self.mini => self.save_mini(),
            Input::MoveEnd => self.save_window(),
            Input::TrayReadd => self.tray(true),
            Input::Close => self.running = false,
            Input::TrayShow => self.show_from_tray(),
            Input::Minimize => self.minimize(),
            Input::TraySettings => {
                self.show_from_tray();
                if self.menu.is_none() {
                    self.press(Button::Settings)?;
                }
            }
        }
        Ok(())
    }

    /// Text des Update-Knopfs, falls einer gezeigt wird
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

    /// Im Hintergrund auf GitHub nach einer neuen Version suchen
    fn check_for_update(&self) {
        let shared = self.update.clone();
        let wake = self.wake.0 as isize;
        let log_dir = self.settings.dir.clone();
        let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
            std::thread::sleep(Duration::from_secs(3)); // Start nicht ausbremsen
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
            unsafe {
                let _ = SetEvent(HANDLE(wake as *mut core::ffi::c_void));
            }
        });
    }

    /// Update herunterladen und installieren (App beendet sich, Setup startet sie neu)
    fn start_update(&mut self) {
        let url = match &*self.update.lock().unwrap_or_else(|e| e.into_inner()) {
            update::State::Available(_, u) => Some(u.clone()),
            _ => None,
        };
        let Some(url) = url else {
            // nach einem Fehler: erneut suchen
            if matches!(&*self.update.lock().unwrap_or_else(|e| e.into_inner()), update::State::Failed(_)) {
                if let Ok(mut s) = self.update.lock() {
                    *s = update::State::None;
                }
                self.check_for_update();
            }
            return;
        };
        let version = match &*self.update.lock().unwrap_or_else(|e| e.into_inner()) {
            update::State::Available(v, _) => v.clone(),
            _ => String::new(),
        };
        if let Ok(mut s) = self.update.lock() {
            *s = update::State::Downloading(version.clone());
        }
        self.settings.log(&format!("Update {version} wird geladen"));
        let shared = self.update.clone();
        let wake = self.wake.0 as isize;
        let log_dir = self.settings.dir.clone();
        let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
            let r = update::download_and_run(&url);
            let (state, msg) = match r {
                Ok(()) => (update::State::Installing, "Update-Setup gestartet".to_string()),
                Err(e) => (update::State::Failed(e.clone()), format!("Update fehlgeschlagen: {e}")),
            };
            log_line(&log_dir, &msg);
            if let Ok(mut s) = shared.lock() {
                *s = state;
            }
            unsafe {
                let _ = SetEvent(HANDLE(wake as *mut core::ffi::c_void));
            }
        });
    }

    /// Klick im Einstellungsmenü
    unsafe fn menu_press(&mut self, h: ui::MenuHit) -> Result<()> {
        use ui::MenuHit::*;
        // anderer Klick im Menü beendet das Warten auf ein neues Tastenkürzel
        if !matches!(h, MiniKey | PresentKey) {
            if let Some(m) = self.menu.as_mut().filter(|m| m.capture) {
                m.capture = false;
                m.capture_present = false;
                m.note = String::new();
            }
        }
        match h {
            Close => {
                self.finish_name_edit(true);
                self.close_menu();
            }
            Name => {
                if let Some(m) = self.menu.as_mut() {
                    m.editing = true;
                }
            }
            Toggle(row) => {
                let cur = self.menu.as_ref().map(|m| m.chosen[row as usize]).unwrap_or(0);
                return self.menu_press(Choice(row, if cur == 0 { 1 } else { 0 }));
            }
            Choice(row, opt) => {
                self.finish_name_edit(true);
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
                    (4, o) => {
                        restart = false;
                        self.settings.media_rotate = o == 1;
                        self.last_size = (0, 0);
                    }
                    (3, o) => {
                        restart = false;
                        self.settings.turn = if o == 0 { -90.0 } else { 90.0 };
                        if self.landscape {
                            // sofort in die neue Richtung drehen
                            let to = self.settings.turn;
                            self.rot_anim = Some(Anim { from: self.angle, to, start: Instant::now(), dur: 0.32 });
                        }
                    }
                    (5, o) => self.settings.pin = o == 0,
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
                    (6, o) => {
                        restart = false;
                        self.settings.updates = o == 0;
                        if self.settings.updates {
                            self.check_for_update();
                        }
                    }
                    _ => restart = false,
                }
                self.apply_settings(restart);
                if (row, opt) == (7, 1) && !decoder::hevc_available() {
                    if let Some(m) = self.menu.as_mut() {
                        m.note = tr("H.265 braucht die HEVC-Videoerweiterung aus dem Microsoft Store", "H.265 needs the HEVC Video Extensions from the Microsoft Store").into();
                    }
                }
            }
            Color(j) => {
                self.finish_name_edit(true);
                if let Some(f) = self.shape.model.and_then(|m| m.farben.get(j as usize)).copied() {
                    if let Some(id) = self.settings.last_model.clone() {
                        self.settings.set_color(&id, f.name);
                    }
                    self.set_shape(Shape { color: Some(f), ..self.shape })?;
                    self.apply_settings(false);
                }
            }
            PairAndroid => {
                self.finish_name_edit(true);
                match &self.android {
                    Some(a) => {
                        let qr = a.start_pairing();
                        self.pair_qr = android::qr_matrix(&qr);
                        self.pair_note = None;
                        self.menu = None;
                        self.settings.log("Android: Koppeln per QR-Code gestartet");
                    }
                    None => {
                        if let Some(m) = self.menu.as_mut() {
                            m.note = tr("Android-Werkzeuge fehlen (adb). Bitte neu installieren", "Android tools missing (adb). Please reinstall").into();
                        }
                    }
                }
            }
            FitScreen => {
                self.finish_name_edit(true);
                self.fit_screen()?;
            }
            ResetSize => {
                self.finish_name_edit(true);
                self.reset_size()?;
            }
            Shortcuts => {
                self.finish_name_edit(true);
                if let Some(m) = self.menu.as_mut() {
                    m.page = 1;
                    m.hovered = None;
                }
            }
            Back => {
                if let Some(m) = self.menu.as_mut() {
                    m.page = 0;
                    m.hovered = None;
                }
            }
            Forget => {
                let _ = std::fs::remove_file(self.settings.dir.join("gekoppelte_iphones.txt"));
                self.settings.log("gekoppelte iPhones vergessen");
                if let Some(m) = self.menu.as_mut() {
                    m.note = tr("Erledigt: beim nächsten Verbinden wieder PIN", "Done: PIN will be asked again on next connection").into();
                }
            }
            OpenFile => {
                let file = self.settings.dir.join("einstellungen.txt");
                let _ = std::process::Command::new("notepad.exe").arg(file).spawn();
            }
            MiniKey | PresentKey => {
                self.finish_name_edit(true);
                let present = h == PresentKey;
                if let Some(m) = self.menu.as_mut() {
                    // nochmal auf dieselbe Zeile: Warten abbrechen; andere Zeile: dort warten
                    let same = m.capture && m.capture_present == present;
                    m.capture = !same;
                    m.capture_present = present && m.capture;
                    m.note = if m.capture { tr("Neues Kürzel drücken · Esc = abbrechen", "Press the new shortcut · Esc = cancel").into() } else { String::new() };
                }
            }
            PresentStart => {
                self.finish_name_edit(true);
                self.close_menu();
                self.toggle_present()?;
            }
            Setup => {
                self.finish_name_edit(true);
                self.open_setup();
            }
            Report => {
                self.finish_name_edit(true);
                self.make_report();
            }
            SetupBack => {
                if let Some(m) = self.menu.as_mut() {
                    m.step = m.step.saturating_sub(1);
                    m.hovered = None;
                }
                self.start_setup_check();
            }
            SetupNext => {
                let done = self.menu.as_ref().is_some_and(|m| m.step + 1 >= ui::SETUP_STEPS);
                if done {
                    self.close_menu();
                } else {
                    if let Some(m) = self.menu.as_mut() {
                        m.step += 1;
                        m.hovered = None;
                    }
                    // nach einer Änderung in den Windows-Einstellungen neu prüfen
                    self.start_setup_check();
                }
            }
            SetupAction => {
                let step = self.menu.as_ref().map(|m| m.step).unwrap_or(0);
                // Windows-Einstellungen bzw. Firewall-Systemsteuerung öffnen
                let (exe, arg) = if step == 0 { ("explorer.exe", "ms-settings:network-status") } else { ("control.exe", "firewall.cpl") };
                let _ = std::process::Command::new(exe).arg(arg).spawn();
                self.settings.log(&format!("Einrichtung: {arg} geöffnet"));
            }
        }
        Ok(())
    }

    /// Menü schließen. Die Einrichtungshilfe gilt danach als gesehen.
    fn close_menu(&mut self) {
        if self.menu.as_ref().is_some_and(|m| m.page == 2) && !self.settings.setup_done {
            self.settings.setup_done = true;
            self.settings.save();
            self.settings.log("Einrichtungshilfe abgeschlossen");
        }
        self.menu = None;
    }

    /// Neuer Menüzustand (Einstellungen, Seite 0)
    fn new_menu(&self) -> ui::MenuState {
        ui::MenuState {
            name: self.settings.name.clone(),
            editing: false,
            chosen: self.menu_chosen(),
            note: String::new(),
            hovered: None,
            page: 0,
            mini_key: key_name(self.settings.mini_key),
            capture: false,
            present_key: key_name(self.settings.present_key),
            capture_present: false,
            step: 0,
            net_ok: None,
            net_name: String::new(),
            fw_ok: None,
            airplay_name: self.settings.name.clone(),
        }
    }

    /// Gewählte Optionen für das Menü: die Einstellungen (wie in der Linux-App) plus Hintergrund der Präsentation
    fn menu_chosen(&self) -> [u8; ui::MENU_N] {
        let mut c = [255u8; ui::MENU_N];
        c[..9].copy_from_slice(&self.settings.menu_choices());
        c[9] = self.settings.present_bg.min(2);
        c[10] = self.settings.perf_overlay as u8;
        c[11] = self.settings.topmost as u8;
        c
    }

    /// Einrichtungshilfe öffnen (beim ersten Start automatisch, sonst über die Einstellungen)
    unsafe fn open_setup(&mut self) {
        if self.mini {
            let _ = self.exit_mini();
        }
        let mut m = self.menu.take().unwrap_or_else(|| self.new_menu());
        m.page = 2;
        m.step = 0;
        m.hovered = None;
        m.capture = false;
        m.capture_present = false;
        m.note = String::new();
        self.menu = Some(m);
        self.start_setup_check();
        self.settings.log("Einrichtungshilfe geöffnet");
    }

    /// Netzwerk (privat?) und Firewall-Freigabe im Hintergrund prüfen
    fn start_setup_check(&self) {
        let shared = self.setup_check.clone();
        let wake = self.wake.0 as isize;
        let _ = std::thread::Builder::new().name("einrichtung".into()).spawn(move || unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let public = netz::public_network();
            let fw = netz::firewall_rule();
            if let Ok(mut s) = shared.lock() {
                *s = (Some(public.is_none()), public.unwrap_or_default(), fw);
            }
            let _ = SetEvent(HANDLE(wake as *mut core::ffi::c_void));
        });
    }

    /// Fehlerbericht als ZIP auf dem Desktop speichern und im Explorer zeigen
    unsafe fn make_report(&mut self) {
        let mut extra = vec![];
        if let Ok(dev) = self.gfx.d3d.cast::<IDXGIDevice>() {
            if let Ok(desc) = dev.GetAdapter().and_then(|a| a.GetDesc()) {
                let n = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
                extra.push(format!("Grafikkarte: {} ({} MB)", String::from_utf16_lossy(&desc.Description[..n]), desc.DedicatedVideoMemory / (1 << 20)));
            }
        }
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        if EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() {
            extra.push(format!("Monitor: {}x{} mit {} Hz, Skalierung {:.0} %", dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency, self.scale * 100.0));
        }
        let public = self.public_net.lock().ok().and_then(|n| n.clone());
        extra.push(format!("Netzwerk öffentlich: {}", public.as_deref().unwrap_or("nein")));
        extra.push(format!("iPhone per USB-Hotspot: {}", if self.usb.load(std::sync::atomic::Ordering::Relaxed) { "ja" } else { "nein" }));
        extra.push(format!("Android-Werkzeuge: {}", if self.android.is_some() { "ja" } else { "nein" }));
        extra.push(format!("Verbunden: {} ({})", if self.connected { "ja" } else { "nein" }, self.client_name.as_deref().unwrap_or("-")));
        extra.push(format!("H.265 verfügbar: {}", if decoder::hevc_available() { "ja" } else { "nein" }));
        self.settings.log("Fehlerbericht wird erstellt");
        let note = match bericht::create(&self.settings.dir, &extra) {
            Ok(path) => {
                self.settings.log(&format!("Fehlerbericht gespeichert: {}", path.display()));
                // im Explorer mit markierter Datei zeigen
                {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
                }
                tr("Fehlerbericht auf dem Desktop gespeichert", "Error report saved to the desktop").to_string()
            }
            Err(e) => {
                self.settings.log(&format!("Fehlerbericht fehlgeschlagen: {e}"));
                format!("{} {e}", tr("Fehlerbericht fehlgeschlagen:", "Error report failed:"))
            }
        };
        if let Some(m) = self.menu.as_mut() {
            m.note = note;
        }
    }

    /// Neues Tastenkürzel für den Mini- bzw. Präsentationsmodus übernehmen (Seite Einstellungen, Abschnitt „Fenster“)
    fn capture_key(&mut self, vk: u16, mods: u8) {
        let k = VIRTUAL_KEY(vk);
        // Umschalttasten allein zählen nicht: auf die eigentliche Taste warten
        if matches!(k, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN | VK_CAPITAL | VK_NUMLOCK) {
            return;
        }
        let Some(m) = self.menu.as_mut() else { return };
        if k == VK_ESCAPE {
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
            m.present_key = name.clone();
            self.settings.present_key = (mods, vk);
        } else {
            m.mini_key = name.clone();
            self.settings.mini_key = (mods, vk);
        }
        self.settings.save();
        self.settings.log(&format!("Tastenkürzel {}: {name}", if present { "Präsentationsmodus" } else { "Mini-Modus" }));
    }

    // -----------------------------------------------------------------------
    // Mini-Modus: kleines randloses Fenster nur mit dem Bild (kein „immer im Vordergrund“)
    // -----------------------------------------------------------------------

    unsafe fn toggle_mini(&mut self) -> Result<()> {
        if self.mini {
            self.exit_mini()
        } else {
            self.enter_mini()
        }
    }

    /// Größe des Mini-Fensters für die aktuelle Lage
    fn mini_size(&self) -> (i32, i32) {
        let (w, h) = Layout::mini_size(self.mini_w, self.shape.aspect, self.landscape);
        (w.round() as i32, h.round() as i32)
    }

    unsafe fn enter_mini(&mut self) -> Result<()> {
        if self.mini {
            return Ok(());
        }
        if self.fullscreen {
            self.toggle_fullscreen()?;
        }
        if self.present {
            self.exit_present()?;
        }
        self.finish_name_edit(true);
        if self.menu.is_some() {
            self.close_menu();
        }
        self.cancel_pairing();
        // laufende Drehung sofort beenden
        if let Some(a) = self.rot_anim.take() {
            self.angle = a.to;
        }
        let mut rc = RECT::default();
        GetWindowRect(self.hwnd, &mut rc)?;
        self.mini_saved = (rc, self.phone_w);
        self.mini = true;
        self.collapsed_tip_reset();
        let aspect = self.shape.aspect.max(1.0);
        // zuletzt benutzte Größe/Position (falls der Monitor noch da ist), sonst unten rechts mit ca. 40 % der Bildschirmhöhe
        let saved = self.settings.mini.and_then(|(x, y, w)| {
            let m = MonitorFromPoint(POINT { x: x + (w / 2.0) as i32, y: y + (w / 2.0) as i32 }, MONITOR_DEFAULTTONULL);
            (!m.is_invalid()).then_some(((x, y, w), m))
        });
        let mon = saved.map(|s| s.1).unwrap_or_else(|| MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST));
        let saved = saved.map(|s| s.0);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let (mut x, mut y) = match saved {
            Some((x, y, w)) => {
                self.mini_w = w;
                (x, y)
            }
            None => {
                let wh = (work.bottom - work.top) as f32;
                self.mini_w = if self.landscape { wh * 0.3 } else { wh * 0.4 / aspect }.max(80.0 * self.scale);
                let (w, h) = self.mini_size();
                let m = (16.0 * self.scale) as i32;
                (work.right - w - m, work.bottom - h - m)
            }
        };
        let (mut w, mut h) = self.mini_size();
        // nie größer als der Bildschirm (z. B. gespeicherte Größe, jetzt quer)
        let (ww, wh) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
        if w as f32 > ww || h as f32 > wh {
            let k = (ww / w as f32).min(wh / h as f32);
            self.mini_w *= k;
            (w, h) = self.mini_size();
            (x, y) = (work.right - w, work.bottom - h);
        }
        // ganz auf dem Bildschirm halten
        let x = x.clamp(work.left, (work.right - w).max(work.left));
        let y = y.clamp(work.top, (work.bottom - h).max(work.top));
        SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        self.apply_pending_resize()?;
        self.save_mini();
        self.settings.log("Mini-Modus an");
        self.dirty = true;
        Ok(())
    }

    unsafe fn exit_mini(&mut self) -> Result<()> {
        if !self.mini {
            return Ok(());
        }
        self.save_mini();
        self.mini = false;
        // phone_w bleibt im Mini-Modus unverändert (passt sich nur einem neuen Modell an)
        let r = self.mini_saved.0;
        let (w, h) = self.window_size_for(self.landscape);
        let (cx, cy) = if r.right > r.left { ((r.left + r.right) / 2, (r.top + r.bottom) / 2) } else {
            let mut rc = RECT::default();
            GetWindowRect(self.hwnd, &mut rc)?;
            ((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2)
        };
        SetWindowPos(self.hwnd, None, cx - w / 2, cy - h / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        self.apply_pending_resize()?;
        self.settings.log("Mini-Modus aus");
        self.dirty = true;
        Ok(())
    }

    /// Mini-Fenster an neue Größe/Lage anpassen; die Ecke, an der es klebt, bleibt stehen
    unsafe fn resize_mini(&mut self) -> Result<()> {
        let mut rc = RECT::default();
        GetWindowRect(self.hwnd, &mut rc)?;
        let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let (mut w, mut h) = self.mini_size();
        // nie größer als der Bildschirm
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        if w > ww || h > wh {
            let k = (ww as f32 / w as f32).min(wh as f32 / h as f32);
            self.mini_w *= k;
            (w, h) = self.mini_size();
        }
        let right = (rc.left + rc.right) / 2 > (work.left + work.right) / 2;
        let bottom = (rc.top + rc.bottom) / 2 > (work.top + work.bottom) / 2;
        let x = if right { rc.right - w } else { rc.left };
        let y = if bottom { rc.bottom - h } else { rc.top };
        let x = x.clamp(work.left, (work.right - w).max(work.left));
        let y = y.clamp(work.top, (work.bottom - h).max(work.top));
        SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        self.apply_pending_resize()?;
        self.dirty = true;
        Ok(())
    }

    /// Position und Größe des Mini-Fensters merken
    unsafe fn save_mini(&mut self) {
        let mut rc = RECT::default();
        if self.mini && !IsIconic(self.hwnd).as_bool() && GetWindowRect(self.hwnd, &mut rc).is_ok() {
            self.settings.mini = Some((rc.left, rc.top, self.mini_w));
            self.settings.save();
        }
    }

    // -----------------------------------------------------------------------
    // Präsentationsmodus: ganzer Monitor, Handy mit Rahmen groß in der Mitte vor ruhigem Hintergrund
    // (für Vorführungen und Bildschirmaufnahmen). Leiste nur am rechten Rand, Mauszeiger blendet aus.
    // -----------------------------------------------------------------------

    unsafe fn toggle_present(&mut self) -> Result<()> {
        if self.present {
            self.exit_present()
        } else {
            self.enter_present()
        }
    }

    unsafe fn enter_present(&mut self) -> Result<()> {
        if self.present {
            return Ok(());
        }
        // aus Mini-Modus oder Vollbild: erst zur normalen Fenstergröße zurück, die wird gemerkt
        if self.mini {
            self.exit_mini()?;
        }
        if self.fullscreen {
            self.toggle_fullscreen()?;
        }
        let mut rc = RECT::default();
        GetWindowRect(self.hwnd, &mut rc)?;
        // Gehäusehöhe merken (bleibt auch gleich, wenn sich unterdessen das Modell ändert)
        self.present_saved = (rc, self.phone_w * self.shape.ratio());
        self.present = true;
        self.present_bg_failed = None;
        self.present_refit = false;
        self.collapsed_tip_reset();
        self.present_hint = Some(Instant::now());
        self.present_mouse_at = Instant::now();
        self.present_fit()?;
        let pw = Layout::present_phone_w(self.gfx.width as f32, self.gfx.height as f32, self.scale, self.shape.ratio(), self.landscape);
        self.present_pw.snap(pw);
        self.phone_w = pw;
        LAYOUT.with(|l| l.set(Some(self.layout())));
        self.settings.log("Präsentationsmodus an");
        self.dirty = true;
        Ok(())
    }

    unsafe fn exit_present(&mut self) -> Result<()> {
        if !self.present {
            return Ok(());
        }
        self.present = false;
        self.present_hint = None;
        self.present_refit = false;
        show_cursor();
        ui::release_present_bg();
        // alte Größe und Mitte, passend zur aktuellen Lage und zum (evtl. neuen) Modell
        let (r, h) = self.present_saved;
        if h > 0.0 {
            self.phone_w = h / self.shape.ratio();
        }
        self.clamp_to_screen();
        let (w, h) = self.window_size_for(self.landscape);
        let (cx, cy) = if r.right > r.left {
            ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
        } else {
            let mut rc = RECT::default();
            GetWindowRect(self.hwnd, &mut rc)?;
            ((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2)
        };
        SetWindowPos(self.hwnd, None, cx - w / 2, cy - h / 2, w, h, SWP_NOZORDER)?;
        self.apply_pending_resize()?;
        self.settings.log("Präsentationsmodus aus");
        self.dirty = true;
        Ok(())
    }

    /// Fenster auf den ganzen aktuellen Monitor legen (beim Einschalten, nach DPI-/Auflösungswechsel)
    unsafe fn present_fit(&mut self) -> Result<()> {
        let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return Ok(());
        }
        let r = mi.rcMonitor;
        SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER)?;
        self.apply_pending_resize()
    }

    /// Präsentationsmodus fortschreiben: Handygröße, Hinweis, Mauszeiger. Gibt zurück, ob noch etwas läuft.
    unsafe fn step_present(&mut self, dt: f32) -> bool {
        if !self.present {
            show_cursor();
            return false;
        }
        let mut busy = false;
        // Handy füllt die Höhe; bei Drehung oder anderem Modell gleitet die Größe mit
        let target = Layout::present_phone_w(self.gfx.width as f32, self.gfx.height as f32, self.scale, self.shape.ratio(), self.landscape);
        busy |= self.present_pw.step(target, dt, 0.36, 1.0);
        self.phone_w = self.present_pw.v;
        if let Some(t) = self.present_hint {
            if t.elapsed().as_secs_f32() < PRESENT_HINT_SECS {
                busy = true;
            } else {
                self.present_hint = None;
                self.dirty = true;
            }
        }
        // Mauszeiger: nach 2 s Stillstand ausblenden (nicht über der Leiste und nicht bei offenem Menü)
        if self.menu.is_some() {
            show_cursor();
        } else if self.present_cursor_wait() == Some(0) {
            hide_cursor();
            self.dirty = true;
        }
        busy
    }

    /// Millisekunden, bis der Mauszeiger ausgeblendet werden soll (None = gerade nicht nötig)
    fn present_cursor_wait(&self) -> Option<u32> {
        if !self.present || !self.hover || self.menu.is_some() || self.pressed.is_some() || cursor_hidden() || self.layout().near_bar(self.mouse) {
            return None;
        }
        let left = PRESENT_CURSOR_SECS - self.present_mouse_at.elapsed().as_secs_f32();
        Some((left.max(0.0) * 1000.0).ceil() as u32)
    }

    /// Deckkraft des Hinweises „Esc zum Beenden“: kurz einblenden, stehen lassen, weich ausblenden
    fn present_hint_alpha(&self) -> f32 {
        let Some(t) = self.present_hint.filter(|_| self.present) else { return 0.0 };
        let e = t.elapsed().as_secs_f32();
        (e / 0.25).min(1.0) * (1.0 - ((e - (PRESENT_HINT_SECS - 0.5)) / 0.5).clamp(0.0, 1.0))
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
            self.dirty = true;
        }
        if !self.perf_visible() {
            if self.perf_text.take().is_some() {
                self.dirty = true;
            }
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
        v.hevc = self.decoder.as_ref().map(|d| d.is_hevc());
        v.hardware = self.decoder.as_ref().map(|d| d.hardware());
        v.en = english();
        v.ko = korean();
        v.size = self.video.as_ref().map(|v| (v.width, v.height)).unwrap_or((0, 0));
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
            self.dirty = true;
        }
    }

    /// Millisekunden bis zum nächsten Auffrischen der Leistungsanzeige bzw. Ausblenden der Rückmeldung
    fn perf_wait(&self) -> Option<u32> {
        let toast = self.toast.as_ref().map(|(_, until)| until.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
        let perf = self.perf_visible().then_some(leistung::INTERVAL.as_millis() as u32);
        match (toast, perf) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Kurze Rückmeldung unten im Bild (und im offenen Menü)
    fn show_toast(&mut self, t: String) {
        if let Some(m) = self.menu.as_mut() {
            m.note = t.clone();
        }
        self.toast = Some((t, Instant::now() + Duration::from_millis(1600)));
        self.dirty = true;
    }

    fn set_perf_overlay(&mut self, on: bool) {
        if self.settings.perf_overlay == on {
            return;
        }
        self.settings.perf_overlay = on;
        self.settings.save();
        self.settings.log(if on { "Leistungsanzeige an" } else { "Leistungsanzeige aus" });
        let chosen = self.menu_chosen();
        if let Some(m) = self.menu.as_mut() {
            m.chosen = chosen;
        }
        self.dirty = true;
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

    /// Fenster immer im Vordergrund bzw. wieder normal. Alle übrigen SetWindowPos-Aufrufe nutzen
    /// SWP_NOZORDER, daher bleibt die Einstellung bei Vollbild, Präsentation, Mini-Modus und Minimieren erhalten.
    unsafe fn apply_topmost(&self) {
        let after = if self.settings.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        if let Err(e) = SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) {
            self.settings.log(&format!("Immer im Vordergrund: {e}"));
        }
    }

    fn set_topmost(&mut self, on: bool) {
        if self.settings.topmost == on {
            return;
        }
        self.settings.topmost = on;
        unsafe { self.apply_topmost() };
        self.settings.save();
        self.settings.log(if on { "Immer im Vordergrund an" } else { "Immer im Vordergrund aus" });
        let chosen = self.menu_chosen();
        if let Some(m) = self.menu.as_mut() {
            m.chosen = chosen;
        }
        self.dirty = true;
    }

    fn toggle_topmost(&mut self) {
        let on = !self.settings.topmost;
        self.set_topmost(on);
        self.show_toast(if on { tr("Immer im Vordergrund: an", "Always on top: on") } else { tr("Immer im Vordergrund: aus", "Always on top: off") }.into());
    }

    // -----------------------------------------------------------------------
    // Minimier-Animation: Fenster schrumpft Richtung Taskleiste und blendet aus, danach minimieren;
    // beim Wiederherstellen umgekehrt. Läuft über DirectComposition (Videobild läuft normal weiter).
    // -----------------------------------------------------------------------

    /// Minimieren (gelber Knopf, Taskleiste, Fenstermenü): mit kurzer Animation, wenn Windows animiert
    unsafe fn minimize(&mut self) {
        if IsIconic(self.hwnd).as_bool() {
            return;
        }
        // läuft schon (z. B. Doppelklick auf den gelben Knopf): nichts tun
        if self.min_anim.as_ref().is_some_and(|a| a.to == 0.0) {
            return;
        }
        if !window_animations() {
            self.min_anim = None;
            self.set_min_v(1.0);
            let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            return;
        }
        // auch mitten im Einblenden: von der aktuellen Sichtbarkeit aus weiter
        self.min_anim = Some(Anim { from: self.min_v, to: 0.0, start: Instant::now(), dur: 0.2 });
        self.dirty = true;
    }

    /// Minimier-Animation fortschreiben. Gibt zurück, ob sie noch läuft.
    unsafe fn step_minimize(&mut self) -> bool {
        // z. B. Tray / zweite Instanz: ShowWindow(SW_RESTORE) lief erst nach dem Übernehmen am Anfang des Durchlaufs
        self.adopt_restore_hide();
        if self.min_hidden {
            // wiederhergestellt (Taskleiste, Tray, zweite Instanz): weich einblenden und wachsen
            // (von 0, wenn `hide_for_restore` rechtzeitig ausgeblendet hat, sonst ist es schon sichtbar)
            self.min_hidden = false;
            self.min_reset_at = None;
            RESTORE_FADE.with(|c| c.borrow_mut().take());
            if window_animations() {
                self.min_anim = Some(Anim { from: self.min_v.min(1.0), to: 1.0, start: Instant::now(), dur: 0.24 });
            } else {
                self.min_anim = None;
                self.set_min_v(1.0);
            }
        }
        let Some(a) = &self.min_anim else { return false };
        let (v, done) = a.value();
        let to = a.to;
        if !done {
            self.set_min_v(v);
            return true;
        }
        self.min_anim = None;
        if to == 0.0 {
            self.set_min_v(0.0);
            // ausgeblendet minimieren; klappt das nicht, blendet der nächste Durchlauf wieder ein.
            // Minimiert macht die Hauptschleife den Inhalt kurz danach wieder sichtbar (Vorschaubild).
            self.min_hidden = true;
            self.min_reset_at = None;
            let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
        } else {
            // wieder exakt wie vorher (Deckkraft 1, keine Skalierung/Verschiebung)
            self.set_min_v(1.0);
        }
        false
    }

    /// Ausblenden fürs Wiederherstellen vorbereiten (Fenster ist minimiert, Inhalt wieder sichtbar)
    unsafe fn arm_restore_fade(&self) {
        match self.gfx.dcomp.CreateEffectGroup() {
            Ok(effect) => RESTORE_FADE.with(|c| {
                *c.borrow_mut() = Some(RestoreFade {
                    dcomp: self.gfx.dcomp.clone(),
                    visual: self.gfx.visual.clone(),
                    effect,
                    w: self.gfx.width as f32,
                    h: self.gfx.height as f32,
                })
            }),
            // ohne Vorbereitung erscheint das Fenster beim Wiederherstellen einfach direkt
            Err(e) => self.settings.log(&format!("Minimier-Animation: {e}")),
        }
    }

    /// Hat die Fensterprozedur beim Wiederherstellen schon ausgeblendet (`hide_for_restore`)? Dann diesen Zustand
    /// übernehmen: unsichtbar, beim nächsten nicht minimierten Durchlauf weich einblenden.
    fn adopt_restore_hide(&mut self) {
        if let Some(e) = RESTORE_HIDDEN.with(|c| c.borrow_mut().take()) {
            self.gfx.effect = Some(e);
            self.min_v = 0.0;
            self.min_anim = None;
            self.min_hidden = true;
            self.min_reset_at = None;
            self.dirty = true;
        }
    }

    /// Sichtbarkeit des ganzen Fensters setzen (1 = normal)
    unsafe fn set_min_v(&mut self, v: f32) {
        if v >= 1.0 && self.min_v >= 1.0 && self.gfx.effect.is_none() {
            return;
        }
        self.min_v = v.clamp(0.0, 1.0);
        if let Err(e) = self.gfx.set_window_fx(self.min_v) {
            self.settings.log(&format!("Minimier-Animation: {e}"));
        }
    }

    /// Hinweise der Leiste zurücksetzen (im Mini-Modus gibt es keine Leiste)
    fn collapsed_tip_reset(&mut self) {
        self.tip = None;
        self.tip_btn = None;
        self.pressed = None;
    }

    /// Namenseingabe beenden (übernehmen oder verwerfen)
    /// Android-Koppeln abbrechen und den QR-Code ausblenden
    fn cancel_pairing(&mut self) {
        if self.pair_qr.is_some() {
            self.settings.log("Android: Koppeln abgebrochen");
        }
        self.pair_qr = None;
        self.dirty = true;
        if let Some(a) = &self.android {
            a.cancel_pairing();
        }
    }

    fn finish_name_edit(&mut self, keep: bool) {
        let Some(m) = self.menu.as_mut().filter(|m| m.editing) else { return };
        m.editing = false;
        let name = m.name.trim().to_string();
        if keep && !name.is_empty() && name != self.settings.name {
            self.settings.name = name;
            self.apply_settings(true);
        } else {
            m.name = self.settings.name.clone();
        }
    }

    /// Einstellungen speichern; Änderungen am AirPlay-Dienst brauchen einen Neustart des Dienstes.
    fn apply_settings(&mut self, restart_bridge: bool) {
        self.settings.save();
        let note = if restart_bridge && self.connected {
            tr("Gespeichert. Bitte am iPhone neu verbinden.", "Saved. Please reconnect on the iPhone.")
        } else {
            tr("Gespeichert", "Saved")
        };
        let chosen = self.menu_chosen();
        if let Some(m) = self.menu.as_mut() {
            m.chosen = chosen;
            m.name = self.settings.name.clone();
            m.note = note.into();
        }
        if restart_bridge {
            self.bridge = None;
            self.on_disconnected();
            self.start_bridge();
        }
    }

    unsafe fn press(&mut self, b: Button) -> Result<()> {
        match b {
            Button::Minimize => self.minimize(),
            Button::Close => self.running = false,
            Button::Fullscreen => self.toggle_fullscreen()?,
            Button::Pause => self.toggle_pause()?,
            Button::Volume => {
                self.muted = !self.muted;
                self.apply_volume();
            }
            Button::Settings => {
                if self.mini {
                    self.exit_mini()?;
                }
                if self.menu.is_some() {
                    self.finish_name_edit(true);
                    self.close_menu();
                } else {
                    self.menu = Some(self.new_menu());
                }
            }
            Button::Mini => self.toggle_mini()?,
            Button::Disconnect => {
                if self.android_on {
                    // Android trennen: erst nach erneutem Einstecken wieder verbinden
                    if let Some(a) = &self.android {
                        a.disconnect();
                    }
                    self.android_on = false;
                    self.on_disconnected();
                } else {
                    // Verbindung trennen: Dienst neu starten
                    self.bridge = None;
                    self.on_disconnected();
                    self.start_bridge();
                }
            }
            Button::Collapse => self.collapsed = !self.collapsed,
            Button::Rotate => {
                // Nur im Foto-/Video-Modus: iOS verrät dort nicht, wie das Handy gehalten wird
                if self.media_mode && self.rot_anim.is_none() {
                    self.manual_rot = true;
                    self.toggle_rotation()?;
                }
            }
        }
        LAYOUT.with(|l| l.set(Some(self.layout())));
        Ok(())
    }

    unsafe fn render(&mut self, new_frame: bool) -> Result<()> {
        let layout = self.layout();
        // Trefferprüfung von Windows (WM_NCHITTEST) immer mit dem gezeichneten Stand füttern,
        // sonst greift z. B. nach dem Seitenwechsel im Menü noch die alte Menügröße
        LAYOUT.with(|l| l.set(Some(layout)));
        let last_audio = self.audio_at.load(std::sync::atomic::Ordering::Relaxed);
        let audio_now = self.connected && qpc_ns().saturating_sub(last_audio) < 2_000_000_000;
        if audio_now && self.video.is_none() {
            self.audio_session = true;
        }
        let name = &self.settings.name;
        let message = if let Some(p) = &self.problem {
            (tr("Problem", "Problem").to_string(), p.clone())
        } else if self.connected {
            let who = self.client_name.clone().unwrap_or_else(|| "iPhone".into());
            let l = lang();
            if self.stalled {
                match l {
                    Lang::De => ("Verbindung unterbrochen".to_string(), format!("Warte auf {who} …\nIst das WLAN wieder da?")),
                    Lang::En => ("Connection interrupted".to_string(), format!("Waiting for {who} …\nIs the Wi-Fi back?")),
                    Lang::Ko => ("연결 중단됨".to_string(), format!("{who} 응답을 기다리는 중…\nWi-Fi가 다시 연결됐나요?")),
                }
            } else if audio_now {
                match l {
                    Lang::De => (format!("Ton von {who}"), "Es wird nur Ton übertragen".to_string()),
                    Lang::En => (format!("Audio from {who}"), "Only audio is being streamed".to_string()),
                    Lang::Ko => (format!("{who}의 소리"), "소리만 전송되고 있습니다".to_string()),
                }
            } else if self.audio_session {
                match l {
                    Lang::De => (format!("Verbunden mit {who}"), "Ton pausiert. Warte auf Bild oder Ton …".to_string()),
                    Lang::En => (format!("Connected to {who}"), "Audio paused. Waiting for picture or sound …".to_string()),
                    Lang::Ko => (format!("{who}에 연결됨"), "소리가 일시 정지되었습니다. 화면이나 소리를 기다리는 중…".to_string()),
                }
            } else {
                match l {
                    Lang::De => (format!("Verbinde mit {who} …"), "Gleich geht's los".to_string()),
                    Lang::En => (format!("Connecting to {who} …"), "Almost there".to_string()),
                    Lang::Ko => (format!("{who}에 연결하는 중…"), "거의 다 됐습니다".to_string()),
                }
            }
        } else if let Some((title, t, _)) = self.pair_note.as_ref().filter(|(_, _, at)| at.elapsed() < Duration::from_secs(10)) {
            (title.clone(), t.clone())
        } else if let Some((who, _)) = self.lost.as_ref().filter(|_| self.bridge.is_some()) {
            // Verbindung ging unterwegs verloren (WLAN weg): SynqX ist sofort wieder bereit
            match lang() {
                Lang::De => ("Verbindung verloren".to_string(), format!("SynqX ist wieder bereit.\nAm {who}: Bildschirmsynchronisierung → {name}")),
                Lang::En => ("Connection lost".to_string(), format!("SynqX is ready again.\nOn {who}: Screen Mirroring → {name}")),
                Lang::Ko => ("연결 끊김".to_string(), format!("SynqX가 다시 준비되었습니다.\n{who}에서: 화면 미러링 → {name}")),
            }
        } else if let Some(n) = &self.notice {
            (tr("Android-Handy", "Android phone").to_string(), n.clone())
        } else if let Some(net) = self.bridge.as_ref().and(self.public_net.lock().ok()).and_then(|n| n.clone()) {
            match lang() {
                Lang::De => (
                    "Netzwerk steht auf „Öffentlich“".to_string(),
                    format!("In „{net}“ findet das iPhone den PC evtl. nicht.\nWindows-Einstellungen → Netzwerk und Internet → Eigenschaften → Privates Netzwerk"),
                ),
                Lang::En => (
                    "Network is set to “Public”".to_string(),
                    format!("On “{net}” the iPhone may not find the PC.\nWindows Settings → Network & internet → Properties → Private network"),
                ),
                Lang::Ko => (
                    "네트워크가 ‘공용’으로 설정되어 있습니다".to_string(),
                    format!("‘{net}’ 네트워크에서는 iPhone이 PC를 찾지 못할 수 있습니다.\nWindows 설정 → 네트워크 및 인터넷 → 속성 → 개인 네트워크"),
                ),
            }
        } else if self.bridge.is_some() && self.need_hevc {
            // iPhone schickt H.265 (per USB-Kabel ab iOS 27), dieser PC kann es nicht abspielen
            match lang() {
                Lang::De => (
                    "iPhone schickt H.265".to_string(),
                    "„HEVC-Videoerweiterungen“ aus dem Microsoft Store installieren\noder ohne Kabel per WLAN verbinden".to_string(),
                ),
                Lang::En => (
                    "iPhone sends H.265".to_string(),
                    "Install “HEVC Video Extensions” from the Microsoft Store\nor connect without cable over Wi-Fi".to_string(),
                ),
                Lang::Ko => (
                    "iPhone이 H.265로 전송합니다".to_string(),
                    "Microsoft Store에서 ‘HEVC 비디오 확장’을 설치하거나\n케이블 없이 Wi-Fi로 연결하세요".to_string(),
                ),
            }
        } else if self.bridge.is_some() {
            let usb = self.usb.load(std::sync::atomic::Ordering::Relaxed);
            match (lang(), usb) {
                (Lang::De, false) => ("Warte auf iPhone …".to_string(), format!("Kontrollzentrum → Bildschirmsynchronisierung → {name}")),
                (Lang::En, false) => ("Waiting for iPhone …".to_string(), format!("Control Center → Screen Mirroring → {name}")),
                (Lang::Ko, false) => ("iPhone을 기다리는 중…".to_string(), format!("제어 센터 → 화면 미러링 → {name}")),
                (Lang::De, true) => ("iPhone per USB-Kabel erkannt".to_string(), format!("Kontrollzentrum → Bildschirmsynchronisierung → {name}\nDas Bild kommt übers Kabel")),
                (Lang::En, true) => ("iPhone connected via USB".to_string(), format!("Control Center → Screen Mirroring → {name}\nThe picture comes over the cable")),
                (Lang::Ko, true) => ("USB 케이블로 iPhone 연결됨".to_string(), format!("제어 센터 → 화면 미러링 → {name}\n화면은 케이블로 전송됩니다")),
            }
        } else {
            (tr("Starte …", "Starting …").to_string(), String::new())
        };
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
            video: self.video.as_ref().map(|v| (&v.bitmap, v.width, v.height)),
            crop: self.crop,
            menu: self.menu.as_ref().or(self.menu_ghost.as_ref().filter(|_| fx.menu > 0.01)),
            message,
            pin: if self.video.is_none() { self.pin.as_ref().map(|p| p.0.clone()) } else { None },
            update: if self.video.is_none() { self.update_text() } else { None },
            update_hover: layout.update_rect().is_some_and(|r| {
                let (x, y) = self.mouse;
                x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
            }),
            pair_hover: self.pair_qr.is_some() && self.menu.is_none() && layout.pair_close_hit(self.mouse.0, self.mouse.1),
            // kurze Rückmeldung (Strg + I / Strg + T) vor dem Verbindungs-Hinweis
            banner: match &self.toast {
                Some((t, until)) if Instant::now() < *until => Some(t.clone()),
                _ => self.banner.as_ref().filter(|_| self.video.is_some()).map(|(t, _)| t.clone()),
            },
            mini_hover: layout.mini_exit_hit(self.mouse.0, self.mouse.1),
            mini_tip: format!("{} ({})", tr("Mini-Modus", "Mini mode"), key_name(self.settings.mini_key)),
            present_bg: self.settings.present_bg,
            present_hint: self.present_hint_alpha(),
            perf: self.perf_text.as_deref(),
        };
        let bg_key = (self.gfx.width, self.gfx.height, self.settings.present_bg);
        if layout.present && self.present_bg_failed != Some(bg_key) {
            // Hintergrund nur bei neuer Größe/neuem Stil berechnen (sonst nur kopieren)
            if let Err(e) = ui::prepare_present_bg(&self.gfx.dc, self.gfx.width, self.gfx.height, self.settings.present_bg) {
                self.settings.log(&format!("Präsentations-Hintergrund: {e}"));
                self.present_bg_failed = Some(bg_key);
            }
        }
        let dc = &self.gfx.dc;
        dc.BeginDraw();
        ui::draw(dc, &self.gfx.dwrite, &layout, &state)?;
        dc.EndDraw(None, None)?;
        // Neues Videobild: sofort abgeben, nicht auf V-Sync warten
        let sync = if new_frame { 0 } else { 1 };
        self.gfx.swapchain.Present(sync, DXGI_PRESENT(0)).ok()?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Verbindung zum iPhone
    // -----------------------------------------------------------------------

    /// Android-Unterstützung starten, falls adb.exe und scrcpy-Server neben der App liegen
    fn start_android(&mut self) {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_default();
        let Some(tools) = android::find_tools(&exe_dir) else {
            self.settings.log("Android: adb/scrcpy-Server nicht mitgeliefert, Android aus");
            return;
        };
        let opts = android::Options {
            tools,
            max_fps: self.settings.fps,
            // längste Bildseite: wie beim iPhone höchstens 2160 (Auto), 1440p bis 2304 – mehr schafft der
            // H.264-Decoder von Windows nicht (max. 4096 × 2304); Handys mit schwachem Encoder verkleinert scrcpy selbst
            max_size: match self.settings.size {
                (1920, 1080) => 1920,
                (2560, 1440) => 2304,
                _ => 2160,
            },
        };
        let tx = std::sync::Mutex::new(self.event_tx.clone());
        let wake = self.wake.0 as isize;
        let player = self.player.clone();
        let audio_at = self.audio_at.clone();
        let log_dir = self.settings.dir.clone();
        self.android = Some(android::Watcher::start(
            opts,
            qpc_ns,
            move |ev| {
                if let Ok(tx) = tx.lock() {
                    let _ = tx.send((ANDROID_GEN, ev));
                }
                unsafe {
                    let _ = SetEvent(HANDLE(wake as *mut core::ffi::c_void));
                }
            },
            move |pcm| {
                audio_at.store(qpc_ns(), std::sync::atomic::Ordering::Relaxed);
                player.push(pcm)
            },
            move |msg| log_line(&log_dir, msg),
        ));
    }

    /// Soll der AirPlay-Dienst H.265 anbieten? Ja, wenn eingestellt, wenn das iPhone per USB-Kabel
    /// verbunden ist (iOS 27 schickt dort nur H.265) oder wenn das iPhone es schon einmal verlangt hat –
    /// aber nur, wenn dieser PC H.265 abspielen kann.
    fn offer_h265(&self) -> bool {
        let wanted = self.settings.h265 || self.want_h265 || self.usb.load(std::sync::atomic::Ordering::Relaxed);
        wanted && !self.hevc_broken && decoder::hevc_available()
    }

    fn start_bridge(&mut self) {
        // ein (Neu-)Start ersetzt einen geplanten Neustart; der alte Dienst muss vorher weg (gleicher Port)
        self.restart_at = None;
        self.bridge = None;
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_default();
        let Some(path) = airplay::find_bridge(&exe_dir) else {
            self.problem = Some(
                tr(
                    "AirPlay-Dienst (airplay-bridge.exe) nicht gefunden.\nBitte neu installieren.",
                    "AirPlay service (airplay-bridge.exe) not found.\nPlease reinstall.",
                )
                .into(),
            );
            self.settings.log("airplay-bridge.exe nicht gefunden");
            return;
        };
        let mut dll_dirs = vec![];
        let msys = std::path::PathBuf::from(r"C:\msys64\ucrt64\bin");
        if msys.exists() {
            dll_dirs.push(msys);
        }
        let opts = airplay::Options {
            bridge: path,
            name: self.settings.name.clone(),
            data_dir: self.settings.dir.clone(),
            pin: self.settings.pin,
            size: self.settings.size,
            fps: self.settings.fps,
            h265: self.offer_h265(),
            debug: self.settings.debug_log,
            dll_dirs,
        };
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.settings.dir.join("airplay.log"))
            .ok();
        self.generation += 1;
        let gen = self.generation;
        let tx = self.event_tx.clone();
        let wake = self.wake.0 as isize;
        let player = self.player.clone();
        let audio_at = self.audio_at.clone();
        let result = airplay::Bridge::start(
            &opts,
            log,
            move |ev| {
                let _ = tx.send((gen, ev));
                unsafe {
                    let _ = SetEvent(HANDLE(wake as *mut core::ffi::c_void));
                }
            },
            move |pcm| {
                // Ton ohne Bild (z. B. Musik per AirPlay): Anzeige einmal aufwecken
                let now = qpc_ns();
                let before = audio_at.swap(now, std::sync::atomic::Ordering::Relaxed);
                if now.saturating_sub(before) > 2_000_000_000 {
                    unsafe {
                        let _ = SetEvent(HANDLE(wake as *mut core::ffi::c_void));
                    }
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
        self.dirty = true;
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
        if !self.running || planned {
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
        self.dirty = true;
    }

    unsafe fn wait(&self, timeout: u32) {
        // Nächstes gepuffertes Bild: genauen Wecker stellen
        if let Some(due) = self.next_due() {
            let now = qpc_ns();
            if due <= now {
                return;
            }
            let rel = -(((due - now) / 100) as i64).max(1); // 100-ns-Einheiten, negativ = relativ
            let _ = SetWaitableTimer(self.timer, &rel, 0, None, None, false);
            let _ = MsgWaitForMultipleObjects(Some(&[self.wake, self.timer]), false, timeout, QS_ALLINPUT);
            return;
        }
        let _ = MsgWaitForMultipleObjects(Some(&[self.wake]), false, timeout, QS_ALLINPUT);
    }

    fn apply_volume(&self) {
        self.player.set_volume(if self.muted { 0.0 } else { self.volume });
    }

    fn on_disconnected(&mut self) {
        // PIN bleibt stehen: das iPhone baut für die Eingabe eine neue Verbindung auf
        self.vq.clear();
        self.offs.clear();
        self.decoder = None;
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
        self.dec_recovery.clear();
        self.jitter_ns = 17_000_000.0;
        self.paused = false;
        self.stalled = false;
        self.banner = None;
        self.player.flush();
        self.dirty = true;
    }

    /// Puffer in Nanosekunden je nach Glättungs-Einstellung
    fn smooth_ns(&self) -> u64 {
        match self.settings.smooth {
            0 => 0,
            1 => self.jitter_ns as u64,
            _ => 40_000_000,
        }
    }

    /// Glättung „Auto“: Puffer so groß wählen, dass 95 % der Bilder der letzten 2 s rechtzeitig da waren.
    /// Wächst sofort, schrumpft langsam (sonst würde das Bild spürbar schneller/langsamer laufen).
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

    /// Pause: aktuelles Bild einfrieren. Der Decoder schreibt immer in dieselbe Textur,
    /// darum wird das Bild für die Pause in eine eigene Textur kopiert.
    unsafe fn toggle_pause(&mut self) -> Result<()> {
        self.paused = !self.paused;
        if !self.paused {
            return Ok(()); // das nächste Bild vom Decoder ersetzt das eingefrorene
        }
        let Some(v) = &self.video else { return Ok(()) };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        v.texture.GetDesc(&mut desc);
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        desc.MiscFlags = 0;
        desc.CPUAccessFlags = 0;
        desc.Usage = D3D11_USAGE_DEFAULT;
        let mut frozen = None;
        self.gfx.d3d.CreateTexture2D(&desc, None, Some(&mut frozen))?;
        let frozen = frozen.ok_or_else(|| Error::from(E_FAIL))?;
        self.gfx.d3d.GetImmediateContext()?.CopyResource(&frozen, &v.texture);
        let surface: IDXGISurface = frozen.cast()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: desc.Format, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let bitmap = self.gfx.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
        let (width, height) = (v.width, v.height);
        self.video = Some(Video { bitmap, texture: frozen, width, height });
        Ok(())
    }

    /// Anzeigezeitpunkt eines Bildes: Aufnahmezeit + schnellste gemessene Laufzeit + Puffer
    fn play_time(&self, remote: u64, arrival: u64) -> u64 {
        let d = self.smooth_ns();
        if d == 0 || remote == 0 {
            return arrival;
        }
        let Some(base) = self.offs.iter().map(|(_, o)| *o).min() else { return arrival };
        (remote as i64 + base).max(0) as u64 + d
    }

    /// Alle fälligen Bilder dekodieren (in Reihenfolge), das letzte zurückgeben
    unsafe fn drain_video(&mut self) -> Option<decoder::Frame> {
        let now = qpc_ns();
        let mut latest = None;
        while let Some((remote, arrival, _)) = self.vq.front() {
            let due = self.play_time(*remote, *arrival) <= now || self.vq.len() > 8;
            if !due {
                break;
            }
            let (_, _, data) = self.vq.pop_front().unwrap();
            if let Some(f) = self.decode_packet(&data) {
                latest = Some(f);
            }
        }
        latest
    }

    /// Wann das nächste Bild fällig ist (ns, QPC-Uhr)
    fn next_due(&self) -> Option<u64> {
        self.vq.front().map(|(r, a, _)| self.play_time(*r, *a))
    }

    unsafe fn decode_packet(&mut self, data: &[u8]) -> Option<decoder::Frame> {
        if self.decoder.is_none() {
            if self.decoder_failed {
                return None;
            }
            match decoder::Decoder::new(&self.gfx.d3d, self.stream_h265, self.stream_size) {
                Ok(d) => {
                    self.settings.log(&format!(
                        "Decoder bereit ({}, Grafikkarte: {})",
                        if d.is_hevc() { "H.265" } else { "H.264" },
                        if d.hardware() { "ja" } else { "nein" }
                    ));
                    self.decoder = Some(d);
                }
                Err(e) => {
                    self.decoder_failed = true;
                    self.settings.log(&format!("Video-Decoder: {e}"));
                    if self.stream_h265 {
                        // automatisch auf H.264 zurück: Dienst ohne H.265 neu starten, iPhone verbindet neu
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
                        self.problem = Some(format!("Video-Decoder: {e}"));
                    }
                    return None;
                }
            }
        }
        let dec = self.decoder.as_mut()?;
        self.decoder_used = true;
        let data = self.dec_recovery.prepare(data, self.stream_h265);
        match dec.decode(&data) {
            Ok(Some(f)) => {
                self.dec_recovery.frame();
                self.count_frame();
                Some(f)
            }
            Ok(None) => None,
            Err(e) => {
                self.settings.log(&format!("Dekodierfehler: {e}"));
                if self.dec_recovery.error(Instant::now()) {
                    // nur noch Fehler, kein Bild: Decoder beim nächsten Paket frisch anlegen
                    self.settings.log("Decoder hängt (seit Sekunden nur Fehler), wird neu angelegt");
                    self.decoder = None;
                }
                None
            }
        }
    }

    /// Ereignisse vom iPhone abarbeiten. Gibt zurück, ob ein neues Bild da ist.
    unsafe fn process_events(&mut self) -> Result<bool> {
        let mut latest: Option<decoder::Frame> = None;
        while let Ok((gen, ev)) = self.events.try_recv() {
            let from_android = gen == ANDROID_GEN;
            if gen != self.generation && !from_android {
                continue;
            }
            self.dirty = true;
            // Immer nur ein Handy: Android und iPhone sollen sich nicht gegenseitig ins Bild funken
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
                continue; // iPhone während Android-Spiegelung ignorieren
            }
            match ev {
                airplay::Event::Notice(n) => {
                    self.notice = n.filter(|t| !t.is_empty());
                    // Koppeln fertig? Ergebnis anzeigen, QR-Code weg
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
                    // Das iPhone schickt kein H.264 (z. B. per USB-Kabel ab iOS 27), der Dienst bot H.265 nicht an:
                    // ohne Bild bricht das iPhone nach ~30 s ab. Gleich trennen und mit H.265 neu starten.
                    let can = !self.hevc_broken && decoder::hevc_available();
                    if can && !self.bridge_h265 {
                        self.settings.log("iPhone verlangt H.265, AirPlay-Dienst startet mit H.265 neu");
                        self.want_h265 = true;
                        self.pair_note = Some((
                            tr("Umstellung auf H.265", "Switching to H.265").into(),
                            tr("Das iPhone schickt H.265. Bitte am iPhone neu verbinden.", "The iPhone sends H.265. Please reconnect on the iPhone.").into(),
                            Instant::now(),
                        ));
                    } else {
                        self.settings.log(if self.hevc_broken {
                            "iPhone verlangt H.265, das lässt sich auf diesem PC nicht abspielen"
                        } else {
                            "iPhone verlangt H.265, aber die HEVC-Videoerweiterung fehlt"
                        });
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
                    // Verbindung während einer Funkstille verloren: Hinweis zum erneuten Verbinden zeigen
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
                    self.decoder = None;
                    self.video = None;
                }
                airplay::Event::Pin(p) => self.pin = Some((p, Instant::now())),
                airplay::Event::Client { model, name, .. } => {
                    self.settings.log(&format!("iPhone: {name} ({model})"));
                    self.lost = None;
                    if !from_android && self.usb.load(std::sync::atomic::Ordering::Relaxed) {
                        self.settings.log("Verbindung über USB-Kabel (Persönlicher Hotspot)");
                    }
                    // iPhone verbindet sich: offenes Android-Koppeln nicht im Vordergrund stehen lassen
                    if !from_android && self.pair_qr.is_some() {
                        self.cancel_pairing();
                    }
                    self.client_name = Some(name);
                    self.connect_at = Some(Instant::now());
                    // Decoder schon jetzt anlegen, nicht erst beim ersten Bild (spart Zeit beim Verbinden)
                    if self.decoder.is_none() {
                        if let Ok(d) = decoder::Decoder::new_h264(&self.gfx.d3d) {
                            self.decoder = Some(d);
                            self.decoder_used = false;
                        }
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
                    self.set_shape(shape)?;
                }
                airplay::Event::Codec { h265, width, height } => {
                    self.stream_h265 = h265;
                    self.need_hevc = false;
                    self.stream_size = (width as u32, height as u32);
                    self.decoder_failed = false;
                    self.settings.log(if h265 { "Videoformat: H.265" } else { "Videoformat: H.264" });
                    let fits = self.decoder.as_ref().is_some_and(|d| d.is_hevc() == h265);
                    if !fits || self.decoder_used {
                        // neuer Videostrom: frischen Decoder sofort bereitstellen
                        // (der beim Verbinden vorbereitete bleibt, wenn er noch unbenutzt ist und passt)
                        self.decoder = decoder::Decoder::new(&self.gfx.d3d, h265, self.stream_size).ok();
                        self.decoder_used = false;
                    }
                }
                airplay::Event::Video { data, arrival_ns, remote_ns } => {
                    if self.net_last != 0 && arrival_ns > self.net_last {
                        self.net_gap = self.net_gap.max((arrival_ns - self.net_last) as f32 / 1e6);
                    }
                    self.net_last = arrival_ns;
                    // Falls die Uhren nicht zusammenpassen: Empfangszeit hier in der App nehmen
                    let now = qpc_ns();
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
            self.dirty = true;
        }
        // PIN nach 2 Minuten ausblenden
        if matches!(&self.pin, Some((_, t)) if t.elapsed() > Duration::from_secs(120)) {
            self.pin = None;
            self.dirty = true;
        }
        if let Some(f) = self.drain_video() {
            latest = Some(f);
        }
        let Some(frame) = latest else { return Ok(false) };
        if let Some(t) = self.connect_at.take() {
            self.settings.log(&format!("Erstes Bild {} ms nach der Verbindungsanfrage", t.elapsed().as_millis()));
        }
        self.pin = None;
        self.connected = true;
        self.lost = None;
        // erstes Bild: Einrichtungshilfe hat ihren Zweck erfüllt
        if self.menu.as_ref().is_some_and(|m| m.page == 2) {
            self.close_menu();
        }
        self.show_frame(frame)?;
        Ok(!self.paused)
    }

    unsafe fn show_frame(&mut self, f: decoder::Frame) -> Result<()> {
        if self.paused && self.video.is_some() {
            return Ok(()); // Pause: letztes Bild stehen lassen
        }
        let reuse = matches!(&self.video, Some(v) if v.texture == f.texture);
        if !reuse {
            let surface: IDXGISurface = f.texture.cast()?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                ..Default::default()
            };
            let bitmap = self.gfx.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.video = Some(Video { bitmap, texture: f.texture.clone(), width: f.width, height: f.height });
        }
        // Lage und Form aus dem Bild ableiten.
        // Nur ein Hochformat-Bild verrät die echte Bildschirmform des iPhones. Ein Querformat-Bild
        // zählt nur dann als „Handy gedreht“, wenn es dieselbe Form hat. Andere Querformate
        // (z. B. Fotos/Videos, die iOS formatfüllend schickt) werden ohne Drehen eingepasst.
        let landscape = f.width > f.height;
        let aspect = f.width.max(f.height) as f32 / f.width.min(f.height).max(1) as f32;
        if self.last_size != (f.width, f.height) {
            self.last_size = (f.width, f.height);
            self.settings.log(&format!("Bildgröße {}x{} (Form {:.3}, Rahmen {:.3})", f.width, f.height, aspect, self.shape.aspect));
        }
        let faltbar = self.shape.model.and_then(|m| m.innen.map(|i| (m.aussen.aspect(), i.aspect())));
        if let Some((ao, ai)) = faltbar {
            // Faltbares iPhone: am Bildformat erkennen, ob es zu- oder aufgeklappt ist
            let inner = (aspect - ai).abs() < (aspect - ao).abs();
            let soll = if inner { ai } else { ao };
            if (aspect - soll).abs() < 0.03 && (inner != self.shape.inner || (aspect - self.shape.aspect).abs() > 0.005) {
                self.settings.log(if inner { "iPhone aufgeklappt" } else { "iPhone zugeklappt" });
                self.set_shape(Shape { inner, aspect, ..self.shape })?;
            }
        } else if !landscape && aspect > 1.6 && (aspect - self.shape.aspect).abs() > 0.01 {
            self.set_shape(Shape { aspect, ..self.shape })?;
        }
        let tol = if faltbar.is_some() { 0.02 } else { 0.06 };
        let phone_shape = (aspect - self.shape.aspect).abs() < tol;
        if phone_shape != !self.media_mode {
            self.dirty = true;
        }
        self.media_mode = !phone_shape;
        if phone_shape {
            self.manual_rot = false;
            self.crop = None;
            self.crop_at = None;
            let rotated = landscape;
            if rotated != self.landscape && self.rot_anim.is_none() {
                self.toggle_rotation()?; // automatische Dreh-Animation
            }
        } else {
            // Foto-/Video-Modus: nicht drehen, schwarze Ränder abschneiden und groß anzeigen
            // Anfangs schnell (Ergebnis kommt eine Runde später), danach alle 300 ms
            let every = if self.crop.is_none() { 30 } else { 300 };
            let due = self.crop_at.is_none_or(|t| t.elapsed() > Duration::from_millis(every));
            if due {
                self.crop_at = Some(Instant::now());
                let tex = f.texture.clone();
                match self.detect_crop(&tex, f.width, f.height) {
                    Ok(c) => self.crop = c,
                    Err(e) => self.settings.log(&format!("Ausschnitt-Erkennung: {e}")),
                }
            }
            // Das iPhone verrät in diesem Modus nicht, wie es gehalten wird. Darum richtet sich
            // der Rahmen nach dem Inhalt: Querformat-Foto → quer, Hochformat-Foto → hochkant.
            if self.settings.media_rotate && !self.manual_rot && self.rot_anim.is_none() {
                if let Some([_, _, cw, ch]) = self.crop {
                    let r = cw / ch.max(1.0);
                    let want = if r > 1.15 { Some(true) } else if r < 0.87 { Some(false) } else { None };
                    if let Some(want) = want {
                        if want != self.landscape {
                            self.toggle_rotation()?;
                        }
                    }
                }
            }
        }
        Ok(())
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

    /// Sucht im Bild den Bereich ohne schwarze Ränder (Foto-Modus von iOS).
    /// Ohne Warten auf die Grafikkarte: Diesmal wird das Bild nur kopiert, ausgewertet wird
    /// die Kopie beim nächsten Aufruf. So ruckelt das Bild beim Erkennen nicht.
    unsafe fn detect_crop(&mut self, tex: &ID3D11Texture2D, w: u32, h: u32) -> Result<Option<[f32; 4]>> {
        let ctx = self.gfx.d3d.GetImmediateContext()?;
        let mut result = self.crop;
        if self.crop_pending {
            if let Some((staging, sw, sh)) = &self.staging {
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                match ctx.Map(staging, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut m)) {
                    Ok(()) => {
                        let (sw, sh) = (*sw, *sh);
                        let found = scan_content(m.pData as *const u8, m.RowPitch, sw, sh);
                        ctx.Unmap(staging, 0);
                        self.crop_pending = false;
                        if (sw, sh) == (w, h) {
                            if let Some(c) = found {
                                // kleine Schwankungen ignorieren, damit das Bild nicht zittert
                                let steady = self.crop.is_some_and(|old| old.iter().zip(c.iter()).all(|(a, b)| (a - b).abs() < 8.0));
                                if !steady {
                                    result = Some(c);
                                }
                            }
                        }
                    }
                    Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(self.crop),
                    Err(e) => {
                        self.crop_pending = false;
                        return Err(e);
                    }
                }
            } else {
                self.crop_pending = false;
            }
        }
        if !matches!(&self.staging, Some((_, sw, sh)) if *sw == w && *sh == h) {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            desc.MipLevels = 1;
            desc.ArraySize = 1;
            let mut st = None;
            self.gfx.d3d.CreateTexture2D(&desc, None, Some(&mut st))?;
            self.staging = st.map(|t| (t, w, h));
        }
        if let Some((staging, _, _)) = &self.staging {
            ctx.CopyResource(staging, tex);
            self.crop_pending = true;
        }
        Ok(result)
    }

    /// Handy nie größer als der Bildschirm (Arbeitsfläche) werden lassen
    unsafe fn clamp_to_screen(&mut self) {
        let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return;
        }
        let max_h = (mi.rcWork.bottom - mi.rcWork.top) as f32;
        let max_w = (mi.rcWork.right - mi.rcWork.left) as f32;
        let (w, h) = Layout::window_size(self.scale, self.phone_w, self.shape.ratio(), self.landscape);
        let k = (max_h / h).min(max_w / w).min(1.0);
        if k < 1.0 {
            self.phone_w = (self.phone_w * k).max(90.0 * self.scale);
        }
    }

    /// Neue Gehäuseform: Handyhöhe bleibt gleich, Fenster passt sich an.
    unsafe fn set_shape(&mut self, shape: Shape) -> Result<()> {
        let same_model = shape.model.map(|m| m.name) == self.shape.model.map(|m| m.name);
        if shape.style == self.shape.style && same_model && shape.inner == self.shape.inner && (shape.aspect - self.shape.aspect).abs() < 0.001 {
            // nur die Farbe hat sich geändert: kein neues Fenstermaß nötig
            self.shape = shape;
            self.dirty = true;
            LAYOUT.with(|l| l.set(Some(self.layout())));
            return Ok(());
        }
        let fold_switch = same_model && shape.inner != self.shape.inner;
        if fold_switch {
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
            self.resize_mini()?;
        } else if !self.fullscreen && !self.present && self.rot_anim.is_none() {
            let (w, h) = self.window_size_for(self.landscape);
            self.resize_window_centered(w, h)?;
        } else {
            LAYOUT.with(|l| l.set(Some(self.layout())));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Fensterprozedur
// ---------------------------------------------------------------------------

/// Gerade gehaltene Umschalttasten (Strg, Umschalt, Alt) als Bits
unsafe fn key_mods() -> u8 {
    let down = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
    (if down(VK_CONTROL) { settings::MOD_CTRL } else { 0 })
        | (if down(VK_SHIFT) { settings::MOD_SHIFT } else { 0 })
        | (if down(VK_MENU) { settings::MOD_ALT } else { 0 })
}

/// WM_KEYDOWN / WM_SYSKEYDOWN: Taste war schon gedrückt (automatische Wiederholung, lparam Bit 30)
fn key_repeat(lparam: LPARAM) -> bool {
    lparam.0 & (1 << 30) != 0
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCCALCSIZE if wparam.0 != 0 => LRESULT(0),
            WM_NCHITTEST => {
                let (sx, sy) = lparam_xy(lparam);
                let mut pt = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut pt);
                let hit = LAYOUT.with(|l| l.get()).map(|l| l.hit_test(pt.x as f32, pt.y as f32));
                LRESULT(match hit {
                    Some(ui::Hit::Caption) => HTCAPTION,
                    // Größe ändern machen wir selbst (WM_LBUTTONDOWN): Das rahmenlose Fenster hat
                    // keinen Systemrahmen, Windows würde HTLEFT/HTRIGHT … sonst ignorieren.
                    Some(ui::Hit::Resize(_)) => HTCLIENT,
                    _ => HTCLIENT,
                } as isize)
            }
            WM_NCLBUTTONDBLCLK => {
                push(Input::DoubleClickPhone);
                LRESULT(0)
            }
            WM_SIZING => {
                // Falls Windows selbst die Größe ändert: Handyform festhalten.
                if let Some(l) = LAYOUT.with(|l| l.get()) {
                    if !l.fullscreen && !l.present {
                        fit_rect(&l, wparam.0 as u32, false, &mut *(lparam.0 as *mut RECT)); // auch im Mini-Modus
                    }
                }
                LRESULT(1)
            }
            WM_WINDOWPOSCHANGING => {
                // Fenster verlässt gleich den minimierten Zustand (auch Tray, Alt + Tab, zweite Instanz):
                // Inhalt ausblenden, bevor Windows es wieder zeigt. 0x8000 = SWP_STATECHANGED (undokumentiert);
                // ein Verschieben im minimierten Zustand kommt praktisch nur beim Wiederherstellen vor.
                // Fehlalarm ist harmlos: die Hauptschleife macht ein minimiertes Fenster wieder sichtbar.
                if IsIconic(hwnd).as_bool() {
                    let wp = &*(lparam.0 as *const WINDOWPOS);
                    if wp.flags.0 & 0x8000 != 0 || wp.flags.0 & SWP_NOMOVE.0 == 0 {
                        hide_for_restore();
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SIZE => {
                let w = (lparam.0 & 0xFFFF) as u32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if wparam.0 as u32 != SIZE_MINIMIZED {
                    let _ = (w, h);
                    push(Input::Resized);
                }
                LRESULT(0)
            }
            WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT && cursor_hidden() => {
                // Präsentationsmodus: Mauszeiger bleibt weg, bis sich die Maus bewegt
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                if CURSOR_HIDDEN.with(|c| c.get()).is_some_and(|p| p.x == pt.x && p.y == pt.y) {
                    SetCursor(None);
                    LRESULT(1)
                } else {
                    CURSOR_HIDDEN.with(|c| c.set(None));
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
                // Größen-Pfeile an Kanten und Ecken des Handys
                let edge = RESIZE.with(|r| r.get()).map(|r| r.0).or_else(|| {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                    match LAYOUT.with(|l| l.get()).map(|l| l.hit_test(pt.x as f32, pt.y as f32)) {
                        Some(ui::Hit::Resize(e)) => Some(e),
                        _ => None,
                    }
                });
                match edge.and_then(|e| LoadCursorW(None, resize_cursor(e)).ok()) {
                    Some(c) => {
                        SetCursor(Some(c));
                        LRESULT(1)
                    }
                    None => DefWindowProcW(hwnd, msg, wparam, lparam),
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                if let Some(l) = LAYOUT.with(|l| l.get()) {
                    if let ui::Hit::Resize(e) = l.hit_test(x as f32, y as f32) {
                        let mut r = RECT::default();
                        let mut p = POINT::default();
                        if GetWindowRect(hwnd, &mut r).is_ok() && GetCursorPos(&mut p).is_ok() {
                            RESIZE.with(|c| c.set(Some((e, p, r))));
                            SetCapture(hwnd);
                            return LRESULT(0);
                        }
                    }
                }
                push(Input::Down(x as f32, y as f32));
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_MOUSEMOVE if RESIZE.with(|r| r.get()).is_some() => {
                if let (Some((e, p0, r0)), Some(l)) = (RESIZE.with(|r| r.get()), LAYOUT.with(|l| l.get())) {
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let (dx, dy) = (p.x - p0.x, p.y - p0.y);
                    let mut r = r0;
                    if e & 1 != 0 { r.left += dx; }
                    if e & 2 != 0 { r.right += dx; }
                    if e & 4 != 0 { r.top += dy; }
                    if e & 8 != 0 { r.bottom += dy; }
                    let (w0, h0) = ((r0.right - r0.left).max(1) as f32, (r0.bottom - r0.top).max(1) as f32);
                    let by_height = (dy.abs() as f32 / h0) > (dx.abs() as f32 / w0);
                    fit_rect(&l, wmsz(e), by_height, &mut r);
                    let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP if RESIZE.with(|r| r.get()).is_some() => {
                RESIZE.with(|r| r.set(None));
                let _ = ReleaseCapture();
                push(Input::Resized);
                push(Input::MoveEnd);
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                push(Input::MoveEnd);
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                RESIZE.with(|r| r.set(None));
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if let Some(p) = CURSOR_HIDDEN.with(|c| c.get()) {
                    // Maus bewegt: Zeiger wieder zeigen
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok() && (pt.x != p.x || pt.y != p.y) {
                        show_cursor();
                    }
                }
                if !TRACKING.with(|t| t.get()) {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    TRACKING.with(|t| t.set(true));
                }
                let (x, y) = lparam_xy(lparam);
                push(Input::MouseMove(x as f32, y as f32));
                LRESULT(0)
            }
            WM_NCMOUSEMOVE => {
                // Über dem Handy (HTCAPTION) kommen Nicht-Client-Nachrichten.
                let (sx, sy) = lparam_xy(lparam);
                let mut pt = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut pt);
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                push(Input::MouseMove(pt.x as f32, pt.y as f32));
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                TRACKING.with(|t| t.set(false));
                // Prüfen, ob die Maus wirklich draußen ist (Wechsel Client <-> Nicht-Client).
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                if WindowFromPoint(pt) != hwnd {
                    push(Input::MouseLeave);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = lparam_xy(lparam);
                push(Input::Click(x as f32, y as f32));
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                let (x, y) = lparam_xy(lparam);
                let on_phone = LAYOUT
                    .with(|l| l.get())
                    .map(|l| l.fullscreen && !l.menu && l.button_at(x as f32, y as f32).is_none())
                    .unwrap_or(false);
                if on_phone {
                    push(Input::DoubleClickPhone);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let (sx, sy) = lparam_xy(lparam);
                let mut pt = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut pt);
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                push(Input::Wheel(pt.x as f32, pt.y as f32, delta, wparam.0 & 0x0008 != 0));
                LRESULT(0)
            }
            WM_KEYDOWN => {
                push(Input::Key(wparam.0 as u16, key_mods(), key_repeat(lparam)));
                LRESULT(0)
            }
            WM_SYSKEYDOWN => {
                // Alt + Taste (und F10): für eigene Tastenkürzel melden, Windows behält Alt+F4 / Alt+Leertaste
                push(Input::Key(wparam.0 as u16, key_mods(), key_repeat(lparam)));
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SYSCHAR if wparam.0 != 0x20 => LRESULT(0), // kein Warnton bei Alt + Buchstabe
            // Alt allein / F10 öffnet sonst das unsichtbare Systemmenü und schluckt die nächste Taste
            WM_SYSCOMMAND if (wparam.0 & 0xFFF0) == SC_KEYMENU as usize && lparam.0 == 0 => LRESULT(0),
            // Minimieren über Taskleiste / Fenstermenü: selbst minimieren (mit Animation), sonst wie bisher
            WM_SYSCOMMAND if (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize && !IsIconic(hwnd).as_bool() && window_animations() => {
                push(Input::Minimize);
                LRESULT(0)
            }
            // Wiederherstellen per Taskleiste / Fenstermenü: Inhalt schon jetzt ausblenden (danach weich einblenden)
            WM_SYSCOMMAND if (wparam.0 & 0xFFF0) == SC_RESTORE as usize && IsIconic(hwnd).as_bool() => {
                hide_for_restore();
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CHAR => {
                push(Input::Char(wparam.0 as u16));
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                push(Input::DisplayChanged);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DPICHANGED => {
                let dpi = (wparam.0 & 0xFFFF) as u32;
                let r = *(lparam.0 as *const RECT);
                push(Input::DpiChanged(dpi, r));
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                let mini = LAYOUT.with(|l| l.get()).is_some_and(|l| l.mini);
                mmi.ptMinTrackSize = if mini { POINT { x: 48, y: 48 } } else { POINT { x: 160, y: 200 } };
                LRESULT(0)
            }
            WM_CLOSE => {
                push(Input::Close);
                LRESULT(0)
            }
            WM_TRAY => {
                match (lparam.0 & 0xFFFF) as u32 {
                    WM_LBUTTONUP => push(Input::TrayShow),
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        if let Ok(menu) = CreatePopupMenu() {
                            let item = |de: &'static str, en: &'static str| HSTRING::from(tr(de, en));
                            let _ = AppendMenuW(menu, MF_STRING, TRAY_SHOW, &item("Anzeigen", "Show"));
                            let _ = AppendMenuW(menu, MF_STRING, TRAY_SETTINGS, &item("Einstellungen", "Settings"));
                            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                            let _ = AppendMenuW(menu, MF_STRING, TRAY_QUIT, &item("Beenden", "Quit"));
                            let mut p = POINT::default();
                            let _ = GetCursorPos(&mut p);
                            let _ = SetForegroundWindow(hwnd);
                            let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, Some(0), hwnd, None);
                            let _ = DestroyMenu(menu);
                            match cmd.0 as usize {
                                TRAY_SHOW => push(Input::TrayShow),
                                TRAY_SETTINGS => push(Input::TraySettings),
                                TRAY_QUIT => push(Input::Close),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            m if m != 0 && m == TASKBAR_MSG.with(|t| t.get()) => {
                push(Input::TrayReadd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}


/// Rahmen für eine Modellkennung: exakte Maße und gespeicherte Farbe, sonst Bauform aus der Kennung.
fn model_shape(id: &str, settings: &Settings, aspect: f32) -> Shape {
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

/// Bereich mit Inhalt (nicht fast schwarz) in einem BGRA-Bild suchen: [x, y, Breite, Höhe]
unsafe fn scan_content(base: *const u8, pitch: u32, w: u32, h: u32) -> Option<[f32; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in (0..h).step_by(3) {
        let row = base.add((y * pitch) as usize);
        for x in (0..w).step_by(3) {
            let p = row.add((x * 4) as usize);
            if *p > 18 || *p.add(1) > 18 || *p.add(2) > 18 {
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

/// Name eines Tastenkürzels für die Anzeige, z. B. „Strg + Umschalt + M“
fn key_name((mods, vk): (u8, u16)) -> String {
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
    let key = match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        _ => unsafe {
            // Name der Taste vom Tastaturlayout (z. B. „Pos1“, „Ü“, „Bild auf“)
            let sc = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC);
            let ext = matches!(vk, 0x21..=0x2E | 0x5B | 0x5C | 0x6F | 0x90); // Navigationstasten, Win, Num-/, Num-Lock
            let lp = ((sc as i32) << 16) | if ext { 1 << 24 } else { 0 };
            let mut buf = [0u16; 64];
            let n = GetKeyNameTextW(lp, &mut buf);
            if n > 0 {
                String::from_utf16_lossy(&buf[..n as usize])
            } else {
                format!("#{vk}")
            }
        },
    };
    parts.push(key);
    parts.join(" + ")
}

/// Zeile ins app.log schreiben (für Hintergrund-Threads)
fn log_line(dir: &std::path::Path, msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("app.log")) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "[{t}] {msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::{MINI_KEY_DEFAULT, MOD_ALT, MOD_CTRL, MOD_SHIFT, PRESENT_KEY_ALT, PRESENT_KEY_DEFAULT};

    #[test]
    fn kuerzel_konflikte() {
        // das jeweils andere änderbare Kürzel ist belegt
        assert!(shortcut_taken(MOD_CTRL, 0x4D, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_CTRL, 0x50, PRESENT_KEY_DEFAULT));
        // feste Kürzel der App
        assert!(shortcut_taken(0, VK_SPACE.0, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(0, VK_F11.0, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(0, VK_ESCAPE.0, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_CTRL, VK_F.0, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_CTRL, VK_OEM_COMMA.0, MINI_KEY_DEFAULT));
        assert!(shortcut_taken(MOD_ALT, VK_F4.0, MINI_KEY_DEFAULT));
        // Standard-Kürzel stören sich und die festen Kürzel nicht
        assert!(!shortcut_taken(PRESENT_KEY_DEFAULT.0, PRESENT_KEY_DEFAULT.1, MINI_KEY_DEFAULT));
        assert!(!shortcut_taken(MINI_KEY_DEFAULT.0, MINI_KEY_DEFAULT.1, PRESENT_KEY_DEFAULT));
        assert!(!shortcut_taken(PRESENT_KEY_ALT.0, PRESENT_KEY_ALT.1, MINI_KEY_DEFAULT));
        assert!(!shortcut_taken(MOD_CTRL | MOD_SHIFT, 0x4D, MINI_KEY_DEFAULT));
        // feste Kürzel Leistungsanzeige (Strg + I) und Immer im Vordergrund (Strg + T)
        for k in [settings::PERF_KEY, settings::TOPMOST_KEY] {
            assert!(shortcut_taken(k.0, k.1, MINI_KEY_DEFAULT));
            assert!(shortcut_taken(k.0, k.1, PRESENT_KEY_DEFAULT));
            assert!(![MINI_KEY_DEFAULT, PRESENT_KEY_DEFAULT, PRESENT_KEY_ALT].contains(&k));
        }
        assert_eq!(settings::PERF_KEY, (MOD_CTRL, VK_I.0));
        assert_eq!(settings::TOPMOST_KEY, (MOD_CTRL, VK_T.0));
        // ohne Strg bzw. mit Alt bleiben I und T frei
        assert!(!shortcut_taken(0, VK_I.0, MINI_KEY_DEFAULT));
        assert!(!shortcut_taken(MOD_ALT, VK_T.0, MINI_KEY_DEFAULT));
    }

    #[test]
    fn minimier_animation_matrix() {
        // sichtbar: exakt die Einheitsmatrix
        let m = window_fx_matrix(800.0, 600.0, 1.0);
        assert_eq!((m.M11, m.M12, m.M21, m.M22, m.M31, m.M32), (1.0, 0.0, 0.0, 1.0, 0.0, 0.0));
        // ausgeblendet: kleiner, Mitte der Unterkante bleibt waagerecht stehen und rutscht nach unten
        let m = window_fx_matrix(800.0, 600.0, 0.0);
        assert!(m.M11 < 1.0 && m.M11 > 0.5);
        let x = 400.0 * m.M11 + m.M31;
        let y = 600.0 * m.M22 + m.M32;
        assert!((x - 400.0).abs() < 0.01);
        assert!(y > 600.0);
    }
}
