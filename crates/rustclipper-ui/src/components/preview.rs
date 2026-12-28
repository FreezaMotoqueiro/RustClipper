//! Área de prévia e barra técnica. A captura não depende de nenhuma das duas.

use crate::core::{Core, Page, decimal, name};
use crate::pages::paint_fit;
use crate::theme::{self, Icon, Tone, size};
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::{PreviewQuality, SourceMode};
use rustclipper_engine::protocol::{Command, Phase, RecordingState, Status};
use rustclipper_media::preview::Want;
use std::time::Duration;

/// Tamanho pedido ao motor: o da área, em pixels, dentro do limite escolhido.
/// Em degraus, para arrastar a janela não recriar a prévia a cada quadro.
fn want(quality: PreviewQuality, area: Vec2, scale: f32) -> Option<Want> {
    let ((w, h), fps) = quality.limits()?;
    let step = |v: f32, max: u32| (((v * scale / 64.0).ceil() as u32) * 64).clamp(64, max);
    Some(Want { width: step(area.x, w), height: step(area.y, h), fps })
}

fn output(ui: &Ui, core: &Core) -> usize {
    let n: usize = ui.data(|d| d.get_temp(Id::unique("preview-output")).unwrap_or(0));
    n.min(core.output_count().max(1) as usize - 1)
}

pub fn show(ui: &mut Ui, core: &mut Core, rect: Rect) {
    let corner = if core.fullscreen { 0.0 } else { theme::radius::PANEL };
    ui.painter().rect_filled(rect, corner, Color32::BLACK);
    let quality = core.settings.interface.preview;
    // Com a janela minimizada nada é desenhado: sem pedidos, o motor encerra a
    // prévia sozinho.
    let area = ui.interact(rect, Id::unique("preview-area"), Sense::click());
    area.widget_info(|| WidgetInfo::labeled(Role::Image, true, tr("capture.preview")));
    let Some(want) = want(quality, rect.size(), ui.ctx().pixels_per_point()) else {
        message(ui, rect, tr("preview.off"), tr("preview.off_hint"), tr("preview.enable"), || {
            core.settings.interface.preview = PreviewQuality::Balanced;
        });
        return;
    };
    core.backend.want_preview(want, output(ui, core));
    let fresh = core.preview_at.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
    if let Some(t) = core.preview.as_ref().filter(|_| fresh) {
        paint_fit(ui, rect, t, false);
    } else if core.status.preview_needs_source {
        message(ui, rect, tr("preview.none"), tr("preview.wayland_hint"), tr("source.select"), || {
            core.backend.send(Command::OpenSource);
        });
    } else if nothing_chosen(core) {
        message(ui, rect, tr("preview.none"), tr("preview.none_hint"), "", || {});
    } else if let Some(e) = core.status.preview_error.clone() {
        let first = e.lines().next().unwrap_or_default().to_string();
        message(ui, rect, tr("preview.failed"), &first, tr("diag.details"), || {
            core.page = Page::Diagnostics;
        });
    } else if core.offline.is_none() {
        let at = Rect::from_center_size(rect.center(), Vec2::splat(26.0));
        Spinner::new().color(theme::MUTED).paint_at(ui, at);
    }
    if area.double_clicked() {
        fullscreen(ui, core, !core.fullscreen);
    }
    if ui.rect_contains_pointer(rect) || area.has_focus() {
        toolbar(ui, core, rect);
    }
}

fn nothing_chosen(core: &Core) -> bool {
    if core.is_wayland() {
        return false;
    }
    let c = &core.settings.capture;
    match c.mode {
        SourceMode::Window => c.window.is_none_or(|w| !core.windows.iter().any(|x| x.handle == w)),
        _ => core.monitors.is_empty(),
    }
}

