//! Integração com o sistema: monitores, janelas, portais, atalhos globais,
//! bandeja, notificações, inicialização automática e detecção de jogos.

pub mod audio_apps;
pub mod autostart;
pub mod games;
pub mod hotkeys;
pub mod icon;
#[cfg(target_os = "linux")]
pub mod menu;
pub mod monitors;
pub mod network;
pub mod notify;
#[cfg(target_os = "linux")]
pub mod portal;
pub mod tray;
pub mod windows_list;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Session {
    Windows,
    X11,
    Wayland,
    /// Sem sessão gráfica; nada pode ser capturado.
    Headless,
}

impl Session {
    pub fn detect() -> Self {
        if cfg!(windows) {
            return Self::Windows;
        }
        let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
        let kind = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
        if set("WAYLAND_DISPLAY") || kind == "wayland" {
            Self::Wayland
        } else if set("DISPLAY") {
            Self::X11
        } else {
            Self::Headless
        }
    }
}

/// Devolve ao sistema a memória já liberada que o alocador retém. A glibc guarda
/// dezenas de megabytes depois que codificadores e pipelines são desmontados.
pub fn release_unused_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `malloc_trim` pode ser chamada de qualquer thread.
    unsafe {
        libc::malloc_trim(0);
    }
}
