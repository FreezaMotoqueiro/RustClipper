//! Registro de uma instalação em andamento, gravado a cada passo para que
//! uma queda no meio possa ser entendida depois.

use crate::installation::Installation;
use anyhow::{Context, Result, bail};
use rustclipper_core::dirs::AppDirs;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FILE: &str = "transaction.json";
const HEALTH: &str = "health.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    Prepared,
    WaitingForExit,
    BackingUp,
    Replacing,
    Validating,
    RollingBack,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Completed,
    /// Nada foi trocado, ou não havia como desfazer.
    Failed,
    RolledBack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transaction {
    pub id: String,
    pub from: Version,
    pub to: Version,
    pub installation: Installation,
    /// O gerenciador de pacotes já instalou; falta reiniciar e conferir.
    pub installed: bool,
    /// Abrir o programa de novo depois.
    pub restart: bool,
    pub gui: bool,
    /// Replay a religar na versão nova.
    pub replay: bool,
    pub started: i64,
    pub stage: Stage,
    pub outcome: Option<Outcome>,
    pub error: Option<String>,
}

impl Transaction {
    pub fn new(to: Version, installation: Installation) -> Self {
        Self {
            id: format!("{:016x}", fastrand::u64(..)),
            from: crate::installed_version(),
            to,
            installation,
            installed: false,
            restart: true,
            gui: false,
            replay: false,
            started: crate::now(),
            stage: Stage::Prepared,
            outcome: None,
            error: None,
        }
    }

    pub fn load(dirs: &AppDirs) -> Option<Self> {
        crate::load_json(&crate::work_dir(dirs).join(FILE))
    }

    pub fn save(&self, dirs: &AppDirs) -> Result<()> {
        crate::private_dir(&crate::work_dir(dirs))?;
        crate::save_json(&crate::work_dir(dirs).join(FILE), self)
    }

    pub fn remove(dirs: &AppDirs) {
        for f in [FILE, HEALTH] {
            let _ = std::fs::remove_file(crate::work_dir(dirs).join(f));
        }
    }

    pub fn enter(&mut self, dirs: &AppDirs, stage: Stage) -> Result<()> {
        tracing::info!(id = self.id, ?stage, "atualização");
        self.stage = stage;
        self.save(dirs)
    }

    pub fn finish(&mut self, dirs: &AppDirs, outcome: Outcome, error: Option<String>) -> Result<()> {
        self.outcome = Some(outcome);
        self.error = error;
        self.enter(dirs, Stage::Done)
    }
}

#[derive(Serialize, Deserialize)]
struct Health {
    transaction: String,
    version: Version,
    /// `true` quando quem confirma é o processo de captura já em uso.
    running: bool,
}

/// A versão nova confirma que abriu configurações, biblioteca e canal local.
pub fn confirm(dirs: &AppDirs, running: bool) -> Result<()> {
    let t = Transaction::load(dirs).context("nenhuma atualização em andamento")?;
    let version = crate::installed_version();
    if version != t.to {
        bail!("em execução {version}, esperada {}", t.to);
    }
    crate::save_json(&crate::work_dir(dirs).join(HEALTH), &Health { transaction: t.id, version, running })
}

pub(crate) fn healthy(dirs: &AppDirs, t: &Transaction, running: bool) -> bool {
    crate::load_json::<Health>(&crate::work_dir(dirs).join(HEALTH))
        .is_some_and(|h| h.transaction == t.id && h.version == t.to && h.running == running)
}

/// Travas do processo de captura e da interface. Quem as tem sabe que o
/// programa está fechado e impede que ele seja aberto.
pub struct Locks {
    _files: Vec<std::fs::File>,
}

impl Locks {
    pub fn acquire(dirs: &AppDirs, limit: Duration) -> Option<Self> {
        let end = Instant::now() + limit;
        let mut files = vec![];
        for name in ["daemon.lock", "interface.lock"] {
            let f = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(dirs.state.join(name))
                .ok()?;
            while f.try_lock().is_err() {
                if Instant::now() >= end {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            files.push(f);
        }
        Some(Self { _files: files })
    }
}

/// Cópias das configurações e da biblioteca, feitas com o programa fechado.
pub(crate) struct DataBackup {
    pub dir: PathBuf,
}

impl DataBackup {
    fn files(dirs: &AppDirs) -> [PathBuf; 4] {
        let db = dirs.database();
        let with = |suffix: &str| PathBuf::from(format!("{}{suffix}", db.display()));
        [dirs.settings_file(), db.clone(), with("-wal"), with("-shm")]
    }

    pub fn create(dirs: &AppDirs, dir: &Path) -> std::io::Result<Self> {
        crate::private_dir(dir)?;
        for f in Self::files(dirs) {
            if let Some(name) = f.file_name()
                && f.is_file()
            {
                std::fs::copy(&f, dir.join(name))?;
            }
        }
        Ok(Self { dir: dir.into() })
    }

    /// Volta ao estado da cópia, apagando o que a versão nova criou.
    pub fn restore(&self, dirs: &AppDirs) -> std::io::Result<()> {
        for f in Self::files(dirs) {
            let Some(saved) = f.file_name().map(|n| self.dir.join(n)) else { continue };
            if saved.is_file() {
                let tmp = f.with_extension("restaurando");
                std::fs::copy(&saved, &tmp)?;
                std::fs::rename(&tmp, &f)?;
            } else if f.is_file() {
                std::fs::remove_file(&f)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_returns_to_the_saved_state() {
        let d = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(d.path());
        dirs.create().unwrap();
        std::fs::write(dirs.settings_file(), "antes").unwrap();
        std::fs::write(dirs.database(), "banco 1").unwrap();
        let b = DataBackup::create(&dirs, &d.path().join("copia")).unwrap();
        std::fs::write(dirs.settings_file(), "depois").unwrap();
        std::fs::write(dirs.database(), "banco 2").unwrap();
        let wal = dirs.data.join("library.sqlite3-wal");
        std::fs::write(&wal, "novo").unwrap();
        b.restore(&dirs).unwrap();
        assert_eq!(std::fs::read(dirs.settings_file()).unwrap(), b"antes");
        assert_eq!(std::fs::read(dirs.database()).unwrap(), b"banco 1");
        assert!(!wal.exists(), "um -wal estranho corromperia o banco restaurado");
    }

    #[test]
    fn locks_block_a_second_holder() {
        let d = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(d.path());
        dirs.create().unwrap();
        let first = Locks::acquire(&dirs, Duration::ZERO).unwrap();
        assert!(Locks::acquire(&dirs, Duration::from_millis(150)).is_none());
        drop(first);
        assert!(Locks::acquire(&dirs, Duration::ZERO).is_some());
    }

    #[test]
    fn only_the_expected_version_confirms() {
        let d = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(d.path());
        assert!(confirm(&dirs, true).is_err());
        let mut t = Transaction::new(Version::new(99, 0, 0), Installation::default());
        t.save(&dirs).unwrap();
        assert!(confirm(&dirs, true).is_err());
        t.to = crate::installed_version();
        t.save(&dirs).unwrap();
        confirm(&dirs, false).unwrap();
        assert!(healthy(&dirs, &t, false) && !healthy(&dirs, &t, true));
        t.id = "outra".into();
        assert!(!healthy(&dirs, &t, false));
    }
}
