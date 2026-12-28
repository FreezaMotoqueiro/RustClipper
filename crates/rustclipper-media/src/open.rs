//! Abertura de um vídeo para edição, com a causa exata de cada falha.

use crate::info::{self, MediaInfo};
use crate::player::{Notify, Player};
use gst::glib;
use std::fmt;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// Não existe mais: apagado, movido ou renomeado por fora.
    Missing,
    Denied,
    /// Ainda está sendo escrito pelo RustClipper.
    Finalizing,
    /// Não é um vídeo, ou é de um formato sem suporte.
    Unsupported,
    /// O vídeo parece bom, mas falta ou falhou o decodificador.
    Decoder,
    Metadata,
    Corrupt,
}

impl Problem {
    /// Sufixo da chave de tradução.
    pub fn key(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Denied => "denied",
            Self::Finalizing => "finalizing",
            Self::Unsupported => "unsupported",
            Self::Decoder => "decoder",
            Self::Metadata => "metadata",
            Self::Corrupt => "corrupt",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Failure {
    pub problem: Problem,
    /// Detalhe técnico, para o log.
    pub detail: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}: {}", self.problem, self.detail)
    }
}
impl std::error::Error for Failure {}

fn fail(problem: Problem, detail: impl fmt::Display) -> Failure {
    Failure { problem, detail: detail.to_string() }
}

/// O arquivo existe, pode ser lido e já terminou de ser escrito.
pub fn check(path: &Path) -> Result<(), Failure> {
    let partial = path.file_name().is_some_and(|n| n.to_string_lossy().contains(".rcpart."));
    let size = std::fs::metadata(path).and_then(|m| {
        // Só abrir de verdade revela a falta de permissão de leitura.
        std::fs::File::open(path).map(|_| m)
    });
    match size {
        Ok(m) if m.is_dir() => Err(fail(Problem::Unsupported, "é uma pasta")),
        Ok(_) if partial => Err(fail(Problem::Finalizing, "arquivo intermediário")),
        // O nome é reservado com um arquivo vazio enquanto o vídeo é escrito.
        Ok(m) if m.len() == 0 => Err(fail(Problem::Finalizing, "arquivo vazio")),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Err(fail(Problem::Denied, e)),
        Err(e) => Err(fail(Problem::Missing, e)),
    }
}

fn classify(e: &glib::Error) -> Problem {
    use gst::StreamError as S;
    if e.matches(gst::CoreError::MissingPlugin) || e.matches(S::CodecNotFound) {
        Problem::Decoder
    } else if e.matches(S::TypeNotFound) || e.matches(S::WrongType) {
        Problem::Unsupported
    } else if e.matches(S::Demux) || e.matches(S::Decode) || e.matches(S::Failed) {
        Problem::Corrupt
    } else if e.matches(gst::ResourceError::NotFound) {
        Problem::Missing
    } else if e.matches(gst::ResourceError::NotAuthorized) {
        Problem::Denied
    } else {
        Problem::Decoder
    }
}

/// Lê os metadados de um vídeo que pode ser editado.
pub fn inspect(path: &Path) -> Result<MediaInfo, Failure> {
    check(path)?;
    let i = info::read(path).map_err(|e| {
        let p = e.downcast_ref::<glib::Error>().map_or(Problem::Metadata, classify);
        fail(p, format!("{e:#}"))
    })?;
    if i.width == 0 || i.height == 0 {
        return Err(fail(Problem::Unsupported, "sem faixa de vídeo"));
    }
    if i.duration <= 0 {
        return Err(fail(Problem::Metadata, "sem duração"));
    }
    Ok(i)
}

/// Prepara o reprodutor já com o primeiro frame decodificado. Pode demorar:
/// não é para a thread de desenho.
pub fn player(
    path: &Path,
    max_size: (u32, u32),
    fps: f64,
    notify: Notify,
    limit: Duration,
) -> Result<Player, Failure> {
    let p =
        Player::open(path, max_size, fps, notify).map_err(|e| fail(Problem::Decoder, format!("{e:#}")))?;
    match p.wait_ready(limit) {
        Ok(()) => Ok(p),
        Err(Some(e)) => Err(fail(classify(&e.0), e.1)),
        Err(None) => Err(fail(Problem::Decoder, "o primeiro frame não chegou")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(p: &Path) -> Problem {
        inspect(p).unwrap_err().problem
    }

    #[test]
    fn each_failure_has_its_own_cause() {
        crate::init().unwrap();
        let d = tempfile::tempdir().unwrap();
        let file = |name: &str, data: &[u8]| {
            let p = d.path().join(name);
            std::fs::write(&p, data).unwrap();
            p
        };
        assert_eq!(problem(&d.path().join("não existe.mp4")), Problem::Missing);
        assert_eq!(problem(&file("a.mp4", b"")), Problem::Finalizing);
        assert_eq!(problem(&file("a.rcpart.mkv", b"abc")), Problem::Finalizing);
        assert_eq!(problem(d.path()), Problem::Unsupported);
        assert_eq!(problem(&file("texto.mp4", &b"texto comum\n".repeat(400))), Problem::Unsupported);
        // Um MP4 sem o índice final é o que sobra de uma gravação cortada.
        let mut cut = b"\0\0\0\x20ftypisom\0\0\x02\0isomiso2avc1mp41".to_vec();
        cut.extend([0, 0, 0x40, 0]);
        cut.extend(b"mdat");
        cut.extend([7u8; 9000]);
        assert!(matches!(problem(&file("cortado.mp4", &cut)), Problem::Corrupt | Problem::Unsupported));
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_file_is_denied() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.mp4");
        std::fs::write(&p, b"abc").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
        // O administrador lê qualquer arquivo.
        if std::fs::File::open(&p).is_err() {
            assert_eq!(check(&p).unwrap_err().problem, Problem::Denied);
        }
    }
}
