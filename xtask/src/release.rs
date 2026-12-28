//! `cargo xtask release`: prepara e, se pedido, envia uma versão.

use crate::notes::{NEXT, section};
use crate::version;
use anyhow::{Context, Result, bail};
use rustclipper_updater::REPOSITORY_URL;
use semver::{Prerelease, Version};
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const CHANGELOG: &str = "CHANGELOG.md";

#[derive(Clone, Copy, PartialEq, Debug, clap::ValueEnum)]
pub enum Level {
    Patch,
    Minor,
    Major,
}

#[derive(clap::Args)]
pub struct Args {
    /// Que parte do número aumentar.
    #[arg(value_enum, required_unless_present_any = ["version", "dry_run"], conflicts_with = "version")]
    level: Option<Level>,
    /// Número exato, como 1.2.0 ou 1.3.0-beta.1.
    #[arg(long)]
    version: Option<Version>,
    /// Só mostra o que seria feito.
    #[arg(long)]
    dry_run: bool,
    /// Envia o commit e a tag, o que inicia a publicação no GitHub.
    #[arg(long, conflicts_with = "dry_run")]
    publish: bool,
    /// Não pergunta antes de criar o commit e a tag.
    #[arg(long)]
    yes: bool,
    /// Não roda formatação, clippy e testes aqui; o GitHub roda de novo.
    #[arg(long)]
    skip_checks: bool,
}

fn next(v: &Version, level: Level) -> Version {
    let mut n = Version::new(v.major, v.minor, v.patch);
    // 1.3.0-beta.1 já é o caminho para a 1.3.0.
    let pending = !v.pre.is_empty();
    match level {
        Level::Patch if pending => {}
        Level::Patch => n.patch += 1,
        Level::Minor if pending && v.patch == 0 => {}
        Level::Minor => (n.minor, n.patch) = (v.minor + 1, 0),
        Level::Major if pending && v.patch == 0 && v.minor == 0 => {}
        Level::Major => (n.major, n.minor, n.patch) = (v.major + 1, 0, 0),
    }
    n
}

fn validate(new: &Version, old: &Version) -> Result<()> {
    if new <= old {
        bail!("{new} não é maior que a versão atual, {old}");
    }
    if !new.build.is_empty() || !rustclipper_updater::accepts(rustclipper_updater::Channel::Beta, new) {
        bail!("{new}: use uma versão final, -beta.N ou -rc.N");
    }
    if new.pre != Prerelease::EMPTY
        && new.pre.as_str().split('.').nth(1).is_none_or(|n| n.parse::<u32>().is_err())
    {
        bail!("{new}: numere a versão de teste, como -beta.1");
    }
    Ok(())
}

