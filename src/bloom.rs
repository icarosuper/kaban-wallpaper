//! Glow around bright areas.
//!
//! It is computed on the character grid, never on pixels: the light of the cells is summed in blocks, blurred there and
//! spread back over the cells, as a color to add to each one. A block only changes its glow when the difference is
//! visible; otherwise every movement would redraw everything around it.

use crate::color::Recolor;
use crate::format::{Cell, Header};
use std::rc::Rc;

/// Blocks along the height of the screen: they set the size of the glow.
const BLOCKS: usize = 68;
/// Blocks on each side that each blur pass averages.
const RADIUS: usize = 2;
/// Smallest difference, in 255, that changes the glow of a block.
const STEP: i32 = 3;

type Light = [i32; 3];

pub struct Bloom {
    cols: usize,
    /// Blocks per row and per column, and cells per block.
    size: (usize, usize),
    block: (usize, usize),
    /// From 0 to 256.
    amount: i32,
    /// How much of its color a cell with each character shows, from 0 to 256.
    weight: Vec<u32>,
    recolor: Rc<Recolor>,
    cells: Vec<Cell>,
    sums: Vec<Light>,
    /// What turns the sum of each block into an average, with 16 bits after the point: the last ones may have fewer cells.
    share: Vec<i32>,
    blocks: Vec<Light>,
    changed: Vec<bool>,
    glow: Vec<u32>,
    scratch: (Vec<Light>, Vec<Light>),
}

impl Bloom {
    /// `weight` is how much of its color each character shows and `rows_shown` how many rows fit the screen's height.
    pub fn new(h: &Header, cell: (usize, usize), height: usize, weight: Vec<u32>, amount: f32, recolor: Rc<Recolor>) -> Self {
        let (cols, rows) = (h.cols as usize, h.rows as usize);
        let side = height as f32 / BLOCKS as f32;
        let cells_per = |size: usize| ((side / size as f32).round() as usize).max(1);
        let block = (cells_per(cell.0), cells_per(cell.1));
        let size = (cols.div_ceil(block.0), rows.div_ceil(block.1));
        let n = size.0 * size.1;
        let share = |i: usize| {
            let across = block.0.min(cols - i % size.0 * block.0);
            let down = block.1.min(rows - i / size.0 * block.1);
            (1 << 16) / (across * down) as i32
        };
        Self {
            cols,
            size,
            block,
            amount: (amount * 256.0) as i32,
            weight,
            recolor,
            cells: vec![Cell::UNDRAWN; cols * rows],
            sums: vec![[0; 3]; n],
            share: (0..n).map(share).collect(),
            blocks: vec![[0; 3]; n],
            changed: vec![false; n],
            glow: vec![0; cols * rows],
            scratch: (vec![[0; 3]; n], vec![[0; 3]; n]),
        }
    }

    /// The color to add to each cell.
    pub fn glow(&self) -> &[u32] {
        &self.glow
    }

    /// Follows a new frame.
    pub fn update(&mut self, cells: &[Cell]) {
        let mut moved = false;
        for (i, (held, &new)) in self.cells.iter_mut().zip(cells).enumerate() {
            if *held != new {
                let old = std::mem::replace(held, new);
                let block = i / self.cols / self.block.1 * self.size.0 + i % self.cols / self.block.0;
                let (minus, plus) = (
                    light(&self.weight, &self.recolor, old, i),
                    light(&self.weight, &self.recolor, new, i),
                );
                (0..3).for_each(|c| self.sums[block][c] += plus[c] - minus[c]);
                moved = true;
            }
        }
        if moved && self.blur() {
            self.spread();
        }
    }

    /// Recomputes the light of the blocks and says whether any changed visibly.
    fn blur(&mut self) -> bool {
        let (w, h) = self.size;
        let (a, b) = &mut self.scratch;
        for ((out, sum), share) in a.iter_mut().zip(&self.sums).zip(&self.share) {
            // 16 times the value, to round less.
            *out = sum.map(|s| s * share >> 12);
        }
        // Two passes in each direction look round.
        for _ in 0..2 {
            average(a, b, (w, 1), (h, w));
            average(b, a, (h, w), (w, 1));
        }
        let mut any = false;
        for ((held, changed), new) in self.blocks.iter_mut().zip(&mut self.changed).zip(a) {
            let new = new.map(|c| (c * self.amount) >> 12);
            // A block that went dark is always updated, so no trace stays behind.
            *changed = *held != new && (new == [0; 3] || held.iter().zip(new).any(|(h, n)| (h - n).abs() >= STEP));
            if *changed {
                *held = new;
                any = true;
            }
        }
        any
    }

