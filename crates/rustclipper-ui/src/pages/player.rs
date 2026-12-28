//! Player e visualizador de imagens.

use super::paint_fit;
use crate::core::{Core, Page};
use crate::theme::{self, Icon};
use anyhow::{Context as _, Result};
use eframe::egui::*;
use image::AnimationDecoder;
use rustclipper_core::estimate::clock;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::naming::{MediaKind, NameContext, media_dir, reserve};
use rustclipper_library::Item;
use rustclipper_media::player::Player;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const RATES: [f64; 9] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

/// Reprodutor ligado a uma textura.
pub struct Video {
    pub player: Player,
    texture: Option<TextureHandle>,
    pub volume: f64,
    pub muted: bool,
}

impl Video {
    pub fn open(ctx: &Context, item: &Item) -> Result<Self> {
        let c = ctx.clone();
        let notify = Arc::new(move || c.request_repaint());
        Ok(Self::ready(Player::open(&item.path, Self::max_size(ctx), item.fps, notify)?))
    }

    /// Com um reprodutor já preparado em outra thread.
    pub fn ready(player: Player) -> Self {
        Self { player, texture: None, volume: 1.0, muted: false }
    }

    /// Maior tamanho útil de um frame: acima da tela seria cópia desperdiçada.
    pub fn max_size(ctx: &Context) -> (u32, u32) {
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1920.0, 1080.0));
        let k = ctx.pixels_per_point();
        ((monitor.x * k) as u32, (monitor.y * k) as u32)
    }

    /// Processa eventos e atualiza a textura.
    pub fn update(&mut self, ctx: &Context) -> Option<String> {
        if let Some(f) = self.player.take_frame() {
            let img = ColorImage::from_rgba_unmultiplied([f.width as usize, f.height as usize], &f.rgba);
            match &mut self.texture {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.texture = Some(ctx.load_texture("video", img, TextureOptions::LINEAR)),
            }
        }
        if self.player.playing {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.player.poll()
    }

    pub fn draw(&self, ui: &Ui, rect: Rect) -> Option<Rect> {
        self.texture.as_ref().map(|t| paint_fit(ui, rect, t, false))
    }

    pub fn volume_control(&mut self, ui: &mut Ui) {
        ui.scope(|ui| {
            let mut v = self.volume as f32;
            if theme::slider(ui, &mut v, 96.0, tr("audio.volume")).on_hover_text(tr("audio.volume")).changed()
            {
                self.volume = v as f64;
                self.player.set_volume(self.volume);
            }
            let icon = if self.muted { Icon::Muted } else { Icon::Volume };
            if theme::icon_button(ui, icon, tr("player.mute"), 36.0).clicked() {
                self.toggle_mute();
            }
        });
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.player.set_muted(self.muted);
    }
}

/// Imagem parada ou animada.
pub struct Picture {
    frames: Vec<(TextureHandle, f64)>,
    total: f64,
    start: Instant,
}

impl Picture {
    pub fn from_gif(ctx: &Context, bytes: &[u8]) -> Result<Self> {
        const BUDGET: usize = 256 << 20;
        let dec = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes))?;
        let mut frames = vec![];
        let (mut total, mut used) = (0.0, 0);
        for f in dec.into_frames() {
            let f = f?;
            let (n, d) = f.delay().numer_denom_ms();
            let buf = f.into_buffer();
            used += buf.len();
            if used > BUDGET {
                break;
            }
            let img = ColorImage::from_rgba_unmultiplied([buf.width() as usize, buf.height() as usize], &buf);
            total += n as f64 / d.max(1) as f64 / 1000.0;
            frames.push((ctx.load_texture("gif", img, TextureOptions::LINEAR), total));
        }
        anyhow::ensure!(!frames.is_empty(), "GIF sem frames");
        Ok(Self { frames, total, start: Instant::now() })
    }

    fn open(ctx: &Context, path: &Path) -> Result<Self> {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) {
            return Self::from_gif(ctx, &std::fs::read(path)?);
        }
        let max = ctx.input(|i| i.max_texture_side) as u32;
        let mut img = image::ImageReader::open(path)?.with_guessed_format()?.decode()?;
        if img.width().max(img.height()) > max {
            img = img.resize(max, max, image::imageops::FilterType::Triangle);
        }
        let img = img.into_rgba8();
        let c = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img);
        let t = ctx.load_texture("picture", c, TextureOptions::LINEAR);
        Ok(Self { frames: vec![(t, 0.0)], total: 0.0, start: Instant::now() })
    }

    pub fn draw(&self, ui: &Ui, rect: Rect) {
        let mut index = 0;
        if self.total > 0.0 {
            let t = self.start.elapsed().as_secs_f64() % self.total;
            index = self.frames.iter().position(|f| t < f.1).unwrap_or(0);
            ui.ctx().request_repaint_after(Duration::from_secs_f64((self.frames[index].1 - t).max(0.005)));
        }
        paint_fit(ui, rect, &self.frames[index].0, false);
    }
}

