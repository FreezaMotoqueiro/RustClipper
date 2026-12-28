//! Som curto de confirmação, gerado na hora.

use crate::gstutil::{Owned, child, launch};
use anyhow::{Context, Result};
use gst::prelude::*;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const RATE: u32 = 48_000;

/// Duas notas curtas: subindo para sucesso, descendo para falha.
fn tone(volume: f32, error: bool) -> Vec<f32> {
    let notes = if error { [440.0, 330.0] } else { [660.0, 880.0] };
    let each = RATE as usize * 9 / 100;
    let mut out = Vec::with_capacity(each * 3);
    for (i, f) in notes.into_iter().enumerate() {
        // A última nota some devagar.
        let len = each * (i + 1);
        for n in 0..len {
            let t = n as f32 / RATE as f32;
            let fade = (n as f32 / 240.0).min(1.0) * (1.0 - n as f32 / len as f32);
            out.push((t * f * TAU).sin() * fade * volume.clamp(0.0, 1.0) * 0.35);
        }
    }
    out
}

/// Toca sem bloquear. Um som por vez: os seguintes são ignorados até ele acabar.
pub fn play(volume: f32, error: bool) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let run = move || {
        if let Err(e) = sound(volume, error) {
            tracing::warn!("som do aviso: {e:#}");
        }
        BUSY.store(false, Relaxed);
    };
    if std::thread::Builder::new().name("chime".into()).spawn(run).is_err() {
        BUSY.store(false, Relaxed);
    }
}

fn sound(volume: f32, error: bool) -> Result<()> {
    let p = Owned(launch(&format!(
        "appsrc name=in format=time caps=audio/x-raw,format=F32LE,layout=interleaved,channels=1,rate={RATE} \
         ! audioconvert ! audioresample ! autoaudiosink"
    ))?);
    let src: gst_app::AppSrc = child(&*p, "in")?;
    let bytes: Vec<u8> = tone(volume, error).into_iter().flat_map(f32::to_le_bytes).collect();
    let mut b = gst::Buffer::from_slice(bytes);
    b.make_mut().set_pts(gst::ClockTime::ZERO);
    p.set_state(gst::State::Playing)?;
    src.push_buffer(b)?;
    src.end_of_stream()?;
    let end = [gst::MessageType::Eos, gst::MessageType::Error];
    let m = p.bus().context("bus")?.timed_pop_filtered(gst::ClockTime::from_seconds(3), &end);
    if let Some(gst::MessageView::Error(e)) = m.as_ref().map(|m| m.view()) {
        anyhow::bail!("{}", crate::gstutil::describe_error(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_is_respected_and_nothing_clips() {
        let peak = |v| tone(v, false).into_iter().fold(0f32, |a, s| a.max(s.abs()));
        assert!(peak(1.0) <= 0.35 && peak(1.0) > 0.25);
        assert!((peak(0.5) - peak(1.0) / 2.0).abs() < 0.01 && peak(0.0) == 0.0);
        assert!(tone(1.0, true).last().unwrap().abs() < 0.001, "termina em silêncio");
    }
}
