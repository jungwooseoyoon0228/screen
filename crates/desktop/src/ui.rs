//! Oberfläche von SynqX für Linux (gezeichnet mit egui).
//!
//! Gleicher Aufbau wie unter Windows (crates/app/src/ui.rs): Handy mit echtem Rahmen je Modell,
//! daneben die Glas-Leiste mit Ampel und Knöpfen, Warte-Bildschirm im SynqX-Verlauf.
//! Alle Maße in egui-Punkten (logische Pixel, die Bildschirm-Skalierung erledigt egui).
//! Rahmen und Videobild werden als eigene Dreiecksnetze gebaut, damit sie sich bei der
//! Dreh-Animation frei drehen lassen und Ecken je Seite verschieden rund sein können (iPhone Duo).

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::emath::Rot2;
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape as EShape, Stroke, TextureId, Vec2};

use crate::modelle::{Anzeige, Farbe, Geo, Kamera, Modell};
use airplay::lang::tr;

pub const MARGIN: f32 = 28.0; // Platz für den Schatten
pub const GAP: f32 = 12.0; // Abstand Handy <-> Leiste
pub const BAR_W: f32 = 44.0; // Breite der Seitenleiste
/// So nah am rechten Rand blendet sich die Leiste im Vollbild/Präsentationsmodus ein
pub const NEAR_BAR: f32 = 140.0;
const SLOT: f32 = 40.0; // Höhe eines Knopfs
const BAR_PAD: f32 = 12.0;
const TL_SLOT: f32 = 22.0; // Höhe eines Ampel-Knopfs

/// Bauform des iPhones (aus der Modellkennung, z. B. "iPhone18,1").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Generic,
    DynamicIsland,
    Notch,
    HomeButton,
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
            (10, 1) | (10, 2) | (10, 4) | (10, 5) | (12, 8) | (14, 6) => Style::HomeButton,
            (17, 5) => Style::Notch,
            (m, _) if m >= 15 => Style::DynamicIsland,
            (m, _) if m >= 10 => Style::Notch,
            _ => Style::HomeButton,
        }
    }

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
    pub model: Option<&'static Modell>,
    /// faltbares iPhone aufgeklappt (Innenbildschirm)
    pub inner: bool,
    pub color: Option<Farbe>,
}

impl Shape {
    pub const DEFAULT: Shape = Shape { style: Style::Generic, aspect: 2.167, model: None, inner: false, color: None };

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
    Mini,
}

pub const NB: usize = 10;
pub const BUTTONS: [Button; NB] = [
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

pub fn button_index(b: Button) -> usize {
    BUTTONS.iter().position(|x| *x == b).unwrap_or(0)
}

/// Was unter der Maus liegt (für Fenster ziehen / Größe ändern)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Client,
    Caption,
    /// Kanten-Bits: 1 = links, 2 = rechts, 4 = oben, 8 = unten
    Resize(u8),
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    pub fullscreen: bool,
    pub landscape: bool,
    pub collapsed: bool,
    pub cx: f32,
    pub cy: f32,
    pub phone_w: f32,
    pub phone_h: f32,
    pub shape: Shape,
    pub bar: Rect,
    pub bar_open: Rect,
    pub bar_closed: Rect,
    pub menu: bool,
    /// Update-Knopf anzeigen (nur auf dem Warte-Bildschirm)
    pub update: bool,
    pub pair: bool,
    pub mini: bool,
    /// Präsentationsmodus: ganzer Monitor, Handy mit Rahmen mittig vor ruhigem Hintergrund
    pub present: bool,
}

fn r4(l: f32, t: f32, r: f32, b: f32) -> Rect {
    Rect::from_min_max(pos2(l, t), pos2(r, b))
}

impl Layout {
    pub fn window_size(phone_w: f32, ratio: f32, landscape: bool) -> (f32, f32) {
        let bar = GAP + BAR_W;
        let ph = phone_w * ratio;
        if landscape {
            (2.0 * MARGIN + ph + bar, 2.0 * MARGIN + phone_w)
        } else {
            (2.0 * MARGIN + phone_w + bar, 2.0 * MARGIN + ph)
        }
    }

    pub fn phone_w_from_window(w: f32, h: f32, ratio: f32, landscape: bool) -> f32 {
        let avail_w = w - 2.0 * MARGIN - GAP - BAR_W;
        let avail_h = h - 2.0 * MARGIN;
        let pw = if landscape { (avail_w / ratio).min(avail_h) } else { avail_w.min(avail_h / ratio) };
        pw.max(60.0)
    }

    /// Handybreite für „An Bildschirm anpassen“: so groß wie möglich, aber so, dass das Handy genau
    /// in der Mitte stehen kann und die Leiste rechts daneben noch auf die Arbeitsfläche passt
    pub fn fit_phone_w(ww: f32, wh: f32, ratio: f32, landscape: bool) -> f32 {
        Self::phone_w_from_window(ww - GAP - BAR_W, wh, ratio, landscape)
    }

    /// Linke obere Ecke eines normalen Fensters der Größe `size`, damit das Handy genau in der Mitte
    /// von `work` steht (das Handy sitzt links von der Fenstermitte, rechts steht die Leiste).
    /// Ist dafür kein Platz, bleibt das Fenster ganz auf der Fläche.
    pub fn centered_pos(work: Rect, size: Vec2) -> Pos2 {
        let off = (GAP + BAR_W) / 2.0;
        let x = (work.center().x - size.x / 2.0 + off).min(work.right() - size.x).max(work.left());
        pos2(x, work.center().y - size.y / 2.0)
    }

