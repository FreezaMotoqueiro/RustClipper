//! Paleta, tipografia e componentes visuais.

use eframe::egui::{self, *};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x0A, 0x0A, 0x0A);
pub const BG2: Color32 = Color32::from_rgb(0x10, 0x10, 0x10);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0D);
pub const CARD: Color32 = Color32::from_rgb(0x17, 0x17, 0x17);
pub const HOVER: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
pub const BORDER: Color32 = Color32::from_rgb(0x29, 0x29, 0x29);
pub const TEXT: Color32 = Color32::from_rgb(0xF2, 0xF2, 0xF2);
pub const MUTED: Color32 = Color32::from_rgb(0xA3, 0xA3, 0xA3);
pub const ACCENT: Color32 = Color32::from_rgb(0xC2, 0x4B, 0x4B);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xD6, 0x5C, 0x5C);
pub const RECORDING: Color32 = Color32::from_rgb(0xFF, 0x45, 0x45);
pub const SUCCESS: Color32 = Color32::from_rgb(0x4C, 0xAF, 0x75);
pub const WARNING: Color32 = Color32::from_rgb(0xE8, 0xAE, 0x44);

pub fn apply(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        ("inter", &include_bytes!("../assets/Inter-Regular.otf")[..]),
        ("inter-semibold", &include_bytes!("../assets/Inter-SemiBold.otf")[..]),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
    }
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |first: &str| {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Name("bold".into()), with("inter-semibold"));
    fonts.families.insert(FontFamily::Proportional, with("inter"));
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);

    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        *v = Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = BG2;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = 10.0.into();
        v.menu_corner_radius = 8.0.into();
        v.extreme_bg_color = Color32::from_rgb(0x0C, 0x0C, 0x0C);
        v.faint_bg_color = BG2;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = ACCENT_HOVER;
        v.warn_fg_color = WARNING;
        v.error_fg_color = RECORDING;
        v.slider_trailing_fill = true;
        for (w, bg, line) in [
            (&mut v.widgets.noninteractive, CARD, BORDER),
            (&mut v.widgets.inactive, HOVER, BORDER),
            (
                &mut v.widgets.hovered,
                Color32::from_rgb(0x2A, 0x2A, 0x2A),
                Color32::from_rgb(0x44, 0x44, 0x44),
            ),
            (&mut v.widgets.active, Color32::from_rgb(0x30, 0x30, 0x30), ACCENT),
            (&mut v.widgets.open, HOVER, ACCENT),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, TEXT);
            w.corner_radius = 6.0.into();
            w.expansion = 0.0;
        }
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 180.0;
        s.spacing.combo_width = 190.0;
        s.animation_time = 0.1;
        s.text_styles.insert(TextStyle::Heading, FontId::new(24.0, FontFamily::Name("bold".into())));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    });
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("bold".into())))
}
pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED)
}

/// Título da página com uma frase de apoio.
pub fn header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.heading(title);
    if !subtitle.is_empty() {
        ui.label(muted(subtitle));
    }
    ui.add_space(8.0);
}

pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(10.0)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(bold(title, 14.5));
                ui.add_space(4.0);
            }
            add(ui)
        })
        .inner
}

/// Linha de configuração: rótulo à esquerda, controle à direita.
pub fn row<R>(ui: &mut Ui, label: &str, hint: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let out = ui
        .horizontal(|ui| {
            let half = (ui.available_width() * 0.45).clamp(120.0, 340.0);
            ui.allocate_ui_with_layout(vec2(half, 30.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(half);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(6.0);
                ui.add(Label::new(label).wrap());
                if !hint.is_empty() {
                    ui.add(Label::new(muted(hint).size(11.5)).wrap());
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), add).inner
        })
        .inner;
    ui.add_space(2.0);
    out
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (state, c) in [(&mut w.inactive, ACCENT), (&mut w.hovered, ACCENT_HOVER), (&mut w.active, ACCENT)]
        {
            state.weak_bg_fill = c;
            state.bg_stroke = Stroke::NONE;
        }
        ui.add(Button::new(bold(text, 13.5).color(Color32::WHITE)))
    })
    .inner
}

