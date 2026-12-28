//! Traduz configurações em especificações de captura para cada plataforma.

use anyhow::{Context, Result, bail};
use rustclipper_core::settings::{Rect, Settings, SourceMode};
use rustclipper_media::audio::{AudioPlan, Input as AudioInput, SourceSpec};
use rustclipper_media::capture::{CaptureSpec, Input, Placed, Source};
use rustclipper_media::encoders::Encoder;
use rustclipper_platform::monitors::{self, Monitor};
use rustclipper_platform::{Session, audio_apps};

pub struct Target {
    /// Identifica o histórico de replay entre reinícios da captura.
    pub key: String,
    pub label: String,
    pub spec: CaptureSpec,
}

/// Fonte de uma saída, ainda sem formato nem codificador.
pub struct Picked {
    pub key: String,
    pub label: String,
    pub input: Input,
    pub crop: Option<Rect>,
}

pub fn microphone(s: &Settings) -> SourceSpec {
    let m = &s.audio.microphone;
    SourceSpec {
        key: "mic".into(),
        channel: "mic".into(),
        title: "Microphone".into(),
        input: AudioInput::Microphone(m.device.clone()),
        volume: m.volume,
        muted: s.audio.push_to_talk,
        offset_ms: m.offset_ms,
        filters: s.audio.filters.clone(),
    }
}

/// O que, se mudar, exige religar as fontes de áudio. Ganhos não entram.
pub fn audio_key(a: &rustclipper_core::settings::Audio) -> String {
    let mic = a.microphone.enabled.then_some(&a.microphone.device);
    format!("{:?}", (&a.system.device, a.system.enabled, &a.apps, mic, &a.filters, a.sample_rate))
}

pub fn audio_plan(s: &Settings) -> Option<AudioPlan> {
    let a = &s.audio;
    let mut sources = vec![];
    let playing = if a.apps.is_empty() { vec![] } else { audio_apps::list() };
    for name in &a.apps {
        let channel = format!("app:{name}");
        let (volume, muted) = a.mix(&channel);
        for app in playing.iter().filter(|p| p.name.eq_ignore_ascii_case(name)) {
            sources.push(SourceSpec {
                key: format!("app{}", sources.len()),
                channel: channel.clone(),
                title: a.names.get(&channel).unwrap_or(name).clone(),
                input: AudioInput::App(app.target),
                volume,
                muted,
                offset_ms: a.system.offset_ms,
                filters: Default::default(),
            });
        }
    }
    // Capturar o sistema inteiro junto com aplicativos duplicaria o som deles.
    if a.system.enabled && a.apps.is_empty() {
        sources.push(SourceSpec {
            key: "system".into(),
            channel: "system".into(),
            title: "System".into(),
            input: AudioInput::System(a.system.device.clone()),
            volume: a.system.volume,
            muted: a.system.muted,
            offset_ms: a.system.offset_ms,
            filters: Default::default(),
        });
    }
    if a.microphone.enabled {
        sources.push(microphone(s));
    }
    (!sources.is_empty()).then_some(AudioPlan {
        sources,
        separate: a.separate_tracks,
        codec: a.codec,
        bitrate_kbps: a.bitrate_kbps,
        sample_rate: a.sample_rate,
    })
}

/// Monitores escolhidos; vazio significa o principal. Um monitor ausente é um
/// erro: a captura nunca muda de tela sozinha.
pub fn chosen(s: &Settings, all: &[Monitor]) -> Result<Vec<Monitor>> {
    if s.capture.monitors.is_empty() {
        if matches!(s.capture.mode, SourceMode::SeparateMonitors | SourceMode::CombinedMonitors) {
            return Ok(all.to_vec());
        }
        let m = all.iter().find(|m| m.primary).or(all.first()).context("nenhum monitor detectado")?;
        return Ok(vec![m.clone()]);
    }
    let mut out = vec![];
    for id in &s.capture.monitors {
        match all.iter().find(|m| &m.id == id) {
            Some(m) => out.push(m.clone()),
            None => bail!("o monitor {id} está desconectado"),
        }
    }
    if matches!(s.capture.mode, SourceMode::Monitor | SourceMode::Region) {
        out.truncate(1);
    }
    Ok(out)
}

fn monitor_source(session: Session, m: &Monitor, crop: Option<Rect>) -> Source {
    match session {
        Session::Windows => Source::WinMonitor { handle: m.handle, crop, size: (m.width, m.height) },
        _ => {
            let r = crop.map_or(m.rect(), |c| Rect { x: m.x + c.x, y: m.y + c.y, ..c });
            Source::X11Region(r)
        }
    }
}

