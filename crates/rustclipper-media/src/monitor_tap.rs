//! Prévia da captura: decodifica os mesmos pacotes que vão para o arquivo,
//! fora do pipeline de captura. Existe apenas enquanto a página está visível.

use crate::gstutil::{Owned, child, launch};
use anyhow::Result;
use gst::prelude::*;
use parking_lot::Mutex;
use rustclipper_core::packet::{StreamEvent, TrackKind};
use std::str::FromStr;
use std::sync::Arc;

pub struct Preview {
    pipeline: Owned,
    src: gst_app::AppSrc,
    started: bool,
    base: i64,
    latest: Arc<Mutex<Option<Vec<u8>>>>,
}

impl Preview {
    pub fn new(caps: &str, width: u32) -> Result<Self> {
        let p = Owned(launch(&format!(
            "appsrc name=in format=time is-live=true max-buffers=120 leaky-type=downstream \
             ! decodebin ! videorate drop-only=true max-rate=10 ! videoconvertscale \
             ! video/x-raw,format=I420,width=[16,{width}],pixel-aspect-ratio=1/1 \
             ! jpegenc quality=75 ! appsink name=out sync=false max-buffers=1 drop=true"
        ))?);
        let src: gst_app::AppSrc = child(&*p, "in")?;
        src.set_caps(Some(&gst::Caps::from_str(caps)?));
        let latest = Arc::new(Mutex::new(None));
        let slot = latest.clone();
        child::<gst_app::AppSink>(&*p, "out")?.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |s| {
                    let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Some(m) = s.buffer().and_then(|b| b.map_readable().ok()) {
                        *slot.lock() = Some(m.to_vec());
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        p.set_state(gst::State::Playing)?;
        Ok(Self { pipeline: p, src, started: false, base: 0, latest })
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

    /// JPEG mais recente, se houver um novo.
    pub fn take(&self) -> Option<Vec<u8>> {
        self.latest.lock().take()
    }

    pub fn failed(&self) -> bool {
        self.pipeline.current_state() < gst::State::Paused
            && self.started
            && crate::gstutil::bus_error(&self.pipeline).is_some()
    }
}
