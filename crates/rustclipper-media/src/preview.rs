//! Prévia da captura. Entrega só o frame mais recente, já reduzido, e nunca
//! segura quem grava: o que a interface não consegue mostrar é descartado.
//!
//! Há três origens, conforme a situação:
//! - `Tap`: durante uma captura, copia referências dos frames que entram no
//!   codificador. Não toca no pipeline principal nem cria outra captura.
//! - `Decoder`: reserva da anterior, decodifica os pacotes prontos.
//! - `Live`: sem captura ativa, lê a fonte escolhida em baixa taxa, sem
//!   codificar nada.

use crate::audio::{AudioPlan, Sources};
use crate::capture::{CaptureEvent, Input, Lag, cropper, describe_input, probe_size, spawn_bus};
use crate::gstutil::{self, Owned, child, even, launch};
use crate::meter::Meters;
use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, unbounded};
use gst::prelude::*;
use gst_video::prelude::*;
use parking_lot::{Condvar, Mutex};
use rustclipper_core::packet::{StreamEvent, TrackKind};
use rustclipper_core::settings::Rect;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// O que a interface precisa: área máxima em pixels e quadros por segundo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Want {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Want {
    /// Limites seguros, qualquer que seja o pedido.
    pub fn clamped(self) -> Self {
        Self {
            width: self.width.clamp(64, 1920),
            height: self.height.clamp(64, 1920),
            fps: self.fps.clamp(1, 60),
        }
    }

    /// Dimensões que cabem no pedido, sem ampliar nem distorcer.
    pub fn fit(self, (w, h): (u32, u32)) -> (u32, u32) {
        let (w, h) = (w.max(2) as f64, h.max(2) as f64);
        let k = (self.width as f64 / w).min(self.height as f64 / h).min(1.0);
        (even((w * k).round() as u32).max(16), even((h * k).round() as u32).max(16))
    }

    fn interval(self) -> i64 {
        1_000_000_000 / self.fps.max(1) as i64
    }
}

/// Imagem I420, faixa limitada, BT.709, sem folgas entre as linhas.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub seq: u64,
    pub data: Vec<u8>,
}

/// Guarda só a imagem mais recente.
#[derive(Default)]
pub struct Slot {
    latest: Mutex<Option<Arc<Picture>>>,
    arrived: Condvar,
}

impl Slot {
    fn put(&self, width: u32, height: u32, data: Vec<u8>) {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = SEQ.fetch_add(1, Relaxed);
        *self.latest.lock() = Some(Arc::new(Picture { width, height, seq, data }));
        self.arrived.notify_all();
    }

    pub fn clear(&self) {
        *self.latest.lock() = None;
    }

    /// Imagem diferente de `seen`, esperando no máximo `wait`.
    pub fn newer(&self, seen: u64, wait: Duration) -> Option<Arc<Picture>> {
        let until = Instant::now() + wait;
        let mut g = self.latest.lock();
        loop {
            if let Some(p) = g.as_ref().filter(|p| p.seq != seen) {
                return Some(p.clone());
            }
            if self.arrived.wait_until(&mut g, until).timed_out() {
                return None;
            }
        }
    }
}

/// Copia os três planos de um sample I420.
fn pack(s: &gst::Sample) -> Result<(u32, u32, Vec<u8>)> {
    let info = gst_video::VideoInfo::from_caps(s.caps().context("sem caps")?)?;
    let f = gst_video::VideoFrameRef::from_buffer_ref_readable(s.buffer().context("sem buffer")?, &info)?;
    let (w, h) = (info.width() as usize, info.height() as usize);
    let mut out = Vec::with_capacity(w * h + 2 * w.div_ceil(2) * h.div_ceil(2));
    for plane in 0..3 {
        let (pw, ph) = if plane == 0 { (w, h) } else { (w.div_ceil(2), h.div_ceil(2)) };
        let stride = f.plane_stride()[plane] as usize;
        for row in f.plane_data(plane as u32)?.chunks(stride).take(ph) {
            out.extend_from_slice(row.get(..pw).context("linha incompleta")?);
        }
    }
    Ok((w as u32, h as u32, out))
}

const FINAL: &str = "video/x-raw,format=I420,colorimetry=bt709,pixel-aspect-ratio=1/1";
const SINK: &str = "appsink name=out sync=false max-buffers=1 drop=true";

