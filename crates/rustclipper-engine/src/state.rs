//! Máquina de estados do processo de captura.
//!
//! Uma única thread decide o que deve estar rodando (`reconcile`). Captura,
//! escrita em disco, finalização e diálogos do sistema acontecem em outras
//! threads e devolvem o resultado por mensagens.

use crate::dispatch::{Desk, now_ms};
use crate::journal::{self, Entry, Journal};
use crate::monitor::Monitor;
use crate::notice::{Notice, Route, Scene, dimensions, reason, route};
use crate::protocol::*;
use crate::recording;
use crate::shot::{self, Picked, Taken, Way};
use crate::sources::{self, Target};
use anyhow::{Context, Result, anyhow, bail};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use parking_lot::Mutex;
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::estimate::spoken;
use rustclipper_core::i18n::{self, tr, tr_dyn, tr_with};
use rustclipper_core::naming::{self, DESKTOP, MediaKind, NameContext};
use rustclipper_core::packet::{SECOND, StreamEvent, StreamInfo, TrackKind};
use rustclipper_core::replay::{Clip, Policy, ReplayBuffer};
use rustclipper_core::settings::{self, *};
use rustclipper_core::timeline::Range;
use rustclipper_library::Library;
use rustclipper_media::capture::{Capture, CaptureEvent, Stats};
use rustclipper_media::encoders::{self, Encoder};
use rustclipper_media::export::{self, Cancel, Job, Mode, Transcode};
use rustclipper_media::frames::Frame;
use rustclipper_media::info::MediaInfo;
use rustclipper_media::preview::Decoder;
use rustclipper_media::recorder::{Limits, Recorder, RecorderEvent};
use rustclipper_media::{chime, clock_now, replay_save};
use rustclipper_platform::games::{Catalog, Game, Scanner};
use rustclipper_platform::hotkeys::{self, Hotkeys};
use rustclipper_platform::icon::State as IconState;
use rustclipper_platform::overlay::{Icon, Look, Overlay, Tone};
use rustclipper_platform::tray::{Model, Tray};
use rustclipper_platform::{Session, autostart, monitors, notify};
use rustclipper_updater::{Activity, Effect, Request, Updater};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

pub(crate) enum Msg {
    Command(Command, Sender<Reply>),
    Action(String, bool),
    /// O sistema pediu para encerrar.
    Terminate,
    Game(Option<Game>),
    Encoders(Vec<Encoder>),
    /// A prévia sem captura fechou a fonte.
    SourceFree,
    #[cfg(target_os = "linux")]
    Cast(Result<rustclipper_platform::portal::ScreenCast>),
    Media {
        kind: MediaKind,
        game: String,
        result: Result<(PathBuf, MediaInfo)>,
        /// O que avisar em caso de sucesso.
        notice: Option<Notice>,
    },
    Shot {
        game: String,
        result: Result<Taken>,
        open: bool,
    },
    /// Área escolhida, para lembrar na próxima vez.
    Area(String, Rect),
}

/// Uma captura de tela pedida, com tudo o que ela precisa.
struct ShotJob {
    ways: Vec<Way>,
    cursor: bool,
    target: shot::Target,
    game: String,
    open: bool,
    region: Option<RegionJob>,
    reply: Sender<Reply>,
    _count: CountGuard,
}

struct RegionJob {
    confirm: bool,
    /// Última área e a tela em que foi feita, se o usuário quer lembrar.
    last: Option<Option<(String, Rect)>>,
    session: Session,
}

/// Estado lido pelos clientes sem passar pela thread do motor.
#[derive(Default)]
pub(crate) struct Shared {
    status: Mutex<Status>,
    pub encoders: Mutex<Vec<Encoder>>,
    pub monitor: Arc<Monitor>,
    gui_seen: Mutex<Option<Instant>>,
    /// A interface está exportando um vídeo ou GIF.
    gui_busy: AtomicBool,
    gui_hidden: AtomicBool,
    detect_games: AtomicBool,
    pub desk: Desk,
}

impl Shared {
    pub fn status(&self, gui: bool, busy: bool, hidden: bool) -> Status {
        let mut s = self.status.lock();
        let mut copy = s.clone();
        if gui {
            *self.gui_seen.lock() = Some(Instant::now());
            self.gui_busy.store(busy, Relaxed);
            self.gui_hidden.store(hidden, Relaxed);
            // O pedido de abertura vale para uma única leitura.
            s.open_page = None;
            return copy;
        }
        drop(s);
        copy.audio_levels = self.monitor.peaks();
        copy
    }

    pub fn in_game(&self) -> bool {
        self.status.lock().game.is_some()
    }

    fn gui_busy(&self) -> bool {
        self.gui_open() && self.gui_busy.load(Relaxed)
    }

    fn gui_open(&self) -> bool {
        self.gui_seen.lock().is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }
}

/// Distribui os pacotes de uma saída. Sobrevive a reinícios da captura, para
/// o histórico do replay e a gravação continuarem.
pub(crate) struct Hub(pub Mutex<HubState>);

pub(crate) struct HubState {
    label: String,
    pub info: Option<Arc<StreamInfo>>,
    ring: Option<ReplayBuffer>,
    recorder: Option<Recorder>,
    pub preview: Option<Decoder>,
}

impl Hub {
    fn consume(&self, ev: StreamEvent) {
        let mut h = self.0.lock();
        if let Some(r) = &h.recorder {
            r.push(&ev);
        }
        if let Some(p) = &mut h.preview {
            p.push(&ev);
        }
        match ev {
            StreamEvent::Info(i) => {
                // A prévia é recriada com o novo formato na próxima leitura.
                h.preview = None;
                if let Some(r) = &mut h.ring {
                    r.set_info(i.clone());
                }
                h.info = Some(i);
            }
            StreamEvent::Packet(p) => {
                if let Some(r) = &mut h.ring {
                    r.push(p);
                }
            }
        }
    }
}

struct Output {
    key: String,
    capture: Capture,
    events: Receiver<CaptureEvent>,
    status: OutputStatus,
    sampled: (Instant, Stats),
    started: Instant,
}

struct RecordingSession {
    id: String,
    begin_at: Instant,
    started: bool,
    finishing: bool,
    stop_at: Option<Instant>,
    game: String,
    events: Vec<(String, Receiver<RecorderEvent>)>,
    paused: bool,
}

struct Backoff {
    failures: u32,
    next: Instant,
}

pub(crate) struct Engine {
    dirs: AppDirs,
    session: Session,
    shared: Arc<Shared>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    settings: Settings,
    settings_revision: u64,
    want_replay: bool,
    game: Option<Game>,
    hubs: BTreeMap<String, Arc<Hub>>,
    outputs: Vec<Output>,
    /// Configuração com que a captura atual foi iniciada.
    active: Option<Settings>,
    recording: Option<RecordingSession>,
    encoders: Option<Vec<Encoder>>,
    phase: Phase,
    backoff: Backoff,
    /// O sistema ou o usuário encerrou a captura: só volta com uma nova ação.
    blocked: bool,
    #[cfg(target_os = "linux")]
    cast: Option<Arc<rustclipper_platform::portal::ScreenCast>>,
    /// A conexão atual do portal já foi usada por outro pipeline.
    #[cfg(target_os = "linux")]
    cast_used: bool,
    /// O usuário pediu a fonte só para a prévia.
    #[cfg(target_os = "linux")]
    pick: bool,
    #[cfg(target_os = "linux")]
    cast_kind: Option<(bool, bool, bool)>,
    #[cfg(target_os = "linux")]
    cast_pending: bool,
    /// Tela da última autorização, para achá-la em uma imagem de todas.
    #[cfg(target_os = "linux")]
    cast_area: Option<Rect>,
    overlay: Arc<Overlay>,
    shots: Sender<ShotJob>,
    /// Capturas de tela ainda não gravadas.
    shooting: Arc<AtomicU32>,
    selecting: Arc<shot::Selecting>,
    /// Avisar quando o replay pedido estiver mesmo guardando.
    announce_replay: bool,
    push_to_talk: bool,
    hotkeys: Hotkeys,
    /// Última ação pedida por cada atalho e as respostas ainda esperadas.
    outcomes: BTreeMap<String, Outcome>,
    waiting: Vec<(String, Receiver<Reply>)>,
    tray: Tray,
    tray_model: Model,
    events: VecDeque<Event>,
    event_seq: u64,
    media_revision: u64,
    saving: Arc<AtomicU32>,
    /// Finalizações em andamento; o encerramento espera por elas.
    finishing: Arc<AtomicU32>,
    journal: Journal,
    interrupted: Vec<Entry>,
    monitors_checked: Instant,
    layout_seen: Option<Vec<(String, Rect, u64)>>,
    slow_tick: Instant,
    system: sysinfo::System,
    cpu: f32,
    memory: u64,
    free: u64,
    space_warned: bool,
    overload_warned: bool,
    ring_serial: u32,
    updater: Updater,
    /// Instalar a atualização pendente ao encerrar, se o usuário escolheu.
    exit_install: bool,
    quit: bool,
}

fn container_for(info: &StreamInfo, wanted: Container) -> Container {
    let video = info.tracks.iter().find(|t| t.kind == TrackKind::Video);
    let name = video.map(|t| t.caps.split(',').next().unwrap_or("")).unwrap_or("");
    let codec = match name {
        "video/x-h265" => VideoCodec::Hevc,
        "video/x-av1" => VideoCodec::Av1,
        "video/x-vp9" => VideoCodec::Vp9,
        _ => VideoCodec::H264,
    };
    let audio_ok = info.tracks.iter().filter(|t| t.kind == TrackKind::Audio).all(|t| {
        let c = match t.caps.split(',').next().unwrap_or("") {
            "audio/x-opus" => AudioCodec::Opus,
            "audio/x-flac" => AudioCodec::Flac,
            _ => AudioCodec::Aac,
        };
        wanted.supports_audio(c)
    });
    if wanted.supports_video(codec) && audio_ok { wanted } else { Container::Mkv }
}

/// O que, se mudar, exige reiniciar o codificador.
fn capture_part(s: &Settings) -> (settings::Capture, Video, Audio) {
    let mut a = s.audio.clone();
    // Ganhos, nomes e ordem do mixer mudam com a captura em andamento.
    (a.system.volume, a.system.muted, a.microphone.volume) = (0.0, false, 0.0);
    a.app_mix.clear();
    a.names.clear();
    a.order.clear();
    a.microphone.enabled = false;
    a.push_to_talk = false;
    let mut v = s.video.clone();
    v.container = Container::Mkv;
    (s.capture.clone(), v, a)
}

