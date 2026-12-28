//! Monitores conectados e suas características.

use rustclipper_core::settings::Rect;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    /// Estável entre reinicializações: conector (`DP-1`) ou `\\.\DISPLAY1`.
    pub id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub native: Option<(u32, u32)>,
    pub refresh_hz: f64,
    pub scale: f64,
    pub portrait: bool,
    pub primary: bool,
    /// `None` quando o sistema não informa.
    pub hdr: Option<bool>,
    /// Identificador nativo usado na captura (HMONITOR no Windows).
    pub handle: u64,
}

impl Monitor {
    pub fn rect(&self) -> Rect {
        Rect { x: self.x, y: self.y, width: self.width, height: self.height }
    }
    pub fn label(&self) -> String {
        if self.name == self.id { self.id.clone() } else { format!("{} ({})", self.name, self.id) }
    }
}

/// Menor retângulo que contém todos os monitores.
pub fn bounds(items: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    let mut it = items.into_iter();
    let f = it.next()?;
    let (mut x0, mut y0) = (f.x, f.y);
    let (mut x1, mut y1) = (f.x + f.width as i32, f.y + f.height as i32);
    for r in it {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.width as i32);
        y1 = y1.max(r.y + r.height as i32);
    }
    Some(Rect { x: x0, y: y0, width: (x1 - x0) as u32, height: (y1 - y0) as u32 })
}

/// Fabricante, modelo e resolução nativa a partir do EDID.
#[derive(Debug, Default, PartialEq)]
pub struct Edid {
    pub manufacturer: String,
    pub model: Option<String>,
    pub native: Option<(u32, u32)>,
}

