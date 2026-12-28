#![cfg_attr(windows, windows_subsystem = "windows")]

mod hotkeys;
mod logging;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::{self, tr};
use rustclipper_core::settings;
use rustclipper_engine::Client;
use rustclipper_engine::protocol::{Command, Phase, RecordingState, Reply, Shot, ShotArea, Status};
use rustclipper_engine::updater::{Request, View, When};
use std::process::ExitCode;

/// Gravador de tela com replay instantâneo.
///
/// Sem argumentos, abre a interface. Os demais comandos controlam o processo
/// de captura e podem ser associados a atalhos do ambiente gráfico.
#[derive(Parser)]
#[command(name = "rustclipper", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Abre a interface.
    Open {
        /// Página inicial: record, replay, audio, video, hotkeys, gallery, games,
        /// performance, settings, updates, diagnostics ou about.
        #[arg(long)]
        page: Option<String>,
    },
    /// Executa o processo de captura em primeiro plano.
    Daemon {
        /// Início junto com o sistema.
        #[arg(long)]
        autostart: bool,
    },
    /// Controla o replay instantâneo.
    Replay {
        #[command(subcommand)]
        action: ReplayCmd,
    },
    /// Controla a gravação.
    Recording {
        #[command(subcommand)]
        action: RecordingCmd,
    },
    /// Captura a tela, mesmo com o replay desligado. Sem opções, usa a fonte
    /// das gravações.
    Screenshot {
        /// O monitor inteiro, mesmo que as gravações usem uma janela ou região.
        #[arg(long, conflicts_with = "region")]
        fullscreen: bool,
        /// Escolhe uma área na tela.
        #[arg(long)]
        region: bool,
        /// Identificador ou número do monitor, como em `rustclipper monitors`.
        #[arg(long)]
        monitor: Option<String>,
    },
    /// Usado pelo processo de captura para escolher uma área.
    #[command(hide = true)]
    SelectRegion,
    /// Liga ou desliga o microfone.
    Microphone {
        #[arg(value_parser = ["on", "off", "toggle"], default_value = "toggle")]
        state: String,
    },
    /// Atalhos globais: estado, teste e prioridade.
    Hotkeys {
        #[command(subcommand)]
        action: hotkeys::HotkeysCmd,
    },
    /// Mostra o estado atual.
    Status {
        #[arg(long)]
        json: bool,
        /// Usado pelo instalador: termina com 0 só durante uma gravação.
        #[arg(long, hide = true)]
        recording: bool,
    },
    /// Coloca o AppImage no menu de aplicativos, sem precisar de root.
    #[cfg(target_os = "linux")]
    Integrate {
        /// Retira do menu e apaga a cópia criada.
        #[arg(long)]
        remove: bool,
    },
    /// Lista os monitores detectados.
    Monitors,
    /// Lista os codificadores e o resultado do teste de cada um.
    Encoders,
    /// Usado pelo processo de captura para testar codificadores.
    #[command(hide = true)]
    ProbeEncoders { ids: Vec<String> },
    /// Usado pelo atualizador para conferir uma versão recém-instalada.
    #[command(hide = true)]
    SelfCheck,
    /// Consulta, baixa ou instala atualizações.
    Update {
        #[arg(value_parser = ["status", "check", "download", "install", "install-on-exit", "cancel", "skip", "later"], default_value = "status")]
        action: String,
    },
    /// Encerra o processo de captura, finalizando gravações em andamento.
    Quit,
}

#[derive(Subcommand)]
enum ReplayCmd {
    /// Salva os últimos segundos.
    Save {
        #[arg(long)]
        seconds: Option<u32>,
    },
    Enable,
    Disable,
}

#[derive(Subcommand)]
enum RecordingCmd {
    Start,
    Stop,
    Pause,
    Resume,
    Toggle,
}