fn existing_ancestor(p: &Path) -> &Path {
    p.ancestors().find(|a| a.exists()).unwrap_or(p)
}

struct CountGuard(Arc<AtomicU32>);
impl CountGuard {
    fn new(c: &Arc<AtomicU32>) -> Self {
        c.fetch_add(1, Relaxed);
        Self(c.clone())
    }
}
impl Drop for CountGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        tracing::error!("thread {name}: {e}");
    }
}

/// Testa os codificadores em outro processo, porque um driver com defeito pode
/// derrubar quem o usa.
fn detect_encoders() -> Vec<encoders::Encoder> {
    let exe = match rustclipper_core::process::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            tracing::warn!("teste de codificadores no próprio processo: {e}");
            return encoders::detect();
        }
    };
    encoders::detect_isolated(|ids| {
        let mut c = std::process::Command::new(&exe);
        c.arg("probe-encoders").args(ids);
        c
    })
}

impl Engine {
    pub fn new(dirs: AppDirs, shared: Arc<Shared>, tx: Sender<Msg>, rx: Receiver<Msg>) -> Result<Self> {
        let loaded = settings::load(&dirs.settings_file());
        let settings = loaded.settings;
        i18n::set_language(settings.interface.language);
        let session = Session::detect();
        tracing::info!(?session, version = rustclipper_core::VERSION, "iniciando");

        let t = tx.clone();
        spawn("probe", move || {
            let found = detect_encoders();
            rustclipper_platform::release_unused_memory();
            let _ = t.send(Msg::Encoders(found));
        });
        let t = tx.clone();
        shared.monitor.clone().run(move || {
            let _ = t.send(Msg::SourceFree);
        })?;
        shared.detect_games.store(settings.detect_games, Relaxed);
        spawn_game_detector(shared.clone(), tx.clone(), dirs.settings_file());

        let act = |tx: &Sender<Msg>| {
            let tx = tx.clone();
            move |a: &str, down: bool| {
                let _ = tx.send(Msg::Action(a.into(), down));
            }
        };
        *shared.desk.options.lock() = settings.hotkey_options.clone();
        let hotkeys = Hotkeys::start(hotkeys::Setup {
            config: hotkey_config(&settings),
            session,
            state: dirs.state.clone(),
            describe: |a| tr_dyn(&format!("action.{a}")),
            on: Arc::new(act(&tx)),
        });
        let _ = shared.desk.hotkeys.set(hotkeys.clone());
        let on_tray = act(&tx);
        let tray_model = Model::default();
        let tray = Tray::start(tray_model.clone(), Arc::new(move |a| on_tray(a, true)));

        let overlay = Arc::new(Overlay::start(session, |c| notify::send(&c.title, &c.body, c.group)));
        let selecting = Arc::<shot::Selecting>::default();
        let shots = spawn_shots(overlay.clone(), selecting.clone(), tx.clone());

        // Sobras de uma execução anterior: o cache pertence só ao aplicativo.
        let ring_dir = dirs.cache.join("replay");
        if ring_dir.is_dir() {
            let _ = std::fs::remove_dir_all(&ring_dir);
        }
        let journal = Journal::new(dirs.journal());
        let interrupted = journal.interrupted();
        let now = Instant::now();
        let updater = Updater::new(&dirs, rustclipper_platform::network::metered);
        let mut e = Self {
            want_replay: settings.first_run_done && settings.startup.replay_on_start,
            dirs,
            session,
            shared,
            tx,
            rx,
            settings,
            settings_revision: 1,
            game: None,
            hubs: BTreeMap::new(),
            outputs: vec![],
            active: None,
            recording: None,
            encoders: None,
            phase: Phase::Idle,
            backoff: Backoff { failures: 0, next: now },
            blocked: false,
            #[cfg(target_os = "linux")]
            cast: None,
            #[cfg(target_os = "linux")]
            cast_used: false,
            #[cfg(target_os = "linux")]
            pick: false,
            #[cfg(target_os = "linux")]
            cast_kind: None,
            #[cfg(target_os = "linux")]
            cast_pending: false,
            #[cfg(target_os = "linux")]
            cast_area: None,
            overlay,
            shots,
            shooting: Arc::default(),
            selecting,
            announce_replay: false,
            push_to_talk: false,
            hotkeys,
            outcomes: BTreeMap::new(),
            waiting: vec![],
            tray,
            tray_model,
            events: VecDeque::new(),
            event_seq: 0,
            media_revision: 0,
            saving: Arc::default(),
            finishing: Arc::default(),
            journal,
            interrupted,
            monitors_checked: now,
            layout_seen: None,
            slow_tick: now - Duration::from_secs(60),
            system: sysinfo::System::new(),
            cpu: 0.0,
            memory: 0,
            free: 0,
            space_warned: false,
            overload_warned: false,
            ring_serial: 0,
            updater,
            exit_install: true,
            quit: false,
        };
        for w in loaded.warnings {
            tracing::warn!("configuração: {w}");
        }
        if !e.interrupted.is_empty() {
            e.say(tr("event.interrupted"), false);
        }
        Ok(e)
    }

