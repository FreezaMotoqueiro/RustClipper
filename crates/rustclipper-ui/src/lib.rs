//! Interface gráfica. Pode ser fechada a qualquer momento sem interromper a
//! captura, que vive em outro processo.

mod backend;
mod components;
mod core;
mod hotkey_field;
mod markdown;
mod nav;
mod pages;
mod region;
mod theme;
mod thumbs;
#[cfg(test)]
mod ui_tests;

use crate::core::{Core, Page};
use anyhow::{Result, anyhow};
use eframe::egui::{self, *};
use rustclipper_core::dirs::AppDirs;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings;
use rustclipper_engine::Client;
use rustclipper_engine::protocol::{Command, Phase};
use rustclipper_engine::updater::Request;
use rustclipper_platform::icon;
use std::sync::atomic::Ordering::Relaxed;

pub use region::run as select_region;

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
            let last = core.settings.interface.page.clone();
            core.open_page(page.as_deref().unwrap_or(&last));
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
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true));
        self.core.backend.hidden.store(hidden, Relaxed);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.core.close();
    }
}

impl App {
    /// Um quadro inteiro da janela.
    fn draw(&mut self, ui: &mut Ui) {
        let core = &mut self.core;
        theme::set_motion(ui.ctx(), core.settings.interface.reduce_motion);
        core.enlarged &= core.page == Page::Record;
        if core.fullscreen && !matches!(core.page, Page::Player | Page::Record) {
            core.fullscreen = false;
            ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        if core.fullscreen {
            CentralPanel::default()
                .frame(Frame::new().fill(Color32::BLACK))
                .show(ui, |ui| self.pages.show(ui, core));
            core.toasts(ui.ctx());
            core.push_settings(ui.ctx());
            return;
        }
        let ready = core.settings.first_run_done;
        if ready {
            nav::top(ui, core);
            if !core.enlarged {
                nav::sub(ui, core);
            }
        }
        // A página Gravar usa a janela inteira; as outras respiram mais.
        let margin = if ready && core.page == Page::Record { theme::GAP } else { theme::PAD };
        CentralPanel::default().frame(Frame::new().fill(theme::BG).inner_margin(margin)).show(ui, |ui| {
            banner(ui, core);
            if ready {
                self.pages.show(ui, core);
            } else {
                self.pages.wizard.show(ui, core);
            }
        });
        pages::source::dialogs(ui, core);
        components::mixer::dialogs(ui, core);
        core.toasts(ui.ctx());
        core.push_settings(ui.ctx());
        if let Some(r) = ui.ctx().input(|i| i.viewport().inner_rect) {
            core.window = Some((r.width(), r.height()));
        }
    }
}

/// Avisos que exigem atenção, acima do conteúdo da página.
fn banner(ui: &mut Ui, core: &mut Core) {
    let show = |ui: &mut Ui, color: Color32, text: &str, button: &str| -> bool {
        let mut hit = false;
        egui::Frame::new()
            .fill(color.gamma_multiply(0.13))
            .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
            .corner_radius(theme::radius::PANEL)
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
        show(ui, theme::ERROR, &text, "");
        return;
    }
    if let Phase::Failed(e) = &core.status.phase {
        let text = format!("{}: {e}", tr("state.error"));
        if show(ui, theme::ERROR, &text, tr("common.retry")) {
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
        .fill(theme::PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(theme::radius::PANEL)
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
