use super::capture::{advanced_card, folder_row};
use super::two;
use crate::core::{Core, Page, name};
use crate::{hotkey_field, theme};
use eframe::egui::*;
use rustclipper_core::i18n::tr;
use rustclipper_core::settings::*;

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("nav.settings"), tr("settings.subtitle"));
    updates_card(ui, core);
    two(
        ui,
        core,
        |ui, core| {
            general(ui, core);
            theme::card(ui, tr("settings.notifications"), |ui| {
                let n = &mut core.settings.notifications;
                theme::toggle_row(ui, tr("notify.enabled"), "", &mut n.enabled);
                theme::toggle_row(ui, tr("notify.games"), "", &mut n.during_games);
                theme::toggle_row(ui, tr("notify.sound"), "", &mut n.sound);
            });
            theme::card(ui, tr("settings.screenshot"), |ui| {
                let s = &mut core.settings.screenshot;
                theme::row(ui, tr("screenshot.format"), "", |ui| {
                    theme::combo(ui, "image", &mut s.format, ImageFormat::ALL, |f| f.ext().to_uppercase())
                });
                if s.format != ImageFormat::Png {
                    theme::row(ui, tr("screenshot.quality"), "", |ui| {
                        ui.add(Slider::new(&mut s.quality, 1..=100))
                    });
                }
                theme::toggle_row(ui, tr("capture.cursor"), "", &mut s.cursor);
            });
        },
        |ui, core| {
            theme::card(ui, tr("settings.hotkeys"), |ui| {
                if core.is_wayland() {
                    ui.label(theme::muted(tr("hotkey.wayland")));
                }
                let actions = HOTKEY_ACTIONS.map(|(a, _)| a);
                hotkey_field::list(ui, core, &actions);
                if ui.button(tr("hotkey.reset")).clicked() {
                    core.settings.hotkeys = Settings::default().hotkeys;
                }
            });
            storage(ui, core);
        },
    );
    advanced_card(ui, core);
}

fn general(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("settings.general"), |ui| {
        let s = &mut core.settings;
        theme::row(ui, tr("settings.language"), "", |ui| {
            theme::combo(ui, "language", &mut s.interface.language, Language::ALL, |l| name("language", l))
        });
        startup_rows(ui, s);
        theme::toggle_row(
            ui,
            tr("startup.close_to_tray"),
            tr("startup.close_hint"),
            &mut s.startup.close_to_tray,
        );
        theme::toggle_row(ui, tr("settings.detect_games"), tr("settings.detect_hint"), &mut s.detect_games);
        #[cfg(target_os = "linux")]
        menu_row(ui, core);
    });
}

/// Só no AppImage: os pacotes já entram no menu ao serem instalados.
#[cfg(target_os = "linux")]
fn menu_row(ui: &mut Ui, core: &mut Core) {
    use rustclipper_platform::menu;
    if !menu::available() {
        return;
    }
    theme::row(ui, tr("menu.title"), tr("menu.hint"), |ui| {
        if menu::is_added() {
            if ui.button(tr("menu.remove")).clicked() {
                core.settings.interface.menu_offered = true;
                core.report(menu::remove());
            }
        } else if ui.button(tr("menu.add")).clicked() {
            core.add_to_menu();
        }
    });
}

pub fn startup_rows(ui: &mut Ui, s: &mut Settings) {
    theme::toggle_row(ui, tr("startup.with_system"), "", &mut s.startup.with_system);
    if s.startup.with_system {
        theme::toggle_row(ui, tr("startup.minimized"), "", &mut s.startup.minimized);
    }
    theme::toggle_row(ui, tr("startup.replay"), "", &mut s.startup.replay_on_start);
    theme::toggle_row(ui, tr("startup.only_games"), "", &mut s.startup.replay_only_in_games);
}

fn storage(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.storage"), |ui| {
        folder_row(ui, core);
        let cache = core.settings.storage.cache.clone().unwrap_or_else(|| core.dirs.cache.clone());
        theme::row(ui, tr("storage.cache"), &cache.display().to_string(), |ui| {
            if ui.button(tr("common.change")).clicked()
                && let Some(d) = rfd::FileDialog::new().set_directory(&cache).pick_folder()
            {
                core.settings.storage.cache = Some(d);
            }
            if core.settings.storage.cache.is_some() && ui.button(tr("common.default")).clicked() {
                core.settings.storage.cache = None;
            }
        });
        let used = core.library.total_size().unwrap_or(0);
        theme::row(ui, tr("storage.used"), "", |ui| {
            ui.label(rustclipper_core::estimate::human_bytes(used));
        });
        let s = &mut core.settings.storage;
        theme::toggle_row(ui, tr("storage.auto_clean"), tr("storage.auto_clean_hint"), &mut s.auto_clean);
        if s.auto_clean {
            theme::row(ui, tr("storage.limit"), "", |ui| {
                ui.add(DragValue::new(&mut s.library_limit_gb).range(1..=100_000).suffix(" GB"))
            });
        }
    });
}

/// Resumo com acesso à página de atualizações.
fn updates_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("nav.updates"), |ui| {
        let (text, color) = super::updates::state(&core.status.updates);
        ui.horizontal(|ui| {
            theme::dot(ui, color);
            ui.label(text);
            ui.label(theme::muted(format!("RustClipper {}", rustclipper_core::VERSION)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr("update.prefs")).clicked() {
                    core.page = Page::Updates;
                }
            });
        });
    });
}
