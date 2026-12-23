//! Formato `.asciiw`: texto e cores por quadro, sem nenhuma imagem.
//!
//! Cabeçalho (little-endian):
//!   "ASCW" | versão u8 | colunas u16 | linhas u16 | célula larg. u8 | célula alt. u8
//!   | fps×1000 u32 | quadros u32 | fundo RGB [u8; 3] | tamanho da lista em bytes u16 | caracteres em UTF-8
//! Corpo: um único fluxo zstd. Cada quadro tem três planos de colunas×linhas bytes
//! (caractere, cor baixa, cor alta em RGB565), em XOR com o quadro anterior.
//! Ler em fluxo mantém só um quadro na memória, seja qual for a duração do vídeo.

use anyhow::{Context, Result, bail, ensure};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8; 4] = b"ASCW";
const VERSION: u8 = 1;
const MAX_CELLS: usize = 1 << 20;
/// Janela de compressão de 4 MB: limita a memória de quem exibe.
const WINDOW_LOG: u32 = 22;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Cell {
    /// Um byte no arquivo; aqui é maior para caber o valor de `UNDRAWN`.
    pub glyph: u16,
    pub color: u16,
}

impl Cell {
    /// Diferente de qualquer célula real (há no máximo 256 caracteres): força o desenho.
    pub const UNDRAWN: Cell = Cell { glyph: 256, color: 0 };
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub cols: u16,
    pub rows: u16,
    /// Proporção da célula (largura, altura).
    pub cell: (u8, u8),
    pub fps_milli: u32,
    pub frames: u32,
    pub background: [u8; 3],
    pub glyphs: Vec<char>,
}

impl Header {
    pub fn cells(&self) -> usize {
        self.cols as usize * self.rows as usize
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.cells() > 0 && self.cells() <= MAX_CELLS, "grade inválida: {}x{}", self.cols, self.rows);
        ensure!(self.cell.0 > 0 && self.cell.1 > 0, "proporção de célula inválida");
        ensure!((100..=240_000).contains(&self.fps_milli), "fps inválido");
        ensure!(!self.glyphs.is_empty() && self.glyphs.len() <= 256, "lista de caracteres inválida");
        Ok(())
    }

    fn write(&self, w: &mut impl Write) -> Result<()> {
        let text: String = self.glyphs.iter().collect();
        w.write_all(MAGIC)?;
        w.write_all(&[VERSION])?;
        w.write_all(&self.cols.to_le_bytes())?;
        w.write_all(&self.rows.to_le_bytes())?;
        w.write_all(&[self.cell.0, self.cell.1])?;
        w.write_all(&self.fps_milli.to_le_bytes())?;
        w.write_all(&self.frames.to_le_bytes())?;
        w.write_all(&self.background)?;
        w.write_all(&(text.len() as u16).to_le_bytes())?;
        w.write_all(text.as_bytes())?;
        Ok(())
    }

    fn read(r: &mut impl Read) -> Result<Self> {
        fn take<const N: usize>(r: &mut impl Read) -> Result<[u8; N]> {
            let mut b = [0; N];
            r.read_exact(&mut b).context("cabeçalho incompleto")?;
            Ok(b)
        }
        if &take::<4>(r)? != MAGIC {
            bail!("não é um arquivo .asciiw");
        }
        let [version] = take(r)?;
        ensure!(version == VERSION, "versão {version} do formato não suportada");
        let cols = u16::from_le_bytes(take(r)?);
        let rows = u16::from_le_bytes(take(r)?);
        let [cw, ch] = take(r)?;
        let fps_milli = u32::from_le_bytes(take(r)?);
        let frames = u32::from_le_bytes(take(r)?);
        let background = take(r)?;
        let mut text = vec![0; u16::from_le_bytes(take(r)?) as usize];
        r.read_exact(&mut text).context("cabeçalho incompleto")?;
        let glyphs = String::from_utf8(text).context("caracteres inválidos")?.chars().collect();
        let h = Header { cols, rows, cell: (cw, ch), fps_milli, frames, background, glyphs };
        h.validate()?;
        Ok(h)
    }
}

pub struct Writer {
    header: Header,
    enc: zstd::Encoder<'static, File>,
    prev: Vec<u8>,
    buf: Vec<u8>,
}

impl Writer {
    pub fn create(path: &Path, mut header: Header) -> Result<Self> {
        header.frames = 0;
        header.validate()?;
        let mut file = File::create(path).with_context(|| format!("criando {}", path.display()))?;
        header.write(&mut file)?;
        let mut enc = zstd::Encoder::new(file, 15)?;
        enc.window_log(WINDOW_LOG)?;
        let n = header.cells() * 3;
        Ok(Self { header, enc, prev: vec![0; n], buf: vec![0; n] })
    }

