//! Aplicativos que podem ser capturados individualmente.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioApp {
    pub name: String,
    /// Nó do PipeWire no Linux; PID no Windows.
    pub target: u64,
}

/// Consulta o grafo do PipeWire com `pw-dump`, distribuído junto com ele.
#[cfg(target_os = "linux")]
pub fn list() -> Vec<AudioApp> {
    let Ok(out) = std::process::Command::new("pw-dump").arg("--no-colors").output() else {
        return vec![];
    };
    serde_json::from_slice(&out.stdout).map(|v| parse(&v)).unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn parse(dump: &serde_json::Value) -> Vec<AudioApp> {
    let mut out: Vec<AudioApp> = vec![];
    for o in dump.as_array().into_iter().flatten() {
        let p = &o["info"]["props"];
        if p["media.class"] != "Stream/Output/Audio" {
            continue;
        }
        let name = ["application.process.binary", "application.name", "node.name"]
            .iter()
            .find_map(|k| p[*k].as_str());
        let target = p["object.serial"].as_u64();
        if let (Some(name), Some(target)) = (name, target) {
            out.push(AudioApp { name: name.to_string(), target });
        }
    }
    out
}

#[cfg(windows)]
pub fn list() -> Vec<AudioApp> {
    let mut out: Vec<AudioApp> = vec![];
    for w in crate::windows_list::list().unwrap_or_default() {
        let Some(path) = crate::windows_list::process_path(w.pid) else { continue };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !out.iter().any(|a| a.name == name) {
            out.push(AudioApp { name, target: w.pid as u64 });
        }
    }
    out
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn reads_only_playback_streams() {
        let v = serde_json::json!([
            {"info": {"props": {"media.class": "Stream/Output/Audio", "application.name": "Jogo", "object.serial": 77}}},
            {"info": {"props": {"media.class": "Audio/Sink", "node.name": "fone", "object.serial": 5}}},
            {"type": "PipeWire:Interface:Core"}
        ]);
        let r = super::parse(&v);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].name.as_str(), r[0].target), ("Jogo", 77));
    }
}
