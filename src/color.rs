//! Effects that swap the color of each cell: palettes, phosphors and `dim`. They run once per redrawn cell, not per pixel.

use crate::effect::Effects;
use crate::format::{Cell, Reader};
use crate::render::{mixer, rgb565_to_u32};
use anyhow::Result;
use std::path::Path;

/// Four shades of the Game Boy's screen, from the darkest.
const GAMEBOY: [u32; 4] = [0x081820, 0x346856, 0x88c070, 0xe0f8d0];
const GREEN: u32 = 0x4dff7c;
const AMBER: u32 = 0xffb432;
/// Colors that the PC-98 showed at once, out of 4096.
const PC98_COLORS: usize = 16;
/// Frames that the PC-98 palette is taken from, spread over the video.
const SAMPLES: u32 = 120;
/// Order in which neighboring cells switch to the second color of a mix (Bayer matrix).
const ORDER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// The effects and what they need to know about the video.
#[derive(Clone, Default)]
pub struct Filter {
    pub effects: Effects,
    /// The colors of `pc98`; empty if it is off.
    palette: Vec<u32>,
}

impl Filter {
    /// Reads the whole video if `pc98` is on, to pick its colors.
    pub fn new(effects: Effects, wallpaper: &Path) -> Result<Self> {
        let palette = if effects.pc98 > 0 { pick(&count(wallpaper)?) } else { vec![] };
        Ok(Self { effects, palette })
    }

    /// Other effects over the same video.
    pub fn with(&self, effects: Effects) -> Self {
        Self {
            effects,
            palette: self.palette.clone(),
        }
    }

    #[cfg(test)]
    pub fn from_name(name: &str) -> Self {
        Self {
            effects: Effects::from_name(name),
            palette: vec![0x000000, 0xffffff, 0xff8844, 0x2244aa],
        }
    }
}

enum Step {
    /// The two closest colors and the mix, for each color with 5 bits per channel.
    Palette(Vec<(u32, u32, u8)>),
    Phosphor(u32),
}

/// Turns the color of a cell into the one to draw.
pub struct Recolor {
    /// Each with its amount, from 0 to 256.
    steps: Vec<(Step, u32)>,
    cols: usize,
    /// What `dim` leaves, from 0 to 256.
    light: u32,
}

impl Recolor {
    pub fn new(filter: &Filter, cols: usize) -> Self {
        let e = filter.effects;
        let amount = |a: u8| a as u32 * 256 / 100;
        let mut steps = Vec::new();
        if e.pc98 > 0 && !filter.palette.is_empty() {
            steps.push((Step::Palette(table(|c| closest(c, &filter.palette))), amount(e.pc98)));
        }
        if e.gameboy > 0 {
            steps.push((Step::Palette(table(by_brightness)), amount(e.gameboy)));
        }
        for (a, color) in [(e.green, GREEN), (e.amber, AMBER)] {
            if a > 0 {
                steps.push((Step::Phosphor(color), amount(a)));
            }
        }
        Self {
            steps,
            cols,
            light: 256 - amount(e.dim),
        }
    }

    /// The color to draw in cell `i`. The position only matters in a palette, which mixes colors like a chessboard.
    #[inline]
    pub fn color(&self, color: u16, i: usize) -> u32 {
        let color = rgb565_to_u32(color);
        if self.steps.is_empty() { color } else { self.apply(color, i) }
    }

    pub fn apply(&self, mut color: u32, i: usize) -> u32 {
        for (step, amount) in &self.steps {
            let new = match step {
                Step::Palette(table) => {
                    let key = (color >> 19 & 31) << 10 | (color >> 11 & 31) << 5 | color >> 3 & 31;
                    let (a, b, mix) = table[key as usize];
                    let order = ORDER[i / self.cols % 4 * 4 + i % self.cols % 4];
                    if order < mix { b } else { a }
                }
                Step::Phosphor(phosphor) => mixer(*phosphor, 0)(brightness(color) * 256 / 255),
            };
            color = mixer(new, color)(*amount);
        }
        color
    }

