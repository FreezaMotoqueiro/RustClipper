//! Coordena consultas, downloads e a escolha do momento de instalar.
//!
//! Há um só `Updater`, no processo de captura. O trabalho demorado corre em
//! outras threads, que devolvem o resultado por mensagens lidas em `tick`.

use crate::apply;
use crate::download::{self, Control};
use crate::error::{Error, Result};
use crate::github::{self, Release};
use crate::http::{Endpoints, Http};
use crate::installation::{Installation, Kind};
use crate::manifest::{self, Expected};
use crate::package;
use crate::phase::Phase;
use crate::signature;
use crate::store::Store;
use crate::transaction::{self, Outcome, Stage, Transaction};
use crate::version::Channel;
use crossbeam_channel::{Receiver, Sender, unbounded};
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::Updates;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// O que o resto do programa está fazendo agora.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Activity {
    /// Gravação em curso, pausada ou em contagem regressiva.
    pub recording: bool,
    /// Salvamento, finalização ou recuperação de arquivos.
    pub saving: bool,
    /// Exportação de vídeo ou GIF na interface.
    pub exporting: bool,
    pub replay: bool,
    pub game: bool,
    pub gui: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum When {
    /// Assim que nada estiver sendo gravado, salvo ou exportado.
    Ready,
    OnExit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Check,
    Download,
    /// Interrompe o download ou desiste da instalação agendada.
    Cancel,
    /// Baixa, se preciso, e instala.
    Install {
        when: When,
        stop_recording: bool,
        save_replay: bool,
    },
    Skip,
    Later,
}

/// O que o processo de captura precisa fazer em resposta.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Versão nova, para avisar com as opções de ver, atualizar ou adiar.
    Announce(Version),
    Message {
        text: String,
        error: bool,
    },
    StopRecording,
    SaveReplay,
    RestoreReplay,
    /// O processo auxiliar já espera o programa fechar.
    Quit,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub version: String,
    pub published_at: Option<String>,
    pub page: String,
    pub prerelease: bool,
    pub size: u64,
    /// Por que não dá para instalar daqui, quando não dá.
    pub note: Option<String>,
    pub skipped: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    /// Bytes por segundo.
    pub speed: f64,
}

/// Situação mostrada pela interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub phase: Phase,
    pub kind: Kind,
    pub channel: Channel,
    pub last_check: Option<i64>,
    pub offer: Option<Offer>,
    pub progress: Option<Progress>,
    pub message: Option<String>,
    /// Orientação para instalações atualizadas por outro meio.
    pub advice: String,
    /// Comando equivalente no terminal.
    pub command: Option<String>,
    /// Mostrar o aviso na interface.
    pub announce: bool,
    /// Uma instalação foi pedida e espera o momento certo.
    pub scheduled: bool,
}

/// Versão publicada, com o manifesto exatamente como foi recebido.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Found {
    pub version: Version,
    pub release: Release,
    pub manifest: String,
    pub signature: String,
}

struct Consulted {
    cache: github::Cache,
    found: Result<Option<Found>>,
}

enum Msg {
    Consulted(Box<Consulted>),
    Verifying,
    Downloaded(Result<PathBuf>),
    Restored(Result<PathBuf>),
    Installed(Result<()>),
}

pub struct Updater {
    dirs: AppDirs,
    dir: PathBuf,
    installation: Installation,
    installed: Version,
    http: Http,
    store: Store,
    phase: Phase,
    offer: Option<Offer>,
    message: Option<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    control: Arc<Control>,
    received: Arc<AtomicU64>,
    speed: (Instant, u64, f64),
    manual: bool,
    /// Fase a retomar quando uma consulta falha.
    before: Phase,
    intent: Option<When>,
    /// O gerenciador de pacotes já trocou os arquivos; falta reiniciar.
    replaced: bool,
    file: Option<PathBuf>,
    validating: Option<Instant>,
    first_check: i64,
    idle_since: Option<Instant>,
    effects: Vec<Effect>,
    metered: fn() -> bool,
    metered_until: i64,
}

impl Updater {
    pub fn new(dirs: &AppDirs, metered: fn() -> bool) -> Self {
        // Atraso aleatório: evita que todas as instalações consultem juntas.
        let delay = if cfg!(feature = "test-server") { 1 } else { fastrand::i64(20..120) };
        Self::with(
            dirs,
            Installation::detect(),
            Endpoints::current(),
            crate::installed_version(),
            delay,
            metered,
        )
    }

