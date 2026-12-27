//! GIF com paleta global calculada a partir do próprio trecho, pontilhamento
//! configurável e transparência entre frames para reduzir o tamanho.

use crate::export::{Cancel, Progress, decode_ranges_rgba};
use crate::frames::Frame;
use anyhow::{Result, bail};
use rustclipper_core::packet::SECOND;
use rustclipper_core::settings::Rect;
use rustclipper_core::timeline::Range;
use std::borrow::Cow;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dither {
    None,
    #[default]
    Bayer,
    FloydSteinberg,
}

#[derive(Debug, Clone)]
pub struct GifOptions {
    pub width: u32,
    pub fps: u32,
    pub colors: u32,
    pub looped: bool,
    pub dither: Dither,
    pub crop: Option<Rect>,
}

/// O formato mede o intervalo em centésimos de segundo e navegadores tratam
/// menos de 2 centésimos como 10, então 50 FPS é o máximo real.
pub const MAX_FPS: u32 = 50;

struct Palette {
    rgb: Vec<u8>,
    /// Tabela 5-5-5 para achar a cor mais próxima sem busca por pixel.
    lut: Vec<u8>,
}

impl Palette {
    fn build(samples: &[u8], colors: usize) -> Self {
        // Um índice fica reservado para "igual ao frame anterior".
        let colors = colors.clamp(8, 256) - 1;
        let q = color_quant::NeuQuant::new(5, colors.max(64), samples);
        let mut rgb: Vec<u8> = q.color_map_rgb();
        rgb.truncate(colors.max(64) * 3);
        if colors < 64 {
            // O NeuQuant exige 64 cores; escolhe um subconjunto espalhado.
            rgb = spread(&rgb, colors);
        }
        let mut lut = vec![0u8; 1 << 15];
        for (i, slot) in lut.iter_mut().enumerate() {
            let c = |s: usize| (((i >> s) & 31) * 255 / 31) as i32;
            *slot = nearest(&rgb, [c(10), c(5), c(0)]);
        }
        Self { rgb, lut }
    }

    fn index(&self, c: [i32; 3]) -> u8 {
        let q = |v: i32| (v.clamp(0, 255) as usize * 31 + 127) / 255;
        self.lut[q(c[0]) << 10 | q(c[1]) << 5 | q(c[2])]
    }

    fn transparent(&self) -> u8 {
        (self.rgb.len() / 3) as u8
    }
}

fn dist(a: &[u8; 3], c: [i32; 3]) -> i32 {
    let d = [a[0] as i32 - c[0], a[1] as i32 - c[1], a[2] as i32 - c[2]];
    // Pesos próximos da sensibilidade do olho a cada canal.
    3 * d[0] * d[0] + 6 * d[1] * d[1] + d[2] * d[2]
}

fn nearest(rgb: &[u8], c: [i32; 3]) -> u8 {
    rgb.as_chunks::<3>().0.iter().enumerate().min_by_key(|(_, p)| dist(p, c)).map_or(0, |(i, _)| i as u8)
}

/// Seleção gulosa das cores mais distantes entre si.
fn spread(rgb: &[u8], n: usize) -> Vec<u8> {
    let all: Vec<[i32; 3]> =
        rgb.as_chunks::<3>().0.iter().map(|p| [p[0] as i32, p[1] as i32, p[2] as i32]).collect();
    let mut out: Vec<u8> = rgb[..3].to_vec();
    while out.len() / 3 < n.min(all.len()) {
        let next =
            all.iter().max_by_key(|c| out.as_chunks::<3>().0.iter().map(|p| dist(p, **c)).min().unwrap_or(0));
        let Some(c) = next else { break };
        out.extend(c.iter().map(|v| *v as u8));
    }
    out
}

const BAYER: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

fn quantize(f: &Frame, p: &Palette, dither: Dither) -> Vec<u8> {
    let (w, h) = (f.width as usize, f.height as usize);
    let mut out = vec![0u8; w * h];
    match dither {
        Dither::None | Dither::Bayer => {
            for (i, px) in f.rgba.as_chunks::<4>().0.iter().enumerate() {
                let d = if dither == Dither::Bayer {
                    (BAYER[i / w % 4][i % w % 4] * 2 - 15) * 16 / 32
                } else {
                    0
                };
                out[i] = p.index([px[0] as i32 + d, px[1] as i32 + d, px[2] as i32 + d]);
            }
        }
        Dither::FloydSteinberg => {
            let mut cur = vec![[0i32; 3]; w + 2];
            let mut next = vec![[0i32; 3]; w + 2];
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let px = &f.rgba[i * 4..];
                    let c: [i32; 3] =
                        std::array::from_fn(|k| (px[k] as i32 + cur[x + 1][k] / 16).clamp(0, 255));
                    let idx = p.index(c);
                    out[i] = idx;
                    let chosen = &p.rgb[idx as usize * 3..];
                    for k in 0..3 {
                        let e = c[k] - chosen[k] as i32;
                        cur[x + 2][k] += e * 7;
                        next[x][k] += e * 3;
                        next[x + 1][k] += e * 5;
                        next[x + 2][k] += e;
                    }
                }
                std::mem::swap(&mut cur, &mut next);
                next.fill([0; 3]);
            }
        }
    }
    out
}

