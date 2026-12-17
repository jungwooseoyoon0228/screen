//! Layout und Zeichnen: schwebendes iPhone + gläserne Seitenleiste.

use std::cell::RefCell;

use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::Matrix3x2;

use airplay::lang::{korean, lang, tr, Lang};

use crate::modelle::{Anzeige, Farbe, Geo, Kamera, Modell};

const MARGIN: f32 = 28.0; // Platz für den Schatten (DIP)
const GAP: f32 = 12.0; // Abstand Handy <-> Leiste
const BAR_W: f32 = 44.0; // Breite der Seitenleiste
/// So nah am rechten Rand blendet sich die Leiste im Vollbild/Präsentationsmodus ein
const NEAR_BAR: f32 = 140.0;
const SLOT: f32 = 40.0; // Höhe eines Knopfs
const BAR_PAD: f32 = 12.0;
const TL_SLOT: f32 = 22.0; // Höhe eines Ampel-Knopfs (Schließen, Minimieren, Vollbild)

/// Bauform des iPhones (aus der Modellkennung, z. B. "iPhone18,1").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Noch kein iPhone verbunden: schlichter Umriss
    Generic,
    DynamicIsland,
    Notch,
    HomeButton,
    /// Android-Handy: schmaler Rand, Kamera-Loch, Tasten rechts
    Android,
}

impl Style {
    pub fn from_model(model: &str) -> Self {
        if model.starts_with("Android") {
            return Style::Android;
        }
        let Some(rest) = model.strip_prefix("iPhone") else { return Style::Generic };
        let mut it = rest.split(',');
        let major: u32 = it.next().and_then(|m| m.parse().ok()).unwrap_or(0);
        let minor: u32 = it.next().and_then(|m| m.parse().ok()).unwrap_or(0);
        match (major, minor) {
            // iPhone 8 / 8 Plus, SE (2. + 3. Gen.)
            (10, 1) | (10, 2) | (10, 4) | (10, 5) | (12, 8) | (14, 6) => Style::HomeButton,
            // iPhone 16e
            (17, 5) => Style::Notch,
            (m, _) if m >= 15 => Style::DynamicIsland,
            (m, _) if m >= 10 => Style::Notch,
            _ => Style::HomeButton,
        }
    }

    /// Maße ohne bekanntes Modell (Anteile der Gehäusebreite)
    fn fallback_geo(self) -> Geo {
        match self {
            Style::HomeButton => Geo::even(0.06, 0.17, 0.16, 0.0, 0.008),
            Style::Android => Geo::even(0.028, 0.0, 0.12, (0.12 - 0.028) / 0.944, 0.012),
            _ => Geo::even(0.032, 0.0, 0.165, (0.165 - 0.032) / 0.936, 0.0144),
        }
    }
}

/// Gehäuseform passend zum Bildschirm-Seitenverhältnis des iPhones.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub style: Style,
    /// Bildschirm Höhe/Breite im Hochformat
    pub aspect: f32,
    /// erkanntes Modell (exakte Maße und Farben)
    pub model: Option<&'static Modell>,
    /// faltbares iPhone aufgeklappt (Innenbildschirm)
    pub inner: bool,
    /// gewählte Gehäusefarbe
    pub color: Option<Farbe>,
}

impl Shape {
    pub const DEFAULT: Shape = Shape { style: Style::Generic, aspect: 2.167, model: None, inner: false, color: None };

    /// Bildschirm des Modells in der aktuellen Lage (zu- oder aufgeklappt)
    pub fn display(&self) -> Option<Anzeige> {
        let m = self.model?;
        Some(if self.inner { m.innen.unwrap_or(m.aussen) } else { m.aussen })
    }

    pub fn geo(&self) -> Geo {
        self.display().map(|d| d.geo()).unwrap_or_else(|| self.style.fallback_geo())
    }

