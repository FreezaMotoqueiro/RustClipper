//! Conferência do pacote baixado e instalação pelo gerenciador do sistema.

use crate::error::{Error, Result};
use crate::installation::{Installation, Kind, SYSTEM_HELPER};
use crate::manifest::{self, Artifact, Expected, Manifest};
use crate::{download, signature};
use semver::Version;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Nome do pacote de cada tipo em uma publicação. O til do .deb e do .rpm
/// fica só dentro do pacote, porque o GitHub o troca ao receber o arquivo.
pub fn file_name(kind: Kind, v: &Version) -> String {
    match kind {
        Kind::Installer => format!("RustClipper-{v}-windows-x86_64-setup.exe"),
        Kind::Portable => format!("RustClipper-{v}-windows-x86_64-portable.zip"),
        Kind::Appimage => format!("RustClipper-{v}-linux-x86_64.AppImage"),
        Kind::Arch => {
            format!("rustclipper-{}-1-x86_64.pkg.tar.zst", v.to_string().replace('-', ""))
        }
        Kind::Deb => format!("rustclipper_{v}_amd64.deb"),
        Kind::Rpm => format!("rustclipper-{v}-1.x86_64.rpm"),
        k => format!("rustclipper-{v}-{}", k.id()),
    }
}

pub struct Verified {
    pub manifest: Manifest,
    pub artifact: Artifact,
    pub file: PathBuf,
}

/// Refaz todas as verificações a partir dos arquivos em `dir`: assinatura,
/// manifesto, plataforma, versão, tamanho e SHA-256.
pub fn verify(dir: &Path, web: &str, kind: Kind, installed: &Version) -> Result<Verified> {
    let bytes = read_small(&dir.join(manifest::FILE), manifest::MAX_BYTES)?;
    let sig = read_small(&dir.join(manifest::SIGNATURE), 4096)?;
    let sig = String::from_utf8(sig).map_err(|e| Error::Signature(e.to_string()))?;
    let expected = Expected { repository: crate::repository(), tag: None, web };
    let m = manifest::read(&bytes, &sig, &signature::trusted_keys(), &expected)?;
    let artifact = suitable(&m, kind, installed)?.clone();
    let file = dir.join(&artifact.filename);
    download::verify_file(&file, &artifact)?;
    check_format(&file, kind)?;
    Ok(Verified { manifest: m, artifact, file })
}

/// Pacote do manifesto que serve para esta instalação.
pub fn suitable<'a>(m: &'a Manifest, kind: Kind, installed: &Version) -> Result<&'a Artifact> {
    if m.version <= *installed {
        return Err(Error::ManifestInvalid(format!("{} não é mais nova que {installed}", m.version)));
    }
    if m.minimum_updater_version > *installed {
        return Err(Error::TooOld(m.minimum_updater_version.clone()));
    }
    m.select(std::env::consts::OS, std::env::consts::ARCH, kind.id())
        .ok_or_else(|| Error::NoPackage(format!("{} {}", kind.label(), std::env::consts::ARCH)))
}

fn read_small(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut v = vec![];
    std::fs::File::open(path)?.take(limit + 1).read_to_end(&mut v)?;
    if v.len() as u64 > limit { Err(Error::TooLarge) } else { Ok(v) }
}

/// Os primeiros bytes precisam combinar com o tipo de pacote.
fn check_format(file: &Path, kind: Kind) -> Result<()> {
    let head = {
        let mut v = vec![];
        std::fs::File::open(file)?.take(64).read_to_end(&mut v)?;
        v
    };
    let ok = match kind {
        Kind::Installer => head.starts_with(b"MZ"),
        Kind::Portable => head.starts_with(b"PK\x03\x04"),
        // ELF de 64 bits para x86-64 (62) ou ARM64 (183).
        Kind::Appimage => {
            let machine = if cfg!(target_arch = "aarch64") { 183 } else { 62 };
            head.starts_with(b"\x7fELF\x02\x01") && head.get(18) == Some(&machine)
        }
        Kind::Arch => head.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]),
        Kind::Deb => head.starts_with(b"!<arch>\n"),
        Kind::Rpm => head.starts_with(&[0xed, 0xab, 0xee, 0xdb]),
        _ => false,
    };
    if ok { Ok(()) } else { Err(Error::Corrupt("formato ou arquitetura inesperada".into())) }
}

