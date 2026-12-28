//! Manutenção do RustClipper: versões, chaves e artefatos de publicação.
//! Uso: `cargo xtask --help`. O processo completo está em docs/RELEASE.md.

mod artifacts;
mod doctor;
mod history;
mod keys;
mod notes;
mod release;
mod signing;
mod version;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[derive(Parser)]
#[command(name = "cargo xtask", bin_name = "cargo xtask")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Prepara uma versão: números, histórico, conferências, commit e tag.
    Release(release::Args),
    /// Mostra a versão atual no formato pedido.
    Version {
        #[arg(value_enum, default_value = "semver")]
        format: version::Format,
    },
    /// Muda a versão em todos os arquivos, sem commit.
    SetVersion { version: semver::Version },
    /// Confere se uma tag pode ser publicada a partir deste código.
    VerifyTag { tag: String },
    /// Confere se todos os arquivos citam a mesma versão.
    CheckVersions,
    /// Gera update-manifest.json e SHA256SUMS a partir dos arquivos reais.
    Manifest {
        #[arg(long)]
        dir: PathBuf,
        /// Início dos endereços; só os testes locais usam outro.
        #[arg(long, default_value = "https://github.com")]
        web: String,
        /// Aceita um conjunto incompleto de pacotes, em testes locais.
        #[arg(long)]
        partial: bool,
        /// Tag da publicação, quando não é a padrão (`v` e a versão).
        #[arg(long)]
        tag: Option<String>,
    },
    /// Assina o manifesto e SHA256SUMS com a chave das variáveis de ambiente.
    Sign {
        #[arg(long)]
        dir: PathBuf,
        /// Aceita uma chave descartável, em testes.
        #[arg(long)]
        test_key: bool,
    },
    /// Lista os arquivos que uma publicação desta versão deve ter.
    Assets,
    /// Confere nomes, tamanhos, resumos e assinaturas com a chave embutida.
    Verify {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        tag: Option<String>,
    },
    /// Escreve as notas da versão atual em Markdown.
    Notes {
        /// Texto gerado pelo GitHub a partir dos pull requests.
        #[arg(long)]
        generated: Option<PathBuf>,
        #[arg(long)]
        tag: Option<String>,
        /// Lista com os arquivos realmente enviados, um por linha.
        #[arg(long)]
        assets: Option<PathBuf>,
        /// O instalador do Windows tem assinatura digital.
        #[arg(long)]
        windows_signed: bool,
    },
    /// Chaves de assinatura das atualizações.
    Keys {
        #[command(subcommand)]
        action: keys::Action,
    },
    /// Configuração inicial da assinatura.
    Signing {
        #[command(subcommand)]
        action: signing::Action,
    },
}

/// Raiz do repositório, segundo o cargo que executou esta ferramenta.
/// Texto de um arquivo do repositório. O Git para Windows grava com CRLF, e as
/// comparações esperam LF.
fn read(path: &std::path::Path) -> std::io::Result<String> {
    Ok(std::fs::read_to_string(path)?.replace("\r\n", "\n"))
}

fn root() -> PathBuf {
    let here = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    PathBuf::from(here).parent().map(PathBuf::from).unwrap_or_default()
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let o = Command::new("git").args(args).current_dir(root).output()?;
    if !o.status.success() {
        bail!("git {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Cmd::Release(a) => release::run(&a),
        Cmd::Version { format } => {
            println!("{}", format.apply(&version::current(&root())?));
            Ok(())
        }
        Cmd::SetVersion { version } => version::set(&root(), &version),
        Cmd::VerifyTag { tag } => version::verify_tag(&root(), &tag),
        Cmd::CheckVersions => version::check(&root()),
        Cmd::Manifest { dir, web, partial, tag } => artifacts::manifest(&dir, &web, partial, tag),
        Cmd::Sign { dir, test_key } => artifacts::sign(&dir, test_key),
        Cmd::Assets => artifacts::list(),
        Cmd::Verify { dir, tag } => artifacts::verify(&dir, tag),
        Cmd::Notes { generated, tag, assets, windows_signed } => {
            let o = notes::Options { generated, tag, assets, windows_signed };
            print!("{}", notes::render(&root(), &o)?);
            Ok(())
        }
        Cmd::Signing { action } => signing::run(&action),
        Cmd::Keys { action } => keys::run(&action),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e:#}");
            ExitCode::FAILURE
        }
    }
}
