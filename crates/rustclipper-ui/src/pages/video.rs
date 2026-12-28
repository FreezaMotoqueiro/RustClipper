//! Captura > Vídeo: formato, codificador e qualidade.

use super::two;
use crate::core::{Core, decimal, name};
use crate::theme;
use eframe::egui::*;
use rustclipper_core::estimate::{file_bytes, human_bytes};
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::*;
use rustclipper_engine::protocol::{Command, RecordingState};

pub fn show(ui: &mut Ui, core: &mut Core) {
    theme::header(ui, tr("capture.video"), tr("capture.subtitle"));
    if core.status.restart_pending {
        ui.colored_label(theme::WARNING, tr("banner.pending"));
    } else if !core.status.outputs.is_empty() && core.status.recording == RecordingState::Stopped {
        ui.label(theme::muted(tr("video.restarts")));
    }
    two(
        ui,
        core,
        |ui, core| {
            video_card(ui, core);
            file_card(ui, core);
        },
        |ui, core| {
            encoder_card(ui, core);
            quality_card(ui, core);
        },
    );
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        CollapsingHeader::new(theme::bold(tr("capture.advanced"), theme::size::SECTION)).show(ui, |ui| {
            advanced(ui, core);
        });
    });
}

pub const RESOLUTIONS: [(&str, Option<(u32, u32)>); 9] = [
    ("", None),
    ("3840 × 2160", Some((3840, 2160))),
    ("2560 × 1440", Some((2560, 1440))),
    ("1920 × 1080", Some((1920, 1080))),
    ("1600 × 900", Some((1600, 900))),
    ("1280 × 720", Some((1280, 720))),
    ("854 × 480", Some((854, 480))),
    ("640 × 360", Some((640, 360))),
    ("3440 × 1440", Some((3440, 1440))),
];

pub fn resolution_name(r: &Option<(u32, u32)>) -> String {
    match r {
        None => tr("video.native").into(),
        Some((w, h)) => format!("{w} × {h}"),
    }
}

pub fn video_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.video"), |ui| {
        let refresh = core.selected_monitors().iter().map(|m| m.refresh_hz).fold(0.0, f64::max);
        let v = &mut core.settings.video;
        theme::row(ui, tr("video.resolution"), "", |ui| {
            theme::combo(ui, "resolution", &mut v.resolution, &RESOLUTIONS.map(|r| r.1), resolution_name)
        });
        theme::row(ui, tr("video.custom_size"), tr("video.custom_hint"), |ui| {
            let mut custom = v.resolution.is_some();
            if theme::toggle(ui, &mut custom, tr("video.custom_size")).changed() {
                v.resolution = custom.then_some((1920, 1080));
            }
            if let Some((w, h)) = &mut v.resolution {
                ui.add(DragValue::new(h).range(128..=8192).speed(2.0));
                ui.label("×");
                ui.add(DragValue::new(w).range(128..=8192).speed(2.0));
            }
        });
        if v.resolution.is_some() {
            theme::row(ui, tr("video.fit"), "", |ui| {
                theme::combo(ui, "fit", &mut v.fit, Fit::ALL, |f| name("fit", f))
            });
        }
        theme::row(ui, "FPS", "", |ui| {
            ui.add(DragValue::new(&mut v.fps).range(1..=480));
            theme::combo(ui, "fps", &mut v.fps, &FPS_PRESETS, |f| f.to_string());
        });
        if refresh > 1.0 && v.fps as f64 > refresh + 1.0 {
            let hz = format!("{refresh:.0}");
            ui.colored_label(theme::WARNING, tr_with("video.above_refresh", &[("hz", &hz)]));
        }
        theme::toggle_row(ui, tr("video.vfr"), tr("video.vfr_hint"), &mut v.vfr);
    });
}

pub fn quality_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.quality"), |ui| {
        let (w, h) = core.output_size();
        let n = core.output_count() as u64;
        let s = &mut core.settings;
        let v = &mut s.video;
        ui.horizontal_wrapped(|ui| {
            for q in [Quality::Economy, Quality::Balanced, Quality::High, Quality::Ultra, Quality::Custom] {
                if ui.selectable_label(v.quality == q, name("quality", &q)).clicked() {
                    if q == Quality::Custom && v.quality != q {
                        // Começa do perfil atual, não de um valor arbitrário.
                        (v.bitrate_kbps, v.max_bitrate_kbps) = (v.target_kbps(w, h), v.peak_kbps(w, h));
                    }
                    v.quality = q;
                }
            }
        });
        if v.quality == Quality::Custom {
            let mbps = |ui: &mut Ui, k: &mut u32| {
                let mut m = *k as f64 / 1000.0;
                if ui.add(DragValue::new(&mut m).range(0.5..=500.0).speed(0.25).suffix(" Mbps")).changed() {
                    *k = (m * 1000.0).round() as u32;
                }
            };
            theme::row(ui, tr("video.rate_control"), "", |ui| {
                theme::combo(ui, "rc", &mut v.rate_control, RateControl::ALL, |r| name("rate", r))
            });
            if v.rate_control == RateControl::Cqp {
                theme::row(ui, "QP", tr("video.qp_hint"), |ui| {
                    ui.add(DragValue::new(&mut v.qp).range(1..=51))
                });
            } else {
                theme::row(ui, tr("video.bitrate"), "", |ui| mbps(ui, &mut v.bitrate_kbps));
                if v.rate_control == RateControl::Vbr {
                    theme::row(ui, tr("video.peak"), "", |ui| mbps(ui, &mut v.max_bitrate_kbps));
                }
            }
        }
        let audio =
            if s.audio.system.enabled || s.audio.microphone.enabled { s.audio.bitrate_kbps } else { 0 };
        let kbps = s.video.target_kbps(w, h);
        if s.video.rate_control != RateControl::Cqp || s.video.quality != Quality::Custom {
            let hour = human_bytes(file_bytes(kbps, audio, 3600) * n);
            let args = [("mbps", &*decimal(kbps as f64 / 1000.0, 1)), ("size", &*hour)];
            ui.label(theme::muted(tr_with("video.estimate", &args)));
        }
    });
}

