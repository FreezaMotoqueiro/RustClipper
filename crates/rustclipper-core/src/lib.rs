//! Tipos e regras do RustClipper que não dependem de sistema operacional nem
//! de biblioteca multimídia: configurações, nomes de arquivos, pacotes
//! codificados e o buffer circular do Instant Replay.

pub mod dirs;
pub mod estimate;
pub mod i18n;
pub mod naming;
pub mod packet;
pub mod replay;
pub mod settings;
pub mod timeline;

pub const APP_NAME: &str = "RustClipper";
pub const APP_ID: &str = "io.github.freezamotoqueiro.RustClipper";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
