//! Captura de tela: de onde vem a imagem, a escolha da área e o arquivo.
//!
//! A imagem sai da captura que já estiver aberta; sem ela, de uma leitura
//! única da fonte. Em nenhum caso a gravação é reiniciada.

use crate::protocol::{Shot, ShotArea};
use crate::sources;
use anyhow::{Context, Result, anyhow, bail};
use parking_lot::Mutex;
use rustclipper_core::i18n::tr;
use rustclipper_core::naming::{self, NameContext};
use rustclipper_core::process;
use rustclipper_core::settings::{ImageFormat, Rect, Settings, ShotOutput, SourceMode};
use rustclipper_media::capture::Input;
use rustclipper_media::frames::Frame;
use rustclipper_media::info::MediaInfo;
use rustclipper_media::screenshot::{self, ShotPoint};
use rustclipper_platform::Session;
use rustclipper_platform::monitors::{self, Monitor};
#[cfg(target_os = "linux")]
use rustclipper_platform::portal::{self, ScreenCast};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Child, Command as Process, Stdio};
#[cfg(target_os = "linux")]
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Um caminho para obter a imagem. São tentados em ordem.
pub(crate) enum Way {
    /// Frame da captura em andamento.
    Session(ShotPoint),
    /// Leitura única da fonte.
    Source(Input, Option<Rect>),
    /// Todos os monitores, lidos um a um.
    Desktop(Vec<(Input, Rect)>),
    /// Sessão do portal já autorizada, sem captura em andamento.
    #[cfg(target_os = "linux")]
    Cast(Arc<ScreenCast>, Settings),
    /// Pedido de imagem ao portal, que devolve a área de trabalho inteira.
    #[cfg(target_os = "linux")]
    Portal(Option<Place>),
    /// Abre a fonte das gravações com a permissão guardada, só por um frame.
    #[cfg(target_os = "linux")]
    Permission(PathBuf, Settings),
}

impl Way {
    fn name(&self) -> &'static str {
        match self {
            Self::Session(_) => "captura em andamento",
            Self::Source(..) | Self::Desktop(_) => "leitura única",
            #[cfg(target_os = "linux")]
            Self::Cast(..) => "sessão autorizada",
            #[cfg(target_os = "linux")]
            Self::Portal(_) => "portal de imagem",
            #[cfg(target_os = "linux")]
            Self::Permission(..) => "portal de vídeo",
        }
    }
}

/// Um monitor dentro da área de trabalho.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Place {
    pub area: Rect,
    pub desktop: Rect,
}

impl Place {
    /// Onde o monitor está em uma imagem da área de trabalho inteira. `None`
    /// quando a imagem não corresponde à disposição conhecida: nesse caso
    /// qualquer recorte seria um palpite.
    fn within(&self, (w, h): (u32, u32)) -> Option<Rect> {
        let d = self.desktop;
        if d.width == 0 || d.height == 0 {
            return None;
        }
        let (kx, ky) = (w as f64 / d.width as f64, h as f64 / d.height as f64);
        if (kx / ky - 1.0).abs() > 0.005 {
            return None;
        }
        let at = |v: i32, k: f64| (v as f64 * k).round() as i32;
        let (x0, y0) = (at(self.area.x - d.x, kx), at(self.area.y - d.y, ky));
        let x1 = at(self.area.x - d.x + self.area.width as i32, kx);
        let y1 = at(self.area.y - d.y + self.area.height as i32, ky);
        Some(Rect { x: x0, y: y0, width: (x1 - x0).max(0) as u32, height: (y1 - y0).max(0) as u32 })
    }
}

/// Encontra um monitor pelo identificador ou pelo número, a partir de 1.
pub(crate) fn find<'a>(all: &'a [Monitor], wanted: &str) -> Result<&'a Monitor> {
    all.iter()
        .find(|m| m.id == wanted)
        .or_else(|| wanted.parse::<usize>().ok().and_then(|n| all.get(n.checked_sub(1)?)))
        .with_context(|| tr("error.monitor_missing").replace("{monitor}", wanted))
}

