//! Janela do X11 fora do controle do gerenciador: sem foco, sem barra de
//! tarefas e com a região de entrada vazia.

use super::{Backend, Canvas, Look, origin};
use crate::monitors::{self, Monitor};
use anyhow::{Context, Result};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub(super) struct Window {
    c: RustConnection,
    depth: u8,
    /// Há um compositor para misturar a transparência com a tela.
    blended: bool,
    window: u32,
    gc: u32,
    size: (u32, u32),
}

impl Window {
    pub fn open() -> Result<Self> {
        let (c, number) = x11rb::connect(None)?;
        let screen = c.setup().roots.get(number).context("tela do X11")?.clone();
        // Sem a extensão, a janela roubaria cliques: melhor não abrir.
        c.shape_query_version()?.reply().context("o X11 não tem regiões de entrada")?;
        let manager = c.intern_atom(false, format!("_NET_WM_CM_S{number}").as_bytes())?.reply()?.atom;
        let composited = c.get_selection_owner(manager)?.reply()?.owner != x11rb::NONE;
        let argb =
            screen.allowed_depths.iter().find(|d| d.depth == 32).and_then(|d| {
                d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR).map(|v| v.visual_id)
            });
        let blended = composited && argb.is_some();
        let (depth, visual) = match argb.filter(|_| blended) {
            Some(v) => (32, v),
            None => (screen.root_depth, screen.root_visual),
        };
        let root = screen.root;
        let map = c.generate_id()?;
        c.create_colormap(ColormapAlloc::NONE, map, root, visual)?;
        let window = c.generate_id()?;
        let values = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(map)
            .override_redirect(1)
            .event_mask(EventMask::EXPOSURE);
        c.create_window(depth, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &values)?
            .check()?;
        c.free_colormap(map)?;
        let atom = |n: &str| anyhow::Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom);
        // Compositores tratam o tipo como aviso: sem sombra e sem animação.
        let (kind, notice) = (atom("_NET_WM_WINDOW_TYPE")?, atom("_NET_WM_WINDOW_TYPE_NOTIFICATION")?);
        c.change_property32(PropMode::REPLACE, window, kind, AtomEnum::ATOM, &[notice])?;
        let (name, utf8) = (atom("_NET_WM_NAME")?, atom("UTF8_STRING")?);
        c.change_property8(PropMode::REPLACE, window, name, utf8, rustclipper_core::APP_NAME.as_bytes())?;
        c.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"rustclipper-aviso\0RustClipper\0",
        )?;
        // Cliques e rolagem passam para o que estiver embaixo.
        c.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, window, 0, 0, &[])?.check()?;
        let gc = c.generate_id()?;
        c.create_gc(gc, window, &CreateGCAux::new())?.check()?;
        Ok(Self { c, depth, blended, window, gc, size: (0, 0) })
    }

    fn monitor(look: &Look) -> Result<Monitor> {
        if let Some(m) = &look.monitor {
            return Ok(m.clone());
        }
        let all = monitors::list()?;
        all.iter().find(|m| m.primary).or(all.first()).cloned().context("nenhum monitor")
    }

    /// Sem compositor não há mistura: a janela toma a forma dos cartões.
    fn outline(&self, window: u32, canvas: &Canvas) -> Result<()> {
        let w = canvas.width as usize * 4;
        let mut rows: Vec<Rectangle> = vec![];
        for (y, row) in canvas.pixels.chunks_exact(w).enumerate() {
            let solid = |p: &[u8; 4]| p[3] > 127;
            let Some(a) = row.as_chunks::<4>().0.iter().position(solid) else { continue };
            let b = row.as_chunks::<4>().0.iter().rposition(solid).unwrap_or(a);
            let r = Rectangle { x: a as i16, y: y as i16, width: (b - a + 1) as u16, height: 1 };
            match rows.last_mut() {
                Some(l) if l.x == r.x && l.width == r.width && l.y + l.height as i16 == r.y => l.height += 1,
                _ => rows.push(r),
            }
        }
        self.c.shape_rectangles(SO::SET, SK::BOUNDING, ClipOrdering::UNSORTED, window, 0, 0, &rows)?;
        Ok(())
    }
}

impl Backend for Window {
    fn scale(&mut self, look: &Look) -> f64 {
        look.monitor.as_ref().map_or_else(|| Self::monitor(look).map_or(1.0, |m| m.scale), |m| m.scale)
    }

    fn present(&mut self, canvas: &Canvas, look: &Look) -> Result<()> {
        let window = self.window;
        let (w, h) = (canvas.width, canvas.height);
        let (x, y) = origin(&Self::monitor(look)?, look.corner, (w, h));
        let place = ConfigureWindowAux::new().x(x).y(y).width(w).height(h).stack_mode(StackMode::ABOVE);
        self.c.configure_window(window, &place)?;
        if !self.blended {
            self.outline(window, canvas)?;
        }
        let shown = self.size != (0, 0);
        self.size = (w, h);
        if !shown {
            self.c.map_window(window)?;
        }
        // O servidor limita o tamanho de cada pedido.
        let stride = w as usize * 4;
        let rows = (self.c.maximum_request_bytes().saturating_sub(64) / stride).clamp(1, 64);
        for (i, part) in canvas.pixels.chunks(stride * rows).enumerate() {
            let (n, top) = ((part.len() / stride) as u16, (i * rows) as i16);
            self.c.put_image(
                ImageFormat::Z_PIXMAP,
                window,
                self.gc,
                w as u16,
                n,
                0,
                top,
                0,
                self.depth,
                part,
            )?;
        }
        // Espera o servidor tratar tudo, sem acumular quadros.
        self.c.sync()?;
        Ok(())
    }

    fn hide(&mut self) -> Result<()> {
        self.c.unmap_window(self.window)?;
        self.size = (0, 0);
        self.c.sync()?;
        Ok(())
    }

    fn pump(&mut self) -> Result<()> {
        while self.c.poll_for_event()?.is_some() {}
        Ok(())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.c.destroy_window(self.window);
        let _ = self.c.flush();
    }
}