/// Pede a instalação pela autenticação do sistema. Bloqueia até a resposta.
pub fn install_with_authorization(dir: &Path) -> Result<()> {
    let out = Command::new("/usr/bin/pkexec")
        .arg("--disable-internal-agent")
        .arg(SYSTEM_HELPER)
        .arg("install-package")
        .arg(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::Manager(format!("pkexec: {e}")))?;
    match out.status.code() {
        Some(0) => Ok(()),
        // 126: o usuário fechou o diálogo; 127: não autorizado.
        Some(126 | 127) => Err(Error::NotAuthorized),
        _ => {
            let e = String::from_utf8_lossy(&out.stderr);
            tracing::error!("instalação do pacote: {e}");
            Err(Error::Manager(e.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("?").trim().into()))
        }
    }
}

/// Parte executada como administrador, a partir do executável do sistema.
///
/// Quem pediu é um usuário comum que pode trocar os arquivos a qualquer
/// momento. Por isso tudo é copiado para uma pasta só do root e verificado
/// nessa cópia, que é a entregue ao gerenciador.
#[cfg(unix)]
pub fn install_as_root(dir: &Path) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    // SAFETY: geteuid não tem pré-condições.
    if unsafe { libc::geteuid() } != 0 {
        return Err(Error::NotAuthorized);
    }
    let installed = Installation::detect_system()
        .ok_or_else(|| Error::Manager("esta instalação não pertence ao gerenciador de pacotes".into()))?;
    let safe = tempfile::Builder::new().prefix("rustclipper-").tempdir_in("/var/tmp")?;
    let copy = |name: &str, limit: u64| -> Result<PathBuf> {
        let from = std::fs::OpenOptions::new()
            .read(true)
            // Não segue links e não bloqueia em um pipe.
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join(name))?;
        if !from.metadata()?.is_file() {
            return Err(Error::Corrupt(name.into()));
        }
        let to = safe.path().join(name);
        let mut out = std::fs::File::create_new(&to)?;
        if std::io::copy(&mut from.take(limit + 1), &mut out)? > limit {
            return Err(Error::TooLarge);
        }
        out.sync_all()?;
        Ok(to)
    };
    let bytes = read_small(&copy(manifest::FILE, manifest::MAX_BYTES)?, manifest::MAX_BYTES)?;
    copy(manifest::SIGNATURE, 4096)?;
    // Só para saber que arquivo copiar; `verify` confere tudo em seguida.
    let name = serde_json::from_slice::<Manifest>(&bytes)
        .ok()
        .and_then(|m| {
            Some(m.select(std::env::consts::OS, std::env::consts::ARCH, installed.format.id())?.clone())
        })
        .filter(|a| manifest::safe_name(&a.filename))
        .ok_or_else(|| Error::NoPackage(installed.format.label()))?;
    copy(&name.filename, name.size_bytes.min(manifest::MAX_PACKAGE))?;
    let v =
        verify(safe.path(), &crate::http::Endpoints::current().web, installed.format, &installed.version)?;
    // O apt lê o pacote com um usuário próprio.
    std::fs::set_permissions(safe.path(), std::fs::Permissions::from_mode(0o755))?;
    std::fs::set_permissions(&v.file, std::fs::Permissions::from_mode(0o644))?;

    let (program, args): (_, &[&str]) = match installed.format {
        // Sem -y: atualizar só parte do sistema não é suportado pelo Arch.
        Kind::Arch => ("/usr/bin/pacman", &["-U", "--noconfirm"]),
        Kind::Deb => ("/usr/bin/apt-get", &["install", "-y", "--no-remove"]),
        Kind::Rpm => ("/usr/bin/dnf", &["install", "-y"]),
        _ => return Err(Error::NoPackage(installed.format.label())),
    };
    let status = Command::new(program)
        .args(args)
        .arg(&v.file)
        .env_clear()
        .env("PATH", "/usr/bin:/usr/sbin:/bin:/sbin")
        .env("LC_ALL", "C.UTF-8")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(Error::Manager(format!("{program}: {status}")));
    }
    match Installation::detect_system() {
        Some(m) if m.version == v.manifest.version => Ok(()),
        _ => Err(Error::Manager("a versão instalada não mudou".into())),
    }
}

impl Installation {
    /// Marca do pacote do sistema, confirmada pelo gerenciador.
    #[cfg(unix)]
    fn detect_system() -> Option<crate::installation::Marker> {
        let marker = crate::installation::Marker::read(Path::new(crate::installation::SYSTEM_MARKER))?;
        let kind = Self::system().kind;
        (kind.is_package() && kind == marker.format).then_some(marker)
    }
}
