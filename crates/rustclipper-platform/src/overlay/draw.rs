//! Desenho dos avisos em memória, na escala do monitor.

use super::{Canvas, Card, Icon, Look, Tone};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use rustclipper_core::settings::Corner;
use std::sync::OnceLock;

pub const INTER_REGULAR: &[u8] = include_bytes!("../../../rustclipper-ui/assets/Inter-Regular.otf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../rustclipper-ui/assets/Inter-SemiBold.otf");

/// Medidas em pixels lógicos.
const WIDTH: f32 = 340.0;
const MARGIN: f32 = 24.0;
const GAP: f32 = 8.0;
const SLIDE: f32 = 16.0;
const LINE: f32 = 17.0;
const TEXT_X: f32 = 64.0;
const TEXT_W: f32 = WIDTH - TEXT_X - 14.0;

type Color = [f32; 3];
const fn rgb(v: u32) -> Color {
    [(v >> 16) as f32, (v >> 8 & 255) as f32, (v & 255) as f32]
}
const BACK: Color = rgb(0x101010);
const TILE: Color = rgb(0x171717);
const BORDER: Color = rgb(0x292929);
const TEXT: Color = rgb(0xF2F2F2);
const MUTED: Color = rgb(0xA3A3A3);
const ACCENT: Color = rgb(0xC24B4B);

impl Tone {
    fn color(self) -> Color {
        match self {
            Self::Success => rgb(0x4CAF75),
            Self::Info => MUTED,
            Self::Warning => rgb(0xE8AE44),
            Self::Error => rgb(0xFF4545),
        }
    }
}

fn fonts() -> &'static (FontRef<'static>, FontRef<'static>) {
    static FONTS: OnceLock<(FontRef<'static>, FontRef<'static>)> = OnceLock::new();
    FONTS.get_or_init(|| {
        // Os bytes são embutidos no programa; um teste os abre.
        let f = |b| FontRef::try_from_slice(b).expect("fonte embutida");
        (f(INTER_REGULAR), f(INTER_SEMIBOLD))
    })
}

/// Tamanho em que a letra "M" ocupa o esperado: a biblioteca mede a altura
/// total da fonte, não o corpo.
fn size(font: &FontRef, px: f32) -> PxScale {
    let em = font.units_per_em().unwrap_or(1000.0);
    PxScale::from(px * font.height_unscaled() / em)
}

fn width(font: &FontRef, px: f32, text: &str) -> f32 {
    let f = font.as_scaled(size(font, px));
    text.chars().map(|c| f.h_advance(f.glyph_id(c))).sum()
}

fn ellipsis(font: &FontRef, px: f32, text: &str, max: f32) -> String {
    if width(font, px, text) <= max {
        return text.into();
    }
    let mut t: String = text.into();
    while t.pop().is_some() {
        let cut = format!("{}…", t.trim_end());
        if width(font, px, &cut) <= max {
            return cut;
        }
    }
    String::new()
}

/// Quebra em até duas linhas; o resto vira reticências.
fn wrap(font: &FontRef, px: f32, text: &str, max: f32) -> Vec<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return vec![];
    }
    if width(font, px, &text) <= max {
        return vec![text];
    }
    let fits = |i: &usize| width(font, px, &text[..*i]) <= max;
    let cut = text.match_indices(' ').map(|m| m.0).take_while(fits).last().unwrap_or_else(|| {
        // Uma palavra maior que a linha, como um caminho.
        text.char_indices().map(|c| c.0).take_while(fits).last().unwrap_or(text.len())
    });
    vec![text[..cut].into(), ellipsis(font, px, text[cut..].trim_start(), max)]
}

struct Painter {
    canvas: Canvas,
    /// Deslocamento lógico e opacidade do cartão sendo desenhado.
    at: (f32, f32),
    alpha: f32,
}

impl Painter {
    fn blend(&mut self, px: i32, py: i32, c: Color, a: f32) {
        let (w, h) = (self.canvas.width as i32, self.canvas.height as i32);
        if px < 0 || py < 0 || px >= w || py >= h || a <= 0.0 {
            return;
        }
        let i = (py as usize * w as usize + px as usize) * 4;
        let p = &mut self.canvas.pixels[i..i + 4];
        let keep = 1.0 - a;
        for (k, v) in [c[2], c[1], c[0], 255.0].into_iter().enumerate() {
            p[k] = (v * a + p[k] as f32 * keep + 0.5) as u8;
        }
    }