    pub fn frame(&mut self, cells: &[Cell]) -> Result<()> {
        let n = self.header.cells();
        ensure!(cells.len() == n, "quadro com tamanho errado");
        for (i, c) in cells.iter().enumerate() {
            let [lo, hi] = c.color.to_le_bytes();
            for (plane, v) in [c.glyph as u8, lo, hi].into_iter().enumerate() {
                let p = plane * n + i;
                self.buf[p] = v ^ self.prev[p];
                self.prev[p] = v;
            }
        }
        self.enc.write_all(&self.buf)?;
        self.header.frames += 1;
        Ok(())
    }

    /// Fecha o fluxo e grava a contagem de quadros no cabeçalho.
    pub fn finish(self) -> Result<Header> {
        ensure!(self.header.frames > 0, "nenhum quadro convertido");
        let mut file = self.enc.finish()?;
        file.seek(SeekFrom::Start(0))?;
        self.header.write(&mut file)?;
        Ok(self.header)
    }
}

pub struct Reader {
    pub header: Header,
    file: File,
    body: u64,
    dec: zstd::Decoder<'static, BufReader<File>>,
    planes: Vec<u8>,
    buf: Vec<u8>,
    next: u32,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("abrindo {}", path.display()))?;
        let header = Header::read(&mut file)?;
        ensure!(header.frames > 0, "arquivo sem quadros (conversão interrompida?)");
        let body = file.stream_position()?;
        let dec = decoder(&file)?;
        let n = header.cells() * 3;
        Ok(Self { header, file, body, dec, planes: vec![0; n], buf: vec![0; n], next: 0 })
    }

    /// Lê o próximo quadro em `out`; depois do último, volta ao primeiro.
    pub fn next_frame(&mut self, out: &mut [Cell]) -> Result<()> {
        if self.next == self.header.frames {
            self.file.seek(SeekFrom::Start(self.body))?;
            self.dec = decoder(&self.file)?;
            self.planes.fill(0);
            self.next = 0;
        }
        self.dec.read_exact(&mut self.buf).context("arquivo corrompido ou incompleto")?;
        for (p, d) in self.planes.iter_mut().zip(&self.buf) {
            *p ^= d;
        }
        self.next += 1;
        let (glyph, rest) = self.planes.split_at(self.header.cells());
        let (lo, hi) = rest.split_at(self.header.cells());
        let last = self.header.glyphs.len() as u16 - 1;
        for (i, c) in out.iter_mut().enumerate() {
            // min(): um arquivo malformado não pode apontar para fora da fonte
            *c = Cell { glyph: (glyph[i] as u16).min(last), color: u16::from_le_bytes([lo[i], hi[i]]) };
        }
        Ok(())
    }
}

fn decoder(file: &File) -> Result<zstd::Decoder<'static, BufReader<File>>> {
    let mut d = zstd::Decoder::new(file.try_clone()?)?;
    d.window_log_max(WINDOW_LOG)?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Header {
        Header { cols: 3, rows: 2, cell: (3, 4), fps_milli: 25_000, frames: 0, background: [1, 2, 3], glyphs: " .é█".chars().collect() }
    }

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("asciiw-{}-{name}", std::process::id()))
    }

    #[test]
    fn grava_le_e_repete() {
        let path = temp("loop");
        let frames: Vec<Vec<Cell>> = (0..3u16)
            .map(|f| (0..6u16).map(|i| Cell { glyph: (f + i) % 4, color: f * 1000 + i }).collect())
            .collect();
        let mut w = Writer::create(&path, header()).unwrap();
        for f in &frames {
            w.frame(f).unwrap();
        }
        let written = w.finish().unwrap();
        let mut r = Reader::open(&path).unwrap();
        assert_eq!(r.header, written);
        assert_eq!(r.header.frames, 3);
        let mut out = vec![Cell::default(); 6];
        for i in 0..7 {
            r.next_frame(&mut out).unwrap();
            assert_eq!(out, frames[i % 3], "quadro {i}");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn recusa_arquivo_invalido() {
        assert!(Header::read(&mut &b"GIF89a......................"[..]).is_err());
        let mut h = header();
        h.cols = 0;
        let mut bytes = Vec::new();
        h.write(&mut bytes).unwrap();
        assert!(Header::read(&mut &bytes[..]).is_err());
    }

    #[test]
    fn limita_caractere_fora_da_lista() {
        let path = temp("glyph");
        let mut w = Writer::create(&path, header()).unwrap();
        w.frame(&[Cell { glyph: 200, color: 0 }; 6]).unwrap();
        w.finish().unwrap();
        let mut out = vec![Cell::default(); 6];
        Reader::open(&path).unwrap().next_frame(&mut out).unwrap();
        assert!(out.iter().all(|c| c.glyph == 3));
        std::fs::remove_file(path).unwrap();
    }
}
