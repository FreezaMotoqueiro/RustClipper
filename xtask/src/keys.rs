//! Chaves minisign. A privada nunca é gravada dentro do repositório nem
//! mostrada na tela.

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use minisign::{KeyAlgorithm, KeyPair, SecretKey, SecretKeyBox};
use rustclipper_updater::signature;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const KEY: &str = "RUSTCLIPPER_UPDATE_SIGNING_KEY";
pub const PASSWORD: &str = "RUSTCLIPPER_UPDATE_SIGNING_PASSWORD";
const PUBLIC: &str = "crates/rustclipper-updater/keys/release.pub";

#[derive(Subcommand)]
pub enum Action {
    /// Cria um par de chaves protegido por senha.
    Generate {
        /// Onde gravar a chave privada, fora do repositório.
        #[arg(long)]
        output: PathBuf,
        /// Chave de teste, sem senha e sem alterar a chave pública embutida.
        #[arg(long)]
        test: bool,
    },
    /// Assina e confere um texto, para saber se as variáveis de ambiente
    /// correspondem à chave pública embutida.
    Check,
}

pub fn run(a: &Action) -> Result<()> {
    match a {
        Action::Generate { output, test } => generate(output, *test),
        Action::Check => {
            let text = b"RustClipper";
            let sig = sign(text)?;
            signature::verify(text, &sig, &signature::trusted_keys())
                .map_err(|e| anyhow::anyhow!("a chave privada não corresponde a {PUBLIC}: {e}"))?;
            println!("a chave de assinatura corresponde à embutida");
            Ok(())
        }
    }
}

fn generate(output: &Path, test: bool) -> Result<()> {
    let out = std::path::absolute(output)?;
    if out.starts_with(crate::root()) {
        bail!("a chave privada não pode ficar dentro do repositório; escolha outra pasta");
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    // Nunca sobrescreve: perder a chave impede atualizar quem já instalou.
    let mut file = o.open(&out).with_context(|| format!("criando {}", out.display()))?;
    let pair = if test {
        KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)
    } else {
        // Sem senha informada, a biblioteca pergunta duas vezes no terminal.
        KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, None)
    };
    let pair = match pair {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_file(&out);
            return Err(e.into());
        }
    };
    file.write_all(pair.sk.to_box(Some("RustClipper"))?.to_string().as_bytes())?;
    file.sync_all()?;
    let public = pair.pk.to_base64();
    if test {
        println!("{public}");
        return Ok(());
    }
    let p = crate::root().join(PUBLIC);
    let mut text = std::fs::read_to_string(&p)?;
    // Acrescenta: numa troca, a chave antiga ainda vale por uma versão.
    text.push_str(&format!("{public}\n"));
    std::fs::write(&p, text)?;
    println!("chave privada: {}", out.display());
    println!("chave pública acrescentada a {PUBLIC}");
    println!("\nFaltam estes passos:");
    println!("1. Guarde uma cópia da chave privada e da senha fora deste computador.");
    println!("2. Cadastre os secrets {KEY} (o conteúdo do arquivo) e {PASSWORD} no environment `release`.");
    println!("3. Faça o commit de {PUBLIC}.");
    println!("Detalhes em docs/SIGNING.md.");
    Ok(())
}

/// Chave privada das variáveis de ambiente.
fn secret() -> Result<SecretKey> {
    let text = std::env::var(KEY).with_context(|| format!("{KEY} não definida"))?;
    if text.trim().is_empty() {
        bail!("{KEY} está vazia");
    }
    let b = SecretKeyBox::from_string(&text).context("chave privada ilegível")?;
    match std::env::var(PASSWORD).ok().filter(|p| !p.is_empty()) {
        Some(p) => b.into_secret_key(Some(p)).context("senha da chave incorreta"),
        None => b.into_unencrypted_secret_key().with_context(|| format!("{PASSWORD} não definida")),
    }
}

pub fn sign(data: &[u8]) -> Result<String> {
    let sk = secret()?;
    Ok(minisign::sign(None, &sk, data, None, None)?.into_string())
}
