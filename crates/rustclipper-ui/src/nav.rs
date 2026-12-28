//! Navegação superior: abas principais, abas da área atual, avisos recentes.

use crate::components::preview::state_text;
use crate::core::{Area, Category, Core, Page, is_image};
use crate::theme::{self, Icon, size};
use eframe::egui::*;
use rustclipper_core::estimate::clock;
use rustclipper_core::i18n::tr;
use rustclipper_engine::protocol::{Command, RecordingState};

pub fn top(ui: &mut Ui, core: &mut Core) {
    Panel::top("top-bar")
        .exact_size(size::TOP_BAR)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().fill(theme::NAV).inner_margin(Margin {
            left: 16,
            right: 12,
            ..Default::default()
        }))
        .show(ui, |ui| {
            let line = ui.max_rect().bottom() - 0.5;
            let full = ui.clip_rect().x_range();
            ui.painter().hline(full, line, Stroke::new(1.0, theme::DIVIDER));
            ui.horizontal_centered(|ui| bar(ui, core));
        });
}

fn bar(ui: &mut Ui, core: &mut Core) {
    let wide = ui.available_width() > 1000.0;
    ui.spacing_mut().item_spacing.x = 10.0;
    let logo = core.logo(ui.ctx());
    ui.add(Image::new((logo, Vec2::splat(30.0))).alt_text(rustclipper_core::APP_NAME));
    ui.label(theme::bold(rustclipper_core::APP_NAME, size::APP));
    ui.add_space(if wide { 24.0 } else { 6.0 });
    ui.spacing_mut().item_spacing.x = if wide { 4.0 } else { 0.0 };
    let area = core.page.area();
    for (a, page, label) in [
        (Area::Capture, Page::Record, tr("nav.capture")),
        (Area::Games, Page::Games, tr("nav.games")),
        (Area::Gallery, Page::Gallery, tr("nav.gallery")),
        (Area::Editor, Page::Editor, tr("nav.editor")),
        (Area::Performance, Page::Performance, tr("nav.performance")),
    ] {
        if theme::tab(ui, label, area == a, size::NAV, size::TOP_BAR).clicked() {
            core.page = page;
        }
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let on = area == Area::Settings;
        let gear = theme::bare_icon(ui, Icon::Settings, tr("nav.settings"), on);
        if on {
            let r = gear.rect;
            let line = Rect::from_min_max(
                pos2(r.left(), ui.max_rect().bottom() - 3.0),
                pos2(r.right(), ui.max_rect().bottom()),
            );
            ui.painter().rect_filled(line, 0.0, theme::ACCENT);
        }
        if gear.clicked() {
            (core.page, core.category) = (Page::Settings, Category::General);
        }
        bell(ui, core);
        if core.page != Page::Record || core.enlarged {
            recording(ui, core);
        }
    });
}

/// Gravação em andamento, visível fora da página Gravar.
fn recording(ui: &mut Ui, core: &mut Core) {
    let s = &core.status;
    if s.recording == RecordingState::Stopped || core.enlarged && core.page == Page::Record {
        return;
    }
    let (color, text) = state_text(s);
    let time = match s.recording {
        RecordingState::Countdown(n) => n.to_string(),
        _ => clock(s.recorded_ms as f64 / 1000.0),
    };
    if s.recording != RecordingState::Finishing
        && theme::icon_button(ui, Icon::Stop, tr("home.stop"), 34.0).clicked()
    {
        core.record(Command::StopRecording);
    }
    theme::digits(ui, &time, theme::bold_font(size::NAV), theme::TEXT).on_hover_text(text);
    theme::dot(ui, color);
}

/// Avisos recentes do motor.
fn bell(ui: &mut Ui, core: &mut Core) {
    let last = core.status.events.last().map_or(0, |e| e.seq);
    let new = last > core.read_event;
    let r = theme::bare_icon(ui, Icon::Bell, tr("nav.notices"), false);
    if new {
        ui.painter().circle_filled(r.rect.right_top() + vec2(-9.0, 9.0), 3.5, theme::ACCENT_HOVER);
    }
    let popup = Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    if popup.is_open() {
        core.read_event = last;
    }
    let mut opened = None;
    popup.show(|ui| {
        ui.set_width(330.0);
        ui.add_space(4.0);
        ui.label(theme::bold(tr("nav.notices"), size::BODY));
        theme::divider(ui);
        if core.status.events.is_empty() {
            ui.label(theme::muted(tr("notices.empty")));
        }
        ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
            for e in core.status.events.iter().rev() {
                ui.horizontal_top(|ui| {
                    let (icon, color) =
                        if e.error { (Icon::Warning, theme::ERROR) } else { (Icon::Info, theme::MUTED) };
                    theme::glyph(ui, icon, 15.0, color);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(Label::new(RichText::new(&e.text).size(size::SECONDARY)).wrap());
                        ui.label(theme::small(crate::pages::date(e.at)));
                        if let Some(p) = &e.path {
                            ui.horizontal(|ui| {
                                let open = if is_image(p) { "notify.image" } else { "notify.open" };
                                if theme::link(ui, tr(open), false).clicked() {
                                    opened = Some((true, p.clone()));
                                }
                                if theme::link(ui, tr("notify.folder"), false).clicked() {
                                    opened = Some((false, p.clone()));
                                }
                            });
                        }
                    });
                });
                theme::divider(ui);
            }
        });
    });
    if let Some((open, p)) = opened {
        if open { core.open_media(&p) } else { core.reveal(&p) }
    }
}

/// Segunda barra, só nas áreas com mais de uma página.
pub fn sub(ui: &mut Ui, core: &mut Core) {
    let pages: &[(Page, &str)] = match core.page.area() {
        Area::Capture => &[
            (Page::Record, "nav.record"),
            (Page::Replay, "nav.replay"),
            (Page::Audio, "capture.audio"),
            (Page::Video, "capture.video"),
            (Page::Hotkeys, "nav.hotkeys"),
        ],
        _ => return,
    };
    Panel::top("sub-bar")
        .exact_size(size::SUB_BAR)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().fill(theme::BG2).inner_margin(Margin { left: 8, ..Default::default() }))
        .show(ui, |ui| {
            let line = ui.max_rect().bottom() - 0.5;
            ui.painter().hline(ui.clip_rect().x_range(), line, Stroke::new(1.0, theme::DIVIDER));
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (page, key) in pages {
                    let label = rustclipper_core::i18n::tr_dyn(key);
                    let on = core.page == *page;
                    if theme::tab(ui, &label, on, size::SECONDARY, size::SUB_BAR).clicked() {
                        core.page = *page;
                    }
                }
            });
        });
}
