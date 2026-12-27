use super::capture::{RESOLUTIONS, resolution_name};
use crate::core::{Core, name};
use crate::theme;
use eframe::egui::*;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::naming::DESKTOP;
use rustclipper_core::settings::*;
use rustclipper_platform::games::{Process, Scanner};

#[derive(Default)]
pub struct Games {
    selected: Option<String>,
    new_name: String,
    processes: Option<Vec<Process>>,
    listed: (u64, Vec<(String, usize)>),
}

impl Games {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        theme::header(ui, tr("nav.games"), tr("games.subtitle"));
        theme::card(ui, tr("games.running"), |ui| match core.status.game.clone() {
            Some(g) => {
                ui.horizontal(|ui| {
                    theme::dot(ui, theme::SUCCESS);
                    ui.label(theme::bold(&g.name, 15.0));
                    ui.label(theme::muted(format!("{} · {}", g.executable, g.evidence)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(tr("games.edit")).clicked() {
                            self.selected = Some(g.name.clone());
                        }
                    });
                });
            }
            None => {
                let text = if core.settings.detect_games { tr("games.none") } else { tr("games.disabled") };
                ui.label(theme::muted(text));
            }
        });
        if self.listed.0 != core.library_revision {
            self.listed = (core.library_revision, core.library.games().unwrap_or_default());
        }
        let mut names: Vec<(String, usize)> =
            self.listed.1.iter().filter(|(n, _)| n != DESKTOP).cloned().collect();
        for g in &core.settings.games {
            if !names.iter().any(|(n, _)| *n == g.name) {
                names.push((g.name.clone(), 0));
            }
        }
        if let Some(g) = &core.status.game
            && !names.iter().any(|(n, _)| *n == g.name)
        {
            names.push((g.name.clone(), 0));
        }
        theme::card(ui, tr("games.known"), |ui| {
            if names.is_empty() {
                theme::empty(ui, tr("games.empty"), tr("games.empty_hint"));
            }
            for (n, count) in &names {
                let ignored = core.settings.games.iter().any(|g| g.name == *n && g.ignored);
                let custom = core.settings.games.iter().any(|g| g.name == *n);
                ui.horizontal(|ui| {
                    let text = if ignored { theme::muted(n) } else { RichText::new(n) };
                    let open = self.selected.as_deref() == Some(n);
                    if ui.selectable_label(open, text).clicked() {
                        self.selected = if open { None } else { Some(n.clone()) };
                    }
                    ui.label(theme::muted(tr_with("games.files", &[("n", &count.to_string())])));
                    if ignored {
                        theme::pill(ui, tr("games.ignored"), theme::MUTED);
                    } else if custom {
                        theme::pill(ui, tr("games.custom"), theme::ACCENT_HOVER);
                    }
                });
                if self.selected.as_deref() == Some(n) {
                    self.profile(ui, core, n);
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.new_name).hint_text(tr("games.name")).desired_width(240.0),
                );
                let name = self.new_name.trim().to_string();
                if ui.add_enabled(!name.is_empty(), Button::new(tr("games.add"))).clicked() {
                    if !core.settings.games.iter().any(|g| g.name == name) {
                        core.settings.games.push(GameProfile { name: name.clone(), ..Default::default() });
                    }
                    self.selected = Some(name);
                    self.new_name.clear();
                }
            });
        });
    }

    fn profile(&mut self, ui: &mut Ui, core: &mut Core, game: &str) {
        let index = core.settings.games.iter().position(|g| g.name == game);
        let mut g = match index {
            Some(i) => core.settings.games[i].clone(),
            None => GameProfile { name: game.into(), ..Default::default() },
        };
        let before = g.clone();
        let running = core.status.game.as_ref().filter(|r| r.name == game);
        if let Some(r) = running {
            g.steam_app_id = g.steam_app_id.or(r.steam_app_id);
        }
        let mut remove = false;
        Frame::new().fill(theme::BG2).corner_radius(8.0).inner_margin(14.0).show(ui, |ui| {
            theme::toggle_row(ui, tr("games.ignore"), tr("games.ignore_hint"), &mut g.ignored);
            theme::toggle_row(ui, tr("games.auto_replay"), tr("games.auto_replay_hint"), &mut g.auto_replay);
            self.executables(ui, &mut g);
            theme::row(ui, tr("video.resolution"), "", |ui| {
                theme::combo(ui, "g-res", &mut g.resolution, &RESOLUTIONS.map(|r| r.1), |r| match r {
                    None => tr("games.inherit").into(),
                    r => resolution_name(r),
                })
            });
            let fps: Vec<_> = std::iter::once(None).chain(FPS_PRESETS.map(Some)).collect();
            inherit(ui, "FPS", &mut g.fps, &fps, |f| f.to_string());
            let codecs: Vec<_> =
                std::iter::once(None).chain(VideoCodec::ALL.iter().copied().map(Some)).collect();
            inherit(ui, tr("video.codec"), &mut g.codec, &codecs, |c| c.label().into());
            let q: Vec<_> = std::iter::once(None)
                .chain([Quality::Economy, Quality::Balanced, Quality::High, Quality::Ultra].map(Some))
                .collect();
            inherit(ui, tr("capture.quality"), &mut g.quality, &q, |c| name("quality", c));
            let secs: Vec<_> = std::iter::once(None).chain(REPLAY_PRESETS.map(Some)).collect();
            inherit(ui, tr("replay.duration"), &mut g.replay_secs, &secs, |s| format!("{s} s"));
            inherit(ui, tr("audio.mic"), &mut g.microphone, &[None, Some(true), Some(false)], |on| {
                tr(if *on { "common.on" } else { "common.off" }).into()
            });
            if !core.is_wayland() {
                let ids: Vec<_> =
                    std::iter::once(None).chain(core.monitors.iter().map(|m| Some(m.id.clone()))).collect();
                let monitors = &core.monitors;
                inherit(ui, tr("source.monitor"), &mut g.monitor, &ids, |id| {
                    monitors.iter().find(|m| m.id == *id).map_or(id.clone(), |m| m.label())
                });
            }
            let folder = g.folder.as_ref().map_or(tr("games.inherit").into(), |f| f.display().to_string());
            theme::row(ui, tr("storage.folder"), &folder, |ui| {
                if ui.button(tr("common.change")).clicked()
                    && let Some(d) = rfd::FileDialog::new().pick_folder()
                {
                    g.folder = Some(d);
                }
                if g.folder.is_some() && ui.button(tr("common.default")).clicked() {
                    g.folder = None;
                }
            });
            if index.is_some() && ui.button(tr("games.reset")).clicked() {
                remove = true;
            }
        });
        match index {
            Some(i) if remove => {
                core.settings.games.remove(i);
            }
            Some(i) => core.settings.games[i] = g,
            None if g != before => core.settings.games.push(g),
            None => {}
        }
    }

    fn executables(&mut self, ui: &mut Ui, g: &mut GameProfile) {
        theme::row(ui, tr("games.executables"), tr("games.executables_hint"), |ui| {
            ui.menu_button(tr("games.pick_process"), |ui| {
                // A lista é lida uma vez, quando o menu abre.
                let list = self.processes.get_or_insert_with(|| {
                    let mut v = Scanner::default().scan();
                    v.sort_by_key(|a| a.executable.to_lowercase());
                    v.dedup_by(|a, b| a.executable == b.executable);
                    v
                });
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for p in list.iter() {
                        if ui.button(&p.executable).on_hover_text(p.path.display().to_string()).clicked() {
                            if !g.executables.contains(&p.executable) {
                                g.executables.push(p.executable.clone());
                            }
                            ui.close();
                        }
                    }
                });
            });
        });
        if !ui.ctx().any_popup_open() {
            self.processes = None;
        }
        let mut drop = None;
        for (i, e) in g.executables.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(theme::muted(e));
                if theme::icon_button(ui, theme::Icon::Close, tr("hotkey.clear"), 30.0).clicked() {
                    drop = Some(i);
                }
            });
        }
        if let Some(i) = drop {
            g.executables.remove(i);
        }
    }
}

fn inherit<T: PartialEq + Clone>(
    ui: &mut Ui,
    label: &str,
    v: &mut Option<T>,
    options: &[Option<T>],
    name: impl Fn(&T) -> String,
) {
    theme::row(ui, label, "", |ui| {
        theme::combo(ui, label, v, options, |o| o.as_ref().map_or(tr("games.inherit").into(), &name))
    });
}