    /// Gehäuse Höhe/Breite
    pub fn ratio(&self) -> f32 {
        self.geo().ratio(self.aspect)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Minimize,
    Close,
    Fullscreen,
    Pause,
    Rotate,
    Volume,
    Settings,
    Disconnect,
    Collapse,
    /// Mini-Modus: kleines randloses Fenster nur mit dem Bild
    Mini,
}

/// Anzahl der Knöpfe in der Seitenleiste
pub const NB: usize = 10;

pub const BUTTONS_ALL: [Button; NB] = BUTTONS;

const BUTTONS: [Button; NB] = [
    Button::Close,
    Button::Minimize,
    Button::Fullscreen,
    Button::Pause,
    Button::Rotate,
    Button::Volume,
    Button::Mini,
    Button::Settings,
    Button::Disconnect,
    Button::Collapse,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Client,
    Caption,
    /// Größe ändern an Kante/Ecke: Bits 1 = links, 2 = rechts, 4 = oben, 8 = unten
    Resize(u8),
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    pub scale: f32,
    pub fullscreen: bool,
    pub landscape: bool,
    pub collapsed: bool,
    pub cx: f32,
    pub cy: f32,
    /// Gehäusemaße im Hochformat.
    pub phone_w: f32,
    pub phone_h: f32,
    pub shape: Shape,
    pub bar: D2D_RECT_F,
    /// Leiste ausgeklappt / eingeklappt (für die Animation dazwischen)
    pub bar_open: D2D_RECT_F,
    pub bar_closed: D2D_RECT_F,
    /// Einstellungsmenü offen
    pub menu: bool,
    /// Seite im Menü: 0 = Einstellungen, 1 = Tastenkürzel
    pub menu_page: u8,
    /// Schritt der Einrichtungshilfe (Seite 2)
    pub menu_step: u8,
    /// Update-Hinweis anzeigen (nur auf dem Warte-Bildschirm, ohne Videobild)
    pub update: bool,
    /// Android-Koppeln (QR-Code) wird angezeigt
    pub pair: bool,
    /// Mini-Modus: Fenster zeigt nur den Bildschirm (ohne Rahmen und Leiste)
    pub mini: bool,
    /// Präsentationsmodus: ganzer Monitor, Handy mit Rahmen mittig vor ruhigem Hintergrund
    pub present: bool,
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

impl Layout {
    pub fn window_size(scale: f32, phone_w: f32, ratio: f32, landscape: bool) -> (f32, f32) {
        let m = MARGIN * scale;
        let bar = (GAP + BAR_W) * scale;
        let ph = phone_w * ratio;
        if landscape {
            (2.0 * m + ph + bar, 2.0 * m + phone_w)
        } else {
            (2.0 * m + phone_w + bar, 2.0 * m + ph)
        }
    }

    pub fn phone_w_from_window(scale: f32, w: f32, h: f32, ratio: f32, landscape: bool) -> f32 {
        let m = MARGIN * scale;
        let bar = (GAP + BAR_W) * scale;
        let avail_w = w - 2.0 * m - bar;
        let avail_h = h - 2.0 * m;
        let pw = if landscape {
            (avail_w / ratio).min(avail_h)
        } else {
            avail_w.min(avail_h / ratio)
        };
        pw.max(60.0 * scale)
    }

    /// Handybreite für „An Bildschirm anpassen“ auf einer Arbeitsfläche von `ww` × `wh`: so groß wie
    /// möglich, aber so, dass das Handy genau in der Mitte stehen kann und die Leiste rechts daneben
    /// trotzdem noch auf die Fläche passt (links bleibt dafür gleich viel Platz frei)
    pub fn fit_phone_w(scale: f32, ww: f32, wh: f32, ratio: f32, landscape: bool) -> f32 {
        Self::phone_w_from_window(scale, ww - (GAP + BAR_W) * scale, wh, ratio, landscape)
    }

    /// Lage eines normalen Fensters (`w` × `h`, nicht Vollbild/Präsentation/Mini), damit das Handy
    /// genau in der Mitte der Arbeitsfläche (`left`, `top`, `right`, `bottom`) steht. Das Handy sitzt
    /// links von der Fenstermitte, weil rechts die Seitenleiste steht; deshalb rückt das Fenster um
    /// diesen Versatz nach rechts. Ist dafür kein Platz, bleibt das Fenster ganz auf der Fläche.
    pub fn centered_pos(scale: f32, work: (i32, i32, i32, i32), w: i32, h: i32) -> (i32, i32) {
        let (left, top, right, bottom) = work;
        let off = ((GAP + BAR_W) * scale / 2.0).round() as i32;
        let x = (left + ((right - left) - w) / 2 + off).min(right - w).max(left);
        let y = top + ((bottom - top) - h) / 2;
        (x, y)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        w: f32,
        h: f32,
        scale: f32,
        phone_w: f32,
        shape: Shape,
        landscape: bool,
        fullscreen: bool,
        collapsed: bool,
    ) -> Self {
        let m = MARGIN * scale;
        let (cx, cy) = if fullscreen {
            (w / 2.0, h / 2.0)
        } else {
            let right = w - m - (GAP + BAR_W) * scale;
            ((m + right) / 2.0, h / 2.0)
        };
        let bar_h = (2.0 * BAR_PAD + 3.0 * TL_SLOT + (NB - 3) as f32 * SLOT + 8.0 + 6.0) * scale;
        let bar_x = if fullscreen { w - (BAR_W + 16.0) * scale } else { w - m - BAR_W * scale };
        let hh = 64.0 * scale;
        let bar_closed = rect(bar_x, cy - hh / 2.0, bar_x + 12.0 * scale, cy + hh / 2.0);
        let bar_open = rect(bar_x, cy - bar_h / 2.0, bar_x + BAR_W * scale, cy + bar_h / 2.0);
        let bar = if collapsed { bar_closed } else { bar_open };
        Self {
            w,
            h,
            scale,
            fullscreen,
            landscape,
            collapsed,
            cx,
            cy,
            phone_w,
            phone_h: phone_w * shape.ratio(),
            shape,
            bar,
            bar_open,
            bar_closed,
            menu: false,
            menu_page: 0,
            menu_step: 0,
            update: false,
            pair: false,
            mini: false,
            present: false,
        }
    }

    /// Präsentationsmodus: Handy genau in die Mitte, Leiste wie im Vollbild an den rechten Rand
    pub fn set_present(&mut self) {
        self.present = true;
        self.cx = self.w / 2.0;
        self.cy = self.h / 2.0;
        let dx = self.w - (BAR_W + 16.0) * self.scale - self.bar_open.left;
        for r in [&mut self.bar, &mut self.bar_open, &mut self.bar_closed] {
            r.left += dx;
            r.right += dx;
        }
    }

    /// Handybreite (Hochformat-Maß) im Präsentationsmodus: Gehäuse ca. 88 % der Monitorhöhe,
    /// höchstens 90 % der Breite – in der aktuellen Lage (quer liegt die Gehäusehöhe waagerecht).
    /// Das Handy steht mittig und bleibt links wie rechts aus der Einblendzone der Leiste (`NEAR_BAR`),
    /// damit es die Leiste nicht überdeckt; auf sehr schmalen Flächen höchstens bis auf 60 % der Breite.
    pub fn present_phone_w(w: f32, h: f32, scale: f32, ratio: f32, landscape: bool) -> f32 {
        let ratio = ratio.max(0.1);
        let free = (w - 2.0 * NEAR_BAR * scale).max(w * 0.6);
        let (max_w, max_h) = ((w * 0.9).min(free), h * 0.88);
        let pw = if landscape { (max_w / ratio).min(max_h) } else { max_w.min(max_h / ratio) };
        pw.max(1.0)
    }

    /// Mini-Modus: Bildschirm füllt das ganze Fenster
    pub fn set_mini(&mut self) {
        self.mini = true;
        self.cx = self.w / 2.0;
        self.cy = self.h / 2.0;
        self.update = false;
    }

    /// Fenstergröße im Mini-Modus: `short` = kurze Seite des Bildschirms in Pixeln
    pub fn mini_size(short: f32, aspect: f32, landscape: bool) -> (f32, f32) {
        let a = aspect.max(1.0);
        if landscape {
            (short * a, short)
        } else {
            (short, short * a)
        }
    }

    /// Knopf „zurück zur normalen Ansicht“ oben rechts im Mini-Fenster: Mittelpunkt und Radius
    pub fn mini_exit(&self) -> (f32, f32, f32) {
        let r = 13.0 * self.scale;
        let m = 8.0 * self.scale;
        (self.w - m - r, m + r, r)
    }

    pub fn mini_exit_hit(&self, x: f32, y: f32) -> bool {
        let (cx, cy, r) = self.mini_exit();
        self.mini && (x - cx).powi(2) + (y - cy).powi(2) <= (r * 1.3).powi(2)
    }

    /// Bildschirm des Handys (Inhalt ohne Rahmen) in Ziel-Lage
    pub fn screen_rect(&self) -> D2D_RECT_F {
        let (cw, ch) = if self.fullscreen || self.mini {
            let (aw, ah) = if self.landscape { (self.shape.aspect, 1.0) } else { (1.0, self.shape.aspect) };
            let k = (self.w / aw).min(self.h / ah);
            (aw * k, ah * k)
        } else {
            let g = self.shape.geo();
            let side = self.phone_w * g.side;
            let (sw, sh) = (self.phone_w * g.screen_w(), self.phone_h - 2.0 * side - 2.0 * self.phone_w * g.chin);
            if self.landscape { (sh, sw) } else { (sw, sh) }
        };
        rect(self.cx - cw / 2.0, self.cy - ch / 2.0, self.cx + cw / 2.0, self.cy + ch / 2.0)
    }

    /// ×-Knopf beim Android-Koppeln: Mittelpunkt und Radius
    pub fn pair_close(&self) -> (f32, f32, f32) {
        let r = self.screen_rect();
        let (cw, ch) = (r.right - r.left, r.bottom - r.top);
        let wide = cw > ch * 1.1;
        let base = cw.min(ch * 0.62);
        let cr = (base * 0.045).max(9.0 * self.scale);
        (r.right - cr * 2.2, r.top + cr * 2.2 + if wide { 0.0 } else { ch * 0.03 }, cr)
    }

    pub fn pair_close_hit(&self, x: f32, y: f32) -> bool {
        let (cx, cy, r) = self.pair_close();
        let r = r * 1.6; // etwas großzügiger greifen
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    }

    /// Knopf „Update installieren“ unten auf dem Warte-Bildschirm
    pub fn update_rect(&self) -> Option<D2D_RECT_F> {
        if !self.update || self.menu || self.mini {
            return None;
        }
        let (vw, vh) = if self.fullscreen {
            (self.w, self.h)
        } else if self.landscape {
            (self.phone_h * 0.9, self.phone_w * 0.9)
        } else {
            (self.phone_w * 0.9, self.phone_h * 0.9)
        };
        let w = (vw * 0.8).min(270.0 * self.scale);
        let h = (34.0 * self.scale).min(vh * 0.08).max(20.0 * self.scale);
        let y = self.cy + vh / 2.0 * 0.62;
        Some(rect(self.cx - w / 2.0, y - h / 2.0, self.cx + w / 2.0, y + h / 2.0))
    }

    /// Achsenparalleles Rechteck des Handys in der aktuellen Lage.
    fn phone_box(&self) -> D2D_RECT_F {
        let (hw, hh) = if self.landscape {
            (self.phone_h / 2.0, self.phone_w / 2.0)
        } else {
            (self.phone_w / 2.0, self.phone_h / 2.0)
        };
        rect(self.cx - hw, self.cy - hh, self.cx + hw, self.cy + hh)
    }

    pub fn button_rect(&self, b: Button) -> Option<D2D_RECT_F> {
        if self.mini {
            return None;
        }
        if self.collapsed {
            return (b == Button::Collapse).then_some(self.bar);
        }
        self.button_rect_open(b)
    }

    /// Knopf-Rechteck in der ausgeklappten Leiste (auch während sie sich einklappt)
    fn button_rect_open(&self, b: Button) -> Option<D2D_RECT_F> {
        let s = self.scale;
        let i = BUTTONS.iter().position(|x| *x == b)?;
        // Gruppen: [Ampel: Schließen, Minimieren, Vollbild] | [Pause .. Trennen] | [Einklappen]
        let (off, h) = if i < 3 {
            (i as f32 * TL_SLOT, TL_SLOT)
        } else {
            (3.0 * TL_SLOT + 8.0 + (i - 3) as f32 * SLOT + if i >= NB - 1 { 6.0 } else { 0.0 }, SLOT)
        };
        let top = self.bar_open.top + (BAR_PAD + off) * s;
        Some(rect(self.bar_open.left, top, self.bar_open.right, top + h * s))
    }

    pub fn button_at(&self, x: f32, y: f32) -> Option<Button> {
        BUTTONS
            .iter()
            .copied()
            .find(|b| self.button_rect(*b).is_some_and(|r| inside(&r, x, y)))
    }

    pub fn near_bar(&self, (x, _y): (f32, f32)) -> bool {
        !self.mini && x > self.w - NEAR_BAR * self.scale
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Hit {
        if self.mini {
            // Mini-Modus: Knopf oben rechts, Kanten = Größe ändern, sonst Fenster verschieben
            if self.mini_exit_hit(x, y) {
                return Hit::Client;
            }
            let g = 8.0 * self.scale;
            let corner = 18.0 * self.scale;
            let (l, r, t, b) = (x < g, x > self.w - g, y < g, y > self.h - g);
            let (cl, cr, ct, cb) = (x < corner, x > self.w - corner, y < corner, y > self.h - corner);
            let mut e = 0u8;
            if (l || r || t || b) && (cl || cr) && (ct || cb) {
                e |= if cl { 1 } else { 2 };
                e |= if ct { 4 } else { 8 };
            } else {
                if l { e |= 1 }
                if r { e |= 2 }
                if t { e |= 4 }
                if b { e |= 8 }
            }
            return if e != 0 { Hit::Resize(e) } else { Hit::Caption };
        }
        let pad = 4.0 * self.scale;
        let b = self.bar;
        if inside(&rect(b.left - pad, b.top - pad, b.right + pad, b.bottom + pad), x, y) {
            return Hit::Client;
        }
        if self.update_rect().is_some_and(|r| inside(&r, x, y)) {
            return Hit::Client;
        }
        if self.menu && inside(&self.menu_panel().0, x, y) {
            return Hit::Client;
        }
        // Beim Koppeln ist das ganze Display ein Knopf (Klick = abbrechen), nicht zum Fenster-Ziehen
        if self.pair && !self.menu && inside(&self.screen_rect(), x, y) {
            return Hit::Client;
        }
        if self.fullscreen || self.present {
            return Hit::Client;
        }
        let p = self.phone_box();
        // An allen Kanten und Ecken des Handys ziehen: Größe ändern (Form bleibt erhalten)
        let out = 10.0 * self.scale; // außerhalb des Gehäuses
        let inn = 5.0 * self.scale; // auf dem Gehäuserand
        let corner = 22.0 * self.scale;
        if x >= p.left - out && x <= p.right + out && y >= p.top - out && y <= p.bottom + out {
            let near = |v: f32, edge: f32, grip: f32| v >= edge - out.max(grip) && v <= edge + inn.max(grip);
            let near_hi = |v: f32, edge: f32, grip: f32| v >= edge - inn.max(grip) && v <= edge + out.max(grip);
            let mut e = 0u8;
            let (cl, cr, ct, cb) = (
                near(x, p.left, 0.0),
                near_hi(x, p.right, 0.0),
                near(y, p.top, 0.0),
                near_hi(y, p.bottom, 0.0),
            );
            // Ecken großzügiger greifen
            let (gl, gr, gt, gb) = (
                near(x, p.left, corner),
                near_hi(x, p.right, corner),
                near(y, p.top, corner),
                near_hi(y, p.bottom, corner),
            );
            if (gl || gr) && (gt || gb) && (cl || cr || ct || cb) {
                e |= if gl { 1 } else { 2 };
                e |= if gt { 4 } else { 8 };
            } else if gr && gb {
                e = 2 | 8; // alte Griff-Ecke unten rechts
            } else {
                if cl { e |= 1 }
                if cr { e |= 2 }
                if ct { e |= 4 }
                if cb { e |= 8 }
            }
            if e != 0 {
                return Hit::Resize(e);
            }
        }
        if inside(&p, x, y) {
            return Hit::Caption;
        }
        Hit::Client
    }
}

/// Aktuelle Werte der Animationen (alle 0..1, kurz darüber/darunter beim Federn)
#[derive(Clone, Copy, Debug)]
pub struct Fx {
    /// Maus über Knopf (je Knopf in der Reihenfolge von BUTTONS)
    pub hover: [f32; NB],
    /// Knopf gedrückt
    pub press: [f32; NB],
    /// Zeichen in den Ampel-Knöpfen
    pub tl: f32,
    /// Leiste eingeklappt
    pub collapse: f32,
    /// Pause → Play
    pub pause: f32,
    pub volume: f32,
    /// Einstellungsfenster sichtbar
    pub menu: f32,
    /// Videobild eingeblendet
    pub video_in: f32,
    /// Handy beim Start
    pub intro: f32,
    /// Position der Segment-Auswahl / Schalter je Menüzeile
    pub seg: [f32; MENU_N],
    /// Hinweistext eingeblendet
    pub tip: f32,
}

pub fn button_index(b: Button) -> usize {
    BUTTONS.iter().position(|x| *x == b).unwrap_or(0)
}

thread_local! {
    /// zusätzliche Skalierung des Handys (Start-Animation), wird an jede Drehung angehängt
    static WORLD: std::cell::Cell<Matrix3x2> = const { std::cell::Cell::new(Matrix3x2::identity()) };
}

fn world() -> Matrix3x2 {
    WORLD.with(|w| w.get())
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rect(a: D2D_RECT_F, b: D2D_RECT_F, t: f32) -> D2D_RECT_F {
    rect(lerp(a.left, b.left, t), lerp(a.top, b.top, t), lerp(a.right, b.right, t), lerp(a.bottom, b.bottom, t))
}

/// Ebene mit Deckkraft öffnen (alles bis `PopLayer` wird gemeinsam ausgeblendet)
unsafe fn push_fade(dc: &ID2D1DeviceContext, opacity: f32) {
    let params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
        geometricMask: std::mem::ManuallyDrop::new(None),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: opacity.clamp(0.0, 1.0),
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    dc.PushLayer(&params, None);
}

pub struct DrawState<'a> {
    pub fx: Fx,
    /// Android-Koppeln: QR-Code (Kantenlänge, Module) über dem Bildschirm anzeigen
    pub pair_qr: Option<&'a (usize, Vec<bool>)>,
    pub angle: f32,
    /// Winkel der Querlage (-90 = gegen den Uhrzeigersinn, 90 = mit)
    pub turn: f32,
    pub landscape: bool,
    pub paused: bool,
    pub volume: f32,
    pub muted: bool,
    pub bar_alpha: f32,
    /// Drehen-Knopf aktiv (nur im Foto-/Video-Modus von iOS)
    pub can_rotate: bool,
    /// Hinweistext neben einem Knopf (Knopf, Deckkraft 0..1)
    pub tooltip: Option<(Button, f32)>,
    pub fullscreen_on: bool,
    /// aktuelles Videobild (BGRA) mit Breite/Höhe
    pub video: Option<(&'a ID2D1Bitmap1, u32, u32)>,
    /// sichtbarer Bildausschnitt (x, y, b, h) ohne schwarze Ränder, z. B. bei Fotos
    pub crop: Option<[f32; 4]>,
    /// Text auf dem Warte-Bildschirm: (Überschrift, Zeilen)
    pub message: (String, String),
    /// PIN groß anzeigen
    pub pin: Option<String>,
    /// Einstellungsmenü
    pub menu: Option<&'a MenuState>,
    /// Text des Update-Knopfs (nur ohne Videobild)
    pub update: Option<String>,
    pub update_hover: bool,
    /// Maus über dem × beim Android-Koppeln
    pub pair_hover: bool,
    /// kurzer Hinweis unten im Bild (z. B. Verbindung unterbrochen)
    pub banner: Option<String>,
    /// Maus über dem Zurück-Knopf im Mini-Modus
    pub mini_hover: bool,
    /// Hinweistext des Mini-Knopfs (mit dem gewählten Tastenkürzel)
    pub mini_tip: String,
    /// Hintergrund im Präsentationsmodus (0 dunkel, 1 SynqX, 2 schwarz)
    pub present_bg: u8,
    /// Hinweis „Esc zum Beenden“ beim Einschalten des Präsentationsmodus (Deckkraft 0..1)
    pub present_hint: f32,
    /// Leistungsanzeige oben links im Bild (Text, None = aus)
    pub perf: Option<&'a str>,
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn hex(rgb: u32, a: f32) -> D2D1_COLOR_F {
    color(
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
        a,
    )
}

/// Farbe heller (k > 1) oder dunkler (k < 1)
fn shade(rgb: u32, k: f32) -> D2D1_COLOR_F {
    let c = hex(rgb, 1.0);
    let f = |v: f32| if k >= 1.0 { v + (1.0 - v) * (k - 1.0) } else { v * k };
    color(f(c.r).min(1.0), f(c.g).min(1.0), f(c.b).min(1.0), 1.0)
}

fn pt(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { X: x, Y: y }
}

fn rotation(deg: f32, cx: f32, cy: f32) -> Matrix3x2 {
    rotation_only(deg, cx, cy) * world()
}

fn rotation_only(deg: f32, cx: f32, cy: f32) -> Matrix3x2 {
    let (s, c) = deg.to_radians().sin_cos();
    Matrix3x2 {
        M11: c,
        M12: s,
        M21: -s,
        M22: c,
        M31: cx - c * cx + s * cy,
        M32: cy - s * cx - c * cy,
    }
}

fn rrect(l: f32, t: f32, r: f32, b: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: rect(l, t, r, b), radiusX: radius, radiusY: radius }
}

/// Abgerundetes Rechteck mit eigenem Eckradius links (`rl`) und rechts (`rr`)
unsafe fn rr_geometry(fac: &ID2D1Factory, (l, t, r, b): (f32, f32, f32, f32), rl: f32, rr: f32) -> Result<ID2D1Geometry> {
    let half = ((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    let (rl, rr) = (rl.clamp(0.0, half), rr.clamp(0.0, half));
    let geo = fac.CreatePathGeometry()?;
    let sink = geo.Open()?;
    let arc = |x: f32, y: f32, rad: f32| D2D1_ARC_SEGMENT {
        point: pt(x, y),
        size: D2D_SIZE_F { width: rad, height: rad },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    };
    sink.BeginFigure(pt(l + rl, t), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLine(pt(r - rr, t));
    sink.AddArc(&arc(r, t + rr, rr));
    sink.AddLine(pt(r, b - rr));
    sink.AddArc(&arc(r - rr, b, rr));
    sink.AddLine(pt(l + rl, b));
    sink.AddArc(&arc(l, b - rl, rl));
    sink.AddLine(pt(l, t + rl));
    sink.AddArc(&arc(l + rl, t, rl));
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    geo.cast()
}

/// Abgerundetes Rechteck füllen; bei gleichen Radien wie bisher, sonst als Pfad
unsafe fn fill_rr(dc: &ID2D1DeviceContext, fac: &ID2D1Factory, brush: &ID2D1SolidColorBrush, r: (f32, f32, f32, f32), rl: f32, rr: f32) -> Result<()> {
    if (rl - rr).abs() < 0.01 {
        dc.FillRoundedRectangle(&rrect(r.0, r.1, r.2, r.3, rr), brush);
    } else {
        dc.FillGeometry(&rr_geometry(fac, r, rl, rr)?, brush, None);
    }
    Ok(())
}

/// Bildschirmfläche füllen: mit eigener Form (Scharnierseite) oder als abgerundetes Rechteck
unsafe fn fill_screen<P: Param<ID2D1Brush>>(dc: &ID2D1DeviceContext, content: &D2D1_ROUNDED_RECT, geo: Option<&ID2D1Geometry>, brush: P) {
    match geo {
        Some(g) => dc.FillGeometry(g, brush, None),
        None => dc.FillRoundedRectangle(content, brush),
    }
}

thread_local! {
    static FAMILY: RefCell<Option<(u8, HSTRING, HSTRING)>> = const { RefCell::new(None) };
    static ROUND: RefCell<Option<(usize, ID2D1StrokeStyle)>> = const { RefCell::new(None) };
}

/// Schriftfamilie im Apple-Stil: SF Pro, falls auf dem PC installiert (wird nicht mitgeliefert),
/// sonst Segoe UI Variable (Windows 11) bzw. Segoe UI. `display` = große Überschriften.
/// Auf Koreanisch: Malgun Gothic (맑은 고딕, Windows 기본 한글 글꼴), falls vorhanden.
unsafe fn family(dw: &IDWriteFactory, display: bool) -> HSTRING {
    let key = lang() as u8;
    if let Some((k, t, d)) = FAMILY.with(|f| f.borrow().clone()) {
        if k == key {
            return if display { d } else { t };
        }
    }
    let mut coll: Option<IDWriteFontCollection> = None;
    let _ = dw.GetSystemFontCollection(&mut coll, false);
    let has = |name: &str| -> bool {
        let Some(c) = coll.as_ref() else { return false };
        let mut idx = 0u32;
        let mut ok = BOOL(0);
        c.FindFamilyName(&HSTRING::from(name), &mut idx, &mut ok).is_ok() && ok.as_bool()
    };
    let pick = |list: &[&str]| HSTRING::from(*list.iter().find(|n| has(n)).unwrap_or(&"Segoe UI"));
    let (t, d) = if korean() {
        let ko = pick(&["Malgun Gothic", "Segoe UI"]);
        (ko.clone(), ko)
    } else {
        (
            pick(&["SF Pro Text", "SF Pro", "Segoe UI Variable Text"]),
            pick(&["SF Pro Display", "SF Pro", "Segoe UI Variable Display"]),
        )
    };
    FAMILY.with(|f| *f.borrow_mut() = Some((key, t.clone(), d.clone())));
    if display {
        d
    } else {
        t
    }
}

/// Locale-Kennung fürs Schriftlayout (de-de / en-us / ko-kr)
fn locale_h() -> HSTRING {
    HSTRING::from(airplay::lang::locale())
}

/// Linien mit runden Enden (wie SF Symbols)
unsafe fn round_stroke(dc: &ID2D1DeviceContext) -> Option<ID2D1StrokeStyle> {
    let f = dc.GetFactory().ok()?;
    let key = f.as_raw() as usize;
    if let Some((k, st)) = ROUND.with(|r| r.borrow().clone()) {
        if k == key {
            return Some(st);
        }
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 10.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    let st = f.CreateStrokeStyle(&props, None).ok()?;
    ROUND.with(|r| *r.borrow_mut() = Some((key, st.clone())));
    Some(st)
}

thread_local! {
    static FONTS: RefCell<Option<(i32, IDWriteTextFormat, IDWriteTextFormat)>> = const { RefCell::new(None) };
}

unsafe fn fonts(dw: &IDWriteFactory, base: f32) -> Result<(IDWriteTextFormat, IDWriteTextFormat)> {
    let key = (base * 10.0) as i32 + (lang() as i32) * 1_000_000;
    if let Some((k, a, b)) = FONTS.with(|f| f.borrow().clone()) {
        if k == key {
            return Ok((a, b));
        }
    }
    let mk = |size: f32, weight: DWRITE_FONT_WEIGHT| -> Result<IDWriteTextFormat> {
        let f = dw.CreateTextFormat(
            &family(dw, true),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &locale_h(),
        )?;
        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        Ok(f)
    };
    let title = mk(base * 1.35, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
    let body = mk(base, DWRITE_FONT_WEIGHT_NORMAL)?;
    FONTS.with(|f| *f.borrow_mut() = Some((key, title.clone(), body.clone())));
    Ok((title, body))
}

pub unsafe fn draw(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    l: &Layout,
    st: &DrawState,
) -> Result<()> {
    let s = l.scale;
    // Start: Handy wächst leicht federnd auf und blendet ein
    let intro = st.fx.intro;
    let k = 0.94 + 0.06 * intro;
    WORLD.with(|w| w.set(if (k - 1.0).abs() < 0.0005 { Matrix3x2::identity() } else { Matrix3x2::scale_around(k, k, pt(l.cx, l.cy)) }));
    dc.SetTransform(&world());
    if l.present {
        dc.SetTransform(&Matrix3x2::identity());
        draw_present_bg(dc, l, st.present_bg);
        dc.SetTransform(&world());
    } else if l.fullscreen {
        dc.Clear(Some(&color(0.0, 0.0, 0.0, 1.0)));
    } else {
        dc.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
    }

    let brush = dc.CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 1.0), None)?;
    let target = if st.landscape { st.turn } else { 0.0 };
    let intro_layer = intro < 0.999;
    if intro_layer {
        push_fade(dc, intro);
    }
    let style = l.shape.style;

    // ---- Maße ----
    let (pw, ph) = (l.phone_w, l.phone_h);
    let g = l.shape.geo();
    let side = pw * g.side;
    let chin = pw * g.chin;
    let body_r = pw * g.body_r;
    // Gehäusefarbe (gewählt oder neutral dunkel)
    let farbe = l.shape.color;
    let rim_c = farbe.map(|f| f.rand).unwrap_or(if style == Style::Generic { 0x2a2c30 } else { 0x1c1d20 });
    let front_c = farbe.map(|f| f.front).unwrap_or(0x000000);
    // Faltbares iPhone zugeklappt: Scharnier links (breiterer Rand, fast eckige Ecken)
    let hinge = if l.fullscreen || l.mini { 0.0 } else { pw * g.hinge };
    let body_rh = pw * g.body_r_hinge;
    let (sw, sh, screen_r) = if l.fullscreen || l.mini {
        // Bildschirm füllt den Monitor bzw. das Mini-Fenster (Seitenverhältnis bleibt)
        let (aw, ah) = if st.landscape { (l.shape.aspect, 1.0) } else { (1.0, l.shape.aspect) };
        let k = (l.w / aw).min(l.h / ah);
        let (cw, ch) = (aw * k, ah * k);
        // Mini-Fenster mit runden Ecken wie ein iOS-Bild-im-Bild
        let r = if l.mini { cw.min(ch) * 0.06 } else { 0.0 };
        if st.landscape { (ch, cw, r) } else { (cw, ch, r) }
    } else {
        let sw = pw * g.screen_w();
        (sw, ph - 2.0 * side - 2.0 * chin, sw * g.screen_r)
    };
    let screen_rh = if hinge > 0.0 { sw * g.screen_r_hinge } else { screen_r };

    if !l.fullscreen && !l.mini {
        dc.SetTransform(&rotation(st.angle, l.cx, l.cy));
        // Bildschirm bleibt in der Mitte; das Gehäuse ragt auf der Scharnierseite etwas weiter hinaus
        let dx = hinge / 2.0;
        let (x0, y0, x1, y1) = (l.cx - pw / 2.0 - dx, l.cy - ph / 2.0, l.cx + pw / 2.0 - dx, l.cy + ph / 2.0);
        let fac = dc.GetFactory()?;

        // Weicher Schatten
        for i in 0..14 {
            let e = i as f32 * 1.7 * s;
            let a = 0.05 * (1.0 - i as f32 / 14.0).powi(2);
            brush.SetColor(&color(0.0, 0.0, 0.0, a));
            fill_rr(dc, &fac, &brush, (x0 - e, y0 - e + 6.0 * s, x1 + e, y1 + e + 6.0 * s), body_rh + e, body_r + e)?;
        }
        let duo_innen = l.shape.inner && l.shape.model.is_some_and(|m| m.innen.is_some());

        // Seitentasten (in Gehäusefarbe, etwas dunkler)
        if style == Style::Android {
            // Lautstärkewippe und Ein/Aus-Taste rechts
            brush.SetColor(&shade(rim_c, 0.82));
            let kw = 3.2 * s;
            dc.FillRoundedRectangle(&rrect(x1 - 1.0, y0 + ph * 0.20, x1 + kw, y0 + ph * 0.26, kw / 2.0), &brush);
            dc.FillRoundedRectangle(&rrect(x1 - 1.0, y0 + ph * 0.30, x1 + kw, y0 + ph * 0.42, kw / 2.0), &brush);
        } else if hinge > 0.0 {
            // iPhone Duo zugeklappt: Tasten am rechten Rand (gegenüber dem Scharnier), wie auf den Pressebildern
            brush.SetColor(&shade(rim_c, 0.82));
            let kw = 3.2 * s;
            for (yy, hh) in [(0.27, 0.15), (0.65, 0.13)] {
                dc.FillRoundedRectangle(&rrect(x1 - 1.0, y0 + ph * yy, x1 + kw, y0 + ph * (yy + hh), kw / 2.0), &brush);
            }
        } else if duo_innen {
            // aufgeklappt: Tasten liegen außen am Rand des anderen Teils, hier nicht gezeichnet
        } else if style != Style::Generic {
            brush.SetColor(&shade(rim_c, 0.82));
            let kw = 3.2 * s;
            for (yy, hh) in [(0.17, 0.045), (0.25, 0.075), (0.34, 0.075)] {
                dc.FillRoundedRectangle(&rrect(x0 - kw, y0 + ph * yy, x0 + 1.0, y0 + ph * (yy + hh), kw / 2.0), &brush);
            }
            dc.FillRoundedRectangle(&rrect(x1 - 1.0, y0 + ph * 0.27, x1 + kw, y0 + ph * 0.38, kw / 2.0), &brush);
            let kamera = l.shape.model.map(|m| m.kamera_taste).unwrap_or(style == Style::DynamicIsland);
            if kamera {
                dc.FillRoundedRectangle(&rrect(x1 - 1.0, y0 + ph * 0.58, x1 + kw, y0 + ph * 0.64, kw / 2.0), &brush);
            }
        }

        // Gehäuse: Metallkante in Gehäusefarbe, Glasfront darüber
        brush.SetColor(&hex(rim_c, 1.0));
        fill_rr(dc, &fac, &brush, (x0, y0, x1, y1), body_rh, body_r)?;
        brush.SetColor(&shade(rim_c, 1.35));
        let k = 0.6 * s;
        if hinge > 0.0 {
            let geo = rr_geometry(&fac, (x0 + k, y0 + k, x1 - k, y1 - k), body_rh, body_r)?;
            dc.DrawGeometry(&geo, &brush, 1.2 * s, None);
        } else {
            dc.DrawRoundedRectangle(&rrect(x0 + k, y0 + k, x1 - k, y1 - k, body_r), &brush, 1.2 * s, None);
        }
        let e = (pw * g.rim).max(1.5 * s).min(side * 0.6);
        // Scharnier: Metallleiste links sichtbar lassen, Glasfront beginnt erst rechts davon
        let spine = hinge * 0.8;
        brush.SetColor(&hex(front_c, 1.0));
        fill_rr(dc, &fac, &brush, (x0 + e + spine, y0 + e, x1 - e, y1 - e), (body_rh - e).max(0.0), body_r - e)?;
        if hinge > 0.0 {
            // Fuge zwischen Scharnierleiste und Gehäuse
            brush.SetColor(&shade(rim_c, 0.62));
            let fx = x0 + e + spine * 0.45;
            dc.FillRectangle(&rect(fx - 0.4 * s, y0 + body_rh.max(e), fx + 0.4 * s, y1 - body_rh.max(e)), &brush);
        }
        if l.shape.inner {
            // Scharnier des faltbaren iPhones: kleine Kerben links und rechts in der Mitte
            brush.SetColor(&shade(rim_c, 0.6));
            let my = l.cy;
            dc.FillRectangle(&rect(x0, my - 0.6 * s, x0 + e, my + 0.6 * s), &brush);
            dc.FillRectangle(&rect(x1 - e, my - 0.6 * s, x1, my + 0.6 * s), &brush);
        }
        if style == Style::HomeButton {
            // Home-Button, Lautsprecher, Kamera
            let hell = front_c != 0x000000;
            brush.SetColor(&hex(if hell { 0xc9c9c7 } else { 0x3a3c40 }, 1.0));
            let r = chin * 0.33;
            let cy = y1 - chin / 2.0 - side * 0.5;
            dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(l.cx, cy), radiusX: r, radiusY: r }, &brush, 1.6 * s, None);
            let ty = y0 + chin / 2.0 + side * 0.5;
            dc.FillRoundedRectangle(&rrect(l.cx - pw * 0.08, ty - 1.6 * s, l.cx + pw * 0.08, ty + 1.6 * s, 1.6 * s), &brush);
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(l.cx - pw * 0.15, ty), radiusX: 2.6 * s, radiusY: 2.6 * s }, &brush);
        }
    }

    // Inhalt: in Ziel-Lage zeichnen, um (angle - target) gedreht → immer deckungsgleich mit dem Rahmen.
    let (cw, ch) = if st.landscape { (sh, sw) } else { (sw, sh) };
    dc.SetTransform(&rotation(st.angle - target, l.cx, l.cy));
    let content = rrect(l.cx - cw / 2.0, l.cy - ch / 2.0, l.cx + cw / 2.0, l.cy + ch / 2.0, screen_r);
    // Bildschirm mit unterschiedlichen Ecken (Scharnierseite): im Rahmen hochkant bauen und in die Ziel-Lage drehen
    let screen_geo: Option<ID2D1Geometry> = if (screen_rh - screen_r).abs() > 0.01 {
        let fac = dc.GetFactory()?;
        let g0 = rr_geometry(&fac, (l.cx - sw / 2.0, l.cy - sh / 2.0, l.cx + sw / 2.0, l.cy + sh / 2.0), screen_rh, screen_r)?;
        Some(fac.CreateTransformedGeometry(&g0, &rotation_only(target, l.cx, l.cy))?.cast()?)
    } else {
        None
    };

    if let Some((bitmap, vw, vh)) = st.video {
        let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
        };
        let vb = dc.CreateBitmapBrush(bitmap, Some(&props), None)?;
        // Seitenverhältnis beibehalten (z. B. Querformat-Foto im Hochformat): Rest schwarz
        let [sx, sy, sw0, sh0] = st.crop.unwrap_or([0.0, 0.0, vw as f32, vh as f32]);
        let k = (cw / sw0).min(ch / sh0);
        let (fw, fh) = (sw0 * k, sh0 * k);
        let fx = l.cx - fw / 2.0;
        let fy = l.cy - fh / 2.0;
        vb.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: fx - sx * k, M32: fy - sy * k });
        if (fw - cw).abs() < 2.0 && (fh - ch).abs() < 2.0 {
            fill_screen(dc, &content, screen_geo.as_ref(), &vb);
        } else {
            brush.SetColor(&color(0.0, 0.0, 0.0, 1.0));
            fill_screen(dc, &content, screen_geo.as_ref(), &brush);
            // Bild auf die runden Bildschirmecken zuschneiden, sonst ragen seine eckigen Ecken über den Rahmen
            let clip: ID2D1Geometry = match &screen_geo {
                Some(g) => g.clone(),
                None => dc.GetFactory()?.CreateRoundedRectangleGeometry(&content)?.cast()?,
            };
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
                geometricMask: std::mem::ManuallyDrop::new(Some(clip)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            dc.PushLayer(&params, None);
            dc.FillRectangle(&rect(fx, fy, fx + fw, fy + fh), &vb);
            dc.PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
        }
        // erstes Bild nach dem Verbinden: weich vom Warte-Bildschirm überblenden
        if st.fx.video_in < 0.999 {
            let g = wait_gradient(dc, &content)?;
            g.SetOpacity((1.0 - st.fx.video_in).clamp(0.0, 1.0));
            fill_screen(dc, &content, screen_geo.as_ref(), &g);
        }
        // Menü offen: Bild dahinter weichzeichnen (Milchglas wie bei iOS), blendet mit dem Menü ein/aus
        if st.menu.is_some() && st.fx.menu > 0.01 {
            blur_video(dc, bitmap, &content, k, fx - sx * k, fy - sy * k, rotation(st.angle - target, l.cx, l.cy), st.fx.menu)?;
        }
    } else {
        let grad = wait_gradient(dc, &content)?;
        fill_screen(dc, &content, screen_geo.as_ref(), &grad);

        let base = (cw.min(ch) * 0.05).clamp(9.0 * s, 26.0 * s);
        let (title, body) = fonts(dw, base)?;
        let w2 = cw * 0.42;
        if let Some(pin) = &st.pin {
            brush.SetColor(&color(1.0, 1.0, 1.0, 0.8));
            let t = tr("Diese PIN am iPhone eingeben", "Enter this PIN on the iPhone");
            fit_text(dc, dw, &body, t, rect(l.cx - w2, l.cy - ch * 0.14, l.cx + w2, l.cy - ch * 0.06), &brush)?;
            let (big, _) = fonts(dw, base * 2.6)?;
            brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
            let spaced: String = pin.chars().flat_map(|c| [c, ' ']).collect::<String>().trim_end().to_string();
            fit_text(dc, dw, &big, &spaced, rect(l.cx - w2, l.cy - ch * 0.05, l.cx + w2, l.cy + ch * 0.08), &brush)?;
        } else {
            brush.SetColor(&color(1.0, 1.0, 1.0, 0.95));
            fit_text(dc, dw, &title, &st.message.0, rect(l.cx - w2, l.cy - ch * 0.12, l.cx + w2, l.cy - ch * 0.02), &brush)?;
            brush.SetColor(&color(1.0, 1.0, 1.0, 0.7));
            fit_text(dc, dw, &body, &st.message.1, rect(l.cx - w2, l.cy, l.cx + w2, l.cy + ch * 0.22), &brush)?;
        }
        // Update-Hinweis als Knopf
        if let (Some(t), Some(r)) = (&st.update, l.update_rect()) {
            let hov = st.update_hover;
            let rr = (r.bottom - r.top) / 2.0;
            brush.SetColor(&hex(0x8b4dff, if hov { 1.0 } else { 0.85 }));
            dc.FillRoundedRectangle(&rrect(r.left, r.top, r.right, r.bottom, rr), &brush);
            let f = menu_font(dw, ((r.bottom - r.top) * 0.4).max(9.0 * s), false, true)?;
            brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
            text(dc, &f, t, r, &brush);
        }
    }

    if let Some((n, mods)) = st.pair_qr {
        // Android kabellos koppeln: QR-Code mit kurzer Anleitung über dem Bildschirm
        brush.SetColor(&color(0.0, 0.0, 0.0, 0.97));
        dc.FillRoundedRectangle(&content, &brush);
        // Hochkant: QR oben, Text darunter. Quer: QR links, Text rechts daneben.
        let wide = cw > ch * 1.1;
        let side = if wide { (ch * 0.62).min(cw * 0.42) } else { (cw * 0.62).min(ch * 0.45) };
        let q = side * 0.06; // weißer Rand
        let (qx, qy) = if wide { (l.cx - cw * 0.44 + q, l.cy - side / 2.0) } else { (l.cx - side / 2.0, l.cy - side * 0.62) };
        brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
        dc.FillRoundedRectangle(&rrect(qx - q, qy - q, qx + side + q, qy + side + q, q), &brush);
        let m = side / *n as f32;
        brush.SetColor(&color(0.0, 0.0, 0.0, 1.0));
        for y in 0..*n {
            for x in 0..*n {
                if mods[y * n + x] {
                    let (x0, y0) = (qx + x as f32 * m, qy + y as f32 * m);
                    dc.FillRectangle(&rect(x0, y0, x0 + m + 0.4, y0 + m + 0.4), &brush);
                }
            }
        }
        // Textbereich: darunter bzw. rechts daneben, bis kurz vor den Bildschirmrand
        let base = cw.min(ch * 0.62);
        let (title_r, body_r) = if wide {
            let (x0, x1) = (qx + side + q + cw * 0.05, l.cx + cw * 0.46);
            (rect(x0, qy - q, x1, qy - q + base * 0.12), rect(x0, qy - q + base * 0.14, x1, qy + side + q))
        } else {
            let (x0, x1) = (l.cx - cw * 0.44, l.cx + cw * 0.44);
            let t0 = qy - q - base * 0.14;
            (rect(x0, t0, x1, qy - q - base * 0.02), rect(x0, qy + side + q + base * 0.05, x1, l.cy + ch / 2.0 - ch * 0.05))
        };
        let title = menu_font(dw, (base * 0.06).max(10.0 * s), true, !wide)?;
        brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
        text(dc, &title, tr("Android kabellos koppeln", "Pair Android wirelessly"), title_r, &brush);
        let msg = tr(
            "Am Handy: Einstellungen → Entwickleroptionen → Kabelloses Debugging → „Gerät über QR-Code koppeln“ und diesen Code scannen.\n\nHandy und PC müssen im selben WLAN sein.\n\nEsc oder Klick = abbrechen",
            "On the phone: Settings → Developer options → Wireless debugging → “Pair device with QR code” and scan this code.\n\nPhone and PC must be on the same Wi-Fi.\n\nEsc or click = cancel",
        );
        // Schrift so groß wie möglich, aber der Text muss ganz hineinpassen
        let (bw, bh) = (body_r.right - body_r.left, body_r.bottom - body_r.top);
        let mut size = (base * 0.042).max(8.0 * s);
        let wide_txt: Vec<u16> = msg.encode_utf16().collect();
        loop {
            let f = dw.CreateTextFormat(&family(dw, false), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, &locale_h())?;
            f.SetTextAlignment(if wide { DWRITE_TEXT_ALIGNMENT_LEADING } else { DWRITE_TEXT_ALIGNMENT_CENTER })?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            let lay = dw.CreateTextLayout(&wide_txt, &f, bw.max(1.0), 1e6)?;
            let mut tm = DWRITE_TEXT_METRICS::default();
            lay.GetMetrics(&mut tm)?;
            if tm.height <= bh || size <= 6.0 * s {
                brush.SetColor(&color(1.0, 1.0, 1.0, 0.8));
                dc.DrawTextLayout(pt(body_r.left, body_r.top), &lay, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                break;
            }
            size *= 0.9;
        }
        // × oben rechts zum Schließen (Klick irgendwo aufs Handy bricht ebenfalls ab)
        let (xc, yc, cr) = l.pair_close();
        let hov = st.pair_hover;
        let cr = if hov { cr * 1.08 } else { cr };
        brush.SetColor(&color(0.46, 0.46, 0.5, if hov { 0.7 } else { 0.4 }));
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(xc, yc), radiusX: cr, radiusY: cr }, &brush);
        brush.SetColor(&color(1.0, 1.0, 1.0, if hov { 1.0 } else { 0.85 }));
        let k = cr * 0.38;
        line(dc, &brush, xc - k, yc - k, xc + k, yc + k, cr * 0.16);
        line(dc, &brush, xc + k, yc - k, xc - k, yc + k, cr * 0.16);
    }

