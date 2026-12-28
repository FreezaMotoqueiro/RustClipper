//! Registro oficial de teclas do Windows e do X11.

use super::{Board, Config, Shortcut, Slot};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use parking_lot::Mutex;
use rustclipper_core::i18n::tr;
use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;
use std::sync::Arc;

pub(super) struct Native {
    manager: GlobalHotKeyManager,
    actions: Arc<Mutex<HashMap<u32, String>>>,
    registered: BTreeMap<String, HotKey>,
}

impl Native {
    pub fn new(board: &Arc<Board>) -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let actions: Arc<Mutex<HashMap<u32, String>>> = Arc::default();
        let (lookup, board) = (actions.clone(), board.clone());
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            let action = lookup.lock().get(&e.id()).cloned();
            if let Some(a) = action {
                board.event(&a, e.state() == HotKeyState::Pressed);
            }
        }));
        Ok(Self { manager, actions, registered: BTreeMap::new() })
    }

    pub fn release(&mut self) {
        for k in std::mem::take(&mut self.registered).into_values() {
            let _ = self.manager.unregister(k);
        }
        self.actions.lock().clear();
    }

    pub fn apply(&mut self, config: &Config, board: &Board) {
        self.release();
        board.release_all();
        board.begin(config, Slot::Waiting);
        for (action, combo) in config.combos() {
            let Some(combo) = combo.filter(|_| !config.off()) else { continue };
            let requested = combo.label();
            let result = HotKey::from_str(&combo.text())
                .map_err(|e| (Slot::Failed, e.to_string()))
                .and_then(|k| self.manager.register(k).map(|()| k).map_err(refused));
            let new = match result {
                Ok(k) => {
                    self.actions.lock().insert(k.id(), action.clone());
                    self.registered.insert(action.clone(), k);
                    Shortcut { slot: Slot::Active, assigned: requested.clone(), ..Default::default() }
                }
                Err((slot, e)) => Shortcut { slot, error: Some(e), ..Default::default() },
            };
            board.set(action, Shortcut { requested, ..new });
        }
        if config.off() { board.service(super::Service::Stopped) } else { board.settle() }
    }
}

/// O sistema não informa quem usa a tecla, só que ela tem dono.
fn refused(e: global_hotkey::Error) -> (Slot, String) {
    match e {
        global_hotkey::Error::AlreadyRegistered(_) => (Slot::Conflict, tr("hotkey.taken").into()),
        e => (Slot::Failed, e.to_string()),
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn run(setup: super::Setup, rx: crossbeam_channel::Receiver<super::Control>, board: Arc<Board>) {
    use super::{Backend, Control};
    use crossbeam_channel::TryRecvError;
    use std::time::Instant;
    let mut config = setup.config;
    board.edit(|r| (r.backend, r.desktop) = (Backend::Windows, "Windows".into()));
    let mut native = match Native::new(&board) {
        Ok(n) => n,
        Err(e) => {
            board.begin(&config, Slot::Failed);
            board.edit(|r| r.last_error = Some(e));
            return board.service(super::Service::Unsupported);
        }
    };
    native.apply(&config, &board);
    let mut suspended: Option<Instant> = None;
    message_loop(|| {
        loop {
            match rx.try_recv() {
                Ok(Control::Config(c)) => {
                    config = c;
                    suspended = None;
                    native.apply(&config, &board);
                }
                Ok(Control::Reconnect | Control::Apply(_)) => native.apply(&config, &board),
                Ok(Control::Suspend(until)) => {
                    if suspended.is_none() && until > Instant::now() {
                        native.release();
                    }
                    if suspended.is_some() || until > Instant::now() {
                        suspended = Some(until);
                    }
                }
                Ok(Control::Redirect(_, tx) | Control::Restore(_, tx)) => {
                    let _ = tx.send(Err(tr("hotkey.no_redirect").into()));
                }
                Ok(Control::Configure) => {}
                Ok(Control::Stop(tx)) => {
                    native.release();
                    let _ = tx.send(());
                    return false;
                }
                Err(TryRecvError::Empty) => {
                    if suspended.is_some_and(|t| t <= Instant::now()) {
                        suspended = None;
                        native.apply(&config, &board);
                    }
                    return true;
                }
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    });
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
