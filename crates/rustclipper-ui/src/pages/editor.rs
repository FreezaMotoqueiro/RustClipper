use super::export::Export;
use super::gallery::finalizing;
use super::player::{Video, capture_frame, rate, transport};
use super::source::crop_box;
use crate::components::clips::{tile, tile_height};
use crate::components::media::{Act, Media};
use crate::core::{Core, Page};
use crate::theme::{self, Icon, Tone};
use crossbeam_channel::{Receiver, bounded, unbounded};
use eframe::egui::{Rect, *};
use rustclipper_core::estimate::clock;
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_core::naming::MediaKind;
use rustclipper_core::settings::Rect as Area;
use rustclipper_core::timeline::{Range, Timeline};
use rustclipper_library::{Item, Query};
use rustclipper_media::frames::Grabber;
use rustclipper_media::info::MediaInfo;
use rustclipper_media::open::{self, Failure, Problem};
use rustclipper_media::player::Player;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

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

type Opened = Result<(MediaInfo, Player), Failure>;

/// Abertura em outra thread. O resultado só chega por este canal: trocar de
/// vídeo o descarta, e uma abertura antiga nunca substitui a atual.
struct Loading {
    item: Item,
    rx: Receiver<Opened>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Loading {
    fn drop(&mut self) {
        self.cancel.store(true, Relaxed);
    }
}

#[derive(Default)]
enum State {
    #[default]
    Empty,
    Loading(Loading),
    Ready(Box<Project>),
    Failed(Item, Failure),
}

#[derive(Default)]
pub struct Editor {
    state: State,
    /// Último pedido de `Core::open_editor` já atendido.
    seen: u64,
    /// Vídeo esperando a resposta sobre as edições não exportadas.
    waiting: Option<Item>,
    /// Escolhendo outro vídeo, com o atual ainda aberto.
    choosing: bool,
    picker: Picker,
    library: u64,
}

fn same(a: &Item, b: &Item) -> bool {
    // O índice reaproveita números: um vídeo novo pode ter o de um excluído.
    a.id == b.id && a.path == b.path
}

impl Editor {
    pub fn pause(&mut self) {
        if let State::Ready(p) = &mut self.state
            && p.video.player.playing
        {
            p.video.player.pause();
        }
    }

    #[cfg(test)]
    pub fn ready(&self) -> Option<&Path> {
        match &self.state {
            State::Ready(p) => Some(&p.item.path),
            _ => None,
        }
    }
    #[cfg(test)]
    pub fn failure(&self) -> Option<&'static str> {
        match &self.state {
            State::Failed(_, f) => Some(f.problem.key()),
            _ => None,
        }
    }

