//! Vídeo ou GIF → `.asciiw`. A leitura do vídeo fica com o ffmpeg.

use crate::format::{Header, Writer};
use crate::image::{Image, save};
use crate::render::Renderer;
use crate::style::{Crop, Fit, Look, Mapper, Style, Tone};
use anyhow::{Context, Result, anyhow, ensure};
use clap::{Args, ValueEnum};
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Args)]
pub struct Options {
    /// Vídeo, GIF ou imagem de entrada
    pub input: PathBuf,
    /// Arquivo de saída [padrão: biblioteca, com o nome da entrada]
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Nome na biblioteca (em vez de --output)
    #[arg(short, long, conflicts_with = "output")]
    pub name: Option<String>,
    /// Método de conversão (use `compare` para ver todos)
    #[arg(short, long, value_enum, default_value_t = Style::Brightness)]
    style: Style,
    /// Colunas de texto; ajustado para letras de tamanho inteiro que preencham a tela
    #[arg(long, default_value_t = 320)]
    cols: u16,
    /// Quadros por segundo [padrão: o do vídeo, reduzido até no máximo 30]
    #[arg(long)]
    fps: Option<f64>,
    /// Início, em segundos
    #[arg(long, default_value_t = 0.0)]
    start: f64,
    /// Duração, em segundos
    #[arg(long)]
    duration: Option<f64>,
    #[command(flatten)]
    look: Look,
}

#[derive(Args)]
pub struct CompareOptions {
    /// Vídeo, GIF ou imagem de entrada
    input: PathBuf,
    /// Imagem de saída
    #[arg(short, long, default_value = "comparacao.png")]
    pub output: PathBuf,
    /// Momento do vídeo, em segundos
    #[arg(long, default_value_t = 0.0)]
    at: f64,
    /// Métodos a comparar, separados por vírgula [padrão: todos]
    #[arg(short, long, value_enum, value_delimiter = ',')]
    styles: Vec<Style>,
    /// Resoluções a comparar, em colunas, separadas por vírgula, ex.: 320,480,640
    #[arg(long, value_delimiter = ',', default_value = "320")]
    cols: Vec<u16>,
    #[command(flatten)]
    look: Look,
}

/// A grade de texto para uma tela.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grid {
    cols: u16,
    rows: u16,
    /// Tamanho da célula em pixels.
    cell: (u8, u8),
}

impl Grid {
    /// Células de tamanho inteiro que cobrem a tela toda, perto de `cols` colunas.
    /// O número de colunas pode mudar: 360 em 1920 pixels vira 384, com 5 pixels cada.
    fn new(cols: u16, (w, h): (u32, u32)) -> Result<Self> {
        let cw = (w as f64 / cols as f64).round() as u32;
        ensure!((2..=190).contains(&cw), "{cols} colunas não servem para {w} pixels de largura; use de {} a {}", w.div_ceil(190), w / 2);
        let ch = (cw as f64 * 4.0 / 3.0).round() as u32;
        Ok(Self { cols: w.div_ceil(cw) as u16, rows: h.div_ceil(ch) as u16, cell: (cw as u8, ch as u8) })
    }

    fn pixels(&self) -> (f64, f64) {
        (self.cols as f64 * self.cell.0 as f64, self.rows as f64 * self.cell.1 as f64)
    }

    /// Ajusta o recorte (`Cover`) ou a grade (`Contain`) para não distorcer a imagem.
    fn fit(mut self, crop: Crop, fit: Fit) -> (Self, Crop) {
        let (gw, gh) = self.pixels();
        let (w, h) = (crop.w as f64, crop.h as f64);
        match fit {
            Fit::Cover => {
                let scale = (w / gw).min(h / gh);
                let (nw, nh) = (((gw * scale).round() as u32).clamp(1, crop.w), ((gh * scale).round() as u32).clamp(1, crop.h));
                (self, Crop { w: nw, h: nh, x: crop.x + (crop.w - nw) / 2, y: crop.y + (crop.h - nh) / 2 })
            }
            Fit::Contain => {
                let scale = (gw / w).min(gh / h);
                self.cols = ((w * scale / self.cell.0 as f64).round() as u16).clamp(1, self.cols);
                self.rows = ((h * scale / self.cell.1 as f64).round() as u16).clamp(1, self.rows);
                (self, crop)
            }
        }
    }
}

