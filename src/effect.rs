//! Screen effects applied during playback, on top of the drawn characters.
//!
//! The ones here only change each pixel by its own color and position, never by its neighbors. That keeps the drawing
//! incremental: a cell that did not change does not need to be touched. `bloom` has its own file.

use clap::ValueEnum;
use std::fmt;
use std::str::FromStr;

/// What `--effect` accepts, separated by commas.
#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub enum Effect {
    /// Old tube monitor: the same as scanlines,vignette
    Crt,
    /// Dark horizontal lines
    Scanlines,
    /// Vertical red, green and blue stripes, one pixel wide; with scanlines, it looks like a grid
    Mask,
    /// Darker edges and corners
    Vignette,
    /// Curved glass of a tube, with black corners
    Curve,
    /// Bright areas glow over what is around them
    Bloom,
}

impl Effect {
    /// The amount when none is given, from 0 to 100. `crt` has none of its own.
    fn default_amount(self) -> u8 {
        match self {
            Effect::Crt => 0,
            Effect::Scanlines => 55,
            Effect::Mask => 20,
            Effect::Vignette => 35,
            Effect::Curve => 25,
            Effect::Bloom => 40,
        }
    }

    fn name(self) -> String {
        self.to_possible_value().map(|v| v.get_name().to_string()).unwrap_or_default()
    }
}

/// One item of `--effect`: a name and, optionally, how strong it is, as in `curve=40`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    effect: Effect,
    amount: Option<u8>,
}

impl FromStr for Part {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (name, amount) = text.split_once('=').map_or((text, None), |(n, a)| (n, Some(a)));
        let effect = <Effect as ValueEnum>::from_str(name, false).map_err(|_| {
            let names: Vec<_> = Effect::value_variants().iter().map(|e| e.name()).collect();
            format!("unknown effect {name:?}; available: {}", names.join(", "))
        })?;
        if effect == Effect::Crt && amount.is_some() {
            return Err("crt has no amount of its own; adjust its parts, e.g. crt,scanlines=30,vignette=50".into());
        }
        let amount = amount
            .map(|a| {
                a.parse()
                    .ok()
                    .filter(|a| *a <= 100)
                    .ok_or(format!("{name} goes from 0 to 100, e.g. {name}=40"))
            })
            .transpose()?;
        Ok(Self { effect, amount })
    }
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.amount {
            Some(amount) => write!(f, "{}={amount}", self.effect.name()),
            None => write!(f, "{}", self.effect.name()),
        }
    }
}

/// How strong each effect is, from 0 (off) to 100. The default is all off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effects {
    scanlines: u8,
    mask: u8,
    vignette: u8,
    curve: u8,
    bloom: u8,
}

impl Effects {
    pub fn new(parts: &[Part]) -> Self {
        let amount = |effect: Effect, in_crt: bool| {
            let own = parts.iter().rev().find(|p| p.effect == effect);
            let crt = in_crt && parts.iter().any(|p| p.effect == Effect::Crt);
            match own {
                Some(p) => p.amount.unwrap_or(effect.default_amount()),
                None if crt => effect.default_amount(),
                None => 0,
            }
        };
        Self {
            scanlines: amount(Effect::Scanlines, true),
            mask: amount(Effect::Mask, false),
            vignette: amount(Effect::Vignette, true),
            curve: amount(Effect::Curve, false),
            bloom: amount(Effect::Bloom, false),
        }
    }

    /// Reads what `name` wrote. Ignores unknown effects, which may come from another version.
    pub fn from_name(name: &str) -> Self {
        let parts: Vec<_> = name.split(',').filter_map(|p| p.parse().ok()).collect();
        Self::new(&parts)
    }

    /// The shortest list that gives these effects.
    pub fn parts(self) -> Vec<Part> {
        let mut list = vec![
            (Effect::Scanlines, self.scanlines),
            (Effect::Vignette, self.vignette),
            (Effect::Mask, self.mask),
            (Effect::Curve, self.curve),
            (Effect::Bloom, self.bloom),
        ];
        let mut parts = Vec::new();
        if list[..2].iter().all(|(e, amount)| *amount == e.default_amount()) {
            list.drain(..2);
            parts.push(Part {
                effect: Effect::Crt,
                amount: None,
            });
        }
        parts.extend(list.iter().filter(|(_, amount)| *amount > 0).map(|&(effect, amount)| Part {
            effect,
            amount: (amount != effect.default_amount()).then_some(amount),
        }));
        parts
    }

    /// The value for `--effect`, or nothing if they are all off.
    pub fn name(self) -> Option<String> {
        let names: Vec<_> = self.parts().iter().map(Part::to_string).collect();
        (!names.is_empty()).then(|| names.join(","))
    }

