//! `cargo xtask release doctor`: o que falta para publicar.

use crate::history::History;
use crate::keys::{self, KEY, PASSWORD, PUBLIC};
use crate::{git, notes, signing, version};
use anyhow::{Result, bail};
use rustclipper_updater::{repository, signature};
use std::process::{Command, Stdio};

enum Level {
    Ok,
    /// Opcional, ou só necessário em outro computador.
    Warning,
    /// Depende de uma configuração fora do código.
    Pending,
    /// Impede a publicação.
    Error,
}

#[derive(Default)]
struct Report {
    blocking: usize,
}

impl Report {
    fn line(&mut self, level: Level, text: impl AsRef<str>) {
        let tag = match level {
            Level::Ok => "[OK]      ",
            Level::Warning => "[AVISO]   ",
            Level::Pending => "[PENDENTE]",
            Level::Error => "[ERRO]    ",
        };
        self.blocking += usize::from(matches!(level, Level::Pending | Level::Error));
        println!("{tag} {}", text.as_ref());
    }
    fn result(&mut self, what: &str, bad: Level, r: Result<impl std::fmt::Display>) {
        match r {
            Ok(d) => {
                let d = d.to_string();
                self.line(Level::Ok, if d.is_empty() { what.into() } else { format!("{what}: {d}") });
            }
            Err(e) => self.line(bad, format!("{what}: {e:#}")),
        }
    }
}

