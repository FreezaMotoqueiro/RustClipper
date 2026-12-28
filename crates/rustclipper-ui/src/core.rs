//! Estado compartilhado pelas páginas.

use crate::backend::{Backend, Update};
use crate::theme;
use crate::thumbs::Thumbs;
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, *};
use parking_lot::Mutex;
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::i18n::{self, tr, tr_dyn, tr_with};
use rustclipper_core::level::Ballistics;
use rustclipper_core::naming::MediaKind;
use rustclipper_core::settings::Settings;
use rustclipper_engine::protocol::{Command, Interrupted, RecordingState, Status};
use rustclipper_library::{Item, Library};
use rustclipper_media::audio::Device;
use rustclipper_media::encoders::Encoder;
use rustclipper_platform::icon;
use rustclipper_platform::monitors::Monitor;
use rustclipper_platform::windows_list::Window;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Record,
    Replay,
    Audio,
    Video,
    Hotkeys,
    Gallery,
    Player,
    Editor,
    Games,
    Performance,
    Settings,
    Updates,
    Diagnostics,
    About,
}

impl Page {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            // `home` e `capture` são da navegação antiga; bandeja, atalhos e
            // a linha de comando ainda os usam.
            "record" | "home" | "capture" => Self::Record,
            "replay" => Self::Replay,
            "audio" => Self::Audio,
            "video" => Self::Video,
            "hotkeys" => Self::Hotkeys,
            "gallery" => Self::Gallery,
            "editor" => Self::Editor,
            "games" => Self::Games,
            "performance" => Self::Performance,
            "settings" => Self::Settings,
            "updates" => Self::Updates,
            "diagnostics" => Self::Diagnostics,
            "about" => Self::About,
            _ => return None,
        })
    }

    /// Aba principal a que a página pertence.
    pub fn area(self) -> Area {
        match self {
            Self::Record | Self::Replay | Self::Audio | Self::Video | Self::Hotkeys => Area::Capture,
            Self::Games => Area::Games,
            Self::Gallery | Self::Player => Area::Gallery,
            Self::Editor => Area::Editor,
            Self::Performance => Area::Performance,
            Self::Settings | Self::Updates | Self::Diagnostics | Self::About => Area::Settings,
        }
    }

    /// Identificador salvo para reabrir na mesma aba. Páginas que dependem de
    /// um arquivo aberto não são lembradas.
    fn key(self) -> Option<&'static str> {
        Some(match self {
            Self::Record => "record",
            Self::Replay => "replay",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Hotkeys => "hotkeys",
            Self::Games => "games",
            Self::Gallery | Self::Player => "gallery",
            Self::Editor => "editor",
            Self::Performance => "performance",
            Self::Settings | Self::Updates | Self::Diagnostics | Self::About => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Capture,
    Games,
    Gallery,
    Editor,
    Performance,
    Settings,
}

/// Categoria aberta nas configurações.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    General,
    Appearance,
    Storage,
    Screenshots,
    Gallery,
    Hotkeys,
    Devices,
    Notifications,
}

/// Níveis de um canal, com a suavização da tela.
#[derive(Default)]
pub struct Level {
    pub sides: [Ballistics; 2],
    pub connected: bool,
}

/// Arquivos em uso por uma exportação.
#[derive(Clone, Default)]
pub struct Holds(Arc<Mutex<Vec<PathBuf>>>);

/// Solta o arquivo quando a operação termina.
pub struct Hold(Holds, PathBuf);

impl Holds {
    pub fn hold(&self, p: &Path) -> Hold {
        self.0.lock().push(p.into());
        Hold(self.clone(), p.into())
    }
    pub fn holds(&self, p: &Path) -> bool {
        self.0.lock().iter().any(|h| h == p)
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut all = self.0.0.lock();
        if let Some(i) = all.iter().position(|p| *p == self.1) {
            all.swap_remove(i);
        }
    }
}

/// Vídeo pedido ao editor. O número distingue pedidos repetidos do mesmo
/// arquivo, como tentar de novo depois de uma falha.
#[derive(Clone)]
pub struct EditRequest {
    pub item: Item,
    pub serial: u64,
}

struct Toast {
    text: String,
    error: bool,
    path: Option<PathBuf>,
    until: Instant,
}

