//! Lista de atalhos: estado, edição, teste e conflitos.

use crate::core::Core;
use crate::theme::{self, Icon, size};
use eframe::egui::*;
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_engine::protocol::{Command, HotkeyRequest};
use rustclipper_platform::hotkeys::keys::{Combo, KEYS};
use rustclipper_platform::hotkeys::{Backend, Slot, pretty, validate};
use std::time::{Duration, Instant};

pub fn label(action: &str) -> String {
    tr_dyn(&format!("action.{action}"))
}

pub fn send(core: &Core, r: HotkeyRequest) {
    core.backend.send(Command::Hotkeys(r));
}

/// Ícone e cor de cada situação. A cor nunca é a única informação.
pub fn look(s: Slot) -> (Icon, Color32) {
    match s {
        Slot::Active | Slot::Redirected => (Icon::Check, theme::SUCCESS),
        Slot::Changed => (Icon::Info, theme::INFO),
        Slot::Conflict | Slot::Waiting | Slot::Unassigned => (Icon::Warning, theme::WARNING),
        Slot::Reconnecting => (Icon::Refresh, theme::INFO),
        Slot::Failed => (Icon::Close, theme::ERROR),
        Slot::Off => (Icon::Info, theme::MUTED),
    }
}

/// Nome da tecla no formato das configurações (`KeyR`, `Digit1`, `F9`).
fn code(k: Key) -> Option<&'static str> {
    let n = match k {
        Key::Colon => "Semicolon",
        Key::Plus => "Equal",
        Key::Pipe => "Backslash",
        Key::Questionmark => "Slash",
        Key::OpenBracket | Key::OpenCurlyBracket => "BracketLeft",
        Key::CloseBracket | Key::CloseCurlyBracket => "BracketRight",
        Key::Backtick => "Backquote",
        Key::Equals => "Equal",
        Key::Escape => return None,
        _ => k.name(),
    };
    let found = |k: &&rustclipper_platform::hotkeys::keys::KeyInfo| {
        let c = k.code;
        c == n
            || c.strip_prefix("Arrow") == Some(n)
            || matches!((c.strip_prefix("Key"), c.strip_prefix("Digit")), (Some(x), _) | (_, Some(x)) if x == n)
    };
    KEYS.iter().find(found).map(|k| k.code)
}

fn combination(m: Modifiers, k: Key) -> Option<String> {
    let mut out = String::new();
    for (on, name) in [(m.ctrl, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")] {
        if on {
            out += name;
        }
    }
    Some(out + code(k)?)
}

/// Combinação completa pressionada agora, ou Esc.
fn pressed(i: &mut InputState) -> Option<(Key, Modifiers)> {
    let held = i.modifiers;
    let found = i.events.iter().find_map(|e| match e {
        Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
            // Shift troca o símbolo dos números; a posição física não. Nas outras
            // teclas vale o que está escrito nela, em qualquer layout.
            let digit = physical_key.filter(|k| (Key::Num0..=Key::Num9).contains(k));
            let key = digit.unwrap_or(*key);
            // Ctrl, Shift e Alt também chegam como teclas, antes da principal.
            (key == Key::Escape || code(key).is_some()).then_some((key, *modifiers))
        }
        // O egui transforma estas combinações em ações de edição.
        Event::Copy => Some((Key::C, held)),
        Event::Cut => Some((Key::X, held)),
        Event::Paste(_) => Some((Key::V, held)),
        _ => None,
    });
    i.events.retain(|e| {
        !matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_))
    });
    found
}

/// O que está aberto sobre a lista.
#[derive(Clone, PartialEq)]
enum Open {
    /// Esperando o usuário pressionar a combinação.
    Capture(String),
    /// Escolha por lista, para teclas que a janela não recebe.
    Pick(String, Combo),
    Conflict(String),
}

fn memory() -> Id {
    Id::unique("hotkey-open")
}

/// Mostra as opções para uma combinação em conflito.
pub fn resolve(ui: &Ui, action: &str) {
    ui.data_mut(|d| d.insert_temp(memory(), Open::Conflict(action.into())));
}