    if st.paused {
        brush.SetColor(&color(0.0, 0.0, 0.0, 0.45));
        dc.FillRoundedRectangle(&content, &brush);
        let u = cw.min(ch) * 0.07;
        brush.SetColor(&color(1.0, 1.0, 1.0, 0.9));
        dc.FillRoundedRectangle(&rrect(l.cx - u * 0.9, l.cy - u, l.cx - u * 0.3, l.cy + u, u * 0.15), &brush);
        dc.FillRoundedRectangle(&rrect(l.cx + u * 0.3, l.cy - u, l.cx + u * 0.9, l.cy + u, u * 0.15), &brush);
    }

    // Leistungsanzeige oben links im Bild (dreht mit dem Bildschirm mit)
    if let (Some(t), Some(_)) = (st.perf, st.video) {
        draw_perf(dc, dw, &brush, l, t, l.cx - cw / 2.0, l.cy - ch / 2.0, cw, cw.min(ch), screen_r)?;
    }

    // Hinweis unten im Bild (z. B. „Verbindung unterbrochen“), auch über dem laufenden Bild
    if let Some(t) = &st.banner {
        let f = menu_font(dw, (cw.min(ch) * 0.045).clamp(9.0 * s, 15.0 * s), false, true)?;
        let w16: Vec<u16> = t.encode_utf16().collect();
        let lay = dw.CreateTextLayout(&w16, &f, 2000.0 * s, 100.0 * s)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        lay.GetMetrics(&mut m)?;
        let ph = f.GetFontSize() * 2.2;
        let pw = (m.widthIncludingTrailingWhitespace + ph * 1.2).min(cw * 0.92);
        let by = l.cy + ch / 2.0 - ph * 0.6 - ch * 0.05;
        let r = rect(l.cx - pw / 2.0, by - ph / 2.0, l.cx + pw / 2.0, by + ph / 2.0);
        brush.SetColor(&color(0.11, 0.11, 0.13, 0.88));
        dc.FillRoundedRectangle(&rrect(r.left, r.top, r.right, r.bottom, ph / 2.0), &brush);
        brush.SetColor(&color(1.0, 1.0, 1.0, 0.16));
        dc.DrawRoundedRectangle(&rrect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5, ph / 2.0), &brush, 1.0, None);
        brush.SetColor(&color(1.0, 1.0, 1.0, 0.95));
        fit_text(dc, dw, &f, t, rect(r.left + ph * 0.5, r.top, r.right - ph * 0.5, r.bottom), &brush)?;
    }

    // Dynamic Island / Notch (gehört zum Rahmen)
    if !l.fullscreen && !l.mini {
        dc.SetTransform(&rotation(st.angle, l.cx, l.cy));
        let top = l.cy - sh / 2.0;
        brush.SetColor(&color(0.0, 0.0, 0.0, 1.0));
        let kamera = l.shape.display().map(|d| d.kamera).unwrap_or(Kamera::Stil);
        let mm = l.shape.display().map(|d| pw / d.w).unwrap_or(pw / 71.5);
        if l.shape.inner && st.video.is_none() {
            // Falz in der Mitte des Innenbildschirms andeuten
            brush.SetColor(&color(1.0, 1.0, 1.0, 0.07));
            dc.FillRectangle(&rect(l.cx - sw / 2.0, l.cy - 0.5 * s, l.cx + sw / 2.0, l.cy + 0.5 * s), &brush);
            brush.SetColor(&color(0.0, 0.0, 0.0, 1.0));
        }
        match (kamera, style) {
            (Kamera::Keine, _) => {}
            (Kamera::Loch { x, y, d }, _) => {
                // Kameraloch ist am echten Gerät immer sichtbar, also auch über dem laufenden Bild
                let r = d * mm / 2.0;
                let p = pt(l.cx - sw / 2.0 + x * sw, top + y * sh);
                dc.FillEllipse(&D2D1_ELLIPSE { point: p, radiusX: r, radiusY: r }, &brush);
                brush.SetColor(&color(0.16, 0.18, 0.24, 1.0));
                let r2 = r * 0.38;
                dc.FillEllipse(&D2D1_ELLIPSE { point: p, radiusX: r2, radiusY: r2 }, &brush);
            }
            (_, Style::DynamicIsland) if st.video.is_none() => {
                // echte Größe (ca. 20,5 × 6 mm), unabhängig von der Gehäusebreite
                let iw = mm * 20.5;
                let ih = mm * 6.2;
                let t = top + mm * 2.4;
                dc.FillRoundedRectangle(&rrect(l.cx - iw / 2.0, t, l.cx + iw / 2.0, t + ih, ih / 2.0), &brush);
            }
            (_, Style::Android) if st.video.is_none() => {
                // Kamera-Loch oben in der Mitte
                let r = sw * 0.022;
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(l.cx, top + sw * 0.045), radiusX: r, radiusY: r }, &brush);
            }
            (_, Style::Notch) => {
                // echte Größe je Modell (mm), wie bei der Dynamic Island
                let (w_mm, h_mm) = l.shape.model.map(|m| m.notch_mm()).unwrap_or((34.8, 5.2));
                draw_notch(dc, &brush, l.cx, top, w_mm * mm, h_mm * mm)?;
            }
            _ => {}
        }
    }

    if intro_layer {
        dc.PopLayer();
    }

    // ---- Einstellungsmenü ----
    dc.SetTransform(&Matrix3x2::identity());
    if let Some(m) = st.menu {
        if st.fx.menu > 0.01 {
            draw_menu(dc, dw, &brush, l, m, &st.fx)?;
        }
    }

    // ---- Seitenleiste (im Mini-Modus nur ein kleiner Knopf zum Zurückkehren) ----
    if l.mini {
        draw_mini_exit(dc, &brush, l, st);
    } else {
        draw_bar(dc, &brush, l, st)?;
        draw_tooltip(dc, dw, &brush, l, st)?;
    }
    if l.present && st.present_hint > 0.01 {
        draw_present_hint(dc, dw, &brush, l, st.present_hint)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Leistungsanzeige
// ---------------------------------------------------------------------------

/// fertig gesetzter Text der Leistungsanzeige: (Text, (gewünschte Schriftgröße × 10, verfügbare Breite), Layout,
/// tatsächliche Schriftgröße, Breite, Höhe)
type PerfLayout = (String, (i32, i32), IDWriteTextLayout, f32, f32, f32);

thread_local! {
    /// Wird nur bei geändertem Text oder anderer Größe neu erzeugt, sonst je Bild nur gezeichnet.
    static PERF_LAYOUT: RefCell<Option<PerfLayout>> = const { RefCell::new(None) };
}

/// Größe der Schrift der Leistungsanzeige: klein und dezent, im Mini-Modus noch kleiner
pub fn perf_font_size(short_side: f32, scale: f32, mini: bool) -> f32 {
    if mini {
        (short_side * 0.028).clamp(7.0 * scale, 9.0 * scale)
    } else {
        (short_side * 0.03).clamp(8.5 * scale, 12.0 * scale)
    }
}

/// Leistungsanzeige zeichnen: halbtransparente Karte, Ecke oben links (`x0`, `y0`) des Bildschirms
#[allow(clippy::too_many_arguments)]
unsafe fn draw_perf(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, brush: &ID2D1SolidColorBrush, l: &Layout, t: &str, x0: f32, y0: f32, cw: f32, short: f32, screen_r: f32) -> Result<()> {
    let mut size = perf_font_size(short, l.scale, l.mini);
    // Abstand zum Rand: außerhalb der runden Bildschirmecke
    let inset = (screen_r * 0.32).max(size * 0.6);
    let avail = cw - 2.0 * inset;
    // Schlüssel: gewünschte Schriftgröße und verfügbare Breite (beides ändert sich nur mit der Fenstergröße)
    let key = ((size * 10.0).round() as i32, avail.round() as i32);
    let cached = PERF_LAYOUT.with(|c| c.borrow().as_ref().filter(|(s, k, ..)| s == t && *k == key).map(|(_, _, lay, sz, w, h)| (lay.clone(), *sz, *w, *h)));
    let (lay, tw, th) = match cached {
        Some((lay, sz, w, h)) => {
            size = sz;
            (lay, w, h)
        }
        None => {
            let make = |sz: f32| -> Result<(IDWriteTextLayout, f32, f32)> {
                let f = dw.CreateTextFormat(&family(dw, false), None, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, sz, &locale_h())?;
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let w16: Vec<u16> = t.encode_utf16().collect();
                let lay = dw.CreateTextLayout(&w16, &f, 4000.0, 400.0)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                lay.GetMetrics(&mut m)?;
                Ok((lay, m.widthIncludingTrailingWhitespace, m.height))
            };
            let (mut lay, mut w, mut h) = make(size)?;
            // sehr kleines Fenster: Schrift verkleinern, damit die Karte nicht über den Bildschirm hinausragt
            let need = w + 1.1 * size;
            if need > avail && avail > 0.0 {
                size = (size * avail / need).max(5.0 * l.scale);
                (lay, w, h) = make(size)?;
            }
            PERF_LAYOUT.with(|c| *c.borrow_mut() = Some((t.to_string(), key, lay.clone(), size, w, h)));
            (lay, w, h)
        }
    };
    let pad = size * 0.55;
    let r = rect(x0 + inset, y0 + inset, x0 + inset + tw + 2.0 * pad, y0 + inset + th + 1.4 * pad);
    brush.SetColor(&color(0.0, 0.0, 0.0, 0.5));
    dc.FillRoundedRectangle(&rrect(r.left, r.top, r.right, r.bottom, size * 0.6), brush);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.85));
    dc.DrawTextLayout(pt(r.left + pad, r.top + 0.7 * pad), &lay, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
    Ok(())
}

