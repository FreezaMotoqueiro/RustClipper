//! Avisos próprios sobre a tela: não recebem foco nem cliques, não aparecem na
//! barra de tarefas e somem sozinhos.
//!
//! Uma única thread cuida de tudo. Sem avisos à vista ela fica parada e, depois
//! de alguns segundos, fecha até a conexão com o sistema gráfico.

mod draw;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

use crate::Session;
use crate::monitors::Monitor;
use anyhow::{Result, bail};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
pub use draw::{INTER_REGULAR, INTER_SEMIBOLD, Sketch, sketch};
use rustclipper_core::settings::Corner;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Avisos ao mesmo tempo na tela; os seguintes esperam.
const VISIBLE: usize = 3;
/// Avisos esperando. Com a fila cheia, o mais antigo dela é descartado.
const WAITING: usize = 6;
const FRAME: Duration = Duration::from_millis(16);
const ANIMATION: Duration = Duration::from_millis(160);
/// Sem avisos por este tempo, a conexão é fechada.
const LINGER: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    App,
    Record,
    Replay,
    Shot,
    Region,
    Copy,
    Microphone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub icon: Icon,
    pub tone: Tone,
    pub title: String,
    pub body: String,
    /// Avisos do mesmo grupo se juntam em um só, com a contagem.
    pub group: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub corner: Corner,
    pub seconds: f32,
    /// De 0 a 1.
    pub opacity: f32,
    /// `None` deixa a escolha com o sistema.
    pub monitor: Option<Monitor>,
}

/// O que esta plataforma permite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Support {
    /// O sistema retira o aviso das capturas de tela e de vídeo.
    pub hidden_from_capture: bool,
}

/// Imagem pronta para a tela: BGRA com alfa pré-multiplicado.
pub(crate) struct Canvas {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub pixels: Vec<u8>,
}

/// Janela do sistema que mostra a pilha de avisos.
pub(crate) trait Backend {
    fn scale(&mut self, look: &Look) -> f64;
    /// Mostra ou atualiza a pilha no canto escolhido.
    fn present(&mut self, canvas: &Canvas, look: &Look) -> Result<()>;
    /// Retira tudo da tela e espera o sistema confirmar.
    fn hide(&mut self) -> Result<()>;
    /// Trata o que o sistema enviou.
    fn pump(&mut self) -> Result<()>;
    /// O sistema retira a janela das capturas de tela e de vídeo.
    fn hidden_from_capture(&self) -> bool {
        false
    }
}

fn open(session: Session) -> Result<Box<dyn Backend>> {
    match session {
        #[cfg(target_os = "linux")]
        Session::X11 => Ok(Box::new(x11::Window::open()?)),
        #[cfg(target_os = "linux")]
        Session::Wayland => Ok(Box::new(wayland::Window::open()?)),
        #[cfg(windows)]
        Session::Windows => Ok(Box::new(windows::Window::open()?)),
        _ => bail!("sem sessão gráfica"),
    }
}

fn probe(session: Session) -> Result<Support> {
    Ok(Support { hidden_from_capture: open(session)?.hidden_from_capture() })
}

enum Order {
    Show(Card, Look),
    Clear(Sender<()>),
}

/// Destino de um aviso que a tela recusou.
type Fallback = Box<dyn Fn(Card) + Send + Sync>;

pub struct Overlay {
    tx: Sender<Order>,
    visible: Arc<AtomicBool>,
    support: std::result::Result<Support, String>,
}

impl Overlay {
    pub fn start(session: Session, fallback: impl Fn(Card) + Send + Sync + 'static) -> Self {
        let support = probe(session).map_err(|e| format!("{e:#}"));
        match &support {
            Ok(s) => tracing::info!(?session, ?s, "avisos próprios disponíveis"),
            Err(e) => tracing::info!(?session, "avisos próprios indisponíveis: {e}"),
        }
        let (tx, rx) = bounded(32);
        let visible = Arc::new(AtomicBool::new(false));
        if support.is_ok() {
            let visible = visible.clone();
            // As janelas pertencem à thread que as cria.
            let r = std::thread::Builder::new().name("overlay".into()).spawn(move || {
                Stage { session, fallback: Box::new(fallback), visible, backend: None, deck: Deck::default() }
                    .run(&rx)
            });
            if let Err(e) = r {
                tracing::error!("thread overlay: {e}");
            }
        }
        Self { tx, visible, support }
    }

