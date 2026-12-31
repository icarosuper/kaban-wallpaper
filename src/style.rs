//! The conversion styles: they pick the character and color of each cell.

use crate::format::Cell;
use crate::render::{ink, rgb565};
use anyhow::Result as Fallible;
use clap::{Args, ValueEnum};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Style {
    /// Classic: the brighter the area, the fuller the character
    Brightness,
    /// Outlines in | / - \ _ over a darkened brightness fill
    Contour,
    /// Outlines only, no fill
    Lines,
    /// Blocks ░▒▓█
    Blocks,
    /// Braille dots: 8 per character, the most detailed
    Braille,
}

/// Appearance settings, shared by `convert` and `compare`.
#[derive(Args, Clone)]
pub struct Look {
    /// Screen size in pixels, e.g. 1920x1080 [default: the largest monitor's]
    #[arg(long, value_parser = parse_size)]
    pub size: Option<(u32, u32)>,
    /// What to do when the video's aspect ratio differs from the screen's
    #[arg(long, value_enum, default_value_t = Fit::Cover)]
    pub fit: Fit,
    /// Crop of the original: WIDTHxHEIGHT+X+Y
    #[arg(long, value_parser = parse_crop)]
    pub crop: Option<Crop>,
    /// Brightens the image (1 = original); applied on top of the automatic tone
    #[arg(long, default_value_t = 1.0)]
    pub gain: f32,
    /// Lower brightens the midtones, higher darkens them, e.g. 1.6 [default: automatic, based on the video]
    #[arg(long)]
    pub contrast: Option<f32>,
    /// Line sharpening (0 = off)
    #[arg(long, default_value_t = 1.0, value_parser = parse_sharpen)]
    pub sharpen: f32,
    /// Minimum contrast to become an outline; lower = more lines (contour and lines)
    #[arg(long, default_value_t = 0.1)]
    pub edge: f32,
    /// Outline color in `contour`: light over a darkened fill, or dark over a bright fill, like ink
    #[arg(long, value_enum, default_value_t = Outline::Light)]
    pub outline: Outline,
    /// Fill characters, in any order: the program measures how much each one fills
    #[arg(long)]
    ramp: Option<String>,
    /// Use a single color, e.g. "#33ff66"
    #[arg(long, value_parser = parse_color)]
    mono: Option<[u8; 3]>,
    /// Background color
    #[arg(long, default_value = "#000000", value_parser = parse_color)]
    pub background: [u8; 3],
    /// How much of the color shows behind the characters, from 0 to 1 [default: 0.3; 0 in `lines` and with --mono]
    #[arg(long, value_parser = parse_unit)]
    bg: Option<f32>,
    /// Ignore color changes up to this value (0 to 255); reduces flicker and CPU usage
    #[arg(long, default_value_t = 8)]
    smooth: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Outline {
    /// Bright lines over a darkened fill
    Light,
    /// Dark lines over a bright fill, for bright videos with drawn outlines
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Fit {
    /// Fill the screen, cropping what is left over from the video
    Cover,
    /// Show the whole video, with margins
    Contain,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub w: u32,
    pub h: u32,
    pub x: u32,
    pub y: u32,
}

fn parse_crop(s: &str) -> Result<Crop, String> {
    let n: Vec<u32> = s
        .split(['x', '+'])
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|e: std::num::ParseIntError| e.to_string())?;
    match n[..] {
        [w, h, x, y] if w > 0 && h > 0 => Ok(Crop { w, h, x, y }),
        _ => Err("use WIDTHxHEIGHT+X+Y".into()),
    }
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let parse = || s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
    parse()
        .filter(|(w, h)| (64..=16384).contains(w) && (64..=16384).contains(h))
        .ok_or("use WIDTHxHEIGHT, from 64 to 16384".into())
}

fn parse_sharpen(s: &str) -> Result<f32, String> {
    s.parse()
        .ok()
        .filter(|v| (0.0..=5.0).contains(v))
        .ok_or("use a value from 0 to 5".into())
}

fn parse_unit(s: &str) -> Result<f32, String> {
    s.parse()
        .ok()
        .filter(|v| (0.0..=1.0).contains(v))
        .ok_or("use a value from 0 to 1".into())
}

fn parse_color(s: &str) -> Result<[u8; 3], String> {
    let hex = s.trim_start_matches('#');
    let v = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6).ok_or("use #rrggbb")?;
    let [_, r, g, b] = v.to_be_bytes();
    Ok([r, g, b])
}

