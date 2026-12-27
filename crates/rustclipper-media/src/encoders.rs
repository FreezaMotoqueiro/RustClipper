//! Catálogo de codificadores e verificação por codificação real.

use crate::gstutil::{self, Owned, child, launch, try_set};
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use rustclipper_core::settings::{AudioCodec, Quality, RateControl, Video, VideoCodec};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Family {
    Va,
    Nvidia,
    NvidiaD3d11,
    Amf,
    Qsv,
    MediaFoundation,
    Software,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Self::Va => "VA-API",
            Self::Nvidia | Self::NvidiaD3d11 => "NVIDIA NVENC",
            Self::Amf => "AMD AMF",
            Self::Qsv => "Intel Quick Sync",
            Self::MediaFoundation => "Media Foundation",
            Self::Software => "CPU",
        }
    }
    pub fn hardware(self) -> bool {
        self != Self::Software
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encoder {
    /// Nome do elemento, também usado nas configurações.
    pub id: String,
    pub codec: VideoCodec,
    pub family: Family,
    pub description: String,
    /// `None` enquanto não testado; depois, o erro ou sucesso do teste real.
    pub error: Option<String>,
    pub tested: bool,
}

impl Encoder {
    pub fn usable(&self) -> bool {
        self.tested && self.error.is_none()
    }
}

/// Reconhece o nome do elemento. Placas adicionais têm nomes derivados, como
/// `varenderD129h264enc`, `nvh264device1enc` ou `amfh264device1enc`.
fn classify(name: &str) -> Option<(Family, VideoCodec)> {
    match name {
        "x264enc" | "openh264enc" => return Some((Family::Software, VideoCodec::H264)),
        "x265enc" => return Some((Family::Software, VideoCodec::Hevc)),
        "svtav1enc" => return Some((Family::Software, VideoCodec::Av1)),
        "vp9enc" => return Some((Family::Software, VideoCodec::Vp9)),
        _ => {}
    }
    let body = name.strip_suffix("enc")?;
    let codecs = [
        ("h264", VideoCodec::H264),
        ("h265", VideoCodec::Hevc),
        ("av1", VideoCodec::Av1),
        ("vp9", VideoCodec::Vp9),
    ];
    let (at, codec) = codecs.iter().find_map(|(tag, c)| Some((body.find(tag)?, *c)))?;
    let (prefix, rest) = body.split_at(at);
    let family = match prefix {
        "va" => Family::Va,
        p if p.starts_with("varenderD") => Family::Va,
        "nv" | "nvcuda" => Family::Nvidia,
        "nvautogpu" | "nvd3d11" if cfg!(windows) => Family::NvidiaD3d11,
        "amf" => Family::Amf,
        "qsv" => Family::Qsv,
        "mf" => Family::MediaFoundation,
        _ => return None,
    };
    // Variantes de baixo consumo ("lp") têm menos recursos de controle.
    (!rest.ends_with("lp")).then_some((family, codec))
}

fn priority(e: &Encoder) -> u32 {
    let family = match e.family {
        Family::NvidiaD3d11 => 0,
        Family::Nvidia => 1,
        Family::Amf => 2,
        Family::Va => 3,
        Family::Qsv => 4,
        Family::MediaFoundation => 5,
        Family::Software => 6,
    };
    family * 10 + (e.id == "openh264enc") as u32
}

/// Codificadores registrados, sem garantia de funcionamento.
pub fn list() -> Vec<Encoder> {
    let mut out: Vec<Encoder> = gst::Registry::get()
        .features(gst::ElementFactory::static_type())
        .into_iter()
        .filter_map(|f| {
            let id = f.name().to_string();
            let (family, codec) = classify(&id)?;
            let factory = f.downcast::<gst::ElementFactory>().ok()?;
            let description = factory.metadata("long-name").unwrap_or(&id).to_string();
            Some(Encoder { id, codec, family, description, error: None, tested: false })
        })
        .collect();
    out.sort_by_key(|e| (priority(e), e.id.clone()));
    out
}

/// Testa cada codificador com uma codificação real curta.
pub fn detect() -> Vec<Encoder> {
    detect_with(|ids, done| {
        for e in list().iter().filter(|e| ids.contains(&e.id)) {
            done(&e.id, probe(e, 640, 360, 30).err().map(|e| format!("{e:#}")));
        }
        Ok(())
    })
}

/// Como [`detect`], mas testa em um processo filho criado por `command`, que
/// deve chamar [`probe_worker`]. Um codificador ou driver que trave ou derrube
/// o processo é marcado como inutilizável, e os outros continuam sendo testados.
pub fn detect_isolated(command: impl Fn(&[String]) -> Command) -> Vec<Encoder> {
    detect_with(|ids, done| {
        let mut child = command(ids).stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let out = child.stdout.take().context("saída do teste")?;
        std::thread::Builder::new().name("probe-reader".into()).spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        })?;
        let mut pending = ids.iter();
        let mut current = pending.next();
        while let Some(id) = current {
            match rx.recv_timeout(PROBE_LIMIT) {
                // Bibliotecas de codecs também podem escrever na saída.
                Ok(line) => {
                    let Some((found, error)) =
                        line.strip_prefix(PROBE_PREFIX).and_then(|l| l.split_once('\t'))
                    else {
                        continue;
                    };
                    if found == id {
                        done(id, (!error.is_empty()).then(|| error.to_string()));
                        current = pending.next();
                    }
                }
                Err(e) => {
                    let _ = child.kill();
                    let status = child.wait()?;
                    let why = match e {
                        RecvTimeoutError::Timeout => format!("sem resposta em {} s", PROBE_LIMIT.as_secs()),
                        RecvTimeoutError::Disconnected => format!("o teste foi interrompido ({status})"),
                    };
                    done(id, Some(why));
                    return Ok(());
                }
            }
        }
        // Os resultados já chegaram; uma falha ao desmontar não importa.
        let _ = child.kill();
        child.wait()?;
        Ok(())
    })
}

