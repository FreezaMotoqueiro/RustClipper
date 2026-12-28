//! Configurações > Atualizações.

use super::two;
use crate::core::{Core, name};
use crate::{markdown, theme};
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::UpdateChannel;
use rustclipper_engine::protocol::{Command, RecordingState};
use rustclipper_engine::updater::{self, Phase, Request, View, When};
use std::time::Duration;

#[derive(Default)]
pub struct Updates {
    /// Pergunta em aberto antes de instalar.
    asking: bool,
    /// O botão de finalizar a gravação já foi tocado uma vez.
    sure: bool,
}

fn send(core: &Core, r: Request) {
    core.backend.send(Command::Update(r));
}

fn install(core: &Core, when: When, stop_recording: bool, save_replay: bool) {
    send(core, Request::Install { when, stop_recording, save_replay });
}

pub fn recording(core: &Core) -> bool {
    core.status.recording != RecordingState::Stopped
}

/// Texto e cor da situação atual.
pub fn state(v: &View) -> (&'static str, Color32) {
    match v.phase {
        Phase::Idle => (tr("update.phase.idle"), theme::MUTED),
        Phase::Checking => (tr("update.phase.checking"), theme::MUTED),
        Phase::UpToDate => (tr("update.phase.up_to_date"), theme::SUCCESS),
        Phase::UpdateAvailable => (tr("update.new"), theme::ACCENT_HOVER),
        Phase::UnsupportedInstallation => (tr("update.unsupported"), theme::ACCENT_HOVER),
        Phase::Downloading => (tr("update.phase.downloading"), theme::ACCENT_HOVER),
        Phase::DownloadPaused => (tr("update.phase.download_paused"), theme::WARNING),
        Phase::VerifyingPackage => (tr("update.phase.verifying"), theme::MUTED),
        Phase::ReadyToInstall => (tr("update.phase.ready"), theme::SUCCESS),
        Phase::WaitingForRecording => (tr("update.phase.wait_recording"), theme::WARNING),
        Phase::WaitingForReplaySave => (tr("update.phase.wait_save"), theme::WARNING),
        Phase::WaitingForExport => (tr("update.phase.wait_export"), theme::WARNING),
        Phase::WaitingForExit => (tr("update.phase.wait_exit"), theme::WARNING),
        Phase::Installing => (tr("update.phase.installing"), theme::WARNING),
        Phase::Restarting => (tr("update.phase.restarting"), theme::WARNING),
        Phase::ValidatingInstallation => (tr("update.phase.validating"), theme::MUTED),
        Phase::Completed => (tr("update.phase.completed"), theme::SUCCESS),
        Phase::Failed => (tr("update.phase.failed"), theme::RECORDING),
        Phase::RolledBack => (tr("update.phase.rolled_back"), theme::WARNING),
    }
}

