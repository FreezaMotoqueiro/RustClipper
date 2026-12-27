//! Metadados e verificação de arquivos de mídia.

use crate::gstutil::file_uri;
use anyhow::{Context, Result, bail};
use gst_pbutils::prelude::*;
use rustclipper_core::settings::{AudioCodec, VideoCodec};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaInfo {
    pub duration: i64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_codec: Option<String>,
    pub audio: Vec<AudioTrack>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioTrack {
    pub codec: String,
    pub channels: u32,
    pub rate: u32,
    pub title: String,
}

fn codec_name(caps: &gst::CapsRef) -> String {
    let Some(s) = caps.structure(0) else { return "?".into() };
    match s.name().as_str() {
        "video/x-h264" => VideoCodec::H264.label().into(),
        "video/x-h265" => VideoCodec::Hevc.label().into(),
        "video/x-av1" => VideoCodec::Av1.label().into(),
        "video/x-vp9" => VideoCodec::Vp9.label().into(),
        "audio/mpeg" => match s.get::<i32>("mpegversion") {
            Ok(4 | 2) => AudioCodec::Aac.label().into(),
            _ => "MP3".into(),
        },
        "audio/x-opus" => AudioCodec::Opus.label().into(),
        "audio/x-flac" => AudioCodec::Flac.label().into(),
        other => other.rsplit(['/', '-']).next().unwrap_or(other).to_uppercase(),
    }
}

pub fn read(path: &Path) -> Result<MediaInfo> {
    let d = gst_pbutils::Discoverer::new(gst::ClockTime::from_seconds(15))?;
    let info = d
        .discover_uri(&file_uri(path)?)
        .with_context(|| format!("lendo {}", path.display()))?;
    let mut out = MediaInfo {
        duration: info.duration().map_or(0, |d| d.nseconds() as i64),
        ..Default::default()
    };
    if let Some(v) = info.video_streams().first() {
        let f = v.framerate();
        // Transposição por metadados não ocorre nos arquivos do RustClipper.
        (out.width, out.height) = (v.width(), v.height());
        out.fps = if f.denom() > 0 { f.numer() as f64 / f.denom() as f64 } else { 0.0 };
        out.video_codec = v.caps().map(|c| codec_name(&c));
    }
    for a in info.audio_streams() {
        let title = a
            .tags()
            .and_then(|t| t.get::<gst::tags::Title>().map(|v| v.get().to_string()))
            .unwrap_or_default();
        out.audio.push(AudioTrack {
            codec: a.caps().map(|c| codec_name(&c)).unwrap_or_default(),
            channels: a.channels(),
            rate: a.sample_rate(),
            title,
        });
    }
    Ok(out)
}

/// Confirma que o arquivo tem vídeo, duração e frames decodificáveis no
/// começo e perto do fim. Existir no disco não basta.
pub fn validate(path: &Path) -> Result<MediaInfo> {
    let info = read(path)?;
    if info.width == 0 || info.duration <= 0 {
        bail!("arquivo sem vídeo ou sem duração");
    }
    let mut g = crate::frames::Grabber::open(path, 160)?;
    g.at(0, false).context("o início não pode ser decodificado")?;
    let near_end = (info.duration - rustclipper_core::packet::SECOND / 2).max(0);
    g.at(near_end, false).context("o final não pode ser decodificado")?;
    Ok(info)
}
