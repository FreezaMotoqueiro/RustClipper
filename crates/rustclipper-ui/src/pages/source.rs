//! Escolha do que capturar: seletor compacto e janela de opções da fonte.

use crate::core::{Core, name};
use crate::theme::{self, Icon, Tone, size};
use eframe::egui::{Rect, *};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::{Rect as Area, *};
use rustclipper_engine::protocol::Command;
use std::time::{Duration, Instant};

fn multiple(m: SourceMode) -> bool {
    matches!(m, SourceMode::SeparateMonitors | SourceMode::CombinedMonitors)
}

fn monitor_name(core: &Core, id: &str) -> Option<String> {
    let i = core.monitors.iter().position(|m| m.id == id)?;
    let m = &core.monitors[i];
    Some(format!("{} {} ({} × {})", tr("source.monitor"), i + 1, m.width, m.height))
}

fn options_id() -> Id {
    Id::unique("source-options")
}

/// Tipo e dispositivo, para o painel esquerdo.
pub fn pick(ui: &mut Ui, core: &mut Core) {
    let wayland = core.is_wayland();
    ui.label(theme::bold(tr("capture.source"), size::SECTION));
    let mode = core.settings.capture.mode;
    let mut kinds = vec![
        (Icon::Capture, tr("source.monitor"), SourceMode::Monitor),
        (Icon::Window, tr("source.window"), SourceMode::Window),
    ];
    // No Wayland a região é recortada pelo próprio seletor do sistema.
    if !wayland {
        kinds.push((Icon::Region, tr("source.region"), SourceMode::Region));
    }
    if core.monitors.len() > 1 || multiple(mode) {
        kinds.push((Icon::Monitors, tr("source.multiple"), SourceMode::SeparateMonitors));
    }
    let on = kinds.iter().position(|k| k.2 == mode || (multiple(k.2) && multiple(mode))).unwrap_or(0);
    let items: Vec<_> = kinds.iter().map(|k| (Some(k.0), k.1)).collect();
    if let Some(n) = theme::segmented(ui, &items, on) {
        core.settings.capture.mode = kinds[n].2;
        core.backend.refresh_sources();
    }
    if wayland {
        let w = ui.available_width();
        let r = theme::action(ui, Tone::Secondary, None, tr("source.select"), vec2(w, size::CONTROL));
        if r.on_hover_text(tr("capture.wayland")).clicked() {
            // Durante uma captura a escolha a reinicia; parada, só abre a prévia.
            let live = !core.status.outputs.is_empty();
            core.backend.send(if live { Command::ChooseSource } else { Command::OpenSource });
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        // No assistente, as mesmas opções já estão logo abaixo.
        let more = core.settings.first_run_done;
        let side = if more { size::CONTROL + 6.0 } else { 0.0 };
        ui.spacing_mut().combo_width = ui.available_width() - side;
        match core.settings.capture.mode {
            SourceMode::Window => window_picker(ui, core),
            SourceMode::Region => {
                let r = core.settings.capture.region;
                let text = if r.width == 0 || r.height == 0 {
                    tr("source.region_pick").to_string()
                } else {
                    format!("{} × {} ({}, {})", r.width, r.height, r.x, r.y)
                };
                let w = vec2(ui.spacing().combo_width, size::CONTROL);
                if theme::action(ui, Tone::Secondary, None, &text, w).clicked() {
                    ui.data_mut(|d| d.insert_temp(options_id(), true));
                }
            }
            m if multiple(m) => monitors(ui, core),
            _ => monitor(ui, core),
        }
        let b = Vec2::splat(size::CONTROL);
        if more && theme::icon_state(ui, Icon::More, tr("source.options"), b, false).clicked() {
            core.backend.refresh_sources();
            ui.data_mut(|d| d.insert_temp(options_id(), true));
        }
    });
}

fn monitor(ui: &mut Ui, core: &mut Core) {
    let current = core.selected_monitors().first().map(|m| m.id.clone());
    let text = current.as_deref().and_then(|id| monitor_name(core, id));
    let text = text.unwrap_or_else(|| tr("capture.no_monitors").into());
    let r = theme::dropdown(ui, "monitor", &text, |ui| {
        for m in &core.monitors {
            let label = monitor_name(core, &m.id).unwrap_or_default();
            let r = ui.selectable_label(current.as_deref() == Some(&m.id), label);
            if r.on_hover_text(monitor_details(m)).clicked() {
                core.settings.capture.monitors = vec![m.id.clone()];
            }
        }
    });
    r.on_hover_text(core.selected_monitors().first().map_or(String::new(), |m| monitor_details(m)));
}

/// Vários monitores: quais entram e se viram um vídeo só.
fn monitors(ui: &mut Ui, core: &mut Core) {
    let picked: Vec<String> = core.selected_monitors().iter().map(|m| m.id.clone()).collect();
    let text = tr_with("source.count", &[("n", &picked.len().to_string())]);
    theme::dropdown(ui, "monitors", &text, |ui| {
        for m in [SourceMode::SeparateMonitors, SourceMode::CombinedMonitors] {
            ui.radio_value(&mut core.settings.capture.mode, m, name("source", &m))
                .on_hover_text(name("source_hint", &m));
        }
        ui.separator();
        for m in &core.monitors {
            let mut on = picked.contains(&m.id);
            if ui.checkbox(&mut on, monitor_name(core, &m.id).unwrap_or_default()).changed() {
                core.settings.capture.monitors = toggled(&picked, &m.id);
            }
        }
    });
}

