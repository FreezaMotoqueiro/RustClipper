//! Identificação local de jogos por evidências públicas: variáveis de ambiente
//! dos próprios processos do usuário, bibliotecas da Steam, Heroic e Lutris e
//! os executáveis que o usuário associou. Nada é injetado nem modificado.

use rustclipper_core::settings::GameProfile;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    pub pid: u32,
    pub executable: String,
    pub steam_app_id: Option<u32>,
    /// De onde veio a identificação, para o usuário poder conferir.
    pub evidence: String,
}

/// O que se sabe de um processo.
#[derive(Debug, Clone, Default)]
pub struct Process {
    pub pid: u32,
    pub executable: String,
    pub path: PathBuf,
    pub env: HashMap<String, String>,
    pub memory_kb: u64,
}

/// Componentes que acompanham jogos, mas nunca são o jogo.
const NOT_GAMES: &[&str] = &[
    "wine",
    "wine64",
    "wineserver",
    "wine-preloader",
    "wine64-preloader",
    "proton",
    "steam",
    "steam.exe",
    "steamwebhelper",
    "steamwebhelper.exe",
    "gamescope",
    "gamescope-wl",
    "reaper",
    "pressure-vessel-wrap",
    "pv-adverb",
    "srt-bwrap",
    "bwrap",
    "services.exe",
    "explorer.exe",
    "winedevice.exe",
    "plugplay.exe",
    "rpcss.exe",
    "svchost.exe",
    "conhost.exe",
    "wineboot.exe",
    "tabtip.exe",
    "start.exe",
    "iexplore.exe",
    "steam-runtime-launcher-service",
    "steam-launch-wrapper",
    "python3",
    "python",
    "sh",
    "bash",
    "zsh",
    "fossilize_replay",
    "gameoverlayui",
    "gameoverlayui.exe",
    "mangohud",
    "gamemoderun",
    "xalia.exe",
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
    "crashreportclient.exe",
    "lutris",
    "heroic",
    "epicgameslauncher.exe",
    "galaxyclient.exe",
    "legendary",
    "gogdl",
    "umu-run",
    "cat",
    "tee",
    "crashpad_handler",
    "crashpad_handler.exe",
    "easyanticheat.exe",
    "beservice.exe",
    "rustclipper",
];

/// AppIDs da própria Steam e das ferramentas de compatibilidade.
fn is_tool_app(id: u32, name: Option<&str>) -> bool {
    const TOOLS: &[u32] = &[0, 7, 760, 769, 228_980, 1_070_560, 1_391_110, 1_628_350];
    TOOLS.contains(&id)
        || name.is_some_and(|n| n.starts_with("Proton ") || n.starts_with("Steam Linux Runtime"))
}

fn ignored_name(exe: &str) -> bool {
    NOT_GAMES.iter().any(|n| n.eq_ignore_ascii_case(exe))
}

/// Lê pares `"chave" "valor"` do formato VDF da Valve.
fn vdf_pairs(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    text.lines().filter_map(|l| {
        let mut parts = vec![];
        let mut chars = l.chars();
        while let Some(c) = chars.next() {
            if c == '"' {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => s.extend(chars.next()),
                        '"' => break,
                        c => s.push(c),
                    }
                }
                parts.push(s);
            }
        }
        let mut it = parts.into_iter();
        Some((it.next()?, it.next()?))
    })
}

#[derive(Debug, Clone, PartialEq)]
struct SteamApp {
    id: u32,
    name: String,
    dir: PathBuf,
}

/// Metadados locais dos launchers.
#[derive(Debug, Default)]
pub struct Catalog {
    steam: Vec<SteamApp>,
    /// Heroic: identificador → título.
    heroic: HashMap<String, String>,
    /// Epic no Windows: pasta de instalação → título.
    installs: Vec<(PathBuf, String)>,
}