    pub fn new(w: f32, h: f32, phone_w: f32, shape: Shape, landscape: bool, fullscreen: bool, collapsed: bool) -> Self {
        let (cx, cy) = if fullscreen {
            (w / 2.0, h / 2.0)
        } else {
            let right = w - MARGIN - GAP - BAR_W;
            ((MARGIN + right) / 2.0, h / 2.0)
        };
        let bar_h = 2.0 * BAR_PAD + 3.0 * TL_SLOT + (NB - 3) as f32 * SLOT + 8.0 + 6.0;
        let bar_x = if fullscreen { w - (BAR_W + 16.0) } else { w - MARGIN - BAR_W };
        let hh = 64.0;
        let bar_closed = r4(bar_x, cy - hh / 2.0, bar_x + 12.0, cy + hh / 2.0);
        let bar_open = r4(bar_x, cy - bar_h / 2.0, bar_x + BAR_W, cy + bar_h / 2.0);
        Self {
            w,
            h,
            fullscreen,
            landscape,
            collapsed,
            cx,
            cy,
            phone_w,
            phone_h: phone_w * shape.ratio(),
            shape,
            bar: if collapsed { bar_closed } else { bar_open },
            bar_open,
            bar_closed,
            menu: false,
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
        let dx = self.w - (BAR_W + 16.0) - self.bar_open.left();
        for r in [&mut self.bar, &mut self.bar_open, &mut self.bar_closed] {
            *r = r.translate(vec2(dx, 0.0));
        }
    }

    /// Handybreite (Hochformat-Maß) im Präsentationsmodus: Gehäuse ca. 88 % der Monitorhöhe,
    /// höchstens 90 % der Breite – in der aktuellen Lage (quer liegt die Gehäusehöhe waagerecht).
    /// Das Handy steht mittig und bleibt links wie rechts aus der Einblendzone der Leiste (`NEAR_BAR`),
    /// damit es die Leiste nicht überdeckt; auf sehr schmalen Flächen höchstens bis auf 60 % der Breite.
    pub fn present_phone_w(w: f32, h: f32, ratio: f32, landscape: bool) -> f32 {
        let ratio = ratio.max(0.1);
        let free = (w - 2.0 * NEAR_BAR).max(w * 0.6);
        let (max_w, max_h) = ((w * 0.9).min(free), h * 0.88);
        let pw = if landscape { (max_w / ratio).min(max_h) } else { max_w.min(max_h / ratio) };
        pw.max(1.0)
    }

    pub fn set_mini(&mut self) {
        self.mini = true;
        self.cx = self.w / 2.0;
        self.cy = self.h / 2.0;
        self.update = false;
    }

    pub fn mini_size(short: f32, aspect: f32, landscape: bool) -> (f32, f32) {
        let a = aspect.max(1.0);
        if landscape {
            (short * a, short)
        } else {
            (short, short * a)
        }
    }

    pub fn mini_exit(&self) -> (Pos2, f32) {
        let r = 13.0;
        let m = 8.0;
        (pos2(self.w - m - r, m + r), r)
    }

    pub fn mini_exit_hit(&self, p: Pos2) -> bool {
        let (c, r) = self.mini_exit();
        self.mini && c.distance(p) <= r * 1.3
    }

    /// Bildschirm des Handys (Inhalt ohne Rahmen) in Ziel-Lage
    pub fn screen_rect(&self) -> Rect {
        let (cw, ch) = if self.fullscreen || self.mini {
            let (aw, ah) = if self.landscape { (self.shape.aspect, 1.0) } else { (1.0, self.shape.aspect) };
            let k = (self.w / aw).min(self.h / ah);
            (aw * k, ah * k)
        } else {
            let g = self.shape.geo();
            let side = self.phone_w * g.side;
            let (sw, sh) = (self.phone_w * g.screen_w(), self.phone_h - 2.0 * side - 2.0 * self.phone_w * g.chin);
            if self.landscape {
                (sh, sw)
            } else {
                (sw, sh)
            }
        };
        Rect::from_center_size(pos2(self.cx, self.cy), vec2(cw, ch))
    }

    pub fn pair_close(&self) -> (Pos2, f32) {
        let r = self.screen_rect();
        let (cw, ch) = (r.width(), r.height());
        let wide = cw > ch * 1.1;
        let base = cw.min(ch * 0.62);
        let cr = (base * 0.045).max(9.0);
        (pos2(r.right() - cr * 2.2, r.top() + cr * 2.2 + if wide { 0.0 } else { ch * 0.03 }), cr)
    }

    pub fn pair_close_hit(&self, p: Pos2) -> bool {
        let (c, r) = self.pair_close();
        c.distance(p) <= r * 1.6
    }

    pub fn update_rect(&self) -> Option<Rect> {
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
        let w = (vw * 0.8).min(270.0);
        let h = 34.0f32.min(vh * 0.08).max(20.0);
        let y = self.cy + vh / 2.0 * 0.62;
        Some(Rect::from_center_size(pos2(self.cx, y), vec2(w, h)))
    }

    /// Achsenparalleles Rechteck des Handys in der aktuellen Lage
    pub fn phone_box(&self) -> Rect {
        let (w, h) = if self.landscape { (self.phone_h, self.phone_w) } else { (self.phone_w, self.phone_h) };
        Rect::from_center_size(pos2(self.cx, self.cy), vec2(w, h))
    }

    /// Bereich für das Einstellungsmenü (über dem Handy-Bildschirm)
    pub fn menu_area(&self) -> Rect {
        if self.fullscreen || self.mini {
            r4(0.0, 0.0, self.w, self.h)
        } else {
            self.phone_box().shrink(self.phone_w * 0.07)
        }
    }

    pub fn button_rect(&self, b: Button) -> Option<Rect> {
        if self.mini {
            return None;
        }
        if self.collapsed {
            return (b == Button::Collapse).then_some(self.bar);
        }
        self.button_rect_open(b)
    }

    fn button_rect_open(&self, b: Button) -> Option<Rect> {
        let i = BUTTONS.iter().position(|x| *x == b)?;
        let (off, h) = if i < 3 {
            (i as f32 * TL_SLOT, TL_SLOT)
        } else {
            (3.0 * TL_SLOT + 8.0 + (i - 3) as f32 * SLOT + if i >= NB - 1 { 6.0 } else { 0.0 }, SLOT)
        };
        let top = self.bar_open.top() + BAR_PAD + off;
        Some(r4(self.bar_open.left(), top, self.bar_open.right(), top + h))
    }

    pub fn button_at(&self, p: Pos2) -> Option<Button> {
        BUTTONS.iter().copied().find(|b| self.button_rect(*b).is_some_and(|r| r.contains(p)))
    }

    pub fn near_bar(&self, p: Pos2) -> bool {
        !self.mini && p.x > self.w - NEAR_BAR
    }

    pub fn hit_test(&self, p: Pos2, menu_panel: Option<Rect>) -> Hit {
        let (x, y) = (p.x, p.y);
        if self.mini {
            if self.mini_exit_hit(p) {
                return Hit::Client;
            }
            let g = 8.0;
            let corner = 18.0;
            let (l, r, t, b) = (x < g, x > self.w - g, y < g, y > self.h - g);
            let (cl, cr, ct, cb) = (x < corner, x > self.w - corner, y < corner, y > self.h - corner);
            let mut e = 0u8;
            if (l || r || t || b) && (cl || cr) && (ct || cb) {
                e |= if cl { 1 } else { 2 };
                e |= if ct { 4 } else { 8 };
            } else {
                e |= l as u8 | (r as u8) << 1 | (t as u8) << 2 | (b as u8) << 3;
            }
            return if e != 0 { Hit::Resize(e) } else { Hit::Caption };
        }
        if self.bar.expand(4.0).contains(p) {
            return Hit::Client;
        }
        if self.update_rect().is_some_and(|r| r.contains(p)) {
            return Hit::Client;
        }
        if menu_panel.is_some_and(|r| r.contains(p)) {
            return Hit::Client;
        }
        if self.pair && !self.menu && self.screen_rect().contains(p) {
            return Hit::Client;
        }
        if self.fullscreen || self.present {
            return Hit::Client;
        }
        let b = self.phone_box();
        let out: f32 = 10.0;
        let inn: f32 = 5.0;
        let corner: f32 = 22.0;
        if b.expand(out).contains(p) {
            let near = |v: f32, edge: f32, grip: f32| v >= edge - out.max(grip) && v <= edge + inn.max(grip);
            let near_hi = |v: f32, edge: f32, grip: f32| v >= edge - inn.max(grip) && v <= edge + out.max(grip);
            let (cl, cr, ct, cb) = (near(x, b.left(), 0.0), near_hi(x, b.right(), 0.0), near(y, b.top(), 0.0), near_hi(y, b.bottom(), 0.0));
            let (gl, gr, gt, gb) =
                (near(x, b.left(), corner), near_hi(x, b.right(), corner), near(y, b.top(), corner), near_hi(y, b.bottom(), corner));
            let mut e = 0u8;
            if (gl || gr) && (gt || gb) && (cl || cr || ct || cb) {
                e |= if gl { 1 } else { 2 };
                e |= if gt { 4 } else { 8 };
            } else {
                e |= cl as u8 | (cr as u8) << 1 | (ct as u8) << 2 | (cb as u8) << 3;
            }
            if e != 0 {
                return Hit::Resize(e);
            }
        }
        if b.contains(p) {
            return Hit::Caption;
        }
        Hit::Client
    }
}

/// Aktuelle Werte der Animationen (alle 0..1)
#[derive(Clone, Copy, Debug, Default)]
pub struct Fx {
    pub hover: [f32; NB],
    pub press: [f32; NB],
    pub tl: f32,
    pub collapse: f32,
    pub pause: f32,
    pub volume: f32,
    pub menu: f32,
    pub video_in: f32,
    pub intro: f32,
    pub tip: f32,
}

/// Alles, was zum Zeichnen gebraucht wird
pub struct DrawState<'a> {
    pub fx: Fx,
    pub pair_qr: Option<&'a (usize, Vec<bool>)>,
    pub angle: f32,
    pub turn: f32,
    pub landscape: bool,
    pub paused: bool,
    pub volume: f32,
    pub muted: bool,
    pub bar_alpha: f32,
    pub can_rotate: bool,
    pub tooltip: Option<(Button, f32)>,
    pub fullscreen_on: bool,
    /// Videobild: Textur, Breite, Höhe
    pub video: Option<(TextureId, u32, u32)>,
    pub crop: Option<[f32; 4]>,
    pub message: (String, String),
    pub pin: Option<String>,
    pub update: Option<String>,
    pub update_hover: bool,
    pub pair_hover: bool,
    pub banner: Option<String>,
    pub mini_hover: bool,
    pub mini_tip: String,
    /// Hintergrund im Präsentationsmodus (0 dunkel, 1 SynqX, 2 schwarz) …
    pub present_style: u8,
    /// … als fertige Textur (siehe `present_bg_image`), solange sie fehlt nur die Grundfarbe
    pub present_bg: Option<TextureId>,
    /// Hinweis „Esc zum Beenden“ beim Einschalten des Präsentationsmodus (Deckkraft 0..1)
    pub present_hint: f32,
    /// Leistungsanzeige oben links im Bild (Text, None = aus)
    pub perf: Option<&'a str>,
}

// ---------------------------------------------------------------------------
// Farben und Netze
// ---------------------------------------------------------------------------

pub fn hex(c: u32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied((c >> 16) as u8, (c >> 8) as u8, c as u8, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Gehäusefarbe heller/dunkler (Glanzkante, Tasten)
fn shade(c: u32, k: f32) -> Color32 {
    let f = |v: u32| ((v & 0xff) as f32 * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c >> 16), f(c >> 8), f(c))
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, al] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (al as f32 * a.clamp(0.0, 1.0)) as u8)
}

/// Umriss eines abgerundeten Rechtecks (im Uhrzeigersinn), Radius links `rl`, rechts `rr`
pub fn rr_points(r: Rect, rl: f32, rr: f32) -> Vec<Pos2> {
    let half = (r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let (rl, rr) = (rl.clamp(0.0, half), rr.clamp(0.0, half));
    let mut pts = Vec::with_capacity(80);
    let mut corner = |c: Pos2, rad: f32, a0: f32| {
        if rad < 0.3 {
            pts.push(c + vec2(a0.to_radians().cos(), a0.to_radians().sin()) * rad * std::f32::consts::SQRT_2);
            return;
        }
        let n = ((rad * 0.6) as usize).clamp(4, 20);
        for i in 0..=n {
            let a = (a0 + 90.0 * i as f32 / n as f32).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * rad);
        }
    };
    // oben rechts → unten rechts → unten links → oben links
    corner(pos2(r.right() - rr, r.top() + rr), rr, -90.0);
    corner(pos2(r.right() - rr, r.bottom() - rr), rr, 0.0);
    corner(pos2(r.left() + rl, r.bottom() - rl), rl, 90.0);
    corner(pos2(r.left() + rl, r.top() + rl), rl, 180.0);
    pts
}

fn circle_points(c: Pos2, r: f32) -> Vec<Pos2> {
    let n = ((r * 0.8) as usize).clamp(12, 64);
    (0..n).map(|i| {
        let a = std::f32::consts::TAU * i as f32 / n as f32;
        c + vec2(a.cos(), a.sin()) * r
    })
    .collect()
}

