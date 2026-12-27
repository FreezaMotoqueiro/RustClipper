//! Campo que captura uma combinação de teclas.

use crate::core::Core;
use crate::theme;
use eframe::egui::*;
use rustclipper_core::i18n::tr;
use rustclipper_platform::hotkeys::{Status, pretty, validate};

/// Nome da tecla no formato do registro global (`KeyR`, `Digit1`, `F9`).
fn code(k: Key) -> Option<String> {
    let n = k.name();
    Some(match k {
        Key::ArrowUp => "ArrowUp".into(),
        Key::ArrowDown => "ArrowDown".into(),
        Key::ArrowLeft => "ArrowLeft".into(),
        Key::ArrowRight => "ArrowRight".into(),
        Key::Space | Key::Enter | Key::Tab | Key::Insert | Key::Home | Key::End => n.into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Minus => "Minus".into(),
        Key::Equals | Key::Plus => "Equal".into(),
        Key::Comma => "Comma".into(),
        Key::Period => "Period".into(),
        Key::Backtick => "Backquote".into(),
        _ if n.len() == 1 && n.as_bytes()[0].is_ascii_alphabetic() => format!("Key{n}"),
        _ if n.len() == 1 && n.as_bytes()[0].is_ascii_digit() => format!("Digit{n}"),
        _ if n.starts_with('F') && n[1..].parse::<u8>().is_ok() => n.into(),
        _ => return None,
    })
}

fn combination(m: Modifiers, k: Key) -> Option<String> {
    let mut out = String::new();
    for (on, name) in [(m.ctrl, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")] {
        if on {
            out += name;
        }
    }
    out += &code(k)?;
    Some(out)
}

/// Lista editável de atalhos. `actions` limita quais aparecem.
pub fn list(ui: &mut Ui, core: &mut Core, actions: &[&str]) {
    let id = Id::unique("capturing-hotkey");
    let mut capturing: Option<String> = ui.data(|d| d.get_temp(id));
    let conflicts = core.settings.hotkey_conflicts();
    for action in actions {
        let label = rustclipper_core::i18n::tr_dyn(&format!("action.{action}"));
        let current = core.settings.hotkeys.get(*action).cloned().unwrap_or_default();
        let conflict = conflicts.iter().any(|(a, b)| a == action || b == action);
        let state = core.status.hotkeys.get(*action).cloned();
        let hint = if conflict {
            tr("hotkey.conflict").to_string()
        } else {
            match &state {
                Some(Status::Failed(e)) if !current.is_empty() => format!("{}: {e}", tr("hotkey.failed")),
                Some(Status::Active(k))
                    if !k.is_empty() && !k.eq_ignore_ascii_case(&current) && core.is_wayland() =>
                {
                    format!("{}: {}", tr("hotkey.system"), pretty(k))
                }
                _ => String::new(),
            }
        };
        let mine = capturing.as_deref() == Some(*action);
        theme::row(ui, &label, &hint, |ui| {
            if !current.is_empty()
                && !mine
                && theme::icon_button(ui, theme::Icon::Close, tr("hotkey.clear"), 30.0).clicked()
            {
                core.settings.hotkeys.insert(action.to_string(), String::new());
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
                capturing = if mine { None } else { Some(action.to_string()) };
            } else if mine && r.clicked_elsewhere() {
                capturing = None;
            }
        });
        if mine {
            let pressed = ui.input_mut(|i| {
                let found = i.events.iter().find_map(|e| match e {
                    Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                        // A posição física não muda com Shift nem com o layout.
                        Some((physical_key.unwrap_or(*key), *modifiers))
                    }
                    _ => None,
                });
                i.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_)));
                found
            });
            match pressed {
                Some((Key::Escape, _)) => capturing = None,
                Some((k, m)) => {
                    if let Some(c) = combination(m, k) {
                        match validate(&c) {
                            Ok(()) => {
                                core.settings.hotkeys.insert(action.to_string(), c);
                                capturing = None;
                            }
                            Err(_) => core.toast(tr("hotkey.invalid"), true),
                        }
                    }
                }
                None => {}
            }
        }
    }
    ui.data_mut(|d| match capturing {
        Some(c) => {
            d.insert_temp(id, c);
        }
        None => d.remove::<String>(id),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_keys_are_accepted_by_the_registry() {
        for k in Key::ALL {
            if let Some(c) = combination(Modifiers { ctrl: true, shift: true, ..Default::default() }, *k) {
                assert_eq!(validate(&c), Ok(()), "{c}");
            }
        }
        assert_eq!(combination(Modifiers::CTRL, Key::R).as_deref(), Some("Ctrl+KeyR"));
        assert!(validate("KeyR").is_err() && validate("F9").is_ok());
    }
}
