//! In-memory XRGB8888 image, saved by ffmpeg.

use crate::effect::Effects;
use crate::format::{Cell, Header};
use crate::render::Renderer;
use anyhow::{Context, Result, ensure};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Image {
    pub px: Vec<u32>,
    w: usize,
    h: usize,
}

impl Image {
    pub fn new(w: usize, h: usize) -> Self {
        Self { px: vec![0; w * h], w, h }
    }

    pub fn from_rgb(rgb: &[u8], w: usize, h: usize) -> Self {
        Self {
            px: rgb.chunks_exact(3).map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]])).collect(),
            w,
            h,
        }
    }

    /// A single centered line of white text.
    pub fn text(text: &str, w: usize, h: usize) -> Result<Self> {
        let glyphs: Vec<char> = text.chars().collect();
        let cells: Vec<Cell> = (0..glyphs.len() as u16).map(|glyph| Cell { glyph, color: u16::MAX }).collect();
        let header = Header {
            cols: glyphs.len() as u16,
            rows: 1,
            cell: (3, 5),
            fps_milli: 1000,
            frames: 1,
            background: [40, 40, 40],
            tint: 0,
            glyphs,
        };
        let mut img = Self::new(w, h);
        Renderer::new(&header, w, h, Effects::default())?.draw(&mut img.px, &cells);
        Ok(img)
    }

    pub fn paste(&mut self, other: &Image, x: usize, y: usize) {
        for (dst, src) in self.px.chunks_mut(self.w).skip(y).zip(other.px.chunks(other.w)) {
            dst[x..x + other.w].copy_from_slice(src);
        }
    }
}

pub fn save(img: &Image, path: &Path) -> Result<()> {
    let bytes: Vec<u8> = img.px.iter().flat_map(|p| p.to_le_bytes()).collect();
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgr0",
            "-s",
            &format!("{}x{}", img.w, img.h),
            "-i",
            "-",
            "-frames:v",
            "1",
            "-update",
            "1",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .context("running ffmpeg")?;
    let written = child.stdin.take().context("ffmpeg input")?.write_all(&bytes);
    ensure!(child.wait()?.success(), "ffmpeg could not save {}", path.display());
    written.context("sending the image to ffmpeg")
}