/// Lado do processo filho de [`detect_isolated`].
pub fn probe_worker(ids: &[String]) {
    let all = list();
    for id in ids {
        let error = match all.iter().find(|e| &e.id == id) {
            Some(e) => probe(e, 640, 360, 30).err().map(|e| format!("{e:#}")).unwrap_or_default(),
            None => "não existe neste computador".into(),
        };
        println!("{PROBE_PREFIX}{id}\t{}", error.replace(['\n', '\r', '\t'], " "));
    }
}

/// Tempo máximo de um teste. Um driver com defeito pode nunca responder.
const PROBE_LIMIT: Duration = Duration::from_secs(10);
const PROBE_PREFIX: &str = "rustclipper-probe:";

/// Repete `run` com os codificadores ainda sem resultado até todos terem um.
fn detect_with(run: impl Fn(&[String], &mut dyn FnMut(&str, Option<String>)) -> Result<()>) -> Vec<Encoder> {
    let mut list = list();
    loop {
        let ids: Vec<String> = list.iter().filter(|e| !e.tested).map(|e| e.id.clone()).collect();
        if ids.is_empty() {
            return list;
        }
        let r = run(&ids, &mut |id, error| {
            tracing::info!(encoder = id, ok = error.is_none(), ?error, "teste de codificação");
            if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                e.error = error;
                e.tested = true;
            }
        });
        let stuck = list.iter().filter(|e| !e.tested).count() == ids.len();
        if r.is_err() || stuck {
            let why = r.err().map_or_else(|| "sem resultado".into(), |e| format!("{e:#}"));
            tracing::error!("teste de codificadores: {why}");
            for e in list.iter_mut().filter(|e| !e.tested) {
                (e.error, e.tested) = (Some(why.clone()), true);
            }
        }
    }
}

/// Escolhe o codificador: o manual, se funcionar; senão o primeiro da lista.
pub fn choose<'a>(list: &'a [Encoder], video: &Video) -> Result<&'a Encoder> {
    if let Some(id) = &video.encoder {
        match list.iter().find(|e| &e.id == id) {
            Some(e) if e.usable() && e.codec == video.codec => return Ok(e),
            Some(e) => bail!(
                "o codificador {} não pode ser usado: {}",
                e.id,
                e.error.as_deref().unwrap_or("não corresponde ao codec escolhido")
            ),
            None => bail!("o codificador {id} não existe neste computador"),
        }
    }
    match list.iter().find(|e| e.codec == video.codec && e.usable()) {
        Some(e) => Ok(e),
        None => bail!("nenhum codificador {} funcional neste computador", video.codec.label()),
    }
}

/// Converte e envia frames para a memória que o codificador espera, partindo
/// de memória comum.
pub fn upload_chain(e: &Encoder) -> String {
    match e.family {
        Family::Va => {
            format!("videoconvert ! {} ! video/x-raw(memory:VAMemory),format=NV12", va_postproc(&e.id))
        }
        _ => format!("videoconvert ! video/x-raw,format={}", raw_format(e)),
    }
}

pub fn raw_format(e: &Encoder) -> &'static str {
    match e.family {
        Family::Software => "I420",
        _ => "NV12",
    }
}

/// `varenderD129h264enc` precisa do pós-processador da mesma placa.
pub fn va_postproc(encoder: &str) -> String {
    match encoder.strip_prefix("varenderD") {
        Some(rest) => {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            format!("varenderD{digits}postproc")
        }
        None => "vapostproc".into(),
    }
}

