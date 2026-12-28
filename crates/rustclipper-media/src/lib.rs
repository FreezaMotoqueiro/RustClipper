//! Captura, codificação, multiplexação, reprodução e edição sobre GStreamer.

pub mod audio;
pub mod capture;
pub mod chime;
pub mod encoders;
pub mod export;
pub mod frames;
pub mod gif;
pub mod gstutil;
pub mod info;
pub mod meter;
pub mod mux;
pub mod open;
pub mod player;
pub mod preview;
pub mod recorder;
pub mod replay_save;
#[cfg(feature = "synthetic-source")]
pub mod sample;
pub mod screenshot;

pub use gstutil::{clock_now, init, missing_components, version};