/// O que o motor sabe no instante do pedido.
pub(crate) struct Situation<'a> {
    pub settings: &'a Settings,
    pub session: Session,
    /// Configuração, identificação e fonte de cada saída em andamento.
    pub active: Option<&'a Settings>,
    pub outputs: Vec<(String, ShotPoint)>,
    #[cfg(target_os = "linux")]
    pub cast: Option<Arc<ScreenCast>>,
    #[cfg(target_os = "linux")]
    pub token: PathBuf,
    /// Tela escolhida na última autorização, em coordenadas da área de trabalho.
    #[cfg(target_os = "linux")]
    pub last: Option<Rect>,
}

/// Monitor inteiro em vez da janela ou da região das gravações.
fn whole(s: &Settings) -> Settings {
    let mut s = s.clone();
    s.capture.mode = SourceMode::Monitor;
    s
}

pub(crate) fn ways(shot: &Shot, now: Situation) -> Result<Vec<Way>> {
    match now.session {
        Session::Headless => bail!(tr("error.no_session")),
        #[cfg(target_os = "linux")]
        Session::Wayland => wayland(shot, now),
        _ => direct(shot, now),
    }
}

/// X11 e Windows: as fontes podem ser lidas a qualquer momento.
fn direct(shot: &Shot, mut now: Situation) -> Result<Vec<Way>> {
    let s = now.settings;
    let all = monitors::list()?;
    let monitor = shot.monitor.as_ref().or(match shot.area {
        ShotArea::Region => None,
        _ => s.screenshot.monitor.as_ref(),
    });
    if shot.area == ShotArea::Region && monitor.is_none() {
        let rects = all.iter().map(Monitor::rect);
        let b = monitors::bounds(rects).context(tr("error.no_monitor"))?;
        // Uma única leitura do X11 já traz todos os monitores.
        return Ok(vec![if now.session == Session::X11 {
            Way::Source(Input::Single(sources::desktop(b)), None)
        } else {
            let place = |m: &Monitor| Rect { x: m.x - b.x, y: m.y - b.y, ..m.rect() };
            Way::Desktop(
                all.iter()
                    .map(|m| (Input::Single(sources::monitor(now.session, m, None)), place(m)))
                    .collect(),
            )
        }]);
    }
    let picked = match monitor {
        Some(id) => Some(find(&all, id)?.clone()),
        None if shot.area == ShotArea::Source => None,
        None => sources::chosen(&whole(s), &all)?.into_iter().next(),
    };
    // A sessão em andamento só serve se mostrar a mesma tela, com a mesma
    // escolha de cursor.
    let mut ways = vec![];
    if let Some(a) = now.active.filter(|a| a.capture.cursor == s.screenshot.cursor) {
        let same = match &picked {
            None => (a.capture == s.capture && !now.outputs.is_empty()).then_some(0),
            Some(m) if matches!(a.capture.mode, SourceMode::Monitor | SourceMode::SeparateMonitors) => {
                now.outputs.iter().position(|(label, _)| *label == m.id)
            }
            _ => None,
        };
        ways.extend(same.map(|i| Way::Session(now.outputs.swap_remove(i).1)));
    }
    ways.push(match picked {
        Some(m) => Way::Source(Input::Single(sources::monitor(now.session, &m, None)), None),
        None => {
            #[cfg(target_os = "linux")]
            let p = sources::inputs(s, now.session, None)?.swap_remove(0);
            #[cfg(not(target_os = "linux"))]
            let p = sources::inputs(s, now.session)?.swap_remove(0);
            Way::Source(p.input, p.crop)
        }
    });
    Ok(ways)
}

