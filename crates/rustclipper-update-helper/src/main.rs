//! Executável auxiliar: troca os arquivos do RustClipper com ele fechado.
//!
//! Só existe enquanto uma atualização é aplicada. Não usa GStreamer, para
//! funcionar mesmo com as bibliotecas do programa sendo trocadas.
#![cfg_attr(windows, windows_subsystem = "windows")]

use rustclipper_core::dirs::AppDirs;
use rustclipper_core::{i18n, settings};
use rustclipper_updater as updater;
use std::process::ExitCode;

fn log_to(dirs: &AppDirs) {
    let path = dirs.logs().join("atualizacao.log");
    let _ = std::fs::create_dir_all(dirs.logs());
    // Uma atualização escreve poucas linhas; basta não crescer para sempre.
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000);
    if let Ok(f) = std::fs::File::options().create(true).append(!big).write(true).truncate(big).open(path) {
        tracing_subscriber::fmt().with_ansi(false).with_writer(std::sync::Mutex::new(f)).init();
    }
}

fn apply(id: &str) -> Result<(), String> {
    let dirs = AppDirs::current().map_err(|e| format!("{e:#}"))?;
    log_to(&dirs);
    i18n::set_language(settings::load(&dirs.settings_file()).settings.interface.language);
    match updater::apply::run(&dirs, id) {
        Ok(o) => {
            tracing::info!("resultado: {o:?}");
            Ok(())
        }
        Err(e) => {
            tracing::error!("{e}");
            Err(e.to_string())
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let words: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
    let r = match words.iter().map(|w| w.as_ref()).collect::<Vec<_>>().as_slice() {
        ["apply", id] => apply(id),
        #[cfg(unix)]
        ["install-package", _] => {
            updater::package::install_as_root(std::path::Path::new(&args[1])).map_err(|e| e.to_string())
        }
        ["--version"] => {
            println!("rustclipper-update-helper {}", updater::installed_version());
            Ok(())
        }
        _ => Err("uso interno do RustClipper".into()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
