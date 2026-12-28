//! `cargo xtask signing`: configuração única da assinatura, no computador do
//! mantenedor.

use crate::keys::{self, KEY, PASSWORD, PUBLIC};
use anyhow::{Context, Result, bail};
use clap::Subcommand;
use rustclipper_updater::{REPOSITORY_URL, repository, signature};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ENVIRONMENT: &str = "release";
const FILE: &str = "rustclipper.key";

#[derive(Subcommand)]
pub enum Action {
    /// Cria ou aproveita a chave, registra a pública e testa as duas.
    Setup {
        /// Chave privada que já existe.
        #[arg(long, conflicts_with = "output")]
        key: Option<PathBuf>,
        /// Onde criar a chave nova (padrão: pasta privada do seu usuário).
        #[arg(long)]
        output: Option<PathBuf>,
        /// Cadastra os secrets no environment `release` pelo GitHub CLI.
        #[arg(long)]
        configure_github: bool,
    },
    /// Mostra o que já está configurado, sem mostrar nenhum segredo.
    Status,
}

pub fn run(a: &Action) -> Result<()> {
    match a {
        Action::Setup { key, output, configure_github } => {
            setup(key.as_deref(), output.as_deref(), *configure_github)
        }
        Action::Status => status(),
    }
}

/// Pasta privada do usuário, fora de qualquer repositório.
pub fn default_file() -> Option<PathBuf> {
    let dir = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("RustClipperSigning")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?
            .join("rustclipper-signing")
    };
    Some(dir.join(FILE))
}

/// Máquinas que somem ou que outras pessoas controlam.
fn disposable() -> Option<&'static str> {
    ["CI", "CODESPACES", "GITPOD_WORKSPACE_ID", "REMOTE_CONTAINERS", "CLAUDE_CODE_REMOTE"]
        .into_iter()
        .find(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty() && x != "false" && x != "0"))
}

fn ask(question: &str) -> Result<String> {
    if !std::io::stdin().is_terminal() {
        bail!("{question}\nsem terminal para perguntar; informe --key ou --output");
    }
    print!("{question} ");
    std::io::stdout().flush()?;
    let mut s = String::new();
    std::io::stdin().lock().read_line(&mut s)?;
    Ok(s.trim().to_string())
}

enum Source {
    Existing(PathBuf),
    New(PathBuf),
}

fn choose(key: Option<&Path>, output: Option<&Path>, registered: bool) -> Result<Source> {
    if let Some(k) = key {
        return Ok(Source::Existing(k.into()));
    }
    let default = default_file().context("pasta do usuário não encontrada")?;
    if registered {
        // Uma chave nova deixaria sem atualizações quem confia na atual.
        if output.is_some() {
            bail!(
                "{PUBLIC} já tem uma chave. Para trocá-la com segurança, siga \"Trocar a chave\" em docs/SIGNING.md"
            );
        }
        if default.exists() {
            return Ok(Source::Existing(default));
        }
        bail!(
            "{PUBLIC} já tem uma chave, mas a privada não está em {}; indique-a com --key",
            default.display()
        );
    }
    if let Some(o) = output {
        return Ok(Source::New(o.into()));
    }
    if default.exists() {
        println!("Encontrei uma chave em {}.", default.display());
        return Ok(Source::Existing(default));
    }
    println!("Nenhuma chave configurada.");
    println!("  1. Criar uma chave nova em {}", default.display());
    println!("  2. Criar em outra pasta");
    println!("  3. Usar uma chave que já tenho");
    match ask("Escolha [1]:")?.as_str() {
        "" | "1" => Ok(Source::New(default)),
        "2" => Ok(Source::New(PathBuf::from(ask("Pasta:")?).join(FILE))),
        "3" => Ok(Source::Existing(ask("Arquivo da chave privada:")?.into())),
        _ => bail!("opção desconhecida; nada foi alterado"),
    }
}

