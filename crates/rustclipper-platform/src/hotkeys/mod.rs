//! Atalhos globais: um único dono, no processo de captura.
//!
//! No Plasma usa o KGlobalAccel, o registro do próprio KDE. Nos outros ambientes
//! Wayland usa o portal GlobalShortcuts; no X11 e no Windows, o registro oficial
//! de teclas. Nenhuma tecla é lida fora disso.

#[cfg(target_os = "linux")]
mod kde;
pub mod keys;
#[cfg(target_os = "linux")]
mod linux;
mod native;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(target_os = "linux")]
pub mod redirect;

#[cfg(windows)]
pub(crate) use native::message_loop;

use crate::Session;
use crossbeam_channel::{Sender, bounded};
use keys::Combo;
use parking_lot::Mutex;
use rustclipper_core::settings::{HotkeyOptions, HotkeyPriority};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// `true` quando a tecla é pressionada, `false` quando é solta.
pub type OnHotkey = Arc<dyn Fn(&str, bool) + Send + Sync>;
pub type Bindings = BTreeMap<String, String>;

/// Quem está registrando os atalhos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backend {
    #[default]
    None,
    Kde,
    Portal,
    X11,
    Windows,
}

impl Backend {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "-",
            Self::Kde => "KGlobalAccel",
            Self::Portal => "GlobalShortcuts Portal",
            Self::X11 => "X11",
            Self::Windows => "Windows",
        }
    }
}

/// Situação do serviço como um todo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    #[default]
    Initializing,
    /// O ambiente gráfico ainda não está pronto.
    WaitingForSession,
    RequestingPermission,
    Registering,
    Active,
    PartiallyActive,
    Reconnecting,
    PermissionDenied,
    Unsupported,
    Stopped,
}

impl Service {
    pub fn key(self) -> &'static str {
        match self {
            Self::Initializing => "hotkey.service.initializing",
            Self::WaitingForSession => "hotkey.service.session",
            Self::RequestingPermission => "hotkey.service.permission",
            Self::Registering => "hotkey.service.registering",
            Self::Active => "hotkey.service.active",
            Self::PartiallyActive => "hotkey.service.partial",
            Self::Reconnecting => "hotkey.service.reconnecting",
            Self::PermissionDenied => "hotkey.service.denied",
            Self::Unsupported => "hotkey.service.unsupported",
            Self::Stopped => "hotkey.service.stopped",
        }
    }
}

/// Situação de um atalho.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slot {
    /// Sem combinação escolhida.
    #[default]
    Off,
    Active,
    /// Registrado com outra combinação, escolhida no sistema.
    Changed,
    /// O sistema conhece a ação, mas não lhe deu nenhuma tecla.
    Unassigned,
    /// Outro programa usa a combinação.
    Conflict,
    /// Tecla de outro programa encaminhada por autorização do usuário.
    Redirected,
    /// À espera do sistema ou do usuário.
    Waiting,
    Reconnecting,
    Failed,
}

impl Slot {
    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "hotkey.slot.off",
            Self::Active => "hotkey.slot.active",
            Self::Changed => "hotkey.slot.changed",
            Self::Unassigned => "hotkey.slot.unassigned",
            Self::Conflict => "hotkey.slot.conflict",
            Self::Redirected => "hotkey.slot.redirected",
            Self::Waiting => "hotkey.slot.waiting",
            Self::Reconnecting => "hotkey.slot.reconnecting",
            Self::Failed => "hotkey.slot.failed",
        }
    }
    /// Uma tecla pressionada agora chega ao programa.
    pub fn works(self) -> bool {
        matches!(self, Self::Active | Self::Changed | Self::Redirected)
    }
}

/// Ação de outro programa que usa uma combinação.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub component: String,
    pub action: String,
    pub context: String,
    pub app: String,
    pub name: String,
}

