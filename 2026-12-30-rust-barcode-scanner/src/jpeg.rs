//! Reads baseline JPEG, but only its brightness: a scanner has no use for the colours.

use crate::image::{check_size, Gray};

const CUT: &str = "the file is cut short";

/// Position k in the file belongs to position ZIGZAG[k] in the 8x8 block.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63,
];

#[derive(Clone, Default)]
struct Huffman {
    counts: Vec<u8>,
    symbols: Vec<u8>,
}

#[derive(Clone, Default)]
struct Part {
    id: u8,
    h: usize,
    v: usize,
    quant: usize,
    dc: usize,
    ac: usize,
    last: i32,
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u32,
    count: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> Result<u32, String> {
        if self.count == 0 {
            let byte = *self.data.get(self.at).ok_or(CUT)?;
            self.at += 1;
            if byte == 0xFF {
                // A real FF is written as FF 00. Anything else is a marker, where the data ends.
                if self.data.get(self.at) != Some(&0) {
                    return Err("damaged JPEG data".into());
                }
                self.at += 1;
            }
            self.held = byte as u32;
            self.count = 8;
        }
        self.count -= 1;
        Ok(self.held >> self.count & 1)
    }

    fn symbol(&mut self, table: &Huffman) -> Result<u8, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for &count in &table.counts {
            code |= self.bit()? as i32;
            let count = count as i32;
            if code - first < count {
                return table.symbols.get((index + code - first) as usize).copied().ok_or("damaged JPEG data".into());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("damaged JPEG data".into())
    }

    /// A signed number of `n` bits. JPEG leaves out the sign: a leading 0 means negative.
    fn number(&mut self, n: u8) -> Result<i32, String> {
        let mut value = 0i32;
        for _ in 0..n {
            value = value << 1 | self.bit()? as i32;
        }
        Ok(if n > 0 && value < 1 << (n - 1) { value - (1 << n) + 1 } else { value })
    }

    /// Goes on after the next restart marker.
    fn restart(&mut self) -> Result<(), String> {
        self.count = 0;
        match self.data.get(self.at..self.at + 2) {
            Some([0xFF, 0xD0..=0xD7]) => {
                self.at += 2;
                Ok(())
            }
            _ => Err("damaged JPEG data".into()),
        }
    }
}

pub fn read(bytes: &[u8]) -> Result<Gray, String> {
    let mut quant = [[0i32; 64]; 4];
    let mut tables = vec![Huffman::default(); 8]; // 0-3 for DC, 4-7 for AC
    let mut parts: Vec<Part> = vec![];
    let (mut width, mut height, mut restart, mut plain_rgb) = (0, 0, 0usize, false);
    let mut at = 2;
    loop {
        while bytes.get(at) == Some(&0xFF) && bytes.get(at + 1) == Some(&0xFF) {
            at += 1; // fill bytes
        }
        let head = bytes.get(at..at + 4).ok_or(CUT)?;
        if head[0] != 0xFF {
            return Err("damaged JPEG".into());
        }
        let len = (head[2] as usize) << 8 | head[3] as usize;
        let body = bytes.get(at + 4..(at + 2 + len).max(at + 4)).ok_or(CUT)?;
        at += 2 + len;
        match head[1] {
            0xDB => {
                let mut rest = body;
                while let Some(&info) = rest.first() {
                    let size = if info >> 4 == 0 { 1 } else { 2 };
                    let values = rest.get(1..1 + 64 * size).ok_or(CUT)?;
                    for (k, v) in values.chunks_exact(size).enumerate() {
                        quant[info as usize & 3][k] = v.iter().fold(0, |acc, &b| acc << 8 | b as i32);
                    }
                    rest = &rest[1 + 64 * size..];
                }
            }
            0xC4 => {
                let mut rest = body;
                while let Some(&info) = rest.first() {
                    let counts = rest.get(1..17).ok_or(CUT)?.to_vec();
                    let total = counts.iter().map(|&c| c as usize).sum::<usize>();
                    let symbols = rest.get(17..17 + total).ok_or(CUT)?.to_vec();
                    tables[(info >> 4 & 1) as usize * 4 + (info & 3) as usize] = Huffman { counts, symbols };
                    rest = &rest[17 + total..];
                }
            }
            0xDD => restart = body.get(..2).map(|b| (b[0] as usize) << 8 | b[1] as usize).ok_or(CUT)?,
            0xEE => plain_rgb = body.starts_with(b"Adobe") && body.get(11) == Some(&0),
            0xC0 | 0xC1 => {
                let h = body.get(..6).ok_or(CUT)?;
                if h[0] != 8 {
                    return Err("only JPEG with 8 bits per colour is supported".into());
                }
                height = (h[1] as usize) << 8 | h[2] as usize;
                width = (h[3] as usize) << 8 | h[4] as usize;
                check_size(width, height)?;
                if h[5] != 1 && h[5] != 3 {
                    return Err("only grey and colour JPEG are supported, not CMYK".into());
                }
                parts = body
                    .get(6..6 + 3 * h[5] as usize)
                    .ok_or(CUT)?
                    .chunks_exact(3)
                    .map(|c| Part {
                        id: c[0],
                        h: (c[1] >> 4) as usize,
                        v: (c[1] & 15) as usize,
                        quant: c[2] as usize & 3,
                        ..Part::default()
                    })
                    .collect();
                if parts.iter().any(|p| !(1..=4).contains(&p.h) || !(1..=4).contains(&p.v)) {
                    return Err("damaged JPEG".into());
                }
            }
            0xC2 => return Err("progressive JPEG is not supported, please save it as baseline JPEG or PNG".into()),
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCF => return Err("this kind of JPEG is not supported".into()),
            0xDA => {
                let count = *body.first().ok_or(CUT)? as usize;
                if parts.is_empty() || count != parts.len() {
                    return Err("JPEG with separate colour scans is not supported".into());
                }
                for c in body.get(1..1 + 2 * count).ok_or(CUT)?.chunks_exact(2) {
                    let part = parts.iter_mut().find(|p| p.id == c[0]).ok_or("damaged JPEG")?;
                    part.dc = (c[1] >> 4 & 3) as usize;
                    part.ac = 4 + (c[1] & 3) as usize;
                }
                // Brightness is the first colour. In the rare files that store RGB, green is closest.
                let wanted = if plain_rgb && parts.len() == 3 { 1 } else { 0 };
                let bits = Bits { data: bytes, at, held: 0, count: 0 };
                return pixels(bits, width, height, &mut parts, wanted, &quant, &tables, restart);
            }
            0xD9 => return Err("JPEG without a picture".into()),
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pixels(
    mut bits: Bits,
    width: usize,
    height: usize,
    parts: &mut [Part],
    wanted: usize,
    quant: &[[i32; 64]; 4],
    tables: &[Huffman],
    restart: usize,
) -> Result<Gray, String> {
    if parts.len() == 1 {
        (parts[0].h, parts[0].v) = (1, 1); // with one colour the blocks simply follow each other
    }
    let (h, v) = (parts[wanted].h, parts[wanted].v);
    if parts.iter().any(|p| p.h > h || p.v > v) {
        return Err("JPEG with reduced brightness is not supported".into());
    }
    let (across, down) = (width.div_ceil(8 * h), height.div_ceil(8 * v));
    let mut wave = [[0f32; 8]; 8];
    for (x, row) in wave.iter_mut().enumerate() {
        for (u, w) in row.iter_mut().enumerate() {
            let scale = if u == 0 { 0.125f32.sqrt() } else { 0.5 };
            *w = scale * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos();
        }
    }
    let mut out = Gray::new(width, height, 0);
    for unit in 0..across * down {
        if restart > 0 && unit > 0 && unit % restart == 0 {
            bits.restart()?;
            parts.iter_mut().for_each(|p| p.last = 0);
        }
        for (i, part) in parts.iter_mut().enumerate() {
            for block in 0..part.h * part.v {
                let mut freq = [0f32; 64];
                let table = &quant[part.quant];
                let size = bits.symbol(&tables[part.dc])?;
                if size > 11 {
                    return Err("damaged JPEG data".into());
                }
                part.last = part.last.wrapping_add(bits.number(size)?);
                freq[0] = part.last as f32 * table[0] as f32;
                let mut k = 1;
                while k < 64 {
                    let s = bits.symbol(&tables[part.ac])?;
                    let (zeros, size) = ((s >> 4) as usize, s & 15);
                    if size == 0 {
                        if zeros != 15 {
                            break;
                        }
                        k += 16;
                        continue;
                    }
                    k += zeros;
                    if k > 63 {
                        return Err("damaged JPEG data".into());
                    }
                    freq[ZIGZAG[k] as usize] = bits.number(size)? as f32 * table[k] as f32;
                    k += 1;
                }
                if i == wanted {
                    let x = (unit % across * h + block % h) * 8;
                    let y = (unit / across * v + block / h) * 8;
                    draw(&freq, &wave, x, y, &mut out);
                }
            }
        }
    }
    Ok(out)
}

/// The inverse cosine transform, first along the rows, then along the columns.
fn draw(freq: &[f32; 64], wave: &[[f32; 8]; 8], left: usize, top: usize, out: &mut Gray) {
    let mut half = [0f32; 64];
    for v in 0..8 {
        let row = &freq[v * 8..v * 8 + 8];
        if row.iter().any(|&f| f != 0.0) {
            for x in 0..8 {
                half[v * 8 + x] = (0..8).map(|u| row[u] * wave[x][u]).sum();
            }
        }
    }
    for y in 0..8.min(out.height.saturating_sub(top)) {
        for x in 0..8.min(out.width.saturating_sub(left)) {
            let sum: f32 = (0..8).map(|v| half[v * 8 + x] * wave[y][v]).sum();
            out.pixels[(top + y) * out.width + left + x] = (sum + 128.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}