/// Outlines, in the order they enter the character list.
const EDGES: [char; 5] = ['|', '/', '-', '\\', '_'];
/// Brightness of the fill under light outlines (×256).
const FILL_UNDER_CONTOUR: u32 = 180;
/// Brightness of the dark outlines, relative to the fill (×256): black would hide their color.
const INK: u32 = 90;
/// 2×4 Bayer matrix for the braille dots, in 1/16.
const DITHER: [[f32; 2]; 4] = [[1.0, 9.0], [13.0, 5.0], [3.0, 11.0], [15.0, 7.0]];
/// Bit of each braille dot, by row and column.
pub const BRAILLE_BITS: [[u8; 2]; 4] = [[0, 3], [1, 4], [2, 5], [6, 7]];

impl Style {
    /// Image samples per cell (width, height).
    pub fn samples(self) -> (usize, usize) {
        match self {
            Style::Brightness | Style::Blocks => (1, 1),
            Style::Contour | Style::Lines => (3, 4),
            Style::Braille => (2, 4),
        }
    }

    pub fn glyphs(self, look: &Look) -> Vec<char> {
        let ramp = |default: &str| look.ramp.as_deref().unwrap_or(default).chars().collect::<Vec<_>>();
        match self {
            Style::Brightness => ramp(" .:-=+*#%@"),
            Style::Contour => [ramp(" .:-=+*#%@"), EDGES.to_vec()].concat(),
            Style::Lines => [vec![' '], EDGES.to_vec()].concat(),
            Style::Blocks => ramp(" ░▒▓█"),
            Style::Braille => ('\u{2800}'..='\u{28ff}').collect(),
        }
    }
}

impl Look {
    /// Value of `Header::tint`.
    pub fn tint(&self, style: Style) -> u8 {
        // In `lines` the empty background is the style; with a single color, the background would be all the same.
        let default = if style == Style::Lines || self.mono.is_some() { 0.0 } else { 0.3 };
        (self.bg.unwrap_or(default) * 255.0).round() as u8
    }
}

/// How the video's brightness (0 to 255) becomes tone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub black: f32,
    pub white: f32,
    pub contrast: f32,
}

impl Tone {
    /// Maximum contrast in automatic mode, also used when there is nothing to measure.
    const CONTRAST: f32 = 1.6;

    pub fn manual(contrast: f32) -> Self {
        Self {
            black: 0.0,
            white: 255.0,
            contrast,
        }
    }

    /// Brightens dark videos until the median brightness reaches a midtone. Bright ones stay as they are:
    /// stretching their contrast would wipe out the dark parts. `histogram` counts the pixels at each brightness.
    pub fn auto(histogram: &[u64; 256]) -> Self {
        let total: u64 = histogram.iter().sum();
        let at = |q: f64| {
            let mut left = (total as f64 * q) as u64;
            histogram
                .iter()
                .position(|&n| {
                    left < n || {
                        left -= n;
                        false
                    }
                })
                .unwrap_or(255) as f32
        };
        if total == 0 {
            return Self::manual(Self::CONTRAST);
        }
        let black = (at(0.01) / 2.0).min(16.0);
        let white = at(0.99).max(black + 30.0).min(255.0);
        let middle = ((at(0.5) - black) / (white - black)).clamp(0.02, 0.98);
        let contrast = 0.55f32.ln() / middle.ln();
        if contrast >= Self::CONTRAST {
            Self::manual(Self::CONTRAST)
        } else {
            Self {
                black,
                white,
                contrast: contrast.max(0.6),
            }
        }
    }

    fn level(&self, v: usize, gain: f32) -> f32 {
        ((v as f32 - self.black).max(0.0) * gain / (self.white - self.black)).min(1.0)
    }
}

