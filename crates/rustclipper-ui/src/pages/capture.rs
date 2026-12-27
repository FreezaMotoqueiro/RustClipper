use super::{paint_fit, two};
use crate::core::{Core, name};
use crate::theme;
use eframe::egui::{Rect, *};
use rustclipper_core::estimate::{file_bytes, human_bytes};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::{Rect as Area, *};
use rustclipper_engine::protocol::Command;
use std::time::{Duration, Instant};

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("nav.capture"), tr("capture.subtitle"));
    source_card(ui, core);
    two(ui, core, video_card, audio_card);
    two(ui, core, quality_card, encoder_card);
    two(ui, core, storage_card, advanced_card);
}

pub fn source_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.source"), |ui| {
        let wayland = core.is_wayland();
        ui.horizontal_wrapped(|ui| {
            for m in SourceMode::ALL {
                // No Wayland a região é recortada pelo próprio seletor do sistema.
                if wayland && *m == SourceMode::Region {
                    continue;
                }
                let on = core.settings.capture.mode == *m;
                if ui.selectable_label(on, name("source", m)).clicked() {
                    core.settings.capture.mode = *m;
                }
            }
        });
        ui.label(theme::muted(name("source_hint", &core.settings.capture.mode)));
        ui.add_space(4.0);
        if core.settings.capture.mode != SourceMode::Window || wayland {
            layout(ui, core);
        }
        if wayland {
            ui.horizontal(|ui| {
                if ui.button(tr("capture.choose")).clicked() {
                    core.backend.send(Command::ChooseSource);
                }
                ui.label(theme::muted(tr("capture.wayland")));
            });
        } else {
            match core.settings.capture.mode {
                SourceMode::Window => window_picker(ui, core),
                SourceMode::Region => region(ui, core),
                _ => {}
            }
            ui.horizontal(|ui| {
                if ui.button(tr("capture.refresh")).clicked() {
                    core.backend.refresh_sources();
                }
                if core.settings.capture.mode != SourceMode::Window
                    && ui.button(tr("capture.identify")).clicked()
                {
                    ui.data_mut(|d| d.insert_temp(Id::unique("identify"), Instant::now()));
                }
            });
            identify(ui, core);
        }
        theme::toggle_row(ui, tr("capture.cursor"), "", &mut core.settings.capture.cursor);
        preview(ui, core);
    });
}

fn preview(ui: &mut Ui, core: &mut Core) {
    let id = Id::unique("show-preview");
    let mut on = ui.data(|d| d.get_temp(id).unwrap_or(false));
    if theme::toggle_row(ui, tr("capture.preview"), tr("capture.preview_hint"), &mut on) {
        ui.data_mut(|d| d.insert_temp(id, on));
    }
    if !on {
        return;
    }
    let w = ui.available_width().min(720.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, Color32::BLACK);
    // Fora da área visível a prévia não é pedida e o motor a desliga.
    if !ui.is_rect_visible(rect) {
        return;
    }
    if core.status.outputs.is_empty() {
        let text = tr("capture.preview_off");
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(13.0),
            theme::MUTED,
        );
        return;
    }
    core.backend.want_preview();
    if let Some(t) = &core.preview {
        paint_fit(ui, rect, t, false);
    }
}

