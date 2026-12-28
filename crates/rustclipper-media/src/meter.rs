//! Ganho e medição de cada canal de áudio, no próprio fluxo de amostras.
//!
//! O nível é lido depois do ganho e antes da mistura. A thread de áudio só
//! grava em variáveis atômicas: nunca espera quem está desenhando.

use anyhow::{Context, Result};
use gst::prelude::*;
use parking_lot::Mutex;
use rustclipper_core::level::{Block, dbfs, ramp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::Relaxed};

/// Canal da mistura final.
pub const MASTER: &str = "master";
/// Sem amostras por este tempo, o canal conta como silêncio.
const STALE_NS: i64 = 400_000_000;
/// Janela do valor RMS, em quadros de áudio.
const WINDOW: u32 = 2_400;

/// Medida de um canal, em dBFS, por lado do estéreo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelMeter {
    /// `system`, `mic`, `app:Nome` ou `master`.
    pub channel: String,
    pub peak: [f32; 2],
    pub rms: [f32; 2],
    pub gain: f32,
    pub muted: bool,
    /// O sinal chegou a 0 dBFS desde a última leitura.
    pub clipped: bool,
    pub connected: bool,
}

/// Controles e medidas de uma fonte. Sobrevive à religação do dispositivo.
#[derive(Debug, Default)]
pub struct Strip {
    gain: AtomicU32,
    muted: AtomicBool,
    pub(crate) connected: AtomicBool,
    peak: [AtomicU32; 2],
    rms: [AtomicU32; 2],
    clipped: AtomicBool,
    seen: AtomicI64,
}

impl Strip {
    pub fn new(gain: f64, muted: bool) -> Arc<Self> {
        let s = Self::default();
        s.set(gain, muted);
        Arc::new(s)
    }

    pub fn set(&self, gain: f64, muted: bool) {
        let gain = if gain.is_finite() { gain.max(0.0) as f32 } else { 1.0 };
        self.gain.store(gain.to_bits(), Relaxed);
        self.muted.store(muted, Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Relaxed);
    }

    fn target(&self) -> f32 {
        if self.muted.load(Relaxed) { 0.0 } else { f32::from_bits(self.gain.load(Relaxed)) }
    }

    fn measured(&self, side: usize, b: &Block) {
        // Valores positivos mantêm a ordem quando comparados como bits.
        self.peak[side].fetch_max(b.peak.to_bits(), Relaxed);
        if b.clipped() {
            self.clipped.store(true, Relaxed);
        }
    }

    /// Lê e reinicia o pico: nenhum estouro entre duas leituras se perde.
    fn take(&self, now: i64) -> ([f32; 2], [f32; 2], bool) {
        let fresh = now - self.seen.load(Relaxed) < STALE_NS;
        let side = |i: usize| {
            let peak = f32::from_bits(self.peak[i].swap(0, Relaxed));
            let rms = f32::from_bits(self.rms[i].load(Relaxed));
            if fresh { (peak, rms) } else { (0.0, 0.0) }
        };
        let (l, r) = (side(0), side(1));
        ([l.0, r.0], [l.1, r.1], self.clipped.swap(false, Relaxed) && fresh)
    }
}

/// Estado que só a thread do áudio usa.
struct Local {
    gain: f32,
    window: [Block; 2],
}

/// Aplica o ganho em amostras F32LE intercaladas de dois canais e mede.
fn process(data: &mut [u8], s: &Strip, local: &mut Local) {
    let (from, to) = (local.gain, s.target());
    let frames = data.len() / 8;
    let mut now = [Block::default(); 2];
    for (i, frame) in data.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let g = if from == to { to } else { ramp(from, to, i, frames) };
        for (side, bytes) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = f32::from_le_bytes(*bytes);
            // Uma amostra inválida viraria um estalo no arquivo.
            let v = if v.is_finite() { v * g } else { 0.0 };
            *bytes = v.to_le_bytes();
            now[side].add(v);
        }
    }
    local.gain = to;
    publish(s, local, now);
}

fn measure(data: &[u8], s: &Strip, local: &mut Local) {
    let mut now = [Block::default(); 2];
    for frame in data.as_chunks::<8>().0 {
        for (side, b) in frame.as_chunks::<4>().0.iter().enumerate() {
            now[side].add(f32::from_le_bytes(*b));
        }
    }
    publish(s, local, now);
}

fn publish(s: &Strip, local: &mut Local, now: [Block; 2]) {
    for (side, b) in now.iter().enumerate() {
        s.measured(side, b);
        let w = &mut local.window[side];
        w.squares += b.squares;
        w.count += b.count;
        if w.count >= WINDOW {
            s.rms[side].store(w.rms().to_bits(), Relaxed);
            *w = Block::default();
        }
    }
    s.seen.store(crate::clock_now(), Relaxed);
}

/// Instala ganho e medição na saída de um elemento que entrega F32LE estéreo.
pub(crate) fn install(pad: &gst::Pad, strip: Arc<Strip>) -> Result<()> {
    // Começa do silêncio: a entrada de uma fonte também não estala.
    let local = Mutex::new(Local { gain: 0.0, window: Default::default() });
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(b) = info.buffer_mut()
            && let Ok(mut m) = b.make_mut().map_writable()
        {
            process(&mut m, &strip, &mut local.lock());
        }
        gst::PadProbeReturn::Ok
    })
    .context("medidor")?;
    Ok(())
}

/// Só mede, sem tocar no som. Usado na mistura final.
pub(crate) fn observe(pad: &gst::Pad, strip: Arc<Strip>) -> Result<()> {
    let local = Mutex::new(Local { gain: 1.0, window: Default::default() });
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(m) = info.buffer().and_then(|b| b.map_readable().ok()) {
            measure(&m, &strip, &mut local.lock());
        }
        gst::PadProbeReturn::Ok
    })
    .context("medidor")?;
    Ok(())
}

