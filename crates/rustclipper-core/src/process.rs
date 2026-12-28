//! Endereço do próprio programa.

use std::path::PathBuf;

/// Executável em uso. Depois que um pacote é atualizado, o Linux passa a
/// informar o arquivo antigo com " (deleted)"; vale o que está no lugar dele.
pub fn current_exe() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    if cfg!(target_os = "linux")
        && let Some(p) = exe.to_str().and_then(|s| s.strip_suffix(" (deleted)"))
    {
        return Ok(p.into());
    }
    Ok(exe)
}

/// Programa a executar para abrir outra instância. Um AppImage precisa ser
/// aberto pelo arquivo, porque o conteúdo some quando ele fecha.
pub fn launcher() -> std::io::Result<PathBuf> {
    let exe = current_exe()?;
    if let (Some(image), Some(root)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR"))
        && exe.starts_with(root)
    {
        return Ok(image.into());
    }
    Ok(exe)
}
