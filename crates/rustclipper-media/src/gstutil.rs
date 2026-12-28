use anyhow::{Context, Result, anyhow, bail};
use gst::prelude::*;
use rustclipper_core::dirs::AppDirs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Inicializa o GStreamer uma única vez. Em pacotes portáteis, usa os plugins
/// distribuídos junto com o executável.
pub fn init() -> Result<()> {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| {
        let vars = bundled();
        for (k, v) in &vars {
            // SAFETY: executado uma única vez, no começo de `main`, antes de
            // qualquer outra thread do programa ler o ambiente.
            unsafe { std::env::set_var(k, v) };
        }
        let r = gst::init().map_err(|e| e.to_string());
        for (k, _) in &vars {
            // Programas abertos por este não podem herdar os plugins daqui.
            // SAFETY: ainda antes de o programa criar as próprias threads.
            unsafe { std::env::remove_var(k) };
        }
        r
    })
    .clone()
    .map_err(|e| anyhow!("GStreamer: {e}"))
}

/// Variáveis que fazem o GStreamer usar só os plugins do pacote.
fn bundled() -> Vec<(&'static str, PathBuf)> {
    const PLUGINS: &str = "GST_PLUGIN_SYSTEM_PATH_1_0";
    let exe = std::env::current_exe().unwrap_or_default();
    let Some(dir) = exe.parent().filter(|_| std::env::var_os(PLUGINS).is_none()) else { return vec![] };
    if cfg!(windows) {
        let plugins = dir.join("gstreamer-1.0");
        return if plugins.is_dir() { vec![(PLUGINS, plugins)] } else { vec![] };
    }
    // AppImage: ao lado de usr/bin.
    let own = dir.with_file_name("lib").join("rustclipper");
    let plugins = own.join("gstreamer-1.0");
    if !plugins.is_dir() {
        return vec![];
    }
    let mut v = vec![(PLUGINS, plugins), ("GST_PLUGIN_SCANNER_1_0", own.join("gst-plugin-scanner"))];
    // O índice padrão é o do sistema, com outros plugins.
    if let Ok(d) = AppDirs::current()
        && d.create().is_ok()
    {
        v.push(("GST_REGISTRY_1_0", d.cache.join("gstreamer.registry")));
    }
    v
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
    let parsed = gst::parse::launch(desc).with_context(|| format!("pipeline inválido: {desc}"))?;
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
    bin.by_name(name).and_then(|e| e.downcast::<T>().ok()).with_context(|| format!("elemento {name} ausente"))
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