pub struct Mapper {
    style: Style,
    cols: usize,
    /// Output tone (0 to 1) for each brightness.
    tone: [f32; 256],
    /// Color factor (×256) based on the strongest channel: brightens without clipping or shifting the hue.
    boost: [u32; 256],
    /// Characters that draw nothing and need no color.
    blank: Vec<bool>,
    /// Fill character for each brightness.
    fill: [u8; 256],
    /// Position of the first outline in the character list.
    first_edge: usize,
    mono: Option<[u8; 3]>,
    smooth: u8,
    edge: f32,
    /// Brightness of the `contour` fill (×256).
    contour_fill: u32,
    ink: bool,
    /// Source color used in each cell, for smoothing.
    last: Vec<[u8; 3]>,
    /// Outline or braille pattern of each cell.
    shape: Vec<Option<u8>>,
    pub cells: Vec<Cell>,
}

impl Mapper {
    pub fn new(style: Style, look: &Look, tone: Tone, (cols, rows): (usize, usize), cell: (u8, u8)) -> Fallible<Self> {
        let glyphs = style.glyphs(look);
        let first_edge = match style {
            Style::Contour | Style::Lines => glyphs.len() - EDGES.len(),
            _ => glyphs.len(),
        };
        let level = |v: usize| tone.level(v, look.gain);
        let tone = std::array::from_fn(|v| level(v).powf(tone.contrast));
        // The character whose ink is closest to the tone.
        let ink = ink(&glyphs[..first_edge], cell)?;
        let nearest = |t: f32| {
            (0..first_edge)
                .min_by(|&a, &b| (ink[a] - t).abs().total_cmp(&(ink[b] - t).abs()))
                .unwrap_or(0)
        };
        let tinted = look.tint(style) > 0;
        Ok(Self {
            style,
            cols,
            fill: tone.map(|t| nearest(t) as u8),
            first_edge,
            tone,
            // The exponent < 1 compensates for the background showing between the characters.
            boost: std::array::from_fn(|v| (level(v.max(1)).powf(0.7) * 255.0 / v.max(1) as f32 * 256.0) as u32),
            blank: glyphs.iter().map(|&c| !tinted && (c.is_whitespace() || c == '\u{2800}')).collect(),
            mono: look.mono,
            smooth: look.smooth,
            edge: look.edge,
            contour_fill: if look.outline == Outline::Dark { 256 } else { FILL_UNDER_CONTOUR },
            ink: style == Style::Contour && look.outline == Outline::Dark,
            last: vec![[0; 3]; cols * rows],
            shape: vec![None; cols * rows],
            cells: vec![Cell::UNDRAWN; cols * rows],
        })
    }

    /// Updates `cells` from an RGB image with `samples()` pixels per cell.
    pub fn frame(&mut self, rgb: &[u8]) {
        let (sx, sy) = self.style.samples();
        let width = self.cols * sx;
        let edges = matches!(self.style, Style::Contour | Style::Lines).then(|| self.edges(rgb));
        for i in 0..self.cells.len() {
            let (x0, y0) = (i % self.cols * sx, i / self.cols * sy);
            let pixel = |x: usize, y: usize| {
                let p = ((y0 + y) * width + x0 + x) * 3;
                [rgb[p], rgb[p + 1], rgb[p + 2]]
            };
            let mut sum = [0u32; 3];
            for y in 0..sy {
                for x in 0..sx {
                    pixel(x, y).iter().zip(&mut sum).for_each(|(&v, s)| *s += v as u32);
                }
            }
            let mean = sum.map(|s| (s / (sx * sy) as u32) as u8);
            let shape = match &edges {
                Some(e) => e[i],
                None if self.style == Style::Braille => Some(self.dots(self.shape[i].unwrap_or(0), pixel)),
                None => None,
            };
            let steady = mean.iter().zip(&self.last[i]).all(|(a, b)| a.abs_diff(*b) <= self.smooth);
            if steady && shape == self.shape[i] && self.cells[i] != Cell::UNDRAWN {
                continue;
            }
            self.last[i] = mean;
            self.shape[i] = shape;
            self.cells[i] = self.cell(mean, shape);
        }
    }

