//! Ponte entre a interface e o processo de captura. Nenhuma chamada bloqueia
//! a thread que desenha: tudo volta como `Update`.

use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{ColorImage, Context};
use parking_lot::{Condvar, Mutex};
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::level::GAIN_MIN_DB;
use rustclipper_core::settings::Settings;
use rustclipper_engine::Client;
use rustclipper_engine::protocol::{Command, Interrupted, Reply, Status};
use rustclipper_media::audio::Device;
use rustclipper_media::encoders::Encoder;
use rustclipper_media::meter::ChannelMeter;
use rustclipper_media::preview::{Picture, Want, to_rgba};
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
    preview: Arc<Watch<(Want, usize), ColorImage>>,
    meters: Arc<Watch<(), Vec<ChannelMeter>>>,
    /// Sem foco, o estado é consultado com menos frequência.
    pub relaxed: Arc<AtomicBool>,
    /// A janela está minimizada.
    pub hidden: Arc<AtomicBool>,
    jobs: Arc<AtomicU32>,
}

/// Consulta contínua que só existe enquanto alguém está olhando. Guarda só o
/// resultado mais recente.
struct Watch<W, T> {
    want: Mutex<Option<(W, Instant)>>,
    waiting: Condvar,
    latest: Mutex<Option<T>>,
}

impl<W: Copy, T> Watch<W, T> {
    fn new() -> Arc<Self> {
        Arc::new(Self { want: Mutex::new(None), waiting: Condvar::new(), latest: Mutex::new(None) })
    }
    /// Mantém a consulta ligada por mais um instante.
    fn want(&self, w: W) {
        *self.want.lock() = Some((w, Instant::now() + Duration::from_millis(700)));
        self.waiting.notify_one();
    }
    /// Espera até alguém querer o resultado.
    fn wanted(&self) -> W {
        let mut g = self.want.lock();
        loop {
            match *g {
                Some((w, until)) if Instant::now() < until => return w,
                _ => {
                    *g = None;
                    *self.latest.lock() = None;
                    self.waiting.wait(&mut g);
                }
            }
        }
    }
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
        let (preview, meters) = (Watch::new(), Watch::new());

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
        let hidden = Arc::new(AtomicBool::new(false));
        let (d, t, c, slow, j) = (dirs.clone(), tx.clone(), ctx.clone(), relaxed.clone(), jobs.clone());
        let h = hidden.clone();
        spawn("status", move || poll_status(d, t, c, slow, h, j));

        let (d, c, w) = (dirs.clone(), ctx.clone(), preview.clone());
        spawn("preview", move || poll_preview(d, c, w));
        let (d, c, w) = (dirs.clone(), ctx.clone(), meters.clone());
        spawn("meters", move || poll_meters(d, c, w));