pub enum Content {
    Video(Box<Video>),
    Picture(Picture),
    Failed(String),
}

impl Content {
    /// Abre o arquivo; vídeos já começam a tocar.
    pub fn open(ctx: &Context, item: &Item) -> Self {
        let r = if item.is_video() {
            Video::open(ctx, item).map(|mut v| {
                v.player.play();
                Self::Video(Box::new(v))
            })
        } else {
            Picture::open(ctx, &item.path).map(Self::Picture)
        };
        r.unwrap_or_else(|e| Self::Failed(format!("{e:#}")))
    }

    /// Só a imagem, sem controles.
    pub fn draw(&mut self, ui: &mut Ui, area: Rect) {
        let failed = match self {
            Self::Video(v) => v.update(ui.ctx()),
            _ => None,
        };
        if let Some(e) = failed {
            *self = Self::Failed(e);
        }
        match self {
            Self::Picture(p) => p.draw(ui, area),
            Self::Video(v) => {
                if v.draw(ui, area).is_none() {
                    // Pintado à parte: um widget aqui deslocaria os controles.
                    Spinner::new().paint_at(ui, Rect::from_center_size(area.center(), Vec2::splat(30.0)));
                }
            }
            Self::Failed(e) => {
                let (font, text) = (FontId::proportional(13.0), format!("{}\n{e}", tr("player.failed")));
                ui.painter().text(area.center(), Align2::CENTER_CENTER, text, font, theme::WARNING);
            }
        }
    }
}

#[derive(Default)]
pub struct Viewer {
    open: Option<(Item, Content)>,
    moved: Option<Instant>,
}

impl Viewer {
    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        let Some(item) = core.open.clone() else {
            core.page = Page::Gallery;
            return;
        };
        if self.open.as_ref().is_none_or(|(i, _)| (i.id, &i.path) != (item.id, &item.path)) {
            self.open = Some((item.clone(), Content::open(ui.ctx(), &item)));
        }
        let Some((_, content)) = &mut self.open else { return };
        if let Content::Video(v) = content {
            keys(ui, v, core);
        } else if ui.input(|i| i.key_pressed(Key::Escape)) {
            leave(ui, core);
        }

        if !core.fullscreen {
            top(ui, core, &item);
        }
        let controls = if matches!(content, Content::Video(_)) { 78.0 } else { 0.0 };
        let full = core.fullscreen;
        let area = if full {
            ui.max_rect()
        } else {
            let size = ui.available_size() - vec2(0.0, controls);
            ui.allocate_exact_size(size, Sense::hover()).0
        };
        let r = ui.interact(area, Id::unique("video-area"), Sense::click());
        ui.painter().rect_filled(area, if full { 0.0 } else { theme::radius::PANEL }, Color32::BLACK);
        content.draw(ui, area);
        match content {
            Content::Picture(_) | Content::Failed(_) => {}
            Content::Video(v) => {
                if r.double_clicked() {
                    set_fullscreen(ui, core, !full);
                } else if r.clicked() {
                    v.player.toggle();
                }
                if !full {
                    bar(ui, core, v, &item);
                    return;
                }
                // Em tela cheia os controles somem com o mouse parado.
                if ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                    self.moved = Some(Instant::now());
                }
                if self.moved.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) || !v.player.playing {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                    let at = Rect::from_min_max(pos2(area.left(), area.bottom() - 90.0), area.max);
                    ui.painter().rect_filled(at, 0.0, Color32::from_black_alpha(180));
                    ui.scope_builder(UiBuilder::new().max_rect(at.shrink2(vec2(20.0, 8.0))), |ui| {
                        bar(ui, core, v, &item);
                    });
                } else {
                    ui.ctx().set_cursor_icon(CursorIcon::None);
                }
            }
        }
    }
}