pub struct Core {
    pub dirs: AppDirs,
    pub backend: Backend,
    pub ctx: Context,
    pub status: Status,
    pub offline: Option<String>,
    /// Cópia editável; `push_settings` envia as mudanças.
    pub settings: Settings,
    sent: Settings,
    /// Revisão das configurações do motor já carregada.
    revision: u64,
    changed_at: Option<Instant>,
    pub monitors: Vec<Monitor>,
    pub windows: Vec<Window>,
    pub devices: Vec<Device>,
    pub audio_apps: Vec<String>,
    pub encoders: Vec<Encoder>,
    pub interrupted: Vec<Interrupted>,
    pub preview: Option<TextureHandle>,
    pub preview_at: Option<Instant>,
    /// Só a prévia, sem os painéis em volta.
    pub enlarged: bool,
    record_sent: Option<(RecordingState, Instant)>,
    pub levels: BTreeMap<String, Level>,
    levels_at: Instant,
    pub page: Page,
    pub category: Category,
    /// Último evento já visto na lista de avisos.
    pub read_event: u64,
    pub library: Library,
    /// Muda sempre que a galeria precisa ser relida.
    pub library_revision: u64,
    pub thumbs: Thumbs,
    /// Item aberto no player.
    pub open: Option<Item>,
    /// Último pedido de edição. O editor decide quando atendê-lo.
    pub edit: Option<EditRequest>,
    edits: u64,
    /// Vídeo aberto no editor com mudanças ainda não exportadas.
    pub unsaved: Option<PathBuf>,
    pub exporting: Holds,
    toasts: VecDeque<Toast>,
    seen_event: Option<u64>,
    logo: Option<TextureHandle>,
    pub window: Option<(f32, f32)>,
    #[cfg(target_os = "linux")]
    pub offer_menu: bool,
    /// FPS e bitrate recentes, para os gráficos.
    pub history: VecDeque<(f64, f64, f32)>,
    sampled: Instant,
    /// Versão e texto das notas da atualização oferecida.
    pub notes: Option<(String, String)>,
    notes_asked: String,
    /// Só o vídeo, ocupando a tela inteira.
    pub fullscreen: bool,
    done: (Sender<Done>, Receiver<Done>),
}

/// Resultado de um trabalho em segundo plano: mensagem opcional de sucesso.
type Done = Result<Option<String>>;

impl Core {
    pub fn new(dirs: AppDirs, settings: Settings, ctx: Context) -> Result<Self> {
        i18n::set_language(settings.interface.language);
        let backend = Backend::new(dirs.clone(), ctx.clone());
        Self::with(dirs, settings, ctx, backend)
    }

    /// Sem processo de captura, para os testes de interface.
    #[cfg(test)]
    pub fn offline(root: &Path, ctx: Context) -> Self {
        let dirs = AppDirs::under(root);
        dirs.create().unwrap();
        let settings = Settings { first_run_done: true, ..Default::default() };
        let backend = Backend::offline(dirs.clone(), ctx.clone());
        Self::with(dirs, settings, ctx, backend).unwrap()
    }

    fn with(dirs: AppDirs, settings: Settings, ctx: Context, backend: Backend) -> Result<Self> {
        let library = Library::open(&dirs.database(), &dirs.thumbnails())?;
        Ok(Self {
            thumbs: Thumbs::new(dirs.clone(), ctx.clone()),
            backend,
            ctx,
            status: Status::default(),
            offline: None,
            sent: settings.clone(),
            settings,
            revision: 0,
            changed_at: None,
            monitors: vec![],
            windows: vec![],
            devices: vec![],
            audio_apps: vec![],
            encoders: vec![],
            interrupted: vec![],
            preview: None,
            preview_at: None,
            enlarged: false,
            record_sent: None,
            levels: BTreeMap::new(),
            levels_at: Instant::now(),
            page: Page::Record,
            category: Category::default(),
            read_event: 0,
            library,
            library_revision: 1,
            open: None,
            edit: None,
            edits: 0,
            unsaved: None,
            exporting: Holds::default(),
            toasts: VecDeque::new(),
            seen_event: None,
            logo: None,
            window: None,
            #[cfg(target_os = "linux")]
            offer_menu: rustclipper_platform::menu::worth_offering(),
            history: VecDeque::new(),
            sampled: Instant::now(),
            notes: None,
            notes_asked: String::new(),
            fullscreen: false,
            done: unbounded(),
            dirs,
        })
    }

