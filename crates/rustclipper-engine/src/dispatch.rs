//! Atalhos globais vistos pelo canal local: pedidos da interface e teclas de
//! outros programas que o ambiente entrega pelo despachante.

use crate::protocol::{HotkeyRequest, Reply};
use parking_lot::Mutex;
use rustclipper_core::settings::{HOTKEY_ACTIONS, HotkeyOptions, HotkeyPriority};
use rustclipper_platform::hotkeys::Hotkeys;
use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Tempo para o processo de captura aceitar uma tecla. Depois dele a ação
/// original é executada.
pub const LIMIT: Duration = Duration::from_millis(1000);
/// O motor parado há mais tempo que isto está travado.
const STUCK: Duration = Duration::from_secs(10);

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Tecla entregue pelo despachante.
pub(crate) struct Press<'a> {
    pub action: &'a str,
    pub id: &'a str,
    pub deadline_ms: u64,
    /// Existe uma ação original para o caso de recusa.
    pub alternative: bool,
    pub in_game: bool,
}

#[derive(Default)]
pub(crate) struct Desk {
    pub hotkeys: OnceLock<Hotkeys>,
    pub options: Mutex<HotkeyOptions>,
    beat: Mutex<Option<Instant>>,
    /// Pedidos recentes e a resposta de cada um: um repetido não executa nada.
    seen: Mutex<VecDeque<(String, bool)>>,
}

impl Desk {
    /// O motor deu mais uma volta.
    pub fn alive(&self) {
        *self.beat.lock() = Some(Instant::now());
    }

    pub fn request(&self, r: &HotkeyRequest) -> Reply {
        let Some(h) = self.hotkeys.get() else { return Reply::Ok };
        let done = match r {
            HotkeyRequest::Reconnect => {
                h.reconnect();
                Ok(())
            }
            HotkeyRequest::Apply(a) => {
                h.apply(a);
                Ok(())
            }
            HotkeyRequest::Suspend(on) => {
                h.suspend(*on);
                Ok(())
            }
            HotkeyRequest::Test(a) => {
                h.test(a.clone());
                Ok(())
            }
            HotkeyRequest::Configure => {
                h.configure();
                Ok(())
            }
            HotkeyRequest::Redirect(a) => h.redirect(a),
            HotkeyRequest::Restore(a) => h.restore(a),
        };
        done.map_or_else(Reply::Error, |()| Reply::Ok)
    }

    /// Aceita a tecla e executa a ação, ou recusa sem executar nada. A decisão
    /// acontece uma única vez por pedido.
    pub fn press(&self, p: &Press) -> bool {
        let mut seen = self.seen.lock();
        if let Some((_, answer)) = seen.iter().find(|(id, _)| id == p.id) {
            return *answer;
        }
        let answer = self.accepts(p);
        seen.push_back((p.id.into(), answer));
        if seen.len() > 64 {
            seen.pop_front();
        }
        drop(seen);
        if answer && let Some(h) = self.hotkeys.get() {
            h.dispatched(p.action);
        }
        answer
    }

    fn accepts(&self, p: &Press) -> bool {
        let known = p.action != "push_to_talk" && HOTKEY_ACTIONS.iter().any(|(a, _)| *a == p.action);
        let stuck = self.beat.lock().is_some_and(|t| t.elapsed() > STUCK);
        let options = self.options.lock();
        let wanted = options.takes(p.action, p.in_game)
            || (!p.alternative && options.priority != HotkeyPriority::Disabled);
        known && !stuck && wanted && now_ms() <= p.deadline_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustclipper_core::settings::HotkeyPriority::*;

    fn press<'a>(id: &'a str, action: &'a str) -> Press<'a> {
        Press { action, id, deadline_ms: now_ms() + 1000, alternative: true, in_game: false }
    }
    fn desk(priority: HotkeyPriority) -> Desk {
        let d = Desk::default();
        *d.options.lock() =
            HotkeyOptions { priority, prioritized: ["screenshot".into()].into(), ..Default::default() };
        d
    }

    #[test]
    fn the_policy_decides_who_gets_the_key() {
        assert!(!desk(Normal).press(&press("1", "screenshot")));
        assert!(desk(WhileRunning).press(&press("1", "screenshot")));
        assert!(!desk(WhileRunning).press(&press("1", "save_replay")), "sem preferência");
        assert!(!desk(InGames).press(&press("1", "screenshot")));
        assert!(desk(InGames).press(&Press { in_game: true, ..press("1", "screenshot") }));
        assert!(!desk(Disabled).press(&press("1", "screenshot")));
        // Um atalho criado à mão no sistema não tem ação original.
        let alone = |action| Press { alternative: false, ..press("1", action) };
        assert!(desk(Normal).press(&alone("save_replay")));
        assert!(!desk(Disabled).press(&alone("save_replay")));
    }

    #[test]
    fn only_known_actions_are_accepted() {
        let d = desk(Normal);
        for a in ["quit", "rm -rf", "", "push_to_talk"] {
            assert!(!d.press(&Press { alternative: false, ..press(a, a) }), "{a}");
        }
    }

    #[test]
    fn late_and_repeated_requests_do_not_run_twice() {
        let d = desk(WhileRunning);
        assert!(!d.press(&Press { deadline_ms: now_ms() - 1, ..press("late", "screenshot") }));
        assert!(!d.press(&press("late", "screenshot")), "a primeira resposta vale para sempre");
        assert!(d.press(&press("a", "screenshot")));
        assert!(d.press(&press("a", "screenshot")));
        assert_eq!(d.seen.lock().len(), 2);
    }

    #[test]
    fn a_stuck_engine_lets_the_original_action_run() {
        let d = desk(WhileRunning);
        *d.beat.lock() = Instant::now().checked_sub(STUCK * 2);
        assert!(!d.press(&press("1", "screenshot")));
    }
}
