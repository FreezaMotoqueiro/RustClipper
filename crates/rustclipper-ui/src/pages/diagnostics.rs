use crate::core::{Core, Page};
use crate::theme;
use eframe::egui::*;
use rustclipper_core::estimate::human_bytes;
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_engine::protocol::Command;
use rustclipper_engine::updater::Request;
use rustclipper_platform::hotkeys::{self, Service, Slot};
use std::fmt::Write;

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("nav.diagnostics"), tr("diag.subtitle"));
    recovery(ui, core);
    theme::card(ui, tr("diag.system"), |ui| {
        let missing = rustclipper_media::gstutil::missing_components();
        line(ui, true, tr("diag.session"), &core.status.session);
        line(ui, true, "GStreamer", &rustclipper_media::gstutil::version());
        let text = if missing.is_empty() { tr("diag.complete").to_string() } else { missing.join(", ") };
        line(ui, missing.is_empty(), tr("diag.components"), &text);
        line(ui, core.offline.is_none(), tr("diag.engine"), core.offline.as_deref().unwrap_or("OK"));
    });
    theme::card(ui, tr("diag.encoders"), |ui| {
        if core.encoders.is_empty() {
            ui.spinner();
        }
        for e in &core.encoders {
            let detail = match &e.error {
                None => e.description.clone(),
                Some(x) => x.lines().next().unwrap_or_default().to_string(),
            };
            let title = format!("{} · {} · {}", e.codec.label(), e.family.label(), e.id);
            line(ui, e.usable(), &title, &detail);
        }
    });
    theme::card(ui, tr("settings.hotkeys"), |ui| {
        let r = &core.status.hotkeys;
        let state = tr_dyn(r.service.key());
        let ok = matches!(r.service, Service::Active | Service::Stopped);
        line(ui, ok, r.backend.label(), &state);
        if let Some(e) = &r.last_error {
            let n = r.recovered.to_string();
            line(
                ui,
                ok,
                tr("hotkey.last_error"),
                &format!("{e} ({})", tr_with("hotkey.recovered", &[("n", &n)])),
            );
        }
        for (a, s) in r.shortcuts.iter().filter(|(_, s)| s.slot != Slot::Off) {
            let key = if s.assigned.is_empty() { &s.requested } else { &s.assigned };
            // Cada etapa separada: registro, tecla recebida e ação concluída.
            let mut text = format!("{key} · {}", crate::hotkey_field::describe(s));
            let _ = write!(text, " · {}", tr_with("hotkey.received", &[("n", &s.received.to_string())]));
            let last = core.status.hotkey_outcomes.get(a);
            if let Some(o) = last {
                let result = match o.ok {
                    None => tr("hotkey.outcome_running"),
                    Some(true) => tr("hotkey.outcome_ok"),
                    Some(false) => tr("hotkey.outcome_failed"),
                };
                let _ = write!(text, " · {result} {}", o.text);
            }
            let fine = s.slot.works() && last.is_none_or(|o| o.ok != Some(false));
            line(ui, fine, &tr_dyn(&format!("action.{a}")), &text);
        }
        if ui.button(tr("diag.copy")).clicked() {
            ui.copy_text(hotkeys::describe_report(&core.status.hotkeys));
            core.toast(tr("common.copied"), false);
        }
    });
    theme::card(ui, tr("diag.report"), |ui| {
        ui.label(theme::muted(tr("diag.report_hint")));
        let id = Id::unique("hide-private");
        let mut hide = ui.data(|d| d.get_temp(id).unwrap_or(true));
        theme::toggle_row(ui, tr("diag.hide"), tr("diag.hide_hint"), &mut hide);
        ui.data_mut(|d| d.insert_temp(id, hide));
        ui.horizontal(|ui| {
            if theme::primary(ui, tr("diag.export")).clicked()
                && let Some(p) =
                    rfd::FileDialog::new().set_file_name("rustclipper-diagnostico.txt").save_file()
            {
                let r = std::fs::write(&p, report(core, hide)).map_err(Into::into);
                if r.is_ok() {
                    core.toast(tr("diag.exported"), false);
                }
                core.report(r);
            }
            if ui.button(tr("diag.copy")).clicked() {
                ui.copy_text(report(core, hide));
                core.toast(tr("common.copied"), false);
            }
            if ui.button(tr("diag.logs")).clicked() {
                let p = core.dirs.logs();
                core.open_path(&p);
            }
        });
    });
}

fn line(ui: &mut Ui, ok: bool, title: &str, detail: &str) {
    ui.horizontal(|ui| {
        theme::dot(ui, if ok { theme::SUCCESS } else { theme::WARNING });
        ui.label(title);
        ui.add(Label::new(theme::muted(detail)).truncate()).on_hover_text(detail);
    });
}

fn recovery(ui: &mut Ui, core: &mut Core) {
    if core.interrupted.is_empty() {
        return;
    }
    theme::card(ui, tr("recover.title"), |ui| {
        ui.label(theme::muted(tr("recover.hint")));
        let mut sent = None;
        for i in &core.interrupted {
            ui.horizontal(|ui| {
                let name = i.path.file_name().unwrap_or_default().to_string_lossy();
                ui.label(format!("{name} ({}, {})", i.game, human_bytes(i.bytes)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary(ui, tr("recover.recover")).clicked() {
                        sent = Some(Command::Recover(i.id.clone()));
                    }
                    let armed = Id::unique(("discard", &i.id));
                    let sure = ui.data(|d| d.get_temp(armed).unwrap_or(false));
                    if ui.button(tr(if sure { "recover.confirm" } else { "recover.discard" })).clicked() {
                        if sure {
                            sent = Some(Command::Discard(i.id.clone()));
                        }
                        ui.data_mut(|d| d.insert_temp(armed, !sure));
                    }
                });
            });
        }
        if let Some(c) = sent {
            core.backend.send(c);
            core.backend.send(Command::Interrupted);
        }
    });
}

