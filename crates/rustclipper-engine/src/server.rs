//! Início do processo de captura e atendimento dos clientes.

use crate::dispatch::Press;
use crate::ipc;
use crate::protocol::{Command, HotkeyRequest, Reply};
use crate::state::{Engine, Msg, Shared};
use anyhow::{Context, Result, bail};
use crossbeam_channel::{Sender, bounded, unbounded};
use interprocess::local_socket::prelude::*;
use rustclipper_core::dirs::AppDirs;
use rustclipper_library::Library;
use std::sync::Arc;
use std::time::Duration;

/// Executa até receber `Shutdown`. Falha se já houver outra instância.
pub fn run(dirs: AppDirs) -> Result<()> {
    dirs.create()?;
    let lock = std::fs::File::create(dirs.state.join("daemon.lock"))?;
    if matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)) {
        bail!("o RustClipper já está em execução");
    }
    rustclipper_media::init()?;
    let listener = ipc::listen(&dirs).context("abrindo o canal local")?;
    let (tx, rx) = unbounded::<Msg>();
    let shared = Arc::new(Shared::default());

    #[cfg(unix)]
    {
        let tx = tx.clone();
        let mut signals = signal_hook::iterator::Signals::new([
            signal_hook::consts::SIGTERM,
            signal_hook::consts::SIGINT,
            signal_hook::consts::SIGHUP,
        ])?;
        std::thread::Builder::new().name("signals".into()).spawn(move || {
            if signals.forever().next().is_some() {
                let _ = tx.send(Msg::Terminate);
            }
        })?;
    }

    let engine = Engine::new(dirs.clone(), shared.clone(), tx.clone(), rx)?;
    std::thread::Builder::new().name("ipc".into()).spawn(move || {
        for conn in listener.incoming() {
            match conn {
                Ok(s) => {
                    let (tx, shared) = (tx.clone(), shared.clone());
                    let r =
                        std::thread::Builder::new().name("client".into()).spawn(move || serve(s, tx, shared));
                    if let Err(e) = r {
                        tracing::error!("cliente recusado: {e}");
                    }
                }
                Err(e) => {
                    tracing::warn!("canal local: {e}");
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    })?;
    std::thread::Builder::new().name("health".into()).spawn({
        let dirs = dirs.clone();
        move || match healthy(&dirs) {
            Ok(()) => rustclipper_updater::confirm_running(&dirs),
            Err(e) => tracing::error!("verificação inicial: {e:#}"),
        }
    })?;
    engine.run();
    drop(lock);
    Ok(())
}

/// O canal local responde e a biblioteca abre. Falta de GPU ou de permissão
/// para capturar não conta: não indicam uma instalação com defeito.
fn healthy(dirs: &AppDirs) -> Result<()> {
    Library::open(&dirs.database(), &dirs.thumbnails()).context("biblioteca")?;
    let v = crate::Client::new(dirs.clone()).status()?.version;
    if !v.is_empty() && v != rustclipper_core::VERSION {
        bail!("outra versão responde: {v}");
    }
    Ok(())
}

/// Confere uma versão recém-instalada, com o programa fechado, e registra o
/// resultado para o atualizador.
pub fn self_check(dirs: &AppDirs) -> Result<()> {
    dirs.create()?;
    rustclipper_media::init()?;
    rustclipper_core::settings::load(&dirs.settings_file());
    Library::open(&dirs.database(), &dirs.thumbnails()).context("biblioteca")?;
    let listener = ipc::listen(dirs).context("canal local")?;
    let answer = std::thread::spawn(move || -> Result<()> {
        let mut s = listener.accept()?;
        ipc::read_command(&mut s)?;
        ipc::send_reply(&mut s, &Reply::Ok, &[])
    });
    crate::Client::new(dirs.clone()).call(&Command::GetSettings)?;
    answer.join().map_err(|_| anyhow::anyhow!("canal local"))??;
    rustclipper_updater::transaction::confirm(dirs, false)
}

fn serve(mut s: interprocess::local_socket::Stream, tx: Sender<Msg>, shared: Arc<Shared>) {
    while let Ok(cmd) = ipc::read_command(&mut s) {
        let reply = match cmd {
            // Consultas respondem na hora, mesmo que o motor esteja ocupado
            // iniciando uma captura.
            Command::Status { gui, busy, hidden } => {
                Reply::Status(Box::new(shared.status(gui, busy, hidden)))
            }
            Command::Preview { want, output, seen } => match shared.monitor.picture(want, output, seen) {
                Some(p) => {
                    let head = Reply::Preview { width: p.width, height: p.height, seq: p.seq };
                    if ipc::send_reply(&mut s, &head, &p.data).is_err() {
                        return;
                    }
                    continue;
                }
                None => Reply::Preview { width: 0, height: 0, seq: 0 },
            },
            Command::Meters => Reply::Meters(shared.monitor.levels()),
            Command::Monitors => match rustclipper_platform::monitors::list() {
                Ok(m) => Reply::Monitors(m),
                Err(e) => Reply::Error(format!("{e:#}")),
            },
            Command::Windows => match rustclipper_platform::windows_list::list() {
                Ok(m) => Reply::Windows(m),
                Err(e) => Reply::Error(format!("{e:#}")),
            },
            Command::AudioDevices => Reply::AudioDevices(rustclipper_media::audio::devices()),
            Command::AudioApps => Reply::AudioApps(rustclipper_platform::audio_apps::list()),
            Command::Encoders => Reply::Encoders(shared.encoders.lock().clone()),
            Command::HotkeyDispatch { action, id, deadline_ms, alternative } => {
                let in_game = shared.in_game();
                let press = Press { action: &action, id: &id, deadline_ms, alternative, in_game };
                Reply::Dispatched(shared.desk.press(&press))
            }
            Command::Hotkeys(r) => {
                let reply = shared.desk.request(&r);
                let policy = matches!(r, HotkeyRequest::Redirect(_) | HotkeyRequest::Restore(_));
                if policy && matches!(reply, Reply::Ok) {
                    // O motor guarda a preferência na configuração.
                    forward(&tx, Command::Hotkeys(r))
                } else {
                    reply
                }
            }
            other => forward(&tx, other),
        };
        if ipc::send_reply(&mut s, &reply, &[]).is_err() {
            return;
        }
    }
}

/// Entrega o comando ao motor e espera a resposta.
fn forward(tx: &Sender<Msg>, c: Command) -> Reply {
    let (rtx, rrx) = bounded(1);
    let closing = || Reply::Error("o RustClipper está sendo encerrado".into());
    if tx.send(Msg::Command(c, rtx)).is_err() {
        return closing();
    }
    rrx.recv().unwrap_or_else(|_| closing())
}
