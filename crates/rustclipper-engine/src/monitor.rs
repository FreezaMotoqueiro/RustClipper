//! O que a interface vê e ouve da captura: prévia e medidores.
//!
//! Durante uma captura, os dados saem dela mesma. Parado, uma thread própria
//! abre a fonte e o áudio só enquanto a interface pede, e fecha tudo antes de
//! uma captura começar.

use crate::sources;
use crate::state::Hub;
use anyhow::Result;
use parking_lot::Mutex;
use rustclipper_core::level::dbfs;
use rustclipper_core::packet::TrackKind;
use rustclipper_core::settings::Settings;
use rustclipper_media::meter::{ChannelMeter, Meters};
use rustclipper_media::preview::{Decoder, Listener, Live, Picture, Slot, Tap, TapPoint, Want};
use rustclipper_platform::Session;
#[cfg(target_os = "linux")]
use rustclipper_platform::portal::ScreenCast;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Sem pedidos por este tempo, a interface não está mostrando.
const RECENT: Duration = Duration::from_millis(1200);

struct Attached {
    point: u64,
    want: Want,
    /// `None` quando a prévia vem do decodificador da saída.
    tap: Option<Tap>,
    hub: Arc<Hub>,
}

#[derive(Default)]
pub(crate) struct Monitor {
    slot: Arc<Slot>,
    points: Mutex<Vec<(TapPoint, Arc<Hub>)>>,
    attached: Mutex<Option<Attached>>,
    wanted: Mutex<Option<(Want, usize, Instant)>>,
    meters: Mutex<Option<Meters>>,
    listened: Mutex<Option<Instant>>,
    pub error: Mutex<Option<String>>,
    pub audio_errors: Mutex<Vec<(String, String)>>,
    /// A thread de prévia sem captura ainda tem algo aberto.
    open: AtomicBool,
    cancel: Arc<AtomicBool>,
    job: Mutex<Job>,
}

/// O que deve estar aberto sem uma captura.
#[derive(Clone, Default)]
struct Job {
    video: Option<(String, Settings, Want, usize)>,
    audio: Option<(String, Settings)>,
    session: Option<Session>,
    #[cfg(target_os = "linux")]
    cast: Option<Arc<ScreenCast>>,
}

fn recent(t: Option<Instant>) -> bool {
    t.is_some_and(|t| t.elapsed() < RECENT)
}

impl Monitor {
    /// Imagem mais nova que `seen`, esperando um pouco por ela.
    pub fn picture(&self, want: Want, output: usize, seen: u64) -> Option<Arc<Picture>> {
        let want = want.clamped();
        *self.wanted.lock() = Some((want, output, Instant::now()));
        self.attach(want, output);
        self.slot.newer(seen, Duration::from_millis(200))
    }

    /// Liga a prévia à captura em andamento. Uma falha aqui nunca chega à
    /// gravação: no máximo a prévia fica sem imagem.
    fn attach(&self, want: Want, output: usize) {
        let Some((point, hub)) = ({
            let p = self.points.lock();
            p.get(output.min(p.len().saturating_sub(1))).cloned()
        }) else {
            return;
        };
        let mut a = self.attached.lock();
        let mut direct = true;
        if let Some(now) = a.as_ref().filter(|a| a.point == point.id) {
            let failure = match &now.tap {
                Some(t) => t.failed(),
                None => now.hub.0.lock().preview.as_ref().and_then(Decoder::failed),
            };
            match failure {
                None if now.want == want && (now.tap.is_some() || now.hub.0.lock().preview.is_some()) => {
                    return;
                }
                None => direct = now.tap.is_some(),
                Some(e) if now.tap.is_some() => {
                    tracing::warn!("prévia direta indisponível, usando os pacotes: {e}");
                    direct = false;
                }
                Some(e) => {
                    *self.error.lock() = Some(e);
                    direct = false;
                }
            }
        }
        Self::detach(&mut a);
        let mut tap = None;
        if direct {
            match Tap::attach(&point, want, &self.slot) {
                Ok(t) => tap = Some(t),
                Err(e) => tracing::warn!("prévia direta indisponível, usando os pacotes: {e:#}"),
            }
        }
        if tap.is_none() {
            let mut h = hub.0.lock();
            let caps = h
                .info
                .as_ref()
                .and_then(|i| i.tracks.iter().find(|t| t.kind == TrackKind::Video).map(|t| t.caps.clone()));
            // Os primeiros pacotes ainda não chegaram: tenta no próximo pedido.
            let Some(caps) = caps else { return };
            match Decoder::new(&caps, want, &self.slot) {
                Ok(p) => h.preview = Some(p),
                Err(e) => *self.error.lock() = Some(format!("{e:#}")),
            }
        }
        *a = Some(Attached { point: point.id, want, tap, hub });
    }

