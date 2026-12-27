use anyhow::{Context, Result, anyhow, bail};
use gst::prelude::*;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Inicializa o GStreamer uma única vez. Em pacotes portáteis, usa os plugins
/// distribuídos ao lado do executável.
pub fn init() -> Result<()> {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| {
        if let Some(dir) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf()))
        {
            let bundled = dir.join("gstreamer-1.0");
            if bundled.is_dir() && std::env::var_os("GST_PLUGIN_SYSTEM_PATH_1_0").is_none() {
                // SAFETY: executado uma única vez, no começo de `main`, antes
                // de qualquer outra thread do programa ler o ambiente.
                unsafe { std::env::set_var("GST_PLUGIN_SYSTEM_PATH_1_0", &bundled) };
            }
        }
        gst::init().map_err(|e| e.to_string())
    })
    .clone()
    .map_err(|e| anyhow!("GStreamer: {e}"))
}

pub fn version() -> String {
    gst::version_string().to_string()
}

pub fn has(factory: &str) -> bool {
    gst::ElementFactory::find(factory).is_some()
}

pub fn first_available<'a>(names: &[&'a str]) -> Option<&'a str> {
    names.iter().copied().find(|n| has(n))
}

/// Componentes sem os quais o aplicativo não grava nesta plataforma.
pub fn missing_components() -> Vec<String> {
    let mut need = vec!["videorate", "videoconvertscale", "h264parse", "matroskamux", "mp4mux"];
    need.extend(["audiomixer", "audioresample", "level", "playbin", "parsebin"]);
    if cfg!(windows) {
        need.extend(["d3d11screencapturesrc", "d3d11convert", "wasapi2src"]);
    } else {
        need.extend(["pipewiresrc", "ximagesrc", "pulsesrc"]);
    }
    need.into_iter().filter(|n| !has(n)).map(String::from).collect()
}

/// Instante atual no mesmo relógio dos pacotes capturados, em nanossegundos.
pub fn clock_now() -> i64 {
    gst::SystemClock::obtain().time().nseconds() as i64
}

pub fn launch(desc: &str) -> Result<gst::Pipeline> {
    tracing::debug!(pipeline = desc, "criando pipeline");
    let parsed =
        gst::parse::launch(desc).with_context(|| format!("pipeline inválido: {desc}"))?;
    match parsed.downcast::<gst::Pipeline>() {
        Ok(p) => Ok(p),
        // Uma descrição com um único elemento devolve o próprio elemento.
        Err(element) => {
            let p = gst::Pipeline::new();
            p.add(&element)?;
            Ok(p)
        }
    }
}

pub fn child<T: IsA<gst::Element>>(bin: &impl IsA<gst::Bin>, name: &str) -> Result<T> {
    bin.by_name(name)
        .and_then(|e| e.downcast::<T>().ok())
        .with_context(|| format!("elemento {name} ausente"))
}

/// Define uma propriedade apenas se ela existir e aceitar o valor. Cada
/// fabricante expõe um conjunto diferente de parâmetros.
pub fn try_set(el: &gst::Element, name: &str, value: &str) -> bool {
    let Some(spec) = el.find_property(name) else { return false };
    if !spec.flags().contains(gst::glib::ParamFlags::WRITABLE) {
        return false;
    }
    match gst::glib::Value::deserialize_with_pspec(value, &spec) {
        Ok(v) => {
            el.set_property_from_value(name, &v);
            true
        }
        Err(_) => {
            tracing::debug!(element = %el.name(), name, value, "valor recusado");
            false
        }
    }
}

pub fn describe_error(e: &gst::message::Error) -> String {
    let src = e.src().map(|s| s.name().to_string()).unwrap_or_default();
    match e.debug() {
        Some(d) => format!("{src}: {} ({})", e.error(), d.lines().last().unwrap_or_default()),
        None => format!("{src}: {}", e.error()),
    }
}

/// Encerra o pipeline quando sai de escopo, inclusive em erros antecipados.
pub struct Owned(pub gst::Pipeline);

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

impl std::ops::Deref for Owned {
    type Target = gst::Pipeline;
    fn deref(&self) -> &gst::Pipeline {
        &self.0
    }
}

/// Espera a mudança de estado terminar, informando o erro do barramento.
pub fn settle(p: &gst::Pipeline, state: gst::State, timeout: Duration) -> Result<()> {
    if p.set_state(state).is_err() {
        bail!("{}", bus_error(p).unwrap_or_else(|| "o pipeline não iniciou".into()));
    }
    let limit = Instant::now() + timeout;
    loop {
        if let Some(e) = bus_error(p) {
            bail!("{e}");
        }
        let (r, _, _) = p.state(gst::ClockTime::from_mseconds(20));
        match r {
            Ok(gst::StateChangeSuccess::Async) => {}
            Ok(_) => return Ok(()),
            Err(_) => bail!("{}", bus_error(p).unwrap_or_else(|| "o pipeline falhou".into())),
        }
        if Instant::now() > limit {
            bail!("tempo esgotado ao abrir a mídia");
        }
    }
}

pub fn bus_error(p: &gst::Pipeline) -> Option<String> {
    let msg = p.bus()?.pop_filtered(&[gst::MessageType::Error])?;
    match msg.view() {
        gst::MessageView::Error(e) => Some(describe_error(e)),
        _ => None,
    }
}

pub fn file_uri(path: &Path) -> Result<String> {
    let abs = std::path::absolute(path)?;
    Ok(gst::glib::filename_to_uri(abs, None)?.to_string())
}

pub fn even(v: u32) -> u32 {
    (v & !1).max(2)
}