// ---------------------------------------------------------------------------
// Präsentationsmodus: Hintergrund und Hinweis
// ---------------------------------------------------------------------------

/// Grundfarbe je Hintergrund (auch Ersatz, solange das Hintergrundbild fehlt)
fn present_base(style: u8) -> D2D1_COLOR_F {
    match style {
        1 => hex(0x160e29, 1.0),
        2 => color(0.0, 0.0, 0.0, 1.0),
        _ => hex(0x1c1c1e, 1.0),
    }
}

/// Fertig gezeichneter Hintergrund (halbe Auflösung): (Zeichenfläche, Breite, Höhe, Stil, Bild)
type PresentBg = (usize, u32, u32, u8, ID2D1Bitmap1);

thread_local! {
    /// Wird nur bei neuer Größe/neuem Stil neu berechnet, jedes Bild kopiert ihn nur.
    static PRESENT_BG: RefCell<Option<PresentBg>> = const { RefCell::new(None) };
}

/// Hintergrund des Präsentationsmodus bereitstellen. Vor `BeginDraw` aufrufen (zeichnet in ein eigenes Bild).
pub unsafe fn prepare_present_bg(dc: &ID2D1DeviceContext, w: u32, h: u32, style: u8) -> Result<()> {
    let key = (dc.as_raw() as usize, w, h, style);
    if PRESENT_BG.with(|c| c.borrow().as_ref().is_some_and(|b| (b.0, b.1, b.2, b.3) == key)) {
        return Ok(());
    }
    // weiche Verläufe: halbe Auflösung reicht (wird beim Zeichnen linear hochskaliert), spart Grafikspeicher
    let (bw, bh) = (w.div_ceil(2).max(1), h.div_ceil(2).max(1));
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        ..Default::default()
    };
    let bmp = dc.CreateBitmap(D2D_SIZE_U { width: bw, height: bh }, None, 0, &props)?;
    let old = dc.GetTarget().ok();
    dc.SetTarget(&bmp);
    dc.BeginDraw();
    dc.SetTransform(&Matrix3x2::identity());
    let painted = paint_present_bg(dc, bw as f32, bh as f32, style);
    let done = dc.EndDraw(None, None);
    // altes Ziel (Swapchain) in jedem Fall wiederherstellen
    dc.SetTarget(old.as_ref());
    painted?;
    done?;
    PRESENT_BG.with(|c| *c.borrow_mut() = Some((key.0, w, h, style, bmp)));
    Ok(())
}

/// Hintergrund malen: ruhiges Anthrazit mit leichter Vignette, SynqX-Violett mit Lichtschein oder schwarz
unsafe fn paint_present_bg(dc: &ID2D1DeviceContext, w: f32, h: f32, style: u8) -> Result<()> {
    dc.Clear(Some(&present_base(style)));
    if style == 2 {
        return Ok(());
    }
    let rt: &ID2D1RenderTarget = dc;
    let full = rect(0.0, 0.0, w, h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    if style == 1 {
        // wie das Vorschaubild: sehr dunkles Violett, nach unten etwas heller
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: hex(0x120c22, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: hex(0x1a1030, 1.0) },
        ];
        let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let lin = dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, 0.0), endPoint: pt(0.0, h) },
            None,
            &coll,
        )?;
        dc.FillRectangle(&full, &lin);
        // weicher lila Lichtschein hinter dem Handy (Farben des App-Symbols)
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: hex(0x7a1bc4, 0.30) },
            D2D1_GRADIENT_STOP { position: 0.4, color: hex(0x3510a8, 0.16) },
            D2D1_GRADIENT_STOP { position: 1.0, color: hex(0x3510a8, 0.0) },
        ];
        let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let r = h * 0.62;
        let glow = dc.CreateRadialGradientBrush(
            &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: pt(cx, cy), gradientOriginOffset: pt(0.0, 0.0), radiusX: r * 1.1, radiusY: r },
            None,
            &coll,
        )?;
        dc.FillRectangle(&full, &glow);
    }
    // leichte Vignette: Ecken etwas dunkler
    let edge = if style == 1 { 0.28 } else { 0.32 };
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: color(0.0, 0.0, 0.0, 0.0) },
        D2D1_GRADIENT_STOP { position: 0.55, color: color(0.0, 0.0, 0.0, 0.0) },
        D2D1_GRADIENT_STOP { position: 1.0, color: color(0.0, 0.0, 0.0, edge) },
    ];
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let d = (w * w + h * h).sqrt() / 2.0;
    let vig = dc.CreateRadialGradientBrush(
        &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: pt(cx, cy), gradientOriginOffset: pt(0.0, 0.0), radiusX: d, radiusY: d },
        None,
        &coll,
    )?;
    dc.FillRectangle(&full, &vig);
    Ok(())
}

/// Hintergrund ins Fenster kopieren (Bild aus `prepare_present_bg`, sonst nur die Grundfarbe)
unsafe fn draw_present_bg(dc: &ID2D1DeviceContext, l: &Layout, style: u8) {
    dc.Clear(Some(&present_base(style)));
    let key = (dc.as_raw() as usize, l.w as u32, l.h as u32, style);
    PRESENT_BG.with(|c| {
        if let Some(b) = c.borrow().as_ref().filter(|b| (b.0, b.1, b.2, b.3) == key) {
            dc.DrawBitmap(&b.4, Some(&rect(0.0, 0.0, l.w, l.h)), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
        }
    });
}

/// Gespeicherten Hintergrund freigeben (z. B. nach Verlassen des Präsentationsmodus)
pub fn release_present_bg() {
    PRESENT_BG.with(|c| *c.borrow_mut() = None);
}

/// Dezenter Hinweis „Esc zum Beenden“ oben in der Mitte (nur kurz nach dem Einschalten)
unsafe fn draw_present_hint(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, brush: &ID2D1SolidColorBrush, l: &Layout, a: f32) -> Result<()> {
    let a = a.clamp(0.0, 1.0);
    let s = l.scale;
    let t = tr("Esc zum Beenden", "Press Esc to exit");
    let f = menu_font(dw, 13.0 * s, false, true)?;
    let w16: Vec<u16> = t.encode_utf16().collect();
    let lay = dw.CreateTextLayout(&w16, &f, 1000.0 * s, 40.0 * s)?;
    let mut m = DWRITE_TEXT_METRICS::default();
    lay.GetMetrics(&mut m)?;
    let (pw, ph) = (m.widthIncludingTrailingWhitespace + 32.0 * s, 30.0 * s);
    let top = 28.0 * s - (1.0 - a) * 6.0 * s;
    let r = rect(l.w / 2.0 - pw / 2.0, top, l.w / 2.0 + pw / 2.0, top + ph);
    brush.SetColor(&color(0.11, 0.11, 0.13, 0.82 * a));
    dc.FillRoundedRectangle(&rrect(r.left, r.top, r.right, r.bottom, ph / 2.0), brush);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.14 * a));
    dc.DrawRoundedRectangle(&rrect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5, ph / 2.0), brush, 1.0, None);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.9 * a));
    text(dc, &f, t, r, brush);
    Ok(())
}

/// Mini-Modus: runder Knopf oben rechts (erscheint, sobald die Maus über dem Fenster ist)
unsafe fn draw_mini_exit(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, l: &Layout, st: &DrawState) {
    let a = st.bar_alpha;
    if a < 0.01 {
        return;
    }
    let (cx, cy, r) = l.mini_exit();
    let r = if st.mini_hover { r * 1.08 } else { r };
    brush.SetColor(&color(0.11, 0.11, 0.13, (if st.mini_hover { 0.85 } else { 0.62 }) * a));
    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r, radiusY: r }, brush);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.18 * a));
    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r - 0.5, radiusY: r - 0.5 }, brush, 1.0, None);
    // zwei Pfeile nach außen (wie „Bild-im-Bild verlassen“)
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.92 * a));
    let k = r * 0.42;
    let w = 1.5 * l.scale;
    let h = r * 0.26;
    for sg in [-1.0f32, 1.0] {
        let (tx, ty) = (cx + sg * k, cy - sg * k);
        line(dc, brush, cx + sg * k * 0.15, cy - sg * k * 0.15, tx, ty, w);
        line(dc, brush, tx, ty, tx - sg * h, ty, w);
        line(dc, brush, tx, ty, tx, ty + sg * h, w);
    }
}

unsafe fn line(dc: &ID2D1DeviceContext, b: &ID2D1SolidColorBrush, x0: f32, y0: f32, x1: f32, y1: f32, w: f32) {
    match round_stroke(dc) {
        Some(st) => dc.DrawLine(pt(x0, y0), pt(x1, y1), b, w, &st),
        None => dc.DrawLine(pt(x0, y0), pt(x1, y1), b, w, None),
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn arc(dc: &ID2D1DeviceContext, b: &ID2D1SolidColorBrush, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, w: f32) {
    let n = 14;
    let mut prev = (cx + r * a0.to_radians().cos(), cy + r * a0.to_radians().sin());
    for i in 1..=n {
        let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
        let p = (cx + r * a.cos(), cy + r * a.sin());
        line(dc, b, prev.0, prev.1, p.0, p.1, w);
        prev = p;
    }
}

unsafe fn draw_bar(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, l: &Layout, st: &DrawState) -> Result<()> {
    let s = l.scale;
    let a = st.bar_alpha;
    if a < 0.01 {
        return Ok(());
    }
    let c = st.fx.collapse.clamp(0.0, 1.0);
    if c > 0.001 && c < 0.999 {
        // Übergang: Kapsel schrumpft zum Griff (bzw. wächst daraus), Symbole blenden aus/ein
        let b = lerp_rect(l.bar_open, l.bar_closed, c);
        let rad = (b.right - b.left) / 2.0;
        brush.SetColor(&color(0.12, 0.12, 0.14, 0.5 * a));
        dc.FillRoundedRectangle(&rrect(b.left, b.top, b.right, b.bottom, rad), brush);
        brush.SetColor(&color(1.0, 1.0, 1.0, 0.18 * a * (1.0 - c)));
        dc.DrawRoundedRectangle(&rrect(b.left + 0.5, b.top + 0.5, b.right - 0.5, b.bottom - 0.5, rad), brush, 1.0, None);
        let ia = (1.0 - c * 1.8).max(0.0);
        if ia > 0.01 {
            push_fade(dc, ia);
            let k = 1.0 - 0.25 * c;
            dc.SetTransform(&Matrix3x2::scale_around(k, k, pt((b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0)));
            let r = draw_bar_open(dc, brush, l, st, a);
            dc.SetTransform(&Matrix3x2::identity());
            dc.PopLayer();
            r?;
        }
        return Ok(());
    }
    let b = l.bar;

    if l.collapsed {
        let a = a.max(0.35);
        brush.SetColor(&color(0.12, 0.12, 0.14, 0.5 * a));
        dc.FillRoundedRectangle(&rrect(b.left, b.top, b.right, b.bottom, (b.right - b.left) / 2.0), brush);
        brush.SetColor(&color(1.0, 1.0, 1.0, 0.7 * a));
        let cx = (b.left + b.right) / 2.0;
        let cy = (b.top + b.bottom) / 2.0;
        line(dc, brush, cx + 1.5 * s, cy - 5.0 * s, cx - 1.5 * s, cy, 1.4 * s);
        line(dc, brush, cx - 1.5 * s, cy, cx + 1.5 * s, cy + 5.0 * s, 1.4 * s);
        return Ok(());
    }

    // Liquid-Glass-Kapsel: dunkles Milchglas, feine helle Kante, oben ein Lichtsaum
    let rad = (b.right - b.left) / 2.0;
    brush.SetColor(&color(0.12, 0.12, 0.14, 0.5 * a));
    dc.FillRoundedRectangle(&rrect(b.left, b.top, b.right, b.bottom, rad), brush);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.18 * a));
    dc.DrawRoundedRectangle(&rrect(b.left + 0.5, b.top + 0.5, b.right - 0.5, b.bottom - 0.5, rad), brush, 1.0, None);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.06 * a));
    dc.DrawRoundedRectangle(&rrect(b.left + 1.5, b.top + 1.5, b.right - 1.5, b.bottom - 1.5, rad - 1.0), brush, 1.0, None);
    draw_bar_open(dc, brush, l, st, a)
}