/// Lista editável de atalhos. `actions` limita quais aparecem.
pub fn list(ui: &mut Ui, core: &mut Core, actions: &[&str]) {
    let before: Option<Open> = ui.data(|d| d.get_temp(memory()));
    let mut open = before.clone();
    for action in actions {
        row(ui, core, action, &mut open);
    }
    match open.clone() {
        Some(Open::Capture(a)) if actions.contains(&a.as_str()) => capture(ui, core, &a, &mut open),
        Some(Open::Pick(a, c)) if actions.contains(&a.as_str()) => pick(ui, core, &a, c, &mut open),
        Some(Open::Conflict(a)) if actions.contains(&a.as_str()) => conflict(ui, core, &a, &mut open),
        _ => {}
    }
    let editing = |o: &Option<Open>| matches!(o, Some(Open::Capture(_)));
    if editing(&before) && !editing(&open) {
        send(core, HotkeyRequest::Suspend(false));
    }
    if open != before {
        ui.data_mut(|d| match open {
            Some(o) => {
                d.insert_temp(memory(), o);
            }
            None => d.remove::<Open>(memory()),
        });
    }
}

fn row(ui: &mut Ui, core: &mut Core, action: &str, open: &mut Option<Open>) {
    let current = core.settings.hotkeys.get(action).cloned().unwrap_or_default();
    let repeated = core.settings.hotkey_conflicts().iter().any(|(a, b)| a == action || b == action);
    let shortcut = core.status.hotkeys.shortcuts.get(action).cloned().unwrap_or_default();
    let mine = matches!(open, Some(Open::Capture(a)) if a == action);
    let slot = shortcut.slot;
    // Uma mudança ainda não enviada não tem estado no motor.
    let pending = shortcut.requested != pretty(&current) && !current.is_empty();
    let (icon, color) = if repeated { (Icon::Warning, theme::WARNING) } else { look(slot) };
    let text = if repeated {
        tr("hotkey.conflict").to_string()
    } else if current.is_empty() && !slot.works() {
        tr("hotkey.slot.off").into()
    } else if pending {
        tr("hotkey.slot.waiting").into()
    } else {
        describe(&shortcut)
    };
    ui.horizontal(|ui| {
        let half = (ui.available_width() * 0.5).clamp(120.0, 440.0);
        ui.allocate_ui_with_layout(vec2(half, size::CONTROL), Layout::top_down(Align::Min), |ui| {
            ui.set_width(half);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(6.0);
            ui.add(Label::new(label(action)).wrap());
            theme::line(ui, 18.0, |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                theme::glyph(ui, icon, 13.0, color);
                let text = RichText::new(text).color(color).size(size::SMALL);
                let r = ui.add(Label::new(text).wrap());
                if let Some(e) = &shortcut.error {
                    r.on_hover_text(e);
                }
            });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !mine {
                // Uma tecla dada só nas telas do KDE também pode ser retirada.
                let clear = !current.is_empty() || slot.works();
                if ui
                    .add_enabled_ui(clear, |ui| {
                        theme::icon_button(ui, Icon::Close, tr("hotkey.clear"), 30.0).clicked()
                    })
                    .inner
                {
                    if current.is_empty() {
                        send(core, HotkeyRequest::Apply(action.into()));
                    }
                    core.settings.hotkeys.insert(action.into(), String::new());
                }
                if theme::icon_button(ui, Icon::List, tr("hotkey.pick"), 30.0).clicked() {
                    let start = Combo::parse(&current).or_else(|_| Combo::parse("Ctrl+Shift+PrintScreen"));
                    if let Ok(c) = start {
                        *open = Some(Open::Pick(action.into(), c));
                    }
                }
            }
            let text = if mine {
                RichText::new(tr("hotkey.press")).color(theme::ACCENT_HOVER)
            } else if current.is_empty() {
                theme::muted(tr("hotkey.none"))
            } else {
                RichText::new(pretty(&current))
            };
            let r = ui.add(Button::new(text).min_size(vec2(170.0, 30.0)));
            if r.clicked() {
                *open = if mine { None } else { Some(Open::Capture(action.into())) };
            } else if mine && r.clicked_elsewhere() {
                *open = None;
            }
            if slot.works() && !mine {
                let testing = core.status.hotkeys.test.as_ref().is_some_and(|t| t.action == action);
                if ui.add(Button::new(tr("hotkey.test")).selected(testing)).clicked() {
                    let on = (!testing).then(|| action.to_string());
                    send(core, HotkeyRequest::Test(on));
                }
            }
            let fix = !pending && !mine && !current.is_empty();
            if fix && slot == Slot::Conflict && ui.button(tr("hotkey.resolve")).clicked() {
                *open = Some(Open::Conflict(action.into()));
            }
            if fix
                && matches!(slot, Slot::Changed | Slot::Unassigned)
                && core.status.hotkeys.backend == Backend::Kde
                && ui.button(tr("hotkey.apply")).on_hover_text(tr("hotkey.apply_hint")).clicked()
            {
                send(core, HotkeyRequest::Apply(action.into()));
            }
        });
    });
}

