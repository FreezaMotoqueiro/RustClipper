//! Como esta cópia do RustClipper foi instalada.
//!
//! Cada pacote traz um `distribution.json`. Nos pacotes do sistema, o
//! gerenciador ainda precisa confirmar que o executável é dele.

use crate::error::{Error, Result};
use rustclipper_core::i18n::{tr, tr_with};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const MARKER: &str = "distribution.json";
pub(crate) const SYSTEM_MARKER: &str = "/usr/share/rustclipper/distribution.json";
pub const SYSTEM_PROGRAM: &str = "/usr/bin/rustclipper";
pub const SYSTEM_HELPER: &str = "/usr/lib/rustclipper/rustclipper-update-helper";
pub const HELPER: &str = if cfg!(windows) { "RustClipperUpdater.exe" } else { "rustclipper-update-helper" };

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Installer,
    Portable,
    Appimage,
    Arch,
    Deb,
    Rpm,
    Aur,
    Flatpak,
    /// Sistema de arquivos imutável (rpm-ostree).
    Immutable,
    #[default]
    Unknown,
}

impl Kind {
    /// Nome usado no manifesto.
    pub fn id(self) -> &'static str {
        match self {
            Self::Installer => "installer",
            Self::Portable => "portable",
            Self::Appimage => "appimage",
            Self::Arch => "arch",
            Self::Deb => "deb",
            Self::Rpm => "rpm",
            Self::Aur => "aur",
            Self::Flatpak => "flatpak",
            Self::Immutable => "immutable",
            Self::Unknown => "unknown",
        }
    }
    pub fn label(self) -> String {
        rustclipper_core::i18n::tr_dyn(&format!("update.kind.{}", self.id()))
    }
    /// Instalado pelo gerenciador de pacotes, que pede a senha do usuário.
    pub fn is_package(self) -> bool {
        matches!(self, Self::Arch | Self::Deb | Self::Rpm)
    }
    /// O RustClipper sabe instalar a atualização deste tipo?
    pub fn supported(self) -> bool {
        self.is_package() || matches!(self, Self::Installer | Self::Portable | Self::Appimage)
    }
}

/// Conteúdo de `distribution.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Marker {
    pub schema: u32,
    pub format: Kind,
    pub version: Version,
    /// Itens que pertencem ao programa na pasta de instalação.
    #[serde(default)]
    pub files: Vec<String>,
}

