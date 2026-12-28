//! Exportação: corte rápido (cópia dos pacotes) e corte preciso
//! (decodifica, transforma e recodifica).

use crate::encoders::{Encoder, audio_encoder, configure, parser, upload_chain};
use crate::frames::Frame;
use crate::gif::GifOptions;
use crate::gstutil::{Owned, bus_error, child, even, file_uri, launch, settle};
use crate::mux::{MuxWriter, OPEN_TIMEOUT};
use crate::replay_save::partial_path;
use anyhow::{Context, Result, anyhow, bail};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use gst::prelude::*;
use parking_lot::Mutex;
use rustclipper_core::packet::{Packet, StreamInfo, TrackInfo, TrackKind};
use rustclipper_core::settings::{AudioCodec, Container, Quality, RateControl, Rect, Video};
use rustclipper_core::timeline::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Relaxed)
    }
    fn check(&self) -> Result<()> {
        if self.is_cancelled() { Err(anyhow!(Cancelled)) } else { Ok(()) }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("operação cancelada")]
pub struct Cancelled;

pub type Progress<'a> = &'a (dyn Fn(f32) + Send + Sync);

#[derive(Debug, Clone)]
pub struct Transcode {
    pub encoder: Encoder,
    pub bitrate_kbps: u32,
    pub audio_codec: AudioCodec,
    pub audio_kbps: u32,
    /// `None` mantém o tamanho (depois do recorte).
    pub size: Option<(u32, u32)>,
    pub fps: Option<u32>,
    pub crop: Option<Rect>,
    pub volume: f64,
}

#[derive(Debug, Clone)]
pub enum Mode {
    /// Copia os pacotes; o começo de cada trecho recua até um keyframe.
    Fast,
    Precise(Transcode),
}

#[derive(Debug, Clone)]
pub struct Job {
    pub ranges: Vec<Range>,
    pub container: Container,
    pub mode: Mode,
    /// Índices das faixas de áudio mantidas; `None` mantém todas.
    pub audio_tracks: Option<Vec<usize>>,
}

enum Item {
    Sample { track: usize, sample: gst::Sample },
    End,
}

/// Leitor de um trecho. `video` e `audio` são o que vem depois do
/// decodificador (ou do analisador, na cópia direta).
struct Reader {
    pipeline: Owned,
    rx: Receiver<Item>,
    open: Arc<AtomicUsize>,
}

struct Layout {
    packets: bool,
    video: String,
    audio: Option<String>,
    tracks: Option<Vec<usize>>,
    /// Faixas de áudio que o arquivo tem; o `parsebin` não avisa quando acaba
    /// de anunciá-las.
    expected_audio: usize,
}