/// Disposição dos monitores em escala. No modo combinado, arrastar muda a
/// posição de cada um no vídeo.
fn layout(ui: &mut Ui, core: &mut Core) {
    if core.monitors.is_empty() {
        ui.label(theme::muted(tr("capture.no_monitors")));
        return;
    }
    let mode = core.settings.capture.mode;
    let combined = mode == SourceMode::CombinedMonitors;
    let multi = combined || mode == SourceMode::SeparateMonitors;
    let wayland = core.is_wayland();
    let place = |m: &rustclipper_platform::monitors::Monitor, c: &Capture| {
        let (x, y) = c.layout.get(&m.id).copied().filter(|_| combined).unwrap_or((m.x, m.y));
        Area { x, y, width: m.width, height: m.height }
    };
    let all: Vec<Area> = core.monitors.iter().map(|m| place(m, &core.settings.capture)).collect();
    let Some(b) = rustclipper_platform::monitors::bounds(all.iter().copied()) else { return };
    let width = ui.available_width().min(760.0);
    let (area, _) = ui.allocate_exact_size(vec2(width, 190.0), Sense::hover());
    ui.painter().rect_filled(area, 8.0, theme::BG2);
    let k = ((area.width() - 40.0) / b.width as f32).min((area.height() - 30.0) / b.height as f32);
    let origin = area.center() - vec2(b.width as f32, b.height as f32) * k / 2.0;
    let primary = core.selected_monitors().iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    for (i, (m, a)) in core.monitors.iter().zip(&all).enumerate() {
        let r = Rect::from_min_size(
            origin + vec2((a.x - b.x) as f32, (a.y - b.y) as f32) * k,
            vec2(a.width as f32, a.height as f32) * k,
        )
        .shrink(2.0);
        let sense = if combined { Sense::click_and_drag() } else { Sense::click() };
        let resp = ui.interact(r, Id::unique(("monitor", &m.id)), sense);
        let on = !wayland && primary.contains(&m.id);
        resp.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, on, m.label()));
        let p = ui.painter();
        p.rect_filled(r, 5.0, if on { theme::ACCENT.gamma_multiply(0.25) } else { theme::CARD });
        let line = if on {
            theme::ACCENT
        } else if resp.hovered() {
            theme::MUTED
        } else {
            theme::BORDER
        };
        p.rect_stroke(r, 5.0, Stroke::new(if on { 2.0 } else { 1.0 }, line), StrokeKind::Inside);
        let clip = p.with_clip_rect(r);
        clip.text(
            r.center() - vec2(0.0, 10.0),
            Align2::CENTER_CENTER,
            (i + 1).to_string(),
            FontId::new(22.0, FontFamily::Name("bold".into())),
            theme::TEXT,
        );
        clip.text(
            r.center() + vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            m.label(),
            FontId::proportional(11.5),
            theme::TEXT,
        );
        let mut details = format!("{}×{}", m.width, m.height);
        if m.refresh_hz > 0.0 {
            details += &format!(" · {:.0} Hz", m.refresh_hz);
        }
        clip.text(
            r.center() + vec2(0.0, 30.0),
            Align2::CENTER_CENTER,
            details,
            FontId::proportional(10.5),
            theme::MUTED,
        );
        let c = &mut core.settings.capture;
        if resp.clicked() && !wayland {
            if !multi {
                c.monitors = vec![m.id.clone()];
            } else {
                // Parte da seleção efetiva, que pode ser o monitor principal implícito.
                let mut ids = primary.clone();
                match ids.iter().position(|x| *x == m.id) {
                    Some(at) if ids.len() > 1 => {
                        ids.remove(at);
                    }
                    Some(_) => {}
                    None => ids.push(m.id.clone()),
                }
                c.monitors = ids;
            }
        }
        if combined && resp.dragged() {
            let d = resp.drag_delta() / k;
            let e = c.layout.entry(m.id.clone()).or_insert((a.x, a.y));
            *e = (e.0 + d.x as i32, e.1 + d.y as i32);
        }
        if resp.drag_stopped()
            && let Some(at) = c.layout.get(&m.id).copied()
        {
            let others: Vec<Area> =
                all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, r)| *r).collect();
            c.layout.insert(m.id.clone(), snap(Area { x: at.0, y: at.1, ..*a }, &others));
        }
        resp.on_hover_text(monitor_details(m));
    }
    if combined && !core.settings.capture.layout.is_empty() && ui.button(tr("capture.reset_layout")).clicked()
    {
        core.settings.capture.layout.clear();
    }
}

fn monitor_details(m: &rustclipper_platform::monitors::Monitor) -> String {
    let mut s = format!("{}\n{}×{} @ {:.2} Hz", m.label(), m.width, m.height, m.refresh_hz);
    if let Some((w, h)) = m.native {
        s += &format!("\n{}: {w}×{h}", tr("capture.native"));
    }
    s += &format!("\n{}: {:.0}%", tr("capture.scale"), m.scale * 100.0);
    s += &format!("\n{}: {}, {}", tr("capture.position"), m.x, m.y);
    if m.hdr == Some(true) {
        s += "\nHDR";
    }
    s
}

