//! Player interno: vídeo entregue como RGBA para a interface desenhar.

use crate::frames::Frame;
use crate::gstutil::{Owned, file_uri};
use anyhow::{Context, Result};
use gst::prelude::*;
use parking_lot::Mutex;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct Player {
    pipeline: Owned,
    frame: Arc<Mutex<Option<Frame>>>,
    pub playing: bool,
    pub looping: bool,
    rate: f64,
    ended: bool,
    fps: f64,
}

impl Player {
    /// `max_size` limita os frames entregues à interface.
    pub fn open(path: &Path, max_size: (u32, u32), fps: f64, notify: Notify) -> Result<Self> {
        let playbin = gst::ElementFactory::make("playbin")
            .property("uri", file_uri(path)?)
            .build()
            .context("playbin ausente")?;
        let sink = gst_app::AppSink::builder().max_buffers(2).drop(true).name("ui").build();
        let video = gst::parse::bin_from_description(
            &format!(
                "videoconvertscale name=c n-threads=2 ! capsfilter name=f \
                 caps=\"video/x-raw,format=RGBA,width=[2,{}],height=[2,{}],pixel-aspect-ratio=1/1\"",
                max_size.0.max(2),
                max_size.1.max(2)
            ),
            true,
        )?;
        let bin = gst::Bin::new();
        bin.add(&video)?;
        bin.add(&sink)?;
        video.link(&sink)?;
        let pad = video.static_pad("sink").context("pad")?;
        bin.add_pad(&gst::GhostPad::with_target(&pad)?)?;
        playbin.set_property("video-sink", &bin);

        let frame = Arc::new(Mutex::new(None));
        let deliver = {
            let (slot, notify) = (frame.clone(), notify.clone());
            move |s: gst::Sample| {
                if let Ok(f) = Frame::from_sample(&s) {
                    *slot.lock() = Some(f);
                    notify();
                }
            }
        };
        let preroll = deliver.clone();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_preroll(move |s| {
                    preroll(s.pull_preroll().map_err(|_| gst::FlowError::Eos)?);
                    Ok(gst::FlowSuccess::Ok)
                })
                .new_sample(move |s| {
                    deliver(s.pull_sample().map_err(|_| gst::FlowError::Eos)?);
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        let pipeline =
            Owned(playbin.downcast::<gst::Pipeline>().map_err(|_| anyhow::anyhow!("playbin inválido"))?);
        pipeline.set_state(gst::State::Paused)?;
        Ok(Self {
            pipeline,
            frame,
            playing: false,
            looping: false,
            rate: 1.0,
            ended: false,
            fps: if fps > 0.0 { fps } else { 30.0 },
        })
    }

    /// Espera o primeiro frame. O erro vem com a origem e a descrição.
    pub fn wait_ready(&self, limit: Duration) -> Result<(), Option<(gst::glib::Error, String)>> {
        let bus = self.pipeline.bus().ok_or(None)?;
        let until = Instant::now() + limit;
        loop {
            if let Some(m) = bus.pop_filtered(&[gst::MessageType::Error])
                && let gst::MessageView::Error(e) = m.view()
            {
                return Err(Some((e.error(), crate::gstutil::describe_error(e))));
            }
            // `state` espera a transição de verdade; o limite curto só serve
            // para perceber logo um erro.
            let (r, _, _) = self.pipeline.state(gst::ClockTime::from_mseconds(50));
            if matches!(r, Ok(s) if s != gst::StateChangeSuccess::Async) {
                return Ok(());
            }
            if Instant::now() > until {
                return Err(None);
            }
        }
    }

    /// Frame novo desde a última chamada.
    pub fn take_frame(&self) -> Option<Frame> {
        self.frame.lock().take()
    }

    pub fn position(&self) -> i64 {
        self.pipeline.query_position::<gst::ClockTime>().map_or(0, |p| p.nseconds() as i64)
    }
    pub fn duration(&self) -> i64 {
        self.pipeline.query_duration::<gst::ClockTime>().map_or(0, |p| p.nseconds() as i64)
    }

    pub fn play(&mut self) {
        if self.ended {
            self.seek(0, true);
        }
        self.playing = self.pipeline.set_state(gst::State::Playing).is_ok();
    }
    pub fn pause(&mut self) {
        self.playing = false;
        let _ = self.pipeline.set_state(gst::State::Paused);
    }
    pub fn toggle(&mut self) {
        if self.playing { self.pause() } else { self.play() }
    }

    pub fn seek(&mut self, pos: i64, accurate: bool) {
        self.ended = false;
        let mode = if accurate { gst::SeekFlags::ACCURATE } else { gst::SeekFlags::KEY_UNIT };
        let _ = self.pipeline.seek(
            self.rate,
            gst::SeekFlags::FLUSH | mode,
            gst::SeekType::Set,
            gst::ClockTime::from_nseconds(pos.max(0) as u64),
            gst::SeekType::None,
            gst::ClockTime::NONE,
        );
    }

    /// Avança ou retrocede exatamente um frame.
    pub fn step(&mut self, forward: bool) {
        self.pause();
        let frame = (1e9 / self.fps) as i64;
        let index = (self.position() as f64 / frame as f64).round() as i64;
        // Mirar no meio do frame evita erros de arredondamento de timestamps.
        let target = (index + if forward { 1 } else { -1 }).max(0) * frame + frame / 2;
        self.seek(target.min(self.duration()), true);
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }
    pub fn set_rate(&mut self, rate: f64) {
        self.rate = rate.clamp(0.1, 8.0);
        self.seek(self.position(), true);
    }

    pub fn set_volume(&self, v: f64) {
        self.pipeline.set_property("volume", v.clamp(0.0, 1.5));
    }
    pub fn set_muted(&self, m: bool) {
        self.pipeline.set_property("mute", m);
    }
    pub fn audio_tracks(&self) -> i32 {
        self.pipeline.property("n-audio")
    }
    pub fn set_audio_track(&self, i: i32) {
        self.pipeline.set_property("current-audio", i);
    }

    /// Processa eventos; devolve um erro de reprodução, se houver.
    pub fn poll(&mut self) -> Option<String> {
        let types = [gst::MessageType::Error, gst::MessageType::Eos];
        let msg = self.pipeline.bus()?.pop_filtered(&types)?;
        match msg.view() {
            gst::MessageView::Error(e) => {
                self.playing = false;
                Some(crate::gstutil::describe_error(e))
            }
            _ => {
                if self.looping {
                    self.seek(0, true);
                } else {
                    self.playing = false;
                    self.ended = true;
                    let _ = self.pipeline.set_state(gst::State::Paused);
                }
                None
            }
        }
    }
}
