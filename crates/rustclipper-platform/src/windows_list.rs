//! Janelas que podem ser capturadas. No Wayland a escolha é feita pelo portal.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub handle: u64,
    pub title: String,
    pub pid: u32,
    pub width: u32,
    pub height: u32,
}

#[cfg(target_os = "linux")]
pub fn list() -> anyhow::Result<Vec<Window>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState};
    if crate::Session::detect() != crate::Session::X11 {
        return Ok(vec![]);
    }
    let (c, screen) = x11rb::connect(None)?;
    let root = c.setup().roots[screen].root;
    let atom = |n: &str| anyhow::Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom);
    let (clients, name, pid) = (atom("_NET_CLIENT_LIST")?, atom("_NET_WM_NAME")?, atom("_NET_WM_PID")?);
    let list = c.get_property(false, root, clients, AtomEnum::WINDOW, 0, 4096)?.reply()?;
    let mut out = vec![];
    for w in list.value32().into_iter().flatten() {
        // A janela pode fechar durante a enumeração; nesse caso é ignorada.
        let window = || -> Option<Window> {
            let attrs = c.get_window_attributes(w).ok()?.reply().ok()?;
            let g = c.get_geometry(w).ok()?.reply().ok()?;
            let text = |a: u32| {
                let p = c.get_property(false, w, a, AtomEnum::ANY, 0, 1024).ok()?.reply().ok()?;
                Some(String::from_utf8_lossy(&p.value).trim().to_string()).filter(|s| !s.is_empty())
            };
            let title = text(name).or_else(|| text(AtomEnum::WM_NAME.into()))?;
            let pid = c.get_property(false, w, pid, AtomEnum::CARDINAL, 0, 1).ok()?.reply().ok()?;
            (attrs.map_state == MapState::VIEWABLE).then(|| Window {
                handle: w as u64,
                title,
                pid: pid.value32().and_then(|mut v| v.next()).unwrap_or(0),
                width: g.width as u32,
                height: g.height as u32,
            })
        };
        out.extend(window());
    }
    Ok(out)
}

#[cfg(windows)]
mod win {
    use super::Window;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{BOOL, PWSTR};

    unsafe extern "system" fn collect(h: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` aponta para o Vec de `list`, vivo durante a chamada
        // síncrona de EnumWindows; `h` é válido dentro do callback.
        unsafe {
            if IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
                && let Some(w) = describe(h)
                && !w.title.is_empty()
                && w.width > 64
                && w.height > 64
            {
                (*(out.0 as *mut Vec<Window>)).push(w);
            }
        }
        true.into()
    }

    fn describe(h: HWND) -> Option<Window> {
        let mut title = [0u16; 512];
        let mut r = RECT::default();
        let mut pid = 0;
        // SAFETY: ponteiros para variáveis locais; identificadores inválidos
        // só fazem as funções retornarem erro.
        let n = unsafe {
            GetClientRect(h, &mut r).ok()?;
            GetWindowThreadProcessId(h, Some(&mut pid));
            GetWindowTextW(h, &mut title)
        };
        Some(Window {
            handle: h.0 as u64,
            title: String::from_utf16_lossy(&title[..n as usize]),
            pid,
            width: r.right as u32,
            height: r.bottom as u32,
        })
    }

    pub fn list() -> Vec<Window> {
        let mut out: Vec<Window> = vec![];
        // SAFETY: ver `collect`.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut out as *mut _ as isize)) };
        out
    }

    pub fn foreground() -> Option<Window> {
        // SAFETY: sem parâmetros.
        describe(unsafe { GetForegroundWindow() })
    }

    pub fn process_path(pid: u32) -> Option<std::path::PathBuf> {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: o identificador é fechado em seguida; `len` informa o
        // tamanho de `buf`. Só é pedido acesso limitado de consulta.
        unsafe {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
            let _ = CloseHandle(p);
            r.ok()?;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]).into())
    }
}

#[cfg(windows)]
pub use win::{foreground, process_path};
#[cfg(windows)]
pub fn list() -> anyhow::Result<Vec<Window>> {
    Ok(win::list())
}