/// Wayland: só o que o usuário autorizou, com o mínimo de novas perguntas.
#[cfg(target_os = "linux")]
fn wayland(shot: &Shot, now: Situation) -> Result<Vec<Way>> {
    let s = now.settings;
    let all = monitors::list().unwrap_or_default();
    let desktop = monitors::bounds(all.iter().map(Monitor::rect));
    let wanted = shot.monitor.as_ref().or(match shot.area {
        ShotArea::Region => None,
        _ => s.screenshot.monitor.as_ref(),
    });
    let mut ways = vec![];
    if let Some(id) = wanted {
        let m = find(&all, id)?;
        // Um fluxo é reconhecido pela posição que o portal informou.
        let streams = now.cast.iter().flat_map(|c| &c.streams);
        let i = streams.enumerate().find_map(|(i, st)| {
            let at = st.position.is_some_and(|p| p == (m.x, m.y));
            (at || all.len() == 1).then_some(i)
        });
        let separate = now
            .active
            .is_some_and(|a| matches!(a.capture.mode, SourceMode::Monitor | SourceMode::SeparateMonitors));
        if let Some(p) = i.filter(|_| separate).and_then(|i| now.outputs.get(i)) {
            ways.push(Way::Session(p.1.clone()));
        }
        ways.push(Way::Portal(desktop.map(|desktop| Place { area: m.rect(), desktop })));
        return Ok(ways);
    }
    let full = shot.area == ShotArea::Full;
    let s = if full { whole(s) } else { s.clone() };
    let same = now.active.is_some_and(|a| {
        !full || matches!(a.capture.mode, SourceMode::Monitor | SourceMode::SeparateMonitors)
    });
    let session = now.outputs.into_iter().next().filter(|_| same).map(|o| Way::Session(o.1));
    let place = now.last.zip(desktop).map(|(area, desktop)| Place { area, desktop });
    let screen = Way::Portal(place.filter(|_| all.len() > 1 && shot.area != ShotArea::Region));
    // O cursor já vem desenhado nos frames da sessão; quem não o quer na
    // imagem depende do portal.
    let clean = !s.capture.cursor || s.screenshot.cursor;
    let window = s.capture.mode == SourceMode::Window;
    match session {
        Some(session) if clean || window => ways.extend([session, screen]),
        Some(session) => ways.extend([screen, session]),
        None => {
            if let Some(c) = now.cast.filter(|_| !full && clean) {
                ways.push(Way::Cast(c, s.clone()));
            }
            // Só a autorização de vídeo sabe qual é a janela escolhida.
            let video = Way::Permission(now.token, s);
            ways.extend(if window { [video, screen] } else { [screen, video] });
        }
    }
    Ok(ways)
}

/// Uma autorização de cada vez: o token guardado só vale uma vez, e dois
/// pedidos simultâneos abririam dois diálogos.
#[cfg(target_os = "linux")]
pub(crate) fn authorize(
    file: &Path,
    (multiple, window, cursor): (bool, bool, bool),
    restore: bool,
) -> Result<ScreenCast> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let token = std::fs::read_to_string(file).ok().filter(|_| restore);
    let cast = portal::request(multiple, window, cursor, token)?;
    if let Some(t) = &cast.token
        && rustclipper_core::settings::write_atomic(file, t.as_bytes()).is_ok()
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
    }
    Ok(cast)
}

#[cfg(target_os = "linux")]
fn from_cast(c: &ScreenCast, s: &Settings, skip: u32) -> Result<Frame> {
    let p = sources::inputs(s, Session::Wayland, Some(c))?.swap_remove(0);
    screenshot::still(&p.input, p.crop, true, skip)
}

fn take(way: &Way, cursor: bool, skip: u32) -> Result<Frame> {
    match way {
        Way::Session(p) => p.frame(skip),
        Way::Source(input, crop) => screenshot::still(input, *crop, cursor, skip),
        Way::Desktop(items) => {
            let b = monitors::bounds(items.iter().map(|i| i.1)).context(tr("error.no_monitor"))?;
            let mut all = Frame::black(b.width, b.height);
            for (input, r) in items {
                all.paste(&screenshot::still(input, None, cursor, skip)?, r.x, r.y);
            }
            Ok(all)
        }
        #[cfg(target_os = "linux")]
        Way::Cast(c, s) => from_cast(c, s, skip),
        #[cfg(target_os = "linux")]
        Way::Portal(place) => {
            let raw = portal::screenshot()?;
            let frame = rustclipper_media::frames::Grabber::open(&raw, 0).and_then(|mut g| g.at(0, false));
            let _ = std::fs::remove_file(&raw);
            let frame = frame?;
            let Some(p) = place else { return Ok(frame) };
            let area = p.within((frame.width, frame.height)).context(tr("error.monitor_unknown"))?;
            frame.crop(area).context(tr("error.monitor_unknown"))
        }
        #[cfg(target_os = "linux")]
        Way::Permission(file, s) => {
            let several =
                matches!(s.capture.mode, SourceMode::SeparateMonitors | SourceMode::CombinedMonitors);
            let kind = (several, s.capture.mode == SourceMode::Window, s.capture.cursor);
            from_cast(&authorize(file, kind, true)?, s, skip)
        }
    }
}