/// Situação de um atalho em uma frase curta.
pub fn describe(s: &rustclipper_platform::hotkeys::Shortcut) -> String {
    let state = tr_dyn(s.slot.key());
    match (s.slot, &s.owner) {
        (Slot::Conflict | Slot::Redirected, Some(o)) => format!("{state} {}", o.label()),
        (Slot::Changed, _) => format!("{state}: {}", s.assigned),
        // O portal pode escrever a tecla do jeito do ambiente.
        (Slot::Active, _) if !s.assigned.eq_ignore_ascii_case(&s.requested) && !s.assigned.is_empty() => {
            format!("{state}: {}", s.assigned)
        }
        (Slot::Failed, _) => s.error.clone().unwrap_or(state),
        _ => state,
    }
}

fn capture(ui: &mut Ui, core: &mut Core, action: &str, open: &mut Option<Open>) {
    // As teclas ficam soltas enquanto isto for renovado: a combinação antiga
    // não dispara, e a de outra ação pode ser digitada.
    let id = Id::unique("hotkey-suspend");
    let last: Option<Instant> = ui.data(|d| d.get_temp(id));
    if last.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
        ui.data_mut(|d| d.insert_temp(id, Instant::now()));
        send(core, HotkeyRequest::Suspend(true));
    }
    ui.ctx().request_repaint_after(Duration::from_millis(500));
    match ui.input_mut(pressed) {
        Some((Key::Escape, _)) => *open = None,
        Some((k, m)) => {
            if let Some(c) = combination(m, k)
                && save(core, action, &c)
            {
                *open = None;
            }
        }
        None => {}
    }
}

fn save(core: &mut Core, action: &str, combo: &str) -> bool {
    if let Err(e) = validate(combo) {
        core.toast(e, true);
        return false;
    }
    let other = core.settings.hotkeys.iter().find(|(a, k)| *k == combo && *a != action);
    if let Some((a, _)) = other {
        let text = format!("{} ({})", tr("hotkey.conflict"), label(a));
        core.toast(text, true);
        return false;
    }
    core.settings.hotkeys.insert(action.into(), combo.into());
    true
}

fn pick(ui: &mut Ui, core: &mut Core, action: &str, mut c: Combo, open: &mut Option<Open>) {
    let mut close = false;
    let m = theme::modal("hotkey-pick").show(ui.ctx(), |ui| {
        ui.set_width(380.0);
        theme::dialog_title(ui, &label(action));
        ui.add(Label::new(theme::muted(tr("hotkey.pick_hint"))).wrap());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (on, name) in
                [(&mut c.ctrl, "Ctrl"), (&mut c.shift, "Shift"), (&mut c.alt, "Alt"), (&mut c.logo, "Super")]
            {
                if ui.add(Button::new(name).selected(*on)).clicked() {
                    *on = !*on;
                }
            }
        });
        theme::row(ui, tr("hotkey.key"), "", |ui| {
            ComboBox::from_id_salt("hotkey-key").selected_text(c.key.label).height(320.0).show_ui(ui, |ui| {
                for k in KEYS {
                    ui.selectable_value(&mut c.key, k, k.label);
                }
            });
        });
        let check = c.check();
        ui.horizontal(|ui| {
            theme::keys(ui, &c.label());
            if let Err(e) = &check {
                ui.label(RichText::new(e).color(theme::WARNING).size(size::SMALL));
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let ok = ui.add_enabled_ui(check.is_ok(), |ui| theme::primary(ui, tr("hotkey.use")).clicked());
            if ok.inner {
                close = save(core, action, &c.text());
            }
            close |= ui.button(tr("common.cancel")).clicked();
        });
    });
    *open = if close || m.should_close() { None } else { Some(Open::Pick(action.into(), c)) };
}

