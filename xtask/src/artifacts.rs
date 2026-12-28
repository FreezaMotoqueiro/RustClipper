//! Inventário, manifesto, resumos e assinaturas de uma publicação.

use crate::{keys, version};
use anyhow::{Context, Result, bail};
use rustclipper_updater::manifest::{self, Artifact, Expected, Manifest, asset_url};
use rustclipper_updater::package::file_name;
use rustclipper_updater::{Kind, hash_file, repository, signature};
use semver::Version;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const SUMS: &str = "SHA256SUMS";

/// Versão mais antiga que entende este manifesto e sabe instalar os pacotes.
/// Só muda quando o formato da atualização mudar.
const MINIMUM_UPDATER: Version = Version::new(0, 2, 0);

const KINDS: [(&str, Kind); 6] = [
    ("windows", Kind::Installer),
    ("windows", Kind::Portable),
    ("linux", Kind::Appimage),
    ("linux", Kind::Arch),
    ("linux", Kind::Deb),
    ("linux", Kind::Rpm),
];

fn tarball(v: &Version) -> String {
    format!("RustClipper-{v}-linux-x86_64.tar.gz")
}

/// Pacotes de uma publicação, sem os arquivos gerados a partir deles.
fn packages(v: &Version) -> BTreeSet<String> {
    KINDS.iter().map(|(_, k)| file_name(*k, v)).chain([tarball(v)]).collect()
}

fn present(dir: &Path) -> Result<BTreeMap<String, u64>> {
    let mut m = BTreeMap::new();
    for e in std::fs::read_dir(dir).with_context(|| dir.display().to_string())? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|n| anyhow::anyhow!("nome inválido: {n:?}"))?;
        let meta = e.metadata()?;
        if !meta.is_file() {
            bail!("{name} não é um arquivo");
        }
        m.insert(name, meta.len());
    }
    Ok(m)
}

pub fn manifest(dir: &Path, web: &str, partial: bool) -> Result<()> {
    let v = version::current(&crate::root())?;
    let files = present(dir)?;
    let wanted = packages(&v);
    let names: BTreeSet<String> = files.keys().cloned().collect();
    if let Some(extra) = names.difference(&wanted).next() {
        bail!("arquivo inesperado: {extra}");
    }
    let missing: Vec<_> = wanted.difference(&names).cloned().collect();
    if !partial && !missing.is_empty() {
        bail!("faltam: {}", missing.join(", "));
    }
    // Um pacote vazio ou truncado não pode ser publicado.
    if let Some((n, s)) = files.iter().find(|(_, s)| **s < 100_000) {
        bail!("{n} tem só {s} bytes");
    }
    let tag = format!("v{v}");
    let mut sums = String::new();
    let mut hashes = BTreeMap::new();
    for name in files.keys() {
        let h = hash_file(&dir.join(name))?;
        sums += &format!("{h}  {name}\n");
        hashes.insert(name.clone(), h);
    }
    let artifacts = KINDS
        .iter()
        .map(|(platform, kind)| (*platform, *kind, file_name(*kind, &v)))
        .filter(|(.., f)| files.contains_key(f))
        .map(|(platform, kind, f)| Artifact {
            platform: platform.into(),
            architecture: "x86_64".into(),
            installation_type: kind.id().into(),
            url: asset_url(web, repository(), &tag, &f),
            sha256: hashes[&f].clone(),
            size_bytes: files[&f],
            filename: f,
        })
        .collect();
    let m = Manifest {
        schema_version: manifest::SCHEMA,
        application: rustclipper_updater::APPLICATION.into(),
        channel: if v.pre.is_empty() { "stable" } else { "beta" }.into(),
        published_at: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        repository: repository().into(),
        minimum_updater_version: MINIMUM_UPDATER,
        artifacts,
        tag: tag.clone(),
        version: v,
    };
    let bytes = serde_json::to_vec_pretty(&m)?;
    // O que o programa recusaria não deve nem ser assinado.
    let expected = Expected { repository: repository(), tag: Some(&tag), web };
    manifest::parse(&bytes, &expected).map_err(|e| anyhow::anyhow!("{e}"))?;
    std::fs::write(dir.join(manifest::FILE), &bytes)?;
    sums += &format!("{}  {}\n", hash_file(&dir.join(manifest::FILE))?, manifest::FILE);
    std::fs::write(dir.join(SUMS), sums)?;
    println!("{} pacotes no manifesto, {} arquivos em {SUMS}", m.artifacts.len(), files.len() + 1);
    Ok(())
}

pub fn sign(dir: &Path) -> Result<()> {
    for f in [manifest::FILE, SUMS] {
        let data = std::fs::read(dir.join(f)).with_context(|| f.to_string())?;
        std::fs::write(dir.join(format!("{f}.sig")), keys::sign(&data)?)?;
        println!("{f} assinado");
    }
    Ok(())
}

/// Confere uma pasta com exatamente o que uma publicação deve ter.
pub fn verify(dir: &Path) -> Result<()> {
    let v = version::current(&crate::root())?;
    let mut wanted = packages(&v);
    let sums_sig = format!("{SUMS}.sig");
    wanted.extend([manifest::FILE, manifest::SIGNATURE, SUMS, &sums_sig].map(String::from));
    let files = present(dir)?;
    let names: BTreeSet<String> = files.keys().cloned().collect();
    if names != wanted {
        let list = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
            a.difference(b).cloned().collect::<Vec<_>>().join(", ")
        };
        bail!("faltam [{}], sobram [{}]", list(&wanted, &names), list(&names, &wanted));
    }
    let trusted = signature::trusted_keys();
    let read = |f: &str| std::fs::read(dir.join(f));
    let text = |f: &str| std::fs::read_to_string(dir.join(f));
    let fail = |e: rustclipper_updater::Error| anyhow::anyhow!("{e}");
    signature::verify(&read(SUMS)?, &text(&sums_sig)?, &trusted).map_err(fail)?;
    let mut listed = BTreeSet::new();
    for line in text(SUMS)?.lines() {
        let (hash, name) = line.split_once("  ").context("SHA256SUMS ilegível")?;
        if hash_file(&dir.join(name))? != hash {
            bail!("{name} não confere com {SUMS}");
        }
        listed.insert(name.to_string());
    }
    let mut expected_sums = packages(&v);
    expected_sums.insert(manifest::FILE.into());
    if listed != expected_sums {
        bail!("{SUMS} não lista todos os arquivos");
    }
    let tag = format!("v{v}");
    let expected = Expected { repository: repository(), tag: Some(&tag), web: "https://github.com" };
    let m = manifest::read(&read(manifest::FILE)?, &text(manifest::SIGNATURE)?, &trusted, &expected)
        .map_err(fail)?;
    if m.artifacts.len() != KINDS.len() {
        bail!("o manifesto tem {} pacotes em vez de {}", m.artifacts.len(), KINDS.len());
    }
    for a in &m.artifacts {
        if files.get(&a.filename) != Some(&a.size_bytes) || hash_file(&dir.join(&a.filename))? != a.sha256 {
            bail!("{} não confere com o manifesto", a.filename);
        }
    }
    println!("{} arquivos da versão {v} conferidos", files.len());
    Ok(())
}