/// Analisador e formato de fluxo aceito por todos os contêineres suportados.
pub fn parser(codec: VideoCodec) -> &'static str {
    match codec {
        VideoCodec::H264 => "h264parse config-interval=0 ! video/x-h264,stream-format=avc,alignment=au",
        VideoCodec::Hevc => "h265parse config-interval=0 ! video/x-h265,stream-format=hvc1,alignment=au",
        VideoCodec::Av1 => "av1parse ! video/x-av1,stream-format=obu-stream,alignment=tu",
        VideoCodec::Vp9 => "vp9parse ! video/x-vp9",
    }
}

fn probe(e: &Encoder, w: u32, h: u32, fps: u32) -> Result<()> {
    let p = Owned(launch(&format!(
        "videotestsrc num-buffers=15 ! video/x-raw,width={w},height={h},framerate={fps}/1 ! {} \
         ! {} name=enc ! {} ! appsink name=out sync=false",
        upload_chain(e),
        e.id,
        parser(e.codec)
    ))?);
    let video = Video { codec: e.codec, fps, ..Video::default() };
    configure(&child(&*p, "enc")?, e, &video, w, h);
    let sink: gst_app::AppSink = child(&*p, "out")?;
    if p.set_state(gst::State::Playing).is_err() {
        bail!("{}", gstutil::bus_error(&p).unwrap_or_else(|| "não inicializou".into()));
    }
    let mut frames = 0;
    let mut key = false;
    while let Some(s) = sink.try_pull_sample(gst::ClockTime::from_seconds(5)) {
        if let Some(b) = s.buffer() {
            frames += 1;
            key |= b.size() > 0 && !b.flags().contains(gst::BufferFlags::DELTA_UNIT);
        }
    }
    if let Some(e) = gstutil::bus_error(&p) {
        bail!("{e}");
    }
    if frames < 10 || !key {
        bail!("codificou {frames} de 15 frames");
    }
    Ok(())
}

/// CRF/QP equivalente a cada perfil para codificadores por software.
fn crf(video: &Video) -> u32 {
    match video.quality {
        Quality::Economy => 28,
        Quality::Balanced => 23,
        Quality::High => 20,
        Quality::Ultra => 17,
        Quality::Custom => video.qp,
    }
}

/// Aplica as configurações usando somente propriedades que existem no
/// elemento, com os nomes documentados de cada família.
pub fn configure(el: &gst::Element, e: &Encoder, video: &Video, w: u32, h: u32) {
    let kbps = video.target_kbps(w, h);
    let peak = video.peak_kbps(w, h);
    let gop = ((video.fps as f32 * video.keyframe_secs).round() as u32).max(1);
    let rc = if video.quality == Quality::Custom { video.rate_control } else { RateControl::Vbr };
    let set = |n: &str, v: String| try_set(el, n, &v);
    let q = crf(video).to_string();
    match e.id.as_str() {
        "x264enc" => {
            set("speed-preset", if w * h > 1920 * 1080 { "superfast" } else { "veryfast" }.into());
            set("key-int-max", gop.to_string());
            set("bframes", video.b_frames.to_string());
            set("rc-lookahead", "10".into());
            match rc {
                RateControl::Cbr => {
                    set("pass", "cbr".into());
                    set("bitrate", kbps.to_string());
                }
                RateControl::Vbr => {
                    set("pass", "qual".into());
                    set("quantizer", q);
                    // Com CRF, `bitrate` é apenas o teto do VBV.
                    set("bitrate", peak.to_string());
                }
                RateControl::Cqp => {
                    set("pass", "quant".into());
                    set("quantizer", video.qp.to_string());
                }
            }
        }
        "x265enc" => {
            set("speed-preset", "superfast".into());
            set("key-int-max", gop.to_string());
            set("bitrate", kbps.to_string());
            set("option-string", format!("bframes={}:log-level=error", video.b_frames));
        }
        "openh264enc" => {
            set("bitrate", (kbps as u64 * 1000).min(u32::MAX as u64).to_string());
            set("gop-size", gop.to_string());
            set("complexity", "low".into());
        }
        "svtav1enc" => {
            set("preset", "10".into());
            set("target-bitrate", kbps.to_string());
            set("intra-period-length", (gop.saturating_sub(1)).to_string());
            // Sem quadros de referência futuros: cada pacote tem um frame. O
            // SVT-AV1 só aceita esse modo com bitrate constante (rc=2).
            set("parameters-string", "pred-struct=1:rc=2:tune=1".into());
        }
        "vp9enc" => {
            set("deadline", "1".into());
            set("cpu-used", "8".into());
            set("row-mt", "true".into());
            set("threads", "8".into());
            set("lag-in-frames", "0".into());
            set("target-bitrate", (kbps as u64 * 1000).min(i32::MAX as u64).to_string());
            set("keyframe-max-dist", gop.to_string());
        }
        _ => {
            let _ = set("gop-size", gop.to_string()) || set("key-int-max", gop.to_string());
            let _ = set("b-frames", video.b_frames.to_string()) || set("bframes", video.b_frames.to_string());
            let _ = set("bitrate", kbps.to_string());
            let _ = set("max-bitrate", peak.to_string());
            let mode = match rc {
                RateControl::Cbr => "cbr",
                RateControl::Vbr => "vbr",
                RateControl::Cqp => "cqp",
            };
            let accepted = set("rate-control", mode.into())
                || set("rc-mode", mode.into())
                || (rc == RateControl::Cqp && set("rc-mode", "constqp".into()))
                // Media Foundation: VBR com pico limitado.
                || (rc == RateControl::Vbr && set("rc-mode", "pcvbr".into()));
            if !accepted {
                tracing::warn!(encoder = %e.id, mode, "controle de taxa não suportado");
            }
            if rc == RateControl::Cqp {
                for n in ["qpi", "qpp", "qpb", "qp-i", "qp-p", "qp-b", "qp-const"] {
                    set(n, video.qp.to_string());
                }
            }
        }
    }
}

