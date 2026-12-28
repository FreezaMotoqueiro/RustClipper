//! Fontes de áudio, filtros e mixagem dentro do pipeline de captura.

use crate::gstutil::{child, has, try_set};
use crate::meter::{self, MASTER, Meters, Strip};
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use rustclipper_core::settings::{AudioCodec, MicFilters};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub microphone: bool,
    pub default: bool,
}

/// Dispositivos de saída (para capturar o som do sistema) e microfones.
pub fn devices() -> Vec<Device> {
    // Os provedores do GStreamer são únicos no processo: duas consultas juntas
    // corrompiam a memória e derrubavam a captura.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let monitor = gst::DeviceMonitor::new();
    let caps = gst::Caps::new_empty_simple("audio/x-raw");
    monitor.add_filter(Some("Audio/Source"), Some(&caps));
    if cfg!(windows) {
        monitor.add_filter(Some("Audio/Sink"), Some(&caps));
    }
    if monitor.start().is_err() {
        return vec![];
    }
    let mut out: Vec<Device> = vec![];
    for d in monitor.devices() {
        let Some(p) = d.properties() else { continue };
        let text = |k: &str| p.get::<String>(k).ok();
        let api = text("device.api").unwrap_or_default();
        let (id, is_mic) = if cfg!(windows) {
            if api != "wasapi2" {
                continue;
            }
            let sink = d.device_class().contains("Sink");
            let loopback = p.get::<bool>("wasapi2.device.loopback").unwrap_or(false);
            if loopback {
                continue; // mesma saída já listada como Audio/Sink
            }
            (text("device.id"), !sink)
        } else {
            // Só o provedor do PulseAudio/pipewire-pulse define o nome usado
            // por `pulsesrc`; os demais repetem os mesmos dispositivos.
            let Ok(el) = d.create_element(None) else { continue };
            if el.factory().is_none_or(|f| f.name() != "pulsesrc") {
                continue;
            }
            let id = el.property::<Option<String>>("device");
            let mic = !id.as_deref().unwrap_or("").ends_with(".monitor");
            (id, mic)
        };
        let Some(id) = id.filter(|s| !s.is_empty()) else { continue };
        if out.iter().any(|o| o.id == id) {
            continue;
        }
        out.push(Device {
            id,
            name: d.display_name().to_string(),
            microphone: is_mic,
            default: p.get::<bool>("is-default").unwrap_or(false),
        });
    }
    monitor.stop();
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Som reproduzido pelo sistema (`None` = saída padrão).
    System(Option<String>),
    Microphone(Option<String>),
    /// Um aplicativo: PID no Windows, identificador do nó PipeWire no Linux.
    App(u64),
    #[cfg(any(test, feature = "synthetic-source"))]
    Tone(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SourceSpec {
    /// Chave curta e única: `system`, `mic`, `app0`...
    pub key: String,
    /// Canal do mixer: `system`, `mic` ou `app:Nome`.
    pub channel: String,
    pub title: String,
    pub input: Input,
    pub volume: f64,
    pub muted: bool,
    pub offset_ms: i32,
    pub filters: MicFilters,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioPlan {
    pub sources: Vec<SourceSpec>,
    /// Além da mixagem, uma faixa para cada fonte.
    pub separate: bool,
    pub codec: AudioCodec,
    pub bitrate_kbps: u32,
    pub sample_rate: u32,
}

impl AudioPlan {
    /// Títulos das faixas de saída; a primeira é sempre a mixagem.
    pub fn tracks(&self) -> Vec<String> {
        if self.sources.is_empty() {
            return vec![];
        }
        let mut t = vec!["Mix".to_string()];
        if self.separate && self.sources.len() > 1 {
            t.extend(self.sources.iter().map(|s| s.title.clone()));
        }
        t
    }

    /// Trecho do pipeline com os mixers e codificadores. Cada mixer tem uma
    /// base de silêncio, então as faixas são contínuas mesmo sem som ou se um
    /// dispositivo for desconectado.
    pub fn describe(&self) -> Result<String> {
        let enc = crate::encoders::audio_encoder(self.codec, self.bitrate_kbps)?;
        let caps = raw_caps(self.sample_rate);
        let mut out = String::new();
        for i in 0..self.tracks().len() {
            out += &format!(
                " audiotestsrc is-live=true wave=silence samplesperbuffer=480 ! {caps} ! mix{i}. \
                 audiomixer name=mix{i} latency=40000000 ! {caps} \
                 ! queue max-size-time=1000000000 max-size-buffers=0 max-size-bytes=0 \
                 ! audioconvert ! {enc} ! appsink name=a{i} sync=false"
            );
        }
        Ok(out)
    }

    /// Só a mixagem, sem codificador, para os medidores.
    pub fn describe_silent(&self) -> String {
        let caps = raw_caps(self.sample_rate);
        format!(
            "audiotestsrc is-live=true wave=silence samplesperbuffer=480 ! {caps} ! mix0. \
             audiomixer name=mix0 latency=40000000 ! {caps} ! fakesink sync=false"
        )
    }
}

fn raw_caps(rate: u32) -> String {
    format!("audio/x-raw,format=F32LE,layout=interleaved,rate={rate},channels=2")
}

fn filter_chain(f: &MicFilters, rate: u32) -> String {
    let mut s = String::new();
    if f.noise_suppression && has("webrtcdsp") {
        // A supressão do WebRTC trabalha em 48 kHz, 16 bits.
        s += "audioconvert ! audioresample ! audio/x-raw,format=S16LE,rate=48000 \
              ! webrtcdsp echo-cancel=false noise-suppression-level=high gain-control=false \
              ! audioconvert ! audioresample ! ";
        s += &format!("{} ! ", raw_caps(rate));
    }
    if f.high_pass {
        s += "audiocheblimit mode=high-pass cutoff=80 poles=4 ! ";
    }
    if f.noise_gate {
        s += "audiodynamic mode=expander characteristics=soft-knee threshold=0.02 ratio=4 ! ";
    }
    if f.compressor {
        s += "audiodynamic mode=compressor characteristics=soft-knee threshold=0.25 ratio=0.4 ! ";
    }
    if f.gain_db != 0.0 {
        s += &format!(
            "audioamplify clipping-method=clip amplification={:.4} ! ",
            10f64.powf(f.gain_db / 20.0)
        );
    }
    if f.limiter {
        s += "audiodynamic mode=compressor characteristics=hard-knee threshold=0.9 ratio=0 ! ";
    }
    s
}

fn build_input(input: &Input) -> Result<gst::Element> {
    let make =
        |n: &str| gst::ElementFactory::make(n).build().with_context(|| format!("componente {n} ausente"));
    if cfg!(windows) {
        if let Input::System(d) | Input::Microphone(d) = input {
            let e = make("wasapi2src")?;
            e.set_property("loopback", matches!(input, Input::System(_)));
            if let Some(d) = d {
                e.set_property("device", d);
            }
            return Ok(e);
        }
        if let Input::App(pid) = input {
            let e = make("wasapi2src")?;
            e.set_property("loopback", true);
            if !try_set(&e, "loopback-target-pid", &pid.to_string())
                || !try_set(&e, "loopback-mode", "include-process-tree")
            {
                bail!("a captura por aplicativo exige Windows 11 ou Windows 10 atualizado");
            }
            return Ok(e);
        }
    }
    match input {
        Input::System(d) | Input::Microphone(d) => {
            let e = make("pulsesrc")?;
            let default =
                if matches!(input, Input::System(_)) { "@DEFAULT_MONITOR@" } else { "@DEFAULT_SOURCE@" };
            e.set_property("device", d.as_deref().unwrap_or(default));
            e.set_property("client-name", rustclipper_core::APP_NAME);
            Ok(e)
        }
        Input::App(serial) => {
            let e = make("pipewiresrc")?;
            e.set_property("target-object", serial.to_string());
            e.set_property("do-timestamp", true);
            Ok(e)
        }
        #[cfg(any(test, feature = "synthetic-source"))]
        Input::Tone(hz) => {
            let e = make("audiotestsrc")?;
            e.set_property("is-live", true);
            e.set_property("freq", *hz as f64);
            Ok(e)
        }
    }
}

/// Fontes ligadas ao pipeline. Cada uma vive em seu próprio `Bin` e pode ser
/// removida ou religada sem interromper a gravação.
pub struct Sources {
    pipeline: gst::Pipeline,
    plan: AudioPlan,
    /// Quantas fontes têm faixa própria; as adicionadas depois só entram na
    /// mixagem, porque o arquivo em andamento já tem as faixas definidas.
    own_tracks: usize,
    attached: BTreeMap<String, gst::Bin>,
    strips: BTreeMap<String, Arc<Strip>>,
    pub meters: Meters,
    pub errors: BTreeMap<String, String>,
}

impl Sources {
    pub fn new(pipeline: &gst::Pipeline, plan: AudioPlan) -> Result<Self> {
        let own_tracks = plan.tracks().len().saturating_sub(1);
        let meters = Meters::default();
        let master = Strip::new(1.0, false);
        master.connected.store(true, Relaxed);
        let mix: gst::Element = child(pipeline, "mix0")?;
        meter::observe(&mix.static_pad("src").context("saída da mixagem")?, master.clone())?;
        meters.insert(MASTER, MASTER, master);
        let mut me = Self {
            pipeline: pipeline.clone(),
            plan,
            own_tracks,
            attached: BTreeMap::new(),
            strips: BTreeMap::new(),
            meters,
            errors: BTreeMap::new(),
        };
        for s in me.plan.sources.clone() {
            me.strip(&s);
        }
        Ok(me)
    }

    fn strip(&mut self, s: &SourceSpec) {
        let strip = Strip::new(s.volume, s.muted);
        self.meters.insert(&s.key, &s.channel, strip.clone());
        self.strips.insert(s.key.clone(), strip);
    }

    pub fn contains(&self, key: &str) -> bool {
        self.plan.sources.iter().any(|s| s.key == key)
    }

    pub fn add(&mut self, spec: SourceSpec) {
        self.strip(&spec);
        self.plan.sources.push(spec);
        self.attach_missing();
    }

    /// Liga as fontes ausentes. Falhas ficam em `errors` e não são fatais.
    pub fn attach_missing(&mut self) {
        for (i, s) in self.plan.sources.clone().iter().enumerate() {
            if self.attached.contains_key(&s.key) {
                continue;
            }
            match self.attach(i, s) {
                Ok(bin) => {
                    self.errors.remove(&s.key);
                    self.connected(&s.key, true);
                    self.attached.insert(s.key.clone(), bin);
                }
                Err(e) => {
                    self.errors.insert(s.key.clone(), format!("{e:#}"));
                }
            }
        }
    }

    fn attach(&self, index: usize, s: &SourceSpec) -> Result<gst::Bin> {
        let caps = raw_caps(self.plan.sample_rate);
        let input = build_input(&s.input)?;
        let chain = gst::parse::bin_from_description(
            &format!(
                "queue name=in leaky=downstream max-size-time=500000000 max-size-buffers=0 \
                 max-size-bytes=0 ! audioconvert ! audioresample ! {caps} ! {} identity name=strip \
                 ! {caps} ! tee name=t allow-not-linked=true",
                filter_chain(&s.filters, self.plan.sample_rate)
            ),
            false,
        )?;
        let bin = gst::Bin::with_name(&format!("audio-{}", s.key));
        bin.add(&input)?;
        bin.add(&chain)?;
        let inner = child::<gst::Element>(&chain, "in")?.static_pad("sink").context("pad")?;
        chain.add_pad(&gst::GhostPad::with_target(&inner)?)?;
        input.link(&chain)?;
        let out = child::<gst::Element>(&chain, "strip")?.static_pad("src").context("pad")?;
        meter::install(&out, self.strips.get(&s.key).context("canal")?.clone())?;
        let tee: gst::Element = child(&chain, "t")?;

        let mut mixers = vec![0];
        if index < self.own_tracks {
            mixers.push(index + 1);
        }
        self.pipeline.add(&bin)?;
        let link = || -> Result<()> {
            for m in mixers {
                let out = tee.request_pad_simple("src_%u").context("tee")?;
                let g1 = gst::GhostPad::with_target(&out)?;
                chain.add_pad(&g1)?;
                let g2 = gst::GhostPad::builder_with_target(&g1)?.name(format!("src{m}")).build();
                g2.set_active(true)?;
                bin.add_pad(&g2)?;
                g2.set_offset(s.offset_ms as i64 * 1_000_000);
                let mixer: gst::Element = child(&self.pipeline, &format!("mix{m}"))?;
                let sink = mixer.request_pad_simple("sink_%u").context("mixer")?;
                g2.link(&sink)?;
            }
            Ok(())
        };
        if let Err(e) = link().and_then(|()| Ok(bin.sync_state_with_parent()?)) {
            let cause = crate::gstutil::bus_error(&self.pipeline);
            self.remove(&bin);
            // A falha de um elemento interrompe a mudança de estado do conjunto.
            let _ = self.pipeline.set_state(gst::State::Playing);
            bail!("{}", cause.unwrap_or_else(|| format!("{e:#}")));
        }
        Ok(bin)
    }

    fn remove(&self, bin: &gst::Bin) {
        // Parar primeiro garante que nenhuma thread da fonte esteja nos pads.
        bin.set_locked_state(true);
        let _ = bin.set_state(gst::State::Null);
        for pad in bin.src_pads() {
            if let Some(peer) = pad.peer() {
                let _ = pad.unlink(&peer);
                if let Some(mixer) = peer.parent_element() {
                    mixer.release_request_pad(&peer);
                }
            }
        }
        let _ = self.pipeline.remove(bin);
    }

    /// Se `obj` pertence a uma fonte de áudio, desliga só ela e devolve a chave.
    pub fn detach_failed(&mut self, obj: &gst::Object, error: &str) -> Option<String> {
        let key = self
            .attached
            .iter()
            .find(|(_, b)| obj == b.upcast_ref::<gst::Object>() || obj.has_as_ancestor(*b))
            .map(|(k, _)| k.clone())?;
        if let Some(bin) = self.attached.remove(&key) {
            self.remove(&bin);
        }
        self.connected(&key, false);
        self.errors.insert(key.clone(), error.to_string());
        Some(key)
    }

    fn connected(&self, key: &str, on: bool) {
        if let Some(s) = self.strips.get(key) {
            s.connected.store(on, Relaxed);
        }
    }
}