impl Updates {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        theme::header(ui, tr("nav.updates"), tr("update.subtitle"));
        let v = core.status.updates.clone();
        self.status(ui, core, &v);
        two(ui, core, |ui, core| details(ui, core, &v), |ui, core| preferences(ui, core, &v));
        notes(ui, core, &v);
    }

    fn status(&mut self, ui: &mut Ui, core: &mut Core, v: &View) {
        theme::card(ui, "", |ui| {
            let (text, color) = state(v);
            ui.horizontal(|ui| {
                theme::dot(ui, color);
                ui.label(theme::bold(text, 17.0));
                if v.phase.busy() && v.phase != Phase::Downloading && v.phase != Phase::DownloadPaused {
                    ui.spinner();
                }
            });
            let installed = rustclipper_core::VERSION;
            let title = match &v.offer {
                Some(o) => format!("RustClipper {installed}  →  {}", o.version),
                None => format!("RustClipper {installed}"),
            };
            ui.label(title);
            if let Some(m) = &v.message {
                ui.add(Label::new(theme::muted(m)).wrap().halign(Align::LEFT));
            }
            if let Some(o) = &v.offer {
                if let Some(n) = &o.note {
                    ui.add(Label::new(theme::muted(n)).wrap().halign(Align::LEFT));
                }
                if o.skipped {
                    ui.label(theme::muted(tr("update.skipped")));
                }
                if o.prerelease {
                    ui.label(theme::muted(tr("update.channel_beta_hint")));
                }
            }
            progress(ui, v);
            if self.asking && !matches!(v.phase, Phase::UpdateAvailable | Phase::ReadyToInstall) {
                self.asking = false;
            }
            ui.add_space(4.0);
            if self.asking {
                self.question(ui, core)
            } else {
                self.actions(ui, core, v)
            }
            command(ui, core, v);
        });
    }

    fn actions(&mut self, ui: &mut Ui, core: &mut Core, v: &View) {
        ui.horizontal_wrapped(|ui| {
            let offered = matches!(v.phase, Phase::UpdateAvailable | Phase::ReadyToInstall);
            if offered {
                let ready = v.phase == Phase::ReadyToInstall;
                let label = tr(if ready { "update.install" } else { "update.now" });
                if theme::primary(ui, label).clicked() {
                    if recording(core) || core.status.replay_enabled {
                        (self.asking, self.sure) = (true, false);
                    } else {
                        install(core, When::Ready, false, false);
                    }
                }
                if !ready && ui.button(tr("update.download")).clicked() {
                    send(core, Request::Download);
                }
                if ui.button(tr("update.install_exit")).clicked() {
                    install(core, When::OnExit, false, false);
                }
                if v.announce && ui.button(tr("update.later")).clicked() {
                    send(core, Request::Later);
                }
            }
            if matches!(v.phase, Phase::Downloading | Phase::DownloadPaused)
                && ui.button(tr("update.cancel")).clicked()
            {
                send(core, Request::Cancel);
            }
            if v.phase.waiting() && ui.button(tr("common.cancel")).clicked() {
                send(core, Request::Cancel);
            }
            if v.phase == Phase::Failed && v.offer.is_some() {
                if theme::primary(ui, tr("common.retry")).clicked() {
                    send(core, Request::Download);
                }
            } else if !v.phase.busy() && !v.phase.waiting() {
                let label = tr(if v.phase == Phase::Failed { "common.retry" } else { "update.check" });
                if ui.button(label).clicked() {
                    send(core, Request::Check);
                }
            }
            if let Some(o) = &v.offer {
                if (offered || v.phase == Phase::UnsupportedInstallation)
                    && !o.skipped
                    && ui.button(tr("update.skip")).clicked()
                {
                    send(core, Request::Skip);
                }
                if ui.button(tr("update.github")).on_hover_text(&o.page).clicked() {
                    ui.ctx().open_url(OpenUrl::new_tab(&o.page));
                }
            }
        });
    }

    /// O que a instalação interrompe, com as saídas possíveis.
    fn question(&mut self, ui: &mut Ui, core: &mut Core) {
        let rec = recording(core);
        ui.add(Label::new(tr(if rec { "update.recording" } else { "update.replay" })).wrap());
        ui.horizontal_wrapped(|ui| {
            let mut done = true;
            if rec {
                let replay = core.status.replay_enabled;
                if theme::primary(ui, tr("update.install_after")).clicked() {
                    install(core, When::Ready, false, false);
                } else if ui.button(tr("update.install_exit")).clicked() {
                    install(core, When::OnExit, false, false);
                } else if ui.button(tr("update.later")).clicked() {
                    send(core, Request::Later);
                } else if ui
                    .button(tr(if self.sure { "update.finish_sure" } else { "update.finish_recording" }))
                    .clicked()
                {
                    done = self.sure;
                    self.sure = true;
                    if done {
                        install(core, When::Ready, true, replay);
                    }
                } else {
                    done = false;
                }
            } else if theme::primary(ui, tr("update.replay_save")).clicked() {
                install(core, When::Ready, false, true);
            } else if ui.button(tr("update.replay_discard")).clicked() {
                install(core, When::Ready, false, false);
            } else {
                done = ui.button(tr("common.cancel")).clicked();
            }
            if done {
                self.asking = false;
            }
        });
    }
}

fn progress(ui: &mut Ui, v: &View) {
    let Some(p) = &v.progress else { return };
    let part = if p.total > 0 { p.done as f32 / p.total as f32 } else { 0.0 };
    ui.add(ProgressBar::new(part).fill(theme::ACCENT).text(format!("{:.0} %", part * 100.0)));
    let mut text = format!("{} / {}", human_bytes(p.done), human_bytes(p.total));
    if p.speed > 1.0 {
        let left = clock((p.total.saturating_sub(p.done) as f64 / p.speed).ceil());
        text +=
            &format!(" · {}/s · {}", human_bytes(p.speed as u64), tr_with("update.left", &[("time", &left)]));
    }
    ui.label(theme::muted(text));
    ui.ctx().request_repaint_after(Duration::from_millis(500));
}

fn command(ui: &mut Ui, core: &mut Core, v: &View) {
    let Some(c) = v.command.as_ref().filter(|_| v.offer.is_some()) else { return };
    ui.label(theme::muted(tr("update.manual")));
    ui.horizontal(|ui| {
        if ui.small_button(tr("diag.copy")).clicked() {
            ui.copy_text(c.clone());
            core.toast(tr("common.copied"), false);
        }
        ui.add(Label::new(RichText::new(c).monospace().size(12.0)).truncate()).on_hover_text(c);
    });
}

