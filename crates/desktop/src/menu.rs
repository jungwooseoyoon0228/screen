//! Einstellungsmenü, Tastenkürzel-Seite und Einrichtungshilfe (Linux).
//!
//! Inhalt und Reihenfolge wie unter Windows (Gerät, Bild, Verhalten, Fenster, Verbindungen, Hilfe),
//! dargestellt als dunkle Glas-Karte über dem Handy-Bildschirm.

use egui::{pos2, vec2, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui};

use airplay::lang::{lang, tr, Lang};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Close,
    /// Auswahl: (Zeile, Option) – Zeilen wie unter Windows (MENU_ROWS)
    Choice(u8, u8),
    Color(usize),
    Name(String),
    Forget,
    PairAndroid,
    OpenFile,
    OpenFolder,
    ResetSize,
    FitScreen,
    Page(u8),
    MiniKey,
    /// Präsentationsmodus starten / beenden (linker Teil der Zeile)
    PresentStart,
    /// Tastenkürzel für den Präsentationsmodus neu festlegen (rechter Teil der Zeile)
    PresentKey,
    Setup,
    Report,
    SetupBack,
    SetupNext,
}

#[derive(Clone, Debug)]
pub struct MenuState {
    /// 0 = Einstellungen, 1 = Tastenkürzel, 2 = Einrichtungshilfe
    pub page: u8,
    pub name: String,
    pub note: String,
    /// wartet auf ein neues Tastenkürzel (für den Mini-Modus bzw. mit `capture_present` für die Präsentation)
    pub capture: bool,
    /// das Kürzel, auf das gewartet wird, ist das des Präsentationsmodus
    pub capture_present: bool,
    pub step: u8,
}

/// Was das Menü anzeigen soll (aus dem App-Zustand)
pub struct Info<'a> {
    pub chosen: [u8; ROWS_N],
    pub model: Option<&'a str>,
    pub colors: Vec<(&'a str, u32)>,
    pub color: Option<&'a str>,
    pub mini_key: String,
    /// Tastenkürzel des Präsentationsmodus (Anzeige, z. B. „Strg + P“)
    pub present_key: String,
    /// Präsentationsmodus ist an (Zeile heißt dann „Präsentation beenden“)
    pub present_on: bool,
    pub airplay_name: String,
    pub has_android: bool,
}

pub const SETUP_STEPS: u8 = 3;

/// Anzahl der Zeilen mit Auswahlknöpfen (die ersten 9 kommen aus `Settings::menu_choices`)
pub const ROWS_N: usize = 12;

const ROWS_DE: [(&str, &[&str]); ROWS_N] = [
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
const ROWS_EN: [(&str, &[&str]); ROWS_N] = [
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

const ROWS_KO: [(&str, &[&str]); ROWS_N] = [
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

fn rows() -> &'static [(&'static str, &'static [&'static str]); ROWS_N] {
    match lang() {
        Lang::En => &ROWS_EN,
        Lang::Ko => &ROWS_KO,
        Lang::De => &ROWS_DE,
    }
}

/// Tastenkürzel: (was es macht, Taste). `mini`/`present` = gewählte Kürzel für Mini- und Präsentationsmodus.
pub fn shortcuts(mini: &str, present: &str) -> Vec<(&'static str, String)> {
    let ctrl = tr("Strg", "Ctrl");
    let mut v: Vec<(&'static str, String)> = vec![
        (tr("Pause / Fortsetzen", "Pause / resume"), tr("Leertaste", "Space").into()),
        (
            tr("Vollbild", "Full screen"),
            tr("F11 · Doppelklick", "F11 · Double-click").into(),
        ),
        (tr("Vollbild / Präsentation / Menü verlassen", "Exit full screen / presentation / menu"), "Esc".into()),
        (tr("Größer / kleiner", "Bigger / smaller"), format!("{ctrl} + {}", tr("Mausrad", "Wheel"))),
        (tr("An Bildschirm anpassen", "Fit to screen"), format!("{ctrl} + F")),
        (tr("Fenstergröße zurücksetzen", "Reset window size"), format!("{ctrl} + 0")),
        (tr("Mini-Modus an / aus", "Mini mode on / off"), mini.to_string()),
        (tr("Mini-Modus verlassen", "Exit mini mode"), tr("Doppelklick", "Double-click").into()),
        (tr("Präsentationsmodus an / aus", "Presentation mode on / off"), present.to_string()),
        (tr("Einstellungen", "Settings"), format!("{ctrl} + ,")),
        (tr("Lautstärke", "Volume"), tr("Mausrad auf 🔊", "Wheel on 🔊").into()),
        (tr("Ton an / aus", "Mute / unmute"), "M".into()),
        (tr("Leistungsanzeige an / aus", "Performance overlay on / off"), format!("{ctrl} + I")),
        (tr("Immer im Vordergrund an / aus", "Always on top on / off"), format!("{ctrl} + T")),
    ];
    v.shrink_to_fit();
    v
}

