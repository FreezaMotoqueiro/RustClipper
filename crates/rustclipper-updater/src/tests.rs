//! Fluxo completo contra um servidor HTTP local que imita o GitHub.

use crate::controller::*;
use crate::download::{Control, download, hex};
use crate::error::Error;
use crate::http::{Endpoints, Http};
use crate::installation::{Installation, Kind};
use crate::manifest::{self, Artifact, Manifest, asset_url};
use crate::phase::Phase;
use crate::version::Channel;
use minisign::KeyPair;
use minisign_verify::PublicKey;
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::settings::Updates;
use semver::Version;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

fn pair() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap())
}
pub fn trusted() -> Vec<PublicKey> {
    crate::signature::parse_keys(&pair().pk.to_base64())
}
fn sign(bytes: &[u8]) -> Vec<u8> {
    minisign::sign(None, &pair().sk, bytes, None, None).unwrap().into_string().into_bytes()
}

// ---- servidor --------------------------------------------------------------

#[derive(Clone, Default)]
struct Page {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    etag: Option<String>,
    /// Corta a conexão depois destes bytes, uma vez por item.
    cuts: Arc<Mutex<Vec<usize>>>,
    /// Espera entre blocos de 16 KiB.
    delay: Duration,
}

/// Endereço e cabeçalho Range de cada acesso.
type Log = Vec<(String, Option<String>)>;

struct Server {
    base: String,
    pages: Arc<Mutex<HashMap<String, Page>>>,
    log: Arc<Mutex<Log>>,
    hits: Arc<AtomicUsize>,
}

fn answer(mut s: TcpStream, pages: &Mutex<HashMap<String, Page>>, log: &Mutex<Log>) -> Option<()> {
    let mut lines = BufReader::new(s.try_clone().ok()?).lines();
    let path = lines.next()?.ok()?.split(' ').nth(1)?.to_string();
    let mut headers = HashMap::new();
    for l in lines {
        let l = l.ok()?;
        let Some((k, v)) = l.split_once(':') else { break };
        headers.insert(k.to_lowercase(), v.trim().to_string());
    }
    log.lock().unwrap().push((path.clone(), headers.get("range").cloned()));
    let p = pages.lock().unwrap().get(&path).cloned().unwrap_or(Page { status: 404, ..Default::default() });
    let mut status = p.status;
    let mut body = p.body.as_slice();
    let mut extra = String::new();
    if let Some(e) = &p.etag {
        extra += &format!("ETag: {e}\r\n");
        if headers.get("if-none-match") == Some(e) {
            status = 304;
            body = &[];
        }
        if let Some(from) = headers
            .get("range")
            .and_then(|r| r.strip_prefix("bytes=")?.strip_suffix('-')?.parse::<usize>().ok())
            && headers.get("if-range") == Some(e)
        {
            status = 206;
            extra += &format!("Content-Range: bytes {from}-{}/{}\r\n", body.len() - 1, body.len());
            body = &body[from..];
        }
    }
    for (k, v) in &p.headers {
        extra += &format!("{k}: {v}\r\n");
    }
    write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n", body.len())
        .ok()?;
    let cut = p.cuts.lock().unwrap().pop().unwrap_or(usize::MAX);
    for (i, c) in body[..body.len().min(cut)].chunks(16 * 1024).enumerate() {
        if i > 0 {
            std::thread::sleep(p.delay);
        }
        s.write_all(c).ok()?;
    }
    Some(())
}

impl Server {
    fn start() -> Self {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let s = Self {
            base: format!("http://{}", l.local_addr().unwrap()),
            pages: Arc::default(),
            log: Arc::default(),
            hits: Arc::default(),
        };
        let (pages, log, hits) = (s.pages.clone(), s.log.clone(), s.hits.clone());
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                hits.fetch_add(1, SeqCst);
                let (pages, log) = (pages.clone(), log.clone());
                std::thread::spawn(move || answer(c, &pages, &log));
            }
        });
        s
    }
    fn put(&self, path: &str, p: Page) {
        self.pages.lock().unwrap().insert(path.into(), p);
    }
    fn edit(&self, path: &str, f: impl FnOnce(&mut Page)) {
        f(self.pages.lock().unwrap().get_mut(path).unwrap());
    }
    fn requests(&self, part: &str) -> usize {
        self.log.lock().unwrap().iter().filter(|(p, _)| p.contains(part)).count()
    }
}