/// Todos os canais de uma captura. A chave é única por fonte; vários fluxos do
/// mesmo aplicativo dividem o canal.
#[derive(Clone, Default)]
pub struct Meters(Arc<Mutex<Strips>>);

/// Canal e medidor de cada elemento de áudio, pelo nome do elemento.
type Strips = BTreeMap<String, (String, Arc<Strip>)>;

impl Meters {
    pub(crate) fn insert(&self, key: &str, channel: &str, strip: Arc<Strip>) {
        self.0.lock().insert(key.into(), (channel.into(), strip));
    }

    /// Aplica ganho e silêncio a todas as fontes, conforme o canal.
    pub fn apply(&self, mix: impl Fn(&str) -> (f64, bool)) {
        for (channel, strip) in self.0.lock().values().filter(|(c, _)| c != MASTER) {
            let (gain, muted) = mix(channel);
            strip.set(gain, muted);
        }
    }

    pub fn set_muted(&self, channel: &str, muted: bool) {
        self.0.lock().values().filter(|(c, _)| c == channel).for_each(|(_, s)| s.set_muted(muted));
    }

    pub fn set_volume(&self, channel: &str, gain: f64) {
        for (_, s) in self.0.lock().values().filter(|(c, _)| c == channel) {
            s.set(gain, s.muted.load(Relaxed));
        }
    }

    /// Medidas desde a última leitura.
    pub fn read(&self) -> Vec<ChannelMeter> {
        let now = crate::clock_now();
        let mut out: Vec<(ChannelMeter, [f32; 2])> = vec![];
        for (channel, s) in self.0.lock().values() {
            let (peak, rms, clipped) = s.take(now);
            let connected = s.connected.load(Relaxed);
            match out.iter_mut().find(|(m, _)| m.channel == *channel) {
                Some((m, power)) => {
                    for i in 0..2 {
                        m.peak[i] = m.peak[i].max(dbfs(peak[i]));
                        power[i] += rms[i] * rms[i];
                        m.rms[i] = dbfs(power[i].sqrt());
                    }
                    m.clipped |= clipped;
                    m.connected |= connected;
                }
                None => out.push((
                    ChannelMeter {
                        channel: channel.clone(),
                        peak: peak.map(dbfs),
                        rms: rms.map(dbfs),
                        gain: f32::from_bits(s.gain.load(Relaxed)),
                        muted: s.muted.load(Relaxed),
                        clipped,
                        connected,
                    },
                    rms.map(|v| v * v),
                )),
            }
        }
        out.into_iter().map(|(m, _)| m).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(frames: usize, v: f32) -> Vec<u8> {
        (0..frames * 2).flat_map(|_| v.to_le_bytes()).collect()
    }
    fn at(data: &[u8], i: usize) -> f32 {
        f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap())
    }
    fn local() -> Local {
        Local { gain: 1.0, window: Default::default() }
    }

    #[test]
    fn gain_is_applied_without_steps_and_measured_after() {
        crate::init().unwrap();
        let s = Strip::new(0.5, false);
        let mut l = local();
        let mut d = bytes(480, 0.8);
        process(&mut d, &s, &mut l);
        let steps: Vec<f32> = (0..479).map(|i| (at(&d, i * 2) - at(&d, i * 2 + 2)).abs()).collect();
        assert!(steps.iter().all(|s| *s < 0.001), "sem degraus");
        assert!((at(&d, 959) - 0.4).abs() < 1e-6);
        s.take(crate::clock_now());
        for _ in 0..12 {
            process(&mut bytes(480, 0.8), &s, &mut l);
        }
        let (peak, rms, clipped) = s.take(crate::clock_now());
        assert!((peak[0] - 0.4).abs() < 1e-6 && (rms[1] - 0.4).abs() < 0.01, "{peak:?} {rms:?}");
        assert!(!clipped);
    }

    #[test]
    fn muting_keeps_the_gain() {
        crate::init().unwrap();
        let m = Meters::default();
        m.insert("mic", "mic", Strip::new(1.7, false));
        m.set_muted("mic", true);
        let r = &m.read()[0];
        assert!(r.muted && (r.gain - 1.7).abs() < 1e-6);
        let s = m.0.lock()["mic"].1.clone();
        assert_eq!(s.target(), 0.0);
        m.set_muted("mic", false);
        assert!((s.target() - 1.7).abs() < 1e-6);
    }

    #[test]
    fn clipping_between_reads_is_not_lost_and_bad_samples_are_removed() {
        crate::init().unwrap();
        let s = Strip::new(4.0, false);
        let mut l = Local { gain: 4.0, ..local() };
        process(&mut bytes(48, 0.5), &s, &mut l);
        process(&mut bytes(48, 0.01), &s, &mut l);
        assert!(s.take(crate::clock_now()).2);
        assert!(!s.take(crate::clock_now()).2, "a leitura reinicia o aviso");
        let mut d = bytes(48, f32::NAN);
        process(&mut d, &s, &mut l);
        assert!((0..96).all(|i| at(&d, i) == 0.0));
    }

    #[test]
    fn streams_of_one_app_share_a_channel() {
        crate::init().unwrap();
        let m = Meters::default();
        for (key, level) in [("app0", 0.3), ("app1", 0.4)] {
            let s = Strip::new(1.0, false);
            process(&mut bytes(4800, level), &s, &mut local());
            m.insert(key, "app:Jogo", s);
        }
        let r = m.read();
        assert_eq!(r.len(), 1);
        assert!((r[0].rms[0] - dbfs(0.5)).abs() < 0.05, "as potências somam: {:?}", r[0]);
        assert!(m.read()[0].peak[0] < -90.0);
    }
}
