//! Vídeos curtos de teste, sem precisar de tela nem de som.

use crate::gstutil::{Owned, child, describe_error, launch};
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use rustclipper_core::settings::Container;
use std::path::Path;

/// Grava `frames` quadros a 30 FPS em H.264 e AAC.
pub fn write(path: &Path, container: Container, frames: u32) -> Result<()> {
    crate::init()?;
    let mux = if container == Container::Mkv { "matroskamux" } else { "mp4mux" };
    let samples = frames * 48_000 / 30 / 1024;
    let p = Owned(launch(&format!(
        "{mux} name=m ! filesink name=out \
         videotestsrc num-buffers={frames} ! video/x-raw,format=I420,width=320,height=180,framerate=30/1 \
         ! x264enc speed-preset=ultrafast key-int-max=15 ! h264parse ! queue ! m. \
         audiotestsrc num-buffers={samples} ! audio/x-raw,rate=48000,channels=2 ! avenc_aac ! queue ! m."
    ))?);
    child::<gst::Element>(&*p, "out")?.set_property("location", path);
    p.set_state(gst::State::Playing)?;
    let types = [gst::MessageType::Eos, gst::MessageType::Error];
    let m = p.bus().context("bus")?.timed_pop_filtered(gst::ClockTime::from_seconds(30), &types);
    match m.context("o vídeo de teste não terminou")?.view() {
        gst::MessageView::Error(e) => bail!("{}", describe_error(e)),
        _ => Ok(()),
    }
}