impl Catalog {
    pub fn load() -> Self {
        let mut c = Self::default();
        for root in steam_roots() {
            c.add_steam(&root);
        }
        #[cfg(target_os = "linux")]
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            for base in [".config/heroic", ".var/app/com.heroicgameslauncher.hgl/config/heroic"] {
                c.add_heroic(&home.join(base));
            }
        }
        #[cfg(windows)]
        if let Some(d) = std::env::var_os("ProgramData") {
            c.add_epic(&PathBuf::from(d).join(r"Epic\EpicGamesLauncher\Data\Manifests"));
        }
        c
    }

    fn add_steam(&mut self, root: &Path) {
        let mut libraries = vec![root.to_path_buf()];
        if let Ok(t) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            libraries.extend(vdf_pairs(&t).filter(|(k, _)| k == "path").map(|(_, v)| v.into()));
        }
        for lib in libraries {
            let apps = lib.join("steamapps");
            for e in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if !file.starts_with("appmanifest_") || !file.ends_with(".acf") {
                    continue;
                }
                let Ok(t) = std::fs::read_to_string(e.path()) else { continue };
                let map: HashMap<String, String> = vdf_pairs(&t).collect();
                let id = map.get("appid").and_then(|v| v.parse().ok());
                if let (Some(id), Some(name), Some(dir)) = (id, map.get("name"), map.get("installdir"))
                    && !self.steam.iter().any(|a| a.id == id)
                {
                    self.steam.push(SteamApp { id, name: name.clone(), dir: apps.join("common").join(dir) });
                }
            }
        }
    }

    #[cfg(any(test, target_os = "linux"))]
    fn add_heroic(&mut self, dir: &Path) {
        fn walk(v: &serde_json::Value, out: &mut HashMap<String, String>) {
            match v {
                serde_json::Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
                serde_json::Value::Object(o) => {
                    let s = |k: &str| o.get(k).and_then(|v| v.as_str());
                    if let (Some(id), Some(title)) = (s("app_name"), s("title")) {
                        out.insert(id.into(), title.into());
                    }
                    o.values().for_each(|v| walk(v, out));
                }
                _ => {}
            }
        }
        for sub in ["store_cache", "sideload_apps"] {
            for e in std::fs::read_dir(dir.join(sub)).into_iter().flatten().flatten() {
                if e.path().extension().is_some_and(|x| x == "json")
                    && let Ok(t) = std::fs::read(e.path())
                    && let Ok(v) = serde_json::from_slice(&t)
                {
                    walk(&v, &mut self.heroic);
                }
            }
        }
    }

    #[cfg(any(test, windows))]
    #[cfg_attr(not(windows), allow(dead_code))]
    fn add_epic(&mut self, dir: &Path) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(t) = std::fs::read(e.path()) else { continue };
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&t) else { continue };
            if let (Some(d), Some(n)) = (v["InstallLocation"].as_str(), v["DisplayName"].as_str()) {
                self.installs.push((d.into(), n.into()));
            }
        }
    }

    fn steam_name(&self, id: u32) -> Option<&str> {
        self.steam.iter().find(|a| a.id == id).map(|a| a.name.as_str())
    }

    /// Avalia um processo. O número é a força da evidência.
    fn classify(&self, p: &Process, profiles: &[GameProfile]) -> Option<(u32, Game)> {
        let env = |k: &str| p.env.get(k).map(String::as_str).filter(|v| !v.is_empty());
        let app_id = ["SteamAppId", "STEAM_COMPAT_APP_ID", "SteamGameId"]
            .iter()
            .find_map(|k| env(k)?.parse::<u32>().ok())
            .filter(|id| *id != 0);
        let game = |name: &str, evidence: &str| Game {
            name: name.trim().to_string(),
            pid: p.pid,
            executable: p.executable.clone(),
            steam_app_id: app_id,
            evidence: evidence.into(),
        };

        // A escolha do usuário vence qualquer outra evidência.
        let mine = profiles.iter().find(|g| {
            g.executables.iter().any(|e| e.eq_ignore_ascii_case(&p.executable))
                || (g.steam_app_id.is_some() && g.steam_app_id == app_id && !ignored_name(&p.executable))
        });
        if let Some(g) = mine {
            return (!g.ignored).then(|| (100, game(&g.name, "perfil do usuário")));
        }
        if ignored_name(&p.executable) {
            return None;
        }
        let found = if let Some(id) = app_id {
            let name = self.steam_name(id);
            if is_tool_app(id, name) {
                return None;
            }
            match name {
                Some(n) => (90, game(n, "Steam AppID")),
                None => (50, game(&title_from_exe(&p.executable), "Steam AppID sem manifesto")),
            }
        } else if let Some(t) = env("HEROIC_APP_NAME").and_then(|id| self.heroic.get(id)) {
            (85, game(t, "Heroic Games Launcher"))
        } else if let Some(t) = env("GAME_NAME").filter(|_| env("LUTRIS_GAME_UUID").is_some()) {
            (85, game(t, "Lutris"))
        } else if let Some(a) = self.steam.iter().find(|a| p.path.starts_with(&a.dir)) {
            if is_tool_app(a.id, Some(&a.name)) {
                return None;
            }
            (80, Game { steam_app_id: Some(a.id), ..game(&a.name, "pasta da biblioteca Steam") })
        } else if let Some((_, n)) = self.installs.iter().find(|(d, _)| p.path.starts_with(d)) {
            (80, game(n, "Epic Games Launcher"))
        } else if env("WINEPREFIX").is_some() && p.executable.to_lowercase().ends_with(".exe") {
            (30, game(&title_from_exe(&p.executable), "aplicativo Wine"))
        } else {
            return None;
        };
        // O título pode ter sido renomeado ou ignorado pelo usuário.
        let (score, g) = found;
        if profiles.iter().any(|x| x.ignored && x.name.eq_ignore_ascii_case(&g.name)) {
            return None;
        }
        Some((score, g))
    }

    pub fn detect(&self, processes: &[Process], profiles: &[GameProfile]) -> Option<Game> {
        processes
            .iter()
            .filter_map(|p| Some((self.classify(p, profiles)?, p.memory_kb)))
            // Com a mesma evidência, o processo principal é o que mais usa RAM.
            .max_by_key(|((score, _), mem)| (*score, *mem))
            .map(|((_, g), _)| g)
    }
}

