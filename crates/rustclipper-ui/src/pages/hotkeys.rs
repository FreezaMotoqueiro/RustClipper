//! Atalhos globais, na área de captura e nas configurações.

use crate::core::{Core, Page, name};
use crate::hotkey_field::{self, label, send};
use crate::theme::{self, Icon, size};
use eframe::egui::*;
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_core::settings::{HOTKEY_ACTIONS, HotkeyPriority, Settings};
use rustclipper_engine::protocol::HotkeyRequest;
use rustclipper_platform::hotkeys::{Service, Slot};

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("settings.hotkeys"), tr("hotkey.subtitle"));
    state(ui, core);
    test(ui, core);
    theme::card(ui, tr("hotkey.list"), |ui| {
        let actions = HOTKEY_ACTIONS.map(|(a, _)| a);
        hotkey_field::list(ui, core, &actions);
    });
    priority(ui, core);
}

fn tone(s: Service) -> (Icon, Color32) {
    match s {
        Service::Active => (Icon::Check, theme::SUCCESS),
        Service::PartiallyActive | Service::PermissionDenied | Service::RequestingPermission => {
            (Icon::Warning, theme::WARNING)
        }
        Service::Unsupported => (Icon::Close, theme::ERROR),
        Service::Stopped => (Icon::Info, theme::MUTED),
        _ => (Icon::Refresh, theme::INFO),
    }
}

/// Situação geral e o que fazer a respeito.
fn state(ui: &mut Ui, core: &mut Core) {
    let r = core.status.hotkeys.clone();
    theme::card(ui, "", |ui| {
        let (icon, color) = tone(r.service);
        ui.horizontal(|ui| {
            theme::glyph(ui, icon, 18.0, color);
            ui.label(theme::bold(tr_dyn(r.service.key()), size::SECTION).color(color));
        });
        let working = matches!(r.service, Service::Active | Service::PartiallyActive | Service::Stopped);
        if let Some(e) = r.last_error.as_ref().filter(|_| !working) {
            ui.add(Label::new(theme::muted(e)).wrap().halign(Align::LEFT));
        }
        if r.service == Service::RequestingPermission {
            ui.add(Label::new(theme::muted(tr("hotkey.permission"))).wrap().halign(Align::LEFT));
        }
        ui.add_space(4.0);
        let wanted = r.count(|s| s != Slot::Off);
        let conflicts = r.count(|s| s == Slot::Conflict);
        let count = [("on", r.count(Slot::works).to_string()), ("all", wanted.to_string())];
        let count = count.each_ref().map(|(k, v)| (*k, v.as_str()));
        let environment = match (r.desktop.is_empty(), core.status.session.as_str()) {
            (true, s) => s.to_string(),
            (false, s) => format!("{}, {s}", r.desktop),
        };
        theme::stats(
            ui,
            150.0,
            &[
                (tr("hotkey.environment"), environment),
                (tr("hotkey.backend"), r.backend.label().into()),
                (tr("hotkey.active"), tr_with("hotkey.count", &count)),
                (tr("hotkey.conflicts"), conflicts.to_string()),
                (tr("hotkey.priority"), name("hotkey_priority", &core.settings.hotkey_options.priority)),
            ],
        );
        theme::divider(ui);
        ui.horizontal_wrapped(|ui| {
            let testing = r.test.is_some();
            let text = tr(if testing { "hotkey.test_stop" } else { "hotkey.test_any" });
            if ui.add_enabled(testing || r.count(Slot::works) > 0, Button::new(text)).clicked() {
                send(core, HotkeyRequest::Test((!testing).then(String::new)));
            }
            if ui.button(tr("hotkey.reconnect")).clicked() {
                send(core, HotkeyRequest::Reconnect);
            }
            let first = r.shortcuts.iter().find(|(_, s)| s.slot == Slot::Conflict).map(|(a, _)| a);
            if let Some(a) = first
                && ui.button(tr("hotkey.resolve_all")).clicked()
            {
                hotkey_field::resolve(ui, a);
            }
            if cfg!(target_os = "linux") && ui.button(tr("hotkey.configure")).clicked() {
                send(core, HotkeyRequest::Configure);
            }
            if ui.button(tr("hotkey.reset")).clicked() {
                core.settings.hotkeys = Settings::default().hotkeys;
            }
            if ui.button(tr("hotkey.diagnostics")).clicked() {
                core.page = Page::Diagnostics;
            }
        });
    });
}

/// Mostra o que o registro real entregou, sem executar a ação.
fn test(ui: &mut Ui, core: &mut Core) {
    let Some(t) = core.status.hotkeys.test.clone() else { return };
    theme::card(ui, tr("hotkey.test_title"), |ui| {
        ui.horizontal(|ui| match (&t.heard, t.received_ms) {
            (Some(a), Some(ms)) => {
                theme::glyph(ui, Icon::Check, 20.0, theme::SUCCESS);
                ui.vertical(|ui| {
                    let ms = ms.to_string();
                    ui.label(theme::bold(label(a), size::SECTION));
                    ui.label(theme::muted(tr_with("hotkey.test_ok", &[("ms", &ms)])));
                });
            }
            _ => {
                ui.spinner();
                let shortcut = core.status.hotkeys.shortcuts.get(&t.action);
                let key = shortcut.map(|s| if s.assigned.is_empty() { &s.requested } else { &s.assigned });
                ui.vertical(|ui| {
                    ui.label(match key {
                        Some(k) => format!("{}: {k}", label(&t.action)),
                        None => tr("hotkey.test_wait").into(),
                    });
                    ui.label(theme::muted(tr("hotkey.test_hint")));
                });
            }
        });
        ui.add_space(4.0);
        if ui.button(tr("hotkey.test_stop")).clicked() {
            send(core, HotkeyRequest::Test(None));
        }
    });
}

fn priority(ui: &mut Ui, core: &mut Core) {
    let r = core.status.hotkeys.clone();
    theme::card(ui, tr("hotkey.priority_title"), |ui| {
        let o = &mut core.settings.hotkey_options;
        // Só o que este ambiente sabe fazer.
        let all: &[HotkeyPriority] = if r.can_redirect || o.priority != HotkeyPriority::Normal {
            HotkeyPriority::ALL
        } else {
            &[HotkeyPriority::Normal, HotkeyPriority::Disabled]
        };
        let hint = name("hotkey_priority_hint", &o.priority);
        theme::row(ui, tr("hotkey.priority"), &hint, |ui| {
            theme::combo(ui, "hotkey-priority", &mut o.priority, all, |p| name("hotkey_priority", p))
        });
        theme::divider(ui);
        let text = tr(if r.can_redirect { "hotkey.priority_text" } else { "hotkey.no_redirect" });
        ui.add(Label::new(theme::muted(text)).wrap().halign(Align::LEFT));
        for (a, s) in r.shortcuts.iter().filter(|(_, s)| s.slot == Slot::Redirected) {
            let owner = s.owner.clone().unwrap_or_default();
            let (key, app) = (s.requested.as_str(), owner.app.as_str());
            let hint = tr_with("hotkey.redirected_from", &[("key", key), ("app", app), ("name", &owner.name)]);
            let title = label(a);
            theme::row(ui, &title, &hint, |ui| {
                if ui.button(tr("hotkey.restore")).clicked() {
                    send(core, HotkeyRequest::Restore(a.clone()));
                }
                let set = &mut core.settings.hotkey_options.prioritized;
                let mut on = set.contains(a);
                if theme::toggle(ui, &mut on, &title).changed() {
                    if on {
                        set.insert(a.clone());
                    } else {
                        set.remove(a);
                    }
                }
            });
        }
    });
}