fn message(ui: &mut Ui, rect: Rect, title: &str, hint: &str, button: &str, act: impl FnOnce()) {
    let lines = if button.is_empty() { 50.0 } else { 100.0 };
    let at = Rect::from_center_size(rect.center(), vec2((rect.width() - 32.0).min(460.0), lines));
    ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(theme::bold(title, size::SECTION));
        ui.add(Label::new(theme::muted(hint)).truncate()).on_hover_text(hint);
        if !button.is_empty() {
            ui.add_space(4.0);
            let w = 220.0_f32.min(at.width());
            if theme::action(ui, Tone::Secondary, None, button, vec2(w, size::CONTROL)).clicked() {
                act();
            }
        }
    });
}

pub fn fullscreen(ui: &Ui, core: &mut Core, on: bool) {
    core.fullscreen = on;
    ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(on));
}

/// Controles sobre a imagem, só com o ponteiro nela.
fn toolbar(ui: &mut Ui, core: &mut Core, rect: Rect) {
    let outputs = core.output_count() as usize;
    let at = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(rect.width() - 16.0, size::CONTROL));
    ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let b = vec2(size::CONTROL, size::CONTROL);
        let label = if core.fullscreen { "preview.leave" } else { "preview.fullscreen" };
        let icon = if core.fullscreen { Icon::Restore } else { Icon::Fullscreen };
        if theme::icon_state(ui, icon, tr(label), b, false).clicked() {
            fullscreen(ui, core, !core.fullscreen);
        }
        if !core.fullscreen {
            let (icon, label) = if core.enlarged {
                (Icon::Restore, "preview.restore")
            } else {
                (Icon::Expand, "preview.enlarge")
            };
            if theme::icon_state(ui, icon, tr(label), b, false).clicked() {
                core.enlarged = !core.enlarged;
            }
        }
        let r = theme::icon_state(ui, Icon::Eye, tr("preview.quality"), b, false);
        Popup::menu(&r).show(|ui| {
            theme::menu(ui, 270.0);
            ui.set_max_width(270.0);
            let q = &mut core.settings.interface.preview;
            for v in
                [PreviewQuality::Off, PreviewQuality::Economy, PreviewQuality::Balanced, PreviewQuality::High]
            {
                if ui.radio(*q == v, name("preview_quality", &v)).clicked() {
                    *q = v;
                    ui.close();
                }
            }
            ui.separator();
            ui.add(Label::new(theme::small(tr("preview.self_hint"))).wrap().halign(Align::LEFT));
        });
        if outputs > 1 {
            let now = output(ui, core);
            for i in (0..outputs).rev() {
                let text = (i + 1).to_string();
                let tone = if i == now { Tone::Primary } else { Tone::Secondary };
                if theme::action(ui, tone, None, &text, b).clicked() {
                    ui.data_mut(|d| d.insert_temp(Id::unique("preview-output"), i));
                }
            }
        }
    });
}

struct Fact {
    icon: Icon,
    text: String,
    hint: String,
}