impl Reader {
    fn open(input: &Path, layout: &Layout, range: Range) -> Result<Self> {
        let desc = if layout.packets {
            "filesrc name=f ! parsebin name=d"
        } else if layout.audio.is_some() {
            "uridecodebin name=d"
        } else {
            "uridecodebin name=d caps=\"video/x-raw(ANY)\" expose-all-streams=false"
        };
        let pipeline = Owned(launch(desc)?);
        let d: gst::Element = child(&*pipeline, "d")?;
        if layout.packets {
            child::<gst::Element>(&*pipeline, "f")?.set_property("location", input);
        } else {
            d.set_property("uri", file_uri(input)?);
        }
        let (tx, rx) = bounded::<Item>(if layout.packets { 512 } else { 12 });
        let open = Arc::new(AtomicUsize::new(0));
        let failure: Arc<Mutex<Option<String>>> = Arc::default();
        let audio_seen = Arc::new(AtomicUsize::new(0));
        let (weak, video, audio, tracks) =
            (pipeline.0.downgrade(), layout.video.clone(), layout.audio.clone(), layout.tracks.clone());
        let (o, fail) = (open.clone(), failure.clone());
        let video_seen = Arc::new(AtomicBool::new(false));
        let (seen_v, seen_a) = (video_seen.clone(), audio_seen.clone());
        d.connect_pad_added(move |_, pad| {
            let Some(p) = weak.upgrade() else { return };
            let caps = pad.current_caps().unwrap_or_else(|| pad.query_caps(None));
            let name = caps.structure(0).map(|s| s.name().to_string()).unwrap_or_default();
            let (chain, track) = if name.starts_with("video/") && !seen_v.swap(true, Relaxed) {
                (Some(video.clone()), 0)
            } else if name.starts_with("audio/") {
                let i = seen_a.fetch_add(1, Relaxed);
                let slot = match &tracks {
                    Some(t) => t.iter().position(|x| *x == i),
                    None => Some(i),
                };
                (audio.clone().filter(|_| slot.is_some()), 1 + slot.unwrap_or(0))
            } else {
                (None, 0)
            };
            let r = match chain {
                Some(c) => {
                    o.fetch_add(1, Relaxed);
                    attach(&p, pad, &c, track, tx.clone())
                }
                None => discard(&p, pad),
            };
            if let Err(e) = r {
                *fail.lock() = Some(format!("{e:#}"));
            }
        });
        settle(&pipeline, gst::State::Paused, OPEN_TIMEOUT)?;
        // Sem coletores ainda ligados, PAUSED pode terminar antes de as faixas
        // aparecerem.
        let limit = Instant::now() + OPEN_TIMEOUT;
        while !(video_seen.load(Relaxed) && audio_seen.load(Relaxed) >= layout.expected_audio) {
            std::thread::sleep(Duration::from_millis(5));
            if let Some(e) = bus_error(&pipeline) {
                bail!("{e}");
            }
            if Instant::now() > limit {
                bail!("tempo esgotado ao identificar as faixas");
            }
        }
        settle(&pipeline, gst::State::Paused, OPEN_TIMEOUT)?;
        if let Some(e) = failure.lock().take() {
            bail!("{e}");
        }
        let flags = if layout.packets {
            gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_BEFORE
        } else {
            gst::SeekFlags::ACCURATE
        };
        let t = |v: i64| gst::ClockTime::from_nseconds(v.max(0) as u64);
        pipeline
            .seek(
                1.0,
                gst::SeekFlags::FLUSH | flags,
                gst::SeekType::Set,
                t(range.start),
                gst::SeekType::Set,
                t(range.end),
            )
            .context("o arquivo não permite avançar até o trecho")?;
        Ok(Self { pipeline, rx, open })
    }

