//! Formato `.asciiw`: texto e cores por quadro, sem nenhuma imagem.
//!
//! Cabeçalho (little-endian):
//!   "ASCW" | versão u8 | colunas u16 | linhas u16 | célula larg. u8 | célula alt. u8
//!   | fps×1000 u32 | quadros u32 | fundo RGB [u8; 3] | tinta do fundo u8
//!   | tamanho da lista em bytes u16 | caracteres em UTF-8
//! Corpo: um único fluxo zstd. Cada quadro guarda só as células que mudaram, em trechos:
//!   tamanho da lista de trechos em bytes u32 | número de células u32 | lista de trechos | três planos
//! Cada trecho são dois varints: quantas células pular desde o trecho anterior e quantas ele tem.
//! Os planos (caractere, cor baixa, cor alta em RGB565) têm um byte por célula dos trechos, em XOR
//! com o quadro anterior; antes do primeiro quadro, tudo é zero.
//! Ler em fluxo mantém só um quadro na memória, seja qual for a duração do vídeo.

use anyhow::{Context, Result, bail, ensure};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8; 4] = b"ASCW";
const VERSION: u8 = 3;
const MAX_CELLS: usize = 1 << 20;
/// Janela de compressão de 4 MB: limita a memória de quem exibe.
const WINDOW_LOG: u32 = 22;
const CORRUPT: &str = "arquivo corrompido ou incompleto";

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
    /// Quanto da cor da letra aparece atrás dela: 0 = só o fundo, 255 = tudo.
    pub tint: u8,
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
        w.write_all(&[self.tint])?;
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
        ensure!(version == VERSION, "versão {version} do formato não suportada; converta o vídeo de novo");
        let cols = u16::from_le_bytes(take(r)?);
        let rows = u16::from_le_bytes(take(r)?);
        let [cw, ch] = take(r)?;
        let fps_milli = u32::from_le_bytes(take(r)?);
        let frames = u32::from_le_bytes(take(r)?);
        let background = take(r)?;
        let [tint] = take(r)?;
        let mut text = vec![0; u16::from_le_bytes(take(r)?) as usize];
        r.read_exact(&mut text).context("cabeçalho incompleto")?;
        let glyphs = String::from_utf8(text).context("caracteres inválidos")?.chars().collect();
        let h = Header { cols, rows, cell: (cw, ch), fps_milli, frames, background, tint, glyphs };
        h.validate()?;
        Ok(h)
    }
}

pub struct Writer {
    header: Header,
    enc: zstd::Encoder<'static, File>,
    prev: Vec<Cell>,
}

impl Writer {
    pub fn create(path: &Path, mut header: Header) -> Result<Self> {
        header.frames = 0;
        header.validate()?;
        let mut file = File::create(path).with_context(|| format!("criando {}", path.display()))?;
        header.write(&mut file)?;
        let mut enc = zstd::Encoder::new(file, 15)?;
        enc.window_log(WINDOW_LOG)?;
        let prev = vec![Cell::default(); header.cells()];
        Ok(Self { header, enc, prev })
    }

    pub fn frame(&mut self, cells: &[Cell]) -> Result<()> {
        let n = self.header.cells();
        ensure!(cells.len() == n, "quadro com tamanho errado");
        let changed = |i: usize| i < n && cells[i] != self.prev[i];
        let mut runs = Vec::new();
        let mut planes: [Vec<u8>; 3] = Default::default();
        let (mut i, mut end) = (0, 0);
        while i < n {
            if !changed(i) {
                i += 1;
                continue;
            }
            // Uma célula igual entre duas alteradas entra no trecho: abrir outro custaria mais.
            let start = i;
            while changed(i) || changed(i + 1) {
                i += 1;
            }
            write_varint(&mut runs, start - end);
            write_varint(&mut runs, i - start);
            for (new, old) in cells[start..i].iter().zip(&self.prev[start..i]) {
                let [lo, hi] = (new.color ^ old.color).to_le_bytes();
                planes[0].push((new.glyph ^ old.glyph) as u8);
                planes[1].push(lo);
                planes[2].push(hi);
            }
            end = i;
        }
        self.enc.write_all(&(runs.len() as u32).to_le_bytes())?;
        self.enc.write_all(&(planes[0].len() as u32).to_le_bytes())?;
        self.enc.write_all(&runs)?;
        for plane in &planes {
            self.enc.write_all(plane)?;
        }
        self.prev.copy_from_slice(cells);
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
    /// O quadro atual, como está no arquivo.
    cells: Vec<Cell>,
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
        let cells = vec![Cell::default(); header.cells()];
        Ok(Self { header, file, body, dec, cells, buf: vec![], next: 0 })
    }