const PANEL: Color32 = Color32::from_rgba_premultiplied(26, 26, 30, 240);
const CARD: Color32 = Color32::from_rgba_premultiplied(48, 48, 54, 255);
const BLUE: Color32 = Color32::from_rgb(0x0a, 0x84, 0xff);

fn header(ui: &mut Ui, t: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(t.to_uppercase()).size(11.0).color(Color32::from_gray(150)));
    ui.add_space(2.0);
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(CARD).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
}

/// Segment-Auswahl wie bei iOS; gibt die neu gewählte Option zurück
fn segments(ui: &mut Ui, opts: &[&str], chosen: u8) -> Option<u8> {
    let mut pick = None;
    let w = ui.available_width();
    let h = 28.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(28, 28, 32));
    let n = opts.len().max(1) as f32;
    let cw = (w - 4.0) / n;
    for (i, o) in opts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 2.0 + cw * i as f32, rect.top() + 2.0), vec2(cw, h - 4.0));
        let resp = ui.interact(r, ui.scope_id().with(("seg", o, i)), Sense::click());
        let on = chosen as usize == i;
        if on {
            ui.painter().rect_filled(r, 6.0, Color32::from_rgb(92, 92, 100));
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 6.0, Color32::from_rgb(52, 52, 58));
        }
        let size = if o.chars().count() > 12 { 10.5 } else { 12.0 };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *o, FontId::proportional(size), Color32::WHITE);
        if resp.clicked() && !on {
            pick = Some(i as u8);
        }
    }
    pick
}

/// Schalter (iOS-Stil); gibt true zurück, wenn umgeschaltet wurde
fn switch(ui: &mut Ui, label: &str, on: bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(Color32::WHITE));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 26.0), Sense::click());
            let t = ui.ctx().animate_bool(resp.id, on);
            let bg = Color32::from_rgb(60, 60, 66).lerp_to_gamma(Color32::from_rgb(0x30, 0xd1, 0x58), t);
            ui.painter().rect_filled(rect, 13.0, bg);
            let x = rect.left() + 13.0 + t * 18.0;
            ui.painter().circle_filled(pos2(x, rect.center().y), 11.0, Color32::WHITE);
            clicked = resp.clicked();
        });
    });
    clicked
}

fn row_button(ui: &mut Ui, label: &str, right: Option<&str>) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect.expand2(vec2(6.0, 0.0)), 6.0, Color32::from_white_alpha(14));
    }
    ui.painter().text(pos2(rect.left(), rect.center().y), egui::Align2::LEFT_CENTER, label, FontId::proportional(14.0), BLUE);
    if let Some(r) = right {
        ui.painter().text(pos2(rect.right(), rect.center().y), egui::Align2::RIGHT_CENTER, r, FontId::proportional(13.0), Color32::from_gray(160));
    }
    resp.clicked()
}

/// Zeile mit zwei Teilen: links eine Aktion (blau), rechts ein Wert, der sich per Klick ändern lässt
/// (grau, z. B. ein Tastenkürzel). Gibt zurück, welcher Teil geklickt wurde.
/// `right`: Text rechts, bei Platzmangel die nächstkürzere Form (die letzte wird notfalls abgeschnitten,
/// überdeckt aber nie die Beschriftung links)
fn split_row(ui: &mut Ui, label: &str, right: &[String]) -> (bool, bool) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let split = rect.left() + w * 0.58;
    let left_r = Rect::from_min_max(rect.min, pos2(split, rect.bottom()));
    let right_r = Rect::from_min_max(pos2(split, rect.top()), rect.max);
    let l = ui.interact(left_r, ui.scope_id().with(("split-l", label)), Sense::click());
    let r = ui.interact(right_r, ui.scope_id().with(("split-r", label)), Sense::click());
    for (resp, area) in [(&l, left_r.expand2(vec2(6.0, 0.0))), (&r, right_r.expand2(vec2(6.0, 0.0)))] {
        if resp.hovered() {
            ui.painter().rect_filled(area, 6.0, Color32::from_white_alpha(14));
        }
    }
    let lg = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(14.0), BLUE);
    let min_left = (rect.left() + lg.size().x + 12.0).min(rect.right());
    let avail = rect.right() - min_left;
    ui.painter().galley(pos2(rect.left(), rect.center().y - lg.size().y / 2.0), lg, BLUE);
    let gray = Color32::from_gray(160);
    let mut galley = None;
    for t in right {
        let g = ui.painter().layout_no_wrap(t.clone(), FontId::proportional(13.0), gray);
        let fits = g.size().x <= avail;
        galley = Some(g);
        if fits {
            break;
        }
    }
    if let Some(g) = galley {
        // passt auch die kürzeste Form nicht: Anfang zeigen, Ende abschneiden
        let x = (rect.right() - g.size().x).max(min_left);
        let clip = Rect::from_min_max(pos2(min_left, rect.top()), rect.max);
        ui.painter().with_clip_rect(clip).galley(pos2(x, rect.center().y - g.size().y / 2.0), g, gray);
    }
    (l.clicked(), r.clicked())
}