/// Encosta nas bordas vizinhas quando a distância é pequena.
fn snap(r: Area, others: &[Area]) -> (i32, i32) {
    const NEAR: i32 = 120;
    let near = |v: i32, targets: &[i32]| {
        targets.iter().copied().filter(|t| (t - v).abs() <= NEAR).min_by_key(|t| (t - v).abs()).unwrap_or(v)
    };
    let (w, h) = (r.width as i32, r.height as i32);
    let xs: Vec<i32> =
        others.iter().flat_map(|o| [o.x, o.x + o.width as i32, o.x - w, o.x + o.width as i32 - w]).collect();
    let ys: Vec<i32> = others
        .iter()
        .flat_map(|o| [o.y, o.y + o.height as i32, o.y - h, o.y + o.height as i32 - h])
        .collect();
    (near(r.x, &xs), near(r.y, &ys))
}

fn window_picker(ui: &mut Ui, core: &mut Core) {
    let current = core.settings.capture.window;
    let title = |h: u64| core.windows.iter().find(|w| w.handle == h).map(|w| w.title.clone());
    let text = current.and_then(title).unwrap_or_else(|| tr("capture.pick_window").into());
    ComboBox::from_id_salt("window").width(420.0).selected_text(text).show_ui(ui, |ui| {
        for w in &core.windows {
            let label = format!("{}  ({}×{})", w.title, w.width, w.height);
            ui.selectable_value(&mut core.settings.capture.window, Some(w.handle), label);
        }
    });
}

fn region(ui: &mut Ui, core: &mut Core) {
    let Some(m) = core.selected_monitors().first().map(|m| (m.width, m.height)) else { return };
    let r = &mut core.settings.capture.region;
    if r.width == 0 || r.height == 0 {
        *r = Area { x: 0, y: 0, width: m.0, height: m.1 };
    }
    let k = 260.0 / m.0 as f32;
    let (area, _) = ui.allocate_exact_size(vec2(m.0 as f32, m.1 as f32) * k, Sense::hover());
    ui.painter().rect_filled(area, 4.0, theme::BG2);
    crop_box(ui, area, r, m);
    ui.horizontal(|ui| {
        let (w, h) = (m.0 as i32, m.1 as i32);
        ui.add(DragValue::new(&mut r.x).range(0..=w - 64).prefix("X "));
        ui.add(DragValue::new(&mut r.y).range(0..=h - 64).prefix("Y "));
        ui.add(DragValue::new(&mut r.width).range(64..=(w - r.x).max(64)).prefix("L "));
        ui.add(DragValue::new(&mut r.height).range(64..=(h - r.y).max(64)).prefix("A "));
    });
}

/// Retângulo ajustável com o mouse sobre uma imagem de tamanho `full`.
pub fn crop_box(ui: &mut Ui, area: Rect, r: &mut Area, full: (u32, u32)) {
    const MIN: i32 = 64;
    let k = area.width() / full.0 as f32;
    let to = |x: i32, y: i32| area.min + vec2(x as f32, y as f32) * k;
    let (w, h) = (full.0 as i32, full.1 as i32);
    let mut e = [r.x, r.y, r.x + r.width as i32, r.y + r.height as i32];
    let on = Rect::from_min_max(to(e[0], e[1]), to(e[2], e[3]));
    let body = ui.interact(on, Id::unique("crop-body"), Sense::drag()).on_hover_cursor(CursorIcon::Move);
    // A fração perdida no arredondamento é acumulada para o arraste ser fiel.
    let moved = |id: Id, d: Vec2, done: bool| -> (i32, i32) {
        let v = ui.data(|m| m.get_temp::<Vec2>(id).unwrap_or_default()) + d / k;
        let whole = vec2(v.x.trunc(), v.y.trunc());
        ui.data_mut(|m| {
            if done {
                m.remove::<Vec2>(id);
            } else {
                m.insert_temp(id, v - whole);
            }
        });
        (whole.x as i32, whole.y as i32)
    };
    if body.dragged() {
        let (dx, dy) = moved(body.id, body.drag_delta(), false);
        let dx = dx.clamp(-e[0], w - e[2]);
        let dy = dy.clamp(-e[1], h - e[3]);
        e = [e[0] + dx, e[1] + dy, e[2] + dx, e[3] + dy];
    }
    if body.drag_stopped() {
        moved(body.id, Vec2::ZERO, true);
    }
    for (i, (ix, iy)) in [(0, 1), (2, 1), (0, 3), (2, 3)].into_iter().enumerate() {
        let id = Id::unique(("crop-corner", i));
        let at = Rect::from_center_size(to(e[ix], e[iy]), Vec2::splat(16.0));
        let c = ui.interact(at, id, Sense::drag()).on_hover_cursor(CursorIcon::Crosshair);
        if c.dragged() {
            let (dx, dy) = moved(id, c.drag_delta(), false);
            e[ix] = if ix == 0 { (e[0] + dx).clamp(0, e[2] - MIN) } else { (e[2] + dx).clamp(e[0] + MIN, w) };
            e[iy] = if iy == 1 { (e[1] + dy).clamp(0, e[3] - MIN) } else { (e[3] + dy).clamp(e[1] + MIN, h) };
        }
        if c.drag_stopped() {
            moved(id, Vec2::ZERO, true);
        }
    }
    *r = Area { x: e[0], y: e[1], width: (e[2] - e[0]).max(1) as u32, height: (e[3] - e[1]).max(1) as u32 };
    let on = Rect::from_min_max(to(e[0], e[1]), to(e[2], e[3]));
    let p = ui.painter();
    let shade = Color32::from_black_alpha(150);
    for cut in [
        Rect::from_min_max(area.min, pos2(area.right(), on.top())),
        Rect::from_min_max(pos2(area.left(), on.bottom()), area.max),
        Rect::from_min_max(pos2(area.left(), on.top()), pos2(on.left(), on.bottom())),
        Rect::from_min_max(pos2(on.right(), on.top()), pos2(area.right(), on.bottom())),
    ] {
        p.rect_filled(cut, 0.0, shade);
    }
    p.rect_stroke(on, 0.0, Stroke::new(1.5, theme::ACCENT_HOVER), StrokeKind::Middle);
    for c in [on.left_top(), on.right_top(), on.left_bottom(), on.right_bottom()] {
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(9.0)), 2.0, theme::ACCENT_HOVER);
    }
}

