//! Componentes visuais usados por todas as páginas.

use super::*;

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold_font(size))
}
pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(size::SECONDARY)
}
pub fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(size::SMALL)
}

/// Título da página com uma frase de apoio.
pub fn header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.heading(title);
        if !subtitle.is_empty() {
            ui.label(muted(subtitle));
        }
    });
}

/// Superfície contínua dos painéis principais.
pub fn panel() -> Frame {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, DIVIDER))
        .corner_radius(radius::PANEL)
        .inner_margin(Margin::same(PAD as i8))
}

/// Seção de uma página de ajustes.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    panel()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            if !title.is_empty() {
                ui.label(bold(title, size::SECTION));
                divider(ui);
            }
            add(ui)
        })
        .inner
}

/// Linha horizontal com altura própria, menor que a dos controles.
pub fn line<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = height;
        ui.horizontal(add).inner
    })
    .inner
}

/// Linha fina entre grupos do mesmo painel.
pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, DIVIDER);
}

/// Linha de configuração: rótulo à esquerda, controle à direita.
pub fn row<R>(ui: &mut Ui, label: &str, hint: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let half = (ui.available_width() * 0.5).clamp(120.0, 440.0);
        ui.allocate_ui_with_layout(vec2(half, size::CONTROL), Layout::top_down(Align::Min), |ui| {
            ui.set_width(half);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(8.0);
            ui.add(Label::new(label).wrap());
            if !hint.is_empty() {
                ui.add(Label::new(small(hint)).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), add).inner
    })
    .inner
}

fn text_galley(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    WidgetText::from(RichText::new(text).font(font).color(color)).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        width.max(1.0),
        TextStyle::Body,
    )
}

/// Contorno do elemento com foco do teclado.
fn focus(ui: &Ui, r: &Response, rect: Rect, corner: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect, corner, Stroke::new(1.5, TEXT), StrokeKind::Inside);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Primary,
    Secondary,
}

/// Botão com ícone e texto centralizados.
pub fn action(ui: &mut Ui, tone: Tone, i: Option<Icon>, text: &str, size: Vec2) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let (pressed, hot) = (r.is_pointer_button_down_on(), r.hovered());
    let (fill, line) = match tone {
        Tone::Primary if pressed => (ACCENT_PRESSED, ACCENT_PRESSED),
        Tone::Primary if hot => (ACCENT_FILL_HOVER, ACCENT_HOVER),
        Tone::Primary => (ACCENT, ACCENT),
        Tone::Secondary if pressed => (PRESSED, BORDER_HOVER),
        Tone::Secondary if hot => (HOVER, BORDER_HOVER),
        Tone::Secondary => (PANEL2, BORDER),
    };
    let color = if tone == Tone::Primary { Color32::WHITE } else { TEXT };
    let p = ui.painter();
    p.rect(rect, radius::BUTTON, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    let font = if tone == Tone::Primary { bold_font(size::BODY) } else { FontId::proportional(size::BODY) };
    let lead = if i.is_some() { 26.0 } else { 0.0 };
    let g = text_galley(ui, text, font, color, rect.width() - lead - 16.0);
    let left = rect.center().x - (g.size().x + lead) / 2.0;
    if let Some(i) = i {
        icon(p, Rect::from_center_size(pos2(left + 9.0, rect.center().y), Vec2::splat(18.0)), i, color);
    }
    p.galley(pos2(left + lead, rect.center().y - g.size().y / 2.0), g, color);
    focus(ui, &r, rect, radius::BUTTON);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn natural(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.into(), font, TEXT).size().x
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let w = natural(ui, text, bold_font(size::BODY)) + 32.0;
    action(ui, Tone::Primary, None, text, vec2(w, size::CONTROL))
}

/// Botão do tamanho do conteúdo.
pub fn labeled(ui: &mut Ui, tone: Tone, i: Icon, text: &str) -> Response {
    let w = natural(ui, text, bold_font(size::BODY)) + 26.0 + 28.0;
    action(ui, tone, Some(i), text, vec2(w, size::CONTROL))
}

pub fn icon_button(ui: &mut Ui, i: Icon, label: &str, width: f32) -> Response {
    icon_state(ui, i, label, vec2(width, size::CONTROL), false)
}