/// O maior monitor; 1920x1080 se não houver Wayland.
fn screen_size() -> (u32, u32) {
    let monitors = crate::wallpaper::monitors().unwrap_or_default();
    monitors.iter().map(|m| (m.width as u32, m.height as u32)).filter(|s| s.0 >= 64 && s.1 >= 64).max_by_key(|s| s.0 * s.1).unwrap_or((1920, 1080))
}

/// O vídeo de entrada já com o recorte e a grade de texto resolvidos.
struct Source<'a> {
    input: &'a Path,
    crop: Crop,
    fps: f64,
    grid: Grid,
}

impl<'a> Source<'a> {
    fn open(input: &'a Path, look: &Look, cols: u16, screen: (u32, u32)) -> Result<Self> {
        ensure!(look.gain > 0.0 && look.contrast.is_none_or(|c| c > 0.0), "--gain e --contrast precisam ser maiores que 0");
        let (w, h, fps) = probe(input)?;
        let crop = look.crop.unwrap_or(Crop { w, h, x: 0, y: 0 });
        ensure!(crop.x.saturating_add(crop.w) <= w && crop.y.saturating_add(crop.h) <= h, "recorte fora do vídeo ({w}x{h})");
        let (grid, crop) = Grid::new(cols, screen)?.fit(crop, look.fit);
        Ok(Self { input, crop, fps, grid })
    }

    fn header(&self, style: Style, look: &Look, fps: f64) -> Header {
        Header {
            cols: self.grid.cols,
            rows: self.grid.rows,
            cell: self.grid.cell,
            fps_milli: (fps * 1000.0).round() as u32,
            frames: 0,
            background: look.background,
            tint: look.tint(style),
            glyphs: style.glyphs(look),
        }
    }

    fn mapper(&self, style: Style, look: &Look, tone: Tone) -> Result<Mapper> {
        Mapper::new(style, look, tone, (self.grid.cols as usize, self.grid.rows as usize), self.grid.cell)
    }

    /// O tom do vídeo inteiro, mesmo ao converter só um trecho: o teste sai igual ao resultado final.
    fn tone(&self, look: &Look) -> Result<Tone> {
        if let Some(contrast) = look.contrast {
            return Ok(Tone::manual(contrast));
        }
        const SIZE: (usize, usize) = (160, 90);
        let c = self.crop;
        let mut histogram = [0u64; 256];
        let mut sample = |args: &[&str], rate: &str| -> Result<u32> {
            let mut frames = 0;
            let filter = format!("{rate},crop={}:{}:{}:{}:exact=1,scale={}:{}:flags=area", c.w, c.h, c.x, c.y, SIZE.0, SIZE.1);
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            self.run(&args, false, &filter, SIZE.0 * SIZE.1 * 3, &mut |rgb| {
                rgb.chunks_exact(3).for_each(|p| histogram[p[0].max(p[1]).max(p[2]) as usize] += 1);
                frames += 1;
                Ok(true)
            })?;
            Ok(frames)
        };
        // Os quadros-chave bastam e quase não custam. GIFs e vídeos curtos têm poucos: aí lê os primeiros minutos.
        if sample(&["-skip_frame", "nokey"], "settb=1/25,setpts=N,fps=25")? < 8 {
            sample(&["-t", "120"], "fps=2")?;
        }
        Ok(Tone::auto(&histogram))
    }

    /// Quadros no tamanho e com o realce que o método pede.
    fn samples(&self, args: &[String], fps: Option<f64>, style: Style, look: &Look, mut each: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        let (sx, sy) = style.samples();
        let (w, h) = (self.grid.cols as usize * sx, self.grid.rows as usize * sy);
        let c = self.crop;
        let fps = fps.map(|f| format!("fps={f},")).unwrap_or_default();
        let (kx, ky, s) = (2 * sx + 1, 2 * sy + 1, look.sharpen);
        let filter = format!("{fps}crop={}:{}:{}:{}:exact=1,scale={w}:{h}:flags=area,format=gbrp,unsharp={kx}:{ky}:{s}:{kx}:{ky}:{s}", c.w, c.h, c.x, c.y);
        self.run(args, fps.is_empty(), &filter, w * h * 3, &mut each)
    }

