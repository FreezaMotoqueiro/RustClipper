//! XDG Desktop Portal: captura de tela autorizada e atalhos no Wayland.

use crate::hotkeys::{Bindings, OnHotkey, Status, pretty};
use anyhow::{Context, Result, bail};
use ashpd::desktop::PersistMode;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use crossbeam_channel::Receiver;
use futures_util::StreamExt;
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build()?)
}

#[derive(Debug, Clone)]
pub struct Stream {
    pub node: u32,
    pub size: Option<(u32, u32)>,
    pub position: Option<(i32, i32)>,
}

/// Sessão autorizada pelo usuário. A captura vale enquanto ela existir.
pub struct ScreenCast {
    fd: Mutex<Arc<OwnedFd>>,
    pub streams: Vec<Stream>,
    /// Permite retomar sem perguntar de novo, se o ambiente suportar.
    pub token: Option<String>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    renew: tokio::sync::mpsc::UnboundedSender<std::sync::mpsc::Sender<ashpd::Result<OwnedFd>>>,
}

impl ScreenCast {
    pub fn fd(&self) -> Arc<OwnedFd> {
        self.fd.lock().clone()
    }

    /// Abre outra conexão com o PipeWire na mesma sessão. Cada pipeline usa a
    /// sua: o protocolo não aceita dois clientes em uma conexão.
    pub fn renew(&self) -> Result<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.renew.send(tx).ok().context("a sessão do portal terminou")?;
        *self.fd.lock() = Arc::new(rx.recv_timeout(Duration::from_secs(3))??);
        Ok(())
    }
}

impl Drop for ScreenCast {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
}