/// Inhalt der ausgeklappten Leiste: Trennlinien, Ampel, Symbole
unsafe fn draw_bar_open(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, l: &Layout, st: &DrawState, a: f32) -> Result<()> {
    let s = l.scale;
    let b = l.bar_open;

    // Trennlinien
    if let (Some(r1), Some(r2)) = (l.button_rect_open(Button::Fullscreen), l.button_rect_open(Button::Collapse)) {
        brush.SetColor(&color(1.0, 1.0, 1.0, 0.12 * a));
        let y = r1.bottom + 4.0 * s;
        line(dc, brush, b.left + 13.0 * s, y, b.right - 13.0 * s, y, 1.0);
        let y = r2.top - 3.0 * s;
        line(dc, brush, b.left + 13.0 * s, y, b.right - 13.0 * s, y, 1.0);
    }

    // Ampel-Knöpfe: rot = schließen, gelb = minimieren, grün = Vollbild.
    // Zeichen erscheinen, sobald die Maus über einem der drei steht.
    let tl_a = st.fx.tl.clamp(0.0, 1.0);
    for (btn, rgb) in [(Button::Close, 0xff5f57), (Button::Minimize, 0xfebc2e), (Button::Fullscreen, 0x28c840)] {
        let Some(r) = l.button_rect_open(btn) else { continue };
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let pr = st.fx.press[button_index(btn)];
        let d = 6.5 * s * (1.0 - 0.14 * pr);
        brush.SetColor(&hex(rgb, a));
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: d, radiusY: d }, brush);
        brush.SetColor(&color(0.0, 0.0, 0.0, 0.18 * a));
        dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: d - 0.5, radiusY: d - 0.5 }, brush, 1.0, None);
        if tl_a > 0.01 {
            brush.SetColor(&color(0.0, 0.0, 0.0, 0.6 * a * tl_a));
            let k = 2.7 * s;
            let gw = 1.3 * s;
            match btn {
                Button::Close => {
                    line(dc, brush, cx - k, cy - k, cx + k, cy + k, gw);
                    line(dc, brush, cx + k, cy - k, cx - k, cy + k, gw);
                }
                Button::Minimize => line(dc, brush, cx - k * 1.2, cy, cx + k * 1.2, cy, gw),
                _ => {
                    // zwei Dreiecke nach außen (Vollbild) bzw. innen (beenden)
                    let k = 3.0 * s;
                    let inward = st.fullscreen_on;
                    for sgn in [-1.0f32, 1.0] {
                        // Spitze des Dreiecks: außen oben rechts / unten links, beim Beenden zur Mitte hin
                        let tip = if inward { 0.6 * s } else { k };
                        let (ax, ay) = (cx + sgn * tip, cy - sgn * tip);
                        let leg = if inward { -3.2 * s } else { 3.2 * s };
                        let (bx, by) = (ax - sgn * leg, ay);
                        let (ex, ey) = (ax, ay + sgn * leg);
                        line(dc, brush, ax, ay, bx, by, gw);
                        line(dc, brush, ax, ay, ex, ey, gw);
                        line(dc, brush, bx, by, ex, ey, gw);
                    }
                }
            }
        }
    }

    let w = 1.5 * s;
    for btn in BUTTONS {
        if matches!(btn, Button::Close | Button::Minimize | Button::Fullscreen) {
            continue;
        }
        let Some(r) = l.button_rect_open(btn) else { continue };
        let cx = (r.left + r.right) / 2.0;
        let cy = (r.top + r.bottom) / 2.0;
        let u = 7.5 * s;
        let bi = button_index(btn);
        let hv = st.fx.hover[bi].clamp(0.0, 1.0);
        let pr = st.fx.press[bi];
        if hv > 0.01 {
            // Hover: runder Hintergrund wächst weich auf
            brush.SetColor(&color(1.0, 1.0, 1.0, (0.14 + 0.08 * pr.clamp(0.0, 1.0)) * a * hv));
            let hr = 15.0 * s * (0.7 + 0.3 * hv) * (1.0 - 0.06 * pr);
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: hr, radiusY: hr }, brush);
        }
        // Drücken: Symbol federt kurz kleiner
        let ks = 1.0 - 0.14 * pr;
        dc.SetTransform(&Matrix3x2::scale_around(ks, ks, pt(cx, cy)));
        let off = btn == Button::Rotate && !st.can_rotate;
        let ia = if off { 0.3 } else { 0.82 + 0.18 * hv } * a;
        brush.SetColor(&color(1.0, 1.0, 1.0, ia));
        match btn {
            Button::Minimize | Button::Close | Button::Fullscreen => {}
            Button::Pause => {
                // Pause ⇄ Play: überblenden und dabei leicht skalieren
                let p = st.fx.pause.clamp(0.0, 1.0);
                if p > 0.01 {
                    let k = u * 0.75 * (0.6 + 0.4 * p);
                    brush.SetColor(&color(1.0, 1.0, 1.0, ia * p));
                    let geo = dc.GetFactory()?.CreatePathGeometry()?;
                    let sink = geo.Open()?;
                    sink.BeginFigure(pt(cx - k * 0.55, cy - k), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(cx + k, cy));
                    sink.AddLine(pt(cx - k * 0.55, cy + k));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink.Close()?;
                    dc.FillGeometry(&geo, brush, None);
                }
                if p < 0.99 {
                    let q = 1.0 - p;
                    let bw = u * 0.32;
                    let hh = u * 0.75 * (0.6 + 0.4 * q);
                    brush.SetColor(&color(1.0, 1.0, 1.0, ia * q));
                    for x in [cx - u * 0.38, cx + u * 0.38] {
                        dc.FillRoundedRectangle(&rrect(x - bw / 2.0, cy - hh, x + bw / 2.0, cy + hh, bw * 0.35), brush);
                    }
                }
            }
            Button::Volume => {
                let x = cx - u * 0.55;
                // Lautsprecher
                line(dc, brush, x - u * 0.45, cy - u * 0.3, x - u * 0.45, cy + u * 0.3, w);
                line(dc, brush, x - u * 0.45, cy - u * 0.3, x - u * 0.1, cy - u * 0.3, w);
                line(dc, brush, x - u * 0.45, cy + u * 0.3, x - u * 0.1, cy + u * 0.3, w);
                line(dc, brush, x - u * 0.1, cy - u * 0.3, x + u * 0.35, cy - u * 0.75, w);
                line(dc, brush, x - u * 0.1, cy + u * 0.3, x + u * 0.35, cy + u * 0.75, w);
                line(dc, brush, x + u * 0.35, cy - u * 0.75, x + u * 0.35, cy + u * 0.75, w);
                if st.muted || st.volume <= 0.0 {
                    let k = u * 0.3;
                    let (mx, my) = (x + u * 1.05, cy);
                    line(dc, brush, mx - k, my - k, mx + k, my + k, w);
                    line(dc, brush, mx + k, my - k, mx - k, my + k, w);
                } else {
                    if st.volume > 0.05 {
                        arc(dc, brush, x + u * 0.35, cy, u * 0.45, -45.0, 45.0, w);
                    }
                    if st.volume > 0.5 {
                        arc(dc, brush, x + u * 0.35, cy, u * 0.85, -45.0, 45.0, w);
                    }
                }
                // Pegel als feiner Balken unten
                let bw = 18.0 * s;
                let by = r.bottom - 5.0 * s;
                brush.SetColor(&color(1.0, 1.0, 1.0, 0.18 * a));
                line(dc, brush, cx - bw / 2.0, by, cx + bw / 2.0, by, 2.0 * s);
                brush.SetColor(&color(1.0, 1.0, 1.0, ia));
                line(dc, brush, cx - bw / 2.0, by, cx - bw / 2.0 + bw * st.fx.volume.clamp(0.0, 1.0), by, 2.0 * s);
            }
            Button::Settings => {
                // Drei Schieberegler
                let k = u * 0.95;
                let r = u * 0.26;
                for (dy, kx) in [(-0.62f32, 0.35f32), (0.0, -0.4), (0.62, 0.1)] {
                    let y = cy + dy * u;
                    let x = cx + kx * u;
                    line(dc, brush, cx - k, y, x - r, y, w);
                    line(dc, brush, x + r, y, cx + k, y, w);
                    arc(dc, brush, x, y, r, 0.0, 360.0, w);
                }
            }
            Button::Rotate => {
                // Pfeil im Kreis (Drehen)
                arc(dc, brush, cx, cy, u * 0.75, -60.0, 210.0, w);
                let a = (-60.0f32).to_radians();
                let (ex, ey) = (cx + u * 0.75 * a.cos(), cy + u * 0.75 * a.sin());
                line(dc, brush, ex, ey, ex - u * 0.5, ey - u * 0.05, w);
                line(dc, brush, ex, ey, ex + u * 0.05, ey + u * 0.5, w);
            }
            Button::Disconnect => {
                arc(dc, brush, cx, cy + u * 0.1, u * 0.8, -55.0, 235.0, w);
                line(dc, brush, cx, cy - u * 0.95, cx, cy - u * 0.05, w);
            }
            Button::Mini => {
                // Bild-im-Bild: großer Rahmen, kleines gefülltes Fenster unten rechts
                let (hw, hh) = (u * 0.95, u * 0.72);
                dc.DrawRoundedRectangle(&rrect(cx - hw, cy - hh, cx + hw, cy + hh, u * 0.22), brush, w, None);
                dc.FillRoundedRectangle(&rrect(cx + hw * 0.05, cy + hh * 0.05, cx + hw - u * 0.22, cy + hh - u * 0.2, u * 0.12), brush);
            }
            Button::Collapse => {
                let k = u * 0.5;
                line(dc, brush, cx - k * 0.5, cy - k, cx + k * 0.5, cy, w);
                line(dc, brush, cx + k * 0.5, cy, cx - k * 0.5, cy + k, w);
            }
        }
        dc.SetTransform(&Matrix3x2::identity());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Einstellungsmenü (liegt als Glas-Karte über dem Handy-Bildschirm)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuHit {
    Close,
    Name,
    /// Auswahl: (Zeile, Option)
    Choice(u8, u8),
    /// Gehäusefarbe (Index in der Farbliste des Modells)
    Color(u8),
    /// Schalter (Zeile aus MENU_ROWS mit zwei Optionen)
    Toggle(u8),
    Forget,
    PairAndroid,
    OpenFile,
    /// Fenstergröße zurücksetzen
    ResetSize,
    /// Handy so groß wie möglich (an den Bildschirm anpassen)
    FitScreen,
    /// Seite „Tastenkürzel“ öffnen / zurück
    Shortcuts,
    Back,
    /// Tastenkürzel für den Mini-Modus neu festlegen (nächste Taste wird übernommen)
    MiniKey,
    /// Präsentationsmodus starten / beenden (linker Teil der Zeile)
    PresentStart,
    /// Tastenkürzel für den Präsentationsmodus neu festlegen (rechter Teil der Zeile)
    PresentKey,
    /// Einrichtungshilfe (Erststart-Assistent) öffnen
    Setup,
    /// Fehlerbericht (ZIP mit Protokollen) erstellen
    Report,
    /// Einrichtungshilfe: zurück / weiter / Knopf im Schritt (z. B. Einstellungen öffnen)
    SetupBack,
    SetupNext,
    SetupAction,
}

/// Anzahl der Zeilen mit Auswahlknöpfen (die ersten 9 kommen aus `Settings::menu_choices`)
pub const MENU_N: usize = 12;

/// Zeilen mit Auswahlknöpfen (Deutsch / Englisch / Koreanisch)
const MENU_ROWS_DE: [(&str, &[&str]); MENU_N] = [
    ("Auflösung", &["Auto", "1080p", "1440p"]),
    ("Bildrate (max.)", &["60", "120"]),
    ("Glättung gegen WLAN-Ruckler", &["Aus", "Auto", "Stark"]),
    ("Drehrichtung", &["Links", "Rechts"]),
    ("Fotos & Videos", &["Hochkant lassen", "Passend drehen"]),
    ("PIN beim ersten Verbinden", &["An", "Aus"]),
    ("Nach Updates suchen", &["Automatisch", "Aus"]),
    ("Videoformat", &["H.264", "H.265 (schärfer)"]),
    ("Sprache", &["Auto", "Deutsch", "English", "한국어"]),
    ("Hintergrund der Präsentation", &["Dunkel", "SynqX", "Schwarz"]),
    ("Leistungsanzeige", &["Aus", "An"]),
    ("Immer im Vordergrund", &["Aus", "An"]),
];
const MENU_ROWS_EN: [(&str, &[&str]); MENU_N] = [
    ("Resolution", &["Auto", "1080p", "1440p"]),
    ("Frame rate (max.)", &["60", "120"]),
    ("Smoothing for Wi-Fi stutter", &["Off", "Auto", "Strong"]),
    ("Rotation direction", &["Left", "Right"]),
    ("Photos & videos", &["Keep upright", "Rotate to fit"]),
    ("PIN on first connection", &["On", "Off"]),
    ("Check for updates", &["Automatic", "Off"]),
    ("Video format", &["H.264", "H.265 (sharper)"]),
    ("Language", &["Auto", "Deutsch", "English", "한국어"]),
    ("Presentation background", &["Dark", "SynqX", "Black"]),
    ("Performance overlay", &["Off", "On"]),
    ("Always on top", &["Off", "On"]),
];

const MENU_ROWS_KO: [(&str, &[&str]); MENU_N] = [
    ("해상도", &["자동", "1080p", "1440p"]),
    ("프레임 속도 (최대)", &["60", "120"]),
    ("Wi-Fi 끊김 완화", &["끔", "자동", "강함"]),
    ("회전 방향", &["왼쪽", "오른쪽"]),
    ("사진 및 동영상", &["세로 유지", "화면에 맞게 회전"]),
    ("첫 연결 시 PIN", &["켬", "끔"]),
    ("업데이트 확인", &["자동", "끔"]),
    ("비디오 형식", &["H.264", "H.265 (더 선명)"]),
    ("언어", &["자동", "Deutsch", "English", "한국어"]),
    ("프레젠테이션 배경", &["어둡게", "SynqX", "검정"]),
    ("성능 표시", &["끔", "켬"]),
    ("항상 위에", &["끔", "켬"]),
];

pub fn menu_rows() -> &'static [(&'static str, &'static [&'static str]); MENU_N] {
    match lang() {
        Lang::En => &MENU_ROWS_EN,
        Lang::Ko => &MENU_ROWS_KO,
        Lang::De => &MENU_ROWS_DE,
    }
}

#[derive(Clone)]
pub struct MenuState {
    pub name: String,
    pub editing: bool,
    /// gewählte Option je Zeile (255 = keine)
    pub chosen: [u8; MENU_N],
    pub note: String,
    pub hovered: Option<MenuHit>,
    /// 0 = Einstellungen, 1 = Tastenkürzel, 2 = Einrichtungshilfe
    pub page: u8,
    /// Tastenkürzel des Mini-Modus (Anzeige, z. B. „Strg + M“)
    pub mini_key: String,
    /// wartet auf ein neues Tastenkürzel (für den Mini-Modus bzw. mit `capture_present` für die Präsentation)
    pub capture: bool,
    /// Tastenkürzel des Präsentationsmodus (Anzeige, z. B. „Strg + P“)
    pub present_key: String,
    /// das Kürzel, auf das gewartet wird, ist das des Präsentationsmodus
    pub capture_present: bool,
    /// Einrichtungshilfe: aktueller Schritt (0..SETUP_STEPS)
    pub step: u8,
    /// Einrichtungshilfe: Prüfergebnisse (None = unbekannt / wird noch geprüft)
    /// Netzwerk privat, Firewall-Freigabe vorhanden
    pub net_ok: Option<bool>,
    pub net_name: String,
    pub fw_ok: Option<bool>,
    /// Name, unter dem der PC am iPhone erscheint
    pub airplay_name: String,
}

/// Schritte der Einrichtungshilfe
pub const SETUP_STEPS: u8 = 3;

/// Bausteine des Menüs (Höhe in DIP). Aufbau wie die iOS-Einstellungen:
/// Abschnitts-Überschrift, darunter eine abgerundete Karte mit Zeilen.
#[derive(Clone, Copy, PartialEq)]
enum Block {
    Header(&'static str),
    Name,
    Colors,
    /// Segment-Auswahl (Zeile aus MENU_ROWS)
    Seg(u8),
    /// Schalter (Zeile aus MENU_ROWS)
    Toggle(u8),
    Pair,
    Forget,
    File,
    ResetSize,
    FitScreen,
    Shortcuts,
    MiniKey,
    /// Präsentationsmodus: starten (links) und Tastenkürzel (rechts)
    Present,
    Setup,
    Report,
}

impl Block {
    fn height(self) -> f32 {
        match self {
            Block::Header(_) => 30.0,
            Block::Name => 44.0,
            Block::Colors => 78.0,
            Block::Seg(_) => 72.0,
            Block::Toggle(_) => 44.0,
            Block::Pair | Block::Forget | Block::ResetSize | Block::FitScreen | Block::Shortcuts | Block::MiniKey | Block::Present | Block::Setup | Block::Report => 44.0,
            Block::File => 36.0,
        }
    }
}

#[allow(non_snake_case)]
fn NO_MODEL_TEXT() -> &'static str {
    tr("Passend zum iPhone, sobald es verbunden ist", "Matches your iPhone once it is connected")
}

