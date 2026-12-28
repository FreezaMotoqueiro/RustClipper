//! Consulta das versões publicadas.

use crate::error::{Error, Result};
use crate::http::Http;
use crate::version::{Channel, accepts, parse_tag};
use semver::Version;
use serde::{Deserialize, Serialize};

const PER_PAGE: usize = 30;
const PAGES: usize = 3;
const MAX_ANSWER: u64 = 8 << 20;
/// Notas maiores que isto são cortadas antes de irem para a interface.
const MAX_NOTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    #[serde(alias = "tag_name")]
    pub tag: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default, alias = "body")]
    pub notes: Option<String>,
}

/// Última resposta da API, para repetir a pergunta com o ETag.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cache {
    pub channel: Channel,
    pub etag: Option<String>,
    pub releases: Vec<Release>,
}

/// Maior versão que o canal aceita, sem confiar na ordem recebida.
pub fn newest(releases: &[Release], channel: Channel) -> Option<(Version, &Release)> {
    releases
        .iter()
        .filter(|r| !r.draft && (channel == Channel::Beta || !r.prerelease))
        .filter_map(|r| Some((parse_tag(&r.tag)?, r)))
        .filter(|(v, _)| accepts(channel, v))
        .max_by(|a, b| a.0.cmp(&b.0))
}

/// Atualiza `cache`. Uma falha o deixa como estava.
pub fn refresh(http: &Http, repository: &str, channel: Channel, cache: &mut Cache) -> Result<()> {
    if cache.channel != channel {
        *cache = Cache { channel, ..Default::default() };
    }
    let base = format!("/repos/{repository}/releases");
    let bad = |e: serde_json::Error| Error::Other(format!("resposta do GitHub: {e}"));
    let etag = cache.etag.clone();
    let mut releases: Vec<Release>;
    let new_etag;
    if channel == Channel::Stable {
        match http.api(&format!("{base}/latest"), etag.as_deref(), MAX_ANSWER) {
            Ok(None) => return Ok(()),
            Ok(Some(a)) => {
                releases = vec![serde_json::from_slice(&a.body).map_err(bad)?];
                new_etag = a.etag;
            }
            // É assim que a API diz que nada foi publicado.
            Err(Error::Http(404)) => return Err(Error::NoRelease),
            Err(e) => return Err(e),
        }
    } else {
        let page = |n| format!("{base}?per_page={PER_PAGE}&page={n}");
        let Some(first) = http.api(&page(1), etag.as_deref(), MAX_ANSWER)? else { return Ok(()) };
        releases = serde_json::from_slice(&first.body).map_err(bad)?;
        new_etag = first.etag;
        let mut more = first.more;
        for n in 2..=PAGES {
            if !more {
                break;
            }
            let Some(a) = http.api(&page(n), None, MAX_ANSWER)? else { break };
            releases.extend(serde_json::from_slice::<Vec<Release>>(&a.body).map_err(bad)?);
            more = a.more;
        }
        releases.retain(|r| !r.draft);
        if releases.is_empty() {
            return Err(Error::NoRelease);
        }
        // Só a escolhida é guardada; as notas das demais não interessam.
        let best = newest(&releases, channel).map(|(_, r)| r.clone());
        releases = best.into_iter().collect();
    }
    for r in &mut releases {
        if let Some(n) = &mut r.notes
            && n.len() > MAX_NOTES
        {
            n.truncate(n.floor_char_boundary(MAX_NOTES));
        }
    }
    *cache = Cache { channel, etag: new_etag, releases };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(tag: &str, prerelease: bool, draft: bool) -> Release {
        Release { tag: tag.into(), draft, prerelease, published_at: None, notes: None }
    }

    #[test]
    fn newest_ignores_order_drafts_and_invalid_tags() {
        let list = [
            r("v1.9.0", false, false),
            r("v1.10.0", false, false),
            r("v1.2.0", false, false),
            r("v3.0.0", false, true),
            r("v2.0.0-beta.2", true, false),
            r("v2.0.0-beta.10", true, false),
            r("v9.0.0-nightly.1", true, false),
            r("0.2.0", false, false),
            r("ultima", false, false),
        ];
        let tag = |c| newest(&list, c).unwrap().1.tag.clone();
        assert_eq!(tag(Channel::Stable), "v1.10.0");
        assert_eq!(tag(Channel::Beta), "v2.0.0-beta.10");
        // Marcada como experimental, mesmo com número de versão estável.
        assert!(newest(&[r("v4.0.0", true, false)], Channel::Stable).is_none());
        assert!(newest(&[], Channel::Beta).is_none());
    }

    #[test]
    fn next_versions_are_newer() {
        let v = |s: &str| Version::parse(s).unwrap();
        for (installed, tag) in [("0.2.1", "v0.2.2"), ("0.2.9", "v0.2.10"), ("0.3.0-beta.2", "v0.3.0")] {
            let list = [r(&format!("v{installed}"), false, false), r(tag, false, false)];
            for channel in [Channel::Stable, Channel::Beta] {
                let (found, release) = newest(&list, channel).unwrap();
                assert!(found > v(installed) && release.tag == tag, "{installed} para {tag}");
            }
        }
    }

    #[test]
    fn api_answer_is_understood() {
        let j = r#"{"tag_name":"v1.0.0","draft":false,"prerelease":false,"body":"x","published_at":"2026-12-27T00:00:00Z","outro":1}"#;
        let r: Release = serde_json::from_str(j).unwrap();
        assert_eq!((r.tag.as_str(), r.notes.as_deref()), ("v1.0.0", Some("x")));
        let again: Release = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(again, r);
    }
}