fn title_from_exe(exe: &str) -> String {
    let stem = exe.rsplit_once('.').map_or(exe, |(s, e)| if e.eq_ignore_ascii_case("exe") { s } else { exe });
    stem.trim_end_matches("-Win64-Shipping").replace('_', " ")
}

#[cfg(target_os = "linux")]
fn steam_roots() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return vec![] };
    [
        ".local/share/Steam",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        "snap/steam/common/.local/share/Steam",
    ]
    .iter()
    .map(|p| home.join(p))
    .filter(|p| p.is_dir())
    .collect()
}

#[cfg(windows)]
fn steam_roots() -> Vec<PathBuf> {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|k| k.get_value::<String, _>("SteamPath"))
        .map(|p| vec![PathBuf::from(p)])
        .unwrap_or_default()
}

/// Mantém o que já foi lido de cada processo para que a verificação periódica
/// custe apenas a listagem.
#[derive(Default)]
pub struct Scanner {
    cache: HashMap<(u32, u64), Option<Process>>,
}

impl Scanner {
    #[cfg(target_os = "linux")]
    pub fn scan(&mut self) -> Vec<Process> {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: `getuid` não recebe parâmetros e nunca falha.
        let uid = unsafe { libc::getuid() };
        let mut next = HashMap::new();
        for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            if e.metadata().map(|m| m.uid()).ok() != Some(uid) {
                continue;
            }
            let Some((start, rss)) =
                std::fs::read_to_string(e.path().join("stat")).ok().and_then(|s| parse_stat(&s))
            else {
                continue;
            };
            let key = (pid, start);
            let mut p = self.cache.remove(&key).unwrap_or_else(|| read_process(&e.path(), pid));
            if let Some(p) = &mut p {
                p.memory_kb = rss * 4;
            }
            next.insert(key, p);
        }
        self.cache = next;
        self.cache.values().flatten().cloned().collect()
    }

    /// Só o aplicativo em primeiro plano e os já conhecidos interessam.
    #[cfg(windows)]
    pub fn scan(&mut self) -> Vec<Process> {
        if let Some(w) = crate::windows_list::foreground()
            && let Some(path) = crate::windows_list::process_path(w.pid)
        {
            let executable = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let p = Process { pid: w.pid, executable, path, ..Default::default() };
            self.cache.insert((w.pid, 0), Some(p));
        }
        self.cache.retain(|(pid, _), p| {
            crate::windows_list::process_path(*pid).as_ref() == p.as_ref().map(|p| &p.path)
        });
        self.cache.values().flatten().cloned().collect()
    }
}