/// Konvexes Polygon (im Uhrzeigersinn) mit weicher Kante füllen.
/// `col` = Farbe je Punkt, `uv` = Texturkoordinate je Punkt (None = einfarbig).
fn fill_convex(mesh: &mut Mesh, pts: &[Pos2], feather: f32, col: &dyn Fn(Pos2) -> Color32, uv: Option<&dyn Fn(Pos2) -> Pos2>) {
    let n = pts.len();
    if n < 3 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    let uvf = |p: Pos2| uv.map(|f| f(p)).unwrap_or(WHITE_UV);
    // Normale je Punkt (nach außen)
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let next = pts[(i + 1) % n];
        let p = pts[i];
        let e0 = (p - prev).normalized();
        let e1 = (next - p).normalized();
        let n0 = vec2(e0.y, -e0.x);
        let n1 = vec2(e1.y, -e1.x);
        let mut nm = (n0 + n1) * 0.5;
        let len2 = nm.length_sq();
        if len2 > 1e-6 {
            nm /= len2; // Ecken: Abstand halten
        }
        let nm = nm.clamp(vec2(-4.0, -4.0), vec2(4.0, 4.0));
        let pin = p - nm * feather * 0.5;
        let pout = p + nm * feather * 0.5;
        let c = col(p);
        mesh.vertices.push(Vertex { pos: pin, uv: uvf(pin), color: c });
        mesh.vertices.push(Vertex { pos: pout, uv: uvf(pout), color: Color32::TRANSPARENT });
    }
    for i in 1..n as u32 - 1 {
        mesh.add_triangle(base, base + 2 * i, base + 2 * (i + 1));
    }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (a, b, c, d) = (base + 2 * i, base + 2 * i + 1, base + 2 * j, base + 2 * j + 1);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(c, b, d);
    }
}

/// Ring entlang eines geschlossenen Umrisses (für feine Kanten)
fn stroke_closed(mesh: &mut Mesh, pts: &[Pos2], width: f32, color: Color32) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let next = pts[(i + 1) % n];
        let p = pts[i];
        let e0 = (p - prev).normalized();
        let e1 = (next - p).normalized();
        let mut nm = (vec2(e0.y, -e0.x) + vec2(e1.y, -e1.x)) * 0.5;
        let l2 = nm.length_sq();
        if l2 > 1e-6 {
            nm /= l2;
        }
        let nm = nm.clamp(vec2(-4.0, -4.0), vec2(4.0, 4.0));
        mesh.colored_vertex(p - nm * width * 0.5, color);
        mesh.colored_vertex(p + nm * width * 0.5, color);
    }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (a, b, c, d) = (base + 2 * i, base + 2 * i + 1, base + 2 * j, base + 2 * j + 1);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(c, b, d);
    }
}

/// Konvexes Polygon `subject` auf konvexes `clip` zuschneiden (Sutherland–Hodgman), beide im Uhrzeigersinn
fn clip_convex(subject: &[Pos2], clip: &[Pos2]) -> Vec<Pos2> {
    let mut out = subject.to_vec();
    let n = clip.len();
    for i in 0..n {
        if out.is_empty() {
            break;
        }
        let a = clip[i];
        let b = clip[(i + 1) % n];
        // innen = rechts der Kante im y-nach-unten-System bei Uhrzeigersinn
        let inside = |p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) >= 0.0;
        let input = std::mem::take(&mut out);
        let m = input.len();
        for j in 0..m {
            let cur = input[j];
            let prev = input[(j + m - 1) % m];
            let (ci, pi) = (inside(cur), inside(prev));
            if ci != pi {
                let d1 = prev - a;
                let d = cur - prev;
                let e = b - a;
                let den = e.x * d.y - e.y * d.x;
                if den.abs() > 1e-9 {
                    let t = (e.y * d1.x - e.x * d1.y) / den;
                    out.push(prev + d * t);
                }
            }
            if ci {
                out.push(cur);
            }
        }
    }
    out
}

fn rotate_points(pts: &mut [Pos2], deg: f32, c: Pos2) {
    if deg.abs() < 1e-4 {
        return;
    }
    let rot = Rot2::from_angle(deg.to_radians());
    for p in pts.iter_mut() {
        *p = c + rot * (*p - c);
    }
}

fn scale_mesh(m: &mut Mesh, k: f32, c: Pos2) {
    if (k - 1.0).abs() < 1e-4 {
        return;
    }
    for v in m.vertices.iter_mut() {
        v.pos = c + (v.pos - c) * k;
    }
}

fn fade_mesh(m: &mut Mesh, a: f32) {
    if a >= 0.999 {
        return;
    }
    for v in m.vertices.iter_mut() {
        v.color = v.color.gamma_multiply(a.clamp(0.0, 1.0));
    }
}

/// Farbverlauf des Warte-Bildschirms (Farben des SynqX-Symbols, Indigo → Violett) von oben links nach unten rechts
fn wait_color(r: Rect, p: Pos2, a: f32) -> Color32 {
    let d = r.max - r.min;
    let t = (((p - r.min).dot(d)) / d.length_sq().max(1.0)).clamp(0.0, 1.0);
    let stops = [(0.0, 0x1a0866u32), (0.5, 0x3510a8), (1.0, 0x7a1bc4)];
    let (lo, hi, f) = if t < 0.5 { (stops[0].1, stops[1].1, t / 0.5) } else { (stops[1].1, stops[2].1, (t - 0.5) / 0.5) };
    let mix = |sh: u32| {
        let a = ((lo >> sh) & 0xff) as f32;
        let b = ((hi >> sh) & 0xff) as f32;
        (a + (b - a) * f) as u8
    };
    Color32::from_rgba_unmultiplied(mix(16), mix(8), mix(0), (a * 255.0) as u8)
}

// ---------------------------------------------------------------------------
// Zeichnen
// ---------------------------------------------------------------------------

