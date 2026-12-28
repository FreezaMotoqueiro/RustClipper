//! Painel de exportação do editor.

use super::player::Picture;
use super::video::{RESOLUTIONS, resolution_name};
use crate::core::{Core, name};
use crate::theme;
use anyhow::{Context as _, Result, bail};
use crossbeam_channel::{Receiver, bounded};
use eframe::egui::*;
use parking_lot::Mutex;
use rustclipper_core::estimate::{clock, file_bytes, human_bytes};
use rustclipper_core::i18n::{tr, tr_dyn, tr_with};
use rustclipper_core::naming::{MediaKind, NameContext, media_dir, reserve, sanitize};
use rustclipper_core::settings::{Rect as Area, *};
use rustclipper_core::timeline::Range;
use rustclipper_library::{Item, Library};
use rustclipper_media::encoders;
use rustclipper_media::export::{Cancel, Cancelled, Job, Mode, Transcode, run};
use rustclipper_media::gif::{self, Dither, GifOptions};
use rustclipper_media::info::MediaInfo;
use rustclipper_media::replay_save::remove_if_empty;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Fast,
    Precise,
    Gif,
}

struct Running {
    cancel: Cancel,
    progress: Arc<Mutex<f32>>,
    started: Instant,
    rx: Receiver<Result<PathBuf>>,
}

type Estimate = Result<(u64, Vec<u8>)>;

pub struct Export {
    kind: Kind,
    container: Container,
    video: Video,
    size: Option<(u32, u32)>,
    fps: Option<u32>,
    volume: f64,
    tracks: Vec<bool>,
    gif: GifOptions,
    file: String,
    folder: Option<PathBuf>,
    running: Option<Running>,
    last: Option<PathBuf>,
    /// O que a última exportação concluída incluiu.
    pub exported: Option<(Vec<Range>, Option<Area>)>,
    sent: (Vec<Range>, Option<Area>),
    estimating: Option<(Cancel, Receiver<Estimate>)>,
    sample: Option<(u64, Picture)>,
    /// Opções a que a amostra corresponde.
    sampled: String,
}

fn codec_of(label: &str) -> Option<VideoCodec> {
    VideoCodec::ALL.iter().copied().find(|c| c.label() == label)
}

