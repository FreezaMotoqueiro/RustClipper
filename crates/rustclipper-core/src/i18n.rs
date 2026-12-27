//! Textos da interface. Cada idioma é um arquivo TOML com as mesmas chaves.

use crate::settings::Language;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ENGLISH: AtomicBool = AtomicBool::new(false);

type Table = HashMap<String, String>;

fn parse(text: &str) -> Table {
    toml::from_str(text).unwrap_or_default()
}

fn tables() -> &'static [Table; 2] {
    static T: OnceLock<[Table; 2]> = OnceLock::new();
    T.get_or_init(|| {
        [parse(include_str!("../locales/pt-BR.toml")), parse(include_str!("../locales/en.toml"))]
    })
}

pub fn set_language(l: Language) {
    let english = match l {
        Language::PtBr => false,
        Language::En => true,
        Language::System => !sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("pt")),
    };
    ENGLISH.store(english, Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Relaxed)
}

/// Texto no idioma atual. Uma chave ausente aparece como a própria chave.
pub fn tr(key: &'static str) -> &'static str {
    tr_or(key).unwrap_or(key)
}

/// Como `tr`, para chaves montadas em tempo de execução.
pub fn tr_dyn(key: &str) -> String {
    tr_or(key).map_or_else(|| key.to_string(), String::from)
}

fn tr_or(key: &str) -> Option<&'static str> {
    tables()[ENGLISH.load(Relaxed) as usize].get(key).map(String::as_str)
}

/// Substitui `{nome}` pelos valores informados.
pub fn tr_with(key: &'static str, args: &[(&str, &str)]) -> String {
    let mut s = tr(key).to_string();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    #[test]
    fn languages_have_the_same_keys() {
        let keys = |t: &Table| t.keys().cloned().collect::<BTreeSet<_>>();
        let [pt, en] = tables();
        assert!(!pt.is_empty());
        let (a, b) = (keys(pt), keys(en));
        assert_eq!(a.symmetric_difference(&b).collect::<Vec<_>>(), Vec::<&String>::new());
    }

    /// Toda chave usada em `tr("...")` no código precisa existir.
    #[test]
    fn every_used_key_exists() {
        fn walk(d: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("i18n.rs") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    for call in ["tr(", "tr_with("] {
                        // Só chaves literais; as montadas em tempo de execução ficam de fora.
                        for key in text.split(call).skip(1).filter_map(|p| p.trim_start().strip_prefix('"')) {
                            out.push(key.split('"').next().unwrap().to_string());
                        }
                    }
                }
            }
        }
        let mut used = vec![];
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut used);
        let missing: BTreeSet<_> = used.iter().filter(|k| !tables()[0].contains_key(*k)).collect();
        assert!(missing.is_empty(), "chaves sem tradução: {missing:?}");
    }
}