fn header_text(t: &'static str) -> &'static str {
    match t {
        "Gerät" => tr("Gerät", "Device"),
        "Bild" => tr("Bild", "Picture"),
        "Verhalten" => tr("Verhalten", "Behavior"),
        "Fenster" => tr("Fenster", "Window"),
        "Hilfe" => tr("Hilfe", "Help"),
        _ => tr("Verbindungen", "Connections"),
    }
}

/// Text eines Schalters und ob er bei Option 0 „an“ ist
pub fn toggle_info(row: u8) -> (&'static str, bool) {
    match row {
        4 => (tr("Fotos & Videos passend drehen", "Rotate photos & videos to fit"), false),
        5 => (tr("PIN beim ersten Verbinden", "PIN on first connection"), true),
        10 => (tr("Leistungsanzeige", "Performance overlay"), false),
        11 => (tr("Immer im Vordergrund", "Always on top"), false),
        _ => (tr("Nach Updates suchen", "Check for updates"), true),
    }
}

const MENU_PAD: f32 = 18.0;
const MENU_HEAD: f32 = 46.0;
const COL_W: f32 = 300.0;
const KEYS_W: f32 = 400.0; // Seite „Tastenkürzel“
const ROW_IN: f32 = 14.0; // Innenabstand links/rechts in den Karten
/// Zeile „Präsentationsmodus“: links starten/beenden (so breit), rechts Kürzel ändern
const PRESENT_SPLIT: f32 = 155.0;
const MENU_BLOCKS: &[Block] = &[
    Block::Header("Gerät"),
    Block::Name,
    Block::Colors,
    Block::Header("Bild"),
    Block::Seg(0),
    Block::Seg(1),
    Block::Seg(2),
    Block::Seg(7),
    Block::Toggle(10),
    Block::Header("Verhalten"),
    Block::Seg(3),
    Block::Toggle(4),
    Block::Toggle(5),
    Block::Toggle(6),
    Block::Seg(8),
    Block::Header("Fenster"),
    Block::FitScreen,
    Block::ResetSize,
    Block::Toggle(11),
    Block::MiniKey,
    Block::Present,
    Block::Seg(9),
    Block::Shortcuts,
    Block::Header("Verbindungen"),
    Block::Pair,
    Block::Forget,
    // ganz unten: Hilfe mit Einrichtung und Fehlerbericht
    Block::Header("Hilfe"),
    Block::Setup,
    Block::Report,
    Block::File,
    Block::File,
];

struct MenuGeo {
    panel: D2D_RECT_F,
    u: f32,
    /// Abschnitts-Überschriften (klein, grau)
    headers: Vec<(&'static str, D2D_RECT_F)>,
    /// Zeilentexte (weiß)
    rows: Vec<(&'static str, D2D_RECT_F)>,
    /// Karten und Trennlinien (y, links, rechts)
    cards: Vec<D2D_RECT_F>,
    seps: Vec<(f32, f32, f32)>,
    /// Hintergrund der Segment-Auswahl (Zeile, Rechteck)
    tracks: Vec<(u8, D2D_RECT_F)>,
    hits: Vec<(MenuHit, D2D_RECT_F)>,
    /// Tastenkürzel (Taste, Rechteck rechts in der Zeile), nur auf Seite 1
    keys: Vec<(String, D2D_RECT_F)>,
    /// Fließtext mit Zeilenumbruch (Einrichtungshilfe): Text, Rechteck, Farbe (0 = grau, 1 = grün, 2 = orange)
    paras: Vec<(String, D2D_RECT_F, u8)>,
    page: u8,
}

impl MenuGeo {
    fn new(panel: D2D_RECT_F, u: f32, page: u8) -> Self {
        MenuGeo { panel, u, headers: vec![], rows: vec![], cards: vec![], seps: vec![], tracks: vec![], hits: vec![], keys: vec![], paras: vec![], page }
    }
}

/// Tastenkürzel: (was es macht, Taste). `mini`/`present` = gewählte Kürzel für Mini- und Präsentationsmodus.
pub fn shortcuts(mini: &str, present: &str) -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = [
        (tr("Pause / Fortsetzen", "Pause / resume"), tr("Leertaste", "Space")),
        (tr("Vollbild", "Full screen"), tr("F11 · Doppelklick", "F11 · Double-click")),
        (tr("Vollbild / Präsentation / Menü verlassen", "Exit full screen / presentation / menu"), "Esc"),
        (tr("Größer / kleiner", "Bigger / smaller"), tr("Strg + Mausrad", "Ctrl + Wheel")),
        (tr("An Bildschirm anpassen", "Fit to screen"), tr("Strg + F", "Ctrl + F")),
        (tr("Fenstergröße zurücksetzen", "Reset window size"), tr("Strg + 0", "Ctrl + 0")),
        (tr("Einstellungen", "Settings"), tr("Strg + ,", "Ctrl + ,")),
        (tr("Lautstärke", "Volume"), tr("Mausrad auf 🔊", "Wheel on 🔊")),
        (tr("Ton an / aus", "Mute / unmute"), "M"),
    ]
    .into_iter()
    .map(|(a, b)| (a, b.to_string()))
    .collect();
    v.insert(6, (tr("Mini-Modus an / aus", "Mini mode on / off"), mini.to_string()));
    v.insert(7, (tr("Mini-Modus verlassen", "Exit mini mode"), tr("Doppelklick", "Double-click").to_string()));
    v.insert(8, (tr("Präsentationsmodus an / aus", "Presentation mode on / off"), present.to_string()));
    v.push((tr("Leistungsanzeige an / aus", "Performance overlay on / off"), tr("Strg + I", "Ctrl + I").to_string()));
    v.push((tr("Immer im Vordergrund an / aus", "Always on top on / off"), tr("Strg + T", "Ctrl + T").to_string()));
    v
}

impl Layout {
    fn menu_area(&self) -> D2D_RECT_F {
        if self.fullscreen || self.mini {
            rect(0.0, 0.0, self.w, self.h)
        } else {
            let p = self.phone_box();
            let i = self.phone_w * 0.07;
            rect(p.left + i, p.top + i, p.right - i, p.bottom - i)
        }
    }

    /// Seite „Tastenkürzel“
    fn keys_geo(&self) -> MenuGeo {
        let area = self.menu_area();
        let (aw, ah) = (area.right - area.left, area.bottom - area.top);
        let list = shortcuts("", "");
        let row = 44.0;
        // etwas breiter als eine Einstellungs-Spalte, damit lange Namen neben die Tasten passen
        let (w, h) = (MENU_PAD * 2.0 + KEYS_W, MENU_PAD * 2.0 + MENU_HEAD + 8.0 + row * list.len() as f32);
        let u = self.scale.min(aw / w).min(ah / h).max(0.3);
        let (cx, cy) = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
        let panel = rect(cx - w * u / 2.0, cy - h * u / 2.0, cx + w * u / 2.0, cy + h * u / 2.0);
        let pad = MENU_PAD * u;
        let mut g = MenuGeo::new(panel, u, 1);
        let cb = 28.0 * u;
        let head_cy = panel.top + pad + 16.0 * u;
        g.hits.push((MenuHit::Close, rect(panel.right - pad - cb, head_cy - cb / 2.0, panel.right - pad, head_cy + cb / 2.0)));
        g.hits.push((MenuHit::Back, rect(panel.left + pad - 4.0 * u, head_cy - 16.0 * u, panel.right - pad - cb - 8.0 * u, head_cy + 16.0 * u)));
        let (l, r) = (panel.left + pad, panel.right - pad);
        let (cl, cr) = (l + ROW_IN * u, r - ROW_IN * u);
        let top = panel.top + pad + (MENU_HEAD + 8.0) * u;
        let mut y = top;
        for (i, (what, _)) in list.iter().enumerate() {
            if i > 0 {
                g.seps.push((y, cl, r));
            }
            g.rows.push((what, rect(cl, y, cr - 158.0 * u, y + row * u)));
            g.keys.push((String::new(), rect(cr - 150.0 * u, y + 10.0 * u, cr, y + (row - 10.0) * u)));
            y += row * u;
        }
        g.cards.push(rect(l, top, r, y));
        g
    }

    /// Einrichtungshilfe (Erststart): ein Schritt je Seite, unten Zurück / Weiter
    fn setup_geo(&self) -> MenuGeo {
        let area = self.menu_area();
        let (aw, ah) = (area.right - area.left, area.bottom - area.top);
        let (w, h) = (MENU_PAD * 2.0 + COL_W, MENU_PAD * 2.0 + MENU_HEAD + 330.0);
        let u = self.scale.min(aw / w).min(ah / h).max(0.3);
        let (cx, cy) = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
        let panel = rect(cx - w * u / 2.0, cy - h * u / 2.0, cx + w * u / 2.0, cy + h * u / 2.0);
        let pad = MENU_PAD * u;
        let mut g = MenuGeo::new(panel, u, 2);
        let cb = 28.0 * u;
        let head_cy = panel.top + pad + 16.0 * u;
        g.hits.push((MenuHit::Close, rect(panel.right - pad - cb, head_cy - cb / 2.0, panel.right - pad, head_cy + cb / 2.0)));
        let (l, r) = (panel.left + pad, panel.right - pad);
        let top = panel.top + pad + MENU_HEAD * u;
        // Schritt-Karte: Nummer + Überschrift, Text, Status, Knopf
        let card_b = top + 252.0 * u;
        g.cards.push(rect(l, top, r, card_b));
        let (cl, cr) = (l + ROW_IN * u, r - ROW_IN * u);
        g.rows.push(("", rect(cl, top + 10.0 * u, cr, top + 40.0 * u)));
        g.paras.push((String::new(), rect(cl, top + 46.0 * u, cr, top + 150.0 * u), 0));
        g.paras.push((String::new(), rect(cl, top + 154.0 * u, cr, top + 196.0 * u), 0));
        if self.menu_step < 2 {
            g.hits.push((MenuHit::SetupAction, rect(l, top + 204.0 * u, r, card_b)));
        }
        // Fortschritt (Punkte) und Knöpfe unten
        let by = card_b + 22.0 * u;
        g.tracks.push((255, rect(cx - 30.0 * u, by - 4.0 * u, cx + 30.0 * u, by + 4.0 * u)));
        let bt = by + 20.0 * u;
        let bh = 38.0 * u;
        if self.menu_step > 0 {
            g.hits.push((MenuHit::SetupBack, rect(l, bt, l + 110.0 * u, bt + bh)));
        }
        g.hits.push((MenuHit::SetupNext, rect(r - 150.0 * u, bt, r, bt + bh)));
        g
    }

    fn menu_geo(&self) -> MenuGeo {
        if self.menu_page == 1 {
            return self.keys_geo();
        }
        if self.menu_page == 2 {
            return self.setup_geo();
        }
        let blocks = &MENU_BLOCKS[..MENU_BLOCKS.len() - 1]; // letzter Eintrag nur Platzhalter
        let area = self.menu_area();
        let (aw, ah) = (area.right - area.left, area.bottom - area.top);
        let colh = |bs: &[Block]| bs.iter().map(|b| b.height()).sum::<f32>();
        // eine Spalte (hochkant) oder zwei Spalten (quer) – was größer dargestellt werden kann.
        // Die zweite Spalte beginnt an der Abschnitts-Überschrift, bei der beide Spalten am ausgeglichensten sind.
        let one = (MENU_PAD * 2.0 + COL_W, MENU_PAD * 2.0 + MENU_HEAD + colh(blocks));
        let split = (1..blocks.len())
            .filter(|&i| matches!(blocks[i], Block::Header(_)))
            .min_by(|&a, &b| {
                let ha = colh(&blocks[..a]).max(colh(&blocks[a..]));
                let hb = colh(&blocks[..b]).max(colh(&blocks[b..]));
                ha.total_cmp(&hb)
            })
            .unwrap_or(blocks.len() / 2);
        let (c1, c2) = blocks.split_at(split);
        let two = (MENU_PAD * 3.0 + COL_W * 2.0, MENU_PAD * 2.0 + MENU_HEAD + colh(c1).max(colh(c2)));
        let fit = |(w, h): (f32, f32)| self.scale.min(aw / w).min(ah / h).max(0.3);
        let (cols, (w, h), u) = if fit(two) > fit(one) * 1.05 { (2, two, fit(two)) } else { (1, one, fit(one)) };
        let (cx, cy) = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
        let panel = rect(cx - w * u / 2.0, cy - h * u / 2.0, cx + w * u / 2.0, cy + h * u / 2.0);

        let pad = MENU_PAD * u;
        let mut g = MenuGeo::new(panel, u, 0);
        let cb = 28.0 * u;
        let head_cy = panel.top + pad + 16.0 * u;
        g.hits.push((MenuHit::Close, rect(panel.right - pad - cb, head_cy - cb / 2.0, panel.right - pad, head_cy + cb / 2.0)));
        let columns: Vec<&[Block]> = if cols == 2 { vec![c1, c2] } else { vec![blocks] };
        for (ci, col) in columns.into_iter().enumerate() {
            let l = panel.left + pad + ci as f32 * (COL_W * u + pad);
            let r = l + COL_W * u;
            let (cl, cr) = (l + ROW_IN * u, r - ROW_IN * u);
            let mut y = panel.top + pad + MENU_HEAD * u;
            let mut card: Option<f32> = None;
            for b in col {
                let bh = b.height() * u;
                let in_card = !matches!(b, Block::Header(_) | Block::File);
                match (in_card, card) {
                    (true, None) => card = Some(y),
                    (true, Some(_)) => g.seps.push((y, cl, r)),
                    (false, Some(top)) => {
                        g.cards.push(rect(l, top, r, y));
                        card = None;
                    }
                    _ => {}
                }
                match *b {
                    Block::Header(t) => g.headers.push((header_text(t), rect(cl, y + 10.0 * u, cr, y + 26.0 * u))),
                    Block::Name => {
                        g.rows.push((tr("Name", "Name"), rect(cl, y, cr, y + bh)));
                        g.hits.push((MenuHit::Name, rect(l, y, r, y + bh)));
                    }
                    Block::Colors => {
                        g.rows.push((tr("Gehäusefarbe", "Case color"), rect(cl, y + 6.0 * u, cr, y + 32.0 * u)));
                        match self.shape.model {
                            Some(m) => {
                                let d = 26.0 * u;
                                let n = m.farben.len().max(1) as f32;
                                let gap = ((cr - cl - n * d) / (n - 1.0).max(1.0)).min(12.0 * u);
                                for j in 0..m.farben.len() {
                                    let x = cl + j as f32 * (d + gap);
                                    g.hits.push((MenuHit::Color(j as u8), rect(x, y + 40.0 * u, x + d, y + 40.0 * u + d)));
                                }
                            }
                            None => g.headers.push((NO_MODEL_TEXT(), rect(cl, y + 40.0 * u, cr, y + 66.0 * u))),
                        }
                    }
                    Block::Seg(i) => {
                        let (name, opts) = menu_rows()[i as usize];
                        g.rows.push((name, rect(cl, y + 8.0 * u, cr, y + 30.0 * u)));
                        let track = rect(cl, y + 36.0 * u, cr, y + 64.0 * u);
                        g.tracks.push((i, track));
                        let n = opts.len() as f32;
                        let inset = 2.0 * u;
                        let bw = (track.right - track.left - 2.0 * inset) / n;
                        for j in 0..opts.len() {
                            let x = track.left + inset + j as f32 * bw;
                            g.hits.push((MenuHit::Choice(i, j as u8), rect(x, track.top + inset, x + bw, track.bottom - inset)));
                        }
                    }
                    Block::Toggle(i) => {
                        g.rows.push((toggle_info(i).0, rect(cl, y, cr - 56.0 * u, y + bh)));
                        g.hits.push((MenuHit::Toggle(i), rect(l, y, r, y + bh)));
                    }
                    Block::Pair => g.hits.push((MenuHit::PairAndroid, rect(l, y, r, y + bh))),
                    Block::ResetSize => g.hits.push((MenuHit::ResetSize, rect(l, y, r, y + bh))),
                    Block::FitScreen => g.hits.push((MenuHit::FitScreen, rect(l, y, r, y + bh))),
                    Block::Shortcuts => {
                        g.rows.push((tr("Tastenkürzel", "Keyboard shortcuts"), rect(cl, y, cr, y + bh)));
                        g.hits.push((MenuHit::Shortcuts, rect(l, y, r, y + bh)));
                    }
                    Block::Forget => g.hits.push((MenuHit::Forget, rect(l, y, r, y + bh))),
                    Block::MiniKey => {
                        g.rows.push((tr("Mini-Modus", "Mini mode"), rect(cl, y, cr, y + bh)));
                        g.hits.push((MenuHit::MiniKey, rect(l, y, r, y + bh)));
                    }
                    Block::Present => {
                        // links: starten/beenden (blau wie andere Aktionen), rechts: Kürzel ändern
                        let split = l + PRESENT_SPLIT * u;
                        g.hits.push((MenuHit::PresentStart, rect(l, y, split, y + bh)));
                        g.hits.push((MenuHit::PresentKey, rect(split, y, r, y + bh)));
                    }
                    Block::Setup => g.hits.push((MenuHit::Setup, rect(l, y, r, y + bh))),
                    Block::Report => g.hits.push((MenuHit::Report, rect(l, y, r, y + bh))),
                    Block::File => g.hits.push((MenuHit::OpenFile, rect(l, y + 10.0 * u, r, y + 30.0 * u))),
                }
                y += bh;
            }
            if let Some(top) = card {
                g.cards.push(rect(l, top, r, y));
            }
        }
        g
    }

    /// Rechteck des Menüs und Maßstab (Pixel pro DIP)
    pub fn menu_panel(&self) -> (D2D_RECT_F, f32) {
        let g = self.menu_geo();
        (g.panel, g.u)
    }

    pub fn menu_items(&self) -> Vec<(MenuHit, D2D_RECT_F)> {
        self.menu_geo().hits
    }

    pub fn menu_at(&self, x: f32, y: f32) -> Option<MenuHit> {
        self.menu_items().into_iter().find(|(_, r)| inside(r, x, y)).map(|(h, _)| h)
    }
}

thread_local! {
    static MENU_FONTS: RefCell<Vec<(i32, bool, IDWriteTextFormat)>> = const { RefCell::new(Vec::new()) };
}

/// Notch: oben bündig mit kleinen nach außen gewölbten Übergängen, unten abgerundet
unsafe fn draw_notch(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, cx: f32, top: f32, w: f32, h: f32) -> Result<()> {
    let geo = dc.GetFactory()?.CreatePathGeometry()?;
    let sink = geo.Open()?;
    let (x0, x1) = (cx - w / 2.0, cx + w / 2.0);
    let r = h * 0.55; // Rundung unten
    let e = h * 0.22; // Übergang oben
    let arc = |x: f32, y: f32, rad: f32, dir: D2D1_SWEEP_DIRECTION| D2D1_ARC_SEGMENT {
        point: pt(x, y),
        size: D2D_SIZE_F { width: rad, height: rad },
        rotationAngle: 0.0,
        sweepDirection: dir,
        arcSize: D2D1_ARC_SIZE_SMALL,
    };
    sink.BeginFigure(pt(x0 - e, top - 1.0), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLine(pt(x0 - e, top));
    sink.AddArc(&arc(x0, top + e, e, D2D1_SWEEP_DIRECTION_CLOCKWISE));
    sink.AddLine(pt(x0, top + h - r));
    sink.AddArc(&arc(x0 + r, top + h, r, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE));
    sink.AddLine(pt(x1 - r, top + h));
    sink.AddArc(&arc(x1, top + h - r, r, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE));
    sink.AddLine(pt(x1, top + e));
    sink.AddArc(&arc(x1 + e, top, e, D2D1_SWEEP_DIRECTION_CLOCKWISE));
    sink.AddLine(pt(x1 + e, top - 1.0));
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    dc.FillGeometry(&geo, brush, None);
    Ok(())
}

/// Linksbündige (oder zentrierte) Schrift fürs Menü, zwischengespeichert
unsafe fn menu_font(dw: &IDWriteFactory, size: f32, bold: bool, center: bool) -> Result<IDWriteTextFormat> {
    let key = (size * 10.0) as i32 * 2 + center as i32 + (lang() as i32) * 1_000_000;
    if let Some(f) = MENU_FONTS.with(|m| m.borrow().iter().find(|(k, b, _)| *k == key && *b == bold).map(|x| x.2.clone())) {
        return Ok(f);
    }
    let f = dw.CreateTextFormat(
        &family(dw, size >= 19.0),
        None,
        if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        &locale_h(),
    )?;
    f.SetTextAlignment(if center { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING })?;
    f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    MENU_FONTS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 16 {
            m.clear();
        }
        m.push((key, bold, f.clone()));
    });
    Ok(f)
}

/// Text zentriert in `r` zeichnen; zu lange Wörter oder Zeilen verkleinern die Schrift,
/// damit nichts über den Rand (Handy-Bildschirm) hinausragt.
unsafe fn fit_text(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, f: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, b: &ID2D1SolidColorBrush) -> Result<()> {
    if s.is_empty() {
        return Ok(());
    }
    let t: Vec<u16> = s.encode_utf16().collect();
    let (w, h) = ((r.right - r.left).max(1.0), (r.bottom - r.top).max(1.0));
    let lay = dw.CreateTextLayout(&t, f, w, h)?;
    let range = DWRITE_TEXT_RANGE { startPosition: 0, length: t.len() as u32 };
    let mut size = f.GetFontSize();
    let min = size * 0.4;
    loop {
        let mut m = DWRITE_TEXT_METRICS::default();
        lay.GetMetrics(&mut m)?;
        if (m.width.max(m.widthIncludingTrailingWhitespace) <= w + 0.5 && m.height <= h + 0.5) || size <= min {
            break;
        }
        size *= 0.92;
        lay.SetFontSize(size, range)?;
    }
    dc.DrawTextLayout(pt(r.left, r.top), &lay, b, D2D1_DRAW_TEXT_OPTIONS_CLIP);
    Ok(())
}

unsafe fn text(dc: &ID2D1DeviceContext, f: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, b: &ID2D1SolidColorBrush) {
    if s.is_empty() {
        return;
    }
    let t: Vec<u16> = s.encode_utf16().collect();
    dc.DrawText(&t, f, &r, b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
}

/// Breite eines einzeiligen Textes in dieser Schrift
unsafe fn text_width(dw: &IDWriteFactory, f: &IDWriteTextFormat, s: &str) -> Result<f32> {
    let t: Vec<u16> = s.encode_utf16().collect();
    let lay = dw.CreateTextLayout(&t, f, 100_000.0, 100.0)?;
    let mut m = DWRITE_TEXT_METRICS::default();
    lay.GetMetrics(&mut m)?;
    Ok(m.widthIncludingTrailingWhitespace)
}

/// Beschriftung links in der Zeile „Präsentationsmodus“ und ihre Breite. Passt der lange Text nicht in die linke
/// Hälfte (große Schrift, andere Sprache), kommt die kurze Form.
unsafe fn present_label(dw: &IDWriteFactory, f: &IDWriteTextFormat, on: bool, u: f32) -> Result<(&'static str, f32)> {
    let (long, short) = if on {
        (tr("Präsentation beenden", "Exit presentation"), tr("Präs. beenden", "Exit pres."))
    } else {
        (tr("Präsentationsmodus", "Presentation mode"), tr("Präsentation", "Presentation"))
    };
    let max = (PRESENT_SPLIT - ROW_IN - 4.0) * u;
    let w = text_width(dw, f, long)?;
    if w <= max {
        return Ok((long, w));
    }
    Ok((short, text_width(dw, f, short)?))
}

unsafe fn draw_menu(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, brush: &ID2D1SolidColorBrush, l: &Layout, m: &MenuState, fx: &Fx) -> Result<()> {
    let geo = l.menu_geo();
    let (p, u) = (geo.panel, geo.u);
    // Öffnen/Schließen: wächst federnd aus 92 % und gleitet leicht nach oben (wie ein iOS-Blatt)
    let t = fx.menu;
    let (pcx, pcy) = ((p.left + p.right) / 2.0, (p.top + p.bottom) / 2.0);
    let k = 0.92 + 0.08 * t;
    let mut tf = Matrix3x2::scale_around(k, k, pt(pcx, pcy));
    tf.M32 += (1.0 - t) * 14.0 * u;
    dc.SetTransform(&tf);
    push_fade(dc, t);
    let r = draw_menu_inner(dc, dw, brush, l, m, fx, &geo);
    dc.PopLayer();
    dc.SetTransform(&Matrix3x2::identity());
    r
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_menu_inner(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    brush: &ID2D1SolidColorBrush,
    l: &Layout,
    m: &MenuState,
    fx: &Fx,
    geo: &MenuGeo,
) -> Result<()> {
    let (p, u) = (geo.panel, geo.u);
    let pad = MENU_PAD * u;
    const BLUE: u32 = 0x0a84ff; // Systemblau von Apple (dunkles Design) für Aktionen, Links, Zurück-Pfeil
    const RED: u32 = 0xff453a;
    const GREEN: u32 = 0x30d158;

    // Schatten + Glas-Karte (das Bild dahinter ist schon weichgezeichnet)
    brush.SetColor(&color(0.0, 0.0, 0.0, 0.22));
    dc.FillRoundedRectangle(&rrect(p.left - 5.0 * u, p.top - 3.0 * u, p.right + 5.0 * u, p.bottom + 8.0 * u, 28.0 * u), brush);
    // fast deckend (wie das dicke Material bei iOS), damit nichts vom Handy-Bildschirm durchscheint
    brush.SetColor(&color(0.11, 0.11, 0.13, 1.0));
    dc.FillRoundedRectangle(&rrect(p.left, p.top, p.right, p.bottom, 24.0 * u), brush);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.16));
    dc.DrawRoundedRectangle(&rrect(p.left + 0.5, p.top + 0.5, p.right - 0.5, p.bottom - 0.5, 24.0 * u), brush, 1.0, None);

    let title = menu_font(dw, 22.0 * u, true, false)?;
    let header = menu_font(dw, 11.5 * u, false, false)?;
    let body = menu_font(dw, 14.0 * u, false, false)?;
    let seg = menu_font(dw, 12.5 * u, false, true)?;
    let seg_on = menu_font(dw, 12.5 * u, true, true)?;
    let small = menu_font(dw, 11.5 * u, false, true)?;

    let head_cy = p.top + pad + 16.0 * u;
    brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
    if geo.page == 0 || geo.page == 2 {
        let t = if geo.page == 0 { tr("Einstellungen", "Settings") } else { tr("Einrichtung", "Setup") };
        text(dc, &title, t, rect(p.left + pad + 2.0 * u, head_cy - 16.0 * u, p.right - pad - 36.0 * u, head_cy + 16.0 * u), brush);
    }
    // Tastenkürzel: Tasten als kleine graue Kapseln rechts
    if !geo.keys.is_empty() {
        let kf = menu_font(dw, 12.5 * u, true, true)?;
        let list = shortcuts(&m.mini_key, &m.present_key);
        for ((_, k), (_, r)) in list.iter().zip(geo.keys.iter()) {
            let w16: Vec<u16> = k.encode_utf16().collect();
            let lay = dw.CreateTextLayout(&w16, &kf, 1000.0, 100.0)?;
            let mut mt = DWRITE_TEXT_METRICS::default();
            lay.GetMetrics(&mut mt)?;
            let kw = (mt.widthIncludingTrailingWhitespace + 18.0 * u).min(r.right - r.left);
            let kr = rect(r.right - kw, r.top, r.right, r.bottom);
            brush.SetColor(&color(0.46, 0.46, 0.5, 0.3));
            dc.FillRoundedRectangle(&rrect(kr.left, kr.top, kr.right, kr.bottom, 7.0 * u), brush);
            brush.SetColor(&color(1.0, 1.0, 1.0, 0.92));
            text(dc, &kf, k, kr, brush);
        }
    }

    // Karten
    for c in &geo.cards {
        brush.SetColor(&color(1.0, 1.0, 1.0, 0.075));
        dc.FillRoundedRectangle(&rrect(c.left, c.top, c.right, c.bottom, 12.0 * u), brush);
    }
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.10));
    for &(y, x0, x1) in &geo.seps {
        dc.FillRectangle(&rect(x0, y - 0.5, x1, y + 0.5), brush);
    }
    // Überschriften (grau, Großbuchstaben wie bei iOS) und Zeilentexte
    brush.SetColor(&color(0.92, 0.92, 0.96, 0.55));
    for (t, r) in &geo.headers {
        let up = if *t == NO_MODEL_TEXT() { t.to_string() } else { t.to_uppercase() };
        text(dc, &header, &up, *r, brush);
    }
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.95));
    for (t, r) in &geo.rows {
        text(dc, &body, t, *r, brush);
    }
    if geo.page == 2 {
        draw_setup_texts(dc, dw, brush, m, geo)?;
    }
    // Segment-Hintergründe und der gleitende Schieber
    for &(i, t) in &geo.tracks {
        if i == 255 {
            // Einrichtungshilfe: Fortschritt als Punkte
            let n = SETUP_STEPS as usize;
            let d = 7.0 * u;
            let gap = 10.0 * u;
            let x0 = (t.left + t.right) / 2.0 - (n as f32 * d + (n - 1) as f32 * gap) / 2.0;
            let yc = (t.top + t.bottom) / 2.0;
            for k in 0..n {
                let on = k == m.step as usize;
                brush.SetColor(&if on { color(1.0, 1.0, 1.0, 0.95) } else { color(1.0, 1.0, 1.0, 0.28) });
                let x = x0 + k as f32 * (d + gap) + d / 2.0;
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(x, yc), radiusX: d / 2.0, radiusY: d / 2.0 }, brush);
            }
            continue;
        }
        brush.SetColor(&color(0.46, 0.46, 0.5, 0.24));
        dc.FillRoundedRectangle(&rrect(t.left, t.top, t.right, t.bottom, 9.0 * u), brush);
        let n = menu_rows()[i as usize].1.len() as f32;
        let inset = 2.0 * u;
        let bw = (t.right - t.left - 2.0 * inset) / n;
        let pos = fx.seg[i as usize].clamp(-0.1, n - 0.9);
        if m.chosen[i as usize] != 255 {
            let x = t.left + inset + pos * bw;
            let (y0, y1) = (t.top + inset, t.bottom - inset);
            brush.SetColor(&color(0.0, 0.0, 0.0, 0.18));
            dc.FillRoundedRectangle(&rrect(x, y0 + 1.0 * u, x + bw, y1 + 1.0 * u, 7.0 * u), brush);
            brush.SetColor(&color(0.39, 0.39, 0.42, 1.0));
            dc.FillRoundedRectangle(&rrect(x, y0, x + bw, y1, 7.0 * u), brush);
        }
    }

    for &(hit, r) in &geo.hits {
        let hov = m.hovered == Some(hit);
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        match hit {
            MenuHit::Close => {
                // runder grauer Knopf mit „xmark“ wie bei iOS-Blättern
                let rad = (r.right - r.left) / 2.0;
                brush.SetColor(&color(0.46, 0.46, 0.5, if hov { 0.42 } else { 0.28 }));
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: rad, radiusY: rad }, brush);
                brush.SetColor(&color(1.0, 1.0, 1.0, 0.75));
                let k = 4.2 * u;
                line(dc, brush, cx - k, cy - k, cx + k, cy + k, 2.0 * u);
                line(dc, brush, cx + k, cy - k, cx - k, cy + k, 2.0 * u);
            }
            MenuHit::Name => {
                if hov && !m.editing {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.04));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                let right = menu_font(dw, 14.0 * u, false, false)?;
                right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                let vr = rect(r.left + 80.0 * u, r.top, r.right - ROW_IN * u, r.bottom);
                if m.editing {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
                    text(dc, &right, &format!("{}|", m.name), vr, brush);
                } else {
                    brush.SetColor(&color(0.92, 0.92, 0.96, 0.6));
                    text(dc, &right, &format!("{}  ›", m.name), vr, brush);
                }
                right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            }
            MenuHit::Choice(i, j) => {
                let on = m.chosen[i as usize] == j;
                // wie nah der Schieber gerade ist (für weiches Umfärben der Schrift)
                let near = (1.0 - (fx.seg[i as usize] - j as f32).abs()).clamp(0.0, 1.0);
                if hov && !on {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.06 * (1.0 - near)));
                    dc.FillRoundedRectangle(&rrect(r.left, r.top, r.right, r.bottom, 7.0 * u), brush);
                }
                brush.SetColor(&color(1.0, 1.0, 1.0, 0.8 + 0.2 * near));
                text(dc, if on { &seg_on } else { &seg }, menu_rows()[i as usize].1[j as usize], r, brush);
            }
            MenuHit::Toggle(i) => {
                if hov {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.04));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                // 0 = aus, 1 = an; gleitet federnd (Wert aus der Animation)
                let raw = fx.seg[i as usize];
                let f = if toggle_info(i).1 { 1.0 - raw } else { raw };
                let c = f.clamp(0.0, 1.0);
                let (tw, th) = (46.0 * u, 28.0 * u);
                let t = rect(r.right - ROW_IN * u - tw, cy - th / 2.0, r.right - ROW_IN * u, cy + th / 2.0);
                let g = hex(GREEN, 1.0);
                brush.SetColor(&color(lerp(0.47, g.r, c), lerp(0.47, g.g, c), lerp(0.5, g.b, c), lerp(0.36, 1.0, c)));
                dc.FillRoundedRectangle(&rrect(t.left, t.top, t.right, t.bottom, th / 2.0), brush);
                let kr = th / 2.0 - 2.0 * u;
                let kx = lerp(t.left + th / 2.0, t.right - th / 2.0, f.clamp(-0.06, 1.06));
                brush.SetColor(&color(0.0, 0.0, 0.0, 0.15));
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(kx, cy + 1.0 * u), radiusX: kr, radiusY: kr }, brush);
                brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(kx, cy), radiusX: kr, radiusY: kr }, brush);
            }
            MenuHit::Color(j) => {
                let Some(f) = l.shape.model.and_then(|m| m.farben.get(j as usize)) else { continue };
                let on = l.shape.color.is_some_and(|c| c == *f);
                let rad = (r.right - r.left) / 2.0;
                if on || hov {
                    brush.SetColor(&if on { color(1.0, 1.0, 1.0, 0.9) } else { color(1.0, 1.0, 1.0, 0.35) });
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: rad, radiusY: rad }, brush, 2.0 * u, None);
                }
                brush.SetColor(&hex(f.rand, 1.0));
                let ir = rad - 4.0 * u;
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: ir, radiusY: ir }, brush);
                brush.SetColor(&color(1.0, 1.0, 1.0, 0.22));
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: ir, radiusY: ir }, brush, 1.0, None);
                if on {
                    // Farbname rechts neben „Gehäusefarbe“
                    let right = menu_font(dw, 14.0 * u, false, false)?;
                    right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                    brush.SetColor(&color(0.92, 0.92, 0.96, 0.6));
                    if let Some((_, lr)) = geo.rows.get(1) {
                        text(dc, &right, f.name, *lr, brush);
                    }
                    right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
                }
            }
            MenuHit::Back => {
                // „‹ Tastenkürzel“: blauer Pfeil zurück, Titel daneben
                let k = 7.0 * u;
                brush.SetColor(&hex(BLUE, if hov { 0.75 } else { 1.0 }));
                let x = r.left + 10.0 * u;
                line(dc, brush, x + k * 0.6, cy - k, x - k * 0.4, cy, 2.4 * u);
                line(dc, brush, x - k * 0.4, cy, x + k * 0.6, cy + k, 2.4 * u);
                brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
                text(dc, &title, tr("Tastenkürzel", "Shortcuts"), rect(x + 14.0 * u, r.top, r.right, r.bottom), brush);
            }
            MenuHit::Shortcuts => {
                if hov {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                // Pfeil nach rechts wie bei iOS-Navigationszeilen
                brush.SetColor(&color(0.92, 0.92, 0.96, 0.4));
                let x = r.right - ROW_IN * u - 4.0 * u;
                let k = 5.0 * u;
                line(dc, brush, x - k * 0.6, cy - k, x + k * 0.4, cy, 2.0 * u);
                line(dc, brush, x + k * 0.4, cy, x - k * 0.6, cy + k, 2.0 * u);
            }
            MenuHit::ResetSize | MenuHit::FitScreen => {
                if hov {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                brush.SetColor(&hex(BLUE, 1.0));
                let t = if hit == MenuHit::FitScreen {
                    tr("An Bildschirm anpassen", "Fit to screen")
                } else {
                    tr("Fenstergröße zurücksetzen", "Reset window size")
                };
                text(dc, &body, t, rect(r.left + ROW_IN * u, r.top, r.right - ROW_IN * u, r.bottom), brush);
            }
            MenuHit::PairAndroid | MenuHit::Forget => {
                if hov {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                let (t, c) = if hit == MenuHit::Forget { (tr("Gekoppelte iPhones vergessen", "Forget paired iPhones"), RED) } else { (tr("Android kabellos koppeln …", "Pair Android wirelessly …"), BLUE) };
                brush.SetColor(&hex(c, 1.0));
                text(dc, &body, t, rect(r.left + ROW_IN * u, r.top, r.right - ROW_IN * u, r.bottom), brush);
            }
            MenuHit::MiniKey => {
                if hov && !m.capture {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                let right = menu_font(dw, 14.0 * u, false, false)?;
                right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                let vr = rect(r.left + 110.0 * u, r.top, r.right - ROW_IN * u, r.bottom);
                if m.capture && !m.capture_present {
                    brush.SetColor(&hex(BLUE, 1.0));
                    text(dc, &right, tr("Tasten drücken …", "Press keys …"), vr, brush);
                } else {
                    brush.SetColor(&color(0.92, 0.92, 0.96, 0.6));
                    text(dc, &right, &format!("{}  ›", m.mini_key), vr, brush);
                }
                right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            }
            MenuHit::PresentStart => {
                if hov {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                brush.SetColor(&hex(BLUE, 1.0));
                let (t, _) = present_label(dw, &body, l.present, u)?;
                text(dc, &body, t, rect(r.left + ROW_IN * u, r.top, r.right, r.bottom), brush);
            }
            MenuHit::PresentKey => {
                let capturing = m.capture && m.capture_present;
                if hov && !capturing {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                let right = menu_font(dw, 14.0 * u, false, false)?;
                right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                // rechts neben der tatsächlichen Beschriftung links (darf für lange Kürzel etwas in die linke
                // Hälfte ragen, überdeckt die Beschriftung aber nie)
                let (_, label_w) = present_label(dw, &body, l.present, u)?;
                let min_left = r.left - PRESENT_SPLIT * u + ROW_IN * u + label_w + 12.0 * u;
                let vr = rect(min_left.min(r.right - ROW_IN * u), r.top, r.right - ROW_IN * u, r.bottom);
                let avail = vr.right - vr.left;
                if capturing {
                    brush.SetColor(&hex(BLUE, 1.0));
                    text(dc, &right, tr("Tasten drücken …", "Press keys …"), vr, brush);
                } else {
                    // zu lang: erst ohne Pfeil, dann ohne Leerzeichen um „+“; passt auch das nicht, wird es abgeschnitten
                    let full = format!("{}  ›", m.present_key);
                    let compact = m.present_key.replace(" + ", "+");
                    let mut t = compact.as_str();
                    for c in [full.as_str(), m.present_key.as_str()] {
                        if text_width(dw, &right, c)? <= avail {
                            t = c;
                            break;
                        }
                    }
                    if text_width(dw, &right, t)? > avail {
                        // Anfang des Kürzels zeigen (Ende abgeschnitten) statt in die Beschriftung zu laufen
                        right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
                    }
                    brush.SetColor(&color(0.92, 0.92, 0.96, 0.6));
                    text(dc, &right, t, vr, brush);
                }
                right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            }
            MenuHit::Setup | MenuHit::Report => {
                if hov {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                brush.SetColor(&hex(BLUE, 1.0));
                let t = if hit == MenuHit::Setup {
                    tr("Einrichtungshilfe anzeigen", "Show setup guide")
                } else {
                    tr("Fehlerbericht erstellen …", "Create error report …")
                };
                text(dc, &body, t, rect(r.left + ROW_IN * u, r.top, r.right - ROW_IN * u, r.bottom), brush);
            }
            MenuHit::SetupAction => {
                if hov {
                    brush.SetColor(&color(1.0, 1.0, 1.0, 0.05));
                    dc.FillRectangle(&rect(r.left, r.top + 0.5, r.right, r.bottom - 0.5), brush);
                }
                brush.SetColor(&color(1.0, 1.0, 1.0, 0.10));
                dc.FillRectangle(&rect(r.left + ROW_IN * u, r.top, r.right, r.top + 1.0), brush);
                brush.SetColor(&hex(BLUE, 1.0));
                let t = if m.step == 0 {
                    tr("Netzwerkeinstellungen öffnen", "Open network settings")
                } else {
                    tr("Firewall-Einstellungen öffnen", "Open firewall settings")
                };
                text(dc, &body, t, rect(r.left + ROW_IN * u, r.top, r.right - ROW_IN * u, r.bottom), brush);
            }
            MenuHit::SetupBack => {
                brush.SetColor(&hex(BLUE, if hov { 0.75 } else { 1.0 }));
                let c = menu_font(dw, 15.0 * u, false, false)?;
                text(dc, &c, tr("‹ Zurück", "‹ Back"), rect(r.left + 4.0 * u, r.top, r.right, r.bottom), brush);
            }
            MenuHit::SetupNext => {
                // gefüllter blauer Knopf wie bei iOS
                let rr = (r.bottom - r.top) / 2.0;
                brush.SetColor(&hex(BLUE, if hov { 0.85 } else { 1.0 }));
                dc.FillRoundedRectangle(&rrect(r.left, r.top, r.right, r.bottom, rr), brush);
                brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
                let c = menu_font(dw, 15.0 * u, true, true)?;
                let t = if m.step + 1 >= SETUP_STEPS { tr("Fertig", "Done") } else { tr("Weiter", "Next") };
                text(dc, &c, t, r, brush);
            }
            MenuHit::OpenFile => {
                brush.SetColor(&color(0.92, 0.92, 0.96, if hov { 0.85 } else { 0.45 }));
                let t = if m.note.is_empty() { tr("Einstellungsdatei öffnen", "Open settings file") } else { m.note.as_str() };
                text(dc, &small, t, r, brush);
            }
        }
    }
    Ok(())
}

/// Einrichtungshilfe: Überschrift, Erklärung und Prüfergebnis des aktuellen Schritts
unsafe fn draw_setup_texts(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, brush: &ID2D1SolidColorBrush, m: &MenuState, geo: &MenuGeo) -> Result<()> {
    let u = geo.u;
    let l = lang();
    let (head, para, status, ok): (String, String, String, Option<bool>) = match m.step {
        0 => (
            tr("1  Netzwerk auf „Privat“", "1  Network set to “Private”").into(),
            tr(
                "Damit das iPhone den PC findet, muss das Netzwerk in Windows auf „Privat“ stehen. Windows-Einstellungen → Netzwerk und Internet → Eigenschaften → Privates Netzwerk.",
                "So the iPhone can find this PC, the network must be set to “Private” in Windows. Windows Settings → Network & internet → Properties → Private network.",
            )
            .into(),
            match m.net_ok {
                Some(true) => tr("✓ Dein Netzwerk steht auf „Privat“", "✓ Your network is set to “Private”").into(),
                Some(false) => match l {
                    Lang::De => format!("! „{}“ steht auf „Öffentlich“", m.net_name),
                    Lang::En => format!("! “{}” is set to “Public”", m.net_name),
                    Lang::Ko => format!("! ‘{}’ 네트워크가 ‘공용’으로 설정되어 있습니다", m.net_name),
                },
                None => tr("Wird geprüft …", "Checking …").into(),
            },
            m.net_ok,
        ),
        1 => (
            tr("2  Firewall erlauben", "2  Allow in the firewall").into(),
            tr(
                "Das Setup gibt SynqX in der Windows-Firewall für private Netzwerke frei. Fragt Windows trotzdem nach, „Zulassen“ wählen.",
                "The installer allows SynqX in the Windows Firewall for private networks. If Windows still asks, choose “Allow”.",
            )
            .into(),
            match m.fw_ok {
                Some(true) => tr("✓ Freigabe ist eingerichtet", "✓ Firewall rule is in place").into(),
                Some(false) => tr("! Freigabe fehlt – SynqX bitte neu installieren", "! Firewall rule missing – please reinstall SynqX").into(),
                None => tr("Wird geprüft …", "Checking …").into(),
            },
            m.fw_ok,
        ),
        _ => (
            tr("3  Am iPhone verbinden", "3  Connect on the iPhone").into(),
            match l {
                Lang::De => format!("Kontrollzentrum öffnen (oben rechts nach unten wischen) → „Bildschirmsynchronisierung“ → „{}“. Beim ersten Mal die PIN eingeben, die hier erscheint.", m.airplay_name),
                Lang::En => format!("Open Control Center (swipe down from the top right) → “Screen Mirroring” → “{}”. The first time, enter the PIN shown here.", m.airplay_name),
                Lang::Ko => format!("제어 센터를 여세요 (오른쪽 위에서 아래로 쓸어내리기) → ‘화면 미러링’ → ‘{}’. 처음에는 여기 표시된 PIN을 입력하세요.", m.airplay_name),
            },
            tr("Android: Handy per USB anstecken oder unter Einstellungen kabellos koppeln.", "Android: plug in via USB or pair wirelessly in Settings.").into(),
            None,
        ),
    };
    if let Some((_, r)) = geo.rows.first() {
        let f = menu_font(dw, 16.0 * u, true, false)?;
        brush.SetColor(&color(1.0, 1.0, 1.0, 1.0));
        text(dc, &f, &head, *r, brush);
    }
    let wrap = |size: f32| -> Result<IDWriteTextFormat> {
        let f = dw.CreateTextFormat(&family(dw, false), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, &locale_h())?;
        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        Ok(f)
    };
    let f = wrap(13.5 * u)?;
    if let Some((_, r, _)) = geo.paras.first() {
        brush.SetColor(&color(0.92, 0.92, 0.96, 0.75));
        fit_text_left(dc, dw, &f, &para, *r, brush)?;
    }
    if let Some((_, r, _)) = geo.paras.get(1) {
        let c = match ok {
            Some(true) => hex(0x30d158, 1.0),
            Some(false) => hex(0xff9f0a, 1.0),
            None => color(0.92, 0.92, 0.96, 0.55),
        };
        brush.SetColor(&c);
        fit_text_left(dc, dw, &f, &status, *r, brush)?;
    }
    Ok(())
}

/// Linksbündiger Fließtext; wird verkleinert, bis er ins Rechteck passt
unsafe fn fit_text_left(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, f: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, b: &ID2D1SolidColorBrush) -> Result<()> {
    let t: Vec<u16> = s.encode_utf16().collect();
    let (w, h) = ((r.right - r.left).max(1.0), (r.bottom - r.top).max(1.0));
    let lay = dw.CreateTextLayout(&t, f, w, h)?;
    let range = DWRITE_TEXT_RANGE { startPosition: 0, length: t.len() as u32 };
    let mut size = f.GetFontSize();
    let min = size * 0.55;
    loop {
        let mut m = DWRITE_TEXT_METRICS::default();
        lay.GetMetrics(&mut m)?;
        if m.height <= h + 0.5 || size <= min {
            break;
        }
        size *= 0.93;
        lay.SetFontSize(size, range)?;
    }
    dc.DrawTextLayout(pt(r.left, r.top), &lay, b, D2D1_DRAW_TEXT_OPTIONS_CLIP);
    Ok(())
}

/// Kurzer Hinweis, was ein Knopf macht (links neben der Leiste)
unsafe fn draw_tooltip(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, brush: &ID2D1SolidColorBrush, l: &Layout, st: &DrawState) -> Result<()> {
    let Some((btn, a)) = st.tooltip else { return Ok(()) };
    let a = a * st.bar_alpha;
    if a < 0.02 {
        return Ok(());
    }
    let Some(r) = l.button_rect(btn) else { return Ok(()) };
    let t = match btn {
        Button::Minimize => tr("Minimieren", "Minimize"),
        Button::Close => tr("Beenden", "Quit"),
        Button::Fullscreen if st.fullscreen_on => tr("Vollbild beenden (Esc)", "Exit full screen (Esc)"),
        Button::Fullscreen => tr("Vollbild (F11)", "Full screen (F11)"),
        Button::Pause if st.paused => tr("Fortsetzen (Leertaste)", "Resume (Space)"),
        Button::Pause => tr("Pause (Leertaste)", "Pause (Space)"),
        Button::Rotate if st.can_rotate => tr("Drehen", "Rotate"),
        Button::Rotate => tr("Drehen (nur bei Fotos/Videos)", "Rotate (photos/videos only)"),
        Button::Volume if st.muted => tr("Ton an · Mausrad: Lautstärke", "Sound on · Mouse wheel: volume"),
        Button::Volume => tr("Ton aus · Mausrad: Lautstärke", "Sound off · Mouse wheel: volume"),
        Button::Settings => tr("Einstellungen", "Settings"),
        Button::Mini => st.mini_tip.as_str(),
        Button::Disconnect => tr("Verbindung trennen", "Disconnect"),
        Button::Collapse if l.collapsed => tr("Leiste ausklappen", "Expand bar"),
        Button::Collapse => tr("Leiste einklappen", "Collapse bar"),
    };
    let s = l.scale;
    let f = menu_font(dw, 12.0 * s, false, true)?;
    let w16: Vec<u16> = t.encode_utf16().collect();
    // nur zum Messen der Breite (Text wird danach zentriert in die Kapsel gezeichnet)
    let layout = dw.CreateTextLayout(&w16, &f, 1000.0 * s, 40.0 * s)?;
    let mut m = DWRITE_TEXT_METRICS::default();
    layout.GetMetrics(&mut m)?;
    let (pw, ph) = (m.widthIncludingTrailingWhitespace + 28.0 * s, 26.0 * s);
    let cy = (r.top + r.bottom) / 2.0;
    let right = l.bar.left - 8.0 * s + (1.0 - a.min(1.0)) * 6.0 * s;
    let bx = rect(right - pw, cy - ph / 2.0, right, cy + ph / 2.0);
    brush.SetColor(&color(0.12, 0.12, 0.14, 0.92 * a));
    dc.FillRoundedRectangle(&rrect(bx.left, bx.top, bx.right, bx.bottom, ph / 2.0), brush);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.16 * a));
    dc.DrawRoundedRectangle(&rrect(bx.left + 0.5, bx.top + 0.5, bx.right - 0.5, bx.bottom - 0.5, ph / 2.0), brush, 1.0, None);
    brush.SetColor(&color(1.0, 1.0, 1.0, 0.95 * a));
    text(dc, &f, t, bx, brush);
    Ok(())
}

/// Farbverlauf des Warte-Bildschirms
unsafe fn wait_gradient(dc: &ID2D1DeviceContext, content: &D2D1_ROUNDED_RECT) -> Result<ID2D1LinearGradientBrush> {
let stops = [
        // Farben des SynqX-Symbols (Indigo → Violett), dunkel genug für weiße Schrift
        D2D1_GRADIENT_STOP { position: 0.0, color: hex(0x1a0866, 1.0) },
        D2D1_GRADIENT_STOP { position: 0.5, color: hex(0x3510a8, 1.0) },
        D2D1_GRADIENT_STOP { position: 1.0, color: hex(0x7a1bc4, 1.0) },
    ];
    let rt: &ID2D1RenderTarget = dc;
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let grad = dc.CreateLinearGradientBrush(
        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: pt(content.rect.left, content.rect.top),
            endPoint: pt(content.rect.right, content.rect.bottom),
        },
        None,
        &coll,
    )?;
    Ok(grad)
}

/// Videobild weichgezeichnet in den Bildschirmbereich zeichnen
#[allow(clippy::too_many_arguments)]
unsafe fn blur_video(
    dc: &ID2D1DeviceContext,
    bitmap: &ID2D1Bitmap1,
    content: &D2D1_ROUNDED_RECT,
    k: f32,
    ox: f32,
    oy: f32,
    rot: Matrix3x2,
    alpha: f32,
) -> Result<()> {
    let alpha = alpha.clamp(0.0, 1.0);
    let fx = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
    fx.SetInput(0, bitmap, true);
    let sd: f32 = 14.0 / k.max(0.05); // ca. 14 Bildschirmpunkte Unschärfe
    fx.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd.to_le_bytes())?;
    fx.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes())?;
    fx.SetValue(D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32).to_le_bytes())?;
    let factory = dc.GetFactory()?;
    let geo = factory.CreateRoundedRectangleGeometry(content)?;
    let params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
        geometricMask: std::mem::ManuallyDrop::new(Some(geo.cast()?)),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: alpha,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    dc.PushLayer(&params, None);
    let scale = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: ox, M32: oy };
    dc.SetTransform(&(scale * rot));
    let out = fx.GetOutput()?;
    dc.DrawImage(&out, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
    dc.SetTransform(&rot);
    dc.PopLayer();
    // Kurz abdunkeln, damit die Schrift im Menü gut lesbar ist
    let b = dc.CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 0.25 * alpha), None)?;
    dc.FillRoundedRectangle(content, &b);
    let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_bildschirm_anpassen_handy_mittig() {
        // Arbeitsfläche ohne Taskleiste, auch auf einem zweiten Monitor (negative Koordinaten)
        for work in [(0, 0, 1920, 1032), (-2560, -200, 0, 1200), (1920, 0, 3286, 728), (0, 0, 1080, 1872)] {
            let (ww, wh) = (work.2 - work.0, work.3 - work.1);
            for s in [1.0, 1.25, 1.5, 2.0] {
                for landscape in [false, true] {
                    let ratio = Shape::DEFAULT.ratio();
                    let pw = Layout::fit_phone_w(s, ww as f32, wh as f32, ratio, landscape);
                    let (w, h) = Layout::window_size(s, pw, ratio, landscape);
                    let (w, h) = ((w.round() as i32).min(ww), (h.round() as i32).min(wh));
                    let (x, y) = Layout::centered_pos(s, work, w, h);
                    // Fenster ganz auf der Arbeitsfläche
                    assert!(x >= work.0 && y >= work.1 && x + w <= work.2 && y + h <= work.3, "{work:?} @ {s} quer={landscape}");
                    // Handymitte = Mitte der Arbeitsfläche (±1 px Rundung)
                    let l = Layout::new(w as f32, h as f32, s, pw, Shape::DEFAULT, landscape, false, false);
                    let (pcx, pcy) = (x as f32 + l.cx, y as f32 + l.cy);
                    assert!((pcx - (work.0 + work.2) as f32 / 2.0).abs() <= 1.5, "{work:?} @ {s} quer={landscape}: x {pcx}");
                    assert!((pcy - (work.1 + work.3) as f32 / 2.0).abs() <= 1.5, "{work:?} @ {s} quer={landscape}: y {pcy}");
                    // Leiste bleibt auf der Fläche
                    assert!(x as f32 + l.bar_open.right <= work.2 as f32 + 0.5);
                }
            }
        }
    }

    #[test]
    fn mittig_ohne_platz_bleibt_auf_flaeche() {
        // Fenster so breit wie die Fläche: kein Versatz möglich, Fenster bleibt ganz drauf
        assert_eq!(Layout::centered_pos(1.5, (100, 0, 1100, 800), 1000, 800), (100, 0));
        // knapp: Versatz nur so weit, bis der rechte Rand erreicht ist
        assert_eq!(Layout::centered_pos(1.0, (0, 0, 1000, 800), 980, 700), (20, 50));
    }

    #[test]
    fn praesentation_handy_hochkant() {
        // 1920 × 1080, Gehäuse doppelt so hoch wie breit: Höhe begrenzt (88 %)
        let pw = Layout::present_phone_w(1920.0, 1080.0, 1.0, 2.0, false);
        assert!((pw * 2.0 - 1080.0 * 0.88).abs() < 0.01);
        // sehr schmaler Monitor: Breite begrenzt (Einblendzone der Leiste frei, aber mindestens 60 %)
        let pw = Layout::present_phone_w(800.0, 2000.0, 1.0, 2.0, false);
        assert!((pw - (800.0 - 2.0 * NEAR_BAR)).abs() < 0.01);
        let pw = Layout::present_phone_w(400.0, 1080.0, 1.0, 2.0, false);
        assert!((pw - 240.0).abs() < 0.01);
    }

    #[test]
    fn praesentation_handy_quer() {
        // quer: Gehäusehöhe liegt waagerecht, passt in 90 % der Breite und 88 % der Höhe
        let (w, h, ratio) = (1920.0, 1080.0, 2.1);
        let pw = Layout::present_phone_w(w, h, 1.0, ratio, true);
        assert!(pw * ratio <= w * 0.9 + 0.01);
        assert!(pw <= h * 0.88 + 0.01);
        assert!((pw * ratio - w * 0.9).abs() < 0.01 || (pw - h * 0.88).abs() < 0.01);
        // hohe Skalierung: Handy bleibt aus der Einblendzone der Leiste
        let s = 1.5;
        let pw = Layout::present_phone_w(w, h, s, ratio, true);
        assert!(w / 2.0 + pw * ratio / 2.0 <= w - NEAR_BAR * s + 0.01);
        // nie 0 oder negativ
        assert!(Layout::present_phone_w(0.0, 0.0, 1.0, 2.0, false) >= 1.0);
    }

    #[test]
    fn praesentation_quer_ueberdeckt_leiste_nicht() {
        for (w, h, s) in [(1920.0, 1080.0, 1.0), (1920.0, 1080.0, 1.5), (2560.0, 1440.0, 2.0), (1366.0, 768.0, 1.25)] {
            let pw = Layout::present_phone_w(w, h, s, Shape::DEFAULT.ratio(), true);
            let mut l = Layout::new(w, h, s, pw, Shape::DEFAULT, true, false, false);
            l.set_present();
            let b = l.phone_box();
            assert!(b.right <= l.bar_open.left, "{w}x{h} @ {s}: {} > {}", b.right, l.bar_open.left);
            assert!(!l.near_bar((b.right - 1.0, l.cy)));
        }
    }

    #[test]
    fn praesentation_layout_mittig() {
        let pw = Layout::present_phone_w(2560.0, 1440.0, 1.5, Shape::DEFAULT.ratio(), false);
        let mut l = Layout::new(2560.0, 1440.0, 1.5, pw, Shape::DEFAULT, false, false, false);
        l.set_present();
        assert_eq!((l.cx, l.cy), (1280.0, 720.0));
        // Leiste am rechten Rand wie im Vollbild, ganz im Fenster
        assert!(l.bar_open.right <= 2560.0 && l.bar_open.left > 2560.0 - 140.0 * 1.5);
        assert_eq!(l.bar.left, l.bar_open.left);
        // Handy ganz auf dem Monitor, kein Ziehen/Größe ändern
        assert!(l.phone_h <= 1440.0 * 0.88 + 0.01);
        assert_eq!(l.hit_test(1280.0, 720.0), Hit::Client);
        assert!(l.near_bar((2550.0, 720.0)));
        assert!(!l.near_bar((1280.0, 720.0)));
    }

    #[test]
    fn kuerzel_liste_enthaelt_praesentation() {
        let v = shortcuts("Strg + M", "Strg + P");
        assert!(v.iter().any(|(_, k)| k == "Strg + P"));
        assert!(v.iter().any(|(_, k)| k == "Strg + M"));
        // feste Kürzel für Leistungsanzeige und Immer im Vordergrund
        assert!(v.iter().any(|(_, k)| k == "Strg + I" || k == "Ctrl + I"));
        assert!(v.iter().any(|(_, k)| k == "Strg + T" || k == "Ctrl + T"));
    }

    #[test]
    fn neue_schalter_im_menue() {
        // Leistungsanzeige unter „Bild“, Immer im Vordergrund unter „Fenster“, beide als Schalter (an = Option 1)
        assert!(MENU_BLOCKS.contains(&Block::Toggle(10)));
        assert!(MENU_BLOCKS.contains(&Block::Toggle(11)));
        for row in [10u8, 11] {
            assert_eq!(menu_rows()[row as usize].1.len(), 2);
            assert!(!toggle_info(row).1);
        }
    }

    #[test]
    fn leistungsanzeige_schrift() {
        // dezent: höchstens 12 px (bei 100 %), im Mini-Modus kleiner
        let normal = perf_font_size(360.0, 1.0, false);
        let mini = perf_font_size(360.0, 1.0, true);
        assert!((8.5..=12.0).contains(&normal));
        assert!(mini < normal);
        assert_eq!(perf_font_size(4000.0, 1.0, false), 12.0);
        assert_eq!(perf_font_size(4000.0, 2.0, false), 24.0);
    }
}
