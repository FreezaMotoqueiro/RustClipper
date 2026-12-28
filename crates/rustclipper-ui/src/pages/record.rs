//! Captura > Gravar: controles à esquerda, prévia no centro, painel embaixo.

use super::source;
use crate::components::media::Media;
use crate::components::{clips, mixer, preview};
use crate::core::{Core, Page};
use crate::theme::{self, GAP, Icon, Tone, size};
use eframe::egui::*;
use rustclipper_core::estimate::{clock, short};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::{REPLAY_MAX_SECS, REPLAY_MIN_SECS, REPLAY_PRESETS};
use rustclipper_engine::protocol::{Command, Phase, RecordingState, Status};

const PANEL_BAR: f32 = 40.0;
const PANEL_MIN: f32 = 130.0;

/// Altura do painel inferior que cabe sem esconder os controles.
fn panel_height(wanted: f32, open: bool, room: f32) -> f32 {
    if !open {
        return PANEL_BAR;
    }
    // Em janelas baixas o painel cede antes da área de gravação.
    let max = (room - 340.0).min(room * 0.6).max(PANEL_MIN.min(room * 0.4));
    wanted.clamp(PANEL_MIN.min(max), max)
}

pub fn show(ui: &mut Ui, core: &mut Core, media: &mut Media) {
    if !ui.ctx().egui_wants_keyboard_input() && !ui.ctx().any_popup_open() && !media.busy() {
        let hit = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if hit(Key::F11) {
            preview::fullscreen(ui, core, !core.fullscreen);
        }
        if (core.fullscreen || core.enlarged) && hit(Key::Escape) {
            if core.fullscreen {
                preview::fullscreen(ui, core, false);
            } else {
                core.enlarged = false;
            }
        }
    }
    let full = ui.max_rect();
    if core.fullscreen || core.enlarged {
        let cut = full.bottom() - size::MAIN_BUTTON - 4.0;
        preview::show(ui, core, Rect::from_min_max(full.min, pos2(full.right(), cut)));
        preview::tech_bar(ui, core, Rect::from_min_max(pos2(full.left(), cut), full.max));
        return;
    }
    let i = &core.settings.interface;
    let bottom = panel_height(i.panel_height, i.panel_open, full.height());
    let split = full.bottom() - bottom - GAP;
    // Cerca de um quarto da largura, sem esmagar textos nem sobrar espaço.
    let left = (full.width() * 0.262).clamp(272.0, 330.0);
    let controls = Rect::from_min_max(full.min, pos2(full.left() + left, split));
    let view = Rect::from_min_max(pos2(controls.right() + GAP, full.top()), pos2(full.right(), split));

    ui.painter().rect(
        controls,
        theme::radius::PANEL,
        theme::PANEL,
        Stroke::new(1.0, theme::DIVIDER),
        StrokeKind::Inside,
    );
    ui.scope_builder(UiBuilder::new().max_rect(controls.shrink(1.0)), |ui| {
        // Flutuante: a barra só aparece quando falta altura e não ocupa espaço.
        ui.spacing_mut().scroll = style::ScrollStyle::floating();
        ScrollArea::vertical().id_salt("controls").auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(13, 11)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                source::pick(ui, core);
                record(ui, core);
                theme::divider(ui);
                replay(ui, core);
                theme::divider(ui);
                mixer::quick(ui, core, "system");
                mixer::quick(ui, core, "mic");
            });
        });
    });

    let bar = view.bottom() - size::TECH_BAR;
    preview::show(ui, core, Rect::from_min_max(view.min, pos2(view.right(), bar)));
    preview::tech_bar(ui, core, Rect::from_min_max(pos2(view.left(), bar), view.max));

    divider(ui, core, full, split);
    let rect = Rect::from_min_max(pos2(full.left(), full.bottom() - bottom), full.max);
    panel(ui, core, media, rect);
}

/// Faixa entre as áreas: arrastar muda a altura; duplo clique volta ao padrão.
fn divider(ui: &mut Ui, core: &mut Core, full: Rect, y: f32) {
    let rect = Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), GAP));
    let r = ui.interact(rect, Id::unique("panel-divider"), Sense::click_and_drag());
    let i = &mut core.settings.interface;
    if r.double_clicked() {
        i.panel_height = rustclipper_core::settings::Interface::default().panel_height;
        i.panel_open = true;
    } else if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
        let h = full.bottom() - p.y - GAP / 2.0;
        // Arrastar até embaixo recolhe; de volta, abre.
        i.panel_open = h > PANEL_MIN * 0.6;
        if i.panel_open {
            i.panel_height = panel_height(h, true, full.height());
        }
    }
    if r.hovered() || r.dragged() {
        let line = Rect::from_center_size(rect.center(), vec2(48.0, 3.0));
        ui.painter().rect_filled(line, 1.5, theme::BORDER_HOVER);
    }
    r.on_hover_cursor(CursorIcon::ResizeVertical);
}

