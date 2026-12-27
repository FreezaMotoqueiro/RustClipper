use super::{date, paint_fit, two};
use crate::core::{Core, Page};
use crate::theme;
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_engine::protocol::{Command, Phase, RecordingState};
use rustclipper_library::{Item, Query};

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("nav.home"), "");
    two(ui, core, replay_card, recording_card);
    capture_card(ui, core);
    recent(ui, core);
}

fn replay_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("nav.replay"), |ui| {
        let s = core.status.clone();
        ui.horizontal(|ui| {
            let (color, text) = state(&s);
            theme::dot(ui, color);
            ui.label(text);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut on = s.replay_enabled;
                if theme::toggle(ui, &mut on, tr("nav.replay")).changed() {
                    core.backend.send(Command::SetReplay(Some(on)));
                }
            });
        });
        let have = s.replay_available_ms as f64 / 1000.0;
        let want = s.replay_seconds.max(1) as f64;
        let filled = have.min(want);
        ui.label(theme::bold(format!("{} / {}", clock(filled), clock(want)), 22.0));
        theme::bar(ui, (filled / want) as f32, theme::ACCENT, 6.0);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let ready = s.replay_enabled && s.replay_available_ms > 0;
            if ui.add_enabled_ui(ready, |ui| theme::primary(ui, tr("home.save_replay"))).inner.clicked() {
                core.backend.send(Command::SaveReplay { seconds: None });
            }
            if s.saving > 0 {
                ui.spinner();
            }
            if let Some(k) = core.hotkey("save_replay") {
                theme::keys(ui, &k);
            }
        });
    });
}

/// Cor e texto do estado do replay.
pub fn state(s: &rustclipper_engine::protocol::Status) -> (Color32, &'static str) {
    match (&s.phase, s.replay_enabled) {
        (Phase::Failed(_), true) => (theme::RECORDING, tr("state.error")),
        (_, false) => (theme::MUTED, tr("common.off")),
        (_, true) if s.replay_waiting_game => (theme::WARNING, tr("state.waiting_game")),
        (Phase::AwaitingPermission, _) => (theme::WARNING, tr("phase.permission")),
        (Phase::Capturing, _) => (theme::SUCCESS, tr("state.replay")),
        _ => (theme::WARNING, tr("phase.starting")),
    }
}

fn recording_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("home.recording"), |ui| {
        let s = core.status.clone();
        let (color, text) = match s.recording {
            RecordingState::Stopped => (theme::MUTED, tr("state.stopped")),
            RecordingState::Countdown(_) => (theme::WARNING, tr("state.countdown")),
            RecordingState::Recording => (theme::RECORDING, tr("state.recording")),
            RecordingState::Paused => (theme::WARNING, tr("state.paused")),
            RecordingState::Finishing => (theme::MUTED, tr("state.finishing")),
        };
        ui.horizontal(|ui| {
            theme::dot(ui, color);
            ui.label(text);
        });
        let time = match s.recording {
            RecordingState::Countdown(n) => n.to_string(),
            RecordingState::Stopped => "00:00".into(),
            _ => format!("{}   {}", clock(s.recorded_ms as f64 / 1000.0), human_bytes(s.recorded_bytes)),
        };
        ui.label(theme::bold(time, 22.0));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            match s.recording {
                RecordingState::Stopped => {
                    if theme::primary(ui, tr("home.record")).clicked() {
                        core.backend.send(Command::StartRecording);
                    }
                }
                RecordingState::Finishing => {
                    ui.spinner();
                }
                state => {
                    if theme::primary(ui, tr("home.stop")).clicked() {
                        core.backend.send(Command::StopRecording);
                    }
                    let paused = state == RecordingState::Paused;
                    if state != RecordingState::Countdown(0)
                        && !matches!(state, RecordingState::Countdown(_))
                        && ui.button(tr(if paused { "home.resume" } else { "home.pause" })).clicked()
                    {
                        core.backend.send(Command::PauseRecording(Some(!paused)));
                    }
                }
            }
            if let Some(k) = core.hotkey("toggle_recording") {
                theme::keys(ui, &k);
            }
        });
    });
}