    pub(crate) fn with(
        dirs: &AppDirs,
        installation: Installation,
        endpoints: Endpoints,
        installed: Version,
        delay: i64,
        metered: fn() -> bool,
    ) -> Self {
        let dir = crate::work_dir(dirs);
        let (tx, rx) = unbounded();
        tracing::info!(kind = installation.kind.id(), root = %installation.root.display(), "instalação");
        let mut u = Self {
            store: Store::load(&dir),
            dirs: dirs.clone(),
            dir,
            installation,
            installed,
            http: Http::new(endpoints),
            phase: Phase::Idle,
            offer: None,
            message: None,
            tx,
            rx,
            control: Arc::default(),
            received: Arc::default(),
            speed: (Instant::now(), 0, 0.0),
            manual: false,
            before: Phase::Idle,
            intent: None,
            replaced: false,
            file: None,
            validating: None,
            first_check: crate::now() + delay,
            idle_since: None,
            effects: vec![],
            metered,
            metered_until: 0,
        };
        u.resume_transaction();
        if u.phase == Phase::Idle {
            u.restore();
        }
        u
    }

    #[cfg(test)]
    pub(crate) fn postpone(&mut self) {
        self.store.last_attempt.get_or_insert_with(crate::now);
    }

    // ---- início ----------------------------------------------------------

    /// Uma instalação pode ter terminado, falhado ou estar esperando esta
    /// execução para ser confirmada.
    fn resume_transaction(&mut self) {
        let Some(mut t) = Transaction::load(&self.dirs) else { return };
        if t.outcome.is_none() {
            if t.stage == Stage::Validating && t.to == self.installed {
                self.go(Phase::ValidatingInstallation);
                self.validating = Some(Instant::now());
                if t.replay {
                    self.effects.push(Effect::RestoreReplay);
                }
                return;
            }
            // O processo auxiliar foi interrompido, por exemplo por uma queda
            // de energia. Vale a versão que está em execução.
            let done = t.to == self.installed;
            t.outcome = Some(if done { Outcome::Completed } else { Outcome::Failed });
            t.error = (!done).then(|| tr("update.interrupted").into());
        }
        self.conclude(t);
    }

    fn conclude(&mut self, t: Transaction) {
        let version = t.to.to_string();
        let args = [("version", version.as_str())];
        let (phase, text) = match t.outcome {
            Some(Outcome::Completed) => (Phase::Completed, tr_with("update.done", &args)),
            Some(Outcome::RolledBack) => (Phase::RolledBack, tr_with("update.rolled_back", &args)),
            _ => (Phase::Failed, t.error.clone().unwrap_or_else(|| tr_with("update.failed", &args))),
        };
        let ok = phase == Phase::Completed;
        if ok {
            self.store.ready = None;
            self.store.found = None;
            self.store.failed.retain(|v| *v != t.to);
        } else if !self.store.failed.contains(&t.to) {
            self.store.failed.push(t.to.clone());
        }
        if !ok && t.replay {
            self.effects.push(Effect::RestoreReplay);
        }
        self.effects.push(Effect::Message { text: text.clone(), error: !ok });
        self.message = Some(text);
        self.go(phase);
        Transaction::remove(&self.dirs);
        self.store.save(&self.dir);
    }

    /// Reapresenta a versão já conhecida, sem consultar a rede.
    fn restore(&mut self) {
        let Some(found) = self.store.found.clone().filter(|f| f.version > self.installed) else {
            self.store.found = None;
            self.store.ready = None;
            return;
        };
        self.present(&found);
        if self.phase == Phase::UpdateAvailable && self.store.ready.as_ref() == Some(&found.version) {
            // Conferir o pacote inteiro leva tempo; não atrasa a abertura.
            let (dir, kind, installed) = (self.packages(), self.installation.kind, self.installed.clone());
            let web = self.http.endpoints.web.clone();
            self.phase = Phase::Idle;
            self.spawn("update-verify", move |tx| {
                let _ = tx.send(Msg::Restored(package::verify(&dir, &web, kind, &installed).map(|v| v.file)));
            });
        }
    }

    // ---- estado ----------------------------------------------------------

