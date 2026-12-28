//! Extração de frames individuais: miniaturas, linha do tempo e imagens.

use crate::gstutil::{Owned, child, file_uri, launch, settle};
use crate::mux::OPEN_TIMEOUT;
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use gst_video::prelude::*;
use rustclipper_core::settings::Rect;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub pts: i64,
}

impl Frame {
    /// Imagem opaca preta.
    pub fn black(width: u32, height: u32) -> Self {
        Self { width, height, rgba: [0, 0, 0, 255].repeat(width as usize * height as usize), pts: 0 }
    }

    /// Parte da imagem; o que sobra para fora é descartado. `None` se nada restar.
    pub fn crop(&self, r: Rect) -> Option<Self> {
        let (x0, y0) = (r.x.max(0) as usize, r.y.max(0) as usize);
        let end = |start: i32, len: u32, max: u32| (start as i64 + len as i64).clamp(0, max as i64) as usize;
        let (x1, y1) = (end(r.x, r.width, self.width), end(r.y, r.height, self.height));
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let mut rgba = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
        for row in self.rgba.chunks_exact(self.width as usize * 4).take(y1).skip(y0) {
            rgba.extend_from_slice(&row[x0 * 4..x1 * 4]);
        }
        Some(Self { width: (x1 - x0) as u32, height: (y1 - y0) as u32, rgba, pts: self.pts })
    }

    /// Copia outra imagem para esta posição, sem passar das bordas.
    pub fn paste(&mut self, from: &Self, x: i32, y: i32) {
        let area = Rect { x: -x, y: -y, width: self.width, height: self.height };
        let Some(part) = from.crop(area) else { return };
        let (x, y) = (x.max(0) as usize * 4, y.max(0) as usize);
        let (to, len) = (self.width as usize * 4, part.width as usize * 4);
        for (i, row) in part.rgba.chunks_exact(len).enumerate() {
            let at = (y + i) * to + x;
            self.rgba[at..at + len].copy_from_slice(row);
        }
    }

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
        self.pipeline
            .seek_simple(gst::SeekFlags::FLUSH | mode, gst::ClockTime::from_nseconds(pos.max(0) as u64))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropping_and_pasting_never_leave_the_image() {
        let mut f = Frame::black(4, 3);
        for (i, p) in f.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p[0] = i as u8;
        }
        let r = |x, y, width, height| Rect { x, y, width, height };
        let c = f.crop(r(1, 1, 2, 2)).unwrap();
        assert_eq!(c.rgba.iter().step_by(4).copied().collect::<Vec<_>>(), [5, 6, 9, 10]);
        let c = f.crop(r(-2, 2, 4, 9)).unwrap();
        assert_eq!((c.width, c.height, c.rgba[0], c.rgba[4]), (2, 1, 8, 9));
        assert!(f.crop(r(4, 0, 5, 5)).is_none() && f.crop(r(0, 0, 0, 5)).is_none());

        let mut all = Frame::black(6, 4);
        all.paste(&f, 3, 2);
        all.paste(&f, -3, -2);
        let red: Vec<u8> = all.rgba.iter().step_by(4).copied().collect();
        assert_eq!(red[0], 11);
        assert_eq!((red[2 * 6 + 3], red[2 * 6 + 5], red[3 * 6 + 3]), (0, 2, 4));
    }
}
