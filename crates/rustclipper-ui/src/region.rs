//! Seleção de uma área sobre a imagem congelada da tela.
//!
//! Vive em um processo próprio, aberto pelo motor, e só devolve coordenadas em
//! pixels da imagem. Quem recorta é o motor, a partir da imagem original: nada
//! do que é desenhado aqui chega ao arquivo.

use crate::theme::{self, size};
use anyhow::{Result, anyhow};
use eframe::egui::{self, *};
use rustclipper_core::i18n::tr;
use rustclipper_core::settings;
use rustclipper_engine::shot::{Pick, Picked};
use std::sync::{Arc, Mutex};

const TITLE: &str = "RustClipper: seleção de área";
/// Distância em pontos para pegar uma borda.
const REACH: f32 = 7.0;
/// Placas antigas não aceitam texturas do tamanho de vários monitores.
const TILE: u32 = 2048;

/// Lê a imagem da entrada padrão, mostra a seleção e escreve a escolha.
pub fn run() -> Result<()> {
    let (pick, rgba) = Pick::read(&mut std::io::stdin().lock())?;
    let place = pick.place;
    let mut viewport = ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id(rustclipper_core::APP_ID)
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_always_on_top();
    viewport = match place {
        // Fora do controle do gerenciador de janelas, para cobrir todos os
        // monitores e os painéis do X11.
        Some(p) => viewport
            .with_position([p.x as f32, p.y as f32])
            .with_inner_size([p.width as f32, p.height as f32])
            .with_override_redirect(cfg!(target_os = "linux")),
        None => viewport.with_fullscreen(true),
    };
    let answer = Arc::new(Mutex::new(Picked::Cancelled));
    let out = answer.clone();
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(Picker::new(&cc.egui_ctx, pick, &rgba, out)))
        }),
    )
    .map_err(|e| anyhow!("{e}"))?;
    let answer = *answer.lock().map_err(|_| anyhow!("resposta"))?;
    println!("{}", serde_json::to_string(&answer)?);
    Ok(())
}

/// Área em pixels da imagem, com o fim exclusivo.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Area {
    fn between(a: (i32, i32), b: (i32, i32)) -> Self {
        Self { x0: a.0.min(b.0), y0: a.1.min(b.1), x1: a.0.max(b.0), y1: a.1.max(b.1) }
    }

    fn of(r: settings::Rect) -> Self {
        Self { x0: r.x, y0: r.y, x1: r.x + r.width as i32, y1: r.y + r.height as i32 }
    }

    fn rect(self) -> settings::Rect {
        let side = |a: i32, b: i32| (b - a).max(0) as u32;
        settings::Rect {
            x: self.x0,
            y: self.y0,
            width: side(self.x0, self.x1),
            height: side(self.y0, self.y1),
        }
    }

    fn useful(self) -> bool {
        self.x1 - self.x0 > 1 && self.y1 - self.y0 > 1
    }

    /// Parte dentro de `b`; `None` se nada restar.
    fn within(self, b: Self) -> Option<Self> {
        let r = Self {
            x0: self.x0.max(b.x0),
            y0: self.y0.max(b.y0),
            x1: self.x1.min(b.x1),
            y1: self.y1.min(b.y1),
        };
        r.useful().then_some(r)
    }

    /// Move sem mudar de tamanho e sem sair de `b`.
    fn moved(self, dx: i32, dy: i32, b: Self) -> Self {
        let dx = dx.clamp(b.x0 - self.x0, (b.x1 - self.x1).max(b.x0 - self.x0));
        let dy = dy.clamp(b.y0 - self.y0, (b.y1 - self.y1).max(b.y0 - self.y0));
        Self { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }
}

/// O que um arraste faz. Nas bordas, -1 é o início e 1 o fim de cada eixo.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grip {
    Create { from: (i32, i32) },
    Move { from: (i32, i32), start: Area },
    Edge { h: i8, v: i8, start: Area },
}