/// Botão só com ícone. `on` marca um estado ligado, além da cor.
pub fn icon_state(ui: &mut Ui, i: Icon, label: &str, size: Vec2, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, label));
    let fill = match (r.is_pointer_button_down_on(), r.hovered(), on) {
        (true, ..) => PRESSED,
        (_, true, _) => HOVER,
        (_, _, true) => ACCENT_SUBTLE,
        _ => PANEL2,
    };
    let line = if on {
        ACCENT
    } else if r.hovered() {
        BORDER_HOVER
    } else {
        BORDER
    };
    let p = ui.painter();
    p.rect(rect, radius::BUTTON, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    let side = 18.0_f32.min(rect.height() - 8.0);
    let color = if ui.is_enabled() { TEXT } else { DISABLED };
    icon(p, Rect::from_center_size(rect.center(), Vec2::splat(side)), i, color);
    focus(ui, &r, rect, radius::BUTTON);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label)
}

/// Ícone sem moldura, para barras e cabeçalhos.
pub fn bare_icon(ui: &mut Ui, i: Icon, label: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size::CONTROL), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, label));
    if r.hovered() {
        ui.painter().rect_filled(rect, radius::BUTTON, HOVER);
    }
    let color = if on || r.hovered() { TEXT } else { TEXT2 };
    icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(18.0)), i, color);
    focus(ui, &r, rect, radius::BUTTON);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label)
}

pub fn icon_toggle(ui: &mut Ui, i: Icon, label: &str, on: &mut bool) {
    if icon_state(ui, i, label, vec2(36.0, size::CONTROL), *on).clicked() {
        *on = !*on;
    }
}

/// Ícone solto, só informativo.
pub fn glyph(ui: &mut Ui, i: Icon, side: f32, color: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    icon(ui.painter(), rect, i, color);
    r
}

/// Texto clicável discreto.
pub fn link(ui: &mut Ui, text: &str, arrow: bool) -> Response {
    let font = FontId::proportional(size::SECONDARY);
    let g = ui.painter().layout_no_wrap(text.into(), font, ACCENT_HOVER);
    let w = g.size().x + if arrow { 18.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(w + 8.0, 26.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Link, ui.is_enabled(), text));
    let color = if r.hovered() { TEXT } else { ACCENT_HOVER };
    let p = ui.painter();
    let at = pos2(rect.left() + 4.0, rect.center().y - g.size().y / 2.0);
    let end = at.x + g.size().x;
    p.galley_with_override_text_color(at, g, color);
    if arrow {
        icon(
            p,
            Rect::from_center_size(pos2(end + 10.0, rect.center().y), Vec2::splat(14.0)),
            Icon::ChevronRight,
            color,
        );
    }
    focus(ui, &r, rect, radius::BUTTON);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Aba com linha vermelha embaixo quando selecionada.
pub fn tab(ui: &mut Ui, text: &str, on: bool, size: f32, height: f32) -> Response {
    icon_tab(ui, None, text, on, size, height)
}

pub fn icon_tab(ui: &mut Ui, i: Option<Icon>, text: &str, on: bool, size: f32, height: f32) -> Response {
    let lead = if i.is_some() { 26.0 } else { 0.0 };
    let font = if on { bold_font(size) } else { FontId::proportional(size) };
    // A largura não muda ao selecionar, para as vizinhas não se moverem.
    let w = natural(ui, text, bold_font(size));
    let (rect, r) = ui.allocate_exact_size(vec2(w + lead + 24.0, height), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Tab, ui.is_enabled(), on, text));
    let color = if on || r.hovered() { TEXT } else { TEXT2 };
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 0.0, PANEL);
        let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max);
        p.rect_filled(line, 0.0, ACCENT);
    } else if r.hovered() {
        p.rect_filled(rect, 0.0, PANEL2);
    }
    if let Some(i) = i {
        let at = Rect::from_center_size(rect.left_center() + vec2(21.0, 0.0), Vec2::splat(18.0));
        icon(p, at, i, color);
    }
    p.text(rect.center() + vec2(lead / 2.0, 0.0), Align2::CENTER_CENTER, text, font, color);
    focus(ui, &r, rect, 0.0);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Opções lado a lado ocupando a largura. Devolve a que foi escolhida.
