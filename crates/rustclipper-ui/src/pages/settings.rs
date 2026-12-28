//! Configurações do programa, por categoria.

use super::{audio, hotkeys};
use crate::core::{Category, Core, Page, name};
use crate::theme::{self, size};
use eframe::egui::{Rect, *};
use rustclipper_core::estimate::human_bytes;
use rustclipper_core::i18n::tr;
use rustclipper_core::settings::*;

const WIDTH: f32 = 190.0;

/// Lista de categorias à esquerda.
pub fn categories(ui: &mut Ui, core: &mut Core) {
    let own = |c| (Page::Settings, c);
    let general = Category::General;
    let all = [
        (own(general), "settings.general"),
        (own(Category::Appearance), "settings.appearance"),
        (own(Category::Storage), "capture.storage"),
        (own(Category::Screenshots), "settings.screenshots"),
        (own(Category::Gallery), "settings.gallery"),
        (own(Category::Hotkeys), "nav.hotkeys"),
        (own(Category::Devices), "settings.devices"),
        (own(Category::Notifications), "settings.notifications"),
        ((Page::Updates, general), "nav.updates"),
        ((Page::Diagnostics, general), "nav.diagnostics"),
        ((Page::About, general), "nav.about"),
    ];
    Panel::left("settings-list")
        .exact_size(WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().inner_margin(Margin { right: theme::PAD as i8, ..Default::default() }))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for ((page, category), label) in all {
                let on = core.page == page && (page != Page::Settings || core.category == category);
                if entry(ui, &rustclipper_core::i18n::tr_dyn(label), on).clicked() {
                    (core.page, core.category) = (page, category);
                }
            }
        });
}

fn entry(ui: &mut Ui, label: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), size::CONTROL), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, label));
    let p = ui.painter();
    if on || r.hovered() || r.has_focus() {
        p.rect_filled(rect, theme::radius::BUTTON, if on { theme::PANEL } else { theme::PANEL2 });
    }
    if on {
        let mark = Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(3.0, rect.height() - 14.0));
        p.rect_filled(mark, 1.0, theme::ACCENT);
    }
    if r.has_focus() {
        p.rect_stroke(rect, theme::radius::BUTTON, Stroke::new(1.5, theme::TEXT), StrokeKind::Inside);
    }
    let font = if on { theme::bold_font(size::BODY) } else { FontId::proportional(size::BODY) };
    let color = if on || r.hovered() { theme::TEXT } else { theme::TEXT2 };
    p.text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, label, font, color);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn show(ui: &mut Ui, core: &mut Core) {
    let subtitle = tr("settings.subtitle");
    match core.category {
        Category::General => {
            theme::header(ui, tr("settings.general"), subtitle);
            general(ui, core);
        }
        Category::Appearance => {
            theme::header(ui, tr("settings.appearance"), subtitle);
            appearance(ui, core);
        }
        Category::Storage => {
            theme::header(ui, tr("capture.storage"), subtitle);
            storage(ui, core);
        }
        Category::Screenshots => {
            theme::header(ui, tr("settings.screenshots"), subtitle);
            screenshots(ui, core);
        }
        Category::Gallery => {
            theme::header(ui, tr("settings.gallery"), subtitle);
            gallery(ui, core);
        }
        Category::Hotkeys => hotkeys::show(ui, core),
        Category::Devices => {
            theme::header(ui, tr("settings.devices"), tr("settings.devices_hint"));
            theme::card(ui, "", |ui| {
                audio::devices(ui, core);
                theme::divider(ui);
                ui.horizontal(|ui| {
                    if ui.button(tr("capture.refresh")).clicked() {
                        core.backend.refresh_sources();
                    }
                    if ui.button(tr("mixer.open")).clicked() {
                        core.page = Page::Audio;
                    }
                });
            });
        }
        Category::Notifications => {
            theme::header(ui, tr("settings.notifications"), subtitle);
            theme::card(ui, "", |ui| {
                let n = &mut core.settings.notifications;
                theme::toggle_row(ui, tr("notify.enabled"), "", &mut n.enabled);
                theme::toggle_row(ui, tr("notify.games"), "", &mut n.during_games);
                theme::toggle_row(ui, tr("notify.sound"), "", &mut n.sound);
            });
        }
    }
}

fn appearance(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, "", |ui| {
        let i = &mut core.settings.interface;
        let all =
            [PreviewQuality::Off, PreviewQuality::Economy, PreviewQuality::Balanced, PreviewQuality::High];
        theme::row(ui, tr("preview.quality"), tr("preview.quality_hint"), |ui| {
            theme::combo(ui, "preview-quality", &mut i.preview, &all, |q| name("preview_quality", q))
        });
        theme::toggle_row(ui, tr("settings.motion"), tr("settings.motion_hint"), &mut i.reduce_motion);
        theme::row(ui, tr("settings.thumbnails"), tr("settings.thumbnails_hint"), |ui| {
            theme::range(ui, &mut i.thumbnail_width, 160.0, 420.0, 190.0, tr("settings.thumbnails"))
        });
    });
}

