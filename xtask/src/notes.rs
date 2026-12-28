//! Notas de versão, a partir do CHANGELOG.md.

use anyhow::{Context, Result};
use rustclipper_updater::{Kind, REPOSITORY_URL, package::file_name};
use std::fmt::Write;
use std::path::Path;

/// Título da seção com o que ainda não foi publicado.
pub const NEXT: &str = "Não lançado";

/// Conteúdo de `## TÍTULO` ou `## TÍTULO (data)`.
pub fn section<'a>(changelog: &'a str, title: &str) -> Option<&'a str> {
    let mut at = 0;
    for line in changelog.split_inclusive('\n') {
        let end = at + line.len();
        let head = line.trim_end().strip_prefix("## ").map(|h| h.split(" (").next().unwrap_or(h));
        if head == Some(title) {
            let rest = &changelog[end..];
            let stop = rest.find("\n## ").map_or(rest.len(), |i| i + 1);
            return Some(rest[..stop].trim());
        }
        at = end;
    }
    None
}

pub fn render(root: &Path, generated: Option<&Path>) -> Result<String> {
    let v = crate::version::current(root)?;
    let changelog = std::fs::read_to_string(root.join("CHANGELOG.md"))?;
    let changes =
        section(&changelog, &v.to_string()).with_context(|| format!("CHANGELOG.md sem a seção {v}"))?;
    let mut s = String::new();
    if !v.pre.is_empty() {
        writeln!(
            s,
            "> **Versão de testes.** Pode ter falhas. Só é oferecida a quem escolheu o canal Beta.\n"
        )?;
    }
    writeln!(s, "{changes}\n\n## Downloads\n")?;
    let link = |label: &str, file: String| {
        format!("- {label}: [{file}]({REPOSITORY_URL}/releases/download/v{v}/{file})")
    };
    for (label, kind) in [
        ("Windows, instalador", Kind::Installer),
        ("Windows, portátil", Kind::Portable),
        ("Linux, AppImage", Kind::Appimage),
        ("CachyOS e Arch Linux", Kind::Arch),
        ("Debian e Ubuntu", Kind::Deb),
        ("Fedora", Kind::Rpm),
    ] {
        writeln!(s, "{}", link(label, file_name(kind, &v)))?;
    }
    writeln!(
        s,
        "\n## Instalação\n\nQuem já usa o RustClipper 0.2.0 ou mais novo recebe a versão em Configurações > Atualizações. \
         Vídeos, configurações e biblioteca são mantidos.\n\n\
         Arch: `sudo pacman -U {}`  \nDebian e Ubuntu: `sudo apt install ./{}`  \nFedora: `sudo dnf install ./{}`\n\n\
         Os arquivos são assinados. Veja como conferir em [SIGNING.md]({REPOSITORY_URL}/blob/v{v}/docs/SIGNING.md). \
         Os problemas conhecidos estão em [KNOWN_ISSUES.md]({REPOSITORY_URL}/blob/v{v}/KNOWN_ISSUES.md).",
        file_name(Kind::Arch, &v),
        file_name(Kind::Deb, &v),
        file_name(Kind::Rpm, &v),
    )?;
    if let Some(p) = generated {
        let t = std::fs::read_to_string(p)?;
        if !t.trim().is_empty() {
            writeln!(s, "\n{}", t.trim())?;
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_are_found_by_title() {
        let t = "# H\n\n## Não lançado\n\n- a\n\n## 1.1.0 (2027-01-02)\n\n### X\n- b\n\n## 1.1.0-beta.1 (2027)\n- c\n";
        assert_eq!(section(t, NEXT), Some("- a"));
        assert_eq!(section(t, "1.1.0"), Some("### X\n- b"));
        assert_eq!(section(t, "1.1.0-beta.1"), Some("- c"));
        assert_eq!(section(t, "1.1"), None);
    }
}