/// Troca a pasta pessoal e o nome do usuário por marcadores.
fn redact(text: &str) -> String {
    let mut out = text.to_string();
    if let Some(home) = std::env::home_dir() {
        let h = home.to_string_lossy();
        if h.len() > 1 {
            out = out.replace(&*h, "<home>");
        }
        if let Some(user) = home.file_name().map(|u| u.to_string_lossy().into_owned())
            && user.len() > 2
        {
            out = out.replace(&user, "<user>");
        }
    }
    out
}

fn report(core: &Core, hide: bool) -> String {
    let mut s = format!("RustClipper {} ({})\n", rustclipper_core::VERSION, rustclipper_core::commit());
    let mut status = core.status.clone();
    let mut settings = core.settings.clone();
    if hide {
        status.game = None;
        // O resultado de uma ação pode citar o nome de um arquivo.
        status.hotkey_outcomes.values_mut().for_each(|o| o.text.clear());
        status.events.clear();
        for o in &mut status.outputs {
            // O título da janela capturada pode revelar conteúdo.
            if settings.capture.mode == rustclipper_core::settings::SourceMode::Window {
                o.label = "<window>".into();
            }
        }
        settings.games.clear();
        settings.audio.apps.clear();
        settings.audio.app_mix.clear();
        settings.audio.names.clear();
        settings.audio.order.clear();
        settings.interface.gallery_game = None;
    }
    let _ = writeln!(s, "{} / {}\n", std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(s, "GStreamer: {}", rustclipper_media::gstutil::version());
    let _ = writeln!(s, "Missing: {:?}\n\n[encoders]", rustclipper_media::gstutil::missing_components());
    for e in &core.encoders {
        let _ = writeln!(s, "{} {} {}", e.id, e.codec.label(), e.error.as_deref().unwrap_or("ok"));
    }
    let _ = writeln!(s, "\n[monitors]");
    for m in &core.monitors {
        let _ = writeln!(
            s,
            "{} {}x{} {:.2} Hz scale {} hdr {:?}",
            m.id, m.width, m.height, m.refresh_hz, m.scale, m.hdr
        );
    }
    let json = |v: serde_json::Result<String>| v.unwrap_or_else(|e| e.to_string());
    let _ = writeln!(s, "\n[status]\n{}", json(serde_json::to_string_pretty(&status)));
    let _ = writeln!(s, "\n[settings]\n{}", json(serde_json::to_string_pretty(&settings)));
    if !hide {
        // Os logs citam nomes de arquivos e jogos, por isso só entram completos.
        let log = std::fs::read_to_string(core.dirs.logs().join("captura.log")).unwrap_or_default();
        let tail: Vec<&str> = log.lines().rev().take(200).collect();
        let _ = writeln!(s, "\n[log]");
        for l in tail.iter().rev() {
            let _ = writeln!(s, "{l}");
        }
    }
    if hide { redact(&s) } else { s }
}

pub fn about(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("nav.about"), "");
    theme::card(ui, "", |ui| {
        ui.horizontal(|ui| {
            let logo = core.logo(ui.ctx());
            ui.add(Image::new((logo, vec2(64.0, 64.0))));
            ui.vertical(|ui| {
                ui.label(theme::bold(rustclipper_core::APP_NAME, theme::size::TITLE));
                ui.label(theme::muted(tr_with("about.version", &[("version", rustclipper_core::VERSION)])));
                let build = [
                    ("commit", rustclipper_core::commit()),
                    ("arch", &format!("{} {}", super::updates::system(), std::env::consts::ARCH)),
                ];
                ui.label(theme::muted(tr_with("about.build", &build)));
            });
        });
        ui.add_space(8.0);
        ui.label(tr("about.text"));
        ui.add(Label::new(theme::muted(tr("about.privacy"))).wrap().halign(Align::LEFT));
        let repo = rustclipper_engine::updater::REPOSITORY_URL;
        ui.horizontal(|ui| {
            ui.hyperlink_to(tr("about.source"), repo).on_hover_text(repo);
            let log = format!("{repo}/blob/main/CHANGELOG.md");
            ui.hyperlink_to(tr("about.changelog"), &log).on_hover_text(log);
        });
    });
    theme::card(ui, tr("nav.updates"), |ui| {
        let v = &core.status.updates;
        let (text, color) = super::updates::state(v);
        ui.horizontal(|ui| {
            theme::dot(ui, color);
            ui.label(text);
            let channel = crate::core::name("update.channel", &v.channel);
            ui.label(theme::muted(format!("{}: {channel}", tr("update.channel"))));
        });
        ui.horizontal(|ui| {
            let idle = !v.phase.busy() && !v.phase.waiting();
            if ui.add_enabled(idle, Button::new(tr("update.check"))).clicked() {
                core.backend.send(Command::Update(Request::Check));
            }
            if ui.button(tr("nav.updates")).clicked() {
                core.page = Page::Updates;
            }
        });
    });
    theme::card(ui, tr("about.licenses"), |ui| {
        ui.label(theme::muted(tr("about.licenses_text")));
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn personal_paths_are_hidden() {
        let Some(home) = std::env::home_dir() else { return };
        let out = super::redact(&format!("{}/Videos/x.mp4", home.display()));
        assert!(!out.contains(&*home.to_string_lossy()), "{out}");
    }
}
