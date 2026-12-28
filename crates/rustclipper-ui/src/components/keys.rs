//! Atalhos locais no padrão do Explorador de Arquivos do Windows.

use eframe::egui::{Event, Key, Modifiers, Ui};

/// Consome uma tecla com exatamente estes modificadores. Repetições de uma
/// tecla mantida pressionada são consumidas sem contar: excluir ou renomear
/// não pode disparar duas vezes.
pub fn pressed(ui: &Ui, m: Modifiers, key: Key) -> bool {
    let mut hit = false;
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Key { key: k, pressed: true, repeat, modifiers, .. }
                if *k == key && modifiers.matches_exact(m) =>
            {
                hit |= !repeat;
                false
            }
            _ => true,
        });
    });
    hit
}

/// Shift+Delete. No Windows ele chega como o antigo atalho de recortar.
pub fn shift_delete(ui: &Ui) -> bool {
    let cut = cfg!(windows)
        && ui.input_mut(|i| {
            let cut = i.modifiers.shift && !i.modifiers.command && i.events.contains(&Event::Cut);
            if cut {
                i.events.retain(|e| *e != Event::Cut);
            }
            cut
        });
    pressed(ui, Modifiers::SHIFT, Key::Delete) || cut
}
