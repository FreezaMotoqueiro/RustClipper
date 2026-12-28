pub mod capture;
mod diagnostics;
mod editor;
mod export;
mod gallery;
mod games;
mod home;
mod performance;
mod player;
mod replay;
mod settings;
mod updates;
pub mod wizard;

use crate::core::{Core, Page};
use eframe::egui::*;

#[derive(Default)]
pub struct Pages {
    pub wizard: wizard::Wizard,
    gallery: gallery::Gallery,
    player: player::Viewer,
    editor: editor::Editor,
    games: games::Games,
    updates: updates::Updates,
    shown: Page,
}

impl Pages {
    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        if self.shown != core.page {
            // Sair do player libera o decodificador.
            if self.shown == Page::Player {
                self.player.close();
            }
            if matches!(core.page, Page::Capture | Page::Settings) {
                core.backend.refresh_sources();
            }
            self.shown = core.page;
        }
        // Estas páginas controlam a própria altura.
        match core.page {
            Page::Gallery => return self.gallery.show(ui, core),
            Page::Player => return self.player.show(ui, core),
            Page::Editor => return self.editor.show(ui, core),
            _ => {}
        }
        self.editor.pause();
        ScrollArea::vertical().id_salt(core.page as u8).auto_shrink(false).show(ui, |ui| {
            // Reserva a faixa da barra de rolagem.
            Frame::new().inner_margin(Margin { right: 12, bottom: 12, ..Default::default() }).show(
                ui,
                |ui| {
                    ui.set_max_width(ui.available_width().min(1180.0));
                    ui.spacing_mut().item_spacing.y = 10.0;
                    match core.page {
                        Page::Home => home::show(ui, core),
                        Page::Capture => capture::show(ui, core),
                        Page::Replay => replay::show(ui, core),
                        Page::Games => self.games.show(ui, core),
                        Page::Performance => performance::show(ui, core),
                        Page::Settings => settings::show(ui, core),
                        Page::Updates => self.updates.show(ui, core),
                        Page::Diagnostics => diagnostics::show(ui, core),
                        Page::About => diagnostics::about(ui, core),
                        Page::Gallery | Page::Player | Page::Editor => {}
                    }
                },
            );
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