pub fn icon_button(ui: &mut Ui, i: Icon, label: &str, width: f32) -> Response {
    let r = ui.add(Button::new("").min_size(vec2(width, 30.0)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    icon(ui.painter(), Rect::from_center_size(r.rect.center(), Vec2::splat(15.0)), i, TEXT);
    r.on_hover_text(label)
}

pub fn icon_toggle(ui: &mut Ui, i: Icon, label: &str, on: &mut bool) {
    let r = icon_button(ui, i, label, 36.0);
    if r.clicked() {
        *on = !*on;
    }
    if *on {
        ui.painter().rect_stroke(r.rect, 6.0, Stroke::new(1.5, ACCENT_HOVER), StrokeKind::Inside);
    }
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));
    let t = ui.ctx().animate_bool(r.id, *on);
    let off = if r.hovered() { Color32::from_gray(0x44) } else { Color32::from_gray(0x36) };
    let mut fill = off.lerp_to_gamma(if r.hovered() { ACCENT_HOVER } else { ACCENT }, t);
    if !ui.is_enabled() {
        fill = fill.gamma_multiply(0.5);
    }
    let p = ui.painter();
    p.rect_filled(rect, 11.0, fill);
    if r.has_focus() {
        p.rect_stroke(rect.expand(2.0), 13.0, Stroke::new(1.0, TEXT), StrokeKind::Outside);
    }
    p.circle_filled(
        pos2(egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t), rect.center().y),
        8.0,
        TEXT,
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn toggle_row(ui: &mut Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    row(ui, label, hint, |ui| toggle(ui, on, label).changed())
}

/// Lista de opções; `name` traduz cada valor.
pub fn combo<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    options: &[T],
    name: impl Fn(&T) -> String,
) -> bool {
    let before = value.clone();
    ComboBox::from_id_salt(id).selected_text(name(value)).show_ui(ui, |ui| {
        for o in options {
            ui.selectable_value(value, o.clone(), name(o));
        }
    });
    *value != before
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 5.0, color);
}

pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| ui.label(RichText::new(text).color(color).size(11.5)));
}

/// Combinação de teclas desenhada como teclas.
pub fn keys(ui: &mut Ui, combo: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut parts: Vec<&str> = combo.split('+').collect();
        if ui.layout().prefer_right_to_left() {
            parts.reverse();
        }
        for k in parts {
            Frame::new()
                .fill(HOVER)
                .stroke(Stroke::new(1.0, Color32::from_gray(0x40)))
                .corner_radius(4.0)
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| ui.label(RichText::new(k).size(11.5)));
        }
    });
}

pub fn bar(ui: &mut Ui, fraction: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let r = height / 2.0;
    ui.painter().rect_filled(rect, r, HOVER);
    let mut f = rect;
    f.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    if f.width() > 1.0 {
        ui.painter().rect_filled(f, r, color);
    }
}

/// Número em destaque com legenda.
pub fn stat(ui: &mut Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(muted(label).size(11.5));
        ui.label(bold(value, 15.0));
    });
}

/// Colunas de mesma largura com quebra conforme o espaço disponível.
pub fn stats(ui: &mut Ui, min: f32, items: &[(&str, String)]) {
    let cols = ((ui.available_width() / min) as usize).clamp(1, items.len().max(1));
    for line in items.chunks(cols) {
        ui.columns(cols, |c| {
            for (ui, (l, v)) in c.iter_mut().zip(line) {
                stat(ui, l, v);
            }
        });
        ui.add_space(4.0);
    }
}

/// Área de mensagem quando não há conteúdo.
pub fn empty(ui: &mut Ui, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(36.0);
        ui.label(bold(title, 16.0));
        ui.label(muted(hint));
        ui.add_space(36.0);
    });
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Icon {
    Home,
    Capture,
    Replay,
    Gallery,
    Editor,
    Games,
    Performance,
    Settings,
    Diagnostics,
    About,
    Play,
    Pause,
    Previous,
    Next,
    Loop,
    Volume,
    Muted,
    Fullscreen,
    Refresh,
    Close,
    Lock,
}