    fn run(&self, args: &[String], one: bool, filter: &str, bytes: usize, each: &mut dyn FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        let mut child = Command::new("ffmpeg")
            .args(["-v", "error", "-nostdin"])
            .args(args)
            .arg("-i")
            .arg(self.input)
            .args(["-map", "0:v:0", "-vf", filter])
            .args(if one { &["-frames:v", "1"][..] } else { &[] })
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .stdout(Stdio::piped())
            .spawn()
            .context("executando ffmpeg")?;
        let mut pipe = child.stdout.take().context("saída do ffmpeg")?;
        let mut rgb = vec![0; bytes];
        let mut read = || -> Result<bool> {
            while read_frame(&mut pipe, &mut rgb)? {
                if !each(&rgb)? {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        let result = read();
        drop(pipe);
        if !matches!(result, Ok(true)) {
            let _ = child.kill();
        }
        let status = child.wait()?;
        ensure!(!result? || status.success(), "o ffmpeg falhou ({status})");
        Ok(())
    }
}

/// Largura, altura e quadros por segundo.
fn probe(input: &Path) -> Result<(u32, u32, f64)> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,avg_frame_rate", "-of", "csv=p=0"])
        .arg(input)
        .output()
        .context("executando ffprobe (o ffmpeg está instalado?)")?;
    ensure!(out.status.success(), "ffprobe: {}", String::from_utf8_lossy(&out.stderr).trim());
    let text = String::from_utf8_lossy(&out.stdout);
    let f: Vec<&str> = text.lines().next().unwrap_or("").split(',').collect();
    let parse = || {
        let (num, den) = f.get(2)?.split_once('/')?;
        let fps = num.parse::<f64>().ok()? / den.parse::<f64>().ok()?;
        Some((f[0].parse().ok()?, f[1].parse().ok()?, if fps.is_finite() && fps > 0.0 { fps } else { 25.0 }))
    };
    parse().ok_or_else(|| anyhow!("nenhum vídeo em {}", input.display()))
}

/// Divide por um inteiro (60 → 30, 144 → 28,8) para o movimento continuar uniforme.
fn default_fps(source: f64) -> f64 {
    source / (source / 30.01).ceil()
}

/// Lê um quadro inteiro; `false` no fim do vídeo.
fn read_frame(r: &mut impl Read, buf: &mut [u8]) -> Result<bool> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => return Ok(false),
            k => n += k,
        }
    }
    Ok(true)
}

/// Devolve o tom usado.
pub fn run(o: &Options, output: &Path) -> Result<Tone> {
    let screen = o.look.size.unwrap_or_else(screen_size);
    let src = Source::open(&o.input, &o.look, o.cols, screen)?;
    let fps = o.fps.unwrap_or_else(|| default_fps(src.fps));
    let mut args = vec!["-ss".to_string(), o.start.to_string()];
    if let Some(d) = o.duration {
        args.extend(["-t".to_string(), d.to_string()]);
    }
    // Grava ao lado e só troca no fim: interromper não estraga um arquivo existente.
    let partial = output.with_extension("asciiw.part");
    let header = src.header(o.style, &o.look, fps);
    // Falha agora, e não ao exibir, se a fonte não tiver algum caractere.
    Renderer::new(&header, screen.0 as usize, screen.1 as usize)?;
    let tone = src.tone(&o.look)?;
    let mut mapper = src.mapper(o.style, &o.look, tone)?;
    let mut writer = Writer::create(&partial, header)?;
    let progress = std::io::stderr().is_terminal();
    let mut n = 0u32;
    let result = src.samples(&args, Some(fps), o.style, &o.look, |rgb| {
        mapper.frame(rgb);
        writer.frame(&mapper.cells)?;
        n += 1;
        if progress && n.is_multiple_of(100) {
            eprint!("\r{n} quadros");
        }
        Ok(true)
    });
    if progress {
        eprint!("\r");
    }
    let result = result.and_then(|()| writer.finish()).and_then(|_| Ok(std::fs::rename(&partial, output)?));
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result.map(|()| tone)
}

