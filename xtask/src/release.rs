//! `cargo xtask release`: prepara e, se pedido, envia uma versão.

use crate::history::{History, OLD_LINE, page, tag_name};
use crate::notes::{NEXT, section};
use crate::{git, version};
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
    /// Próxima versão de testes: 1.3.0-beta.1, -beta.2…
    Beta,
    /// Próxima candidata a final: 1.3.0-rc.1, -rc.2…
    Rc,
}

#[derive(clap::Subcommand)]
pub enum Action {
    /// Mostra o que falta para publicar, sem mudar nada.
    Doctor,
}

#[derive(clap::Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct Args {
    #[command(subcommand)]
    pub action: Option<Action>,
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
    /// Permite uma versão menor que a mais nova, para corrigir uma linha antiga.
    #[arg(long, requires = "version")]
    old_line: bool,
}

fn next(v: &Version, level: Level) -> Version {
    let mut n = Version::new(v.major, v.minor, v.patch);
    // 1.3.0-beta.1 já é o caminho para a 1.3.0.
    let pending = !v.pre.is_empty();
    let numbered = |kind: &str| {
        let mut n = if pending { n.clone() } else { Version::new(v.major, v.minor + 1, 0) };
        let (now, count) = v.pre.as_str().split_once('.').unwrap_or_default();
        let count = if now == kind { count.parse::<u64>().unwrap_or(0) + 1 } else { 1 };
        n.pre = Prerelease::new(&format!("{kind}.{count}")).unwrap_or_default();
        n
    };
    match level {
        Level::Beta => return numbered("beta"),
        Level::Rc => return numbered("rc"),
        Level::Patch if pending => {}
        Level::Patch => n.patch += 1,
        Level::Minor if pending && v.patch == 0 => {}
        Level::Minor => (n.minor, n.patch) = (v.minor + 1, 0),
        Level::Major if pending && v.patch == 0 && v.minor == 0 => {}
        Level::Major => (n.major, n.minor, n.patch) = (v.major + 1, 0, 0),
    }
    n
}

