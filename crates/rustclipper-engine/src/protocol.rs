//! Mensagens trocadas entre o processo de captura e a interface/CLI.

use rustclipper_core::settings::Settings;
use rustclipper_media::audio::Device;
use rustclipper_media::encoders::Encoder;
use rustclipper_platform::audio_apps::AudioApp;
use rustclipper_platform::games::Game;
use rustclipper_platform::hotkeys::Status as HotkeyStatus;
use rustclipper_platform::monitors::Monitor;
use rustclipper_platform::windows_list::Window;
use rustclipper_updater as updater;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Command {
    /// `gui` identifica consultas da interface, para saber se ela está aberta.
    Status {
        gui: bool,
        /// A interface está exportando; fechar agora perderia o trabalho.
        #[serde(default)]
        busy: bool,
    },
    SetReplay(Option<bool>),
    SaveReplay {
        seconds: Option<u32>,
    },
    StartRecording,
    StopRecording,
    ToggleRecording,
    /// `None` alterna entre pausado e gravando.
    PauseRecording(Option<bool>),
    Screenshot,
    SetMicrophone(Option<bool>),
    SetVolume {
        key: String,
        volume: f64,
    },
    GetSettings,
    SetSettings(Box<Settings>),
    /// Encerra replay e gravação na hora, sem fechar o programa.
    EmergencyStop,
    /// Abre de novo o seletor de telas do sistema (Wayland).
    ChooseSource,
    Monitors,
    Windows,
    AudioDevices,
    AudioApps,
    Encoders,
    DetectEncoders,
    Preview,
    Interrupted,
    Recover(String),
    Discard(String),
    /// Pede para mostrar a janela, abrindo-a se for preciso.
    OpenGui {
        page: Option<String>,
    },
    Update(updater::Request),
    /// Notas da versão oferecida, em Markdown.
    UpdateNotes,
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Reply {
    Ok,
    Text(String),
    Error(String),
    Status(Box<Status>),
    Settings(Box<Settings>),
    Monitors(Vec<Monitor>),
    Windows(Vec<Window>),
    AudioDevices(Vec<Device>),
    AudioApps(Vec<AudioApp>),
    Encoders(Vec<Encoder>),
    /// A imagem JPEG segue como dados binários, quando houver uma nova.
    Preview,
    Interrupted(Vec<Interrupted>),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum Phase {
    #[default]
    Idle,
    /// Esperando o usuário responder ao diálogo do sistema.
    AwaitingPermission,
    Starting,
    Capturing,
    Failed(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordingState {
    #[default]
    Stopped,
    Countdown(u32),
    Recording,
    Paused,
    Finishing,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputStatus {
    pub label: String,
    pub backend: String,
    pub path: String,
    pub encoder: String,
    pub encoder_family: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub captured: u64,
    pub encoded: u64,
    pub lost: u64,
    pub duplicated: u64,
    pub skipped: u64,
    pub fps: f64,
    pub bitrate_kbps: f64,
    pub average_kbps: f64,
    pub latency_ms: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub session: String,
    pub phase: Phase,
    pub replay_enabled: bool,
    /// O replay está ligado mas aguarda um jogo.
    pub replay_waiting_game: bool,
    pub replay_available_ms: i64,
    pub replay_seconds: u32,
    pub replay_ram: u64,
    pub replay_disk: u64,
    pub replay_limited: bool,
    pub saving: u32,
    pub recording: RecordingState,
    pub recorded_ms: i64,
    pub recorded_bytes: u64,
    pub overloaded: bool,
    pub microphone: bool,
    pub audio_levels: BTreeMap<String, f64>,
    pub audio_errors: Vec<(String, String)>,
    pub outputs: Vec<OutputStatus>,
    pub game: Option<Game>,
    pub hotkeys: BTreeMap<String, HotkeyStatus>,
    pub cpu_percent: f32,
    pub memory: u64,
    pub free_space: u64,
    pub library_root: PathBuf,
    pub encoders_ready: bool,
    pub interrupted: usize,
    /// Mudança de configuração que só vale quando a gravação terminar.
    pub restart_pending: bool,
    /// Cresce a cada mídia salva, para a galeria se atualizar.
    pub media_revision: u64,
    pub settings_revision: u64,
    pub events: Vec<Event>,
    /// Página que a interface deve mostrar, vinda da bandeja ou de um atalho.
    pub open_page: Option<String>,
    /// O usuário mandou encerrar o programa; a interface fecha junto.
    pub quitting: bool,
    pub updates: updater::View,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub error: bool,
    pub text: String,
}

/// Gravação que não foi finalizada por uma queda do programa ou do sistema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interrupted {
    pub id: String,
    pub path: PathBuf,
    pub game: String,
    pub bytes: u64,
}
