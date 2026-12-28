//! Capturas de tela e gravação de frames como imagem.

use crate::capture::{Input, Source};
use crate::frames::Frame;
use crate::gstutil::{Owned, bus_error, child, describe_error, launch};
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use rustclipper_core::settings::{ImageFormat, Rect};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

fn encoder(format: ImageFormat, quality: u32) -> String {
    match format {
        ImageFormat::Png => "pngenc snapshot=true".into(),
        ImageFormat::Jpeg => format!("jpegenc quality={quality}"),
        ImageFormat::Webp => format!("webpenc quality={quality}"),
    }
}

fn wait(p: &gst::Pipeline) -> Result<()> {
    if p.set_state(gst::State::Playing).is_err() {
        bail!("{}", bus_error(p).unwrap_or_else(|| "captura recusada".into()));
    }
    let types = [gst::MessageType::Eos, gst::MessageType::Error];
    let msg = p
        .bus()
        .context("bus")?
        .timed_pop_filtered(gst::ClockTime::from_seconds(10), &types)
        .context("a captura de tela não respondeu")?;
    match msg.view() {
        gst::MessageView::Error(e) => bail!("{}", describe_error(e)),
        _ => Ok(()),
    }
}

const RGBA: &str =
    "videoconvert ! video/x-raw,format=RGBA ! appsink name=out sync=false max-buffers=1 drop=true";

/// Espera um frame em `out`, depois de `skip` outros, informando o erro do
/// pipeline se houver. `blank` é quantos frames totalmente pretos podem ser
/// trocados pelo seguinte.
fn pull(p: &gst::Pipeline, wait: Duration, mut skip: u32, mut blank: u32) -> Result<Frame> {
    let sink: gst_app::AppSink = child(p, "out")?;
    let limit = Instant::now() + wait;
    loop {
        if let Some(s) = sink.try_pull_sample(gst::ClockTime::from_mseconds(50)) {
            if skip == 0 {
                let mut f = Frame::from_sample(&s)?;
                if blank > 0 && is_black(&f.rgba) {
                    blank -= 1;
                    continue;
                }
                opaque(&mut f.rgba);
                return Ok(f);
            }
            skip -= 1;
        }
        if let Some(e) = bus_error(p) {
            bail!("{e}");
        }
        if Instant::now() > limit {
            bail!("a fonte não forneceu imagem");
        }
    }
}

fn is_black(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3])
}

/// A tela não tem transparência, mas as fontes deixam lixo no quarto byte, que
/// a conversão copia: uma área preta do X11 sairia transparente.
fn opaque(rgba: &mut [u8]) {
    rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
}

/// Tenta cada caminho até um deles entregar um frame.
fn first_of(chains: Vec<String>, shoot: impl Fn(&str) -> Result<Frame>) -> Result<Frame> {
    let mut error = None;
    for c in chains {
        match shoot(&c) {
            Ok(f) => return Ok(f),
            Err(e) => error = Some(e),
        }
    }
    Err(error.unwrap_or_else(|| anyhow::anyhow!("nenhum caminho para a imagem")))
}

/// Um único frame de uma fonte que não está sendo capturada, na resolução
/// original e sem passar por um codificador de vídeo. `skip` descarta os
/// primeiros.
pub fn still(input: &Input, crop: Option<Rect>, cursor: bool, skip: u32) -> Result<Frame> {
    let frame = match input {
        Input::Single(s) => single(s, cursor, skip)?,
        // Cada tela é lida sozinha: um compositor de vídeo começaria com
        // quadros pretos enquanto as fontes não chegam.
        Input::Combined { items, width, height } => {
            let mut all = Frame::black(*width, *height);
            for i in items {
                all.paste(&single(&i.source, cursor, skip)?, i.x, i.y);
            }
            all
        }
    };
    match crop {
        Some(c) => frame.crop(c).context("a área fica fora da imagem"),
        None => Ok(frame),
    }
}

fn single(source: &Source, cursor: bool, skip: u32) -> Result<Frame> {
    let chains = if source.is_windows() {
        vec!["d3d11download ! ".to_string()]
    } else if source.is_pipewire() {
        vec![
            "video/x-raw ! ".into(),
            "video/x-raw(memory:DMABuf) ! glupload ! glcolorconvert ! gldownload ! ".into(),
        ]
    } else {
        vec![String::new()]
    };
    first_of(chains, |c| {
        let p = Owned(launch(&format!("{} ! {c}{RGBA}", source.element("src", cursor, None)))?);
        source.apply(&child(&*p, "src")?)?;
        if p.set_state(gst::State::Playing).is_err() {
            bail!("{}", bus_error(&p).unwrap_or_else(|| "captura recusada".into()));
        }
        // A duplicação de tela do Windows pode começar com um frame vazio. Uma
        // tela que está mesmo preta sai preta depois destes.
        let blank = if source.is_windows() { 10 } else { 0 };
        pull(&p, Duration::from_secs(4), skip, blank)
    })
}

