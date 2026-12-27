//! Grava um trecho do buffer de replay em um arquivo validado.

use crate::info::{MediaInfo, validate};
use crate::mux::{MuxWriter, move_file};
use anyhow::{Context, Result, anyhow};
use rustclipper_core::packet::Packet;
use rustclipper_core::replay::Clip;
use rustclipper_core::settings::Container;
use std::path::{Path, PathBuf};

pub fn partial_path(out: &Path) -> PathBuf {
    let ext = out.extension().unwrap_or_default().to_string_lossy();
    out.with_extension(format!("rcpart.{ext}"))
}

pub fn write_clip(clip: &Clip, container: Container, path: &Path) -> Result<()> {
    let w = MuxWriter::new(path, container, &clip.info)?;
    clip.for_each::<WriteError>(|p: Packet| w.write(&p).map_err(WriteError))
        .map_err(|e| e.0)?;
    w.finish(path)
}

struct WriteError(anyhow::Error);
impl From<std::io::Error> for WriteError {
    fn from(e: std::io::Error) -> Self {
        Self(anyhow!(e).context("lendo o buffer de replay"))
    }
}

/// Salva em `out` (já reservado). Só substitui o arquivo reservado depois que
/// a saída passar na validação; em caso de erro nada incompleto sobra.
pub fn save(clip: &Clip, container: Container, out: &Path) -> Result<MediaInfo> {
    let tmp = partial_path(out);
    let result = write_clip(clip, container, &tmp).and_then(|()| {
        let info = validate(&tmp).context("o replay gerado não passou na validação")?;
        move_file(&tmp, out)?;
        Ok(info)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
        remove_if_empty(out);
    }
    result
}

/// Remove uma reserva de nome que nunca recebeu conteúdo.
pub fn remove_if_empty(path: &Path) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        let _ = std::fs::remove_file(path);
    }
}
