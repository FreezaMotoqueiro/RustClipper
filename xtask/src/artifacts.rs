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
const SUMS_SIGNATURE: &str = "SHA256SUMS.sig";

/// Versão mais antiga que entende este manifesto e sabe instalar os pacotes.
/// Só muda quando o formato da atualização mudar. A 0.1.0 e a 0.2.0 saíram sem
/// instaladores e sem chave, então não há o que atualizar antes desta.
const MINIMUM_UPDATER: Version = FIRST;
/// Primeira versão publicada com instaladores.
pub const FIRST: Version = Version::new(0, 2, 1);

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

/// Cópias com nome fixo, para os botões de download. Só nas versões finais,
/// que são as que `releases/latest` encontra.
pub const ALIASES: [(Kind, &str); 6] = [
    (Kind::Installer, "RustClipper-Setup.exe"),
    (Kind::Portable, "RustClipper-Windows-Portable.zip"),
    (Kind::Appimage, "RustClipper-x86_64.AppImage"),
    (Kind::Arch, "rustclipper-x86_64.pkg.tar.zst"),
    (Kind::Deb, "rustclipper_amd64.deb"),
    (Kind::Rpm, "rustclipper-x86_64.rpm"),
];

/// Cópia e original de cada nome fixo.
fn aliases(v: &Version) -> Vec<(String, String)> {
    let all = ALIASES.iter().map(|(k, a)| (a.to_string(), file_name(*k, v)));
    if v.pre.is_empty() { all.collect() } else { vec![] }
}

/// Assinatura GPG do pacote do Arch, quando há uma chave GPG configurada.
fn arch_signature(v: &Version) -> String {
    format!("{}.sig", file_name(Kind::Arch, v))
}

/// Tudo o que uma publicação deve ter.
fn assets(v: &Version) -> BTreeSet<String> {
    let mut s = packages(v);
    s.extend(aliases(v).into_iter().map(|(a, _)| a));
    s.extend([manifest::FILE, manifest::SIGNATURE, SUMS, SUMS_SIGNATURE].map(String::from));
    s
}

pub fn list() -> Result<()> {
    let v = version::current(&crate::root())?;
    assets(&v).iter().for_each(|a| println!("{a}"));
    println!("opcional {}", arch_signature(&v));
    Ok(())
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

/// Data da publicação. O workflow usa a do commit, para uma nova tentativa gerar
/// o mesmo manifesto.
fn date() -> Result<chrono::DateTime<chrono::Utc>> {
    match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(s) => chrono::DateTime::from_timestamp(s.parse()?, 0).context("SOURCE_DATE_EPOCH inválida"),
        Err(_) => Ok(chrono::Utc::now()),
    }
}

pub fn manifest(dir: &Path, web: &str, partial: bool, tag: Option<String>) -> Result<()> {
    let v = version::current(&crate::root())?;
    let mut files = present(dir)?;
    let mut wanted = packages(&v);
    if files.contains_key(&arch_signature(&v)) {
        wanted.insert(arch_signature(&v));
    }
    let names: BTreeSet<String> = files.keys().cloned().collect();
    if let Some(extra) = names.difference(&wanted).next() {
        bail!("arquivo inesperado: {extra}");
    }
    let missing: Vec<_> = wanted.difference(&names).cloned().collect();
    if !partial && !missing.is_empty() {
        bail!("faltam: {}", missing.join(", "));
    }
    // Um pacote vazio ou truncado não pode ser publicado.
    if let Some((n, s)) = files.iter().find(|(n, s)| **s < 100_000 && !n.ends_with(".sig")) {
        bail!("{n} tem só {s} bytes");
    }
    let tag = tag.unwrap_or_else(|| crate::history::tag_name(&v));
    if !partial {
        for (alias, original) in aliases(&v) {
            std::fs::copy(dir.join(&original), dir.join(&alias))?;
            files.insert(alias, files[&original]);
        }
    }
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
        published_at: date()?.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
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

pub fn sign(dir: &Path, test_key: bool) -> Result<()> {
    let sign = keys::signer(test_key)?;
    for f in [manifest::FILE, SUMS] {
        let data = std::fs::read(dir.join(f)).with_context(|| f.to_string())?;
        std::fs::write(dir.join(format!("{f}.sig")), sign(&data)?)?;
        println!("{f} assinado");
    }
    Ok(())
}

/// Confere uma pasta com exatamente o que uma publicação deve ter.
pub fn verify(dir: &Path, tag: Option<String>) -> Result<()> {
    let v = version::current(&crate::root())?;
    let mut wanted = assets(&v);
    let files = present(dir)?;
    if files.contains_key(&arch_signature(&v)) {
        wanted.insert(arch_signature(&v));
    }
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
    signature::verify(&read(SUMS)?, &text(SUMS_SIGNATURE)?, &trusted).map_err(fail)?;
    let mut listed = BTreeMap::new();
    for line in text(SUMS)?.lines() {
        let (hash, name) = line.split_once("  ").context("SHA256SUMS ilegível")?;
        if hash_file(&dir.join(name))? != hash {
            bail!("{name} não confere com {SUMS}");
        }
        listed.insert(name.to_string(), hash.to_string());
    }
    let unlisted = [manifest::SIGNATURE, SUMS, SUMS_SIGNATURE];
    if !listed.keys().eq(wanted.iter().filter(|n| !unlisted.contains(&n.as_str()))) {
        bail!("{SUMS} não lista todos os arquivos");
    }
    for (alias, original) in aliases(&v) {
        if listed[&alias] != listed[&original] {
            bail!("{alias} não é uma cópia de {original}");
        }
    }
    let tag = tag.unwrap_or_else(|| crate::history::tag_name(&v));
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