/// Instante de início e memória residente (em páginas) de `/proc/PID/stat`.
#[cfg(target_os = "linux")]
fn parse_stat(s: &str) -> Option<(u64, u64)> {
    // O nome fica entre parênteses e pode conter espaços e parênteses.
    let rest = s.get(s.rfind(')')? + 2..)?;
    let f: Vec<&str> = rest.split(' ').collect();
    Some((f.get(19)?.parse().ok()?, f.get(21)?.parse().ok()?))
}

/// Guarda só as variáveis usadas na identificação; o resto do ambiente é
/// descartado sem ser registrado.
#[cfg(target_os = "linux")]
fn read_process(dir: &Path, pid: u32) -> Option<Process> {
    const KEYS: &[&str] = &[
        "SteamAppId",
        "SteamGameId",
        "STEAM_COMPAT_APP_ID",
        "HEROIC_APP_NAME",
        "GAME_NAME",
        "LUTRIS_GAME_UUID",
        "WINEPREFIX",
    ];
    let cmd = std::fs::read(dir.join("cmdline")).ok()?;
    let args: Vec<String> = cmd
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let first = args.first()?;
    let base = |s: &str| s.rsplit(['/', '\\']).next().unwrap_or(s).to_string();
    let mut executable = base(first);
    let mut path = std::fs::read_link(dir.join("exe")).unwrap_or_default();
    // No Wine o binário é o carregador; o programa real está no argumento.
    if ignored_name(&executable)
        && let Some(exe) = args.iter().skip(1).find(|a| a.to_lowercase().ends_with(".exe"))
    {
        executable = base(exe);
    }
    if executable.to_lowercase().ends_with(".exe")
        && let Some(a) = args.iter().find(|a| a.to_lowercase().ends_with(".exe"))
    {
        path = unix_path(a);
    }
    let env = std::fs::read(dir.join("environ"))
        .unwrap_or_default()
        .split(|b| *b == 0)
        .filter_map(|kv| {
            let kv = std::str::from_utf8(kv).ok()?;
            let (k, v) = kv.split_once('=')?;
            KEYS.contains(&k).then(|| (k.to_string(), v.to_string()))
        })
        .collect();
    Some(Process { pid, executable, path, env, memory_kb: 0 })
}