fn panel(ui: &mut Ui, core: &mut Core, media: &mut Media, rect: Rect) {
    let line = Stroke::new(1.0, theme::DIVIDER);
    ui.painter().rect(rect, theme::radius::PANEL, theme::PANEL, line, StrokeKind::Inside);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), PANEL_BAR));
    let row = head.shrink2(vec2(8.0, 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let i = &mut core.settings.interface;
        for (id, icon, label) in
            [("clips", Icon::Clips, tr("clips.recent")), ("mixer", Icon::Mixer, tr("mixer.title"))]
        {
            let on = i.panel == id && i.panel_open;
            if theme::icon_tab(ui, Some(icon), label, on, size::BODY, PANEL_BAR - 2.0).clicked() {
                // Clicar na aba aberta recolhe o painel.
                (i.panel_open, i.panel) = (!on, id.into());
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let open = core.settings.interface.panel_open;
            let (icon, label) =
                if open { (Icon::Chevron, "panel.collapse") } else { (Icon::ChevronUp, "panel.expand") };
            if theme::bare_icon(ui, icon, tr(label), false).clicked() {
                core.settings.interface.panel_open = !open;
            }
            if !open {
                return;
            }
            if core.settings.interface.panel == "mixer" {
                if theme::bare_icon(ui, Icon::Settings, tr("mixer.advanced"), false).clicked() {
                    core.page = Page::Audio;
                }
                mixer::add_source(ui, core);
            } else {
                clips::see_all(ui, core);
            }
        });
    });
    if !core.settings.interface.panel_open {
        return;
    }
    ui.painter().hline(rect.x_range().shrink(1.0), head.bottom(), line);
    let body = Rect::from_min_max(head.left_bottom() + vec2(12.0, 8.0), rect.max - vec2(12.0, 8.0));
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(rect.shrink(1.0)));
        if core.settings.interface.panel == "mixer" {
            ScrollArea::vertical().id_salt("mixer").auto_shrink(false).show(ui, |ui| mixer::show(ui, core));
        } else {
            clips::recent(ui, core, media);
        }
    });
}

/// Botão principal, trocado pelos controles da gravação em andamento.
fn record(ui: &mut Ui, core: &mut Core) {
    let w = ui.available_width();
    let state = core.status.recording;
    let ready = !core.record_pending() && core.offline.is_none();
    ui.add_enabled_ui(ready, |ui| match state {
        RecordingState::Stopped => {
            let r = theme::action(
                ui,
                Tone::Primary,
                Some(Icon::Record),
                tr("home.record"),
                vec2(w, size::MAIN_BUTTON),
            );
            if hint(r, core, "toggle_recording").clicked() {
                core.record(Command::StartRecording);
            }
        }
        RecordingState::Finishing => {
            ui.horizontal(|ui| {
                ui.set_height(size::MAIN_BUTTON);
                ui.spinner();
                ui.label(tr("state.finishing"));
            });
        }
        RecordingState::Countdown(n) => {
            // A contagem em zero ainda espera a captura ficar pronta.
            let text = if n == 0 {
                tr("state.preparing").to_string()
            } else {
                format!("{} {n}", tr("state.countdown"))
            };
            ui.horizontal(|ui| {
                ui.set_height(size::MAIN_BUTTON);
                theme::dot(ui, theme::WARNING);
                ui.label(theme::bold(text, size::BODY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(tr("common.cancel")).clicked() {
                        core.record(Command::StopRecording);
                    }
                });
            });
        }
        state => {
            let paused = state == RecordingState::Paused;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let half = vec2((w - 8.0) / 2.0, size::MAIN_BUTTON);
                let (icon, key) =
                    if paused { (Icon::Play, tr("home.resume")) } else { (Icon::Pause, tr("home.pause")) };
                let r = theme::action(ui, Tone::Secondary, Some(icon), key, half);
                if hint(r, core, "toggle_pause").clicked() {
                    core.record(Command::PauseRecording(Some(!paused)));
                }
                let r = theme::action(ui, Tone::Primary, Some(Icon::Stop), tr("common.stop"), half);
                if hint(r, core, "toggle_recording").clicked() {
                    core.record(Command::StopRecording);
                }
            });
        }
    });
    if state == RecordingState::Stopped
        && let Phase::Failed(_) = core.status.phase
    {
        // O motivo e a ação de recuperar aparecem no aviso acima do conteúdo.
        ui.label(RichText::new(tr("state.error")).size(size::SMALL).color(theme::ERROR));
    }
    let shot = vec2(w, size::CONTROL + 2.0);
    let r = theme::action(ui, Tone::Secondary, Some(Icon::Camera), tr("home.screenshot"), shot);
    if hint(r, core, "screenshot").clicked() {
        core.backend.send(Command::Screenshot(Default::default()));
    }
}

