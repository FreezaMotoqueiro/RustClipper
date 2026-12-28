//! Exclusão de arquivos: diálogos, liberação dos que estão em uso e resumo.

use super::media::buttons;
use crate::core::{Core, name};
use crate::pages::paint_fit;
use crate::theme;
use crossbeam_channel::{Receiver, bounded};
use eframe::egui::*;
use rustclipper_core::estimate::human_bytes;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::DeleteMode;
use rustclipper_library::{Item, Removal};
use std::path::PathBuf;

/// Pedido feito por um botão, menu ou tecla.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish {
    /// O que o usuário escolheu nas configurações.
    Preferred,
    Trash,
    Erase,
}

enum Stage {
    Choose,
    Trash,
    Erase,
    /// A lixeira falhou; os arquivos estão no lugar.
    TrashFailed(String),
}

struct Ask {
    items: Vec<Item>,
    stage: Stage,
    /// O foco inicial já foi para o botão seguro.
    focused: bool,
}

/// Confirmada, esperando o editor e o player soltarem os arquivos.
pub struct Confirmed {
    pub items: Vec<Item>,
    pub permanent: bool,
}

#[derive(Default)]
pub struct Deletion {
    ask: Option<Ask>,
    confirmed: Option<Confirmed>,
    running: Option<(Vec<Item>, Receiver<Removal>)>,
}

impl Deletion {
    pub fn asking(&self) -> bool {
        self.ask.is_some()
    }

    /// Só uma exclusão por vez.
    pub fn start(&mut self, core: &Core, items: Vec<Item>, wish: Wish) {
        if self.ask.is_some() || self.confirmed.is_some() || self.running.is_some() || items.is_empty() {
            return;
        }
        let g = &core.settings.gallery;
        let stage = match (wish, g.delete) {
            (Wish::Trash, _) | (Wish::Preferred, DeleteMode::Trash) => Stage::Trash,
            (Wish::Erase, _) | (Wish::Preferred, DeleteMode::Permanent) => Stage::Erase,
            (Wish::Preferred, DeleteMode::Ask) => Stage::Choose,
        };
        let special =
            items.iter().any(|i| i.protected || core.exporting.holds(&i.path) || core.is_unsaved(&i.path));
        let a = Ask { items, stage, focused: false };
        if matches!(a.stage, Stage::Trash) && !g.confirm_trash && !special {
            self.confirm(core, a.items, false);
        } else {
            self.ask = Some(a);
        }
    }

    fn confirm(&mut self, core: &Core, items: Vec<Item>, permanent: bool) {
        let items: Vec<Item> = items.into_iter().filter(|i| !core.exporting.holds(&i.path)).collect();
        if !items.is_empty() {
            self.confirmed = Some(Confirmed { items, permanent });
            core.ctx.request_repaint();
        }
    }

    /// Itens confirmados. Quem chama solta os arquivos e então usa `run`.
    pub fn take(&mut self) -> Option<Confirmed> {
        self.confirmed.take()
    }

    pub fn run(&mut self, core: &mut Core, c: Confirmed) {
        let paths: Vec<PathBuf> = c.items.iter().map(|i| i.path.clone()).collect();
        for i in &c.items {
            core.thumbs.forget(i.id);
        }
        let (ids, permanent) = (c.items.iter().map(|i| i.id).collect::<Vec<_>>(), c.permanent);
        let (tx, rx) = bounded(1);
        let (thumbs, root) = (core.thumbs.activity(), core.library_root());
        core.background(move |l| {
            // No Windows, uma miniatura em andamento impede a exclusão.
            thumbs.wait_for(&paths);
            let r = l.delete_all(&ids, permanent);
            if r.stale
                && let Err(e) = l.reindex(&root)
            {
                tracing::error!("reconciliação do índice: {e:#}");
            }
            let _ = tx.send(r);
            Ok(None)
        });
        self.running = Some((c.items, rx));
    }

    pub fn show(&mut self, ui: &mut Ui, core: &mut Core) {
        let done = self.running.as_ref().and_then(|(_, rx)| match rx.try_recv() {
            Ok(r) => Some(Some(r)),
            Err(e) => e.is_disconnected().then_some(None),
        });
        if let Some(r) = done {
            let items = self.running.take().map(|r| r.0).unwrap_or_default();
            if let Some(r) = r {
                self.finished(core, items, r);
            }
        }
        let Some(mut a) = self.ask.take() else { return };
        let mut keep = true;
        let mut answer = None;
        let m = theme::modal("delete-dialog").show(ui.ctx(), |ui| {
            ui.set_width(460.0);
            answer = body(ui, core, &mut a, &mut keep);
        });
        if let Some(permanent) = answer {
            self.confirm(core, a.items, permanent);
        } else if keep && !m.should_close() {
            self.ask = Some(a);
        }
    }

    fn finished(&mut self, core: &mut Core, items: Vec<Item>, r: Removal) {
        if r.deleted + r.protected > 0 {
            core.toast(summary(&r), false);
        }
        let Some((first, error)) = r.failed.first() else { return };
        if !r.permanent {
            let left: Vec<Item> = items
                .into_iter()
                .filter(|i| r.failed.iter().flat_map(|f| &f.0).any(|f| f.id == i.id))
                .collect();
            if !left.is_empty() {
                // Nunca vira exclusão permanente sozinha: o usuário decide.
                self.ask =
                    Some(Ask { items: left, stage: Stage::TrashFailed(error.clone()), focused: false });
                return;
            }
        }
        let name = first.as_ref().map(Item::file_name).unwrap_or_default();
        let n = r.failed.len().to_string();
        let args = [("n", &*n), ("name", &*name), ("error", error)];
        let key = if r.failed.len() == 1 { "gallery.delete_failed" } else { "gallery.delete_failed_many" };
        core.toast(tr_with(key, &args), true);
    }
}

