//! Inicialização automática por usuário: XDG Autostart ou chave Run.

use anyhow::Result;

/// Regras de aspas da especificação Desktop Entry.
#[cfg(target_os = "linux")]
pub(crate) fn quote(exe: &str) -> String {
    let mut quoted = String::new();
    for c in exe.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        if c == '%' {
            quoted.push('%');
        }
        quoted.push(c);
    }
    quoted
}

/// Comando que abre só o mecanismo de captura, sem a janela.
#[cfg(target_os = "linux")]
fn desktop_entry(exe: &str, minimized: bool) -> String {
    let quoted = quote(exe);
    let arg = if minimized { " daemon --autostart" } else { " open" };
    format!(
        "[Desktop Entry]\nType=Application\nName=RustClipper\nExec=\"{quoted}\"{arg}\n\
         Icon={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\nX-KDE-autostart-phase=2\n",
        rustclipper_core::APP_ID
    )
}

#[cfg(target_os = "linux")]
fn path() -> Result<std::path::PathBuf> {
    use anyhow::Context;
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".config")))
        .context("pasta do usuário não encontrada")?;
    Ok(base.join("autostart").join(format!("{}.desktop", rustclipper_core::APP_ID)))
}

#[cfg(target_os = "linux")]
pub fn set(enabled: bool, minimized: bool) -> Result<()> {
    let path = path()?;
    if !enabled {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    // Um AppImage muda de caminho a cada execução; `APPIMAGE` é o arquivo real.
    write(&rustclipper_core::process::launcher()?, minimized)
}

/// O programa mudou de lugar: corrige o início automático, se estiver ligado.
#[cfg(target_os = "linux")]
pub(crate) fn moved(exe: &std::path::Path) -> Result<()> {
    match std::fs::read_to_string(path()?) {
        Ok(old) => write(exe, old.contains(" daemon --autostart\n")),
        Err(_) => Ok(()),
    }
}

#[cfg(target_os = "linux")]
fn write(exe: &std::path::Path, minimized: bool) -> Result<()> {
    let path = path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    rustclipper_core::settings::write_atomic(
        &path,
        desktop_entry(&exe.to_string_lossy(), minimized).as_bytes(),
    )
}

#[cfg(target_os = "linux")]
pub fn is_enabled() -> bool {
    path().is_ok_and(|p| p.exists())
}

#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[cfg(windows)]
pub fn set(enabled: bool, minimized: bool) -> Result<()> {
    let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(RUN)?;
    if enabled {
        let arg = if minimized { "daemon --autostart" } else { "open" };
        let exe = std::env::current_exe()?;
        key.set_value("RustClipper", &format!("\"{}\" {arg}", exe.display()))?;
    } else if key.get_value::<String, _>("RustClipper").is_ok() {
        key.delete_value("RustClipper")?;
    }
    Ok(())
}

/// O que foi marcado no instalador do Windows, se esta cópia veio dele.
pub fn installer_choice() -> Option<bool> {
    #[cfg(windows)]
    {
        let dir: String = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\RustClipper")
            .and_then(|k| k.get_value("InstallDir"))
            .ok()?;
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        let dir = std::fs::canonicalize(dir).ok()?;
        exe.starts_with(dir).then(is_enabled)
    }
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
pub fn is_enabled() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|k| k.get_value::<String, _>("RustClipper"))
        .is_ok()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn entry_quotes_special_paths() {
        let e = super::desktop_entry("/opt/Meus $Apps/100%/rustclipper", true);
        assert!(e.contains(r#"Exec="/opt/Meus \$Apps/100%%/rustclipper" daemon --autostart"#), "{e}");
    }
}
