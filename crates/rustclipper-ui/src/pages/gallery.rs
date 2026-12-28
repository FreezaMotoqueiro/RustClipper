use super::player::Content;
use super::{date, paint_fit};
use crate::components::clips::{place, tile, tile_height};
use crate::components::keys::{pressed, shift_delete};
use crate::components::media::{Act, Media};
use crate::core::Core;
use crate::theme::{self, Icon, size};
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_core::naming::MediaKind;
use rustclipper_core::settings::Interface;
use rustclipper_library::{Item, Query, Sort};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Default)]
enum Period {
    #[default]
    Any,
    Today,
    Week,
    Month,
}

impl Period {
    const ALL: [Self; 4] = [Self::Any, Self::Today, Self::Week, Self::Month];

    fn key(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Today => "today",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
}

#[derive(Default)]
pub struct Gallery {
    query: Query,
    period: Period,
    loaded: Option<(Query, u64)>,
    items: Vec<Item>,
    games: Vec<(String, usize)>,
    selected: HashSet<i64>,
    /// Último item clicado, base da seleção com Shift. É o identificador, não
    /// a posição, que muda com a ordem e os filtros.
    anchor: Option<i64>,
    restored: bool,
    /// Item aberto na espiada rápida, sem sair da galeria.
    peek: Option<(Item, Content)>,
}

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core, media: &mut Media) {
        if !self.restored {
            self.restored = true;
            self.restore(&core.settings.interface);
        }
        self.load(core);
        ui.horizontal(|ui| {
            ui.heading(tr("nav.gallery"));
            let size: u64 = self.items.iter().map(|i| i.size).sum();
            let n = self.items.len().to_string();
            ui.label(theme::muted(tr_with("gallery.count", &[("n", &n), ("size", &human_bytes(size))])));
            finalizing(ui, core);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(ui, Icon::Folder, tr("home.folder"), 36.0).clicked() {
                    let root = core.library_root();
                    core.report(std::fs::create_dir_all(&root).map_err(Into::into));
                    core.open_path(&root);
                }
                if theme::icon_button(ui, Icon::Refresh, tr("gallery.reindex"), 36.0).clicked() {
                    self.reindex(core, true);
                }
                let list = &mut core.settings.interface.gallery_list;
                let b = vec2(36.0, size::CONTROL);
                if theme::icon_state(ui, Icon::List, tr("gallery.list"), b, *list).clicked() {
                    *list = true;
                }
                if theme::icon_state(ui, Icon::Gallery, tr("gallery.grid"), b, !*list).clicked() {
                    *list = false;
                }
                if !*list {
                    let w = &mut core.settings.interface.thumbnail_width;
                    theme::range(ui, w, 160.0, 420.0, 110.0, tr("settings.thumbnails"))
                        .on_hover_text(tr("settings.thumbnails"));
                }
            });
        });
        self.filters(ui, core);
        self.keys(ui, core, media);
        if !self.selected.is_empty() {
            // Embaixo, para as miniaturas não mudarem de lugar ao selecionar.
            Panel::bottom("selection").show_separator_line(false).frame(Frame::NONE).show(ui, |ui| {
                self.selection_bar(ui, core, media);
            });
        }
        ui.add_space(4.0);
        if self.items.is_empty() {
            let filtered = self.query != Query { sort: self.query.sort, ..Default::default() };
            let (t, h) = if filtered {
                (tr("gallery.no_match"), tr("gallery.no_match_hint"))
            } else {
                (tr("gallery.empty"), tr("gallery.empty_hint"))
            };
            theme::empty(ui, t, h);
        } else if core.settings.interface.gallery_list {
            self.list(ui, core, media);
        } else {
            self.grid(ui, core, media);
        }
        self.quick_look(ui, core);
    }

    /// Volta aos filtros da última vez.
    fn restore(&mut self, i: &Interface) {
        let q = &mut self.query;
        q.sort = Sort::parse(&i.gallery_sort);
        q.favorites = i.gallery_kind.ends_with('*');
        q.kind = MediaKind::parse(i.gallery_kind.trim_end_matches('*'));
        q.game = i.gallery_game.clone();
        q.min_duration = i.gallery_min_secs * 1_000_000_000;
        self.period = Period::ALL.into_iter().find(|p| p.key() == i.gallery_period).unwrap_or_default();
    }

    fn remember(&self, i: &mut Interface) {
        let q = &self.query;
        i.gallery_sort = q.sort.key().into();
        i.gallery_kind = q.kind.map_or("", |k| k.as_str()).into();
        if q.favorites {
            i.gallery_kind.push('*');
        }
        i.gallery_game = q.game.clone();
        i.gallery_min_secs = q.min_duration / 1_000_000_000;
        i.gallery_period = self.period.key().into();
    }

    /// Procura arquivos novos e removidos na pasta da biblioteca.
    pub fn reindex(&self, core: &Core, tell: bool) {
        let root = core.library_root();
        core.background(move |l| {
            let (new, gone) = l.reindex(&root)?;
            let args = [("new", &*new.to_string()), ("gone", &*gone.to_string())];
            Ok((tell || new + gone > 0).then(|| tr_with("gallery.reindexed", &args)))
        });
    }

    fn load(&mut self, core: &mut Core) {
        let day = 86_400;
        let now = chrono::Local::now();
        let midnight =
            now.timestamp() - (now.timestamp() + now.offset().local_minus_utc() as i64).rem_euclid(day);
        self.query.since = match self.period {
            Period::Any => 0,
            Period::Today => midnight,
            Period::Week => midnight - 6 * day,
            Period::Month => midnight - 29 * day,
        };
        let key = (self.query.clone(), core.library_revision);
        if self.loaded.as_ref() == Some(&key) {
            return;
        }
        match core.library.list(&self.query, 0, usize::MAX >> 1) {
            Ok(v) => self.items = v,
            Err(e) => core.toast(format!("{e:#}"), true),
        }
        self.games = core.library.games().unwrap_or_default();
        self.selected.retain(|id| self.items.iter().any(|i| i.id == *id));
        self.anchor = self.anchor.filter(|a| self.items.iter().any(|i| i.id == *a));
        self.loaded = Some(key);
    }

    fn filters(&mut self, ui: &mut Ui, core: &mut Core) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
            let kinds = [
                (None, "gallery.all_kinds"),
                (Some(MediaKind::Replay), "gallery.clips"),
                (Some(MediaKind::Recording), "gallery.recordings"),
                (Some(MediaKind::Screenshot), "gallery.screenshots"),
                (Some(MediaKind::Edited), "gallery.edited"),
                (Some(MediaKind::Gif), "gallery.gifs"),
            ];
            for (kind, label) in kinds {
                let on = self.query.kind == kind;
                if theme::tab(ui, &tr_dyn(label), on, size::SECONDARY, 36.0).clicked() {
                    self.query.kind = kind;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().combo_width = 130.0;
            let q = &mut self.query;
            let search = TextEdit::singleline(&mut q.text)
                .hint_text(tr("gallery.search"))
                .desired_width(if ui.available_width() < 900.0 { 130.0 } else { 190.0 });
            let r = ui.add(search.margin(Margin::symmetric(10, 8)));
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                r.request_focus();
            }
            let b = vec2(36.0, size::CONTROL);
            if theme::icon_state(ui, Icon::Star, tr("gallery.favorites"), b, q.favorites).clicked() {
                q.favorites = !q.favorites;
            }
            let games: Vec<_> =
                std::iter::once(None).chain(self.games.iter().map(|g| Some(g.0.clone()))).collect();
            theme::combo(ui, "game", &mut q.game, &games, |g| match g {
                None => tr("gallery.all_games").into(),
                Some(g) => {
                    let n = self.games.iter().find(|x| x.0 == *g).map_or(0, |x| x.1);
                    format!("{g} ({n})")
                }
            });
            theme::combo(ui, "period", &mut self.period, &Period::ALL, |p| {
                tr_dyn(&format!("period.{}", p.key()))
            });
            let min = [0, 10, 60, 300, 1800];
            let mut secs = q.min_duration / 1_000_000_000;
            theme::combo(ui, "duration", &mut secs, &min, |s| {
                if *s == 0 { tr("gallery.any_duration").into() } else { format!("≥ {}", clock(*s as f64)) }
            });
            q.min_duration = secs * 1_000_000_000;
            let (mut field, mut down) = direction(q.sort);
            theme::combo(ui, "sort", &mut field, &Sort::FIELDS.map(|f| f.0), |f| {
                tr_dyn(&format!("sort.{f}"))
            });
            let (icon, hint) = if down { (Icon::Chevron, "sort.down") } else { (Icon::ChevronUp, "sort.up") };
            if theme::icon_state(ui, icon, tr(hint), b, false).clicked() {
                down = !down;
            }
            q.sort = sorted_by(field, down);
        });
        self.remember(&mut core.settings.interface);
    }

    fn keys(&mut self, ui: &mut Ui, core: &mut Core, media: &mut Media) {
        if media.busy()
            || self.peek.is_some()
            || ui.ctx().any_popup_open()
            || ui.ctx().egui_wants_keyboard_input()
        {
            return;
        }
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        if pressed(ui, Modifiers::NONE, Key::F5) {
            self.reindex(core, true);
        }
        if pressed(ui, Modifiers::COMMAND, Key::A) {
            // Só o que a busca e os filtros mostram.
            self.selected = self.items.iter().map(|i| i.id).collect();
        }
        if pressed(ui, Modifiers::NONE, Key::Escape) {
            self.selected.clear();
        }
        let mut acts = vec![];
        if shift_delete(ui) {
            acts.push(Act::Erase);
        } else if pressed(ui, Modifiers::NONE, Key::Delete) {
            acts.push(Act::Trash);
        }
        let one = self.selected.len() == 1;
        if pressed(ui, Modifiers::NONE, Key::F2) && one {
            acts.push(Act::Rename);
        }
        if pressed(ui, Modifiers::NONE, Key::Enter) && one {
            acts.push(Act::Open);
        }
        if pressed(ui, Modifiers::COMMAND, Key::E) && one {
            acts.push(Act::Edit);
        }
        if pressed(ui, shift, Key::C) {
            acts.push(Act::CopyPath);
        }
        if ui.input(|i| i.events.contains(&Event::Copy)) {
            acts.push(Act::CopyFiles);
        }
        if !self.selected.is_empty() {
            for a in acts {
                media.act(core, a, self.chosen());
            }
            if pressed(ui, Modifiers::NONE, Key::Space)
                && let Some(i) = self.chosen().into_iter().next()
            {
                let content = Content::open(ui.ctx(), &i);
                self.peek = Some((i, content));
            }
        }
    }

    fn selection_bar(&mut self, ui: &mut Ui, core: &mut Core, media: &mut Media) {
        let act = Frame::new()
            .fill(theme::PANEL)
            .corner_radius(theme::radius::PANEL)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let chosen = || self.items.iter().filter(|i| self.selected.contains(&i.id));
                    let size: u64 = chosen().map(|i| i.size).sum();
                    let locked = chosen().filter(|i| i.protected).count();
                    let video = self.selected.len() == 1 && chosen().all(Item::is_video);
                    let n = self.selected.len().to_string();
                    let args = [("n", &*n), ("size", &*human_bytes(size))];
                    let key =
                        if self.selected.len() == 1 { "gallery.selection_one" } else { "gallery.selection" };
                    ui.label(theme::bold(tr_with(key, &args), 13.0));
                    if locked > 0 {
                        theme::glyph(ui, Icon::Lock, 13.0, theme::WARNING).on_hover_text(tr_with(
                            "gallery.selection_locked",
                            &[("n", &locked.to_string())],
                        ));
                    }
                    let mut act = None;
                    if video && ui.button(tr("media.edit")).clicked() {
                        act = Some(Act::Edit);
                    }
                    for (text, a) in [
                        (tr("media.favorite"), Act::Favorite),
                        (tr("media.protect"), Act::Protect),
                        (tr("media.move"), Act::Move),
                        (tr("media.delete"), Act::Delete),
                    ] {
                        if ui.button(text).clicked() {
                            act = Some(a);
                        }
                    }
                    if ui.button(tr("gallery.clear")).clicked() {
                        self.selected.clear();
                    }
                    act
                })
                .inner
            })
            .inner;
        if let Some(a) = act {
            media.act(core, a, self.chosen());
        }
    }

    fn grid(&mut self, ui: &mut Ui, core: &mut Core, media: &mut Media) {
        let gap = 14.0;
        let width = ui.available_width() - 14.0;
        let want = core.settings.interface.thumbnail_width.clamp(160.0, 420.0);
        let cols = ((width + gap) / (want + gap)).floor().max(1.0);
        let w = ((width - gap * (cols - 1.0)) / cols).floor();
        let (cols, rows) = (cols as usize, self.items.len().div_ceil(cols as usize));
        ScrollArea::vertical().id_salt("grid").auto_shrink(false).show_rows(
            ui,
            tile_height(w) + gap,
            rows,
            |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        let end = ((row + 1) * cols).min(self.items.len());
                        for i in row * cols..end {
                            let item = self.items[i].clone();
                            let r = tile(ui, core, &item, w, self.selected.contains(&item.id));
                            self.interact(core, media, i, &r);
                        }
                    });
                    ui.add_space(gap - ui.spacing().item_spacing.y);
                }
            },
        );
    }

    fn list(&mut self, ui: &mut Ui, core: &mut Core, media: &mut Media) {
        const H: f32 = 52.0;
        ScrollArea::vertical().id_salt("list").auto_shrink(false).show_rows(
            ui,
            H,
            self.items.len(),
            |ui, range| {
                for i in range {
                    let item = self.items[i].clone();
                    let (rect, r) = place(ui, &item, vec2(ui.available_width() - 14.0, H));
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, item.file_name()));
                    let on = self.selected.contains(&item.id);
                    if on || r.hovered() || r.has_focus() {
                        let fill = if on { theme::ACCENT_SUBTLE } else { theme::PANEL };
                        ui.painter().rect_filled(rect, theme::radius::BUTTON, fill);
                    }
                    let img = Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(75.0, 42.0));
                    ui.painter().rect_filled(img, theme::radius::THUMB, Color32::BLACK);
                    if let Some(t) = core.thumbs.get(&item) {
                        paint_fit(ui, img, &t, true);
                    }
                    let text = |x: f32, w: f32, y: f32, s: String, color: Color32| {
                        let t = WidgetText::from(RichText::new(s).size(12.5).color(color));
                        let g = t.into_galley(ui, Some(TextWrapMode::Truncate), w, TextStyle::Body);
                        let y = rect.top() + y - g.size().y / 2.0;
                        ui.painter().galley(pos2(rect.left() + x, y), g, color);
                    };
                    let w = rect.width();
                    let right = 430.0_f32.min(w * 0.5);
                    let star = if item.favorite { 18.0 } else { 0.0 };
                    if item.favorite {
                        let at = Rect::from_center_size(rect.min + vec2(99.0, 18.0), Vec2::splat(13.0));
                        theme::icon(ui.painter(), at, Icon::Star, theme::WARNING);
                    }
                    text(92.0 + star, w - right - 100.0 - star, 18.0, item.file_name(), theme::TEXT);
                    text(92.0, w - right - 100.0, 36.0, item.game.clone(), theme::MUTED);
                    let cells = [
                        (
                            0.0,
                            if item.duration > 0 { clock(item.duration as f64 / 1e9) } else { String::new() },
                        ),
                        (0.17, format!("{}×{}", item.width, item.height)),
                        (0.42, human_bytes(item.size)),
                        (0.62, date(item.created)),
                    ];
                    for (at, s) in cells {
                        text(w - right + at * right, right * 0.38, 26.0, s, theme::MUTED);
                    }
                    self.interact(core, media, i, &r);
                }
            },
        );
    }

    /// Seleção e menu de contexto de um item.
    fn interact(&mut self, core: &mut Core, media: &mut Media, i: usize, r: &Response) {
        let id = self.items[i].id;
        let m = r.ctx.input(|i| i.modifiers);
        if r.double_clicked() {
            self.selected = HashSet::from([id]);
            media.act(core, Act::Open, self.chosen());
        } else if r.clicked() {
            if m.shift {
                let a = self.anchor.and_then(|a| self.items.iter().position(|i| i.id == a)).unwrap_or(i);
                if !m.command {
                    self.selected.clear();
                }
                self.selected.extend(self.items[a.min(i)..=a.max(i)].iter().map(|i| i.id));
            } else if m.command {
                if !self.selected.remove(&id) {
                    self.selected.insert(id);
                }
                self.anchor = Some(id);
            } else if self.selected == HashSet::from([id]) {
                media.act(core, Act::Open, self.chosen());
            } else {
                self.selected = HashSet::from([id]);
                self.anchor = Some(id);
            }
        }
        if r.secondary_clicked() && !self.selected.contains(&id) {
            self.selected = HashSet::from([id]);
            self.anchor = Some(id);
        }
        let one = self.selected.len() <= 1;
        let act = Media::context(r, &self.items[i], one);
        if let Some(a) = act {
            media.act(core, a, self.chosen());
        }
    }

    #[cfg(test)]
    pub fn is_selected(&self, id: i64) -> bool {
        self.selected.contains(&id)
    }
    #[cfg(test)]
    pub fn filter(&mut self, text: &str) {
        self.query.text = text.into();
    }

    /// Solta arquivos prestes a ser excluídos.
    pub fn release(&mut self, items: &[Item]) {
        self.peek = None;
        self.selected.retain(|s| !items.iter().any(|i| i.id == *s));
    }

    fn chosen(&self) -> Vec<Item> {
        self.items.iter().filter(|i| self.selected.contains(&i.id)).cloned().collect()
    }

    /// Imagem grande por cima da galeria; Espaço ou Esc fecha.
    fn quick_look(&mut self, ui: &mut Ui, core: &mut Core) {
        let Some((item, content)) = &mut self.peek else { return };
        let mut close = false;
        let m = theme::modal("quick-look").show(ui.ctx(), |ui| {
            let room = ui.ctx().content_rect().size() - vec2(96.0, 130.0);
            let ratio = item.width.max(1) as f32 / item.height.max(1) as f32;
            let w = room.x.min(room.y * ratio);
            let (area, _) = ui.allocate_exact_size(vec2(w, w / ratio), Sense::hover());
            ui.painter().rect_filled(area, 0.0, Color32::BLACK);
            content.draw(ui, area);
            ui.set_max_width(w);
            ui.add(Label::new(theme::muted(item.file_name())).truncate());
            close = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space));
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                core.open = Some(item.clone());
                core.page = crate::core::Page::Player;
                close = true;
            }
        });
        if close || m.should_close() {
            self.peek = None;
        }
    }
}

