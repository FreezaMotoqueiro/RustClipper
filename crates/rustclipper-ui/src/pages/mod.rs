mod audio;
mod diagnostics;
mod editor;
mod export;
mod gallery;
mod games;
mod hotkeys;
mod performance;
mod player;
mod record;
mod replay;
mod settings;
pub mod source;
mod updates;
mod video;
pub mod wizard;

use crate::components::media::Media;
use crate::core::{Area, Core, Page};
use eframe::egui::*;

#[derive(Default)]
pub struct Pages {
    pub wizard: wizard::Wizard,
    media: Media,
    pub gallery: gallery::Gallery,
    player: player::Viewer,
    pub editor: editor::Editor,
    games: games::Games,
    updates: updates::Updates,
    shown: Option<Page>,
}

impl Pages {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        if self.shown.is_none() {
            // Uma vez por abertura, para os clipes recentes já nascerem certos.
            if core.settings.gallery.auto_refresh {
                self.gallery.reindex(core, false);
            }
        }
        if self.shown != Some(core.page) {
            // Sair do player libera o decodificador.
            if self.shown == Some(Page::Player) {
                self.player.close();
            }
            // Na abertura, a lista chega assim que o motor responde.
            let first = self.shown.is_none();
            if !first && matches!(core.page, Page::Record | Page::Audio | Page::Settings) {
                core.backend.refresh_sources();
            }
            self.shown = Some(core.page);
        }
        if core.page != Page::Editor {
            self.editor.pause();
        }
        if let Some(c) = self.media.deletion.take() {
            // Os arquivos são soltos antes de a exclusão começar.
            self.editor.release(core, &c.items);
            self.player.close();
            self.gallery.release(&c.items);
            self.media.deletion.run(core, c);
        }
        // Estas páginas controlam a própria altura.
        match core.page {
            Page::Record => record::show(ui, core, &mut self.media),
            Page::Gallery => self.gallery.show(ui, core, &mut self.media),
            Page::Player => self.player.show(ui, core),
            Page::Editor => self.editor.show(ui, core, &mut self.media),
            page if page.area() == Area::Settings => {
                settings::categories(ui, core);
                self.scrolled(ui, core);
            }
            _ => self.scrolled(ui, core),
        }
        self.media.dialogs(ui, core);
    }

    fn scrolled(&mut self, ui: &mut Ui, core: &mut Core) {
        let id = (core.page as u8, core.category as u8);
        ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
            // Reserva a faixa da barra de rolagem.
            let margin = Margin { right: 12, bottom: 12, ..Default::default() };
            Frame::new().inner_margin(margin).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1180.0));
                ui.spacing_mut().item_spacing.y = 10.0;
                match core.page {
                    Page::Replay => replay::show(ui, core),
                    Page::Audio => audio::show(ui, core),
                    Page::Video => video::show(ui, core),
                    Page::Hotkeys => hotkeys::show(ui, core),
                    Page::Games => self.games.show(ui, core),
                    Page::Performance => performance::show(ui, core),
                    Page::Settings => settings::show(ui, core),
                    Page::Updates => self.updates.show(ui, core),
                    Page::Diagnostics => diagnostics::show(ui, core),
                    Page::About => diagnostics::about(ui, core),
                    Page::Record | Page::Gallery | Page::Player | Page::Editor => {}
                }
            });
        });
    }
}

/// Duas colunas em janelas largas, uma em janelas estreitas.
pub fn two(
    ui: &mut Ui,
    core: &mut Core,
    left: impl FnOnce(&mut Ui, &mut Core),
    right: impl FnOnce(&mut Ui, &mut Core),
) {
    if ui.available_width() > 820.0 {
        ui.columns(2, |c| {
            for u in c.iter_mut() {
                u.spacing_mut().item_spacing.y = 10.0;
            }
            left(&mut c[0], core);
            right(&mut c[1], core);
        });
    } else {
        left(ui, core);
        right(ui, core);
    }
}

pub fn date(secs: i64) -> String {
    let format = rustclipper_core::i18n::tr("format.date");
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|d| d.with_timezone(&chrono::Local).format(format).to_string())
        .unwrap_or_default()
}

/// Cobre a área com a imagem sem distorcer.
pub fn paint_fit(ui: &Ui, rect: Rect, t: &TextureHandle, cover: bool) -> Rect {
    let s = t.resolution_vec2();
    let k = if cover {
        (rect.width() / s.x).max(rect.height() / s.y)
    } else {
        (rect.width() / s.x).min(rect.height() / s.y)
    };
    let img = Rect::from_center_size(rect.center(), s * k);
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).image(
        t.id(),
        img,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    img
}
