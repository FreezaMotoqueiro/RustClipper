//! Finalização de gravações: do MKV intermediário ao arquivo definitivo.

use crate::journal::{Entry, Journal};
use anyhow::{Context, Result};
use rustclipper_core::settings::Container;
use rustclipper_media::export::{Cancel, remux};
use rustclipper_media::info::{self, MediaInfo};
use rustclipper_media::mux::move_file;
use rustclipper_media::replay_save::remove_if_empty;
use std::path::PathBuf;

/// Converte o intermediário para o contêiner escolhido. O intermediário só é
/// apagado depois que a saída passa na validação; se algo falhar, ele é
/// mantido como um `.mkv` normal.
pub fn finalize(e: &Entry, journal: &Journal) -> Result<(PathBuf, MediaInfo)> {
    let result = if e.container == Container::Mkv {
        info::validate(&e.part).and_then(|i| {
            move_file(&e.part, &e.output)?;
            Ok((e.output.clone(), i))
        })
    } else {
        remux(&e.part, &e.output, e.container, &Cancel::default(), &|_| {})
            .map(|i| (e.output.clone(), i))
    };
    match result {
        Ok(ok) => {
            let _ = std::fs::remove_file(&e.part);
            journal.finish(&e.id);
            Ok(ok)
        }
        Err(err) => {
            tracing::error!("finalizando {}: {err:#}", e.output.display());
            remove_if_empty(&e.output);
            let info = info::validate(&e.part).with_context(|| format!("{err:#}"))?;
            let kept = e.output.with_extension("mkv");
            if kept.exists() {
                anyhow::bail!("{err:#}. O arquivo intermediário foi mantido em {}", e.part.display());
            }
            move_file(&e.part, &kept)?;
            journal.finish(&e.id);
            Ok((kept, info))
        }
    }
}

/// Recupera uma gravação interrompida reescrevendo o que for legível. O
/// arquivo original é preservado até o resultado ser validado.
pub fn recover(e: &Entry, journal: &Journal) -> Result<(PathBuf, MediaInfo)> {
    let out = if e.output.exists() && std::fs::metadata(&e.output)?.len() > 0 {
        e.output.with_extension(format!("recuperado.{}", e.container.ext()))
    } else {
        e.output.clone()
    };
    let i = remux(&e.part, &out, e.container, &Cancel::default(), &|_| {})
        .context("nenhum trecho reproduzível foi encontrado")?;
    std::fs::remove_file(&e.part)?;
    journal.finish(&e.id);
    Ok((out, i))
}