    fn go(&mut self, next: Phase) -> bool {
        if self.phase == next {
            return true;
        }
        if !self.phase.can_become(next) {
            debug_assert!(false, "{:?} -> {next:?}", self.phase);
            tracing::error!("passagem recusada: {:?} -> {next:?}", self.phase);
            return false;
        }
        tracing::debug!("atualizador: {:?} -> {next:?}", self.phase);
        self.phase = next;
        true
    }

    fn fail(&mut self, e: &Error) {
        tracing::warn!("atualizador: {e}");
        self.message = Some(e.text());
        self.go(Phase::Failed);
    }

    fn packages(&self) -> PathBuf {
        self.dir.join("download")
    }

    fn spawn(&mut self, name: &str, f: impl FnOnce(&Sender<Msg>) + Send + 'static) {
        let tx = self.tx.clone();
        if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(move || f(&tx)) {
            self.fail(&e.into());
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn view(&self) -> View {
        let transferring = matches!(self.phase, Phase::Downloading | Phase::DownloadPaused);
        let offer = self.offer.clone();
        let announce = offer.as_ref().is_some_and(|o| !o.skipped)
            && matches!(
                self.phase,
                Phase::UpdateAvailable | Phase::UnsupportedInstallation | Phase::ReadyToInstall
            )
            && crate::now() >= self.store.remind_at;
        View {
            phase: self.phase,
            kind: self.installation.kind,
            channel: self.store.channel,
            last_check: self.store.last_success,
            progress: transferring.then(|| Progress {
                done: self.received.load(Relaxed),
                total: offer.as_ref().map_or(0, |o| o.size),
                speed: self.speed.2,
            }),
            offer,
            message: self.message.clone(),
            advice: self.installation.advice().into(),
            command: match (&self.file, self.installation.kind) {
                (_, Kind::Flatpak) => self.installation.manual(&PathBuf::new()),
                (Some(f), _) if !self.replaced => self.installation.manual(f),
                _ => None,
            },
            announce,
            scheduled: self.intent.is_some(),
        }
    }

    /// Notas da versão oferecida, em Markdown.
    pub fn notes(&self) -> String {
        self.store.found.as_ref().and_then(|f| f.release.notes.clone()).unwrap_or_default()
    }

    // ---- pedidos ---------------------------------------------------------

    pub fn request(&mut self, r: Request, a: &Activity, prefs: &Updates) -> Result<()> {
        match r {
            Request::Check => {
                if self.phase.busy() || !self.phase.can_become(Phase::Checking) {
                    return Err(Error::Busy);
                }
                if crate::now() < self.store.not_before {
                    return Err(Error::RateLimited(self.store.not_before));
                }
                self.manual = true;
                self.store.remind_at = 0;
                self.check(prefs.channel);
            }
            Request::Download => self.start_download(prefs)?,
            Request::Cancel => match self.phase {
                Phase::Downloading | Phase::DownloadPaused => {
                    self.intent = None;
                    self.control.cancel.store(true, Relaxed);
                }
                p if p.waiting() && !self.replaced => {
                    self.intent = None;
                    self.go(Phase::ReadyToInstall);
                }
                _ => return Err(Error::Busy),
            },
            Request::Install { when, stop_recording, save_replay } => {
                match self.phase {
                    Phase::ReadyToInstall => {}
                    p if p.waiting() => {}
                    Phase::Downloading | Phase::DownloadPaused | Phase::VerifyingPackage => {}
                    _ => self.start_download(prefs)?,
                }
                self.intent = Some(when);
                self.message = None;
                if save_replay && a.replay {
                    self.effects.push(Effect::SaveReplay);
                }
                if stop_recording && a.recording {
                    self.effects.push(Effect::StopRecording);
                }
            }
            Request::Skip => {
                let Some(f) = &self.store.found else { return Ok(()) };
                self.store.skipped = Some(f.version.clone());
                self.intent = None;
                if let Some(o) = &mut self.offer {
                    o.skipped = true;
                }
                if self.phase.waiting() && !self.replaced {
                    self.go(Phase::ReadyToInstall);
                }
                self.store.save(&self.dir);
            }
            Request::Later => {
                self.store.remind_at = crate::now() + 24 * 3600;
                if !self.replaced {
                    self.intent = None;
                    if self.phase.waiting() {
                        self.go(Phase::ReadyToInstall);
                    }
                }
                self.store.save(&self.dir);
            }
        }
        Ok(())
    }

    // ---- consulta --------------------------------------------------------

    fn check(&mut self, channel: Channel) {
        self.before = self.phase;
        if !self.go(Phase::Checking) {
            return;
        }
        self.message = None;
        self.store.channel = channel;
        self.store.last_attempt = Some(crate::now());
        self.store.save(&self.dir);
        let (http, cache) = (self.http.clone(), self.store.cache.clone());
        let (kind, installed) = (self.installation.kind, self.installed.clone());
        self.spawn("update-check", move |tx| {
            let _ = tx.send(Msg::Consulted(Box::new(consult(&http, channel, kind, &installed, cache))));
        });
    }

    fn consulted(&mut self, c: Consulted) {
        self.store.cache = c.cache;
        match c.found {
            Ok(found) => {
                self.store.last_success = Some(crate::now());
                self.store.failures = 0;
                self.store.not_before = 0;
                match found {
                    Some(f) => {
                        let same = self.store.ready.as_ref() == Some(&f.version) && self.file.is_some();
                        if !same {
                            self.store.ready = None;
                            self.file = None;
                        }
                        self.present(&f);
                        self.store.found = Some(f);
                        if same && self.phase == Phase::UpdateAvailable {
                            self.phase = Phase::Checking;
                            self.go(Phase::ReadyToInstall);
                        }
                    }
                    None => {
                        self.store.found = None;
                        self.store.ready = None;
                        self.offer = None;
                        self.file = None;
                        if !self.installed.pre.is_empty() && self.store.channel == Channel::Stable {
                            self.message = Some(tr("update.ahead").into());
                        }
                        self.go(Phase::UpToDate);
                    }
                }
            }
            Err(Error::NoRelease) => {
                self.store.last_success = Some(crate::now());
                self.store.failures = 0;
                self.offer = None;
                self.message = Some(Error::NoRelease.text());
                self.go(Phase::Idle);
            }
            Err(e) => {
                self.store.failures += 1;
                if let Error::RateLimited(t) = e {
                    self.store.not_before = t;
                }
                // O que já se sabia continua valendo.
                let known = matches!(
                    self.before,
                    Phase::UpdateAvailable | Phase::UnsupportedInstallation | Phase::ReadyToInstall
                );
                if known && e.transient() {
                    tracing::warn!("atualizador: {e}");
                    self.message = Some(e.text());
                    self.go(self.before);
                } else {
                    self.offer = None;
                    self.fail(&e);
                }
            }
        }
        self.store.save(&self.dir);
    }

    /// Mostra uma versão conferindo de novo a assinatura do manifesto.
    fn present(&mut self, f: &Found) {
        let mut offer = Offer {
            version: f.version.to_string(),
            published_at: f.release.published_at.clone(),
            page: format!("{}/releases/tag/{}", crate::REPOSITORY_URL, f.release.tag),
            prerelease: !f.version.pre.is_empty(),
            size: 0,
            note: None,
            skipped: self.store.skipped.as_ref() == Some(&f.version),
        };
        let kind = self.installation.kind;
        let phase = if !kind.supported() {
            offer.note = Some(self.installation.advice().into());
            Phase::UnsupportedInstallation
        } else {
            match f.artifact(&self.http.endpoints, kind, &self.installed) {
                Ok(a) => {
                    offer.size = a.size_bytes;
                    Phase::UpdateAvailable
                }
                Err(e @ (Error::NoKey | Error::NoPackage(_) | Error::TooOld(_))) => {
                    offer.note = Some(e.text());
                    Phase::UnsupportedInstallation
                }
                Err(e) => {
                    self.offer = None;
                    return self.fail(&e);
                }
            }
        };
        self.offer = Some(offer);
        if self.phase == Phase::Idle {
            // Ao abrir, a versão conhecida vem do disco e não de uma consulta.
            self.phase = Phase::Checking;
        }
        self.go(phase);
    }

    // ---- download --------------------------------------------------------

    fn start_download(&mut self, prefs: &Updates) -> Result<()> {
        let found = self.store.found.clone().ok_or(Error::NoRelease)?;
        let kind = self.installation.kind;
        let artifact = found.artifact(&self.http.endpoints, kind, &self.installed)?;
        if self.phase.busy() || !self.phase.can_become(Phase::Downloading) {
            return Err(Error::Busy);
        }
        self.installation.check_writable()?;
        let dir = self.packages();
        // Restos de outra versão não ocupam espaço.
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if !e.file_name().to_string_lossy().starts_with(&artifact.filename) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        crate::private_dir(&dir)?;
        std::fs::write(dir.join(manifest::FILE), &found.manifest)?;
        std::fs::write(dir.join(manifest::SIGNATURE), &found.signature)?;
        self.message = None;
        self.go(Phase::Downloading);
        self.received.store(0, Relaxed);
        self.speed = (Instant::now(), 0, 0.0);
        self.control = Arc::default();
        self.control.limit.store(prefs.download_limit_kib, Relaxed);
        let (http, control, received) = (self.http.clone(), self.control.clone(), self.received.clone());
        let (installed, web) = (self.installed.clone(), self.http.endpoints.web.clone());
        self.spawn("update-download", move |tx| {
            let r = download::download(&http, &artifact, &dir, &control, &|n| received.store(n, Relaxed))
                .and_then(|_| {
                    let _ = tx.send(Msg::Verifying);
                    Ok(package::verify(&dir, &web, kind, &installed)?.file)
                });
            let _ = tx.send(Msg::Downloaded(r));
        });
        Ok(())
    }

    fn downloaded(&mut self, r: Result<PathBuf>) {
        match r {
            Ok(file) => {
                self.file = Some(file);
                self.store.ready = self.store.found.as_ref().map(|f| f.version.clone());
                self.store.save(&self.dir);
                if self.phase != Phase::VerifyingPackage {
                    self.go(Phase::VerifyingPackage);
                }
                self.go(Phase::ReadyToInstall);
            }
            Err(Error::Cancelled) => {
                self.go(Phase::UpdateAvailable);
            }
            Err(e) => {
                self.intent = None;
                self.fail(&e);
            }
        }
    }

    // ---- instalação ------------------------------------------------------

    fn waiting_for(&self, a: &Activity, when: When) -> Option<Phase> {
        if a.recording {
            Some(Phase::WaitingForRecording)
        } else if a.saving {
            Some(Phase::WaitingForReplaySave)
        } else if a.exporting {
            Some(Phase::WaitingForExport)
        } else {
            (when == When::OnExit).then_some(Phase::WaitingForExit)
        }
    }

    fn begin(&mut self, a: &Activity) {
        if self.installation.kind.is_package() && !self.replaced {
            // O programa segue em uso enquanto a senha é pedida. Se ela for
            // recusada, nada foi interrompido.
            self.go(Phase::Installing);
            let dir = self.packages();
            self.spawn("update-install", move |tx| {
                let _ = tx.send(Msg::Installed(package::install_with_authorization(&dir)));
            });
            return;
        }
        match self.launch(a, true) {
            Ok(()) => {
                self.go(Phase::Restarting);
                self.effects.push(Effect::Quit);
            }
            Err(e) => {
                self.intent = None;
                self.fail(&e);
            }
        }
    }

    fn launch(&mut self, a: &Activity, restart: bool) -> Result<()> {
        let to = self.store.ready.clone().ok_or(Error::NoRelease)?;
        self.installation.check_writable()?;
        let mut t = Transaction::new(to, self.installation.clone());
        t.from = self.installed.clone();
        t.installed = self.replaced;
        t.restart = restart;
        t.gui = a.gui;
        t.replay = a.replay;
        apply::launch(&self.dirs, &t).inspect_err(|_| Transaction::remove(&self.dirs))
    }

    /// Chamado quando o usuário encerra o programa, já sem nada pendente.
    pub fn on_exit(&mut self, a: &Activity, prefs: &Updates) {
        let wanted = self.intent.is_some() || prefs.install_on_exit && !self.failed_before();
        let ready = self.phase == Phase::ReadyToInstall || self.phase.waiting();
        if wanted
            && ready
            && let Err(e) = self.launch(a, false)
        {
            tracing::error!("instalação ao encerrar: {e}");
        }
    }

    fn failed_before(&self) -> bool {
        self.store
            .ready
            .as_ref()
            .or(self.store.found.as_ref().map(|f| &f.version))
            .is_some_and(|v| self.store.failed.contains(v) || self.store.skipped.as_ref() == Some(v))
    }

    // ---- laço ------------------------------------------------------------

    /// Avança o que estiver pendente. Barato quando não há nada a fazer.
    pub fn tick(&mut self, a: &Activity, prefs: &Updates) -> Vec<Effect> {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Consulted(c) => self.consulted(*c),
                Msg::Verifying => {
                    self.go(Phase::VerifyingPackage);
                }
                Msg::Downloaded(r) => self.downloaded(r),
                Msg::Restored(r) => match r {
                    Ok(f) if self.phase == Phase::Idle => {
                        self.file = Some(f);
                        self.go(Phase::ReadyToInstall);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!("pacote guardado descartado: {e}");
                        self.store.ready = None;
                        if self.phase == Phase::Idle {
                            self.go(Phase::UpdateAvailable);
                        }
                    }
                },
                Msg::Installed(Ok(())) => {
                    self.replaced = true;
                    // Uma gravação pode ter começado enquanto a senha era pedida.
                    match self.waiting_for(a, When::Ready) {
                        Some(p) => {
                            self.go(p);
                        }
                        None => self.begin(a),
                    }
                }
                Msg::Installed(Err(e)) => {
                    self.intent = None;
                    if matches!(e, Error::NotAuthorized) {
                        self.message = Some(e.text());
                        self.go(Phase::ReadyToInstall);
                    } else {
                        self.fail(&e);
                    }
                }
            }
        }
        self.validation();
        self.transfer(a, prefs);
        self.schedule(a, prefs);
        self.install(a, prefs);
        self.announce(a, prefs);
        std::mem::take(&mut self.effects)
    }

