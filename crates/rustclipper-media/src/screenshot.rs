//! Capturas de tela e gravação de frames como imagem.

use crate::capture::Source;
use crate::frames::Frame;
use crate::gstutil::{Owned, child, describe_error, launch, try_set};
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use rustclipper_core::settings::ImageFormat;
use std::path::Path;

fn encoder(format: ImageFormat, quality: u32) -> String {
    match format {
        ImageFormat::Png => "pngenc snapshot=true".into(),
        ImageFormat::Jpeg => format!("jpegenc quality={quality}"),
        ImageFormat::Webp => format!("webpenc quality={quality}"),
    }
}

fn wait(p: &gst::Pipeline) -> Result<()> {
    if p.set_state(gst::State::Playing).is_err() {
        bail!("{}", crate::gstutil::bus_error(p).unwrap_or_else(|| "captura recusada".into()));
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

/// Captura um único frame da fonte, sem passar pelo codificador de vídeo.
pub fn capture(source: &Source, cursor: bool, format: ImageFormat, quality: u32, out: &Path) -> Result<()> {
    let download = if cfg!(windows) { "d3d11download ! " } else { "" };
    let p = Owned(launch(&format!(
        "{} ! {download}videoconvert ! {} ! filesink name=out",
        source.element("src", cursor, None),
        encoder(format, quality)
    ))?);
    source.apply(&child(&*p, "src")?)?;
    try_set(&child(&*p, "src")?, "num-buffers", "1");
    child::<gst::Element>(&*p, "out")?.set_property("location", out);
    wait(&p)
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
