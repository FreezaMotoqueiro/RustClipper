use crate::core::{Core, decimal};
use crate::theme;
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::tr;

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("nav.performance"), tr("perf.subtitle"));
    let s = core.status.clone();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    theme::card(ui, tr("perf.process"), |ui| {
        theme::stats(
            ui,
            170.0,
            &[
                (tr("perf.cpu"), format!("{} %", decimal(s.cpu_percent as f64, 1))),
                (tr("perf.cpu_core"), format!("{:.0} %", s.cpu_percent * cores as f32)),
                (tr("perf.ram"), human_bytes(s.memory)),
                (tr("perf.buffer"), human_bytes(s.replay_ram + s.replay_disk)),
                (tr("replay.available"), clock(s.replay_available_ms as f64 / 1000.0)),
            ],
        );
    });
    theme::card(ui, tr("perf.system"), |ui| {
        theme::stats(ui, 170.0, &[(tr("home.free"), human_bytes(s.free_space))]);
        ui.label(theme::muted(tr("perf.note")));
    });
    if s.outputs.is_empty() {
        theme::card(ui, "", |ui| theme::empty(ui, tr("perf.idle"), tr("perf.idle_hint")));
        return;
    }
    let fps = core.settings.video.fps as f64;
    let h = &core.history;
    theme::card(ui, tr("perf.graphs"), |ui| {
        let rate_max = h.iter().map(|x| x.1).fold(1000.0, f64::max);
        graph(ui, "FPS", &h.iter().map(|x| x.0).collect::<Vec<_>>(), fps.max(1.0), |v| decimal(v, 1));
        graph(ui, tr("replay.bitrate"), &h.iter().map(|x| x.1).collect::<Vec<_>>(), rate_max, |v| {
            format!("{} Mbps", decimal(v / 1000.0, 1))
        });
        let cpu_max = h.iter().map(|x| x.2 as f64).fold(10.0, f64::max);
        graph(ui, "CPU", &h.iter().map(|x| x.2 as f64).collect::<Vec<_>>(), cpu_max, |v| {
            format!("{} %", decimal(v, 1))
        });
    });
    for o in &s.outputs {
        theme::card(ui, &o.label, |ui| {
            theme::stats(
                ui,
                180.0,
                &[
                    (tr("perf.backend"), o.backend.clone()),
                    (tr("perf.path"), o.path.clone()),
                    (tr("video.encoder"), format!("{} ({})", o.encoder, o.encoder_family)),
                    (tr("video.codec"), o.codec.clone()),
                    (tr("video.resolution"), format!("{} × {}", o.width, o.height)),
                    (tr("perf.fps"), format!("{} / {fps:.0}", decimal(o.fps, 1))),
                    (tr("perf.captured"), o.captured.to_string()),
                    (tr("perf.encoded"), o.encoded.to_string()),
                    (tr("perf.lost"), o.lost.to_string()),
                    (tr("perf.duplicated"), o.duplicated.to_string()),
                    (tr("perf.skipped"), o.skipped.to_string()),
                    (tr("perf.latency"), format!("{} ms", decimal(o.latency_ms, 1))),
                    (tr("perf.bitrate_now"), format!("{} Mbps", decimal(o.bitrate_kbps / 1000.0, 1))),
                    (tr("perf.bitrate_avg"), format!("{} Mbps", decimal(o.average_kbps / 1000.0, 1))),
                ],
            );
        });
    }
}

fn graph(ui: &mut Ui, label: &str, values: &[f64], max: f64, format: impl Fn(f64) -> String) {
    ui.horizontal(|ui| {
        ui.label(theme::muted(label));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(theme::bold(format(values.last().copied().unwrap_or(0.0)), theme::size::SECONDARY));
        });
    });
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, theme::radius::PANEL, theme::INPUT);
    let inner = rect.shrink2(vec2(6.0, 6.0));
    let step = inner.width() / 119.0;
    // O valor mais recente fica sempre na borda direita.
    let x = |i: usize| inner.right() - (values.len() - 1 - i) as f32 * step;
    let y = |v: f64| inner.bottom() - inner.height() * (v / max).clamp(0.0, 1.0) as f32;
    if values.len() > 1 {
        let pts = values.iter().enumerate().map(|(i, v)| pos2(x(i), y(*v))).collect();
        p.add(Shape::line(pts, Stroke::new(1.5, theme::ACCENT_HOVER)));
    }
    if let Some(at) = r.hover_pos().filter(|_| !values.is_empty()) {
        let back = ((inner.right() - at.x) / step).round().max(0.0) as usize;
        if let Some(i) = (values.len() - 1).checked_sub(back) {
            p.circle_filled(pos2(x(i), y(values[i])), 3.0, theme::TEXT);
            r.on_hover_text(format(values[i]));
        }
    }
}
