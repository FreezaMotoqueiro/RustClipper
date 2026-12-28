//! Superfície do protocolo Layer Shell, sem foco e com a região de entrada
//! vazia. Compositores sem ele, como o GNOME, ficam com os avisos do sistema.

use super::{Backend, Canvas, Look};
use anyhow::{Context, Result, bail};
use rustclipper_core::settings::Corner;
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, FromRawFd};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

struct Screen {
    output: WlOutput,
    name: Option<String>,
    scale: i32,
}

#[derive(Default)]
struct State {
    screens: Vec<Screen>,
    configured: bool,
    closed: bool,
}

struct Shown {
    surface: WlSurface,
    layer: ZwlrLayerSurfaceV1,
    key: (Corner, Option<String>, u32, u32),
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.layer.destroy();
        self.surface.destroy();
    }
}

pub(super) struct Window {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    compositor: WlCompositor,
    shm: WlShm,
    shell: ZwlrLayerShellV1,
    shown: Option<Shown>,
}

impl Window {
    pub fn open() -> Result<Self> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let qh = queue.handle();
        let shell = globals.bind(&qh, 1..=4, ()).context("o compositor não oferece Layer Shell")?;
        let compositor = globals.bind(&qh, 4..=6, ())?;
        let shm = globals.bind(&qh, 1..=1, ())?;
        let mut state = State::default();
        for g in globals.contents().clone_list() {
            if g.interface == WlOutput::interface().name && g.version >= 2 {
                let output = globals.registry().bind(g.name, g.version.min(4), &qh, ());
                state.screens.push(Screen { output, name: None, scale: 1 });
            }
        }
        queue.roundtrip(&mut state)?;
        Ok(Self { connection, queue, state, compositor, shm, shell, shown: None })
    }

    fn screen(&self, look: &Look) -> Option<&Screen> {
        let id = &look.monitor.as_ref()?.id;
        self.state.screens.iter().find(|s| s.name.as_ref() == Some(id))
    }

    /// Cria a superfície e espera o compositor aceitar o tamanho.
    fn create(&mut self, look: &Look, size: (u32, u32)) -> Result<Shown> {
        let qh = self.queue.handle();
        let surface = self.compositor.create_surface(&qh, ());
        // Sem o monitor pedido, o compositor escolhe o que está em uso.
        let screen = self.screen(look);
        let (name, output) = (screen.and_then(|s| s.name.clone()), screen.map(|s| &s.output));
        let layer =
            self.shell.get_layer_surface(&surface, output, Layer::Overlay, "notification".into(), &qh, ());
        let shown = Shown { surface, layer, key: (look.corner, name, size.0, size.1) };
        let l = &shown.layer;
        l.set_size(size.0, size.1);
        l.set_anchor(match look.corner {
            Corner::TopLeft => Anchor::Top | Anchor::Left,
            Corner::TopCenter => Anchor::Top,
            Corner::TopRight => Anchor::Top | Anchor::Right,
            Corner::BottomLeft => Anchor::Bottom | Anchor::Left,
            Corner::BottomCenter => Anchor::Bottom,
            Corner::BottomRight => Anchor::Bottom | Anchor::Right,
        });
        l.set_keyboard_interactivity(KeyboardInteractivity::None);
        let nothing = self.compositor.create_region(&qh, ());
        shown.surface.set_input_region(Some(&nothing));
        nothing.destroy();
        shown.surface.commit();
        (self.state.configured, self.state.closed) = (false, false);
        for _ in 0..5 {
            self.queue.roundtrip(&mut self.state)?;
            if self.state.configured || self.state.closed {
                break;
            }
        }
        if !self.state.configured || self.state.closed {
            bail!("o compositor recusou o aviso");
        }
        Ok(shown)
    }

    fn buffer(&self, canvas: &Canvas) -> Result<WlBuffer> {
        // SAFETY: o nome termina em zero e o descritor devolvido só é usado
        // pelo `File`, que o fecha.
        let fd = unsafe { libc::memfd_create(c"rustclipper-aviso".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: `fd` acabou de ser criado e não tem outro dono.
        let mut file = unsafe { File::from_raw_fd(fd) };
        file.write_all(&canvas.pixels)?;
        let qh = self.queue.handle();
        let pool = self.shm.create_pool(file.as_fd(), canvas.pixels.len() as i32, &qh, ());
        let (w, h) = (canvas.width as i32, canvas.height as i32);
        let b = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, &qh, ());
        // A memória continua viva até o buffer ser liberado.
        pool.destroy();
        Ok(b)
    }
}

impl Backend for Window {
    fn scale(&mut self, look: &Look) -> f64 {
        let any = || self.state.screens.iter().map(|s| s.scale).max();
        self.screen(look).map(|s| s.scale).or_else(any).unwrap_or(1).max(1) as f64
    }

    fn present(&mut self, canvas: &Canvas, look: &Look) -> Result<()> {
        let k = (canvas.scale as u32).max(1);
        // O protocolo exige múltiplos exatos da escala.
        let size = (canvas.width / k, canvas.height / k);
        let name = self.screen(look).and_then(|s| s.name.clone());
        let key = (look.corner, name, size.0, size.1);
        if self.state.closed || self.shown.as_ref().is_none_or(|s| s.key != key) {
            self.shown = None;
            self.shown = Some(self.create(look, size)?);
        }
        let buffer = self.buffer(canvas)?;
        let Some(s) = &self.shown else { return Ok(()) };
        s.surface.set_buffer_scale(k as i32);
        s.surface.attach(Some(&buffer), 0, 0);
        s.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        s.surface.commit();
        self.connection.flush()?;
        Ok(())
    }

    fn hide(&mut self) -> Result<()> {
        if self.shown.take().is_some() {
            self.queue.roundtrip(&mut self.state)?;
        }
        Ok(())
    }

    fn pump(&mut self) -> Result<()> {
        // Também percebe uma conexão encerrada pelo compositor.
        self.queue.roundtrip(&mut self.state)?;
        Ok(())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.shown = None;
        let _ = self.connection.flush();
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(s: &mut Self, o: &WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(screen) = s.screens.iter_mut().find(|x| x.output == *o) else { return };
        match e {
            wl_output::Event::Name { name } => screen.name = Some(name),
            wl_output::Event::Scale { factor } => screen.scale = factor,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        s: &mut Self,
        l: &ZwlrLayerSurfaceV1,
        e: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                l.ack_configure(serial);
                s.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => s.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, ()> for State {
    fn event(_: &mut Self, b: &WlBuffer, e: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            b.destroy();
        }
    }
}

delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore ZwlrLayerShellV1);
delegate_noop!(State: ignore wayland_client::protocol::wl_region::WlRegion);
delegate_noop!(State: ignore wayland_client::protocol::wl_shm_pool::WlShmPool);
