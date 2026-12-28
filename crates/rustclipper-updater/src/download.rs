//! Download em disco, com retomada, cancelamento e limite de velocidade.

use crate::error::{Error, Result};
use crate::http::{self, Http};
use crate::manifest::Artifact;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

const CHUNK: usize = 128 * 1024;
const ATTEMPTS: u32 = 5;
/// Folga além do arquivo, para o sistema não ficar sem espaço.
const MARGIN: u64 = 64 << 20;

/// Comandos dados ao download enquanto ele corre.
pub struct Control {
    pub cancel: AtomicBool,
    pub pause: AtomicBool,
    /// Limite em KiB/s; zero não limita.
    pub limit: AtomicU32,
    /// Sem dados por este tempo, a conexão é refeita.
    pub stall: Duration,
    /// Primeira espera entre tentativas; dobra a cada falha.
    pub retry: Duration,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            cancel: AtomicBool::new(false),
            pause: AtomicBool::new(false),
            limit: AtomicU32::new(0),
            stall: Duration::from_secs(30),
            retry: Duration::from_secs(2),
        }
    }
}

impl Control {
    fn check(&self) -> Result<()> {
        if self.cancel.load(Relaxed) { Err(Error::Cancelled) } else { Ok(()) }
    }
    fn sleep(&self, d: Duration) -> Result<()> {
        let end = Instant::now() + d;
        while Instant::now() < end {
            self.check()?;
            std::thread::sleep(Duration::from_millis(50).min(d));
        }
        self.check()
    }
}

/// Identifica a que arquivo a parte já baixada pertence.
#[derive(Serialize, Deserialize, PartialEq, Clone)]
struct Partial {
    url: String,
    sha256: String,
    size: u64,
    etag: Option<String>,
}

pub fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; CHUNK];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(hex(&h.finalize()));
        }
        h.update(&buf[..n]);
    }
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Confere tamanho e resumo do arquivo inteiro.
pub fn verify_file(path: &Path, a: &Artifact) -> Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(Error::Corrupt("não é um arquivo comum".into()));
    }
    if meta.len() != a.size_bytes {
        return Err(Error::Corrupt(format!("{} bytes em vez de {}", meta.len(), a.size_bytes)));
    }
    let hash = hash_file(path)?;
    if hash != a.sha256 {
        return Err(Error::Corrupt(format!("SHA-256 {hash}")));
    }
    Ok(())
}

pub fn need_space(dir: &Path, bytes: u64) -> Result<()> {
    let free = fs4::available_space(dir)?;
    if free < bytes { Err(Error::Space(bytes - free)) } else { Ok(()) }
}