    pub fn receive(&mut self, ctx: &Context) {
        while let Ok(u) = self.backend.rx.try_recv() {
            match u {
                Update::Status(s) => self.on_status(ctx, *s),
                Update::Offline(e) => self.offline = Some(e),
                Update::Settings(s) => {
                    // Não descarta o que o usuário acabou de mudar.
                    if self.settings == self.sent {
                        i18n::set_language(s.interface.language);
                        self.settings = (*s).clone();
                    }
                    self.sent = *s;
                }
                Update::Monitors(v) => self.monitors = v,
                Update::Windows(v) => self.windows = v,
                Update::Devices(v) => self.devices = v,
                Update::AudioApps(v) => self.audio_apps = v,
                Update::Encoders(v) => self.encoders = v,
                Update::Interrupted(v) => self.interrupted = v,
                Update::Notes(t) => self.notes = Some((self.notes_asked.clone(), t)),
                Update::Failed { settings, text } => {
                    self.toast(text, true);
                    if settings {
                        self.settings = self.sent.clone();
                        self.backend.send(Command::GetSettings);
                    }
                }
            }
        }
        if let Some(img) = self.backend.take_preview() {
            self.preview_at = Some(Instant::now());
            match &mut self.preview {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.preview = Some(ctx.load_texture("preview", img, TextureOptions::LINEAR)),
            }
        } else if self.preview_at.is_some_and(|t| t.elapsed() > Duration::from_secs(4)) {
            // Libera a memória de vídeo de uma prévia que parou.
            (self.preview, self.preview_at) = (None, None);
        }
        if let Some(new) = self.backend.take_meters() {
            let elapsed = std::mem::replace(&mut self.levels_at, Instant::now()).elapsed();
            self.levels.retain(|c, _| new.iter().any(|m| m.channel == *c));
            for m in new {
                let l = self.levels.entry(m.channel).or_default();
                l.connected = m.connected;
                for (i, b) in l.sides.iter_mut().enumerate() {
                    b.update(m.peak[i], m.rms[i], m.clipped, elapsed);
                }
            }
        }
        while let Ok(r) = self.done.1.try_recv() {
            self.library_revision += 1;
            match r {
                Ok(Some(t)) => self.toast(t, false),
                Ok(None) => {}
                Err(e) => self.toast(format!("{e:#}"), true),
            }
        }
        self.thumbs.receive(ctx);
    }

