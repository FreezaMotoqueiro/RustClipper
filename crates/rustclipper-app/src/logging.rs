//! Log em arquivo com rotação. Nunca recebe imagens, áudio, senhas nem tokens.

use anyhow::Result;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{EnvFilter, fmt};

const MAX_BYTES: u64 = 4_000_000;
const KEEP: u32 = 3;

struct Rotating {
    path: PathBuf,
    file: File,
    size: u64,
}

impl Rotating {
    fn open(path: PathBuf) -> std::io::Result<Self> {
        let file = File::options().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self { path, file, size })
    }

    fn numbered(&self, n: u32) -> PathBuf {
        self.path.with_extension(format!("{n}.log"))
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        for n in (1..KEEP).rev() {
            let _ = std::fs::rename(self.numbered(n), self.numbered(n + 1));
        }
        // No Windows não se renomeia um arquivo aberto por este processo:
        // copiar e truncar funciona nos dois sistemas.
        std::fs::copy(&self.path, self.numbered(1))?;
        self.file = File::create(&self.path)?;
        self.size = 0;
        Ok(())
    }
}

impl Write for Rotating {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.size > MAX_BYTES {
            self.rotate()?;
        }
        let n = self.file.write(buf)?;
        self.size += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// `name` separa os logs da captura e da interface, que são processos distintos.
pub fn init(dir: &Path, name: &str) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let file = Rotating::open(dir.join(format!("{name}.log")))?;
    let filter = EnvFilter::try_from_env("RUSTCLIPPER_LOG").unwrap_or_else(|_| {
        EnvFilter::new("info,zbus=warn,egui=warn,eframe=warn,winit=warn,sctk=warn,calloop=warn")
    });
    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_ansi(false).with_writer(Mutex::new(file)))
        .with(
            std::io::IsTerminal::is_terminal(&std::io::stderr())
                .then(|| fmt::layer().with_writer(std::io::stderr).with_target(false)),
        )
        .init();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        tracing::error!("falha interna: {p}");
        default(p);
    }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_keeps_a_bounded_number_of_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Rotating::open(dir.path().join("a.log")).unwrap();
        for i in 0..6u8 {
            r.size = MAX_BYTES + 1;
            r.write_all(&[b'0' + i]).unwrap();
        }
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["a.1.log", "a.2.log", "a.3.log", "a.log"]);
        assert_eq!(std::fs::read(dir.path().join("a.1.log")).unwrap(), b"4");
        assert_eq!(std::fs::read(dir.path().join("a.log")).unwrap(), b"5");
    }
}