/// Pede autorização. Bloqueia até o usuário responder ao diálogo.
pub fn request(multiple: bool, windows: bool, cursor: bool, token: Option<String>) -> Result<ScreenCast> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    std::thread::Builder::new().name("portal".into()).spawn(move || {
        let rt = match runtime() {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        rt.block_on(async move {
            match open(multiple, windows, cursor, token).await {
                Ok((cast, proxy, keep, mut renewals)) => {
                    let _ = tx.send(Ok(cast));
                    // A conexão D-Bus mantém a sessão viva até o fim do uso.
                    let mut stopped = stopped;
                    loop {
                        tokio::select! {
                            _ = &mut stopped => break,
                            Some(answer) = renewals.recv() => {
                                let _ = answer.send(proxy.open_pipe_wire_remote(&keep, Default::default()).await);
                            }
                        }
                    }
                    let _ = keep.close().await;
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
        });
    })?;
    let mut cast = rx.recv().context("o portal foi encerrado")??;
    cast.stop = Some(stop);
    Ok(cast)
}

/// O usuário recusou o diálogo; insistir seria contornar a decisão dele.
pub fn was_denied(e: &anyhow::Error) -> bool {
    e.chain().any(|c| matches!(c.downcast_ref::<ashpd::Error>(), Some(ashpd::Error::Response(_))))
}

type Renewals = tokio::sync::mpsc::UnboundedReceiver<std::sync::mpsc::Sender<ashpd::Result<OwnedFd>>>;
type Opened = (ScreenCast, Screencast, ashpd::desktop::Session<Screencast>, Renewals);

async fn open(multiple: bool, windows: bool, cursor: bool, token: Option<String>) -> Result<Opened> {
    let proxy = Screencast::new().await.context("o portal de captura de tela não está disponível")?;
    let session = proxy.create_session(Default::default()).await?;
    let available = proxy.available_source_types().await.unwrap_or(SourceType::MONITOR);
    let wanted = if windows { SourceType::WINDOW } else { SourceType::MONITOR };
    if !available.contains(wanted) {
        bail!("este ambiente gráfico não permite capturar esse tipo de fonte");
    }
    let mode = if cursor { CursorMode::EMBEDDED } else { CursorMode::HIDDEN };
    let modes = proxy.available_cursor_modes().await.unwrap_or(mode);
    let mut options = SelectSourcesOptions::default()
        .set_sources(wanted)
        .set_multiple(multiple)
        .set_restore_token(token.as_deref());
    if modes.contains(mode) {
        options = options.set_cursor_mode(mode);
    }
    if proxy.version() >= 4 {
        options = options.set_persist_mode(PersistMode::ExplicitlyRevoked);
    }
    proxy.select_sources(&session, options).await?.response()?;
    let response = proxy
        .start(&session, None, Default::default())
        .await?
        .response()
        .context("a captura de tela não foi autorizada")?;
    if response.streams().is_empty() {
        bail!("nenhuma tela foi escolhida");
    }
    let fd = proxy.open_pipe_wire_remote(&session, Default::default()).await?;
    let streams = response
        .streams()
        .iter()
        .map(|s| Stream {
            node: s.pipe_wire_node_id(),
            size: s.size().map(|(w, h)| (w.max(0) as u32, h.max(0) as u32)),
            position: s.position(),
        })
        .collect();
    let token = response.restore_token().map(String::from);
    let (renew, renewals) = tokio::sync::mpsc::unbounded_channel();
    let cast = ScreenCast { fd: Mutex::new(Arc::new(fd)), streams, token, stop: None, renew };
    Ok((cast, proxy, session, renewals))
}

/// Captura uma imagem pelo portal. Devolve o arquivo criado por ele.
pub fn screenshot() -> Result<std::path::PathBuf> {
    runtime()?.block_on(async {
        let r = ashpd::desktop::screenshot::Screenshot::request()
            .interactive(false)
            .send()
            .await?
            .response()
            .context("a captura de tela não foi autorizada")?;
        let uri = r.uri().to_string();
        let path = uri.strip_prefix("file://").context("endereço inesperado do portal")?;
        Ok(percent_decode(path).into())
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Converte `Ctrl+Shift+KeyR` para o formato da especificação de atalhos.
fn trigger(text: &str) -> String {
    pretty(text)
        .split('+')
        .map(|p| match p {
            "Ctrl" => "CTRL".to_string(),
            "Shift" => "SHIFT".into(),
            "Alt" => "ALT".into(),
            "Super" => "LOGO".into(),
            k if k.len() == 1 => k.to_lowercase(),
            k => k.to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub(crate) fn shortcuts(
    mut bindings: Bindings,
    rx: Receiver<Bindings>,
    status: Arc<Mutex<BTreeMap<String, Status>>>,
    describe: fn(&str) -> String,
    on: OnHotkey,
) {
    let rt = match runtime() {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("atalhos do portal: {e}");
            return;
        }
    };
    loop {
        let r = rt.block_on(serve(&bindings, &rx, &status, describe, &on));
        match r {
            Ok(Some(next)) => bindings = next,
            Ok(None) => return,
            Err(e) => {
                let text = format!("{e:#}");
                tracing::warn!("atalhos globais indisponíveis: {text}");
                *status.lock() = bindings
                    .iter()
                    .filter(|(_, k)| !k.is_empty())
                    .map(|(a, _)| (a.clone(), Status::Failed(text.clone())))
                    .collect();
                // Só tenta de novo quando o usuário mudar os atalhos.
                match rx.recv() {
                    Ok(next) => bindings = next,
                    Err(_) => return,
                }
            }
        }
    }
}

async fn serve(
    bindings: &Bindings,
    rx: &Receiver<Bindings>,
    status: &Mutex<BTreeMap<String, Status>>,
    describe: fn(&str) -> String,
    on: &OnHotkey,
) -> Result<Option<Bindings>> {
    let portal = GlobalShortcuts::new().await.context("portal GlobalShortcuts ausente")?;
    let session = portal.create_session(Default::default()).await?;
    let list: Vec<NewShortcut> = bindings
        .iter()
        .filter(|(_, k)| !k.is_empty())
        .map(|(a, k)| NewShortcut::new(a, describe(a)).preferred_trigger(trigger(k).as_str()))
        .collect();
    if !list.is_empty() {
        let bound = portal.bind_shortcuts(&session, &list, None, Default::default()).await?.response()?;
        // O ambiente pode ter escolhido outra combinação.
        *status.lock() = bound
            .shortcuts()
            .iter()
            .map(|s| (s.id().to_string(), Status::Active(s.trigger_description().to_string())))
            .collect();
    }
    let mut down = portal.receive_activated().await?;
    let mut up = portal.receive_deactivated().await?;
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            Some(e) = down.next() => on(e.shortcut_id(), true),
            Some(e) = up.next() => on(e.shortcut_id(), false),
            _ = tick.tick() => match rx.try_recv() {
                Ok(next) => {
                    let _ = session.close().await;
                    return Ok(Some(next));
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {}
                Err(crossbeam_channel::TryRecvError::Disconnected) => return Ok(None),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(trigger("Ctrl+Shift+KeyR"), "CTRL+SHIFT+r");
        assert_eq!(trigger("Ctrl+Shift+F12"), "CTRL+SHIFT+F12");
        assert_eq!(percent_decode("/home/z/V%C3%ADdeos/a%20b%"), "/home/z/Vídeos/a b%");
    }
}