/// Mostra o número de cada monitor nele mesmo por alguns segundos.
fn identify(ui: &mut Ui, core: &Core) {
    let since: Option<Instant> = ui.data(|d| d.get_temp(Id::unique("identify")));
    if since.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
        return;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(200));
    let ppp = ui.ctx().pixels_per_point();
    for (i, m) in core.monitors.iter().enumerate() {
        let (number, label) = ((i + 1).to_string(), m.label());
        ui.ctx().show_viewport_immediate(
            ViewportId::from_hash_of(("identify", i)),
            ViewportBuilder::default()
                .with_title(tr("capture.identify"))
                .with_position(pos2((m.x + 60) as f32 / ppp, (m.y + 60) as f32 / ppp))
                .with_inner_size([260.0, 180.0])
                .with_decorations(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_active(false),
            |ui, _| {
                CentralPanel::default().frame(Frame::new().fill(theme::ACCENT)).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(theme::bold(&number, 90.0).color(Color32::WHITE));
                        ui.label(RichText::new(&label).color(Color32::WHITE));
                    });
                });
            },
        );
    }
}

pub const RESOLUTIONS: [(&str, Option<(u32, u32)>); 9] = [
    ("", None),
    ("3840 × 2160", Some((3840, 2160))),
    ("2560 × 1440", Some((2560, 1440))),
    ("1920 × 1080", Some((1920, 1080))),
    ("1600 × 900", Some((1600, 900))),
    ("1280 × 720", Some((1280, 720))),
    ("854 × 480", Some((854, 480))),
    ("640 × 360", Some((640, 360))),
    ("3440 × 1440", Some((3440, 1440))),
];

pub fn resolution_name(r: &Option<(u32, u32)>) -> String {
    match r {
        None => tr("video.native").into(),
        Some((w, h)) => format!("{w} × {h}"),
    }
}

pub fn video_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.video"), |ui| {
        let refresh = core.selected_monitors().iter().map(|m| m.refresh_hz).fold(0.0, f64::max);
        let v = &mut core.settings.video;
        theme::row(ui, tr("video.resolution"), "", |ui| {
            theme::combo(ui, "resolution", &mut v.resolution, &RESOLUTIONS.map(|r| r.1), resolution_name)
        });
        theme::row(ui, tr("video.custom_size"), tr("video.custom_hint"), |ui| {
            let mut custom = v.resolution.is_some();
            if theme::toggle(ui, &mut custom, tr("video.custom_size")).changed() {
                v.resolution = custom.then_some((1920, 1080));
            }
            if let Some((w, h)) = &mut v.resolution {
                ui.add(DragValue::new(h).range(128..=8192).speed(2.0));
                ui.label("×");
                ui.add(DragValue::new(w).range(128..=8192).speed(2.0));
            }
        });
        if v.resolution.is_some() {
            theme::row(ui, tr("video.fit"), "", |ui| {
                theme::combo(ui, "fit", &mut v.fit, Fit::ALL, |f| name("fit", f))
            });
        }
        theme::row(ui, "FPS", "", |ui| {
            ui.add(DragValue::new(&mut v.fps).range(1..=480));
            theme::combo(ui, "fps", &mut v.fps, &FPS_PRESETS, |f| f.to_string());
        });
        if refresh > 1.0 && v.fps as f64 > refresh + 1.0 {
            let hz = format!("{refresh:.0}");
            ui.colored_label(theme::WARNING, tr_with("video.above_refresh", &[("hz", &hz)]));
        }
        theme::toggle_row(ui, tr("video.vfr"), tr("video.vfr_hint"), &mut v.vfr);
    });
}