/// Frase com a contagem, no singular ou no plural.
fn count(one: &'static str, many: &'static str, n: usize) -> String {
    if n == 1 { tr(one).into() } else { tr_with(many, &[("n", &n.to_string())]) }
}

fn summary(r: &Removal) -> String {
    let mut out = vec![];
    if r.deleted > 0 && r.permanent {
        out.push(count("gallery.deleted_one", "gallery.deleted", r.deleted));
    } else if r.deleted > 0 {
        out.push(count("gallery.trashed_one", "gallery.trashed", r.deleted));
    }
    if r.protected > 0 {
        out.push(count("gallery.kept_one", "gallery.kept", r.protected));
    }
    out.join(" ")
}

/// Conteúdo do diálogo; devolve se a exclusão confirmada é permanente.
fn body(ui: &mut Ui, core: &mut Core, a: &mut Ask, keep: &mut bool) -> Option<bool> {
    let (locked, free): (Vec<&Item>, Vec<&Item>) = a.items.iter().partition(|i| i.protected);
    let n = free.len();
    let title = match &a.stage {
        Stage::Choose => tr("gallery.how_ask").into(),
        Stage::Trash => count("gallery.trash_ask_one", "gallery.trash_ask", n),
        Stage::Erase => count("gallery.erase_ask_one", "gallery.erase_ask", n),
        Stage::TrashFailed(_) => tr("gallery.trash_failed").into(),
    };
    if free.is_empty() {
        theme::dialog_title(ui, tr("media.delete"));
        ui.add(Label::new(tr("gallery.all_locked")).wrap());
        ui.add_space(8.0);
        *keep &= !ui.button(tr("common.close")).clicked();
        return None;
    }
    theme::dialog_title(ui, &title);
    if let Stage::TrashFailed(e) = &a.stage {
        ui.add(Label::new(tr_with("gallery.trash_failed_hint", &[("error", e)])).wrap());
        ui.add_space(4.0);
    }
    if let [one] = free.as_slice() {
        ui.horizontal(|ui| {
            let (img, _) = ui.allocate_exact_size(vec2(112.0, 63.0), Sense::hover());
            ui.painter().rect_filled(img, theme::radius::THUMB, Color32::BLACK);
            if let Some(t) = core.thumbs.get(one) {
                paint_fit(ui, img, &t, true);
            }
            ui.vertical(|ui| {
                ui.add(Label::new(theme::bold(one.file_name(), theme::size::BODY)).truncate());
                let info = format!("{} · {}", name("kind", &one.kind), human_bytes(one.size));
                ui.label(theme::muted(info));
            });
        });
    } else {
        let size: u64 = free.iter().map(|i| i.size).sum();
        ui.label(theme::muted(tr_with("gallery.total", &[("size", &human_bytes(size))])));
    }
    if matches!(a.stage, Stage::Erase) {
        ui.colored_label(theme::WARNING, tr("gallery.erase_warning"));
    }
    if !locked.is_empty() {
        ui.label(theme::muted(count("gallery.locked_one", "gallery.locked", locked.len())));
    }
    if let Some(i) = free.iter().find(|i| core.exporting.holds(&i.path)) {
        let text = tr_with("gallery.exporting", &[("name", &i.file_name())]);
        ui.add(Label::new(RichText::new(text).color(theme::WARNING)).wrap());
    }
    if let Some(i) = free.iter().find(|i| core.is_unsaved(&i.path)) {
        let text = tr_with("gallery.unsaved", &[("name", &i.file_name())]);
        ui.add(Label::new(RichText::new(text).color(theme::WARNING)).wrap());
    }
    match &a.stage {
        Stage::Trash => buttons(ui, tr("media.trash"), keep).then_some(false),
        Stage::Choose => {
            ui.add_space(8.0);
            let mut answer = None;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::primary(ui, tr("media.trash")).clicked() {
                    answer = Some(false);
                }
                if ui.button(tr("media.erase")).clicked() {
                    (a.stage, a.focused) = (Stage::Erase, false);
                }
                *keep &= !ui.button(tr("common.cancel")).clicked();
            });
            answer
        }
        Stage::TrashFailed(_) => {
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let cancel = ui.button(tr("common.cancel"));
                if !std::mem::replace(&mut a.focused, true) {
                    cancel.request_focus();
                }
                *keep &= !cancel.clicked();
                if ui.button(tr("media.erase")).clicked() {
                    // Passa pela confirmação própria da exclusão permanente.
                    (a.stage, a.focused) = (Stage::Erase, false);
                }
            });
            None
        }
        Stage::Erase => {
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let erase = theme::primary(ui, tr("media.erase")).clicked();
                let cancel = ui.button(tr("common.cancel"));
                if !std::mem::replace(&mut a.focused, true) {
                    // Enter logo ao abrir cancela, nunca apaga.
                    cancel.request_focus();
                }
                *keep &= !cancel.clicked();
                erase.then_some(true)
            })
            .inner
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustclipper_core::i18n::set_language;
    use rustclipper_core::settings::Language;

    #[test]
    fn summary_matches_what_happened() {
        set_language(Language::PtBr);
        let r = |deleted, protected, permanent| {
            summary(&Removal { deleted, protected, permanent, ..Default::default() })
        };
        assert_eq!(r(8, 2, true), "8 arquivos excluídos. 2 arquivos protegidos foram preservados.");
        assert_eq!(r(1, 0, false), "1 arquivo enviado para a lixeira.");
        assert_eq!(r(0, 1, true), "1 arquivo protegido foi preservado.");
    }
}