    fn cell(&self, rgb: [u8; 3], shape: Option<u8>) -> Cell {
        // Brightness from the strongest channel, so saturated colors do not vanish.
        let max = rgb[0].max(rgb[1]).max(rgb[2]);
        let fill = self.fill[max as usize] as usize;
        let (glyph, strength) = match (self.style, shape) {
            (Style::Braille, Some(dots)) => (dots as usize, self.boost[max as usize]),
            (_, Some(edge)) if self.ink => (self.first_edge + edge as usize, self.boost[max as usize] * INK >> 8),
            // Outline in the local color, at full brightness: dark lines would vanish into the background.
            (_, Some(edge)) => (self.first_edge + edge as usize, 255 * 256 / max.max(1) as u32),
            (Style::Contour, None) => (fill, self.boost[max as usize] * self.contour_fill >> 8),
            _ => (fill, self.boost[max as usize]),
        };
        if self.blank[glyph] {
            return Cell {
                glyph: glyph as u16,
                color: 0,
            };
        }
        let scale = |c: [u8; 3], k: u32| c.map(|v| ((v as u32 * k) >> 8).min(255) as u8);
        let [r, g, b] = match self.mono {
            Some(c) if self.ink && shape.is_some() => scale(c, INK),
            Some(c) if self.style == Style::Contour && shape.is_none() => scale(c, self.contour_fill),
            Some(c) => c,
            None => scale(rgb, strength),
        };
        Cell {
            glyph: glyph as u16,
            color: rgb565(r, g, b),
        }
    }

    /// Lights the dots by dithering; `old` adds inertia, to avoid flicker.
    fn dots(&self, old: u8, pixel: impl Fn(usize, usize) -> [u8; 3]) -> u8 {
        let mut out = 0;
        for (y, row) in BRAILLE_BITS.iter().enumerate() {
            for (x, &bit) in row.iter().enumerate() {
                let [r, g, b] = pixel(x, y);
                let was_on = old >> bit & 1 == 1;
                let inertia = self.smooth as f32 / 255.0 * if was_on { 0.5 } else { -0.5 };
                if self.tone[r.max(g).max(b) as usize] + inertia > DITHER[y][x] / 16.0 {
                    out |= 1 << bit;
                }
            }
        }
        out
    }

