//! A interface de verdade, sem janela: eventos entram, quadros são desenhados
//! e o estado é conferido. Só usa arquivos temporários.

use crate::core::{Core, Page};
use crate::pages::Pages;
use eframe::egui::{Context, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
use rustclipper_core::i18n::{set_language, tr};
use rustclipper_core::naming::MediaKind;
use rustclipper_core::settings::{Container, DeleteMode, Language};
use rustclipper_library::{Item, Query};
use rustclipper_media::{info, sample};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct App {
    ctx: Context,
    window: crate::App,
    time: f64,
    modifiers: Modifiers,
    dir: tempfile::TempDir,
}

impl Deref for App {
    type Target = crate::App;
    fn deref(&self) -> &crate::App {
        &self.window
    }
}
impl DerefMut for App {
    fn deref_mut(&mut self) -> &mut crate::App {
        &mut self.window
    }
}

const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
const CTRL_SHIFT: Modifiers = Modifiers { ctrl: true, command: true, shift: true, ..Modifiers::NONE };

impl App {
    fn new() -> Self {
        rustclipper_media::init().unwrap();
        set_language(Language::PtBr);
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let mut core = Core::offline(dir.path(), ctx.clone());
        core.settings.gallery.auto_refresh = false;
        core.settings.interface.language = Language::PtBr;
        core.page = Page::Gallery;
        let window = crate::App { core, pages: Pages::default() };
        Self { ctx, window, time: 0.0, modifiers: Modifiers::NONE, dir }
    }

    /// Vídeo real registrado na biblioteca, como o motor faz.
    fn add(&mut self, game: &str, kind: MediaKind, name: &str) -> Item {
        let d = self.dir.path().join("videos/RustClipper").join(game).join(kind.folder());
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(name);
        let mkv = p.extension().is_some_and(|e| e == "mkv");
        sample::write(&p, if mkv { Container::Mkv } else { Container::Mp4 }, 30).unwrap();
        self.index(&p, game, kind)
    }

    /// Só para testes que não abrem o arquivo.
    fn fake(&mut self, name: &str, kind: MediaKind) -> Item {
        let p = self.dir.path().join(name);
        std::fs::write(&p, vec![1; 100]).unwrap();
        let id = self.core.library.add(&p, kind, "Jogo", &Default::default()).unwrap();
        self.core.library_revision += 1;
        self.core.library.get(id).unwrap().unwrap()
    }

    fn index(&mut self, p: &Path, game: &str, kind: MediaKind) -> Item {
        let id = self.core.library.add(p, kind, game, &info::read(p).unwrap()).unwrap();
        self.core.library_revision += 1;
        self.core.library.get(id).unwrap().unwrap()
    }

    fn frame(&mut self, mut events: Vec<Event>) {
        events.insert(0, Event::ModifiersChanged(self.modifiers));
        self.time += 1.0 / 30.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let window = &mut self.window;
        window.core.receive(&self.ctx);
        self.ctx.run_ui(input, |ui| window.draw(ui)).textures_delta.clear();
    }

    fn frames(&mut self, n: usize) {
        (0..n).for_each(|_| self.frame(vec![]));
    }

    fn click(&mut self, at: Pos2, button: PointerButton) {
        let ev = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: self.modifiers };
        let (down, up) = (ev(true), ev(false));
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![down]);
        self.frame(vec![up]);
        self.frames(1);
    }

    fn key(&mut self, m: Modifiers, key: Key) {
        self.keys(m, key, 0);
    }

    /// Tecla com `held` repetições do teclado antes de ser solta.
    fn keys(&mut self, m: Modifiers, key: Key, held: usize) {
        self.modifiers = m;
        let ev = |pressed, repeat| Event::Key { key, physical_key: None, pressed, repeat, modifiers: m };
        self.frame(vec![ev(true, false)]);
        for _ in 0..held {
            self.frame(vec![ev(true, true)]);
        }
        self.frame(vec![ev(false, false)]);
        self.modifiers = Modifiers::NONE;
        self.frames(1);
    }

    /// Onde o item foi desenhado.
    fn at(&self, i: &Item) -> Pos2 {
        self.ctx.read_response(Id::unique(("media", i.id))).expect("item fora da tela").rect.center()
    }

    /// Clica no texto exato de um botão, onde quer que ele esteja.
    fn press(&mut self, text: &str) {
        let at = self.find(text).unwrap_or_else(|| panic!("não está na tela: {text}"));
        self.click(at, PointerButton::Primary);
    }

    fn find(&mut self, text: &str) -> Option<Pos2> {
        // O que está por cima foi desenhado depois.
        self.find_all(text).pop()
    }

    fn find_all(&mut self, text: &str) -> Vec<Pos2> {
        self.time += 1.0 / 30.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            time: Some(self.time),
            ..Default::default()
        };
        let window = &mut self.window;
        let mut out = self.ctx.run_ui(input, |ui| window.draw(ui));
        out.textures_delta.clear();
        fn walk(s: &eframe::epaint::Shape, text: &str, found: &mut Vec<Pos2>) {
            use eframe::epaint::Shape;
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, found)),
                Shape::Text(t) if t.galley.text() == text => {
                    found.push(t.pos + t.galley.rect.center().to_vec2());
                }
                _ => {}
            }
        }
        let mut found = vec![];
        out.shapes.iter().for_each(|s| walk(&s.shape, text, &mut found));
        found
    }

    fn until(&mut self, what: &str, mut ok: impl FnMut(&mut Self) -> bool) {
        let limit = Instant::now() + Duration::from_secs(20);
        while !ok(self) {
            assert!(Instant::now() < limit, "não aconteceu: {what}");
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn editing(&self) -> Option<PathBuf> {
        self.pages.editor.ready().map(PathBuf::from)
    }

    fn wait_editing(&mut self, i: &Item) {
        let p = i.path.clone();
        self.until("vídeo no editor", |a| a.editing().as_ref() == Some(&p));
        assert!(self.core.page == Page::Editor);
    }

    fn count(&self) -> usize {
        self.core.library.count(&Query::default()).unwrap()
    }
}

/// O defeito relatado: a primeira gravação escolhida não abria no editor, e
/// depois de abrir outra coisa passava a abrir. O clique direito selecionava o
/// item, a barra de seleção aparecia, a identidade automática das miniaturas
/// mudava e o menu recém-aberto sumia.
#[test]
fn the_first_recording_opens_from_the_context_menu() {
    for list in [false, true] {
        let mut a = App::new();
        a.core.settings.interface.gallery_list = list;
        let r = a.add("Jogo com espaço", MediaKind::Recording, "Gravação de ação nº 1.mp4");
        a.frames(3);
        assert!(a.core.open.is_none() && a.core.edit.is_none(), "nada foi aberto antes");
        a.click(a.at(&r), PointerButton::Secondary);
        a.frames(5);
        // Só o menu tem este texto; "Editar" também está na barra de seleção.
        let menu = a.find(tr("media.external")).expect("o menu sumiu depois de abrir");
        let edit = a.find_all(tr("media.edit"));
        let edit = edit.into_iter().find(|p| (p.x - menu.x).abs() < 120.0 && p.y < menu.y).unwrap();
        a.click(edit, PointerButton::Primary);
        a.wait_editing(&r);
    }
}

#[test]
fn a_double_click_survives_the_selection_bar() {
    let mut a = App::new();
    let r = a.add("Desktop", MediaKind::Recording, "a.mkv");
    a.frames(3);
    let at = a.at(&r);
    a.click(at, PointerButton::Primary);
    a.click(at, PointerButton::Primary);
    assert!(a.core.page == Page::Player && a.core.open.as_ref().is_some_and(|i| i.id == r.id));
}

#[test]
fn recordings_and_replays_open_in_any_order() {
    let mut a = App::new();
    let rec = a.add("Desktop", MediaKind::Recording, "rec.mkv");
    let rep = a.add("Desktop", MediaKind::Replay, "rep.mp4");
    let old = a.add("Desktop", MediaKind::Edited, "editado.mp4");
    for i in [&rec, &rep, &rec, &old] {
        a.core.open_editor(i.clone());
        a.wait_editing(i);
    }
    // Trocas rápidas: vale a última, e um resultado antigo não a substitui.
    for _ in 0..4 {
        for i in [&rep, &old, &rec] {
            a.core.open_editor(i.clone());
            a.frame(vec![]);
        }
    }
    a.wait_editing(&rec);
    a.frames(20);
    assert_eq!(a.editing(), Some(rec.path));
}

#[test]
fn the_editor_page_can_pick_a_video_by_itself() {
    let mut a = App::new();
    let r = a.add("Jogo", MediaKind::Recording, "única.mp4");
    a.core.page = Page::Editor;
    a.frames(3);
    a.click(a.at(&r), PointerButton::Primary);
    a.wait_editing(&r);
    // Trocar de vídeo e desistir mantém o projeto.
    a.press(tr("editor.change"));
    a.frames(2);
    a.press(tr("editor.back"));
    assert_eq!(a.editing(), Some(r.path));
}

#[test]
fn a_failure_can_be_retried_without_opening_something_else() {
    let mut a = App::new();
    let r = a.add("Desktop", MediaKind::Recording, "some.mp4");
    let away = a.dir.path().join("fora.mp4");
    std::fs::rename(&r.path, &away).unwrap();
    a.core.open_editor(r.clone());
    a.until("falha", |a| a.pages.editor.failure() == Some("missing"));
    std::fs::rename(&away, &r.path).unwrap();
    a.press(tr("common.retry"));
    a.wait_editing(&r);

    // Pedir de novo pela galeria também tenta de novo.
    let q = a.add("Desktop", MediaKind::Recording, "outro.mp4");
    std::fs::rename(&q.path, &away).unwrap();
    a.core.open_editor(q.clone());
    a.until("falha", |a| a.pages.editor.failure() == Some("missing"));
    std::fs::rename(&away, &q.path).unwrap();
    a.core.open_editor(q.clone());
    a.wait_editing(&q);
}

#[test]
fn a_reused_library_number_does_not_show_the_old_project() {
    let mut a = App::new();
    let old = a.add("Desktop", MediaKind::Recording, "antigo.mp4");
    a.core.open_editor(old.clone());
    a.wait_editing(&old);
    a.core.library.delete(old.id, true).unwrap();
    let new = a.add("Desktop", MediaKind::Recording, "novo.mp4");
    assert_eq!(new.id, old.id, "o SQLite reaproveita o número");
    a.core.open_editor(new.clone());
    a.wait_editing(&new);
}

#[test]
fn unsaved_edits_are_not_dropped_silently() {
    let mut a = App::new();
    let one = a.add("Desktop", MediaKind::Recording, "um.mp4");
    let two = a.add("Desktop", MediaKind::Replay, "dois.mp4");
    a.core.open_editor(one.clone());
    a.wait_editing(&one);
    // Marca o fim em 0 s e remove o começo: Delete aqui é da linha do tempo.
    a.key(Modifiers::NONE, Key::O);
    a.key(Modifiers::NONE, Key::Delete);
    a.frames(2);
    assert!(a.core.is_unsaved(&one.path));
    assert!(one.path.exists() && a.count() == 2, "Delete no editor não apaga o arquivo");

    a.core.open_editor(two.clone());
    a.frames(3);
    a.press(tr("editor.keep_editing"));
    assert_eq!(a.editing(), Some(one.path.clone()));
    a.core.open_editor(two.clone());
    a.frames(3);
    a.press(tr("editor.discard"));
    a.wait_editing(&two);
}

#[test]
fn renaming_the_open_video_keeps_the_project_valid() {
    let mut a = App::new();
    let i = a.add("Desktop", MediaKind::Recording, "nome.mp4");
    a.core.open_editor(i.clone());
    a.wait_editing(&i);
    let new = a.core.library.rename(i.id, "outro nome").unwrap();
    a.core.library_revision += 1;
    a.frames(2);
    assert_eq!(a.editing(), Some(new));
}

#[test]
fn selection_follows_files_not_positions() {
    let mut a = App::new();
    let v: Vec<Item> = ["a.mp4", "b.mp4", "c.mp4", "d.png"]
        .iter()
        .map(|n| a.fake(n, if n.ends_with("png") { MediaKind::Screenshot } else { MediaKind::Replay }))
        .collect();
    a.frames(3);
    // Mais novo primeiro: d c b a.
    let click = |a: &mut App, i: usize, m| {
        a.modifiers = m;
        a.click(a.at(&v[i]), PointerButton::Primary);
        a.modifiers = Modifiers::NONE;
    };
    let chosen = |a: &App| {
        let mut n: Vec<usize> =
            v.iter().enumerate().filter(|(_, i)| a.pages.gallery.is_selected(i.id)).map(|x| x.0).collect();
        n.sort_unstable();
        n
    };
    click(&mut a, 3, Modifiers::NONE);
    click(&mut a, 1, Modifiers::SHIFT);
    assert_eq!(chosen(&a), [1, 2, 3], "Shift+clique");
    click(&mut a, 2, CTRL);
    assert_eq!(chosen(&a), [1, 3], "Ctrl+clique remove");
    click(&mut a, 0, CTRL_SHIFT);
    assert_eq!(chosen(&a), [0, 1, 2, 3], "Ctrl+Shift+clique soma o intervalo desde o último");
    a.key(Modifiers::NONE, Key::Escape);
    assert!(chosen(&a).is_empty());

    // Com um filtro, Ctrl+A e a exclusão só alcançam o que aparece.
    a.pages.gallery.filter("mp4");
    a.frames(2);
    a.key(CTRL, Key::A);
    assert_eq!(chosen(&a), [0, 1, 2]);
    a.pages.gallery.filter("b.mp4");
    a.frames(2);
    assert_eq!(chosen(&a), [1], "o que o filtro esconde sai da seleção");
    a.key(Modifiers::SHIFT, Key::Delete);
    a.frames(2);
    a.press(tr("media.erase"));
    a.until("exclusão", |a| a.count() == 3);
    assert!(v[0].path.exists() && !v[1].path.exists() && v[2].path.exists() && v[3].path.exists());
}

#[test]
fn shift_delete_asks_once_and_enter_cancels() {
    let mut a = App::new();
    let i = a.fake("a.mp4", MediaKind::Replay);
    a.frames(3);
    a.click(a.at(&i), PointerButton::Primary);
    a.keys(Modifiers::SHIFT, Key::Delete, 8);
    a.frames(2);
    assert!(a.find(tr("gallery.erase_ask_one")).is_some());
    assert!(a.find(tr("gallery.trash_ask_one")).is_none(), "o Delete simples não dispara junto");
    a.key(Modifiers::NONE, Key::Enter);
    a.frames(3);
    assert!(a.find(tr("gallery.erase_ask_one")).is_none() && i.path.exists());

    a.key(Modifiers::SHIFT, Key::Delete);
    a.key(Modifiers::NONE, Key::Escape);
    a.frames(3);
    assert!(a.find(tr("gallery.erase_ask_one")).is_none() && i.path.exists());

    // Delete simples pede a lixeira; cancelar não toca no arquivo.
    a.click(a.at(&i), PointerButton::Primary);
    a.core.page = Page::Gallery;
    a.frames(2);
    if a.find(tr("gallery.trash_ask_one")).is_none() {
        a.key(Modifiers::NONE, Key::Delete);
    }
    a.press(tr("common.cancel"));
    assert!(i.path.exists() && a.count() == 1);
}

#[test]
fn protected_files_and_files_in_use() {
    let mut a = App::new();
    a.core.settings.gallery.delete = DeleteMode::Permanent;
    let keep = a.fake("protegido.mp4", MediaKind::Replay);
    let busy = a.fake("exportando.mp4", MediaKind::Replay);
    let go = a.fake("vai.mp4", MediaKind::Replay);
    a.core.library.set_protected(keep.id, true).unwrap();
    a.core.library_revision += 1;
    let hold = a.core.exporting.hold(&busy.path);
    a.frames(3);
    a.key(CTRL, Key::A);
    a.key(Modifiers::SHIFT, Key::Delete);
    a.frames(2);
    a.press(tr("media.erase"));
    a.until("exclusão", |a| a.count() == 2);
    assert!(keep.path.exists() && busy.path.exists() && !go.path.exists());
    drop(hold);
    assert!(!a.core.exporting.holds(&busy.path));
}

#[test]
fn deleting_the_open_video_releases_the_editor_first() {
    let mut a = App::new();
    let i = a.add("Desktop", MediaKind::Recording, "aberto.mp4");
    a.core.open_editor(i.clone());
    a.wait_editing(&i);
    a.core.page = Page::Gallery;
    a.frames(3);
    a.click(a.at(&i), PointerButton::Primary);
    a.key(Modifiers::SHIFT, Key::Delete);
    a.frames(2);
    a.press(tr("media.erase"));
    a.until("exclusão", |a| a.count() == 0);
    assert!(!i.path.exists() && a.editing().is_none());
}

#[test]
fn keys_do_nothing_while_typing() {
    let mut a = App::new();
    let i = a.fake("a.mp4", MediaKind::Replay);
    a.frames(3);
    a.click(a.at(&i), PointerButton::Primary);
    a.key(CTRL, Key::F);
    a.frames(2);
    a.key(Modifiers::NONE, Key::Delete);
    a.key(Modifiers::SHIFT, Key::Delete);
    a.frames(2);
    assert!(a.find(tr("gallery.trash_ask_one")).is_none() && a.find(tr("gallery.erase_ask_one")).is_none());
}
