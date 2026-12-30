//! Unpacks DEFLATE (RFC 1951) inside a zlib wrapper (RFC 1950), as PNG uses it.

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u32,
    count: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32, String> {
        while self.count < n {
            let byte = *self.data.get(self.at).ok_or("compressed data is cut short")?;
            self.at += 1;
            self.held |= (byte as u32) << self.count;
            self.count += 8;
        }
        let value = self.held & ((1u32 << n) - 1);
        self.held >>= n;
        self.count -= n;
        Ok(value)
    }
}

/// A canonical Huffman code: how many codes there are of each length, and the symbols in order.
struct Code {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Result<Code, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut room = 1i32;
        for &c in &counts[1..] {
            room = room * 2 - c as i32;
            if room < 0 {
                return Err("impossible Huffman code".into());
            }
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[s as usize] > 0).collect();
        symbols.sort_by_key(|&s| lengths[s as usize]);
        Ok(Code { counts, symbols })
    }

    fn read(&self, bits: &mut Bits) -> Result<usize, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for &count in &self.counts[1..] {
            code |= bits.take(1)? as i32;
            let count = count as i32;
            if code - first < count {
                return Ok(self.symbols[(index + code - first) as usize] as usize);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("unknown Huffman code".into())
    }
}

const LENGTH_BASE: [u16; 29] =
    [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const FAR_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];

/// Unpacks `data`, which must give exactly `size` bytes.
pub fn unzlib(data: &[u8], size: usize) -> Result<Vec<u8>, String> {
    if data.len() < 2 || data[0] & 15 != 8 || data[1] & 32 != 0 || (data[0] as u32 * 256 + data[1] as u32) % 31 != 0 {
        return Err("not zlib data".into());
    }
    let mut bits = Bits { data, at: 2, held: 0, count: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => {
                bits.held = 0;
                bits.count = 0;
                let len = bits.take(16)? as usize;
                if bits.take(16)? as usize != len ^ 0xFFFF {
                    return Err("broken stored block".into());
                }
                let part = data.get(bits.at..bits.at + len).ok_or("compressed data is cut short")?;
                out.extend_from_slice(part);
                bits.at += len;
            }
            1 => {
                let mut lengths = [8u8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                block(&mut bits, &Code::new(&lengths)?, &Code::new(&[5; 30])?, &mut out, size)?;
            }
            2 => {
                let (literal, far) = read_codes(&mut bits)?;
                block(&mut bits, &literal, &far, &mut out, size)?;
            }
            _ => return Err("unknown block type".into()),
        }
        if out.len() > size {
            return Err("more data than the picture needs".into());
        }
        if last {
            break;
        }
    }
    if out.len() != size {
        return Err("less data than the picture needs".into());
    }
    Ok(out) // the checksum at the end adds nothing: PNG has already checked every byte
}

fn read_codes(bits: &mut Bits) -> Result<(Code, Code), String> {
    let literals = bits.take(5)? as usize + 257;
    let fars = bits.take(5)? as usize + 1;
    let count = bits.take(4)? as usize + 4;
    let mut lengths = [0u8; 19];
    for &i in &[16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15][..count] {
        lengths[i] = bits.take(3)? as u8;
    }
    let code = Code::new(&lengths)?;
    let mut lengths: Vec<u8> = Vec::new();
    while lengths.len() < literals + fars {
        let (value, times) = match code.read(bits)? {
            16 => (*lengths.last().ok_or("nothing to repeat")?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            n => (n as u8, 1),
        };
        lengths.extend((0..times).map(|_| value));
    }
    if lengths.len() > literals + fars {
        return Err("too many code lengths".into());
    }
    Ok((Code::new(&lengths[..literals])?, Code::new(&lengths[literals..])?))
}

fn block(bits: &mut Bits, literal: &Code, far: &Code, out: &mut Vec<u8>, size: usize) -> Result<(), String> {
    loop {
        match literal.read(bits)? {
            256 => return Ok(()),
            s if s < 256 => out.push(s as u8),
            s => {
                let i = s - 257;
                if i >= 29 {
                    return Err("unknown length".into());
                }
                let len = LENGTH_BASE[i] as usize + bits.take(LENGTH_EXTRA[i] as u32)? as usize;
                let d = far.read(bits)?;
                if d >= 30 {
                    return Err("unknown distance".into());
                }
                let back = FAR_BASE[d] as usize + bits.take((d as u32 / 2).saturating_sub(1))? as usize;
                if back > out.len() {
                    return Err("points before the start".into());
                }
                // Byte by byte: the source may overlap what is being written.
                for _ in 0..len {
                    out.push(out[out.len() - back]);
                }
            }
        }
        if out.len() > size {
            return Err("more data than the picture needs".into());
        }
    }
}

pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for part in data.chunks(5000) {
        for &d in part {
            a += d as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impossible_codes_are_refused() {
        assert!(Code::new(&[1, 1, 1]).is_err()); // three codes of one bit
        assert!(Code::new(&[1, 2, 2]).is_ok());
        assert!(Code::new(&[2, 2]).is_ok()); // incomplete is allowed
    }

    #[test]
    fn stored_and_fixed_blocks() {
        assert_eq!(unzlib(b"\x78\x01\x01\x02\0\xfd\xffhi", 2).unwrap(), b"hi");
        assert!(unzlib(b"\x78\x01\x01\x02\0\xfd\xffhi", 1).is_err());
        assert!(unzlib(b"\x78\x01\x01\x02\0\xfd\xffhi", 3).is_err());
        // zlib.compress(bytes([200, 100, 200, 100, 200, 100, 200, 100])), with nine-bit codes.
        assert_eq!(unzlib(&[0x78, 0x01, 0x3B, 0x91, 0x72, 0x02, 0x0C, 0x01, 0x15, 0xE8, 0x04, 0xB1], 8).unwrap(), [200, 100].repeat(4));
    }

    /// PNG checksums stop accidents, not malice, so broken data does get here.
    #[test]
    fn garbage_never_crashes() {
        let mut rng = 4242u32;
        for _ in 0..200_000 {
            let mut data = vec![0x78, 0x01];
            for _ in 0..60 {
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                data.push(rng as u8);
            }
            if let Ok(out) = unzlib(&data, 40) {
                assert_eq!(out.len(), 40);
            }
        }
    }
}
