//! Manifesto que descreve os pacotes de uma versão.
//!
//! A assinatura é conferida sobre os bytes recebidos antes de qualquer campo
//! ser usado.

use crate::error::{Error, Result};
use crate::signature;
use minisign_verify::PublicKey;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const FILE: &str = "update-manifest.json";
pub const SIGNATURE: &str = "update-manifest.json.sig";
pub const SCHEMA: u32 = 1;
pub const MAX_BYTES: u64 = 256 * 1024;
pub const MAX_PACKAGE: u64 = 1 << 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub application: String,
    pub version: Version,
    pub tag: String,
    pub channel: String,
    pub published_at: String,
    pub repository: String,
    /// Versão instalada mais antiga que sabe aplicar esta atualização.
    pub minimum_updater_version: Version,
    pub artifacts: Vec<Artifact>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Artifact {
    pub platform: String,
    pub architecture: String,
    pub installation_type: String,
    pub filename: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

/// O que o manifesto precisa dizer para ser aceito.
pub struct Expected<'a> {
    pub repository: &'a str,
    /// Tag consultada; `None` ao reler um manifesto já baixado.
    pub tag: Option<&'a str>,
    /// Início dos endereços: `https://github.com`.
    pub web: &'a str,
}

/// Endereço oficial de um arquivo anexado a uma versão.
pub fn asset_url(web: &str, repository: &str, tag: &str, file: &str) -> String {
    format!("{web}/{repository}/releases/download/{tag}/{file}")
}

pub fn safe_name(name: &str) -> bool {
    (1..=160).contains(&name.len())
        && !name.starts_with(['.', '-'])
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

pub fn read(bytes: &[u8], sig: &str, keys: &[PublicKey], expected: &Expected) -> Result<Manifest> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    signature::verify(bytes, sig, keys)?;
    parse(bytes, expected)
}

/// Confere a estrutura e a coerência. Não substitui a assinatura.
pub fn parse(bytes: &[u8], expected: &Expected) -> Result<Manifest> {
    let bad = |s: String| Error::ManifestInvalid(s);
    #[derive(Deserialize)]
    struct Head {
        schema_version: u32,
    }
    let head: Head = serde_json::from_slice(bytes).map_err(|e| bad(e.to_string()))?;
    if head.schema_version != SCHEMA {
        return Err(bad(format!("formato {} desconhecido", head.schema_version)));
    }
    let m: Manifest = serde_json::from_slice(bytes).map_err(|e| bad(e.to_string()))?;
    if m.application != crate::APPLICATION {
        return Err(bad(format!("aplicativo {}", m.application)));
    }
    if m.repository != expected.repository {
        return Err(bad(format!("repositório {}", m.repository)));
    }
    if expected.tag.is_some_and(|t| t != m.tag) || crate::parse_tag(&m.tag).as_ref() != Some(&m.version) {
        return Err(bad(format!("versão {} na tag {}", m.version, m.tag)));
    }
    if m.channel != if m.version.pre.is_empty() { "stable" } else { "beta" } {
        return Err(bad(format!("canal {}", m.channel)));
    }
    let (mut targets, mut names) = (HashSet::new(), HashSet::new());
    for a in &m.artifacts {
        if !targets.insert((&a.platform, &a.architecture, &a.installation_type)) || !names.insert(&a.filename)
        {
            return Err(bad(format!("{} repetido", a.filename)));
        }
        if !safe_name(&a.filename) {
            return Err(bad("nome de arquivo inválido".into()));
        }
        if a.url != asset_url(expected.web, expected.repository, &m.tag, &a.filename) {
            return Err(bad(format!("endereço {}", a.url)));
        }
        if a.sha256.len() != 64 || !a.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(bad(format!("resumo de {}", a.filename)));
        }
        if !(1..=MAX_PACKAGE).contains(&a.size_bytes) {
            return Err(bad(format!("tamanho de {}", a.filename)));
        }
    }
    if m.artifacts.is_empty() {
        return Err(bad("sem pacotes".into()));
    }
    Ok(m)
}