fn screenshots(ui: &mut Ui, core: &mut Core) {
    let monitors: Vec<(String, String)> = core.monitors.iter().map(|m| (m.id.clone(), m.label())).collect();
    let wayland = core.is_wayland();
    theme::card(ui, tr("settings.screenshot"), |ui| {
        let s = &mut core.settings.screenshot;
        theme::row(ui, tr("screenshot.format"), "", |ui| {
            theme::combo(ui, "image", &mut s.format, ImageFormat::ALL, |f| f.ext().to_uppercase())
        });
        if s.format != ImageFormat::Png {
            theme::row(ui, tr("screenshot.quality"), "", |ui| {
                ui.add(DragValue::new(&mut s.quality).range(1..=100).suffix(" %"))
            });
        }
        // No Wayland, é o portal que decide o que aparece na imagem.
        if !wayland && !monitors.is_empty() {
            let mut all = vec![None];
            all.extend(monitors.iter().map(|m| Some(m.0.clone())));
            if s.monitor.is_some() && !all.contains(&s.monitor) {
                all.push(s.monitor.clone());
            }
            theme::row(ui, tr("screenshot.monitor"), tr("screenshot.monitor_hint"), |ui| {
                ui.spacing_mut().combo_width = 220.0;
                theme::combo(ui, "shot-monitor", &mut s.monitor, &all, |id| match id {
                    None => tr("screenshot.same_source").into(),
                    Some(id) => monitors.iter().find(|m| m.0 == *id).map_or(id.clone(), |m| m.1.clone()),
                })
            });
        }
        theme::toggle_row(ui, tr("capture.cursor"), "", &mut s.cursor);
        theme::row(ui, tr("screenshot.output"), "", |ui| {
            ui.spacing_mut().combo_width = 220.0;
            theme::combo(ui, "shot-output", &mut s.output, ShotOutput::ALL, |o| name("shot_output", o))
        });
        if s.output != ShotOutput::Copy {
            theme::toggle_row(ui, tr("screenshot.open_after"), "", &mut s.open_after);
        }
    });
    theme::card(ui, tr("screenshot.region"), |ui| {
        let s = &mut core.settings.screenshot;
        theme::toggle_row(ui, tr("screenshot.confirm"), tr("screenshot.confirm_hint"), &mut s.region_confirm);
        if theme::toggle_row(ui, tr("screenshot.remember"), "", &mut s.remember_region) && !s.remember_region
        {
            s.last_region = None;
        }
    });
    theme::card(ui, "", |ui| {
        folder_row(ui, core);
        ui.label(theme::muted(tr("screenshot.folder_hint")));
    });
}

fn gallery(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, "", |ui| {
        let g = &mut core.settings.gallery;
        theme::row(ui, tr("gallery_settings.delete"), tr("gallery_settings.delete_hint"), |ui| {
            ui.spacing_mut().combo_width = 200.0;
            theme::combo(ui, "delete-mode", &mut g.delete, DeleteMode::ALL, |m| name("delete_mode", m))
        });
        theme::toggle_row(
            ui,
            tr("gallery_settings.confirm"),
            tr("gallery_settings.confirm_hint"),
            &mut g.confirm_trash,
        );
        theme::toggle_row(
            ui,
            tr("gallery_settings.refresh"),
            tr("gallery_settings.refresh_hint"),
            &mut g.auto_refresh,
        );
        let used = human_bytes(core.thumbs.disk_usage());
        theme::row(ui, tr("gallery_settings.thumbs"), &used, |ui| {
            if ui.button(tr("gallery_settings.clear")).clicked() {
                core.thumbs.clear();
            }
        });
    });
}

/// Pasta dos vídeos.
pub fn folder_row(ui: &mut Ui, core: &mut Core) {
    let root = core.library_root();
    theme::row(ui, tr("storage.folder"), &root.display().to_string(), |ui| {
        if ui.button(tr("common.change")).clicked()
            && let Some(d) = rfd::FileDialog::new().set_directory(&root).pick_folder()
        {
            core.settings.storage.library = Some(d);
        }
        if core.settings.storage.library.is_some() && ui.button(tr("common.default")).clicked() {
            core.settings.storage.library = None;
        }
    });
}

fn general(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, "", |ui| {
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
    theme::card(ui, "", |ui| {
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
            ui.label(human_bytes(used));
        });
        let s = &mut core.settings.storage;
        theme::row(ui, tr("storage.template"), tr("storage.template_hint"), |ui| {
            ui.add(TextEdit::singleline(&mut s.template).desired_width(230.0));
        });
        theme::row(ui, tr("storage.min_free"), "", |ui| {
            ui.add(DragValue::new(&mut s.min_free_mb).range(200..=1_000_000).suffix(" MB").speed(10.0))
        });
        theme::toggle_row(ui, tr("storage.auto_clean"), tr("storage.auto_clean_hint"), &mut s.auto_clean);
        if s.auto_clean {
            theme::row(ui, tr("storage.limit"), "", |ui| {
                ui.add(DragValue::new(&mut s.library_limit_gb).range(1..=100_000).suffix(" GB"))
            });
        }
    });
}