/// Codificador de áudio disponível para o codec, já com o analisador.
pub fn audio_encoder(codec: AudioCodec, kbps: u32) -> Result<String> {
    let bps = kbps * 1000;
    let found = match codec {
        AudioCodec::Aac => {
            let names = ["fdkaacenc", "avenc_aac", "mfaacenc", "faac", "voaacenc"];
            gstutil::first_available(&names).map(|n| {
                // O Media Foundation aceita só alguns valores de bitrate.
                let bps = if n == "mfaacenc" { bps.clamp(96_000, 192_000) / 32_000 * 32_000 } else { bps };
                format!("{n} bitrate={bps} ! aacparse ! audio/mpeg,mpegversion=4,stream-format=raw")
            })
        }
        AudioCodec::Opus => {
            gstutil::first_available(&["opusenc"]).map(|n| format!("{n} bitrate={bps} ! opusparse"))
        }
        AudioCodec::Flac => gstutil::first_available(&["flacenc"]).map(|n| format!("{n} ! flacparse")),
    };
    match found {
        Some(s) => Ok(s),
        None => bail!("nenhum codificador {} instalado", codec.label()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_vendor_names() {
        assert_eq!(classify("vah264enc"), Some((Family::Va, VideoCodec::H264)));
        assert_eq!(classify("varenderD129h265enc"), Some((Family::Va, VideoCodec::Hevc)));
        assert_eq!(classify("nvav1enc"), Some((Family::Nvidia, VideoCodec::Av1)));
        assert_eq!(classify("nvh264device1enc"), Some((Family::Nvidia, VideoCodec::H264)));
        assert_eq!(classify("amfav1enc"), Some((Family::Amf, VideoCodec::Av1)));
        assert_eq!(classify("vah264lpenc"), None);
        assert_eq!(classify("vah264dec"), None);
        assert_eq!(classify("jpegenc"), None);
        assert_eq!(va_postproc("varenderD129h264enc"), "varenderD129postproc");
        assert_eq!(va_postproc("vah264enc"), "vapostproc");
    }

    #[test]
    fn detection_runs_a_real_encode_and_manual_choice_is_strict() {
        crate::init().unwrap();
        let list = detect();
        let sw = list.iter().find(|e| e.id == "x264enc").expect("x264enc");
        assert!(sw.usable(), "{:?}", sw.error);
        let mut v = Video::default();
        assert!(choose(&list, &v).unwrap().usable());
        v.encoder = Some("naoexisteenc".into());
        assert!(choose(&list, &v).is_err());
        let mut broken = sw.clone();
        broken.error = Some("falha".into());
        v.encoder = Some(broken.id.clone());
        assert!(choose(&[broken], &v).is_err(), "nunca troca em silêncio");
    }

    /// Um codificador que derruba o processo não pode esconder os outros.
    #[cfg(unix)]
    #[test]
    fn crashing_encoder_is_isolated() {
        crate::init().unwrap();
        let ids: Vec<_> = list().into_iter().map(|e| e.id).collect();
        assert!(ids.len() > 1, "{ids:?}");
        let bad = ids[1].clone();
        let found = detect_isolated(|ids| {
            let mut script = String::from("echo ruído;");
            for id in ids {
                if *id == bad {
                    script += "kill -SEGV $$;";
                }
                script += &format!("printf '{PROBE_PREFIX}{id}\\t\\n';");
            }
            let mut c = Command::new("sh");
            c.args(["-c", &script]);
            c
        });
        for e in found {
            assert!(e.tested);
            assert_eq!(e.error.is_some(), e.id == bad, "{e:?}");
        }
    }
}
