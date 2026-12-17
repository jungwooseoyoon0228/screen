//! SynqX für Linux.
//!
//! Gleiche Funktionen wie die Windows-App (crates/app): iPhone per AirPlay (WLAN oder USB-Hotspot)
//! und Android per USB/WLAN spiegeln, mit echtem Gerätrahmen, Ton, Mini-Modus und Updates über GitHub.
//! Oberfläche mit egui (OpenGL), Dekodieren mit FFmpeg, Ton mit cpal.
//! Gemeinsame Teile (Gerätemaße, Einstellungen, Federn, Updates) kommen direkt aus crates/app.

#![cfg_attr(windows, allow(dead_code, unused_imports))]

#[cfg(unix)]
#[path = "../../app/src/anim.rs"]
mod anim;
#[cfg(unix)]
mod app;
#[cfg(unix)]
mod bericht;
#[cfg(unix)]
#[path = "../../app/src/leistung.rs"]
mod leistung;
#[cfg(unix)]
mod menu;
#[cfg(unix)]
#[path = "../../app/src/modelle.rs"]
mod modelle;
#[cfg(unix)]
#[path = "../../app/src/settings.rs"]
mod settings;
#[cfg(unix)]
mod sys;
#[cfg(unix)]
mod ui;
#[cfg(unix)]
#[path = "../../app/src/update.rs"]
mod update;
#[cfg(unix)]
mod video;

#[cfg(not(unix))]
fn main() {
    eprintln!("Unter Windows bitte die Windows-App (crates/app) benutzen.");
}

#[cfg(unix)]
fn main() {
    use airplay::lang::tr;

    let settings = settings::Settings::load();
    let dir = settings.dir.clone();
    // Absturz: Ursache ins app.log schreiben, damit sie sich später finden lässt
    {
        let dir = dir.clone();
        std::panic::set_hook(Box::new(move |info| {
            let wo = info.location().map(|l| format!(" ({}:{})", l.file(), l.line())).unwrap_or_default();
            let was = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_default();
            app::log_line(&dir, &format!("ABSTURZ{wo}: {was}"));
            eprintln!("SynqX: Absturz{wo}: {was}");
        }));
    }
    app::apply_language(&settings);
    if sys::already_running(&dir) {
        eprintln!("{}", tr("SynqX läuft schon.", "SynqX is already running."));
        return;
    }

    // Startgröße: zuletzt benutzte Handybreite, sonst ein mittleres Handy (wird beim ersten Bild angepasst)
    let shape = settings.last_model.clone().map(|id| app::model_shape(&id, &settings, ui::Shape::DEFAULT.aspect)).unwrap_or(ui::Shape::DEFAULT);
    let phone_w = settings.window.map(|w| w.2.clamp(120.0, 2000.0)).unwrap_or(300.0);
    let (w, h) = ui::Layout::window_size(phone_w, shape.ratio(), false);

    let icon = egui::IconData { rgba: include_bytes!("../res/icon-128.rgba").to_vec(), width: 128, height: 128 };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("SynqX")
        .with_app_id("synqx")
        .with_inner_size([w.round(), h.round()])
        .with_min_inner_size([160.0, 200.0])
        .with_decorations(false)
        .with_transparent(true)
        // eigener Schatten um das Handy, kein Fensterschatten um das ganze (durchsichtige) Fenster
        .with_has_shadow(false)
        .with_icon(std::sync::Arc::new(icon));
    if let Some((x, y, _)) = settings.window {
        viewport = viewport.with_position([x as f32, y as f32]);
    }
    if settings.topmost {
        // immer im Vordergrund (Strg + T); unter Wayland entscheidet der Compositor
        viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnTop);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: settings.window.is_none(),
        persist_window: false,
        ..Default::default()
    };

    let result = eframe::run_native(
        "SynqX",
        options,
        Box::new(move |cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc.egui_ctx.clone(), settings, phone_w)))
        }),
    );
    if let Err(e) = result {
        // z. B. kein OpenGL: melden statt still zu verschwinden
        app::log_line(&dir, &format!("Fehler beim Start: {e}"));
        eprintln!("{} {e}", tr("SynqX konnte nicht starten:", "SynqX could not start:"));
        sys::alert(&format!("{}\n\n{e}", tr("SynqX konnte nicht starten.", "SynqX could not start.")));
        std::process::exit(1);
    }
}

/// Dunkles Design, Systemschrift (Noto / Ubuntu / DejaVu), keine Zoom-Tasten
#[cfg(unix)]
fn setup_style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let candidates: &[(&str, u32)] = &[
        ("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", 0),
        ("/usr/share/fonts/noto/NotoSans-Regular.ttf", 0),
        ("/usr/share/fonts/google-noto/NotoSans-Regular.ttf", 0),
        ("/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
        ("/usr/share/fonts/TTF/DejaVuSans.ttf", 0),
        ("/usr/share/fonts/dejavu/DejaVuSans.ttf", 0),
        ("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf", 0),
    ];
    let mut fonts = egui::FontDefinitions::default();
    if let Some((bytes, index)) = candidates.iter().find_map(|(p, i)| std::fs::read(p).ok().map(|b| (b, *i))) {
        let mut data = egui::FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert("system".into(), std::sync::Arc::new(data));
        if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            f.insert(0, "system".into());
        }
    }
    ctx.set_fonts(fonts);
}