pub fn draw(p: &Painter, l: &Layout, st: &DrawState, ppp: f32) {
    let feather = 1.0 / ppp.max(0.5);
    let intro = st.fx.intro.clamp(0.0, 1.2);
    let fade = intro.min(1.0);
    let k_intro = 0.94 + 0.06 * intro;
    let center = pos2(l.cx, l.cy);
    let target = if st.landscape { st.turn } else { 0.0 };
    let style = l.shape.style;
    let g = l.shape.geo();
    let (pw, ph) = (l.phone_w, l.phone_h);
    let side = pw * g.side;
    let chin = pw * g.chin;
    let framed = !l.fullscreen && !l.mini;
    let hinge = if framed { pw * g.hinge } else { 0.0 };
    let farbe = l.shape.color;
    let rim_c = farbe.map(|f| f.rand).unwrap_or(if style == Style::Generic { 0x2a2c30 } else { 0x1c1d20 });
    let front_c = farbe.map(|f| f.front).unwrap_or(0x000000);

    if l.present {
        draw_present_bg(p, l, st);
    } else if l.fullscreen {
        p.rect_filled(r4(0.0, 0.0, l.w, l.h), 0.0, Color32::BLACK);
    }

    // Bildschirmgröße (Hochformat) und Eckradien
    let (sw, sh, screen_r) = if framed {
        let sw = pw * g.screen_w();
        (sw, ph - 2.0 * side - 2.0 * chin, sw * g.screen_r)
    } else {
        let (aw, ah) = if st.landscape { (l.shape.aspect, 1.0) } else { (1.0, l.shape.aspect) };
        let k = (l.w / aw).min(l.h / ah);
        let (cw, ch) = (aw * k, ah * k);
        let r = if l.mini { cw.min(ch) * 0.06 } else { 0.0 };
        if st.landscape {
            (ch, cw, r)
        } else {
            (cw, ch, r)
        }
    };
    let screen_rh = if hinge > 0.0 { sw * g.screen_r_hinge } else { screen_r };

    // ---- Rahmen (im Hochformat gebaut, dann um `angle` gedreht) ----
    if framed {
        let mut m = Mesh::default();
        let dx = hinge / 2.0;
        let body = r4(l.cx - pw / 2.0 - dx, l.cy - ph / 2.0, l.cx + pw / 2.0 - dx, l.cy + ph / 2.0);
        let body_r = pw * g.body_r;
        let body_rh = pw * g.body_r_hinge;
        // weicher Schatten
        for i in 0..14 {
            let e = i as f32 * 1.7;
            let a = 0.05 * (1.0 - i as f32 / 14.0).powi(2);
            let r = body.expand(e).translate(vec2(0.0, 6.0));
            fill_convex(&mut m, &rr_points(r, body_rh + e, body_r + e), feather * 3.0, &|_| rgba(0.0, 0.0, 0.0, a), None);
        }
        // Seitentasten
        let key = shade(rim_c, 0.82);
        let kw = 3.2;
        let keyr = |m: &mut Mesh, r: Rect| fill_convex(m, &rr_points(r, kw / 2.0, kw / 2.0), feather, &|_| key, None);
        let duo_innen = l.shape.inner && l.shape.model.is_some_and(|m| m.innen.is_some());
        if style == Style::Android {
            keyr(&mut m, r4(body.right() - 1.0, body.top() + ph * 0.20, body.right() + kw, body.top() + ph * 0.26));
            keyr(&mut m, r4(body.right() - 1.0, body.top() + ph * 0.30, body.right() + kw, body.top() + ph * 0.42));
        } else if hinge > 0.0 {
            for (yy, hh) in [(0.27, 0.15), (0.65, 0.13)] {
                keyr(&mut m, r4(body.right() - 1.0, body.top() + ph * yy, body.right() + kw, body.top() + ph * (yy + hh)));
            }
        } else if duo_innen || style == Style::Generic {
        } else {
            for (yy, hh) in [(0.17, 0.045), (0.25, 0.075), (0.34, 0.075)] {
                keyr(&mut m, r4(body.left() - kw, body.top() + ph * yy, body.left() + 1.0, body.top() + ph * (yy + hh)));
            }
            keyr(&mut m, r4(body.right() - 1.0, body.top() + ph * 0.27, body.right() + kw, body.top() + ph * 0.38));
            let kamera = l.shape.model.map(|m| m.kamera_taste).unwrap_or(style == Style::DynamicIsland);
            if kamera {
                keyr(&mut m, r4(body.right() - 1.0, body.top() + ph * 0.58, body.right() + kw, body.top() + ph * 0.64));
            }
        }
        // Metallkante, Glanzkante, Glasfront
        fill_convex(&mut m, &rr_points(body, body_rh, body_r), feather, &|_| hex(rim_c, 1.0), None);
        stroke_closed(&mut m, &rr_points(body.shrink(0.6), body_rh, body_r), 1.2, shade(rim_c, 1.35));
        let e = (pw * g.rim).max(1.5).min(side * 0.6);
        let spine = hinge * 0.8;
        let front = r4(body.left() + e + spine, body.top() + e, body.right() - e, body.bottom() - e);
        fill_convex(&mut m, &rr_points(front, (body_rh - e).max(0.0), body_r - e), feather, &|_| hex(front_c, 1.0), None);
        if hinge > 0.0 {
            let fx = body.left() + e + spine * 0.45;
            let r = r4(fx - 0.4, body.top() + body_rh.max(e), fx + 0.4, body.bottom() - body_rh.max(e));
            fill_convex(&mut m, &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], feather * 0.5, &|_| shade(rim_c, 0.62), None);
        }
        if l.shape.inner {
            let k = shade(rim_c, 0.6);
            for x in [body.left(), body.right() - e] {
                let r = r4(x, l.cy - 0.6, x + e, l.cy + 0.6);
                fill_convex(&mut m, &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], feather * 0.5, &|_| k, None);
            }
        }
        if style == Style::HomeButton {
            let hell = front_c != 0x000000;
            let c = hex(if hell { 0xc9c9c7 } else { 0x3a3c40 }, 1.0);
            let r = chin * 0.33;
            let cy = body.bottom() - chin / 2.0 - side * 0.5;
            let outer = circle_points(pos2(l.cx, cy), r + 0.8);
            stroke_closed(&mut m, &outer, 1.6, c);
            let ty = body.top() + chin / 2.0 + side * 0.5;
            let sp = r4(l.cx - pw * 0.08, ty - 1.6, l.cx + pw * 0.08, ty + 1.6);
            fill_convex(&mut m, &rr_points(sp, 1.6, 1.6), feather, &|_| c, None);
            fill_convex(&mut m, &circle_points(pos2(l.cx - pw * 0.15, ty), 2.6), feather, &|_| c, None);
        }
        m.rotate(Rot2::from_angle(st.angle.to_radians()), center);
        scale_mesh(&mut m, k_intro, center);
        fade_mesh(&mut m, fade);
        p.add(EShape::mesh(m));
    }

    // ---- Bildschirm-Inhalt: in Ziel-Lage, um (angle − target) gedreht ----
    let (cw, ch) = if st.landscape { (sh, sw) } else { (sw, sh) };
    let content = Rect::from_center_size(center, vec2(cw, ch));
    // Umriss im Hochformat bauen, in die Ziel-Lage drehen (Scharnierseite kann andere Ecken haben)
    let mut screen_pts = rr_points(Rect::from_center_size(center, vec2(sw, sh)), screen_rh, screen_r);
    rotate_points(&mut screen_pts, target, center);
    let rot_c = st.angle - target;
    let mut cm = Mesh::default();
    let mut vm: Option<Mesh> = None;
    // Einblenden des Videobilds: Warte-Verlauf darüber (eigenes Netz, das Videonetz hat eine andere Textur)
    let mut om = Mesh::default();
    match st.video {
        Some((tex, vw, vh)) => {
            let [sx, sy, sw0, sh0] = st.crop.unwrap_or([0.0, 0.0, vw as f32, vh as f32]);
            let k = (cw / sw0).min(ch / sh0);
            let (fw, fh) = (sw0 * k, sh0 * k);
            let frect = Rect::from_center_size(center, vec2(fw, fh));
            let uvr = Rect::from_min_size(pos2(sx / vw as f32, sy / vh as f32), vec2(sw0 / vw as f32, sh0 / vh as f32));
            let uv = move |q: Pos2| -> Pos2 {
                let t = (q - frect.min) / frect.size();
                pos2(uvr.min.x + t.x * uvr.width(), uvr.min.y + t.y * uvr.height())
            };
            if (fw - cw).abs() >= 2.0 || (fh - ch).abs() >= 2.0 {
                fill_convex(&mut cm, &screen_pts, feather, &|_| Color32::BLACK, None);
            }
            let poly = clip_convex(&[frect.left_top(), frect.right_top(), frect.right_bottom(), frect.left_bottom()], &screen_pts);
            let mut m = Mesh::with_texture(tex);
            fill_convex(&mut m, &poly, feather, &|_| Color32::WHITE, Some(&uv));
            vm = Some(m);
            if st.fx.video_in < 0.999 {
                let a = (1.0 - st.fx.video_in).clamp(0.0, 1.0);
                fill_convex(&mut om, &screen_pts, feather, &|q| wait_color(content, q, a), None);
            }
        }
        None => {
            fill_convex(&mut cm, &screen_pts, feather, &|q| wait_color(content, q, 1.0), None);
        }
    }
    for m in [Some(&mut cm), vm.as_mut(), Some(&mut om)].into_iter().flatten() {
        m.rotate(Rot2::from_angle(rot_c.to_radians()), center);
        scale_mesh(m, k_intro, center);
        fade_mesh(m, fade);
    }
    p.add(EShape::mesh(cm));
    if let Some(m) = vm {
        p.add(EShape::mesh(m));
    }
    if !om.is_empty() {
        p.add(EShape::mesh(om));
    }

    // Texte nur ohne laufende Drehung (sonst stünden sie schief zum Bildschirm)
    let steady = rot_c.abs() < 1.0;
    if st.video.is_none() && steady && st.pair_qr.is_none() {
        draw_wait_text(p, l, st, content, fade);
    }
    if let (Some(qr), true) = (st.pair_qr, steady) {
        draw_pair(p, l, st, content, qr, screen_r);
    }
    if st.paused && steady {
        p.rect_filled(content, screen_r, rgba(0.0, 0.0, 0.0, 0.45));
        let u = cw.min(ch) * 0.07;
        for x in [l.cx - u * 0.6, l.cx + u * 0.6] {
            p.rect_filled(Rect::from_center_size(pos2(x, l.cy), vec2(u * 0.6, u * 2.0)), u * 0.15, rgba(1.0, 1.0, 1.0, 0.9));
        }
    }
    // Leistungsanzeige oben links im Bild (egui merkt sich das Textlayout, solange der Text gleich bleibt)
    if let (Some(t), Some(_), true) = (st.perf, st.video, steady) {
        draw_perf(p, l, t, content, screen_r);
    }
    if let (Some(t), true) = (&st.banner, steady) {
        let size = (cw.min(ch) * 0.045).clamp(9.0, 15.0);
        let gal = p.layout_no_wrap(t.clone(), FontId::proportional(size), Color32::WHITE);
        let hh = size * 2.2;
        let ww = (gal.size().x + hh * 1.2).min(cw * 0.92);
        let by = content.bottom() - ch * 0.08 - hh / 2.0;
        let r = Rect::from_center_size(pos2(l.cx, by), vec2(ww, hh));
        p.rect_filled(r, hh / 2.0, rgba(0.11, 0.11, 0.13, 0.88));
        p.rect_stroke(r.shrink(0.5), hh / 2.0, Stroke::new(1.0, rgba(1.0, 1.0, 1.0, 0.16)), egui::StrokeKind::Inside);
        p.galley(pos2(l.cx - gal.size().x / 2.0, by - gal.size().y / 2.0), gal, Color32::WHITE);
    }

    // ---- Kamera: Dynamic Island / Notch / Kameraloch (gehört zum Rahmen) ----
    if framed {
        let mut m = Mesh::default();
        let top = l.cy - sh / 2.0;
        let kamera = l.shape.display().map(|d| d.kamera).unwrap_or(Kamera::Stil);
        let mm = l.shape.display().map(|d| pw / d.w).unwrap_or(pw / 71.5);
        if l.shape.inner && st.video.is_none() {
            let r = r4(l.cx - sw / 2.0, l.cy - 0.5, l.cx + sw / 2.0, l.cy + 0.5);
            fill_convex(&mut m, &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], feather * 0.5, &|_| rgba(1.0, 1.0, 1.0, 0.07), None);
        }
        match (kamera, style) {
            (Kamera::Keine, _) => {}
            (Kamera::Loch { x, y, d }, _) => {
                let r = d * mm / 2.0;
                let c = pos2(l.cx - sw / 2.0 + x * sw, top + y * sh);
                fill_convex(&mut m, &circle_points(c, r), feather, &|_| Color32::BLACK, None);
                fill_convex(&mut m, &circle_points(c, r * 0.38), feather, &|_| rgba(0.16, 0.18, 0.24, 1.0), None);
            }
            (_, Style::DynamicIsland) if st.video.is_none() => {
                let (iw, ih) = (mm * 20.5, mm * 6.2);
                let t = top + mm * 2.4;
                let r = r4(l.cx - iw / 2.0, t, l.cx + iw / 2.0, t + ih);
                fill_convex(&mut m, &rr_points(r, ih / 2.0, ih / 2.0), feather, &|_| Color32::BLACK, None);
            }
            (_, Style::Android) if st.video.is_none() => {
                let r = sw * 0.022;
                fill_convex(&mut m, &circle_points(pos2(l.cx, top + sw * 0.045), r), feather, &|_| Color32::BLACK, None);
            }
            (_, Style::Notch) => {
                let (w_mm, h_mm) = l.shape.model.map(|m| m.notch_mm()).unwrap_or((34.8, 5.2));
                notch(&mut m, l.cx, top, w_mm * mm, h_mm * mm, feather);
            }
            _ => {}
        }
        m.rotate(Rot2::from_angle(st.angle.to_radians()), center);
        scale_mesh(&mut m, k_intro, center);
        fade_mesh(&mut m, fade);
        p.add(EShape::mesh(m));
    }

    if l.mini {
        draw_mini_exit(p, l, st);
    } else {
        draw_bar(p, l, st);
        draw_tooltip(p, l, st);
    }
    if l.present && st.present_hint > 0.01 {
        draw_present_hint(p, l, st.present_hint);
    }
}

