//! Nomes e pastas das mídias: `<raiz>/<jogo>/<tipo>/<modelo de nome>.<ext>`.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_TEMPLATE: &str = "{game}_{date}_{time}_{type}";
pub const DESKTOP: &str = "Desktop";
const MAX_COMPONENT: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Recording,
    Replay,
    Edited,
    Screenshot,
    Gif,
}

impl MediaKind {
    pub const ALL: [Self; 5] =
        [Self::Recording, Self::Replay, Self::Edited, Self::Screenshot, Self::Gif];

    pub fn folder(self) -> &'static str {
        match self {
            Self::Recording => "Recordings",
            Self::Replay => "Replays",
            Self::Edited => "Edited",
            Self::Screenshot => "Screenshots",
            Self::Gif => "GIFs",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Recording => "Recording",
            Self::Replay => "Replay",
            Self::Edited => "Edited",
            Self::Screenshot => "Screenshot",
            Self::Gif => "GIF",
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::Replay => "replay",
            Self::Edited => "edited",
            Self::Screenshot => "screenshot",
            Self::Gif => "gif",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
    /// Deduz o tipo a partir da pasta em que o arquivo está.
    pub fn from_folder(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.folder().eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone)]
pub struct NameContext {
    pub game: String,
    pub when: DateTime<Local>,
    pub kind: MediaKind,
    pub resolution: Option<(u32, u32)>,
    pub fps: Option<u32>,
    pub monitor: Option<String>,
    pub duration_secs: Option<u32>,
}

/// Transforma um texto qualquer em um único componente de caminho válido no
/// Windows e no Linux. Nunca devolve separadores, `.` ou `..`.
pub fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        let bad = c.is_control()
            || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            // Controles bidirecionais podem disfarçar a extensão do arquivo.
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        let c = if bad { ' ' } else { c };
        if !(c == ' ' && out.ends_with(' ')) {
            out.push(c);
        }
    }
    let mut end = out.len().min(MAX_COMPONENT);
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    let trimmed = out[..end].trim_matches([' ', '.']);
    if trimmed.is_empty() {
        return "_".into();
    }
    let stem = trimmed.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |p: &str| {
        stem.strip_prefix(p).is_some_and(|r| r.len() == 1 && r.as_bytes()[0].is_ascii_digit())
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
        return format!("_{trimmed}");
    }
    trimmed.to_string()
}

fn render(template: &str, ctx: &NameContext, counter: u32) -> String {
    let opt = |v: Option<String>| v.unwrap_or_default();
    let pairs = [
        ("{game}", ctx.game.clone()),
        ("{date}", ctx.when.format("%Y-%m-%d").to_string()),
        ("{time}", ctx.when.format("%H-%M-%S").to_string()),
        ("{type}", ctx.kind.label().to_string()),
        ("{resolution}", opt(ctx.resolution.map(|(w, h)| format!("{w}x{h}")))),
        ("{fps}", opt(ctx.fps.map(|f| format!("{f}fps")))),
        ("{monitor}", opt(ctx.monitor.clone())),
        ("{duration}", opt(ctx.duration_secs.map(|d| format!("{d}s")))),
        ("{counter}", format!("{counter:03}")),
    ];
    // Uma única passagem: valores nunca são reinterpretados como variáveis.
    let mut out = String::new();
    let mut rest = template;
    'outer: while let Some(pos) = rest.find('{') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        for (key, value) in &pairs {
            if let Some(after) = rest.strip_prefix(key) {
                out.push_str(value);
                rest = after;
                continue 'outer;
            }
        }
        out.push('{');
        rest = &rest[1..];
    }
    out.push_str(rest);
    let mut parts: Vec<&str> = out.split('_').collect();
    parts.retain(|p| !p.trim().is_empty());
    sanitize(&parts.join("_"))
}

pub fn media_dir(root: &Path, game: &str, kind: MediaKind) -> PathBuf {
    root.join(sanitize(game)).join(kind.folder())
}

/// Caminho livre para uma nova mídia. Cria a pasta e reserva o nome criando
/// um arquivo vazio com `create_new`, de modo que duas gravações simultâneas
/// nunca disputem o mesmo nome e nada seja sobrescrito.
pub fn reserve(dir: &Path, template: &str, ctx: &NameContext, ext: &str) -> std::io::Result<PathBuf> {
    let mut stem = render(template, ctx, 1);
    if template.trim().is_empty() || stem == "_" {
        stem = render(DEFAULT_TEMPLATE, ctx, 1);
    }
    std::fs::create_dir_all(dir)?;
    for n in 1..10_000u32 {
        let name = if template.contains("{counter}") {
            render(template, ctx, n)
        } else if n == 1 {
            stem.clone()
        } else {
            format!("{stem} ({n})")
        };
        let path = dir.join(format!("{name}.{ext}"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("nenhum nome livre para o arquivo"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use proptest::prelude::*;

    fn ctx(game: &str) -> NameContext {
        NameContext {
            game: game.into(),
            when: Local.with_ymd_and_hms(2026, 12, 27, 18, 45, 12).unwrap(),
            kind: MediaKind::Replay,
            resolution: Some((1920, 1080)),
            fps: Some(60),
            monitor: None,
            duration_secs: Some(30),
        }
    }

    #[test]
    fn spec_example() {
        assert_eq!(
            render(DEFAULT_TEMPLATE, &ctx("Counter-Strike 2"), 1),
            "Counter-Strike 2_2026-12-27_18-45-12_Replay"
        );
        assert_eq!(
            render("{game}_{monitor}_{resolution}_{fps}_{counter}", &ctx("A"), 7),
            "A_1920x1080_60fps_007"
        );
    }

    #[test]
    fn hostile_names() {
        assert_eq!(sanitize("../../etc/passwd"), "etc passwd");
        assert_eq!(sanitize(".."), "_");
        assert_eq!(sanitize("con"), "_con");
        assert_eq!(sanitize("NUL.txt"), "_NUL.txt");
        assert_eq!(sanitize("COM1"), "_COM1");
        assert_eq!(sanitize("Jogo: Ação?*"), "Jogo Ação");
        assert_eq!(sanitize("fim. . "), "fim");
        // O valor de {game} não é expandido de novo.
        assert_eq!(render("{game}", &ctx("{date}"), 1), "{date}");
    }

    #[test]
    fn never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let a = reserve(dir.path(), DEFAULT_TEMPLATE, &ctx("X"), "mp4").unwrap();
        let b = reserve(dir.path(), DEFAULT_TEMPLATE, &ctx("X"), "mp4").unwrap();
        assert_ne!(a, b);
        assert!(b.to_string_lossy().ends_with("(2).mp4"));
    }

    proptest! {
        #[test]
        fn sanitized_is_always_one_safe_component(s in "\\PC{0,300}") {
            let r = sanitize(&s);
            prop_assert!(!r.is_empty() && r.len() <= MAX_COMPONENT + 1);
            prop_assert!(!r.contains(['/', '\\']) && r != "." && r != "..");
            let p = PathBuf::from("/root").join(&r);
            prop_assert_eq!(p.components().count(), 3);
        }
    }
}