pub fn audio_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.audio"), |ui| {
        audio_source(ui, core, false);
        audio_source(ui, core, true);
        let a = &mut core.settings.audio;
        if a.microphone.enabled {
            theme::toggle_row(ui, tr("audio.ptt"), tr("audio.ptt_hint"), &mut a.push_to_talk);
            CollapsingHeader::new(tr("audio.filters")).show(ui, |ui| {
                let f = &mut a.filters;
                theme::toggle_row(ui, tr("audio.denoise"), "", &mut f.noise_suppression);
                theme::toggle_row(ui, tr("audio.gate"), "", &mut f.noise_gate);
                theme::toggle_row(ui, tr("audio.compressor"), "", &mut f.compressor);
                theme::toggle_row(ui, tr("audio.limiter"), "", &mut f.limiter);
                theme::toggle_row(ui, tr("audio.high_pass"), "", &mut f.high_pass);
                theme::row(ui, tr("audio.gain"), "", |ui| {
                    ui.add(Slider::new(&mut f.gain_db, -20.0..=30.0).suffix(" dB").step_by(0.5))
                });
            });
        }
        theme::toggle_row(ui, tr("audio.separate"), tr("audio.separate_hint"), &mut a.separate_tracks);
        CollapsingHeader::new(tr("audio.apps")).show(ui, |ui| {
            ui.label(theme::muted(tr("audio.apps_hint")));
            let mut names = core.audio_apps.clone();
            names.extend(core.settings.audio.apps.iter().filter(|a| !core.audio_apps.contains(a)).cloned());
            if names.is_empty() {
                ui.label(theme::muted(tr("audio.no_apps")));
            }
            for n in names {
                let apps = &mut core.settings.audio.apps;
                let mut on = apps.contains(&n);
                if ui.checkbox(&mut on, &n).changed() {
                    if on { apps.push(n) } else { apps.retain(|a| *a != n) }
                }
            }
        });
        for (key, e) in &core.status.audio_errors {
            let source =
                rustclipper_core::i18n::tr_dyn(&format!("audio.{}", key.trim_end_matches(char::is_numeric)));
            ui.colored_label(theme::WARNING, format!("{source}: {}", e.lines().next().unwrap_or_default()));
        }
    });
}

fn audio_source(ui: &mut Ui, core: &mut Core, mic: bool) {
    let (key, label) = if mic { ("mic", tr("audio.mic")) } else { ("system", tr("audio.system")) };
    let devices: Vec<_> = core.devices.iter().filter(|d| d.microphone == mic).collect();
    let s = if mic { &mut core.settings.audio.microphone } else { &mut core.settings.audio.system };
    theme::toggle_row(ui, label, "", &mut s.enabled);
    if !s.enabled {
        return;
    }
    let mut ids = vec![None];
    ids.extend(devices.iter().map(|d| Some(d.id.clone())));
    theme::row(ui, tr("audio.device"), "", |ui| {
        theme::combo(ui, key, &mut s.device, &ids, |d| match d {
            None => tr("audio.default").into(),
            Some(id) => {
                devices.iter().find(|d| d.id == *id).map_or(tr("audio.missing").into(), |d| d.name.clone())
            }
        })
    });
    theme::row(ui, tr("audio.volume"), "", |ui| {
        let mut percent = s.volume * 100.0;
        let r = ui.add(Slider::new(&mut percent, 0.0..=200.0).suffix(" %").fixed_decimals(0));
        if r.changed() {
            s.volume = percent / 100.0;
        }
    });
    if let Some(db) = core.status.audio_levels.get(key) {
        // −60 dB a 0 dB na escala visível.
        let level = ((db + 60.0) / 60.0).clamp(0.0, 1.0) as f32;
        let color = if *db > -3.0 {
            theme::RECORDING
        } else if *db > -12.0 {
            theme::WARNING
        } else {
            theme::SUCCESS
        };
        theme::bar(ui, level, color, 5.0);
    }
    ui.add_space(4.0);
}