impl Owner {
    /// Programa e ação, sem repetir quando os nomes são iguais.
    pub fn label(&self) -> String {
        if self.name.is_empty() || self.name == self.app {
            self.app.clone()
        } else {
            format!("{} ({})", self.app, self.name)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub slot: Slot,
    /// Combinação pedida, já no formato da interface.
    pub requested: String,
    /// Combinação que o sistema concedeu.
    pub assigned: String,
    /// Dono da combinação: quem está em conflito, ou quem a cedeu.
    pub owner: Option<Owner>,
    pub error: Option<String>,
    /// Eventos recebidos desde o início e a hora do último, em ms desde 1970.
    pub received: u64,
    pub last_ms: Option<i64>,
}

/// Teste pedido pela interface: o próximo evento é mostrado, não executado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Test {
    /// Vazio testa qualquer atalho.
    pub action: String,
    /// Atalho que chegou.
    pub heard: Option<String>,
    /// Tempo entre o início do teste e o evento.
    pub received_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub backend: Backend,
    pub desktop: String,
    pub service: Service,
    /// Motivo da última falha de conexão, mesmo depois de recuperada.
    pub last_error: Option<String>,
    /// Quantas vezes o registro foi refeito sozinho.
    pub recovered: u32,
    /// O ambiente permite redirecionar teclas de outros programas.
    pub can_redirect: bool,
    pub shortcuts: BTreeMap<String, Shortcut>,
    pub test: Option<Test>,
}

impl Report {
    pub fn count(&self, f: impl Fn(Slot) -> bool) -> usize {
        self.shortcuts.values().filter(|s| f(s.slot)).count()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub bindings: Bindings,
    pub options: HotkeyOptions,
}

impl Config {
    fn off(&self) -> bool {
        self.options.priority == HotkeyPriority::Disabled
    }
    /// Combinação de cada ação; `None` quando não há ou não é válida.
    fn combos(&self) -> impl Iterator<Item = (&String, Option<Combo>)> {
        self.bindings.iter().map(|(a, t)| (a, Combo::parse(t).ok().filter(|_| !t.is_empty())))
    }
}

type Answer = Sender<Result<(), String>>;

/// Pedidos ao dono dos atalhos, atendidos em ordem.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
enum Control {
    Config(Config),
    Reconnect,
    /// Impõe a combinação do RustClipper sobre a que o sistema guardou.
    Apply(String),
    /// Solta as teclas até este instante, para o usuário digitar uma nova.
    Suspend(Instant),
    Redirect(String, Answer),
    Restore(String, Answer),
    /// Abre a tela de atalhos do sistema.
    Configure,
    Stop(Sender<()>),
}

#[cfg(target_os = "linux")]
type ControlTx = tokio::sync::mpsc::UnboundedSender<Control>;
#[cfg(not(target_os = "linux"))]
type ControlTx = Sender<Control>;

/// O que o dono dos atalhos precisa saber ao iniciar.
pub struct Setup {
    pub config: Config,
    pub session: Session,
    /// Pasta de estado do programa.
    pub state: PathBuf,
    pub describe: fn(&str) -> String,
    pub on: OnHotkey,
}

#[derive(Clone)]
pub struct Hotkeys {
    tx: ControlTx,
    board: Arc<Board>,
}

impl Hotkeys {
    pub fn start(setup: Setup) -> Self {
        let board = Arc::new(Board::new(setup.on.clone()));
        #[cfg(target_os = "linux")]
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        #[cfg(not(target_os = "linux"))]
        let (tx, rx) = crossbeam_channel::unbounded();
        let b = board.clone();
        let r = std::thread::Builder::new().name("hotkeys".into()).spawn(move || {
            #[cfg(target_os = "linux")]
            linux::run(setup, rx, b);
            #[cfg(not(target_os = "linux"))]
            native::run(setup, rx, b);
        });
        if let Err(e) = r {
            tracing::error!("thread de atalhos: {e}");
        }
        Self { tx, board }
    }

    pub fn update(&self, config: Config) {
        let _ = self.tx.send(Control::Config(config));
    }
    pub fn reconnect(&self) {
        let _ = self.tx.send(Control::Reconnect);
    }
    pub fn apply(&self, action: &str) {
        let _ = self.tx.send(Control::Apply(action.into()));
    }
    /// Solta as teclas por alguns segundos. Quem edita renova o pedido.
    pub fn suspend(&self, on: bool) {
        let time = if on { Duration::from_secs(4) } else { Duration::ZERO };
        let _ = self.tx.send(Control::Suspend(Instant::now() + time));
    }
    pub fn configure(&self) {
        let _ = self.tx.send(Control::Configure);
    }

    /// Encaminha para o RustClipper a tecla de outro programa. Bloqueia até o
    /// sistema responder.
    pub fn redirect(&self, action: &str) -> Result<(), String> {
        self.ask(|tx| Control::Redirect(action.into(), tx))
    }
    /// Desfaz o redirecionamento e devolve a tecla.
    pub fn restore(&self, action: &str) -> Result<(), String> {
        self.ask(|tx| Control::Restore(action.into(), tx))
    }
    fn ask(&self, c: impl FnOnce(Answer) -> Control) -> Result<(), String> {
        let (tx, rx) = bounded(1);
        let _ = self.tx.send(c(tx));
        rx.recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| Err(rustclipper_core::i18n::tr("hotkey.no_answer").into()))
    }

