//! Interface gráfica. Pode ser fechada a qualquer momento sem interromper a
//! captura, que vive em outro processo.

mod backend;
mod core;
mod hotkey_field;
mod markdown;
mod pages;
mod theme;
mod thumbs;

use crate::core::{Core, Page};
use anyhow::{Result, anyhow};
use eframe::egui::{self, *};
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings;
use rustclipper_engine::Client;
use rustclipper_engine::protocol::{Command, Phase, RecordingState};
use rustclipper_engine::updater::Request;
use rustclipper_platform::icon;
use std::sync::atomic::Ordering::Relaxed;
use theme::Icon;

/// Abre a janela; se já houver uma, apenas a traz para a frente.
pub fn run(dirs: AppDirs, page: Option<String>) -> Result<()> {
    dirs.create()?;
    let lock = std::fs::File::create(dirs.state.join("interface.lock"))?;
    if matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)) {
        Client::new(dirs).call(&Command::OpenGui { page })?;
        return Ok(());
    }
    rustclipper_media::init()?;
    let start = settings::load(&dirs.settings_file()).settings;
    let size = start.interface.window.unwrap_or((1240.0, 780.0));
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(rustclipper_core::APP_NAME)
            .with_app_id(rustclipper_core::APP_ID)
            .with_inner_size([size.0, size.1])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(IconData { rgba: icon::rgba(128, icon::State::Idle), width: 128, height: 128 }),
        ..Default::default()
    };
    eframe::run_native(
        rustclipper_core::APP_NAME,
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let mut core = Core::new(dirs, start, cc.egui_ctx.clone())?;
            if let Some(p) = page.as_deref().and_then(Page::parse) {
                core.page = p;
            }
            Ok(Box::new(App { core, pages: pages::Pages::default() }))
        }),
    )
    .map_err(|e| anyhow!("{e}"))?;
    drop(lock);
    Ok(())
}

struct App {
    core: Core,
    pages: pages::Pages,
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.core.receive(ctx);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        self.core.backend.relaxed.store(!focused, Relaxed);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let core = &mut self.core;
        if core.fullscreen && core.page != Page::Player {
            core.fullscreen = false;
            ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        if core.fullscreen {
            CentralPanel::default()
                .frame(Frame::new().fill(Color32::BLACK))
                .show(ui, |ui| self.pages.show(ui, core));
            core.toasts(ui.ctx());
            return;
        }
        if core.settings.first_run_done {
            Panel::left("nav")
                .exact_size(216.0)
                .resizable(false)
                .frame(Frame::new().fill(theme::SIDEBAR).inner_margin(Margin::symmetric(12, 16)))
                .show(ui, |ui| sidebar(ui, core));
        }
        CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(24, 18)))
            .show(ui, |ui| {
                banner(ui, core);
                if core.settings.first_run_done {
                    self.pages.show(ui, core);
                } else {
                    self.pages.wizard.show(ui, core);
                }
            });
        core.toasts(ui.ctx());
        core.push_settings(ui.ctx());
        if let Some(r) = ui.ctx().input(|i| i.viewport().inner_rect) {
            core.window = Some((r.width(), r.height()));
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.core.close();
    }
}

fn sidebar(ui: &mut Ui, core: &mut Core) {
    ui.horizontal(|ui| {
        let logo = core.logo(ui.ctx());
        ui.add(Image::new((logo, vec2(28.0, 28.0))));
        ui.label(theme::bold(rustclipper_core::APP_NAME, 17.0));
    });
    ui.add_space(14.0);
    ui.spacing_mut().item_spacing.y = 3.0;
    for (page, icon, label) in [
        (Page::Home, Icon::Home, tr("nav.home")),
        (Page::Capture, Icon::Capture, tr("nav.capture")),
        (Page::Replay, Icon::Replay, tr("nav.replay")),
        (Page::Gallery, Icon::Gallery, tr("nav.gallery")),
        (Page::Editor, Icon::Editor, tr("nav.editor")),
        (Page::Games, Icon::Games, tr("nav.games")),
        (Page::Performance, Icon::Performance, tr("nav.performance")),
        (Page::Settings, Icon::Settings, tr("nav.settings")),
    ] {
        nav(ui, core, page, icon, label);
    }
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.label(theme::muted(format!("v{}", rustclipper_core::VERSION)).size(11.0));
        nav(ui, core, Page::About, Icon::About, tr("nav.about"));
        nav(ui, core, Page::Diagnostics, Icon::Diagnostics, tr("nav.diagnostics"));
        ui.add_space(8.0);
        recording_badge(ui, core);
    });
}