/// Encaixa a região dentro da área disponível, com dimensões pares.
pub fn clamp_region(r: Rect, w: u32, h: u32) -> Result<Rect> {
    let x = r.x.clamp(0, w.saturating_sub(16) as i32);
    let y = r.y.clamp(0, h.saturating_sub(16) as i32);
    let width = r.width.min(w - x as u32) & !1;
    let height = r.height.min(h - y as u32) & !1;
    if width < 64 || height < 64 {
        bail!("a região escolhida é pequena demais");
    }
    Ok(Rect { x, y, width, height })
}

/// Posições normalizadas para o quadro combinado começar em (0, 0).
fn combine(items: Vec<(Source, Rect)>) -> Result<Input> {
    let b = monitors::bounds(items.iter().map(|i| i.1)).context("nenhum monitor")?;
    if b.width > 8192 || b.height > 8192 {
        bail!(
            "o quadro combinado teria {}x{}, acima do limite dos codificadores (8192). \
             Use arquivos separados ou reorganize os monitores",
            b.width,
            b.height
        );
    }
    let items = items.into_iter().map(|(source, r)| Placed { source, x: r.x - b.x, y: r.y - b.y }).collect();
    Ok(Input::Combined { items, width: b.width & !1, height: b.height & !1 })
}

pub fn build(
    s: &Settings,
    session: Session,
    encoder: &Encoder,
    #[cfg(target_os = "linux")] cast: Option<&rustclipper_platform::portal::ScreenCast>,
) -> Result<Vec<Target>> {
    let audio = audio_plan(s);
    let picked = inputs(
        s,
        session,
        #[cfg(target_os = "linux")]
        cast,
    )?;
    let target = |p: Picked| Target {
        key: p.key,
        label: p.label,
        spec: CaptureSpec {
            input: p.input,
            crop: p.crop,
            cursor: s.capture.cursor,
            video: s.video.clone(),
            encoder: encoder.clone(),
            audio: audio.clone(),
        },
    };
    Ok(picked.into_iter().map(target).collect())
}

/// Fontes escolhidas, uma por arquivo gerado. Nunca vem vazia.
pub fn inputs(
    s: &Settings,
    session: Session,
    #[cfg(target_os = "linux")] cast: Option<&rustclipper_platform::portal::ScreenCast>,
) -> Result<Vec<Picked>> {
    if session == Session::Headless {
        bail!("nenhuma sessão gráfica encontrada");
    }
    let target =
        |key: &str, label: String, input: Input, crop| Picked { key: key.into(), label, input, crop };

    #[cfg(target_os = "linux")]
    if session == Session::Wayland {
        let cast = cast.context("captura não autorizada")?;
        let source = |i: usize| Source::PipeWire {
            fd: cast.fd(),
            node: cast.streams[i].node,
            size: cast.streams[i].size,
        };
        let label = |i: usize| format!("Monitor-{}", i + 1);
        return match s.capture.mode {
            SourceMode::Monitor | SourceMode::Window => {
                Ok(vec![target("main", label(0), Input::Single(source(0)), None)])
            }
            SourceMode::Region => {
                let (w, h) = cast.streams[0].size.context("o portal não informou o tamanho da tela")?;
                let r = clamp_region(s.capture.region, w, h)?;
                Ok(vec![target("main", label(0), Input::Single(source(0)), Some(r))])
            }
            SourceMode::SeparateMonitors => Ok((0..cast.streams.len())
                .map(|i| target(&format!("s{i}"), label(i), Input::Single(source(i)), None))
                .collect()),
            SourceMode::CombinedMonitors => {
                let mut x = 0;
                let mut items = vec![];
                for (i, st) in cast.streams.iter().enumerate() {
                    let (w, h) = st.size.context("o portal não informou o tamanho da tela")?;
                    let (px, py) = st.position.unwrap_or((x, 0));
                    x += w as i32;
                    items.push((source(i), Rect { x: px, y: py, width: w, height: h }));
                }
                Ok(vec![target("main", "Monitors".into(), combine(items)?, None)])
            }
        };
    }

    if s.capture.mode == SourceMode::Window {
        let id = s.capture.window.context("nenhuma janela escolhida")?;
        let list = rustclipper_platform::windows_list::list()?;
        let w = list.iter().find(|w| w.handle == id).context("a janela escolhida não está aberta")?;
        let source = match session {
            Session::Windows => Source::WinWindow { handle: id, size: (w.width, w.height) },
            _ => Source::X11Window(id),
        };
        return Ok(vec![target("main", w.title.clone(), Input::Single(source), None)]);
    }

    let picked = chosen(s, &monitors::list()?)?;
    let Some(first) = picked.first() else { bail!("nenhum monitor detectado") };
    Ok(match s.capture.mode {
        SourceMode::SeparateMonitors => picked
            .iter()
            .map(|m| target(&m.id, m.id.clone(), Input::Single(monitor_source(session, m, None)), None))
            .collect(),
        SourceMode::CombinedMonitors => {
            let items: Vec<_> = picked
                .iter()
                .map(|m| {
                    let mut r = m.rect();
                    if let Some((x, y)) = s.capture.layout.get(&m.id) {
                        (r.x, r.y) = (*x, *y);
                    }
                    (monitor_source(session, m, None), r)
                })
                .collect();
            vec![target("main", "Monitors".into(), combine(items)?, None)]
        }
        SourceMode::Region => {
            let r = clamp_region(s.capture.region, first.width, first.height)?;
            vec![target(
                "main",
                first.id.clone(),
                Input::Single(monitor_source(session, first, Some(r))),
                None,
            )]
        }
        _ => {
            vec![target("main", first.id.clone(), Input::Single(monitor_source(session, first, None)), None)]
        }
    })
}