    pub fn report(&self) -> Report {
        self.board.report()
    }
    /// Começa ou cancela um teste.
    pub fn test(&self, action: Option<String>) {
        self.board.test(action);
    }
    /// Tecla redirecionada que chegou pelo despachante.
    pub fn dispatched(&self, action: &str) {
        self.board.pulse(action);
    }

    /// Libera as teclas. Espera pouco: o programa está fechando.
    pub fn stop(&self) {
        let (tx, rx) = bounded(1);
        if self.tx.send(Control::Stop(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

/// Teclado repetindo a tecla: vale como a mesma pressão.
const REPEAT: Duration = Duration::from_millis(700);
const TEST_LIMIT: Duration = Duration::from_secs(20);

/// Estado visível dos atalhos e o único caminho dos eventos até o programa.
struct Board {
    report: Mutex<Report>,
    /// Teclas pressionadas e o instante do último aviso de cada uma.
    held: Mutex<HashMap<String, Instant>>,
    test: Mutex<Option<(String, Instant)>>,
    on: OnHotkey,
}

impl Board {
    fn new(on: OnHotkey) -> Self {
        Self { report: Mutex::default(), held: Mutex::default(), test: Mutex::new(None), on }
    }

    fn edit(&self, f: impl FnOnce(&mut Report)) {
        f(&mut self.report.lock());
    }

    fn report(&self) -> Report {
        let expired = self.test.lock().as_ref().is_some_and(|(_, t)| t.elapsed() > TEST_LIMIT);
        if expired {
            self.test(None);
        }
        self.report.lock().clone()
    }

    fn test(&self, action: Option<String>) {
        *self.test.lock() = action.clone().map(|a| (a, Instant::now()));
        self.edit(|r| r.test = action.map(|action| Test { action, heard: None, received_ms: None }));
    }

    /// Troca a situação de um atalho sem perder a contagem de eventos.
    fn set(&self, action: &str, new: Shortcut) {
        self.edit(|r| {
            let s = r.shortcuts.entry(action.into()).or_default();
            *s = Shortcut { received: s.received, last_ms: s.last_ms, ..new };
        });
    }

    /// Prepara o painel para uma nova configuração.
    fn begin(&self, config: &Config, slot: Slot) {
        self.edit(|r| r.shortcuts.retain(|a, _| config.bindings.contains_key(a)));
        for (a, c) in config.combos() {
            let requested = c.map(|c| c.label()).unwrap_or_default();
            let slot = if c.is_none() || config.off() { Slot::Off } else { slot };
            self.set(a, Shortcut { slot, requested, ..Default::default() });
        }
    }

    fn service(&self, s: Service) {
        self.edit(|r| {
            if r.service != s {
                tracing::info!(state = ?s, backend = r.backend.label(), "atalhos globais");
                r.service = s;
            }
        });
    }

    /// Calcula o estado do serviço pelos atalhos.
    fn settle(&self) {
        let bad = self.report.lock().count(|s| s != Slot::Off && !s.works());
        self.service(if bad == 0 { Service::Active } else { Service::PartiallyActive });
    }

    /// A conexão caiu: nenhum atalho funciona até ela voltar.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn lost(&self, error: &str) {
        self.release_all();
        self.edit(|r| {
            r.last_error = Some(error.into());
            for s in r.shortcuts.values_mut().filter(|s| s.slot != Slot::Off) {
                // O redirecionamento não depende desta conexão.
                if s.slot != Slot::Redirected {
                    s.slot = Slot::Reconnecting;
                }
            }
        });
    }

    fn event(&self, action: &str, down: bool) {
        {
            let mut held = self.held.lock();
            if down {
                let now = Instant::now();
                let before = held.insert(action.into(), now);
                if before.is_some_and(|t| now - t < REPEAT) {
                    return;
                }
            } else if held.remove(action).is_none() {
                return;
            }
        }
        if !self.record(action, down) {
            (self.on)(action, down);
        }
    }

    /// Pressão sem aviso de soltura, vinda do despachante.
    fn pulse(&self, action: &str) {
        if !self.record(action, true) {
            (self.on)(action, true);
        }
    }

    /// Anota o evento. `true` se um teste o consumiu.
    fn record(&self, action: &str, down: bool) -> bool {
        let test = self
            .test
            .lock()
            .clone()
            .filter(|(a, t)| (a == action || a.is_empty()) && t.elapsed() < TEST_LIMIT);
        let mut r = self.report.lock();
        if down {
            tracing::debug!(action, "atalho recebido");
            if let Some(s) = r.shortcuts.get_mut(action) {
                s.received += 1;
                s.last_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_millis() as i64);
            }
        }
        let Some((_, started)) = test else { return false };
        if let Some(t) = r.test.as_mut().filter(|t| t.received_ms.is_none() && down) {
            t.received_ms = Some(started.elapsed().as_millis() as u64);
            t.heard = Some(action.into());
        }
        true
    }

    /// Solta tudo o que consta como pressionado: um microfone não pode ficar
    /// aberto porque o aviso de soltura se perdeu.
    fn release_all(&self) {
        let held: Vec<String> = self.held.lock().drain().map(|(a, _)| a).collect();
        for a in held {
            (self.on)(&a, false);
        }
    }
}

/// Texto técnico para diagnóstico. Só tem dados dos atalhos do programa.
pub fn describe_report(r: &Report) -> String {
    use std::fmt::Write;
    let mut out = format!(
        "desktop: {}\nbackend: {}\nservice: {:?}\nrecovered: {}\n",
        r.desktop,
        r.backend.label(),
        r.service,
        r.recovered
    );
    if let Some(e) = &r.last_error {
        let _ = writeln!(out, "last error: {e}");
    }
    for (a, s) in &r.shortcuts {
        let _ = write!(
            out,
            "{a}: {:?} requested={:?} assigned={:?} received={}",
            s.slot, s.requested, s.assigned, s.received
        );
        if let Some(o) = &s.owner {
            let _ = write!(out, " owner={}/{}", o.component, o.action);
        }
        if let Some(e) = &s.error {
            let _ = write!(out, " error={e:?}");
        }
        out.push('\n');
    }
    out
}

/// Confere uma combinação digitada pelo usuário.
pub fn validate(text: &str) -> Result<(), String> {
    Combo::parse(text)?.check()
}

/// Forma curta para exibição: `Ctrl+Shift+KeyR` vira `Ctrl+Shift+R`.
pub fn pretty(text: &str) -> String {
    Combo::parse(text).map_or_else(|_| text.into(), |c| c.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_bare_letters_are_not() {
        for (_, k) in rustclipper_core::settings::HOTKEY_ACTIONS {
            if !k.is_empty() {
                validate(k).unwrap();
            }
        }
        assert!(validate("KeyR").is_err());
        assert!(validate("F9").is_ok());
        assert!(validate("PrintScreen").is_ok());
        assert!(validate("Ctrl+Banana").is_err());
        assert_eq!(pretty("Ctrl+Shift+KeyR"), "Ctrl+Shift+R");
        assert_eq!(pretty("Ctrl+F12"), "Ctrl+F12");
    }

    type Log = Arc<Mutex<Vec<(String, bool)>>>;

    fn board() -> (Board, Log) {
        let log = Log::default();
        let l = log.clone();
        let b = Board::new(Arc::new(move |a: &str, d| l.lock().push((a.into(), d))));
        let bindings = Bindings::from([("a".into(), "F9".into()), ("ptt".into(), "F10".into())]);
        b.begin(&Config { bindings, ..Default::default() }, Slot::Active);
        (b, log)
    }

    #[test]
    fn a_held_key_fires_once_and_quick_presses_are_kept() {
        let (b, log) = board();
        for _ in 0..5 {
            b.event("a", true);
        }
        b.event("a", false);
        b.event("a", false);
        assert_eq!(*log.lock(), [("a".into(), true), ("a".into(), false)]);
        for _ in 0..3 {
            b.event("a", true);
            b.event("a", false);
        }
        assert_eq!(log.lock().iter().filter(|e| e.1).count(), 4, "três pressões rápidas e seguidas");
        assert_eq!(b.report().shortcuts["a"].received, 4);
    }

    #[test]
    fn a_lost_connection_releases_push_to_talk() {
        let (b, log) = board();
        b.event("ptt", true);
        b.lost("caiu");
        assert_eq!(*log.lock(), [("ptt".into(), true), ("ptt".into(), false)]);
        let r = b.report();
        assert_eq!(r.shortcuts["ptt"].slot, Slot::Reconnecting);
        assert_eq!(r.last_error.as_deref(), Some("caiu"));
    }

    #[test]
    fn a_test_consumes_the_event_without_running_the_action() {
        let (b, log) = board();
        b.test(Some("a".into()));
        b.event("ptt", true);
        b.event("a", true);
        b.event("a", false);
        assert_eq!(*log.lock(), [("ptt".into(), true)]);
        assert!(b.report().test.unwrap().received_ms.is_some());
        b.test(None);
        b.event("a", true);
        assert_eq!(log.lock().len(), 2);
    }

    #[test]
    fn a_partial_registration_keeps_the_rest_working() {
        let (b, _) = board();
        b.settle();
        assert_eq!(b.report().service, Service::Active);
        b.set("a", Shortcut { slot: Slot::Conflict, ..Default::default() });
        b.settle();
        assert_eq!(b.report().service, Service::PartiallyActive);
        assert_eq!(b.report().count(Slot::works), 1);
    }
}
