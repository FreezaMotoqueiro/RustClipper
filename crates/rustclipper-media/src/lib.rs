//! Captura, codificação, multiplexação, reprodução e edição sobre GStreamer.

pub mod audio;
pub mod capture;
pub mod encoders;
pub mod export;
pub mod frames;
pub mod gif;
pub mod gstutil;
pub mod info;
pub mod monitor_tap;
pub mod mux;
pub mod player;
pub mod recorder;
pub mod replay_save;
pub mod screenshot;

pub use gstutil::{clock_now, init, missing_components, version};
