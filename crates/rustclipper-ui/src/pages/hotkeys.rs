//! Atalhos globais, na área de captura e nas configurações.

use crate::core::Core;
use crate::{hotkey_field, theme};
use eframe::egui::*;
use rustclipper_core::i18n::tr;
use rustclipper_core::settings::{HOTKEY_ACTIONS, Settings};

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("settings.hotkeys"), tr("hotkey.subtitle"));
    theme::card(ui, "", |ui| {
        if core.is_wayland() {
            ui.add(Label::new(theme::muted(tr("hotkey.wayland"))).wrap().halign(Align::LEFT));
            theme::divider(ui);
        }
        let actions = HOTKEY_ACTIONS.map(|(a, _)| a);
        hotkey_field::list(ui, core, &actions);
        theme::divider(ui);
        if ui.button(tr("hotkey.reset")).clicked() {
            core.settings.hotkeys = Settings::default().hotkeys;
        }
    });
}