fn setup(key: Option<&Path>, output: Option<&Path>, configure: bool) -> Result<()> {
    let root = crate::root();
    let registered = !keys::registered(&root)?.is_empty();
    let source = choose(key, output, registered)?;
    let (file, password) = match source {
        Source::New(f) => {
            if let Some(v) = disposable() {
                bail!(
                    "este ambiente é temporário ou compartilhado ({v}); a chave oficial se perderia com ele. \
                     Rode este comando no seu próprio computador"
                );
            }
            keys::safe_place(&f)?;
            let password = keys::new_password()?;
            println!("criando a chave (leva alguns segundos)…");
            keys::create(&f, password.clone())?;
            println!("chave privada criada em {}", f.display());
            (f, password)
        }
        Source::Existing(f) => {
            keys::safe_place(&f)?;
            (f, keys::password()?)
        }
    };
    let text = std::fs::read_to_string(&file).with_context(|| file.display().to_string())?;
    let sk = keys::open(&text, || Ok(password.clone()))?;
    let public = keys::public_of(&sk)?;
    if registered && !keys::registered(&root)?.contains(&public) {
        bail!("esta chave privada não é a de {PUBLIC}; nada foi alterado");
    }
    keys::register(&root, &public)?;
    let trusted = signature::parse_keys(&crate::read(&root.join(PUBLIC))?);
    keys::prove(&sk, &trusted)?;
    println!("chave pública em {PUBLIC}: {public}");
    println!("teste de assinatura: aceita o texto assinado e recusa o alterado");
    if configure {
        configure_github(&text, &password)?;
    }
    println!("\nFalta:");
    let mut n = 0;
    let mut step = |s: String| {
        n += 1;
        println!("{n}. {s}");
    };
    step(format!(
        "Copie {} e a senha para dois lugares seguros e diferentes, fora deste computador.",
        file.display()
    ));
    if !configure {
        step(format!(
            "Cadastre os secrets: rode de novo com --configure-github ou siga docs/SIGNING.md\n   \
             ({REPOSITORY_URL}/settings/environments)."
        ));
    }
    if !crate::git(&root, &["status", "--porcelain", "--", PUBLIC])?.is_empty() {
        step(format!("Envie a chave pública: git add {PUBLIC}, git commit e git push."));
    }
    step("Confira com `cargo xtask release doctor`.".into());
    Ok(())
}

pub fn gh(args: &[&str]) -> Result<String> {
    let o = Command::new("gh")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("GitHub CLI não encontrado (https://cli.github.com)")?;
    if !o.status.success() {
        bail!("gh {}: {}", args.first().unwrap_or(&""), String::from_utf8_lossy(&o.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Nomes, nunca valores, dos secrets do environment.
pub fn secret_names() -> Result<Vec<String>> {
    let path = format!("repos/{}/environments/{ENVIRONMENT}/secrets?per_page=100", repository());
    Ok(gh(&["api", &path, "--jq", ".secrets[].name"])?.lines().map(String::from).collect())
}

fn configure_github(key: &str, password: &str) -> Result<()> {
    gh(&["auth", "status"]).context("entre com `gh auth login` e rode de novo")?;
    println!("\nVou gravar {KEY} e {PASSWORD} no environment `{ENVIRONMENT}` de {}.", repository());
    if !matches!(ask("Continuar? [s/N]")?.to_lowercase().as_str(), "s" | "sim" | "y" | "yes") {
        println!("nada foi enviado ao GitHub");
        return Ok(());
    }
    let env = format!("repos/{}/environments/{ENVIRONMENT}", repository());
    // Criar de novo apagaria as regras de proteção que já existam.
    if gh(&["api", &env]).is_err() {
        gh(&["api", "-X", "PUT", &env])?;
        println!("environment `{ENVIRONMENT}` criado");
    }
    for (name, value) in [(KEY, key), (PASSWORD, password)] {
        // Pela entrada padrão: um argumento apareceria na lista de processos.
        let mut c = Command::new("gh")
            .args(["secret", "set", name, "--env", ENVIRONMENT, "--repo", repository()])
            .stdin(Stdio::piped())
            .spawn()?;
        c.stdin.take().context("entrada do gh")?.write_all(value.as_bytes())?;
        if !c.wait()?.success() {
            bail!(
                "o GitHub não aceitou {name}. Se o erro acima for 403, o token em uso não tem permissão: \
                 apague as variáveis GH_TOKEN e GITHUB_TOKEN deste terminal, rode `gh auth login --web`, \
                 `gh auth setup-git` e repita este comando"
            );
        }
    }
    let names = secret_names()?;
    if ![KEY, PASSWORD].iter().all(|n| names.iter().any(|x| x == n)) {
        bail!("os secrets não aparecem no environment");
    }
    println!("secrets cadastrados");
    Ok(())
}

fn status() -> Result<()> {
    let root = crate::root();
    let registered = keys::registered(&root)?;
    match registered.len() {
        0 => println!("chave pública: nenhuma em {PUBLIC}; rode `cargo xtask signing setup`"),
        _ => registered.iter().for_each(|k| println!("chave pública: {k}")),
    }
    match default_file() {
        Some(f) if f.exists() => println!("chave privada: {}", f.display()),
        Some(f) => println!("chave privada: não está em {} (pode estar em outra pasta)", f.display()),
        None => {}
    }
    match secret_names() {
        Ok(names) => {
            for n in [KEY, PASSWORD] {
                let there = names.iter().any(|x| x == n);
                println!("secret {n}: {}", if there { "cadastrado" } else { "falta" });
            }
        }
        Err(e) => println!("secrets: não foi possível consultar ({e:#})"),
    }
    Ok(())
}
