//! Ponte entre a interface e o processo de captura. Nenhuma chamada bloqueia
//! a thread que desenha: tudo volta como `Update`.

use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{ColorImage, Context};
use parking_lot::Mutex;
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::settings::Settings;
use rustclipper_engine::Client;
use rustclipper_engine::protocol::{Command, Interrupted, Reply, Status};
use rustclipper_media::audio::Device;
use rustclipper_media::encoders::Encoder;
use rustclipper_platform::monitors::Monitor;
use rustclipper_platform::windows_list::Window;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

pub enum Update {
    Status(Box<Status>),
    Offline(String),
    Settings(Box<Settings>),
    Monitors(Vec<Monitor>),
    Windows(Vec<Window>),
    Devices(Vec<Device>),
    AudioApps(Vec<String>),
    Encoders(Vec<Encoder>),
    Interrupted(Vec<Interrupted>),
    Notes(String),
    Preview(ColorImage),
    /// Falha de um comando; as configurações locais podem ter sido recusadas.
    Failed {
        settings: bool,
        text: String,
    },
}

pub struct Backend {
    dirs: AppDirs,
    ctx: Context,
    queue: Sender<Command>,
    updates: Sender<Update>,
    pub rx: Receiver<Update>,
    preview_until: Arc<Mutex<Option<Instant>>>,
    /// Sem foco, o estado é consultado com menos frequência.
    pub relaxed: Arc<AtomicBool>,
    jobs: Arc<AtomicU32>,
}

/// Exportação ou operação de arquivos em andamento. Enquanto existir, uma
/// atualização não fecha a interface.
pub struct Working(Arc<AtomicU32>);

impl Drop for Working {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        tracing::error!("thread {name}: {e}");
    }
}

impl Backend {
    pub fn new(dirs: AppDirs, ctx: Context) -> Self {
        let (tx, rx) = unbounded();
        let (queue, jobs) = unbounded::<Command>();
        let relaxed = Arc::new(AtomicBool::new(false));
        let preview_until = Arc::new(Mutex::new(None));

        // Comandos em ordem, para uma configuração nunca atropelar a outra.
        let (d, t, c) = (dirs.clone(), tx.clone(), ctx.clone());
        spawn("commands", move || {
            let mut client = Client::new(d);
            for cmd in jobs {
                execute(&mut client, &cmd, &t);
                c.request_repaint();
            }
        });

        let jobs = Arc::new(AtomicU32::new(0));
        let (d, t, c, slow, j) = (dirs.clone(), tx.clone(), ctx.clone(), relaxed.clone(), jobs.clone());
        spawn("status", move || poll_status(d, t, c, slow, j));

        let (d, t, c, until) = (dirs.clone(), tx.clone(), ctx.clone(), preview_until.clone());
        spawn("preview", move || poll_preview(d, t, c, until));

        Self { dirs, ctx, queue, updates: tx, rx, preview_until, relaxed, jobs }
    }

    pub fn job(&self) -> Working {
        self.jobs.fetch_add(1, Relaxed);
        Working(self.jobs.clone())
    }

    pub fn send(&self, c: Command) {
        // Salvar pode levar segundos e não pode segurar os demais comandos.
        if matches!(c, Command::SaveReplay { .. } | Command::Screenshot) {
            let (d, t, ctx) = (self.dirs.clone(), self.updates.clone(), self.ctx.clone());
            spawn("save", move || {
                execute(&mut Client::new(d), &c, &t);
                ctx.request_repaint();
            });
        } else {
            let _ = self.queue.send(c);
        }
    }

    /// Mantém a prévia ligada enquanto for chamado a cada desenho.
    pub fn want_preview(&self) {
        *self.preview_until.lock() = Some(Instant::now() + Duration::from_millis(600));
        self.ctx.request_repaint_after(Duration::from_millis(300));
    }

    pub fn refresh_sources(&self) {
        for c in [Command::Monitors, Command::Windows, Command::AudioDevices, Command::AudioApps] {
            self.send(c);
        }
    }
}

fn execute(client: &mut Client, cmd: &Command, tx: &Sender<Update>) {
    let update = match client.call(cmd) {
        Ok((r, _)) => match r {
            Reply::Settings(s) => Update::Settings(s),
            Reply::Monitors(v) => Update::Monitors(v),
            Reply::Windows(v) => Update::Windows(v),
            Reply::AudioDevices(v) => Update::Devices(v),
            Reply::AudioApps(v) => Update::AudioApps(v.into_iter().map(|a| a.name).collect()),
            Reply::Encoders(v) => Update::Encoders(v),
            Reply::Interrupted(v) => Update::Interrupted(v),
            Reply::Text(t) if matches!(cmd, Command::UpdateNotes) => Update::Notes(t),
            _ => return,
        },
        Err(e) => {
            tracing::warn!("{cmd:?}: {e:#}");
            Update::Failed { settings: matches!(cmd, Command::SetSettings(_)), text: format!("{e:#}") }
        }
    };
    let _ = tx.send(update);
}

fn poll_status(
    dirs: AppDirs,
    tx: Sender<Update>,
    ctx: Context,
    relaxed: Arc<AtomicBool>,
    jobs: Arc<AtomicU32>,
) {
    let mut client = Client::new(dirs);
    let mut last: Option<Status> = None;
    let mut offline = false;
    loop {
        let r = client.gui_status(jobs.load(Relaxed) > 0).or_else(|_| -> Result<Status> {
            client.ensure_running()?;
            client.gui_status(jobs.load(Relaxed) > 0)
        });
        match r {
            Ok(s) => {
                offline = false;
                // Só redesenha quando algo mudou.
                if last.as_ref() != Some(&s) {
                    let quitting = s.quitting;
                    last = Some(s.clone());
                    if tx.send(Update::Status(Box::new(s))).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                    if quitting {
                        return;
                    }
                }
            }
            Err(e) => {
                if !offline {
                    let _ = tx.send(Update::Offline(format!("{e:#}")));
                    ctx.request_repaint();
                }
                offline = true;
                std::thread::sleep(Duration::from_secs(3));
            }
        }
        std::thread::sleep(Duration::from_millis(if relaxed.load(Relaxed) { 1000 } else { 250 }));
    }
}

fn poll_preview(dirs: AppDirs, tx: Sender<Update>, ctx: Context, until: Arc<Mutex<Option<Instant>>>) {
    let mut client = Client::new(dirs);
    loop {
        if until.lock().is_none_or(|t| t < Instant::now()) {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        }
        if let Ok((Reply::Preview, jpeg)) = client.call(&Command::Preview)
            && !jpeg.is_empty()
            && let Some(img) = decode(&jpeg)
        {
            let _ = tx.send(Update::Preview(img));
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(90));
    }
}

pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img))
}
