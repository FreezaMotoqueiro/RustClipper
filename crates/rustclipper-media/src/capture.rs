//! Pipeline de captura: fonte → conversão na GPU → codificador → pacotes.
//!
//! Cada combinação de fonte e codificador tem uma lista ordenada de caminhos,
//! do que evita cópias para o mais compatível. O primeiro que produzir um
//! pacote de verdade é usado, e o nome do caminho aparece no diagnóstico.

use crate::audio::{AudioPlan, Sources};
use crate::encoders::{Encoder, Family, configure, parser, raw_format, va_postproc};
use crate::gstutil::{self, Owned, child, describe_error, even, launch};
use crate::meter::Meters;
use crate::preview::TapPoint;
use crate::screenshot::ShotPoint;
use anyhow::{Context, Result, bail};
use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use gst::prelude::*;
use parking_lot::Mutex;
use rustclipper_core::packet::{Packet, StreamEvent, StreamInfo, TrackInfo, TrackKind};
use rustclipper_core::settings::{Fit, Rect, Video};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum Source {
    /// Região do desktop X11, em coordenadas da janela raiz.
    X11Region(Rect),
    X11Window(u64),
    /// Fluxo autorizado pelo XDG Desktop Portal.
    #[cfg(unix)]
    PipeWire {
        fd: Arc<std::os::fd::OwnedFd>,
        node: u32,
        size: Option<(u32, u32)>,
    },
    /// Monitor do Windows, com recorte opcional relativo a ele.
    WinMonitor {
        handle: u64,
        crop: Option<Rect>,
        size: (u32, u32),
    },
    WinWindow {
        handle: u64,
        size: (u32, u32),
    },
    #[cfg(any(test, feature = "synthetic-source"))]
    Synthetic {
        width: u32,
        height: u32,
    },
}

impl Source {
    pub fn size(&self) -> Option<(u32, u32)> {
        match self {
            Self::X11Region(r) => Some((r.width, r.height)),
            Self::X11Window(_) => None,
            #[cfg(unix)]
            Self::PipeWire { size, .. } => *size,
            Self::WinMonitor { crop: Some(r), .. } => Some((r.width, r.height)),
            Self::WinMonitor { size, .. } | Self::WinWindow { size, .. } => Some(*size),
            #[cfg(any(test, feature = "synthetic-source"))]
            Self::Synthetic { width, height } => Some((*width, *height)),
        }
    }

    pub fn backend(&self) -> &'static str {
        match self {
            Self::X11Region(_) | Self::X11Window(_) => "X11 (XShm)",
            #[cfg(unix)]
            Self::PipeWire { .. } => "PipeWire (XDG Desktop Portal)",
            Self::WinMonitor { .. } => "DXGI Desktop Duplication",
            Self::WinWindow { .. } => "Windows Graphics Capture",
            #[cfg(any(test, feature = "synthetic-source"))]
            Self::Synthetic { .. } => "sintética",
        }
    }

    pub(crate) fn element(&self, name: &str, cursor: bool, fps: Option<u32>) -> String {
        let rate = fps.map(|f| format!(" ! video/x-raw,framerate={f}/1")).unwrap_or_default();
        match self {
            Self::X11Region(r) => format!(
                "ximagesrc name={name} use-damage=false show-pointer={cursor} startx={} starty={} \
                 endx={} endy={}{rate}",
                r.x.max(0),
                r.y.max(0),
                r.x.max(0) + r.width as i32 - 1,
                r.y.max(0) + r.height as i32 - 1
            ),
            Self::X11Window(id) => {
                format!("ximagesrc name={name} use-damage=false show-pointer={cursor} xid={id}{rate}")
            }
            // O portal só envia frames quando a imagem muda; `keepalive-time`
            // repete o último para a gravação não parar em telas estáticas.
            #[cfg(unix)]
            Self::PipeWire { .. } => format!(
                "pipewiresrc name={name} do-timestamp=true keepalive-time={}",
                1000 / fps.unwrap_or(10).max(1)
            ),
            Self::WinMonitor { .. } | Self::WinWindow { .. } => {
                let api = if matches!(self, Self::WinWindow { .. }) { "wgc" } else { "dxgi" };
                let rate = fps.map(|f| format!(",framerate={f}/1")).unwrap_or_default();
                format!(
                    "d3d11screencapturesrc name={name} capture-api={api} show-cursor={cursor} \
                     ! video/x-raw(memory:D3D11Memory){rate}"
                )
            }
            #[cfg(any(test, feature = "synthetic-source"))]
            Self::Synthetic { width, height } => format!(
                "videotestsrc name={name} is-live=true pattern=ball \
                 ! video/x-raw,width={width},height={height},framerate={}/1",
                fps.unwrap_or(30)
            ),
        }
    }

    /// Propriedades que não podem ir na descrição textual.
    pub(crate) fn apply(&self, el: &gst::Element) -> Result<()> {
        match self {
            #[cfg(unix)]
            Self::PipeWire { fd, node, .. } => {
                use std::os::fd::IntoRawFd;
                // O PipeWire fecha o descritor que recebe: cada pipeline usa
                // uma cópia própria.
                el.set_property("fd", fd.try_clone()?.into_raw_fd());
                el.set_property("path", node.to_string());
            }
            Self::WinMonitor { handle, crop, .. } => {
                el.set_property("monitor-handle", *handle);
                if let Some(r) = crop {
                    el.set_property("crop-x", r.x.max(0) as u32);
                    el.set_property("crop-y", r.y.max(0) as u32);
                    el.set_property("crop-width", r.width);
                    el.set_property("crop-height", r.height);
                }
            }
            Self::WinWindow { handle, .. } => el.set_property("window-handle", *handle),
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn is_windows(&self) -> bool {
        matches!(self, Self::WinMonitor { .. } | Self::WinWindow { .. })
    }
    pub(crate) fn is_pipewire(&self) -> bool {
        #[cfg(unix)]
        return matches!(self, Self::PipeWire { .. });
        #[cfg(not(unix))]
        false
    }
}

/// Fonte posicionada em um quadro combinado.
#[derive(Debug, Clone)]
pub struct Placed {
    pub source: Source,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone)]
