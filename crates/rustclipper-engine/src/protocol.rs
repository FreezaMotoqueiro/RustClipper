//! Mensagens trocadas entre o processo de captura e a interface/CLI.

use rustclipper_core::settings::Settings;
use rustclipper_media::audio::Device;
use rustclipper_media::encoders::Encoder;
use rustclipper_media::meter::ChannelMeter;
use rustclipper_media::preview::Want;
use rustclipper_platform::audio_apps::AudioApp;
use rustclipper_platform::games::Game;
use rustclipper_platform::hotkeys::Report;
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
        /// A janela está minimizada.
        #[serde(default)]
        hidden: bool,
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
    Screenshot(Shot),
    SetMicrophone(Option<bool>),
    /// Ganho linear de um canal: `system`, `mic` ou `app:Nome`.
    SetVolume {
        key: String,
        volume: f64,
        /// Só aplica, sem gravar em disco: o controle ainda está sendo movido.
        #[serde(default)]
        live: bool,
    },
    SetMuted {
        key: String,
        muted: bool,
    },
    GetSettings,
    SetSettings(Box<Settings>),
    /// Mostra um aviso de exemplo do jeito configurado.
    TestNotice,
    /// Encerra replay e gravação na hora, sem fechar o programa.
    EmergencyStop,
    /// Abre de novo o seletor de telas do sistema (Wayland).
    ChooseSource,
    /// Abre a fonte já autorizada, ou pede uma, só para a prévia (Wayland).
    OpenSource,
    Monitors,
    Windows,
    AudioDevices,
    AudioApps,
    Encoders,
    DetectEncoders,
    /// Imagem mais nova que `seen` da saída indicada.
    Preview {
        want: Want,
        output: usize,
        seen: u64,
    },
    /// Níveis de áudio desde a última leitura.
    Meters,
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
    Hotkeys(HotkeyRequest),
    /// Tecla de outro programa entregue pelo despachante. Responde na hora se a
    /// ação foi aceita; se não, quem chamou executa a ação original.
    HotkeyDispatch {
        action: String,
        /// Único por pressão, para um pedido repetido não executar duas vezes.
        id: String,
        /// Milissegundos desde 1970. Depois disto o pedido é recusado.
        deadline_ms: u64,
        alternative: bool,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShotArea {
    /// A mesma fonte das gravações.
    #[default]
    Source,
    /// O monitor inteiro, mesmo que as gravações usem uma janela ou região.
    Full,
    /// Uma parte, escolhida na tela.
    Region,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    #[serde(default)]
    pub area: ShotArea,
    /// Identificador ou número do monitor, a partir de 1.
    #[serde(default)]
    pub monitor: Option<String>,
}

impl Shot {
    pub fn region() -> Self {
        Self { area: ShotArea::Region, monitor: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyRequest {
    Reconnect,
    /// Impõe a combinação escolhida aqui sobre a que o sistema guardou.
    Apply(String),
    /// Solta as teclas por alguns segundos, enquanto o usuário digita outra.
    Suspend(bool),
    /// Mostra o próximo evento da ação em vez de executá-la. `None` cancela.
    Test(Option<String>),
    /// Abre a tela de atalhos do sistema.
    Configure,
    /// Recebe a tecla que hoje é de outro programa, com a autorização do usuário.
    Redirect(String),
    /// Devolve a tecla ao dono original.
    Restore(String),
}

/// O que aconteceu na última vez em que um atalho foi usado.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// Milissegundos desde 1970.
    pub at_ms: u64,
    /// `None` enquanto a ação não termina.
    pub ok: Option<bool>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Reply {
    Ok,
    Dispatched(bool),
    Text(String),
    Error(String),
    Status(Box<Status>),
    Settings(Box<Settings>),
    Monitors(Vec<Monitor>),
    Windows(Vec<Window>),
    AudioDevices(Vec<Device>),
    AudioApps(Vec<AudioApp>),
    Encoders(Vec<Encoder>),
    /// A imagem I420 segue como dados binários. Sem uma nova, `seq` é zero.
    Preview {
        width: u32,
        height: u32,
        seq: u64,
    },
    Meters(Vec<ChannelMeter>),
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
    /// Pico por canal. A interface usa `Meters`, que atualiza mais rápido.
    pub audio_levels: BTreeMap<String, f64>,
    pub audio_errors: Vec<(String, String)>,
    pub outputs: Vec<OutputStatus>,
    pub preview_error: Option<String>,
    /// A prévia sem captura depende de o usuário escolher a fonte.
    pub preview_needs_source: bool,
    pub game: Option<Game>,
    pub hotkeys: Report,
    /// Resultado da última ação pedida por atalho.
    pub hotkey_outcomes: BTreeMap<String, Outcome>,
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
    /// Por que os avisos por cima da tela não funcionam nesta sessão.
    #[serde(default)]
    pub overlay_error: Option<String>,
    /// O sistema retira os avisos próprios das gravações.
    #[serde(default)]
    pub overlay_hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    /// Segundos desde 1970.
    #[serde(default)]
    pub at: i64,
    pub error: bool,
    pub text: String,
    /// Arquivo de que o aviso fala.
    #[serde(default)]
    pub path: Option<PathBuf>,
}

/// Gravação que não foi finalizada por uma queda do programa ou do sistema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interrupted {
    pub id: String,
    pub path: PathBuf,
    pub game: String,
    pub bytes: u64,
}