fn ok(body: impl Into<Vec<u8>>) -> Page {
    Page { status: 200, body: body.into(), ..Default::default() }
}

const LATEST: &str = "/repos/FreezaMotoqueiro/RustClipper/releases/latest";

/// Pacote de Arch válido o bastante para o formato ser reconhecido.
fn payload(n: usize) -> Vec<u8> {
    let mut v: Vec<u8> = (0..n).map(|i| (i * 7 + i / 251) as u8).collect();
    v[..4].copy_from_slice(&[0x28, 0xb5, 0x2f, 0xfd]);
    v
}

struct World {
    server: Server,
    root: tempfile::TempDir,
    dirs: AppDirs,
    prefs: Updates,
    activity: Activity,
    installed: Version,
    kind: Kind,
}

impl World {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path());
        dirs.create().unwrap();
        Self {
            server: Server::start(),
            dirs,
            root,
            prefs: Updates { check_on_startup: false, ..Default::default() },
            activity: Activity { gui: true, ..Default::default() },
            installed: Version::new(1, 9, 0),
            kind: Kind::Arch,
        }
    }

    fn updater(&self) -> Updater {
        let i = Installation { kind: self.kind, root: self.root.path().join("rustclipper") };
        let mut u = Updater::with(
            &self.dirs,
            i,
            Endpoints::local(&self.server.base),
            self.installed.clone(),
            0,
            || false,
        );
        // Quem acabou de instalar não tem consulta vencida nos testes.
        u.postpone();
        u
    }

    fn file(version: &str) -> String {
        format!("rustclipper-{version}-1-x86_64.pkg.tar.zst")
    }
    fn asset(&self, version: &str, file: &str) -> String {
        format!("/{}/releases/download/v{version}/{file}", crate::repository())
    }

    fn manifest(&self, version: &str, body: &[u8]) -> Manifest {
        let (tag, file) = (format!("v{version}"), Self::file(version));
        let v = Version::parse(version).unwrap();
        Manifest {
            schema_version: 1,
            application: "RustClipper".into(),
            channel: if v.pre.is_empty() { "stable" } else { "beta" }.into(),
            version: v,
            published_at: "2026-12-27T18:00:00Z".into(),
            repository: crate::repository().into(),
            minimum_updater_version: Version::new(0, 1, 0),
            artifacts: vec![Artifact {
                platform: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
                installation_type: "arch".into(),
                url: asset_url(&self.server.base, crate::repository(), &tag, &file),
                filename: file,
                sha256: hex(&Sha256::digest(body)),
                size_bytes: body.len() as u64,
            }],
            tag,
        }
    }

    fn sign_manifest(&self, m: &Manifest) {
        let bytes = serde_json::to_vec_pretty(m).unwrap();
        let v = m.version.to_string();
        self.server.put(&self.asset(&v, manifest::SIGNATURE), ok(sign(&bytes)));
        self.server.put(&self.asset(&v, manifest::FILE), ok(bytes));
    }

    fn release(version: &str, prerelease: bool) -> serde_json::Value {
        serde_json::json!({"tag_name": format!("v{version}"), "draft": false, "prerelease": prerelease,
            "published_at": "2026-12-27T18:00:00Z", "body": "## Novidades\n- algo"})
    }

    fn publish(&self, version: &str) -> Vec<u8> {
        let body = payload(300_000);
        self.sign_manifest(&self.manifest(version, &body));
        self.server.put(
            &self.asset(version, &Self::file(version)),
            Page { etag: Some("\"p1\"".into()), ..ok(body.clone()) },
        );
        let r = Self::release(version, false).to_string();
        self.server.put(LATEST, Page { etag: Some(format!("\"{version}\"")), ..ok(r) });
        body
    }

    /// Repete `tick` até a condição valer.
    fn until(&self, u: &mut Updater, what: &str, f: impl Fn(&Updater) -> bool) -> Vec<Effect> {
        let end = Instant::now() + Duration::from_secs(20);
        let mut all = vec![];
        loop {
            all.extend(u.tick(&self.activity, &self.prefs));
            if f(u) {
                return all;
            }
            assert!(Instant::now() < end, "{what}: parou em {:?} ({:?})", u.phase(), u.view().message);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn phase(&self, u: &mut Updater, p: Phase) -> Vec<Effect> {
        self.until(u, &format!("{p:?}"), |u| u.phase() == p)
    }
    fn ask(&self, u: &mut Updater, r: Request) -> Result<(), Error> {
        u.request(r, &self.activity, &self.prefs)
    }
    fn check(&self, u: &mut Updater) -> Phase {
        self.ask(u, Request::Check).unwrap();
        self.until(u, "consulta", |u| u.phase() != Phase::Checking);
        u.phase()
    }
}

const NOW: Request = Request::Install { when: When::Ready, stop_recording: false, save_replay: false };

// ---- consulta ----------------------------------------------------------------

#[test]
fn newer_version_is_offered_and_same_or_older_is_not() {
    let w = World::new();
    w.publish("1.10.0");
    let mut u = w.updater();
    assert_eq!(w.check(&mut u), Phase::UpdateAvailable);
    let o = u.view().offer.unwrap();
    assert_eq!((o.version.as_str(), o.size, o.note), ("1.10.0", 300_000, None));
    assert!(u.notes().contains("Novidades"));

    for v in ["1.9.0", "1.8.7"] {
        w.publish(v);
        assert_eq!(w.check(&mut u), Phase::UpToDate, "{v}");
        assert!(u.view().offer.is_none());
        assert!(w.ask(&mut u, Request::Download).is_err());
    }
}

#[test]
fn repository_without_releases_is_not_up_to_date() {
    let w = World::new();
    let mut u = w.updater();
    assert_eq!(w.check(&mut u), Phase::Idle);
    assert!(u.view().message.is_some());
}

#[test]
fn stable_ignores_prerelease_and_beta_receives_it() {
    let mut w = World::new();
    w.publish("1.10.0");
    let beta = "2.0.0-beta.1";
    w.sign_manifest(&w.manifest(beta, &payload(1000)));
    // Páginas em ordem trocada, com a maior versão na segunda.
    let list = |v: &[(&str, bool)]| {
        serde_json::Value::from(v.iter().map(|(v, p)| World::release(v, *p)).collect::<Vec<_>>()).to_string()
    };
    let url = |n| format!("/repos/{}/releases?per_page=30&page={n}", crate::repository());
    let next = vec![("Link".to_string(), "<x>; rel=\"next\"".to_string())];
    w.server.put(&url(1), Page { headers: next, ..ok(list(&[("1.10.0", false), ("2.0.0-alpha.3", true)])) });
    w.server.put(&url(2), ok(list(&[("1.2.0", false), (beta, true)])));

    let mut u = w.updater();
    w.check(&mut u);
    assert_eq!(u.view().offer.unwrap().version, "1.10.0");
    // Trocar de canal consulta de novo sozinho.
    w.prefs.channel = Channel::Beta;
    w.until(&mut u, "beta", |u| u.view().offer.is_some_and(|o| o.version == beta));
    assert!(u.view().offer.unwrap().prerelease);

    // Do beta para a estável do mesmo número há atualização; o contrário não.
    w.installed = Version::parse("1.10.0-beta.4").unwrap();
    w.prefs.channel = Channel::Stable;
    let mut u = w.updater();
    w.until(&mut u, "estável", |u| u.view().offer.is_some_and(|o| o.version == "1.10.0"));
    w.installed = Version::parse("2.0.0-beta.1").unwrap();
    let mut u = w.updater();
    assert_eq!(w.check(&mut u), Phase::UpToDate, "nunca volta de versão sozinho");
    assert!(u.view().message.is_some());
}

#[test]
fn failed_checks_never_claim_to_be_up_to_date() {
    let w = World::new();
    w.publish("1.10.0");
    let manifest = w.asset("1.10.0", manifest::FILE);
    let good = w.server.pages.lock().unwrap()[&manifest].clone();
    type Change = fn(&World, &str);
    let cases: [(&str, Change); 6] = [
        ("HTTP 500", |w, _| w.server.edit(LATEST, |p| p.status = 500)),
        ("HTTP 403", |w, _| w.server.edit(LATEST, |p| p.status = 403)),
        ("manifesto ausente", |w, m| w.server.edit(m, |p| p.status = 404)),
        ("manifesto alterado", |w, m| w.server.edit(m, |p| p.body.push(b' '))),
        ("manifesto enorme", |w, m| w.server.edit(m, |p| p.body = vec![b' '; 300 * 1024])),
        ("resposta inválida", |w, _| w.server.edit(LATEST, |p| (p.body, p.etag) = (b"<html>".into(), None))),
    ];
    for (name, change) in cases {
        change(&w, &manifest);
        let mut u = w.updater();
        assert_eq!(w.check(&mut u), Phase::Failed, "{name}");
        assert!(u.view().message.is_some() && u.view().offer.is_none(), "{name}");
        w.publish("1.10.0");
        w.server.put(&manifest, good.clone());
        let _ = std::fs::remove_dir_all(crate::work_dir(&w.dirs));
    }
}

#[test]
fn offline_keeps_what_was_already_known() {
    let w = World::new();
    w.publish("1.10.0");
    let mut u = w.updater();
    w.check(&mut u);
    w.server.edit(LATEST, |p| (p.status, p.etag) = (503, None));
    assert_eq!(w.check(&mut u), Phase::UpdateAvailable);
    assert!(u.view().message.is_some());

    let mut u = Updater::with(
        &AppDirs::under(&w.root.path().join("outra")),
        Installation { kind: Kind::Arch, root: "x".into() },
        // Porta reservada: ninguém atende.
        Endpoints::local("http://127.0.0.1:1"),
        w.installed.clone(),
        0,
        || false,
    );
    assert_eq!(w.check(&mut u), Phase::Failed);
}

#[test]
fn rate_limit_is_respected() {
    let w = World::new();
    let reset = crate::now() + 1800;
    w.server.put(
        LATEST,
        Page {
            status: 403,
            headers: vec![
                ("x-ratelimit-remaining".into(), "0".into()),
                ("x-ratelimit-reset".into(), reset.to_string()),
            ],
            ..Default::default()
        },
    );
    let mut u = w.updater();
    assert_eq!(w.check(&mut u), Phase::Failed);
    let n = w.server.hits.load(SeqCst);
    assert!(matches!(w.ask(&mut u, Request::Check), Err(Error::RateLimited(t)) if t == reset));
    assert_eq!(w.server.hits.load(SeqCst), n);
}

#[test]
fn unchanged_answer_uses_the_etag() {
    let w = World::new();
    w.publish("1.10.0");
    let mut u = w.updater();
    w.check(&mut u);
    // Só um pedido condicional devolve 304; um normal receberia outro corpo.
    w.server.edit(LATEST, |p| p.body = b"{}".to_vec());
    assert_eq!(w.check(&mut u), Phase::UpdateAvailable);
}

#[test]
fn scheduled_checks_follow_the_interval() {
    let mut w = World::new();
    w.publish("1.10.0");
    w.prefs.check_on_startup = true;
    let start = || {
        let i = Installation { kind: Kind::Arch, root: "x".into() };
        Updater::with(&w.dirs, i, Endpoints::local(&w.server.base), w.installed.clone(), 0, || false)
    };
    let mut u = start();
    w.phase(&mut u, Phase::UpdateAvailable);
    let n = w.server.requests("latest");
    assert_eq!(n, 1);
    // Abrir e fechar de novo mostra o que já se sabe, sem nova consulta.
    for _ in 0..3 {
        let mut u = start();
        for _ in 0..20 {
            u.tick(&w.activity, &w.prefs);
        }
        assert_eq!(u.phase(), Phase::UpdateAvailable);
    }
    assert_eq!(w.server.requests("latest"), n);

    // Desligado: nada é consultado sozinho.
    let _ = std::fs::remove_dir_all(crate::work_dir(&w.dirs));
    let mut u = start();
    let off = Updates { enabled: false, ..w.prefs.clone() };
    for _ in 0..20 {
        u.tick(&w.activity, &off);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((u.phase(), w.server.requests("latest")), (Phase::Idle, n));
}

#[test]
fn other_installations_only_inform() {
    for kind in [Kind::Flatpak, Kind::Aur, Kind::Unknown, Kind::Immutable] {
        let mut w = World::new();
        w.kind = kind;
        w.publish("1.10.0");
        let mut u = w.updater();
        assert_eq!(w.check(&mut u), Phase::UnsupportedInstallation, "{kind:?}");
        let v = u.view();
        assert!(v.offer.unwrap().note.is_some() && !v.advice.is_empty());
        assert!(w.ask(&mut u, NOW).is_err());
        assert!(!crate::work_dir(&w.dirs).join("download").exists());
    }
}

#[test]
fn release_without_a_suitable_package_only_informs() {
    let w = World::new();
    w.publish("1.10.0");
    for change in [
        (|m: &mut Manifest| m.artifacts[0].architecture = "aarch64".into()) as fn(&mut Manifest),
        |m| m.artifacts[0].platform = "outro".into(),
        |m| m.artifacts[0].installation_type = "deb".into(),
        // Exige um atualizador mais novo que o instalado.
        |m| m.minimum_updater_version = Version::new(1, 9, 5),
    ] {
        let mut m = w.manifest("1.10.0", &payload(300_000));
        change(&mut m);
        w.sign_manifest(&m);
        let mut u = w.updater();
        assert_eq!(w.check(&mut u), Phase::UnsupportedInstallation);
        assert!(u.view().offer.unwrap().note.is_some());
        assert!(w.ask(&mut u, Request::Download).is_err());
    }
}

// ---- download ------------------------------------------------------------------

fn fast() -> Control {
    Control { stall: Duration::from_millis(500), retry: Duration::from_millis(1), ..Default::default() }
}

fn fetch(w: &World, a: &Artifact, dir: &Path, c: &Control) -> Result<std::path::PathBuf, Error> {
    download(&Http::new(Endpoints::local(&w.server.base)), a, dir, c, &|_| {})
}

#[test]
fn interrupted_download_resumes_where_it_stopped() {
    let w = World::new();
    let body = w.publish("1.10.0");
    let path = w.asset("1.10.0", &World::file("1.10.0"));
    w.server.edit(&path, |p| p.cuts = Arc::new(Mutex::new(vec![60_000, 100_000])));
    let a = w.manifest("1.10.0", &body).artifacts.remove(0);
    let dir = w.root.path().join("d");
    let f = fetch(&w, &a, &dir, &fast()).unwrap();
    assert_eq!(std::fs::read(f).unwrap(), body);
    let ranges: Vec<_> = w.server.log.lock().unwrap().iter().map(|(_, r)| r.clone()).collect();
    assert_eq!(ranges, [None, Some("bytes=100000-".into()), Some("bytes=160000-".into())]);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "sobrou arquivo temporário");
}

#[test]
fn a_changed_remote_file_restarts_the_download() {
    let w = World::new();
    let body = w.publish("1.10.0");
    let path = w.asset("1.10.0", &World::file("1.10.0"));
    let a = w.manifest("1.10.0", &body).artifacts.remove(0);
    let dir = w.root.path().join("d");
    // Parte de um arquivo com outro validador.
    w.server.edit(&path, |p| {
        p.etag = Some("\"antigo\"".into());
        p.body = vec![1; body.len()];
        p.cuts = Arc::new(Mutex::new(vec![0, 0, 0, 0, 0, 50_000]));
    });
    assert!(matches!(fetch(&w, &a, &dir, &fast()), Err(Error::Offline(_))));
    w.server
        .edit(&path, |p| (p.body, p.etag, p.cuts) = (body.clone(), Some("\"p1\"".into()), Arc::default()));
    let f = fetch(&w, &a, &dir, &fast()).unwrap();
    assert_eq!(std::fs::read(f).unwrap(), body);
}

#[test]
fn tampered_or_oversized_packages_are_discarded() {
    let w = World::new();
    let body = w.publish("1.10.0");
    let path = w.asset("1.10.0", &World::file("1.10.0"));
    let a = w.manifest("1.10.0", &body).artifacts.remove(0);
    let dir = w.root.path().join("d");
    w.server.edit(&path, |p| p.body[150_000] ^= 1);
    assert!(matches!(fetch(&w, &a, &dir, &fast()), Err(Error::Corrupt(_))));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    w.server.edit(&path, |p| p.body.push(0));
    assert!(matches!(fetch(&w, &a, &dir, &fast()), Err(Error::Corrupt(_))));
}

#[test]
fn redirects_only_go_to_allowed_servers() {
    let w = World::new();
    let body = w.publish("1.10.0");
    let path = w.asset("1.10.0", &World::file("1.10.0"));
    let a = w.manifest("1.10.0", &body).artifacts.remove(0);
    let dir = w.root.path().join("d");
    let to = |t: String| Page { status: 302, headers: vec![("Location".into(), t)], ..Default::default() };
    w.server.put("/arquivo", ok(body.clone()));
    w.server.put(&path, to(format!("{}/arquivo", w.server.base)));
    assert!(fetch(&w, &a, &dir, &fast()).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
    let other = Server::start();
    other.put("/arquivo", ok(body.clone()));
    w.server.put(&path, to(format!("{}/arquivo", other.base)));
    assert!(matches!(fetch(&w, &a, &dir, &fast()), Err(Error::Address(_))));
    assert_eq!(other.hits.load(SeqCst), 0);
    w.server.put(&path, to(format!("{}{path}", w.server.base)));
    assert!(matches!(fetch(&w, &a, &dir, &fast()), Err(Error::Address(_))));
}

#[test]
#[cfg(unix)]
fn links_in_the_download_folder_are_not_followed() {
    let w = World::new();
    let body = w.publish("1.10.0");
    let a = w.manifest("1.10.0", &body).artifacts.remove(0);
    let dir = w.root.path().join("d");
    std::fs::create_dir(&dir).unwrap();
    let victim = w.root.path().join("importante");
    std::fs::write(&victim, "intacto").unwrap();
    std::os::unix::fs::symlink(&victim, dir.join(format!("{}.part", a.filename))).unwrap();
    std::os::unix::fs::symlink(&victim, dir.join(&a.filename)).unwrap();
    fetch(&w, &a, &dir, &fast()).unwrap();
    assert_eq!(std::fs::read(&victim).unwrap(), b"intacto");
    let link = w.root.path().join("link");
    std::os::unix::fs::symlink(w.root.path(), &link).unwrap();
    assert!(fetch(&w, &a, &link, &fast()).is_err());
}

#[test]
fn cancelling_goes_back_to_the_offer_and_can_continue() {
    let w = World::new();
    let body = w.publish("1.10.0");
    let path = w.asset("1.10.0", &World::file("1.10.0"));
    w.server.edit(&path, |p| p.delay = Duration::from_millis(40));
    let mut u = w.updater();
    w.check(&mut u);
    w.ask(&mut u, Request::Download).unwrap();
    w.until(&mut u, "progresso", |u| u.view().progress.is_some_and(|p| p.done > 0));
    // Uma nova consulta não atrapalha o download.
    assert!(matches!(w.ask(&mut u, Request::Check), Err(Error::Busy)));
    assert!(matches!(w.ask(&mut u, Request::Download), Err(Error::Busy)));
    w.ask(&mut u, Request::Cancel).unwrap();
    w.phase(&mut u, Phase::UpdateAvailable);
    w.server.edit(&path, |p| p.delay = Duration::ZERO);
    w.ask(&mut u, Request::Download).unwrap();
    w.phase(&mut u, Phase::ReadyToInstall);
    let f = crate::work_dir(&w.dirs).join("download").join(World::file("1.10.0"));
    assert_eq!(std::fs::read(f).unwrap(), body);
    assert!(u.view().command.unwrap().contains("pacman -U"));
    let resumed = w.server.log.lock().unwrap().iter().any(|(_, r)| r.is_some());
    assert!(resumed, "devia aproveitar a parte já baixada");
}

#[test]
fn downloads_wait_for_games_and_recordings() {
    let mut w = World::new();
    w.publish("1.10.0");
    let mut u = w.updater();
    w.check(&mut u);
    w.activity.game = true;
    w.ask(&mut u, Request::Download).unwrap();
    w.phase(&mut u, Phase::DownloadPaused);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(w.phase(&mut u, Phase::DownloadPaused), []);
    w.activity.game = false;
    w.phase(&mut u, Phase::ReadyToInstall);
}

#[test]
fn automatic_download_avoids_metered_networks() {
    let mut w = World::new();
    w.publish("1.10.0");
    w.prefs.automatic_download = true;
    let i = Installation { kind: Kind::Arch, root: "x".into() };
    let mut u = Updater::with(&w.dirs, i, Endpoints::local(&w.server.base), w.installed.clone(), 0, || true);
    w.check(&mut u);
    for _ in 0..10 {
        u.tick(&w.activity, &w.prefs);
    }
    assert_eq!(u.phase(), Phase::UpdateAvailable);
    w.prefs.allow_metered = true;
    let mut u = w.updater();
    w.phase(&mut u, Phase::ReadyToInstall);
}

// ---- instalação --------------------------------------------------------------------

fn ready(w: &World) -> Updater {
    let mut u = w.updater();
    w.check(&mut u);
    w.ask(&mut u, Request::Download).unwrap();
    w.phase(&mut u, Phase::ReadyToInstall);
    u
}

#[test]
fn nothing_is_interrupted_while_capturing() {
    let mut w = World::new();
    w.publish("1.10.0");
    let mut u = ready(&w);
    w.activity.recording = true;
    w.ask(&mut u, NOW).unwrap();
    assert_eq!(w.phase(&mut u, Phase::WaitingForRecording), []);
    // A gravação acabou, mas o arquivo ainda está sendo finalizado.
    (w.activity.recording, w.activity.saving) = (false, true);
    w.phase(&mut u, Phase::WaitingForReplaySave);
    (w.activity.saving, w.activity.exporting) = (false, true);
    w.phase(&mut u, Phase::WaitingForExport);
    for _ in 0..20 {
        assert_eq!(u.tick(&w.activity, &w.prefs), []);
    }
    w.ask(&mut u, Request::Cancel).unwrap();
    assert_eq!(u.phase(), Phase::ReadyToInstall);

    // Ao encerrar: espera mesmo sem nada em andamento.
    w.activity = Activity { gui: true, ..Default::default() };
    w.ask(&mut u, Request::Install { when: When::OnExit, stop_recording: false, save_replay: false })
        .unwrap();
    w.phase(&mut u, Phase::WaitingForExit);
    w.ask(&mut u, Request::Later).unwrap();
    assert_eq!(u.phase(), Phase::ReadyToInstall);
    assert!(!u.view().announce);
}

#[test]
fn stopping_and_saving_only_happen_when_asked() {
    let mut w = World::new();
    w.publish("1.10.0");
    let mut u = ready(&w);
    (w.activity.recording, w.activity.replay) = (true, true);
    w.ask(&mut u, Request::Install { when: When::Ready, stop_recording: true, save_replay: true }).unwrap();
    let e = u.tick(&w.activity, &w.prefs);
    assert_eq!(e, [Effect::SaveReplay, Effect::StopRecording]);
    assert_eq!(u.phase(), Phase::ReadyToInstall, "espera o pedido chegar à captura");
    assert_eq!(w.phase(&mut u, Phase::WaitingForRecording), []);
}

#[test]
fn package_survives_a_restart_of_the_computer() {
    let w = World::new();
    w.publish("1.10.0");
    drop(ready(&w));
    let mut u = w.updater();
    w.phase(&mut u, Phase::ReadyToInstall);
    // Adulterado em disco: volta a ser só uma oferta.
    let f = crate::work_dir(&w.dirs).join("download").join(World::file("1.10.0"));
    let mut b = std::fs::read(&f).unwrap();
    b[9] ^= 1;
    std::fs::write(&f, b).unwrap();
    let mut u = w.updater();
    w.phase(&mut u, Phase::UpdateAvailable);
}

#[test]
fn failure_to_install_does_not_loop() {
    // Portátil sem o executável auxiliar: a instalação não pode começar.
    let mut w = World::new();
    w.kind = Kind::Portable;
    w.publish("1.10.0");
    let mut body = payload(1000);
    body[..4].copy_from_slice(b"PK\x03\x04");
    let mut m = w.manifest("1.10.0", &body);
    m.artifacts[0].installation_type = "portable".into();
    w.sign_manifest(&m);
    w.server.put(&w.asset("1.10.0", &World::file("1.10.0")), ok(body));
    std::fs::create_dir(w.root.path().join("rustclipper")).unwrap();
    let mut u = w.updater();
    w.check(&mut u);
    w.ask(&mut u, NOW).unwrap();
    let e = w.phase(&mut u, Phase::Failed);
    assert!(!e.contains(&Effect::Quit), "o programa não pode fechar");
    assert!(crate::transaction::Transaction::load(&w.dirs).is_none());
    for _ in 0..10 {
        u.tick(&w.activity, &w.prefs);
    }
    assert_eq!(u.phase(), Phase::Failed);
}

#[test]
fn rolled_back_version_is_not_retried_alone() {
    use crate::transaction::{Outcome, Stage, Transaction};
    let mut w = World::new();
    w.publish("1.10.0");
    drop(ready(&w));
    let mut t = Transaction::new(Version::new(1, 10, 0), Installation::default());
    (t.stage, t.outcome, t.replay) = (Stage::Done, Some(Outcome::RolledBack), true);
    t.save(&w.dirs).unwrap();
    (w.prefs.automatic_download, w.prefs.automatic_install) = (true, true);
    w.activity = Activity::default();
    let mut u = w.updater();
    let e = u.tick(&w.activity, &w.prefs);
    assert_eq!(u.phase(), Phase::RolledBack);
    assert!(
        e.contains(&Effect::RestoreReplay) && matches!(e.last(), Some(Effect::Message { error: true, .. }))
    );
    w.check(&mut u);
    for _ in 0..30 {
        assert!(!u.tick(&w.activity, &w.prefs).contains(&Effect::Quit));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(u.phase(), Phase::UpdateAvailable | Phase::ReadyToInstall), "{:?}", u.phase());
    // Com o usuário pedindo, pode.
    assert!(
        w.ask(&mut u, Request::Install { when: When::OnExit, stop_recording: false, save_replay: false })
            .is_ok()
    );
}

#[test]
fn interrupted_transactions_are_explained() {
    use crate::transaction::{Stage, Transaction};
    let w = World::new();
    let mut t = Transaction::new(Version::new(1, 10, 0), Installation::default());
    t.stage = Stage::Replacing;
    t.save(&w.dirs).unwrap();
    assert_eq!(w.updater().phase(), Phase::Failed);
    assert_eq!(w.updater().phase(), Phase::Idle, "explicada uma vez só");
    t.to = w.installed.clone();
    t.save(&w.dirs).unwrap();
    assert_eq!(w.updater().phase(), Phase::Completed);
    // Em validação: espera o processo auxiliar dar o resultado.
    t.stage = Stage::Validating;
    t.replay = true;
    t.save(&w.dirs).unwrap();
    let mut u = w.updater();
    assert_eq!(u.tick(&w.activity, &w.prefs), [Effect::RestoreReplay]);
    assert_eq!(u.phase(), Phase::ValidatingInstallation);
    t.finish(&w.dirs, crate::transaction::Outcome::Completed, None).unwrap();
    w.phase(&mut u, Phase::Completed);
}

// ---- avisos ----------------------------------------------------------------------------

#[test]
fn each_version_is_announced_once() {
    let mut w = World::new();
    w.publish("1.10.0");
    w.activity = Activity { game: true, ..Default::default() };
    w.prefs.pause_during_games = false;
    let mut u = w.updater();
    w.check(&mut u);
    let announced = |e: &[Effect]| e.iter().filter(|e| matches!(e, Effect::Announce(_))).count();
    let turn = |u: &mut Updater, w: &World| {
        (0..10).map(|_| announced(&u.tick(&w.activity, &w.prefs))).sum::<usize>()
    };
    assert_eq!(turn(&mut u, &w), 0, "não durante um jogo");
    w.activity.game = false;
    assert_eq!(turn(&mut u, &w), 1);
    w.check(&mut u);
    assert_eq!(turn(&mut u, &w), 0);

    w.ask(&mut u, Request::Skip).unwrap();
    assert!(!u.view().announce && u.view().offer.unwrap().skipped);
    let mut u = w.updater();
    assert!(!u.view().announce);
    // Pedir a consulta mostra de novo a versão ignorada, ainda marcada.
    assert_eq!(w.check(&mut u), Phase::UpdateAvailable);
    w.publish("1.11.0");
    w.check(&mut u);
    assert_eq!(u.view().offer.unwrap().version, "1.11.0");
    assert!(u.view().announce);
}