/// Größe der Schrift der Leistungsanzeige: klein und dezent, im Mini-Modus noch kleiner (wie unter Windows)
pub fn perf_font_size(short_side: f32, mini: bool) -> f32 {
    if mini {
        (short_side * 0.028).clamp(7.0, 9.0)
    } else {
        (short_side * 0.03).clamp(8.5, 12.0)
    }
}

/// Leistungsanzeige: halbtransparente Karte in der Ecke oben links des Bildschirms
fn draw_perf(p: &Painter, l: &Layout, t: &str, content: Rect, screen_r: f32) {
    let mut size = perf_font_size(content.width().min(content.height()), l.mini);
    let inset = (screen_r * 0.32).max(size * 0.6);
    let mut gal = p.layout_no_wrap(t.to_string(), FontId::proportional(size), rgba(1.0, 1.0, 1.0, 0.85));
    // sehr kleines Fenster: Schrift verkleinern, damit die Karte nicht über den Bildschirm hinausragt
    let avail = content.width() - 2.0 * inset;
    let need = gal.size().x + 1.1 * size;
    if need > avail && avail > 0.0 {
        size = (size * avail / need).max(5.0);
        gal = p.layout_no_wrap(t.to_string(), FontId::proportional(size), rgba(1.0, 1.0, 1.0, 0.85));
    }
    let pad = size * 0.55;
    let r = Rect::from_min_size(content.min + vec2(inset, inset), gal.size() + vec2(2.0 * pad, 1.4 * pad));
    p.rect_filled(r, size * 0.6, rgba(0.0, 0.0, 0.0, 0.5));
    p.galley(r.min + vec2(pad, 0.7 * pad), gal, Color32::WHITE);
}

// ---------------------------------------------------------------------------
// Präsentationsmodus: Hintergrund und Hinweis (Farben und Verläufe wie unter Windows)
// ---------------------------------------------------------------------------

/// Grundfarbe je Hintergrund (auch Ersatz, solange die Textur fehlt)
pub fn present_base(style: u8) -> u32 {
    match style {
        1 => 0x160e29,
        2 => 0x000000,
        _ => 0x1c1c1e,
    }
}

/// Hintergrund des Präsentationsmodus als Bild (`w` × `h` Pixel). Wird nur bei neuer Größe/neuem Stil
/// berechnet (halbe Auflösung reicht, die Verläufe sind weich) und danach nur noch als Textur gezeichnet.
/// Wie Direct2D unter Windows: Verläufe und Überblenden im sRGB-Raum (D2D1_GAMMA_2_2).
pub fn present_bg_image(w: usize, h: usize, style: u8) -> egui::ColorImage {
    let (w, h) = (w.max(1), h.max(1));
    let rgb = |c: u32| [((c >> 16) & 0xff) as f32, ((c >> 8) & 0xff) as f32, (c & 0xff) as f32];
    if style == 2 {
        return egui::ColorImage::filled([w, h], Color32::BLACK);
    }
    let base = rgb(present_base(style));
    let (top, bottom) = (rgb(0x120c22), rgb(0x1a1030));
    let (glow0, glow1) = (rgb(0x7a1bc4), rgb(0x3510a8));
    let (fw, fh) = (w as f32, h as f32);
    let (cx, cy) = (fw / 2.0, fh / 2.0);
    // weicher lila Lichtschein hinter dem Handy (Ellipse 1,1 : 1)
    let r = fh * 0.62;
    let (rx, ry) = (r * 1.1, r);
    // leichte Vignette: Ecken etwas dunkler
    let edge = if style == 1 { 0.28 } else { 0.32 };
    let d = (fw * fw + fh * fh).sqrt() / 2.0;
    // „über“ mischen: Farbe `c` mit Deckkraft `a` auf `dst`
    let over = |dst: &mut [f32; 3], c: [f32; 3], a: f32| {
        for i in 0..3 {
            dst[i] = dst[i] * (1.0 - a) + c[i] * a;
        }
    };
    // 4×4-Bayer-Raster gegen Stufen in den dunklen Verläufen (±½ Farbstufe)
    const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let fy = y as f32 + 0.5;
        let t = (fy / fh).clamp(0.0, 1.0);
        let row = if style == 1 { [0, 1, 2].map(|i| top[i] + (bottom[i] - top[i]) * t) } else { base };
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let mut c = row;
            if style == 1 {
                let g = (((fx - cx) / rx).powi(2) + ((fy - cy) / ry).powi(2)).sqrt();
                // Stufen: 0 → #7a1bc4 (30 %), 0,4 → #3510a8 (16 %), 1 → #3510a8 (0 %)
                let (gc, ga) = if g < 0.4 {
                    let f = g / 0.4;
                    ([0, 1, 2].map(|i| glow0[i] + (glow1[i] - glow0[i]) * f), 0.30 + (0.16 - 0.30) * f)
                } else {
                    (glow1, 0.16 * (1.0 - ((g - 0.4) / 0.6).min(1.0)))
                };
                over(&mut c, gc, ga);
            }
            let v = (((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() / d - 0.55) / 0.45;
            if v > 0.0 {
                over(&mut c, [0.0; 3], edge * v.min(1.0));
            }
            let dither = (BAYER[(y & 3) * 4 + (x & 3)] + 0.5) / 16.0 - 0.5;
            let q = |v: f32| (v + dither).round().clamp(0.0, 255.0) as u8;
            px.push(Color32::from_rgb(q(c[0]), q(c[1]), q(c[2])));
        }
    }
    egui::ColorImage::new([w, h], px)
}

