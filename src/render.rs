//! Draws the character grid into an XRGB8888 buffer, using only the CPU.

use crate::format::{Cell, Header};
use crate::style::BRAILLE_BITS;
use anyhow::{Result, anyhow, ensure};

const FONT: &[u8] = include_bytes!("../assets/LiberationMono-Bold.ttf");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub struct Renderer {
    width: usize,
    cols: usize,
    cw: usize,
    ch: usize,
    x0: usize,
    y0: usize,
    background: u32,
    /// How much of the character's color goes into the cell background (0 to 256).
    tint: u32,
    /// Opacity (0 to 256) of each pixel, one character after another.
    atlas: Vec<u16>,
    blank: Vec<bool>,
}

impl Renderer {
    /// Fits the grid to the screen with whole-pixel cells and centers it.
    pub fn new(h: &Header, width: usize, height: usize) -> Result<Self> {
        let (cols, rows) = (h.cols as usize, h.rows as usize);
        let (aw, ah) = (h.cell.0 as f32, h.cell.1 as f32);
        let scale = (width as f32 / (cols as f32 * aw)).min(height as f32 / (rows as f32 * ah));
        // Round to the nearest pixel. It may overflow the screen by less than one cell, which is clipped.
        let fit = |size: f32, n: usize, total: usize| {
            let size = size.round() as usize;
            if size * (n - 1) >= total { total / n } else { size }
        };
        let (cw, ch) = (fit(aw * scale, cols, width), fit(ah * scale, rows, height));
        ensure!(cw > 0 && ch > 0, "grid {cols}x{rows} is too large for {width}x{height}");
        let atlas = atlas(&h.glyphs, cw, ch)?;
        let blank = atlas.chunks(cw * ch).map(|g| g.iter().all(|&a| a == 0)).collect();
        let [r, g, b] = h.background;
        Ok(Self {
            width,
            cols,
            cw,
            ch,
            x0: width.saturating_sub(cols * cw) / 2,
            y0: height.saturating_sub(rows * ch) / 2,
            background: u32::from_be_bytes([0, r, g, b]),
            tint: h.tint as u32 + (h.tint >> 7) as u32,
            atlas,
            blank,
        })
    }

    pub fn clear(&self, px: &mut [u32]) {
        px.fill(self.background);
    }

    /// Draws a complete frame, from scratch.
    pub fn draw(&self, px: &mut [u32], cells: &[Cell]) {
        self.clear(px);
        self.update(px, &mut vec![Cell::UNDRAWN; cells.len()], cells);
    }

    /// Redraws only the cells in `cells` that differ from `drawn` (what is already in `px`).
    pub fn update(&self, px: &mut [u32], drawn: &mut [Cell], cells: &[Cell]) {
        for (i, (old, &new)) in drawn.iter_mut().zip(cells).enumerate() {
            if *old != new {
                *old = new;
                self.cell(px, i % self.cols, i / self.cols, new);
            }
        }
    }

    /// Rectangles that changed between two frames, at most one per row.
    pub fn damage(&self, a: &[Cell], b: &[Cell], mut add: impl FnMut(Rect)) {
        for (row, (a, b)) in a.chunks(self.cols).zip(b.chunks(self.cols)).enumerate() {
            let Some(first) = a.iter().zip(b).position(|(a, b)| a != b) else {
                continue;
            };
            let last = a.iter().zip(b).rposition(|(a, b)| a != b).unwrap_or(first);
            add(Rect {
                x: (self.x0 + first * self.cw) as i32,
                y: (self.y0 + row * self.ch) as i32,
                w: ((last - first + 1) * self.cw) as i32,
                h: self.ch as i32,
            });
        }
    }

    fn cell(&self, px: &mut [u32], col: usize, row: usize, c: Cell) {
        let start = (self.y0 + row * self.ch) * self.width + self.x0 + col * self.cw;
        let visible = self.cw.min(self.width - self.x0 - col * self.cw);
        let lines = px[start..].chunks_mut(self.width).take(self.ch);
        let color = rgb565_to_u32(c.color);
        let background = mixer(color, self.background)(self.tint);
        if self.blank[c.glyph as usize] {
            lines.for_each(|l| l[..visible].fill(background));
            return;
        }
        let size = self.cw * self.ch;
        let glyph = &self.atlas[c.glyph as usize * size..][..size];
        let mix = mixer(color, background);
        for (line, alpha) in lines.zip(glyph.chunks(self.cw)) {
            for (p, &a) in line[..visible].iter_mut().zip(alpha) {
                *p = mix(a as u32);
            }
        }
    }
}