/// Ícones de traço, desenhados em uma grade de 18 pontos.
pub fn icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width() / 18.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    let st = Stroke::new(1.5 * s, color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), st));
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), 2.0 * s, st, StrokeKind::Middle);
    };
    let arc = |cx: f32, cy: f32, r: f32, a: f32, b: f32| {
        let pts = (0..=20)
            .map(|i| a + (b - a) * i as f32 / 20.0)
            .map(|t| at(cx + r * t.to_radians().cos(), cy + r * t.to_radians().sin()))
            .collect();
        p.add(Shape::line(pts, st));
    };
    let fill = |pts: &[(f32, f32)]| {
        let pts = pts.iter().map(|(x, y)| at(*x, *y)).collect();
        p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    };
    match icon {
        Icon::Home => {
            line(&[(1.5, 9.0), (9.0, 2.5), (16.5, 9.0)]);
            line(&[(3.8, 7.5), (3.8, 15.5), (14.2, 15.5), (14.2, 7.5)]);
        }
        Icon::Capture => {
            frame(1.5, 3.0, 16.5, 12.5);
            line(&[(6.0, 15.8), (12.0, 15.8)]);
            p.circle_filled(at(9.0, 7.75), 2.0 * s, color);
        }
        Icon::Replay => {
            arc(9.0, 9.5, 6.5, -150.0, 150.0);
            line(&[(1.8, 3.2), (3.3, 6.6), (7.0, 5.8)]);
            line(&[(9.0, 5.8), (9.0, 9.8), (11.8, 11.2)]);
        }
        Icon::Gallery => {
            for (x, y) in [(2.0, 2.0), (10.3, 2.0), (2.0, 10.3), (10.3, 10.3)] {
                frame(x, y, x + 5.7, y + 5.7);
            }
        }
        Icon::Editor => {
            line(&[(5.5, 11.8), (14.5, 2.5)]);
            line(&[(12.5, 11.8), (3.5, 2.5)]);
            p.circle_stroke(at(4.2, 13.6), 2.2 * s, st);
            p.circle_stroke(at(13.8, 13.6), 2.2 * s, st);
        }
        Icon::Games => {
            frame(1.5, 5.0, 16.5, 14.0);
            line(&[(5.0, 9.5), (8.4, 9.5)]);
            line(&[(6.7, 7.8), (6.7, 11.2)]);
            p.circle_filled(at(11.2, 10.6), 1.1 * s, color);
            p.circle_filled(at(13.4, 8.4), 1.1 * s, color);
        }
        Icon::Performance => {
            line(&[(1.5, 10.0), (5.0, 10.0), (7.0, 4.0), (10.5, 14.5), (12.7, 8.5), (16.5, 8.5)]);
        }
        Icon::Settings => {
            for (y, x) in [(4.0, 11.5), (9.0, 6.0), (14.0, 12.5)] {
                line(&[(1.5, y), (16.5, y)]);
                p.circle_filled(at(x, y), 2.3 * s, color);
            }
        }
        Icon::Diagnostics => {
            frame(3.0, 1.8, 15.0, 16.2);
            line(&[(6.0, 6.0), (12.0, 6.0)]);
            line(&[(6.0, 9.0), (12.0, 9.0)]);
            line(&[(6.0, 12.0), (9.5, 12.0)]);
        }
        Icon::About => {
            p.circle_stroke(at(9.0, 9.0), 7.0 * s, st);
            line(&[(9.0, 8.2), (9.0, 12.6)]);
            p.circle_filled(at(9.0, 5.6), 1.0 * s, color);
        }
        Icon::Play => fill(&[(5.0, 2.5), (15.5, 9.0), (5.0, 15.5)]),
        Icon::Pause => {
            fill(&[(4.0, 3.0), (7.5, 3.0), (7.5, 15.0), (4.0, 15.0)]);
            fill(&[(10.5, 3.0), (14.0, 3.0), (14.0, 15.0), (10.5, 15.0)]);
        }
        Icon::Previous => {
            fill(&[(13.0, 3.5), (13.0, 14.5), (5.5, 9.0)]);
            line(&[(4.0, 3.5), (4.0, 14.5)]);
        }
        Icon::Next => {
            fill(&[(5.0, 3.5), (12.5, 9.0), (5.0, 14.5)]);
            line(&[(14.0, 3.5), (14.0, 14.5)]);
        }
        Icon::Loop => {
            line(&[(2.5, 9.0), (2.5, 5.0), (13.5, 5.0)]);
            line(&[(15.5, 9.0), (15.5, 13.0), (4.5, 13.0)]);
            fill(&[(12.5, 2.0), (16.0, 5.0), (12.5, 8.0)]);
            fill(&[(5.5, 10.0), (2.0, 13.0), (5.5, 16.0)]);
        }
        Icon::Volume | Icon::Muted => {
            fill(&[(1.5, 6.5), (4.5, 6.5), (4.5, 11.5), (1.5, 11.5)]);
            fill(&[(4.5, 6.5), (8.5, 2.8), (8.5, 15.2), (4.5, 11.5)]);
            if icon == Icon::Muted {
                line(&[(11.5, 6.5), (16.5, 11.5)]);
                line(&[(16.5, 6.5), (11.5, 11.5)]);
            } else {
                arc(8.5, 9.0, 3.6, -45.0, 45.0);
                arc(8.5, 9.0, 7.0, -45.0, 45.0);
            }
        }
        Icon::Fullscreen => {
            for (x, y, dx, dy) in [
                (2.5, 2.5, 4.0, 4.0),
                (15.5, 2.5, -4.0, 4.0),
                (2.5, 15.5, 4.0, -4.0),
                (15.5, 15.5, -4.0, -4.0),
            ] {
                line(&[(x + dx, y), (x, y), (x, y + dy)]);
            }
        }
        Icon::Refresh => {
            arc(9.0, 9.0, 6.2, -20.0, 280.0);
            fill(&[(9.0, 0.2), (13.6, 2.9), (9.0, 5.6)]);
        }
        Icon::Close => {
            line(&[(4.5, 4.5), (13.5, 13.5)]);
            line(&[(13.5, 4.5), (4.5, 13.5)]);
        }
        Icon::Lock => {
            fill(&[(3.5, 8.0), (14.5, 8.0), (14.5, 16.0), (3.5, 16.0)]);
            arc(9.0, 7.0, 3.6, -180.0, 0.0);
        }
    }
}