/// Liga a saída do pipeline ao `slot`; devolve um aviso de que algo chegou.
fn deliver(p: &gst::Pipeline, slot: &Arc<Slot>) -> Result<Arc<AtomicBool>> {
    let (slot, alive) = (slot.clone(), Arc::new(AtomicBool::new(false)));
    let flag = alive.clone();
    child::<gst_app::AppSink>(p, "out")?.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |s| {
                let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                match pack(&s) {
                    Ok((w, h, data)) => {
                        slot.put(w, h, data);
                        flag.store(true, Relaxed);
                    }
                    Err(e) => tracing::debug!("prévia: {e:#}"),
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    Ok(alive)
}

/// De onde a prévia tira os frames de uma captura em andamento.
#[derive(Clone)]
pub struct TapPoint {
    pad: gst::glib::WeakRef<gst::Pad>,
    pipeline: gst::glib::WeakRef<gst::Pipeline>,
    size: (u32, u32),
    /// Elemento de escala da mesma placa do codificador, no VA-API.
    va: String,
    lag: Arc<Lag>,
    /// Muda a cada captura iniciada.
    pub id: u64,
}

impl TapPoint {
    pub(crate) fn new(
        p: &gst::Pipeline,
        enc: &gst::Element,
        size: (u32, u32),
        va: String,
        lag: Arc<Lag>,
    ) -> Result<Self> {
        static ID: AtomicU64 = AtomicU64::new(1);
        let pad = enc.static_pad("sink").context("entrada do codificador")?;
        Ok(Self {
            pad: pad.downgrade(),
            pipeline: p.downgrade(),
            size,
            va,
            lag,
            id: ID.fetch_add(1, Relaxed),
        })
    }
}

/// Redução feita na memória em que os frames já estão.
fn scaler(caps: &gst::Caps, va: &str, (w, h): (u32, u32)) -> String {
    let has = |name: &str| caps.features(0).is_some_and(|f| f.contains(name));
    let size = format!("width={w},height={h}");
    if has("memory:D3D11Memory") {
        format!(
            "d3d11convert ! video/x-raw(memory:D3D11Memory),format=NV12,{size} ! d3d11download ! videoconvert"
        )
    } else if has("memory:VAMemory") {
        format!("{va} ! video/x-raw,format=NV12,{size} ! videoconvert")
    } else if has("memory:CUDAMemory") {
        format!("cudaconvertscale ! video/x-raw(memory:CUDAMemory),{size} ! cudadownload ! videoconvert")
    } else if has("memory:GLMemory") {
        format!("glcolorscale ! video/x-raw(memory:GLMemory),{size} ! gldownload ! videoconvert")
    } else {
        "videoconvertscale".into()
    }
}

/// Intervalo da prévia enquanto o codificador não dá conta.
const BUSY: i64 = 500_000_000;

/// Prévia ligada a uma captura em andamento.
pub struct Tap {
    pipeline: Owned,
    pad: gst::Pad,
    probe: Option<gst::PadProbeId>,
    alive: Arc<AtomicBool>,
    started: Instant,
}

impl Tap {
    pub fn attach(point: &TapPoint, want: Want, slot: &Arc<Slot>) -> Result<Self> {
        let pad = point.pad.upgrade().context("a captura terminou")?;
        let main = point.pipeline.upgrade().context("a captura terminou")?;
        let caps = pad.current_caps().context("a captura ainda não tem formato")?;
        let (w, h) = want.fit(point.size);
        let p = Owned(launch(&format!(
            "appsrc name=in format=time is-live=true do-timestamp=true max-buffers=1 max-bytes=0 \
             leaky-type=downstream ! {} ! {FINAL},width={w},height={h} ! {SINK}",
            scaler(&caps, &point.va, (w, h))
        ))?);
        // Mesma placa e mesmo contexto gráfico da captura: as texturas dela só
        // existem ali.
        for c in main.contexts() {
            p.set_context(&c);
        }
        let src: gst_app::AppSrc = child(&*p, "in")?;
        src.set_caps(Some(&caps));
        let alive = deliver(&p, slot)?;
        p.set_state(gst::State::Playing)?;
        let (last, every) = (AtomicI64::new(0), want.interval() * 9 / 10);
        let lag = point.lag.clone();
        let probe = pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            let now = gstutil::clock_now();
            // Com o codificador no limite, a prévia cede a vez à gravação.
            let every = if lag.busy(now) { every.max(BUSY) } else { every };
            if now - last.load(Relaxed) >= every
                && let Some(b) = info.buffer()
            {
                last.store(now, Relaxed);
                // Só a referência é copiada, e uma fila cheia descarta.
                let mut b = b.copy();
                if let Some(b) = b.get_mut() {
                    b.set_pts(None);
                    b.set_dts(None);
                }
                let _ = src.push_buffer(b);
            }
            gst::PadProbeReturn::Ok
        });
        Ok(Self { pipeline: p, pad, probe, alive, started: Instant::now() })
    }

    /// Motivo para trocar pela reserva, se esta não estiver entregando.
    pub fn failed(&self) -> Option<String> {
        gstutil::bus_error(&self.pipeline).or_else(|| {
            (!self.alive.load(Relaxed) && self.started.elapsed() > Duration::from_secs(3))
                .then(|| "nenhuma imagem recebida".into())
        })
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        if let Some(p) = self.probe.take() {
            self.pad.remove_probe(p);
        }
    }
}

