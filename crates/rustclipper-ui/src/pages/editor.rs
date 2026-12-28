use super::export::Export;
use super::player::{Video, capture_frame, rate, transport};
use super::source::crop_box;
use crate::core::{Core, Page};
use crate::theme;
use anyhow::Result;
use crossbeam_channel::{Receiver, unbounded};
use eframe::egui::{Rect, *};
use rustclipper_core::estimate::clock;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::Rect as Area;
use rustclipper_core::timeline::{Range, Timeline};
use rustclipper_library::Item;
use rustclipper_media::frames::Grabber;
use rustclipper_media::info::MediaInfo;

const STRIP: usize = 24;

struct Project {
    item: Item,
    info: MediaInfo,
    video: Video,
    timeline: Timeline,
    mark_in: i64,
    mark_out: i64,
    strip: Vec<Option<TextureHandle>>,
    strip_rx: Receiver<(usize, ColorImage)>,
    zoom: f32,
    crop: Option<Area>,
    export: Export,
}

#[derive(Default)]
pub struct Editor {
    project: Option<Project>,
    failed: Option<(i64, String)>,
}

impl Editor {
    pub fn pause(&mut self) {
        if let Some(p) = &mut self.project
            && p.video.player.playing
        {
            p.video.player.pause();
        }
    }

    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        let Some(item) = core.open.clone().filter(|i| i.is_video()) else {
            theme::header(ui, tr("nav.editor"), "");
            theme::empty(ui, tr("editor.empty"), tr("editor.empty_hint"));
            ui.vertical_centered(|ui| {
                if theme::primary(ui, tr("home.gallery")).clicked() {
                    core.page = Page::Gallery;
                }
            });
            return;
        };
        if self.project.as_ref().is_none_or(|p| p.item.id != item.id)
            && self.failed.as_ref().is_none_or(|(id, _)| *id != item.id)
        {
            self.project = None;
            match Project::open(ui.ctx(), core, &item) {
                Ok(p) => (self.project, self.failed) = (Some(p), None),
                Err(e) => self.failed = Some((item.id, format!("{e:#}"))),
            }
        }
        match (&mut self.project, &self.failed) {
            (Some(p), _) => p.show(ui, core),
            (None, Some((_, e))) => theme::empty(ui, tr("player.failed"), e),
            _ => {}
        }
    }
}

impl Project {
    fn open(ctx: &Context, core: &Core, item: &Item) -> Result<Self> {
        let info = rustclipper_media::info::read(&item.path)?;
        let video = Video::open(ctx, item)?;
        let (tx, strip_rx) = unbounded();
        let (path, duration, c) = (item.path.clone(), info.duration, ctx.clone());
        std::thread::Builder::new().name("filmstrip".into()).spawn(move || {
            let mut g = match Grabber::open(&path, 160) {
                Ok(g) => g,
                Err(e) => return tracing::warn!("linha do tempo: {e:#}"),
            };
            for i in 0..STRIP {
                let at = duration * (2 * i as i64 + 1) / (2 * STRIP as i64);
                if let Ok(f) = g.at(at, false) {
                    let img =
                        ColorImage::from_rgba_unmultiplied([f.width as usize, f.height as usize], &f.rgba);
                    if tx.send((i, img)).is_err() {
                        return;
                    }
                    c.request_repaint();
                }
            }
        })?;
        Ok(Self {
            timeline: Timeline::new(info.duration),
            mark_in: 0,
            mark_out: info.duration,
            strip: vec![None; STRIP],
            strip_rx,
            zoom: 1.0,
            crop: None,
            export: Export::new(core, item, &info),
            item: item.clone(),
            info,
            video,
        })
    }

    fn selection(&self) -> Range {
        Range { start: self.mark_in, end: self.mark_out }
    }

    fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        while let Ok((i, img)) = self.strip_rx.try_recv() {
            self.strip[i] = Some(ui.ctx().load_texture(format!("strip{i}"), img, TextureOptions::LINEAR));
        }
        if let Some(e) = self.video.update(ui.ctx()) {
            core.toast(e, true);
        }
        self.keys(ui);
        self.skip_removed();
        ui.horizontal(|ui| {
            if ui.button(tr("common.back")).clicked() {
                core.page = Page::Gallery;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let kept = self.timeline.kept().to_vec();
                self.export.button(ui, core, &self.item, &self.info, &kept, self.crop);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.label(theme::bold(tr("nav.editor"), theme::size::BODY));
                    ui.add(Label::new(theme::muted(self.item.file_name())).truncate());
                });
            });
        });
        Panel::right("export")
            .exact_size(310.0)
            .resizable(false)
            .frame(Frame::new().inner_margin(Margin { left: 16, ..Default::default() }))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    Frame::new().inner_margin(Margin { right: 10, ..Default::default() }).show(ui, |ui| {
                        let kept = self.timeline.kept().to_vec();
                        self.export.show(ui, core, &self.item, &self.info, &kept, &mut self.crop);
                    });
                });
            });
        CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            let h = (ui.available_height() - 244.0).max(120.0);
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            ui.painter().rect_filled(area, theme::radius::PANEL, Color32::BLACK);
            let shown = self.video.draw(ui, area);
            if let (Some(c), Some(img)) = (&mut self.crop, shown) {
                crop_box(ui, img, c, (self.info.width, self.info.height));
            }
            self.controls(ui, core);
            self.track(ui);
            self.edit_buttons(ui);
        });
    }

    fn keys(&mut self, ui: &mut Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let hit = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        let p = &mut self.video.player;
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        if hit(shift, Key::Z) || hit(Modifiers::COMMAND, Key::Y) {
            self.timeline.redo();
        }
        if hit(Modifiers::COMMAND, Key::Z) {
            self.timeline.undo();
        }
        if hit(Modifiers::NONE, Key::Space) {
            p.toggle();
        }
        if hit(Modifiers::NONE, Key::ArrowLeft) || hit(Modifiers::NONE, Key::Comma) {
            p.step(false);
        }
        if hit(Modifiers::NONE, Key::ArrowRight) || hit(Modifiers::NONE, Key::Period) {
            p.step(true);
        }
        let pos = p.position();
        if hit(Modifiers::NONE, Key::I) {
            self.mark(true, pos);
        }
        if hit(Modifiers::NONE, Key::O) {
            self.mark(false, pos);
        }
        if hit(Modifiers::NONE, Key::Delete) {
            self.remove();
        }
    }

    /// Move um marcador mantendo início antes do fim.
    fn mark(&mut self, start: bool, pos: i64) {
        const MIN: i64 = 50_000_000;
        let d = self.timeline.duration;
        let pos = pos.clamp(0, d);
        if start {
            self.mark_in = pos.min(d - MIN).max(0);
            self.mark_out = if self.mark_out <= self.mark_in + MIN { d } else { self.mark_out };
        } else {
            self.mark_out = pos.max(MIN.min(d));
            self.mark_in = if self.mark_in + MIN >= self.mark_out { 0 } else { self.mark_in };
        }
    }

    fn remove(&mut self) {
        if self.timeline.remove(self.selection()) {
            (self.mark_in, self.mark_out) = (0, self.timeline.duration);
        }
    }

    /// A reprodução mostra o resultado: pula o que foi removido.
    fn skip_removed(&mut self) {
        let p = &mut self.video.player;
        if !p.playing {
            return;
        }
        let pos = p.position();
        match self.timeline.next_kept(pos) {
            Some(next) if next > pos => p.seek(next, true),
            Some(_) => {}
            None => p.pause(),
        }
    }

    fn controls(&mut self, ui: &mut Ui, core: &mut Core) {
        ui.horizontal(|ui| {
            transport(ui, &mut self.video);
            let pos = self.video.player.position();
            theme::digits(ui, &precise(pos), FontId::proportional(theme::size::SECONDARY), theme::TEXT);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                rate(ui, &mut self.video);
                self.video.volume_control(ui);
                if ui.button(tr("player.capture")).clicked() {
                    capture_frame(core, &self.item, pos);
                }
            });
        });
    }

    fn track(&mut self, ui: &mut Ui) {
        let d = self.timeline.duration.max(1);
        ScrollArea::horizontal().id_salt("track").auto_shrink([false, true]).show(ui, |ui| {
            let w = ui.available_width() * self.zoom;
            let (rect, r) = ui.allocate_exact_size(vec2(w, 74.0), Sense::click_and_drag());
            let x = |t: i64| rect.left() + (t as f64 / d as f64) as f32 * rect.width();
            let t = |x: f32| (((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * d as f64) as i64;
            let p = ui.painter().clone();
            p.rect_filled(rect, theme::radius::PANEL, theme::PANEL2);
            let cell = rect.width() / STRIP as f32;
            for (i, s) in self.strip.iter().enumerate() {
                if let Some(s) = s {
                    let at =
                        Rect::from_min_size(rect.min + vec2(i as f32 * cell, 0.0), vec2(cell, rect.height()));
                    super::paint_fit(ui, at, s, true);
                }
            }
            let mut last = 0;
            for k in self.timeline.kept().iter().copied().chain([Range { start: d, end: d }]) {
                if k.start > last {
                    let gone = Rect::from_min_max(pos2(x(last), rect.top()), pos2(x(k.start), rect.bottom()));
                    p.rect_filled(gone, 0.0, Color32::from_black_alpha(215));
                    p.line_segment([gone.left_top(), gone.right_bottom()], Stroke::new(1.0, theme::BORDER));
                }
                last = k.end;
            }
            let (a, b) = (x(self.mark_in), x(self.mark_out));
            let sel = Rect::from_min_max(pos2(a, rect.top()), pos2(b, rect.bottom()));
            p.rect_stroke(sel, 0.0, Stroke::new(2.0, theme::ACCENT_HOVER), StrokeKind::Inside);
            if (r.clicked() || r.dragged())
                && let Some(at) = r.interact_pointer_pos()
                && (r.clicked() || r.drag_delta().x != 0.0)
            {
                self.video.player.seek(t(at.x), true);
            }
            for (start, at) in [(true, a), (false, b)] {
                let handle = Rect::from_center_size(pos2(at, rect.center().y), vec2(12.0, rect.height()));
                let h = ui.interact(handle, Id::unique(("marker", start)), Sense::drag());
                let h = h.on_hover_cursor(CursorIcon::ResizeHorizontal);
                p.rect_filled(
                    handle.shrink2(vec2(4.0, 0.0)),
                    2.0,
                    if h.hovered() { theme::TEXT } else { theme::ACCENT },
                );
                if h.dragged()
                    && let Some(q) = h.interact_pointer_pos()
                {
                    let pos = t(q.x);
                    // Arrastar não pode atravessar o outro marcador.
                    let pos = if start {
                        pos.min(self.mark_out - 50_000_000)
                    } else {
                        pos.max(self.mark_in + 50_000_000)
                    };
                    self.mark(start, pos);
                    if h.drag_delta().x != 0.0 {
                        self.video.player.seek(pos, true);
                    }
                }
            }
            let now = x(self.video.player.position());
            p.line_segment([pos2(now, rect.top()), pos2(now, rect.bottom())], Stroke::new(2.0, theme::TEXT));
        });
    }

    fn edit_buttons(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let pos = self.video.player.position();
            if ui.button(tr("editor.mark_in")).on_hover_text("I").clicked() {
                self.mark(true, pos);
            }
            if ui.button(tr("editor.mark_out")).on_hover_text("O").clicked() {
                self.mark(false, pos);
            }
            let whole = self.mark_in == 0 && self.mark_out == self.timeline.duration;
            ui.add_enabled_ui(!whole, |ui| {
                if ui.button(tr("editor.keep")).clicked() {
                    self.timeline.keep_only(self.selection());
                    (self.mark_in, self.mark_out) = (0, self.timeline.duration);
                }
                if ui.button(tr("editor.remove")).clicked() {
                    self.remove();
                }
            });
            if ui.add_enabled(self.timeline.can_undo(), Button::new(tr("editor.undo"))).clicked() {
                self.timeline.undo();
            }
            if ui.add_enabled(self.timeline.can_redo(), Button::new(tr("editor.redo"))).clicked() {
                self.timeline.redo();
            }
            ui.label(theme::muted(tr("editor.zoom")));
            // Curva exponencial: cada trecho do controle multiplica o zoom igualmente.
            let mut e = self.zoom.log(20.0);
            if theme::slider(ui, &mut e, 90.0, tr("editor.zoom")).changed() {
                self.zoom = 20.0_f32.powf(e);
            }
        });
        ui.horizontal(|ui| {
            let sel = format!("{} a {}", precise(self.mark_in), precise(self.mark_out));
            ui.label(theme::muted(tr_with("editor.selection", &[("range", &sel)])));
            let out = clock(self.timeline.output_duration() as f64 / 1e9);
            ui.label(tr_with("editor.result", &[("duration", &out)]));
        });
    }
}

fn precise(ns: i64) -> String {
    format!("{}.{:03}", clock(ns as f64 / 1e9), ns / 1_000_000 % 1000)
}
