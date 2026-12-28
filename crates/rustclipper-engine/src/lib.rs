//! Processo de captura: mantém replay e gravações independentes da interface.

pub mod client;
pub mod dispatch;
pub mod ipc;
mod journal;
mod monitor;
pub mod protocol;
mod recording;
mod server;
mod sources;
mod state;

pub use client::Client;
pub use rustclipper_updater as updater;
pub use server::{run, self_check};