/// Fonte de uma captura de tela única (X11 e Windows).
pub fn still(s: &Settings, session: Session) -> Result<Source> {
    if session == Session::Headless {
        bail!("nenhuma sessão gráfica encontrada");
    }
    if s.capture.mode == SourceMode::Window {
        let id = s.capture.window.context("nenhuma janela escolhida")?;
        let list = rustclipper_platform::windows_list::list()?;
        let w = list.iter().find(|w| w.handle == id).context("a janela escolhida não está aberta")?;
        return Ok(match session {
            Session::Windows => Source::WinWindow { handle: id, size: (w.width, w.height) },
            _ => Source::X11Window(id),
        });
    }
    let picked = chosen(s, &monitors::list()?)?;
    let m = picked.first().context("nenhum monitor detectado")?;
    let crop = match s.capture.mode {
        SourceMode::Region => Some(clamp_region(s.capture.region, m.width, m.height)?),
        _ => None,
    };
    if s.capture.mode == SourceMode::CombinedMonitors && session == Session::X11 {
        let b = monitors::bounds(picked.iter().map(Monitor::rect)).context("nenhum monitor")?;
        return Ok(Source::X11Region(b));
    }
    Ok(monitor_source(session, m, crop))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: &str, x: i32, primary: bool) -> Monitor {
        Monitor {
            id: id.into(),
            name: id.into(),
            manufacturer: None,
            x,
            y: 0,
            width: 1920,
            height: 1080,
            native: None,
            refresh_hz: 60.0,
            scale: 1.0,
            portrait: false,
            primary,
            hdr: None,
            handle: 0,
        }
    }

    #[test]
    fn never_switches_monitor_silently() {
        let all = [monitor("A", 0, false), monitor("B", 1920, true)];
        let mut s = Settings::default();
        assert_eq!(chosen(&s, &all).unwrap()[0].id, "B");
        s.capture.monitors = vec!["C".into()];
        assert!(chosen(&s, &all).is_err());
        s.capture.monitors = vec!["A".into(), "B".into()];
        assert_eq!(chosen(&s, &all).unwrap().len(), 1);
        s.capture.mode = SourceMode::SeparateMonitors;
        assert_eq!(chosen(&s, &all).unwrap().len(), 2);
    }

    #[test]
    fn combined_layout_is_normalized_and_limited() {
        let r = |x, y, width, height| Rect { x, y, width, height };
        let src = |r| (Source::X11Region(r), r);
        let i = combine(vec![src(r(-1080, -200, 1080, 1920)), src(r(0, 0, 2560, 1440))]).unwrap();
        let Input::Combined { items, width, height } = i else { panic!() };
        assert_eq!((width, height), (3640, 1920));
        assert_eq!((items[0].x, items[0].y, items[1].x, items[1].y), (0, 0, 1080, 200));
        assert!(combine(vec![src(r(0, 0, 5120, 1440)), src(r(5120, 0, 5120, 1440))]).is_err());
    }

    #[test]
    fn region_stays_inside() {
        let r = clamp_region(Rect { x: 1800, y: -5, width: 801, height: 300 }, 1920, 1080).unwrap();
        assert_eq!(r, Rect { x: 1800, y: 0, width: 120, height: 300 });
        assert!(clamp_region(Rect::default(), 1920, 1080).is_err());
    }
}
