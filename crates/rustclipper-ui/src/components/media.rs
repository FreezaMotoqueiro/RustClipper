//! Ações sobre arquivos da biblioteca: menu, diálogos e área de transferência.
//! A galeria e os clipes recentes oferecem as mesmas.

use crate::core::{Core, Page, name};
use crate::pages::date;
use crate::theme;
use anyhow::{Context as _, Result};
use eframe::egui::*;
use rustclipper_core::estimate::{clock, human_bytes};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::naming::MediaKind;
use rustclipper_library::Item;
use std::path::PathBuf;

enum Dialog {
    Rename(i64, String),
    Delete(Vec<Item>),
    Properties(Box<Item>),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Act {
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

#[derive(Default)]
pub struct Media {
    dialog: Option<Dialog>,
    /// Mantido vivo: no X11 e no Wayland o conteúdo some com o dono.
    clipboard: Option<arboard::Clipboard>,
}

impl Media {
    /// Um diálogo está aberto e fica com o teclado.
    pub fn busy(&self) -> bool {
        self.dialog.is_some()
    }

    /// Menu do botão direito. `one` indica que só um item está em jogo.
    pub fn context(r: &Response, item: &Item, one: bool) -> Option<Act> {
        let mut act = None;
        r.context_menu(|ui| {
            theme::menu(ui, 190.0);
            let mut add = |ui: &mut Ui, on: bool, text: &str, a: Act| {
                if ui.add_enabled(on, Button::new(text)).clicked() {
                    act = Some(a);
                    ui.close();
                }
            };
            add(ui, one, tr(if item.is_video() { "media.play" } else { "media.open" }), Act::Open);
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
        act
    }

    pub fn act(&mut self, core: &mut Core, a: Act, items: Vec<Item>) {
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

    pub fn dialogs(&mut self, ui: &mut Ui, core: &mut Core) {
        let Some(mut d) = self.dialog.take() else { return };
        let mut keep = true;
        let m = theme::modal("media-dialog").show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            match &mut d {
                Dialog::Rename(id, text) => {
                    theme::dialog_title(ui, tr("media.rename"));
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
                    theme::dialog_title(ui, tr("media.delete"));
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
pub fn buttons(ui: &mut Ui, ok: &str, keep: &mut bool) -> bool {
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