pub fn segmented(ui: &mut Ui, items: &[(Option<Icon>, &str)], on: usize) -> Option<usize> {
    let h = size::CONTROL + 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    // Com pouco espaço, os ícones saem antes de o texto ser cortado.
    let font = FontId::proportional(size::SECONDARY);
    let bare: f32 = items.iter().map(|(_, t)| natural(ui, t, font.clone()) + 12.0).sum();
    let icons = items.iter().all(|(i, _)| i.is_some());
    let show = icons && bare + 22.0 * items.len() as f32 <= rect.width();
    let lead = if show { 22.0 } else { 0.0 };
    let spare = (rect.width() - bare - lead * items.len() as f32) / items.len() as f32;
    let mut picked = None;
    let mut x = rect.left();
    let last = items.len() - 1;
    ui.painter().rect(rect, radius::BUTTON, PANEL2, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    for (n, (i, text)) in items.iter().enumerate() {
        let tw = natural(ui, text, font.clone());
        let w = tw + 12.0 + lead + spare;
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, h));
        x += w;
        let r = ui.interact(cell, ui.scope_id().with(("segment", *text)), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), n == on, *text));
        let p = ui.painter();
        let c = radius::BUTTON as u8;
        let corner = CornerRadius {
            nw: if n == 0 { c } else { 0 },
            sw: if n == 0 { c } else { 0 },
            ne: if n == last { c } else { 0 },
            se: if n == last { c } else { 0 },
        };
        if n == on {
            p.rect_filled(cell, corner, ACCENT);
        } else if r.hovered() {
            p.rect_filled(cell.shrink(1.0), corner, HOVER);
        }
        if n > 0 && n != on && n - 1 != on {
            p.vline(cell.left(), cell.y_range(), Stroke::new(1.0, BORDER));
        }
        let color = if n == on { Color32::WHITE } else { TEXT };
        let g = text_galley(ui, text, font.clone(), color, w - lead - 6.0);
        let left = cell.center().x - (g.size().x + lead) / 2.0;
        if let Some(i) = i.filter(|_| show) {
            let at = Rect::from_center_size(pos2(left + 8.0, cell.center().y), Vec2::splat(16.0));
            icon(p, at, i, color);
        }
        p.galley(pos2(left + lead, cell.center().y - g.size().y / 2.0), g, color);
        focus(ui, &r, cell, radius::BUTTON);
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() && n != on {
            picked = Some(n);
        }
    }
    picked
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));
    let t = ui.ctx().animate_bool(r.id, *on);
    let off = if r.hovered() { BORDER_HOVER } else { Color32::from_gray(0x3A) };
    let mut fill = off.lerp_to_gamma(if r.hovered() { ACCENT_HOVER } else { ACCENT }, t);
    if !ui.is_enabled() {
        fill = fill.gamma_multiply(0.5);
    }
    let p = ui.painter();
    p.rect_filled(rect, 11.0, fill);
    if r.has_focus() {
        p.rect_stroke(rect.expand(2.0), 13.0, Stroke::new(1.5, TEXT), StrokeKind::Outside);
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
    let text = name(value);
    let r = dropdown(ui, id, &text, |ui| {
        for o in options {
            ui.selectable_value(value, o.clone(), name(o));
        }
    });
    r.on_hover_text(text);
    *value != before
}

/// Lista suspensa com o visual dos campos. Usa `spacing.combo_width`.
pub fn dropdown(ui: &mut Ui, id: &str, text: &str, add: impl FnOnce(&mut Ui)) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets.inactive;
        (w.weak_bg_fill, w.bg_fill) = (INPUT, INPUT);
        ui.spacing_mut().button_padding.x = 10.0;
        let menu = ui.ctx().global_style().visuals.clone();
        ComboBox::from_id_salt(id)
            .selected_text(text)
            .truncate()
            .icon(|ui, rect, v, _| {
                let at = Rect::from_center_size(rect.center(), Vec2::splat(13.0));
                icon(ui.painter(), at, Icon::Chevron, v.text_color());
            })
            .height(320.0)
            .show_ui(ui, |ui| {
                *ui.visuals_mut() = menu;
                add(ui);
            })
            .response
    })
    .inner
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, color);
}

pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(radius::BUTTON)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| ui.label(RichText::new(text).color(color).size(size::SMALL)));
}

/// Combinação de teclas desenhada como teclas.
pub fn keys(ui: &mut Ui, combo: &str) {
    let font = FontId::proportional(size::SMALL);
    let caps: Vec<_> =
        combo.split('+').map(|k| ui.painter().layout_no_wrap(k.into(), font.clone(), TEXT2)).collect();
    let width = caps.iter().map(|g| g.size().x + 16.0).sum::<f32>() - 4.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, combo));
    let mut x = rect.left();
    for g in caps {
        let cap = Rect::from_min_size(pos2(x, rect.top()), vec2(g.size().x + 12.0, 22.0));
        ui.painter().rect(cap, radius::INPUT, INPUT, Stroke::new(1.0, BORDER_HOVER), StrokeKind::Inside);
        x = cap.right() + 4.0;
        ui.painter().galley(cap.center() - g.size() / 2.0, g, TEXT2);
    }
}