    /// Lê o próximo quadro em `out`; depois do último, volta ao primeiro.
    pub fn next_frame(&mut self, out: &mut [Cell]) -> Result<()> {
        if self.next == self.header.frames {
            self.file.seek(SeekFrom::Start(self.body))?;
            self.dec = decoder(&self.file)?;
            self.cells.fill(Cell::default());
            self.next = 0;
        }
        let mut size = || -> Result<usize> {
            let mut b = [0; 4];
            self.dec.read_exact(&mut b).context(CORRUPT)?;
            Ok(u32::from_le_bytes(b) as usize)
        };
        let (list, count) = (size()?, size()?);
        // Antes de reservar memória: cada trecho tem ao menos uma célula e dois varints de até 3 bytes.
        ensure!(count <= self.cells.len() && list <= count * 6, CORRUPT);
        self.buf.resize(list + count * 3, 0);
        self.dec.read_exact(&mut self.buf).context(CORRUPT)?;
        let (runs, planes) = self.buf.split_at(list);
        apply(&mut self.cells, runs, planes, count).context(CORRUPT)?;
        self.next += 1;

        let last = self.header.glyphs.len() as u16 - 1;
        for (o, c) in out.iter_mut().zip(&self.cells) {
            // min(): um arquivo malformado não pode apontar para fora da fonte
            *o = Cell { glyph: c.glyph.min(last), color: c.color };
        }
        Ok(())
    }
}

/// Aplica os trechos de um quadro; `None` se saírem da grade ou não baterem com `count`.
fn apply(cells: &mut [Cell], mut runs: &[u8], planes: &[u8], count: usize) -> Option<()> {
    let (glyph, color) = planes.split_at(count);
    let (lo, hi) = color.split_at(count);
    let (mut at, mut done) = (0, 0);
    while !runs.is_empty() {
        at += read_varint(&mut runs)?;
        let len = read_varint(&mut runs)?;
        let (run, part) = (cells.get_mut(at..at + len)?, done..done + len);
        let values = glyph.get(part.clone())?.iter().zip(&lo[part.clone()]).zip(&hi[part]);
        for (c, ((&g, &lo), &hi)) in run.iter_mut().zip(values) {
            c.glyph ^= g as u16;
            c.color ^= u16::from_le_bytes([lo, hi]);
        }
        at += len;
        done += len;
    }
    (done == count).then_some(())
}

/// 7 bits por byte, do menos ao mais significativo; o bit alto indica que há mais.
fn write_varint(out: &mut Vec<u8>, mut v: usize) {
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}

/// No máximo 3 bytes, o suficiente para `MAX_CELLS`.
fn read_varint(b: &mut &[u8]) -> Option<usize> {
    let mut v = 0;
    for shift in [0, 7, 14] {
        let (&byte, rest) = b.split_first()?;
        *b = rest;
        v |= (byte as usize & 127) << shift;
        if byte < 128 {
            return Some(v);
        }
    }
    None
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
        Header { cols: 3, rows: 2, cell: (3, 4), fps_milli: 25_000, frames: 0, background: [1, 2, 3], tint: 77, glyphs: " .é█".chars().collect() }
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

    #[test]
    fn varint_vai_e_volta() {
        for v in [0, 1, 127, 128, 16_383, 16_384, MAX_CELLS] {
            let mut b = Vec::new();
            write_varint(&mut b, v);
            assert_eq!(read_varint(&mut &b[..]), Some(v));
        }
        assert_eq!(read_varint(&mut &[128][..]), None);
        assert_eq!(read_varint(&mut &[255, 255, 255, 1][..]), None);
    }

    #[test]
    fn recusa_trechos_invalidos() {
        // (trechos, número de células declarado) em uma grade de 6
        let ok = |runs: &[u8], count: usize| apply(&mut [Cell::default(); 6], runs, &vec![1; count * 3], count).is_some();
        assert!(ok(&[], 0));
        assert!(ok(&[1, 2, 1, 2], 4));
        assert!(!ok(&[5, 2], 2), "passa do fim da grade");
        assert!(!ok(&[0, 3], 2), "mais células do que o declarado");
        assert!(!ok(&[0, 1], 2), "menos células do que o declarado");
        assert!(!ok(&[0], 0), "trecho pela metade");
    }

    #[test]
    fn arquivo_estragado_da_erro_sem_travar() {
        let path = temp("corrupt");
        for (list, count) in [(u32::MAX, u32::MAX), (7, 1), (0, 7), (2, 6)] {
            let mut file = File::create(&path).unwrap();
            Header { frames: 1, ..header() }.write(&mut file).unwrap();
            let body = [list.to_le_bytes(), count.to_le_bytes()].concat();
            file.write_all(&zstd::encode_all(&body[..], 1).unwrap()).unwrap();
            assert!(Reader::open(&path).unwrap().next_frame(&mut [Cell::default(); 6]).is_err(), "{list} {count}");
        }
        std::fs::remove_file(path).unwrap();
    }
}