    /// Interpolates the blocks over the cells near the ones that changed.
    fn spread(&mut self) {
        // Between which blocks a cell is, and how close to the second, from 0 to 256.
        let between = |i: usize, block: usize, n: usize| {
            let at = ((i as f32 + 0.5) / block as f32 - 0.5).clamp(0.0, (n - 1) as f32);
            (at as usize, (at as usize + 1).min(n - 1), (at.fract() * 256.0) as i32)
        };
        let columns: Vec<_> = (0..self.cols).map(|x| between(x, self.block.0, self.size.0)).collect();
        for (y, line) in self.glow.chunks_mut(self.cols).enumerate() {
            let (top, bottom, fy) = between(y, self.block.1, self.size.1);
            let (top, bottom) = (top * self.size.0, bottom * self.size.0);
            let still = |row: usize| !self.changed[row..row + self.size.0].contains(&true);
            if still(top) && still(bottom) {
                continue;
            }
            // The cells between the same two blocks share the corners, so they are checked only once.
            let mut start = 0;
            for run in columns.chunk_by(|a, b| a.0 == b.0) {
                let line = &mut line[start..start + run.len()];
                start += run.len();
                let (left, right, _) = run[0];
                let corners = [top + left, top + right, bottom + left, bottom + right];
                if !corners.iter().any(|&i| self.changed[i]) {
                    continue;
                }
                let [a, b, c, d] = corners.map(|i| self.blocks[i]);
                let vertical = |up: Light, down: Light| -> Light { std::array::from_fn(|i| up[i] * (256 - fy) + down[i] * fy) };
                let (left, right) = (vertical(a, c), vertical(b, d));
                for (glow, &(_, _, fx)) in line.iter_mut().zip(run) {
                    let channel = |i: usize| ((left[i] * (256 - fx) + right[i] * fx) >> 16) as u32;
                    *glow = channel(0) << 16 | channel(1) << 8 | channel(2);
                }
            }
        }
    }
}

/// The light a cell gives off. Squaring the brightness leaves dark and medium areas almost without glow.
fn light(weight: &[u32], recolor: &Recolor, cell: Cell, i: usize) -> Light {
    let weight = weight.get(cell.glyph as usize).copied().unwrap_or(0);
    let [_, rgb @ ..] = recolor.color(cell.color, i).to_be_bytes();
    let rgb = rgb.map(|c| c as u32 * weight >> 8);
    let brightest = rgb[0].max(rgb[1]).max(rgb[2]);
    rgb.map(|c| (c * brightest * brightest >> 16) as i32)
}

/// Moving average along one direction: `n` blocks `step` apart, in each of the `lines` lines `jump` apart.
fn average(from: &[Light], to: &mut [Light], (n, step): (usize, usize), (lines, jump): (usize, usize)) {
    const WIDTH: i32 = 2 * RADIUS as i32 + 1;
    for line in 0..lines {
        let at = |i: usize| line * jump + i.min(n - 1) * step;
        let mut sum = from[at(0)].map(|c| c * (RADIUS as i32 + 1));
        (1..=RADIUS).for_each(|i| (0..3).for_each(|c| sum[c] += from[at(i)][c]));
        for i in 0..n {
            to[at(i)] = sum.map(|c| c / WIDTH);
            let (enters, leaves) = (from[at(i + RADIUS + 1)], from[at(i.saturating_sub(RADIUS))]);
            (0..3).for_each(|c| sum[c] += enters[c] - leaves[c]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Filter;

    fn bloom() -> Bloom {
        let h = Header {
            cols: 160,
            rows: 90,
            cell: (4, 4),
            fps_milli: 1000,
            frames: 1,
            background: [0; 3],
            tint: 0,
            glyphs: vec![' ', '█'],
        };
        // Blocks of 2x2 cells.
        Bloom::new(
            &h,
            (4, 4),
            8 * BLOCKS,
            vec![0, 256],
            1.0,
            Rc::new(Recolor::new(&Filter::default(), 160)),
        )
    }

    fn screen(lit: impl Fn(usize, usize) -> bool) -> Vec<Cell> {
        let cell = |i: usize| Cell {
            glyph: lit(i % 160, i / 160) as u16,
            color: 0xffff,
        };
        (0..160 * 90).map(cell).collect()
    }

    #[test]
    fn glow_spreads_from_the_light_and_fades() {
        let mut b = bloom();
        b.update(&screen(|x, y| (70..90).contains(&x) && (35..55).contains(&y)));
        let at = |x: usize, y: usize| b.glow()[y * 160 + x] & 255;
        assert!(at(80, 45) > at(92, 45) && at(92, 45) > at(97, 45) && at(97, 45) > 0);
        assert_eq!((at(10, 10), at(80, 5)), (0, 0));
        assert!(at(68, 45).abs_diff(at(91, 45)) <= 8, "both sides glow alike");
    }

    #[test]
    fn going_back_to_dark_leaves_no_trace() {
        let mut b = bloom();
        for step in 0..60 {
            b.update(&screen(|x, y| x / 7 == step % 23 && y > step));
        }
        b.update(&screen(|_, _| true));
        assert!(b.glow().iter().all(|g| g & 255 >= 250));
        b.update(&screen(|_, _| false));
        assert!(b.glow().iter().all(|&g| g == 0));
    }

    #[test]
    fn small_changes_do_not_spread() {
        let mut b = bloom();
        b.update(&screen(|x, _| x < 80));
        let before = b.glow().to_vec();
        b.update(&screen(|x, y| x < 80 || (x, y) == (120, 40)));
        assert_eq!(before, b.glow());
    }
}
