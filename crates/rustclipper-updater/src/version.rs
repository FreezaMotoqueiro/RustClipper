//! Tags, canais e a regra que decide se uma versão pode ser oferecida.

use semver::Version;

pub use rustclipper_core::settings::UpdateChannel as Channel;

/// Aceita `vMAJOR.MINOR.PATCH[-pré]` e a forma antiga, sem o `v`, das primeiras
/// versões. Metadados de compilação são recusados porque não participam da
/// comparação.
pub fn parse_tag(tag: &str) -> Option<Version> {
    let v = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    v.build.is_empty().then_some(v)
}

/// O canal recebe esta versão?
pub fn accepts(channel: Channel, v: &Version) -> bool {
    if v.pre.is_empty() {
        return true;
    }
    let kind = v.pre.as_str().split('.').next().unwrap_or_default();
    channel == Channel::Beta
        && (matches!(kind, "beta" | "rc") || cfg!(feature = "test-server") && kind == "test")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(v("1.10.0") > v("1.9.0"));
        assert!(v("1.0.0") > v("1.0.0-beta.5"));
        assert!(v("1.0.0-beta.10") > v("1.0.0-beta.9"));
        assert!(v("1.0.0-rc.1") > v("1.0.0-beta.9"));
    }

    #[test]
    fn only_strict_tags_are_accepted() {
        assert_eq!(parse_tag("v1.2.3"), Some(v("1.2.3")));
        assert_eq!(parse_tag("v1.3.0-beta.1"), Some(v("1.3.0-beta.1")));
        assert_eq!(parse_tag("0.2.0"), Some(v("0.2.0")));
        for bad in ["v1.2", "v01.2.3", "V1.2.3", "v1.2.3+x", "v1.2.3 ", "vv1.2.3", "release", "", "v"] {
            assert_eq!(parse_tag(bad), None, "{bad}");
        }
    }

    #[test]
    fn stable_never_receives_prereleases() {
        for p in ["1.0.0-alpha.1", "1.0.0-beta.1", "1.0.0-rc.1", "1.0.0-nightly.20270101"] {
            assert!(!accepts(Channel::Stable, &v(p)), "{p}");
        }
        assert!(accepts(Channel::Stable, &v("1.0.0")));
        assert!(accepts(Channel::Beta, &v("1.0.0")));
        assert!(accepts(Channel::Beta, &v("1.0.0-beta.1")));
        assert!(accepts(Channel::Beta, &v("1.0.0-rc.2")));
        assert!(!accepts(Channel::Beta, &v("1.0.0-alpha.1")));
        assert!(!accepts(Channel::Beta, &v("1.0.0-nightly.1")));
    }
}