fn validate(new: &Version) -> Result<()> {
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

/// Mudanças da versão nova. Uma final também conta as das versões de teste
/// feitas desde a última final, que quem usa o canal estável não viu.
fn pending_changes(text: &str, v: &Version) -> Result<String> {
    let body = section(text, NEXT).with_context(|| format!("{CHANGELOG} não tem a seção \"{NEXT}\""))?;
    let mut parts = vec![body];
    if v.pre.is_empty() {
        let titles = text.lines().filter_map(|l| l.strip_prefix("## ")).filter(|t| t.trim() != NEXT);
        let tests = titles
            .map_while(|t| Version::parse(t.split(" (").next()?.trim()).ok())
            .take_while(|t| !t.pre.is_empty());
        parts.extend(tests.filter_map(|t| section(text, &t.to_string())));
    }
    parts.retain(|p| !p.is_empty());
    if parts.is_empty() {
        bail!("descreva as mudanças em \"{NEXT}\" no {CHANGELOG} antes de publicar");
    }
    Ok(parts.join("\n\n"))
}

/// Passa o que está em "Não lançado" para a seção da versão.
fn move_changes(text: &str, v: &Version, date: &str) -> Result<String> {
    let changes = pending_changes(text, v)?;
    if section(text, &v.to_string()).is_some() {
        bail!("{CHANGELOG} já tem a seção {v}");
    }
    let head = format!("## {NEXT}\n");
    let (before, after) = text.split_once(&head).context("seção não encontrada")?;
    let older = after.find("\n## ").map_or("", |i| &after[i..]);
    Ok(format!("{before}{head}\n## {v} ({date})\n\n{changes}\n{older}"))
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
    if let Some(Action::Doctor) = a.action {
        return crate::doctor::run();
    }
    let root = crate::root();
    let old = version::current(&root)?;
    // Situação do repositório.
    let mut problems = vec![];
    let history = History::all(&root).or_else(|e| {
        problems.push(format!("não foi possível consultar as tags do GitHub: {e}"));
        History::local(&root)
    })?;
    // Uma tag criada à mão pode estar à frente do número no código.
    let base = history.newest().filter(|t| **t > old).unwrap_or(&old).clone();
    let new = a.version.clone().unwrap_or_else(|| next(&base, a.level.unwrap_or(Level::Patch)));
    validate(&new)?;
    let tag = tag_name(&new);
    println!("versão no código {old}, maior versão existente {base}, nova {new}\n");
    if new <= old && !a.old_line {
        problems.push(format!("{new} não é maior que a versão no código, {old}"));
    }
    if let Err(e) = history.check(&new, None, a.old_line) {
        problems.push(e.to_string());
    }
    let dirty = git(&root, &["status", "--porcelain"])?;
    if !dirty.is_empty() {
        problems.push(format!("há alterações sem commit:\n{dirty}"));
    }
    let branch = git(&root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch != "main" {
        problems.push(format!("a publicação parte de main, e não de {branch}"));
    }
    match git(&root, &["ls-remote", "origin", "refs/heads/main"]) {
        Ok(refs) => {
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
        problems
            .push("falta a chave de assinatura; rode `cargo xtask signing setup` (docs/SIGNING.md)".into());
    }
    let log = crate::read(&root.join(CHANGELOG))?;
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
        println!("notas da versão:\n\n{}", pending_changes(&log, &new).unwrap_or_else(|_| "(nada)".into()));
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
        println!("notas da versão {new}:\n\n{}\n", pending_changes(&log, &new)?);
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
    let mut message = vec!["tag", "-a", &tag, "-m", &title];
    if a.old_line {
        message.extend(["-m", OLD_LINE]);
    }
    git(&root, &message)?;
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
    println!("a versão vai aparecer em {}", page(&tag));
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
            ("0.2.0", Level::Patch, "0.2.1"),
            ("0.2.9", Level::Patch, "0.2.10"),
            ("0.2.1", Level::Beta, "0.3.0-beta.1"),
            ("0.3.0-beta.9", Level::Beta, "0.3.0-beta.10"),
            ("0.3.0-beta.9", Level::Rc, "0.3.0-rc.1"),
            ("0.3.0-rc.1", Level::Rc, "0.3.0-rc.2"),
        ] {
            assert_eq!(next(&v(from), level), v(to), "{from} {level:?}");
        }
    }

    #[test]
    fn bad_versions_are_refused() {
        for bad in ["1.3.0-alpha.1", "1.3.0-beta", "1.3.0-beta.x", "1.3.0+a"] {
            assert!(validate(&v(bad)).is_err(), "{bad}");
        }
        for good in ["1.2.1", "1.3.0-beta.1", "1.3.0-rc.10", "2.0.0"] {
            assert!(validate(&v(good)).is_ok(), "{good}");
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

    #[test]
    fn a_final_version_gathers_the_test_versions() {
        let t = "# H\n\n## Não lançado\n\n## 0.3.0-beta.2 (x)\n\n- b2\n\n## 0.3.0-beta.1 (x)\n\n- b1\n\n\
                 ## 0.2.1 (x)\n\n- z\n\n## 0.2.0-beta.1 (x)\n\n- y\n";
        // O número pode ser outro, se alguém já usou a tag da final.
        for new in ["0.3.0", "0.3.1"] {
            let n = move_changes(t, &v(new), "hoje").unwrap();
            assert_eq!(section(&n, new), Some("- b2\n\n- b1"));
            assert_eq!(section(&n, "0.3.0-beta.1"), Some("- b1"));
            assert_eq!(section(&n, "0.2.1"), Some("- z"));
        }
        assert!(move_changes(t, &v("0.3.0-beta.3"), "x").is_err(), "outra versão de teste pede mudanças");
        assert!(move_changes(&t.replace("-beta.2", "").replace("-beta.1", ""), &v("0.4.0"), "x").is_err());
    }
}