/// Decodifica os mesmos pacotes que vão para o arquivo.
pub struct Decoder {
    pipeline: Owned,
    src: gst_app::AppSrc,
    started: bool,
    base: i64,
}

impl Decoder {
    pub fn new(caps: &str, want: Want, slot: &Arc<Slot>) -> Result<Self> {
        let p = Owned(launch(&format!(
            "appsrc name=in format=time is-live=true max-buffers=120 leaky-type=downstream \
             ! decodebin ! videorate drop-only=true max-rate={} ! videoconvertscale \
             ! {FINAL},width=[16,{}] ! {SINK}",
            want.fps, want.width
        ))?);
        let src: gst_app::AppSrc = child(&*p, "in")?;
        src.set_caps(Some(&gst::Caps::from_str(caps)?));
        deliver(&p, slot)?;
        p.set_state(gst::State::Playing)?;
        Ok(Self { pipeline: p, src, started: false, base: 0 })
    }

    pub fn push(&mut self, ev: &StreamEvent) {
        let StreamEvent::Packet(p) = ev else { return };
        if p.kind != TrackKind::Video || !(self.started || p.keyframe) {
            return;
        }
        if !self.started {
            self.base = p.dts;
            self.started = true;
        }
        let mut b = gst::Buffer::from_slice(p.data.clone());
        if let Some(b) = b.get_mut() {
            b.set_pts(gst::ClockTime::from_nseconds((p.pts - self.base).max(0) as u64));
            b.set_dts(gst::ClockTime::from_nseconds((p.dts - self.base).max(0) as u64));
        }
        let _ = self.src.push_buffer(b);
    }

    pub fn failed(&self) -> Option<String> {
        if self.started { gstutil::bus_error(&self.pipeline) } else { None }
    }
}

/// Imagem da fonte escolhida enquanto nada está sendo capturado.
pub struct Live {
    pipeline: Owned,
}

impl Live {
    pub fn start(
        input: &Input,
        crop: Option<Rect>,
        cursor: bool,
        want: Want,
        slot: &Arc<Slot>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let size = match (input.size(), input) {
            (Some(s), _) => s,
            (None, Input::Single(s)) => probe_size(s)?,
            _ => bail!("fonte sem dimensões"),
        };
        let (w, h) = want.fit(crop.map_or(size, |c| (c.width, c.height)));
        let crop = crop.map(|c| cropper(size, c)).unwrap_or_default();
        let last = format!("{FINAL},width={w},height={h} ! {SINK}");
        let nv12 = format!("format=NV12,width={w},height={h}");
        let chains = if input.is_windows() && crop.is_empty() {
            vec![format!(
                "d3d11convert ! video/x-raw(memory:D3D11Memory),{nv12} ! d3d11download ! videoconvert"
            )]
        } else if input.is_windows() {
            vec![format!("d3d11download ! {crop}videoconvertscale")]
        } else if input.is_pipewire() {
            vec![
                format!("video/x-raw ! {crop}videoconvertscale"),
                format!(
                    "video/x-raw(memory:DMABuf) ! glupload ! glcolorconvert ! gldownload ! {crop}videoconvertscale"
                ),
            ]
        } else {
            vec![format!("{crop}videoconvertscale")]
        };
        let mut error = None;
        for chain in chains {
            match Self::attempt(input, cursor, want.fps, &format!("{chain} ! {last}"), slot, cancel) {
                Ok(p) => return Ok(Self { pipeline: p }),
                Err(e) => error = Some(e),
            }
        }
        Err(error.unwrap_or_else(|| anyhow::anyhow!("nenhum caminho para a prévia")))
    }