/// `Z:\home\a\jogo.exe` é o caminho Unix `/home/a/jogo.exe` no Wine.
#[cfg(target_os = "linux")]
fn unix_path(p: &str) -> PathBuf {
    match p.strip_prefix("Z:").or_else(|| p.strip_prefix("z:")) {
        Some(rest) => rest.replace('\\', "/").into(),
        None => p.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(exe: &str, env: &[(&str, &str)]) -> Process {
        Process {
            pid: 10,
            executable: exe.into(),
            path: format!("/x/{exe}").into(),
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            memory_kb: 100,
        }
    }

    fn catalog() -> (tempfile::TempDir, Catalog) {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("steamapps");
        let second = dir.path().join("outro disco");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::create_dir_all(second.join("steamapps")).unwrap();
        std::fs::write(
            apps.join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\"1\"\n{{\n\t\"path\"\t\t\"{}\"\n}}\n}}",
                second.display().to_string().replace('\\', "\\\\")
            ),
        )
        .unwrap();
        let manifest = |id: u32, name: &str, d: &str| {
            format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{d}\"\n}}"
            )
        };
        std::fs::write(apps.join("appmanifest_730.acf"), manifest(730, "Counter-Strike 2", "csgo")).unwrap();
        std::fs::write(
            second.join("steamapps/appmanifest_1091500.acf"),
            manifest(1091500, "Cyberpunk 2077", "Cyberpunk 2077"),
        )
        .unwrap();
        std::fs::write(apps.join("appmanifest_2805730.acf"), manifest(2805730, "Proton 9.0", "Proton 9.0"))
            .unwrap();
        let heroic = dir.path().join("heroic/store_cache");
        std::fs::create_dir_all(&heroic).unwrap();
        std::fs::write(
            heroic.join("legendary_library.json"),
            r#"{"library":[{"app_name":"abc","title":"Alan Wake 2"}]}"#,
        )
        .unwrap();
        let mut c = Catalog::default();
        c.add_steam(dir.path());
        c.add_heroic(&dir.path().join("heroic"));
        (dir, c)
    }

    #[test]
    fn proton_games_get_their_real_name() {
        let (_d, c) = catalog();
        let id = [("SteamAppId", "1091500"), ("WINEPREFIX", "/p")];
        let list = [
            process("wineserver", &id),
            process("services.exe", &id),
            process("steam.exe", &id),
            Process { memory_kb: 9_000_000, ..process("Cyberpunk2077.exe", &id) },
            process("python3", &id),
        ];
        let g = c.detect(&list, &[]).unwrap();
        assert_eq!((g.name.as_str(), g.executable.as_str()), ("Cyberpunk 2077", "Cyberpunk2077.exe"));
        assert_eq!(c.detect(&list[..3], &[]), None, "só infraestrutura não é jogo");
    }

    #[test]
    fn other_launchers_and_native_games() {
        let (d, c) = catalog();
        let name = |p: Process| c.detect(&[p], &[]).map(|g| g.name);
        assert_eq!(name(process("aw2.exe", &[("HEROIC_APP_NAME", "abc")])).as_deref(), Some("Alan Wake 2"));
        assert_eq!(
            name(process("x", &[("GAME_NAME", "Osu!"), ("LUTRIS_GAME_UUID", "u")])).as_deref(),
            Some("Osu!")
        );
        assert_eq!(name(process("Meu_Jogo.exe", &[("WINEPREFIX", "/p")])).as_deref(), Some("Meu Jogo"));
        assert_eq!(name(process("firefox", &[])), None);
        assert_eq!(name(process("proton-tool", &[("SteamAppId", "2805730")])), None);
        let native = Process { path: d.path().join("steamapps/common/csgo/game/cs2"), ..process("cs2", &[]) };
        assert_eq!(name(native).as_deref(), Some("Counter-Strike 2"));
    }

    #[test]
    fn user_choices_win() {
        let (_d, c) = catalog();
        let p = process("cs2", &[("SteamAppId", "730")]);
        let renamed =
            GameProfile { name: "CS".into(), executables: vec!["CS2".into()], ..Default::default() };
        assert_eq!(c.detect(std::slice::from_ref(&p), &[renamed]).unwrap().name, "CS");
        let ignored = GameProfile { name: "Counter-Strike 2".into(), ignored: true, ..Default::default() };
        assert_eq!(c.detect(std::slice::from_ref(&p), &[ignored]), None);
        let manual = GameProfile {
            name: "Emulador".into(),
            executables: vec!["retroarch".into()],
            ..Default::default()
        };
        assert_eq!(c.detect(&[process("retroarch", &[])], &[manual]).unwrap().name, "Emulador");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_live_processes() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .env("SteamAppId", "730")
            .env("SEGREDO", "x")
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let mut s = Scanner::default();
        let (_d, c) = catalog();
        s.scan();
        let list = s.scan();
        let p = list.iter().find(|p| p.pid == child.id()).unwrap();
        assert_eq!(p.executable, "sleep");
        assert!(p.memory_kb > 0 && !p.env.contains_key("SEGREDO"));
        assert_eq!(c.detect(&list, &[]).unwrap().name, "Counter-Strike 2");
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(parse_stat("1 (a b) c) S 0 0").is_none());
    }
}