    /// Executa uma operação de arquivos fora da thread de desenho e atualiza
    /// a galeria ao terminar.
    pub fn background(&self, f: impl FnOnce(&Library) -> Done + Send + 'static) {
        let (dirs, tx, ctx) = (self.dirs.clone(), self.done.0.clone(), self.ctx.clone());
        let job = self.backend.job();
        let r = std::thread::Builder::new().name("files".into()).spawn(move || {
            let _job = job;
            let r = Library::open(&dirs.database(), &dirs.thumbnails()).and_then(|l| f(&l));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        if let Err(e) = r {
            tracing::error!("{e}");
        }
    }

    fn on_status(&mut self, ctx: &Context, mut s: Status) {
        if s.quitting {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.offline.take().is_some() || self.revision == 0 {
            self.backend.refresh_sources();
        }
        if s.settings_revision != self.revision {
            self.revision = s.settings_revision;
            self.backend.send(Command::GetSettings);
        }
        if s.encoders_ready && self.encoders.is_empty() {
            self.backend.send(Command::Encoders);
        }
        if s.media_revision != self.status.media_revision {
            self.library_revision += 1;
            // Um arquivo que não pôde ser lido antes pode estar pronto agora.
            self.thumbs.retry_failed();
        }
        if s.interrupted != self.status.interrupted {
            self.backend.send(Command::Interrupted);
        }
        if let Some(p) = s.open_page.take() {
            self.open_page(&p);
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        // Eventos anteriores à abertura da janela não são novidade.
        let seen = self.seen_event.unwrap_or_else(|| s.events.last().map_or(0, |e| e.seq));
        self.seen_event = Some(s.events.last().map_or(seen, |e| e.seq));
        // Uma sequência menor indica que o motor reiniciou.
        let seen = if s.events.last().is_some_and(|e| e.seq < seen) { 0 } else { seen };
        for e in s.events.iter().filter(|e| e.seq > seen) {
            self.toasts_push(e.text.clone(), e.error, e.path.clone());
        }
        if self.sampled.elapsed() >= Duration::from_millis(900) {
            self.sampled = Instant::now();
            let fps = s.outputs.iter().map(|o| o.fps).fold(f64::MAX, f64::min);
            let rate = s.outputs.iter().map(|o| o.bitrate_kbps).sum();
            self.history.push_back((if s.outputs.is_empty() { 0.0 } else { fps }, rate, s.cpu_percent));
            if self.history.len() > 120 {
                self.history.pop_front();
            }
        }
        self.status = s;
    }

    /// Envia as configurações quando o usuário termina de mexer.
    pub fn push_settings(&mut self, ctx: &Context) {
        if self.settings == self.sent {
            self.changed_at = None;
            return;
        }
        i18n::set_language(self.settings.interface.language);
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        let at = *self.changed_at.get_or_insert_with(Instant::now);
        if busy || at.elapsed() < Duration::from_millis(250) {
            // Digitação em campos de texto confirma ao sair do campo ou após 1,5 s.
            if !(ctx.egui_wants_keyboard_input() && at.elapsed() > Duration::from_millis(1500)) {
                ctx.request_repaint_after(Duration::from_millis(260));
                return;
            }
        }
        self.flush_settings();
    }

    pub fn flush_settings(&mut self) {
        self.settings.validate();
        self.sent = self.settings.clone();
        self.changed_at = None;
        self.backend.send(Command::SetSettings(Box::new(self.settings.clone())));
    }

    /// Fecha a janela. O motor continua, a menos que o usuário tenha
    /// escolhido encerrar tudo junto.
    pub fn close(&mut self) {
        let mut client = rustclipper_engine::Client::new(self.dirs.clone());
        if let Some(k) = self.page.key() {
            self.settings.interface.page = k.into();
        }
        if self.settings != self.sent || self.window != self.settings.interface.window {
            self.settings.interface.window = self.window;
            let _ = client.call(&Command::SetSettings(Box::new(self.settings.clone())));
        }
        if !self.settings.startup.close_to_tray || !self.settings.first_run_done {
            let _ = client.call(&Command::Shutdown);
        }
    }

    /// Pede as notas uma vez por versão.
    pub fn want_notes(&mut self, version: &str) {
        if self.notes_asked != version {
            self.notes_asked = version.into();
            self.notes = None;
            self.backend.send(Command::UpdateNotes);
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toasts_push(text.into(), error, None);
    }

    fn toasts_push(&mut self, text: String, error: bool, path: Option<PathBuf>) {
        // Um aviso com ações precisa de tempo para ser alcançado com o mouse.
        let secs = match (error, &path) {
            (true, _) => 9,
            (_, Some(_)) => 5,
            _ => 3,
        };
        self.toasts.push_back(Toast { text, error, path, until: Instant::now() + Duration::from_secs(secs) });
        while self.toasts.len() > 4 {
            self.toasts.pop_front();
        }
        self.ctx.request_repaint();
    }

    #[cfg(target_os = "linux")]
    pub fn add_to_menu(&mut self) {
        self.settings.interface.menu_offered = true;
        match rustclipper_platform::menu::add() {
            Ok(p) => self.toast(tr_with("menu.added", &[("path", &p.display().to_string())]), false),
            Err(e) => self.report(Err(e)),
        }
    }

    pub fn report(&mut self, r: Result<()>) {
        if let Err(e) = r {
            self.toast(format!("{e:#}"), true);
        }
    }

    pub fn toasts(&mut self, ctx: &Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        let Some(next) = self.toasts.iter().map(|t| t.until).min() else { return };
        ctx.request_repaint_after(next - now);
        let mut dismissed = None;
        let mut chosen = None;
        egui::Area::new(Id::unique("toasts"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0))
            .order(Order::Tooltip)
            .show(ctx, |ui| {
                for (i, t) in self.toasts.iter().enumerate() {
                    let color = if t.error { theme::ERROR } else { theme::SUCCESS };
                    let mark = if t.error { theme::Icon::Warning } else { theme::Icon::Check };
                    let r = egui::Frame::new()
                        .fill(theme::PANEL)
                        .stroke(Stroke::new(1.0, theme::BORDER_HOVER))
                        .corner_radius(theme::radius::DIALOG)
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.set_max_width(360.0);
                            ui.horizontal_top(|ui| {
                                theme::glyph(ui, mark, 16.0, color);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let (title, body) = t.text.split_once('\n').unwrap_or((&t.text, ""));
                                    let title = theme::bold(title, theme::size::BODY);
                                    ui.add(Label::new(title).wrap().selectable(false));
                                    if !body.is_empty() {
                                        ui.add(Label::new(body).wrap().selectable(false));
                                    }
                                });
                            });
                            if let Some(p) = &t.path {
                                ui.horizontal(|ui| {
                                    ui.add_space(20.0);
                                    let open = if is_image(p) { "notify.image" } else { "notify.open" };
                                    if theme::link(ui, tr(open), false).clicked() {
                                        chosen = Some((i, true, p.clone()));
                                    }
                                    if theme::link(ui, tr("notify.folder"), false).clicked() {
                                        chosen = Some((i, false, p.clone()));
                                    }
                                });
                            }
                        });
                    if t.path.is_none() && r.response.interact(Sense::click()).clicked() {
                        dismissed = Some(i);
                    }
                }
            });
        if let Some((i, open, p)) = chosen {
            dismissed = Some(i);
            if open { self.open_media(&p) } else { self.reveal(&p) }
        }
        if let Some(i) = dismissed {
            self.toasts.remove(i);
        }
    }

    pub fn logo(&mut self, ctx: &Context) -> TextureId {
        self.logo
            .get_or_insert_with(|| {
                let img = ColorImage::from_rgba_unmultiplied([64, 64], &icon::rgba(64, icon::State::Idle));
                ctx.load_texture("logo", img, TextureOptions::LINEAR)
            })
            .id()
    }

    pub fn library_root(&self) -> PathBuf {
        self.settings.storage.library.clone().unwrap_or_else(|| self.dirs.library_root())
    }

    /// Tecla associada a uma ação, para exibição.
    pub fn hotkey(&self, action: &str) -> Option<String> {
        use rustclipper_platform::hotkeys::pretty;
        match self.status.hotkeys.shortcuts.get(action) {
            // O sistema pode ter atribuído outra combinação.
            Some(s) if s.slot.works() && !s.assigned.is_empty() => Some(s.assigned.clone()),
            _ => self.settings.hotkeys.get(action).filter(|k| !k.is_empty()).map(|k| pretty(k)),
        }
    }

    /// Resolução de saída esperada com as configurações atuais.
    pub fn output_size(&self) -> (u32, u32) {
        if let Some(r) = self.settings.video.resolution {
            return r;
        }
        if let Some(o) = self.status.outputs.first() {
            return (o.width, o.height);
        }
        self.selected_monitors().first().map_or((1920, 1080), |m| (m.width, m.height))
    }

    pub fn selected_monitors(&self) -> Vec<&Monitor> {
        let ids = &self.settings.capture.monitors;
        let picked: Vec<_> = self.monitors.iter().filter(|m| ids.contains(&m.id)).collect();
        if !picked.is_empty() {
            return picked;
        }
        self.monitors.iter().filter(|m| m.primary).chain(self.monitors.first()).take(1).collect()
    }

    /// Quantos vídeos simultâneos a configuração atual produz.
    pub fn output_count(&self) -> u32 {
        use rustclipper_core::settings::SourceMode;
        match self.settings.capture.mode {
            SourceMode::SeparateMonitors => self.selected_monitors().len().max(1) as u32,
            _ => 1,
        }
    }

    pub fn is_wayland(&self) -> bool {
        self.status.session == "Wayland"
    }

    pub fn open_path(&mut self, path: &std::path::Path) {
        if let Err(e) = open::that_detached(path) {
            self.toast(tr_with("error.open", &[("error", &e.to_string())]), true);
        }
    }

    pub fn reveal(&mut self, path: &std::path::Path) {
        rustclipper_platform::reveal(path);
    }

    /// Página pedida de fora da janela: um identificador ou `media:caminho`.
    pub fn open_page(&mut self, id: &str) {
        match id.strip_prefix("media:") {
            Some(p) => self.open_media(std::path::Path::new(p)),
            None => {
                if let Some(p) = Page::parse(id) {
                    self.page = p;
                }
            }
        }
    }

    /// Abre no player um arquivo da biblioteca, ou no programa padrão se ele
    /// ainda não estiver nela.
    pub fn open_media(&mut self, path: &std::path::Path) {
        match self.library.by_path(path) {
            Ok(Some(item)) => {
                self.open = Some(item);
                self.page = Page::Player;
            }
            _ => self.open_path(path),
        }
    }

    /// Pede a edição de um vídeo, de qualquer lugar da interface.
    pub fn open_editor(&mut self, item: Item) {
        self.edits += 1;
        self.edit = Some(EditRequest { item, serial: self.edits });
        self.page = Page::Editor;
    }

    /// Edita um arquivo qualquer do computador, esteja ou não na biblioteca.
    pub fn open_editor_file(&mut self, path: &Path) {
        let item = match self.library.by_path(path) {
            Ok(Some(i)) => i,
            _ => Item {
                id: 0,
                path: path.into(),
                kind: MediaKind::Recording,
                game: rustclipper_core::naming::DESKTOP.into(),
                created: 0,
                duration: 0,
                codec: String::new(),
                width: 0,
                height: 0,
                fps: 0.0,
                size: std::fs::metadata(path).map_or(0, |m| m.len()),
                favorite: false,
                protected: false,
            },
        };
        self.open_editor(item);
    }

    /// Descartar o que está no editor perderia edições deste arquivo.
    pub fn is_unsaved(&self, path: &Path) -> bool {
        self.unsaved.as_deref() == Some(path)
    }

    /// Uma gravação ou um replay ainda está sendo escrito.
    pub fn finalizing(&self) -> bool {
        self.status.recording == RecordingState::Finishing || self.status.saving > 0
    }

    /// Comando de gravação. Enquanto o motor não confirma a mudança, outro
    /// clique não envia nada.
    pub fn record(&mut self, c: Command) {
        if !self.record_pending() {
            self.record_sent = Some((self.status.recording, Instant::now()));
            self.backend.send(c);
        }
    }

    pub fn record_pending(&self) -> bool {
        self.record_sent.is_some_and(|(was, at)| {
            was == self.status.recording && at.elapsed() < Duration::from_millis(1500)
        })
    }

    // ---- mixer: controles rápidos e canais usam as mesmas funções ----------

    fn playing(status: &Status) -> Option<(&str, Option<u32>)> {
        status.game.as_ref().map(|g| (g.name.as_str(), g.steam_app_id))
    }

    /// Ganho em vigor e o perfil de jogo de onde ele vem, se for o caso.
    pub fn gain(&self, channel: &str) -> (f64, Option<String>) {
        let (v, p) = self.settings.gain(channel, Self::playing(&self.status));
        (v, p.map(String::from))
    }

    pub fn is_muted(&self, channel: &str) -> bool {
        self.settings.audio.mix(channel).1
    }

    /// Com `live`, só aplica: o disco espera o fim do movimento.
    pub fn set_gain(&mut self, channel: &str, volume: f64, live: bool) {
        let game = Self::playing(&self.status);
        self.settings.set_gain(channel, volume, game);
        self.sent.set_gain(channel, volume, game);
        self.backend.send(Command::SetVolume { key: channel.into(), volume, live });
    }

    pub fn set_muted(&mut self, channel: &str, muted: bool) {
        self.settings.set_muted(channel, muted);
        self.sent.set_muted(channel, muted);
        self.backend.send(Command::SetMuted { key: channel.into(), muted });
    }

    /// Nome de um canal: o que o usuário deu ou o padrão.
    pub fn channel_name(&self, channel: &str) -> String {
        if let Some(n) = self.settings.audio.names.get(channel) {
            return n.clone();
        }
        match channel {
            "system" => tr("mixer.system").into(),
            "mic" => tr("audio.mic").into(),
            "master" => tr("mixer.master").into(),
            other => other.trim_start_matches("app:").trim_end_matches(".exe").into(),
        }
    }
}

pub fn is_image(p: &std::path::Path) -> bool {
    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif")
}

/// Nome traduzido de um valor de enumeração (`quality.balanced`).
pub fn name(group: &str, v: &impl serde::Serialize) -> String {
    let key = serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    tr_dyn(&format!("{group}.{key}"))
}

/// Número com o separador decimal do idioma.
pub fn decimal(v: f64, places: usize) -> String {
    // Um valor que arredonda para zero não leva sinal.
    let text = format!("{v:.places$}");
    let zero = text.trim_start_matches('-').chars().all(|c| c == '0' || c == '.');
    let text = if zero { text.trim_start_matches('-').to_string() } else { text };
    text.replace('.', tr("format.decimal"))
}
