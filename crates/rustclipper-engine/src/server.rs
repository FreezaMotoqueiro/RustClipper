//! Início do processo de captura e atendimento dos clientes.

use crate::ipc;
use crate::protocol::{Command, Reply};
use crate::state::{Engine, Msg, Shared};
use anyhow::{Context, Result, bail};
use crossbeam_channel::{Sender, bounded, unbounded};
use interprocess::local_socket::prelude::*;
use rustclipper_core::dirs::AppDirs;
use std::sync::Arc;
use std::time::Duration;

/// Executa até receber `Shutdown`. Falha se já houver outra instância.
pub fn run(dirs: AppDirs) -> Result<()> {
    dirs.create()?;
    let lock = std::fs::File::create(dirs.state.join("daemon.lock"))?;
    if fs4::fs_std::FileExt::try_lock_exclusive(&lock).is_ok_and(|ok| !ok) {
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
                let _ = tx.send(Msg::Command(Command::Shutdown, bounded(1).0));
            }
        })?;
    }

    let engine = Engine::new(dirs, shared.clone(), tx.clone(), rx)?;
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
    engine.run();
    drop(lock);
    Ok(())
}

fn serve(mut s: interprocess::local_socket::Stream, tx: Sender<Msg>, shared: Arc<Shared>) {
    while let Ok(cmd) = ipc::read_command(&mut s) {
        let mut blob = vec![];
        let reply = match cmd {
            // Consultas respondem na hora, mesmo que o motor esteja ocupado
            // iniciando uma captura.
            Command::Status { gui } => Reply::Status(Box::new(shared.status(gui))),
            Command::Preview => {
                blob = shared.preview().unwrap_or_default();
                Reply::Preview
            }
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
            other => {
                let (rtx, rrx) = bounded(1);
                if tx.send(Msg::Command(other, rtx)).is_err() {
                    return;
                }
                match rrx.recv() {
                    Ok(r) => r,
                    Err(_) => Reply::Error("o RustClipper está sendo encerrado".into()),
                }
            }
        };
        if ipc::send_reply(&mut s, &reply, &blob).is_err() {
            return;
        }
    }
}