/// Mixes two colors: `a` parts of `over` and 256 - `a` of `under`, in each channel.
/// Everything that does not depend on `a` is computed once per cell: this is the program's hottest loop.
#[inline]
fn mixer(over: u32, under: u32) -> impl Fn(u32) -> u32 {
    const RB: u32 = 0xff00ff;
    const G: u32 = 0x00ff00;
    let (rb, g) = ((under & RB) << 8, (under & G) << 8);
    let (drb, dg) = ((over & RB).wrapping_sub(under & RB), (over & G).wrapping_sub(under & G));
    move |a| ((rb.wrapping_add(drb.wrapping_mul(a)) >> 8) & RB) | ((g.wrapping_add(dg.wrapping_mul(a)) >> 8) & G)
}

/// Opacity of the pixel (x, y, width, height), all as fractions of the cell.
type Coverage = Box<dyn Fn(f32, f32, f32, f32) -> f32>;

/// Space, blocks and braille are drawn here: they fill the whole cell and do not depend on the font.
fn drawn(c: char) -> Option<Coverage> {
    match c {
        ' ' => Some(Box::new(|_, _, _, _| 0.0)),
        '░' => Some(Box::new(|_, _, _, _| 0.25)),
        '▒' => Some(Box::new(|_, _, _, _| 0.5)),
        '▓' => Some(Box::new(|_, _, _, _| 0.75)),
        '█' => Some(Box::new(|_, _, _, _| 1.0)),
        '\u{2800}'..='\u{28ff}' => {
            let dots = (c as u32 - 0x2800) as u8;
            Some(Box::new(move |x, y, w, h| {
                // Each dot takes 1/2 × 1/4 of the cell, with a gap around it.
                let overlap = |p: f32, size: f32, n: f32, gap: f32| {
                    let i = ((p + size / 2.0) * n).floor();
                    let (a, b) = ((i + gap) / n, (i + 1.0 - gap) / n);
                    (i as usize, (((p + size).min(b) - p.max(a)) / size).clamp(0.0, 1.0))
                };
                let (col, ax) = overlap(x, w, 2.0, 0.12);
                let (row, ay) = overlap(y, h, 4.0, 0.12);
                if dots >> BRAILLE_BITS[row.min(3)][col.min(1)] & 1 == 1 {
                    ax * ay
                } else {
                    0.0
                }
            }))
        }
        _ => None,
    }
}

fn atlas(glyphs: &[char], cw: usize, ch: usize) -> Result<Vec<u16>> {
    let mut out = vec![0u16; glyphs.len() * cw * ch];
    let mut from_font = Vec::new();
    for (cell, &c) in out.chunks_mut(cw * ch).zip(glyphs) {
        let Some(alpha) = drawn(c) else {
            from_font.push((cell, c));
            continue;
        };
        for (i, a) in cell.iter_mut().enumerate() {
            *a = (alpha(
                (i % cw) as f32 / cw as f32,
                (i / cw) as f32 / ch as f32,
                1.0 / cw as f32,
                1.0 / ch as f32,
            ) * 256.0) as u16;
        }
    }
    // Opening the font costs about 6 MB: only do it when some character needs it.
    if !from_font.is_empty() {
        rasterize(from_font, cw, ch)?;
        release_free_memory();
    }
    Ok(out)
}

/// How much each character fills the cell, from 0 (the emptiest in the list) to 1 (the fullest).
pub fn ink(glyphs: &[char], (cw, ch): (u8, u8)) -> Result<Vec<f32>> {
    let (cw, ch) = (cw as usize, ch as usize);
    let sums: Vec<f32> = atlas(glyphs, cw, ch)?
        .chunks(cw * ch)
        .map(|g| g.iter().map(|&a| a as f32).sum())
        .collect();
    let (min, max) = sums.iter().fold((f32::MAX, 0f32), |(lo, hi), &s| (lo.min(s), hi.max(s)));
    Ok(sums.iter().map(|s| (s - min) / (max - min).max(1.0)).collect())
}

/// Draws the given characters with the font, each in its own cell.
fn rasterize(glyphs: Vec<(&mut [u16], char)>, cw: usize, ch: usize) -> Result<()> {
    let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default()).map_err(|e| anyhow!("font: {e}"))?;
    // The largest size whose width fits the cell; vertically, center by the "#".
    let size = cw as f32 / font.metrics('#', 100.0).advance_width * 100.0;
    let reference = font.metrics('#', size);
    let baseline = (ch as i32 + reference.height as i32) / 2 + reference.ymin;
    for (cell, c) in glyphs {
        ensure!(font.lookup_glyph_index(c) != 0, "the font lacks the character {c:?}");
        let (m, bitmap) = font.rasterize(c, size);
        // Move up whatever would cross the bottom edge, such as "_".
        let top = (baseline - m.ymin - m.height as i32).min(ch as i32 - m.height as i32).max(0);
        for (i, &a) in bitmap.iter().enumerate() {
            let x = m.xmin + (i % m.width) as i32;
            let y = top + (i / m.width) as i32;
            if (0..cw as i32).contains(&x) && (0..ch as i32).contains(&y) {
                cell[y as usize * cw + x as usize] = a as u16 + (a >> 7) as u16;
            }
        }
    }
    Ok(())
}

