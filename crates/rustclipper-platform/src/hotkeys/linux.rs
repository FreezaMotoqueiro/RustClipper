//! Escolha do registro no Linux, reconexão e espera pelo ambiente gráfico.

use super::native::Native;
use super::{Backend, Board, Config, Control, Service, Setup, Slot, kde, portal};
use crate::Session;
use ashpd::zbus::{
    self, Connection, MatchRule, MessageStream, fdo::DBusProxy, message::Message, message::Type,
};
use futures_util::StreamExt;
use rustclipper_core::i18n::tr;
use rustclipper_core::settings::HotkeyBackend;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;

/// Como uma tentativa terminou.
pub(super) enum Exit {
    Stop,
    /// Recomeçar já: a configuração mudou ou o serviço voltou.
    Again,
    /// Falha que pode passar sozinha.
    Lost(String),
    /// O usuário recusou. Só tenta de novo quando ele pedir.
    Denied(String),
}

pub(super) struct Cx {
    pub config: Config,
    pub session: Session,
    pub state: PathBuf,
    pub describe: fn(&str) -> String,
    pub board: Arc<Board>,
    pub rx: UnboundedReceiver<Control>,
    /// Houve uma queda; a próxima ligação conta como recuperação.
    pub fallen: bool,
}

/// Espera antes da tentativa `n`, com uma pequena variação para dois programas
/// não insistirem no mesmo instante.
pub(super) fn backoff(n: u32) -> Duration {
    let secs = [0, 1, 2, 4, 8, 15, 30][(n as usize).min(6)];
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let jitter = nanos.map_or(0, |d| d.subsec_millis() as u64 % 150);
    Duration::from_millis(secs * 1000 + secs.min(1) * jitter)
}

/// Depois disto a tela diz que o ambiente não oferece atalhos, mas a espera
/// continua.
const GIVE_UP: u32 = 6;

pub(super) fn run(setup: Setup, rx: UnboundedReceiver<Control>, board: Arc<Board>) {
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => return tracing::error!("atalhos globais: {e}"),
    };
    let mut cx = Cx {
        config: setup.config,
        session: setup.session,
        state: setup.state,
        describe: setup.describe,
        board,
        rx,
        fallen: false,
    };
    cx.board.edit(|r| r.desktop = desktop());
    rt.block_on(async {
        let mut failures = 0;
        while let Some(pause) = cx.attempt(&mut failures).await {
            if !cx.wait(pause).await {
                break;
            }
        }
    });
    cx.board.release_all();
}

pub(super) fn desktop() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()
}

fn is_kde() -> bool {
    desktop().split(':').any(|d| d.eq_ignore_ascii_case("KDE"))
}

fn choose(wanted: HotkeyBackend, session: Session, kde: bool, sandboxed: bool) -> Backend {
    match (wanted, session) {
        (HotkeyBackend::Kde, Session::X11 | Session::Wayland) => Backend::Kde,
        (HotkeyBackend::Portal, Session::X11 | Session::Wayland) => Backend::Portal,
        (_, Session::X11) => Backend::X11,
        // O registro do X11 só vê teclas dadas a janelas do XWayland: em uma
        // sessão Wayland ele nunca é escolhido, nem a pedido.
        (_, Session::Wayland) if kde && !sandboxed => Backend::Kde,
        (_, Session::Wayland) => Backend::Portal,
        _ => Backend::None,
    }
}