fn regular(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// Baixa e confere o pacote em `dir`. `progress` recebe os bytes já gravados.
pub fn download(
    http: &Http,
    a: &Artifact,
    dir: &Path,
    control: &Control,
    progress: &(dyn Fn(u64) + Sync),
) -> Result<PathBuf> {
    crate::private_dir(dir)?;
    let done = dir.join(&a.filename);
    if regular(&done) && verify_file(&done, a).is_ok() {
        return Ok(done);
    }
    let part = dir.join(format!("{}.part", a.filename));
    let info = dir.join(format!("{}.part.json", a.filename));
    let mut known: Partial = crate::load_json(&info)
        .filter(|p: &Partial| p.url == a.url && p.sha256 == a.sha256 && p.size == a.size_bytes)
        .filter(|_| regular(&part))
        .unwrap_or_else(|| {
            let _ = std::fs::remove_file(&part);
            Partial { url: a.url.clone(), sha256: a.sha256.clone(), size: a.size_bytes, etag: None }
        });
    let mut failures = 0;
    loop {
        let have = std::fs::metadata(&part).map_or(0, |m| m.len());
        if have == a.size_bytes {
            break;
        }
        while control.pause.load(Relaxed) {
            control.sleep(Duration::from_millis(200))?;
        }
        need_space(dir, a.size_bytes.saturating_sub(have) + MARGIN)?;
        match transfer(http, a, &part, &info, &mut known, control, progress) {
            Ok(()) => {}
            Err(e) if e.transient() || matches!(e, Error::Http(416)) => {
                if matches!(e, Error::Http(416)) {
                    let _ = std::fs::remove_file(&part);
                }
                // Avançar zera a contagem: a internet instável ainda serve.
                failures =
                    if std::fs::metadata(&part).map_or(0, |m| m.len()) > have { 0 } else { failures + 1 };
                tracing::warn!("download interrompido ({failures}): {e}");
                if failures >= ATTEMPTS {
                    return Err(e);
                }
                control.sleep(control.retry * (1 << failures))?;
            }
            Err(e) => return Err(e),
        }
    }
    if let Err(e) = verify_file(&part, a) {
        // Uma parte adulterada não pode ser reaproveitada.
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_file(&info);
        return Err(e);
    }
    std::fs::rename(&part, &done)?;
    let _ = std::fs::remove_file(&info);
    Ok(done)
}

/// Uma conexão. Volta com `Ok` ao terminar ou ao ser pausada.
fn transfer(
    http: &Http,
    a: &Artifact,
    part: &Path,
    info: &Path,
    known: &mut Partial,
    control: &Control,
    progress: &(dyn Fn(u64) + Sync),
) -> Result<()> {
    let have = std::fs::metadata(part).map_or(0, |m| m.len());
    let range = format!("bytes={have}-");
    let mut headers = vec![];
    // Sem validador não há como saber se é o mesmo arquivo: recomeça.
    if have > 0
        && let Some(e) = &known.etag
    {
        headers.extend([("Range", range.as_str()), ("If-Range", e.as_str())]);
    }
    let r = http.open(&a.url, &headers, Duration::from_secs(12 * 3600))?;
    let resumed = r.status().as_u16() == 206;
    http::status(&r)?;
    let mut at = 0;
    if resumed {
        let expected = format!("bytes {have}-{}/{}", a.size_bytes - 1, a.size_bytes);
        if http::text(&r, "content-range").as_deref() != Some(expected.as_str()) {
            let _ = std::fs::remove_file(part);
            return Err(Error::Offline("intervalo inesperado".into()));
        }
        at = have;
    } else {
        if http::text(&r, "content-length").is_some_and(|l| l != a.size_bytes.to_string()) {
            return Err(Error::Corrupt("tamanho diferente do anunciado".into()));
        }
        // Validadores fracos não garantem bytes idênticos.
        known.etag = http::text(&r, "etag").filter(|e| e.starts_with('"'));
        crate::save_json(info, known)?;
    }
    let mut file = if resumed {
        OpenOptions::new().write(true).open(part)?
    } else {
        let _ = std::fs::remove_file(part);
        OpenOptions::new().write(true).create_new(true).open(part)?
    };
    file.seek(SeekFrom::Start(at))?;

    // A leitura fica em outra thread para uma conexão parada não impedir o
    // cancelamento.
    let (tx, rx) = crossbeam_channel::bounded::<std::io::Result<Vec<u8>>>(4);
    let mut body = r.into_body().into_reader();
    std::thread::Builder::new().name("download".into()).spawn(move || {
        loop {
            let mut buf = vec![0; CHUNK];
            let chunk = body.read(&mut buf).map(|n| {
                buf.truncate(n);
                buf
            });
            let last = !matches!(&chunk, Ok(b) if !b.is_empty());
            if tx.send(chunk).is_err() || last {
                return;
            }
        }
    })?;
    let mut window = (Instant::now(), 0u64);
    let mut idle = Instant::now();
    let result = loop {
        control.check()?;
        if control.pause.load(Relaxed) {
            break Ok(());
        }
        let chunk = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(c) => c,
            Err(_) if idle.elapsed() > control.stall => break Err(Error::Offline("conexão parada".into())),
            Err(_) => continue,
        };
        match chunk {
            Ok(b) if b.is_empty() && at == a.size_bytes => break Ok(()),
            Ok(b) if b.is_empty() => break Err(Error::Offline("conexão encerrada antes do fim".into())),
            Ok(b) => {
                at += b.len() as u64;
                if at > a.size_bytes {
                    let _ = std::fs::remove_file(part);
                    return Err(Error::TooLarge);
                }
                file.write_all(&b)?;
                progress(at);
                let limit = control.limit.load(Relaxed) as u64 * 1024;
                window.1 += b.len() as u64;
                if limit > 0 {
                    let due = Duration::from_secs_f64(window.1 as f64 / limit as f64);
                    control.sleep(due.saturating_sub(window.0.elapsed()).min(Duration::from_secs(2)))?;
                }
                if window.0.elapsed() > Duration::from_secs(5) {
                    window = (Instant::now(), 0);
                }
                idle = Instant::now();
            }
            Err(e) => break Err(Error::Offline(e.to_string())),
        }
    };
    file.sync_all()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lack_of_space_is_noticed_before_downloading() {
        let d = tempfile::tempdir().unwrap();
        assert!(need_space(d.path(), 1).is_ok());
        assert!(matches!(need_space(d.path(), u64::MAX), Err(Error::Space(n)) if n > 0));
    }
}
