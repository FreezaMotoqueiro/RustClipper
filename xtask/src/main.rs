//! Manutenção do RustClipper: versões, chaves e artefatos de publicação.
//! Uso: `cargo xtask --help`. O processo completo está em docs/RELEASE.md.

mod artifacts;
mod keys;
mod notes;
mod release;
mod version;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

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
    },
    /// Assina o manifesto e SHA256SUMS com a chave das variáveis de ambiente.
    Sign {
        #[arg(long)]
        dir: PathBuf,
    },
    /// Confere nomes, tamanhos, resumos e assinaturas com a chave embutida.
    Verify {
        #[arg(long)]
        dir: PathBuf,
    },
    /// Escreve as notas da versão atual em Markdown.
    Notes {
        /// Texto gerado pelo GitHub a partir dos pull requests.
        #[arg(long)]
        generated: Option<PathBuf>,
    },
    /// Chaves de assinatura das atualizações.
    Keys {
        #[command(subcommand)]
        action: keys::Action,
    },
}

/// Raiz do repositório, segundo o cargo que executou esta ferramenta.
fn root() -> PathBuf {
    let here = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    PathBuf::from(here).parent().map(PathBuf::from).unwrap_or_default()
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
        Cmd::Manifest { dir, web, partial } => artifacts::manifest(&dir, &web, partial),
        Cmd::Sign { dir } => artifacts::sign(&dir),
        Cmd::Verify { dir } => artifacts::verify(&dir),
        Cmd::Notes { generated } => {
            print!("{}", notes::render(&root(), generated.as_deref())?);
            Ok(())
        }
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
