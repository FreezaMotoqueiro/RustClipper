//! Teclas de outros programas encaminhadas ao RustClipper com autorização.
//!
//! O KDE passa a abrir `rustclipper hotkeys dispatch AÇÃO` quando a tecla é
//! usada. Esse comando entrega a ação ao processo de captura ou, se ele estiver
//! fechado, devolve a tecla à ação original. Assim nada precisa ser desfeito
//! quando o RustClipper fecha ou trava.

use super::Owner;
use anyhow::{Context, Result, bail};
use rustclipper_core::settings::write_atomic;
use rustclipper_core::{APP_ID, APP_NAME};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Uma tecla cedida por outro programa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Redirect {
    /// Combinação no formato das configurações.
    pub text: String,
    pub owner: Owner,
    /// Códigos do Qt retirados do dono, para devolver.
    pub taken: Vec<i32>,
}

/// O que o RustClipper já pediu ao KDE.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// Última combinação pedida para cada ação e se ela foi concedida. Permite
    /// distinguir uma escolha feita aqui de uma feita nas telas do KDE.
    pub asked: BTreeMap<String, Asked>,
    pub redirects: BTreeMap<String, Redirect>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub text: String,
    pub granted: bool,
}

impl Memory {
    fn path(state: &Path) -> PathBuf {
        state.join("kde-hotkeys.json")
    }
    pub fn load(state: &Path) -> Self {
        let read = std::fs::read(Self::path(state)).ok();
        read.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self, state: &Path) -> Result<()> {
        write_atomic(&Self::path(state), &serde_json::to_vec_pretty(self)?)
    }
}

/// Nome do componente que o KDE mostra para uma ação redirecionada.
pub fn component(action: &str) -> String {
    format!("{APP_ID}.{}.desktop", action.replace('_', "-"))
}

/// Componentes do próprio RustClipper: nunca são a ação original de uma tecla.
pub fn is_ours(component: &str) -> bool {
    component.starts_with(APP_ID)
}

fn folder() -> Result<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let data = match data {
        Some(d) => d,
        None => PathBuf::from(std::env::var_os("HOME").context("HOME")?).join(".local/share"),
    };
    Ok(data.join("kglobalaccel"))
}

fn entry(exe: &str, action: &str, title: &str) -> String {
    let exe = crate::autostart::quote(exe);
    format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}: {title}\n\
         Exec=\"{exe}\" hotkeys dispatch {action}\nIcon={APP_ID}\nTerminal=false\n\
         StartupNotify=false\nX-KDE-GlobalAccel-CommandShortcut=true\n"
    )
}

/// Cria ou atualiza o arquivo que o KDE executa. Devolve se algo mudou.
pub fn write_entry(action: &str, title: &str) -> Result<bool> {
    let dir = folder()?;
    let path = dir.join(component(action));
    let text = entry(&rustclipper_core::process::launcher()?.to_string_lossy(), action, title);
    if std::fs::read_to_string(&path).is_ok_and(|t| t == text) {
        return Ok(false);
    }
    std::fs::create_dir_all(&dir)?;
    write_atomic(&path, text.as_bytes())?;
    Ok(true)
}

pub fn remove_entry(action: &str) {
    if let Ok(d) = folder() {
        let _ = std::fs::remove_file(d.join(component(action)));
    }
}

/// Executa a ação que era dona da tecla, sem o processo de captura.
pub fn run_original(state: &Path, action: &str) -> Result<()> {
    let memory = Memory::load(state);
    let owner = memory.redirects.get(action).map(|r| r.owner.clone()).context("sem ação original")?;
    if is_ours(&owner.component) {
        bail!("a ação original é do próprio RustClipper");
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let work = super::kde::invoke(&owner);
        tokio::time::timeout(std::time::Duration::from_secs(5), work).await.context("KGlobalAccel")?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_run_only_the_dispatcher() {
        let e = entry("/opt/meu app/RustClipper.AppImage", "save_replay", "Salvar replay");
        assert!(e.contains("Exec=\"/opt/meu app/RustClipper.AppImage\" hotkeys dispatch save_replay\n"));
        assert_eq!(component("save_replay"), format!("{APP_ID}.save-replay.desktop"));
        assert!(is_ours(&component("screenshot")) && is_ours(APP_ID));
        assert!(!is_ours("org.kde.spectacle.desktop"));
    }

    #[test]
    fn memory_survives_a_restart_and_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Memory::default();
        m.asked.insert("screenshot".into(), Asked { text: "PrintScreen".into(), granted: true });
        let owner = Owner { component: "org.kde.spectacle.desktop".into(), ..Default::default() };
        m.redirects
            .insert("screenshot".into(), Redirect { text: "PrintScreen".into(), owner, taken: vec![1] });
        m.save(dir.path()).unwrap();
        assert_eq!(Memory::load(dir.path()), m);
        std::fs::write(Memory::path(dir.path()), "{").unwrap();
        assert_eq!(Memory::load(dir.path()), Memory::default());
        assert!(run_original(dir.path(), "screenshot").is_err(), "sem registro não há o que executar");
    }

    #[test]
    fn the_original_action_is_never_ourselves() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Memory::default();
        let owner = Owner { component: component("screenshot"), ..Default::default() };
        m.redirects.insert("screenshot".into(), Redirect { text: String::new(), owner, taken: vec![] });
        m.save(dir.path()).unwrap();
        assert!(run_original(dir.path(), "screenshot").unwrap_err().to_string().contains("próprio"));
    }
}
