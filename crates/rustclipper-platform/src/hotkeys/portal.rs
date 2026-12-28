//! Portal GlobalShortcuts: GNOME, Hyprland, outros ambientes Wayland e Flatpak.

use super::keys::Combo;
use super::linux::{Cx, Exit, interruptions, open_settings, owner_change, owner_changes};
use super::{Control, Service, Shortcut, Slot};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut as Bound};
use ashpd::desktop::{ResponseError, Session};
use ashpd::zbus::Connection;
use futures_util::StreamExt;
use rustclipper_core::APP_ID;
use rustclipper_core::i18n::tr;
use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

pub(super) const SERVICE: &str = "org.freedesktop.portal.Desktop";

/// Falha de uma etapa, já com o destino certo.
struct Failure(Exit);

impl From<ashpd::Error> for Failure {
    fn from(e: ashpd::Error) -> Self {
        let text = e.to_string();
        Self(match e {
            ashpd::Error::Response(ResponseError::Cancelled) => Exit::Denied(tr("hotkey.denied").into()),
            // O portal só aceita atalhos de um programa que ele reconhece.
            _ if text.contains("app id is required") => Exit::Lost(tr("hotkey.no_id").into()),
            _ => Exit::Lost(text),
        })
    }
}
impl From<ashpd::zbus::Error> for Failure {
    fn from(e: ashpd::zbus::Error) -> Self {
        Self(Exit::Lost(e.to_string()))
    }
}

/// O portal pode travar ao iniciar junto com a sessão.
async fn soon<T, E: Into<Failure>>(f: impl Future<Output = Result<T, E>>) -> Result<T, Failure> {
    match tokio::time::timeout(Duration::from_secs(25), f).await {
        Ok(r) => r.map_err(Into::into),
        Err(_) => Err(Failure(Exit::Lost(tr("hotkey.no_answer").into()))),
    }
}

pub(super) async fn run(cx: &mut Cx) -> Exit {
    match serve(cx).await {
        Ok(e) | Err(Failure(e)) => e,
    }
}

async fn serve(cx: &mut Cx) -> Result<Exit, Failure> {
    let slot = if cx.fallen { Slot::Reconnecting } else { Slot::Waiting };
    cx.board.begin(&cx.config, slot);
    // Uma conexão por tentativa: a identidade do programa fica presa a ela.
    let bus = soon(Connection::session()).await?;
    let mut names = owner_changes(&bus).await?;
    let mut pauses = interruptions(&bus).await;
    if let Ok(id) = APP_ID.parse::<ashpd::AppID>() {
        // Ausente em portais antigos, que descobrem o programa sozinhos.
        let known = ashpd::register_host_app_with_connection(bus.clone(), id);
        if let Ok(Err(e)) = tokio::time::timeout(Duration::from_secs(25), known).await {
            tracing::info!("identidade no portal: {e}");
        }
    }
    let portal = soon(GlobalShortcuts::with_connection(bus.clone())).await?;
    let version = portal.version();
    let session = soon(portal.create_session(Default::default())).await?;
    // Antes do registro, para nenhum aviso se perder. A conexão tem uma sessão
    // só, então todo aviso que chega nela é desta sessão.
    let mut down = portal.receive_activated().await?;
    let mut up = portal.receive_deactivated().await?;
    let mut changed = portal.receive_shortcuts_changed().await?;
    let mut closed = Box::pin(session.receive_closed().await?);

    let wanted: Vec<(String, Combo)> =
        cx.config.combos().filter_map(|(a, c)| Some((a.clone(), c?))).collect();
    let list: Vec<NewShortcut> = wanted
        .iter()
        .map(|(a, c)| NewShortcut::new(a, (cx.describe)(a)).preferred_trigger(c.portal().as_str()))
        .collect();
    if !list.is_empty() {
        cx.board.service(Service::RequestingPermission);
        let ask =
            async { portal.bind_shortcuts(&session, &list, None, Default::default()).await?.response() };
        tokio::pin!(ask);
        // O diálogo pode ficar aberto; mudanças feitas enquanto isso valem mais.
        let bound = loop {
            tokio::select! {
                r = &mut ask => break r?,
                c = cx.rx.recv() => {
                    let Some(c) = c else { return Ok(Exit::Stop) };
                    if let Some(e) = cx.common(c) {
                        let _ = session.close().await;
                        return Ok(e);
                    }
                }
                m = names.next() => if m.is_none_or(|m| m.is_ok_and(|m| gone(&m))) {
                    return Ok(Exit::Lost(tr("hotkey.portal_closed").into()));
                },
            }
        };
        show(cx, &wanted, bound.shortcuts());
    }
    cx.ready();

    let exit = loop {
        tokio::select! {
            e = down.next() => match e {
                Some(e) => cx.board.event(e.shortcut_id(), true),
                None => break Exit::Lost("D-Bus".into()),
            },
            e = up.next() => match e {
                Some(e) => cx.board.event(e.shortcut_id(), false),
                None => break Exit::Lost("D-Bus".into()),
            },
            Some(e) = changed.next() => {
                show(cx, &wanted, e.shortcuts());
                cx.ready();
            },
            _ = closed.next() => break Exit::Lost(tr("hotkey.portal_closed").into()),
            m = names.next() => if m.is_none_or(|m| m.is_ok_and(|m| gone(&m))) {
                break Exit::Lost(tr("hotkey.portal_closed").into());
            },
            Some(Ok(m)) = pauses.next() => if m.body().deserialize::<bool>().unwrap_or(true) {
                cx.board.release_all();
            },
            c = cx.rx.recv() => match c {
                None => break Exit::Stop,
                Some(Control::Configure) => configure(&portal, &session, version).await,
                Some(c) => {
                    if matches!(c, Control::Stop(_)) {
                        let _ = tokio::time::timeout(Duration::from_secs(1), session.close()).await;
                    }
                    if let Some(e) = cx.common(c) {
                        break e;
                    }
                }
            },
        }
    };
    cx.board.release_all();
    let _ = tokio::time::timeout(Duration::from_secs(1), session.close()).await;
    Ok(exit)
}

/// O portal, ou a parte dele que pertence ao ambiente, saiu do D-Bus.
fn gone(m: &ashpd::zbus::message::Message) -> bool {
    owner_change(m).is_some_and(|(name, old, new)| {
        let part = name.starts_with("org.freedesktop.impl.portal.desktop.");
        !old.is_empty() && new.is_empty() && (name == SERVICE || part)
    })
}

/// Mostra o que o ambiente concedeu, que pode não ser o que foi pedido.
fn show(cx: &Cx, wanted: &[(String, Combo)], bound: &[Bound]) {
    let given: HashMap<&str, &str> = bound.iter().map(|s| (s.id(), s.trigger_description())).collect();
    for (action, combo) in wanted {
        let assigned = given.get(action.as_str()).copied().unwrap_or_default().to_string();
        let slot = if assigned.is_empty() { Slot::Unassigned } else { Slot::Active };
        cx.board.set(action, Shortcut { slot, requested: combo.label(), assigned, ..Default::default() });
    }
}

async fn configure(portal: &GlobalShortcuts, session: &Session<GlobalShortcuts>, version: u32) {
    if version >= 2 {
        match portal.configure_shortcuts(session, None, Default::default()).await {
            Ok(()) => return,
            Err(e) => tracing::warn!("configuração pelo portal: {e}"),
        }
    }
    open_settings();
}