pub fn quality_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.quality"), |ui| {
        let (w, h) = core.output_size();
        let n = core.output_count() as u64;
        let s = &mut core.settings;
        let v = &mut s.video;
        ui.horizontal_wrapped(|ui| {
            for q in [Quality::Economy, Quality::Balanced, Quality::High, Quality::Ultra, Quality::Custom] {
                if ui.selectable_label(v.quality == q, name("quality", &q)).clicked() {
                    if q == Quality::Custom && v.quality != q {
                        // Começa do perfil atual, não de um valor arbitrário.
                        (v.bitrate_kbps, v.max_bitrate_kbps) = (v.target_kbps(w, h), v.peak_kbps(w, h));
                    }
                    v.quality = q;
                }
            }
        });
        if v.quality == Quality::Custom {
            let mbps = |ui: &mut Ui, k: &mut u32| {
                let mut m = *k as f64 / 1000.0;
                if ui.add(DragValue::new(&mut m).range(0.5..=500.0).speed(0.25).suffix(" Mbps")).changed() {
                    *k = (m * 1000.0).round() as u32;
                }
            };
            theme::row(ui, tr("video.rate_control"), "", |ui| {
                theme::combo(ui, "rc", &mut v.rate_control, RateControl::ALL, |r| name("rate", r))
            });
            if v.rate_control == RateControl::Cqp {
                theme::row(ui, "QP", tr("video.qp_hint"), |ui| ui.add(Slider::new(&mut v.qp, 1..=51)));
            } else {
                theme::row(ui, tr("video.bitrate"), "", |ui| mbps(ui, &mut v.bitrate_kbps));
                if v.rate_control == RateControl::Vbr {
                    theme::row(ui, tr("video.peak"), "", |ui| mbps(ui, &mut v.max_bitrate_kbps));
                }
            }
        }
        let audio =
            if s.audio.system.enabled || s.audio.microphone.enabled { s.audio.bitrate_kbps } else { 0 };
        let kbps = s.video.target_kbps(w, h);
        if s.video.rate_control != RateControl::Cqp || s.video.quality != Quality::Custom {
            let hour = human_bytes(file_bytes(kbps, audio, 3600) * n);
            let args = [("mbps", &*format!("{:.1}", kbps as f64 / 1000.0)), ("size", &*hour)];
            ui.label(theme::muted(tr_with("video.estimate", &args)));
        }
    });
}

pub fn encoder_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.encoder"), |ui| {
        let list = core.encoders.clone();
        let v = &mut core.settings.video;
        let before = v.codec;
        theme::row(ui, tr("video.codec"), "", |ui| {
            theme::combo(ui, "codec", &mut v.codec, VideoCodec::ALL, |c| {
                let ok = list.is_empty() || list.iter().any(|e| e.codec == *c && e.usable());
                if ok { c.label().into() } else { format!("{} ({})", c.label(), tr("video.unavailable")) }
            })
        });
        if v.codec != before {
            v.encoder = None;
        }
        let mut ids = vec![None];
        ids.extend(list.iter().filter(|e| e.codec == v.codec && e.usable()).map(|e| Some(e.id.clone())));
        theme::row(ui, tr("video.encoder"), tr("video.encoder_hint"), |ui| {
            theme::combo(ui, "encoder", &mut v.encoder, &ids, |e| match e {
                None => tr("video.auto").into(),
                Some(id) => list
                    .iter()
                    .find(|x| x.id == *id)
                    .map_or(id.clone(), |x| format!("{} ({})", x.family.label(), x.id)),
            })
        });
        if core.status.encoders_ready && !list.iter().any(|e| e.codec == v.codec && e.usable()) {
            ui.colored_label(theme::WARNING, tr("video.no_encoder"));
        } else if core.status.encoders_ready
            && !list.iter().any(|e| e.codec == v.codec && e.usable() && e.family.hardware())
        {
            ui.colored_label(theme::WARNING, tr("video.software"));
        }
        if let Some(o) = core.status.outputs.first() {
            ui.label(theme::muted(format!("{}: {} · {}", tr("video.active"), o.encoder, o.path)));
        }
        if ui.button(tr("video.detect")).clicked() {
            core.encoders.clear();
            core.backend.send(Command::DetectEncoders);
        }
    });
}