const MENU_ID: &str = "synqx-menu";

/// Ebene, auf der das Menü liegt (für die Minimier-Animation)
pub fn layer_id() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, egui::Id::unique(MENU_ID))
}

/// Menü zeichnen. Gibt die gewählten Aktionen und das Rechteck der Karte zurück.
pub fn show(ctx: &egui::Context, area: Rect, m: &mut MenuState, info: &Info, alpha: f32) -> (Vec<Action>, Rect) {
    let mut acts = vec![];
    let width = match m.page {
        1 => 400.0f32,
        _ => 320.0,
    }
    .min(area.width() - 8.0)
    .max(160.0);
    let max_h = (area.height() - 8.0).max(120.0);
    let resp = egui::Area::new(egui::Id::unique(MENU_ID))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(area.center().x - width / 2.0, area.top() + 4.0))
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            ui.set_max_width(width);
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(30)))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(width - 28.0);
                    ui.style_mut().visuals.override_text_color = Some(Color32::WHITE);
                    // Kopf: Titel, links „Zurück“, rechts ×
                    ui.horizontal(|ui| {
                        if m.page == 1 && ui.add(egui::Label::new(RichText::new("‹ ").size(20.0).color(BLUE)).sense(Sense::click())).clicked() {
                            acts.push(Action::Page(0));
                        }
                        let title = match m.page {
                            1 => tr("Tastenkürzel", "Keyboard shortcuts"),
                            2 => tr("Einrichtung", "Setup"),
                            _ => tr("Einstellungen", "Settings"),
                        };
                        ui.label(RichText::new(title).size(20.0).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                            ui.painter().circle_filled(r.center(), 13.0, Color32::from_white_alpha(if resp.hovered() { 50 } else { 30 }));
                            let k = 4.5;
                            let s = Stroke::new(1.6, Color32::from_gray(220));
                            ui.painter().line_segment([r.center() + vec2(-k, -k), r.center() + vec2(k, k)], s);
                            ui.painter().line_segment([r.center() + vec2(k, -k), r.center() + vec2(-k, k)], s);
                            if resp.clicked() {
                                acts.push(Action::Close);
                            }
                        });
                    });
                    ui.add_space(6.0);
                    let inner_h = max_h - 70.0;
                    egui::ScrollArea::vertical().max_height(inner_h.max(80.0)).auto_shrink([false, true]).show(ui, |ui| match m.page {
                        1 => keys_page(ui, info),
                        2 => setup_page(ui, m, info, &mut acts),
                        _ => settings_page(ui, m, info, &mut acts),
                    });
                    if !m.note.is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new(&m.note).size(12.0).color(Color32::from_gray(190)));
                    }
                });
        });
    (acts, resp.response.rect)
}

