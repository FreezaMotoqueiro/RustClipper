//! Medidor de nível segmentado, em dBFS.

use crate::core::Level;
use crate::theme;
use eframe::egui::*;
use rustclipper_core::level::{GAIN_MAX_DB, GAIN_MIN_DB, ORANGE_DB, RED_DB, YELLOW_DB};

/// Largura de um segmento com o vão.
const STEP: f32 = 7.0;

/// Posição horizontal de um valor em dB. Medidor e ganho usam o mesmo eixo.
pub fn x(area: Rangef, db: f32) -> f32 {
    let t = (db - GAIN_MIN_DB) / (GAIN_MAX_DB - GAIN_MIN_DB);
    area.min + area.span() * t.clamp(0.0, 1.0)
}

/// Valor em dB de uma posição horizontal.
pub fn db(area: Rangef, x: f32) -> f32 {
    GAIN_MIN_DB + ((x - area.min) / area.span()).clamp(0.0, 1.0) * (GAIN_MAX_DB - GAIN_MIN_DB)
}

pub fn color(db: f32) -> Color32 {
    match db {
        d if d >= RED_DB => theme::AUDIO_RED,
        d if d >= ORANGE_DB => theme::AUDIO_ORANGE,
        d if d >= YELLOW_DB => theme::AUDIO_YELLOW,
        _ => theme::AUDIO_GREEN,
    }
}

/// Barras dos dois lados. Cheias até o RMS, atenuadas até o pico, com uma
/// marca no pico retido. Sem nível, só a trilha apagada.
pub fn paint(p: &Painter, rect: Rect, level: Option<&Level>, dim: bool) {
    // O medidor termina em 0 dBFS; depois disso o eixo é só do ganho.
    let end = x(rect.x_range(), 0.0);
    let count = ((end - rect.left()) / STEP).floor().max(1.0) as usize;
    let half = (rect.height() - 1.0) / 2.0;
    let mut mesh = Mesh::default();
    for side in 0..2 {
        let top = rect.top() + side as f32 * (half + 1.0);
        let b = level.map(|l| &l.sides[side]);
        for i in 0..count {
            let left = rect.left() + i as f32 * STEP;
            let at = db(rect.x_range(), left + STEP);
            let lit = match b {
                Some(b) if b.rms >= at => 1.0,
                Some(b) if b.peak >= at => 0.55,
                _ => 0.0,
            };
            let c = if lit == 0.0 {
                theme::HOVER
            } else {
                color(at - 0.01).gamma_multiply(if dim { lit * 0.35 } else { lit })
            };
            let cell = Rect::from_min_size(pos2(left, top), vec2(STEP - 2.0, half));
            mesh.add_colored_rect(cell, c);
        }
        if let Some(b) = b.filter(|b| b.held > GAIN_MIN_DB && !dim) {
            let at = x(rect.x_range(), b.held.min(0.0)) - 2.0;
            mesh.add_colored_rect(Rect::from_min_size(pos2(at, top), vec2(2.0, half)), theme::TEXT);
        }
    }
    p.add(mesh);
}

/// Pico e RMS mais altos dos dois lados.
pub fn loudest(l: &Level) -> (f32, f32) {
    (l.sides[0].peak.max(l.sides[1].peak), l.sides[0].rms.max(l.sides[1].rms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_and_value_agree() {
        let r = Rangef::new(100.0, 820.0);
        assert_eq!((x(r, -60.0), x(r, 12.0)), (100.0, 820.0));
        for v in [-60.0, -18.0, 0.0, 6.5, 12.0] {
            assert!((db(r, x(r, v)) - v).abs() < 1e-3);
        }
        assert_eq!((db(r, 0.0), db(r, 2000.0)), (-60.0, 12.0));
    }

    #[test]
    fn colors_follow_the_scale() {
        for (v, c) in [
            (-40.0, theme::AUDIO_GREEN),
            (-18.0, theme::AUDIO_YELLOW),
            (-9.0, theme::AUDIO_ORANGE),
            (-1.0, theme::AUDIO_RED),
        ] {
            assert_eq!(color(v), c, "{v}");
        }
    }
}