    /// From 0 to 1, or nothing if it is off.
    pub fn bloom(self) -> Option<f32> {
        (self.bloom > 0).then_some(self.bloom as f32 / 100.0)
    }
}

/// Ideal distance between scanlines, in pixels.
const PITCH: f32 = 3.0;
/// How much the image shrinks at the corners, horizontally and vertically, with `curve=100`.
const CURVE: (f32, f32) = (1.0 / 9.0, 1.0 / 4.0);
/// Scanline gains per pixel when the screen is curved, because the lines fall between pixels.
const STEPS: usize = 8;

/// Where each pixel of the curved screen comes from in the flat image. It does not change with time, so an unchanged cell
/// still does not need to be redrawn.
pub struct Curve {
    size: (f32, f32),
    strength: (f32, f32),
    /// Horizontal stretch of each line and vertical stretch of each column.
    lines: Vec<f32>,
    cols: Vec<f32>,
}

impl Curve {
    pub fn new(effects: Effects, (width, height): (usize, usize)) -> Option<Self> {
        let stretch = |n: usize, k: f32| {
            (0..n)
                .map(|i| 1.0 + k * ((i as f32 + 0.5) / n as f32 * 2.0 - 1.0).powi(2))
                .collect()
        };
        let amount = effects.curve as f32 / 100.0;
        let strength = (CURVE.0 * amount, CURVE.1 * amount);
        (effects.curve > 0).then(|| Self {
            size: (width as f32, height as f32),
            strength,
            lines: stretch(height, strength.0),
            cols: stretch(width, strength.1),
        })
    }

    /// The point of the flat image shown at a pixel, or nothing outside the glass.
    #[inline]
    pub fn source(&self, x: usize, y: usize) -> Option<(f32, f32)> {
        let (cx, cy) = (self.size.0 / 2.0, self.size.1 / 2.0);
        let sx = cx + (x as f32 + 0.5 - cx) * self.lines[y];
        let sy = cy + (y as f32 + 0.5 - cy) * self.cols[x];
        ((0.0..self.size.0).contains(&sx) && (0.0..self.size.1).contains(&sy)).then_some((sx, sy))
    }

    /// The first pixel of line `y` that shows column `x` of the flat image or a later one. Neighboring cells share this
    /// edge, so there is neither a gap nor an overlap between them.
    #[inline]
    pub fn edge(&self, x: usize, y: usize) -> usize {
        let cx = self.size.0 / 2.0;
        ((x as f32 - cx) / self.lines[y] + cx + 0.5).clamp(0.0, self.size.0) as usize
    }

    /// The lines that may show a cell of the flat image, as (top, bottom), without the last one. Cheaper than `bounds`.
    #[inline]
    pub fn cell_lines(&self, x: usize, y: usize, w: usize, h: usize) -> (usize, usize) {
        let (cx, cy) = (self.size.0 / 2.0, self.size.1 / 2.0);
        let (sx, sy) = ((x as f32 + w as f32 / 2.0) / cx - 1.0, (y as f32 + h as f32 / 2.0) / cy - 1.0);
        let (mut px, mut py) = (sx, sy);
        for _ in 0..4 {
            (px, py) = (sx / (1.0 + self.strength.0 * py * py), sy / (1.0 + self.strength.1 * px * px));
        }
        // Half of the cell, how much the curve tilts it, and the rounding.
        let reach = h as f32 / 2.0 + w as f32 * self.strength.1 * cy / cx + 1.0;
        let middle = (py + 1.0) * cy;
        (
            (middle - reach).max(0.0) as usize,
            ((middle + reach).max(0.0) as usize).min(self.lines.len()),
        )
    }