    /// Fecha o projeto se ele usa um dos arquivos.
    pub fn release(&mut self, core: &mut Core, items: &[Item]) {
        let mine = match &self.state {
            State::Empty => None,
            State::Loading(l) => Some(&l.item),
            State::Ready(p) => Some(&p.item),
            State::Failed(i, _) => Some(i),
        };
        if mine.is_some_and(|m| items.iter().any(|i| i.path == m.path)) {
            self.state = State::Empty;
            core.unsaved = None;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, core: &mut Core, media: &mut Media) {
        self.requests(core);
        self.follow_library(core);
        self.receive(ui.ctx(), core);
        self.discard_dialog(ui, core);
        if self.choosing || matches!(self.state, State::Empty) {
            self.pause();
            let open = !matches!(self.state, State::Empty);
            if self.picker.show(ui, core, media, open) {
                self.choosing = false;
            }
            return;
        }
        match &mut self.state {
            State::Ready(p) => {
                let modal = self.waiting.is_some() || media.busy();
                self.choosing = p.show(ui, core, modal);
                core.unsaved = p.unsaved().then(|| p.item.path.clone());
            }
            State::Loading(l) => {
                ui.label(theme::muted(l.item.file_name()));
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() / 2.0 - 40.0).max(0.0));
                        ui.add(Spinner::new().size(28.0));
                        ui.label(tr("editor.loading"));
                    });
                });
            }
            State::Failed(item, f) => match failure(ui, core, item, f) {
                Some(Way::Retry) => core.open_editor(item.clone()),
                Some(Way::Another) => self.choosing = true,
                None => {}
            },
            State::Empty => {}
        }
    }

    /// Atende o pedido mais recente, pedindo antes para descartar edições.
    fn requests(&mut self, core: &Core) {
        let Some(r) = core.edit.as_ref().filter(|r| r.serial != self.seen) else { return };
        self.seen = r.serial;
        self.choosing = false;
        match &self.state {
            State::Ready(p) if same(&p.item, &r.item) => {}
            State::Loading(l) if same(&l.item, &r.item) => {}
            State::Ready(p) if p.unsaved() => self.waiting = Some(r.item.clone()),
            _ => self.load(core, r.item.clone()),
        }
    }

    fn load(&mut self, core: &Core, item: Item) {
        self.waiting = None;
        // O projeto anterior solta o arquivo e o decodificador antes.
        self.state = State::Empty;
        let (tx, rx) = bounded(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let (path, stop, ctx) = (item.path.clone(), cancel.clone(), core.ctx.clone());
        let max = Video::max_size(&core.ctx);
        let spawned = std::thread::Builder::new().name("editor-open".into()).spawn(move || {
            let r = prepare(&path, max, &stop, &ctx);
            if let Err(f) = &r {
                tracing::error!(path = %path.display(), "vídeo não aberto no editor: {f}");
            }
            if !stop.load(Relaxed) {
                // Sem quem receba, o reprodutor é encerrado aqui mesmo.
                let _ = tx.send(r);
                ctx.request_repaint();
            }
        });
        self.state = match spawned {
            Ok(_) => State::Loading(Loading { item, rx, cancel }),
            Err(e) => State::Failed(item, Failure { problem: Problem::Decoder, detail: e.to_string() }),
        };
    }

    fn receive(&mut self, ctx: &Context, core: &mut Core) {
        let State::Loading(l) = &self.state else { return };
        let r = match l.rx.try_recv() {
            Ok(r) => r,
            Err(e) if e.is_empty() => return,
            Err(_) => Err(Failure { problem: Problem::Decoder, detail: "a abertura parou".into() }),
        };
        let mut item = l.item.clone();
        self.state = match r {
            Ok((info, player)) => {
                refresh(core, &mut item, &info);
                State::Ready(Box::new(Project::new(ctx, core, item, info, Video::ready(player))))
            }
            Err(f) => State::Failed(item, f),
        };
    }

    /// Acompanha o vídeo aberto quando ele é renomeado ou movido na galeria.
    fn follow_library(&mut self, core: &Core) {
        if self.library == core.library_revision {
            return;
        }
        self.library = core.library_revision;
        self.picker.items = None;
        if let State::Ready(p) = &mut self.state
            && p.item.id != 0
            && !p.item.path.exists()
            && let Ok(Some(i)) = core.library.get(p.item.id)
        {
            p.item = i;
        }
    }

    fn discard_dialog(&mut self, ui: &mut Ui, core: &mut Core) {
        let (Some(next), State::Ready(p)) = (self.waiting.clone(), &self.state) else { return };
        let mut keep = true;
        let mut discard = false;
        let m = theme::modal("discard-edits").show(ui.ctx(), |ui| {
            ui.set_width(430.0);
            theme::dialog_title(ui, tr("editor.discard_title"));
            ui.add(Label::new(tr_with("editor.discard_ask", &[("name", &p.item.file_name())])).wrap());
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                discard = theme::primary(ui, tr("editor.discard")).clicked();
                keep = !ui.button(tr("editor.keep_editing")).clicked();
            });
        });
        if discard {
            core.unsaved = None;
            self.load(core, next);
        } else if !keep || m.should_close() {
            self.waiting = None;
        }
    }
}

fn prepare(path: &Path, max: (u32, u32), stop: &AtomicBool, ctx: &Context) -> Opened {
    let info = open::inspect(path)?;
    if stop.load(Relaxed) {
        return Err(Failure { problem: Problem::Decoder, detail: "cancelado".into() });
    }
    let c = ctx.clone();
    let notify = Arc::new(move || c.request_repaint());
    let player = open::player(path, max, info.fps, notify, Duration::from_secs(20))?;
    Ok((info, player))
}

/// Completa o que faltava no índice com o que foi lido do arquivo.
fn refresh(core: &mut Core, item: &mut Item, info: &MediaInfo) {
    let stale = item.duration <= 0 || item.width == 0;
    (item.duration, item.width, item.height, item.fps) = (info.duration, info.width, info.height, info.fps);
    item.codec = info.video_codec.clone().unwrap_or_default();
    if stale && item.id != 0 {
        match core.library.add(&item.path, item.kind, &item.game, info) {
            Ok(_) => core.library_revision += 1,
            Err(e) => tracing::warn!("metadados não atualizados: {e:#}"),
        }
    }
}

enum Way {
    Retry,
    Another,
}

