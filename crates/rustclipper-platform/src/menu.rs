//! Entrada do AppImage no menu de aplicativos, só para o usuário e sem root.
//! Os outros formatos já criam a deles ao serem instalados.

use anyhow::{Context, Result, bail};
use rustclipper_core::APP_ID;
use rustclipper_core::settings::write_atomic;
use std::path::{Path, PathBuf};

const ENTRY: &str = include_str!("../../../packaging/linux/io.github.freezamotoqueiro.RustClipper.desktop");
/// Só apagamos uma entrada criada aqui.
const MARK: &str = "X-RustClipper-AppImage=true";
const ICONS: [(&str, &[u8]); 3] = [
    ("48x48", include_bytes!("../../../packaging/icons/48.png")),
    ("128x128", include_bytes!("../../../packaging/icons/128.png")),
    ("256x256", include_bytes!("../../../packaging/icons/256.png")),
];

/// Pastas do usuário definidas pela especificação XDG.
struct Places {
    data: PathBuf,
    program: PathBuf,
}

impl Places {
    fn current() -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?);
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        Some(Self {
            data: data.unwrap_or_else(|| home.join(".local/share")),
            program: home.join(".local/bin/RustClipper.AppImage"),
        })
    }
    fn entry(&self) -> PathBuf {
        self.data.join("applications").join(format!("{APP_ID}.desktop"))
    }
    fn icon(&self, size: &str) -> PathBuf {
        self.data.join("icons/hicolor").join(size).join("apps").join(format!("{APP_ID}.png"))
    }
    fn ours(&self) -> bool {
        std::fs::read_to_string(self.entry()).is_ok_and(|t| t.lines().any(|l| l == MARK))
    }

    fn add(&self, image: &Path) -> Result<()> {
        if self.entry().exists() && !self.ours() {
            bail!("{} já existe e não foi criado pelo RustClipper", self.entry().display());
        }
        let dir = self.program.parent().context("pasta do programa")?;
        std::fs::create_dir_all(dir)?;
        let same = std::fs::canonicalize(&self.program).is_ok_and(|p| Some(p) == image.canonicalize().ok());
        if !same {
            // O nome definitivo só aparece com o arquivo inteiro.
            let tmp = dir.join(format!(".RustClipper.{}.tmp", std::process::id()));
            let copy = std::fs::copy(image, &tmp).and_then(|_| {
                #[cfg(unix)]
                std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
                std::fs::rename(&tmp, &self.program)
            });
            if copy.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            copy.with_context(|| format!("copiando para {}", self.program.display()))?;
        }
        for (size, data) in ICONS {
            let icon = self.icon(size);
            std::fs::create_dir_all(icon.parent().context("pasta de ícones")?)?;
            write_atomic(&icon, data)?;
        }
        std::fs::create_dir_all(self.data.join("applications"))?;
        write_atomic(&self.entry(), entry(&self.program.to_string_lossy()).as_bytes())
    }

    fn remove(&self) -> Result<()> {
        if !self.ours() {
            bail!("nenhuma entrada de menu criada pelo RustClipper");
        }
        let gone = |p: &Path| match std::fs::remove_file(p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).with_context(|| p.display().to_string())
            }
            _ => Ok(()),
        };
        for (size, _) in ICONS {
            gone(&self.icon(size))?;
        }
        gone(&self.entry())?;
        // Em uso, o arquivo continua funcionando até o programa fechar.
        gone(&self.program)
    }
}

fn entry(program: &str) -> String {
    let quoted = crate::autostart::quote(program);
    let mut out = String::new();
    for line in ENTRY.lines() {
        match line.strip_prefix("Exec=rustclipper") {
            Some(rest) => out += &format!("Exec=\"{quoted}\"{rest}\n"),
            None => out += &format!("{line}\n"),
        }
        if line == "[Desktop Entry]" {
            // Sem o arquivo, a entrada some do menu em vez de falhar.
            out += &format!("TryExec={program}\n{MARK}\n");
        }
    }
    out
}

/// Arquivo AppImage em uso, se esta cópia for um.
fn image() -> Option<PathBuf> {
    let launcher = rustclipper_core::process::launcher().ok()?;
    (launcher != rustclipper_core::process::current_exe().ok()?).then_some(launcher)
}

/// Esta cópia é um AppImage e pode entrar no menu?
pub fn available() -> bool {
    image().is_some()
}

pub fn is_added() -> bool {
    Places::current().is_some_and(|p| p.ours() && p.program.exists())
}

/// Vale oferecer? Não, se outro pacote do RustClipper já está no menu.
pub fn worth_offering() -> bool {
    let system = Path::new("/usr/share/applications").join(format!("{APP_ID}.desktop"));
    available() && !is_added() && !system.exists()
}

/// Copia o AppImage para uma pasta fixa e cria a entrada e os ícones.
/// Devolve onde o programa ficou.
pub fn add() -> Result<PathBuf> {
    let image = image().context("só o AppImage precisa disto")?;
    let places = Places::current().context("pasta do usuário não encontrada")?;
    places.add(&image)?;
    crate::autostart::moved(&places.program)?;
    Ok(places.program)
}

pub fn remove() -> Result<()> {
    let places = Places::current().context("pasta do usuário não encontrada")?;
    places.remove()?;
    // O início automático volta a abrir o arquivo em uso, se for outro.
    match image().filter(|i| *i != places.program) {
        Some(image) => crate::autostart::moved(&image),
        None => crate::autostart::set(false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_entry_is_added_updated_and_removed() {
        let d = tempfile::tempdir().unwrap();
        let p =
            Places { data: d.path().join("meus dados"), program: d.path().join("bin/RustClipper.AppImage") };
        let image = d.path().join("baixado.AppImage");
        std::fs::write(&image, "um").unwrap();
        p.add(&image).unwrap();
        assert_eq!(std::fs::read(&p.program).unwrap(), b"um");
        let t = std::fs::read_to_string(p.entry()).unwrap();
        let program = p.program.display();
        assert!(t.contains(&format!("\nExec=\"{program}\" open\n")), "{t}");
        assert!(t.contains(&format!("\nExec=\"{program}\" replay save\n")), "{t}");
        assert!(!t.contains("Exec=rustclipper"), "{t}");
        assert!(p.icon("256x256").exists() && image.exists());

        std::fs::write(&image, "dois").unwrap();
        p.add(&image).unwrap();
        p.add(&p.program).unwrap();
        assert_eq!(std::fs::read(&p.program).unwrap(), b"dois");

        p.remove().unwrap();
        assert!(!p.entry().exists() && !p.program.exists() && !p.icon("48x48").exists());
        assert!(image.exists(), "o arquivo baixado é do usuário");
        std::fs::write(p.entry(), "[Desktop Entry]\nName=Outro\n").unwrap();
        assert!(p.add(&image).is_err() && p.remove().is_err(), "entrada de outra origem");
    }
}