/// Passa o que está em "Não lançado" para a seção da versão.
fn move_changes(text: &str, v: &Version, date: &str) -> Result<String> {
    let body = section(text, NEXT).with_context(|| format!("{CHANGELOG} não tem a seção \"{NEXT}\""))?;
    if body.is_empty() {
        bail!("descreva as mudanças em \"{NEXT}\" no {CHANGELOG} antes de publicar");
    }
    if section(text, &v.to_string()).is_some() {
        bail!("{CHANGELOG} já tem a seção {v}");
    }
    let head = format!("## {NEXT}\n");
    Ok(text.replacen(&head, &format!("{head}\n## {v} ({date})\n"), 1))
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let o = Command::new("git").args(args).current_dir(root).output()?;
    if !o.status.success() {
        bail!("git {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn run_visible(root: &Path, program: &str, args: &[&str]) -> Result<()> {
    println!("> {} {}", Path::new(program).file_stem().unwrap_or_default().to_string_lossy(), args.join(" "));
    let s = Command::new(program).args(args).current_dir(root).stdin(Stdio::null()).status()?;
    if !s.success() {
        bail!("a conferência falhou: {}", args.join(" "));
    }
    Ok(())
}

pub fn run(a: &Args) -> Result<()> {
    let root = crate::root();
    let old = version::current(&root)?;
    let new = a.version.clone().unwrap_or_else(|| next(&old, a.level.unwrap_or(Level::Patch)));
    validate(&new, &old)?;
    let tag = format!("v{new}");
    println!("versão atual {old}, nova {new}\n");

    // Situação do repositório.
    let mut problems = vec![];
    let dirty = git(&root, &["status", "--porcelain"])?;
    if !dirty.is_empty() {
        problems.push(format!("há alterações sem commit:\n{dirty}"));
    }
    let branch = git(&root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch != "main" {
        problems.push(format!("a publicação parte de main, e não de {branch}"));
    }
    if !git(&root, &["tag", "--list", &tag])?.is_empty() {
        problems.push(format!("a tag {tag} já existe neste computador"));
    }
    match git(&root, &["ls-remote", "origin", &format!("refs/tags/{tag}"), "refs/heads/main"]) {
        Ok(refs) => {
            if refs.contains("refs/tags/") {
                problems.push(format!("a tag {tag} já existe no GitHub"));
            }
            let head = git(&root, &["rev-parse", "HEAD"])?;
            let remote =
                refs.lines().find(|l| l.ends_with("refs/heads/main")).and_then(|l| l.split('\t').next());
            if remote.is_some_and(|r| git(&root, &["merge-base", "--is-ancestor", r, &head]).is_err()) {
                problems.push("o GitHub tem commits que faltam aqui; rode `git pull`".into());
            }
        }
        Err(e) => problems.push(format!("não foi possível consultar o GitHub: {e}")),
    }
    if rustclipper_updater::signature::trusted_keys().is_empty() {
        problems.push("nenhuma chave pública embutida; veja docs/SIGNING.md".into());
    }
    let log = std::fs::read_to_string(root.join(CHANGELOG))?;
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let changed = move_changes(&log, &new, &date);
    if let Err(e) = &changed {
        problems.push(e.to_string());
    }
    if !problems.is_empty() {
        for p in &problems {
            eprintln!("- {p}");
        }
        if !a.dry_run {
            bail!("resolva os itens acima e rode de novo; nada foi alterado");
        }
    }
    if a.dry_run {
        println!("simulação: mudariam {} e {CHANGELOG}", version::files().join(", "));
        println!("commit \"RustClipper {new}\" e tag anotada {tag}");
        println!("notas da versão:\n\n{}", section(&log, NEXT).unwrap_or("(nada)"));
        return Ok(());
    }

    // Guarda os originais: uma falha ou um "não" devolve tudo como estava.
    let files: Vec<&str> = version::files().into_iter().chain([CHANGELOG]).collect();
    let saved: Vec<Vec<u8>> =
        files.iter().map(|f| std::fs::read(root.join(f))).collect::<std::io::Result<_>>()?;
    let result = (|| -> Result<bool> {
        version::set(&root, &new)?;
        std::fs::write(root.join(CHANGELOG), changed?)?;
        version::verify_tag(&root, &tag)?;
        if !a.skip_checks {
            let cargo = env!("CARGO");
            run_visible(&root, cargo, &["fmt", "--all", "--", "--check"])?;
            run_visible(
                &root,
                cargo,
                &["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"],
            )?;
            run_visible(&root, cargo, &["test", "--workspace", "--locked"])?;
        }
        println!("\n{}\n", git(&root, &["diff", "--stat"])?);
        println!("notas da versão {new}:\n\n{}\n", section(&log, NEXT).unwrap_or_default());
        let action =
            if a.publish { "Criar o commit e a tag e enviar ao GitHub" } else { "Criar o commit e a tag" };
        Ok(a.yes || ask(&format!("{action}?"))?)
    })();
    let go = matches!(result, Ok(true));
    if !go {
        for (f, b) in files.iter().zip(&saved) {
            std::fs::write(root.join(f), b)?;
        }
        println!("nada foi alterado");
        return result.map(drop);
    }
    let mut add = vec!["add", "--"];
    add.extend(&files);
    git(&root, &add)?;
    let title = format!("RustClipper {new}");
    git(&root, &["commit", "-m", &title])?;
    git(&root, &["tag", "-a", &tag, "-m", &title])?;
    println!("commit e tag {tag} criados");
    if !a.publish {
        println!("para publicar: git push --atomic origin main {tag}");
        println!("para desfazer: git tag -d {tag} && git reset --hard HEAD~1");
        return Ok(());
    }
    // As duas referências entram juntas ou nenhuma entra.
    git(&root, &["push", "--atomic", "origin", "HEAD:refs/heads/main", &format!("refs/tags/{tag}")])
        .with_context(|| format!("nada foi publicado; a tag {tag} existe só aqui"))?;
    println!("\nenviado. Acompanhe em {REPOSITORY_URL}/actions/workflows/release.yml");
    println!("a versão vai aparecer em {REPOSITORY_URL}/releases/tag/{tag}");
    Ok(())
}

fn ask(question: &str) -> Result<bool> {
    print!("{question} [s/N] ");
    std::io::stdout().flush()?;
    let mut s = String::new();
    std::io::stdin().lock().read_line(&mut s)?;
    Ok(matches!(s.trim().to_lowercase().as_str(), "s" | "sim" | "y" | "yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn next_version_follows_semver() {
        for (from, level, to) in [
            ("0.1.0", Level::Patch, "0.1.1"),
            ("0.1.4", Level::Minor, "0.2.0"),
            ("0.9.9", Level::Major, "1.0.0"),
            ("1.9.0", Level::Minor, "1.10.0"),
            ("1.3.0-beta.2", Level::Minor, "1.3.0"),
            ("1.3.0-beta.2", Level::Patch, "1.3.0"),
            ("1.3.1-rc.1", Level::Minor, "1.4.0"),
            ("2.0.0-rc.1", Level::Major, "2.0.0"),
        ] {
            assert_eq!(next(&v(from), level), v(to), "{from} {level:?}");
        }
    }

    #[test]
    fn bad_versions_are_refused() {
        let old = v("1.2.0");
        for bad in
            ["1.2.0", "1.1.9", "1.2.0-beta.1", "1.3.0-alpha.1", "1.3.0-beta", "1.3.0-beta.x", "1.3.0+a"]
        {
            assert!(validate(&v(bad), &old).is_err(), "{bad}");
        }
        for good in ["1.2.1", "1.3.0-beta.1", "1.3.0-rc.10", "2.0.0"] {
            assert!(validate(&v(good), &old).is_ok(), "{good}");
        }
    }

    #[test]
    fn changelog_entries_move_to_the_version() {
        let t = "# H\n\n## Não lançado\n\n- a\n\n## 0.1.0\n\n- z\n";
        let n = move_changes(t, &v("0.2.0"), "2027-01-02").unwrap();
        assert_eq!(section(&n, NEXT), Some(""));
        assert_eq!(section(&n, "0.2.0"), Some("- a"));
        assert_eq!(section(&n, "0.1.0"), Some("- z"));
        assert!(move_changes(&n, &v("0.3.0"), "x").is_err(), "sem mudanças descritas");
        assert!(move_changes("# H\n", &v("0.3.0"), "x").is_err());
    }
}