fn main() -> ExitCode {
    #[cfg(windows)]
    unsafe {
        // Mostra a saída no terminal de onde o programa foi chamado.
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            eprintln!("rustclipper: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    rustclipper_core::set_commit(env!("RUSTCLIPPER_COMMIT"));
    let dirs = AppDirs::current()?;
    i18n::set_language(settings::load(&dirs.settings_file()).settings.interface.language);
    let mut client = Client::new(dirs.clone());
    let command = match cli.command.unwrap_or(Cmd::Open { page: None }) {
        Cmd::Open { page } => {
            logging::init(&dirs.logs(), "interface")?;
            return rustclipper_ui::run(dirs, page);
        }
        Cmd::Daemon { autostart } => {
            logging::init(&dirs.logs(), "captura")?;
            tracing::info!(autostart, "processo de captura");
            return rustclipper_engine::run(dirs);
        }
        Cmd::ProbeEncoders { ids } => {
            rustclipper_media::init()?;
            rustclipper_media::encoders::probe_worker(&ids);
            return Ok(());
        }
        Cmd::SelectRegion => {
            logging::init(&dirs.logs(), "selecao")?;
            // Quem abriu este processo não lê a saída de erro.
            return rustclipper_ui::select_region().inspect_err(|e| tracing::error!("{e:#}"));
        }
        Cmd::Hotkeys { action } => return hotkeys::run(action, &dirs),
        Cmd::SelfCheck => {
            logging::init(&dirs.logs(), "verificacao")?;
            return rustclipper_engine::self_check(&dirs);
        }
        Cmd::Update { action } => {
            let install = |when| Request::Install { when, stop_recording: false, save_replay: false };
            Command::Update(match action.as_str() {
                "check" => Request::Check,
                "download" => Request::Download,
                "install" => install(When::Ready),
                "install-on-exit" => install(When::OnExit),
                "cancel" => Request::Cancel,
                "skip" => Request::Skip,
                "later" => Request::Later,
                _ => {
                    print_update(&client.status()?.updates);
                    return Ok(());
                }
            })
        }
        #[cfg(target_os = "linux")]
        Cmd::Integrate { remove } => {
            if remove {
                return rustclipper_platform::menu::remove();
            }
            println!("{}", rustclipper_platform::menu::add()?.display());
            return Ok(());
        }
        Cmd::Status { json, recording } => {
            let s = client.status()?;
            if recording {
                return if s.recording == RecordingState::Stopped { bail!("sem gravação") } else { Ok(()) };
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&s)?);
            } else {
                print_status(&s);
            }
            return Ok(());
        }
        Cmd::Replay { action: ReplayCmd::Save { seconds } } => Command::SaveReplay { seconds },
        Cmd::Replay { action: ReplayCmd::Enable } => Command::SetReplay(Some(true)),
        Cmd::Replay { action: ReplayCmd::Disable } => Command::SetReplay(Some(false)),
        Cmd::Recording { action } => match action {
            RecordingCmd::Start => Command::StartRecording,
            RecordingCmd::Stop => Command::StopRecording,
            RecordingCmd::Pause => Command::PauseRecording(Some(true)),
            RecordingCmd::Resume => Command::PauseRecording(Some(false)),
            RecordingCmd::Toggle => Command::ToggleRecording,
        },
        Cmd::Screenshot { fullscreen, region, monitor } => {
            let area = match (region, fullscreen || monitor.is_some()) {
                (true, _) => ShotArea::Region,
                (false, true) => ShotArea::Full,
                _ => ShotArea::Source,
            };
            Command::Screenshot(Shot { area, monitor })
        }
        Cmd::Microphone { state } => Command::SetMicrophone(match state.as_str() {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        }),
        Cmd::Monitors => Command::Monitors,
        Cmd::Encoders => Command::Encoders,
        Cmd::Quit => Command::Shutdown,
    };
    // Ligar algo inicia o processo de captura; o resto exige que ele exista.
    if matches!(
        command,
        Command::SetReplay(Some(true))
            | Command::StartRecording
            | Command::ToggleRecording
            | Command::Screenshot(_)
    ) {
        if !settings::load(&dirs.settings_file()).settings.first_run_done {
            bail!(tr("error.setup_first"));
        }
        client.ensure_running()?;
    }
    match client.call(&command)?.0 {
        Reply::Text(t) => println!("{t}"),
        Reply::Monitors(list) => {
            for m in list {
                println!(
                    "{}\t{}\t{}x{}+{}+{}\t{:.2} Hz",
                    m.id,
                    m.label(),
                    m.width,
                    m.height,
                    m.x,
                    m.y,
                    m.refresh_hz
                );
            }
        }
        Reply::Encoders(list) => {
            for e in list {
                let result = e.error.as_deref().unwrap_or("ok").lines().next().unwrap_or("").to_string();
                println!("{}\t{}\t{}\t{result}", e.id, e.codec.label(), e.family.label());
            }
        }
        _ => {}
    }
    Ok(())
}

fn print_update(v: &View) {
    println!("{} ({}): {:?}", rustclipper_core::VERSION, v.kind.label(), v.phase);
    if let Some(o) = &v.offer {
        println!("{} {}", o.version, o.page);
    }
    for t in v.message.iter().chain(v.command.iter()) {
        println!("{t}");
    }
}

fn print_status(s: &Status) {
    let phase = match &s.phase {
        Phase::Idle => tr("phase.idle").to_string(),
        Phase::AwaitingPermission => tr("phase.permission").into(),
        Phase::Starting => tr("phase.starting").into(),
        Phase::Capturing => tr("phase.capturing").into(),
        Phase::Failed(e) => format!("{}: {e}", tr("state.error")),
    };
    println!("{}: {phase}", tr("nav.capture"));
    let replay = if s.replay_enabled {
        format!("{} / {}", clock(s.replay_available_ms as f64 / 1000.0), clock(s.replay_seconds as f64))
    } else {
        tr("common.off").into()
    };
    println!("{}: {replay}", tr("nav.replay"));
    let recording = match s.recording {
        RecordingState::Stopped => tr("common.off").to_string(),
        _ => format!(
            "{:?} {} {}",
            s.recording,
            clock(s.recorded_ms as f64 / 1000.0),
            human_bytes(s.recorded_bytes)
        ),
    };
    println!("{}: {recording}", tr("state.recording"));
    for o in &s.outputs {
        println!(
            "{}: {}x{} {:.1} FPS {:.0} kbps, {} ({}), {}",
            o.label, o.width, o.height, o.fps, o.bitrate_kbps, o.encoder, o.encoder_family, o.path
        );
    }
}
