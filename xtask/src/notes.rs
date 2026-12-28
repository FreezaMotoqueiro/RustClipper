//! Notas de versão, a partir do CHANGELOG.md.

use crate::artifacts::{ALIASES, FIRST};
use anyhow::{Context, Result};
use rustclipper_updater::{Kind, REPOSITORY_URL, package::file_name};
use semver::Version;
use std::fmt::Write;
use std::path::{Path, PathBuf};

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

#[derive(Default)]
pub struct Options {
    pub generated: Option<PathBuf>,
    pub tag: Option<String>,
    pub assets: Option<PathBuf>,
    pub windows_signed: bool,
}

pub fn render(root: &Path, o: &Options) -> Result<String> {
    let v = crate::version::current(root)?;
    let changelog = std::fs::read_to_string(root.join("CHANGELOG.md"))?;
    let changes =
        section(&changelog, &v.to_string()).with_context(|| format!("CHANGELOG.md sem a seção {v}"))?;
    let generated = o.generated.as_ref().map(std::fs::read_to_string).transpose()?.unwrap_or_default();
    let assets = o.assets.as_ref().map(std::fs::read_to_string).transpose()?;
    let tag = o.tag.clone().unwrap_or_else(|| crate::history::tag_name(&v));
    // Só entra o que foi mesmo enviado.
    let there = |f: &str| assets.as_ref().is_none_or(|a| a.lines().any(|l| l.split(' ').next() == Some(f)));
    let mut s = format!("# RustClipper {v}\n\n");
    if !v.pre.is_empty() {
        s += "> **Versão de testes.** Pode ter falhas. Só é oferecida a quem escolheu o canal Beta.\n\n";
    }
    s += "## Baixar e instalar\n\n| Seu sistema | Arquivo | |\n|---|---|---|\n";
    for (kind, system, label, hint) in [
        (Kind::Installer, "**Windows 10 e 11**", "Baixar o instalador", "recomendado"),
        (Kind::Portable, "Windows 10 e 11", "Baixar a versão portátil", "abre sem instalar"),
        (Kind::Appimage, "**Linux**", "Baixar o AppImage", "funciona em várias distribuições"),
        (Kind::Arch, "**CachyOS e Arch**", "Baixar o pacote", "recomendado nesses sistemas"),
        (Kind::Deb, "Ubuntu 24.04 e Debian 13", "Baixar o .deb", ""),
        (Kind::Rpm, "Fedora", "Baixar o .rpm", ""),
    ] {
        let file = file_name(kind, &v);
        if there(&file) {
            writeln!(
                s,
                "| {system} | [{label}]({REPOSITORY_URL}/releases/download/{tag}/{file}) | {hint} |"
            )?;
        }
    }
    let doc = |f: &str| format!("{REPOSITORY_URL}/blob/{tag}/{f}");
    writeln!(
        s,
        "\n**Windows:** abra o arquivo baixado, clique em Instalar e abra o RustClipper pelo menu Iniciar.{}\n\n\
         **AppImage:** nas propriedades do arquivo, marque que ele pode ser executado, e abra.\n\n\
         **CachyOS, Arch, Ubuntu e Fedora:** abra o pacote com o instalador de programas do sistema. Se ele não \
         abrir, use o terminal, na pasta do arquivo:\n",
        if o.windows_signed {
            ""
        } else {
            " O instalador ainda não tem assinatura digital do Windows, então o SmartScreen pode mostrar um aviso."
        }
    )?;
    s += "```sh\n";
    for (kind, command) in
        [(Kind::Arch, "sudo pacman -U"), (Kind::Deb, "sudo apt install"), (Kind::Rpm, "sudo dnf install")]
    {
        let file = file_name(kind, &v);
        if there(&file) {
            writeln!(s, "{command} ./{file}")?;
        }
    }
    writeln!(
        s,
        "```\n\nQuem já usa o RustClipper {FIRST} ou mais novo recebe a versão em Configurações > Atualizações. \
         Vídeos e configurações são mantidos. Passo a passo no [guia do usuário]({}).\n\n\
         {changes}\n\n## Problemas conhecidos\n\nA lista está em [KNOWN_ISSUES.md]({}).\n\n\
         <details>\n<summary>Verificação de integridade e informações técnicas</summary>\n\n\
         - `SHA256SUMS` traz o resumo de cada arquivo, e `SHA256SUMS.sig` e `update-manifest.json.sig` são \
         assinaturas minisign. Veja como conferir em [SIGNING.md]({}).\n\
         - Assinatura digital do Windows (Authenticode): {}.\n\
         - Os arquivos sem número no nome, como `RustClipper-Setup.exe`, são cópias idênticas para os links \
         permanentes de download.\n\
         - Todos são de 64 bits (x86_64). Os de Linux pedem glibc 2.39 ou mais nova.\n\n</details>",
        doc("docs/GUIA-DO-USUARIO.md"),
        doc("KNOWN_ISSUES.md"),
        doc("docs/SIGNING.md"),
        if o.windows_signed { "presente" } else { "ausente nesta versão" },
    )?;
    if !generated.trim().is_empty() {
        writeln!(s, "\n{}", generated.trim())?;
    }
    Ok(s)
}

const START: &str = "<!-- downloads: gerado por `cargo xtask set-version` -->";
const END: &str = "<!-- fim dos downloads -->";

/// Botões do README. Antes da primeira versão com instaladores, os links
/// levariam a arquivos que não existem.
fn buttons(v: &Version) -> String {
    if *v < FIRST {
        return format!(
            "> Os instaladores chegam na versão {FIRST}. As anteriores saíram só com o código-fonte."
        );
    }
    let link = |kind: Kind| {
        let alias = ALIASES.iter().find(|(k, _)| *k == kind).map_or("", |(_, a)| a);
        format!("{REPOSITORY_URL}/releases/latest/download/{alias}")
    };
    format!(
        "[![Baixar para Windows](docs/imagens/baixar-windows.svg)]({})\n\
         [![Baixar para Linux](docs/imagens/baixar-linux.svg)]({})\n\
         [![Baixar para CachyOS e Arch Linux](docs/imagens/baixar-arch.svg)]({})\n\n\
         Outras opções: [Ubuntu e Debian]({}), [Fedora]({}), [Windows portátil]({}) e\n\
         [todas as versões]({REPOSITORY_URL}/releases).",
        link(Kind::Installer),
        link(Kind::Appimage),
        link(Kind::Arch),
        link(Kind::Deb),
        link(Kind::Rpm),
        link(Kind::Portable),
    )
}

pub fn update_readme(text: &str, v: &Version) -> Result<String> {
    let a = text.find(START).context("início dos downloads não encontrado")? + START.len();
    let b = a + text[a..].find(END).context("fim dos downloads não encontrado")?;
    Ok(format!("{}\n{}\n{}", &text[..a], buttons(v), &text[b..]))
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

    #[test]
    fn readme_buttons_wait_for_the_first_installers() {
        let t = format!("# X\n{START}\nvelho\n{END}\nresto\n");
        let old = update_readme(&t, &Version::new(0, 2, 0)).unwrap();
        assert!(!old.contains("/latest/download/") && old.ends_with("\nresto\n"));
        let new = update_readme(&old, &Version::new(0, 2, 1)).unwrap();
        for (_, alias) in ALIASES {
            assert!(new.contains(&format!("/releases/latest/download/{alias})")), "{alias}");
        }
        assert_eq!(update_readme(&new, &Version::new(0, 2, 1)).unwrap(), new);
        assert!(update_readme("sem marcas", &Version::new(1, 0, 0)).is_err());
    }
}