impl Grip {
    /// O que há sob o ponteiro. `reach` está em pixels da imagem.
    fn at(p: (i32, i32), area: Option<Area>, reach: f32) -> Self {
        let Some(a) = area else { return Self::Create { from: p } };
        let near = |v: i32, edge: i32| (v - edge).abs() as f32 <= reach;
        let inside =
            |v: i32, lo: i32, hi: i32| v as f32 >= lo as f32 - reach && v as f32 <= hi as f32 + reach;
        if !inside(p.0, a.x0, a.x1) || !inside(p.1, a.y0, a.y1) {
            return Self::Create { from: p };
        }
        let side = |v: i32, lo: i32, hi: i32| match (near(v, lo), near(v, hi)) {
            // Em uma área minúscula, vale a borda mais próxima.
            (true, true) => {
                if (v - lo).abs() <= (hi - v).abs() {
                    -1
                } else {
                    1
                }
            }
            (true, false) => -1,
            (false, true) => 1,
            _ => 0,
        };
        match (side(p.0, a.x0, a.x1), side(p.1, a.y0, a.y1)) {
            (0, 0) => Self::Move { from: p, start: a },
            (h, v) => Self::Edge { h, v, start: a },
        }
    }

    fn drag(self, p: (i32, i32), bounds: Area) -> Area {
        let p = (p.0.clamp(bounds.x0, bounds.x1), p.1.clamp(bounds.y0, bounds.y1));
        match self {
            Self::Create { from } => Area::between(from, p),
            Self::Move { from, start } => start.moved(p.0 - from.0, p.1 - from.1, bounds),
            Self::Edge { h, v, start: a } => {
                // Passar da borda oposta inverte a seleção em vez de travar.
                let x = if h < 0 {
                    (p.0, a.x1)
                } else if h > 0 {
                    (a.x0, p.0)
                } else {
                    (a.x0, a.x1)
                };
                let y = if v < 0 {
                    (p.1, a.y1)
                } else if v > 0 {
                    (a.y0, p.1)
                } else {
                    (a.y0, a.y1)
                };
                Area::between((x.0, y.0), (x.1, y.1))
            }
        }
    }

    fn cursor(self) -> CursorIcon {
        match self {
            Self::Create { .. } => CursorIcon::Crosshair,
            Self::Move { .. } => CursorIcon::Move,
            Self::Edge { h: 0, .. } => CursorIcon::ResizeVertical,
            Self::Edge { v: 0, .. } => CursorIcon::ResizeHorizontal,
            Self::Edge { h, v, .. } if h == v => CursorIcon::ResizeNwSe,
            Self::Edge { .. } => CursorIcon::ResizeNeSw,
        }
    }
}

/// Liga os pontos da janela aos pixels da imagem, com as barras que sobram
/// quando as proporções são diferentes.
#[derive(Debug, Clone, Copy)]
struct Fit {
    origin: Pos2,
    /// Pontos por pixel da imagem.
    k: f32,
    view: Area,
}

impl Fit {
    fn new(window: Rect, view: Area) -> Self {
        let r = view.rect();
        let (w, h) = (r.width.max(1) as f32, r.height.max(1) as f32);
        let k = (window.width() / w).min(window.height() / h).max(1e-4);
        Self { origin: window.center() - vec2(w, h) * k / 2.0, k, view }
    }

    fn pixel(&self, p: Pos2) -> (i32, i32) {
        let at = |v: f32, lo: i32, hi: i32| ((v / self.k).round() as i32 + lo).clamp(lo, hi);
        let d = p - self.origin;
        (at(d.x, self.view.x0, self.view.x1), at(d.y, self.view.y0, self.view.y1))
    }

    fn rect(&self, a: Area) -> Rect {
        let at = |x: i32, y: i32| {
            self.origin + vec2((x - self.view.x0) as f32, (y - self.view.y0) as f32) * self.k
        };
        Rect::from_min_max(at(a.x0, a.y0), at(a.x1, a.y1))
    }
}

struct Picker {
    pick: Pick,
    tiles: Vec<(Area, TextureHandle)>,
    /// Monitor mostrado, quando não dá para cobrir todos.
    view: Area,
    area: Option<Area>,
    grip: Option<Grip>,
    placed: u8,
    /// Pedidos de teclado já feitos.
    asked: u8,
    answer: Arc<Mutex<Picked>>,
}

