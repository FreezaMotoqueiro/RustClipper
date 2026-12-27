//! Símbolo do RustClipper desenhado por código: um anel de replay com dentes
//! de engrenagem e, no centro, o triângulo de reprodução partido por um corte.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    Replay,
    Recording,
    Paused,
    Error,
}

impl State {
    fn badge(self) -> Option<[f32; 3]> {
        match self {
            Self::Idle => None,
            Self::Replay => Some([76.0, 175.0, 117.0]),
            Self::Recording => Some([255.0, 69.0, 69.0]),
            Self::Paused => Some([232.0, 174.0, 68.0]),
            Self::Error => Some([255.0, 255.0, 255.0]),
        }
    }
}

const BG: [f32; 3] = [23.0, 23.0, 23.0];
const ACCENT: [f32; 3] = [194.0, 75.0, 75.0];
const LIGHT: [f32; 3] = [242.0, 242.0, 242.0];

/// Cor no ponto (x, y), com o desenho ocupando [-1, 1].
fn shade(x: f32, y: f32, state: State) -> Option<[f32; 3]> {
    if let Some(c) = state.badge() {
        let d = (x - 0.62).hypot(y - 0.62);
        if d < 0.3 {
            return Some(c);
        }
        if d < 0.38 {
            return Some(BG);
        }
    }
    let q = ((x.abs() - 0.62).max(0.0)).hypot((y.abs() - 0.62).max(0.0));
    if q > 0.36 {
        return None;
    }
    let r = x.hypot(y);
    let a = y.atan2(x);
    // Abertura do anel no canto superior direito, com a ponta da seta.
    let gap = a > -1.25 && a < -0.35;
    let teeth = if (a * 10.0 / std::f32::consts::TAU).rem_euclid(1.0) < 0.5 { 0.07 } else { 0.0 };
    if !gap && r > 0.55 && r < 0.71 + teeth {
        return Some(ACCENT);
    }
    // Seta: triângulo na ponta final do anel, apontando no sentido horário.
    let (tx, ty) = ((-0.35f32).cos() * 0.63, (-0.35f32).sin() * 0.63);
    let (dx, dy) = (x - tx, y - ty);
    let (along, across) = (dx * 0.35 - dy * 0.937, dx * 0.937 + dy * 0.35);
    if along > -0.02 && along < 0.27 && across.abs() < (0.27 - along) * 0.85 {
        return Some(ACCENT);
    }
    let inside = x > -0.2 && x < 0.34 && y.abs() < (0.34 - x) * 0.6;
    let cut = (x + y * 0.55 - 0.02).abs() < 0.045;
    if inside && !cut {
        return Some(LIGHT);
    }
    Some(BG)
}

/// Pixels RGBA (alfa não multiplicado) com suavização 4×4.
pub fn rgba(size: u32, state: State) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let n = 4;
    for py in 0..size {
        for px in 0..size {
            let (mut c, mut hits) = ([0.0f32; 3], 0.0);
            for s in 0..n * n {
                let f = |p: u32, k: u32| (p as f32 + (k as f32 + 0.5) / n as f32) / size as f32 * 2.0 - 1.0;
                if let Some(v) = shade(f(px, s % n), f(py, s / n), state) {
                    (0..3).for_each(|i| c[i] += v[i]);
                    hits += 1.0;
                }
            }
            let k = if hits > 0.0 { hits } else { 1.0 };
            out.extend(c.map(|v| (v / k) as u8));
            out.push((hits * 255.0 / (n * n) as f32) as u8);
        }
    }
    out
}