impl Marker {
    pub fn read(path: &Path) -> Option<Self> {
        crate::load_json::<Self>(path).filter(|m| m.schema == 1)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Installation {
    pub kind: Kind,
    /// Pasta do programa no Windows, arquivo no AppImage, executável no resto.
    pub root: PathBuf,
}

/// O que a detecção observa; separado para poder ser testado.
struct Clues {
    exe: PathBuf,
    appimage: Option<PathBuf>,
    appdir: Option<PathBuf>,
    flatpak: bool,
    ostree: bool,
    system_marker: PathBuf,
}

impl Installation {
    pub fn detect() -> Self {
        Self::of(rustclipper_core::process::current_exe().unwrap_or_default())
    }

    /// A instalação do gerenciador de pacotes, seja quem for que pergunta.
    #[cfg(unix)]
    pub(crate) fn system() -> Self {
        Self::of(SYSTEM_PROGRAM.into())
    }

    fn of(exe: PathBuf) -> Self {
        let c = Clues {
            exe,
            appimage: std::env::var_os("APPIMAGE").map(PathBuf::from),
            appdir: std::env::var_os("APPDIR").map(PathBuf::from),
            flatpak: cfg!(unix) && Path::new("/.flatpak-info").exists(),
            ostree: cfg!(unix) && Path::new("/run/ostree-booted").exists(),
            system_marker: SYSTEM_MARKER.into(),
        };
        Self::from_clues(&c, &owner)
    }

    fn from_clues(c: &Clues, owner: &dyn Fn(Kind, &Path) -> Option<String>) -> Self {
        let at = |kind, root: &Path| Self { kind, root: root.into() };
        if c.flatpak {
            return at(Kind::Flatpak, &c.exe);
        }
        let dir = c.exe.parent().unwrap_or(Path::new(""));
        // As variáveis podem ter sido herdadas de outro AppImage.
        if let (Some(image), Some(root)) = (&c.appimage, &c.appdir)
            && c.exe.starts_with(root)
            && Marker::read(&root.join("usr/share/rustclipper").join(MARKER))
                .is_some_and(|m| m.format == Kind::Appimage)
        {
            return at(Kind::Appimage, image);
        }
        if let Some(m) = Marker::read(&dir.join(MARKER))
            && matches!(m.format, Kind::Installer | Kind::Portable)
        {
            return at(m.format, dir);
        }
        if c.exe == Path::new(SYSTEM_PROGRAM)
            && let Some(m) = Marker::read(&c.system_marker)
        {
            let name = owner(m.format, &c.exe);
            let kind = match (m.format, name.as_deref()) {
                (Kind::Arch, Some("rustclipper")) => Kind::Arch,
                (Kind::Arch, Some(_)) | (Kind::Aur, _) => Kind::Aur,
                (Kind::Rpm, Some("rustclipper")) if c.ostree => Kind::Immutable,
                (k @ (Kind::Deb | Kind::Rpm), Some("rustclipper")) => k,
                _ => Kind::Unknown,
            };
            return at(kind, &c.exe);
        }
        at(Kind::Unknown, &c.exe)
    }

    /// Executável que abre o programa.
    pub fn program(&self) -> PathBuf {
        match self.kind {
            Kind::Installer | Kind::Portable => {
                self.root.join(if cfg!(windows) { "RustClipper.exe" } else { "rustclipper" })
            }
            _ => self.root.clone(),
        }
    }

    /// Executável auxiliar que acompanha esta instalação.
    pub fn helper(&self) -> Option<PathBuf> {
        let p = match self.kind {
            Kind::Installer | Kind::Portable => self.root.join(HELPER),
            Kind::Appimage => {
                PathBuf::from(std::env::var_os("APPDIR")?).join("usr/lib/rustclipper").join(HELPER)
            }
            k if k.is_package() => SYSTEM_HELPER.into(),
            _ => return None,
        };
        p.is_file().then_some(p)
    }

    /// Versão presente no disco, que pode já ser diferente da em execução.
    pub fn version_on_disk(&self) -> Option<Version> {
        let marker = match self.kind {
            Kind::Installer | Kind::Portable => self.root.join(MARKER),
            k if k.is_package() => SYSTEM_MARKER.into(),
            _ => return None,
        };
        Marker::read(&marker).map(|m| m.version)
    }

    /// O usuário consegue trocar os arquivos sem outra permissão?
    pub fn check_writable(&self) -> Result<()> {
        let dir = match self.kind {
            Kind::Installer | Kind::Portable => self.root.as_path(),
            Kind::Appimage => {
                let m = std::fs::symlink_metadata(std::fs::canonicalize(&self.root)?)?;
                if !m.is_file() || !owned(&m) {
                    return Err(Error::Permission(self.root.display().to_string()));
                }
                self.root.parent().unwrap_or(Path::new("."))
            }
            _ => return Ok(()),
        };
        tempfile::Builder::new()
            .prefix(".rustclipper-")
            .tempfile_in(dir)
            .map(drop)
            .map_err(|_| Error::Permission(dir.display().to_string()))
    }

    /// Orientação para quem atualiza fora do RustClipper.
    pub fn advice(&self) -> &'static str {
        match self.kind {
            Kind::Flatpak => tr("update.advice.flatpak"),
            Kind::Aur => tr("update.advice.aur"),
            Kind::Immutable => tr("update.advice.immutable"),
            Kind::Unknown => tr("update.advice.unknown"),
            k if k.is_package() => tr("update.advice.package"),
            _ => "",
        }
    }

    /// Comando equivalente, para o terminal.
    pub fn manual(&self, package: &Path) -> Option<String> {
        let p = package.display();
        match self.kind {
            Kind::Arch => Some(format!("sudo pacman -U '{p}'")),
            Kind::Deb => Some(format!("sudo apt install '{p}'")),
            Kind::Rpm => Some(format!("sudo dnf install '{p}'")),
            Kind::Flatpak => Some(format!("flatpak update {}", rustclipper_core::APP_ID)),
            _ => None,
        }
    }

    /// Como voltar para `version` depois de um pacote que não funcionou. O
    /// gerenciador não guarda pacotes instalados a partir de um arquivo.
    pub fn recovery(&self, version: &Version) -> String {
        let file = crate::package::file_name(self.kind, version);
        let command = match self.kind {
            Kind::Arch => format!("sudo pacman -U ./{file}"),
            Kind::Deb => format!("sudo apt install --allow-downgrades ./{file}"),
            _ => format!("sudo dnf downgrade ./{file}"),
        };
        let page = format!("{}/releases/tag/v{version}", crate::REPOSITORY_URL);
        tr_with("update.recovery", &[("page", &page), ("command", &command)])
    }
}

#[cfg(unix)]
fn owned(m: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid não tem pré-condições.
    m.uid() == unsafe { libc::geteuid() }
}
#[cfg(not(unix))]
fn owned(_: &std::fs::Metadata) -> bool {
    true
}

/// Pacote que contém o arquivo, segundo o gerenciador.
fn owner(kind: Kind, file: &Path) -> Option<String> {
    let (program, args): (_, &[&str]) = match kind {
        Kind::Arch | Kind::Aur => ("/usr/bin/pacman", &["-Qqo"]),
        Kind::Deb => ("/usr/bin/dpkg-query", &["-S"]),
        Kind::Rpm => ("/usr/bin/rpm", &["-qf", "--queryformat", "%{NAME}"]),
        _ => return None,
    };
    let out = Command::new(program)
        .args(args)
        .arg(file)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout);
    Some(text.lines().next()?.split(':').next()?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clues(root: &Path) -> Clues {
        Clues {
            exe: root.join("rustclipper"),
            appimage: None,
            appdir: None,
            flatpak: false,
            ostree: false,
            system_marker: root.join("system.json"),
        }
    }
    fn mark(path: &Path, format: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!(r#"{{"schema":1,"format":"{format}","version":"1.0.0"}}"#)).unwrap();
    }
    fn kind(c: &Clues, owner: Option<&str>) -> Kind {
        Installation::from_clues(c, &|_, _| owner.map(String::from)).kind
    }

    #[test]
    fn installation_method_is_recognized() {
        let d = tempfile::tempdir().unwrap();
        let mut c = clues(d.path());
        assert_eq!(kind(&c, None), Kind::Unknown);
        for (f, k) in [("installer", Kind::Installer), ("portable", Kind::Portable)] {
            mark(&d.path().join(MARKER), f);
            assert_eq!(kind(&c, None), k);
        }
        std::fs::remove_file(d.path().join(MARKER)).unwrap();

        c.exe = SYSTEM_PROGRAM.into();
        for (f, name, k) in [
            ("arch", Some("rustclipper"), Kind::Arch),
            ("arch", Some("rustclipper-git"), Kind::Aur),
            ("aur", Some("rustclipper"), Kind::Aur),
            ("deb", Some("rustclipper"), Kind::Deb),
            ("rpm", Some("rustclipper"), Kind::Rpm),
            // Arquivo copiado à mão por cima: o gerenciador não o reconhece.
            ("deb", None, Kind::Unknown),
            ("portable", Some("rustclipper"), Kind::Unknown),
        ] {
            mark(&c.system_marker, f);
            assert_eq!(kind(&c, name), k, "{f} {name:?}");
        }
        c.ostree = true;
        mark(&c.system_marker, "rpm");
        assert_eq!(kind(&c, Some("rustclipper")), Kind::Immutable);
        c.flatpak = true;
        assert_eq!(kind(&c, None), Kind::Flatpak);
    }

    #[test]
    fn inherited_appimage_variables_are_not_trusted() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path().join("mnt");
        mark(&app.join("usr/share/rustclipper").join(MARKER), "appimage");
        let mut c = clues(d.path());
        c.appimage = Some(d.path().join("Outro.AppImage"));
        c.appdir = Some(app.clone());
        assert_eq!(kind(&c, None), Kind::Unknown);
        c.exe = app.join("usr/bin/rustclipper");
        let i = Installation::from_clues(&c, &|_, _| None);
        assert_eq!((i.kind, i.root), (Kind::Appimage, d.path().join("Outro.AppImage")));
    }

    #[test]
    #[cfg(unix)]
    fn read_only_places_are_noticed() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: geteuid não tem pré-condições.
        if unsafe { libc::geteuid() } == 0 {
            return; // root escreve em qualquer lugar
        }
        let d = tempfile::tempdir().unwrap();
        std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
        let i = Installation { kind: Kind::Portable, root: d.path().into() };
        assert!(matches!(i.check_writable(), Err(Error::Permission(_))));
    }
}
