//! Extração de frames individuais: miniaturas, linha do tempo e imagens.

use crate::gstutil::{Owned, child, file_uri, launch, settle};
use crate::mux::OPEN_TIMEOUT;
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use gst_video::prelude::*;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub pts: i64,
}

impl Frame {
    pub fn from_sample(s: &gst::Sample) -> Result<Self> {
        let info = gst_video::VideoInfo::from_caps(s.caps().context("sem caps")?)?;
        let buffer = s.buffer().context("sem buffer")?;
        let f = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info)?;
        let (w, h) = (info.width() as usize, info.height() as usize);
        let stride = f.plane_stride()[0] as usize;
        let data = f.plane_data(0)?;
        let mut rgba = Vec::with_capacity(w * h * 4);
        for row in data.chunks(stride).take(h) {
            rgba.extend_from_slice(&row[..w * 4]);
        }
        let pts = s
            .segment()
            .and_then(|s| s.downcast_ref::<gst::ClockTime>())
            .and_then(|s| s.to_stream_time(buffer.pts()))
            .or(buffer.pts())
            .map_or(0, |t| t.nseconds() as i64);
        Ok(Self { width: w as u32, height: h as u32, rgba, pts })
    }
}

/// Mantém o arquivo aberto para extrair vários frames sem reabrir.
pub struct Grabber {
    pipeline: Owned,
    sink: gst_app::AppSink,
}

impl Grabber {
    /// `max_width` igual a zero mantém o tamanho original.
    pub fn open(path: &Path, max_width: u32) -> Result<Self> {
        let size = if max_width > 0 {
            format!(",width=[1,{max_width}],pixel-aspect-ratio=1/1")
        } else {
            String::new()
        };
        let p = Owned(launch(&format!(
            "uridecodebin name=d caps=\"video/x-raw(ANY)\" expose-all-streams=false \
             d. ! videoconvertscale ! video/x-raw,format=RGBA{size} \
             ! appsink name=s sync=false max-buffers=1"
        ))?);
        child::<gst::Element>(&*p, "d")?.set_property("uri", file_uri(path)?);
        settle(&p, gst::State::Paused, OPEN_TIMEOUT)?;
        let sink = child(&*p, "s")?;
        Ok(Self { pipeline: p, sink })
    }

    pub fn duration(&self) -> i64 {
        self.pipeline.query_duration::<gst::ClockTime>().map_or(0, |d| d.nseconds() as i64)
    }

    /// Frame em `pos` ns. Sem precisão exigida, usa o keyframe mais próximo,
    /// que é bem mais rápido.
    pub fn at(&mut self, pos: i64, accurate: bool) -> Result<Frame> {
        let mode = if accurate {
            gst::SeekFlags::ACCURATE
        } else {
            gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_BEFORE
        };
        self.pipeline.seek_simple(
            gst::SeekFlags::FLUSH | mode,
            gst::ClockTime::from_nseconds(pos.max(0) as u64),
        )?;
        match self.sink.try_pull_preroll(gst::ClockTime::from_seconds(15)) {
            Some(s) => Frame::from_sample(&s),
            None => bail!(
                "{}",
                crate::gstutil::bus_error(&self.pipeline)
                    .unwrap_or_else(|| "nenhum frame nessa posição".into())
            ),
        }
    }
}