    /// O erro diz por que não há avisos próprios nesta sessão.
    pub fn support(&self) -> std::result::Result<Support, &str> {
        self.support.as_ref().copied().map_err(String::as_str)
    }

    /// Nunca bloqueia: com a thread ocupada demais, o aviso é descartado.
    pub fn show(&self, card: Card, look: Look) {
        if self.tx.try_send(Order::Show(card, look)).is_err() {
            tracing::warn!("fila de avisos cheia");
        }
    }

    /// Tira os avisos da frente até o próximo, antes de uma captura de tela.
    /// `true` se havia algum.
    pub fn clear(&self) -> bool {
        if !self.visible.load(Relaxed) {
            return false;
        }
        let (tx, rx) = bounded(1);
        self.tx.try_send(Order::Clear(tx)).is_ok() && rx.recv_timeout(Duration::from_millis(500)).is_ok()
    }
}

struct Shown {
    card: Card,
    count: u32,
    since: Instant,
    until: Instant,
}

impl Shown {
    /// 0 fora da tela, 1 inteiro.
    fn presence(&self, now: Instant) -> f32 {
        let k = |d: Duration| (d.as_secs_f32() / ANIMATION.as_secs_f32()).min(1.0);
        let x =
            k(now.saturating_duration_since(self.since)).min(k(self.until.saturating_duration_since(now)));
        // Desacelera ao chegar.
        1.0 - (1.0 - x).powi(3)
    }

    fn moving(&self, now: Instant) -> bool {
        now < self.since + ANIMATION || now + ANIMATION > self.until
    }
}

/// O que está na tela e o que espera, sem nada do sistema gráfico.
#[derive(Default)]
struct Deck {
    shown: Vec<Shown>,
    waiting: Vec<(Card, f32)>,
}

impl Deck {
    fn add(&mut self, card: Card, seconds: f32, now: Instant) {
        let hold = Duration::from_secs_f32(seconds.clamp(1.0, 30.0));
        let same = |c: &Card| c.group.is_some() && c.group == card.group && c.tone == card.tone;
        if let Some(s) = self.shown.iter_mut().find(|s| same(&s.card) && s.until > now + ANIMATION) {
            s.count += 1;
            s.until = now + hold + ANIMATION;
            s.card = card;
        } else if self.shown.len() < VISIBLE {
            self.shown.push(Shown { card, count: 1, since: now, until: now + hold + 2 * ANIMATION });
        } else {
            if self.waiting.len() >= WAITING {
                self.waiting.remove(0);
            }
            self.waiting.push((card, seconds));
        }
    }

    fn advance(&mut self, now: Instant) {
        self.shown.retain(|s| s.until > now);
        while self.shown.len() < VISIBLE && !self.waiting.is_empty() {
            let (card, seconds) = self.waiting.remove(0);
            self.add(card, seconds, now);
        }
    }

    /// Quando a imagem muda de novo; `None` sem nada na tela.
    fn next(&self, now: Instant) -> Option<Instant> {
        let at = |s: &Shown| if s.moving(now) { now + FRAME } else { s.until - ANIMATION };
        self.shown.iter().map(at).min()
    }
}

struct Stage {
    session: Session,
    fallback: Fallback,
    visible: Arc<AtomicBool>,
    backend: Option<Box<dyn Backend>>,
    deck: Deck,
}