/// O que houve e o que dá para fazer.
fn failure(ui: &mut Ui, core: &mut Core, item: &Item, f: &Failure) -> Option<Way> {
    let key = format!("open.{}", f.problem.key());
    let mut way = None;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(0.0));
        theme::glyph(ui, Icon::Warning, 30.0, theme::WARNING);
        ui.label(theme::bold(tr_dyn(&key), theme::size::TITLE));
        ui.label(item.file_name());
        ui.label(theme::muted(tr_dyn(&format!("{key}_hint"))));
        ui.add_space(10.0);
    });
    ui.horizontal_wrapped(|ui| {
        // Centraliza a linha de botões pela largura medida no quadro anterior.
        let id = Id::unique("open-failure-actions");
        let w = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
        let start = ui.cursor().left();
        if theme::primary(ui, tr("common.retry")).clicked() {
            way = Some(Way::Retry);
        }
        if f.problem == Problem::Missing
            && item.id != 0
            && ui.button(tr("editor.locate")).clicked()
            && let Some(p) = rfd::FileDialog::new().add_filter(tr("editor.videos"), VIDEOS).pick_file()
        {
            match core.library.relink(item.id, &p) {
                Ok(i) => {
                    core.library_revision += 1;
                    core.open_editor(i);
                }
                Err(e) => core.toast(format!("{e:#}"), true),
            }
        }
        if ui.button(tr("media.folder")).clicked() {
            core.reveal(&item.path);
        }
        if ui.button(tr("editor.another")).clicked() {
            way = Some(Way::Another);
        }
        if ui.button(tr("home.gallery")).clicked() {
            core.page = Page::Gallery;
        }
        let w = ui.min_rect().right() - start;
        ui.data_mut(|d| d.insert_temp(id, w));
    });
    way
}

const VIDEOS: &[&str] = &["mp4", "mkv", "mov", "webm"];

/// Escolha de um vídeo sem sair do editor.
#[derive(Default)]
struct Picker {
    text: String,
    kind: Option<MediaKind>,
    game: Option<String>,
    items: Option<(Query, Vec<Item>)>,
    games: Vec<String>,
}

impl Picker {
    /// `open` indica que há um vídeo para o qual voltar; `true` volta.
    fn show(&mut self, ui: &mut Ui, core: &mut Core, media: &mut Media, open: bool) -> bool {
        let mut back = false;
        ui.horizontal(|ui| {
            if open && ui.button(tr("editor.back")).clicked() {
                back = true;
            }
            ui.heading(tr("editor.pick"));
            finalizing(ui, core);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::labeled(ui, Tone::Primary, Icon::Folder, tr("editor.computer")).clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter(tr("editor.videos"), VIDEOS)
                        .set_directory(core.library_root())
                        .pick_file()
                {
                    core.open_editor_file(&p);
                }
                if ui.button(tr("home.gallery")).clicked() {
                    core.page = Page::Gallery;
                }
            });
        });
        ui.label(theme::muted(tr("editor.pick_hint")));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().combo_width = 150.0;
            let search = TextEdit::singleline(&mut self.text).hint_text(tr("gallery.search"));
            ui.add(search.desired_width(220.0).margin(Margin::symmetric(10, 8)));
            let mut games = vec![None];
            games.extend(self.games.iter().cloned().map(Some));
            theme::combo(ui, "editor-game", &mut self.game, &games, |g| {
                g.clone().unwrap_or_else(|| tr("gallery.all_games").into())
            });
            ui.spacing_mut().item_spacing.x = 2.0;
            for (kind, label) in [
                (None, "editor.videos"),
                (Some(MediaKind::Recording), "gallery.recordings"),
                (Some(MediaKind::Replay), "gallery.clips"),
                (Some(MediaKind::Edited), "gallery.edited"),
            ] {
                if theme::tab(ui, &tr_dyn(label), self.kind == kind, theme::size::SECONDARY, 36.0).clicked() {
                    self.kind = kind;
                }
            }
        });
        let q = Query {
            text: self.text.clone(),
            kind: self.kind,
            game: self.game.clone(),
            videos: true,
            ..Default::default()
        };
        if self.items.as_ref().is_none_or(|(k, _)| *k != q) {
            let list = core.library.list(&q, 0, usize::MAX >> 1).unwrap_or_else(|e| {
                core.toast(format!("{e:#}"), true);
                vec![]
            });
            self.games = core.library.games().unwrap_or_default().into_iter().map(|g| g.0).collect();
            self.items = Some((q.clone(), list));
        }
        let Some((_, items)) = &self.items else { return back };
        ui.add_space(4.0);
        let mut act = None;
        if items.is_empty() {
            let plain = q == Query { videos: true, ..Default::default() };
            let (t, h) = if plain {
                ("gallery.empty", "gallery.empty_hint")
            } else {
                ("gallery.no_match", "gallery.no_match_hint")
            };
            theme::empty(ui, &tr_dyn(t), &tr_dyn(h));
        } else if self.text.trim().is_empty() && self.kind.is_none() && self.game.is_none() {
            ScrollArea::vertical().id_salt("picker").auto_shrink(false).show(ui, |ui| {
                for (kind, title) in [
                    (MediaKind::Recording, "editor.recent_recordings"),
                    (MediaKind::Replay, "editor.recent_replays"),
                    (MediaKind::Edited, "editor.recent_edited"),
                ] {
                    let of = || items.iter().filter(|i| i.kind == kind);
                    if of().next().is_none() {
                        continue;
                    }
                    ui.label(theme::bold(tr_dyn(title), theme::size::SECTION));
                    let (cols, w) = columns(ui);
                    let some: Vec<&Item> = of().take(cols).collect();
                    row(ui, core, &some, w, &mut act);
                    ui.add_space(6.0);
                }
            });
        } else {
            let (cols, w) = columns(ui);
            ScrollArea::vertical().id_salt("picker-all").auto_shrink(false).show_rows(
                ui,
                tile_height(w),
                items.len().div_ceil(cols),
                |ui, range| {
                    for r in range {
                        let some: Vec<&Item> = items[r * cols..].iter().take(cols).collect();
                        row(ui, core, &some, w, &mut act);
                    }
                },
            );
        }
        if let Some((a, item)) = act {
            media.act(core, a, vec![item]);
        }
        back
    }
}

