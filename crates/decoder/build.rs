//! Linux: `src/shim.c` übersetzen und gegen FFmpeg (libavcodec, libswscale, libavutil) linken.
//!
//! - `SYNQX_FFMPEG=/pfad` (Release-Build): statische FFmpeg-Version aus `paket/unix-abhaengigkeiten.sh`,
//!   wird fest in die App eingebaut (keine FFmpeg-Bibliotheken auf dem Zielrechner nötig).
//! - sonst: FFmpeg-Pakete des Systems über pkg-config (zum Entwickeln, z. B. `libavcodec-dev`).
//!
//! Unter Windows passiert hier nichts (dort Media Foundation).

fn main() {
    println!("cargo:rerun-if-changed=src/shim.c");
    println!("cargo:rerun-if-env-changed=SYNQX_FFMPEG");
    println!("cargo:rerun-if-env-changed=SYNQX_CHECK_ONLY");
    // Windows: Media Foundation statt FFmpeg. SYNQX_CHECK_ONLY=1: nur `cargo check` (z. B. ohne
    // installiertes FFmpeg), ohne C-Teil
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") || std::env::var_os("SYNQX_CHECK_ONLY").is_some() {
        return;
    }
    let mut cfg = pkg_config::Config::new();
    if let Ok(dir) = std::env::var("SYNQX_FFMPEG") {
        let pc = std::path::Path::new(&dir).join("lib").join("pkgconfig");
        // nur die eigene Version suchen, nicht die des Systems
        std::env::set_var("PKG_CONFIG_LIBDIR", &pc);
        std::env::set_var("PKG_CONFIG_PATH", &pc);
        cfg.statik(true);
    }
    let mut includes = vec![];
    for lib in ["libavcodec", "libswscale", "libavutil"] {
        let l = cfg.probe(lib).unwrap_or_else(|e| panic!("FFmpeg ({lib}) nicht gefunden: {e}"));
        includes.extend(l.include_paths);
    }
    let mut b = cc::Build::new();
    b.file("src/shim.c").warnings(true);
    for i in includes {
        b.include(i);
    }
    b.compile("synqx_dec");
}