impl Stage {
    fn run(&mut self, rx: &Receiver<Order>) {
        let mut look = None;
        // Entre a retirada para uma captura de tela e o aviso dela.
        let mut covered = false;
        loop {
            let now = Instant::now();
            let order = match self.deck.next(now) {
                Some(at) => rx.recv_deadline(at),
                None if self.backend.is_some() => rx.recv_timeout(LINGER),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match order {
                Ok(Order::Show(card, l)) => {
                    covered = false;
                    self.deck.add(card, l.seconds, Instant::now());
                    look = Some(l);
                }
                Ok(Order::Clear(done)) => {
                    covered = true;
                    self.hide();
                    let _ = done.send(());
                    continue;
                }
                Err(RecvTimeoutError::Timeout) if self.deck.shown.is_empty() => {
                    self.backend = None;
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.deck.advance(Instant::now());
            let Some(l) = &look else { continue };
            if covered {
                continue;
            }
            if self.deck.shown.is_empty() {
                self.hide();
            } else if let Err(e) = self.paint(l) {
                tracing::warn!("aviso próprio não exibido: {e:#}");
                self.backend = None;
                self.visible.store(false, Relaxed);
                let deck = std::mem::take(&mut self.deck);
                let cards = deck.shown.into_iter().map(|s| s.card);
                cards.chain(deck.waiting.into_iter().map(|w| w.0)).for_each(|c| (self.fallback)(c));
            }
        }
    }

    fn hide(&mut self) {
        if let Some(b) = &mut self.backend
            && let Err(e) = b.hide()
        {
            tracing::debug!("retirando o aviso: {e:#}");
            self.backend = None;
        }
        self.visible.store(false, Relaxed);
    }

    fn paint(&mut self, look: &Look) -> Result<()> {
        if self.backend.is_none() {
            self.backend = Some(open(self.session)?);
        }
        let Some(b) = &mut self.backend else { return Ok(()) };
        b.pump()?;
        let now = Instant::now();
        let cards: Vec<_> = self.deck.shown.iter().map(|s| (&s.card, s.count, s.presence(now))).collect();
        let canvas = draw::stack(&cards, look, b.scale(look));
        b.present(&canvas, look)?;
        self.visible.store(true, Relaxed);
        Ok(())
    }
}

/// Canto superior esquerdo de uma pilha com este tamanho, em pixels físicos.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn origin(m: &Monitor, corner: Corner, (w, h): (u32, u32)) -> (i32, i32) {
    let (right, bottom) = (m.width as i32 - w as i32, m.height as i32 - h as i32);
    let x = match corner {
        Corner::TopLeft | Corner::BottomLeft => 0,
        Corner::TopCenter | Corner::BottomCenter => right / 2,
        Corner::TopRight | Corner::BottomRight => right,
    };
    let top = matches!(corner, Corner::TopLeft | Corner::TopCenter | Corner::TopRight);
    (m.x + x, m.y + if top { 0 } else { bottom })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, group: Option<&'static str>) -> Card {
        Card { icon: Icon::Shot, tone: Tone::Success, title: title.into(), body: String::new(), group }
    }

    #[test]
    fn repeated_events_become_one_card() {
        let mut d = Deck::default();
        let t = Instant::now();
        for i in 0..10 {
            d.add(card(&i.to_string(), Some("shot")), 3.0, t + Duration::from_millis(i * 100));
        }
        assert_eq!((d.shown.len(), d.shown[0].count, d.waiting.len()), (1, 10, 0));
        assert_eq!(d.shown[0].card.title, "9", "mostra o mais novo");
        // Uma falha não se esconde entre os sucessos.
        d.add(Card { tone: Tone::Error, ..card("erro", Some("shot")) }, 3.0, t);
        assert_eq!(d.shown.len(), 2);
    }

    #[test]
    fn the_queue_is_bounded_and_ends_empty() {
        let mut d = Deck::default();
        let t = Instant::now();
        assert!(d.next(t).is_none(), "nada na tela, nada a redesenhar");
        for i in 0..30 {
            d.add(card(&i.to_string(), None), 3.0, t);
        }
        assert_eq!((d.shown.len(), d.waiting.len()), (VISIBLE, WAITING));
        let still = t + Duration::from_secs(1);
        assert!(d.next(still).unwrap() > still + Duration::from_secs(1), "parado não redesenha");
        let mut now = t;
        for _ in 0..4 {
            now += Duration::from_secs(4);
            d.advance(now);
        }
        assert!(d.shown.is_empty() && d.waiting.is_empty() && d.next(now).is_none());
    }

    #[test]
    fn position_follows_the_monitor() {
        let m = Monitor {
            id: "A".into(),
            name: "A".into(),
            manufacturer: None,
            x: -1080,
            y: -200,
            width: 1080,
            height: 1920,
            native: None,
            refresh_hz: 60.0,
            scale: 1.0,
            portrait: true,
            primary: false,
            hdr: None,
            handle: 0,
        };
        assert_eq!(origin(&m, Corner::TopLeft, (400, 100)), (-1080, -200));
        assert_eq!(origin(&m, Corner::TopRight, (400, 100)), (-400, -200));
        assert_eq!(origin(&m, Corner::BottomCenter, (400, 100)), (-740, 1620));
    }
}
