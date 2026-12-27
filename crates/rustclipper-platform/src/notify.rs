//! Notificações nativas do sistema.

/// Envia sem bloquear quem chama. Falhas vão só para o log.
pub fn send(title: &str, body: &str, sound: bool) {
    let (title, body) = (title.to_string(), body.to_string());
    let r = std::thread::Builder::new().name("notify".into()).spawn(move || {
        if let Err(e) = show(&title, &body, sound) {
            tracing::warn!("notificação não exibida: {e}");
        }
    });
    if let Err(e) = r {
        tracing::warn!("notificação não exibida: {e}");
    }
}

#[cfg(target_os = "linux")]
fn show(title: &str, body: &str, sound: bool) -> anyhow::Result<()> {
    let mut n = notify_rust::Notification::new();
    // O corpo aceita marcação; nomes de arquivos não podem ser interpretados.
    let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    n.appname(rustclipper_core::APP_NAME)
        .icon(rustclipper_core::APP_ID)
        .summary(title)
        .body(&body)
        .timeout(notify_rust::Timeout::Milliseconds(4000));
    if sound {
        n.sound_name("message-new-instant");
    }
    n.show()?;
    Ok(())
}

#[cfg(windows)]
fn show(title: &str, body: &str, sound: bool) -> anyhow::Result<()> {
    use tauri_winrt_notification::{Duration, Sound, Toast};
    Toast::new(Toast::POWERSHELL_APP_ID)
        .title(title)
        .text1(body)
        .duration(Duration::Short)
        .sound(if sound { Some(Sound::Default) } else { None })
        .show()
        .map_err(|e| anyhow::anyhow!("{e}"))
}
