//! A versão existe em um só lugar, `[workspace.package]` no Cargo.toml. Os
//! formatos de pacote que não podem lê-la são reescritos a partir dela.

use crate::history::{History, OLD_LINE};
use anyhow::{Context, Result, bail};
use semver::Version;
use std::path::Path;
use std::process::Command;

const PKGBUILD: &str = "packaging/arch/PKGBUILD";
const SRCINFO: &str = "packaging/arch/.SRCINFO";
const README: &str = "README.md";
const METAINFO: &str = "packaging/linux/io.github.freezamotoqueiro.RustClipper.metainfo.xml";

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Format {
    Semver,
    /// `1.3.0beta.1`: o pacman não aceita hífen e ordena antes de `1.3.0`.
    Arch,
    /// `1.3.0~beta.1`: o til ordena antes da versão final.
    Deb,
    Rpm,
    /// `1.3.0.0`: propriedades de arquivo do Windows.
    Windows,
}

impl Format {
    pub fn apply(self, v: &Version) -> String {
        let base = format!("{}.{}.{}", v.major, v.minor, v.patch);
        let pre = v.pre.as_str();
        match self {
            Self::Semver => v.to_string(),
            Self::Windows => format!("{base}.0"),
            _ if pre.is_empty() => base,
            Self::Arch => format!("{base}{}", pre.replace('-', "")),
            Self::Deb | Self::Rpm => format!("{base}~{}", pre.replace('-', ".")),
        }
    }
}

/// Linha `version = "..."` da seção `[workspace.package]`.
fn find(toml: &str) -> Option<std::ops::Range<usize>> {
    let section = toml.find("[workspace.package]")?;
    let start = section + toml[section..].find("\nversion = \"")? + "\nversion = \"".len();
    Some(start..start + toml[start..].find('"')?)
}

pub fn current(root: &Path) -> Result<Version> {
    let t = crate::read(&root.join("Cargo.toml"))?;
    let r = find(&t).context("versão não encontrada no Cargo.toml")?;
    Ok(Version::parse(&t[r])?)
}

fn edit(root: &Path, file: &str, f: impl FnOnce(&str) -> Result<String>) -> Result<()> {
    let p = root.join(file);
    let old = crate::read(&p).with_context(|| file.to_string())?;
    let new = f(&old).with_context(|| file.to_string())?;
    if new != old {
        std::fs::write(&p, new)?;
    }
    Ok(())
}

/// Troca o valor da linha que começa com `key`.
fn replace_line(text: &str, key: &str, value: &str) -> Result<String> {
    let mut hits = 0;
    let out: Vec<String> = text
        .lines()
        .map(|l| match l.strip_prefix(key) {
            Some(_) => {
                hits += 1;
                format!("{key}{value}")
            }
            None => l.into(),
        })
        .collect();
    if hits != 1 {
        bail!("{hits} linhas começam com {key:?}");
    }
    Ok(out.join("\n") + "\n")
}

/// Arquivos que `set` altera.
pub fn files() -> [&'static str; 6] {
    ["Cargo.toml", "Cargo.lock", PKGBUILD, SRCINFO, METAINFO, README]
}

pub fn set(root: &Path, v: &Version) -> Result<()> {
    if !v.build.is_empty() {
        bail!("metadados de compilação (+{}) não são aceitos", v.build);
    }
    let arch = Format::Arch.apply(v);
    edit(root, "Cargo.toml", |t| {
        let mut t = t.to_string();
        let r = find(&t).context("versão não encontrada")?;
        t.replace_range(r, &v.to_string());
        Ok(t)
    })?;
    edit(root, PKGBUILD, |t| replace_line(&replace_line(t, "pkgver=", &arch)?, "pkgrel=", "1"))?;
    edit(root, SRCINFO, |t| replace_line(&replace_line(t, "\tpkgver = ", &arch)?, "\tpkgrel = ", "1"))?;
    edit(root, METAINFO, |t| {
        let date = chrono::Local::now().format("%Y-%m-%d");
        // O AppStream ordena com til, como o .deb.
        let version = Format::Deb.apply(v);
        let kind = if v.pre.is_empty() { "" } else { " type=\"development\"" };
        let line = format!("    <release version=\"{version}\" date=\"{date}\"{kind}/>\n");
        let kept: String = t
            .split_inclusive('\n')
            .filter(|l| !l.contains(&format!("<release version=\"{version}\"")))
            .collect();
        let at = kept.find("<releases>").context("<releases> não encontrado")?;
        let at = at + kept[at..].find('\n').context("linha incompleta")? + 1;
        Ok(format!("{}{line}{}", &kept[..at], &kept[at..]))
    })?;
    edit(root, README, |t| crate::notes::update_readme(t, v))?;
    // Reescreve no Cargo.lock só as versões dos pacotes deste repositório.
    let s = Command::new(env!("CARGO"))
        .args(["update", "--workspace", "--offline", "--quiet"])
        .current_dir(root)
        .status()?;
    if !s.success() {
        bail!("o Cargo.lock não foi atualizado");
    }
    check(root)
}