impl Picker {
    fn new(ctx: &Context, pick: Pick, rgba: &[u8], answer: Arc<Mutex<Picked>>) -> Self {
        let mut tiles = vec![];
        for y in (0..pick.height).step_by(TILE as usize) {
            for x in (0..pick.width).step_by(TILE as usize) {
                let (w, h) = (TILE.min(pick.width - x), TILE.min(pick.height - y));
                let mut part = Vec::with_capacity((w * h * 4) as usize);
                for row in y..y + h {
                    let i = (row as usize * pick.width as usize + x as usize) * 4;
                    part.extend_from_slice(&rgba[i..i + w as usize * 4]);
                }
                let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &part);
                let area = Area { x0: x as i32, y0: y as i32, x1: (x + w) as i32, y1: (y + h) as i32 };
                tiles.push((area, ctx.load_texture(format!("t{x}-{y}"), image, TextureOptions::LINEAR)));
            }
        }
        let all = Area { x0: 0, y0: 0, x1: pick.width as i32, y1: pick.height as i32 };
        let view = pick.screens.first().filter(|_| pick.place.is_none()).map_or(all, |s| Area::of(s.1));
        let area = pick.initial.and_then(|r| Area::of(r).within(all));
        Self { pick, tiles, view, area, grip: None, placed: 0, asked: 0, answer }
    }

    fn finish(&self, ctx: &Context, copy: bool, save: bool) {
        let Some(a) = self.area.filter(|a| a.useful()) else { return };
        if let Ok(mut out) = self.answer.lock() {
            *out = Picked::Area { rect: a.rect(), copy, save };
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Põe a janela exatamente sobre a imagem, em pixels físicos. A escala só
    /// é conhecida depois de ela existir, e muda de um monitor para outro.
    fn settle(&mut self, ctx: &Context) {
        // A janela só pode receber o teclado depois de aparecer.
        let focused = ctx.input(|i| i.focused);
        if !focused && self.asked < 40 {
            self.asked += 1;
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            #[cfg(target_os = "linux")]
            if self.pick.place.is_some() {
                rustclipper_platform::focus_window(TITLE);
            }
            #[cfg(not(target_os = "linux"))]
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        let Some(p) = self.pick.place.filter(|_| self.placed < 8) else { return };
        let k = ctx.pixels_per_point();
        let now = ctx.input(|i| i.viewport().inner_rect);
        let want =
            Rect::from_min_size(pos2(p.x as f32, p.y as f32) / k, vec2(p.width as f32, p.height as f32) / k);
        let off =
            now.is_none_or(|n| (n.min - want.min).length() > 0.6 || (n.size() - want.size()).length() > 0.6);
        if off {
            self.placed += 1;
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(want.min));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(want.size()));
            ctx.request_repaint();
        }
    }

    fn keys(&mut self, ctx: &Context) {
        let (escape, enter, copy, save) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.events.contains(&Event::Copy) || i.consume_key(Modifiers::COMMAND, Key::C),
                i.consume_key(Modifiers::COMMAND, Key::S),
            )
        });
        if escape {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if copy || save || enter {
            self.finish(ctx, copy, save);
        }
        let step = ctx.input(|i| {
            let n = if i.modifiers.shift { 10 } else { 1 };
            let k = |a: Key, b: Key| (i.num_presses(b) as i32 - i.num_presses(a) as i32) * n;
            (k(Key::ArrowLeft, Key::ArrowRight), k(Key::ArrowUp, Key::ArrowDown))
        });
        if step != (0, 0)
            && let Some(a) = self.area
        {
            self.area = Some(a.moved(step.0, step.1, self.view));
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.keys(&ctx);
        let window = ui.max_rect();
        let fit = Fit::new(window, self.view);
        let r = ui.interact(window, Id::unique("area"), Sense::click_and_drag());
        let reach = REACH / fit.k;
        // Onde o botão desceu, e não onde o arraste foi reconhecido.
        if r.drag_started()
            && let Some(p) = ctx.input(|i| i.pointer.press_origin())
        {
            self.grip = Some(Grip::at(fit.pixel(p), self.area, reach));
        }
        if let (Some(g), Some(p)) = (self.grip, r.interact_pointer_pos()) {
            self.area = Some(g.drag(fit.pixel(p), self.view));
        }
        if r.drag_stopped() {
            let created = matches!(self.grip.take(), Some(Grip::Create { .. }));
            self.area = self.area.filter(|a| a.useful());
            if created && !self.pick.confirm {
                self.finish(&ctx, false, false);
            }
        }
        // Sempre há como sair só com o mouse.
        if r.secondary_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if r.double_clicked()
            && let (Some(p), Some(a)) = (r.interact_pointer_pos().map(|p| fit.pixel(p)), self.area)
            && (a.x0..=a.x1).contains(&p.0)
            && (a.y0..=a.y1).contains(&p.1)
        {
            self.finish(&ctx, false, false);
        }
        let over = self.grip.or_else(|| Some(Grip::at(fit.pixel(r.hover_pos()?), self.area, reach)));
        ctx.set_cursor_icon(over.map_or(CursorIcon::Crosshair, Grip::cursor));
        self.paint(ui, window, fit);
        if self.grip.is_none() {
            self.toolbar(ui, window, fit);
        }
    }

    fn paint(&self, ui: &Ui, window: Rect, fit: Fit) {
        let p = ui.painter();
        p.rect_filled(window, 0.0, Color32::BLACK);
        let shown = fit.rect(self.view).intersect(window);
        let image = p.with_clip_rect(shown);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        for (a, t) in &self.tiles {
            image.image(t.id(), fit.rect(*a), uv, Color32::WHITE);
        }
        let dim = Color32::from_black_alpha(130);
        let Some(a) = self.area.filter(|a| a.useful()) else {
            p.rect_filled(shown, 0.0, dim);
            return;
        };
        let s = fit.rect(a);
        for r in [
            Rect::from_min_max(shown.min, pos2(shown.right(), s.top())),
            Rect::from_min_max(pos2(shown.left(), s.bottom()), shown.max),
            Rect::from_min_max(pos2(shown.left(), s.top()), s.left_bottom()),
            Rect::from_min_max(s.right_top(), pos2(shown.right(), s.bottom())),
        ] {
            p.rect_filled(r, 0.0, dim);
        }
        p.rect_stroke(s, 0.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Outside);
        let c = s.center();
        for (x, y) in [
            (s.left(), s.top()),
            (c.x, s.top()),
            (s.right(), s.top()),
            (s.left(), c.y),
            (s.right(), c.y),
            (s.left(), s.bottom()),
            (c.x, s.bottom()),
            (s.right(), s.bottom()),
        ] {
            let dot = Rect::from_center_size(pos2(x, y), Vec2::splat(7.0));
            p.rect(dot, 1.0, theme::TEXT, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
        }
        let r = a.rect();
        let text = p.layout_no_wrap(
            format!("{} × {} px", r.width, r.height),
            FontId::proportional(size::SECONDARY),
            theme::TEXT,
        );
        let tag = text.size() + vec2(14.0, 8.0);
        // Acima da seleção; sem espaço, dentro dela.
        let y = if s.top() - tag.y - 8.0 >= window.top() { s.top() - tag.y - 8.0 } else { s.top() + 8.0 };
        let x = s.left().clamp(window.left() + 8.0, (window.right() - tag.x - 8.0).max(window.left()));
        let tag = Rect::from_min_size(pos2(x, y), tag);
        p.rect(tag, theme::radius::BUTTON, theme::BG, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
        p.galley(tag.min + vec2(7.0, 4.0), text, theme::TEXT);
    }

    fn toolbar(&mut self, ui: &mut Ui, window: Rect, fit: Fit) {
        let ctx = ui.ctx().clone();
        let area = self.area.filter(|a| a.useful()).map(|a| fit.rect(a));
        let bar = |id: &str, at: Pos2, pivot: Align2| {
            egui::Area::new(Id::unique(id))
                .order(Order::Foreground)
                .fixed_pos(at)
                .pivot(pivot)
                .constrain_to(window)
        };
        let frame = || {
            egui::Frame::new()
                .fill(theme::BG)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(theme::radius::PANEL)
                .inner_margin(6.0)
        };
        let Some(s) = area else {
            let top = pos2(window.center().x, window.top() + 24.0);
            bar("dica", top, Align2::CENTER_TOP).show(&ctx, |ui| {
                frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        ui.label(tr("region.hint"));
                        ui.add_space(4.0);
                        if self.pick.place.is_none() {
                            for (name, r) in &self.pick.screens {
                                let r = Area::of(*r);
                                if theme::tab(ui, name, self.view == r, size::SECONDARY, 26.0).clicked() {
                                    self.view = r;
                                }
                            }
                        }
                    })
                })
            });
            return;
        };
        // Abaixo da seleção; sem espaço, por dentro da borda inferior.
        let below = s.bottom() + 52.0 <= window.bottom();
        let (y, pivot) = if below {
            (s.bottom() + 10.0, Align2::RIGHT_TOP)
        } else {
            (s.bottom() - 10.0, Align2::RIGHT_BOTTOM)
        };
        bar("botoes", pos2(s.right(), y), pivot).show(&ctx, |ui| {
            frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui.button(tr("common.cancel")).on_hover_text("Esc").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    if ui.button(tr("region.copy")).on_hover_text("Ctrl+C").clicked() {
                        self.finish(&ctx, true, false);
                    }
                    if theme::primary(ui, tr("region.confirm")).on_hover_text("Enter").clicked() {
                        self.finish(&ctx, false, false);
                    }
                })
            })
        });
    }
}