pub fn parse_edid(e: &[u8]) -> Option<Edid> {
    if e.len() < 128 || e[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let id = u16::from_be_bytes([e[8], e[9]]);
    let letter = |s: u16| (((id >> s) & 31) as u8 + b'A' - 1) as char;
    let mut out =
        Edid { manufacturer: [letter(10), letter(5), letter(0)].iter().collect(), ..Default::default() };
    for d in e[54..126].as_chunks::<18>().0 {
        if d[..4] == [0, 0, 0, 0xfc] {
            let text: String = d[5..].iter().take_while(|b| **b != b'\n').map(|b| *b as char).collect();
            out.model = Some(text.trim().to_string()).filter(|s| !s.is_empty());
        } else if d[0] != 0 && out.native.is_none() {
            // O primeiro descritor de tempo é o modo preferido do monitor.
            let w = d[2] as u32 | ((d[4] as u32 & 0xf0) << 4);
            let h = d[5] as u32 | ((d[7] as u32 & 0xf0) << 4);
            out.native = Some((w, h));
        }
    }
    Some(out)
}

fn vendor(code: &str) -> String {
    let known = [
        ("AOC", "AOC"),
        ("ACR", "Acer"),
        ("AUS", "ASUS"),
        ("BNQ", "BenQ"),
        ("DEL", "Dell"),
        ("GSM", "LG"),
        ("HPN", "HP"),
        ("HWP", "HP"),
        ("LEN", "Lenovo"),
        ("MSI", "MSI"),
        ("PHL", "Philips"),
        ("SAM", "Samsung"),
        ("SNY", "Sony"),
        ("VSC", "ViewSonic"),
        ("GBT", "Gigabyte"),
        ("BOE", "BOE"),
        ("AUO", "AU Optronics"),
        ("CMN", "Innolux"),
    ];
    known.iter().find(|(c, _)| *c == code).map_or(code, |(_, n)| n).to_string()
}

#[cfg(target_os = "linux")]
pub fn list() -> anyhow::Result<Vec<Monitor>> {
    match x11::list() {
        Ok(m) if !m.is_empty() => Ok(m),
        other => {
            // Sem XWayland ainda é possível identificar os conectores.
            let drm = drm::list();
            if drm.is_empty() { other } else { Ok(drm) }
        }
    }
}

#[cfg(target_os = "linux")]
mod drm {
    use super::*;

    pub fn list() -> Vec<Monitor> {
        let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return vec![] };
        let mut out: Vec<Monitor> = dir
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let read = |f: &str| std::fs::read_to_string(p.join(f)).ok();
                if read("status")?.trim() != "connected" {
                    return None;
                }
                let id = e.file_name().to_string_lossy().split_once('-')?.1.to_string();
                let modes = read("modes")?;
                let (w, h) = modes.lines().next()?.split_once('x')?;
                let (width, height) = (w.parse().ok()?, h.trim_end_matches('i').parse().ok()?);
                let edid = std::fs::read(p.join("edid")).ok().and_then(|e| parse_edid(&e));
                Some(Monitor {
                    name: edid.as_ref().and_then(|e| e.model.clone()).unwrap_or_else(|| id.clone()),
                    manufacturer: edid.as_ref().map(|e| vendor(&e.manufacturer)),
                    id,
                    x: 0,
                    y: 0,
                    width,
                    height,
                    native: edid.and_then(|e| e.native),
                    refresh_hz: 0.0,
                    scale: 1.0,
                    portrait: height > width,
                    primary: false,
                    hdr: None,
                    handle: 0,
                })
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        let mut x = 0;
        for (i, m) in out.iter_mut().enumerate() {
            m.x = x;
            x += m.width as i32;
            m.primary = i == 0;
        }
        out
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::{ConnectionExt as _, ModeFlag, Rotation};
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    pub fn list() -> anyhow::Result<Vec<Monitor>> {
        let (c, screen) = x11rb::connect(None)?;
        let root = c.setup().roots[screen].root;
        let scale = xft_scale(&c, root).unwrap_or(1.0);
        let res = c.randr_get_screen_resources_current(root)?.reply()?;
        let edid_atom = c.intern_atom(false, b"EDID")?.reply()?.atom;
        let mut out = vec![];
        for m in c.randr_get_monitors(root, true)?.reply()?.monitors {
            let id = String::from_utf8(c.get_atom_name(m.name)?.reply()?.name)?;
            let mut refresh = 0.0;
            let mut native = None;
            let mut portrait = m.height > m.width;
            let mut edid = None;
            if let Some(&output) = m.outputs.first() {
                let info = c.randr_get_output_info(output, res.config_timestamp)?.reply()?;
                if info.crtc != 0 {
                    let crtc = c.randr_get_crtc_info(info.crtc, res.config_timestamp)?.reply()?;
                    portrait = crtc.rotation.contains(Rotation::ROTATE90)
                        || crtc.rotation.contains(Rotation::ROTATE270);
                    if let Some(mode) = res.modes.iter().find(|x| x.id == crtc.mode) {
                        let mut lines = mode.vtotal as f64;
                        if mode.mode_flags.contains(ModeFlag::DOUBLE_SCAN) {
                            lines *= 2.0;
                        }
                        if mode.mode_flags.contains(ModeFlag::INTERLACE) {
                            lines /= 2.0;
                        }
                        let total = mode.htotal as f64 * lines;
                        refresh = if total > 0.0 { mode.dot_clock as f64 / total } else { 0.0 };
                    }
                }
                native = info
                    .modes
                    .first()
                    .filter(|_| info.num_preferred > 0)
                    .and_then(|id| res.modes.iter().find(|x| x.id == *id))
                    .map(|m| (m.width as u32, m.height as u32));
                edid = c
                    .randr_get_output_property(output, edid_atom, AtomEnum::ANY, 0, 64, false, false)?
                    .reply()
                    .ok()
                    .and_then(|p| parse_edid(&p.data));
            }
            out.push(Monitor {
                name: edid.as_ref().and_then(|e| e.model.clone()).unwrap_or_else(|| id.clone()),
                manufacturer: edid.as_ref().map(|e| vendor(&e.manufacturer)),
                native: edid.as_ref().and_then(|e| e.native).or(native),
                id,
                x: m.x as i32,
                y: m.y as i32,
                width: m.width as u32,
                height: m.height as u32,
                refresh_hz: refresh,
                scale,
                portrait,
                primary: m.primary,
                hdr: None,
                handle: 0,
            });
        }
        if !out.iter().any(|m| m.primary)
            && let Some(m) = out.first_mut()
        {
            m.primary = true;
        }
        Ok(out)
    }

    fn xft_scale(c: &impl Connection, root: u32) -> Option<f64> {
        let p = c
            .get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 16_384)
            .ok()?
            .reply()
            .ok()?;
        let text = String::from_utf8_lossy(&p.value).into_owned();
        let dpi: f64 = text.lines().find_map(|l| l.strip_prefix("Xft.dpi:"))?.trim().parse().ok()?;
        Some((dpi / 96.0 * 100.0).round() / 100.0)
    }
}

