//! Janela em camadas do Windows: sempre visível, sem ativação, transparente a
//! cliques, fora da barra de tarefas e do Alt+Tab, e retirada das capturas
//! quando o sistema permite.

use super::{Backend, Canvas, Look, origin};
use crate::monitors::{self, Monitor};
use anyhow::{Context, Result};
use std::sync::OnceLock;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub(super) struct Window {
    h: HWND,
    shown: bool,
}

unsafe extern "system" fn handle(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        // Junto de WS_EX_TRANSPARENT, garante que nenhum clique pare aqui.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // SAFETY: repassa os mesmos argumentos recebidos do sistema.
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

fn register() -> Result<()> {
    static DONE: OnceLock<bool> = OnceLock::new();
    let ok = *DONE.get_or_init(|| {
        // SAFETY: a classe usa um procedimento deste módulo, que nunca é
        // descarregado, e um nome estático terminado em zero.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(handle),
                hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                lpszClassName: w!("RustClipperAviso"),
                ..Default::default()
            };
            RegisterClassW(&class) != 0
        }
    });
    ok.then_some(()).context("classe da janela recusada")
}

impl Window {
    pub fn open() -> Result<Self> {
        register()?;
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        // SAFETY: classe registrada acima; nenhum ponteiro é guardado.
        let h = unsafe {
            CreateWindowExW(
                style,
                w!("RustClipperAviso"),
                w!("RustClipper"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        }?;
        // SAFETY: `h` acabou de ser criada por esta thread.
        if let Err(e) = unsafe { SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) } {
            tracing::warn!("o aviso pode aparecer em capturas: {e}");
        }
        Ok(Self { h, shown: false })
    }

    fn monitor(look: &Look) -> Result<Monitor> {
        if let Some(m) = &look.monitor {
            return Ok(m.clone());
        }
        // O da janela em uso, onde o jogo está.
        // SAFETY: as duas funções aceitam qualquer janela, até nenhuma.
        let near = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY) };
        let all = monitors::list()?;
        let own = all.iter().find(|m| m.handle == near.0 as u64);
        own.or(all.iter().find(|m| m.primary)).or(all.first()).cloned().context("nenhum monitor")
    }
}

/// Imagem na memória do GDI, apagada ao sair de escopo.
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}

impl Bitmap {
    fn new(c: &Canvas) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: c.width as i32,
                // Negativo: a primeira linha é a de cima.
                biHeight: -(c.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `info` descreve exatamente largura × altura × 4 bytes, o
        // tamanho de `pixels`; `bits` só é usado com o bitmap criado.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                r => {
                    let _ = DeleteDC(dc);
                    r?;
                    anyhow::bail!("imagem do aviso recusada");
                }
            };
            std::ptr::copy_nonoverlapping(c.pixels.as_ptr(), bits.cast::<u8>(), c.pixels.len());
            let old = SelectObject(dc, bitmap.into());
            Ok(Self { dc, bitmap, old })
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: criados em `new` e apagados uma única vez.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Backend for Window {
    fn scale(&mut self, look: &Look) -> f64 {
        Self::monitor(look).map_or(1.0, |m| m.scale)
    }

    fn present(&mut self, canvas: &Canvas, look: &Look) -> Result<()> {
        let (x, y) = origin(&Self::monitor(look)?, look.corner, (canvas.width, canvas.height));
        let image = Bitmap::new(canvas)?;
        let at = POINT { x, y };
        let size = SIZE { cx: canvas.width as i32, cy: canvas.height as i32 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: todos os ponteiros são de variáveis locais vivas durante a
        // chamada, que copia a imagem.
        unsafe {
            UpdateLayeredWindow(
                self.h,
                None,
                Some(&at),
                Some(&size),
                Some(image.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
            if !self.shown {
                let keep = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER;
                SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, keep)?;
                self.shown = true;
            }
        }
        Ok(())
    }

    fn hide(&mut self) -> Result<()> {
        // SAFETY: `h` é desta estrutura.
        unsafe {
            let _ = ShowWindow(self.h, SW_HIDE);
            // Espera a composição sem a janela.
            let _ = windows::Win32::Graphics::Dwm::DwmFlush();
        }
        self.shown = false;
        self.pump()
    }

    fn pump(&mut self) -> Result<()> {
        let mut m = MSG::default();
        // SAFETY: `m` é local; só trata mensagens das janelas desta thread.
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        Ok(())
    }

    /// O sistema aceitou retirar a janela das capturas.
    fn hidden_from_capture(&self) -> bool {
        let mut now = 0;
        // SAFETY: `h` é desta estrutura e `now` é uma variável local.
        unsafe { GetWindowDisplayAffinity(self.h, &mut now) }.is_ok() && now == WDA_EXCLUDEFROMCAPTURE.0
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: criada por esta mesma thread, em `open`.
        let _ = unsafe { DestroyWindow(self.h) };
    }
}
