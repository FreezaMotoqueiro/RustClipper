//! Registro de gravações em andamento, para recuperá-las depois de uma queda.

use crate::protocol::Interrupted;
use anyhow::Result;
use rustclipper_core::settings::{Container, write_atomic};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub part: PathBuf,
    pub output: PathBuf,
    pub container: Container,
    pub game: String,
}

#[derive(Debug, Clone)]
pub struct Journal {
    dir: PathBuf,
}

impl Journal {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }
    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{}.json", rustclipper_core::naming::sanitize(id)))
    }
    pub fn begin(&self, e: &Entry) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.file(&e.id), &serde_json::to_vec_pretty(e)?)
    }
    pub fn finish(&self, id: &str) {
        let _ = std::fs::remove_file(self.file(id));
    }

    /// Entradas deixadas por uma execução anterior.
    pub fn interrupted(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = vec![];
        for f in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            if f.path().extension().is_none_or(|x| x != "json") {
                continue;
            }
            let Some(e) = std::fs::read(f.path()).ok().and_then(|t| serde_json::from_slice::<Entry>(&t).ok())
            else {
                continue;
            };
            let drive_present = e.part.parent().is_some_and(Path::is_dir);
            if e.part.exists() {
                out.push(e);
            } else if drive_present {
                // Nada foi gravado: limpa o registro e a reserva do nome.
                rustclipper_media::replay_save::remove_if_empty(&e.output);
                self.finish(&e.id);
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }
}

pub fn describe(e: &Entry) -> Interrupted {
    Interrupted {
        id: e.id.clone(),
        path: e.part.clone(),
        game: e.game.clone(),
        bytes: std::fs::metadata(&e.part).map_or(0, |m| m.len()),
    }
}