fn conflict(ui: &mut Ui, core: &mut Core, action: &str, open: &mut Option<Open>) {
    let report = &core.status.hotkeys;
    let s = report.shortcuts.get(action).cloned().unwrap_or_default();
    let Some(owner) = s.owner.filter(|_| s.slot == Slot::Conflict) else {
        // Resolvido enquanto o diálogo estava aberto.
        *open = None;
        return;
    };
    // O despachante só avisa quando a tecla desce.
    let redirect = report.can_redirect && action != "push_to_talk";
    let kde = report.backend == Backend::Kde;
    let mut close = false;
    let mut edit = false;
    let m = theme::modal("hotkey-conflict").show(ui.ctx(), |ui| {
        ui.set_width(460.0);
        theme::dialog_title(ui, tr("hotkey.conflict_title"));
        let who = owner.label();
        let args = [("key", s.requested.as_str()), ("app", owner.app.as_str()), ("who", &who)];
        // Um dono que o sistema não informa não ganha um nome inventado.
        let text = if owner.app.is_empty() { "hotkey.conflict_unknown" } else { "hotkey.conflict_text" };
        ui.add(Label::new(tr_with(text, &args)).wrap());
        ui.add_space(8.0);
        let option = |ui: &mut Ui, title: &str, hint: &str, main: bool| {
            let r = if main { theme::primary(ui, title) } else { ui.button(title) };
            ui.add(Label::new(theme::small(hint)).wrap());
            ui.add_space(6.0);
            r.clicked()
        };
        if redirect && option(ui, tr("hotkey.prioritize"), &tr_with("hotkey.prioritize_hint", &args), true) {
            send(core, HotkeyRequest::Redirect(action.into()));
            close = true;
        }
        if option(ui, tr("hotkey.other"), tr("hotkey.other_hint"), !redirect) {
            edit = true;
        }
        if kde && option(ui, tr("hotkey.configure"), tr("hotkey.configure_hint"), false) {
            send(core, HotkeyRequest::Configure);
            close = true;
        }
        if option(ui, tr("hotkey.keep"), tr("hotkey.keep_hint"), false) {
            close = true;
        }
    });
    if edit {
        *open = Some(Open::Capture(action.into()));
    } else if close || m.should_close() {
        *open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_keys_are_accepted_by_the_registry() {
        for k in Key::ALL {
            if let Some(c) = combination(Modifiers { alt: true, shift: true, ..Default::default() }, *k) {
                assert_eq!(validate(&c), Ok(()), "{c}");
            }
        }
        for (k, want) in [
            (Key::R, "Ctrl+KeyR"),
            (Key::Num1, "Ctrl+Digit1"),
            (Key::ArrowUp, "Ctrl+ArrowUp"),
            (Key::PageDown, "Ctrl+PageDown"),
            (Key::F12, "Ctrl+F12"),
            (Key::Comma, "Ctrl+Comma"),
            (Key::Slash, "Ctrl+Slash"),
            (Key::Quote, "Ctrl+Quote"),
        ] {
            assert_eq!(combination(Modifiers::CTRL, k).as_deref(), Some(want));
        }
        assert!(validate("KeyR").is_err() && validate("F9").is_ok());
    }

    #[test]
    fn a_whole_combination_is_captured_and_leaves_nothing_behind() {
        let shift = Modifiers { ctrl: true, shift: true, ..Default::default() };
        let key = |key, physical| Event::Key {
            key,
            physical_key: Some(physical),
            pressed: true,
            repeat: false,
            modifiers: shift,
        };
        let mut i = InputState::default();
        i.events = vec![key(Key::Exclamationmark, Key::Num1), Event::Text("!".into())];
        assert_eq!(
            pressed(&mut i).and_then(|(k, m)| combination(m, k)).as_deref(),
            Some("Ctrl+Shift+Digit1")
        );
        assert!(i.events.is_empty());
        i.events = vec![key(Key::ShiftLeft, Key::ShiftLeft), key(Key::J, Key::J)];
        assert_eq!(pressed(&mut i).and_then(|(k, m)| combination(m, k)).as_deref(), Some("Ctrl+Shift+KeyJ"));
        // Teclado AZERTY: a tecla escrita A está na posição do Q.
        i.events = vec![key(Key::A, Key::Q)];
        assert_eq!(pressed(&mut i).and_then(|(k, m)| combination(m, k)).as_deref(), Some("Ctrl+Shift+KeyA"));
        assert_eq!(pressed(&mut i), None);
    }
}