    /// Preenche onde a distância `d(x, y)` é negativa, em coordenadas lógicas
    /// do cartão. `area` limita o trabalho.
    fn fill(&mut self, [x0, y0, x1, y1]: [f32; 4], c: Color, a: f32, d: impl Fn(f32, f32) -> f32) {
        let k = self.canvas.scale as f32;
        let (ox, oy) = self.at;
        let px = |v: f32, o: f32| ((v + o) * k) as i32;
        for y in px(y0 - 1.0, oy)..=px(y1 + 1.0, oy) {
            for x in px(x0 - 1.0, ox)..=px(x1 + 1.0, ox) {
                let (lx, ly) = ((x as f32 + 0.5) / k - ox, (y as f32 + 0.5) / k - oy);
                let cover = (0.5 - d(lx, ly) * k).clamp(0.0, 1.0);
                self.blend(x, y, c, cover * a * self.alpha);
            }
        }
    }

    fn rounded(&mut self, r: [f32; 4], radius: f32, c: Color, a: f32) {
        self.fill(r, c, a, rounded(r, radius));
    }

    fn outline(&mut self, r: [f32; 4], radius: f32, w: f32, c: Color) {
        let d = rounded(r, radius);
        self.fill(r, c, 1.0, move |x, y| (d(x, y) + w / 2.0).abs() - w / 2.0);
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: Color) {
        let area = [a.0.min(b.0) - w, a.1.min(b.1) - w, a.0.max(b.0) + w, a.1.max(b.1) + w];
        self.fill(area, c, 1.0, move |x, y| segment((x, y), a, b) - w / 2.0);
    }

    fn circle(&mut self, (cx, cy): (f32, f32), r: f32, c: Color) {
        self.fill([cx - r, cy - r, cx + r, cy + r], c, 1.0, move |x, y| (x - cx).hypot(y - cy) - r);
    }

    fn ring(&mut self, (cx, cy): (f32, f32), r: f32, w: f32, c: Color, keep: impl Fn(f32) -> bool) {
        let e = r + w;
        self.fill([cx - e, cy - e, cx + e, cy + e], c, 1.0, move |x, y| {
            let (dx, dy) = (x - cx, y - cy);
            if keep(dy.atan2(dx)) { (dx.hypot(dy) - r).abs() - w / 2.0 } else { 1.0 }
        });
    }