impl Manifest {
    pub fn select(&self, platform: &str, architecture: &str, kind: &str) -> Option<&Artifact> {
        self.artifacts
            .iter()
            .find(|a| a.platform == platform && a.architecture == architecture && a.installation_type == kind)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const EXPECTED: Expected =
        Expected { repository: "o/r", tag: Some("v1.2.0"), web: "https://github.com" };

    pub fn sample() -> Manifest {
        let artifact = |platform: &str, kind: &str, file: &str| Artifact {
            platform: platform.into(),
            architecture: "x86_64".into(),
            installation_type: kind.into(),
            filename: file.into(),
            url: asset_url("https://github.com", "o/r", "v1.2.0", file),
            sha256: "a".repeat(64),
            size_bytes: 10,
        };
        Manifest {
            schema_version: 1,
            application: "RustClipper".into(),
            version: Version::new(1, 2, 0),
            tag: "v1.2.0".into(),
            channel: "stable".into(),
            published_at: "2026-12-27T18:00:00Z".into(),
            repository: "o/r".into(),
            minimum_updater_version: Version::new(0, 2, 0),
            artifacts: vec![
                artifact("windows", "installer", "a-setup.exe"),
                artifact("windows", "portable", "a.zip"),
                artifact("linux", "appimage", "a.AppImage"),
            ],
        }
    }

    fn check(m: &Manifest) -> Result<Manifest> {
        parse(&serde_json::to_vec(m).unwrap(), &EXPECTED)
    }

    #[test]
    fn valid_manifest_selects_by_declared_target() {
        let m = check(&sample()).unwrap();
        assert_eq!(m.select("linux", "x86_64", "appimage").unwrap().filename, "a.AppImage");
        assert_eq!(m.select("windows", "x86_64", "portable").unwrap().filename, "a.zip");
        assert!(m.select("linux", "aarch64", "appimage").is_none());
        assert!(m.select("linux", "x86_64", "installer").is_none());
    }

    #[test]
    fn inconsistent_manifests_are_rejected() {
        type Change = fn(&mut Manifest);
        let cases: [(&str, Change); 15] = [
            ("formato", |m| m.schema_version = 2),
            ("aplicativo", |m| m.application = "Outro".into()),
            ("repositório", |m| m.repository = "fork/r".into()),
            ("tag", |m| m.tag = "v1.3.0".into()),
            ("versão", |m| m.version = Version::new(1, 3, 0)),
            ("canal", |m| m.channel = "beta".into()),
            ("vazio", |m| m.artifacts.clear()),
            ("repetido", |m| m.artifacts[1].installation_type = "installer".into()),
            ("nome repetido", |m| {
                m.artifacts[1] = Artifact { platform: "x".into(), ..m.artifacts[0].clone() }
            }),
            ("outro servidor", |m| m.artifacts[0].url = "https://exemplo.com/a-setup.exe".into()),
            ("sem TLS", |m| m.artifacts[0].url = m.artifacts[0].url.replace("https", "http")),
            ("caminho", |m| m.artifacts[0].filename = "../a.exe".into()),
            ("resumo", |m| m.artifacts[0].sha256 = "A".repeat(64)),
            ("tamanho zero", |m| m.artifacts[0].size_bytes = 0),
            ("tamanho", |m| m.artifacts[0].size_bytes = MAX_PACKAGE + 1),
        ];
        for (name, change) in cases {
            let mut m = sample();
            change(&mut m);
            assert!(matches!(check(&m), Err(Error::ManifestInvalid(_))), "{name}");
        }
        assert!(parse(b"{}", &EXPECTED).is_err());
        assert!(parse(b"nada", &EXPECTED).is_err());
    }

    #[test]
    fn unsigned_or_huge_manifests_are_rejected_before_parsing() {
        let k = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        let keys = signature::parse_keys(&k.pk.to_base64());
        let bytes = serde_json::to_vec(&sample()).unwrap();
        let sig = minisign::sign(None, &k.sk, bytes.as_slice(), None, None).unwrap().into_string();
        assert!(read(&bytes, &sig, &keys, &EXPECTED).is_ok());
        let reformatted = serde_json::to_vec_pretty(&sample()).unwrap();
        assert!(matches!(read(&reformatted, &sig, &keys, &EXPECTED), Err(Error::Signature(_))));
        let huge = vec![b' '; MAX_BYTES as usize + 1];
        assert!(matches!(read(&huge, &sig, &keys, &EXPECTED), Err(Error::TooLarge)));
    }
}