    pub fn run(mut self) {
        let mut next = Instant::now();
        while !self.quit {
            let wait = next.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(wait) {
                Ok(m) => self.handle(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= next {
                let busy = !self.outputs.is_empty() || self.recording.is_some();
                next = Instant::now() + Duration::from_millis(if busy { 200 } else { 500 });
                self.tick();
            }
            self.reconcile();
            self.publish();
        }
        self.shutdown();
    }

    fn shutdown(&mut self) {
        tracing::info!("encerrando");
        // Primeiro as teclas: nenhuma pode ficar presa a um programa fechando.
        self.hotkeys.stop();
        let replay = std::mem::take(&mut self.want_replay);
        // Uma seleção de área aberta não tem mais a quem responder.
        self.selecting.cancel();
        self.stop_recording();
        self.publish();
        if self.shared.gui_open() {
            // Tempo para a interface ler o aviso e fechar.
            std::thread::sleep(Duration::from_millis(1200));
        }
        let began = Instant::now();
        let within = |secs| began.elapsed() < Duration::from_secs(secs);
        // Uma imagem pode estar esperando um diálogo do sistema sem resposta.
        while (self.recording.is_some() || self.finishing.load(Relaxed) > 0 || self.saving.load(Relaxed) > 0)
            && within(180)
            || self.shooting.load(Relaxed) > 0 && within(5)
        {
            self.poll_recorders();
            while let Ok(m) = self.rx.try_recv() {
                if let Msg::Media { .. } | Msg::Shot { .. } = m {
                    self.handle(m);
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        while let Ok(m) = self.rx.try_recv() {
            if let Msg::Media { .. } | Msg::Shot { .. } = m {
                self.handle(m);
            }
        }
        self.shared.monitor.capturing(vec![], None);
        self.outputs.clear();
        self.hubs.clear();
        // A thread do cache termina de apagar os segmentos.
        std::thread::sleep(Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(self.dirs.cache.join("replay"));
        let pending = self.recording.is_some() || self.saving.load(Relaxed) > 0;
        if self.exit_install && !pending && !self.shared.gui_busy() {
            let a = Activity { replay, ..Default::default() };
            self.updater.on_exit(&a, &self.settings.updates);
        }
    }

    // ---- configuração efetiva -------------------------------------------

    fn profile(&self) -> Option<&GameProfile> {
        let g = self.game.as_ref()?;
        self.settings.games.iter().find(|p| p.matches(&g.name, g.steam_app_id))
    }
    fn effective(&self) -> Settings {
        self.settings.for_game(self.profile())
    }
    fn game_name(&self) -> String {
        self.game.as_ref().map_or(DESKTOP.into(), |g| g.name.clone())
    }
    fn library_root(&self) -> PathBuf {
        self.settings.storage.library.clone().unwrap_or_else(|| self.dirs.library_root())
    }
    /// Pasta raiz e nome da pasta para o jogo atual.
    fn destination(&self, kind: MediaKind, game: &str) -> PathBuf {
        match self.settings.games.iter().find(|p| p.name == game).and_then(|p| p.folder.clone()) {
            Some(f) => f.join(kind.folder()),
            None => naming::media_dir(&self.library_root(), game, kind),
        }
    }

    fn replay_effective(&self) -> bool {
        let auto = self.profile().is_some_and(|p| p.auto_replay);
        (self.want_replay && (!self.settings.startup.replay_only_in_games || self.game.is_some())) || auto
    }

    // ---- mensagens -------------------------------------------------------

    fn say(&mut self, text: impl Into<String>, error: bool) {
        self.tell(Notice::text(&text.into(), error));
    }

    /// Aviso no programa e, conforme as preferências, sobre a tela ou pelo
    /// sistema.
    fn tell(&mut self, n: Notice) {
        let (text, error) = (n.history(), n.error());
        if error {
            tracing::error!("{text}");
        } else {
            tracing::info!("{text}");
        }
        self.present(&n);
        self.event_seq += 1;
        self.events.push_back(Event {
            seq: self.event_seq,
            at: chrono::Utc::now().timestamp(),
            error,
            text,
            path: n.path,
        });
        while self.events.len() > 20 {
            self.events.pop_front();
        }
    }

    fn present(&self, n: &Notice) {
        let s = &self.settings.notifications;
        if !s.enabled {
            return;
        }
        let all = monitors::list().unwrap_or_default();
        let to = route(
            s,
            &Scene {
                game: self.game.is_some(),
                recording: self.recording.as_ref().is_some_and(|r| r.started && !r.finishing),
                hidden: !self.shared.gui_open() || self.shared.gui_hidden.load(Relaxed),
                captured: self.captured(&all),
                monitors: &all,
                overlay: self.overlay.support().ok(),
                quiet: notify::quiet(),
            },
        );
        tracing::debug!(?to, "destino do aviso");
        let card = n.outside(s.hide_names);
        if to == Route::Sound || (s.sound && to != Route::Inside) {
            chime::play(s.volume as f32 / 100.0, n.error());
        }
        match to {
            Route::Inside | Route::Sound => {}
            Route::Overlay(monitor) => self.overlay.show(
                card,
                Look { corner: s.corner, seconds: s.seconds, opacity: s.opacity as f32 / 100.0, monitor },
            ),
            Route::System => match &n.path {
                None => notify::send(&card.title, &card.body, card.group),
                Some(p) => self.ask_to_open(&card.title, &card.body, p.clone()),
            },
        }
    }

    /// Aviso do sistema que oferece abrir o arquivo.
    fn ask_to_open(&self, title: &str, body: &str, p: PathBuf) {
        let tx = self.tx.clone();
        let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp");
        let open = if image { "notify.image" } else { "notify.open" };
        notify::ask(title, body, &[("open", tr(open)), ("folder", tr("notify.folder"))], true, move |a| {
            match a {
                "folder" => rustclipper_platform::reveal(&p),
                _ => {
                    let c = Command::OpenGui { page: Some(format!("media:{}", p.display())) };
                    let _ = tx.send(Msg::Command(c, crossbeam_channel::bounded(1).0));
                }
            }
        });
    }

    /// Monitores que aparecem inteiros no que está sendo capturado.
    fn captured(&self, all: &[monitors::Monitor]) -> Vec<String> {
        let Some(a) = self.active.as_ref().filter(|_| !self.outputs.is_empty()) else { return vec![] };
        if a.capture.mode == SourceMode::Window {
            return vec![];
        }
        #[cfg(target_os = "linux")]
        if self.session == Session::Wayland {
            let streams = self.cast.iter().flat_map(|c| &c.streams).filter_map(|s| s.position);
            let found: Vec<_> =
                streams.filter_map(|p| all.iter().find(|m| (m.x, m.y) == p).map(|m| m.id.clone())).collect();
            // Sem a posição, qualquer um deles pode ser o capturado.
            return if found.is_empty() { all.iter().map(|m| m.id.clone()).collect() } else { found };
        }
        sources::chosen(a, all).unwrap_or_default().into_iter().map(|m| m.id).collect()
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Command(c, reply) => {
                if let Some(r) = self.command(c, &reply) {
                    let _ = reply.send(match r {
                        Ok(r) => r,
                        Err(e) => Reply::Error(format!("{e:#}")),
                    });
                }
            }
            Msg::Action(a, down) => self.action(&a, down),
            Msg::Terminate => {
                // Com o sistema desligando não é hora de trocar arquivos.
                self.exit_install = false;
                self.quit = true;
            }
            Msg::Game(g) => {
                if self.game != g {
                    tracing::info!(?g, "jogo em execução");
                    self.game = g;
                    // O perfil do jogo pode ter ganhos próprios.
                    self.apply_mix();
                }
            }
            Msg::Encoders(list) => {
                *self.shared.encoders.lock() = list.clone();
                self.encoders = Some(list);
                self.backoff.next = Instant::now();
            }
            Msg::SourceFree => {
                #[cfg(target_os = "linux")]
                {
                    self.cast_used = true;
                }
            }
            #[cfg(target_os = "linux")]
            Msg::Cast(r) => {
                self.cast_pending = false;
                self.pick = false;
                match r {
                    Ok(c) => {
                        self.cast_area = c.streams.first().and_then(|s| {
                            let ((x, y), (width, height)) = s.position.zip(s.size)?;
                            Some(Rect { x, y, width, height })
                        });
                        self.cast = Some(Arc::new(c));
                        self.cast_used = false;
                        self.phase = Phase::Starting;
                    }
                    Err(e) => {
                        self.blocked |= rustclipper_platform::portal::was_denied(&e);
                        self.fail(format!("{e:#}"));
                    }
                }
            }
            Msg::Media { kind, game, result, notice } => self.media_done(kind, &game, result, notice),
            Msg::Shot { game, result, open } => self.shot_done(&game, result, open),
            Msg::Area(screen, area) => {
                self.settings.screenshot.last_region = Some((screen, area));
                self.persist();
            }
        }
    }

    fn action(&mut self, a: &str, down: bool) {
        if a == "push_to_talk" {
            self.push_to_talk = down;
            if self.settings.audio.push_to_talk {
                self.apply_mix();
            }
            return;
        }
        if !down {
            return;
        }
        self.outcomes.insert(a.into(), Outcome { at_ms: now_ms(), ..Default::default() });
        let (reply, answer) = crossbeam_channel::bounded(1);
        let command = match a {
            "toggle_recording" => Command::ToggleRecording,
            "toggle_pause" => Command::PauseRecording(None),
            "save_replay" => Command::SaveReplay { seconds: None },
            "toggle_replay" => Command::SetReplay(None),
            "screenshot" => Command::Screenshot(Shot::default()),
            "screenshot_region" => Command::Screenshot(Shot::region()),
            "toggle_microphone" => Command::SetMicrophone(None),
            "emergency_stop" => Command::EmergencyStop,
            "open" => Command::OpenGui { page: None },
            "open_gallery" => Command::OpenGui { page: Some("gallery".into()) },
            "settings" => Command::OpenGui { page: Some("settings".into()) },
            "open_folder" => {
                let root = self.library_root();
                let _ = std::fs::create_dir_all(&root);
                rustclipper_platform::open_path(&root);
                self.finished(a, Ok(Reply::Ok));
                return;
            }
            "quit" => Command::Shutdown,
            other => match other.strip_prefix("save_replay_").and_then(|s| s.parse().ok()) {
                Some(s) => Command::SaveReplay { seconds: Some(s) },
                None => return,
            },
        };
        // A captura de tela informa a própria falha.
        let told = matches!(command, Command::Screenshot(_));
        match self.command(command, &reply) {
            None => {
                self.waiting.retain(|(w, _)| w != a);
                self.waiting.push((a.into(), answer));
            }
            Some(r) => {
                if let Err(e) = &r
                    && !told
                {
                    self.tell(Notice::failure(Icon::App, rustclipper_core::APP_NAME, e));
                }
                self.finished(a, r);
            }
        }
    }

    /// Anota como terminou uma ação pedida por atalho.
    fn finished(&mut self, action: &str, r: Result<Reply>) {
        let o = self.outcomes.entry(action.into()).or_default();
        (o.ok, o.text) = match r {
            Ok(Reply::Error(e)) => (Some(false), e),
            Err(e) => (Some(false), format!("{e:#}")),
            Ok(Reply::Text(t)) => (Some(true), t),
            Ok(_) => (Some(true), String::new()),
        };
        tracing::debug!(action, ok = ?o.ok, "ação de atalho concluída");
    }

    fn poll_outcomes(&mut self) {
        let mut done = vec![];
        self.waiting.retain(|(a, rx)| match rx.try_recv() {
            Err(crossbeam_channel::TryRecvError::Empty) => true,
            Ok(r) => {
                done.push((a.clone(), Ok(r)));
                false
            }
            Err(e) => {
                done.push((a.clone(), Err(anyhow!(e))));
                false
            }
        });
        for (a, r) in done {
            self.finished(&a, r);
        }
    }

    /// `None` quando a resposta será enviada mais tarde por outra thread.
    fn command(&mut self, c: Command, reply: &Sender<Reply>) -> Option<Result<Reply>> {
        let ok = Ok(Reply::Ok);
        Some(match c {
            Command::SetReplay(on) => {
                let was = self.want_replay;
                self.want_replay = on.unwrap_or(!was);
                self.unblock();
                self.announce_replay = self.want_replay && !was;
                if was && !self.want_replay {
                    self.tell(Notice::new(Icon::Replay, Tone::Info, tr("event.replay_off"), ""));
                } else if self.announce_replay && !self.replay_effective() {
                    self.announce_replay = false;
                    let (title, body) = (tr("event.replay_on"), tr("notice.replay_waiting"));
                    self.tell(Notice::new(Icon::Replay, Tone::Info, title, body));
                }
                if !self.want_replay {
                    self.phase = if self.outputs.is_empty() { Phase::Idle } else { self.phase.clone() };
                }
                ok
            }
            Command::SaveReplay { seconds } => match self.save_replay(seconds, reply) {
                Ok(()) => return None,
                Err(e) => Err(e),
            },
            Command::StartRecording => self.start_recording().map(|()| Reply::Ok),
            Command::StopRecording if self.recording.is_none() => Err(anyhow!(tr("error.not_recording"))),
            Command::StopRecording => {
                self.stop_recording();
                ok
            }
            Command::ToggleRecording if self.recording.is_some() => {
                self.stop_recording();
                ok
            }
            Command::ToggleRecording => self.start_recording().map(|()| Reply::Ok),
            Command::PauseRecording(p) => self.pause(p).map(|()| Reply::Ok),
            Command::Screenshot(shot) => match self.screenshot(shot, reply) {
                Ok(()) => return None,
                Err(e) => {
                    self.tell(Notice::failure(Icon::Shot, tr("event.shot_failed"), &e).grouped("shot"));
                    Err(e)
                }
            },
            Command::TestNotice => {
                self.present(&Notice::new(
                    Icon::App,
                    Tone::Success,
                    tr("notice.test"),
                    tr("notice.test_body"),
                ));
                ok
            }
            Command::SetMicrophone(on) => {
                let on = on.unwrap_or(!self.settings.audio.microphone.enabled);
                self.settings.audio.microphone.enabled = on;
                self.apply_mix();
                self.persist();
                let title = tr(if on { "event.mic_on" } else { "event.mic_off" });
                self.tell(Notice::new(Icon::Microphone, Tone::Info, title, ""));
                ok
            }
            Command::SetVolume { key, volume, live } => {
                let game = self.game.as_ref().map(|g| (g.name.as_str(), g.steam_app_id));
                self.settings.set_gain(&key, volume, game);
                self.apply_mix();
                if !live {
                    self.persist();
                }
                ok
            }
            Command::SetMuted { key, muted } if key == "mic" => {
                return self.command(Command::SetMicrophone(Some(!muted)), reply);
            }
            Command::SetMuted { key, muted } => {
                self.settings.set_muted(&key, muted);
                self.apply_mix();
                self.persist();
                ok
            }
            Command::GetSettings => Ok(Reply::Settings(Box::new(self.settings.clone()))),
            Command::SetSettings(s) => self.set_settings(*s).map(|()| Reply::Ok),
            Command::EmergencyStop => {
                self.want_replay = false;
                self.stop_recording();
                for o in &self.outputs {
                    o.capture.meters.set_muted("mic", true);
                }
                self.blocked = true;
                self.say(tr("event.emergency"), false);
                ok
            }
            Command::ChooseSource => {
                self.forget_cast();
                self.unblock();
                self.open_source();
                ok
            }
            Command::OpenSource => {
                self.unblock();
                self.open_source();
                ok
            }
            Command::DetectEncoders => {
                let t = self.tx.clone();
                spawn("probe", move || {
                    let found = detect_encoders();
                    rustclipper_platform::release_unused_memory();
                    let _ = t.send(Msg::Encoders(found));
                });
                ok
            }
            Command::Interrupted => {
                Ok(Reply::Interrupted(self.interrupted.iter().map(journal::describe).collect()))
            }
            Command::Recover(id) => match self.take_interrupted(&id) {
                Some(e) => {
                    let (t, j, g) = (self.tx.clone(), self.journal.clone(), CountGuard::new(&self.finishing));
                    spawn("recover", move || {
                        let _g = g;
                        let result = recording::recover(&e, &j);
                        let notice =
                            Some(Notice::new(Icon::Record, Tone::Success, tr("event.recovered"), ""));
                        let _ =
                            t.send(Msg::Media { kind: MediaKind::Recording, game: e.game, result, notice });
                    });
                    ok
                }
                None => Err(anyhow!(tr("error.not_found"))),
            },
            Command::Discard(id) => match self.take_interrupted(&id) {
                Some(e) => {
                    let r = std::fs::remove_file(&e.part);
                    replay_save::remove_if_empty(&e.output);
                    self.journal.finish(&e.id);
                    r.map(|()| Reply::Ok).map_err(Into::into)
                }
                None => Err(anyhow!(tr("error.not_found"))),
            },
            Command::OpenGui { page } => {
                let page = page.unwrap_or_else(|| "home".into());
                if self.shared.gui_open() {
                    self.shared.status.lock().open_page = Some(page);
                    ok
                } else {
                    crate::client::spawn_self(&["open", "--page", &page]).map(|()| Reply::Ok)
                }
            }
            Command::Update(r) => {
                let a = self.activity();
                self.updater
                    .request(r, &a, &self.settings.updates)
                    .map_err(|e| anyhow!(e.text()))
                    .map(|()| Reply::Ok)
            }
            Command::UpdateNotes => Ok(Reply::Text(self.updater.notes())),
            Command::Shutdown => {
                self.quit = true;
                ok
            }
            // A tecla já mudou de dono; aqui fica a preferência do usuário.
            Command::Hotkeys(r) => {
                let o = &mut self.settings.hotkey_options;
                match r {
                    HotkeyRequest::Redirect(a) => {
                        o.prioritized.insert(a);
                        if o.priority == HotkeyPriority::Normal {
                            o.priority = HotkeyPriority::WhileRunning;
                        }
                    }
                    HotkeyRequest::Restore(a) => {
                        o.prioritized.remove(&a);
                    }
                    _ => {}
                }
                *self.shared.desk.options.lock() = o.clone();
                self.persist();
                ok
            }
            // Respondidos em `server::serve`.
            Command::Status { .. }
            | Command::Monitors
            | Command::Windows
            | Command::AudioDevices
            | Command::AudioApps
            | Command::Encoders
            | Command::Meters
            | Command::HotkeyDispatch { .. }
            | Command::Preview { .. } => ok,
        })
    }

    fn take_interrupted(&mut self, id: &str) -> Option<Entry> {
        let i = self.interrupted.iter().position(|e| e.id == id)?;
        Some(self.interrupted.remove(i))
    }

    fn unblock(&mut self) {
        self.blocked = false;
        self.backoff = Backoff { failures: 0, next: Instant::now() };
        if matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Idle;
        }
    }

    fn persist(&mut self) {
        self.settings_revision += 1;
        if let Err(e) = settings::save(&self.dirs.settings_file(), &self.settings) {
            self.say(tr_with("error.settings", &[("error", &format!("{e:#}"))]), true);
        }
    }

    fn set_settings(&mut self, mut new: Settings) -> Result<()> {
        for w in new.validate() {
            tracing::warn!("configuração ajustada: {w}");
        }
        if let Some((a, b)) = new.hotkey_conflicts().first() {
            bail!(
                "{}: {} / {}",
                tr("error.hotkey_conflict"),
                tr_dyn(&format!("action.{a}")),
                tr_dyn(&format!("action.{b}"))
            );
        }
        // Só o que mudou: uma combinação antiga não pode impedir de salvar o resto.
        let changed =
            |(a, k): &(&String, &String)| !k.is_empty() && self.settings.hotkeys.get(*a) != Some(*k);
        for (_, k) in new.hotkeys.iter().filter(changed) {
            hotkeys::validate(k).map_err(|e| anyhow!("{}: {e}", hotkeys::pretty(k)))?;
        }
        let old = std::mem::replace(&mut self.settings, new);
        let s = &self.settings;
        i18n::set_language(s.interface.language);
        self.shared.detect_games.store(s.detect_games, Relaxed);
        *self.shared.desk.options.lock() = s.hotkey_options.clone();
        let registered = |s: &Settings| {
            let o = &s.hotkey_options;
            (s.hotkeys.clone(), o.backend, o.priority == HotkeyPriority::Disabled)
        };
        if registered(&old) != registered(s) {
            self.hotkeys.update(hotkey_config(s));
        }
        let startup = s.first_run_done && (old.startup != s.startup || !old.first_run_done);
        if (old.replay.storage, old.replay.ram_limit_mb, old.replay.disk_limit_mb)
            != (s.replay.storage, s.replay.ram_limit_mb, s.replay.disk_limit_mb)
            || old.storage.cache != s.storage.cache
        {
            for h in self.hubs.values() {
                h.0.lock().ring = None;
            }
        }
        self.apply_mix();
        self.persist();
        self.unblock();
        if startup {
            let s = &self.settings.startup;
            autostart::set(s.with_system, s.minimized).context("inicialização automática")?;
        }
        Ok(())
    }

    // ---- mixer -----------------------------------------------------------

    /// Aplica ganhos e silêncios a tudo o que está aberto, sem reiniciar nada.
    fn apply_mix(&mut self) {
        let s = self.effective();
        let on = s.audio.microphone.enabled;
        let held = s.audio.push_to_talk && !self.push_to_talk;
        let mix = |channel: &str| {
            let (gain, muted) = s.audio.mix(channel);
            (gain, muted || (channel == "mic" && held))
        };
        self.shared.monitor.apply(mix);
        for o in &self.outputs {
            if on && !o.capture.has_audio("mic") {
                // Sem nenhuma faixa de áudio, `reconcile` reinicia a captura.
                o.capture.add_audio(sources::microphone(&s));
            }
            o.capture.meters.apply(mix);
        }
    }

    // ---- captura ---------------------------------------------------------

    fn need_capture(&self) -> bool {
        self.replay_effective() || self.recording.is_some()
    }

    fn fail(&mut self, text: String) {
        let first = self.backoff.failures == 0;
        self.backoff.failures += 1;
        let secs = (3u64 << self.backoff.failures.min(4)).min(30);
        self.backoff.next = Instant::now() + Duration::from_secs(secs);
        self.phase = Phase::Failed(text.clone());
        // Tentativas repetidas não geram uma notificação cada.
        if first {
            self.say(tr_with("event.capture_failed", &[("error", &text)]), true);
        }
        if self.recording.as_ref().is_some_and(|r| !r.started) || self.blocked {
            self.stop_recording();
        }
    }

    /// Aproxima o que está rodando do que deveria estar.
    fn reconcile(&mut self) {
        if !self.need_capture() {
            if !self.outputs.is_empty() {
                self.stop_outputs();
            }
            if !matches!(self.phase, Phase::Failed(_)) {
                self.phase = Phase::Idle;
            }
            self.hubs.clear();
            self.idle();
            return;
        }
        let wanted = self.effective();
        if let Some(active) = &self.active
            && !self.outputs.is_empty()
        {
            let no_track =
                wanted.audio.microphone.enabled && !self.outputs.iter().any(|o| o.capture.has_audio("mic"));
            let changed = capture_part(active) != capture_part(&wanted) || no_track;
            // Reiniciar durante uma gravação a dividiria; a mudança espera.
            if changed && self.recording.is_none() {
                tracing::info!("reiniciando a captura com a nova configuração");
                self.stop_outputs();
            }
        }
        self.sync_rings(&wanted);
        if std::mem::take(&mut self.announce_replay) {
            // Só depois de a captura entregar o primeiro frame.
            self.announce_replay = self.outputs.is_empty();
            if !self.announce_replay {
                let kept = tr_with("notice.replay_keeping", &[("duration", &spoken(wanted.replay.seconds))]);
                self.tell(Notice::new(Icon::Replay, Tone::Success, tr("event.replay_on"), kept));
            }
        }
        if !self.outputs.is_empty() || self.blocked || Instant::now() < self.backoff.next {
            return;
        }
        if let Err(e) = self.start_capture(&wanted) {
            self.fail(format!("{e:#}"));
        }
    }

    fn stop_outputs(&mut self) {
        // A prévia usa as texturas da captura: sai antes dela.
        self.shared.monitor.capturing(vec![], None);
        self.outputs.clear();
        self.active = None;
        rustclipper_platform::release_unused_memory();
    }

    /// Cria, ajusta ou remove o buffer de replay de cada saída.
    fn sync_rings(&mut self, s: &Settings) {
        let on = self.replay_effective();
        let duration = s.replay.seconds as i64 * SECOND;
        let base = s.storage.cache.clone().unwrap_or_else(|| self.dirs.cache.clone()).join("replay");
        for h in self.hubs.values() {
            let mut h = h.0.lock();
            if !on {
                h.ring = None;
                continue;
            }
            if let Some(r) = &mut h.ring {
                r.set_duration(duration);
                continue;
            }
            self.ring_serial += 1;
            let policy = Policy {
                duration,
                storage: s.replay.storage,
                ram_limit: s.replay.ram_limit_mb as u64 * 1_000_000,
                disk_limit: s.replay.disk_limit_mb as u64 * 1_000_000,
            };
            let dir = base.join(format!("{}-{}", std::process::id(), self.ring_serial));
            match ReplayBuffer::new(policy.clone(), &dir) {
                Ok(mut r) => {
                    if let Some(i) = &h.info {
                        r.set_info(i.clone());
                    }
                    h.ring = Some(r);
                }
                Err(e) => {
                    tracing::error!("cache de replay em {}: {e}; usando só a RAM", dir.display());
                    let ram = Policy { storage: ReplayStorage::Ram, ..policy };
                    h.ring = ReplayBuffer::new(ram, &dir).ok();
                }
            }
        }
    }

    fn start_capture(&mut self, s: &Settings) -> Result<()> {
        let Some(list) = self.encoders.clone() else {
            self.phase = Phase::Starting;
            return Ok(());
        };
        if self.session == Session::Headless {
            bail!(tr("error.no_session"));
        }
        #[cfg(target_os = "linux")]
        if self.session == Session::Wayland && !self.ready_cast(s) {
            return Ok(());
        }
        let encoder = encoders::choose(&list, &s.video)?.clone();
        self.phase = Phase::Starting;
        if !self.shared.monitor.close_idle() {
            // A prévia ainda segura a fonte; `SourceFree` avisa quando soltar.
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        {
            self.fresh_cast();
            self.cast_used = true;
        }
        self.publish();
        let targets = sources::build(
            s,
            self.session,
            &encoder,
            #[cfg(target_os = "linux")]
            self.cast.as_deref(),
        )?;
        let mut outputs = vec![];
        for t in targets {
            outputs.push(self.start_output(t, &encoder)?);
        }
        let keys: Vec<String> = outputs.iter().map(|o| o.key.clone()).collect();
        self.hubs.retain(|k, _| keys.contains(k));
        let points =
            outputs.iter().filter_map(|o| Some((o.capture.tap.clone(), self.hubs.get(&o.key)?.clone())));
        let meters = outputs.first().map(|o| o.capture.meters.clone());
        self.shared.monitor.capturing(points.collect(), meters);
        self.outputs = outputs;
        self.active = Some(s.clone());
        self.phase = Phase::Capturing;
        self.backoff.failures = 0;
        self.monitors_checked = Instant::now();
        self.layout_seen = None;
        self.sync_rings(s);
        self.apply_mix();
        if !encoder.family.hardware() {
            tracing::warn!("codificação pela CPU em uso: {}", encoder.id);
        }
        Ok(())
    }

    fn start_output(&mut self, t: Target, encoder: &Encoder) -> Result<Output> {
        let hub = self
            .hubs
            .entry(t.key.clone())
            .or_insert_with(|| {
                Arc::new(Hub(Mutex::new(HubState {
                    label: t.label.clone(),
                    info: None,
                    ring: None,
                    recorder: None,
                    preview: None,
                })))
            })
            .clone();
        hub.0.lock().label = t.label.clone();
        let sink = Arc::downgrade(&hub);
        let (capture, events) = Capture::start(
            &t.spec,
            Arc::new(move |ev| {
                if let Some(h) = sink.upgrade() {
                    h.consume(ev);
                }
            }),
        )?;
        Ok(Output {
            key: t.key,
            status: OutputStatus {
                label: t.label,
                backend: capture.backend.clone(),
                path: capture.path.clone(),
                encoder: encoder.id.clone(),
                encoder_family: encoder.family.label().into(),
                codec: encoder.codec.label().into(),
                width: capture.width,
                height: capture.height,
                ..Default::default()
            },
            sampled: (Instant::now(), capture.stats()),
            started: Instant::now(),
            capture,
            events,
        })
    }

    #[cfg(target_os = "linux")]
    fn token_file(&self) -> PathBuf {
        self.dirs.state.join("portal-token")
    }

    /// Garante a autorização do portal; `false` enquanto espera o usuário.
    #[cfg(target_os = "linux")]
    fn ready_cast(&mut self, s: &Settings) -> bool {
        let multiple = matches!(s.capture.mode, SourceMode::SeparateMonitors | SourceMode::CombinedMonitors);
        let kind = (multiple, s.capture.mode == SourceMode::Window, s.capture.cursor);
        if self.cast.is_some() && self.cast_kind == Some(kind) {
            return true;
        }
        self.phase = Phase::AwaitingPermission;
        if self.cast_pending {
            return false;
        }
        self.cast = None;
        // O token guardado vale para o mesmo tipo de escolha feita antes.
        let restore = self.cast_kind.is_none_or(|k| k == kind);
        self.cast_kind = Some(kind);
        self.cast_pending = true;
        let (tx, file) = (self.tx.clone(), self.token_file());
        spawn("portal-request", move || {
            let _ = tx.send(Msg::Cast(shot::authorize(&file, kind, restore)));
        });
        false
    }

    fn forget_cast(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.stop_outputs();
            self.cast = None;
            self.cast_kind = None;
            let _ = std::fs::remove_file(self.token_file());
        }
    }

    /// Troca a conexão do portal que outro pipeline já usou.
    #[cfg(target_os = "linux")]
    fn fresh_cast(&mut self) {
        if let Some(c) = self.cast.as_ref().filter(|_| std::mem::take(&mut self.cast_used))
            && let Err(e) = c.renew()
        {
            tracing::warn!("nova conexão do portal: {e:#}");
        }
    }

    fn open_source(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.pick = self.session == Session::Wayland;
        }
    }

    /// Sem captura, só a prévia e os medidores que a interface está mostrando.
    fn idle(&mut self) {
        let monitor = self.shared.monitor.clone();
        if !self.settings.first_run_done || self.session == Session::Headless {
            monitor.close_idle();
            return;
        }
        let s = self.effective();
        #[cfg(target_os = "linux")]
        if self.session == Session::Wayland {
            if self.pick && self.ready_cast(&s) {
                self.pick = false;
            }
            // Sem prévia à vista, encerra a sessão do portal: o indicador de
            // compartilhamento do sistema deve refletir a realidade.
            if !monitor.wants_picture() {
                self.cast = None;
            }
            if !monitor.is_open() {
                self.fresh_cast();
            }
        }
        monitor.idle(
            &s,
            self.session,
            #[cfg(target_os = "linux")]
            self.cast.clone(),
        );
    }

    // ---- replay ----------------------------------------------------------

    fn name_context(&self, kind: MediaKind, game: &str, o: Option<&OutputStatus>) -> NameContext {
        let fps = self.active.as_ref().map(|a| a.video.fps);
        NameContext {
            game: game.into(),
            when: chrono::Local::now(),
            kind,
            resolution: o.map(|o| (o.width, o.height)),
            fps,
            monitor: o.filter(|_| self.outputs.len() > 1).map(|o| format!("Monitor-{}", o.label)),
            duration_secs: None,
        }
    }

    fn template(&self) -> String {
        let t = self.settings.storage.template.clone();
        // Vários arquivos da mesma sessão precisam indicar o monitor.
        if self.outputs.len() > 1 && !t.contains("{monitor}") { format!("{t}_{{monitor}}") } else { t }
    }

    fn save_replay(&mut self, seconds: Option<u32>, reply: &Sender<Reply>) -> Result<()> {
        let pressed = clock_now();
        let s = self.effective();
        if !self.replay_effective() {
            bail!(tr("error.replay_off"));
        }
        let wanted = seconds.unwrap_or(s.replay.seconds).clamp(1, REPLAY_MAX_SECS);
        let hubs: Vec<(Arc<Hub>, NameContext)> = self
            .hubs
            .iter()
            .map(|(k, h)| {
                let o = self.outputs.iter().find(|o| &o.key == k).map(|o| &o.status);
                (h.clone(), self.name_context(MediaKind::Replay, &self.game_name(), o))
            })
            .collect();
        if hubs.is_empty() {
            bail!(tr("error.replay_empty"));
        }
        let game = self.game_name();
        let job = SaveJob {
            pressed,
            wanted,
            dir: self.destination(MediaKind::Replay, &game),
            template: self.template(),
            container: s.video.container,
            precise: s.replay.save_mode == SaveMode::Precise,
            encoder: self.encoders.as_ref().and_then(|l| encoders::choose(l, &s.video).ok().cloned()),
            video: s.video.clone(),
            audio: s.audio.clone(),
            cache: self.dirs.cache.clone(),
        };
        let guard = CountGuard::new(&self.saving);
        let (tx, reply) = (self.tx.clone(), reply.clone());
        spawn("replay-save", move || {
            let _guard = guard;
            let mut paths = vec![];
            let mut error = None;
            for (hub, ctx) in hubs {
                let clips = job.collect(&hub);
                if clips.is_empty() {
                    error = Some(anyhow!(tr("error.replay_empty")));
                }
                for clip in clips {
                    let mut ctx = ctx.clone();
                    ctx.duration_secs = Some((clip.duration() / SECOND) as u32);
                    let result = job.write(&clip, &ctx);
                    match &result {
                        Ok((p, _)) => paths.push(p.display().to_string()),
                        Err(e) => error = Some(anyhow!("{e:#}")),
                    }
                    let notice = result.as_ref().ok().map(|(_, i)| {
                        let secs = (i.duration as f64 / 1e9).round() as u32;
                        // Histórico menor que o pedido é informado, não é erro.
                        let short = secs + 1 < job.wanted;
                        let body = tr_with(
                            if short { "notice.replay_short" } else { "notice.replay" },
                            &[("duration", &spoken(secs.max(1)))],
                        );
                        let n = Notice::new(Icon::Replay, Tone::Success, tr("event.replay_saved"), body);
                        if game == DESKTOP { n } else { n.named(&game) }
                    });
                    let _ =
                        tx.send(Msg::Media { kind: MediaKind::Replay, game: game.clone(), result, notice });
                }
            }
            let _ = reply.send(match error {
                Some(e) if paths.is_empty() => Reply::Error(format!("{e:#}")),
                _ => Reply::Text(paths.join("\n")),
            });
        });
        Ok(())
    }

    // ---- gravação --------------------------------------------------------

    fn start_recording(&mut self) -> Result<()> {
        if self.recording.is_some() {
            bail!(tr("error.already_recording"));
        }
        self.free = fs4::available_space(existing_ancestor(&self.library_root())).unwrap_or(u64::MAX);
        if self.free < self.settings.storage.min_free_mb as u64 * 1_000_000 {
            bail!(tr("error.no_space"));
        }
        self.unblock();
        let s = self.effective();
        self.recording = Some(RecordingSession {
            id: chrono::Local::now().format("%Y%m%d-%H%M%S%3f").to_string(),
            begin_at: Instant::now() + Duration::from_secs(s.recording.countdown_secs as u64),
            started: false,
            finishing: false,
            stop_at: None,
            game: self.game_name(),
            events: vec![],
            paused: false,
        });
        Ok(())
    }

    /// Liga os gravadores às saídas quando a captura está pronta e a contagem
    /// regressiva terminou.
    fn begin_recorders(&mut self) -> Result<()> {
        let s = self.effective();
        let Some(r) = &self.recording else { return Ok(()) };
        let limits = Limits {
            split_ns: s.recording.split_secs as i64 * SECOND,
            split_bytes: s.recording.split_mb as u64 * 1_000_000,
        };
        let (id, game) = (r.id.clone(), r.game.clone());
        let start = clock_now();
        let mut events = vec![];
        for o in &self.outputs {
            let Some(hub) = self.hubs.get(&o.key) else { continue };
            let ctx = self.name_context(MediaKind::Recording, &game, Some(&o.status));
            let dir = self.destination(MediaKind::Recording, &game);
            let (template, journal) = (self.template(), self.journal.clone());
            let (id, game, key) = (id.clone(), game.clone(), naming::sanitize(&o.key));
            let wanted = s.video.container;
            let weak = Arc::downgrade(hub);
            let mut n = 0;
            let next = Box::new(move || {
                n += 1;
                let info = weak.upgrade().and_then(|h| h.0.try_lock().and_then(|h| h.info.clone()));
                let container = info.map_or(wanted, |i| container_for(&i, wanted));
                let ctx = NameContext { when: chrono::Local::now(), ..ctx.clone() };
                let output = naming::reserve(&dir, &template, &ctx, container.ext())?;
                let part = output.with_extension("rcpart.mkv");
                let entry = Entry {
                    id: format!("{id}-{key}-{n}"),
                    part: part.clone(),
                    output,
                    container,
                    game: game.clone(),
                };
                journal.begin(&entry)?;
                Ok(part)
            });
            let (rec, ev) = Recorder::start(start, limits, next)?;
            let mut h = hub.0.lock();
            if let Some(i) = &h.info {
                rec.push(&StreamEvent::Info(i.clone()));
            }
            h.recorder = Some(rec);
            drop(h);
            o.capture.force_keyframe();
            events.push((o.key.clone(), ev));
        }
        if let Some(r) = &mut self.recording {
            r.events = events;
            r.started = true;
            let secs = s.recording.stop_after_secs;
            r.stop_at = (secs > 0).then(|| Instant::now() + Duration::from_secs(secs as u64));
        }
        let o = self.outputs.first().map(|o| (o.status.width, o.status.height)).unwrap_or_default();
        let fps = self.active.as_ref().map_or(s.video.fps, |a| a.video.fps);
        let body = dimensions(o, &tr_with("notice.fps", &[("fps", &fps.to_string())]));
        self.tell(Notice::new(Icon::Record, Tone::Success, tr("event.recording_started"), body));
        Ok(())
    }

    fn pause(&mut self, on: Option<bool>) -> Result<()> {
        let Some(r) = self.recording.as_mut().filter(|r| r.started && !r.finishing) else {
            bail!(tr("error.not_recording"));
        };
        let on = on.unwrap_or(!r.paused);
        if on == r.paused {
            return Ok(());
        }
        r.paused = on;
        for h in self.hubs.values() {
            if let Some(rec) = &mut h.0.lock().recorder {
                if on { rec.pause() } else { rec.resume() }
            }
        }
        if !on {
            self.outputs.iter().for_each(|o| o.capture.force_keyframe());
        }
        self.say(tr(if on { "event.paused" } else { "event.resumed" }), false);
        Ok(())
    }

    fn stop_recording(&mut self) {
        let Some(r) = &mut self.recording else { return };
        if !r.started {
            self.recording = None;
            return;
        }
        if !r.finishing {
            r.finishing = true;
            for h in self.hubs.values() {
                if let Some(rec) = &h.0.lock().recorder {
                    rec.stop();
                }
            }
        }
    }

    fn poll_recorders(&mut self) {
        let Some(r) = &mut self.recording else { return };
        let mut done = vec![];
        let mut failures = vec![];
        let mut parts = vec![];
        for (key, rx) in &r.events {
            for ev in rx.try_iter() {
                match ev {
                    RecorderEvent::PartDone { path, .. } => parts.push(path),
                    RecorderEvent::Failed(e) => failures.push(e),
                    RecorderEvent::Finished => done.push(key.clone()),
                }
            }
        }
        r.events.retain(|(k, _)| !done.contains(k));
        for k in &done {
            if let Some(h) = self.hubs.get(k) {
                h.0.lock().recorder = None;
            }
        }
        let over = r.started && r.events.is_empty();
        for part in parts {
            self.finalize(part);
        }
        for f in failures {
            self.tell(Notice::failure(Icon::Record, tr("event.recording_failed"), &anyhow!(f)));
        }
        if over {
            self.recording = None;
        }
    }

    fn finalize(&mut self, part: PathBuf) {
        let entries = self.journal.interrupted();
        let Some(e) = entries.into_iter().find(|e| e.part == part) else {
            tracing::error!("gravação sem registro: {}", part.display());
            return;
        };
        let (tx, j, g) = (self.tx.clone(), self.journal.clone(), CountGuard::new(&self.finishing));
        spawn("finalize", move || {
            let _g = g;
            let result = recording::finalize(&e, &j);
            let notice = result.as_ref().ok().map(|(p, i)| {
                let secs = (i.duration as f64 / 1e9).round() as u32;
                let body = tr_with("notice.duration", &[("duration", &spoken(secs))]);
                Notice::new(Icon::Record, Tone::Success, tr("event.recording_saved"), body)
                    .named(p.file_name().unwrap_or_default().to_string_lossy())
            });
            let _ = tx.send(Msg::Media { kind: MediaKind::Recording, game: e.game, result, notice });
        });
    }

    fn media_done(
        &mut self,
        kind: MediaKind,
        game: &str,
        result: Result<(PathBuf, MediaInfo)>,
        notice: Option<Notice>,
    ) {
        match result {
            Ok((path, info)) => {
                let indexed = self.index(kind, game, &path, &info);
                if let Some(n) = notice {
                    self.tell_saved(n, path, indexed);
                }
            }
            Err(e) => {
                tracing::error!("salvando {kind:?}: {e:#}");
                let (icon, title) = match kind {
                    MediaKind::Replay => (Icon::Replay, "event.replay_failed"),
                    _ => (Icon::Record, "event.recording_failed"),
                };
                self.tell(Notice::failure(icon, tr(title), &e));
            }
        }
    }

    /// Põe um arquivo pronto na biblioteca. Sem isso ele continua existindo, e
    /// a galeria o encontra ao procurar arquivos novos.
    fn index(&mut self, kind: MediaKind, game: &str, path: &Path, info: &MediaInfo) -> bool {
        self.media_revision += 1;
        let l = Library::open(&self.dirs.database(), &self.dirs.thumbnails());
        let added = l.and_then(|l| l.add(path, kind, game, info).map(|_| l));
        match added {
            Ok(l) => {
                if let Err(e) = self.clean(&l) {
                    tracing::error!("limpeza automática: {e:#}");
                }
                true
            }
            Err(e) => {
                tracing::error!("biblioteca: {e:#}");
                false
            }
        }
    }

    /// Aviso de um arquivo salvo, que também diz se ele não entrou na galeria.
    fn tell_saved(&mut self, mut n: Notice, path: PathBuf, indexed: bool) {
        if !indexed {
            (n.card.tone, n.card.body) = (Tone::Warning, tr("notice.not_indexed").into());
        }
        n.path = Some(path);
        self.tell(n);
    }

    fn shot_done(&mut self, game: &str, result: Result<Taken>, open: bool) {
        let t = match result {
            Ok(t) => t,
            Err(e) => {
                tracing::error!("captura de tela: {e:#}");
                self.tell(Notice::failure(Icon::Shot, tr("event.shot_failed"), &e).grouped("shot"));
                return;
            }
        };
        let icon = if t.region { Icon::Region } else { Icon::Shot };
        let Some((path, info)) = t.file else {
            let n = Notice::new(Icon::Copy, Tone::Success, tr("event.shot_copied"), tr("notice.copied"));
            self.tell(n.grouped("shot"));
            return;
        };
        let indexed = self.index(MediaKind::Screenshot, game, &path, &info);
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
        let title = tr(if t.region { "event.shot_region" } else { "event.screenshot" });
        let mut n = Notice::new(icon, Tone::Success, title, dimensions(t.size, &ext)).grouped("shot");
        if let Some(e) = t.warning {
            tracing::warn!("copiando a imagem: {e}");
            (n.card.tone, n.card.body) = (Tone::Warning, tr("notice.not_copied").into());
        }
        if open {
            let page = Some(format!("media:{}", path.display()));
            let _ = self.command(Command::OpenGui { page }, &crossbeam_channel::bounded(1).0);
        }
        self.tell_saved(n, path, indexed);
    }

    fn clean(&self, l: &Library) -> Result<()> {
        let s = &self.settings.storage;
        if !s.auto_clean {
            return Ok(());
        }
        for item in l.over_limit(s.library_limit_gb as u64 * 1_000_000_000)? {
            tracing::info!("limpeza automática: {}", item.path.display());
            l.delete(item.id, false)?;
        }
        Ok(())
    }

    // ---- screenshot ------------------------------------------------------

    fn screenshot(&mut self, shot: Shot, reply: &Sender<Reply>) -> Result<()> {
        // Com a seleção aberta, a imagem seria a da própria seleção.
        if self.selecting.is_open() {
            bail!(tr("error.region_open"));
        }
        let s = self.effective();
        let game = self.game_name();
        #[cfg(target_os = "linux")]
        if self.outputs.is_empty() && self.cast.is_some() {
            // Cada pipeline usa a própria conexão do portal.
            self.fresh_cast();
            self.cast_used = true;
        }
        let ways = shot::ways(
            &shot,
            shot::Situation {
                settings: &s,
                session: self.session,
                active: self.active.as_ref(),
                outputs: self
                    .outputs
                    .iter()
                    .map(|o| (o.status.label.clone(), o.capture.shot.clone()))
                    .collect(),
                #[cfg(target_os = "linux")]
                cast: self.cast.clone(),
                #[cfg(target_os = "linux")]
                token: self.token_file(),
                #[cfg(target_os = "linux")]
                last: self.cast_area,
            },
        )?;
        let p = &s.screenshot;
        let region = (shot.area == ShotArea::Region).then(|| RegionJob {
            confirm: p.region_confirm,
            last: p.remember_region.then(|| p.last_region.clone()),
            session: self.session,
        });
        let job = ShotJob {
            ways,
            cursor: p.cursor,
            target: shot::Target {
                dir: self.destination(MediaKind::Screenshot, &game),
                template: self.settings.storage.template.clone(),
                ctx: self.name_context(MediaKind::Screenshot, &game, None),
                format: p.format,
                quality: p.quality,
                output: p.output,
            },
            game,
            open: p.open_after,
            region,
            reply: reply.clone(),
            _count: CountGuard::new(&self.shooting),
        };
        self.shots.try_send(job).map_err(|_| anyhow!(tr("error.shot_busy")))
    }

    // ---- periódico -------------------------------------------------------

    fn tick(&mut self) {
        self.poll_capture();
        self.poll_recorders();
        self.poll_monitors();
        if let Some(r) = &self.recording {
            let now = Instant::now();
            if !r.started && !self.outputs.is_empty() && now >= r.begin_at {
                if let Err(e) = self.begin_recorders() {
                    self.recording = None;
                    self.tell(Notice::failure(Icon::Record, tr("event.recording_failed"), &e));
                }
            } else if r.stop_at.is_some_and(|t| now >= t) {
                self.stop_recording();
            }
        }
        self.shared.monitor.release();
        self.advance_update();
        if self.slow_tick.elapsed() >= Duration::from_secs(2) {
            self.slow_tick = Instant::now();
            self.measure();
        }
    }

    // ---- atualizações ----------------------------------------------------

    fn activity(&self) -> Activity {
        Activity {
            recording: self.recording.is_some(),
            saving: self.saving.load(Relaxed) > 0 || self.finishing.load(Relaxed) > 0,
            exporting: self.shared.gui_busy(),
            replay: self.want_replay,
            game: self.game.is_some(),
            gui: self.shared.gui_open(),
        }
    }

    fn advance_update(&mut self) {
        let a = self.activity();
        for e in self.updater.tick(&a, &self.settings.updates) {
            match e {
                Effect::Announce(v) => self.announce_update(&v.to_string()),
                Effect::Message { text, error } => self.say(text, error),
                Effect::StopRecording => self.stop_recording(),
                Effect::SaveReplay => {
                    // Sem histórico ainda, não há o que perder.
                    if let Err(e) = self.save_replay(None, &crossbeam_channel::bounded(1).0) {
                        tracing::warn!("replay não salvo antes da atualização: {e:#}");
                    }
                }
                Effect::RestoreReplay => self.want_replay = self.settings.first_run_done,
                Effect::Quit => {
                    self.exit_install = false;
                    self.quit = true;
                }
            }
        }
    }

    fn announce_update(&self, version: &str) {
        if !self.settings.notifications.enabled {
            return;
        }
        let tx = self.tx.clone();
        notify::ask(
            tr("update.new"),
            &tr_with("update.new_text", &[("version", version)]),
            &[("details", tr("update.see")), ("install", tr("update.now")), ("later", tr("update.later"))],
            false,
            move |a| {
                let c = match a {
                    // A página mostra o que será interrompido antes de instalar.
                    "later" => Command::Update(Request::Later),
                    _ => Command::OpenGui { page: Some("updates".into()) },
                };
                let _ = tx.send(Msg::Command(c, crossbeam_channel::bounded(1).0));
            },
        );
    }

    fn poll_capture(&mut self) {
        let mut failed = None;
        let mut notes = vec![];
        for o in &mut self.outputs {
            for ev in o.events.try_iter() {
                match ev {
                    CaptureEvent::Failed(e) => failed = Some(e),
                    CaptureEvent::AudioLost { key, error } => {
                        tracing::warn!(key, error, "fonte de áudio perdida");
                        let name = tr_dyn(&format!("audio.{}", key.trim_end_matches(char::is_numeric)));
                        notes.push((tr_with("event.audio_lost", &[("source", &name)]), true));
                    }
                    CaptureEvent::AudioRestored { key } => {
                        let name = tr_dyn(&format!("audio.{}", key.trim_end_matches(char::is_numeric)));
                        notes.push((tr_with("event.audio_back", &[("source", &name)]), false));
                    }
                }
            }
            let elapsed = o.sampled.0.elapsed().as_secs_f64();
            if elapsed >= 1.0 {
                let now = o.capture.stats();
                let old = &o.sampled.1;
                let s = &mut o.status;
                s.fps = (now.encoded - old.encoded) as f64 / elapsed;
                s.bitrate_kbps = (now.bytes - old.bytes) as f64 * 8.0 / 1000.0 / elapsed;
                s.average_kbps = now.bytes as f64 * 8.0 / 1000.0 / o.started.elapsed().as_secs_f64();
                (s.captured, s.encoded, s.lost) = (now.captured, now.encoded, now.lost);
                (s.duplicated, s.skipped, s.latency_ms) =
                    (now.duplicated, now.skipped, now.encode_latency_ms);
                o.sampled = (Instant::now(), now);
            }
        }
        for (t, e) in notes {
            self.say(t, e);
        }
        if let Some(e) = failed {
            self.stop_outputs();
            #[cfg(target_os = "linux")]
            if self.session == Session::Wayland {
                // A sessão foi encerrada fora do programa: não insistir.
                self.cast = None;
                self.blocked = true;
            }
            self.fail(e);
        }
    }

    /// No X11 e no Windows, detecta monitores removidos ou alterados.
    fn poll_monitors(&mut self) {
        if self.session == Session::Wayland
            || self.outputs.is_empty()
            || self.monitors_checked.elapsed() < Duration::from_secs(3)
        {
            return;
        }
        self.monitors_checked = Instant::now();
        let Some(active) = self.active.clone() else { return };
        if active.capture.mode == SourceMode::Window {
            return;
        }
        let Ok(all) = rustclipper_platform::monitors::list() else { return };
        match sources::chosen(&active, &all) {
            Ok(m) => {
                let now: Vec<_> = m.iter().map(|m| (m.id.clone(), m.rect(), m.handle)).collect();
                let key = Some(now);
                if self.layout_seen != key {
                    let first = self.layout_seen.is_none();
                    self.layout_seen = key;
                    if !first {
                        self.say(tr("event.monitor_changed"), false);
                        self.stop_outputs();
                        self.backoff.next = Instant::now();
                    }
                }
            }
            Err(e) => {
                self.stop_outputs();
                self.stop_recording();
                self.fail(format!("{e:#}"));
            }
        }
    }

    fn measure(&mut self) {
        let Ok(pid) = sysinfo::get_current_pid() else { return };
        self.system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            false,
            sysinfo::ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        if let Some(p) = self.system.process(pid) {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
            (self.cpu, self.memory) = (p.cpu_usage() / cores, p.memory());
        }
        self.free = fs4::available_space(existing_ancestor(&self.library_root())).unwrap_or(0);
        let low = self.free < self.settings.storage.min_free_mb as u64 * 1_000_000;
        if low && !self.space_warned {
            let recording = self.recording.is_some();
            self.say(tr(if recording { "event.space_stopped" } else { "event.space_low" }), true);
            self.stop_recording();
        }
        self.space_warned = low;
        let overloaded =
            self.hubs.values().any(|h| h.0.lock().recorder.as_ref().is_some_and(|r| r.overloaded()));
        if overloaded && !self.overload_warned {
            self.say(tr("event.overloaded"), true);
        }
        self.overload_warned = overloaded;
    }

    // ---- estado publicado ------------------------------------------------

    fn publish(&mut self) {
        self.shared.desk.alive();
        self.poll_outcomes();
        let mut s = Status {
            version: rustclipper_core::VERSION.into(),
            session: format!("{:?}", self.session),
            phase: self.phase.clone(),
            replay_enabled: self.want_replay,
            replay_waiting_game: self.want_replay && !self.replay_effective(),
            replay_seconds: self.effective().replay.seconds,
            saving: self.saving.load(Relaxed),
            microphone: self.settings.audio.microphone.enabled,
            outputs: self.outputs.iter().map(|o| o.status.clone()).collect(),
            game: self.game.clone(),
            hotkeys: self.hotkeys.report(),
            hotkey_outcomes: self.outcomes.clone(),
            cpu_percent: self.cpu,
            memory: self.memory,
            free_space: self.free,
            library_root: self.library_root(),
            encoders_ready: self.encoders.is_some(),
            interrupted: self.interrupted.len(),
            media_revision: self.media_revision,
            settings_revision: self.settings_revision,
            quitting: self.quit,
            events: self.events.iter().cloned().collect(),
            updates: self.updater.view(),
            overlay_error: self.overlay.support().err().map(String::from),
            overlay_hidden: self.overlay.support().is_ok_and(|s| s.hidden_from_capture),
            ..Default::default()
        };
        let mut available = i64::MAX;
        for h in self.hubs.values() {
            let h = h.0.lock();
            if let Some(r) = &h.ring {
                let u = r.usage();
                available = available.min(u.available);
                s.replay_ram += u.ram_bytes;
                s.replay_disk += u.disk_bytes;
                s.replay_limited |= u.limited;
            }
            if let Some(r) = &h.recorder {
                s.recorded_ms = s.recorded_ms.max(r.written_ns.load(Relaxed) / 1_000_000);
                s.recorded_bytes += r.written_bytes.load(Relaxed);
                s.overloaded |= r.overloaded();
            }
        }
        s.replay_available_ms = if available == i64::MAX { 0 } else { available / 1_000_000 };
        s.recording = match &self.recording {
            None if self.finishing.load(Relaxed) > 0 => RecordingState::Finishing,
            None => RecordingState::Stopped,
            Some(r) if r.finishing => RecordingState::Finishing,
            Some(r) if !r.started => RecordingState::Countdown(
                r.begin_at.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u32,
            ),
            Some(r) if r.paused => RecordingState::Paused,
            Some(_) => RecordingState::Recording,
        };
        if let Some(o) = self.outputs.first() {
            s.audio_errors = o.capture.audio_errors();
        } else {
            s.audio_errors = self.shared.monitor.audio_errors.lock().clone();
        }
        s.preview_error = self.shared.monitor.error.lock().clone();
        #[cfg(target_os = "linux")]
        {
            s.preview_needs_source =
                self.session == Session::Wayland && self.outputs.is_empty() && self.cast.is_none();
            if self.pick && self.cast_pending {
                s.phase = Phase::AwaitingPermission;
            }
        }
        if let Some(a) = &self.active {
            s.restart_pending =
                self.recording.is_some() && capture_part(a) != capture_part(&self.effective());
        }
        self.update_tray(&s);
        let mut shared = self.shared.status.lock();
        s.open_page = shared.open_page.take();
        *shared = s;
    }

    fn update_tray(&mut self, s: &Status) {
        let state = match (&s.phase, s.recording) {
            (_, RecordingState::Recording | RecordingState::Finishing) => IconState::Recording,
            (_, RecordingState::Paused) => IconState::Paused,
            (Phase::Failed(_), _) => IconState::Error,
            (Phase::Capturing, _) => IconState::Replay,
            _ => IconState::Idle,
        };
        let recording = self.recording.is_some();
        let mut items: Vec<(&str, &str)> = vec![
            ("open", "tray.open"),
            ("", ""),
            ("toggle_replay", if s.replay_enabled { "tray.replay_off" } else { "tray.replay_on" }),
            ("save_replay", "tray.save_replay"),
            ("", ""),
            ("toggle_recording", if recording { "tray.record_stop" } else { "tray.record_start" }),
        ];
        if recording {
            let paused = s.recording == RecordingState::Paused;
            items.push(("toggle_pause", if paused { "tray.resume" } else { "tray.pause" }));
        }
        items.extend([
            ("screenshot", "tray.screenshot"),
            ("screenshot_region", "tray.screenshot_region"),
            ("toggle_microphone", if s.microphone { "tray.mic_off" } else { "tray.mic_on" }),
            ("", ""),
            ("open_gallery", "tray.gallery"),
            ("open_folder", "tray.folder"),
            ("settings", "tray.settings"),
            ("", ""),
            ("quit", "tray.quit"),
        ]);
        let tooltip = match state {
            IconState::Recording => tr("state.recording"),
            IconState::Paused => tr("state.paused"),
            IconState::Error => tr("state.error"),
            IconState::Replay => tr("state.replay"),
            IconState::Idle => tr("state.idle"),
        };
        let model = Model {
            state,
            tooltip: tooltip.into(),
            items: items
                .into_iter()
                .map(|(a, l)| (a.to_string(), if l.is_empty() { String::new() } else { tr_dyn(l) }))
                .collect(),
        };
        if model != self.tray_model {
            self.tray.update(model.clone());
            self.tray_model = model;
        }
    }
}

struct SaveJob {
    pressed: i64,
    wanted: u32,
    dir: PathBuf,
    template: String,
    container: Container,
    precise: bool,
    encoder: Option<Encoder>,
    video: Video,
    audio: Audio,
    cache: PathBuf,
}

impl SaveJob {
    /// Espera o codificador entregar os frames até o instante do comando e
    /// referencia o trecho; o buffer continua funcionando normalmente.
    fn collect(&self, hub: &Hub) -> Vec<Clip> {
        let limit = Instant::now() + Duration::from_secs(2);
        loop {
            {
                let h = hub.0.lock();
                let Some(r) = &h.ring else { return vec![] };
                if r.last_end() >= self.pressed || Instant::now() > limit {
                    return r.snapshot(self.wanted as i64 * SECOND, self.pressed);
                }
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn write(&self, clip: &Clip, ctx: &NameContext) -> Result<(PathBuf, MediaInfo)> {
        let container = container_for(&clip.info, self.container);
        let out = naming::reserve(&self.dir, &self.template, ctx, container.ext())
            .with_context(|| format!("criando arquivo em {}", self.dir.display()))?;
        let lead = clip.wanted_start - clip.start;
        let exact = self.precise && lead > SECOND / 1000;
        let info = match (&self.encoder, exact) {
            (Some(enc), true) => self.write_exact(clip, enc, container, &out, lead)?,
            _ => replay_save::save(clip, container, &out)?,
        };
        Ok((out, info))
    }

    /// Recodifica para começar exatamente no instante pedido.
    fn write_exact(
        &self,
        clip: &Clip,
        enc: &Encoder,
        container: Container,
        out: &Path,
        lead: i64,
    ) -> Result<MediaInfo> {
        std::fs::create_dir_all(&self.cache)?;
        let tmp = naming::reserve(
            &self.cache,
            "precise_{date}_{time}",
            &NameContext {
                game: String::new(),
                when: chrono::Local::now(),
                kind: MediaKind::Replay,
                resolution: None,
                fps: None,
                monitor: None,
                duration_secs: None,
            },
            "mkv",
        )?;
        let run = || {
            replay_save::write_clip(clip, Container::Mkv, &tmp)?;
            let i = rustclipper_media::info::read(&tmp)?;
            let job = Job {
                ranges: vec![Range { start: lead, end: clip.duration() }],
                container,
                mode: Mode::Precise(Transcode {
                    encoder: enc.clone(),
                    bitrate_kbps: self.video.target_kbps(i.width, i.height),
                    audio_codec: self.audio.codec,
                    audio_kbps: self.audio.bitrate_kbps,
                    size: None,
                    fps: Some(self.video.fps),
                    crop: None,
                    volume: 1.0,
                }),
                audio_tracks: None,
            };
            export::run(&tmp, out, &job, &Cancel::default(), &|_| {})
        };
        let r = run();
        let _ = std::fs::remove_file(&tmp);
        if r.is_err() {
            replay_save::remove_if_empty(out);
        }
        r
    }
}

fn hotkey_config(s: &Settings) -> hotkeys::Config {
    hotkeys::Config { bindings: s.hotkeys.clone(), options: s.hotkey_options.clone() }
}

/// Duas threads fixas: uma obtém as imagens em ordem, a outra grava. Assim uma
/// sequência rápida não espera a compressão da anterior nem cria threads.
fn spawn_shots(overlay: Arc<Overlay>, selecting: Arc<shot::Selecting>, tx: Sender<Msg>) -> Sender<ShotJob> {
    let (jobs, queue) = crossbeam_channel::bounded::<ShotJob>(32);
    // Poucas imagens inteiras na memória; as seguintes esperam.
    let (ready, frames) = crossbeam_channel::bounded::<(ShotJob, Frame)>(3);
    let done = tx.clone();
    spawn("shot-save", move || {
        let mut clipboard = shot::Clipboard::default();
        for (job, frame) in &frames {
            let result = shot::deliver(&frame, &job.target, job.region.is_some(), &mut clipboard);
            drop(frame);
            finish_shot(job, result, &done);
            // Cada imagem ocupa dezenas de MiB, que não devem ficar retidos.
            if frames.is_empty() {
                rustclipper_platform::release_unused_memory();
            }
        }
    });
    spawn("shot", move || {
        for mut job in queue {
            // O aviso da captura anterior não pode sair na próxima.
            let skip = if overlay.clear() { 2 } else { 0 };
            let result = shot::grab(&job.ways, job.cursor, skip).and_then(|f| match &job.region {
                None => Ok(Some(f)),
                Some(r) => select(f, r, &mut job.target.output, &selecting, &tx),
            });
            match result {
                Ok(Some(frame)) => {
                    let _ = ready.send((job, frame));
                }
                // Cancelada: nada é salvo nem avisado.
                Ok(None) => {
                    let _ = job.reply.send(Reply::Ok);
                }
                Err(e) => finish_shot(job, Err(e), &tx),
            }
        }
    });
    jobs
}

fn finish_shot(job: ShotJob, result: Result<Taken>, tx: &Sender<Msg>) {
    let _ = job.reply.send(match &result {
        Ok(Taken { file: Some((p, _)), .. }) => Reply::Text(p.display().to_string()),
        Ok(_) => Reply::Text(tr("notice.copied").into()),
        Err(e) => Reply::Error(format!("{}: {}", tr("event.shot_failed"), reason(e))),
    });
    let _ = tx.send(Msg::Shot { game: job.game.clone(), result, open: job.open });
}

/// Mostra a imagem congelada e recorta a área escolhida da imagem original.
fn select(
    frame: Frame,
    job: &RegionJob,
    output: &mut ShotOutput,
    selecting: &shot::Selecting,
    tx: &Sender<Msg>,
) -> Result<Option<Frame>> {
    let all = monitors::list().unwrap_or_default();
    let size = (frame.width, frame.height);
    let screen = format!("{}x{}", size.0, size.1);
    let desktop = monitors::bounds(all.iter().map(monitors::Monitor::rect));
    let pick = shot::Pick {
        width: size.0,
        height: size.1,
        // O Wayland não deixa posicionar janelas.
        place: desktop.filter(|d| job.session != Session::Wayland && (d.width, d.height) == size),
        screens: shot::screens(&all, size),
        initial: job.last.clone().flatten().filter(|l| l.0 == screen).map(|l| l.1),
        confirm: job.confirm,
    };
    let Picked::Area { rect, copy, save } = selecting.choose(&pick, &frame.rgba)? else { return Ok(None) };
    *output = match (save, copy) {
        (true, true) => ShotOutput::SaveAndCopy,
        (false, true) => ShotOutput::Copy,
        (true, false) => ShotOutput::Save,
        // A confirmação comum segue a preferência.
        (false, false) => *output,
    };
    let part = frame.crop(rect).filter(|p| p.width > 1 && p.height > 1).context(tr("error.region_gone"))?;
    if job.last.is_some() {
        let _ = tx.send(Msg::Area(screen, rect));
    }
    Ok(Some(part))
}

fn spawn_game_detector(shared: Arc<Shared>, tx: Sender<Msg>, settings: PathBuf) {
    spawn("games", move || {
        let mut scanner = Scanner::default();
        let mut catalog = Catalog::load();
        let mut loaded = Instant::now();
        let mut last = None;
        loop {
            let found = if shared.detect_games.load(Relaxed) {
                if last.is_none() && loaded.elapsed() > Duration::from_secs(300) {
                    catalog = Catalog::load();
                    loaded = Instant::now();
                }
                let profiles = settings::load(&settings).settings.games;
                catalog.detect(&scanner.scan(), &profiles)
            } else {
                None
            };
            if found != last {
                last = found.clone();
                if tx.send(Msg::Game(found)).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}
