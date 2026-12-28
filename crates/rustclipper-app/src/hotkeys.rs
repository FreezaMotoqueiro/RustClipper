//! `rustclipper hotkeys`: estado, diagnóstico e o despachante de teclas.

use anyhow::{Result, bail};
use clap::Subcommand;
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_core::settings::HOTKEY_ACTIONS;
use rustclipper_engine::Client;
use rustclipper_engine::protocol::{Command, HotkeyRequest, Status};
use rustclipper_platform::hotkeys::{Slot, describe_report};
use std::time::{Duration, Instant};

#[derive(Subcommand)]
pub enum HotkeysCmd {
    /// Mostra o estado de cada atalho.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Relatório para copiar em um pedido de ajuda.
    Diagnose,
    /// Refaz o registro agora.
    Reconnect,
    /// Lista as combinações usadas por outros programas.
    Conflicts,
    /// Espera a tecla e mostra o que chegou, sem executar a ação.
    Test { action: String },
    /// Usa no RustClipper a tecla que hoje é de outro programa. Muda o KDE até
    /// `restore`.
    Prioritize { action: String },
    /// Devolve a tecla ao programa original.
    Restore { action: String },
    /// Executa a ação no RustClipper ou, se ele estiver fechado ou recusar, a
    /// ação original. É o que o ambiente gráfico chama.
    Dispatch {
        action: String,
        /// Programa e argumentos usados como alternativa.
        #[arg(last = true)]
        fallback: Vec<String>,
    },
}

/// Presente em todo programa aberto pelo despachante.
const GUARD: &str = "RUSTCLIPPER_DISPATCH";

/// Aceita `save-replay` e `save_replay`.
fn known(action: &str) -> Result<String> {
    let a = action.replace('-', "_");
    if HOTKEY_ACTIONS.iter().any(|(k, _)| *k == a) {
        return Ok(a);
    }
    let all: Vec<&str> = HOTKEY_ACTIONS.iter().map(|(a, _)| *a).collect();
    bail!(tr_with("hotkey.unknown", &[("action", action), ("list", &all.join(", "))]))
}

pub fn run(cmd: HotkeysCmd, dirs: &AppDirs) -> Result<()> {
    let mut client = Client::new(dirs.clone());
    let request = match cmd {
        HotkeysCmd::Dispatch { action, fallback } => return dispatch(&known(&action)?, &fallback, dirs),
        HotkeysCmd::Status { json: true } => {
            println!("{}", serde_json::to_string_pretty(&client.status()?.hotkeys)?);
            return Ok(());
        }
        HotkeysCmd::Status { json: false } => {
            print!("{}", status(&client.status()?));
            return Ok(());
        }
        HotkeysCmd::Diagnose => {
            let s = client.status()?;
            println!("RustClipper {} ({})", s.version, rustclipper_core::commit());
            print!("{}", describe_report(&s.hotkeys));
            for (a, o) in &s.hotkey_outcomes {
                println!("{a}: {:?} {}", o.ok, o.text);
            }
            return Ok(());
        }
        HotkeysCmd::Conflicts => {
            let s = client.status()?;
            for (a, s) in s.hotkeys.shortcuts.iter().filter(|(_, s)| s.slot == Slot::Conflict) {
                let owner = s.owner.as_ref().map(|o| format!("{} ({})", o.app, o.name));
                println!("{a}\t{}\t{}", s.requested, owner.unwrap_or_default());
            }
            return Ok(());
        }
        HotkeysCmd::Test { action } => return test(&known(&action)?, &mut client),
        HotkeysCmd::Reconnect => HotkeyRequest::Reconnect,
        HotkeysCmd::Prioritize { action } => HotkeyRequest::Redirect(known(&action)?),
        HotkeysCmd::Restore { action } => HotkeyRequest::Restore(known(&action)?),
    };
    client.call(&Command::Hotkeys(request))?;
    Ok(())
}

fn status(s: &Status) -> String {
    let r = &s.hotkeys;
    let mut out = format!("{} | {} | {}\n", r.desktop, r.backend.label(), tr_dyn(r.service.key()));
    for (a, s) in r.shortcuts.iter().filter(|(_, s)| s.slot != Slot::Off) {
        let owner = s.owner.as_ref().map(|o| format!("  [{}: {}]", o.app, o.name)).unwrap_or_default();
        let combo = if s.assigned.is_empty() { &s.requested } else { &s.assigned };
        out += &format!("{a:<20} {combo:<20} {}{owner}\n", tr_dyn(s.slot.key()));
    }
    out
}

fn test(action: &str, client: &mut Client) -> Result<()> {
    client.call(&Command::Hotkeys(HotkeyRequest::Test(Some(action.into()))))?;
    let combo = client.status()?.hotkeys.shortcuts.get(action).map(|s| s.requested.clone());
    println!("{} {}", tr("hotkey.press"), combo.unwrap_or_default());
    let limit = Instant::now() + Duration::from_secs(20);
    while Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(100));
        let t = client.status()?.hotkeys.test;
        if let Some(ms) = t.filter(|t| t.action == action).and_then(|t| t.received_ms) {
            client.call(&Command::Hotkeys(HotkeyRequest::Test(None)))?;
            println!("{}", tr_with("hotkey.test_ok", &[("ms", &ms.to_string())]));
            return Ok(());
        }
    }
    bail!(tr("hotkey.test_none"))
}

fn dispatch(action: &str, fallback: &[String], dirs: &AppDirs) -> Result<()> {
    if std::env::var_os(GUARD).is_some() {
        bail!("o despachante foi chamado por ele mesmo");
    }
    let known_owner = cfg!(target_os = "linux") && original_exists(dirs, action);
    if Client::new(dirs.clone()).dispatch(action, known_owner || !fallback.is_empty()) {
        return Ok(());
    }
    if let [program, args @ ..] = fallback {
        // Argumentos separados: nenhum shell interpreta o texto.
        std::process::Command::new(program).args(args).env(GUARD, "1").spawn()?;
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if known_owner {
        return rustclipper_platform::hotkeys::redirect::run_original(&dirs.state, action);
    }
    bail!(tr("hotkey.not_running"))
}

#[cfg(target_os = "linux")]
fn original_exists(dirs: &AppDirs, action: &str) -> bool {
    use rustclipper_platform::hotkeys::redirect::Memory;
    Memory::load(&dirs.state).redirects.contains_key(action)
}
#[cfg(not(target_os = "linux"))]
fn original_exists(_: &AppDirs, _: &str) -> bool {
    false
}
