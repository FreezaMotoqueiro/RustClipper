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

/// Notificação com botões, que some sozinha se `brief`. `answer` recebe o identificador do escolhido, ou
/// `default` ao clicar no texto; nada é chamado se ela for fechada.
pub fn ask(
    title: &str,
    body: &str,
    actions: &[(&str, &str)],
    brief: bool,
    sound: bool,
    answer: impl Fn(&str) + Send + 'static,
) {
    let (title, body) = (title.to_string(), body.to_string());
    let actions: Vec<_> = actions.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let r = std::thread::Builder::new().name("notify".into()).spawn(move || {
        if let Err(e) = show_actions(&title, &body, &actions, brief, sound, answer) {
            tracing::warn!("notificação não exibida: {e}");
        }
    });
    if let Err(e) = r {
        tracing::warn!("notificação não exibida: {e}");
    }
}

#[cfg(target_os = "linux")]
fn show_actions(
    title: &str,
    body: &str,
    actions: &[(String, String)],
    brief: bool,
    sound: bool,
    answer: impl Fn(&str) + Send + 'static,
) -> anyhow::Result<()> {
    let mut n = notify_rust::Notification::new();
    n.appname(rustclipper_core::APP_NAME)
        .icon(rustclipper_core::APP_ID)
        .summary(title)
        .body(&escaped(body))
        .action("default", title);
    if brief {
        n.timeout(notify_rust::Timeout::Milliseconds(4000));
    }
    if sound {
        n.sound_name("message-new-instant");
    }
    for (id, label) in actions {
        n.action(id, label);
    }
    n.show()?.wait_for_action(|a| {
        if !a.starts_with("__") {
            answer(a);
        }
    });
    Ok(())
}

#[cfg(windows)]
fn show_actions(
    title: &str,
    body: &str,
    actions: &[(String, String)],
    brief: bool,
    sound: bool,
    answer: impl Fn(&str) + Send + 'static,
) -> anyhow::Result<()> {
    use tauri_winrt_notification::{Duration, Sound, Toast};
    let mut t = Toast::new(Toast::POWERSHELL_APP_ID)
        .title(title)
        .text1(body)
        .duration(if brief { Duration::Short } else { Duration::Long })
        .sound(if sound { Some(Sound::Default) } else { None });
    for (id, label) in actions {
        // A biblioteca põe o texto do botão no XML sem escapar.
        let label = label.replace('&', "&amp;").replace('<', "&lt;").replace('\'', "&apos;");
        t = t.add_button(&label, id);
    }
    t.on_activated(move |a| {
        answer(a.as_deref().filter(|a| !a.is_empty()).unwrap_or("default"));
        Ok(())
    })
    .show()
    .map_err(|e| anyhow::anyhow!("{e}"))
}

/// O corpo aceita marcação; nomes de arquivos não podem ser interpretados.
#[cfg(target_os = "linux")]
fn escaped(body: &str) -> String {
    body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(target_os = "linux")]
fn show(title: &str, body: &str, sound: bool) -> anyhow::Result<()> {
    let mut n = notify_rust::Notification::new();
    n.appname(rustclipper_core::APP_NAME)
        .icon(rustclipper_core::APP_ID)
        .summary(title)
        .body(&escaped(body))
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