fn nav(ui: &mut Ui, core: &mut Core, page: Page, icon: Icon, label: &str) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let on = core.page == page
        || (page == Page::Gallery && core.page == Page::Player)
        || (page == Page::Settings && core.page == Page::Updates);
    r.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, on, label));
    let p = ui.painter();
    if on || r.hovered() || r.has_focus() {
        p.rect_filled(rect, 7.0, if on { theme::HOVER } else { theme::CARD });
    }
    if on {
        let mark = Rect::from_min_size(rect.min + vec2(0.0, 9.0), vec2(3.0, 18.0));
        p.rect_filled(mark, 2.0, theme::ACCENT);
    }
    let color = if on { theme::TEXT } else { theme::MUTED };
    let at = Rect::from_min_size(rect.min + vec2(14.0, 9.0), Vec2::splat(18.0));
    theme::icon(p, at, icon, if on { theme::ACCENT_HOVER } else { color });
    p.text(rect.min + vec2(44.0, 18.0), Align2::LEFT_CENTER, label, FontId::proportional(13.5), color);
    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        core.page = page;
    }
}

/// Estado da gravação sempre visível, em qualquer página.
fn recording_badge(ui: &mut Ui, core: &mut Core) {
    let s = &core.status;
    if s.recording == RecordingState::Stopped {
        return;
    }
    let (color, text) = match s.recording {
        RecordingState::Paused => (theme::WARNING, tr("state.paused")),
        RecordingState::Finishing => (theme::MUTED, tr("state.finishing")),
        RecordingState::Countdown(_) => (theme::WARNING, tr("state.countdown")),
        _ => (theme::RECORDING, tr("state.recording")),
    };
    let time = match s.recording {
        RecordingState::Countdown(n) => n.to_string(),
        _ => rustclipper_core::estimate::clock(s.recorded_ms as f64 / 1000.0),
    };
    let stoppable = !matches!(s.recording, RecordingState::Finishing);
    Frame::new().fill(theme::CARD).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            theme::dot(ui, color);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(theme::bold(time, 14.0));
                ui.label(theme::muted(text).size(11.0));
            });
            if stoppable {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button(tr("common.stop")).clicked() {
                        core.backend.send(Command::StopRecording);
                    }
                });
            }
        });
    });
}

/// Avisos que exigem atenção, acima do conteúdo da página.
fn banner(ui: &mut Ui, core: &mut Core) {
    let show = |ui: &mut Ui, color: Color32, text: &str, button: &str| -> bool {
        let mut hit = false;
        egui::Frame::new()
            .fill(color.gamma_multiply(0.13))
            .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
            .corner_radius(8.0)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::dot(ui, color);
                    let space = ui.available_width() - 190.0;
                    ui.scope(|ui| {
                        ui.set_max_width(space);
                        ui.add(Label::new(text).wrap());
                    });
                    if !button.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            hit = ui.button(button).clicked();
                        });
                    }
                });
            });
        ui.add_space(6.0);
        hit
    };
    if let Some(e) = &core.offline {
        let text = format!("{} {e}", tr("banner.offline"));
        show(ui, theme::RECORDING, &text, "");
        return;
    }
    if let Phase::Failed(e) = &core.status.phase {
        let text = format!("{}: {e}", tr("state.error"));
        if show(ui, theme::RECORDING, &text, tr("common.retry")) {
            core.backend.send(Command::SetReplay(Some(core.status.replay_enabled)));
        }
    }
    update_notice(ui, core);
    #[cfg(target_os = "linux")]
    menu_offer(ui, core);
    if core.status.phase == Phase::AwaitingPermission && core.settings.first_run_done {
        show(ui, theme::WARNING, tr("banner.permission"), "");
    }
    if core.status.restart_pending {
        show(ui, theme::WARNING, tr("banner.pending"), "");
    }
    if core.status.interrupted > 0
        && core.page != Page::Diagnostics
        && core.settings.first_run_done
        && show(ui, theme::WARNING, tr("banner.interrupted"), tr("banner.review"))
    {
        core.page = Page::Diagnostics;
    }
}

/// Pergunta, uma vez, se o AppImage deve entrar no menu de aplicativos.
#[cfg(target_os = "linux")]
fn menu_offer(ui: &mut Ui, core: &mut Core) {
    if !core.settings.first_run_done || core.settings.interface.menu_offered || !core.offer_menu {
        return;
    }
    notice(ui, tr("menu.offer"), |ui| {
        if ui.button(tr("menu.no")).clicked() {
            core.settings.interface.menu_offered = true;
        }
        if theme::primary(ui, tr("menu.add")).clicked() {
            core.add_to_menu();
        }
    });
}

fn notice(ui: &mut Ui, text: &str, buttons: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                theme::dot(ui, theme::ACCENT);
                ui.label(text);
                ui.with_layout(Layout::right_to_left(Align::Center), buttons);
            });
        });
    ui.add_space(6.0);
}

/// Aviso discreto de versão nova. Some ao ser adiado ou ignorado.
fn update_notice(ui: &mut Ui, core: &mut Core) {
    let v = &core.status.updates;
    let Some(o) = v.offer.as_ref().filter(|_| v.announce) else { return };
    if core.page == Page::Updates || !core.settings.first_run_done || !core.settings.updates.notify {
        return;
    }
    let text = tr_with("update.new_text", &[("version", &o.version)]);
    notice(ui, &text, |ui| {
        if ui.button(tr("update.later")).clicked() {
            core.backend.send(Command::Update(Request::Later));
        }
        if theme::primary(ui, tr("update.see")).clicked() {
            core.page = Page::Updates;
        }
    });
}
