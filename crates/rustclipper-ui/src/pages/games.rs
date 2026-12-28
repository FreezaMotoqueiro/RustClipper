use super::date;
use super::video::{RESOLUTIONS, resolution_name};
use crate::components::mixer::gain_text;
use crate::core::{Core, name};
use crate::theme::{self, Icon, size};
use eframe::egui::{Rect, *};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::level::{GAIN_MAX_DB, GAIN_MIN_DB, gain_from_db, gain_to_db};
use rustclipper_core::naming::DESKTOP;
use rustclipper_core::settings::*;
use rustclipper_library::{Item, Query};
use rustclipper_platform::games::{Process, Scanner};

/// Um jogo da lista, com o arquivo mais recente dele.
#[derive(Clone, Default)]
struct Known {
    name: String,
    files: usize,
    last: Option<Item>,
}

#[derive(Default)]
pub struct Games {
    selected: Option<String>,
    new_name: String,
    processes: Option<Vec<Process>>,
    listed: (u64, Vec<Known>),
}

impl Games {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        theme::header(ui, tr("nav.games"), tr("games.subtitle"));
        theme::card(ui, tr("games.running"), |ui| match core.status.game.clone() {
            Some(g) => {
                ui.horizontal(|ui| {
                    theme::dot(ui, theme::SUCCESS);
                    ui.label(theme::bold(&g.name, size::SECTION));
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
            let of = |(name, files): (String, usize)| {
                let q = Query { game: Some(name.clone()), ..Default::default() };
                let last = core.library.list(&q, 0, 1).ok().and_then(|v| v.into_iter().next());
                Known { name, files, last }
            };
            let all = core.library.games().unwrap_or_default().into_iter().map(of).collect();
            self.listed = (core.library_revision, all);
        }
        let mut names: Vec<Known> = self.listed.1.iter().filter(|k| k.name != DESKTOP).cloned().collect();
        for g in &core.settings.games {
            if !names.iter().any(|k| k.name == g.name) {
                names.push(Known { name: g.name.clone(), ..Default::default() });
            }
        }
        if let Some(g) = &core.status.game
            && !names.iter().any(|k| k.name == g.name)
        {
            names.push(Known { name: g.name.clone(), ..Default::default() });
        }
        theme::card(ui, tr("games.known"), |ui| {
            if names.is_empty() {
                theme::empty(ui, tr("games.empty"), tr("games.empty_hint"));
            }
            for k in &names {
                let open = self.selected.as_deref() == Some(&k.name);
                if entry(ui, core, k, open).clicked() {
                    self.selected = (!open).then(|| k.name.clone());
                }
                if self.selected.as_deref() == Some(&k.name) {
                    self.profile(ui, core, &k.name);
                }
                theme::divider(ui);
            }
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
        Frame::new().fill(theme::PANEL2).corner_radius(theme::radius::PANEL).inner_margin(14.0).show(
            ui,
            |ui| {
                theme::toggle_row(ui, tr("games.ignore"), tr("games.ignore_hint"), &mut g.ignored);
                theme::toggle_row(
                    ui,
                    tr("games.auto_replay"),
                    tr("games.auto_replay_hint"),
                    &mut g.auto_replay,
                );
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
                for (label, v) in [
                    (tr("games.system_gain"), &mut g.system_volume),
                    (tr("games.mic_gain"), &mut g.microphone_volume),
                ] {
                    own_gain(ui, label, v);
                }
                if !core.is_wayland() {
                    let ids: Vec<_> = std::iter::once(None)
                        .chain(core.monitors.iter().map(|m| Some(m.id.clone())))
                        .collect();
                    let monitors = &core.monitors;
                    inherit(ui, tr("source.monitor"), &mut g.monitor, &ids, |id| {
                        monitors.iter().find(|m| m.id == *id).map_or(id.clone(), |m| m.label())
                    });
                }
                let folder =
                    g.folder.as_ref().map_or(tr("games.inherit").into(), |f| f.display().to_string());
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
            },
        );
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
                if theme::icon_button(ui, Icon::Close, tr("hotkey.clear"), 30.0).clicked() {
                    drop = Some(i);
                }
            });
        }
        if let Some(i) = drop {
            g.executables.remove(i);
        }
    }
}

/// Linha de um jogo: imagem do último arquivo, nome, atividade e situação.
fn entry(ui: &mut Ui, core: &mut Core, k: &Known, open: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, &k.name));
    let profile = core.settings.games.iter().find(|g| g.name == k.name);
    let (ignored, custom) = (profile.is_some_and(|g| g.ignored), profile.is_some());
    let running = core.status.game.as_ref().is_some_and(|g| g.name == k.name);
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, theme::radius::BUTTON, theme::HOVER);
    }
    let img = Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(75.0, 42.0));
    ui.painter().rect_filled(img, theme::radius::THUMB, theme::PANEL2);
    match k.last.as_ref().and_then(|i| core.thumbs.get(i)) {
        Some(t) => {
            super::paint_fit(ui, img, &t, true);
        }
        None => {
            let at = Rect::from_center_size(img.center(), Vec2::splat(20.0));
            theme::icon(ui.painter(), at, Icon::Games, theme::MUTED);
        }
    }
    let inner = Rect::from_min_max(pos2(img.right() + 12.0, rect.top()), rect.max - vec2(8.0, 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)), |ui| {
        theme::glyph(ui, if open { Icon::ChevronUp } else { Icon::Chevron }, 14.0, theme::TEXT2);
        ui.add_space(6.0);
        if ignored {
            theme::pill(ui, tr("games.ignored"), theme::TEXT2);
        } else if custom {
            theme::pill(ui, tr("games.custom"), theme::ACCENT_HOVER);
        }
        if running {
            theme::pill(ui, tr("games.running"), theme::SUCCESS);
        }
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(7.0);
            let color = if ignored { theme::MUTED } else { theme::TEXT };
            ui.add(Label::new(theme::bold(&k.name, size::BODY).color(color)).truncate().selectable(false));
            let mut info = tr_with("games.files", &[("n", &k.files.to_string())]);
            if let Some(i) = &k.last {
                info += &format!(" · {}", tr_with("games.last", &[("date", &date(i.created))]));
            }
            ui.add(Label::new(theme::small(info)).truncate().selectable(false));
        });
    });
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Ganho só deste jogo, ou o geral do mixer.
fn own_gain(ui: &mut Ui, label: &str, v: &mut Option<f64>) {
    theme::row(ui, label, "", |ui| {
        let mut on = v.is_some();
        if theme::toggle(ui, &mut on, label).changed() {
            *v = on.then_some(1.0);
        }
        match v {
            Some(gain) => {
                let mut db = gain_to_db(*gain);
                let field = DragValue::new(&mut db).range(GAIN_MIN_DB..=GAIN_MAX_DB).speed(0.1);
                if ui.add(field.custom_formatter(|v, _| gain_text(v as f32))).changed() {
                    *gain = gain_from_db(db);
                }
            }
            None => {
                ui.label(theme::muted(tr("games.inherit")));
            }
        }
    });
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