    /// Outline of each cell. Works like Canny, on the samples: color gradient, thinning, and weak strokes kept only
    /// when they continue a strong one. Each cell then takes the character closest to the direction of its stroke.
    fn edges(&self, rgb: &[u8]) -> Vec<Option<u8>> {
        let (sx, sy) = self.style.samples();
        let (w, h) = (self.cols * sx, self.cells.len() / self.cols * sy);
        let cell_of = |p: usize| p / w / sy * self.cols + p % w / sx;
        let field = blur(&gradients(rgb, w, h), w, h);

        let strength: Vec<f32> = field.iter().map(Tensor::strength).collect();
        // An existing outline only goes away with some slack, to avoid blinking.
        let min = |p: usize| self.edge * if self.shape[cell_of(p)].is_some() { 0.75 } else { 1.0 };
        // Thinning: only the strongest sample across the stroke remains.
        let mut ridge = vec![false; w * h];
        for y in 1..h.saturating_sub(1) {
            for p in y * w + 1..(y + 1) * w - 1 {
                if strength[p] < min(p) * WEAK {
                    continue;
                }
                let across = [1, w + 1, w, w - 1][field[p].step()];
                ridge[p] = strength[p] > strength[p - across] && strength[p] >= strength[p + across];
            }
        }

        // Follows each stroke; it stays if some part is strong and it is not just a speck.
        let mut strokes = vec![(Tensor::default(), 0u32, 0.0f32); self.cells.len()];
        let mut stroke = Vec::new();
        for start in 0..w * h {
            if !std::mem::take(&mut ridge[start]) {
                continue;
            }
            stroke.clear();
            stroke.push(start);
            let mut next = 0;
            while let Some(&p) = stroke.get(next) {
                next += 1;
                // The border is never part of a stroke, so the neighbors always exist.
                for q in [p - w - 1, p - w, p - w + 1, p - 1, p + 1, p + w - 1, p + w, p + w + 1] {
                    if std::mem::take(&mut ridge[q]) {
                        stroke.push(q);
                    }
                }
            }
            if stroke.len() < MIN_STROKE || !stroke.iter().any(|&p| strength[p] >= min(p)) {
                continue;
            }
            for &p in &stroke {
                let (sum, count, height) = &mut strokes[cell_of(p)];
                sum.add(&field[p], 1.0);
                *count += 1;
                *height += ((p / w % sy) as f32 + 0.5) / sy as f32;
            }
        }

        let rows = self.cells.len() / self.cols;
        (0..strokes.len())
            .map(|i| {
                let (sum, count, height) = &strokes[i];
                if *count < 2 {
                    return None;
                }
                let step = sum.step();
                // A stroke running along the border of two cells would show up twice: the one with less of it leaves.
                let (dx, dy) = [(1, 0), (1, 1), (0, 1), (-1, 1)][step];
                let (col, row) = ((i % self.cols) as i32, (i / self.cols) as i32);
                let neighbor = |s: i32| {
                    let (c, r) = (col + dx * s, row + dy * s);
                    let inside = (0..self.cols as i32).contains(&c) && (0..rows as i32).contains(&r);
                    if inside {
                        strokes[r as usize * self.cols + c as usize].1
                    } else {
                        0
                    }
                };
                if *count == 2 && (neighbor(-1) >= 2 || neighbor(1) > 2) {
                    return None;
                }
                let low = height / *count as f32 > 0.65;
                Some(if step == 2 && low { 4 } else { step as u8 })
            })
            .collect()
    }
}

/// How much of the minimum contrast is enough for a stroke that continues a strong one.
const WEAK: f32 = 0.45;
/// Shortest stroke, in samples: about two characters.
const MIN_STROKE: usize = 7;

/// Sum of gradient products: opposite sides of a thin line do not cancel out.
#[derive(Clone, Copy, Default)]
struct Tensor {
    xx: f32,
    yy: f32,
    xy: f32,
}

impl Tensor {
    fn add(&mut self, t: &Tensor, k: f32) {
        self.xx += t.xx * k;
        self.yy += t.yy * k;
        self.xy += t.xy * k;
    }

    /// Contrast along the dominant direction.
    fn strength(&self) -> f32 {
        let spread = ((self.xx - self.yy).powi(2) + 4.0 * self.xy * self.xy).sqrt();
        ((self.xx + self.yy + spread) / 2.0).sqrt()
    }