    /// Applies `dim`. It comes after the glow, and the scanlines must not give the light back.
    #[inline]
    pub fn dim(&self, color: u32) -> u32 {
        mixer(color, 0)(self.light)
    }
}

fn channels(color: u32) -> [i32; 3] {
    [color >> 16 & 255, color >> 8 & 255, color & 255].map(|c| c as i32)
}

/// From 0 to 255.
fn brightness(color: u32) -> u32 {
    let [r, g, b] = channels(color).map(|c| c as u32);
    (r * 77 + g * 150 + b * 29) >> 8
}

/// How different two colors look, roughly.
fn distance(a: [i32; 3], b: [i32; 3]) -> i32 {
    let [r, g, b] = std::array::from_fn(|i| (a[i] - b[i]).pow(2));
    2 * r + 4 * g + 3 * b
}

fn table(pick: impl Fn(u32) -> (u32, u32, u8)) -> Vec<(u32, u32, u8)> {
    let wide = |c: u32| c << 3 | c >> 2;
    (0..1 << 15)
        .map(|i| pick(wide(i >> 10) << 16 | wide(i >> 5 & 31) << 8 | wide(i & 31)))
        .collect()
}

/// The two shades of the Game Boy around the brightness of a color.
fn by_brightness(color: u32) -> (u32, u32, u8) {
    // In 16ths of the way between two shades.
    let at = (brightness(color) * (GAMEBOY.len() as u32 - 1) * 16 + 127) / 255;
    let shade = |i: u32| GAMEBOY[(i as usize).min(GAMEBOY.len() - 1)];
    (shade(at / 16), shade(at / 16 + 1), (at % 16) as u8)
}

/// The pair of colors that gives the closest mix, and how many of every 16 cells get the second one.
fn closest(color: u32, palette: &[u32]) -> (u32, u32, u8) {
    let color = channels(color);
    let mut best = (i32::MAX, (0, 0, 0));
    for (i, &a) in palette.iter().enumerate() {
        for &b in &palette[i..] {
            let (from, to) = (channels(a), channels(b));
            let dot = |x: [i32; 3], y: [i32; 3]| 2 * x[0] * y[0] + 4 * x[1] * y[1] + 3 * x[2] * y[2];
            let way: [i32; 3] = std::array::from_fn(|c| to[c] - from[c]);
            let done: [i32; 3] = std::array::from_fn(|c| color[c] - from[c]);
            let length = dot(way, way);
            let mix = if length == 0 {
                0
            } else {
                (dot(done, way) * 16 / length).clamp(0, 15)
            };
            let mixed = std::array::from_fn(|c| from[c] + way[c] * mix / 16);
            // Very different colors side by side look like noise: they have to pay off.
            let error = distance(color, mixed) + if mix > 0 { length / 12 } else { 0 };
            if error < best.0 {
                best = (error, (a, b, mix as u8));
            }
        }
    }
    best.1
}

/// How many cells have each color, with 4 bits per channel as in the PC-98.
fn count(wallpaper: &Path) -> Result<Vec<u32>> {
    let mut reader = Reader::open(wallpaper)?;
    let mut cells = vec![Cell::default(); reader.header.cells()];
    let mut counts = vec![0; 1 << 12];
    let every = (reader.header.frames / SAMPLES).max(1);
    for frame in 0..reader.header.frames {
        reader.next_frame(&mut cells)?;
        if frame % every == 0 {
            for cell in &cells {
                let c = cell.color as usize;
                counts[(c >> 12) << 8 | (c >> 7 & 15) << 4 | c >> 1 & 15] += 1;
            }
        }
    }
    Ok(counts)
}