fn settings_page(ui: &mut Ui, m: &mut MenuState, info: &Info, acts: &mut Vec<Action>) {
    let rows = rows();
    header(ui, tr("Gerät", "Device"));
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Name", "Name"));
            let r = ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(f32::INFINITY).char_limit(40));
            if m.name.contains(',') {
                m.name = m.name.replace(',', "");
            }
            if r.lost_focus() {
                let n = m.name.trim().to_string();
                if !n.is_empty() && n != info.airplay_name {
                    acts.push(Action::Name(n));
                }
            }
        });
        ui.separator();
        match (info.model, info.colors.is_empty()) {
            (Some(name), false) => {
                ui.label(RichText::new(format!("{} {name}", tr("Rahmen:", "Frame:"))).size(12.0).color(Color32::from_gray(170)));
                ui.horizontal_wrapped(|ui| {
                    for (i, (cname, rgb)) in info.colors.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                        let c = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, *rgb as u8);
                        ui.painter().circle_filled(r.center(), 11.0, c);
                        if info.color == Some(*cname) {
                            ui.painter().circle_stroke(r.center(), 13.0, Stroke::new(2.0, BLUE));
                        }
                        if resp.on_hover_text(*cname).clicked() {
                            acts.push(Action::Color(i));
                        }
                    }
                });
            }
            _ => {
                ui.label(RichText::new(tr("Passend zum iPhone, sobald es verbunden ist", "Matches your iPhone once it is connected")).size(12.0).color(Color32::from_gray(170)));
            }
        }
    });
    header(ui, tr("Bild", "Picture"));
    card(ui, |ui| {
        for row in [0u8, 1, 2, 7] {
            let (label, opts) = rows[row as usize];
            ui.label(label);
            if let Some(o) = segments(ui, opts, info.chosen[row as usize]) {
                acts.push(Action::Choice(row, o));
            }
            ui.add_space(4.0);
        }
        // Leistungsanzeige (an bei Option 1)
        let on = info.chosen[10] == 1;
        if switch(ui, rows[10].0, on) {
            acts.push(Action::Choice(10, if on { 0 } else { 1 }));
        }
    });
    header(ui, tr("Verhalten", "Behavior"));
    card(ui, |ui| {
        let (label, opts) = rows[3];
        ui.label(label);
        if let Some(o) = segments(ui, opts, info.chosen[3]) {
            acts.push(Action::Choice(3, o));
        }
        ui.add_space(4.0);
        // Schalter: Fotos drehen (an bei Option 1), PIN (an bei 0), Updates (an bei 0)
        for (row, on_is_zero, label) in [
            (4u8, false, tr("Fotos & Videos passend drehen", "Rotate photos & videos to fit")),
            (5, true, tr("PIN beim ersten Verbinden", "PIN on first connection")),
            (6, true, tr("Nach Updates suchen", "Check for updates")),
        ] {
            let c = info.chosen[row as usize];
            let on = if on_is_zero { c == 0 } else { c == 1 };
            if switch(ui, label, on) {
                acts.push(Action::Choice(row, if c == 0 { 1 } else { 0 }));
            }
        }
        let (label, opts) = rows[8];
        ui.label(label);
        if let Some(o) = segments(ui, opts, info.chosen[8]) {
            acts.push(Action::Choice(8, o));
        }
    });
    header(ui, tr("Fenster", "Window"));
    card(ui, |ui| {
        if row_button(ui, tr("An Bildschirm anpassen", "Fit to screen"), None) {
            acts.push(Action::FitScreen);
        }
        if row_button(ui, tr("Fenstergröße zurücksetzen", "Reset window size"), None) {
            acts.push(Action::ResetSize);
        }
        // Immer im Vordergrund (an bei Option 1)
        let on = info.chosen[11] == 1;
        if switch(ui, rows[11].0, on) {
            acts.push(Action::Choice(11, if on { 0 } else { 1 }));
        }
        let key = if m.capture && !m.capture_present { tr("Taste drücken …", "Press keys …").to_string() } else { info.mini_key.clone() };
        if row_button(ui, tr("Mini-Modus-Kürzel", "Mini mode shortcut"), Some(&key)) {
            acts.push(Action::MiniKey);
        }
        // Präsentationsmodus: links starten/beenden, rechts Kürzel ändern
        // lange Kürzel (z. B. „Strg + Umschalt + P“): erst ohne Pfeil, dann ohne Leerzeichen um „+“
        let keys = if m.capture && m.capture_present {
            vec![tr("Taste drücken …", "Press keys …").to_string()]
        } else {
            vec![format!("{}  ›", info.present_key), info.present_key.clone(), info.present_key.replace(" + ", "+")]
        };
        let label = if info.present_on { tr("Präsentation beenden", "Exit presentation") } else { tr("Präsentationsmodus", "Presentation mode") };
        let (start, change) = split_row(ui, label, &keys);
        if start {
            acts.push(Action::PresentStart);
        }
        if change {
            acts.push(Action::PresentKey);
        }
        let (label, opts) = rows[9];
        ui.label(RichText::new(label).size(12.0).color(Color32::from_gray(170)));
        if let Some(o) = segments(ui, opts, info.chosen[9]) {
            acts.push(Action::Choice(9, o));
        }
        ui.add_space(4.0);
        if row_button(ui, tr("Tastenkürzel", "Keyboard shortcuts"), Some("›")) {
            acts.push(Action::Page(1));
        }
    });
    header(ui, tr("Verbindungen", "Connections"));
    card(ui, |ui| {
        if info.has_android && row_button(ui, tr("Android kabellos koppeln …", "Pair Android wirelessly …"), None) {
            acts.push(Action::PairAndroid);
        }
        if row_button(ui, tr("Gekoppelte iPhones vergessen", "Forget paired iPhones"), None) {
            acts.push(Action::Forget);
        }
    });
    header(ui, tr("Hilfe", "Help"));
    card(ui, |ui| {
        if row_button(ui, tr("Einrichtungshilfe", "Setup guide"), None) {
            acts.push(Action::Setup);
        }
        if row_button(ui, tr("Fehlerbericht erstellen …", "Create error report …"), None) {
            acts.push(Action::Report);
        }
        if row_button(ui, tr("Einstellungsdatei öffnen", "Open settings file"), None) {
            acts.push(Action::OpenFile);
        }
        if row_button(ui, tr("Protokoll-Ordner öffnen", "Open log folder"), None) {
            acts.push(Action::OpenFolder);
        }
    });
    ui.add_space(4.0);
    ui.label(RichText::new(format!("SynqX {}", crate::update::VERSION)).size(11.0).color(Color32::from_gray(120)));
}