    fn validation(&mut self) {
        let Some(since) = self.validating else { return };
        let t = Transaction::load(&self.dirs);
        match t {
            Some(t) if t.outcome.is_none() && since.elapsed() < Duration::from_secs(120) => {}
            Some(mut t) => {
                self.validating = None;
                t.outcome.get_or_insert(Outcome::Completed);
                self.conclude(t);
            }
            None => {
                self.validating = None;
                self.go(Phase::Completed);
            }
        }
    }

    fn transfer(&mut self, a: &Activity, prefs: &Updates) {
        if !matches!(self.phase, Phase::Downloading | Phase::DownloadPaused) {
            return;
        }
        self.control.limit.store(prefs.download_limit_kib, Relaxed);
        let pause = prefs.pause_during_games && (a.game || a.recording);
        self.control.pause.store(pause, Relaxed);
        self.go(if pause { Phase::DownloadPaused } else { Phase::Downloading });
        let (at, bytes, speed) = self.speed;
        let secs = at.elapsed().as_secs_f64();
        if secs >= 1.0 {
            let done = self.received.load(Relaxed);
            let now = done.saturating_sub(bytes) as f64 / secs;
            // Média móvel, para o tempo restante não saltar.
            let speed = if speed == 0.0 { now } else { speed * 0.7 + now * 0.3 };
            self.speed = (Instant::now(), done, if pause { 0.0 } else { speed });
        }
    }