/// Hintergrund über das ganze Fenster: fertige Textur, sonst nur die Grundfarbe
fn draw_present_bg(p: &Painter, l: &Layout, st: &DrawState) {
    let full = r4(0.0, 0.0, l.w, l.h);
    match st.present_bg {
        Some(tex) => {
            p.image(tex, full, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(full, 0.0, hex(present_base(st.present_style), 1.0));
        }
    }
}

/// Dezenter Hinweis „Esc zum Beenden“ oben in der Mitte (nur kurz nach dem Einschalten)
fn draw_present_hint(p: &Painter, l: &Layout, a: f32) {
    let a = a.clamp(0.0, 1.0);
    let t = tr("Esc zum Beenden", "Press Esc to exit");
    let g = p.layout_no_wrap(t.to_string(), FontId::proportional(13.0), rgba(1.0, 1.0, 1.0, 0.9 * a));
    let (pw, ph) = (g.size().x + 32.0, 30.0);
    let top = 28.0 - (1.0 - a) * 6.0;
    let r = r4(l.w / 2.0 - pw / 2.0, top, l.w / 2.0 + pw / 2.0, top + ph);
    p.rect_filled(r, ph / 2.0, rgba(0.11, 0.11, 0.13, 0.82 * a));
    p.rect_stroke(r.shrink(0.5), ph / 2.0, Stroke::new(1.0, rgba(1.0, 1.0, 1.0, 0.14 * a)), egui::StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
}

/// Notch: Rechteck mit runden unteren Ecken, oben in den Rand übergehend
fn notch(m: &mut Mesh, cx: f32, top: f32, w: f32, h: f32, feather: f32) {
    let r = h * 0.55;
    let rect = r4(cx - w / 2.0, top - 1.0, cx + w / 2.0, top + h);
    let mut pts = vec![rect.left_top(), rect.right_top()];
    let n = 10;
    for i in 0..=n {
        let a = (0.0 + 90.0 * i as f32 / n as f32).to_radians();
        pts.push(pos2(rect.right() - r, rect.bottom() - r) + vec2(a.cos(), a.sin()) * r);
    }
    for i in 0..=n {
        let a = (90.0 + 90.0 * i as f32 / n as f32).to_radians();
        pts.push(pos2(rect.left() + r, rect.bottom() - r) + vec2(a.cos(), a.sin()) * r);
    }
    fill_convex(m, &pts, feather, &|_| Color32::BLACK, None);
    // kleine Übergangs-Rundungen zum Rand
    let e = h * 0.25;
    for (sx, x) in [(-1.0f32, rect.left()), (1.0, rect.right())] {
        let mut q = vec![pos2(x, top), pos2(x + sx * e, top)];
        for i in 0..=6 {
            let a = (i as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
            q.push(pos2(x + sx * (e - e * a.sin()), top + e - e * a.cos()));
        }
        q.push(pos2(x, top + e));
        if sx > 0.0 {
            q.reverse();
        }
        // nur ein schmaler Keil, Antialiasing reicht hier ohne Feder
        let mut tmp = Mesh::default();
        fill_convex(&mut tmp, &[pos2(x, top), pos2(x + sx * e, top), pos2(x, top + e)], feather * 0.3, &|_| Color32::BLACK, None);
        m.append(tmp);
    }
}

fn draw_wait_text(p: &Painter, l: &Layout, st: &DrawState, content: Rect, fade: f32) {
    let (cw, ch) = (content.width(), content.height());
    let base = (cw.min(ch) * 0.05).clamp(9.0, 26.0);
    let w2 = cw * 0.84;
    let white = |a: f32| rgba(1.0, 1.0, 1.0, a * fade);
    if let Some(pin) = &st.pin {
        let t = tr("Diese PIN am iPhone eingeben", "Enter this PIN on the iPhone");
        let g = p.layout(t.to_string(), FontId::proportional(base * 0.85), white(0.8), w2);
        p.galley(pos2(l.cx - g.size().x / 2.0, l.cy - ch * 0.12), g, white(0.8));
        let spaced: String = pin.chars().flat_map(|c| [c, ' ']).collect::<String>().trim_end().to_string();
        let g = p.layout_no_wrap(spaced, FontId::proportional(base * 2.6), white(1.0));
        p.galley(pos2(l.cx - g.size().x / 2.0, l.cy - ch * 0.04), g, white(1.0));
    } else {
        let g = p.layout(st.message.0.clone(), FontId::proportional(base * 1.15), white(0.95), w2);
        let y = l.cy - ch * 0.02 - g.size().y;
        p.galley(pos2(l.cx - g.size().x / 2.0, y), g, white(0.95));
        let job = egui::text::LayoutJob {
            halign: egui::Align::Center,
            ..egui::text::LayoutJob::simple(st.message.1.clone(), FontId::proportional(base * 0.8), white(0.7), w2)
        };
        let g = p.fonts_mut(|f| f.layout_job(job));
        p.galley(pos2(l.cx, l.cy + ch * 0.01), g, white(0.7));
    }
    if let (Some(t), Some(r)) = (&st.update, l.update_rect()) {
        let hov = st.update_hover;
        p.rect_filled(r, r.height() / 2.0, hex(0x8b4dff, if hov { 1.0 } else { 0.85 } * fade));
        p.text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional((r.height() * 0.4).max(9.0)), white(1.0));
    }
}

fn draw_pair(p: &Painter, l: &Layout, st: &DrawState, content: Rect, qr: &(usize, Vec<bool>), screen_r: f32) {
    let (n, mods) = (qr.0, &qr.1);
    let (cw, ch) = (content.width(), content.height());
    p.rect_filled(content, screen_r, rgba(0.0, 0.0, 0.0, 0.97));
    let wide = cw > ch * 1.1;
    let side = if wide { (ch * 0.62).min(cw * 0.42) } else { (cw * 0.62).min(ch * 0.45) };
    let q = side * 0.06;
    let (qx, qy) = if wide { (l.cx - cw * 0.44 + q, l.cy - side / 2.0) } else { (l.cx - side / 2.0, l.cy - side * 0.62) };
    p.rect_filled(r4(qx - q, qy - q, qx + side + q, qy + side + q), q, Color32::WHITE);
    let m = side / n as f32;
    for y in 0..n {
        for x in 0..n {
            if mods[y * n + x] {
                let (x0, y0) = (qx + x as f32 * m, qy + y as f32 * m);
                p.rect_filled(r4(x0, y0, x0 + m + 0.4, y0 + m + 0.4), 0.0, Color32::BLACK);
            }
        }
    }
    let base = cw.min(ch * 0.62);
    let (title_pos, body_rect) = if wide {
        let (x0, x1) = (qx + side + q + cw * 0.05, l.cx + cw * 0.46);
        (pos2(x0, qy - q), r4(x0, qy - q + base * 0.14, x1, qy + side + q))
    } else {
        let (x0, x1) = (l.cx - cw * 0.44, l.cx + cw * 0.44);
        (pos2(l.cx, qy - q - base * 0.14), r4(x0, qy + side + q + base * 0.05, x1, l.cy + ch / 2.0 - ch * 0.05))
    };
    let title = tr("Android kabellos koppeln", "Pair Android wirelessly");
    let tf = FontId::proportional((base * 0.06).max(10.0));
    if wide {
        p.text(title_pos, Align2::LEFT_TOP, title, tf, Color32::WHITE);
    } else {
        p.text(title_pos, Align2::CENTER_TOP, title, tf, Color32::WHITE);
    }
    let msg = tr(
        "Am Handy: Einstellungen → Entwickleroptionen → Kabelloses Debugging → „Gerät über QR-Code koppeln“ und diesen Code scannen.\n\nHandy und Computer müssen im selben WLAN sein.\n\nEsc oder Klick = abbrechen",
        "On the phone: Settings → Developer options → Wireless debugging → “Pair device with QR code” and scan this code.\n\nPhone and computer must be on the same Wi-Fi.\n\nEsc or click = cancel",
    );
    let mut size = (base * 0.042).max(8.0);
    loop {
        let job = egui::text::LayoutJob {
            halign: if wide { egui::Align::LEFT } else { egui::Align::Center },
            ..egui::text::LayoutJob::simple(msg.to_string(), FontId::proportional(size), rgba(1.0, 1.0, 1.0, 0.8), body_rect.width().max(1.0))
        };
        let g = p.fonts_mut(|f| f.layout_job(job));
        if g.size().y <= body_rect.height() || size <= 6.0 {
            let x = if wide { body_rect.left() } else { body_rect.center().x };
            p.galley(pos2(x, body_rect.top()), g, Color32::WHITE);
            break;
        }
        size *= 0.9;
    }
    let (c, cr) = l.pair_close();
    let hov = st.pair_hover;
    let cr = if hov { cr * 1.08 } else { cr };
    p.circle_filled(c, cr, rgba(0.46, 0.46, 0.5, if hov { 0.7 } else { 0.4 }));
    let k = cr * 0.38;
    let s = Stroke::new(cr * 0.16, rgba(1.0, 1.0, 1.0, if hov { 1.0 } else { 0.85 }));
    p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], s);
    p.line_segment([c + vec2(k, -k), c + vec2(-k, k)], s);
}

fn draw_mini_exit(p: &Painter, l: &Layout, st: &DrawState) {
    let a = st.bar_alpha;
    if a < 0.01 {
        return;
    }
    let (c, r) = l.mini_exit();
    let r = if st.mini_hover { r * 1.08 } else { r };
    p.circle_filled(c, r, rgba(0.11, 0.11, 0.13, (if st.mini_hover { 0.85 } else { 0.62 }) * a));
    p.circle_stroke(c, r - 0.5, Stroke::new(1.0, rgba(1.0, 1.0, 1.0, 0.18 * a)));
    let s = Stroke::new(1.5, rgba(1.0, 1.0, 1.0, 0.92 * a));
    let k = r * 0.42;
    let h = r * 0.26;
    for sg in [-1.0f32, 1.0] {
        let t = c + vec2(sg * k, -sg * k);
        p.line_segment([c + vec2(sg * k * 0.15, -sg * k * 0.15), t], s);
        p.line_segment([t, t + vec2(-sg * h, 0.0)], s);
        p.line_segment([t, t + vec2(0.0, sg * h)], s);
    }
}

fn arc(p: &Painter, c: Pos2, r: f32, a0: f32, a1: f32, s: Stroke) {
    let n = 18;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    p.add(EShape::line(pts, s));
}

fn draw_bar(p: &Painter, l: &Layout, st: &DrawState) {
    let a = st.bar_alpha;
    if a < 0.01 {
        return;
    }
    let c = st.fx.collapse.clamp(0.0, 1.0);
    if c > 0.001 && c < 0.999 {
        let b = Rect::from_min_max(l.bar_open.min.lerp(l.bar_closed.min, c), l.bar_open.max.lerp(l.bar_closed.max, c));
        let rad = b.width() / 2.0;
        p.rect_filled(b, rad, rgba(0.12, 0.12, 0.14, 0.5 * a));
        let ia = (1.0 - c * 1.8).max(0.0);
        if ia > 0.01 {
            draw_bar_open(p, l, st, a * ia);
        }
        return;
    }
    let b = l.bar;
    if l.collapsed {
        let a = a.max(0.35);
        p.rect_filled(b, b.width() / 2.0, rgba(0.12, 0.12, 0.14, 0.5 * a));
        let s = Stroke::new(1.4, rgba(1.0, 1.0, 1.0, 0.7 * a));
        let (cx, cy) = (b.center().x, b.center().y);
        p.line_segment([pos2(cx + 1.5, cy - 5.0), pos2(cx - 1.5, cy)], s);
        p.line_segment([pos2(cx - 1.5, cy), pos2(cx + 1.5, cy + 5.0)], s);
        return;
    }
    let rad = b.width() / 2.0;
    p.rect_filled(b, rad, rgba(0.12, 0.12, 0.14, 0.5 * a));
    p.rect_stroke(b.shrink(0.5), rad, Stroke::new(1.0, rgba(1.0, 1.0, 1.0, 0.18 * a)), egui::StrokeKind::Inside);
    p.rect_stroke(b.shrink(1.5), rad - 1.0, Stroke::new(1.0, rgba(1.0, 1.0, 1.0, 0.06 * a)), egui::StrokeKind::Inside);
    draw_bar_open(p, l, st, a);
}