fn total(ranges: &[Range]) -> i64 {
    ranges.iter().map(|r| r.len()).sum()
}

/// Amostras de cor distribuídas por todo o trecho.
fn sample_palette(input: &Path, ranges: &[Range], o: &GifOptions, cancel: &Cancel) -> Result<Palette> {
    let mut samples = Vec::new();
    let fps = (24.0 / (total(ranges) as f64 / 1e9)).clamp(1.0, o.fps as f64).ceil() as u32;
    let small = GifOptions { width: o.width.min(320), fps, ..o.clone() };
    decode_ranges_rgba(input, ranges, &small, cancel, |f| {
        if samples.len() < 8_000_000 {
            samples.extend(f.rgba.as_chunks::<4>().0.iter().step_by(3).flatten());
        }
        Ok(true)
    })?;
    if samples.is_empty() {
        bail!("o trecho selecionado não tem frames");
    }
    Ok(Palette::build(&samples, o.colors as usize))
}

fn encode(
    input: &Path,
    ranges: &[Range],
    o: &GifOptions,
    out: impl Write,
    max_frames: Option<usize>,
    cancel: &Cancel,
    mut progress: impl FnMut(f32),
) -> Result<usize> {
    let palette = sample_palette(input, ranges, o, cancel)?;
    let clear = palette.transparent();
    let mut table = palette.rgb.clone();
    table.extend([0, 0, 0]);
    let mut enc: Option<gif::Encoder<_>> = None;
    let mut out = Some(out);
    let mut prev: Vec<u8> = vec![];
    let mut n = 0usize;
    let expected = (total(ranges) as f64 / 1e9 * o.fps as f64).max(1.0);
    decode_ranges_rgba(input, ranges, o, cancel, |f| {
        let (w, h) = (f.width as u16, f.height as u16);
        if enc.is_none()
            && let Some(w_) = out.take()
        {
            let mut e = gif::Encoder::new(w_, w, h, &table)?;
            if o.looped {
                e.set_repeat(gif::Repeat::Infinite)?;
            }
            enc = Some(e);
        }
        let Some(e) = &mut enc else { return Ok(false) };
        let px = quantize(&f, &palette, o.dither);
        let delta: Vec<u8> = if prev.is_empty() {
            px.clone()
        } else {
            px.iter().zip(&prev).map(|(a, b)| if a == b { clear } else { *a }).collect()
        };
        // Alterna centésimos para manter a duração total exata (ex.: 30 FPS).
        let at = |i: usize| (i as f64 * 100.0 / o.fps as f64).round() as u16 as i64;
        let frame = gif::Frame {
            width: w,
            height: h,
            delay: (at(n + 1) - at(n)).rem_euclid(65536).max(2) as u16,
            transparent: Some(clear),
            dispose: gif::DisposalMethod::Keep,
            buffer: Cow::Owned(delta),
            ..Default::default()
        };
        e.write_frame(&frame)?;
        prev = px;
        n += 1;
        progress((n as f64 / expected).min(1.0) as f32);
        Ok(max_frames.is_none_or(|m| n < m))
    })?;
    if n == 0 {
        bail!("o trecho selecionado não tem frames");
    }
    Ok(n)
}

pub fn export(
    input: &Path,
    ranges: &[Range],
    o: &GifOptions,
    out: &Path,
    cancel: &Cancel,
    progress: Progress,
) -> Result<()> {
    let file = BufWriter::new(File::create(out)?);
    encode(input, ranges, o, file, None, cancel, progress)?;
    Ok(())
}

/// Codifica uma amostra curta do meio do trecho e extrapola. Devolve o tamanho
/// estimado e os bytes da amostra, usados como prévia animada.
pub fn estimate(input: &Path, ranges: &[Range], o: &GifOptions, cancel: &Cancel) -> Result<(u64, Vec<u8>)> {
    let longest = ranges.iter().max_by_key(|r| r.len()).copied();
    let Some(r) = longest else { bail!("nada selecionado") };
    let len = r.len().min(SECOND);
    let start = r.start + (r.len() - len) / 2;
    let sample = [Range { start, end: start + len }];
    let mut bytes = Vec::new();
    let n = encode(input, &sample, o, &mut bytes, Some(o.fps as usize), cancel, |_| {})?;
    let frames = total(ranges) as f64 / 1e9 * o.fps as f64;
    Ok(((bytes.len() as f64 * frames / n as f64) as u64, bytes))
}
