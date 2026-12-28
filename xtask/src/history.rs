//! Versões que já existem como tag, com ou sem o `v` das primeiras.

use anyhow::{Result, bail};
use rustclipper_updater::{REPOSITORY_URL, parse_tag};
use semver::Version;
use std::collections::BTreeMap;
use std::path::Path;

/// Texto que `release --old-line` grava na tag para o GitHub aceitar uma
/// versão menor que a mais nova.
pub const OLD_LINE: &str = "Correção de uma linha antiga";

/// Nome de uma versão nova. As antigas podem não ter o `v`.
pub fn tag_name(v: &Version) -> String {
    format!("v{v}")
}

/// Versão e as tags que a representam.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct History(pub BTreeMap<Version, Vec<String>>);

impl History {
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut h = Self::default();
        for n in names {
            if let Some(v) = parse_tag(n) {
                let tags = h.0.entry(v).or_default();
                if !tags.iter().any(|t| t == n) {
                    tags.push(n.into());
                }
            }
        }
        h
    }

    /// Tags deste computador.
    pub fn local(root: &Path) -> Result<Self> {
        Ok(Self::from_names(crate::git(root, &["tag", "--list"])?.lines()))
    }

    /// Tags deste computador e do GitHub.
    pub fn all(root: &Path) -> Result<Self> {
        let local = crate::git(root, &["tag", "--list"])?;
        let remote = crate::git(root, &["ls-remote", "--tags", "--refs", "origin"])?;
        let remote = remote.lines().filter_map(|l| l.split_once("refs/tags/").map(|(_, t)| t));
        Ok(Self::from_names(local.lines().chain(remote)))
    }

    pub fn newest(&self) -> Option<&Version> {
        self.0.keys().next_back()
    }
    pub fn newest_stable(&self) -> Option<&Version> {
        self.0.keys().rev().find(|v| v.pre.is_empty())
    }

    /// Recusa versões repetidas, inclusive a mesma com e sem `v`, e menores.
    /// `own` é a tag que está sendo publicada, quando já existe.
    pub fn check(&self, new: &Version, own: Option<&str>, old_line: bool) -> Result<()> {
        let same: Vec<_> =
            self.0.get(new).into_iter().flatten().filter(|t| Some(t.as_str()) != own).collect();
        if let Some(t) = same.first() {
            bail!("a versão {new} já existe na tag {t}; publique um número novo");
        }
        let others = || self.0.keys().filter(|v| *v != new);
        if let Some(top) = others().filter(|v| v.pre.is_empty()).max().filter(|top| new < *top) {
            if !old_line {
                bail!(
                    "{new} é menor que a versão {top}, que já existe. Para corrigir uma linha antiga de \
                     propósito, use `cargo xtask release --version {new} --old-line`"
                );
            }
            if let Some(v) = others().filter(|v| (v.major, v.minor) == (new.major, new.minor)).max()
                && new < v
            {
                bail!("{new} é menor que {v}, da mesma linha");
            }
        }
        Ok(())
    }
}

pub fn page(tag: &str) -> String {
    format!("{REPOSITORY_URL}/releases/tag/{tag}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn tags_with_and_without_prefix_are_the_same_version() {
        let h = History::from_names(["0.1.0", "0.2.0", "v0.2.0", "v0.3.0-beta.1", "nada", "v1"]);
        assert_eq!(h.0.len(), 3);
        assert_eq!(h.0[&v("0.2.0")], ["0.2.0", "v0.2.0"]);
        assert_eq!(h.newest(), Some(&v("0.3.0-beta.1")));
        assert_eq!(h.newest_stable(), Some(&v("0.2.0")));
    }

    #[test]
    fn repeated_and_lower_versions_are_refused() {
        let h = History::from_names(["0.1.0", "0.2.0", "0.2.9"]);
        assert!(h.check(&v("0.2.0"), None, false).is_err());
        assert!(h.check(&v("0.2.0"), Some("v0.2.0"), true).is_err(), "0.2.0 e v0.2.0");
        assert!(h.check(&v("0.2.9"), Some("0.2.9"), false).is_ok(), "a própria tag");
        assert!(h.check(&v("0.2.10"), None, false).is_ok(), "comparação numérica");
        assert!(h.check(&v("0.1.1"), None, false).is_err());
        assert!(h.check(&v("0.1.1"), None, true).is_ok());
        assert!(h.check(&v("0.2.1"), None, true).is_err(), "menor que 0.2.9");
        assert!(h.check(&v("0.3.0-beta.1"), None, false).is_ok());
    }
}