/// Dados da captura. Durante uma captura, FPS e bitrate são os medidos.
fn facts(core: &Core) -> Vec<Fact> {
    let s = &core.status;
    let v = &core.settings.video;
    let (w, h) = core.output_size();
    let mut out = vec![];
    let mut add = |icon, text: String, hint: String| out.push(Fact { icon, text, hint });
    let (set, got) = (tr("tech.configured"), tr("tech.measured"));
    let target = v.target_kbps(w, h) as f64 / 1000.0;
    match s.outputs.first() {
        Some(o) => {
            add(Icon::Capture, format!("{} × {}", o.width, o.height), tr("tech.resolution").into());
            let fps = decimal(o.fps, 0);
            add(
                Icon::Fps,
                format!("{fps} FPS"),
                format!("{got}: {} FPS\n{set}: {} FPS", decimal(o.fps, 1), v.fps),
            );
            add(Icon::Codec, o.codec.clone(), tr("video.codec").into());
            add(Icon::Chip, o.encoder_family.clone(), format!("{}: {}", tr("video.encoder"), o.encoder));
            let mbps = |k: f64| decimal(k, 1);
            add(
                Icon::Signal,
                format!("{} Mbps", mbps(o.bitrate_kbps / 1000.0)),
                format!("{got}: {} Mbps\n{set}: {} Mbps", mbps(o.bitrate_kbps / 1000.0), mbps(target)),
            );
        }
        None => {
            add(
                Icon::Capture,
                format!("{w} × {h}"),
                format!("{} ({})", tr("tech.resolution"), set.to_lowercase()),
            );
            add(Icon::Fps, format!("{} FPS", v.fps), format!("{set}: {} FPS", v.fps));
            add(
                Icon::Codec,
                v.codec.label().into(),
                format!("{} ({})", tr("video.codec"), set.to_lowercase()),
            );
            let e = core.encoders.iter().find(|e| {
                e.usable() && e.codec == v.codec && v.encoder.as_ref().is_none_or(|id| *id == e.id)
            });
            if let Some(e) = e {
                add(Icon::Chip, e.family.label().into(), format!("{}: {}", tr("video.encoder"), e.id));
            }
            let places = if target < 10.0 { 1 } else { 0 };
            add(
                Icon::Signal,
                format!("{} Mbps", decimal(target, places)),
                format!("{set}: {}", tr("tech.target")),
            );
        }
    }
    if s.free_space > 0 {
        let text = tr_with("tech.free", &[("size", &human_bytes(s.free_space))]);
        add(Icon::Disk, text, tr("home.free").into());
    }
    out
}

/// Barra abaixo da prévia. Sem o painel esquerdo, traz também os controles da
/// gravação; com ele, só o cronômetro, para nada aparecer duas vezes.
pub fn tech_bar(ui: &mut Ui, core: &mut Core, rect: Rect) {
    let alone = core.enlarged || core.fullscreen;
    let p = ui.painter();
    let corner = CornerRadius { sw: 3, se: 3, ..CornerRadius::ZERO };
    p.rect_filled(rect, corner, theme::PANEL);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let state = core.status.recording;
        if alone || matches!(state, RecordingState::Recording | RecordingState::Paused) {
            recording_state(ui, core);
        }
        if alone {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                controls(ui, core, 32.0);
                if let Some(k) = core.hotkey("toggle_recording").filter(|_| ui.available_width() > 560.0) {
                    theme::keys(ui, &k);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| details(ui, core, true));
            });
        } else {
            let timer = matches!(state, RecordingState::Recording | RecordingState::Paused);
            details(ui, core, timer);
        }
    });
}

fn details(ui: &mut Ui, core: &Core, mut separate: bool) {
    let all = facts(core);
    let font = FontId::proportional(size::SECONDARY);
    let width = |t: &str| ui.painter().layout_no_wrap(t.into(), font.clone(), theme::TEXT).size().x + 24.0;
    // O que não couber vai para a dica do último botão, sem cortar texto.
    let mut left = ui.available_width() - 44.0;
    let fit = all
        .iter()
        .take_while(|f| {
            left -= width(&f.text) + 25.0;
            left > 0.0
        })
        .count();
    for f in &all[..fit] {
        if std::mem::replace(&mut separate, true) {
            let (r, _) = ui.allocate_exact_size(vec2(9.0, 16.0), Sense::hover());
            ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, theme::BORDER_HOVER));
        }
        let r = ui
            .scope(|ui| {
                theme::glyph(ui, f.icon, 16.0, theme::TEXT2);
                theme::digits(ui, &f.text, font.clone(), theme::TEXT);
            })
            .response;
        r.on_hover_text(&f.hint);
    }
    if fit < all.len() {
        let rest: Vec<String> =
            all[fit..].iter().map(|f| format!("{}  ({})", f.text, f.hint.replace('\n', ", "))).collect();
        theme::bare_icon(ui, Icon::More, &rest.join("\n"), false);
    }
}