    fn run(&self, cancel: &Cancel, mut f: impl FnMut(usize, gst::Sample) -> Result<bool>) -> Result<()> {
        self.pipeline.set_state(gst::State::Playing)?;
        let mut left = self.open.load(Relaxed);
        let mut last = Instant::now();
        while left > 0 {
            cancel.check()?;
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Item::Sample { track, sample }) => {
                    last = Instant::now();
                    if !f(track, sample)? {
                        break;
                    }
                }
                Ok(Item::End) => left -= 1,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(e) = bus_error(&self.pipeline) {
                        bail!("{e}");
                    }
                    if last.elapsed() > Duration::from_secs(30) {
                        bail!("a leitura do vídeo parou de responder");
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Libera threads bloqueadas em `send` antes de parar o pipeline.
        let rx = std::mem::replace(&mut self.rx, crossbeam_channel::never());
        drop(rx);
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

fn attach(p: &gst::Pipeline, pad: &gst::Pad, chain: &str, track: usize, tx: Sender<Item>) -> Result<()> {
    // Pacotes vêm direto do demuxer: a fila precisa absorver a distância entre
    // faixas no arquivo. Frames crus já passam pelas filas do decodificador.
    let count = if chain.is_empty() { 0 } else { 8 };
    let sep = if chain.is_empty() { "" } else { " ! " };
    let bin = gst::parse::bin_from_description(
        &format!(
            "queue max-size-buffers={count} max-size-bytes=67108864 max-size-time=0{sep}{chain} ! appsink name=s sync=false max-buffers=4"
        ),
        true,
    )?;
    let sink: gst_app::AppSink = child(&bin, "s")?;
    let etx = tx.clone();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |s| {
                let sample = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                tx.send(Item::Sample { track, sample }).map_err(|_| gst::FlowError::Eos)?;
                Ok(gst::FlowSuccess::Ok)
            })
            .eos(move |_| {
                let _ = etx.send(Item::End);
            })
            .build(),
    );
    p.add(&bin)?;
    bin.sync_state_with_parent()?;
    pad.link(&bin.static_pad("sink").context("pad")?)?;
    Ok(())
}

fn discard(p: &gst::Pipeline, pad: &gst::Pad) -> Result<()> {
    // A fila descarta sem bloquear o demuxer enquanto o resto é preparado.
    let s =
        gst::parse::bin_from_description("queue leaky=downstream ! fakesink sync=false async=false", true)?;
    p.add(&s)?;
    s.sync_state_with_parent()?;
    pad.link(&s.static_pad("sink").context("pad")?)?;
    Ok(())
}

/// Posição do sample no arquivo de origem.
fn stream_time(s: &gst::Sample) -> Option<i64> {
    let b = s.buffer()?;
    let seg = s.segment()?.downcast_ref::<gst::ClockTime>()?;
    match seg.to_stream_time_full(b.pts()?)? {
        gst::Signed::Positive(t) => Some(t.nseconds() as i64),
        gst::Signed::Negative(t) => Some(-(t.nseconds() as i64)),
    }
}

fn transform_chain(
    crop: Option<Rect>,
    src: (u32, u32),
    size: Option<(u32, u32)>,
    fps: Option<u32>,
    format: &str,
) -> String {
    let mut c = String::from("videoconvertscale ! video/x-raw,format=I420");
    if let Some(r) = crop {
        let (x, y) = (r.x.max(0) as u32, r.y.max(0) as u32);
        c += &format!(
            " ! videocrop left={x} top={y} right={} bottom={}",
            src.0.saturating_sub(x + r.width),
            src.1.saturating_sub(y + r.height)
        );
    }
    if let Some(f) = fps {
        c += &format!(" ! videorate ! video/x-raw,framerate={f}/1");
    }
    c += " ! videoconvertscale n-threads=4 add-borders=true ! video/x-raw,pixel-aspect-ratio=1/1,format=";
    c += format;
    if let Some((w, h)) = size {
        c += &format!(",width={},height={}", even(w), even(h));
    }
    c
}

/// Frames RGBA de todos os trechos, já recortados e redimensionados. O
/// callback devolve `false` para encerrar antes.
pub(crate) fn decode_ranges_rgba(
    input: &Path,
    ranges: &[Range],
    o: &GifOptions,
    cancel: &Cancel,
    mut f: impl FnMut(Frame) -> Result<bool>,
) -> Result<()> {
    let info = crate::info::read(input)?;
    let area = o.crop.map_or((info.width, info.height), |c| (c.width, c.height));
    if area.0 == 0 || area.1 == 0 {
        bail!("vídeo sem imagem");
    }
    let w = o.width.clamp(16, area.0.max(16));
    let h = (area.1 as u64 * w as u64 / area.0 as u64) as u32;
    let layout = Layout {
        packets: false,
        video: transform_chain(o.crop, (info.width, info.height), Some((w, h)), Some(o.fps), "RGBA"),
        audio: None,
        tracks: None,
        expected_audio: 0,
    };
    for r in ranges {
        let reader = Reader::open(input, &layout, *r)?;
        let mut more = true;
        reader.run(cancel, |_, s| {
            more = f(Frame::from_sample(&s)?)?;
            Ok(more)
        })?;
        if !more {
            break;
        }
    }
    Ok(())
}

/// Executa a exportação. `out` já deve estar reservado; o resultado só ocupa
/// esse nome depois de validado.
pub fn run(
    input: &Path,
    out: &Path,
    job: &Job,
    cancel: &Cancel,
    progress: Progress,
) -> Result<crate::info::MediaInfo> {
    if job.ranges.iter().all(|r| r.is_empty()) {
        bail!("nenhum trecho selecionado");
    }
    let tmp = partial_path(out);
    let result = match &job.mode {
        Mode::Fast => copy(input, &tmp, job, cancel, progress),
        Mode::Precise(t) => transcode(input, &tmp, job, t, cancel, progress),
    }
    .and_then(|()| {
        cancel.check()?;
        let info = crate::info::validate(&tmp).context("o arquivo exportado não passou na validação")?;
        crate::mux::move_file(&tmp, out)?;
        Ok(info)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
        crate::replay_save::remove_if_empty(out);
    }
    result
}

/// Remux sem recodificar, preservando todas as faixas.
pub fn remux(
    input: &Path,
    out: &Path,
    container: Container,
    cancel: &Cancel,
    progress: Progress,
) -> Result<crate::info::MediaInfo> {
    // Arquivos interrompidos podem não informar a duração.
    let job = Job {
        ranges: vec![Range { start: 0, end: i64::MAX / 4 }],
        container,
        mode: Mode::Fast,
        audio_tracks: None,
    };
    run(input, out, &job, cancel, progress)
}

fn copy(input: &Path, tmp: &Path, job: &Job, cancel: &Cancel, progress: Progress) -> Result<()> {
    let info = crate::info::read(input)?;
    let count = job.audio_tracks.as_ref().map_or(info.audio.len(), |t| t.len());
    let titles: Vec<String> = match &job.audio_tracks {
        Some(t) => t.iter().filter_map(|i| info.audio.get(*i)).map(|a| a.title.clone()).collect(),
        None => info.audio.iter().map(|a| a.title.clone()).collect(),
    };
    if titles.len() != count {
        bail!("faixa de áudio inexistente");
    }
    let layout = Layout {
        packets: true,
        video: String::new(),
        audio: (count > 0).then(String::new),
        tracks: job.audio_tracks.clone(),
        expected_audio: info.audio.len(),
    };
    let total: i64 = job.ranges.iter().map(|r| r.len().min(info.duration.max(1))).sum::<i64>().max(1);
    let mut slots: Vec<Option<TrackInfo>> = vec![None; count + 1];
    let mut writer: Option<MuxWriter> = None;
    let mut waiting: Vec<Packet> = vec![];
    let mut base = 0i64;
    let mut ends = vec![0i64; count + 1];
    let frame = if info.fps > 0.0 { (1e9 / info.fps) as i64 } else { 16_666_667 };

    for r in &job.ranges {
        let reader = Reader::open(input, &layout, *r)?;
        // Tempo, no original, do keyframe em que este trecho começa.
        let mut zero: Option<i64> = None;
        let mut held: Vec<Packet> = vec![];
        let mut reached = base;
        reader.run(cancel, |track, s| {
            let kind = if track == 0 { TrackKind::Video } else { TrackKind::Audio };
            let Some(at) = stream_time(&s) else { return Ok(true) };
            let Some(mut p) =
                crate::capture::to_packet(&s, track, kind, 0, if track == 0 { frame } else { 0 })
            else {
                return Ok(true);
            };
            if slots[track].is_none() {
                let caps = s.caps().context("faixa sem formato")?.to_string();
                let title = if track == 0 { String::new() } else { titles[track - 1].clone() };
                slots[track] = Some(TrackInfo { kind, caps, title });
            }
            p.dts = at - (p.pts - p.dts);
            p.pts = at;
            if kind == TrackKind::Video && zero.is_none() {
                if !p.keyframe {
                    return Ok(true);
                }
                zero = Some(p.pts);
            }
            held.push(p);
            let Some(z) = zero else { return Ok(true) };
            for mut p in held.drain(..) {
                p.pts += base - z;
                p.dts += base - z;
                // Evita som sobreposto na emenda de dois trechos. A folga existe
                // porque o MKV arredonda os tempos para milissegundos.
                let overlaps = kind == TrackKind::Audio && p.pts + p.duration / 2 < ends[p.track];
                if p.pts < base || overlaps {
                    continue;
                }
                ends[p.track] = ends[p.track].max(p.end());
                if p.kind == TrackKind::Video {
                    reached = reached.max(p.end());
                    progress((reached as f64 / total as f64).min(0.99) as f32);
                }
                waiting.push(p);
            }
            // O arquivo só pode ser aberto quando todas as faixas têm formato.
            if writer.is_none() && slots.iter().all(Option::is_some) {
                let tracks = slots.iter().flatten().cloned().collect();
                writer = Some(MuxWriter::new(tmp, job.container, &StreamInfo { tracks, epoch: 0 })?);
            }
            if let Some(w) = &writer {
                for p in waiting.drain(..) {
                    w.write(&p)?;
                }
            } else if waiting.len() > 20_000 {
                bail!("uma das faixas de áudio não tem dados");
            }
            Ok(true)
        })?;
        base = reached;
    }
    // Uma faixa vazia não pode impedir a recuperação das demais.
    if writer.is_none() && slots[0].is_some() && !waiting.is_empty() {
        let keep: Vec<usize> = (0..slots.len()).filter(|i| slots[*i].is_some()).collect();
        let tracks = slots.iter().flatten().cloned().collect();
        let w = MuxWriter::new(tmp, job.container, &StreamInfo { tracks, epoch: 0 })?;
        for mut p in waiting.drain(..) {
            p.track = keep.iter().position(|k| *k == p.track).unwrap_or(0);
            w.write(&p)?;
        }
        writer = Some(w);
    }
    let w = writer.context("o trecho não contém vídeo")?;
    w.finish(tmp)
}

/// Recebe pacotes do codificador e abre o arquivo quando as faixas estão
/// definidas.
struct Collector {
    slots: Vec<Option<TrackInfo>>,
    pending: Vec<Packet>,
    writer: Option<Arc<MuxWriter>>,
    error: Option<String>,
}

fn transcode(
    input: &Path,
    tmp: &Path,
    job: &Job,
    t: &Transcode,
    cancel: &Cancel,
    progress: Progress,
) -> Result<()> {
    let info = crate::info::read(input)?;
    let picked: Vec<usize> = job.audio_tracks.clone().unwrap_or_else(|| (0..info.audio.len()).collect());
    if picked.iter().any(|i| *i >= info.audio.len()) {
        bail!("faixa de áudio inexistente");
    }
    let area = t.crop.map_or((info.width, info.height), |c| (c.width, c.height));
    let (w, h) = t.size.map_or((even(area.0), even(area.1)), |(w, h)| (even(w), even(h)));
    let fps = t.fps.unwrap_or_else(|| info.fps.round().clamp(1.0, 480.0) as u32);
    let layout = Layout {
        packets: false,
        video: transform_chain(t.crop, (info.width, info.height), Some((w, h)), Some(fps), "I420"),
        audio: (!picked.is_empty()).then(|| {
            format!(
                "audioconvert ! audioresample ! audio/x-raw,format=F32LE,layout=interleaved,rate=48000,channels=2 ! volume volume={}",
                t.volume.clamp(0.0, 4.0)
            )
        }),
        tracks: Some(picked.clone()),
        expected_audio: if picked.is_empty() { 0 } else { info.audio.len() },
    };

    let mut desc = format!(
        "appsrc name=t0 format=time block=true max-bytes=67108864 ! {} ! {} name=enc ! {} ! appsink name=o0 sync=false",
        upload_chain(&t.encoder),
        t.encoder.id,
        parser(t.encoder.codec)
    );
    for i in 1..=picked.len() {
        desc += &format!(
            " appsrc name=t{i} format=time block=true max-bytes=67108864 ! queue ! audioconvert ! {} ! appsink name=o{i} sync=false",
            audio_encoder(t.audio_codec, t.audio_kbps)?
        );
    }
    let enc = Owned(launch(&desc)?);
    let video = Video {
        codec: t.encoder.codec,
        fps,
        quality: Quality::Custom,
        rate_control: RateControl::Vbr,
        bitrate_kbps: t.bitrate_kbps,
        max_bitrate_kbps: t.bitrate_kbps * 3 / 2,
        qp: 20,
        ..Video::default()
    };
    configure(&child(&*enc, "enc")?, &t.encoder, &video, w, h);

    let col = Arc::new(Mutex::new(Collector {
        slots: vec![None; picked.len() + 1],
        pending: vec![],
        writer: None,
        error: None,
    }));
    let done = Arc::new(AtomicUsize::new(0));
    let mut inputs = Vec::new();
    for i in 0..=picked.len() {
        inputs.push(child::<gst_app::AppSrc>(&*enc, &format!("t{i}"))?);
        let title = if i == 0 { String::new() } else { info.audio[picked[i - 1]].title.clone() };
        let kind = if i == 0 { TrackKind::Video } else { TrackKind::Audio };
        let sink: gst_app::AppSink = child(&*enc, &format!("o{i}"))?;
        let (c, d, path, container) = (col.clone(), done.clone(), tmp.to_path_buf(), job.container);
        let ec = col.clone();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |s| {
                    let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let Some(p) = crate::capture::to_packet(&s, i, kind, 0, 1_000_000_000 / fps as i64)
                    else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    let caps = s.caps().map(|c| c.to_string()).unwrap_or_default();
                    collect(&c, p, caps, &title, &path, container)
                })
                .eos(move |_| {
                    if let Some(w) = &ec.lock().writer {
                        w.end_track(i);
                    }
                    d.fetch_add(1, Relaxed);
                })
                .build(),
        );
    }
    enc.set_state(gst::State::Playing)
        .map_err(|_| anyhow!(bus_error(&enc).unwrap_or_else(|| "o codificador não iniciou".into())))?;

