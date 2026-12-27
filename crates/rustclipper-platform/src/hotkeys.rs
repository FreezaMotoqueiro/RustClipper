//! Atalhos globais. No Windows e no X11 usa o registro oficial de teclas; no
//! Wayland, o portal GlobalShortcuts. Nenhuma tecla é lida fora disso.

use crossbeam_channel::{Receiver, Sender, unbounded};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

/// `true` quando a tecla é pressionada, `false` quando é solta.
pub type OnHotkey = Arc<dyn Fn(&str, bool) + Send + Sync>;
pub type Bindings = BTreeMap<String, String>;

/// Situação de cada atalho, mostrada na interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Active(String),
    Failed(String),
}

pub struct Hotkeys {
    tx: Sender<Bindings>,
    status: Arc<Mutex<BTreeMap<String, Status>>>,
}

impl Hotkeys {
    pub fn start(bindings: Bindings, wayland: bool, describe: fn(&str) -> String, on: OnHotkey) -> Self {
        let (tx, rx) = unbounded();
        let status = Arc::new(Mutex::new(BTreeMap::new()));
        let st = status.clone();
        let r = std::thread::Builder::new().name("hotkeys".into()).spawn(move || {
            #[cfg(target_os = "linux")]
            if wayland {
                crate::portal::shortcuts(bindings, rx, st, describe, on);
                return;
            }
            let _ = (wayland, describe);
            native(bindings, rx, st, on);
        });
        if let Err(e) = r {
            tracing::error!("thread de atalhos: {e}");
        }
        Self { tx, status }
    }

    pub fn update(&self, bindings: Bindings) {
        let _ = self.tx.send(bindings);
    }
    pub fn status(&self) -> BTreeMap<String, Status> {
        self.status.lock().clone()
    }
}

/// Confere se o texto é uma combinação válida com ao menos um modificador, ou
/// uma tecla de função isolada.
pub fn validate(text: &str) -> Result<(), String> {
    let key = HotKey::from_str(text).map_err(|e| e.to_string())?;
    let last = text.rsplit('+').next().unwrap_or_default().trim();
    let function = last.len() > 1 && last.starts_with('F') && last[1..].parse::<u8>().is_ok();
    if key.mods.is_empty() && !function {
        return Err("use Ctrl, Shift, Alt ou uma tecla F".into());
    }
    Ok(())
}

/// Forma curta para exibição: `Ctrl+Shift+KeyR` vira `Ctrl+Shift+R`.
pub fn pretty(text: &str) -> String {
    text.split('+')
        .map(|p| p.strip_prefix("Key").or(p.strip_prefix("Digit")).filter(|s| s.len() == 1).unwrap_or(p))
        .collect::<Vec<_>>()
        .join("+")
}

fn native(
    first: Bindings,
    rx: Receiver<Bindings>,
    status: Arc<Mutex<BTreeMap<String, Status>>>,
    on: OnHotkey,
) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => {
            let all = first.into_iter().filter(|(_, k)| !k.is_empty());
            *status.lock() = all.map(|(a, _)| (a, Status::Failed(e.to_string()))).collect();
            return;
        }
    };
    let actions: Arc<Mutex<HashMap<u32, String>>> = Arc::default();
    let lookup = actions.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        let action = lookup.lock().get(&e.id()).cloned();
        if let Some(a) = action {
            on(&a, e.state() == HotKeyState::Pressed);
        }
    }));
    let mut registered: Vec<HotKey> = vec![];
    let mut apply = |bindings: Bindings| {
        for k in registered.drain(..) {
            let _ = manager.unregister(k);
        }
        let mut map = HashMap::new();
        let mut st = BTreeMap::new();
        for (action, text) in bindings.into_iter().filter(|(_, t)| !t.is_empty()) {
            let result = validate(&text)
                .and_then(|()| HotKey::from_str(&text).map_err(|e| e.to_string()))
                .and_then(|k| manager.register(k).map(|()| k).map_err(|e| e.to_string()));
            st.insert(
                action.clone(),
                match result {
                    Ok(k) => {
                        map.insert(k.id(), action);
                        registered.push(k);
                        Status::Active(pretty(&text))
                    }
                    Err(e) => Status::Failed(e),
                },
            );
        }
        *actions.lock() = map;
        *status.lock() = st;
    };
    apply(first);
    #[cfg(windows)]
    message_loop(|| {
        loop {
            match rx.try_recv() {
                Ok(b) => apply(b),
                Err(crossbeam_channel::TryRecvError::Empty) => return true,
                Err(crossbeam_channel::TryRecvError::Disconnected) => return false,
            }
        }
    });
    #[cfg(not(windows))]
    while let Ok(b) = rx.recv() {
        apply(b);
    }
    let _ = Duration::ZERO;
}

/// Laço de mensagens do Windows: dorme até chegar uma mensagem ou 250 ms,
/// quando chama `tick`. Termina se `tick` devolver `false`.
#[cfg(windows)]
pub(crate) fn message_loop(mut tick: impl FnMut() -> bool) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut msg = MSG::default();
    while tick() {
        // SAFETY: `msg` é local; as funções só acessam a fila desta thread.
        unsafe {
            MsgWaitForMultipleObjects(None, false, 250, QS_ALLINPUT);
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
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
        assert!(validate("Ctrl+Banana").is_err());
        assert_eq!(pretty("Ctrl+Shift+KeyR"), "Ctrl+Shift+R");
        assert_eq!(pretty("Ctrl+F12"), "Ctrl+F12");
    }
}