impl Cx {
    /// Registra e atende até algo mudar. Devolve quanto esperar, ou `None` para
    /// encerrar.
    async fn attempt(&mut self, failures: &mut u32) -> Option<Option<Duration>> {
        let sandboxed = ashpd::is_sandboxed();
        let backend = if self.config.off() {
            Backend::None
        } else {
            choose(self.config.options.backend, self.session, is_kde(), sandboxed)
        };
        self.board.edit(|r| {
            r.backend = backend;
            r.can_redirect = backend == Backend::Kde;
        });
        if self.config.off() {
            self.board.begin(&self.config, Slot::Off);
            self.board.service(Service::Stopped);
            return Some(None);
        }
        let since = Instant::now();
        let exit = match backend {
            Backend::Kde => kde::run(self).await,
            Backend::Portal => portal::run(self).await,
            Backend::X11 => self.x11().await,
            _ => {
                self.board.begin(&self.config, Slot::Failed);
                self.board.service(Service::Unsupported);
                return Some(None);
            }
        };
        if since.elapsed() > Duration::from_secs(60) {
            *failures = 0;
        }
        match exit {
            Exit::Stop => None,
            Exit::Again => Some(Some(Duration::ZERO)),
            Exit::Denied(e) => {
                tracing::warn!("atalhos globais recusados: {e}");
                self.board.lost(&e);
                self.board.edit(|r| {
                    r.shortcuts.values_mut().filter(|s| s.slot != Slot::Off).for_each(|s| {
                        s.slot = Slot::Unassigned;
                    })
                });
                self.board.service(Service::PermissionDenied);
                Some(None)
            }
            Exit::Lost(e) => {
                let first = *failures == 0;
                *failures += 1;
                self.fallen = true;
                if first {
                    tracing::warn!("atalhos globais: {e}; nova tentativa em seguida");
                } else {
                    tracing::debug!(failures, "atalhos globais: {e}");
                }
                if self.board.report().shortcuts.is_empty() {
                    self.board.begin(&self.config, Slot::Reconnecting);
                }
                self.board.lost(&e);
                let lasting = *failures >= GIVE_UP;
                self.board.service(if lasting { Service::Unsupported } else { Service::Reconnecting });
                Some(Some(backoff(*failures)))
            }
        }
    }

    /// Registro concluído. Chamado também depois de cada mudança.
    pub fn ready(&mut self) {
        self.board.settle();
        if std::mem::take(&mut self.fallen) {
            self.board.edit(|r| r.recovered += 1);
            tracing::info!("atalhos globais recuperados");
        }
    }

    /// Dorme até o prazo, um pedido novo ou um serviço aparecer no D-Bus.
    /// `false` encerra.
    async fn wait(&mut self, pause: Option<Duration>) -> bool {
        let until = pause.map(|p| tokio::time::Instant::now() + p);
        let mut names = match pause {
            Some(p) if !p.is_zero() => watch_services().await,
            _ => None,
        };
        loop {
            tokio::select! {
                c = self.rx.recv() => match c {
                    None => return false,
                    Some(c) => match self.common(c) {
                        Some(Exit::Stop) => return false,
                        Some(_) => return true,
                        None => {}
                    },
                },
                _ = async { tokio::time::sleep_until(until.unwrap()).await }, if until.is_some() => return true,
                m = async { names.as_mut().unwrap().1.next().await }, if names.is_some() => match m {
                    Some(Ok(m)) if appeared(&m) => {
                        // O serviço acabou de pedir o nome; dá tempo de ele abrir.
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        return true;
                    }
                    Some(_) => {}
                    None => names = None,
                },
            }
        }
    }

    /// Pedidos que não dependem de quem registra. Devolve como o registro atual
    /// deve terminar, se for o caso.
    pub fn common(&mut self, c: Control) -> Option<Exit> {
        match c {
            Control::Config(c) => {
                self.config = c;
                self.board.release_all();
                Some(Exit::Again)
            }
            Control::Reconnect => Some(Exit::Again),
            Control::Stop(tx) => {
                let _ = tx.send(());
                Some(Exit::Stop)
            }
            Control::Redirect(_, tx) | Control::Restore(_, tx) => {
                let _ = tx.send(Err(tr("hotkey.no_redirect").into()));
                None
            }
            Control::Configure => {
                open_settings();
                None
            }
            Control::Apply(_) => Some(Exit::Again),
            Control::Suspend(_) => None,
        }
    }

    async fn x11(&mut self) -> Exit {
        self.board.service(Service::Registering);
        // O registro falharia calado sem um servidor X.
        if let Err(e) = x11rb::connect(None) {
            return Exit::Lost(format!("X11: {e}"));
        }
        let mut native = match Native::new(&self.board) {
            Ok(n) => n,
            Err(e) => return Exit::Lost(e),
        };
        native.apply(&self.config, &self.board);
        self.ready();
        let mut resume: Option<Instant> = None;
        loop {
            let c = match resume {
                None => self.rx.recv().await,
                Some(t) => match tokio::time::timeout_at(t.into(), self.rx.recv()).await {
                    Ok(c) => c,
                    Err(_) => {
                        resume = None;
                        native.apply(&self.config, &self.board);
                        continue;
                    }
                },
            };
            match c {
                None => return Exit::Stop,
                Some(Control::Suspend(until)) => {
                    if resume.is_none() && until > Instant::now() {
                        native.release();
                    }
                    if resume.is_some() || until > Instant::now() {
                        resume = Some(until);
                    }
                }
                Some(c) => {
                    if matches!(c, Control::Stop(_)) {
                        native.release();
                    }
                    if let Some(exit) = self.common(c) {
                        native.release();
                        return exit;
                    }
                }
            }
        }
    }
}

