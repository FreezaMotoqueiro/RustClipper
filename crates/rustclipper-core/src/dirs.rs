//! Diretórios oficiais do sistema para configuração, dados, cache e vídeos.

use anyhow::{Context, Result};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppDirs {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub state: PathBuf,
    /// Pasta de vídeos resolvida pelo sistema (Known Folder / xdg-user-dirs).
    pub videos: PathBuf,
}

impl AppDirs {
    pub fn resolve() -> Result<Self> {
        let base = directories::BaseDirs::new().context("pasta do usuário não encontrada")?;
        let user = directories::UserDirs::new().context("pasta do usuário não encontrada")?;
        let name = if cfg!(windows) { "RustClipper" } else { "rustclipper" };
        let videos = user
            .video_dir()
            .map(PathBuf::from)
            // Sem xdg-user-dirs configurado não há nome oficial para a pasta.
            .unwrap_or_else(|| base.home_dir().join("Videos"));
        let cache = base.cache_dir().join(name);
        Ok(Self {
            config: base.config_dir().join(name),
            data: base.data_local_dir().join(name),
            cache: if cfg!(windows) { cache.join("cache") } else { cache },
            state: base
                .state_dir()
                .map(|d| d.join(name))
                .unwrap_or_else(|| base.data_local_dir().join(name).join("state")),
            videos,
        })
    }

    /// Diretórios em uso. `RUSTCLIPPER_HOME` isola uma instância inteira.
    pub fn current() -> Result<Self> {
        match std::env::var_os("RUSTCLIPPER_HOME") {
            Some(root) => Ok(Self::under(&std::path::absolute(PathBuf::from(root))?)),
            None => Self::resolve(),
        }
    }

    /// Todos os diretórios dentro de `root`; usado por testes.
    pub fn under(root: &std::path::Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
            state: root.join("state"),
            videos: root.join("videos"),
        }
    }

    pub fn create(&self) -> Result<()> {
        for d in [&self.config, &self.data, &self.cache, &self.state] {
            std::fs::create_dir_all(d).with_context(|| format!("criando {}", d.display()))?;
        }
        Ok(())
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.toml")
    }
    pub fn database(&self) -> PathBuf {
        self.data.join("library.sqlite3")
    }
    pub fn thumbnails(&self) -> PathBuf {
        self.cache.join("thumbnails")
    }
    pub fn journal(&self) -> PathBuf {
        self.state.join("recordings")
    }
    pub fn logs(&self) -> PathBuf {
        self.state.join("logs")
    }
    pub fn library_root(&self) -> PathBuf {
        self.videos.join("RustClipper")
    }
}