    fn attempt(
        input: &Input,
        cursor: bool,
        fps: u32,
        tail: &str,
        slot: &Arc<Slot>,
        cancel: &AtomicBool,
    ) -> Result<Owned> {
        let p = Owned(launch(&format!("{} ! {tail}", describe_input(input, cursor, fps)))?);
        input.apply(&p)?;
        let alive = deliver(&p, slot)?;
        p.set_state(gst::State::Playing)?;
        let limit = Instant::now() + Duration::from_secs(4);
        while !alive.load(Relaxed) {
            if let Some(e) = gstutil::bus_error(&p) {
                bail!("{e}");
            }
            if cancel.load(Relaxed) {
                bail!("cancelado");
            }
            if Instant::now() > limit {
                bail!("a fonte não forneceu imagem");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(p)
    }

    pub fn failed(&self) -> Option<String> {
        gstutil::bus_error(&self.pipeline)
    }
}

/// Fontes de áudio ligadas só para os medidores, sem codificar nem gravar.
pub struct Listener {
    pipeline: Owned,
    sources: Arc<Mutex<Option<Sources>>>,
    pub meters: Meters,
    pub events: Receiver<CaptureEvent>,
    stopping: Arc<AtomicBool>,
    bus: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    pub fn start(plan: AudioPlan) -> Result<Self> {
        let plan = AudioPlan { separate: false, ..plan };
        let p = Owned(launch(&plan.describe_silent())?);
        p.use_clock(Some(&gst::SystemClock::obtain()));
        gstutil::settle(&p, gst::State::Playing, Duration::from_secs(5))?;
        let mut sources = Sources::new(&p, plan)?;
        sources.attach_missing();
        let meters = sources.meters.clone();
        let sources = Arc::new(Mutex::new(Some(sources)));
        let stopping = Arc::new(AtomicBool::new(false));
        let (tx, events) = unbounded();
        let bus = Some(spawn_bus(&p, sources.clone(), stopping.clone(), tx)?);
        Ok(Self { pipeline: p, sources, meters, events, stopping, bus })
    }

    pub fn errors(&self) -> Vec<(String, String)> {
        self.sources.lock().iter().flat_map(|s| s.errors.clone()).collect()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stopping.store(true, Relaxed);
        if let Some(t) = self.bus.take() {
            let _ = t.join();
        }
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Converte I420 (BT.709, faixa limitada) em RGBA opaco.
pub fn to_rgba(p: &Picture, out: &mut Vec<u8>) {
    let (w, h) = (p.width as usize, p.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    out.clear();
    if w == 0 || p.data.len() < w * h + 2 * cw * ch {
        return;
    }
    out.resize(w * h * 4, 255);
    let (luma, chroma) = p.data.split_at(w * h);
    let (us, vs) = chroma.split_at(cw * ch);
    for (y, row) in out.chunks_exact_mut(w * 4).enumerate() {
        let ys = &luma[y * w..][..w];
        let (u, v) = (&us[y / 2 * cw..][..cw], &vs[y / 2 * cw..][..cw]);
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let c = (ys[x] as i32 - 16) * 298;
            let (d, e) = (u[x / 2] as i32 - 128, v[x / 2] as i32 - 128);
            px[0] = ((c + 459 * e + 128) >> 8).clamp(0, 255) as u8;
            px[1] = ((c - 55 * d - 136 * e + 128) >> 8).clamp(0, 255) as u8;
            px[2] = ((c + 541 * d + 128) >> 8).clamp(0, 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_fits_every_shape_without_stretching() {
        let w = Want { width: 1280, height: 720, fps: 30 };
        assert_eq!(w.fit((2560, 1440)), (1280, 720));
        assert_eq!(w.fit((1920, 1200)), (1152, 720));
        assert_eq!(w.fit((3440, 1440)), (1280, 536));
        assert_eq!(w.fit((5120, 1440)), (1280, 360));
        assert_eq!(w.fit((1024, 768)), (960, 720));
        assert_eq!(w.fit((1080, 1920)), (404, 720), "monitor vertical");
        assert_eq!(w.fit((640, 360)), (640, 360), "não amplia");
    }

    #[test]
    fn only_the_newest_picture_is_kept() {
        let s = Slot::default();
        assert!(s.newer(0, Duration::from_millis(5)).is_none());
        s.put(2, 2, vec![1; 6]);
        s.put(2, 2, vec![2; 6]);
        let p = s.newer(0, Duration::ZERO).unwrap();
        assert_eq!(p.data[0], 2);
        assert!(s.newer(p.seq, Duration::from_millis(5)).is_none(), "não repete a mesma imagem");
    }

    #[test]
    fn colors_are_converted() {
        let mut out = vec![];
        let mut at = |y: u8, u: u8, v: u8| {
            let mut data = vec![y; 4];
            data.extend([u, v]);
            to_rgba(&Picture { width: 2, height: 2, seq: 0, data }, &mut out);
            [out[0], out[1], out[2], out[3]]
        };
        assert_eq!(at(16, 128, 128), [0, 0, 0, 255]);
        assert_eq!(at(235, 128, 128), [255, 255, 255, 255]);
        let red = at(63, 102, 240);
        assert!(red[0] > 250 && red[1] < 5 && red[2] < 5, "{red:?}");
        to_rgba(&Picture { width: 4, height: 4, seq: 0, data: vec![0; 3] }, &mut out);
        assert!(out.is_empty(), "dados incompletos não são lidos");
    }
}