    /// Texto com a linha de base em `y`.
    fn text(&mut self, font: &FontRef, px: f32, (x, y): (f32, f32), c: Color, text: &str) {
        let k = self.canvas.scale as f32;
        let f = font.as_scaled(size(font, px * k));
        let mut pen = (x + self.at.0) * k;
        let base = ((y + self.at.1) * k).round();
        for ch in text.chars() {
            let id = f.glyph_id(ch);
            let g = id.with_scale_and_position(f.scale(), ab_glyph::point(pen, base));
            pen += f.h_advance(id);
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, cover| {
                    let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    self.blend(px, py, c, cover.min(1.0) * self.alpha);
                });
            }
        }
    }

    fn logo(&mut self, x: f32, y: f32, side: f32) {
        let k = self.canvas.scale as f32;
        let n = (side * k).round().max(1.0) as u32;
        let img = crate::icon::rgba(n, crate::icon::State::Idle);
        let (ox, oy) = (((x + self.at.0) * k) as i32, ((y + self.at.1) * k) as i32);
        for (i, p) in img.as_chunks::<4>().0.iter().enumerate() {
            let c = [p[0] as f32, p[1] as f32, p[2] as f32];
            let (dx, dy) = ((i as u32 % n) as i32, (i as u32 / n) as i32);
            self.blend(ox + dx, oy + dy, c, p[3] as f32 / 255.0 * self.alpha);
        }
    }

    /// Símbolo da operação em uma caixa de 20 por 20.
    fn icon(&mut self, icon: Icon, x: f32, y: f32) {
        let c = TEXT;
        let w = 1.6;
        let p = |a: f32, b: f32| (x + a, y + b);
        let r = |a: f32, b: f32, c: f32, d: f32| [x + a, y + b, x + c, y + d];
        match icon {
            Icon::App => self.logo(x - 2.0, y - 2.0, 24.0),
            Icon::Record => {
                self.ring(p(10.0, 10.0), 8.0, w, c, |_| true);
                self.circle(p(10.0, 10.0), 4.0, rgb(0xFF4545));
            }
            Icon::Replay => {
                self.ring(p(10.0, 10.5), 7.5, w, c, |a| !(-1.5..-0.35).contains(&a));
                self.line(p(10.0, 3.0), p(13.2, 0.4), w, c);
                self.line(p(10.0, 3.0), p(13.2, 5.8), w, c);
                self.line(p(10.0, 6.8), p(10.0, 10.8), w, c);
                self.line(p(10.0, 10.8), p(12.8, 12.4), w, c);
            }
            Icon::Shot => {
                self.outline(r(1.0, 4.5, 19.0, 17.5), 3.0, w, c);
                self.line(p(7.2, 3.6), p(12.8, 3.6), 2.4, c);
                self.ring(p(10.0, 11.0), 3.4, w, c, |_| true);
            }
            Icon::Region => {
                for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                    let q = |a: f32, b: f32| p(10.0 + a * sx, 10.0 + b * sy);
                    self.line(q(8.0, 8.0), q(8.0, 3.5), w, c);
                    self.line(q(8.0, 8.0), q(3.5, 8.0), w, c);
                }
                self.circle(p(10.0, 10.0), 1.8, ACCENT);
            }
            Icon::Copy => {
                self.outline(r(6.5, 6.5, 18.0, 18.5), 2.4, w, c);
                self.line(p(13.0, 2.4), p(4.0, 2.4), w, c);
                self.line(p(2.6, 3.8), p(2.6, 13.4), w, c);
            }
            Icon::Microphone => {
                self.outline(r(6.6, 1.0, 13.4, 12.0), 3.4, w, c);
                self.ring(p(10.0, 9.0), 6.2, w, c, |a| a > 0.0);
                self.line(p(10.0, 15.4), p(10.0, 18.4), w, c);
            }
        }
    }

    /// Resultado da operação, no canto do símbolo.
    fn badge(&mut self, tone: Tone, cx: f32, cy: f32) {
        if tone == Tone::Info {
            return;
        }
        let (c, w) = (BACK, 1.5);
        self.circle((cx, cy), 8.0, BACK);
        self.circle((cx, cy), 6.5, tone.color());
        match tone {
            Tone::Success => {
                self.line((cx - 2.8, cy + 0.2), (cx - 0.8, cy + 2.2), w, c);
                self.line((cx - 0.8, cy + 2.2), (cx + 2.9, cy - 2.0), w, c);
            }
            Tone::Error => {
                self.line((cx - 2.2, cy - 2.2), (cx + 2.2, cy + 2.2), w, c);
                self.line((cx - 2.2, cy + 2.2), (cx + 2.2, cy - 2.2), w, c);
            }
            _ => {
                self.line((cx, cy - 3.0), (cx, cy + 0.6), w, c);
                self.circle((cx, cy + 3.0), 0.9, c);
            }
        }
    }

    fn card(&mut self, l: &Layout, opacity: f32) {
        let (regular, semibold) = fonts();
        let h = l.height;
        self.rounded([0.0, 0.0, WIDTH, h], 8.0, BACK, opacity);
        self.outline([0.0, 0.0, WIDTH, h], 8.0, 1.0, BORDER);
        // Detalhe lateral, dentro dos cantos arredondados.
        let line = if l.tone == Tone::Error { l.tone.color() } else { ACCENT };
        let shape = rounded([0.0, 0.0, WIDTH, h], 8.0);
        self.fill([0.0, 0.0, 4.0, h], line, 1.0, move |x, y| shape(x, y).max(x - 3.0));

        let ty = (h - 38.0) / 2.0;
        self.rounded([14.0, ty, 52.0, ty + 38.0], 7.0, TILE, 1.0);
        self.outline([14.0, ty, 52.0, ty + 38.0], 7.0, 1.0, BORDER);
        self.icon(l.icon, 23.0, ty + 9.0);
        self.badge(l.tone, 50.0, ty + 35.0);
        if l.icon != Icon::App {
            self.logo(WIDTH - 30.0, 10.0, 17.0);
        }
        let mut y = (h - l.text_height()) / 2.0 + 13.5;
        self.text(semibold, 14.0, (TEXT_X, y), TEXT, &l.title);
        y += 19.0;
        for t in &l.body {
            self.text(regular, 12.5, (TEXT_X, y), MUTED, t);
            y += LINE;
        }
    }
}

fn rounded([x0, y0, x1, y1]: [f32; 4], r: f32) -> impl Fn(f32, f32) -> f32 {
    move |x, y| {
        let dx = (x - (x0 + x1) / 2.0).abs() - (x1 - x0) / 2.0 + r;
        let dy = (y - (y0 + y1) / 2.0).abs() - (y1 - y0) / 2.0 + r;
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
    }
}

fn segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

struct Layout {
    icon: Icon,
    tone: Tone,
    title: String,
    body: Vec<String>,
    height: f32,
}

impl Layout {
    fn new(c: &Card, count: u32) -> Self {
        let (regular, semibold) = fonts();
        let title = if count > 1 { format!("{} ({count})", c.title) } else { c.title.clone() };
        // O logotipo ocupa o fim da primeira linha.
        let title = ellipsis(semibold, 14.0, &title, TEXT_W - 22.0);
        let body = wrap(regular, 12.5, &c.body, TEXT_W);
        let mut l = Self { icon: c.icon, tone: c.tone, title, body, height: 0.0 };
        l.height = (l.text_height() + 30.0).max(64.0);
        l
    }

