//! Captura > Áudio: o mixer completo, os dispositivos e o que vai no arquivo.

use super::two;
use crate::components::mixer;
use crate::core::Core;
use crate::theme::{self, size};
use eframe::egui::*;
use rustclipper_core::i18n::{tr, tr_dyn};
use rustclipper_core::settings::*;

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("capture.audio"), tr("audio.subtitle"));
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(theme::bold(tr("mixer.title"), size::SECTION));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| mixer::add_source(ui, core));
        });
        theme::divider(ui);
        mixer::show(ui, core);
        for (key, e) in &core.status.audio_errors {
            let source = tr_dyn(&format!("audio.{}", key.trim_end_matches(char::is_numeric)));
            let first = e.lines().next().unwrap_or_default();
            ui.colored_label(theme::WARNING, format!("{source}: {first}"));
        }
    });
    two(
        ui,
        core,
        |ui, core| {
            theme::card(ui, tr("settings.devices"), |ui| devices(ui, core));
            theme::card(ui, tr("audio.tracks"), |ui| file(ui, core));
        },
        |ui, core| theme::card(ui, tr("audio.mic"), |ui| microphone(ui, core)),
    );
}

/// Dispositivo de cada fonte. Um que sumiu continua selecionado e assinalado.
pub fn devices(ui: &mut Ui, core: &mut Core) {
    for (mic, label) in [(false, tr("audio.system")), (true, tr("audio.mic"))] {
        let list: Vec<_> = core.devices.iter().filter(|d| d.microphone == mic).collect();
        let a = &mut core.settings.audio;
        let device = if mic { &mut a.microphone.device } else { &mut a.system.device };
        let mut ids = vec![None];
        ids.extend(list.iter().map(|d| Some(d.id.clone())));
        theme::row(ui, label, "", |ui| {
            ui.spacing_mut().combo_width = 230.0_f32.min(ui.available_width());
            let id = if mic { "mic-device" } else { "system-device" };
            theme::combo(ui, id, device, &ids, |d| match d {
                None => tr("audio.default").into(),
                Some(id) => {
                    list.iter().find(|d| d.id == *id).map_or(tr("audio.missing").into(), |d| d.name.clone())
                }
            })
        });
    }
}

fn microphone(ui: &mut Ui, core: &mut Core) {
    let mut on = !core.is_muted("mic");
    if theme::toggle_row(ui, tr("audio.mic_on"), "", &mut on) {
        core.set_muted("mic", !on);
    }
    let a = &mut core.settings.audio;
    theme::toggle_row(ui, tr("audio.ptt"), tr("audio.ptt_hint"), &mut a.push_to_talk);
    theme::divider(ui);
    let f = &mut a.filters;
    theme::toggle_row(ui, tr("audio.denoise"), "", &mut f.noise_suppression);
    theme::toggle_row(ui, tr("audio.gate"), "", &mut f.noise_gate);
    theme::toggle_row(ui, tr("audio.compressor"), "", &mut f.compressor);
    theme::toggle_row(ui, tr("audio.limiter"), "", &mut f.limiter);
    theme::toggle_row(ui, tr("audio.high_pass"), "", &mut f.high_pass);
    theme::row(ui, tr("audio.gain"), tr("audio.gain_hint"), |ui| {
        ui.add(DragValue::new(&mut f.gain_db).range(-20.0..=30.0).speed(0.1).fixed_decimals(1).suffix(" dB"))
    });
}

/// O que entra no arquivo gravado.
fn file(ui: &mut Ui, core: &mut Core) {
    let s = &mut core.settings;
    theme::toggle_row(ui, tr("audio.separate"), tr("audio.separate_hint"), &mut s.audio.separate_tracks);
    theme::row(ui, tr("audio.codec"), "", |ui| {
        let c = s.video.container;
        let ok: Vec<_> = AudioCodec::ALL.iter().copied().filter(|a| c.supports_audio(*a)).collect();
        theme::combo(ui, "acodec", &mut s.audio.codec, &ok, |c| c.label().into())
    });
    theme::row(ui, tr("audio.bitrate"), "", |ui| {
        theme::combo(ui, "abr", &mut s.audio.bitrate_kbps, &[96, 128, 160, 192, 256, 320], |b| {
            format!("{b} kbps")
        })
    });
    theme::row(ui, tr("audio.rate"), "", |ui| {
        theme::combo(ui, "asr", &mut s.audio.sample_rate, &[44_100, 48_000], |b| format!("{b} Hz"))
    });
    theme::row(ui, tr("audio.offset"), tr("audio.offset_hint"), |ui| {
        ui.add(DragValue::new(&mut s.audio.microphone.offset_ms).range(-2000..=2000).suffix(" ms"));
    });
}
