//! Miniaturas geradas e carregadas sob demanda, só para o que está visível.

use crate::backend::decode;
use crossbeam_channel::{Receiver, unbounded};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use parking_lot::{Condvar, Mutex};
use rustclipper_core::dirs::AppDirs;
use rustclipper_library::{Item, make_thumbnail};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CACHE: usize = 240;

struct Job {
    id: i64,
    source: PathBuf,
    duration: i64,
    out: PathBuf,
}

/// Arquivos que as threads de miniaturas estão lendo agora.
#[derive(Clone, Default)]
pub struct Activity(Arc<(Mutex<Vec<PathBuf>>, Condvar)>);

impl Activity {
    /// Espera as leituras destes arquivos terminarem, com um limite para uma
    /// leitura travada não segurar quem chama.
    pub fn wait_for(&self, paths: &[PathBuf]) {
        let limit = Instant::now() + Duration::from_secs(5);
        let mut g = self.0.0.lock();
        while g.iter().any(|p| paths.contains(p)) {
            if self.0.1.wait_until(&mut g, limit).timed_out() {
                return;
            }
        }
    }
    fn begin(&self, p: &Path) {
        self.0.0.lock().push(p.into());
    }
    fn end(&self, p: &Path) {
        let mut g = self.0.0.lock();
        if let Some(i) = g.iter().position(|x| x == p) {
            g.swap_remove(i);
        }
        self.0.1.notify_all();
    }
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
    activity: Activity,
    usage: Option<(Instant, u64)>,
}

impl Thumbs {
    pub fn new(dirs: AppDirs, ctx: Context) -> Self {
        let (tx, rx) = unbounded();
        let wanted: Wanted = Arc::default();
        let activity = Activity::default();
        for _ in 0..2 {
            let (w, tx, ctx, busy) = (wanted.clone(), tx.clone(), ctx.clone(), activity.clone());
            let r = std::thread::Builder::new().name("thumbnails".into()).spawn(move || {
                loop {
                    let job = {
                        let mut q = w.0.lock();
                        while q.is_empty() {
                            w.1.wait(&mut q);
                        }
                        let job = q.remove(0);
                        // Antes de soltar a fila, para ninguém ver o arquivo
                        // fora dela e ainda não em leitura.
                        busy.begin(&job.source);
                        job
                    };
                    if !job.out.exists()
                        && let Err(e) = make_thumbnail(&job.source, job.duration, &job.out)
                    {
                        tracing::warn!("miniatura de {}: {e:#}", job.source.display());
                    }
                    busy.end(&job.source);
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
            activity,
            usage: None,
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

    /// Descarta a miniatura e os pedidos ainda não atendidos.
    pub fn forget(&mut self, id: i64) {
        self.ready.remove(&id);
        self.wanted.0.lock().retain(|j| j.id != id);
        self.frame.retain(|j| j.id != id);
        self.queued.remove(&id);
    }

    /// Tenta de novo as que falharam.
    pub fn retry_failed(&mut self) {
        self.ready.retain(|_, (t, _)| t.is_some());
    }

    /// Apaga as miniaturas guardadas; as visíveis são refeitas na hora.
    pub fn clear(&mut self) {
        for p in self.files() {
            let _ = std::fs::remove_file(p);
        }
        self.ready.clear();
        self.usage = None;
    }

    /// Só as que este programa cria: um número e a extensão.
    fn files(&self) -> Vec<PathBuf> {
        let ours = |p: &PathBuf| {
            p.extension().is_some_and(|e| e == "jpg")
                && p.file_stem().is_some_and(|s| s.to_string_lossy().parse::<i64>().is_ok())
        };
        let all = std::fs::read_dir(self.dirs.thumbnails()).into_iter().flatten().flatten();
        all.map(|e| e.path()).filter(ours).collect()
    }

    /// Medido no máximo a cada poucos segundos: a página é redesenhada sempre.
    pub fn disk_usage(&mut self) -> u64 {
        if let Some((at, n)) = self.usage
            && at.elapsed() < Duration::from_secs(5)
        {
            return n;
        }
        let n = self.files().iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
        self.usage = Some((Instant::now(), n));
        n
    }

    pub fn activity(&self) -> Activity {
        self.activity.clone()
    }
}
