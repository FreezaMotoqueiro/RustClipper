//! Processo de captura: mantém replay e gravações independentes da interface.

pub mod client;
pub mod ipc;
mod journal;
pub mod protocol;
mod recording;
mod server;
mod sources;
mod state;

pub use client::Client;
pub use server::run;