fn set_fullscreen(ui: &Ui, core: &mut Core, on: bool) {
    core.fullscreen = on;
    ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(on));
}

fn leave(ui: &Ui, core: &mut Core) {
    if core.fullscreen {
        set_fullscreen(ui, core, false);
    } else {
        core.page = Page::Gallery;
    }
}

fn top(ui: &mut Ui, core: &mut Core, item: &Item) {
    ui.horizontal(|ui| {
        if ui.button(tr("common.back")).clicked() {
            core.page = Page::Gallery;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr("media.folder")).clicked() {
                core.reveal(&item.path);
            }
            if ui.button(tr("media.external")).clicked() {
                core.open_path(&item.path);
            }
            if item.is_video() && theme::primary(ui, tr("media.edit")).clicked() {
                core.open_editor(item.clone());
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(theme::bold(item.file_name(), theme::size::BODY)).truncate());
            });
        });
    });
}

/// Teclas de reprodução comuns ao player.
fn keys(ui: &mut Ui, v: &mut Video, core: &mut Core) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let hit = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    const S: i64 = 1_000_000_000;
    if hit(Key::Space) || hit(Key::K) {
        v.player.toggle();
    }
    if hit(Key::ArrowLeft) {
        v.player.seek(v.player.position() - 5 * S, true);
    }
    if hit(Key::ArrowRight) {
        v.player.seek((v.player.position() + 5 * S).min(v.player.duration()), true);
    }
    if hit(Key::Comma) {
        v.player.step(false);
    }
    if hit(Key::Period) {
        v.player.step(true);
    }
    if hit(Key::Home) {
        v.player.seek(0, true);
    }
    if hit(Key::M) {
        v.toggle_mute();
    }
    for (k, d) in [(Key::ArrowUp, 0.05), (Key::ArrowDown, -0.05)] {
        if hit(k) {
            v.volume = (v.volume + d).clamp(0.0, 1.0);
            v.player.set_volume(v.volume);
        }
    }
    if hit(Key::F) || hit(Key::F11) {
        set_fullscreen(ui, core, !core.fullscreen);
    }
    if hit(Key::Escape) {
        leave(ui, core);
    }
}

fn bar(ui: &mut Ui, core: &mut Core, v: &mut Video, item: &Item) {
    let duration = v.player.duration().max(item.duration).max(1);
    let mut pos = v.player.position().min(duration);
    ui.add_space(4.0);
    if seek_bar(ui, &mut pos, duration) {
        v.player.seek(pos, true);
    }
    ui.horizontal(|ui| {
        transport(ui, v);
        let time = format!("{} / {}", clock(pos as f64 / 1e9), clock(duration as f64 / 1e9));
        theme::digits(ui, &time, FontId::proportional(theme::size::SECONDARY), theme::TEXT);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::icon_button(ui, Icon::Fullscreen, tr("player.fullscreen"), 36.0).clicked() {
                set_fullscreen(ui, core, !core.fullscreen);
            }
            if ui.button(tr("player.capture")).on_hover_text(tr("player.capture_hint")).clicked() {
                capture_frame(core, item, v.player.position());
            }
            theme::icon_toggle(ui, Icon::Loop, tr("player.loop"), &mut v.player.looping);
            rate(ui, v);
            tracks(ui, v);
            v.volume_control(ui);
        });
    });
}