pub enum Input {
    Single(Source),
    /// Vários monitores em um único vídeo.
    Combined {
        items: Vec<Placed>,
        width: u32,
        height: u32,
    },
}

impl Input {
    pub fn size(&self) -> Option<(u32, u32)> {
        match self {
            Self::Single(s) => s.size(),
            Self::Combined { width, height, .. } => Some((*width, *height)),
        }
    }

    fn sources(&self) -> Vec<&Source> {
        match self {
            Self::Single(s) => vec![s],
            Self::Combined { items, .. } => items.iter().map(|i| &i.source).collect(),
        }
    }
    pub(crate) fn is_windows(&self) -> bool {
        self.sources().iter().any(|s| s.is_windows())
    }
    /// Uma única fonte do portal; no modo combinado o compositor já entrega
    /// memória comum.
    pub(crate) fn is_pipewire(&self) -> bool {
        matches!(self, Self::Single(s) if s.is_pipewire())
    }

    /// Propriedades de cada fonte que não cabem na descrição do pipeline.
    pub(crate) fn apply(&self, p: &gst::Pipeline) -> Result<()> {
        for (i, s) in self.sources().into_iter().enumerate() {
            s.apply(&child(p, &format!("src{i}"))?)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct CaptureSpec {
    pub input: Input,
    /// Recorte dentro da fonte, usado quando a fonte não recorta sozinha.
    pub crop: Option<Rect>,
    pub cursor: bool,
    pub video: Video,
    pub encoder: Encoder,
    pub audio: Option<AudioPlan>,
}

#[derive(Debug, Clone)]
pub enum CaptureEvent {
    /// A captura parou e não vai se recuperar sozinha.
    Failed(String),
    AudioLost {
        key: String,
        error: String,
    },
    AudioRestored {
        key: String,
    },
}

#[derive(Debug, Default)]
struct Counters {
    captured: AtomicU64,
    delivered: AtomicU64,
    queued: AtomicU64,
    encoded: AtomicU64,
    bytes: AtomicU64,
    latency_us: AtomicU64,
    last_packet: AtomicI64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    pub captured: u64,
    pub encoded: u64,
    /// Frames entregues pela fonte e descartados porque o codificador atrasou.
    pub lost: u64,
    pub duplicated: u64,
    /// Descartados por excederem o FPS pedido; não são perdas.
    pub skipped: u64,
    pub bytes: u64,
    pub encode_latency_ms: f64,
}

/// Atraso acumulado antes do codificador.
///
/// Quando a máquina não alcança o FPS pedido, o `videorate` repete quadros para
/// tapar os que faltam, e codificar essas repetições atrasa ainda mais: sem um
/// limite, uma gravação nova espera quadros que nunca chegam a tempo.
#[derive(Debug)]
pub(crate) struct Lag {
    /// Menor atraso já visto: o normal desta fonte.
    normal: AtomicI64,
    busy_until: AtomicI64,
}

impl Default for Lag {
    fn default() -> Self {
        Self { normal: AtomicI64::new(i64::MAX), busy_until: AtomicI64::new(0) }
    }
}

impl Lag {
    /// Acima disto, o quadro é descartado antes de ser convertido.
    const LIMIT: i64 = 500_000_000;
    /// Por quanto tempo a prévia continua contida depois de um atraso.
    const CALM: i64 = 2_000_000_000;

    /// Registra um quadro; `true` quando ele está atrasado demais.
    fn late(&self, pts: i64, now: i64, frame: i64) -> bool {
        let lag = now - pts;
        let extra = lag - self.normal.fetch_min(lag, Relaxed).min(lag);
        if extra > 2 * frame {
            self.busy_until.store(now + Self::CALM, Relaxed);
        }
        extra > Self::LIMIT
    }

    /// O codificador está no limite: quem não grava deve ceder.
    pub fn busy(&self, now: i64) -> bool {
        now < self.busy_until.load(Relaxed)
    }
}

pub type Consumer = Arc<dyn Fn(StreamEvent) + Send + Sync>;

struct Assembler {
    slots: Vec<Option<TrackInfo>>,
    current: Option<Arc<StreamInfo>>,
    epoch: i64,
}

pub struct Capture {
    pipeline: Owned,
    sources: Arc<Mutex<Option<Sources>>>,
    counters: Arc<Counters>,
    pub meters: Meters,
    /// De onde a prévia copia os frames.
    pub tap: TapPoint,
    /// De onde uma captura de tela copia um frame.
    pub shot: ShotPoint,
    pub path: String,
    pub backend: String,
    pub width: u32,
    pub height: u32,
    stopping: Arc<AtomicBool>,
    bus_thread: Option<std::thread::JoinHandle<()>>,
}

/// Dimensões de saída para a resolução pedida, sem ampliar a imagem.
pub fn output_size(source: (u32, u32), wanted: Option<(u32, u32)>, fit: Fit) -> (u32, u32) {
    let (sw, sh) = (source.0.max(2), source.1.max(2));
    let Some((w, h)) = wanted else { return (even(sw), even(sh)) };
    if fit != Fit::Pad {
        return (even(w), even(h));
    }
    if w >= sw && h >= sh {
        return (even(sw), even(sh));
    }
    // A resolução escolhida é um limite; a proporção da fonte prevalece, e as
    // barras só aparecem quando a orientação é diferente.
    let scale = (w as f64 / sw as f64).min(h as f64 / sh as f64);
    if (sw > sh) == (w > h) {
        (even((sw as f64 * scale).round() as u32), even((sh as f64 * scale).round() as u32))
    } else {
        (even(w), even(h))
    }
}

/// Recorte central que deixa a fonte com a proporção da saída.
fn crop_to_aspect(src: (u32, u32), out: (u32, u32)) -> Rect {
    let (sw, sh) = (src.0 as u64, src.1 as u64);
    let (ow, oh) = (out.0 as u64, out.1 as u64);
    let (w, h) = if sw * oh > sh * ow { (sh * ow / oh, sh) } else { (sw, sw * oh / ow) };
    Rect { x: ((sw - w) / 2) as i32, y: ((sh - h) / 2) as i32, width: even(w as u32), height: even(h as u32) }
}

struct Path {
    label: &'static str,
    chain: String,
}

/// Caminhos possíveis entre a fonte e o codificador, do melhor ao mais simples.
fn paths(spec: &CaptureSpec, src: (u32, u32), out: (u32, u32), crop: Option<Rect>) -> Vec<Path> {
    let (w, h) = out;
    let v = &spec.video;
    let size = format!("width={w},height={h},pixel-aspect-ratio=1/1");
    let borders = v.fit == Fit::Pad;
    let rate = if v.vfr {
        format!("videorate name=rate drop-only=true max-rate={}", v.fps)
    } else {
        format!("videorate name=rate skip-to-first=true ! video/x-raw(ANY),framerate={}/1", v.fps)
    };
    let enc = &spec.encoder;
    let windows = spec.input.is_windows();
    let pipewire = spec.input.is_pipewire();

    let mut list = Vec::new();
    if windows {
        let gpu = format!(
            "d3d11convert add-borders={borders} ! video/x-raw(memory:D3D11Memory),format=NV12,{size}"
        );
        let crop = crop.map(|c| cropper(src, c)).unwrap_or_default();
        if matches!(enc.family, Family::NvidiaD3d11 | Family::Amf | Family::Qsv | Family::MediaFoundation)
            && crop.is_empty()
        {
            list.push(Path { label: "D3D11 (sem cópia)", chain: format!("{rate} ! {gpu}") });
        }
        list.push(Path {
            label: "D3D11 + cópia",
            chain: if crop.is_empty() {
                format!("{rate} ! {gpu} ! d3d11download ! videoconvert ! video/x-raw,format={}", raw_format(enc))
            } else {
                format!("{rate} ! d3d11download ! {crop}videoconvertscale n-threads=4 add-borders={borders} ! video/x-raw,format={},{size}", raw_format(enc))
            },
        });
        return list;
    }

    let va = format!(
        "{} add-borders={borders} ! video/x-raw(memory:VAMemory),format=NV12,{size}",
        va_postproc(&enc.id)
    );
    if pipewire && crop.is_none() {
        match enc.family {
            Family::Va => list.push(Path {
                label: "DMA-BUF → VA-API (sem cópia)",
                chain: format!("video/x-raw(memory:DMABuf) ! {rate} ! {va}"),
            }),
            Family::Nvidia => list.push(Path {
                label: "DMA-BUF → OpenGL → NVENC (sem cópia pela CPU)",
                chain: format!(
                    "video/x-raw(memory:DMABuf) ! {rate} ! glupload ! glcolorconvert ! glcolorscale \
                     ! video/x-raw(memory:GLMemory),format=RGBA,{size}"
                ),
            }),
            _ => {}
        }
    }
    let crop = crop.map(|c| cropper(src, c)).unwrap_or_default();
    // Para o PipeWire, `video/x-raw` pede memória comum explicitamente.
    let raw = if pipewire { "video/x-raw ! " } else { "" };
    match enc.family {
        Family::Va => {
            list.push(Path { label: "memória → VA-API", chain: format!("{raw}{rate} ! {crop}{va}") })
        }
        Family::Nvidia if gstutil::has("cudaconvertscale") => list.push(Path {
            label: "memória → CUDA → NVENC",
            chain: format!(
                "{raw}{rate} ! {crop}cudaupload ! cudaconvertscale add-borders={borders} \
                 ! video/x-raw(memory:CUDAMemory),format=NV12,{size}"
            ),
        }),
        _ => {}
    }
    list.push(Path {
        label: "conversão na CPU",
        chain: format!(
            "{raw}{rate} ! {crop}videoconvertscale n-threads=4 add-borders={borders} \
             ! video/x-raw,format={},{size},colorimetry=bt709{}",
            raw_format(enc),
            if enc.family == Family::Va { format!(" ! {}", va) } else { String::new() }
        ),
    });
    list
}

pub(crate) fn cropper(src: (u32, u32), c: Rect) -> String {
    let (x, y) = (c.x.max(0) as u32, c.y.max(0) as u32);
    format!(
        "videocrop left={x} top={y} right={} bottom={} ! ",
        src.0.saturating_sub(x + c.width),
        src.1.saturating_sub(y + c.height)
    )
}

pub(crate) fn describe_input(input: &Input, cursor: bool, fps: u32) -> String {
    const Q: &str = "queue name=vq leaky=downstream max-size-buffers=4 max-size-bytes=0 max-size-time=0";
    match input {
        Input::Single(s) => format!("{} ! {Q}", s.element("src0", cursor, Some(fps))),
        Input::Combined { items, width, height } => {
            let windows = items.iter().any(|i| i.source.is_windows());
            let (name, mem) =
                if windows { ("d3d11compositor", "(memory:D3D11Memory)") } else { ("compositor", "") };
            let mut out = String::new();
            for (i, it) in items.iter().enumerate() {
                let raw = if it.source.is_pipewire() { " ! video/x-raw" } else { "" };
                out += &format!(
                    "{}{raw} ! queue leaky=downstream max-size-buffers=3 ! comp.sink_{i} ",
                    it.source.element(&format!("src{i}"), cursor, Some(fps))
                );
            }
            out += &format!("{name} name=comp background=black ");
            for (i, it) in items.iter().enumerate() {
                out += &format!("sink_{i}::xpos={} sink_{i}::ypos={} ", it.x, it.y);
            }
            out + &format!("! video/x-raw{mem},width={width},height={height},framerate={fps}/1 ! {Q}")
        }
    }
}

impl Capture {
    /// Inicia a captura. Retorna depois do primeiro frame codificado, então um
    /// `Ok` significa captura comprovadamente em andamento.
    pub fn start(spec: &CaptureSpec, consumer: Consumer) -> Result<(Self, Receiver<CaptureEvent>)> {
        let src = match spec.input.size() {
            Some(s) => s,
            None => match &spec.input {
                Input::Single(s) => probe_size(s)?,
                Input::Combined { .. } => bail!("quadro combinado sem dimensões"),
            },
        };
        if src.0 < 16 || src.1 < 16 {
            bail!("a fonte tem dimensões inválidas: {}x{}", src.0, src.1);
        }
        let mut crop = spec.crop;
        let area = crop.map_or(src, |c| (c.width, c.height));
        let out = output_size(area, spec.video.resolution, spec.video.fit);
        if spec.video.fit == Fit::Crop && spec.video.resolution.is_some() {
            let c = crop_to_aspect(area, out);
            let base = crop.map_or((0, 0), |c| (c.x, c.y));
            crop = Some(Rect { x: c.x + base.0, y: c.y + base.1, ..c });
        }
        let mut errors = Vec::new();
        for path in paths(spec, src, out, crop) {
            match Self::try_path(spec, &path, out, consumer.clone()) {
                Ok(ok) => {
                    tracing::info!(path = path.label, encoder = %spec.encoder.id, w = out.0, h = out.1, "captura iniciada");
                    return Ok(ok);
                }
                Err(e) => {
                    tracing::warn!(path = path.label, "caminho indisponível: {e:#}");
                    errors.push(format!("{}: {e:#}", path.label));
                }
            }
        }
        bail!("não foi possível iniciar a captura. {}", errors.join(" | "))
    }

    fn try_path(
        spec: &CaptureSpec,
        path: &Path,
        (width, height): (u32, u32),
        consumer: Consumer,
    ) -> Result<(Self, Receiver<CaptureEvent>)> {
        let mut desc = format!(
            "{} ! {} ! {} name=enc ! {} ! appsink name=v sync=false",
            describe_input(&spec.input, spec.cursor, spec.video.fps),
            path.chain,
            spec.encoder.id,
            parser(spec.encoder.codec)
        );
        let plan = spec.audio.as_ref().filter(|a| !a.sources.is_empty());
        if let Some(a) = plan {
            desc += &a.describe()?;
        }
        let pipeline = Owned(launch(&desc)?);
        // Um só relógio monotônico para vídeo, áudio e todas as capturas. As
        // fontes de áudio se ajustam a ele, o que evita drift em sessões longas.
        let clock = gst::SystemClock::obtain();
        pipeline.use_clock(Some(&clock));

        spec.input.apply(&pipeline)?;
        let backend = spec.input.sources().first().map(|s| s.backend()).unwrap_or_default().to_string();
        let enc: gst::Element = child(&*pipeline, "enc")?;
        configure(&enc, &spec.encoder, &spec.video, width, height);

        let counters = Arc::new(Counters::default());
        count_frames(&pipeline, &enc, &counters)?;
        let lag = Arc::new(Lag::default());
        limit_lag(&pipeline, &lag, 1_000_000_000 / spec.video.fps.max(1) as i64)?;

        let titles = plan.map(|a| a.tracks()).unwrap_or_default();
        let assembler = Arc::new(Mutex::new(Assembler {
            slots: vec![None; titles.len() + 1],
            current: None,
            epoch: gstutil::clock_now(),
        }));
        let (first_tx, first_rx) = bounded::<()>(1);
        for track in 0..=titles.len() {
            let name = if track == 0 { "v".to_string() } else { format!("a{}", track - 1) };
            let sink: gst_app::AppSink = child(&*pipeline, &name)?;
            let kind = if track == 0 { TrackKind::Video } else { TrackKind::Audio };
            let title = if track == 0 { String::new() } else { titles[track - 1].clone() };
            let default_duration = 1_000_000_000 / spec.video.fps.max(1) as i64;
            let (asm, out, cnt, pipe) =
                (assembler.clone(), consumer.clone(), counters.clone(), pipeline.0.downgrade());
            let first = first_tx.clone();
            sink.set_callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |s| {
                        let sample = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let base =
                            pipe.upgrade().and_then(|p| p.base_time()).map_or(0, |t| t.nseconds() as i64);
                        let Some(p) = to_packet(&sample, track, kind, base, default_duration) else {
                            return Ok(gst::FlowSuccess::Ok);
                        };
                        if kind == TrackKind::Video {
                            cnt.encoded.fetch_add(1, Relaxed);
                            cnt.bytes.fetch_add(p.data.len() as u64, Relaxed);
                            cnt.last_packet.store(p.end(), Relaxed);
                            let lat = (gstutil::clock_now() - p.pts).max(0) as u64 / 1000;
                            let old = cnt.latency_us.load(Relaxed);
                            cnt.latency_us.store(if old == 0 { lat } else { (old * 15 + lat) / 16 }, Relaxed);
                            let _ = first.try_send(());
                        }
                        // A trava mantém a ordem entre as threads de cada faixa.
                        let mut a = asm.lock();
                        if let Some(info) = a.update(&sample, track, kind, &title) {
                            out(StreamEvent::Info(info));
                        }
                        if a.current.is_some() {
                            out(StreamEvent::Packet(p));
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            );
        }

        let tap = TapPoint::new(&pipeline, &enc, (width, height), va_postproc(&spec.encoder.id), lag)?;
        let shot = ShotPoint::new(&pipeline, spec.crop)?;
        let mut sources = plan.map(|a| Sources::new(&pipeline, a.clone())).transpose()?;
        let meters = sources.as_ref().map(|s| s.meters.clone()).unwrap_or_default();
        if pipeline.set_state(gst::State::Playing).is_err() {
            bail!("{}", gstutil::bus_error(&pipeline).unwrap_or_else(|| "o pipeline não iniciou".into()));
        }
        // Só depois de iniciar: um dispositivo de áudio indisponível não pode
        // impedir a captura do vídeo.
        if let Some(s) = &mut sources {
            gstutil::settle(&pipeline, gst::State::Playing, Duration::from_secs(8))?;
            s.attach_missing();
        }
        let (tx, rx) = unbounded();
        let sources = Arc::new(Mutex::new(sources));
        let stopping = Arc::new(AtomicBool::new(false));
        let bus_thread = Some(spawn_bus(&pipeline, sources.clone(), stopping.clone(), tx)?);
        let me = Self {
            pipeline,
            sources,
            counters,
            meters,
            tap,
            shot,
            path: path.label.into(),
            backend,
            width,
            height,
            stopping,
            bus_thread,
        };

        let limit = Instant::now() + Duration::from_secs(8);
        loop {
            if first_rx.recv_timeout(Duration::from_millis(50)).is_ok() {
                break;
            }
            if let Ok(CaptureEvent::Failed(e)) = rx.try_recv() {
                bail!("{e}");
            }
            if Instant::now() > limit {
                bail!("nenhum frame recebido em 8 segundos");
            }
        }
        me.force_keyframe();
        Ok((me, rx))
    }

    /// Pede um keyframe para iniciar ou retomar uma gravação sem atraso.
    pub fn force_keyframe(&self) {
        if let Some(pad) = self.pipeline.by_name("v").and_then(|s| s.static_pad("sink")) {
            let ev = gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build();
            pad.push_event(ev);
        }
    }

    /// Acrescenta uma fonte à mixagem sem reiniciar a captura. Devolve `false`
    /// quando a captura começou sem áudio e não há onde ligá-la.
    pub fn add_audio(&self, spec: crate::audio::SourceSpec) -> bool {
        match self.sources.lock().as_mut() {
            Some(s) => {
                s.add(spec);
                true
            }
            None => false,
        }
    }
    pub fn has_audio(&self, key: &str) -> bool {
        self.sources.lock().as_ref().is_some_and(|s| s.contains(key))
    }
    pub fn audio_errors(&self) -> Vec<(String, String)> {
        let guard = self.sources.lock();
        guard.iter().flat_map(|s| s.errors.clone()).collect()
    }

    /// Fim do último pacote de vídeo, no relógio de `clock_now`.
    pub fn last_packet(&self) -> i64 {
        self.counters.last_packet.load(Relaxed)
    }

    pub fn stats(&self) -> Stats {
        let c = &self.counters;
        let (captured, delivered) = (c.captured.load(Relaxed), c.delivered.load(Relaxed));
        let rate = |n: &str| self.pipeline.by_name("rate").map_or(0, |r| r.property::<u64>(n));
        Stats {
            captured,
            encoded: c.encoded.load(Relaxed),
            lost: captured.saturating_sub(delivered + 5),
            duplicated: rate("duplicate"),
            skipped: rate("drop"),
            bytes: c.bytes.load(Relaxed),
            encode_latency_ms: c.latency_us.load(Relaxed) as f64 / 1000.0,
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stopping.store(true, Relaxed);
        if let Some(t) = self.bus_thread.take() {
            let _ = t.join();
        }
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl Assembler {
    /// Atualiza a descrição da faixa; devolve o conjunto quando ele muda.
    fn update(
        &mut self,
        s: &gst::Sample,
        track: usize,
        kind: TrackKind,
        title: &str,
    ) -> Option<Arc<StreamInfo>> {
        let caps = s.caps()?.to_string();
        if self.slots[track].as_ref().is_some_and(|t| t.caps == caps) {
            return None;
        }
        self.slots[track] = Some(TrackInfo { kind, caps, title: title.into() });
        let tracks = self.slots.iter().cloned().collect::<Option<Vec<_>>>()?;
        let info = Arc::new(StreamInfo { tracks, epoch: self.epoch });
        self.current = Some(info.clone());
        Some(info)
    }
}

/// Converte um sample em pacote com timestamps no relógio monotônico. `base`
/// é zero para manter o tempo de execução do pipeline.
pub(crate) fn to_packet(
    s: &gst::Sample,
    track: usize,
    kind: TrackKind,
    base: i64,
    default_duration: i64,
) -> Option<Packet> {
    let b = s.buffer()?;
    let seg = s.segment()?.downcast_ref::<gst::ClockTime>()?;
    let running = |t: Option<gst::ClockTime>| -> Option<i64> {
        let r = seg.to_running_time_full(t?)?;
        Some(match r {
            gst::Signed::Positive(v) => v.nseconds() as i64,
            gst::Signed::Negative(v) => -(v.nseconds() as i64),
        })
    };
    let pts = running(b.pts())?;
    let map = b.map_readable().ok()?;
    if map.is_empty() {
        return None;
    }
    Some(Packet {
        track,
        kind,
        pts: pts + base,
        dts: running(b.dts()).unwrap_or(pts) + base,
        duration: b.duration().map_or(default_duration, |d| d.nseconds() as i64),
        keyframe: !b.flags().contains(gst::BufferFlags::DELTA_UNIT),
        // Copiar libera imediatamente o buffer do pool do codificador.
        data: Bytes::copy_from_slice(&map),
    })
}

fn count_frames(p: &gst::Pipeline, enc: &gst::Element, c: &Arc<Counters>) -> Result<()> {
    let q: gst::Element = child(p, "vq")?;
    let probe = |pad: Option<gst::Pad>, f: fn(&Counters)| -> Result<()> {
        let c = c.clone();
        pad.context("pad")?.add_probe(gst::PadProbeType::BUFFER, move |_, _| {
            f(&c);
            gst::PadProbeReturn::Ok
        });
        Ok(())
    };
    probe(q.static_pad("sink"), |c| {
        c.captured.fetch_add(1, Relaxed);
    })?;
    probe(q.static_pad("src"), |c| {
        c.delivered.fetch_add(1, Relaxed);
    })?;
    probe(enc.static_pad("sink"), |c| {
        c.queued.fetch_add(1, Relaxed);
    })
}

fn limit_lag(p: &gst::Pipeline, lag: &Arc<Lag>, frame: i64) -> Result<()> {
    let (lag, pipe) = (lag.clone(), p.downgrade());
    let pad = child::<gst::Element>(p, "rate")?.static_pad("src").context("pad")?;
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        let base = pipe.upgrade().and_then(|p| p.base_time());
        let pts = info.buffer().and_then(|b| b.pts());
        match (base, pts) {
            (Some(b), Some(t)) if lag.late((b + t).nseconds() as i64, gstutil::clock_now(), frame) => {
                gst::PadProbeReturn::Drop
            }
            _ => gst::PadProbeReturn::Ok,
        }
    });
    Ok(())
}

/// Trata mensagens do pipeline sem ocupar as threads de captura.
pub(crate) fn spawn_bus(
    p: &gst::Pipeline,
    sources: Arc<Mutex<Option<Sources>>>,
    stopping: Arc<AtomicBool>,
    tx: Sender<CaptureEvent>,
) -> Result<std::thread::JoinHandle<()>> {
    let bus = p.bus().context("bus")?;
    let weak = p.downgrade();
    Ok(std::thread::Builder::new().name("capture-bus".into()).spawn(move || {
        let mut retry = Instant::now() + Duration::from_secs(3);
        while !stopping.load(Relaxed) {
            if Instant::now() >= retry {
                retry = Instant::now() + Duration::from_secs(3);
                let mut guard = sources.lock();
                if let Some(s) = guard.as_mut().filter(|s| !s.errors.is_empty()) {
                    let before: Vec<String> = s.errors.keys().cloned().collect();
                    s.attach_missing();
                    for key in before.into_iter().filter(|k| !s.errors.contains_key(k)) {
                        let _ = tx.send(CaptureEvent::AudioRestored { key });
                    }
                }
            }
            let Some(msg) = bus.timed_pop(gst::ClockTime::from_mseconds(200)) else { continue };
            match msg.view() {
                // Um elemento com defeito costuma enviar mais de um erro; os que
                // chegam depois de ele ser removido não dizem respeito à captura.
                gst::MessageView::Error(e)
                    if let (Some(o), Some(p)) = (e.src(), weak.upgrade())
                        && o != p.upcast_ref::<gst::Object>()
                        && !o.has_as_ancestor(&p) => {}
                gst::MessageView::Error(e) => {
                    let text = describe_error(e);
                    let audio =
                        e.src().and_then(|o| sources.lock().as_mut().and_then(|s| s.detach_failed(o, &text)));
                    match audio {
                        Some(key) => {
                            let _ = tx.send(CaptureEvent::AudioLost { key, error: text });
                        }
                        None => {
                            let _ = tx.send(CaptureEvent::Failed(text));
                            return;
                        }
                    }
                }
                gst::MessageView::Eos(_) => {
                    let _ = tx.send(CaptureEvent::Failed("a fonte de captura foi encerrada".into()));
                    return;
                }
                gst::MessageView::Latency(_) => {
                    if let Some(p) = msg.src().and_then(|_| bus_pipeline(&msg)) {
                        let _ = p.recalculate_latency();
                    }
                }
                _ => {}
            }
        }
    })?)
}

fn bus_pipeline(msg: &gst::Message) -> Option<gst::Pipeline> {
    let mut o = msg.src()?.clone();
    while let Some(p) = o.parent() {
        o = p;
    }
    o.downcast().ok()
}

/// Dimensões de uma janela, obtidas do primeiro frame.
pub(crate) fn probe_size(s: &Source) -> Result<(u32, u32)> {
    let p = Owned(launch(&format!(
        "{} ! appsink name=o sync=false max-buffers=1",
        s.element("src", false, None)
    ))?);
    s.apply(&child(&*p, "src")?)?;
    p.set_state(gst::State::Playing)?;
    let sink: gst_app::AppSink = child(&*p, "o")?;
    let sample =
        sink.try_pull_sample(gst::ClockTime::from_seconds(5)).context("a janela não forneceu imagem")?;
    let i = gst_video::VideoInfo::from_caps(sample.caps().context("caps")?)?;
    Ok((i.width(), i.height()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lag_is_measured_from_the_normal_delay() {
        const MS: i64 = 1_000_000;
        let l = Lag::default();
        // Um atraso constante, por maior que seja, é da fonte.
        assert!(!l.late(0, 900 * MS, 16 * MS) && !l.late(16 * MS, 916 * MS, 16 * MS));
        assert!(!l.busy(916 * MS));
        assert!(!l.late(32 * MS, 1032 * MS, 16 * MS), "100 ms a mais ainda serve");
        assert!(l.busy(1032 * MS) && !l.busy(3100 * MS));
        assert!(l.late(48 * MS, 1500 * MS, 16 * MS));
        assert!(!l.late(1600 * MS, 2500 * MS, 16 * MS), "em dia de novo");
    }

    #[test]
    fn sizes_never_upscale_and_keep_aspect() {
        let hd = Some((1920, 1080));
        assert_eq!(output_size((2560, 1440), None, Fit::Pad), (2560, 1440));
        assert_eq!(output_size((2560, 1440), hd, Fit::Pad), (1920, 1080));
        assert_eq!(output_size((1280, 720), hd, Fit::Pad), (1280, 720));
        assert_eq!(output_size((3440, 1440), hd, Fit::Pad), (1920, 804));
        assert_eq!(output_size((1080, 1920), hd, Fit::Pad), (1920, 1080), "vertical ganha barras");
        assert_eq!(output_size((1367, 769), None, Fit::Pad), (1366, 768));
        assert_eq!(output_size((3440, 1440), hd, Fit::Crop), (1920, 1080));
        assert_eq!(
            crop_to_aspect((3440, 1440), (1920, 1080)),
            Rect { x: 440, y: 0, width: 2560, height: 1440 }
        );
    }
}