    fn schedule(&mut self, a: &Activity, prefs: &Updates) {
        let now = crate::now();
        if !prefs.enabled
            || self.phase.busy()
            || !self.phase.can_become(Phase::Checking)
            || self.intent.is_some()
        {
            return;
        }
        let changed = prefs.channel != self.store.channel;
        let due = now >= self.store.next_check(prefs.check_interval_hours)
            // "Ao abrir" ignora o intervalo, mas não a cada abertura seguida.
            || prefs.check_on_startup
                && self.first_check > 0
                && self.store.last_attempt.is_none_or(|t| now - t > 3600);
        let quiet = !(prefs.pause_during_games && (a.game || a.recording));
        if now >= self.first_check && now >= self.store.not_before && quiet {
            let start = due || changed;
            self.first_check = 0;
            if start {
                self.manual = false;
                self.check(prefs.channel);
            }
        }
        // Baixar sozinho, fora de redes com cobrança por uso.
        if prefs.automatic_download
            && self.phase == Phase::UpdateAvailable
            && !self.failed_before()
            && quiet
            && now >= self.metered_until
        {
            if !prefs.allow_metered && (self.metered)() {
                self.metered_until = now + 900;
            } else if let Err(e) = self.start_download(prefs) {
                self.fail(&e);
            }
        }
    }