#[cfg(windows)]
pub fn list() -> anyhow::Result<Vec<Monitor>> {
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::core::{BOOL, PCWSTR};

    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        // SAFETY: `out` é o ponteiro para o Vec local passado em
        // EnumDisplayMonitors, válido durante toda a enumeração síncrona.
        unsafe { (*(out.0 as *mut Vec<HMONITOR>)).push(h) };
        true.into()
    }

    let wide = |s: &[u16]| String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]);

    // Nome amigável e HDR vêm da API de configuração de vídeo.
    let mut extra: Vec<(String, String, Option<bool>)> = vec![];
    // SAFETY: os tamanhos vêm de GetDisplayConfigBufferSizes, os vetores têm
    // exatamente esses tamanhos e cada cabeçalho informa o tamanho da própria
    // estrutura, como a API exige.
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).is_ok() {
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut np,
                paths.as_mut_ptr(),
                &mut nm,
                modes.as_mut_ptr(),
                None,
            )
            .is_ok()
            {
                for p in &paths[..np as usize] {
                    let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                    src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                    src.header.size = size_of_val(&src) as u32;
                    src.header.adapterId = p.sourceInfo.adapterId;
                    src.header.id = p.sourceInfo.id;
                    let mut dst = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
                    dst.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                    dst.header.size = size_of_val(&dst) as u32;
                    dst.header.adapterId = p.targetInfo.adapterId;
                    dst.header.id = p.targetInfo.id;
                    let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
                    color.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
                    color.header.size = size_of_val(&color) as u32;
                    color.header.adapterId = p.targetInfo.adapterId;
                    color.header.id = p.targetInfo.id;
                    if DisplayConfigGetDeviceInfo(&mut src.header) == 0
                        && DisplayConfigGetDeviceInfo(&mut dst.header) == 0
                    {
                        let hdr = (DisplayConfigGetDeviceInfo(&mut color.header) == 0)
                            .then_some(color.Anonymous.value & 0b10 != 0);
                        extra.push((wide(&src.viewGdiDeviceName), wide(&dst.monitorFriendlyDeviceName), hdr));
                    }
                }
            }
        }
    }

    let mut handles: Vec<HMONITOR> = vec![];
    // SAFETY: ver `collect`; a chamada é síncrona.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut handles as *mut _ as isize));
    }
    let mut out = vec![];
    for h in handles {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: MONITORINFOEXW começa com MONITORINFO e cbSize indica a
        // variante estendida.
        if !unsafe { GetMonitorInfoW(h, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
            continue;
        }
        let r = info.monitorInfo.rcMonitor;
        let id = wide(&info.szDevice);
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        // SAFETY: `szDevice` termina em zero e `mode.dmSize` está preenchido.
        let refresh =
            unsafe { EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode) }
                .as_bool()
                .then_some(mode.dmDisplayFrequency as f64)
                .unwrap_or(0.0);
        let (mut dx, mut dy) = (96, 96);
        // SAFETY: ponteiros para variáveis locais.
        let _ = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        let e = extra.iter().find(|e| e.0 == id);
        let (width, height) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
        out.push(Monitor {
            name: e.map(|e| e.1.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone()),
            manufacturer: None,
            id,
            x: r.left,
            y: r.top,
            width,
            height,
            native: None,
            refresh_hz: refresh,
            scale: dx as f64 / 96.0,
            portrait: height > width,
            primary: info.monitorInfo.dwFlags & 1 != 0,
            hdr: e.and_then(|e| e.2),
            handle: h.0 as u64,
        });
    }
    let _ = vendor;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edid_fields() {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        // "GSM": G=7, S=19, M=13
        let id: u16 = 7 << 10 | 19 << 5 | 13;
        e[8..10].copy_from_slice(&id.to_be_bytes());
        // 2560x1440 no descritor preferido.
        e[54..72].copy_from_slice(&[1, 0, 0x00, 0, 0xa0, 0xa0, 0, 0x50, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        e[72..77].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        e[77..86].copy_from_slice(b"ULTRAGEAR");
        e[86] = b'\n';
        let p = parse_edid(&e).unwrap();
        assert_eq!(vendor(&p.manufacturer), "LG");
        assert_eq!(p.model.as_deref(), Some("ULTRAGEAR"));
        assert_eq!(p.native, Some((2560, 1440)));
        assert_eq!(parse_edid(&e[..100]), None);
    }

    #[test]
    fn bounding_box_handles_negative_positions() {
        let r = |x, y, width, height| Rect { x, y, width, height };
        assert_eq!(
            bounds([r(-1080, -200, 1080, 1920), r(0, 0, 2560, 1440)]),
            Some(r(-1080, -200, 3640, 1920))
        );
        assert_eq!(bounds([]), None);
    }
}