pub fn bar(ui: &mut Ui, fraction: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let r = 2.0_f32.min(height / 2.0);
    ui.painter().rect_filled(rect, r, HOVER);
    let mut f = rect;
    f.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    if f.width() > 1.0 {
        ui.painter().rect_filled(f, r, color);
    }
}

/// Texto numérico com algarismos de largura fixa: o valor muda sem empurrar os
/// vizinhos. A fonte Inter usa larguras diferentes por algarismo.
pub fn digits(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    let cell = digit_width(ui.painter(), &font);
    let widths: Vec<_> = text
        .chars()
        .map(|c| {
            let g = ui.painter().layout_no_wrap(c.into(), font.clone(), color);
            let w = if c.is_ascii_digit() { cell } else { g.size().x };
            (g, w)
        })
        .collect();
    let size = vec2(widths.iter().map(|g| g.1).sum(), widths.first().map_or(0.0, |g| g.0.size().y));
    let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let mut x = rect.left();
    for (g, w) in widths {
        ui.painter().galley(pos2(x + (w - g.size().x) / 2.0, rect.top()), g, color);
        x += w;
    }
    r
}

fn digit_width(p: &Painter, font: &FontId) -> f32 {
    ('0'..='9').map(|c| p.layout_no_wrap(c.into(), font.clone(), TEXT).size().x).fold(0.0, f32::max)
}

/// Controle deslizante da identidade: trilha fina e marcador branco.
/// `value` vai de 0 a 1. Setas ajustam; com Shift, ajustam mais fino.
pub fn slider(ui: &mut Ui, value: &mut f32, width: f32, label: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 14.0, 4.0));
    let before = *value;
    if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        *value = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
    }
    *value = (*value + arrows(ui, &r) * 0.01).clamp(0.0, 1.0);
    if *value != before {
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *value as f64 * 100.0, label));
    let on = ui.is_enabled();
    let p = ui.painter();
    let x = track.left() + track.width() * *value;
    p.rect_filled(track, 2.0, PRESSED);
    let fill = Rect::from_min_max(track.min, pos2(x, track.bottom()));
    p.rect_filled(fill, 2.0, if on { ACCENT } else { DISABLED });
    let hot = r.hovered() || r.dragged() || r.has_focus();
    p.circle_filled(pos2(x, track.center().y), if hot { 8.0 } else { 7.0 }, if on { TEXT } else { MUTED });
    if r.has_focus() {
        p.circle_stroke(pos2(x, track.center().y), 10.0, Stroke::new(1.5, TEXT));
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// `slider` em qualquer intervalo, sem mostrar o número.
pub fn range(ui: &mut Ui, value: &mut f32, lo: f32, hi: f32, width: f32, label: &str) -> Response {
    let mut t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let r = slider(ui, &mut t, width, label);
    if r.changed() {
        *value = egui::lerp(lo..=hi, t);
    }
    r
}

/// Passos pedidos pelas setas em um controle com foco; Shift divide por cinco.
pub fn arrows(ui: &mut Ui, r: &Response) -> f32 {
    if !r.has_focus() {
        return 0.0;
    }
    // Sem isto, as setas horizontais levariam o foco para o vizinho.
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, ..Default::default() })
    });
    ui.input(|i| {
        let n = i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32;
        if i.modifiers.shift { n / 5.0 } else { n }
    })
}

/// Número com legenda.
pub fn stat(ui: &mut Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(Label::new(small(label)).truncate());
        ui.add(Label::new(bold(value, size::BODY)).truncate()).on_hover_text(value);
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
        ui.add_space(32.0);
        ui.label(bold(title, size::SECTION));
        ui.label(muted(hint));
        ui.add_space(32.0);
    });
}

/// Diálogo central com a margem dos painéis.
pub fn modal(id: &str) -> Modal {
    let frame = Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER_HOVER))
        .corner_radius(radius::DIALOG)
        .inner_margin(Margin::same(PAD as i8));
    Modal::new(Id::unique(id)).frame(frame)
}

/// Itens de menu, mais baixos que os controles das páginas.
pub fn menu(ui: &mut Ui, width: f32) {
    ui.set_min_width(width);
    ui.spacing_mut().interact_size.y = 28.0;
    ui.spacing_mut().button_padding = vec2(10.0, 4.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    // O estilo de menu tira a borda, e com ela somem as caixas desmarcadas.
    ui.visuals_mut().widgets.inactive.bg_fill = PRESSED;
}

/// Cabeçalho de um diálogo.
pub fn dialog_title(ui: &mut Ui, text: &str) {
    ui.label(bold(text, size::SECTION));
    divider(ui);
}
