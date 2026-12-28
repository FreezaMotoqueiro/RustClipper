//! Miniaturas da biblioteca: faixa de clipes recentes e cartões da galeria.

use super::media::{Act, Media};
use crate::core::{Core, Page};
use crate::pages::{date, paint_fit};
use crate::theme::{self, Icon};
use eframe::egui::*;
use rustclipper_core::estimate::clock;
use rustclipper_core::i18n::tr;
use rustclipper_library::{Item, Query};

const GAP: f32 = 8.0;

/// Os vídeos mais recentes, tantos quantos couberem na altura disponível.
pub fn recent(ui: &mut Ui, core: &mut Core, media: &mut Media) {
    let area = ui.available_rect_before_wrap();
    let h = area.height().clamp(48.0, 220.0);
    let w = (h * 16.0 / 9.0).floor();
    let count = (((area.width() + GAP) / (w + GAP)).round() as usize).clamp(1, 24);
    let items = latest(ui, core, count);
    if items.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space((area.height() / 2.0 - 24.0).max(0.0));
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(theme::bold(tr("clips.empty"), theme::size::BODY));
            ui.label(theme::muted(tr("clips.empty_hint")));
        });
        return;
    }
    // Encosta nas duas bordas, como uma grade, quando a faixa está cheia.
    let spare = area.width() - count as f32 * w - (count - 1) as f32 * GAP;
    let w = if items.len() == count { w + spare / count as f32 } else { w };
    let h = h.min(w * 9.0 / 16.0);
    let mut act = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for item in &items {
            let (rect, r) = place(ui, item, vec2(w, h));
            thumb(ui, core, item, rect, &r, false);
            let r = r.on_hover_text(format!("{}\n{} · {}", item.file_name(), item.game, date(item.created)));
            if r.clicked() {
                act = Some((Act::Open, item.clone()));
            }
            if let Some(a) = Media::context(&r, item, true) {
                act = Some((a, item.clone()));
            }
        }
    });
    if let Some((a, item)) = act {
        media.act(core, a, vec![item]);
    }
}

fn latest(ui: &Ui, core: &Core, count: usize) -> Vec<Item> {
    let (id, key) = (Id::unique("recent"), (core.library_revision, count));
    if let Some((k, v)) = ui.data(|d| d.get_temp::<((u64, usize), Vec<Item>)>(id))
        && k == key
    {
        return v;
    }
    let q = Query { videos: true, ..Default::default() };
    let v = core.library.list(&q, 0, count).unwrap_or_default();
    ui.data_mut(|d| d.insert_temp(id, (key, v.clone())));
    v
}

/// Miniatura 16:9 com duração e marcas. O frame nunca é distorcido.
pub fn thumb(ui: &Ui, core: &mut Core, item: &Item, rect: Rect, r: &Response, selected: bool) {
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, item.file_name()));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    p.rect_filled(rect, theme::radius::THUMB, Color32::BLACK);
    match core.thumbs.get(item) {
        Some(t) => {
            paint_fit(ui, rect, &t, true);
        }
        None => {
            let at = Rect::from_center_size(rect.center(), Vec2::splat(24.0));
            theme::icon(p, at, Icon::Clips, theme::BORDER);
        }
    }
    let hot = r.hovered() || r.has_focus();
    if hot && item.duration > 0 {
        p.circle_filled(rect.center(), 18.0, Color32::from_black_alpha(170));
        let at = Rect::from_center_size(rect.center() + vec2(1.0, 0.0), Vec2::splat(18.0));
        theme::icon(p, at, Icon::Play, theme::TEXT);
    }
    let (line, width) = match (selected, hot) {
        (true, _) => (theme::ACCENT, 2.0),
        (_, true) => (theme::MUTED, 1.0),
        _ => (theme::BORDER, 1.0),
    };
    p.rect_stroke(rect, theme::radius::THUMB, Stroke::new(width, line), StrokeKind::Inside);
    if item.duration > 0 {
        let text = clock(item.duration as f64 / 1e9);
        let g = p.layout_no_wrap(text, FontId::proportional(theme::size::SMALL), theme::TEXT);
        let size = g.size() + vec2(26.0, 6.0);
        let b = Rect::from_min_size(rect.right_bottom() - size - Vec2::splat(5.0), size);
        p.rect_filled(b, 3.0, Color32::from_black_alpha(190));
        let play = Rect::from_center_size(pos2(b.left() + 11.0, b.center().y), Vec2::splat(9.0));
        theme::icon(p, play, Icon::Play, theme::TEXT);
        p.galley(pos2(b.left() + 20.0, b.center().y - g.size().y / 2.0), g, theme::TEXT);
    }
    let mut corner = rect.left_top() + vec2(5.0, 5.0);
    for (on, icon) in [(item.favorite, Icon::Star), (item.protected, Icon::Lock)] {
        if on {
            let b = Rect::from_min_size(corner, Vec2::splat(20.0));
            p.rect_filled(b, 3.0, Color32::from_black_alpha(190));
            theme::icon(p, b.shrink(4.0), icon, theme::WARNING);
            corner.x += 23.0;
        }
    }
}

/// Reserva o espaço de um item com uma identidade que é só dele. A automática
/// muda quando algo aparece antes na página, como a barra de seleção, e com ela
/// se perdiam o menu recém-aberto e o segundo clique de um clique duplo.
pub fn place(ui: &mut Ui, item: &Item, size: Vec2) -> (Rect, Response) {
    let (_, rect) = ui.allocate_space(size);
    let r = ui.interact(rect, Id::unique(("media", item.id)), Sense::click());
    (rect, r)
}

/// Miniatura com nome, jogo e data.
pub fn tile(ui: &mut Ui, core: &mut Core, item: &Item, w: f32, selected: bool) -> Response {
    let (rect, r) = place(ui, item, vec2(w, tile_height(w)));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let img = Rect::from_min_size(rect.min, vec2(w, w * 9.0 / 16.0));
    thumb(ui, core, item, img, &r, selected);
    let text = |y: f32, s: String, size: f32, color: Color32| {
        let g = WidgetText::from(RichText::new(s).size(size).color(color)).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            w - 4.0,
            TextStyle::Body,
        );
        ui.painter().galley(pos2(rect.left() + 2.0, y), g, color);
    };
    text(img.bottom() + 6.0, item.file_name(), theme::size::SECONDARY, theme::TEXT);
    let info = format!("{} · {}", item.game, date(item.created));
    text(img.bottom() + 24.0, info, theme::size::SMALL, theme::MUTED);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn tile_height(w: f32) -> f32 {
    w * 9.0 / 16.0 + 42.0
}

/// Abre a galeria completa.
pub fn see_all(ui: &mut Ui, core: &mut Core) {
    if theme::link(ui, tr("clips.all"), true).clicked() {
        core.page = Page::Gallery;
    }
}