fn keys_page(ui: &mut Ui, info: &Info) {
    card(ui, |ui| {
        for (i, (what, key)) in shortcuts(&info.mini_key, &info.present_key).iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.label(*what);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::new().fill(Color32::from_rgb(70, 70, 78)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
                        ui.label(RichText::new(key).size(12.0));
                    });
                });
            });
        }
    });
}

/// Einrichtungshilfe für Linux: gleiches Netz, Firewall, am iPhone verbinden
fn setup_page(ui: &mut Ui, m: &mut MenuState, info: &Info, acts: &mut Vec<Action>) {
    let (title, text) = match m.step {
        0 => (
            tr("1  Gleiches Netzwerk", "1  Same network"),
            tr(
                "iPhone und Computer müssen im selben WLAN sein (oder das iPhone per USB-Kabel mit eingeschaltetem „Persönlicher Hotspot“).\n\nGast-WLANs und manche Firmen-Netze blockieren die Gerätesuche.",
                "iPhone and computer must be on the same Wi-Fi (or the iPhone on a USB cable with “Personal Hotspot” turned on).\n\nGuest Wi-Fi and some company networks block device discovery.",
            )
            .to_string(),
        ),
        1 => (
            tr("2  Firewall", "2  Firewall"),
            tr(
                "Ist eine Firewall aktiv (z. B. ufw oder firewalld), braucht AirPlay die Ports 5353/UDP (Gerätesuche), 7000–7100/TCP und UDP.\n\nBeispiel ufw:\nsudo ufw allow 5353/udp\nsudo ufw allow 7000:7100/tcp\nsudo ufw allow 7000:7100/udp",
                "If a firewall is active (e.g. ufw or firewalld), AirPlay needs ports 5353/UDP (discovery), 7000–7100/TCP and UDP.\n\nExample ufw:\nsudo ufw allow 5353/udp\nsudo ufw allow 7000:7100/tcp\nsudo ufw allow 7000:7100/udp",
            )
            .to_string(),
        ),
        _ => (
            tr("3  Am iPhone verbinden", "3  Connect on the iPhone"),
            match lang() {
                Lang::De => format!("Kontrollzentrum öffnen → Bildschirmsynchronisierung → „{}“.\n\nBeim ersten Verbinden fragt das iPhone nach der PIN, die hier erscheint.", info.airplay_name),
                Lang::En => format!("Open Control Center → Screen Mirroring → “{}”.\n\nOn first connection the iPhone asks for the PIN shown here.", info.airplay_name),
                Lang::Ko => format!("제어 센터 열기 → 화면 미러링 → ‘{}’.\n\n처음 연결하면 iPhone이 여기 표시된 PIN을 묻습니다.", info.airplay_name),
            },
        ),
    };
    card(ui, |ui| {
        ui.label(RichText::new(title).size(16.0).strong());
        ui.add_space(6.0);
        ui.label(RichText::new(text).size(13.0).color(Color32::from_gray(210)));
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if m.step > 0 && ui.button(tr("Zurück", "Back")).clicked() {
            acts.push(Action::SetupBack);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let last = m.step + 1 >= SETUP_STEPS;
            let t = if last { tr("Fertig", "Done") } else { tr("Weiter", "Next") };
            if ui.add(egui::Button::new(RichText::new(t).color(Color32::WHITE)).fill(BLUE)).clicked() {
                acts.push(Action::SetupNext);
            }
            ui.label(RichText::new(format!("{} / {SETUP_STEPS}", m.step + 1)).color(Color32::from_gray(150)));
        });
    });
}