pub fn transport(ui: &mut Ui, v: &mut Video) {
    if theme::icon_button(ui, Icon::Previous, tr("player.previous_frame"), 36.0).clicked() {
        v.player.step(false);
    }
    let icon = if v.player.playing { Icon::Pause } else { Icon::Play };
    if theme::icon_button(ui, icon, tr("player.play"), 48.0).clicked() {
        v.player.toggle();
    }
    if theme::icon_button(ui, Icon::Next, tr("player.next_frame"), 36.0).clicked() {
        v.player.step(true);
    }
}

pub fn rate(ui: &mut Ui, v: &mut Video) {
    ui.scope(|ui| {
        ui.spacing_mut().combo_width = 64.0;
        let mut r = v.player.rate();
        if theme::combo(ui, "rate", &mut r, &RATES, |r| format!("{r}×")) {
            v.player.set_rate(r);
        }
    });
}

fn tracks(ui: &mut Ui, v: &mut Video) {
    let n = v.player.audio_tracks();
    if n < 2 {
        return;
    }
    let id = Id::unique("audio-track");
    let mut i = ui.data(|d| d.get_temp(id).unwrap_or(0)).min(n - 1);
    let all: Vec<i32> = (0..n).collect();
    ui.scope(|ui| {
        ui.spacing_mut().combo_width = 90.0;
        if theme::combo(ui, "track", &mut i, &all, |i| {
            tr_with("player.track", &[("n", &(i + 1).to_string())])
        }) {
            v.player.set_audio_track(i);
            ui.data_mut(|d| d.insert_temp(id, i));
        }
    });
}

fn seek_bar(ui: &mut Ui, pos: &mut i64, duration: i64) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click_and_drag());
    let line = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
    let mut changed = false;
    if (r.dragged() || r.clicked())
        && let Some(p) = r.interact_pointer_pos()
    {
        let t = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let to = (t as f64 * duration as f64) as i64;
        changed = to != *pos && (r.clicked() || r.drag_delta().x != 0.0);
        *pos = to;
    }
    let x = rect.left() + rect.width() * (*pos as f64 / duration as f64) as f32;
    let p = ui.painter();
    p.rect_filled(line, 2.0, theme::BORDER);
    p.rect_filled(Rect::from_min_max(line.min, pos2(x, line.bottom())), 2.0, theme::ACCENT);
    p.circle_filled(pos2(x, line.center().y), if r.hovered() { 7.0 } else { 5.0 }, theme::TEXT);
    r.widget_info(|| WidgetInfo::slider(true, *pos as f64 / 1e9, tr("player.position")));
    if let Some(h) = r.hover_pos() {
        let t = ((h.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * duration as f64 / 1e9;
        r.on_hover_text_at_pointer(clock(t));
    }
    changed
}

/// Salva o frame exibido como captura de tela, no tamanho original.
pub fn capture_frame(core: &mut Core, item: &Item, pos: i64) {
    let dir = media_dir(&core.library_root(), &item.game, MediaKind::Screenshot);
    let (item, s) = (item.clone(), core.settings.clone());
    core.background(move |l| {
        let frame = rustclipper_media::frames::Grabber::open(&item.path, 0)?.at(pos, true)?;
        let ctx = NameContext {
            game: item.game.clone(),
            when: chrono::Local::now(),
            kind: MediaKind::Screenshot,
            resolution: Some((frame.width, frame.height)),
            fps: None,
            monitor: None,
            duration_secs: None,
        };
        let f = s.screenshot.format;
        let out = reserve(&dir, &s.storage.template, &ctx, f.ext())
            .with_context(|| format!("criando arquivo em {}", dir.display()))?;
        let saved = rustclipper_media::screenshot::save_frame(&frame, f, s.screenshot.quality, &out)
            .and_then(|()| rustclipper_media::info::read(&out))
            .and_then(|i| l.add(&out, MediaKind::Screenshot, &item.game, &i));
        if saved.is_err() {
            let _ = std::fs::remove_file(&out);
        }
        saved?;
        Ok(Some(tr("event.screenshot").into()))
    });
}