/// Ponto, situação, cronômetro e tamanho, como confirmados pelo motor.
pub fn recording_state(ui: &mut Ui, core: &Core) {
    let s = &core.status;
    let (color, text) = state_text(s);
    if s.recording == RecordingState::Stopped {
        ui.label(theme::muted(text));
        return;
    }
    theme::dot(ui, color);
    ui.label(theme::bold(text, size::SECONDARY));
    let time = match s.recording {
        RecordingState::Countdown(n) => n.to_string(),
        _ => clock(s.recorded_ms as f64 / 1000.0),
    };
    theme::digits(ui, &time, theme::bold_font(size::SECONDARY), theme::TEXT);
    if s.recorded_bytes > 0 && !matches!(s.recording, RecordingState::Countdown(_)) {
        ui.label(theme::muted(human_bytes(s.recorded_bytes))).on_hover_text(tr("props.size"));
    }
}

pub fn state_text(s: &Status) -> (Color32, &'static str) {
    match (s.recording, &s.phase) {
        (RecordingState::Stopped, Phase::Failed(_)) => (theme::ERROR, tr("state.error")),
        (RecordingState::Stopped, _) => (theme::MUTED, tr("state.stopped")),
        (RecordingState::Countdown(0), _) => (theme::WARNING, tr("state.preparing")),
        (RecordingState::Countdown(_), _) => (theme::WARNING, tr("state.countdown")),
        (RecordingState::Recording, _) => (theme::RECORDING, tr("state.recording")),
        (RecordingState::Paused, _) => (theme::WARNING, tr("state.paused_short")),
        (RecordingState::Finishing, _) => (theme::MUTED, tr("state.finishing")),
    }
}

/// Botões válidos no estado atual, alinhados pela direita.
fn controls(ui: &mut Ui, core: &mut Core, height: f32) {
    let b = |ui: &mut Ui, tone, icon, key: &str| {
        let w = if ui.available_width() > 320.0 { 160.0 } else { 120.0 };
        theme::action(ui, tone, Some(icon), rustclipper_core::i18n::tr_dyn(key).as_str(), vec2(w, height))
            .clicked()
    };
    match core.status.recording {
        RecordingState::Stopped => {
            if b(ui, Tone::Primary, Icon::Record, "home.record") {
                core.record(Command::StartRecording);
            }
        }
        RecordingState::Finishing => {
            ui.spinner();
        }
        RecordingState::Countdown(_) => {
            if b(ui, Tone::Primary, Icon::Close, "common.cancel") {
                core.record(Command::StopRecording);
            }
        }
        state => {
            if b(ui, Tone::Primary, Icon::Stop, "home.stop") {
                core.record(Command::StopRecording);
            }
            let paused = state == RecordingState::Paused;
            let (icon, key) = if paused { (Icon::Play, "home.resume") } else { (Icon::Pause, "home.pause") };
            if b(ui, Tone::Secondary, icon, key) {
                core.record(Command::PauseRecording(Some(!paused)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_follows_the_area_and_the_quality() {
        let area = vec2(870.0, 490.0);
        let w = want(PreviewQuality::Balanced, area, 1.0).unwrap();
        assert_eq!((w.width, w.height, w.fps), (896, 512, 30));
        let w = want(PreviewQuality::Balanced, area, 2.0).unwrap();
        assert_eq!((w.width, w.height), (1280, 720), "limite da qualidade");
        assert_eq!(want(PreviewQuality::Economy, area, 1.0).unwrap().fps, 15);
        assert!(want(PreviewQuality::Off, area, 1.0).is_none());
        // Redimensionar um pouco não muda o pedido.
        assert_eq!(
            want(PreviewQuality::High, area, 1.0),
            want(PreviewQuality::High, area + vec2(9.0, 9.0), 1.0)
        );
    }
}
