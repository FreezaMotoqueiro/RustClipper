//! Configurações persistentes: versionadas, validadas, com escrita atômica,
//! backup da última versão válida e recuperação de arquivos corrompidos.

use crate::level::GAIN_MAX;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
pub const REPLAY_MIN_SECS: u32 = 15;
pub const REPLAY_MAX_SECS: u32 = 900;
pub const FPS_PRESETS: [u32; 12] = [24, 25, 30, 48, 50, 60, 90, 100, 120, 144, 165, 240];
pub const REPLAY_PRESETS: [u32; 9] = [15, 30, 45, 60, 120, 180, 300, 600, 900];

macro_rules! choice {
    ($(#[$m:meta])* $name:ident { $first:ident $(, $rest:ident)* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { #[default] $first $(, $rest)* }
        impl $name { pub const ALL: &'static [Self] = &[Self::$first $(, Self::$rest)*]; }
    };
}

choice!(VideoCodec { H264, Hevc, Av1, Vp9 });
choice!(AudioCodec { Aac, Opus, Flac });
choice!(Container { Mp4, Mkv, Mov, Webm });
choice!(Quality { Balanced, Economy, High, Ultra, Custom });
choice!(RateControl { Vbr, Cbr, Cqp });
choice!(ReplayStorage { Hybrid, Ram, Disk });
choice!(SaveMode { Fast, Precise });
choice!(
    /// Como lidar com proporções diferentes entre a fonte e a saída.
    Fit { Pad, Crop, Stretch }
);
choice!(
    /// O que é capturado.
    SourceMode { Monitor, SeparateMonitors, CombinedMonitors, Window, Region }
);
choice!(ImageFormat { Png, Jpeg, Webp });
choice!(
    /// Que versões são oferecidas pelo atualizador.
    UpdateChannel { Stable, Beta }
);
choice!(Language { System, PtBr, En });
choice!(
    /// Detalhe da prévia. Não muda o que é gravado.
    PreviewQuality { Balanced, Off, Economy, High }
);

choice!(
    /// O que o botão Excluir da galeria faz.
    DeleteMode { Trash, Permanent, Ask }
);
choice!(
    /// O que fazer com uma captura de tela pronta.
    ShotOutput { Save, Copy, SaveAndCopy }
);
choice!(
    /// Por onde os avisos aparecem fora da janela.
    NotifyMethod { Auto, Overlay, System, Internal }
);
choice!(Corner { TopRight, TopLeft, TopCenter, BottomLeft, BottomCenter, BottomRight });
choice!(
    /// Tela em que o aviso flutuante aparece.
    NotifyScreen { Primary, Captured, Game, Secondary, Specific }
);
choice!(
    /// O que fazer com um aviso que apareceria dentro da gravação.
    CaptureGuard { Show, Hide, SoundOnly, OtherMonitor }
);

choice!(
    /// Quem registra os atalhos globais. O automático escolhe pelo ambiente.
    HotkeyBackend { Auto, Kde, Portal, X11 }
);
choice!(
    /// Quando uma tecla redirecionada vai para o RustClipper, e não para a ação
    /// que a usava antes. `Disabled` desliga todos os atalhos globais.
    HotkeyPriority { Normal, WhileRunning, InGames, Disabled }
);

impl PreviewQuality {
    /// Maior largura e altura, em pixels, e quadros por segundo.
    pub fn limits(self) -> Option<((u32, u32), u32)> {
        match self {
            Self::Off => None,
            Self::Economy => Some(((640, 360), 15)),
            Self::Balanced => Some(((1280, 720), 30)),
            Self::High => Some(((1920, 1080), 60)),
        }
    }
}

impl VideoCodec {
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::Av1 => "AV1",
            Self::Vp9 => "VP9",
        }
    }
}
impl AudioCodec {
    pub fn label(self) -> &'static str {
        match self {
            Self::Aac => "AAC",
            Self::Opus => "Opus",
            Self::Flac => "FLAC",
        }
    }
}
impl Container {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Mov => "mov",
            Self::Webm => "webm",
        }
    }
    pub fn supports_video(self, c: VideoCodec) -> bool {
        match self {
            Self::Mkv => true,
            Self::Mp4 => c != VideoCodec::Vp9,
            Self::Mov => matches!(c, VideoCodec::H264 | VideoCodec::Hevc),
            Self::Webm => matches!(c, VideoCodec::Av1 | VideoCodec::Vp9),
        }
    }
    pub fn supports_audio(self, c: AudioCodec) -> bool {
        match self {
            Self::Mkv => true,
            Self::Mp4 => c != AudioCodec::Flac,
            Self::Mov => c == AudioCodec::Aac,
            Self::Webm => c == AudioCodec::Opus,
        }
    }
}
impl ImageFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capture {
    pub mode: SourceMode,
    /// Identificadores dos monitores escolhidos; vazio significa o principal.
    pub monitors: Vec<String>,
    /// Posições definidas pelo usuário para o modo combinado.
    pub layout: BTreeMap<String, (i32, i32)>,
    pub window: Option<u64>,
    pub region: Rect,
    pub cursor: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Video {
    /// `None` mantém a resolução original.
    pub resolution: Option<(u32, u32)>,
    pub fit: Fit,
    pub fps: u32,
    /// Taxa variável: não duplica frames quando a imagem está parada.
    pub vfr: bool,
    pub codec: VideoCodec,
    /// Nome do codificador escolhido manualmente; `None` é automático.
    pub encoder: Option<String>,
    pub quality: Quality,
    pub rate_control: RateControl,
    pub bitrate_kbps: u32,
    pub max_bitrate_kbps: u32,
    pub qp: u32,
    pub keyframe_secs: f32,
    pub b_frames: u32,
    pub container: Container,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSource {
    pub enabled: bool,
    /// Identificador do dispositivo; `None` segue o padrão do sistema.
    pub device: Option<String>,
    /// Ganho linear aplicado só à gravação.
    pub volume: f64,
    /// Silencia sem perder o volume. No microfone, quem silencia é `enabled`,
    /// para ele nunca ser aberto sem necessidade.
    pub muted: bool,
    pub offset_ms: i32,
}

/// Ganho de um aplicativo capturado individualmente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppMix {
    pub volume: f64,
    pub muted: bool,
}

impl Default for AppMix {
    fn default() -> Self {
        Self { volume: 1.0, muted: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Audio {
    pub system: AudioSource,
    pub microphone: AudioSource,
    /// Aplicativos capturados individualmente (nome do executável).
    pub apps: Vec<String>,
    pub app_mix: BTreeMap<String, AppMix>,
    /// Nomes dados pelo usuário aos canais.
    pub names: BTreeMap<String, String>,
    /// Ordem dos canais no mixer; os ausentes vêm depois.
    pub order: Vec<String>,
    pub separate_tracks: bool,
    pub push_to_talk: bool,
    pub codec: AudioCodec,
    pub bitrate_kbps: u32,
    pub sample_rate: u32,
    pub filters: MicFilters,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MicFilters {
    pub noise_suppression: bool,
    pub noise_gate: bool,
    pub compressor: bool,
    pub limiter: bool,
    pub high_pass: bool,
    pub gain_db: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Replay {
    pub seconds: u32,
    pub storage: ReplayStorage,
    pub ram_limit_mb: u32,
    pub disk_limit_mb: u32,
    pub save_mode: SaveMode,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recording {
    pub countdown_secs: u32,
    /// Zero desativa cada um dos limites abaixo.
    pub stop_after_secs: u32,
    pub split_secs: u32,
    pub split_mb: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Storage {
    pub library: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub template: String,
    pub min_free_mb: u32,
    /// Limpeza automática, somente com autorização explícita.
    pub auto_clean: bool,
    pub library_limit_gb: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Startup {
    pub with_system: bool,
    pub minimized: bool,
    pub replay_on_start: bool,
    pub replay_only_in_games: bool,
    pub close_to_tray: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notifications {
    pub enabled: bool,
    pub during_games: bool,
    pub during_recordings: bool,
    /// Com a janela minimizada ou fechada.
    pub when_minimized: bool,
    pub method: NotifyMethod,
    pub corner: Corner,
    pub screen: NotifyScreen,
    /// Monitor de `NotifyScreen::Specific`.
    pub screen_id: Option<String>,
    pub seconds: f32,
    /// Em porcentagem.
    pub opacity: u32,
    pub sound: bool,
    /// Em porcentagem.
    pub volume: u32,
    /// Não mostra nomes de arquivos e de jogos.
    pub hide_names: bool,
    pub guard: CaptureGuard,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Screenshot {
    pub format: ImageFormat,
    pub quality: u32,
    pub cursor: bool,
    /// Monitor fotografado; `None` usa a mesma fonte das gravações.
    pub monitor: Option<String>,
    pub output: ShotOutput,
    /// Abre a imagem na galeria depois de salvar.
    pub open_after: bool,
    /// Espera a confirmação da área; desligado, salva ao soltar o mouse.
    pub region_confirm: bool,
    pub remember_region: bool,
    /// Última área e a tela em que foi feita.
    pub last_region: Option<(String, Rect)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gallery {
    pub delete: DeleteMode,
    /// Confirma antes de enviar para a lixeira. A exclusão permanente sempre
    /// pede confirmação.
    pub confirm_trash: bool,
    /// Procura arquivos novos e removidos ao abrir a galeria.
    pub auto_refresh: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interface {
    pub language: Language,
    pub gallery_sort: String,
    pub gallery_list: bool,
    pub thumbnail_width: f32,
    pub window: Option<(f32, f32)>,
    /// Já perguntou se o AppImage deve entrar no menu de aplicativos.
    pub menu_offered: bool,
    /// Última página aberta na navegação principal.
    pub page: String,
    /// Painel inferior da página Gravar: aba, altura e se está aberto.
    pub panel: String,
    pub panel_height: f32,
    pub panel_open: bool,
    pub preview: PreviewQuality,
    pub reduce_motion: bool,
    /// Filtros da galeria.
    pub gallery_kind: String,
    pub gallery_game: Option<String>,
    pub gallery_period: String,
    pub gallery_min_secs: i64,
}

/// Ajustes específicos de um jogo. `None` herda o perfil global.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameProfile {
    pub name: String,
    /// Executáveis associados pelo usuário.
    pub executables: Vec<String>,
    pub steam_app_id: Option<u32>,
    pub ignored: bool,
    pub folder: Option<PathBuf>,
    pub monitor: Option<String>,
    pub resolution: Option<(u32, u32)>,
    pub fps: Option<u32>,
    pub codec: Option<VideoCodec>,
    pub quality: Option<Quality>,
    pub bitrate_kbps: Option<u32>,
    pub replay_secs: Option<u32>,
    pub microphone: Option<bool>,
    /// Ganhos próprios do jogo no mixer.
    pub system_volume: Option<f64>,
    pub microphone_volume: Option<f64>,
    pub auto_replay: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    pub first_run_done: bool,
    pub capture: Capture,
    pub video: Video,
    pub audio: Audio,
    pub replay: Replay,
    pub recording: Recording,
    pub storage: Storage,
    pub startup: Startup,
    pub notifications: Notifications,
    pub screenshot: Screenshot,
    pub gallery: Gallery,
    pub interface: Interface,
    pub detect_games: bool,
    /// Ação -> combinação ("Ctrl+Shift+KeyR"). Texto vazio desativa.
    pub hotkeys: BTreeMap<String, String>,
    pub hotkey_options: HotkeyOptions,
    pub games: Vec<GameProfile>,
    pub updates: Updates,
}

/// Comportamento dos atalhos globais. Nada aqui altera atalhos de outros
/// programas: isso só acontece quando o usuário autoriza cada tecla.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyOptions {
    pub backend: HotkeyBackend,
    pub priority: HotkeyPriority,
    /// Ações que podem ter preferência.
    pub prioritized: BTreeSet<String>,
}

impl HotkeyOptions {
    /// Se uma tecla redirecionada deve executar a ação do RustClipper agora.
    pub fn takes(&self, action: &str, in_game: bool) -> bool {
        let now = match self.priority {
            HotkeyPriority::WhileRunning => true,
            HotkeyPriority::InGames => in_game,
            HotkeyPriority::Normal | HotkeyPriority::Disabled => false,
        };
        now && self.prioritized.contains(action)
    }
}

/// Preferências do atualizador. Nenhuma delas afeta a verificação dos
/// arquivos, que é sempre feita.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    /// Desligado, só consulta quando o usuário pede.
    pub enabled: bool,
    pub check_on_startup: bool,
    pub check_interval_hours: u32,
    pub channel: UpdateChannel,
    pub automatic_download: bool,
    /// Instala sozinho quando o programa está ocioso.
    pub automatic_install: bool,
    pub install_on_exit: bool,
    pub notify: bool,
    pub pause_during_games: bool,
    pub allow_metered: bool,
    /// Em KiB/s; zero não limita.
    pub download_limit_kib: u32,
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            mode: SourceMode::Monitor,
            monitors: vec![],
            layout: BTreeMap::new(),
            window: None,
            region: Rect::default(),
            cursor: true,
        }
    }
}
impl Default for Video {
    fn default() -> Self {
        Self {
            resolution: None,
            fit: Fit::Pad,
            fps: 60,
            vfr: false,
            codec: VideoCodec::H264,
            encoder: None,
            quality: Quality::Balanced,
            rate_control: RateControl::Vbr,
            bitrate_kbps: 20_000,
            max_bitrate_kbps: 30_000,
            qp: 23,
            keyframe_secs: 1.0,
            b_frames: 0,
            container: Container::Mp4,
        }
    }
}
impl Default for AudioSource {
    fn default() -> Self {
        Self { enabled: false, device: None, volume: 1.0, muted: false, offset_ms: 0 }
    }
}
impl Default for Audio {
    fn default() -> Self {
        Self {
            system: AudioSource { enabled: true, ..Default::default() },
            microphone: AudioSource::default(),
            apps: vec![],
            app_mix: BTreeMap::new(),
            names: BTreeMap::new(),
            order: vec![],
            separate_tracks: false,
            push_to_talk: false,
            codec: AudioCodec::Aac,
            bitrate_kbps: 192,
            sample_rate: 48_000,
            filters: MicFilters::default(),
        }
    }
}
impl Default for Replay {
    fn default() -> Self {
        Self {
            seconds: 60,
            storage: ReplayStorage::Hybrid,
            ram_limit_mb: 512,
            disk_limit_mb: 16_000,
            save_mode: SaveMode::Fast,
        }
    }
}
impl Default for Storage {
    fn default() -> Self {
        Self {
            library: None,
            cache: None,
            template: crate::naming::DEFAULT_TEMPLATE.into(),
            min_free_mb: 1_000,
            auto_clean: false,
            library_limit_gb: 100,
        }
    }
}
impl Default for Startup {
    fn default() -> Self {
        Self {
            with_system: true,
            minimized: true,
            replay_on_start: true,
            replay_only_in_games: false,
            close_to_tray: true,
        }
    }
}
impl Default for Updates {
    fn default() -> Self {
        Self {
            enabled: true,
            check_on_startup: true,
            check_interval_hours: 24,
            channel: UpdateChannel::Stable,
            automatic_download: false,
            automatic_install: false,
            install_on_exit: false,
            notify: true,
            pause_during_games: true,
            allow_metered: false,
            download_limit_kib: 0,
        }
    }
}
impl Default for Notifications {
    fn default() -> Self {
        Self {
            enabled: true,
            during_games: true,
            during_recordings: true,
            when_minimized: true,
            method: NotifyMethod::Auto,
            corner: Corner::TopRight,
            screen: NotifyScreen::Primary,
            screen_id: None,
            seconds: 3.0,
            opacity: 95,
            sound: false,
            volume: 70,
            hide_names: false,
            guard: CaptureGuard::Show,
        }
    }
}
impl Default for Screenshot {
    fn default() -> Self {
        Self {
            format: ImageFormat::Png,
            quality: 90,
            cursor: false,
            monitor: None,
            output: ShotOutput::Save,
            open_after: false,
            region_confirm: true,
            remember_region: false,
            last_region: None,
        }
    }
}
impl Default for Gallery {
    fn default() -> Self {
        Self { delete: DeleteMode::Trash, confirm_trash: true, auto_refresh: true }
    }
}
impl Default for Interface {
    fn default() -> Self {
        Self {
            language: Language::System,
            gallery_sort: "newest".into(),
            gallery_list: false,
            thumbnail_width: 240.0,
            window: None,
            menu_offered: false,
            page: "home".into(),
            panel: "clips".into(),
            panel_height: 190.0,
            panel_open: true,
            preview: PreviewQuality::Balanced,
            reduce_motion: false,
            gallery_kind: "all".into(),
            gallery_game: None,
            gallery_period: "any".into(),
            gallery_min_secs: 0,
        }
    }
}

/// Ações que aceitam atalho global, com a combinação inicial.
pub const HOTKEY_ACTIONS: [(&str, &str); 14] = [
    ("toggle_recording", "Ctrl+Shift+KeyR"),
    ("save_replay", "Ctrl+Shift+KeyS"),
    ("toggle_pause", "Ctrl+Shift+KeyP"),
    ("screenshot", "Ctrl+Shift+F12"),
    ("screenshot_region", "Ctrl+Shift+F11"),
    ("toggle_microphone", "Ctrl+Shift+KeyM"),
    ("toggle_replay", "Ctrl+Shift+KeyI"),
    ("save_replay_15", ""),
    ("save_replay_30", ""),
    ("save_replay_60", ""),
    ("save_replay_300", ""),
    ("open_gallery", ""),
    ("push_to_talk", ""),
    ("emergency_stop", ""),
];

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            first_run_done: false,
            capture: Capture::default(),
            video: Video::default(),
            audio: Audio::default(),
            replay: Replay::default(),
            recording: Recording::default(),
            storage: Storage::default(),
            startup: Startup::default(),
            notifications: Notifications::default(),
            screenshot: Screenshot::default(),
            gallery: Gallery::default(),
            interface: Interface::default(),
            detect_games: true,
            hotkeys: HOTKEY_ACTIONS.iter().map(|(a, k)| (a.to_string(), k.to_string())).collect(),
            hotkey_options: HotkeyOptions::default(),
            games: vec![],
            updates: Updates::default(),
        }
    }
}

impl Video {
    /// Bitrate alvo em kbps. Os perfis escalam com pixels, FPS e codec; o
    /// perfil personalizado usa o valor digitado.
    pub fn target_kbps(&self, width: u32, height: u32) -> u32 {
        if self.quality == Quality::Custom {
            return self.bitrate_kbps;
        }
        // Bits por pixel para H.264; 0,10 equivale a ~12 Mbps em 1080p60.
        let bpp = match self.quality {
            Quality::Economy => 0.05,
            Quality::Balanced => 0.10,
            Quality::High => 0.18,
            Quality::Ultra | Quality::Custom => 0.30,
        };
        let codec = match self.codec {
            VideoCodec::H264 => 1.0,
            VideoCodec::Hevc | VideoCodec::Vp9 => 0.7,
            VideoCodec::Av1 => 0.6,
        };
        // Acima de 60 FPS os frames são mais parecidos e exigem menos bits.
        let fps = if self.fps > 60 { 60.0 + (self.fps as f64 - 60.0) * 0.5 } else { self.fps as f64 };
        ((width as f64 * height as f64 * fps * bpp * codec / 1000.0) as u32).clamp(1_000, 300_000)
    }

    pub fn peak_kbps(&self, width: u32, height: u32) -> u32 {
        let target = self.target_kbps(width, height);
        if self.quality == Quality::Custom { self.max_bitrate_kbps.max(target) } else { target + target / 2 }
    }
}

impl Audio {
    /// Ganho e silêncio de um canal: `system`, `mic` ou `app:Nome`.
    pub fn mix(&self, channel: &str) -> (f64, bool) {
        match channel {
            // `enabled` é a chave anterior ao mixer; desligada, é um canal mudo.
            "system" => (self.system.volume, self.system.muted || !self.system.enabled),
            "mic" => (self.microphone.volume, !self.microphone.enabled),
            other => {
                let m = other.strip_prefix("app:").and_then(|n| self.app_mix.get(n)).cloned();
                let m = m.unwrap_or_default();
                (m.volume, m.muted)
            }
        }
    }

    /// Canais na ordem escolhida pelo usuário. Com aplicativos escolhidos, o
    /// som do sistema sai da mistura para eles não entrarem duas vezes.
    pub fn channels(&self) -> Vec<String> {
        let mut all: Vec<String> = vec![];
        if self.apps.is_empty() {
            all.push("system".into());
        }
        all.extend(self.apps.iter().map(|a| format!("app:{a}")));
        all.push("mic".into());
        let place = |c: &String| self.order.iter().position(|o| o == c).unwrap_or(usize::MAX);
        all.sort_by_key(place);
        all
    }
}

impl GameProfile {
    pub fn matches(&self, name: &str, steam_app_id: Option<u32>) -> bool {
        !self.ignored
            && (self.name.eq_ignore_ascii_case(name)
                || (self.steam_app_id.is_some() && self.steam_app_id == steam_app_id))
    }

    fn gain(&mut self, channel: &str) -> Option<&mut f64> {
        match channel {
            "system" => self.system_volume.as_mut(),
            "mic" => self.microphone_volume.as_mut(),
            _ => None,
        }
    }
}

impl Settings {
    fn profile(&self, game: Option<(&str, Option<u32>)>) -> Option<&GameProfile> {
        let (name, id) = game?;
        self.games.iter().find(|p| p.matches(name, id))
    }

    /// Ganho em vigor e, se vier do perfil do jogo, o nome dele.
    pub fn gain(&self, channel: &str, game: Option<(&str, Option<u32>)>) -> (f64, Option<&str>) {
        let p = self.profile(game);
        let own = p.and_then(|p| match channel {
            "system" => p.system_volume,
            "mic" => p.microphone_volume,
            _ => None,
        });
        match (own, p) {
            (Some(v), Some(p)) => (v, Some(&p.name)),
            _ => (self.audio.mix(channel).0, None),
        }
    }

    /// Muda o ganho de um canal. Com um jogo em execução cujo perfil tem ganho
    /// próprio, é o do perfil que muda: é ele que está valendo.
    pub fn set_gain(&mut self, channel: &str, gain: f64, game: Option<(&str, Option<u32>)>) {
        let gain = if gain.is_finite() { gain.clamp(0.0, GAIN_MAX) } else { 1.0 };
        let profile = game.and_then(|(n, id)| self.games.iter_mut().find(|p| p.matches(n, id)));
        if let Some(g) = profile.and_then(|p| p.gain(channel)) {
            *g = gain;
            return;
        }
        match channel {
            "system" => self.audio.system.volume = gain,
            "mic" => self.audio.microphone.volume = gain,
            other => {
                if let Some(n) = other.strip_prefix("app:") {
                    self.audio.app_mix.entry(n.into()).or_default().volume = gain;
                }
            }
        }
    }

    /// Silencia um canal sem mudar o ganho.
    pub fn set_muted(&mut self, channel: &str, muted: bool) {
        match channel {
            "system" => {
                self.audio.system.muted = muted;
                self.audio.system.enabled |= !muted;
            }
            "mic" => self.audio.microphone.enabled = !muted,
            other => {
                if let Some(n) = other.strip_prefix("app:") {
                    self.audio.app_mix.entry(n.into()).or_default().muted = muted;
                }
            }
        }
    }

    /// Corrige valores fora dos limites e devolve a lista do que mudou.
    pub fn validate(&mut self) -> Vec<String> {
        let mut fixed = Vec::new();
        let mut clamp = |name: &str, v: &mut u32, lo: u32, hi: u32| {
            let c = (*v).clamp(lo, hi);
            if c != *v {
                fixed.push(format!("{name}: {} -> {c}", *v));
                *v = c;
            }
        };
        clamp("replay.seconds", &mut self.replay.seconds, REPLAY_MIN_SECS, REPLAY_MAX_SECS);
        clamp("replay.ram_limit_mb", &mut self.replay.ram_limit_mb, 64, 65_536);
        clamp("replay.disk_limit_mb", &mut self.replay.disk_limit_mb, 256, 1_000_000);
        clamp("video.fps", &mut self.video.fps, 1, 480);
        clamp("video.bitrate_kbps", &mut self.video.bitrate_kbps, 500, 500_000);
        clamp("video.max_bitrate_kbps", &mut self.video.max_bitrate_kbps, 500, 800_000);
        clamp("video.qp", &mut self.video.qp, 1, 51);
        clamp("video.b_frames", &mut self.video.b_frames, 0, 4);
        clamp("audio.bitrate_kbps", &mut self.audio.bitrate_kbps, 64, 512);
        clamp("screenshot.quality", &mut self.screenshot.quality, 1, 100);
        clamp("notifications.opacity", &mut self.notifications.opacity, 20, 100);
        clamp("notifications.volume", &mut self.notifications.volume, 0, 100);
        clamp("recording.countdown_secs", &mut self.recording.countdown_secs, 0, 60);
        clamp("updates.check_interval_hours", &mut self.updates.check_interval_hours, 1, 24 * 30);
        clamp("updates.download_limit_kib", &mut self.updates.download_limit_kib, 0, 1 << 20);
        if !matches!(self.audio.sample_rate, 44_100 | 48_000) {
            fixed.push("audio.sample_rate -> 48000".into());
            self.audio.sample_rate = 48_000;
        }
        if !(0.25..=10.0).contains(&self.video.keyframe_secs) {
            fixed.push("video.keyframe_secs -> 1".into());
            self.video.keyframe_secs = 1.0;
        }
        for s in [&mut self.audio.system, &mut self.audio.microphone] {
            if !(0.0..=GAIN_MAX).contains(&s.volume) {
                fixed.push("audio.volume -> 1".into());
                s.volume = 1.0;
            }
            s.offset_ms = s.offset_ms.clamp(-2_000, 2_000);
        }
        for m in self.audio.app_mix.values_mut().filter(|m| !(0.0..=GAIN_MAX).contains(&m.volume)) {
            fixed.push("audio.app_mix -> 1".into());
            m.volume = 1.0;
        }
        let n = &mut self.notifications;
        n.seconds = if n.seconds.is_finite() { n.seconds.clamp(1.0, 15.0) } else { 3.0 };
        let i = &mut self.interface;
        i.panel_height = if i.panel_height.is_finite() { i.panel_height.clamp(120.0, 1200.0) } else { 190.0 };
        if !self.audio.filters.gain_db.is_finite() {
            self.audio.filters.gain_db = 0.0;
        }
        self.audio.filters.gain_db = self.audio.filters.gain_db.clamp(-20.0, 30.0);
        if let Some((w, h)) = &mut self.video.resolution {
            // 4:2:0 exige dimensões pares.
            let ok = ((*w).clamp(128, 8192) & !1, (*h).clamp(128, 8192) & !1);
            if ok != (*w, *h) {
                fixed.push(format!("video.resolution: {w}x{h} -> {}x{}", ok.0, ok.1));
                (*w, *h) = ok;
            }
        }
        if !self.video.container.supports_video(self.video.codec) {
            fixed.push(format!("container -> mkv ({})", self.video.codec.label()));
            self.video.container = Container::Mkv;
        }
        if !self.video.container.supports_audio(self.audio.codec) {
            self.audio.codec =
                if self.video.container == Container::Webm { AudioCodec::Opus } else { AudioCodec::Aac };
            fixed.push(format!("audio.codec -> {}", self.audio.codec.label()));
        }
        for g in &mut self.games {
            g.replay_secs = g.replay_secs.map(|s| s.clamp(REPLAY_MIN_SECS, REPLAY_MAX_SECS));
            g.fps = g.fps.map(|f| f.clamp(1, 480));
            for v in [&mut g.system_volume, &mut g.microphone_volume] {
                *v = v.filter(|v| (0.0..=GAIN_MAX).contains(v));
            }
        }
        // Uma ação ausente é mais nova que o arquivo: recebe o padrão, a menos
        // que o usuário já use a combinação em outra.
        for (action, combo) in HOTKEY_ACTIONS {
            if !self.hotkeys.contains_key(action) {
                let used = self.hotkeys.values().any(|k| k.eq_ignore_ascii_case(combo));
                self.hotkeys.insert(action.into(), if used { String::new() } else { combo.into() });
            }
        }
        self.hotkeys.retain(|k, _| HOTKEY_ACTIONS.iter().any(|(a, _)| a == k));
        self.hotkey_options.prioritized.retain(|k| HOTKEY_ACTIONS.iter().any(|(a, _)| a == k));
        fixed
    }

    /// Combinações usadas por mais de uma ação.
    pub fn hotkey_conflicts(&self) -> Vec<(String, String)> {
        let used: Vec<_> = self.hotkeys.iter().filter(|(_, k)| !k.is_empty()).collect();
        let mut out = vec![];
        for (i, (a, ka)) in used.iter().enumerate() {
            for (b, kb) in &used[i + 1..] {
                if ka.eq_ignore_ascii_case(kb) {
                    out.push((a.to_string(), b.to_string()));
                }
            }
        }
        out
    }

    /// Perfil global combinado com os ajustes do jogo.
    pub fn for_game(&self, game: Option<&GameProfile>) -> Settings {
        let mut s = self.clone();
        let Some(g) = game else { return s };
        if let Some(m) = &g.monitor {
            s.capture.mode = SourceMode::Monitor;
            s.capture.monitors = vec![m.clone()];
        }
        if g.resolution.is_some() {
            s.video.resolution = g.resolution;
        }
        if let Some(v) = g.fps {
            s.video.fps = v;
        }
        if let Some(v) = g.codec {
            if v != s.video.codec {
                s.video.encoder = None;
            }
            s.video.codec = v;
        }
        if let Some(v) = g.quality {
            s.video.quality = v;
        }
        if let Some(v) = g.bitrate_kbps {
            s.video.quality = Quality::Custom;
            s.video.bitrate_kbps = v;
        }
        if let Some(v) = g.replay_secs {
            s.replay.seconds = v;
        }
        if let Some(v) = g.microphone {
            s.audio.microphone.enabled = v;
        }
        if let Some(v) = g.system_volume {
            s.audio.system.volume = v;
        }
        if let Some(v) = g.microphone_volume {
            s.audio.microphone.volume = v;
        }
        s.validate();
        s
    }
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("toml.bak")
}

fn parse(text: &str) -> Result<Settings> {
    let mut value: toml::Table = toml::from_str(text)?;
    let schema = value.get("schema").and_then(|v| v.as_integer()).unwrap_or(0);
    // Arquivos anteriores ao campo `schema` têm a mesma estrutura da versão 1.
    // Novas migrações entram aqui, uma por versão, em ordem.
    if schema > SCHEMA as i64 {
        tracing::warn!(schema, "configuração criada por uma versão mais nova");
    }
    value.insert("schema".into(), toml::Value::Integer(SCHEMA as i64));
    Ok(value.try_into()?)
}

/// Resultado da leitura, com avisos a mostrar ao usuário.
pub struct Loaded {
    pub settings: Settings,
    pub warnings: Vec<String>,
}

/// Lê a configuração. Nunca falha: usa o backup e, em último caso, os padrões,
/// preservando o arquivo inválido com a extensão `.invalid`.
pub fn load(path: &Path) -> Loaded {
    let mut warnings = Vec::new();
    let mut settings = None;
    for candidate in [path.to_path_buf(), backup_path(path)] {
        let text = match std::fs::read_to_string(&candidate) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                warnings.push(format!("{}: {e}", candidate.display()));
                continue;
            }
        };
        match parse(&text) {
            Ok(s) => {
                settings = Some(s);
                break;
            }
            Err(e) => {
                warnings.push(format!("{}: {e}", candidate.display()));
                if candidate == path {
                    let _ = std::fs::copy(path, path.with_extension("toml.invalid"));
                }
            }
        }
    }
    let mut settings = settings.unwrap_or_default();
    warnings.extend(settings.validate());
    Loaded { settings, warnings }
}

/// Grava de forma atômica: escreve um temporário, sincroniza e renomeia.
pub fn save(path: &Path, settings: &Settings) -> Result<()> {
    let dir = path.parent().context("caminho de configuração sem pasta")?;
    std::fs::create_dir_all(dir)?;
    let text = toml::to_string_pretty(settings)?;
    if let Ok(old) = std::fs::read_to_string(path) {
        if old == text {
            return Ok(());
        }
        if parse(&old).is_ok() {
            write_atomic(&backup_path(path), old.as_bytes())?;
        }
    }
    write_atomic(path, text.as_bytes())
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.with_context(|| format!("gravando {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_backup_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut s = Settings::default();
        s.replay.seconds = 120;
        s.capture.layout.insert("DP-1".into(), (0, 10));
        s.games.push(GameProfile { name: "Ação".into(), fps: Some(120), ..Default::default() });
        save(&path, &s).unwrap();
        assert_eq!(load(&path).settings, s);

        let mut newer = s.clone();
        newer.replay.seconds = 300;
        save(&path, &newer).unwrap();
        std::fs::write(&path, "isto = [não é toml").unwrap();
        let l = load(&path);
        assert_eq!(l.settings, s, "volta para a última versão válida");
        assert!(!l.warnings.is_empty());
        assert!(path.with_extension("toml.invalid").exists());
    }

    #[test]
    fn hotkey_options_migrate_without_changing_the_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        // Arquivo da 0.2.1, com uma tecla trocada e outra desligada.
        let old = "schema = 1\n[hotkeys]\nsave_replay = \"Alt+F10\"\nscreenshot = \"\"\n";
        std::fs::write(&path, old).unwrap();
        let mut s = load(&path).settings;
        assert_eq!((s.hotkeys["save_replay"].as_str(), s.hotkeys["screenshot"].as_str()), ("Alt+F10", ""));
        assert_eq!(s.hotkey_options, HotkeyOptions::default());
        assert_eq!(s.hotkey_options.priority, HotkeyPriority::Normal);
        s.hotkey_options.priority = HotkeyPriority::InGames;
        s.hotkey_options.prioritized = ["screenshot".into(), "inventada".into()].into();
        s.validate();
        save(&path, &s).unwrap();
        let s = load(&path).settings;
        assert_eq!(s.hotkey_options.prioritized.iter().collect::<Vec<_>>(), ["screenshot"]);
        assert_eq!(s.hotkeys["save_replay"], "Alt+F10");
    }

    #[test]
    fn priority_applies_only_to_chosen_actions() {
        let mut o = HotkeyOptions { prioritized: ["screenshot".into()].into(), ..Default::default() };
        assert!(!o.takes("screenshot", true), "normal");
        o.priority = HotkeyPriority::WhileRunning;
        assert!(o.takes("screenshot", false) && !o.takes("save_replay", false));
        o.priority = HotkeyPriority::InGames;
        assert!(o.takes("screenshot", true) && !o.takes("screenshot", false));
        o.priority = HotkeyPriority::Disabled;
        assert!(!o.takes("screenshot", true));
    }

    #[test]
    fn missing_fields_and_unversioned_files_migrate() {
        let s = parse("[replay]\nseconds = 45\n").unwrap();
        assert_eq!((s.schema, s.replay.seconds, s.video.fps), (SCHEMA, 45, 60));
    }

    #[test]
    fn settings_from_0_2_1_keep_their_values() {
        // Trecho gravado pela 0.2.1, antes do mixer e da navegação superior.
        let s = parse(
            "schema = 1\nfirst_run_done = true\n[audio]\napps = [\"jogo.exe\"]\nseparate_tracks = true\n\
             [audio.microphone]\nenabled = true\ndevice = \"mic-1\"\nvolume = 1.5\noffset_ms = 20\n\
             [interface]\nlanguage = \"en\"\ngallery_sort = \"largest\"\nwindow = [1000.0, 700.0]\n",
        )
        .unwrap();
        assert!(s.first_run_done && s.audio.separate_tracks);
        assert_eq!(s.audio.microphone.device.as_deref(), Some("mic-1"));
        assert_eq!(s.audio.mix("mic"), (1.5, false));
        assert_eq!(s.audio.mix("system"), (1.0, false));
        assert_eq!(s.interface.window, Some((1000.0, 700.0)));
        assert_eq!((s.interface.gallery_sort.as_str(), s.interface.panel.as_str()), ("largest", "clips"));
        assert_eq!(s.interface.preview, PreviewQuality::Balanced);
    }

    #[test]
    fn preferences_older_than_the_region_shot_are_kept() {
        // Trecho gravado pela 0.2.1: avisos e captura com menos campos.
        let old = "schema = 1\n[notifications]\nenabled = false\nduring_games = false\nsound = true\n\
                   [screenshot]\nformat = \"webp\"\nquality = 70\ncursor = true\n";
        let mut s =
            parse(&format!("{old}[hotkeys]\nscreenshot = \"Ctrl+Alt+KeyP\"\nsave_replay = \"\"\n")).unwrap();
        s.validate();
        let n = &s.notifications;
        assert!(!n.enabled && !n.during_games && n.sound);
        assert_eq!(
            (n.method, n.corner, n.seconds, n.opacity),
            (NotifyMethod::Auto, Corner::TopRight, 3.0, 95)
        );
        assert_eq!((s.screenshot.format, s.screenshot.quality), (ImageFormat::Webp, 70));
        assert!(s.screenshot.cursor && s.screenshot.output == ShotOutput::Save);
        assert_eq!(s.gallery, Gallery { delete: DeleteMode::Trash, confirm_trash: true, auto_refresh: true });
        assert_eq!(s.hotkeys["screenshot"], "Ctrl+Alt+KeyP");
        assert_eq!(s.hotkeys["save_replay"], "", "um atalho desligado continua desligado");
        assert_eq!(s.hotkeys["screenshot_region"], "Ctrl+Shift+F11");

        // Quem já usa a combinação em outra ação não ganha um conflito.
        let mut s = parse("[hotkeys]\nscreenshot = \"ctrl+shift+f11\"\n").unwrap();
        s.validate();
        assert_eq!((s.hotkeys["screenshot_region"].as_str(), s.hotkey_conflicts().len()), ("", 0));
    }

    #[test]
    fn mixer_gain_mute_and_order_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut s = Settings::default();
        s.audio.system.volume = 0.35;
        s.audio.system.muted = true;
        s.audio.app_mix.insert("jogo".into(), AppMix { volume: 2.0, muted: true });
        s.audio.apps = vec!["voz".into(), "jogo".into()];
        s.audio.order = vec!["mic".into(), "app:jogo".into()];
        s.audio.names.insert("app:jogo".into(), "Jogo".into());
        (s.interface.panel, s.interface.panel_height) = ("mixer".into(), 260.0);
        save(&path, &s).unwrap();
        let l = load(&path).settings;
        assert_eq!(l, s);
        assert_eq!(l.audio.mix("system"), (0.35, true), "silenciar preserva o ganho");
        assert_eq!(l.audio.mix("app:jogo"), (2.0, true));
        assert_eq!(l.audio.channels(), ["mic", "app:jogo", "app:voz"]);
        s.audio.apps.clear();
        assert_eq!(s.audio.channels(), ["mic", "system"]);
        s.audio.app_mix.insert("x".into(), AppMix { volume: f64::NAN, muted: false });
        s.interface.panel_height = f32::NAN;
        s.validate();
        assert_eq!((s.audio.app_mix["x"].volume, s.interface.panel_height), (1.0, 190.0));
    }

    #[test]
    fn limits_are_enforced() {
        let mut s = Settings::default();
        s.replay.seconds = 5;
        s.video.resolution = Some((1921, 1081));
        s.video.container = Container::Webm;
        s.audio.sample_rate = 12;
        s.validate();
        assert_eq!(s.replay.seconds, 15);
        assert_eq!(s.video.resolution, Some((1920, 1080)));
        assert_eq!(s.video.container, Container::Mkv);
        assert_eq!(s.audio.sample_rate, 48_000);
        s.replay.seconds = 5000;
        s.validate();
        assert_eq!(s.replay.seconds, 900);
        assert!(s.validate().is_empty(), "validar é idempotente");
    }

    #[test]
    fn defaults_follow_the_spec() {
        let mut s = Settings::default();
        assert!(s.validate().is_empty());
        assert!(s.hotkey_conflicts().is_empty());
        assert!(!s.audio.microphone.enabled && s.audio.system.enabled);
        assert_eq!((s.video.fps, s.replay.seconds), (60, 60));
        let kbps = s.video.target_kbps(1920, 1080);
        assert!((10_000..15_000).contains(&kbps), "{kbps}");
    }

    #[test]
    fn game_profile_overrides_only_what_it_sets() {
        let s = Settings::default();
        let g = GameProfile {
            fps: Some(120),
            replay_secs: Some(30),
            system_volume: Some(0.5),
            ..Default::default()
        };
        let m = s.for_game(Some(&g));
        assert_eq!((m.audio.system.volume, m.audio.microphone.volume), (0.5, 1.0));
        assert_eq!((m.video.fps, m.replay.seconds, m.video.codec), (120, 30, s.video.codec));
        assert_eq!(s.for_game(None), s);

        let mut s = Settings { games: vec![GameProfile { name: "Jogo".into(), ..g }], ..s };
        s.set_gain("system", 0.7, Some(("jogo", None)));
        s.set_gain("mic", 9.0, Some(("jogo", None)));
        assert_eq!((s.games[0].system_volume, s.audio.system.volume), (Some(0.7), 1.0));
        assert_eq!(s.gain("system", Some(("jogo", None))), (0.7, Some("Jogo")));
        assert_eq!(s.gain("system", None), (1.0, None));
        assert_eq!(s.audio.microphone.volume, GAIN_MAX, "sem ganho no perfil, muda o global");
        s.set_gain("system", 0.2, None);
        s.set_muted("system", true);
        assert_eq!(s.audio.mix("system"), (0.2, true));
    }
}