/// Returns already freed memory to the system: glibc would hold on to the font's while the wallpaper runs.
fn release_free_memory() {
    #[cfg(target_env = "gnu")]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        // SAFETY: the function can be called at any time and only touches free memory.
        unsafe { malloc_trim(0) };
    }
}

pub fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

fn rgb565_to_u32(c: u16) -> u32 {
    let (r, g, b) = ((c >> 11) as u32, ((c >> 5) & 63) as u32, (c & 31) as u32);
    ((r << 3 | r >> 2) << 16) | ((g << 2 | g >> 4) << 8) | (b << 3 | b >> 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(cols: u16, rows: u16) -> Header {
        Header {
            cols,
            rows,
            cell: (3, 4),
            fps_milli: 25_000,
            frames: 1,
            background: [0; 3],
            tint: 0,
            glyphs: " #@".chars().collect(),
        }
    }

    #[test]
    fn fills_the_screen_and_centers_the_rest() {
        let r = Renderer::new(&header(320, 135), 1920, 1080).unwrap();
        assert_eq!((r.cw, r.ch, r.x0, r.y0), (6, 8, 0, 0));
        let r = Renderer::new(&header(320, 135), 2560, 1440).unwrap();
        assert_eq!((r.cw, r.ch, r.x0, r.y0), (8, 10, 0, 45));
        // 1080 / 203 rows gives a width of 3.99: it must not become 3.
        let r = Renderer::new(&header(480, 203), 1920, 1080).unwrap();
        assert_eq!((r.cw, r.ch), (4, 5));
        // The last row overflows the screen by 5 pixels: it is clipped, without shrinking the characters or panicking.
        let h = Header {
            cell: (5, 7),
            ..header(384, 155)
        };
        let r = Renderer::new(&h, 1920, 1080).unwrap();
        assert_eq!((r.cw, r.ch, r.x0, r.y0), (5, 7, 0, 0));
        r.draw(&mut vec![0; 1920 * 1080], &vec![Cell { glyph: 1, color: 0xffff }; 384 * 155]);
        let h = Header {
            cell: (7, 9),
            ..header(275, 120)
        };
        let r = Renderer::new(&h, 1920, 1080).unwrap();
        let mut px = vec![0; 1920 * 1080];
        r.draw(&mut px, &vec![Cell { glyph: 1, color: 0xffff }; 275 * 120]);
        assert!(Renderer::new(&header(4000, 100), 1920, 1080).is_err());
    }

    #[test]
    fn background_gets_part_of_the_character_color() {
        let pixel = |tint, glyph| {
            let h = Header {
                background: [0, 0, 100],
                tint,
                ..header(1, 1)
            };
            let mut px = vec![0; 30 * 40];
            Renderer::new(&h, 30, 40).unwrap().draw(&mut px, &[Cell { glyph, color: 0xf800 }]);
            px[0]
        };
        assert_eq!(pixel(0, 0), 0x000064);
        assert_eq!(pixel(255, 0), 0xff0000);
        assert_eq!(pixel(128, 0), 0x800031);
        assert_eq!(pixel(128, 1), 0x800031, "the corner of # has no ink");
    }

    #[test]
    fn ink_goes_from_emptiest_to_fullest() {
        let v = ink(&['@', ' ', '.', '#'], (12, 16)).unwrap();
        assert_eq!(v[1], 0.0);
        assert!(v[2] < v[3] && v.contains(&1.0), "{v:?}");
        assert_eq!(ink(&['a', 'a'], (6, 8)).unwrap(), [0.0, 0.0]);
        assert!(ink(&['龍'], (6, 8)).is_err(), "not in the font");
    }

    #[test]
    fn updating_only_changes_equals_redrawing() {
        let r = Renderer::new(&header(10, 5), 200, 120).unwrap();
        let a = vec![Cell { glyph: 1, color: 0xffff }; 50];
        let mut b = a.clone();
        b[23] = Cell { glyph: 0, color: 0 };
        b[27] = Cell { glyph: 2, color: 0xf800 };
        let draw = |frames: &[&Vec<Cell>]| {
            let (mut px, mut drawn) = (vec![0; 200 * 120], vec![Cell::UNDRAWN; 50]);
            r.clear(&mut px);
            frames.iter().for_each(|f| r.update(&mut px, &mut drawn, f));
            px
        };
        assert_eq!(draw(&[&a, &b]), draw(&[&b]));
        assert_ne!(draw(&[&a]), draw(&[&b]));
        let mut rects = Vec::new();
        r.damage(&a, &b, |d| rects.push(d));
        assert_eq!(
            rects,
            [Rect {
                x: (r.x0 + 3 * r.cw) as i32,
                y: (r.y0 + 2 * r.ch) as i32,
                w: 5 * r.cw as i32,
                h: r.ch as i32
            }]
        );
    }
}
