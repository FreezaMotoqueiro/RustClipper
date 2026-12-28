//! Decide por onde cada aviso aparece: só no programa, por cima da tela ou
//! pelo sistema. Um evento nunca gera dois avisos externos.

use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::{CaptureGuard, Notifications, NotifyMethod, NotifyScreen};
use rustclipper_platform::monitors::Monitor;
use rustclipper_platform::overlay::{Card, Icon, Support, Tone};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub(crate) struct Notice {
    pub card: Card,
    /// Nome do jogo ou do arquivo, omitido se o usuário preferir.
    pub name: Option<String>,
    /// Arquivo que o aviso do sistema oferece abrir.
    pub path: Option<PathBuf>,
}

impl Notice {
    pub fn new(icon: Icon, tone: Tone, title: impl Into<String>, body: impl Into<String>) -> Self {
        let card = Card { icon, tone, title: title.into(), body: body.into(), group: None };
        Self { card, name: None, path: None }
    }

    /// Com duas linhas, a primeira é o título.
    pub fn text(text: &str, error: bool) -> Self {
        let tone = if error { Tone::Error } else { Tone::Info };
        let (title, body) = text.split_once('\n').unwrap_or((rustclipper_core::APP_NAME, text));
        Self::new(Icon::App, tone, title, body)
    }

    pub fn failure(icon: Icon, title: &str, e: &anyhow::Error) -> Self {
        Self::new(icon, Tone::Error, title, reason(e))
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into()).filter(|n| !n.is_empty());
        self
    }

    pub fn grouped(mut self, group: &'static str) -> Self {
        self.card.group = Some(group);
        self
    }

    pub fn error(&self) -> bool {
        matches!(self.card.tone, Tone::Error | Tone::Warning)
    }

    /// Texto do histórico, sempre completo.
    pub fn history(&self) -> String {
        let title = Some(&self.card.title).filter(|t| *t != rustclipper_core::APP_NAME);
        let parts = [title, Some(&self.card.body), self.name.as_ref()];
        parts.into_iter().flatten().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("\n")
    }

    /// O que aparece fora do programa.
    pub fn outside(&self, hide_names: bool) -> Card {
        let mut c = self.card.clone();
        if let Some(n) = self.name.as_ref().filter(|_| !hide_names) {
            c.body = if c.body.is_empty() { n.clone() } else { format!("{}\n{n}", c.body) };
        }
        c
    }
}

/// Causa que o usuário entende. Os detalhes técnicos ficam no log.
pub(crate) fn reason(e: &anyhow::Error) -> String {
    let full = e.chain().any(|c| {
        c.downcast_ref::<std::io::Error>().is_some_and(|i| {
            matches!(i.kind(), std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded)
        }) || c.to_string().contains("No space left")
    });
    if full {
        return tr("notice.no_space").into();
    }
    e.to_string().lines().next().unwrap_or_default().to_string()
}

/// O que está acontecendo no instante do aviso.
pub(crate) struct Scene<'a> {
    pub game: bool,
    pub recording: bool,
    /// A janela está minimizada ou fechada.
    pub hidden: bool,
    /// Monitores que estão sendo capturados inteiros.
    pub captured: Vec<String>,
    pub monitors: &'a [Monitor],
    /// Avisos próprios, se houver suporte.
    pub overlay: Option<Support>,
    /// O usuário ligou o "Não perturbe" do sistema.
    pub quiet: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Route {
    /// Só no histórico e na janela do programa.
    Inside,
    /// Só o som, para não aparecer na gravação.
    Sound,
    /// `None` deixa o sistema escolher o monitor em uso.
    Overlay(Option<Monitor>),
    System,
}

pub(crate) fn route(n: &Notifications, s: &Scene) -> Route {
    let muted = !n.enabled
        || n.method == NotifyMethod::Internal
        || (s.game && !n.during_games)
        || (s.recording && !n.during_recordings)
        || (s.hidden && !n.when_minimized);
    if muted {
        return Route::Inside;
    }
    let overlay = s.overlay.filter(|_| n.method != NotifyMethod::System);
    let Some(support) = overlay else {
        // Não há como saber em que tela o aviso do sistema aparece, nem como
        // retirá-lo da imagem.
        return match n.guard {
            _ if s.captured.is_empty() => Route::System,
            CaptureGuard::Show => Route::System,
            CaptureGuard::SoundOnly => Route::Sound,
            CaptureGuard::Hide | CaptureGuard::OtherMonitor => Route::Inside,
        };
    };
    if s.quiet {
        return Route::Inside;
    }
    let primary = s.monitors.iter().find(|m| m.primary).or(s.monitors.first());
    let by_id = |id: &String| s.monitors.iter().find(|m| m.id == *id);
    let screen = match n.screen {
        NotifyScreen::Primary => primary,
        NotifyScreen::Captured => s.captured.first().and_then(by_id).or(primary),
        NotifyScreen::Secondary => s.monitors.iter().find(|m| !m.primary).or(primary),
        NotifyScreen::Specific => n.screen_id.as_ref().and_then(by_id).or(primary),
        NotifyScreen::Game => None,
    };
    let recorded = |m: Option<&Monitor>| match m {
        Some(m) => s.captured.contains(&m.id),
        None => !s.captured.is_empty(),
    };
    if support.hidden_from_capture || !recorded(screen) {
        return Route::Overlay(screen.cloned());
    }
    match n.guard {
        CaptureGuard::Show => Route::Overlay(screen.cloned()),
        CaptureGuard::Hide => Route::Inside,
        CaptureGuard::SoundOnly => Route::Sound,
        CaptureGuard::OtherMonitor => match s.monitors.iter().find(|m| !recorded(Some(m))) {
            Some(m) => Route::Overlay(Some(m.clone())),
            None => Route::Inside,
        },
    }
}