fn draw_bar_open(p: &Painter, l: &Layout, st: &DrawState, a: f32) {
    let b = l.bar_open;
    if let (Some(r1), Some(r2)) = (l.button_rect_open(Button::Fullscreen), l.button_rect_open(Button::Collapse)) {
        let s = Stroke::new(1.0, rgba(1.0, 1.0, 1.0, 0.12 * a));
        p.line_segment([pos2(b.left() + 13.0, r1.bottom() + 4.0), pos2(b.right() - 13.0, r1.bottom() + 4.0)], s);
        p.line_segment([pos2(b.left() + 13.0, r2.top() - 3.0), pos2(b.right() - 13.0, r2.top() - 3.0)], s);
    }
    // Fensterknöpfe in Ampelfarben: rot = beenden, gelb = minimieren, grün = Vollbild
    let tl_a = st.fx.tl.clamp(0.0, 1.0);
    for (btn, rgb) in [(Button::Close, 0xff5f57), (Button::Minimize, 0xfebc2e), (Button::Fullscreen, 0x28c840)] {
        let Some(r) = l.button_rect_open(btn) else { continue };
        let c = r.center();
        let pr = st.fx.press[button_index(btn)];
        let d = 6.5 * (1.0 - 0.14 * pr);
        p.circle_filled(c, d, hex(rgb, a));
        p.circle_stroke(c, d - 0.5, Stroke::new(1.0, rgba(0.0, 0.0, 0.0, 0.18 * a)));
        if tl_a > 0.01 {
            let s = Stroke::new(1.3, rgba(0.0, 0.0, 0.0, 0.6 * a * tl_a));
            let k = 2.7;
            match btn {
                Button::Close => {
                    p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], s);
                    p.line_segment([c + vec2(k, -k), c + vec2(-k, k)], s);
                }
                Button::Minimize => {
                    p.line_segment([c + vec2(-k * 1.2, 0.0), c + vec2(k * 1.2, 0.0)], s);
                }
                _ => {
                    let inward = st.fullscreen_on;
                    for sg in [-1.0f32, 1.0] {
                        let tip = if inward { 0.6 } else { 3.0 };
                        let ap = c + vec2(sg * tip, -sg * tip);
                        let leg = if inward { -3.2 } else { 3.2 };
                        let bp = ap + vec2(-sg * leg, 0.0);
                        let ep = ap + vec2(0.0, sg * leg);
                        p.add(EShape::convex_polygon(vec![ap, bp, ep], s.color, Stroke::NONE));
                    }
                }
            }
        }
    }
    let w = 1.5;
    for btn in BUTTONS {
        if matches!(btn, Button::Close | Button::Minimize | Button::Fullscreen) {
            continue;
        }
        let Some(r) = l.button_rect_open(btn) else { continue };
        let c = r.center();
        let u = 7.5;
        let bi = button_index(btn);
        let hv = st.fx.hover[bi].clamp(0.0, 1.0);
        let pr = st.fx.press[bi];
        if hv > 0.01 {
            let hr = 15.0 * (0.7 + 0.3 * hv) * (1.0 - 0.06 * pr);
            p.circle_filled(c, hr, rgba(1.0, 1.0, 1.0, (0.14 + 0.08 * pr.clamp(0.0, 1.0)) * a * hv));
        }
        let ks = 1.0 - 0.14 * pr;
        let u = u * ks;
        let off = btn == Button::Rotate && !st.can_rotate;
        let ia = if off { 0.3 } else { 0.82 + 0.18 * hv } * a;
        let col = rgba(1.0, 1.0, 1.0, ia);
        let s = Stroke::new(w, col);
        let (cx, cy) = (c.x, c.y);
        match btn {
            Button::Pause => {
                let pz = st.fx.pause.clamp(0.0, 1.0);
                if pz > 0.01 {
                    let k = u * 0.75 * (0.6 + 0.4 * pz);
                    let tri = vec![pos2(cx - k * 0.55, cy - k), pos2(cx + k, cy), pos2(cx - k * 0.55, cy + k)];
                    p.add(EShape::convex_polygon(tri, with_alpha(col, pz), Stroke::NONE));
                }
                if pz < 0.99 {
                    let q = 1.0 - pz;
                    let bw = u * 0.32;
                    let hh = u * 0.75 * (0.6 + 0.4 * q);
                    for x in [cx - u * 0.38, cx + u * 0.38] {
                        p.rect_filled(r4(x - bw / 2.0, cy - hh, x + bw / 2.0, cy + hh), bw * 0.35, with_alpha(col, q));
                    }
                }
            }
            Button::Volume => {
                let x = cx - u * 0.55;
                let pts = vec![
                    pos2(x - u * 0.45, cy - u * 0.3),
                    pos2(x - u * 0.1, cy - u * 0.3),
                    pos2(x + u * 0.35, cy - u * 0.75),
                    pos2(x + u * 0.35, cy + u * 0.75),
                    pos2(x - u * 0.1, cy + u * 0.3),
                    pos2(x - u * 0.45, cy + u * 0.3),
                    pos2(x - u * 0.45, cy - u * 0.3),
                ];
                p.add(EShape::line(pts, s));
                if st.muted || st.volume <= 0.0 {
                    let k = u * 0.3;
                    let m = pos2(x + u * 1.05, cy);
                    p.line_segment([m + vec2(-k, -k), m + vec2(k, k)], s);
                    p.line_segment([m + vec2(k, -k), m + vec2(-k, k)], s);
                } else {
                    if st.volume > 0.05 {
                        arc(p, pos2(x + u * 0.35, cy), u * 0.45, -45.0, 45.0, s);
                    }
                    if st.volume > 0.5 {
                        arc(p, pos2(x + u * 0.35, cy), u * 0.85, -45.0, 45.0, s);
                    }
                }
                let bw = 18.0;
                let by = r.bottom() - 5.0;
                p.line_segment([pos2(cx - bw / 2.0, by), pos2(cx + bw / 2.0, by)], Stroke::new(2.0, rgba(1.0, 1.0, 1.0, 0.18 * a)));
                p.line_segment(
                    [pos2(cx - bw / 2.0, by), pos2(cx - bw / 2.0 + bw * st.fx.volume.clamp(0.0, 1.0), by)],
                    Stroke::new(2.0, col),
                );
            }
            Button::Settings => {
                let k = u * 0.95;
                let rr = u * 0.26;
                for (dy, kx) in [(-0.62f32, 0.35f32), (0.0, -0.4), (0.62, 0.1)] {
                    let y = cy + dy * u;
                    let x = cx + kx * u;
                    p.line_segment([pos2(cx - k, y), pos2(x - rr, y)], s);
                    p.line_segment([pos2(x + rr, y), pos2(cx + k, y)], s);
                    p.circle_stroke(pos2(x, y), rr, s);
                }
            }
            Button::Rotate => {
                arc(p, c, u * 0.75, -60.0, 210.0, s);
                let an = (-60.0f32).to_radians();
                let e = c + vec2(an.cos(), an.sin()) * u * 0.75;
                p.line_segment([e, e + vec2(-u * 0.5, -u * 0.05)], s);
                p.line_segment([e, e + vec2(u * 0.05, u * 0.5)], s);
            }
            Button::Disconnect => {
                arc(p, c + vec2(0.0, u * 0.1), u * 0.8, -55.0, 235.0, s);
                p.line_segment([pos2(cx, cy - u * 0.95), pos2(cx, cy - u * 0.05)], s);
            }
            Button::Mini => {
                let (hw, hh) = (u * 0.95, u * 0.72);
                p.rect_stroke(r4(cx - hw, cy - hh, cx + hw, cy + hh), u * 0.22, s, egui::StrokeKind::Middle);
                p.rect_filled(r4(cx + hw * 0.05, cy + hh * 0.05, cx + hw - u * 0.22, cy + hh - u * 0.2), u * 0.12, col);
            }
            Button::Collapse => {
                let k = u * 0.5;
                p.line_segment([pos2(cx - k * 0.5, cy - k), pos2(cx + k * 0.5, cy)], s);
                p.line_segment([pos2(cx + k * 0.5, cy), pos2(cx - k * 0.5, cy + k)], s);
            }
            Button::Minimize | Button::Close | Button::Fullscreen => {}
        }
    }
}

pub fn tooltip_text(btn: Button, st: &DrawState, collapsed: bool) -> String {
    match btn {
        Button::Minimize => tr("Minimieren", "Minimize").into(),
        Button::Close => tr("Beenden", "Quit").into(),
        Button::Fullscreen if st.fullscreen_on => tr("Vollbild beenden (Esc)", "Exit full screen (Esc)").into(),
        Button::Fullscreen => format!("{} (F11)", tr("Vollbild", "Full screen")),
        Button::Pause if st.paused => tr("Fortsetzen (Leertaste)", "Resume (Space)").into(),
        Button::Pause => tr("Pause (Leertaste)", "Pause (Space)").into(),
        Button::Rotate if st.can_rotate => tr("Drehen", "Rotate").into(),
        Button::Rotate => tr("Drehen (nur bei Fotos/Videos)", "Rotate (photos/videos only)").into(),
        Button::Volume if st.muted => tr("Ton an · Mausrad: Lautstärke", "Sound on · Mouse wheel: volume").into(),
        Button::Volume => tr("Ton aus · Mausrad: Lautstärke", "Sound off · Mouse wheel: volume").into(),
        Button::Settings => tr("Einstellungen", "Settings").into(),
        Button::Mini => st.mini_tip.clone(),
        Button::Disconnect => tr("Verbindung trennen", "Disconnect").into(),
        Button::Collapse if collapsed => tr("Leiste ausklappen", "Expand bar").into(),
        Button::Collapse => tr("Leiste einklappen", "Collapse bar").into(),
    }
}

