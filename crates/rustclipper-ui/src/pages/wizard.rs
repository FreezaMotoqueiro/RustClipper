//! Assistente da primeira execução. Nada é capturado antes da conclusão.

use super::replay::{duration_card, storage_card};
use super::settings::{folder_row, startup_rows};
use super::{audio, source, video};
use crate::components::mixer;
use crate::core::{Core, name};
use crate::{hotkey_field, theme};
use eframe::egui::*;
use rustclipper_core::estimate::clock;
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_core::settings::*;
use rustclipper_engine::protocol::Command;

#[derive(Default)]
pub struct Wizard {
    started: bool,
    step: usize,
}

const STEPS: usize = 10;

impl Wizard {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        if !std::mem::replace(&mut self.started, true)
            && let Some(on) = rustclipper_platform::autostart::installer_choice()
        {
            core.settings.startup.with_system = on;
        }
        ui.horizontal(|ui| {
            let logo = core.logo(ui.ctx());
            ui.add(Image::new((logo, vec2(30.0, 30.0))));
            ui.label(theme::bold(rustclipper_core::APP_NAME, theme::size::APP));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::muted(format!("{} / {STEPS}", self.step + 1)));
            });
        });
        theme::bar(ui, (self.step + 1) as f32 / STEPS as f32, theme::ACCENT, 4.0);
        ui.add_space(10.0);
        let body = ui.available_height() - 54.0;
        ScrollArea::vertical().id_salt(self.step).max_height(body).auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin { right: 12, ..Default::default() }).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(860.0));
                ui.spacing_mut().item_spacing.y = 10.0;
                let title = tr_dyn(&format!("wizard.title{}", self.step + 1));
                let text = tr_dyn(&format!("wizard.text{}", self.step + 1));
                theme::header(ui, &title, &text);
                self.body(ui, core);
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(self.step > 0, Button::new(tr("wizard.back"))).clicked() {
                self.step -= 1;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.step + 1 == STEPS {
                    if theme::primary(ui, tr("wizard.finish")).clicked() {
                        finish(core);
                    }
                } else if theme::primary(ui, tr("wizard.next")).clicked() {
                    self.step += 1;
                }
                if self.step == 0
                    && ui.button(tr("wizard.quick")).on_hover_text(tr("wizard.quick_hint")).clicked()
                {
                    self.step = STEPS - 1;
                }
            });
        });
    }

    fn body(&mut self, ui: &mut Ui, core: &mut Core) {
        match self.step {
            0 => theme::card(ui, "", |ui| {
                theme::row(ui, tr("settings.language"), "", |ui| {
                    let l = &mut core.settings.interface.language;
                    theme::combo(ui, "language", l, Language::ALL, |l| name("language", l))
                });
                for k in ["wizard.point1", "wizard.point2", "wizard.point3"] {
                    ui.horizontal(|ui| {
                        theme::dot(ui, theme::ACCENT);
                        ui.label(tr_dyn(k));
                    });
                }
            }),
            1 => theme::card(ui, "", |ui| {
                if core.is_wayland() {
                    ui.label(tr("wizard.portal"));
                    if ui.button(tr("wizard.authorize")).clicked() {
                        core.backend.send(Command::SetReplay(Some(true)));
                    }
                    ui.label(super::record::state(&core.status).1);
                } else {
                    ui.horizontal(|ui| {
                        theme::dot(ui, theme::SUCCESS);
                        ui.label(tr("wizard.no_portal"));
                    });
                }
            }),
            2 => theme::card(ui, "", |ui| {
                source::pick(ui, core);
                theme::divider(ui);
                if core.is_wayland() {
                    theme::toggle_row(ui, tr("capture.cursor"), "", &mut core.settings.capture.cursor);
                } else {
                    source::options(ui, core);
                }
            }),
            3 => theme::card(ui, "", |ui| {
                audio::devices(ui, core);
                theme::divider(ui);
                mixer::quick(ui, core, "system");
                mixer::quick(ui, core, "mic");
            }),
            4 => {
                theme::card(ui, tr("diag.encoders"), |ui| {
                    if !core.status.encoders_ready {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr("wizard.testing"));
                        });
                    }
                    for e in core.encoders.iter().filter(|e| e.usable()) {
                        ui.horizontal(|ui| {
                            theme::dot(ui, theme::SUCCESS);
                            ui.label(format!("{} · {}", e.codec.label(), e.family.label()));
                            ui.label(theme::muted(&e.id));
                        });
                    }
                });
                video::encoder_card(ui, core);
            }
            5 => {
                video::video_card(ui, core);
                video::quality_card(ui, core);
            }
            6 => {
                duration_card(ui, core);
                storage_card(ui, core);
            }
            7 => {
                theme::card(ui, "", |ui| folder_row(ui, core));
                video::file_card(ui, core);
            }
            8 => theme::card(ui, "", |ui| {
                if core.is_wayland() {
                    ui.label(theme::muted(tr("hotkey.wayland")));
                }
                hotkey_field::list(
                    ui,
                    core,
                    &[
                        "save_replay",
                        "toggle_recording",
                        "toggle_pause",
                        "screenshot",
                        "toggle_microphone",
                        "toggle_replay",
                    ],
                );
            }),
            _ => {
                theme::card(ui, tr("wizard.startup"), |ui| startup_rows(ui, &mut core.settings));
                theme::card(ui, tr("wizard.summary"), |ui| summary(ui, core));
            }
        }
    }
}

fn summary(ui: &mut Ui, core: &mut Core) {
    let (w, h) = core.output_size();
    let s = &core.settings;
    let on = |b: bool| tr(if b { "common.on" } else { "common.off" }).to_string();
    theme::stats(
        ui,
        180.0,
        &[
            (tr("capture.source"), name("source", &s.capture.mode)),
            (tr("video.resolution"), format!("{w} × {h}")),
            ("FPS", s.video.fps.to_string()),
            (tr("video.codec"), s.video.codec.label().into()),
            (tr("capture.quality"), name("quality", &s.video.quality)),
            (tr("replay.duration"), clock(s.replay.seconds as f64)),
            (tr("audio.system"), on(s.audio.system.enabled)),
            (tr("audio.mic"), on(s.audio.microphone.enabled)),
        ],
    );
    let folder = core.library_root().display().to_string();
    ui.label(theme::muted(tr_with("wizard.folder", &[("folder", &folder)])));
}

fn finish(core: &mut Core) {
    core.settings.first_run_done = true;
    let replay = core.settings.startup.replay_on_start;
    core.flush_settings();
    core.backend.send(Command::SetReplay(Some(replay)));
}