/// Groups the colors of the video around the ones that represent it best (k-means).
fn pick(counts: &[u32]) -> Vec<u32> {
    let full = |i: usize| ((i >> 8 & 15) << 16 | (i >> 4 & 15) << 8 | i & 15) as u32 * 17;
    // The square root gives a chance to small details, such as the eyes.
    let colors: Vec<_> = (0..counts.len())
        .filter(|&i| counts[i] > 0)
        .map(|i| (channels(full(i)), (counts[i] as f32).sqrt()))
        .collect();
    let nearest = |centers: &[[i32; 3]], c: [i32; 3]| {
        let all = centers.iter().map(|&center| distance(center, c)).enumerate();
        all.min_by_key(|&(_, d)| d).unwrap_or((0, i32::MAX))
    };
    // Black is always there: it is behind the characters. Then, the farthest from the ones already picked, counting how
    // common it is.
    let mut centers = vec![[0; 3]];
    for _ in 1..PC98_COLORS.min(colors.len() + 1) {
        let score = |&&(c, weight): &&([i32; 3], f32)| weight * nearest(&centers, c).1 as f32;
        let next = colors.iter().max_by(|a, b| score(a).total_cmp(&score(b)));
        centers.extend(next.map(|n| n.0));
    }
    for _ in 0..12 {
        let mut sums = vec![([0.0; 3], 0.0); centers.len()];
        for &(c, weight) in &colors {
            let (sum, total) = &mut sums[nearest(&centers, c).0];
            (0..3).for_each(|i| sum[i] += c[i] as f32 * weight);
            *total += weight;
        }
        for (center, (sum, total)) in centers.iter_mut().zip(sums).skip(1) {
            if total > 0.0 {
                *center = sum.map(|s| (s / total) as i32);
            }
        }
    }
    let color = |c: [i32; 3]| c.iter().fold(0, |all, &v| all << 8 | ((v as u32 + 8) / 17 * 17));
    let mut palette: Vec<_> = centers.into_iter().map(color).collect();
    palette.sort();
    palette.dedup();
    palette
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recolor(name: &str) -> Recolor {
        Recolor::new(&Filter::from_name(name), 4)
    }

    #[test]
    fn phosphor_keeps_only_the_brightness() {
        let green = recolor("green");
        assert_eq!(green.apply(0, 0), 0);
        assert_eq!(green.apply(0xffffff, 0), GREEN);
        assert_eq!(green.apply(0xff0000, 0), green.apply(0x4c4c4c, 0));
        assert_eq!(recolor("green=0").apply(0x123456, 0), 0x123456);
    }

    #[test]
    fn palettes_only_use_their_colors_and_mix_them_in_between() {
        for (name, palette) in [("gameboy", GAMEBOY.to_vec()), ("pc98", Filter::from_name("").palette)] {
            let r = recolor(name);
            for color in (0..0x1000000).step_by(0x30507) {
                assert!((0..16).all(|i| palette.contains(&r.apply(color, i))), "{name} {color:x}");
            }
            // The ones already in the palette stay flat.
            for &color in palette.iter().filter(|_| name == "pc98") {
                assert!((0..16).all(|i| r.apply(color, i) == color), "{color:x}");
            }
        }
        let dark = recolor("gameboy");
        let shades = |color| (0..16).filter(|&i| dark.apply(color, i) == GAMEBOY[1]).count();
        assert!(shades(0x101010) < shades(0x2a2a2a) && shades(0x2a2a2a) < shades(0x484848));
    }

    #[test]
    fn dim_darkens_everything_alike() {
        assert_eq!(recolor("dim=50").dim(0xff8040), 0x7f4020);
        assert_eq!(recolor("crt").dim(0xff8040), 0xff8040);
        assert_eq!(recolor("dim=100").dim(0xff8040), 0);
    }

    #[test]
    fn palette_has_the_main_colors_and_the_details() {
        let mut counts = vec![0; 1 << 12];
        // A blue screen with slightly different shades and a small red detail.
        (0..40).for_each(|i| counts[0x00a + (i % 4) * 16 + i / 8] += 10_000);
        counts[0xf00] = 40;
        let palette = pick(&counts);
        assert!(palette.len() <= PC98_COLORS && palette.contains(&0xff0000), "{palette:x?}");
        assert_eq!(pick(&[0; 1 << 12]), vec![0]);
    }
}