fn draw_tooltip(p: &Painter, l: &Layout, st: &DrawState) {
    let Some((btn, a)) = st.tooltip else { return };
    let a = a * st.bar_alpha;
    if a < 0.02 {
        return;
    }
    let Some(r) = l.button_rect(btn) else { return };
    let t = tooltip_text(btn, st, l.collapsed);
    let g = p.layout_no_wrap(t, FontId::proportional(12.0), rgba(1.0, 1.0, 1.0, 0.95 * a));
    let (pw, ph) = (g.size().x + 28.0, 26.0);
    let cy = r.center().y;
    let right = l.bar.left() - 8.0 + (1.0 - a.min(1.0)) * 6.0;
    let bx = r4(right - pw, cy - ph / 2.0, right, cy + ph / 2.0);
    p.rect_filled(bx, ph / 2.0, rgba(0.12, 0.12, 0.14, 0.92 * a));
    p.rect_stroke(bx.shrink(0.5), ph / 2.0, Stroke::new(1.0, rgba(1.0, 1.0, 1.0, 0.16 * a)), egui::StrokeKind::Inside);
    p.galley(bx.center() - g.size() / 2.0, g, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_bildschirm_anpassen_handy_mittig() {
        for work in [Rect::from_min_max(pos2(0.0, 32.0), pos2(1920.0, 1032.0)), Rect::from_min_max(pos2(-2560.0, 0.0), pos2(0.0, 1400.0))] {
            for landscape in [false, true] {
                let ratio = Shape::DEFAULT.ratio();
                let pw = Layout::fit_phone_w(work.width(), work.height(), ratio, landscape);
                let (w, h) = Layout::window_size(pw, ratio, landscape);
                let size = vec2(w.min(work.width()), h.min(work.height()));
                let p = Layout::centered_pos(work, size);
                assert!(p.x >= work.left() - 0.01 && p.x + size.x <= work.right() + 0.01);
                assert!(p.y >= work.top() - 0.01 && p.y + size.y <= work.bottom() + 0.01);
                let l = Layout::new(size.x, size.y, pw, Shape::DEFAULT, landscape, false, false);
                assert!((p.x + l.cx - work.center().x).abs() < 0.5, "quer={landscape}");
                assert!((p.y + l.cy - work.center().y).abs() < 0.5, "quer={landscape}");
            }
        }
    }

    #[test]
    fn layout_wie_unter_windows() {
        let s = Shape::DEFAULT;
        let (w, h) = Layout::window_size(300.0, s.ratio(), false);
        let pw = Layout::phone_w_from_window(w, h, s.ratio(), false);
        assert!((pw - 300.0).abs() < 0.5);
        let l = Layout::new(w, h, pw, s, false, false, false);
        assert!(l.button_at(l.bar_open.center()).is_some());
        assert_eq!(l.hit_test(pos2(l.cx, l.cy), None), Hit::Caption);
        assert!(matches!(l.hit_test(pos2(l.phone_box().right() + 2.0, l.phone_box().bottom() + 2.0), None), Hit::Resize(10)));
    }

    #[test]
    fn zuschneiden_und_umriss() {
        let sq = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)];
        let big = [pos2(-5.0, 5.0), pos2(15.0, 5.0), pos2(15.0, 20.0), pos2(-5.0, 20.0)];
        let c = clip_convex(&big, &sq);
        let (mut minx, mut maxx, mut miny) = (f32::MAX, f32::MIN, f32::MAX);
        for p in &c {
            minx = minx.min(p.x);
            maxx = maxx.max(p.x);
            miny = miny.min(p.y);
        }
        assert!((minx - 0.0).abs() < 1e-3 && (maxx - 10.0).abs() < 1e-3 && (miny - 5.0).abs() < 1e-3);
        let pts = rr_points(Rect::from_min_size(Pos2::ZERO, vec2(100.0, 200.0)), 2.0, 20.0);
        assert!(pts.iter().all(|p| p.x >= -0.01 && p.x <= 100.01 && p.y >= -0.01 && p.y <= 200.01));
    }

    #[test]
    fn duo_bildschirm_passt_in_den_rahmen() {
        let m = crate::modelle::finden("iPhone19,4").unwrap();
        let s = Shape { style: m.style, aspect: m.aussen.aspect(), model: Some(m), inner: false, color: None };
        let (w, h) = Layout::window_size(300.0, s.ratio(), false);
        let l = Layout::new(w, h, 300.0, s, false, false, false);
        let sr = l.screen_rect();
        assert!((sr.height() / sr.width() - m.aussen.aspect()).abs() < 0.01);
        assert!(l.phone_box().contains_rect(sr));
    }

    #[test]
    fn praesentation_handy_hochkant_und_quer() {
        // 1920 × 1080, Gehäuse doppelt so hoch wie breit: Höhe begrenzt (88 %)
        let pw = Layout::present_phone_w(1920.0, 1080.0, 2.0, false);
        assert!((pw * 2.0 - 1080.0 * 0.88).abs() < 0.01);
        // sehr schmaler Monitor: Breite begrenzt (Einblendzone der Leiste frei, aber mindestens 60 %)
        assert!((Layout::present_phone_w(800.0, 2000.0, 2.0, false) - (800.0 - 2.0 * NEAR_BAR)).abs() < 0.01);
        assert!((Layout::present_phone_w(400.0, 1080.0, 2.0, false) - 240.0).abs() < 0.01);
        // quer: Gehäusehöhe liegt waagerecht
        let pw = Layout::present_phone_w(1920.0, 1080.0, 2.1, true);
        assert!(pw * 2.1 <= 1920.0 * 0.9 + 0.01 && pw <= 1080.0 * 0.88 + 0.01);
        assert!(Layout::present_phone_w(0.0, 0.0, 2.0, false) >= 1.0);
    }

    #[test]
    fn praesentation_quer_ueberdeckt_leiste_nicht() {
        // logische Größen, auch bei hoher Skalierung (z. B. 1920 × 1080 bei 150 % = 1280 × 720)
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (1093.0, 614.0), (960.0, 540.0)] {
            let s = Shape::DEFAULT;
            let pw = Layout::present_phone_w(w, h, s.ratio(), true);
            let mut l = Layout::new(w, h, pw, s, true, false, false);
            l.set_present();
            let b = l.phone_box();
            assert!(b.right() <= l.bar_open.left(), "{w}x{h}: {} > {}", b.right(), l.bar_open.left());
            assert!(!l.near_bar(pos2(b.right() - 1.0, l.cy)));
        }
    }

    #[test]
    fn praesentation_layout_mittig() {
        let s = Shape::DEFAULT;
        let pw = Layout::present_phone_w(1707.0, 960.0, s.ratio(), false);
        let mut l = Layout::new(1707.0, 960.0, pw, s, false, false, false);
        l.set_present();
        assert_eq!((l.cx, l.cy), (853.5, 480.0));
        // Leiste am rechten Rand wie im Vollbild, ganz im Fenster
        assert!(l.bar_open.right() <= 1707.0 && l.bar_open.left() > 1707.0 - 140.0);
        assert_eq!(l.bar.left(), l.bar_open.left());
        assert!(l.phone_h <= 960.0 * 0.88 + 0.01);
        // kein Ziehen / Größe ändern, Leiste nur am rechten Rand
        assert_eq!(l.hit_test(pos2(l.cx, l.cy), None), Hit::Client);
        assert!(l.near_bar(pos2(1700.0, 480.0)));
        assert!(!l.near_bar(pos2(853.0, 480.0)));
    }

    #[test]
    fn praesentation_hintergrund() {
        // schwarz: einfarbig; dunkel: Mitte ≈ Grundfarbe, Ecken dunkler (Vignette)
        let img = present_bg_image(64, 36, 2);
        assert!(img.pixels().iter().all(|c| *c == Color32::BLACK));
        let img = present_bg_image(64, 36, 0);
        let mid = img[(32, 18)];
        let corner = img[(0, 0)];
        assert!((mid.r() as i32 - 0x1c).abs() <= 1 && (mid.b() as i32 - 0x1e).abs() <= 1);
        assert!(corner.r() < mid.r());
        // SynqX: in der Mitte deutlich lila (Blau und Rot über Grün)
        let img = present_bg_image(64, 36, 1);
        let mid = img[(32, 18)];
        assert!(mid.b() > mid.g() + 20 && mid.r() > mid.g() + 10, "{mid:?}");
        assert_eq!(img.resolution(), [64, 36]);
    }

    #[test]
    fn leistungsanzeige_schrift() {
        // dezent: höchstens 12 Punkte, im Mini-Modus kleiner
        let normal = perf_font_size(360.0, false);
        assert!((8.5..=12.0).contains(&normal));
        assert!(perf_font_size(360.0, true) < normal);
        assert_eq!(perf_font_size(4000.0, false), 12.0);
    }
}
