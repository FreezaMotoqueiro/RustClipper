//! Chaves minisign. A privada nunca é gravada dentro do repositório nem
//! mostrada na tela.

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey, SecretKeyBox};
use rustclipper_updater::signature;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const KEY: &str = "RUSTCLIPPER_UPDATE_SIGNING_KEY";
pub const PASSWORD: &str = "RUSTCLIPPER_UPDATE_SIGNING_PASSWORD";
pub const PUBLIC: &str = "crates/rustclipper-updater/keys/release.pub";
/// Marca no arquivo das chaves descartáveis.
const TEST_COMMENT: &str = "RustClipper TESTE";

#[derive(Subcommand)]
pub enum Action {
    /// Cria um par de chaves protegido por senha. Na primeira vez, prefira
    /// `cargo xtask signing setup`; isto serve para trocar a chave.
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
    Check {
        /// Aceita uma chave descartável. Uma publicação nunca usa isto.
        #[arg(long)]
        test_key: bool,
    },
}

pub fn run(a: &Action) -> Result<()> {
    match a {
        Action::Generate { output, test: true } => generate_test(output),
        Action::Generate { output, test: false } => {
            let password = new_password()?;
            let public = create(output, password)?;
            // Acrescenta: numa troca, a chave antiga ainda vale por uma versão.
            register(&crate::root(), &public)?;
            println!("chave privada: {}", output.display());
            println!("chave pública acrescentada a {PUBLIC}");
            println!("Os próximos passos da troca estão em docs/SIGNING.md.");
            Ok(())
        }
        Action::Check { test_key } => {
            prove(&secret(*test_key)?, &signature::trusted_keys())?;
            println!("a chave de assinatura corresponde à embutida");
            Ok(())
        }
    }
}

/// Assina e confere um texto, e confere que um texto alterado é recusado.
pub fn prove(sk: &SecretKey, trusted: &[minisign_verify::PublicKey]) -> Result<()> {
    if trusted.is_empty() {
        bail!("{PUBLIC} não tem nenhuma chave pública; rode `cargo xtask signing setup`");
    }
    let sig = sign_with(sk, b"RustClipper")?;
    signature::verify(b"RustClipper", &sig, trusted)
        .map_err(|e| anyhow::anyhow!("a chave privada não corresponde a {PUBLIC}: {e}"))?;
    if signature::verify(b"RustClipper!", &sig, trusted).is_ok() {
        bail!("a verificação aceitou um texto alterado");
    }
    Ok(())
}

/// Pede uma senha nova duas vezes, sem mostrá-la.
pub fn new_password() -> Result<String> {
    if let Some(p) = std::env::var(PASSWORD).ok().filter(|p| !p.is_empty()) {
        return check_password(p);
    }
    let p =
        check_password(rpassword::prompt_password("Senha nova para a chave (não aparece ao digitar): ")?)?;
    if rpassword::prompt_password("Repita a senha: ")? != p {
        bail!("as senhas são diferentes; nada foi criado");
    }
    Ok(p)
}

fn check_password(p: String) -> Result<String> {
    if p.chars().count() < 12 {
        bail!("use uma senha com pelo menos 12 caracteres; nada foi criado");
    }
    Ok(p)
}

/// Senha de uma chave que já existe.
pub fn password() -> Result<String> {
    match std::env::var(PASSWORD).ok().filter(|p| !p.is_empty()) {
        Some(p) => Ok(p),
        None => Ok(rpassword::prompt_password("Senha da chave: ")?),
    }
}

/// A pasta serve para guardar a chave privada? Devolve o caminho absoluto.
pub fn safe_place(file: &Path) -> Result<PathBuf> {
    let out = std::path::absolute(file)?;
    // Resolve links nas pastas que já existem, para um atalho não enganar.
    let real = out.ancestors().find_map(|a| {
        let c = std::fs::canonicalize(a).ok()?;
        Some(c.join(out.strip_prefix(a).ok()?))
    });
    let real = real.unwrap_or_else(|| out.clone());
    let root = std::fs::canonicalize(crate::root())?;
    if out.starts_with(&root) || real.starts_with(&root) {
        bail!("a chave privada não pode ficar dentro do repositório; escolha outra pasta");
    }
    let shared = ["onedrive", "dropbox", "google drive", "googledrive", "icloud", "nextcloud", "public"];
    for part in real.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()) {
        if shared.iter().any(|s| part.starts_with(s)) {
            bail!("{} parece ser uma pasta pública ou sincronizada; escolha outra", real.display());
        }
    }
    Ok(out)
}

/// Grava sem sobrescrever e só para o dono: perder a chave impede atualizar
/// quem já instalou.
fn write_private(file: &Path, sk: &SecretKey, comment: &str) -> Result<()> {
    let text = sk.to_box(Some(comment))?.to_string();
    if let Some(d) = file.parent() {
        let new = !d.exists();
        std::fs::create_dir_all(d)?;
        #[cfg(unix)]
        if new {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))?;
        }
        let _ = new;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(file).with_context(|| format!("criando {}", file.display()))?;
    restrict(file)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    Ok(())
}

/// No Windows, retira as permissões herdadas da pasta.
fn restrict(file: &Path) -> Result<()> {
    if cfg!(windows) {
        let user = std::env::var("USERNAME").context("USERNAME não definida")?;
        let s = std::process::Command::new("icacls")
            .arg(file)
            .args(["/inheritance:r", "/grant:r", &format!("{user}:F")])
            .stdout(std::process::Stdio::null())
            .status()?;
        if !s.success() {
            bail!("não foi possível restringir o acesso a {}", file.display());
        }
    }
    Ok(())
}