    /// Gradient angle in 45° steps: 0 → vertical line, 2 → horizontal.
    fn step(&self) -> usize {
        let angle = 0.5 * (2.0 * self.xy).atan2(self.xx - self.yy);
        ((angle / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(4) as usize
    }
}

/// Sobel on each color channel: two colors of the same brightness still have an outline between them.
fn gradients(rgb: &[u8], w: usize, h: usize) -> Vec<Tensor> {
    let mut out = vec![Tensor::default(); w * h];
    for y in 1..h.saturating_sub(1) {
        let line = |y: usize| &rgb[y * w * 3..(y + 1) * w * 3];
        let (up, mid, down) = (line(y - 1), line(y), line(y + 1));
        for x in 1..w - 1 {
            let t = &mut out[y * w + x];
            for c in 0..3 {
                let (l, m, r) = (x * 3 - 3 + c, x * 3 + c, x * 3 + 3 + c);
                let v = |line: &[u8], i: usize| line[i] as i32;
                let gx = v(up, r) + 2 * v(mid, r) + v(down, r) - v(up, l) - 2 * v(mid, l) - v(down, l);
                let gy = v(down, l) + 2 * v(down, m) + v(down, r) - v(up, l) - 2 * v(up, m) - v(up, r);
                let (gx, gy) = (gx as f32 / 1020.0, gy as f32 / 1020.0);
                t.add(
                    &Tensor {
                        xx: gx * gx,
                        yy: gy * gy,
                        xy: gx * gy,
                    },
                    1.0 / 3.0,
                );
            }
        }
    }
    out
}

/// 3×3 blur: joins the two sides of a thin line into a single stroke.
fn blur(field: &[Tensor], w: usize, h: usize) -> Vec<Tensor> {
    let pass = |field: &[Tensor], step: usize| {
        let mut out = field.to_vec();
        for y in 1..h.saturating_sub(1) {
            for p in y * w + 1..(y + 1) * w - 1 {
                let mut t = Tensor::default();
                t.add(&field[p - step], 0.25);
                t.add(&field[p], 0.5);
                t.add(&field[p + step], 0.25);
                out[p] = t;
            }
        }
        out
    };
    pass(&pass(field, 1), w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        look: Look,
    }

    fn look() -> Look {
        Cli::parse_from(["test"]).look
    }

    /// Converts a grayscale image defined by `f(x, y)`, in samples.
    fn convert(style: Style, cols: usize, rows: usize, f: impl Fn(usize, usize) -> u8) -> Vec<char> {
        let (sx, sy) = style.samples();
        let rgb: Vec<u8> = (0..rows * sy)
            .flat_map(|y| (0..cols * sx).map(move |x| (x, y)))
            .flat_map(|(x, y)| [f(x, y); 3])
            .collect();
        let mut m = Mapper::new(style, &look(), Tone::manual(1.6), (cols, rows), (6, 8)).unwrap();
        m.frame(&rgb);
        let glyphs = style.glyphs(&look());
        m.cells.iter().map(|c| glyphs[c.glyph as usize]).collect()
    }

    #[test]
    fn parses_crop_and_color() {
        assert_eq!(
            parse_crop("1100x618+158+80"),
            Ok(Crop {
                w: 1100,
                h: 618,
                x: 158,
                y: 80
            })
        );
        assert!(parse_crop("10x10").is_err());
        assert!(parse_crop("0x10+0+0").is_err());
        assert_eq!(parse_color("#33ff66"), Ok([0x33, 0xff, 0x66]));
        assert!(parse_color("green").is_err());
    }

    #[test]
    fn brightness_and_braille_go_from_empty_to_full() {
        for (style, empty, full) in [
            (Style::Brightness, ' ', '@'),
            (Style::Blocks, ' ', '█'),
            (Style::Braille, '\u{2800}', '\u{28ff}'),
        ] {
            assert!(convert(style, 4, 4, |_, _| 0).iter().all(|&c| c == empty), "{style:?}");
            assert!(convert(style, 4, 4, |_, _| 255).iter().all(|&c| c == full), "{style:?}");
        }
    }

    #[test]
    fn outline_follows_the_edge_direction() {
        let only = |f: &dyn Fn(usize, usize) -> bool| {
            let mut c = convert(Style::Lines, 12, 9, |x, y| if f(x, y) { 255 } else { 0 });
            c.retain(|&c| c != ' ');
            c.sort();
            c.dedup();
            c
        };
        assert_eq!(only(&|x, _| x >= 19), ['|']);
        assert_eq!(only(&|x, y| x + y >= 36), ['/']);
        assert_eq!(only(&|x, y| x >= y), ['\\']);
        let h = only(&|_, y| y >= 18);
        assert!(h == ['-'] || h == ['_'], "{h:?}");
        assert!(only(&|_, _| true).is_empty());
    }

    /// Converts a color image defined by `f(x, y)`, in samples.
    fn map(look: &Look, style: Style, (cols, rows): (usize, usize), f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<Cell> {
        let (sx, sy) = style.samples();
        let rgb: Vec<u8> = (0..rows * sy)
            .flat_map(|y| (0..cols * sx).map(move |x| (x, y)))
            .flat_map(|(x, y)| f(x, y))
            .collect();
        let mut m = Mapper::new(style, look, Tone::manual(1.6), (cols, rows), (6, 8)).unwrap();
        m.frame(&rgb);
        m.cells
    }

    #[test]
    fn colors_of_the_same_brightness_have_an_outline() {
        // Gold and a pale blue with the same luma.
        let cells = map(&look(), Style::Lines, (12, 9), |x, _| {
            if x >= 19 { [230, 170, 60] } else { [150, 178, 226] }
        });
        assert!(cells.iter().filter(|c| c.glyph == 1).count() >= 7);
    }

    #[test]
    fn a_curve_is_drawn_without_gaps() {
        let (cols, rows) = (40, 30);
        let inside = |x: usize, y: usize| (x as f32 - 60.0).hypot(y as f32 - 60.0) < 40.0;
        let cells = map(&look(), Style::Lines, (cols, rows), |x, y| [if inside(x, y) { 200 } else { 40 }; 3]);
        let on = |i: usize| cells[i].glyph > 0;
        // Every stroke touches at least two others, and none is far from the circle.
        for i in (0..cells.len()).filter(|&i| on(i)) {
            let (c, r) = (i % cols, i / cols);
            let near = (r - 1..=r + 1)
                .flat_map(|r| (c - 1..=c + 1).map(move |c| r * cols + c))
                .filter(|&j| on(j));
            assert!(near.count() >= 3, "loose stroke at {c},{r}");
            let radius = (c as f32 * 3.0 + 1.5 - 60.0).hypot(r as f32 * 4.0 + 2.0 - 60.0);
            assert!((radius - 40.0).abs() < 4.0, "stroke off the circle at {c},{r}");
        }
        assert!((0..cells.len()).filter(|&i| on(i)).count() > 60);
    }

    #[test]
    fn specks_are_not_outlines() {
        let cells = map(&look(), Style::Lines, (12, 9), |x, y| [if (x, y) == (18, 18) { 255 } else { 0 }; 3]);
        assert!(cells.iter().all(|c| c.glyph == 0));
    }

    #[test]
    fn dark_outlines_are_darker_than_the_fill() {
        let mut look = look();
        look.outline = Outline::Dark;
        let cells = map(&look, Style::Contour, (12, 9), |x, _| if x >= 19 { [255; 3] } else { [200; 3] });
        let line = cells.iter().find(|c| c.glyph >= 10 && c.color < cells[0].color);
        assert!(line.is_some() && cells[0].color == cells[12].color);
    }

    #[test]
    fn automatic_tone_brightens_only_what_is_dark() {
        let video = |levels: &[usize]| {
            let mut h = [0; 256];
            levels.iter().for_each(|&v| h[v] += 100);
            Tone::auto(&h)
        };
        assert_eq!(video(&[]), Tone::manual(1.6));
        assert_eq!(video(&[100, 230, 255]), Tone::manual(1.6), "bright: left alone");
        let dark = video(&[2, 40, 250]);
        assert!(dark.contrast == 0.6 && dark.black <= 16.0 && dark.white == 250.0, "{dark:?}");
        // An all-black video must not turn gray or divide by zero.
        let black = video(&[0]);
        assert_eq!(black.level(0, 1.0), 0.0);
        assert!(black.white > black.black);
    }

    #[test]
    fn character_order_does_not_matter() {
        let fill = |ramp: &str| {
            let look = Look {
                ramp: Some(ramp.into()),
                ..look()
            };
            let glyphs = Style::Brightness.glyphs(&look);
            let m = Mapper::new(Style::Brightness, &look, Tone::manual(1.0), (1, 1), (12, 16)).unwrap();
            m.fill.map(|g| glyphs[g as usize])
        };
        assert_eq!(fill(" .+#@"), fill("@+. #"));
        assert_eq!(fill("@ ")[0], ' ');
        assert_eq!(fill("@ ")[255], '@');
    }

    #[test]
    fn tinted_background_by_default_except_lines_and_mono() {
        assert_eq!(look().tint(Style::Braille), 77);
        assert_eq!(look().tint(Style::Lines), 0);
        assert_eq!(
            Look {
                mono: Some([1, 2, 3]),
                ..look()
            }
            .tint(Style::Braille),
            0
        );
        assert_eq!(Look { bg: Some(1.0), ..look() }.tint(Style::Lines), 255);
    }
}