fn capture_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, "", |ui| {
        let (w, h) = core.output_size();
        let s = &core.status;
        let source = s.outputs.first().map(|o| o.label.clone()).unwrap_or_else(|| {
            if core.is_wayland() {
                tr("home.system_choice").into()
            } else {
                core.selected_monitors().first().map_or("—".into(), |m| m.label())
            }
        });
        let codec = s.outputs.first().map_or(core.settings.video.codec.label().to_string(), |o| {
            format!("{} ({})", o.codec, o.encoder_family)
        });
        let game = s.game.as_ref().map_or(tr("home.no_game").to_string(), |g| g.name.clone());
        theme::stats(
            ui,
            170.0,
            &[
                (tr("home.source"), source),
                (tr("home.game"), game),
                (tr("video.codec"), codec),
                (tr("video.resolution"), format!("{w} × {h}")),
                ("FPS", core.settings.video.fps.to_string()),
                (tr("home.free"), human_bytes(s.free_space)),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("home.screenshot")).clicked() {
                core.backend.send(Command::Screenshot);
            }
            if ui.button(tr("home.gallery")).clicked() {
                core.page = Page::Gallery;
            }
            if ui.button(tr("home.folder")).clicked() {
                let root = core.library_root();
                let r = std::fs::create_dir_all(&root).map_err(Into::into);
                core.report(r);
                core.open_path(&root);
            }
            let mic = core.status.microphone;
            if ui.button(tr(if mic { "tray.mic_off" } else { "tray.mic_on" })).clicked() {
                core.backend.send(Command::SetMicrophone(Some(!mic)));
            }
            if let Some(k) = core.hotkey("screenshot") {
                ui.add_space(8.0);
                ui.label(theme::muted(tr("home.screenshot")));
                theme::keys(ui, &k);
            }
        });
    });
}

fn recent(ui: &mut Ui, core: &mut Core) {
    let cached = Id::unique("recent");
    let rev = core.library_revision;
    let items: Vec<Item> = match ui.data(|d| d.get_temp::<(u64, Vec<Item>)>(cached)) {
        Some((r, v)) if r == rev => v,
        _ => {
            let v = core.library.list(&Query::default(), 0, 6).unwrap_or_default();
            ui.data_mut(|d| d.insert_temp(cached, (rev, v.clone())));
            v
        }
    };
    theme::card(ui, tr("home.recent"), |ui| {
        if items.is_empty() {
            let hint = match core.hotkey("save_replay") {
                Some(k) => tr_with("home.empty_hint", &[("key", &k)]),
                None => tr("gallery.empty_hint").into(),
            };
            theme::empty(ui, tr("gallery.empty"), &hint);
            return;
        }
        let gap = 12.0;
        let cols = ((ui.available_width() + gap) / 212.0).floor().clamp(2.0, 6.0);
        let w = (ui.available_width() - gap * (cols - 1.0)) / cols;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in items.iter().take(cols as usize) {
                if tile(ui, core, item, w).clicked() {
                    core.open = Some(item.clone());
                    core.page = Page::Player;
                }
            }
        });
    });
}

/// Miniatura com duração, nome e data; usada também na galeria.
pub fn tile(ui: &mut Ui, core: &mut Core, item: &Item, w: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(w, tile_height(w)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, item.file_name()));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let img = Rect::from_min_size(rect.min, vec2(w, w * 9.0 / 16.0));
    let p = ui.painter();
    p.rect_filled(img, 6.0, Color32::BLACK);
    match core.thumbs.get(item) {
        Some(t) => {
            paint_fit(ui, img, &t, true);
        }
        None => {
            let at = Rect::from_center_size(img.center(), Vec2::splat(26.0));
            theme::icon(p, at, theme::Icon::Capture, theme::BORDER);
        }
    }
    let line = if r.hovered() || r.has_focus() { theme::ACCENT } else { theme::BORDER };
    p.rect_stroke(img, 6.0, Stroke::new(1.0, line), StrokeKind::Inside);
    if item.duration > 0 {
        badge(
            p,
            img.right_bottom() - vec2(6.0, 6.0),
            Align2::RIGHT_BOTTOM,
            &clock(item.duration as f64 / 1e9),
            theme::TEXT,
        );
    }
    let mut corner = img.left_top() + vec2(6.0, 6.0);
    if item.favorite {
        badge(p, corner, Align2::LEFT_TOP, "★", theme::WARNING);
        corner.x += 26.0;
    }
    if item.protected {
        let r = Rect::from_min_size(corner, vec2(20.0, 18.0));
        p.rect_filled(r, 4.0, Color32::from_black_alpha(190));
        theme::icon(
            p,
            Rect::from_center_size(r.center(), Vec2::splat(12.0)),
            theme::Icon::Lock,
            theme::WARNING,
        );
    }
    let text = |y: f32, s: String, size: f32, color: Color32| {
        let g = WidgetText::from(RichText::new(s).size(size).color(color)).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            w - 4.0,
            TextStyle::Body,
        );
        p.galley(pos2(rect.left() + 2.0, y), g, color);
    };
    text(img.bottom() + 6.0, item.file_name(), 12.5, theme::TEXT);
    let info = format!("{} · {}", item.game, date(item.created));
    text(img.bottom() + 23.0, info, 11.0, theme::MUTED);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn tile_height(w: f32) -> f32 {
    w * 9.0 / 16.0 + 42.0
}

fn badge(p: &Painter, at: Pos2, anchor: Align2, text: &str, color: Color32) {
    let g = p.layout_no_wrap(text.into(), FontId::proportional(11.0), color);
    let r = anchor.anchor_size(at, g.size() + vec2(10.0, 4.0));
    p.rect_filled(r, 4.0, Color32::from_black_alpha(190));
    p.galley(r.min + vec2(5.0, 2.0), g, color);
}