    /// The pixels that may show a rectangle of the flat image, as (left, top, right, bottom), without the last two.
    pub fn bounds(&self, x: usize, y: usize, w: usize, h: usize) -> (usize, usize, usize, usize) {
        let (cx, cy) = (self.size.0 / 2.0, self.size.1 / 2.0);
        // From -1 to 1. The farthest and nearest points are at the corners or, if the rectangle crosses it, at the middle.
        let span = |start: usize, len: usize, c: f32| {
            let (a, b) = (start as f32 / c - 1.0, (start + len) as f32 / c - 1.0);
            [a, b, 0f32.clamp(a, b)]
        };
        let (mut min, mut max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for sx in span(x, w, cx) {
            for sy in span(y, h, cy) {
                // Undoes `source` by approximation; the stretch is small, so it converges fast.
                let (mut px, mut py) = (sx, sy);
                for _ in 0..6 {
                    (px, py) = (sx / (1.0 + self.strength.0 * py * py), sy / (1.0 + self.strength.1 * px * px));
                }
                min = (min.0.min(px), min.1.min(py));
                max = (max.0.max(px), max.1.max(py));
            }
        }
        // One extra pixel on each side covers the rounding.
        let low = |v: f32, c: f32| ((v + 1.0) * c - 1.0).max(0.0) as usize;
        let high = |v: f32, c: f32| (((v + 1.0) * c + 2.0).max(0.0) as usize).min((c * 2.0) as usize);
        (low(min.0, cx), low(min.1, cy), high(max.0, cx), high(max.1, cy))
    }
}

/// The gains of the effects for one screen size: 256 leaves the pixel as it is.
pub struct Shade {
    /// One per line or, on a curved screen, `STEPS` per line of the flat image.
    rows: Vec<u32>,
    cols: Vec<u32>,
    /// With `mask`: red, green and blue of each column, already including `cols`.
    stripes: Option<Vec<[u32; 3]>>,
    /// The largest gain that does not clip a pixel, by its strongest channel. Clipping a single channel would change the
    /// hue: orange turns yellow.
    limit: [u32; 256],
}

impl Shade {
    /// `ch` is the cell height and `y0` where the first row starts. Nothing if no effect needs it.
    pub fn new(effects: Effects, (width, height): (usize, usize), ch: usize, y0: usize) -> Option<Self> {
        let Effects {
            scanlines,
            mask,
            vignette,
            curve,
            ..
        } = effects;
        if [scanlines, mask, vignette, curve] == [0; 4] {
            return None;
        }
        // How much darker the gap between two scanlines is, how much each stripe removes from the other two colors, and how
        // much darker the middle of each edge is; the corners get it twice.
        let [scanline, mask, dark] = [effects.scanlines, effects.mask, effects.vignette].map(|a| a as f32 / 100.0);
        // A whole number of scanlines per cell: any other distance would beat against the characters and show wide bands.
        let pitch = ch as f32 / (ch as f32 / PITCH).round().max(1.0);
        let vignette = |i: f32, n: usize| 1.0 - dark * (i / n as f32 * 2.0 - 1.0).abs().powi(4);
        // Gives back the light that the scanlines and the mask take away, on average.
        let boost = 1.0 / ((1.0 - scanline / 2.0) * (1.0 - mask * 2.0 / 3.0));
        let steps = if effects.curve > 0 { STEPS } else { 1 };
        let rows = (0..height * steps)
            .map(|i| {
                let y = (i as f32 + 0.5) / steps as f32;
                let phase = (y - y0 as f32).rem_euclid(ch as f32);
                let gap = 0.5 + 0.5 * (phase / pitch * std::f32::consts::TAU).cos();
                ((1.0 - scanline * gap) * vignette(y, height) * boost * 256.0) as u32
            })
            .collect();
        let cols: Vec<_> = (0..width).map(|x| (vignette(x as f32 + 0.5, width) * 256.0) as u32).collect();
        let stripe = |(x, &col): (usize, &u32)| std::array::from_fn(|c| if x % 3 == c { col } else { (col as f32 * (1.0 - mask)) as u32 });
        let stripes = (effects.mask > 0).then(|| cols.iter().enumerate().map(stripe).collect());
        let limit = std::array::from_fn(|strongest| 255 * 256 / (strongest as u32).max(1));
        Some(Self {
            rows,
            cols,
            stripes,
            limit,
        })
    }

    /// The color of a pixel in column `x` of a curved screen that shows line `y` of the flat image.
    #[inline]
    pub fn curved(&self, color: u32, x: usize, y: f32) -> u32 {
        let row = self.rows[((y * STEPS as f32) as usize).min(self.rows.len() - 1)];
        let (rgb, gain) = self.split(color, row);
        match &self.stripes {
            Some(stripes) => join(rgb, stripes[x].map(|c| gain * c >> 8)),
            None => join(rgb, [gain * self.cols[x] >> 8; 3]),
        }
    }

    #[inline]
    fn split(&self, color: u32, row: u32) -> ([u8; 3], u32) {
        let [_, r, g, b] = color.to_be_bytes();
        ([r, g, b], row.min(self.limit[r.max(g).max(b) as usize]))
    }