/// Uma imagem com o original e o mesmo quadro em cada método e resolução, no tamanho real.
/// Com várias resoluções, cada linha é um método e cada coluna, uma resolução.
pub fn compare(o: &CompareOptions) -> Result<()> {
    const LABEL: usize = 64;
    let screen = o.look.size.unwrap_or_else(screen_size);
    let (w, h) = (screen.0 as usize, screen.1 as usize);
    let at = ["-ss".to_string(), o.at.to_string()];
    let styles = if o.styles.is_empty() { Style::value_variants() } else { &o.styles };

    let tiles = styles.len() * o.cols.len();
    let (columns, first) = match o.cols.len() {
        1 => (((tiles + 1) as f64).sqrt().ceil() as usize, 1),
        n => (n, n), // o original fica sozinho na primeira linha
    };
    let lines = (first + tiles).div_ceil(columns);
    ensure!(columns * lines * w * h <= 150_000_000, "imagem grande demais; compare menos métodos ou resoluções, ou use --size 1920x1080");
    let mut sheet = Image::new(columns * w, lines * (h + LABEL));
    let mut place = |i: usize, label: &str, tile: &Image| -> Result<()> {
        let (x, y) = (i % columns * w, i / columns * (h + LABEL));
        sheet.paste(&Image::text(label, w, LABEL)?, x, y);
        sheet.paste(tile, x, y + LABEL);
        Ok(())
    };

    let tone = Source::open(&o.input, &o.look, o.cols[0], screen)?.tone(&o.look)?;
    let mut i = first;
    for &style in styles {
        for &cols in &o.cols {
            let src = Source::open(&o.input, &o.look, cols, screen)?;
            if i == first {
                let (c, mut original) = (src.crop, None);
                let filter = format!("crop={}:{}:{}:{}:exact=1,scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:-1:-1", c.w, c.h, c.x, c.y);
                src.run(&at, true, &filter, w * h * 3, &mut |rgb| {
                    original = Some(Image::from_rgb(rgb, w, h));
                    Ok(false)
                })?;
                place(0, "original", &original.context("nenhum quadro nesse momento do vídeo")?)?;
            }
            let mut mapper = src.mapper(style, &o.look, tone)?;
            src.samples(&at, None, style, &o.look, |rgb| {
                mapper.frame(rgb);
                Ok(false)
            })?;
            let mut tile = Image::new(w, h);
            Renderer::new(&src.header(style, &o.look, 1.0), w, h)?.draw(&mut tile.px, &mapper.cells);
            let name = style.to_possible_value().context("método")?;
            place(i, &format!("{} {}", name.get_name(), src.grid.cols), &tile)?;
            i += 1;
        }
    }
    save(&sheet, &o.output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_padrao_e_divisor_inteiro() {
        assert_eq!(default_fps(25.0), 25.0);
        assert_eq!(default_fps(30.0), 30.0);
        assert_eq!(default_fps(60.0), 30.0);
        assert!((default_fps(144.0) - 28.8).abs() < 1e-9);
    }

    #[test]
    fn grade_preenche_a_tela() {
        let g = |cols| Grid::new(cols, (1920, 1080)).unwrap();
        assert_eq!(g(480), Grid { cols: 480, rows: 216, cell: (4, 5) });
        assert_eq!(g(360), Grid { cols: 384, rows: 155, cell: (5, 7) });
        for cols in 11..=960 {
            let (w, h) = g(cols).pixels();
            assert!(w >= 1920.0 && h >= 1080.0, "{cols}");
        }
        assert!(Grid::new(2000, (1920, 1080)).is_err());
    }

    #[test]
    fn proporcao_diferente_corta_ou_deixa_margem() {
        let square = Crop { w: 1000, h: 1000, x: 10, y: 0 };
        let grid = Grid::new(480, (1920, 1080)).unwrap();
        assert_eq!(grid.fit(square, Fit::Cover), (grid, Crop { w: 1000, h: 563, x: 10, y: 218 }));
        let (g, crop) = grid.fit(square, Fit::Contain);
        assert_eq!((g.cols, g.rows, crop), (270, 216, square));
    }
}