    fn detach(a: &mut Option<Attached>) {
        if let Some(a) = a.take() {
            a.hub.0.lock().preview = None;
        }
    }

    pub fn wants_picture(&self) -> bool {
        recent(self.wanted.lock().map(|w| w.2))
    }

    /// Solta a prévia que ninguém está olhando.
    pub fn release(&self) {
        if !self.wants_picture() && self.wanted.lock().take().is_some() {
            Self::detach(&mut self.attached.lock());
            self.slot.clear();
        }
    }

    pub fn capturing(&self, points: Vec<(TapPoint, Arc<Hub>)>, meters: Option<Meters>) {
        Self::detach(&mut self.attached.lock());
        self.slot.clear();
        *self.error.lock() = None;
        *self.points.lock() = points;
        *self.meters.lock() = meters;
    }

    /// Medidas desde a última leitura, a pedido da interface.
    pub fn levels(&self) -> Vec<ChannelMeter> {
        *self.listened.lock() = Some(Instant::now());
        self.read()
    }

    pub fn read(&self) -> Vec<ChannelMeter> {
        let m = self.meters.lock().clone();
        m.map(|m| m.read()).unwrap_or_default()
    }

    /// Pico por canal, para a linha de comando.
    pub fn peaks(&self) -> BTreeMap<String, f64> {
        let floor = dbfs(0.0);
        self.read()
            .into_iter()
            .map(|m| (m.channel, m.peak.into_iter().fold(floor, f32::max) as f64))
            .collect()
    }

    pub fn apply(&self, mix: impl Fn(&str) -> (f64, bool)) {
        if let Some(m) = &*self.meters.lock() {
            m.apply(mix);
        }
    }

    // ---- sem captura -----------------------------------------------------

    /// Define o que abrir enquanto nada é capturado.
    pub fn idle(
        &self,
        s: &Settings,
        session: Session,
        #[cfg(target_os = "linux")] cast: Option<Arc<ScreenCast>>,
    ) {
        let mut job = Job { session: Some(session), ..Default::default() };
        if let Some((want, output, _)) = self.wanted.lock().filter(|w| recent(Some(w.2))) {
            #[cfg(target_os = "linux")]
            let which = cast.as_ref().map(|c| Arc::as_ptr(c) as usize);
            #[cfg(not(target_os = "linux"))]
            let which = 0;
            let key = format!("{:?}", (&s.capture, want, output, which));
            job.video = Some((key, s.clone(), want, output));
        }
        if recent(*self.listened.lock()) {
            job.audio = Some((sources::audio_key(&s.audio), s.clone()));
        }
        #[cfg(target_os = "linux")]
        {
            job.cast = cast;
        }
        self.assign(job);
    }

    fn assign(&self, job: Job) {
        let mut now = self.job.lock();
        let key = |j: &Job| j.video.as_ref().map(|v| v.0.clone());
        if key(&now) != key(&job) {
            // Desiste de uma abertura demorada que já não interessa.
            self.cancel.store(true, Relaxed);
        }
        *now = job;
    }

