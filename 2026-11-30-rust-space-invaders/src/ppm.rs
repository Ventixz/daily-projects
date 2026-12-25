//! Binary PPM (P6) output: the simplest image format, readable by most viewers.

use crate::buffer::Buffer;
use std::io::{self, Write};

pub fn encode(buf: &Buffer, scale: usize) -> Vec<u8> {
    let scale = scale.max(1);
    let (w, h) = (buf.w * scale, buf.h * scale);
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.reserve(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let c = buf.get(x / scale, y / scale);
            out.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        }
    }
    out
}

pub fn write(buf: &Buffer, scale: usize, path: &std::path::Path) -> io::Result<()> {
    let mut f = io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(&encode(buf, scale))?;
    f.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_scaled_pixels() {
        let mut b = Buffer::new(2, 1);
        b.set(1, 0, 0x102030);
        let out = encode(&b, 2);
        let header = b"P6\n4 2\n255\n";
        assert_eq!(&out[..header.len()], header);
        let px = &out[header.len()..];
        assert_eq!(px.len(), 4 * 2 * 3);
        assert_eq!(&px[0..6], &[0, 0, 0, 0, 0, 0]);
        assert_eq!(&px[6..12], &[0x10, 0x20, 0x30, 0x10, 0x20, 0x30]);
        assert_eq!(&px[12..24], &px[0..12], "second row repeats the first");
    }
}
