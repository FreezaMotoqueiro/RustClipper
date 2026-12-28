//! Tipos e regras do RustClipper que não dependem de sistema operacional nem
//! de biblioteca multimídia: configurações, nomes de arquivos, pacotes
//! codificados e o buffer circular do Instant Replay.

pub mod dirs;
pub mod estimate;
pub mod i18n;
pub mod level;
pub mod naming;
pub mod packet;
pub mod process;
pub mod replay;
pub mod settings;
pub mod timeline;

pub const APP_NAME: &str = "RustClipper";
pub const APP_ID: &str = "io.github.freezamotoqueiro.RustClipper";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

static COMMIT: std::sync::OnceLock<&str> = std::sync::OnceLock::new();

/// Informado pelo executável, para as bibliotecas não serem recompiladas a
/// cada commit.
pub fn set_commit(c: &'static str) {
    let _ = COMMIT.set(c);
}

/// Commit de origem, ou `?` quando a compilação não usou o repositório.
pub fn commit() -> &'static str {
    COMMIT.get().copied().unwrap_or("?")
}