        Self { dirs, ctx, queue, updates: tx, rx, preview, meters, relaxed, hidden, jobs }
    }

    /// Sem threads nem processo de captura.
    #[cfg(test)]
    pub fn offline(dirs: AppDirs, ctx: Context) -> Self {
        let (updates, rx) = unbounded();
        Self {
            dirs,
            ctx,
            queue: unbounded().0,
            updates,
            rx,
            preview: Watch::new(),
            meters: Watch::new(),
            relaxed: Arc::default(),
            hidden: Arc::default(),
            jobs: Arc::default(),
        }
    }

    pub fn job(&self) -> Working {
        self.jobs.fetch_add(1, Relaxed);
        Working(self.jobs.clone())
    }

    pub fn send(&self, c: Command) {
        // Salvar pode levar segundos e não pode segurar os demais comandos.
        if matches!(c, Command::SaveReplay { .. } | Command::Screenshot(_)) {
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
    pub fn want_preview(&self, want: Want, output: usize) {
        self.preview.want((want, output));
        self.ctx.request_repaint_after(Duration::from_millis(400));
    }
    pub fn take_preview(&self) -> Option<ColorImage> {
        self.preview.latest.lock().take()
    }

    /// Mantém os medidores ligados enquanto for chamado a cada desenho.
    pub fn want_meters(&self) {
        self.meters.want(());
        self.ctx.request_repaint_after(Duration::from_millis(400));
    }
    pub fn take_meters(&self) -> Option<Vec<ChannelMeter>> {
        self.meters.latest.lock().take()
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
        // O motor já avisa das falhas de uma captura de tela.
        Err(e) if matches!(cmd, Command::Screenshot(_)) => {
            tracing::warn!("{cmd:?}: {e:#}");
            return;
        }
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
    hidden: Arc<AtomicBool>,
    jobs: Arc<AtomicU32>,
) {
    let state = || (jobs.load(Relaxed) > 0, hidden.load(Relaxed));
    let mut client = Client::new(dirs);
    let mut last: Option<Status> = None;
    let mut offline = false;
    loop {
        let (busy, minimized) = state();
        let r = client.gui_status(busy, minimized).or_else(|_| -> Result<Status> {
            client.ensure_running()?;
            client.gui_status(busy, minimized)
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

/// Conexão própria: um frame grande nunca atrasa comandos nem o estado.
fn poll_preview(dirs: AppDirs, ctx: Context, watch: Arc<Watch<(Want, usize), ColorImage>>) {
    let mut client = Client::new(dirs);
    let mut seen = 0;
    let mut rgba = vec![];
    loop {
        let (want, output) = watch.wanted();
        match client.call(&Command::Preview { want, output, seen }) {
            Ok((Reply::Preview { width, height, seq }, data)) if seq != 0 => {
                seen = seq;
                to_rgba(&Picture { width, height, seq, data }, &mut rgba);
                if !rgba.is_empty() {
                    let size = [width as usize, height as usize];
                    let img = ColorImage::from_rgba_premultiplied(size, &rgba);
                    // Uma imagem que a interface não chegou a mostrar é trocada.
                    *watch.latest.lock() = Some(img);
                    ctx.request_repaint();
                }
            }
            // O motor já espera até 200 ms por uma imagem nova.
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

fn poll_meters(dirs: AppDirs, ctx: Context, watch: Arc<Watch<(), Vec<ChannelMeter>>>) {
    let mut client = Client::new(dirs);
    let mut moving = Instant::now();
    let mut last: Vec<(String, bool, bool)> = vec![];
    loop {
        watch.wanted();
        let started = Instant::now();
        let Ok((Reply::Meters(new), _)) = client.call(&Command::Meters) else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        if new.iter().any(|m| m.peak.iter().any(|p| *p > GAIN_MIN_DB)) {
            moving = Instant::now();
        }
        let flags: Vec<_> = new.iter().map(|m| (m.channel.clone(), m.muted, m.connected)).collect();
        // No silêncio não há o que redesenhar depois que as barras descem.
        let still = moving.elapsed() > Duration::from_secs(3) && flags == last;
        last = flags;
        {
            let mut g = watch.latest.lock();
            match &mut *g {
                Some(old) => merge(old, new),
                None => *g = Some(new),
            }
        }
        if !still {
            // Dá tempo de aproveitar o desenho do próximo quadro da prévia, em vez
            // de redesenhar a janela uma vez para cada um.
            ctx.request_repaint_after(Duration::from_millis(25));
        }
        std::thread::sleep(Duration::from_millis(33).saturating_sub(started.elapsed()));
    }
}

/// Junta duas leituras sem perder o maior pico nem um aviso de estouro.
fn merge(old: &mut Vec<ChannelMeter>, mut new: Vec<ChannelMeter>) {
    for n in &mut new {
        if let Some(o) = old.iter().find(|o| o.channel == n.channel) {
            for (a, b) in n.peak.iter_mut().zip(o.peak) {
                *a = a.max(b);
            }
            n.clipped |= o.clipped;
        }
    }
    *old = new;
}

pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img))
}
