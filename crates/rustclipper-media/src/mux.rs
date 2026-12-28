//! Escrita de pacotes codificados em MKV, MP4, MOV ou WebM.

use crate::gstutil::{Owned, child, describe_error, launch};
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use parking_lot::Mutex;
use rustclipper_core::packet::{Packet, StreamInfo, TrackKind};
use rustclipper_core::settings::Container;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

pub struct MuxWriter {
    pipeline: Owned,
    tracks: Vec<gst_app::AppSrc>,
    /// Compensa DTS negativos quando há B-frames.
    offset: Mutex<Option<i64>>,
}

impl MuxWriter {
    pub fn new(path: &Path, container: Container, info: &StreamInfo) -> Result<Self> {
        let mux = match container {
            Container::Mkv => "matroskamux",
            Container::Webm => "webmmux",
            Container::Mp4 => "mp4mux",
            Container::Mov => "qtmux",
        };
        let mut desc = format!("{mux} name=mux ! filesink name=out");
        let mut audio = 0;
        for (i, t) in info.tracks.iter().enumerate() {
            let pad = match t.kind {
                TrackKind::Video => "video_0".to_string(),
                TrackKind::Audio => {
                    audio += 1;
                    format!("audio_{}", audio - 1)
                }
            };
            // A fila é limitada; quem escreve espera em vez de acumular RAM.
            desc +=
                &format!(" appsrc name=t{i} format=time block=true max-bytes=67108864 ! queue ! mux.{pad}");
        }
        let pipeline = Owned(launch(&desc)?);
        child::<gst::Element>(&*pipeline, "out")?.set_property("location", path);
        let mut tracks = Vec::new();
        for (i, t) in info.tracks.iter().enumerate() {
            let src: gst_app::AppSrc = child(&*pipeline, &format!("t{i}"))?;
            src.set_caps(Some(&gst::Caps::from_str(&t.caps).context("caps inválidas")?));
            if t.kind == TrackKind::Audio {
                let mut tags = gst::TagList::new();
                tags.make_mut().add::<gst::tags::Title>(&t.title.as_str(), gst::TagMergeMode::Replace);
                let pad = src.static_pad("src").context("pad")?;
                // Depois de CAPS/SEGMENT, como exige a ordem dos eventos.
                let sent = std::sync::atomic::AtomicBool::new(false);
                pad.add_probe(gst::PadProbeType::BUFFER, move |pad, _| {
                    if !sent.swap(true, std::sync::atomic::Ordering::Relaxed) {
                        pad.push_event(gst::event::Tag::new(tags.clone()));
                    }
                    gst::PadProbeReturn::Remove
                });
            }
            tracks.push(src);
        }
        if pipeline.set_state(gst::State::Playing).is_err() {
            bail!(
                "{}",
                crate::gstutil::bus_error(&pipeline)
                    .unwrap_or_else(|| "não foi possível criar o arquivo".into())
            );
        }
        Ok(Self { pipeline, tracks, offset: Mutex::new(None) })
    }

    /// Escreve um pacote cujos timestamps já começam em zero.
    pub fn write(&self, p: &Packet) -> Result<()> {
        let offset = {
            let mut o = self.offset.lock();
            match *o {
                Some(v) => v,
                None if p.kind == TrackKind::Video => *o.insert((p.pts - p.dts).max(0)),
                None => 0,
            }
        };
        let mut buf = gst::Buffer::from_slice(p.data.clone());
        {
            let b = buf.make_mut();
            b.set_pts(gst::ClockTime::from_nseconds((p.pts + offset).max(0) as u64));
            // Áudio não é reordenado. Um DTS menor que o PTS no primeiro pacote
            // faria o MP4 contar duas vezes o atraso inicial da faixa.
            let dts = if p.kind == TrackKind::Audio { p.pts } else { p.dts };
            b.set_dts(gst::ClockTime::from_nseconds((dts + offset).max(0) as u64));
            b.set_duration(gst::ClockTime::from_nseconds(p.duration.max(0) as u64));
            if !p.keyframe {
                b.set_flags(gst::BufferFlags::DELTA_UNIT);
            }
        }
        if self.tracks[p.track].push_buffer(buf).is_err() {
            bail!("{}", self.error().unwrap_or_else(|| "o arquivo não aceita mais dados".into()));
        }
        Ok(())
    }

    /// Indica que uma faixa acabou, para o multiplexador não esperar por ela.
    pub fn end_track(&self, track: usize) {
        let _ = self.tracks[track].end_of_stream();
    }

    /// Erro assíncrono (disco cheio, unidade removida).
    pub fn error(&self) -> Option<String> {
        crate::gstutil::bus_error(&self.pipeline)
    }

    /// Finaliza o arquivo e espera tudo ser gravado e sincronizado.
    pub fn finish(self, path: &Path) -> Result<()> {
        for t in &self.tracks {
            let _ = t.end_of_stream();
        }
        let bus = self.pipeline.bus().context("bus")?;
        let types = [gst::MessageType::Eos, gst::MessageType::Error];
        let limit = gst::ClockTime::from_seconds(120);
        match bus.timed_pop_filtered(limit, &types) {
            Some(m) => {
                if let gst::MessageView::Error(e) = m.view() {
                    bail!("{}", describe_error(e));
                }
            }
            None => bail!("tempo esgotado ao finalizar o arquivo"),
        }
        drop(self.pipeline);
        std::fs::OpenOptions::new().write(true).open(path)?.sync_all()?;
        Ok(())
    }
}

/// Move um arquivo pronto para o nome definitivo, inclusive entre discos.
pub fn move_file(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to).with_context(|| format!("copiando para {}", to.display()))?;
    std::fs::File::open(to)?.sync_all().ok();
    std::fs::remove_file(from)?;
    Ok(())
}

pub const OPEN_TIMEOUT: Duration = Duration::from_secs(20);