    fn install(&mut self, a: &Activity, prefs: &Updates) {
        let ready = self.phase == Phase::ReadyToInstall || self.phase.waiting();
        if !ready {
            return;
        }
        let idle = *a == Activity::default();
        if !idle {
            self.idle_since = None;
        }
        let calm = Duration::from_secs(if cfg!(feature = "test-server") { 1 } else { 300 });
        if idle
            && self.intent.is_none()
            && prefs.automatic_install
            // Pedir a senha sem ninguém ter pedido nada seria suspeito.
            && !self.installation.kind.is_package()
            && !self.failed_before()
            && self.idle_since.get_or_insert_with(Instant::now).elapsed() >= calm
        {
            self.intent = Some(When::Ready);
        }
        let Some(when) = self.intent.or(self.replaced.then_some(When::Ready)) else { return };
        // Pedidos feitos agora ao resto do programa ainda não aparecem em `a`.
        if self.effects.iter().any(|e| matches!(e, Effect::SaveReplay | Effect::StopRecording)) {
            return;
        }
        match self.waiting_for(a, when) {
            Some(p) => {
                self.go(p);
            }
            None => self.begin(a),
        }
    }

    fn announce(&mut self, a: &Activity, prefs: &Updates) {
        if !prefs.notify || a.game || !self.view().announce {
            return;
        }
        let Some(f) = &self.store.found else { return };
        let reminded = self.store.remind_at > 0;
        if self.store.notified.as_ref() == Some(&f.version) && !reminded {
            return;
        }
        self.store.notified = Some(f.version.clone());
        self.store.remind_at = 0;
        // Quem acabou de pedir a consulta já está vendo o resultado.
        if !self.manual || !a.gui {
            self.effects.push(Effect::Announce(f.version.clone()));
        }
        self.store.save(&self.dir);
    }
}