/// Mostra o atalho da ação na dica do botão.
fn hint(r: Response, core: &Core, action: &str) -> Response {
    match core.hotkey(action) {
        Some(k) => r.on_hover_text(k),
        None => r,
    }
}

fn replay(ui: &mut Ui, core: &mut Core) {
    let s = core.status.clone();
    theme::line(ui, 22.0, |ui| {
        ui.label(theme::bold(tr("nav.replay"), size::SECTION));
        theme::glyph(ui, Icon::Info, 15.0, theme::MUTED).on_hover_text(tr("replay.subtitle"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut on = s.replay_enabled;
            if theme::toggle(ui, &mut on, tr("nav.replay")).changed() {
                core.backend.send(Command::SetReplay(Some(on)));
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("replay.last")).size(size::SECONDARY));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().combo_width = 150.0;
            duration(ui, &mut core.settings.replay.seconds);
        });
    });
    if !s.replay_enabled {
        return;
    }
    let (have, want) = (s.replay_available_ms / 1000, s.replay_seconds.max(1) as i64);
    let have = have.min(want);
    let (color, text) = state(&s);
    if s.phase == Phase::Capturing && !s.replay_waiting_game {
        theme::bar(ui, have as f32 / want as f32, theme::ACCENT, 4.0);
        theme::line(ui, 14.0, |ui| {
            ui.label(theme::small(tr("replay.available")));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = format!("{} / {}", clock(have as f64), clock(want as f64));
                theme::digits(ui, &text, FontId::proportional(size::SMALL), theme::TEXT2);
            });
        });
        if s.replay_limited {
            ui.add(
                Label::new(RichText::new(tr("replay.limited")).size(size::SMALL).color(theme::WARNING))
                    .wrap(),
            );
        }
    } else {
        ui.horizontal(|ui| {
            theme::dot(ui, color);
            ui.label(theme::small(text));
        });
    }
    let w = ui.available_width();
    let label = if s.saving > 0 {
        tr("replay.saving").to_string()
    } else if have > 0 {
        tr_with("replay.save_last_n", &[("time", &short(have as u32))])
    } else {
        tr("home.save_replay").to_string()
    };
    ui.add_enabled_ui(have > 0 && s.saving == 0, |ui| {
        let r = theme::action(ui, Tone::Secondary, Some(Icon::Replay), &label, vec2(w, size::CONTROL));
        if hint(r, core, "save_replay").clicked() {
            core.backend.send(Command::SaveReplay { seconds: None });
        }
    });
}

/// Durações oferecidas, mais um campo para outro valor.
pub fn duration(ui: &mut Ui, secs: &mut u32) {
    let text = short(*secs);
    theme::dropdown(ui, "replay-duration", &text, |ui| {
        for p in REPLAY_PRESETS {
            ui.selectable_value(secs, p, short(p));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(theme::small(tr("replay.custom")));
            ui.add(DragValue::new(secs).range(REPLAY_MIN_SECS..=REPLAY_MAX_SECS).suffix(" s"));
        });
    });
}

/// Cor e texto da situação do replay.
pub fn state(s: &Status) -> (Color32, &'static str) {
    match (&s.phase, s.replay_enabled) {
        (Phase::Failed(_), true) => (theme::ERROR, tr("state.error")),
        (_, false) => (theme::MUTED, tr("common.off")),
        (_, true) if s.replay_waiting_game => (theme::WARNING, tr("state.waiting_game")),
        (Phase::AwaitingPermission, _) => (theme::WARNING, tr("phase.permission")),
        (Phase::Capturing, _) => (theme::SUCCESS, tr("state.replay")),
        _ => (theme::WARNING, tr("phase.starting")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_panel_always_leaves_room_for_recording() {
        // Alturas do conteúdo de janelas de 560 a 2160 pontos.
        for room in [450.0, 490.0, 610.0, 670.0, 970.0, 2050.0] {
            for wanted in [0.0, 190.0, 700.0, 5000.0] {
                let h = panel_height(wanted, true, room);
                assert!(h >= PANEL_MIN && room - h >= 255.0, "{room} {wanted} {h}");
            }
            assert_eq!(panel_height(300.0, false, room), PANEL_BAR);
        }
        assert_eq!(panel_height(190.0, true, 670.0), 190.0);
    }
}
