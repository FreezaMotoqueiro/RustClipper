//! Notificações nativas do sistema.

use crossbeam_channel::{Sender, bounded};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Avisos com botões esperando resposta ao mesmo tempo.
const ASKING: u32 = 4;

struct Simple {
    title: String,
    body: String,
    /// O Windows não oferece a troca de um aviso por outro nesta biblioteca.
    #[cfg_attr(windows, expect(dead_code))]
    group: Option<&'static str>,
}

/// Envia sem bloquear quem chama, por uma única thread. Avisos seguidos do
/// mesmo grupo substituem o anterior. Falhas vão só para o log.
pub fn send(title: &str, body: &str, group: Option<&'static str>) {
    static QUEUE: OnceLock<Option<Sender<Simple>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = bounded::<Simple>(16);
        let run = move || {
            let mut last = None;
            for n in rx {
                if let Err(e) = show(&n, &mut last) {
                    tracing::warn!("notificação do sistema não exibida: {e:#}");
                }
            }
        };
        let r = std::thread::Builder::new().name("notify".into()).spawn(run);
        r.map_err(|e| tracing::warn!("notificação do sistema não exibida: {e}")).ok().map(|_| tx)
    });
    let n = Simple { title: title.into(), body: body.into(), group };
    if queue.as_ref().is_some_and(|q| q.try_send(n).is_err()) {
        tracing::warn!("fila de notificações cheia");
    }
}

/// Notificação com botões, que some sozinha se `brief`. `answer` recebe o
/// identificador do escolhido, ou `default` ao clicar no texto; nada é chamado
/// se ela for fechada.
pub fn ask(
    title: &str,
    body: &str,
    actions: &[(&str, &str)],
    brief: bool,
    answer: impl Fn(&str) + Send + 'static,
) {
    static OPEN: AtomicU32 = AtomicU32::new(0);
    // Cada uma ocupa uma thread até fechar; as que passam do limite vão sem botões.
    if brief && OPEN.load(Relaxed) >= ASKING {
        return send(title, body, None);
    }
    let (title, body) = (title.to_string(), body.to_string());
    let actions: Vec<_> = actions.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    OPEN.fetch_add(1, Relaxed);
    let r = std::thread::Builder::new().name("notify".into()).spawn(move || {
        if let Err(e) = show_actions(&title, &body, &actions, brief, answer) {
            tracing::warn!("notificação do sistema não exibida: {e:#}");
        }
        OPEN.fetch_sub(1, Relaxed);
    });
    if let Err(e) = r {
        OPEN.fetch_sub(1, Relaxed);
        tracing::warn!("notificação do sistema não exibida: {e}");
    }
}

/// O usuário ligou o "Não perturbe" até uma hora. O modo automático do Plasma,
/// que vale em tela cheia ou com a tela compartilhada, não conta: é justamente
/// quando estes avisos fazem falta, e há uma preferência própria para eles.
#[cfg(target_os = "linux")]
pub fn quiet() -> bool {
    let home = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".config")));
    let text = home.and_then(|h| std::fs::read_to_string(h.join("plasmanotifyrc")).ok());
    text.is_some_and(|t| quiet_until(&t).is_some_and(|u| chrono::Local::now().naive_local() < u))
}

#[cfg(target_os = "linux")]
fn quiet_until(config: &str) -> Option<chrono::NaiveDateTime> {
    let group = config.split("\n[").find_map(|g| g.trim_start_matches('[').strip_prefix("DoNotDisturb]"))?;
    let line = group.lines().find_map(|l| l.trim().strip_prefix("Until="))?;
    let n: Vec<u32> = line.split(',').map_while(|p| p.trim().split('.').next()?.parse().ok()).collect();
    let &[y, mo, d, h, mi, s, ..] = n.as_slice() else { return None };
    chrono::NaiveDate::from_ymd_opt(y as i32, mo, d)?.and_hms_opt(h, mi, s)
}

#[cfg(not(target_os = "linux"))]
pub fn quiet() -> bool {
    false
}

#[cfg(target_os = "linux")]
fn message(title: &str, body: &str) -> notify_rust::Notification {
    let mut n = notify_rust::Notification::new();
    n.appname(rustclipper_core::APP_NAME)
        .icon(rustclipper_core::APP_ID)
        // Liga o aviso ao programa nas preferências do ambiente gráfico.
        .hint(notify_rust::Hint::DesktopEntry(rustclipper_core::APP_ID.into()))
        .summary(title)
        .body(&escaped(body));
    n
}

#[cfg(target_os = "linux")]
fn show_actions(
    title: &str,
    body: &str,
    actions: &[(String, String)],
    brief: bool,
    answer: impl Fn(&str) + Send + 'static,
) -> anyhow::Result<()> {
    let mut n = message(title, body);
    n.action("default", title);
    if brief {
        n.timeout(notify_rust::Timeout::Milliseconds(4000));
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
    answer: impl Fn(&str) + Send + 'static,
) -> anyhow::Result<()> {
    use tauri_winrt_notification::{Duration, Toast};
    let mut t = Toast::new(Toast::POWERSHELL_APP_ID)
        .title(title)
        .text1(body)
        .duration(if brief { Duration::Short } else { Duration::Long })
        .sound(None);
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

type Last = Option<(&'static str, u32, std::time::Instant)>;

#[cfg(target_os = "linux")]
fn show(s: &Simple, last: &mut Last) -> anyhow::Result<()> {
    let mut n = message(&s.title, &s.body);
    n.timeout(notify_rust::Timeout::Milliseconds(4000));
    let recent = |l: &&(&str, u32, std::time::Instant)| {
        Some(l.0) == s.group && l.2.elapsed() < std::time::Duration::from_secs(4)
    };
    if let Some((_, id, _)) = last.as_ref().filter(recent) {
        n.id(*id);
    }
    let id = n.show()?.id();
    *last = s.group.map(|g| (g, id, std::time::Instant::now()));
    Ok(())
}

#[cfg(windows)]
fn show(s: &Simple, _: &mut Last) -> anyhow::Result<()> {
    use tauri_winrt_notification::{Duration, Toast};
    Toast::new(Toast::POWERSHELL_APP_ID)
        .title(&s.title)
        .text1(&s.body)
        .duration(Duration::Short)
        .sound(None)
        .show()
        .map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn plasma_do_not_disturb_is_read_from_its_own_group() {
        let t = "[Notifications]\nPopupPosition=TopRight\n\n[DoNotDisturb]\nUntil=2026,12,28,23,30,5.120\nWhenFullscreen=true\n";
        assert_eq!(quiet_until(t).unwrap().to_string(), "2026-12-28 23:30:05");
        assert!(
            quiet_until("[DoNotDisturb]\nWhenFullscreen=true\n[Other]\nUntil=2030,1,1,1,1,1\n").is_none()
        );
        assert!(quiet_until("[DoNotDisturb]\nUntil=\n").is_none());
    }
}