/// `2560 × 1440 • PNG`
pub(crate) fn dimensions((w, h): (u32, u32), detail: &str) -> String {
    tr_with("notice.size", &[("width", &w.to_string()), ("height", &h.to_string()), ("detail", detail)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: &str, primary: bool) -> Monitor {
        Monitor {
            id: id.into(),
            name: id.into(),
            manufacturer: None,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            native: None,
            refresh_hz: 60.0,
            scale: 1.0,
            portrait: false,
            primary,
            hdr: None,
            handle: 0,
        }
    }

    fn scene(monitors: &[Monitor]) -> Scene<'_> {
        Scene {
            game: false,
            recording: false,
            hidden: false,
            captured: vec![],
            monitors,
            overlay: Some(Support { hidden_from_capture: false }),
            quiet: false,
        }
    }

    fn id(r: Route) -> String {
        match r {
            Route::Overlay(Some(m)) => m.id,
            r => format!("{r:?}"),
        }
    }

    #[test]
    fn each_preference_silences_only_its_situation() {
        let all = [monitor("A", true)];
        let n = Notifications::default();
        let mut s = scene(&all);
        (s.game, s.recording, s.hidden) = (true, true, true);
        assert_eq!(id(route(&n, &s)), "A", "por padrão aparece jogando, gravando e minimizado");
        for off in [
            Notifications { enabled: false, ..n.clone() },
            Notifications { during_games: false, ..n.clone() },
            Notifications { during_recordings: false, ..n.clone() },
            Notifications { when_minimized: false, ..n.clone() },
            Notifications { method: NotifyMethod::Internal, ..n.clone() },
        ] {
            assert_eq!(route(&off, &s), Route::Inside);
        }
        let games = Notifications { during_games: false, ..n };
        assert_eq!(id(route(&games, &scene(&all))), "A");
    }

    #[test]
    fn the_system_takes_over_without_an_overlay() {
        let all = [monitor("A", true)];
        let mut s = scene(&all);
        let system = Notifications { method: NotifyMethod::System, ..Default::default() };
        assert_eq!(route(&system, &s), Route::System);
        s.quiet = true;
        assert_eq!(route(&Notifications::default(), &s), Route::Inside, "respeita o Não perturbe");
        (s.quiet, s.overlay) = (false, None);
        for method in [NotifyMethod::Auto, NotifyMethod::Overlay] {
            let n = Notifications { method, ..Default::default() };
            assert_eq!(route(&n, &s), Route::System);
        }
    }

    #[test]
    fn recordings_can_be_kept_clean() {
        let all = [monitor("A", true), monitor("B", false)];
        let mut s = scene(&all);
        s.captured = vec!["A".into()];
        let with = |guard| Notifications { guard, ..Default::default() };
        assert_eq!(id(route(&with(CaptureGuard::Show), &s)), "A");
        assert_eq!(route(&with(CaptureGuard::Hide), &s), Route::Inside);
        assert_eq!(route(&with(CaptureGuard::SoundOnly), &s), Route::Sound);
        assert_eq!(id(route(&with(CaptureGuard::OtherMonitor), &s)), "B");
        // Em um monitor que não está sendo gravado não há o que proteger.
        let second = Notifications { screen: NotifyScreen::Secondary, ..with(CaptureGuard::Hide) };
        assert_eq!(id(route(&second, &s)), "B");
        s.captured.push("B".into());
        assert_eq!(route(&with(CaptureGuard::OtherMonitor), &s), Route::Inside);
        // Quando o sistema retira o aviso da imagem, ele sempre aparece.
        s.overlay = Some(Support { hidden_from_capture: true });
        assert_eq!(id(route(&with(CaptureGuard::Hide), &s)), "A");
    }

    #[test]
    fn a_missing_monitor_falls_back_to_the_main_one() {
        let all = [monitor("A", true)];
        let mut n = Notifications { screen: NotifyScreen::Specific, ..Default::default() };
        n.screen_id = Some("desligado".into());
        assert_eq!(id(route(&n, &scene(&all))), "A");
        n.screen = NotifyScreen::Secondary;
        assert_eq!(id(route(&n, &scene(&all))), "A");
        n.screen = NotifyScreen::Game;
        assert_eq!(route(&n, &scene(&all)), Route::Overlay(None));
    }

    #[test]
    fn names_are_hidden_outside_but_kept_in_the_history() {
        let n = Notice::new(Icon::Record, Tone::Success, "Gravação salva", "12 s").named("video.mp4");
        assert_eq!(n.outside(false).body, "12 s\nvideo.mp4");
        assert_eq!(n.outside(true).body, "12 s");
        assert_eq!(n.history(), "Gravação salva\n12 s\nvideo.mp4");
        let full = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::StorageFull));
        assert_eq!(reason(&full.context("salvando")), tr("notice.no_space"));
    }
}
