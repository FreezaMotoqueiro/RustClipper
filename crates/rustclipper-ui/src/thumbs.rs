//! Miniaturas geradas e carregadas sob demanda, só para o que está visível.

use crate::backend::decode;
use crossbeam_channel::{Receiver, unbounded};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use parking_lot::{Condvar, Mutex};
use rustclipper_core::dirs::AppDirs;
use rustclipper_library::{Item, make_thumbnail};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

const CACHE: usize = 240;

struct Job {
    id: i64,
    source: PathBuf,
    duration: i64,
    out: PathBuf,
}

type Wanted = Arc<(Mutex<Vec<Job>>, Condvar)>;

pub struct Thumbs {
    dirs: AppDirs,
    wanted: Wanted,
    rx: Receiver<(i64, Option<ColorImage>)>,
    ready: HashMap<i64, (Option<TextureHandle>, u64)>,
    frame: Vec<Job>,
    queued: HashSet<i64>,
    tick: u64,
}

impl Thumbs {
    pub fn new(dirs: AppDirs, ctx: Context) -> Self {
        let (tx, rx) = unbounded();
        let wanted: Wanted = Arc::default();
        for _ in 0..2 {
            let (w, tx, ctx) = (wanted.clone(), tx.clone(), ctx.clone());
            let r = std::thread::Builder::new().name("thumbnails".into()).spawn(move || {
                loop {
                    let job = {
                        let mut q = w.0.lock();
                        while q.is_empty() {
                            w.1.wait(&mut q);
                        }
                        q.remove(0)
                    };
                    if !job.out.exists()
                        && let Err(e) = make_thumbnail(&job.source, job.duration, &job.out)
                    {
                        tracing::warn!("miniatura de {}: {e:#}", job.source.display());
                    }
                    let img = std::fs::read(&job.out).ok().and_then(|b| decode(&b));
                    if tx.send((job.id, img)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            if let Err(e) = r {
                tracing::error!("thread de miniaturas: {e}");
            }
        }
        Self {
            dirs,
            wanted,
            rx,
            ready: HashMap::new(),
            frame: vec![],
            queued: HashSet::new(),
            tick: 0,
        }
    }

    /// Miniatura do item, se já estiver pronta; senão, pede por ela.
    pub fn get(&mut self, item: &Item) -> Option<TextureHandle> {
        if let Some((t, used)) = self.ready.get_mut(&item.id) {
            *used = self.tick;
            return t.clone();
        }
        if self.queued.insert(item.id) {
            self.frame.push(Job {
                id: item.id,
                source: item.path.clone(),
                duration: item.duration,
                out: self.dirs.thumbnails().join(format!("{}.jpg", item.id)),
            });
        }
        None
    }

    pub fn receive(&mut self, ctx: &Context) {
        self.tick += 1;
        while let Ok((id, img)) = self.rx.try_recv() {
            self.queued.remove(&id);
            let t = img.map(|i| ctx.load_texture(format!("thumb{id}"), i, TextureOptions::LINEAR));
            self.ready.insert(id, (t, self.tick));
        }
        if !self.frame.is_empty() {
            let new = std::mem::take(&mut self.frame);
            let mut q = self.wanted.0.lock();
            // O que foi pedido por último está na tela agora; pedidos antigos
            // que já rolaram para fora são descartados.
            q.splice(0..0, new);
            let keep = q.len().min(60);
            for old in q.drain(keep..) {
                self.queued.remove(&old.id);
            }
            self.wanted.1.notify_all();
        }
        if self.ready.len() > CACHE {
            let mut ages: Vec<(u64, i64)> = self.ready.iter().map(|(id, (_, t))| (*t, *id)).collect();
            ages.sort_unstable();
            for (_, id) in &ages[..ages.len() - CACHE] {
                self.ready.remove(id);
            }
        }
    }

    pub fn forget(&mut self, id: i64) {
        self.ready.remove(&id);
    }
}