/// Serviços cuja chegada vale uma nova tentativa imediata.
const SERVICES: [&str; 2] = [kde::SERVICE, portal::SERVICE];

async fn watch_services() -> Option<(Connection, MessageStream)> {
    let c = Connection::session().await.ok()?;
    let s = owner_changes(&c).await.ok()?;
    Some((c, s))
}

/// Avisos de nomes que entram e saem do D-Bus.
pub(super) async fn owner_changes(c: &Connection) -> zbus::Result<MessageStream> {
    signals(c, "org.freedesktop.DBus", Some("NameOwnerChanged")).await
}

pub(super) async fn signals(
    c: &Connection,
    interface: &'static str,
    member: Option<&'static str>,
) -> zbus::Result<MessageStream> {
    let mut rule = MatchRule::builder().msg_type(Type::Signal).interface(interface);
    if let Some(m) = member {
        rule = rule.member(m);
    }
    MessageStream::for_match_rule(rule.build()?, c, std::num::NonZeroUsize::new(256)).await
}

/// Nome, dono antigo e dono novo.
pub(super) fn owner_change(m: &Message) -> Option<(String, String, String)> {
    m.body().deserialize().ok()
}

fn appeared(m: &Message) -> bool {
    owner_change(m).is_some_and(|(n, _, new)| !new.is_empty() && SERVICES.contains(&n.as_str()))
}

/// Endereço único de quem atende por `name`, se houver alguém.
pub(super) async fn owner_of(c: &Connection, name: &'static str) -> zbus::Result<Option<String>> {
    let bus = DBusProxy::new(c).await?;
    match bus.get_name_owner(name.try_into()?).await {
        Ok(o) => Ok(Some(o.to_string())),
        Err(zbus::fdo::Error::NameHasNoOwner(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Bloqueio da tela e suspensão: a soltura de uma tecla pode se perder.
pub(super) async fn interruptions(session: &Connection) -> futures_util::stream::SelectAll<MessageStream> {
    let mut all = futures_util::stream::SelectAll::new();
    if let Ok(s) = signals(session, "org.freedesktop.ScreenSaver", Some("ActiveChanged")).await {
        all.push(s);
    }
    if let Ok(c) = Connection::system().await
        && let Ok(s) = signals(&c, "org.freedesktop.login1.Manager", Some("PrepareForSleep")).await
    {
        all.push(s);
    }
    all
}

/// Abre a tela de atalhos do ambiente, se for conhecida.
pub(super) fn open_settings() {
    let kde: &[&[&str]] =
        &[&["systemsettings", "kcm_keys"], &["kcmshell6", "kcm_keys"], &["kcmshell5", "kcm_keys"]];
    let gnome: &[&[&str]] = &[&["gnome-control-center", "keyboard"]];
    for c in if is_kde() { kde } else { gnome } {
        let r = std::process::Command::new(c[0])
            .args(&c[1..])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Ok(mut child) = r {
            // Recolhe o processo ao terminar, sem deixar zumbis.
            let _ = std::thread::Builder::new().name("settings".into()).spawn(move || child.wait());
            return;
        }
    }
    tracing::warn!("tela de atalhos do sistema não encontrada");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backend_follows_the_session_and_not_display() {
        use HotkeyBackend as W;
        let c = choose;
        assert_eq!(c(W::Auto, Session::Wayland, true, false), Backend::Kde);
        assert_eq!(c(W::Auto, Session::Wayland, false, false), Backend::Portal);
        assert_eq!(c(W::Auto, Session::Wayland, true, true), Backend::Portal, "Flatpak");
        assert_eq!(c(W::Auto, Session::X11, true, false), Backend::X11);
        assert_eq!(c(W::X11, Session::Wayland, false, false), Backend::Portal, "nunca X11 no Wayland");
        assert_eq!(c(W::Portal, Session::Wayland, true, false), Backend::Portal);
        assert_eq!(c(W::Auto, Session::Headless, true, false), Backend::None);
    }

    #[test]
    fn retries_slow_down_to_half_a_minute() {
        let secs: Vec<u64> = (0..9).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(secs, [0, 1, 2, 4, 8, 15, 30, 30, 30]);
    }
}
