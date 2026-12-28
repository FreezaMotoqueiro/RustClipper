//! Atualizações do RustClipper: consulta ao GitHub, manifesto assinado,
//! download, verificação, instalação e recuperação.
//!
//! Não depende da captura. O processo de captura chama [`Updater::tick`]; a
//! troca de arquivos é feita por [`apply`], em um executável separado, porque
//! os arquivos do programa precisam estar livres.

pub mod apply;
mod archive;
mod controller;
mod download;
mod error;
pub mod github;
pub mod http;
pub mod installation;
pub mod manifest;
pub mod package;
mod phase;
pub mod signature;
mod store;
#[cfg(test)]
mod tests;
pub mod transaction;
mod version;

pub use controller::{Activity, Effect, Offer, Progress, Request, Updater, View, When, confirm_running};
pub use download::{Control, download, hash_file};
pub use error::{Error, Result};
pub use installation::{Installation, Kind};
pub use phase::Phase;
pub use version::{Channel, accepts, parse_tag};

use std::path::{Path, PathBuf};

/// Endereço oficial, lido de `workspace.package.repository` no Cargo.toml.
pub const REPOSITORY_URL: &str = env!("CARGO_PKG_REPOSITORY");
pub const APPLICATION: &str = rustclipper_core::APP_NAME;

/// `DONO/REPOSITÓRIO` do endereço oficial.
pub fn repository() -> &'static str {
    REPOSITORY_URL.trim_start_matches("https://github.com/").trim_end_matches('/')
}

pub fn installed_version() -> semver::Version {
    semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(semver::Version::new(0, 0, 0))
}

/// Pasta privada do atualizador.
pub fn work_dir(dirs: &rustclipper_core::dirs::AppDirs) -> PathBuf {
    dirs.state.join("update")
}

pub(crate) fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    // Um link no lugar da pasta levaria a escrita para outro lugar.
    if std::fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(std::io::Error::other(format!("{} é um link simbólico", path.display())));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(crate) fn save_json(path: &Path, value: &impl serde::Serialize) -> anyhow::Result<()> {
    rustclipper_core::settings::write_atomic(path, &serde_json::to_vec_pretty(value)?)
}

pub(crate) fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!("{} ignorado: {e}", path.display());
            None
        }
    }
}

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