    /// Applies the effect to the pixels of line `y` that start at column `x`.
    #[inline]
    pub fn line(&self, px: &mut [u32], x: usize, y: usize) {
        let row = self.rows[y];
        // Two loops: without the stripes, a single gain per pixel is enough.
        if let Some(stripes) = &self.stripes {
            for (p, cols) in px.iter_mut().zip(&stripes[x..]) {
                let (rgb, gain) = self.split(*p, row);
                *p = join(rgb, cols.map(|c| gain * c >> 8));
            }
        } else {
            for (p, col) in px.iter_mut().zip(&self.cols[x..]) {
                let (rgb, gain) = self.split(*p, row);
                *p = join(rgb, [gain * col >> 8; 3]);
            }
        }
    }
}

#[inline]
fn join([r, g, b]: [u8; 3], [gr, gg, gb]: [u32; 3]) -> u32 {
    let channel = |value: u8, gain: u32| value as u32 * gain >> 8;
    channel(r, gr) << 16 | channel(g, gg) << 8 | channel(b, gb)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Average color of a block of whole cells, away from the edges.
    fn average(effects: &str, color: u32) -> [f32; 3] {
        let shade = Shade::new(Effects::from_name(effects), (300, 300), 5, 2).unwrap();
        let mut sum = [0.0; 3];
        for y in 140..155 {
            let mut line = [color; 15];
            shade.line(&mut line, 141, y);
            for p in line {
                let [_, rgb @ ..] = p.to_be_bytes();
                sum.iter_mut().zip(rgb).for_each(|(s, c)| *s += c as f32 / 225.0);
            }
        }
        sum
    }

    #[test]
    fn keeps_the_hue_even_in_bright_colors() {
        for effects in ["crt", "scanlines", "mask", "vignette", "crt,mask"] {
            let [r, g, b] = average(effects, 0xff8040);
            assert!((g / r - 0.5).abs() < 0.03 && (b / r - 0.25).abs() < 0.03, "{effects}: {r} {g} {b}");
            assert_eq!(average(effects, 0), [0.0; 3]);
        }
    }

    #[test]
    fn wrong_effects_say_what_to_do() {
        for (text, hint) in [
            ("vhs", "available: crt"),
            ("curve=101", "0 to 100"),
            ("mask=x", "mask=40"),
            ("crt=5", "crt,scanlines=30"),
        ] {
            let error = text.parse::<Part>().unwrap_err();
            assert!(error.contains(hint), "{error}");
        }
    }

    #[test]
    fn names_round_trip() {
        for (typed, name) in [
            ("crt", Some("crt")),
            ("vignette,scanlines", Some("crt")),
            ("mask,crt,scanlines", Some("crt,mask")),
            ("mask,scanlines", Some("scanlines,mask")),
            ("vignette", Some("vignette")),
            ("curve,crt", Some("crt,curve")),
            ("curve=40,crt", Some("crt,curve=40")),
            ("curve=25,bloom=100", Some("curve,bloom=100")),
            ("crt,scanlines=30", Some("scanlines=30,vignette")),
            ("scanlines=0,crt", Some("vignette")),
            ("mask=0", None),
            ("mask,future", Some("mask")),
            ("future", None),
            ("", None),
        ] {
            let effects = Effects::from_name(typed);
            assert_eq!(effects.name().as_deref(), name, "{typed}");
            assert_eq!(Effects::from_name(name.unwrap_or_default()), effects);
        }
    }

    #[test]
    fn each_effect_only_does_its_part() {
        // Do the lines, the columns and the edges change a gray screen?
        let changes = |effects: &str| {
            let shade = Shade::new(Effects::from_name(effects), (300, 300), 6, 0).unwrap();
            let mut px = vec![0x808080; 300 * 300];
            px.chunks_mut(300).enumerate().for_each(|(y, l)| shade.line(l, 0, y));
            let at = |x: usize, y: usize| px[y * 300 + x];
            [
                at(150, 150) != at(150, 151),
                at(150, 150) != at(151, 150),
                at(0, 150) != at(150, 150),
            ]
        };
        assert_eq!(changes("scanlines"), [true, false, false]);
        assert_eq!(changes("mask"), [false, true, false]);
        assert_eq!(changes("vignette"), [false, false, true]);
        assert_eq!(changes("crt"), [true, false, true]);
    }

    #[test]
    fn crt_has_no_vertical_lines() {
        let shade = Shade::new(Effects::from_name("crt"), (300, 300), 5, 0).unwrap();
        let mut line = [0xff8040; 9];
        shade.line(&mut line, 146, 150);
        // The darker edges may still change a channel by one step.
        let same = |a: u32, b: u32| a.to_be_bytes().iter().zip(b.to_be_bytes()).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(line.iter().all(|p| same(*p, line[0])), "{line:x?}");
    }

    #[test]
    fn crt_scanlines_repeat_with_the_cells() {
        let shade = Shade::new(Effects::from_name("crt"), (30, 10_000), 7, 3).unwrap();
        let middle = &shade.rows[4990..5011];
        assert!(middle.iter().zip(&middle[7..]).all(|(a, b)| a.abs_diff(*b) <= 1), "{middle:?}");
        assert!(middle.iter().max() > middle.iter().min());
    }
}