impl Export {
    pub fn new(core: &Core, item: &Item, info: &MediaInfo) -> Self {
        let ext = item.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let container = Container::ALL.iter().copied().find(|c| c.ext() == ext).unwrap_or(Container::Mp4);
        let codec = codec_of(&item.codec).unwrap_or_default();
        let fps = if info.fps > 0.0 { info.fps.round() as u32 } else { 60 };
        let stem = item.path.file_stem().unwrap_or_default().to_string_lossy();
        Self {
            kind: Kind::Fast,
            container,
            video: Video { codec, fps, quality: Quality::High, encoder: None, ..core.settings.video.clone() },
            size: None,
            fps: None,
            volume: 1.0,
            tracks: vec![true; info.audio.len()],
            gif: GifOptions {
                width: 640,
                fps: 20,
                colors: 256,
                looped: true,
                dither: Dither::Bayer,
                crop: None,
            },
            file: format!("{stem}_{}", tr("export.suffix")),
            folder: None,
            running: None,
            last: None,
            exported: None,
            sent: Default::default(),
            estimating: None,
            sample: None,
            sampled: String::new(),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        core: &mut Core,
        item: &Item,
        info: &MediaInfo,
        kept: &[Range],
        crop: &mut Option<Area>,
    ) {
        self.poll(core, ui.ctx());
        ui.label(theme::bold(tr("export.title"), theme::size::SECTION));
        ui.horizontal(|ui| {
            for (k, label) in
                [(Kind::Fast, tr("export.fast")), (Kind::Precise, tr("export.precise")), (Kind::Gif, "GIF")]
            {
                ui.selectable_value(&mut self.kind, k, label);
            }
        });
        ui.label(theme::muted(match self.kind {
            Kind::Fast => tr("export.fast_hint"),
            Kind::Precise => tr("export.precise_hint"),
            Kind::Gif => tr("export.gif_hint"),
        }));
        ui.scope(|ui| {
            ui.spacing_mut().combo_width = 110.0;
            ui.spacing_mut().slider_width = 100.0;
            match self.kind {
                Kind::Fast => self.fast(ui, item),
                Kind::Precise => self.precise(ui, core, info),
                Kind::Gif => {}
            }
            if self.kind == Kind::Fast {
                *crop = None;
            } else {
                let mut on = crop.is_some();
                if theme::toggle_row(ui, tr("export.crop"), "", &mut on) {
                    let (w, h) = (info.width, info.height);
                    *crop = on.then_some(Area {
                        x: w as i32 / 8,
                        y: h as i32 / 8,
                        width: w * 3 / 4,
                        height: h * 3 / 4,
                    });
                }
                if let Some(c) = crop {
                    ui.label(theme::muted(format!("{} × {}", c.width, c.height)));
                }
            }
            if self.kind == Kind::Gif {
                self.gif_options(ui, info, kept, *crop, item);
            } else {
                self.audio(ui, info);
            }
        });
        ui.separator();
        ui.label(theme::muted(tr("export.name")));
        ui.add(TextEdit::singleline(&mut self.file).desired_width(f32::INFINITY));
        let dir = self.folder(core, item);
        ui.horizontal(|ui| {
            if ui.button(tr("export.folder")).clicked()
                && let Some(d) = rfd::FileDialog::new().set_directory(core.library_root()).pick_folder()
            {
                self.folder = Some(d);
            }
            let text = dir.display().to_string();
            ui.add(Label::new(theme::muted(&text).size(11.0)).truncate()).on_hover_text(text);
        });
        if let Some(size) = self.estimated(info, item, kept, *crop) {
            ui.label(tr_with("export.estimate", &[("size", &human_bytes(size))]));
        }
        ui.add_space(4.0);
        if let Some(r) = &self.running {
            let p = *r.progress.lock();
            ui.add(ProgressBar::new(p).fill(theme::ACCENT).text(format!("{:.0} %", p * 100.0)));
            let spent = r.started.elapsed().as_secs_f64();
            if p > 0.03 && spent > 1.0 {
                let left = spent / p as f64 * (1.0 - p as f64);
                ui.label(theme::muted(tr_with("export.left", &[("time", &clock(left.ceil()))])));
            }
            if ui.button(tr("common.cancel")).clicked() {
                r.cancel.cancel();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if let Some(p) = self.last.clone() {
            ui.horizontal(|ui| {
                theme::dot(ui, theme::SUCCESS);
                let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                ui.add(Label::new(n).truncate());
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("media.external")).clicked() {
                    core.open_path(&p);
                }
                if ui.button(tr("media.folder")).clicked() {
                    core.reveal(&p);
                }
            });
        }
    }

    /// Botão principal do editor. As opções ficam no painel ao lado.
    pub fn button(
        &mut self,
        ui: &mut Ui,
        core: &mut Core,
        item: &Item,
        info: &MediaInfo,
        kept: &[Range],
        crop: Option<Area>,
    ) {
        ui.add_enabled_ui(self.running.is_none(), |ui| {
            if theme::primary(ui, tr("export.start")).clicked() {
                match self.start(core, item, info, kept, crop) {
                    Ok(r) => {
                        self.running = Some(r);
                        self.sent = (kept.to_vec(), crop);
                    }
                    Err(e) => core.toast(format!("{e:#}"), true),
                }
            }
        });
    }

    fn folder(&self, core: &Core, item: &Item) -> PathBuf {
        let kind = if self.kind == Kind::Gif { MediaKind::Gif } else { MediaKind::Edited };
        self.folder.clone().unwrap_or_else(|| media_dir(&core.library_root(), &item.game, kind))
    }

    fn containers(&mut self, ui: &mut Ui, codec: Option<VideoCodec>) {
        let ok: Vec<_> =
            Container::ALL.iter().copied().filter(|c| codec.is_none_or(|v| c.supports_video(v))).collect();
        if !ok.contains(&self.container) {
            self.container = Container::Mkv;
        }
        theme::row(ui, tr("video.container"), "", |ui| {
            theme::combo(ui, "x-container", &mut self.container, &ok, |c| c.ext().to_uppercase())
        });
    }

    fn fast(&mut self, ui: &mut Ui, item: &Item) {
        self.containers(ui, codec_of(&item.codec));
    }

    fn precise(&mut self, ui: &mut Ui, core: &Core, info: &MediaInfo) {
        let ok: Vec<_> = VideoCodec::ALL
            .iter()
            .copied()
            .filter(|c| core.encoders.iter().any(|e| e.codec == *c && e.usable()))
            .collect();
        if !ok.contains(&self.video.codec) {
            self.video.codec = ok.first().copied().unwrap_or_default();
        }
        theme::row(ui, tr("video.codec"), "", |ui| {
            theme::combo(ui, "x-codec", &mut self.video.codec, &ok, |c| c.label().into())
        });
        self.containers(ui, Some(self.video.codec));
        theme::row(ui, tr("video.resolution"), "", |ui| {
            theme::combo(ui, "x-size", &mut self.size, &RESOLUTIONS.map(|r| r.1), resolution_name)
        });
        let fps: Vec<_> = std::iter::once(None).chain(FPS_PRESETS.map(Some)).collect();
        theme::row(ui, "FPS", "", |ui| {
            theme::combo(ui, "x-fps", &mut self.fps, &fps, |f| {
                f.map_or(tr_with("export.original", &[("v", &format!("{:.0}", info.fps))]), |f| f.to_string())
            })
        });
        let q = [Quality::Economy, Quality::Balanced, Quality::High, Quality::Ultra, Quality::Custom];
        theme::row(ui, tr("capture.quality"), "", |ui| {
            theme::combo(ui, "x-quality", &mut self.video.quality, &q, |q| name("quality", q))
        });
        if self.video.quality == Quality::Custom {
            theme::row(ui, tr("video.bitrate"), "", |ui| {
                ui.add(
                    DragValue::new(&mut self.video.bitrate_kbps)
                        .range(500..=500_000)
                        .suffix(" kbps")
                        .speed(100.0),
                )
            });
        }
    }

    fn audio(&mut self, ui: &mut Ui, info: &MediaInfo) {
        if info.audio.is_empty() {
            return;
        }
        ui.label(tr("capture.audio"));
        for (i, (on, t)) in self.tracks.iter_mut().zip(&info.audio).enumerate() {
            let title = if t.title.is_empty() {
                tr_with("player.track", &[("n", &(i + 1).to_string())])
            } else {
                t.title.clone()
            };
            ui.checkbox(on, format!("{title} ({})", t.codec));
        }
        if self.kind == Kind::Precise && self.tracks.contains(&true) {
            theme::row(ui, tr("audio.volume"), "", |ui| {
                let mut percent = self.volume * 100.0;
                if ui
                    .add(DragValue::new(&mut percent).range(0.0..=300.0).suffix(" %").fixed_decimals(0))
                    .changed()
                {
                    self.volume = percent / 100.0;
                }
            });
        }
    }

    fn gif_options(
        &mut self,
        ui: &mut Ui,
        info: &MediaInfo,
        kept: &[Range],
        crop: Option<Area>,
        item: &Item,
    ) {
        let g = &mut self.gif;
        g.crop = crop;
        let source = crop.map_or(info.width, |c| c.width).max(160);
        theme::row(ui, tr("gif.width"), "", |ui| {
            ui.add(DragValue::new(&mut g.width).range(64..=source.min(1920)).suffix(" px"))
        });
        theme::row(ui, "FPS", tr("gif.fps_hint"), |ui| {
            ui.add(DragValue::new(&mut g.fps).range(5..=gif::MAX_FPS))
        });
        theme::row(ui, tr("gif.colors"), "", |ui| {
            theme::combo(ui, "colors", &mut g.colors, &[256, 128, 64, 32, 16], |c| c.to_string())
        });
        theme::row(ui, tr("gif.dither"), "", |ui| {
            let all = [Dither::Bayer, Dither::FloydSteinberg, Dither::None];
            theme::combo(ui, "dither", &mut g.dither, &all, |d| {
                tr_dyn(match d {
                    Dither::Bayer => "gif.bayer",
                    Dither::FloydSteinberg => "gif.floyd",
                    Dither::None => "gif.none",
                })
            })
        });
        theme::toggle_row(ui, tr("gif.loop"), "", &mut g.looped);
        let key = format!("{g:?}{kept:?}");
        if self.sampled != key {
            // A amostra deixou de representar as opções atuais.
            self.sample = None;
            if let Some((c, _)) = self.estimating.take() {
                c.cancel();
            }
            self.sampled = key;
        }
        if self.estimating.is_some() {
            ui.spinner();
        } else if self.sample.is_none() && ui.button(tr("gif.preview")).clicked() {
            let (tx, rx) = bounded(1);
            let cancel = Cancel::default();
            let (path, kept, g, c, ctx) =
                (item.path.clone(), kept.to_vec(), self.gif.clone(), cancel.clone(), ui.ctx().clone());
            let r = std::thread::Builder::new().name("gif-preview".into()).spawn(move || {
                let _ = tx.send(gif::estimate(&path, &kept, &g, &c));
                ctx.request_repaint();
            });
            if r.is_ok() {
                self.estimating = Some((cancel, rx));
            }
        }
        if let Some((size, pic)) = &self.sample {
            let ratio = crop
                .map_or(info.height as f32 / info.width.max(1) as f32, |c| c.height as f32 / c.width as f32);
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(vec2(w, (w * ratio).min(300.0)), Sense::hover());
            pic.draw(ui, rect);
            if *size > 50_000_000 {
                ui.colored_label(theme::WARNING, tr("gif.too_big"));
            }
        }
    }

    fn estimated(&self, info: &MediaInfo, item: &Item, kept: &[Range], crop: Option<Area>) -> Option<u64> {
        let total: i64 = kept.iter().map(|r| r.len()).sum();
        match self.kind {
            Kind::Fast => Some((item.size as f64 * total as f64 / info.duration.max(1) as f64) as u64),
            Kind::Precise => {
                let (w, h) =
                    self.size.unwrap_or(crop.map_or((info.width, info.height), |c| (c.width, c.height)));
                let v = Video { fps: self.fps.unwrap_or(info.fps.round() as u32), ..self.video.clone() };
                let audio = if self.tracks.contains(&true) { 192 } else { 0 };
                Some(file_bytes(v.target_kbps(w, h), audio, (total / 1_000_000_000).max(1) as u64))
            }
            Kind::Gif => self.sample.as_ref().map(|s| s.0),
        }
    }

    fn start(
        &self,
        core: &Core,
        item: &Item,
        info: &MediaInfo,
        kept: &[Range],
        crop: Option<Area>,
    ) -> Result<Running> {
        let dir = self.folder(core, item);
        let kind = if self.kind == Kind::Gif { MediaKind::Gif } else { MediaKind::Edited };
        let ext = if self.kind == Kind::Gif { "gif" } else { self.container.ext() };
        let ctx = NameContext {
            game: item.game.clone(),
            when: chrono::Local::now(),
            kind,
            resolution: None,
            fps: None,
            monitor: None,
            duration_secs: None,
        };
        // Chaves no nome digitado são texto, não campos do modelo.
        let stem = sanitize(&self.file).replace(['{', '}'], "");
        let job = Job {
            ranges: kept.to_vec(),
            container: self.container,
            mode: match self.kind {
                Kind::Precise => {
                    let v = Video { fps: self.fps.unwrap_or(info.fps.round() as u32), ..self.video.clone() };
                    let (w, h) =
                        self.size.unwrap_or(crop.map_or((info.width, info.height), |c| (c.width, c.height)));
                    let audio = match self.container {
                        Container::Webm => AudioCodec::Opus,
                        _ => AudioCodec::Aac,
                    };
                    Mode::Precise(Transcode {
                        encoder: encoders::choose(&core.encoders, &v)?.clone(),
                        bitrate_kbps: v.target_kbps(w, h),
                        audio_codec: audio,
                        audio_kbps: 192,
                        size: self.size,
                        fps: self.fps,
                        crop,
                        volume: self.volume,
                    })
                }
                _ => Mode::Fast,
            },
            audio_tracks: Some(
                self.tracks.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i).collect(),
            ),
        };
        if kept.is_empty() {
            bail!("nada selecionado");
        }
        let out = reserve(&dir, &stem, &ctx, ext)
            .with_context(|| format!("criando arquivo em {}", dir.display()))?;
        let (tx, rx) = bounded(1);
        let cancel = Cancel::default();
        let progress = Arc::new(Mutex::new(0.0));
        let (c, p, input, game, g, dirs, repaint) = (
            cancel.clone(),
            progress.clone(),
            item.path.clone(),
            item.game.clone(),
            GifOptions { crop, ..self.gif.clone() },
            core.dirs.clone(),
            core.ctx.clone(),
        );
        let job_guard = (core.backend.job(), core.exporting.hold(&item.path));
        std::thread::Builder::new().name("export".into()).spawn(move || {
            let _job = job_guard;
            let tick = |v: f32| *p.lock() = v;
            let r = if kind == MediaKind::Gif {
                gif::export(&input, &job.ranges, &g, &out, &c, &tick)
                    .and_then(|()| rustclipper_media::info::read(&out))
            } else {
                run(&input, &out, &job, &c, &tick)
            };
            if r.is_err() && kind == MediaKind::Gif {
                // Só o arquivo desta operação; o nome foi reservado por ela.
                let _ = std::fs::remove_file(&out);
            } else if r.is_err() {
                remove_if_empty(&out);
            }
            let r = r.and_then(|i| {
                Library::open(&dirs.database(), &dirs.thumbnails())?.add(&out, kind, &game, &i)?;
                Ok(out)
            });
            let _ = tx.send(r);
            repaint.request_repaint();
        })?;
        Ok(Running { cancel, progress, started: Instant::now(), rx })
    }

    fn poll(&mut self, core: &mut Core, ctx: &Context) {
        if let Some(r) = self.running.as_ref().and_then(|r| r.rx.try_recv().ok()) {
            self.running = None;
            match r {
                Ok(p) => {
                    core.library_revision += 1;
                    core.toast(tr("export.done"), false);
                    self.last = Some(p);
                    self.exported = Some(std::mem::take(&mut self.sent));
                }
                Err(e) if e.is::<Cancelled>() => core.toast(tr("export.cancelled"), false),
                Err(e) => core.toast(format!("{e:#}"), true),
            }
        }
        if let Some(r) = self.estimating.as_ref().and_then(|e| e.1.try_recv().ok()) {
            self.estimating = None;
            match r.and_then(|(size, bytes)| Ok((size, Picture::from_gif(ctx, &bytes)?))) {
                Ok(s) => self.sample = Some(s),
                Err(e) if e.is::<Cancelled>() => {}
                Err(e) => core.toast(format!("{e:#}"), true),
            }
        }
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        // Abrir outro vídeo não interrompe uma exportação já em andamento;
        // só a amostra de GIF perde a utilidade.
        if let Some((c, _)) = &self.estimating {
            c.cancel();
        }
    }
}