/// A imagem pelo primeiro caminho que funcionar. `skip` descarta frames que
/// ainda podem mostrar um aviso recém-retirado da tela.
pub(crate) fn grab(ways: &[Way], cursor: bool, skip: u32) -> Result<Frame> {
    let mut error = None;
    for w in ways {
        let began = std::time::Instant::now();
        match take(w, cursor, skip) {
            Ok(f) => {
                let ms = began.elapsed().as_millis() as u64;
                tracing::info!(caminho = w.name(), ms, w = f.width, h = f.height, "imagem da tela");
                return Ok(f);
            }
            Err(e) => {
                tracing::warn!(caminho = w.name(), "imagem indisponível: {e:#}");
                // Uma recusa do usuário não é contornada por outro caminho.
                #[cfg(target_os = "linux")]
                if portal::was_denied(&e) {
                    return Err(anyhow!(tr("error.shot_denied")));
                }
                error.get_or_insert(e);
            }
        }
    }
    Err(error.unwrap_or_else(|| anyhow!(tr("error.no_session"))))
}

// ---- escolha da área -----------------------------------------------------

/// O que o processo da seleção recebe antes dos pixels RGBA.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pick {
    pub width: u32,
    pub height: u32,
    /// Onde a imagem está na área de trabalho; `None` quando o sistema não
    /// informa, e a seleção é feita em tela cheia em um monitor só.
    pub place: Option<Rect>,
    /// Monitores dentro da imagem, para escolher um deles.
    pub screens: Vec<(String, Rect)>,
    pub initial: Option<Rect>,
    /// Espera uma confirmação depois de soltar o mouse.
    pub confirm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Picked {
    Cancelled,
    /// Área em pixels da imagem. `copy` pede a área de transferência.
    Area {
        rect: Rect,
        copy: bool,
        save: bool,
    },
}

impl Pick {
    pub fn read(from: &mut impl Read) -> Result<(Self, Vec<u8>)> {
        let mut len = [0; 4];
        from.read_exact(&mut len)?;
        let mut head = vec![0; u32::from_le_bytes(len).min(1 << 20) as usize];
        from.read_exact(&mut head)?;
        let pick: Self = serde_json::from_slice(&head)?;
        let mut rgba = vec![0; pick.width as usize * pick.height as usize * 4];
        from.read_exact(&mut rgba)?;
        Ok((pick, rgba))
    }

    pub fn write(&self, rgba: &[u8], to: &mut impl Write) -> Result<()> {
        let head = serde_json::to_vec(self)?;
        to.write_all(&(head.len() as u32).to_le_bytes())?;
        to.write_all(&head)?;
        Ok(to.write_all(rgba)?)
    }
}

/// A janela de seleção, que existe em outro processo e uma de cada vez.
#[derive(Default)]
pub(crate) struct Selecting {
    child: Mutex<Option<Child>>,
    open: AtomicBool,
}

impl Selecting {
    pub fn is_open(&self) -> bool {
        self.open.load(Relaxed)
    }

    /// Fecha a janela, como se o usuário tivesse desistido.
    pub fn cancel(&self) {
        if let Some(c) = &mut *self.child.lock() {
            let _ = c.kill();
        }
    }

    /// Mostra a imagem congelada e espera a escolha. Os pixels vão direto para
    /// o outro processo, sem arquivos temporários.
    pub fn choose(&self, pick: &Pick, rgba: &[u8]) -> Result<Picked> {
        self.open.store(true, Relaxed);
        let r = self.run(pick, rgba);
        self.open.store(false, Relaxed);
        r
    }