pub fn encoder_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("capture.encoder"), |ui| {
        let list = core.encoders.clone();
        let v = &mut core.settings.video;
        let before = v.codec;
        theme::row(ui, tr("video.codec"), "", |ui| {
            theme::combo(ui, "codec", &mut v.codec, VideoCodec::ALL, |c| {
                let ok = list.is_empty() || list.iter().any(|e| e.codec == *c && e.usable());
                if ok { c.label().into() } else { format!("{} ({})", c.label(), tr("video.unavailable")) }
            })
        });
        if v.codec != before {
            v.encoder = None;
        }
        let mut ids = vec![None];
        ids.extend(list.iter().filter(|e| e.codec == v.codec && e.usable()).map(|e| Some(e.id.clone())));
        theme::row(ui, tr("video.encoder"), tr("video.encoder_hint"), |ui| {
            theme::combo(ui, "encoder", &mut v.encoder, &ids, |e| match e {
                None => tr("video.auto").into(),
                Some(id) => list
                    .iter()
                    .find(|x| x.id == *id)
                    .map_or(id.clone(), |x| format!("{} ({})", x.family.label(), x.id)),
            })
        });
        if core.status.encoders_ready && !list.iter().any(|e| e.codec == v.codec && e.usable()) {
            ui.colored_label(theme::WARNING, tr("video.no_encoder"));
        } else if core.status.encoders_ready
            && !list.iter().any(|e| e.codec == v.codec && e.usable() && e.family.hardware())
        {
            ui.colored_label(theme::WARNING, tr("video.software"));
        }
        if let Some(o) = core.status.outputs.first() {
            ui.label(theme::muted(format!("{}: {} · {}", tr("video.active"), o.encoder, o.path)));
        }
        ui.horizontal(|ui| {
            if ui.button(tr("video.detect")).clicked() {
                core.encoders.clear();
                core.backend.send(Command::DetectEncoders);
            }
        });
    });
}

pub fn file_card(ui: &mut Ui, core: &mut Core) {
    theme::card(ui, tr("video.file"), |ui| {
        let v = &mut core.settings.video;
        let ok: Vec<_> = Container::ALL.iter().copied().filter(|c| c.supports_video(v.codec)).collect();
        theme::row(ui, tr("video.container"), "", |ui| {
            theme::combo(ui, "container", &mut v.container, &ok, |c| c.ext().to_uppercase())
        });
        let no: Vec<_> =
            Container::ALL.iter().filter(|c| !ok.contains(c)).map(|c| c.ext().to_uppercase()).collect();
        if !no.is_empty() {
            let args = [("codec", v.codec.label()), ("list", &no.join(", "))];
            ui.label(theme::small(tr_with("video.incompatible", &args)));
        }
    });
}

fn advanced(ui: &mut Ui, core: &mut Core) {
    let s = &mut core.settings;
    theme::row(ui, tr("video.keyframe"), tr("video.keyframe_hint"), |ui| {
        ui.add(DragValue::new(&mut s.video.keyframe_secs).range(0.25..=10.0).speed(0.05).suffix(" s"))
    });
    theme::row(ui, tr("video.b_frames"), "", |ui| ui.add(DragValue::new(&mut s.video.b_frames).range(0..=4)));
    let r = &mut s.recording;
    theme::row(ui, tr("recording.countdown"), "", |ui| {
        ui.add(DragValue::new(&mut r.countdown_secs).range(0..=60).suffix(" s"))
    });
    theme::row(ui, tr("recording.stop_after"), tr("recording.zero"), |ui| {
        ui.add(DragValue::new(&mut r.stop_after_secs).range(0..=86_400).suffix(" s"))
    });
    theme::row(ui, tr("recording.split_time"), tr("recording.zero"), |ui| {
        ui.add(DragValue::new(&mut r.split_secs).range(0..=86_400).suffix(" s"))
    });
    theme::row(ui, tr("recording.split_size"), tr("recording.zero"), |ui| {
        ui.add(DragValue::new(&mut r.split_mb).range(0..=1_000_000).suffix(" MB"))
    });
}
