//! XDG Desktop Portal: captura de tela autorizada no Wayland.

use anyhow::{Context, Result, bail};
use ashpd::desktop::PersistMode;
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use parking_lot::Mutex;
use rustclipper_core::i18n::tr;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;

/// O `ashpd` guarda uma conexão para o processo inteiro, atendida pelo runtime
/// em que nasceu. Se ele terminasse junto com uma captura, os pedidos seguintes
/// ficariam sem resposta; por isso há um só, que nunca é encerrado.
fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    static ONE: Mutex<Option<&'static tokio::runtime::Runtime>> = Mutex::new(None);
    let mut one = ONE.lock();
    if let Some(r) = *one {
        return Ok(r);
    }
    let r = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build()?;
    Ok(one.insert(Box::leak(Box::new(r))))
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
            match answered(open(multiple, windows, cursor, token)).await {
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

/// Um portal sem a parte do ambiente gráfico, ou que caiu no meio do pedido,
/// nunca responde. Desistir também fecha um diálogo esquecido.
async fn answered<T>(f: impl Future<Output = Result<T>>) -> Result<T> {
    let limit = Duration::from_secs(120);
    tokio::time::timeout(limit, f).await.unwrap_or_else(|_| bail!(tr("error.portal_silent")))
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
    runtime()?.block_on(answered(async {
        let r = ashpd::desktop::screenshot::Screenshot::request()
            .interactive(false)
            .send()
            .await?
            .response()
            .context("a captura de tela não foi autorizada")?;
        let uri = r.uri().to_string();
        let path = uri.strip_prefix("file://").context("endereço inesperado do portal")?;
        Ok(percent_decode(path).into())
    }))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(percent_decode("/home/z/V%C3%ADdeos/a%20b%"), "/home/z/Vídeos/a b%");
    }
}