    fn run(&self, pick: &Pick, rgba: &[u8]) -> Result<Picked> {
        #[cfg(windows)]
        rustclipper_platform::allow_foreground();
        let mut c = Process::new(process::current_exe()?);
        c.arg("select-region").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = c.spawn().context(tr("error.region_window"))?;
        let (to, from) = (child.stdin.take(), child.stdout.take());
        *self.child.lock() = Some(child);
        let mut text = String::new();
        // Se a janela fechar no meio do envio, o resultado abaixo diz por quê.
        let sent = to.map(|mut to| pick.write(rgba, &mut to));
        if let Some(mut from) = from {
            from.read_to_string(&mut text)?;
        }
        let status = self.child.lock().take().map(|mut c| c.wait()).transpose()?;
        if let Some(line) = text.lines().last() {
            return Ok(serde_json::from_str(line)?);
        }
        tracing::error!(?status, ?sent, "a janela de seleção falhou");
        bail!(tr("error.region_window"))
    }
}

/// Monitores dentro de uma imagem da área de trabalho.
pub(crate) fn screens(all: &[Monitor], size: (u32, u32)) -> Vec<(String, Rect)> {
    let Some(desktop) = monitors::bounds(all.iter().map(Monitor::rect)) else { return vec![] };
    if all.len() < 2 {
        return vec![];
    }
    all.iter().filter_map(|m| Some((m.label(), Place { area: m.rect(), desktop }.within(size)?))).collect()
}

// ---- gravação do arquivo -------------------------------------------------

/// Destino e formato, resolvidos no instante do pedido.
pub(crate) struct Target {
    pub dir: PathBuf,
    pub template: String,
    pub ctx: NameContext,
    pub format: ImageFormat,
    pub quality: u32,
    pub output: ShotOutput,
}

/// O que de fato aconteceu com a imagem.
pub(crate) struct Taken {
    pub size: (u32, u32),
    pub region: bool,
    pub file: Option<(PathBuf, MediaInfo)>,
    pub copied: bool,
    /// O arquivo foi salvo, mas a cópia falhou.
    pub warning: Option<String>,
}

/// Imagem pronta, esperando a gravação em disco.
pub(crate) fn save(frame: &Frame, t: &Target) -> Result<(PathBuf, MediaInfo)> {
    let mut ctx = t.ctx.clone();
    ctx.resolution = Some((frame.width, frame.height));
    let out = naming::reserve(&t.dir, &t.template, &ctx, t.format.ext())
        .with_context(|| format!("criando arquivo em {}", t.dir.display()))?;
    let done = screenshot::save_frame(frame, t.format, t.quality, &out)
        .and_then(|()| rustclipper_media::info::read(&out).context("a imagem gerada é inválida"))
        .and_then(|i| match (i.width, i.height) == (frame.width, frame.height) {
            true => Ok(i),
            false => bail!("a imagem gerada tem outro tamanho"),
        });
    // Uma falha não deixa um arquivo vazio para trás.
    if done.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    Ok((out, done?))
}

/// Área de transferência do motor. No X11 e no Wayland, quem copia precisa
/// continuar vivo para entregar a imagem.
#[derive(Default)]
pub(crate) struct Clipboard(Option<arboard::Clipboard>);

impl Clipboard {
    pub fn put(&mut self, f: &Frame) -> Result<()> {
        if self.0.is_none() {
            self.0 = Some(arboard::Clipboard::new()?);
        }
        let image = arboard::ImageData {
            width: f.width as usize,
            height: f.height as usize,
            bytes: (&f.rgba).into(),
        };
        let r = self.0.as_mut().map_or(Ok(()), |c| c.set_image(image));
        if r.is_err() {
            // A conexão pode ter caído; a próxima cópia abre outra.
            self.0 = None;
        }
        Ok(r?)
    }
}

