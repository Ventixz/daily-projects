//! Reads PNG as grey, and writes RGB pictures as (uncompressed) PNG.

use crate::image::{check_size, luma, Gray};
use crate::inflate::{adler32, unzlib};

fn crc(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for &b in parts.iter().flat_map(|p| p.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = crc >> 1 ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn word(bytes: &[u8]) -> usize {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize
}

pub fn read(bytes: &[u8]) -> Result<Gray, String> {
    let mut at = 8;
    let mut header: Option<&[u8]> = None;
    let mut palette: &[u8] = &[];
    let mut clear: &[u8] = &[];
    let mut packed = Vec::new();
    loop {
        let head = bytes.get(at..at + 8).ok_or("the file is cut short")?;
        let (len, name) = (word(head), &head[4..]);
        let body = bytes.get(at + 8..at + 8 + len).ok_or("the file is cut short")?;
        let sum = bytes.get(at + 8 + len..at + 12 + len).ok_or("the file is cut short")?;
        if word(sum) != crc(&[name, body]) as usize {
            return Err("damaged PNG (checksum mismatch)".into());
        }
        match name {
            b"IHDR" if len == 13 => header = Some(body),
            b"PLTE" => palette = body,
            b"tRNS" => clear = body,
            b"IDAT" => packed.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    let header = header.ok_or("PNG without a header")?;
    let (width, height) = (word(header), word(&header[4..]));
    check_size(width, height)?;
    let (depth, kind) = (header[8] as usize, header[9]);
    if header[12] != 0 {
        return Err("interlaced PNG is not supported".into());
    }
    let channels = match (kind, depth) {
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
        (2, 8 | 16) => 3,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return Err("unknown kind of PNG".into()),
    };
    let stride = (width * channels * depth).div_ceil(8);
    let mut data = unzlib(&packed, (stride + 1) * height)?;
    unfilter(&mut data, stride, (channels * depth).div_ceil(8))?;

    let mut out = Gray::new(width, height, 0);
    for y in 0..height {
        let row = &data[y * (stride + 1) + 1..][..stride];
        // Sample number i, cut or stretched to 8 bits. Palette numbers stay as they are.
        let sample = |i: usize| match depth {
            8 => row[i],
            16 => row[i * 2],
            _ => {
                let value = row[i * depth / 8] >> (8 - depth - i * depth % 8) & ((1 << depth) - 1);
                if kind == 3 { value } else { value * (255 / ((1 << depth) - 1)) }
            }
        };
        for x in 0..width {
            let i = x * channels;
            let (grey, alpha) = match kind {
                0 => (sample(i), 255),
                2 => (luma(sample(i), sample(i + 1), sample(i + 2)), 255),
                4 => (sample(i), sample(i + 1)),
                6 => (luma(sample(i), sample(i + 1), sample(i + 2)), sample(i + 3)),
                _ => {
                    let n = sample(i) as usize;
                    let c = palette.get(n * 3..n * 3 + 3).ok_or("colour outside the palette")?;
                    (luma(c[0], c[1], c[2]), clear.get(n).copied().unwrap_or(255))
                }
            };
            // See-through pixels are shown on white, as a web page would.
            let a = alpha as u32;
            out.pixels[y * width + x] = ((grey as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
    Ok(out)
}

fn unfilter(data: &mut [u8], stride: usize, step: usize) -> Result<(), String> {
    let mut above = vec![0u8; stride];
    for line in data.chunks_exact_mut(stride + 1) {
        let (filter, row) = (line[0], &mut line[1..]);
        for i in 0..stride {
            let left = if i >= step { row[i - step] } else { 0 };
            let up = above[i];
            let guess = match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((left as u16 + up as u16) / 2) as u8,
                4 => {
                    let corner = if i >= step { above[i - step] } else { 0 };
                    let p = left as i32 + up as i32 - corner as i32;
                    let away = |v: u8| (p - v as i32).abs();
                    if away(left) <= away(up) && away(left) <= away(corner) {
                        left
                    } else if away(up) <= away(corner) {
                        up
                    } else {
                        corner
                    }
                }
                _ => return Err("unknown PNG filter".into()),
            };
            row[i] = row[i].wrapping_add(guess);
        }
        above.copy_from_slice(row);
    }
    Ok(())
}

/// `rgb` holds three bytes per pixel.
pub fn write(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for row in rgb.chunks_exact(width * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut packed = vec![0x78, 0x01];
    let blocks = raw.chunks(65535);
    let last = blocks.len() - 1;
    for (i, part) in blocks.enumerate() {
        packed.push((i == last) as u8);
        packed.extend((part.len() as u16).to_le_bytes());
        packed.extend((!(part.len() as u16)).to_le_bytes());
        packed.extend_from_slice(part);
    }
    packed.extend(adler32(&raw).to_be_bytes());

    let mut header = Vec::new();
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, body) in [(b"IHDR", &header), (b"IDAT", &packed), (b"IEND", &vec![])] {
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(name);
        out.extend(body);
        out.extend(crc(&[name, body]).to_be_bytes());
    }
    out
}
