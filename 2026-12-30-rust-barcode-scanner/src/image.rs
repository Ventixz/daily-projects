//! A grey picture, and opening one from a file.

use crate::{jpeg, png};

/// Larger pictures are refused, so that a tiny file can't ask for gigabytes.
pub const MAX_PIXELS: usize = 100_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 299 + g as u32 * 587 + b as u32 * 114 + 500) / 1000) as u8
}

pub fn check_size(width: usize, height: usize) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("the picture is empty".into());
    }
    match width.checked_mul(height) {
        Some(n) if n <= MAX_PIXELS => Ok(()),
        _ => Err(format!("{width}x{height} is too large (at most {} megapixels)", MAX_PIXELS / 1_000_000)),
    }
}

impl Gray {
    pub fn new(width: usize, height: usize, fill: u8) -> Gray {
        Gray { width, height, pixels: vec![fill; width * height] }
    }

    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.pixels[y * self.width + x]
    }

    pub fn inverted(&self) -> Gray {
        Gray { pixels: self.pixels.iter().map(|p| 255 - p).collect(), ..*self }
    }

    /// Averages blocks of `n` by `n` pixels. A remainder at the right and bottom edge is dropped.
    pub fn shrunk(&self, n: usize) -> Gray {
        let (width, height) = (self.width / n, self.height / n);
        let mut out = Gray::new(width, height, 0);
        for y in 0..height {
            for x in 0..width {
                let mut sum = 0u32;
                for yy in y * n..y * n + n {
                    let row = yy * self.width + x * n;
                    sum += self.pixels[row..row + n].iter().map(|&p| p as u32).sum::<u32>();
                }
                out.pixels[y * width + x] = (sum / (n * n) as u32) as u8;
            }
        }
        out
    }

    /// Opens PNG, JPEG, and binary PGM or PPM. The kind is told by the content, not by the name.
    pub fn read(bytes: &[u8]) -> Result<Gray, String> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            png::read(bytes)
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            jpeg::read(bytes)
        } else if bytes.starts_with(b"P5") || bytes.starts_with(b"P6") {
            read_pnm(bytes)
        } else {
            Err("not a PNG, JPEG, PGM (P5) or PPM (P6) picture".into())
        }
    }
}

fn read_pnm(bytes: &[u8]) -> Result<Gray, String> {
    let mut at = 2;
    let mut numbers = [0usize; 3];
    for n in &mut numbers {
        // Skip white space and comments.
        loop {
            match bytes.get(at) {
                Some(b'#') => at += bytes[at..].iter().position(|&b| b == b'\n').ok_or("broken header")?,
                Some(b) if b.is_ascii_whitespace() => at += 1,
                _ => break,
            }
        }
        let end = at + bytes[at..].iter().take_while(|b| b.is_ascii_digit()).count();
        let text = std::str::from_utf8(&bytes[at..end]).unwrap();
        *n = text.parse().map_err(|_| "broken header")?;
        at = end;
    }
    let [width, height, max] = numbers;
    check_size(width, height)?;
    if max != 255 {
        return Err("only 8-bit PGM and PPM are supported".into());
    }
    let channels = if bytes[1] == b'5' { 1 } else { 3 };
    let data = bytes.get(at + 1..).and_then(|d| d.get(..width * height * channels)).ok_or("the file is cut short")?;
    let pixels = match channels {
        1 => data.to_vec(),
        _ => data.chunks_exact(3).map(|p| luma(p[0], p[1], p[2])).collect(),
    };
    Ok(Gray { width, height, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pgm_and_ppm() {
        let g = Gray::read(b"P5 # a comment\n2 1\n255\n\x05\x0a").unwrap();
        assert_eq!((g.width, g.height, g.pixels), (2, 1, vec![5, 10]));
        let g = Gray::read(b"P6 1 1 255\n\xff\x00\x00").unwrap();
        assert_eq!(g.pixels, [76]);
        assert!(Gray::read(b"P5 2 2 255\n\x01").unwrap_err().contains("cut short"));
        assert!(Gray::read(b"P5 99999999 99999999 255\n").unwrap_err().contains("too large"));
        assert!(Gray::read(b"GIF89a").is_err());
    }

    #[test]
    fn shrinking_averages_blocks() {
        let g = Gray { width: 5, height: 2, pixels: vec![0, 10, 100, 100, 9, 20, 30, 100, 100, 9] };
        assert_eq!(g.shrunk(2), Gray { width: 2, height: 1, pixels: vec![15, 100] });
    }
}