pub(crate) fn deliver(frame: &Frame, t: &Target, region: bool, clipboard: &mut Clipboard) -> Result<Taken> {
    let mut taken =
        Taken { size: (frame.width, frame.height), region, file: None, copied: false, warning: None };
    if t.output != ShotOutput::Copy {
        taken.file = Some(save(frame, t)?);
    }
    if t.output != ShotOutput::Save {
        match clipboard.put(frame) {
            Ok(()) => taken.copied = true,
            Err(e) if taken.file.is_some() => taken.warning = Some(format!("{e:#}")),
            Err(e) => return Err(e.context(tr("error.copy_image"))),
        }
    }
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect { x, y, width, height }
    }

    fn monitor(id: &str, area: Rect) -> Monitor {
        Monitor {
            id: id.into(),
            name: id.into(),
            manufacturer: None,
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            native: None,
            refresh_hz: 60.0,
            scale: 1.0,
            portrait: false,
            primary: area.x == 0,
            hdr: None,
            handle: 0,
        }
    }

    #[test]
    fn a_monitor_is_located_only_when_the_geometry_matches() {
        // Um vertical à esquerda e acima de um 2560x1440.
        let (side, main) = (r(-1080, -200, 1080, 1920), r(0, 0, 2560, 1440));
        let desktop = monitors::bounds([side, main]).unwrap();
        let p = |area| Place { area, desktop };
        assert_eq!(p(main).within((3640, 1920)), Some(r(1080, 200, 2560, 1440)));
        assert_eq!(p(side).within((3640, 1920)), Some(r(0, 0, 1080, 1920)));
        // Escala de 125 %: a imagem tem mais pixels que as coordenadas.
        assert_eq!(p(main).within((4550, 2400)), Some(r(1350, 250, 3200, 1800)));
        assert_eq!(p(main).within((2560, 1440)), None, "é outra disposição");
        assert_eq!(screens(&[monitor("A", side), monitor("B", main)], (3640, 1920)).len(), 2);
        assert!(screens(&[monitor("A", main)], (2560, 1440)).is_empty(), "nada a escolher");
    }

    #[test]
    fn monitors_are_chosen_by_name_or_number() {
        let all = [monitor("DP-1", r(0, 0, 10, 10)), monitor("HDMI-A-1", r(10, 0, 10, 10))];
        assert_eq!(find(&all, "HDMI-A-1").unwrap().id, "HDMI-A-1");
        assert_eq!(find(&all, "1").unwrap().id, "DP-1");
        assert!(find(&all, "0").is_err() && find(&all, "3").is_err() && find(&all, "DP-9").is_err());
    }

    #[test]
    fn the_frozen_image_travels_intact() {
        let pick = Pick {
            width: 3,
            height: 2,
            place: Some(r(-5, 7, 3, 2)),
            screens: vec![("A".into(), r(0, 0, 3, 2))],
            initial: None,
            confirm: true,
        };
        let rgba: Vec<u8> = (0..24).collect();
        let mut wire = vec![];
        pick.write(&rgba, &mut wire).unwrap();
        let (back, pixels) = Pick::read(&mut wire.as_slice()).unwrap();
        assert_eq!((back.place, back.screens.len(), pixels), (pick.place, 1, rgba));
        assert!(Pick::read(&mut &wire[..wire.len() - 1]).is_err());
    }

    #[test]
    fn repeated_shots_never_overwrite_and_failures_leave_nothing() {
        rustclipper_media::init().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let ctx = NameContext {
            game: "Área de trabalho".into(),
            when: chrono::Local::now(),
            kind: rustclipper_core::naming::MediaKind::Screenshot,
            resolution: None,
            fps: None,
            monitor: None,
            duration_secs: None,
        };
        let mut t = Target {
            dir: dir.path().join("x"),
            template: "{date}_{time}_{resolution}".into(),
            ctx,
            format: ImageFormat::Png,
            quality: 90,
            output: ShotOutput::Save,
        };
        let f = Frame::black(321, 123);
        for format in ImageFormat::ALL.iter().copied() {
            t.format = format;
            for _ in 0..4 {
                let got = deliver(&f, &t, false, &mut Clipboard::default()).unwrap();
                let (path, info) = got.file.unwrap();
                assert_eq!((info.width, info.height), (321, 123));
                assert!(std::fs::metadata(&path).unwrap().len() > 0);
            }
        }
        assert_eq!(std::fs::read_dir(&t.dir).unwrap().count(), 12);
        let broken = Frame { rgba: vec![0; 10], ..f };
        assert!(save(&broken, &t).is_err());
        assert_eq!(std::fs::read_dir(&t.dir).unwrap().count(), 12, "sem arquivo vazio");
    }
}