/// Uma gravação ou um replay ainda não terminou de ser escrito. Ele entra na
/// lista sozinho quando o motor avisa que o arquivo foi fechado e validado.
pub fn finalizing(ui: &mut Ui, core: &Core) {
    if core.finalizing() {
        ui.add(Spinner::new().size(14.0));
        ui.label(theme::muted(tr("media.finalizing")));
    }
}

/// Direção da ordem: `true` é decrescente.
fn direction(sort: Sort) -> (&'static str, bool) {
    let f = Sort::FIELDS.iter().find(|f| f.1 == sort || f.2 == sort).unwrap_or(&Sort::FIELDS[0]);
    (f.0, f.2 == sort)
}

fn sorted_by(field: &str, down: bool) -> Sort {
    let f = Sort::FIELDS.iter().find(|f| f.0 == field).unwrap_or(&Sort::FIELDS[0]);
    if down { f.2 } else { f.1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_fields_cover_every_order() {
        for (s, _) in Sort::ALL {
            let (f, down) = direction(s);
            assert_eq!(sorted_by(f, down), s);
        }
    }

    #[test]
    fn filters_survive_a_restart() {
        let mut g = Gallery::default();
        g.query.kind = Some(MediaKind::Replay);
        g.query.favorites = true;
        g.query.game = Some("Jogo".into());
        g.query.min_duration = 60_000_000_000;
        g.query.sort = Sort::NameDesc;
        g.period = Period::Week;
        let mut i = Interface::default();
        g.remember(&mut i);
        let mut back = Gallery::default();
        back.restore(&i);
        assert_eq!(back.query, g.query);
        assert!(back.period == Period::Week);
        assert_eq!(Gallery::default().query, {
            let mut d = Gallery::default();
            d.restore(&Interface::default());
            d.query
        });
    }
}
