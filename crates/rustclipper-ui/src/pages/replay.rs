use super::record::state;
use super::settings::folder_row;
use super::two;
use crate::core::{Core, Page, decimal, name};
use crate::{hotkey_field, theme};
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes, replay_bytes, short};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::*;
use rustclipper_engine::protocol::Command;

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("nav.replay"), tr("replay.subtitle"));
    theme::card(ui, "", |ui| {
        let s = core.status.clone();
        ui.horizontal(|ui| {
            let mut on = s.replay_enabled;
            if theme::toggle(ui, &mut on, tr("nav.replay")).changed() {
                core.backend.send(Command::SetReplay(Some(on)));
            }
            let (color, text) = state(&s);
            theme::dot(ui, color);
            ui.label(theme::bold(text, theme::size::SECTION));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = s.replay_enabled && s.replay_available_ms > 0;
                ui.add_enabled_ui(ready, |ui| {
                    if theme::primary(ui, tr("home.save_replay")).clicked() {
                        core.backend.send(Command::SaveReplay { seconds: None });
                    }
                    for secs in [60, 30, 15] {
                        if secs < s.replay_seconds
                            && ui.button(short(secs)).on_hover_text(tr("replay.save_last")).clicked()
                        {
                            core.backend.send(Command::SaveReplay { seconds: Some(secs) });
                        }
                    }
                });
                if s.saving > 0 {
                    ui.spinner();
                }
                if let Some(k) = core.hotkey("save_replay") {
                    theme::keys(ui, &k);
                }
            });
        });
        let (have, want) = (s.replay_available_ms as f64 / 1000.0, s.replay_seconds.max(1) as f64);
        ui.add_space(6.0);
        theme::bar(ui, (have / want) as f32, theme::ACCENT, 6.0);
        ui.horizontal(|ui| {
            ui.label(theme::muted(tr("replay.available")));
            ui.label(theme::bold(clock(have.min(want)), theme::size::SECONDARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::bold(clock(want), theme::size::SECONDARY));
                ui.label(theme::muted(tr("replay.configured")));
            });
        });
        if s.replay_limited {
            ui.colored_label(theme::WARNING, tr("replay.limited"));
        }
        ui.add_space(6.0);
        let bitrate: f64 = s.outputs.iter().map(|o| o.average_kbps).sum();
        theme::stats(
            ui,
            150.0,
            &[
                (tr("replay.ram"), human_bytes(s.replay_ram)),
                (tr("replay.cache"), human_bytes(s.replay_disk)),
                (tr("replay.bitrate"), format!("{} Mbps", decimal(bitrate / 1000.0, 1))),
                (tr("home.free"), human_bytes(s.free_space)),
            ],
        );
    });
    two(ui, core, duration_card, storage_card);
    two(ui, core, behavior_card, |ui, core| {
        theme::card(ui, tr("nav.hotkeys"), |ui| {
            let keys = ["save_replay", "save_replay_15", "save_replay_30", "save_replay_60", "toggle_replay"];
            hotkey_field::list(ui, core, &keys);
        });
        theme::card(ui, tr("replay.output"), |ui| {
            folder_row(ui, core);
            let n = core.settings.games.iter().filter(|g| g.replay_secs.is_some() || g.auto_replay).count();
            theme::row(ui, tr("replay.profiles"), tr("replay.profiles_hint"), |ui| {
                if ui.button(tr("nav.games")).clicked() {
                    core.page = Page::Games;
                }
                ui.label(theme::muted(n.to_string()));
            });
        });
    });
}

fn behavior_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("replay.behavior"), |ui| {
        let s = &mut core.settings;
        theme::toggle_row(ui, tr("startup.replay"), "", &mut s.startup.replay_on_start);
        theme::toggle_row(
            ui,
            tr("startup.only_games"),
            tr("startup.only_games_hint"),
            &mut s.startup.replay_only_in_games,
        );
        theme::row(ui, tr("replay.precision"), tr("replay.precision_hint"), |ui| {
            theme::combo(ui, "save-mode", &mut s.replay.save_mode, SaveMode::ALL, |m| name("save_mode", m))
        });
    });
}

pub fn duration_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("replay.duration"), |ui| {
        let secs = &mut core.settings.replay.seconds;
        ui.horizontal_wrapped(|ui| {
            for p in REPLAY_PRESETS {
                if ui.selectable_label(*secs == p, short(p)).clicked() {
                    *secs = p;
                }
            }
        });
        theme::row(ui, tr("replay.custom"), tr("replay.custom_hint"), |ui| {
            ui.add(DragValue::new(secs).range(REPLAY_MIN_SECS..=REPLAY_MAX_SECS).suffix(" s").speed(1.0));
        });
        ui.label(theme::muted(tr("replay.duration_note")));
    });
}

pub fn storage_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("replay.storage"), |ui| {
        let (w, h) = core.output_size();
        let n = core.output_count();
        let s = &mut core.settings;
        let r = &mut s.replay;
        theme::row(ui, tr("replay.mode"), &name("storage_hint", &r.storage), |ui| {
            theme::combo(ui, "storage", &mut r.storage, ReplayStorage::ALL, |m| name("storage", m))
        });
        if r.storage != ReplayStorage::Disk {
            theme::row(ui, tr("replay.ram_limit"), "", |ui| {
                ui.add(DragValue::new(&mut r.ram_limit_mb).range(64..=65_536).suffix(" MB").speed(8.0))
            });
        }
        if r.storage != ReplayStorage::Ram {
            theme::row(ui, tr("replay.disk_limit"), "", |ui| {
                ui.add(DragValue::new(&mut r.disk_limit_mb).range(256..=1_000_000).suffix(" MB").speed(64.0))
            });
        }
        let audio =
            if s.audio.system.enabled || s.audio.microphone.enabled { s.audio.bitrate_kbps } else { 0 };
        let bytes = replay_bytes(s.video.target_kbps(w, h), audio, r.seconds, s.video.keyframe_secs as f64)
            * n as u64;
        ui.label(tr_with(
            "replay.estimate",
            &[("size", &human_bytes(bytes)), ("time", &clock(r.seconds as f64))],
        ));
        let limit = match r.storage {
            ReplayStorage::Ram => r.ram_limit_mb,
            _ => r.disk_limit_mb,
        } as u64
            * 1_000_000
            * n as u64;
        if bytes > limit {
            ui.colored_label(theme::WARNING, tr("replay.too_big"));
        }
    });
}