impl Found {
    fn artifact(&self, e: &Endpoints, kind: Kind, installed: &Version) -> Result<manifest::Artifact> {
        let expected =
            Expected { repository: crate::repository(), tag: Some(&self.release.tag), web: &e.web };
        let keys = signature::trusted_keys();
        let m = manifest::read(self.manifest.as_bytes(), &self.signature, &keys, &expected)?;
        package::suitable(&m, kind, installed).cloned()
    }
}

fn consult(
    http: &Http,
    channel: Channel,
    kind: Kind,
    installed: &Version,
    mut cache: github::Cache,
) -> Consulted {
    let mut look = || -> Result<Option<Found>> {
        let repository = crate::repository();
        github::refresh(http, repository, channel, &mut cache)?;
        let Some((version, release)) = github::newest(&cache.releases, channel) else {
            // A versão "mais recente" tem uma tag que não é nossa.
            return match cache.releases.first() {
                Some(r) if channel == Channel::Stable => {
                    Err(Error::ManifestInvalid(format!("tag {}", r.tag)))
                }
                _ => Ok(None),
            };
        };
        if version <= *installed {
            return Ok(None);
        }
        let mut found =
            Found { version, release: release.clone(), manifest: String::new(), signature: String::new() };
        if !kind.supported() || signature::trusted_keys().is_empty() {
            return Ok(Some(found));
        }
        let get = |file: &str, limit: u64| {
            let url = manifest::asset_url(&http.endpoints.web, repository, &release.tag, file);
            let bytes = http.small(&url, limit).map_err(|e| match e {
                Error::Http(404) => Error::ManifestMissing(file.into()),
                e => e,
            })?;
            String::from_utf8(bytes).map_err(|e| Error::ManifestInvalid(e.to_string()))
        };
        found.manifest = get(manifest::FILE, manifest::MAX_BYTES)?;
        found.signature = get(manifest::SIGNATURE, 4096)?;
        match found.artifact(&http.endpoints, kind, installed) {
            Ok(_) | Err(Error::NoPackage(_) | Error::TooOld(_)) => Ok(Some(found)),
            Err(e) => Err(e),
        }
    };
    let found = look();
    Consulted { cache, found }
}

/// Confirma ao processo auxiliar que esta versão está em uso, se ele espera.
pub fn confirm_running(dirs: &AppDirs) {
    let waiting = Transaction::load(dirs)
        .is_some_and(|t| t.stage == Stage::Validating && t.to == crate::installed_version());
    if waiting && let Err(e) = transaction::confirm(dirs, true) {
        tracing::error!("confirmação da atualização: {e:#}");
    }
}