/// Inclui ou retira um monitor da seleção, que nunca fica vazia.
fn toggled(picked: &[String], id: &str) -> Vec<String> {
    let mut ids = picked.to_vec();
    match ids.iter().position(|x| x == id) {
        Some(at) if ids.len() > 1 => {
            ids.remove(at);
        }
        Some(_) => {}
        None => ids.push(id.into()),
    }
    ids
}

/// Janela com a disposição dos monitores, a região e as opções da fonte.
pub fn dialogs(ui: &mut Ui, core: &mut Core) {
    identify(ui, core);
    if !ui.data(|d| d.get_temp(options_id()).unwrap_or(false)) {
        return;
    }
    let mut close = false;
    let m = theme::modal("source-dialog").show(ui.ctx(), |ui| {
        ui.set_width((ui.ctx().content_rect().width() - 80.0).min(640.0));
        ui.spacing_mut().item_spacing.y = 10.0;
        theme::dialog_title(ui, tr("source.options"));
        options(ui, core);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = theme::primary(ui, tr("common.close")).clicked();
        });
    });
    if close || m.should_close() {
        ui.data_mut(|d| d.insert_temp(options_id(), false));
    }
}

/// Todas as opções da fonte; usada também pelo assistente.
pub fn options(ui: &mut Ui, core: &mut Core) {
    let mode = core.settings.capture.mode;
    ui.label(theme::muted(name("source_hint", &mode)));
    if mode != SourceMode::Window {
        layout(ui, core);
    }
    if mode == SourceMode::Region {
        region(ui, core);
    }
    ui.horizontal(|ui| {
        if ui.button(tr("capture.refresh")).clicked() {
            core.backend.refresh_sources();
        }
        if mode != SourceMode::Window && ui.button(tr("capture.identify")).clicked() {
            ui.data_mut(|d| d.insert_temp(Id::unique("identify"), Instant::now()));
        }
    });
    theme::toggle_row(ui, tr("capture.cursor"), "", &mut core.settings.capture.cursor);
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
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(width, 170.0), Sense::hover());
    ui.painter().rect_filled(area, theme::radius::PANEL, theme::BG2);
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
        p.rect_filled(r, theme::radius::INPUT, if on { theme::ACCENT_SUBTLE } else { theme::PANEL2 });
        let line = if on {
            theme::ACCENT
        } else if resp.hovered() {
            theme::MUTED
        } else {
            theme::BORDER
        };
        p.rect_stroke(
            r,
            theme::radius::INPUT,
            Stroke::new(if on { 2.0 } else { 1.0 }, line),
            StrokeKind::Inside,
        );
        let clip = p.with_clip_rect(r);
        clip.text(
            r.center() - vec2(0.0, 10.0),
            Align2::CENTER_CENTER,
            (i + 1).to_string(),
            theme::bold_font(22.0),
            theme::TEXT,
        );
        clip.text(
            r.center() + vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            m.label(),
            FontId::proportional(size::SMALL),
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
            FontId::proportional(11.0),
            theme::MUTED,
        );
        let c = &mut core.settings.capture;
        if resp.clicked() && !wayland {
            if !multi {
                c.monitors = vec![m.id.clone()];
            } else {
                // Parte da seleção efetiva, que pode ser o principal implícito.
                c.monitors = toggled(&primary, &m.id);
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
    let r = theme::dropdown(ui, "window", &text, |ui| {
        for w in &core.windows {
            let label = format!("{}  ({} × {})", w.title, w.width, w.height);
            ui.selectable_value(&mut core.settings.capture.window, Some(w.handle), label);
        }
    });
    if r.clicked() {
        core.backend.refresh_sources();
    }
    r.on_hover_text(text);
}

fn region(ui: &mut Ui, core: &mut Core) {
    let Some(m) = core.selected_monitors().first().map(|m| (m.width, m.height)) else { return };
    let r = &mut core.settings.capture.region;
    if r.width == 0 || r.height == 0 {
        *r = Area { x: 0, y: 0, width: m.0, height: m.1 };
    }
    let k = 260.0 / m.0 as f32;
    let (area, _) = ui.allocate_exact_size(vec2(m.0 as f32, m.1 as f32) * k, Sense::hover());
    ui.painter().rect_filled(area, theme::radius::PANEL, theme::BG2);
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

    #[test]
    fn at_least_one_monitor_stays_selected() {
        let two = ["a".to_string(), "b".to_string()];
        assert_eq!(toggled(&two, "a"), ["b"]);
        assert_eq!(toggled(&two[..1], "a"), ["a"]);
        assert_eq!(toggled(&two[..1], "b"), two);
    }
}