const TILE_GAP: f32 = 14.0;

fn columns(ui: &Ui) -> (usize, f32) {
    let width = ui.available_width() - 14.0;
    let cols = ((width + TILE_GAP) / (220.0 + TILE_GAP)).floor().max(1.0);
    (cols as usize, ((width - TILE_GAP * (cols - 1.0)) / cols).floor())
}

fn row(ui: &mut Ui, core: &mut Core, items: &[&Item], w: f32, act: &mut Option<(Act, Item)>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = TILE_GAP;
        for item in items {
            let r = tile(ui, core, item, w, false);
            if r.clicked() {
                *act = Some((Act::Edit, (*item).clone()));
            }
            if let Some(a) = Media::context(&r, item, true) {
                *act = Some((a, (*item).clone()));
            }
        }
    });
}

impl Project {
    fn new(ctx: &Context, core: &Core, item: Item, info: MediaInfo, video: Video) -> Self {
        let (tx, strip_rx) = unbounded();
        let (path, duration, c) = (item.path.clone(), info.duration, ctx.clone());
        // As miniaturas são só um apoio: a falha delas não impede a edição.
        let strip = std::thread::Builder::new().name("filmstrip".into()).spawn(move || {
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
        });
        if let Err(e) = strip {
            tracing::warn!("linha do tempo: {e}");
        }
        Self {
            timeline: Timeline::new(info.duration),
            mark_in: 0,
            mark_out: info.duration,
            strip: vec![None; STRIP],
            strip_rx,
            zoom: 1.0,
            crop: None,
            export: Export::new(core, &item, &info),
            item,
            info,
            video,
        }
    }

    /// Cortes ou recorte que nenhuma exportação incluiu.
    fn unsaved(&self) -> bool {
        let whole = [Range { start: 0, end: self.timeline.duration }];
        let kept = self.timeline.kept();
        let changed = kept != whole || self.crop.is_some();
        changed && self.export.exported.as_ref().is_none_or(|(k, c)| k != kept || *c != self.crop)
    }

    fn selection(&self) -> Range {
        Range { start: self.mark_in, end: self.mark_out }
    }

    /// `true` quando o usuário quer escolher outro vídeo.
    fn show(&mut self, ui: &mut Ui, core: &mut Core, modal: bool) -> bool {
        let mut change = false;
        while let Ok((i, img)) = self.strip_rx.try_recv() {
            self.strip[i] = Some(ui.ctx().load_texture(format!("strip{i}"), img, TextureOptions::LINEAR));
        }
        if let Some(e) = self.video.update(ui.ctx()) {
            tracing::error!(path = %self.item.path.display(), "reprodução no editor: {e}");
            core.toast(e, true);
        }
        if !modal {
            self.keys(ui);
        }
        self.skip_removed();
        ui.horizontal(|ui| {
            if ui.button(tr("common.back")).clicked() {
                core.page = Page::Gallery;
            }
            change = ui.button(tr("editor.change")).clicked();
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
        change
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