fn has(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

pub fn run() -> Result<()> {
    let root = crate::root();
    let mut r = Report::default();
    println!("== código");
    let v = version::current(&root)?;
    r.result(
        "versão igual em todos os arquivos",
        Level::Error,
        version::check(&root).map(|()| v.to_string()),
    );
    let history = History::all(&root).or_else(|e| {
        r.line(Level::Warning, format!("tags do GitHub não consultadas: {e}"));
        History::local(&root)
    })?;
    match history.newest_stable() {
        Some(t) if *t > v => {
            r.line(
                Level::Warning,
                format!("a tag {t} está à frente do código ({v}); a próxima versão parte dela"),
            );
        }
        Some(t) => r.line(Level::Ok, format!("maior versão existente: {t}")),
        None => r.line(Level::Ok, "nenhuma versão publicada"),
    }
    for (v, tags) in history.0.iter().filter(|(_, t)| t.len() > 1) {
        r.line(Level::Warning, format!("a versão {v} tem mais de uma tag: {}", tags.join(", ")));
    }
    let origin = git(&root, &["remote", "get-url", "origin"]).unwrap_or_default();
    // O endereço antigo continua valendo depois de renomear o repositório.
    if origin.contains("github.com") {
        r.line(Level::Ok, format!("repositório {} (oficial: {})", origin, repository()));
    } else {
        r.line(Level::Warning, format!("origin não é o GitHub: {origin}"));
    }
    match git(&root, &["rev-parse", "--abbrev-ref", "HEAD"])?.as_str() {
        "main" => r.line(Level::Ok, "branch main"),
        b => r.line(Level::Warning, format!("branch {b}; pelo terminal, a publicação parte da main")),
    }
    match git(&root, &["status", "--porcelain"])?.lines().count() {
        0 => r.line(Level::Ok, "nada sem commit"),
        n => r.line(Level::Warning, format!("{n} arquivos sem commit")),
    }
    let log = std::fs::read_to_string(root.join("CHANGELOG.md"))?;
    match notes::section(&log, notes::NEXT) {
        Some(s) if !s.is_empty() => r.line(Level::Ok, "mudanças descritas no CHANGELOG.md"),
        _ => r.line(
            Level::Warning,
            format!("nada em \"{}\" no CHANGELOG.md; descreva antes de publicar", notes::NEXT),
        ),
    }
    for f in ["ci.yml", "release.yml", "new-version.yml"] {
        if !root.join(".github/workflows").join(f).is_file() {
            r.line(Level::Error, format!("falta .github/workflows/{f}"));
        }
    }
    for f in ["scripts/publish-release.sh", "packaging/windows/installer.nsi", "packaging/arch/PKGBUILD"] {
        if !root.join(f).is_file() {
            r.line(Level::Error, format!("falta {f}"));
        }
    }

    println!("== assinatura das atualizações");
    let keys = keys::registered(&root)?;
    let valid = signature::parse_keys(&keys.join("\n")).len();
    if keys.is_empty() {
        r.line(Level::Pending, format!("{PUBLIC} sem chave; rode `cargo xtask signing setup`"));
    } else if valid != keys.len() {
        r.line(Level::Error, format!("{PUBLIC} tem uma linha inválida"));
    } else {
        r.line(Level::Ok, format!("{valid} chave(s) pública(s)"));
    }

    println!("== GitHub");
    if !has("gh") {
        r.line(Level::Warning, "GitHub CLI ausente; o que está configurado no site não foi conferido");
    } else if let Err(e) = signing::gh(&["api", &format!("repos/{}", repository()), "--jq", ".full_name"]) {
        r.line(Level::Warning, format!("sem acesso ao GitHub, configuração não conferida: {e:#}"));
    } else {
        match signing::secret_names() {
            Ok(names) => {
                for n in [KEY, PASSWORD] {
                    if names.iter().any(|x| x == n) {
                        r.line(Level::Ok, format!("secret {n}"));
                    } else {
                        r.line(Level::Pending, format!("secret {n} ausente no environment `release`"));
                    }
                }
                let windows = names.iter().any(|n| n == "WINDOWS_CERTIFICATE_BASE64");
                optional(
                    &mut r,
                    windows,
                    "Authenticode",
                    "o instalador do Windows sai sem assinatura digital",
                );
                let gpg = names.iter().any(|n| n == "RUSTCLIPPER_GPG_KEY");
                optional(&mut r, gpg, "GPG", "o pacote do Arch sai sem assinatura GPG");
            }
            Err(e) => r.line(Level::Warning, format!("environment `release` não conferido: {e:#}")),
        }
        let latest = format!("repos/{}/releases/latest", repository());
        match signing::gh(&["api", &latest, "--jq", "\"\\(.tag_name) com \\(.assets | length) arquivos\""]) {
            Ok(t) if t.ends_with(" 0 arquivos") => {
                r.line(
                    Level::Warning,
                    format!("a versão mais recente é {t}; os downloads dependem da próxima"),
                );
            }
            Ok(t) => r.line(Level::Ok, format!("versão mais recente: {t}")),
            Err(e) => r.line(Level::Warning, format!("versão mais recente não consultada: {e:#}")),
        }
    }

    println!("== ferramentas deste computador (o GitHub tem as dele)");
    for (program, what) in [
        ("makensis", "instalador do Windows"),
        ("x86_64-w64-mingw32-gcc", "executáveis do Windows"),
        ("mksquashfs", "AppImage"),
        ("dpkg-deb", "pacote .deb"),
        ("rpmbuild", "pacote .rpm"),
        ("makepkg", "pacote do Arch"),
        ("gst-inspect-1.0", "GStreamer"),
        ("osslsigncode", "assinatura do Windows"),
    ] {
        // O makensis não conhece --version, mas responde.
        let level = if has(program) { Level::Ok } else { Level::Warning };
        r.line(level, format!("{what} ({program})"));
    }
    if r.blocking > 0 {
        bail!("{} item(ns) impedem a publicação", r.blocking);
    }
    println!("\npronto para publicar");
    Ok(())
}

fn optional(r: &mut Report, there: bool, name: &str, otherwise: &str) {
    if there {
        r.line(Level::Ok, format!("{name} configurado"));
    } else {
        r.line(Level::Warning, format!("{name} não configurado: {otherwise}"));
    }
}