/// Cria a chave privada e devolve a pública.
pub fn create(output: &Path, password: String) -> Result<String> {
    let out = safe_place(output)?;
    if out.exists() {
        bail!("{} já existe e não será sobrescrito", out.display());
    }
    let pair = KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, Some(password))?;
    write_private(&out, &pair.sk, "RustClipper")?;
    Ok(pair.pk.to_base64())
}

fn generate_test(output: &Path) -> Result<()> {
    let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)?;
    write_private(&safe_place(output)?, &pair.sk, TEST_COMMENT)?;
    println!("{}", pair.pk.to_base64());
    Ok(())
}

/// Chaves públicas do arquivo, que pode ter mudado depois da compilação.
pub fn registered(root: &Path) -> Result<Vec<String>> {
    let t = std::fs::read_to_string(root.join(PUBLIC))?;
    Ok(t.lines().map(str::trim).filter(|l| l.starts_with("RW")).map(String::from).collect())
}

pub fn register(root: &Path, public: &str) -> Result<()> {
    if registered(root)?.iter().any(|k| k == public) {
        return Ok(());
    }
    let p = root.join(PUBLIC);
    let mut text = std::fs::read_to_string(&p)?;
    text.push_str(&format!("{public}\n"));
    std::fs::write(&p, text)?;
    Ok(())
}

pub fn public_of(sk: &SecretKey) -> Result<String> {
    Ok(PublicKey::from_secret_key(sk)?.to_base64())
}

/// Abre uma chave protegida por senha. Chaves sem senha são só de teste.
pub fn open(text: &str, password: impl FnOnce() -> Result<String>) -> Result<SecretKey> {
    let read = || SecretKeyBox::from_string(text).context("chave privada ilegível");
    if is_test(text)? {
        bail!("esta chave não tem senha, então é de teste e não pode assinar uma versão oficial");
    }
    read()?.into_secret_key(Some(password()?)).context("senha da chave incorreta")
}

fn is_test(text: &str) -> Result<bool> {
    let b = SecretKeyBox::from_string(text).context("chave privada ilegível")?;
    Ok(text.contains(TEST_COMMENT) || b.into_unencrypted_secret_key().is_ok())
}

/// Chave privada das variáveis de ambiente.
fn secret(test_key: bool) -> Result<SecretKey> {
    let text = std::env::var(KEY).with_context(|| format!("{KEY} não definida"))?;
    if text.trim().is_empty() {
        bail!("{KEY} está vazia; cadastre o secret no environment `release` (docs/SIGNING.md)");
    }
    if test_key && is_test(&text)? {
        return Ok(SecretKeyBox::from_string(&text)?.into_unencrypted_secret_key()?);
    }
    open(&text, || {
        std::env::var(PASSWORD)
            .ok()
            .filter(|p| !p.is_empty())
            .with_context(|| format!("{PASSWORD} não definida"))
    })
}

fn sign_with(sk: &SecretKey, data: &[u8]) -> Result<String> {
    Ok(minisign::sign(None, sk, data, None, None)?.into_string())
}

/// Assina vários textos abrindo a chave uma vez só.
pub fn signer(test_key: bool) -> Result<impl Fn(&[u8]) -> Result<String>> {
    let sk = secret(test_key)?;
    // Uma chave trocada só seria notada por quem tentasse atualizar.
    prove(&sk, &signature::trusted_keys()).or_else(|e| if test_key { Ok(()) } else { Err(e) })?;
    Ok(move |data: &[u8]| sign_with(&sk, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_keys_are_encrypted_and_outside_the_repository() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("privada/a.key");
        let public = create(&f, "uma senha comprida".into()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(f.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert!(create(&f, "outra senha comprida".into()).is_err(), "nunca sobrescreve");
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(open(&text, || Ok("senha errada".into())).is_err());
        let sk = open(&text, || Ok("uma senha comprida".into())).unwrap();
        assert_eq!(public_of(&sk).unwrap(), public);
        let trusted = signature::parse_keys(&public);
        prove(&sk, &trusted).unwrap();
        assert!(prove(&sk, &[]).is_err(), "chave pública vazia");

        assert!(safe_place(&crate::root().join("target/x.key")).is_err());
        assert!(safe_place(&d.path().join("OneDrive - Eu/x.key")).is_err());
        assert!(check_password("curta".into()).is_err());
        #[cfg(unix)]
        {
            let link = d.path().join("atalho");
            std::os::unix::fs::symlink(crate::root(), &link).unwrap();
            assert!(safe_place(&link.join("x.key")).is_err(), "link para o repositório");
        }
    }

    #[test]
    fn test_keys_never_sign_a_release() {
        let k = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        for comment in [TEST_COMMENT, "RustClipper"] {
            let text = k.sk.to_box(Some(comment)).unwrap().to_string();
            assert!(is_test(&text).unwrap());
            assert!(open(&text, || Ok(String::new())).is_err());
        }
    }

    #[test]
    fn public_keys_are_added_once() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join(PUBLIC).parent().unwrap()).unwrap();
        std::fs::write(d.path().join(PUBLIC), "# comentário\n").unwrap();
        let k = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap().pk.to_base64();
        register(d.path(), &k).unwrap();
        register(d.path(), &k).unwrap();
        assert_eq!(registered(d.path()).unwrap(), [k]);
    }
}