pub fn storage_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.storage"), |ui| {
        folder_row(ui, core);
        let s = &mut core.settings;
        theme::row(ui, tr("storage.template"), tr("storage.template_hint"), |ui| {
            ui.add(TextEdit::singleline(&mut s.storage.template).desired_width(230.0));
        });
        theme::row(ui, tr("storage.min_free"), "", |ui| {
            ui.add(
                DragValue::new(&mut s.storage.min_free_mb).range(200..=1_000_000).suffix(" MB").speed(10.0),
            );
        });
        theme::row(ui, tr("video.container"), "", |ui| {
            let codec = s.video.codec;
            let ok: Vec<_> = Container::ALL.iter().copied().filter(|c| c.supports_video(codec)).collect();
            theme::combo(ui, "container", &mut s.video.container, &ok, |c| c.ext().to_uppercase())
        });
    });
}

pub fn folder_row(ui: &mut Ui, core: &mut Core) {
    let root = core.library_root();
    theme::row(ui, tr("storage.folder"), &root.display().to_string(), |ui| {
        if ui.button(tr("common.change")).clicked()
            && let Some(d) = rfd::FileDialog::new().set_directory(&root).pick_folder()
        {
            core.settings.storage.library = Some(d);
        }
        if core.settings.storage.library.is_some() && ui.button(tr("common.default")).clicked() {
            core.settings.storage.library = None;
        }
    });
}

pub fn advanced_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.advanced"), |ui| {
        let s = &mut core.settings;
        theme::row(ui, tr("video.keyframe"), tr("video.keyframe_hint"), |ui| {
            ui.add(DragValue::new(&mut s.video.keyframe_secs).range(0.25..=10.0).speed(0.05).suffix(" s"))
        });
        theme::row(ui, tr("video.b_frames"), "", |ui| {
            ui.add(DragValue::new(&mut s.video.b_frames).range(0..=4))
        });
        theme::row(ui, tr("audio.codec"), "", |ui| {
            let c = s.video.container;
            let ok: Vec<_> = AudioCodec::ALL.iter().copied().filter(|a| c.supports_audio(*a)).collect();
            theme::combo(ui, "acodec", &mut s.audio.codec, &ok, |c| c.label().into())
        });
        theme::row(ui, tr("audio.bitrate"), "", |ui| {
            theme::combo(ui, "abr", &mut s.audio.bitrate_kbps, &[96, 128, 160, 192, 256, 320], |b| {
                format!("{b} kbps")
            })
        });
        theme::row(ui, tr("audio.rate"), "", |ui| {
            theme::combo(ui, "asr", &mut s.audio.sample_rate, &[44_100, 48_000], |b| format!("{b} Hz"))
        });
        theme::row(ui, tr("audio.offset"), tr("audio.offset_hint"), |ui| {
            ui.add(DragValue::new(&mut s.audio.microphone.offset_ms).range(-2000..=2000).suffix(" ms"));
        });
        let r = &mut s.recording;
        theme::row(ui, tr("recording.countdown"), "", |ui| {
            ui.add(DragValue::new(&mut r.countdown_secs).range(0..=60).suffix(" s"))
        });
        theme::row(ui, tr("recording.stop_after"), tr("recording.zero"), |ui| {
            ui.add(DragValue::new(&mut r.stop_after_secs).range(0..=86_400).suffix(" s"))
        });
        theme::row(ui, tr("recording.split_time"), tr("recording.zero"), |ui| {
            ui.add(DragValue::new(&mut r.split_secs).range(0..=86_400).suffix(" s"))
        });
        theme::row(ui, tr("recording.split_size"), tr("recording.zero"), |ui| {
            ui.add(DragValue::new(&mut r.split_mb).range(0..=1_000_000).suffix(" MB"))
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragged_monitors_snap_to_neighbours() {
        let a = Area { x: 0, y: 0, width: 1920, height: 1080 };
        let b = Area { x: 1950, y: 25, width: 1280, height: 1024 };
        assert_eq!(snap(b, &[a]), (1920, 0));
        assert_eq!(snap(Area { x: 3000, y: 700, ..b }, &[a]), (3000, 700));
    }
}
