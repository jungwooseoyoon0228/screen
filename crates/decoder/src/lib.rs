//! Video-Dekodierung für SynqX.
//!
//! - Windows: Media Foundation auf der Grafikkarte, Bild bleibt als D3D11-Textur auf der GPU (`mf.rs`).
//! - Linux: FFmpeg (libavcodec) über eine kleine C-Schicht (`ffmpeg.rs`, `shim.c`), in Software.
//!   Ergebnis ist ein RGBA-Bild im Speicher.

#[cfg(windows)]
mod mf;
#[cfg(windows)]
pub use mf::*;

#[cfg(not(windows))]
mod ffmpeg;
#[cfg(not(windows))]
pub use ffmpeg::*;

mod recovery;
pub use recovery::Recovery;