fn details(ui: &mut Ui, core: &mut Core, v: &View) {
    theme::card(ui, tr("nav.updates"), |ui| {
        let value = |ui: &mut Ui, label: &str, value: String| {
            theme::row(ui, label, "", |ui| ui.label(value));
        };
        value(ui, tr("update.installed"), rustclipper_core::VERSION.into());
        let latest = match (&v.offer, v.phase) {
            (Some(o), _) => o.version.clone(),
            (None, Phase::UpToDate) if v.message.is_none() => rustclipper_core::VERSION.into(),
            // Sem resposta do GitHub não se sabe qual é a mais recente.
            _ => "?".into(),
        };
        value(ui, tr("update.latest"), latest);
        value(ui, tr("update.channel"), name("update.channel", &v.channel));
        value(ui, tr("update.last_check"), v.last_check.map_or(tr("update.never").into(), super::date));
        if let Some(o) = &v.offer {
            if o.size > 0 {
                value(ui, tr("update.size"), human_bytes(o.size));
            }
            if let Some(d) =
                o.published_at.as_deref().and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
            {
                value(ui, tr("update.date"), super::date(d.timestamp()));
            }
        }
        value(ui, tr("update.kind"), v.kind.label());
        value(ui, tr("update.system"), format!("{} {}", system(), std::env::consts::ARCH));
        if !v.advice.is_empty() && v.offer.as_ref().is_none_or(|o| o.note.is_none()) {
            ui.add(Label::new(theme::muted(&v.advice)).wrap().halign(Align::LEFT));
        }
        if v.offer.is_none() {
            let url = format!("{}/releases", updater::REPOSITORY_URL);
            ui.hyperlink_to(tr("about.releases"), &url).on_hover_text(url);
        }
    });
    let _ = core;
}

pub fn system() -> &'static str {
    if cfg!(windows) { "Windows" } else { "Linux" }
}

fn preferences(ui: &mut Ui, core: &mut Core, v: &View) {
    theme::card(ui, tr("update.prefs"), |ui| {
        let u = &mut core.settings.updates;
        theme::toggle_row(ui, tr("update.pref.check"), "", &mut u.enabled);
        if u.enabled {
            theme::row(ui, tr("update.pref.every"), "", |ui| {
                theme::combo(ui, "every", &mut u.check_interval_hours, &[6, 12, 24, 168], |h| match h {
                    24 => tr("update.pref.every_day").into(),
                    168 => tr("update.pref.every_week").into(),
                    h => tr_with("update.pref.every_n", &[("hours", &h.to_string())]),
                })
            });
            theme::toggle_row(ui, tr("update.pref.startup"), "", &mut u.check_on_startup);
        }
        let hint = match u.channel {
            UpdateChannel::Stable => tr("update.channel_hint"),
            UpdateChannel::Beta => tr("update.channel_beta_hint"),
        };
        theme::row(ui, tr("update.channel"), hint, |ui| {
            theme::combo(ui, "channel", &mut u.channel, UpdateChannel::ALL, |c| name("update.channel", c))
        });
        theme::toggle_row(ui, tr("update.pref.notify"), "", &mut u.notify);
        if !v.kind.supported() {
            return;
        }
        theme::toggle_row(ui, tr("update.pref.auto_download"), "", &mut u.automatic_download);
        let package = v.kind.is_package();
        let hint = tr(if package { "update.pref.auto_hint_package" } else { "update.pref.auto_hint" });
        ui.add_enabled_ui(!package, |ui| {
            theme::toggle_row(ui, tr("update.pref.auto_install"), hint, &mut u.automatic_install)
        });
        theme::toggle_row(ui, tr("update.pref.on_exit"), "", &mut u.install_on_exit);
        theme::toggle_row(ui, tr("update.pref.games"), "", &mut u.pause_during_games);
        theme::toggle_row(ui, tr("update.pref.metered"), "", &mut u.allow_metered);
        theme::row(ui, tr("update.pref.limit"), tr("update.pref.limit_hint"), |ui| {
            ui.add(DragValue::new(&mut u.download_limit_kib).range(0..=1 << 20).speed(16).suffix(" KiB/s"))
        });
    });
}

fn notes(ui: &mut Ui, core: &mut Core, v: &View) {
    let Some(o) = &v.offer else { return };
    core.want_notes(&o.version);
    theme::card(ui, &tr_with("update.notes", &[("version", &o.version)]), |ui| {
        ScrollArea::vertical().id_salt("notes").max_height(320.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            match &core.notes {
                Some((_, t)) if !t.trim().is_empty() => markdown::show(ui, t),
                Some(_) => {
                    ui.label(theme::muted(tr("update.notes_empty")));
                }
                None => {
                    ui.spinner();
                }
            }
        });
    });
}
