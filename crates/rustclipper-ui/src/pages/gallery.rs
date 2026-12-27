use super::home::{tile, tile_height};
use super::{date, paint_fit};
use crate::core::{Core, Page, name};
use crate::theme;
use anyhow::{Context as _, Result};
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_core::naming::MediaKind;
use rustclipper_library::{Item, Query, Sort};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Default)]
enum Period {
    #[default]
    Any,
    Today,
    Week,
    Month,
}

enum Dialog {
    Rename(i64, String),
    Delete(Vec<Item>),
    Properties(Box<Item>),
}

#[derive(Default)]
pub struct Gallery {
    query: Query,
    period: Period,
    loaded: Option<(Query, u64)>,
    items: Vec<Item>,
    games: Vec<(String, usize)>,
    selected: HashSet<i64>,
    /// Último item clicado, base da seleção com Shift.
    anchor: Option<usize>,
    dialog: Option<Dialog>,
    indexed: bool,
    /// Mantido vivo: no X11 e no Wayland o conteúdo some com o dono.
    clipboard: Option<arboard::Clipboard>,
}

enum Act {
    Open,
    Edit,
    Favorite,
    Protect,
    Rename,
    CopyFiles,
    CopyPath,
    CopyImage,
    Folder,
    External,
    Properties,
    Move,
    Delete,
}

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        if !self.indexed {
            self.indexed = true;
            self.query.sort = Sort::parse(&core.settings.interface.gallery_sort);
            self.reindex(core, false);
        }
        self.load(core);
        ui.horizontal(|ui| {
            ui.heading(tr("nav.gallery"));
            let size: u64 = self.items.iter().map(|i| i.size).sum();
            let n = self.items.len().to_string();
            ui.label(theme::muted(tr_with("gallery.count", &[("n", &n), ("size", &human_bytes(size))])));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(ui, theme::Icon::Refresh, tr("gallery.reindex"), 36.0).clicked() {
                    self.reindex(core, true);
                }
                let list = &mut core.settings.interface.gallery_list;
                ui.selectable_value(list, true, tr("gallery.list"));
                ui.selectable_value(list, false, tr("gallery.grid"));
                if !*list {
                    ui.spacing_mut().slider_width = 90.0;
                    ui.add(
                        Slider::new(&mut core.settings.interface.thumbnail_width, 160.0..=420.0)
                            .show_value(false),
                    );
                }
            });
        });
        self.filters(ui, core);
        self.keys(ui, core);
        if !self.selected.is_empty() {
            self.selection_bar(ui, core);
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
            self.list(ui, core);
        } else {
            self.grid(ui, core);
        }
        self.dialogs(ui, core);
    }

    fn reindex(&self, core: &Core, tell: bool) {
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
        self.anchor = None;
        self.loaded = Some(key);
    }

    fn filters(&mut self, ui: &mut Ui, core: &mut Core) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().combo_width = 130.0;
            let q = &mut self.query;
            let search =
                TextEdit::singleline(&mut q.text).hint_text(tr("gallery.search")).desired_width(210.0);
            let r = ui.add(search);
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                r.request_focus();
            }
            let kinds: Vec<_> = std::iter::once(None).chain(MediaKind::ALL.map(Some)).collect();
            theme::combo(ui, "kind", &mut q.kind, &kinds, |k| match k {
                None => tr("gallery.all_kinds").into(),
                Some(k) => tr_dyn(&format!("kind.{}", k.as_str())),
            });
            let games: Vec<_> =
                std::iter::once(None).chain(self.games.iter().map(|g| Some(g.0.clone()))).collect();
            theme::combo(ui, "game", &mut q.game, &games, |g| match g {
                None => tr("gallery.all_games").into(),
                Some(g) => {
                    let n = self.games.iter().find(|x| x.0 == *g).map_or(0, |x| x.1);
                    format!("{g} ({n})")
                }
            });
            let periods = [Period::Any, Period::Today, Period::Week, Period::Month];
            theme::combo(ui, "period", &mut self.period, &periods, |p| {
                tr(match p {
                    Period::Any => "period.any",
                    Period::Today => "period.today",
                    Period::Week => "period.week",
                    Period::Month => "period.month",
                })
                .into()
            });
            let min = [0, 10, 60, 300, 1800];
            let mut secs = q.min_duration / 1_000_000_000;
            theme::combo(ui, "duration", &mut secs, &min, |s| {
                if *s == 0 { tr("gallery.any_duration").into() } else { format!("≥ {}", clock(*s as f64)) }
            });
            q.min_duration = secs * 1_000_000_000;
            if theme::combo(ui, "sort", &mut q.sort, &Sort::ALL.map(|s| s.0), |s| {
                tr_dyn(&format!("sort.{}", s.key()))
            }) {
                core.settings.interface.gallery_sort = q.sort.key().into();
            }
            ui.toggle_value(&mut q.favorites, "★").on_hover_text(tr("gallery.favorites"));
        });
    }

    fn keys(&mut self, ui: &mut Ui, core: &mut Core) {
        if self.dialog.is_some() || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let hit = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND, Key::A) {
            self.selected = self.items.iter().map(|i| i.id).collect();
        }
        if hit(Modifiers::NONE, Key::Escape) {
            self.selected.clear();
        }
        let mut acts = vec![];
        if hit(Modifiers::NONE, Key::Delete) {
            acts.push(Act::Delete);
        }
        if hit(Modifiers::NONE, Key::F2) {
            acts.push(Act::Rename);
        }
        if hit(Modifiers::NONE, Key::Enter) {
            acts.push(Act::Open);
        }
        if ui.input(|i| i.events.contains(&Event::Copy)) {
            acts.push(Act::CopyFiles);
        }
        if !self.selected.is_empty() {
            for a in acts {
                self.act(core, a);
            }
        }
    }

    fn selection_bar(&mut self, ui: &mut Ui, core: &mut Core) {
        let act = Frame::new()
            .fill(theme::CARD)
            .corner_radius(8.0)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let n = self.selected.len();
                    ui.label(theme::bold(tr_with("gallery.selected", &[("n", &n.to_string())]), 13.0));
                    let mut act = None;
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
            self.act(core, a);
        }
    }

    fn grid(&mut self, ui: &mut Ui, core: &mut Core) {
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
                            let r = tile(ui, core, &item, w);
                            if self.selected.contains(&item.id) {
                                let rect = r.rect.expand(4.0);
                                ui.painter().rect_stroke(
                                    rect,
                                    8.0,
                                    Stroke::new(2.0, theme::ACCENT),
                                    StrokeKind::Middle,
                                );
                            }
                            self.interact(core, i, &r);
                        }
                    });
                    ui.add_space(gap - ui.spacing().item_spacing.y);
                }
            },
        );
    }

    fn list(&mut self, ui: &mut Ui, core: &mut Core) {
        const H: f32 = 52.0;
        ScrollArea::vertical().id_salt("list").auto_shrink(false).show_rows(
            ui,
            H,
            self.items.len(),
            |ui, range| {
                for i in range {
                    let item = self.items[i].clone();
                    let (rect, r) =
                        ui.allocate_exact_size(vec2(ui.available_width() - 14.0, H), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, item.file_name()));
                    let on = self.selected.contains(&item.id);
                    if on || r.hovered() || r.has_focus() {
                        let fill = if on { theme::ACCENT.gamma_multiply(0.25) } else { theme::CARD };
                        ui.painter().rect_filled(rect, 6.0, fill);
                    }
                    let img = Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(75.0, 42.0));
                    ui.painter().rect_filled(img, 4.0, Color32::BLACK);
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
                    let star = if item.favorite { "★ " } else { "" };
                    text(92.0, w - right - 100.0, 18.0, format!("{star}{}", item.file_name()), theme::TEXT);
                    text(92.0, w - right - 100.0, 36.0, item.game.clone(), theme::MUTED);
                    let cells = [
                        (0.0, clock(item.duration as f64 / 1e9)),
                        (0.17, format!("{}×{}", item.width, item.height)),
                        (0.42, human_bytes(item.size)),
                        (0.62, date(item.created)),
                    ];
                    for (at, s) in cells {
                        text(w - right + at * right, right * 0.38, 26.0, s, theme::MUTED);
                    }
                    self.interact(core, i, &r);
                }
            },
        );
    }

    /// Seleção e menu de contexto de um item.
    fn interact(&mut self, core: &mut Core, i: usize, r: &Response) {
        let id = self.items[i].id;
        let m = r.ctx.input(|i| i.modifiers);
        if r.double_clicked() {
            self.selected = HashSet::from([id]);
            self.act(core, Act::Open);
        } else if r.clicked() {
            if m.shift {
                let a = self.anchor.unwrap_or(i);
                if !m.command {
                    self.selected.clear();
                }
                self.selected.extend(self.items[a.min(i)..=a.max(i)].iter().map(|i| i.id));
            } else if m.command {
                if !self.selected.remove(&id) {
                    self.selected.insert(id);
                }
                self.anchor = Some(i);
            } else if self.selected == HashSet::from([id]) {
                self.act(core, Act::Open);
            } else {
                self.selected = HashSet::from([id]);
                self.anchor = Some(i);
            }
        }
        if r.secondary_clicked() && !self.selected.contains(&id) {
            self.selected = HashSet::from([id]);
            self.anchor = Some(i);
        }
        let item = self.items[i].clone();
        let one = self.selected.len() <= 1;
        let mut act = None;
        r.context_menu(|ui| {
            let mut add = |ui: &mut Ui, on: bool, text: &str, a: Act| {
                if ui.add_enabled(on, Button::new(text)).clicked() {
                    act = Some(a);
                    ui.close();
                }
            };
            add(ui, one, tr("media.open"), Act::Open);
            add(ui, one && item.is_video(), tr("media.edit"), Act::Edit);
            add(ui, one, tr("media.external"), Act::External);
            add(ui, one, tr("media.folder"), Act::Folder);
            ui.separator();
            add(
                ui,
                true,
                tr(if item.favorite { "media.unfavorite" } else { "media.favorite" }),
                Act::Favorite,
            );
            add(ui, true, tr(if item.protected { "media.unprotect" } else { "media.protect" }), Act::Protect);
            ui.separator();
            add(ui, true, tr("media.copy"), Act::CopyFiles);
            add(ui, true, tr("media.copy_path"), Act::CopyPath);
            if item.kind == MediaKind::Screenshot {
                add(ui, one, tr("media.copy_image"), Act::CopyImage);
            }
            ui.separator();
            add(ui, one, tr("media.rename"), Act::Rename);
            add(ui, true, tr("media.move"), Act::Move);
            add(ui, one, tr("media.properties"), Act::Properties);
            add(ui, true, tr("media.delete"), Act::Delete);
        });
        if let Some(a) = act {
            self.act(core, a);
        }
    }

    fn chosen(&self) -> Vec<Item> {
        self.items.iter().filter(|i| self.selected.contains(&i.id)).cloned().collect()
    }

    fn act(&mut self, core: &mut Core, a: Act) {
        let items = self.chosen();
        let Some(first) = items.first().cloned() else { return };
        let r = self.try_act(core, a, items, first);
        core.report(r);
    }

    fn try_act(&mut self, core: &mut Core, a: Act, items: Vec<Item>, first: Item) -> Result<()> {
        match a {
            Act::Open => {
                core.open = Some(first);
                core.page = Page::Player;
            }
            Act::Edit => {
                core.open = Some(first);
                core.page = Page::Editor;
            }
            Act::Favorite | Act::Protect => {
                let fav = matches!(a, Act::Favorite);
                // Um grupo misto é marcado por inteiro antes de ser desmarcado.
                let on = !items.iter().all(|i| if fav { i.favorite } else { i.protected });
                for i in &items {
                    if fav {
                        core.library.set_favorite(i.id, on)?
                    } else {
                        core.library.set_protected(i.id, on)?
                    }
                }
                core.library_revision += 1;
            }
            Act::Rename => {
                let stem = first.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                self.dialog = Some(Dialog::Rename(first.id, stem));
            }
            Act::CopyFiles => {
                let paths: Vec<PathBuf> = items.into_iter().map(|i| i.path).collect();
                self.clipboard()?.set().file_list(&paths)?;
                core.toast(tr("common.copied"), false);
            }
            Act::CopyPath => {
                let text: Vec<String> = items.iter().map(|i| i.path.display().to_string()).collect();
                self.clipboard()?.set_text(text.join("\n"))?;
                core.toast(tr("common.copied"), false);
            }
            Act::CopyImage => {
                let img = image::open(&first.path)?.into_rgba8();
                let (w, h) = (img.width() as usize, img.height() as usize);
                let data = arboard::ImageData { width: w, height: h, bytes: img.into_raw().into() };
                self.clipboard()?.set_image(data)?;
                core.toast(tr("common.copied"), false);
            }
            Act::Folder => core.reveal(&first.path),
            Act::External => core.open_path(&first.path),
            Act::Properties => self.dialog = Some(Dialog::Properties(Box::new(first))),
            Act::Move => {
                if let Some(dir) = rfd::FileDialog::new().set_directory(core.library_root()).pick_folder() {
                    core.background(move |l| {
                        for i in &items {
                            l.move_to(i.id, &dir)?;
                        }
                        Ok(Some(tr_with("gallery.moved", &[("n", &items.len().to_string())])))
                    });
                }
            }
            Act::Delete => self.dialog = Some(Dialog::Delete(items)),
        }
        Ok(())
    }

    fn clipboard(&mut self) -> Result<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Some(arboard::Clipboard::new()?);
        }
        self.clipboard.as_mut().context("clipboard")
    }

    fn dialogs(&mut self, ui: &mut Ui, core: &mut Core) {
        let Some(mut d) = self.dialog.take() else { return };
        let mut keep = true;
        let m = Modal::new(Id::unique("gallery-dialog")).show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            match &mut d {
                Dialog::Rename(id, text) => {
                    ui.label(theme::bold(tr("media.rename"), 16.0));
                    let r = ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY));
                    r.request_focus();
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if buttons(ui, tr("media.rename"), &mut keep) || enter {
                        let r = core.library.rename(*id, text).map(|_| ());
                        keep = r.is_err();
                        core.report(r);
                        core.library_revision += 1;
                    }
                }
                Dialog::Delete(items) => {
                    let locked = items.iter().filter(|i| i.protected).count();
                    let n = (items.len() - locked).to_string();
                    ui.label(theme::bold(tr("media.delete"), 16.0));
                    ui.label(tr_with("gallery.delete_ask", &[("n", &n)]));
                    if let [one] = items.as_slice() {
                        ui.label(theme::muted(one.file_name()));
                    }
                    if locked > 0 {
                        ui.colored_label(
                            theme::WARNING,
                            tr_with("gallery.locked", &[("n", &locked.to_string())]),
                        );
                    }
                    if buttons(ui, tr("media.delete"), &mut keep) {
                        keep = false;
                        let items: Vec<Item> = items.iter().filter(|i| !i.protected).cloned().collect();
                        for i in &items {
                            core.thumbs.forget(i.id);
                        }
                        core.background(move |l| {
                            for i in &items {
                                l.delete(i.id, false)?;
                            }
                            Ok(Some(tr_with("gallery.deleted", &[("n", &items.len().to_string())])))
                        });
                    }
                }
                Dialog::Properties(i) => {
                    ui.label(theme::bold(i.file_name(), 15.0));
                    Grid::new("props").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
                        for (k, v) in [
                            (tr("props.type"), name("kind", &i.kind)),
                            (tr("home.game"), i.game.clone()),
                            (tr("props.date"), date(i.created)),
                            (tr("props.duration"), clock(i.duration as f64 / 1e9)),
                            (tr("video.resolution"), format!("{} × {}", i.width, i.height)),
                            ("FPS", format!("{:.2}", i.fps)),
                            (tr("video.codec"), i.codec.clone()),
                            (tr("props.size"), human_bytes(i.size)),
                            (tr("props.path"), i.path.display().to_string()),
                        ] {
                            ui.label(theme::muted(k));
                            ui.add(Label::new(v).wrap());
                            ui.end_row();
                        }
                    });
                    if ui.button(tr("common.close")).clicked() {
                        keep = false;
                    }
                }
            }
        });
        if keep && !m.should_close() {
            self.dialog = Some(d);
        }
    }
}

/// Botões padrão dos diálogos; `true` quando confirmado.
fn buttons(ui: &mut Ui, ok: &str, keep: &mut bool) -> bool {
    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let done = theme::primary(ui, ok).clicked();
        if ui.button(tr("common.cancel")).clicked() {
            *keep = false;
        }
        done
    })
    .inner
}