/// Todos os arquivos concordam com o Cargo.toml?
pub fn check(root: &Path) -> Result<()> {
    let v = current(root)?;
    let read = |f: &str| crate::read(&root.join(f)).with_context(|| f.to_string());
    let arch = Format::Arch.apply(&v);
    let wanted = [
        (PKGBUILD, format!("\npkgver={arch}\n")),
        (SRCINFO, format!("\tpkgver = {arch}\n")),
        (METAINFO, format!("<release version=\"{}\"", Format::Deb.apply(&v))),
        ("Cargo.lock", format!("name = \"rustclipper-app\"\nversion = \"{v}\"\n")),
    ];
    let wrong: Vec<_> = wanted
        .iter()
        .map(|(f, w)| Ok((f, read(f)?.contains(w.as_str()))))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|(_, ok)| !ok)
        .map(|(f, _)| *f)
        .collect();
    let readme = read(README)?;
    if crate::notes::update_readme(&readme, &v)? != readme {
        bail!(
            "os botões de download do {README} não são os da versão {v} (rode `cargo xtask set-version {v}`)"
        );
    }
    if !wrong.is_empty() {
        bail!("versão diferente de {v} em: {} (rode `cargo xtask set-version {v}`)", wrong.join(", "));
    }
    println!("versão {v} em todos os arquivos");
    Ok(())
}

/// A tag pode ser publicada a partir deste código?
pub fn verify_tag(root: &Path, tag: &str) -> Result<()> {
    let v = rustclipper_updater::parse_tag(tag)
        .with_context(|| format!("{tag:?} não é uma tag de versão (esperado vMAJOR.MINOR.PATCH)"))?;
    let current = current(root)?;
    if v != current {
        bail!(
            "a tag {tag} aponta para um código que ainda diz ser a versão {current}, então os instaladores \
             sairiam com o número errado. Crie versões por Actions > Nova versão, que muda o número antes da tag"
        );
    }
    let stable_or_beta = rustclipper_updater::accepts(rustclipper_updater::Channel::Beta, &v);
    if !stable_or_beta {
        bail!("{v}: só versões finais, beta e rc são publicadas");
    }
    check(root)?;
    crate::notes::section(&crate::read(&root.join("CHANGELOG.md"))?, &v.to_string())
        .with_context(|| format!("CHANGELOG.md não tem a seção {v}"))?;
    match History::local(root) {
        Ok(h) => {
            let text = crate::git(root, &["tag", "--list", "--format=%(contents)", tag]).unwrap_or_default();
            h.check(&v, Some(tag), text.contains(OLD_LINE))?;
        }
        Err(e) => eprintln!("aviso: as outras versões não foram conferidas: {e}"),
    }
    println!("tag {tag} válida");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_keep_prereleases_before_the_final_version() {
        let v = Version::parse("1.3.0-beta.1").unwrap();
        assert_eq!(Format::Arch.apply(&v), "1.3.0beta.1");
        assert_eq!(Format::Deb.apply(&v), "1.3.0~beta.1");
        assert_eq!(Format::Rpm.apply(&v), "1.3.0~beta.1");
        assert_eq!(Format::Windows.apply(&v), "1.3.0.0");
        assert_eq!(Format::Deb.apply(&Version::new(1, 3, 0)), "1.3.0");
    }

    #[test]
    fn this_repository_is_consistent() {
        check(&crate::root()).unwrap();
        assert!(verify_tag(&crate::root(), "v99.0.0").is_err());
        assert!(verify_tag(&crate::root(), "ultima").is_err());
    }

    #[test]
    fn windows_line_endings_are_not_a_difference() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["Cargo.toml", "Cargo.lock", PKGBUILD, SRCINFO, METAINFO, README] {
            let to = dir.path().join(f);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            let text = crate::read(&crate::root().join(f)).unwrap();
            std::fs::write(to, text.replace('\n', "\r\n")).unwrap();
        }
        check(dir.path()).unwrap();
    }

    #[test]
    fn lines_are_replaced_once() {
        assert_eq!(replace_line("a=1\nb=2\n", "b=", "3").unwrap(), "a=1\nb=3\n");
        assert!(replace_line("a=1\na=2\n", "a=", "3").is_err());
        assert!(replace_line("a=1\n", "b=", "3").is_err());
    }
}