impl eframe::App for Picker {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.settle(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.show(ui));
    }

    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Area = Area { x0: 0, y0: 0, x1: 2560, y1: 1440 };

    fn a(x0: i32, y0: i32, x1: i32, y1: i32) -> Area {
        Area { x0, y0, x1, y1 }
    }

    #[test]
    fn drags_create_move_and_resize() {
        let new = Grip::at((100, 100), None, 5.0);
        assert_eq!(new.drag((40, 300), ALL), a(40, 100, 100, 300), "em qualquer direção");
        assert_eq!(new.drag((9999, -50), ALL), a(100, 0, 2560, 100), "sem sair da imagem");
        let s = Some(a(100, 100, 500, 400));
        let mv = Grip::at((300, 200), s, 5.0);
        assert_eq!(mv.drag((310, 190), ALL), a(110, 90, 510, 390));
        assert_eq!(mv.drag((0, 0), ALL), a(0, 0, 400, 300), "encosta na borda com o mesmo tamanho");
        let corner = Grip::at((503, 398), s, 5.0);
        assert_eq!(corner.cursor(), CursorIcon::ResizeNwSe);
        assert_eq!(corner.drag((600, 450), ALL), a(100, 100, 600, 450));
        assert_eq!(corner.drag((50, 50), ALL), a(50, 50, 100, 100), "inverte");
        let left = Grip::at((98, 250), s, 5.0);
        assert_eq!(
            (left.cursor(), left.drag((120, 0), ALL)),
            (CursorIcon::ResizeHorizontal, a(120, 100, 500, 400))
        );
        assert!(matches!(Grip::at((50, 50), s, 5.0), Grip::Create { .. }), "fora começa outra");
    }

    #[test]
    fn arrows_respect_the_edges() {
        let s = a(0, 5, 100, 105);
        assert_eq!(s.moved(-1, -10, ALL), a(0, 0, 100, 100));
        assert_eq!(s.moved(10, 1, ALL), a(10, 6, 110, 106));
    }

    #[test]
    fn points_become_the_right_pixels_at_any_scale() {
        // 2560x1440 com escala de 125 %: a janela tem 2048x1152 pontos.
        for (w, h) in [(2560.0, 1440.0), (2048.0, 1152.0), (1706.667, 960.0), (1280.0, 720.0)] {
            let f = Fit::new(Rect::from_min_size(Pos2::ZERO, vec2(w, h)), ALL);
            let k = w / 2560.0;
            assert_eq!(f.pixel(pos2(640.0 * k, 360.0 * k)), (640, 360));
            assert_eq!(f.pixel(pos2(w, h)), (2560, 1440));
        }
        // Uma imagem ultrawide em um monitor 16:9 ganha barras em cima e embaixo.
        let wide = a(0, 0, 3440, 1440);
        let f = Fit::new(Rect::from_min_size(Pos2::ZERO, vec2(1720.0, 1000.0)), wide);
        assert_eq!(f.origin, pos2(0.0, 140.0));
        assert_eq!(f.pixel(pos2(860.0, 140.0)), (1720, 0));
        assert_eq!(f.pixel(pos2(860.0, 0.0)), (1720, 0), "a barra não faz parte da imagem");
        // Um dos monitores de uma imagem com vários.
        let second = a(1080, 200, 3640, 1640);
        let f = Fit::new(Rect::from_min_size(Pos2::ZERO, vec2(2560.0, 1440.0)), second);
        assert_eq!(f.pixel(pos2(10.0, 20.0)), (1090, 220));
        assert_eq!(f.rect(second), Rect::from_min_size(Pos2::ZERO, vec2(2560.0, 1440.0)));
    }

    #[test]
    fn a_remembered_area_is_cut_to_the_image() {
        assert_eq!(a(2000, 1000, 3000, 2000).within(ALL), Some(a(2000, 1000, 2560, 1440)));
        assert_eq!(a(3000, 0, 3100, 50).within(ALL), None);
    }
}