/// De onde uma captura em andamento fornece uma imagem na resolução original.
#[derive(Clone)]
pub struct ShotPoint {
    pad: gst::glib::WeakRef<gst::Pad>,
    pipeline: gst::glib::WeakRef<gst::Pipeline>,
    crop: Option<Rect>,
}

impl ShotPoint {
    pub(crate) fn new(p: &gst::Pipeline, crop: Option<Rect>) -> Result<Self> {
        // Logo depois da fonte, antes de reduzir ou converter para o vídeo.
        let pad = child::<gst::Element>(p, "vq")?.static_pad("src").context("saída da fonte")?;
        Ok(Self { pad: pad.downgrade(), pipeline: p.downgrade(), crop })
    }

    /// Próximo frame da captura. Só uma referência é copiada na thread dela; a
    /// conversão acontece em outro pipeline e nunca segura a gravação. `skip`
    /// descarta os primeiros.
    pub fn frame(&self, skip: u32) -> Result<Frame> {
        let pad = self.pad.upgrade().context("a captura terminou")?;
        let main = self.pipeline.upgrade().context("a captura terminou")?;
        let (tx, rx) = crossbeam_channel::bounded(1);
        let left = AtomicU32::new(skip);
        let probe = pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
            let n = left.load(Relaxed);
            if n > 0 {
                left.store(n - 1, Relaxed);
                return gst::PadProbeReturn::Ok;
            }
            if let (Some(b), Some(caps)) = (info.buffer(), pad.current_caps()) {
                let _ = tx.try_send((b.copy(), caps));
            }
            gst::PadProbeReturn::Remove
        });
        let got = rx.recv_timeout(Duration::from_secs(2));
        if got.is_err()
            && let Some(p) = probe
        {
            pad.remove_probe(p);
        }
        let (buffer, caps) = got.ok().context("a captura não forneceu imagem")?;
        let has = |name: &str| caps.features(0).is_some_and(|f| f.contains(name));
        let chains = if has("memory:D3D11Memory") {
            vec!["d3d11download ! ".to_string()]
        } else if has("memory:DMABuf") {
            vec!["glupload ! glcolorconvert ! gldownload ! ".into(), "vapostproc ! video/x-raw ! ".into()]
        } else {
            vec![String::new()]
        };
        let f = first_of(chains, |c| {
            let p = Owned(launch(&format!("appsrc name=in format=time ! {c}{RGBA}"))?);
            for c in main.contexts() {
                p.set_context(&c);
            }
            let src: gst_app::AppSrc = child(&*p, "in")?;
            src.set_caps(Some(&caps));
            p.set_state(gst::State::Playing)?;
            let mut b = buffer.copy();
            b.make_mut().set_pts(gst::ClockTime::ZERO);
            b.make_mut().set_dts(None);
            src.push_buffer(b)?;
            pull(&p, Duration::from_secs(2), 0, 0)
        })?;
        match self.crop {
            Some(c) => f.crop(c).context("a área fica fora da imagem"),
            None => Ok(f),
        }
    }
}

/// Grava um frame RGBA já em memória.
pub fn save_frame(frame: &Frame, format: ImageFormat, quality: u32, out: &Path) -> Result<()> {
    let p = Owned(launch(&format!(
        "appsrc name=in format=time ! videoconvert ! {} ! filesink name=out",
        encoder(format, quality)
    ))?);
    child::<gst::Element>(&*p, "out")?.set_property("location", out);
    let src: gst_app::AppSrc = child(&*p, "in")?;
    let info = gst_video::VideoInfo::builder(gst_video::VideoFormat::Rgba, frame.width, frame.height)
        .fps(gst::Fraction::new(1, 1))
        .build()?;
    src.set_caps(Some(&info.to_caps()?));
    p.set_state(gst::State::Playing)?;
    let mut buf = gst::Buffer::from_slice(frame.rgba.clone());
    buf.make_mut().set_pts(gst::ClockTime::ZERO);
    let _ = src.push_buffer(buf);
    let _ = src.end_of_stream();
    wait(&p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_keeps_the_source_size_and_respects_the_crop() {
        crate::init().unwrap();
        let src = Input::Single(Source::Synthetic { width: 322, height: 182 });
        let f = still(&src, None, false, 0).unwrap();
        assert_eq!((f.width, f.height, f.rgba.len()), (322, 182, 322 * 182 * 4));
        let r = Rect { x: 10, y: 20, width: 33, height: 17 };
        assert_eq!(still(&src, Some(r), false, 2).unwrap().width, 33);
        assert!(still(&src, Some(Rect { x: 400, ..r }), false, 0).is_err());
    }

    #[test]
    fn black_areas_are_not_transparent() {
        let mut p = vec![0, 0, 0, 0, 9, 8, 7, 3];
        opaque(&mut p);
        assert_eq!(p, [0, 0, 0, 255, 9, 8, 7, 255]);
        assert!(!is_black(&p) && is_black(&p[..4]));
    }
}
