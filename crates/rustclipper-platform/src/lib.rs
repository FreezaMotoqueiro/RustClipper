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
pub mod overlay;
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

/// Dá o teclado a uma janela que o gerenciador do X11 não controla.
#[cfg(target_os = "linux")]
pub fn focus_window(title: &str) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, InputFocus, MapState};
    let run = || -> anyhow::Result<()> {
        let (c, screen) = x11rb::connect(None)?;
        let root = c.setup().roots[screen].root;
        let name = c.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
        for w in c.query_tree(root)?.reply()?.children {
            let p = c.get_property(false, w, name, AtomEnum::ANY, 0, 256)?.reply()?;
            if p.value == title.as_bytes()
                && c.get_window_attributes(w)?.reply()?.map_state == MapState::VIEWABLE
            {
                c.set_input_focus(InputFocus::PARENT, w, x11rb::CURRENT_TIME)?.check()?;
            }
        }
        Ok(())
    };
    if let Err(e) = run() {
        tracing::warn!("teclado na janela: {e:#}");
    }
}

/// Deixa a janela que será aberta em seguida por outro processo receber o
/// teclado, como o Windows exige.
#[cfg(windows)]
pub fn allow_foreground() {
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    // SAFETY: só recebe um número; sem permissão, devolve erro.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Abre um arquivo ou pasta com o programa padrão do sistema.
pub fn open_path(p: &std::path::Path) {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    launch(std::process::Command::new(program).arg(p));
}

/// Mostra um arquivo na pasta dele.
pub fn reveal(p: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // O Explorer só entende as aspas em volta do caminho, não do argumento.
        let arg = format!("/select,\"{}\"", p.display());
        launch(std::process::Command::new("explorer").raw_arg(arg));
    }
    #[cfg(not(windows))]
    if let Some(dir) = p.parent() {
        open_path(dir);
    }
}

fn launch(c: &mut std::process::Command) {
    match c.spawn() {
        // Recolhe o processo ao terminar, sem deixar zumbis.
        Ok(mut child) => {
            let _ = std::thread::Builder::new().name("open".into()).spawn(move || child.wait());
        }
        Err(e) => tracing::warn!("abrindo com {:?}: {e}", c.get_program()),
    }
}