    let total = job.ranges.iter().map(|r| r.len()).sum::<i64>().max(1);
    let frame = 1_000_000_000 / fps as i64;
    let mut base = 0i64;
    let mut caps_set = vec![false; inputs.len()];
    let failure = |c: &Arc<Mutex<Collector>>| -> Result<()> {
        match c.lock().error.take().or_else(|| bus_error(&enc)) {
            Some(e) => bail!("{e}"),
            None => Ok(()),
        }
    };
    for r in &job.ranges {
        let reader = Reader::open(input, &layout, *r)?;
        reader.run(cancel, |track, s| {
            let (Some(at), Some(b)) = (stream_time(&s), s.buffer()) else { return Ok(true) };
            let rel = at - r.start;
            if rel < -frame / 2 || rel >= r.len() {
                return Ok(true);
            }
            if !caps_set[track] {
                inputs[track].set_caps(s.caps().map(|c| c.to_owned()).as_ref());
                caps_set[track] = true;
            }
            let mut b = b.copy();
            if let Some(m) = b.get_mut() {
                let pts = gst::ClockTime::from_nseconds((base + rel.max(0)) as u64);
                m.set_pts(pts);
                m.set_dts(gst::ClockTime::NONE);
            }
            if inputs[track].push_buffer(b).is_err() {
                failure(&col)?;
                bail!("o codificador parou de aceitar dados");
            }
            if track == 0 {
                failure(&col)?;
                progress(((base + rel) as f64 / total as f64).clamp(0.0, 0.99) as f32);
            }
            Ok(true)
        })?;
        base += r.len();
    }
    for i in &inputs {
        let _ = i.end_of_stream();
    }
    let limit = Instant::now() + Duration::from_secs(300);
    while done.load(Relaxed) < inputs.len() {
        cancel.check()?;
        failure(&col)?;
        if Instant::now() > limit {
            bail!("o codificador não terminou");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(enc);
    let writer = col.lock().writer.take().context("nenhum pacote foi gerado")?;
    Arc::try_unwrap(writer).map_err(|_| anyhow!("arquivo ainda em uso"))?.finish(tmp)
}

fn collect(
    c: &Mutex<Collector>,
    p: Packet,
    caps: String,
    title: &str,
    path: &Path,
    container: Container,
) -> Result<gst::FlowSuccess, gst::FlowError> {
    let step = || -> Result<(Option<Arc<MuxWriter>>, Vec<Packet>)> {
        let mut c = c.lock();
        if c.slots[p.track].is_none() {
            c.slots[p.track] = Some(TrackInfo { kind: p.kind, caps, title: title.into() });
        }
        if c.writer.is_none() {
            if !c.slots.iter().all(Option::is_some) {
                c.pending.push(p);
                return Ok((None, vec![]));
            }
            let tracks = c.slots.iter().flatten().cloned().collect();
            let w = MuxWriter::new(path, container, &StreamInfo { tracks, epoch: 0 })?;
            for q in c.pending.drain(..) {
                w.write(&q)?;
            }
            c.writer = Some(Arc::new(w));
        }
        Ok((c.writer.clone(), vec![p]))
    };
    // A escrita pode bloquear; por isso acontece fora da trava.
    let result = step().and_then(|(w, packets)| {
        if let Some(w) = w {
            for p in &packets {
                w.write(p)?;
            }
        }
        Ok(())
    });
    match result {
        Ok(()) => Ok(gst::FlowSuccess::Ok),
        Err(e) => {
            c.lock().error = Some(format!("{e:#}"));
            Err(gst::FlowError::Error)
        }
    }
}