    /// Fecha tudo; `false` enquanto algo ainda estiver aberto.
    pub fn close_idle(&self) -> bool {
        self.assign(Job::default());
        !self.open.load(Relaxed)
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Relaxed)
    }

    /// Thread que abre e fecha as fontes sem captura.
    pub fn run(self: Arc<Self>, wake: impl Fn() + Send + 'static) -> std::io::Result<()> {
        std::thread::Builder::new().name("monitor".into()).spawn(move || {
            let mut state = Idle::default();
            while Arc::strong_count(&self) > 1 {
                state.step(&self, &wake);
                let busy = self.open.load(Relaxed) || self.job.lock().session.is_some();
                std::thread::sleep(Duration::from_millis(if busy { 40 } else { 150 }));
            }
        })?;
        Ok(())
    }
}

#[derive(Default)]
struct Idle {
    video: Option<(String, Live)>,
    audio: Option<(String, Listener)>,
    /// Depois de uma falha, espera antes de tentar a mesma fonte de novo.
    video_retry: Option<(String, Instant)>,
    audio_retry: Option<(String, Instant)>,
}

fn waiting(retry: &Option<(String, Instant)>, key: &str) -> bool {
    retry.as_ref().is_some_and(|(k, t)| k == key && Instant::now() < *t)
}

impl Idle {
    fn step(&mut self, m: &Monitor, wake: &impl Fn()) {
        m.cancel.store(false, Relaxed);
        let job = m.job.lock().clone();
        let (video, audio) = (job.video.as_ref().map(|v| &v.0), job.audio.as_ref().map(|a| &a.0));
        let again = Instant::now() + Duration::from_secs(3);

        if let Some((key, live)) = &self.video
            && let Some(e) = live.failed()
        {
            *m.error.lock() = Some(e);
            self.video_retry = Some((key.clone(), again));
            self.video = None;
        }
        if self.video.as_ref().map(|v| &v.0) != video && self.video.take().is_some() {
            m.slot.clear();
        }
        if self.audio.as_ref().map(|a| &a.0) != audio && self.audio.take().is_some() {
            m.audio_errors.lock().clear();
            if m.points.lock().is_empty() {
                *m.meters.lock() = None;
            }
        }
        let was = m.open.swap(self.video.is_some() || self.audio.is_some(), Relaxed);
        if was && !m.open.load(Relaxed) {
            rustclipper_platform::release_unused_memory();
            wake();
        }

        if self.video.is_none()
            && let Some((key, s, want, output)) = &job.video
            && !waiting(&self.video_retry, key)
        {
            m.open.store(true, Relaxed);
            match self.watch(m, &job, s, *want, *output) {
                Ok(live) => {
                    *m.error.lock() = None;
                    self.video_retry = None;
                    self.video = Some((key.clone(), live));
                }
                Err(e) if !m.cancel.load(Relaxed) => {
                    tracing::warn!("prévia: {e:#}");
                    *m.error.lock() = Some(format!("{e:#}"));
                    self.video_retry = Some((key.clone(), again));
                }
                Err(_) => {}
            }
        }
        if self.audio.is_none()
            && let Some((key, s)) = &job.audio
            && !waiting(&self.audio_retry, key)
            && let Some(plan) = sources::audio_plan(s)
        {
            m.open.store(true, Relaxed);
            match Listener::start(plan) {
                Ok(l) => {
                    l.meters.apply(|c| s.audio.mix(c));
                    *m.meters.lock() = Some(l.meters.clone());
                    self.audio = Some((key.clone(), l));
                }
                Err(e) => {
                    tracing::warn!("medidores: {e:#}");
                    self.audio_retry = Some((key.clone(), again));
                }
            }
        }
        if let Some((_, l)) = &self.audio {
            for e in l.events.try_iter() {
                tracing::debug!(?e, "áudio sem captura");
            }
            *m.audio_errors.lock() = l.errors();
        }
    }

    fn watch(&self, m: &Monitor, job: &Job, s: &Settings, want: Want, output: usize) -> Result<Live> {
        let mut all = sources::inputs(
            s,
            job.session.unwrap_or(Session::Headless),
            #[cfg(target_os = "linux")]
            job.cast.as_deref(),
        )?;
        let t = all.swap_remove(output.min(all.len().saturating_sub(1)));
        Live::start(&t.input, t.crop, s.capture.cursor, want, &m.slot, &m.cancel)
    }
}