    fn text_height(&self) -> f32 {
        18.0 + self.body.len() as f32 * LINE
    }
}

/// A pilha inteira, com a margem até a borda da tela. Cada cartão vem com a
/// contagem e o quanto dele já entrou.
pub(super) fn stack(cards: &[(&Card, u32, f32)], look: &Look, scale: f64) -> Canvas {
    let layouts: Vec<_> = cards.iter().map(|(c, n, _)| Layout::new(c, *n)).collect();
    let total = layouts.iter().map(|l| l.height + GAP).sum::<f32>() - GAP + 2.0 * MARGIN;
    // Múltiplos da parte inteira da escala, como o Wayland exige.
    let unit = (scale as u32).max(1);
    let px = |v: f32| ((v as f64 * scale).ceil() as u32).next_multiple_of(unit);
    let (w, h) = (px(WIDTH + 2.0 * MARGIN), px(total));
    let canvas = Canvas { width: w, height: h, scale, pixels: vec![0; w as usize * h as usize * 4] };
    let mut p = Painter { canvas, at: (0.0, 0.0), alpha: 1.0 };
    let bottom = matches!(look.corner, Corner::BottomLeft | Corner::BottomCenter | Corner::BottomRight);
    let mut y = MARGIN;
    // O mais novo fica junto da borda da tela.
    let order: Vec<usize> =
        if bottom { (0..layouts.len()).collect() } else { (0..layouts.len()).rev().collect() };
    for i in order {
        let away = (1.0 - cards[i].2) * SLIDE;
        let (dx, dy) = match look.corner {
            Corner::TopLeft | Corner::BottomLeft => (-away, 0.0),
            Corner::TopRight | Corner::BottomRight => (away, 0.0),
            Corner::TopCenter => (0.0, -away),
            Corner::BottomCenter => (0.0, away),
        };
        p.at = (MARGIN + dx, y + dy);
        p.alpha = cards[i].2;
        p.card(&layouts[i], look.opacity.clamp(0.2, 1.0));
        y += layouts[i].height + GAP;
    }
    p.canvas
}

/// Um aviso como ele aparece na tela, para a prévia das configurações.
pub struct Sketch {
    pub width: u32,
    pub height: u32,
    /// RGBA com alfa pré-multiplicado.
    pub rgba: Vec<u8>,
}

pub fn sketch(card: &Card, look: &Look, scale: f64) -> Sketch {
    let mut c = stack(&[(card, 1, 1.0)], look, scale);
    c.pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
    Sketch { width: c.width, height: c.height, rgba: c.pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look {
        Look { corner: Corner::TopRight, seconds: 3.0, opacity: 0.95, monitor: None }
    }

    #[test]
    fn long_texts_stay_inside() {
        let (f, _) = fonts();
        for t in [
            "Falha ao salvar replay porque não há espaço suficiente no armazenamento escolhido",
            "/home/alguem/Videos/RustClipper/UmNomeDeArquivoMuitoLongoSemEspacos/arquivo.mp4",
        ] {
            let lines = wrap(f, 12.5, t, TEXT_W);
            assert_eq!(lines.len(), 2);
            assert!(lines.iter().all(|l| !l.is_empty() && width(f, 12.5, l) <= TEXT_W), "{lines:?}");
        }
        assert_eq!(wrap(f, 12.5, "2560 × 1440 • PNG", TEXT_W), ["2560 × 1440 • PNG"]);
        assert!(wrap(f, 12.5, " ", TEXT_W).is_empty());
    }

    #[test]
    fn size_follows_the_scale_and_the_suggested_limits() {
        let mut c = Card {
            icon: Icon::Shot,
            tone: Tone::Success,
            title: "Captura de tela salva".into(),
            body: "2560 × 1440 • PNG".into(),
            group: None,
        };
        assert_eq!(Layout::new(&c, 1).height, 65.0);
        let (a, b) = (stack(&[(&c, 1, 1.0)], &look(), 1.0), stack(&[(&c, 1, 1.0)], &look(), 1.25));
        assert_eq!((a.width, b.width), (388, 485));
        // Margem transparente, cartão quase opaco.
        assert_eq!(a.pixels[3], 0);
        let middle = (a.height as usize / 2 * a.width as usize + 100) * 4;
        assert!(a.pixels[middle + 3] >= 242);
        // Fora da tela, nada é desenhado.
        assert!(stack(&[(&c, 1, 0.0)], &look(), 1.0).pixels.iter().all(|p| *p == 0));
        c.body = "palavra ".repeat(60);
        assert!(Layout::new(&c, 1).height <= 96.0);
    }
}
