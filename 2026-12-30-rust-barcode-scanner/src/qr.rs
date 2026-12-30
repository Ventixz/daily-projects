//! What is printed where in a QR code (ISO/IEC 18004), and how to get the text back out.

use crate::reed_solomon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    L,
    M,
    Q,
    H,
}

pub const LEVELS: [Level; 4] = [Level::L, Level::M, Level::Q, Level::H];

const CHECKS: [[u8; 40]; 4] = [
    [
        7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];

const BLOCKS: [[u8; 40]; 4] = [
    [
        1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19,
        19, 20, 21, 22, 24, 25,
    ],
    [
        1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31,
        33, 35, 37, 38, 40, 43, 45, 47, 49,
    ],
    [
        1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43,
        45, 48, 51, 53, 56, 59, 62, 65, 68,
    ],
    [
        1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51,
        54, 57, 60, 63, 66, 70, 74, 77, 81,
    ],
];

/// The squares of a QR code; `true` is dark.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub size: usize,
    pub cells: Vec<bool>,
}

impl Grid {
    pub fn new(size: usize) -> Grid {
        Grid { size, cells: vec![false; size * size] }
    }
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.cells[y * self.size + x]
    }
    pub fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.cells[y * self.size + x] = dark;
    }
    /// The same code seen in a mirror.
    pub fn mirrored(&self) -> Grid {
        let mut out = Grid::new(self.size);
        for y in 0..self.size {
            for x in 0..self.size {
                out.set(y, x, self.get(x, y));
            }
        }
        out
    }
}

pub fn size_of(version: usize) -> usize {
    17 + 4 * version
}

/// Rows and columns on which the small alignment patterns sit.
pub fn alignment_lines(version: usize) -> Vec<usize> {
    if version == 1 {
        return vec![];
    }
    let count = version / 7 + 2;
    let step = if version == 32 { 26 } else { (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2 };
    let mut lines: Vec<usize> = (0..count - 1).map(|i| size_of(version) - 7 - i * step).collect();
    lines.push(6);
    lines.reverse();
    lines
}

/// Every square whose colour is known in advance: finder, timing and alignment patterns.
pub fn known_squares(version: usize) -> Vec<(usize, usize, bool)> {
    let size = size_of(version);
    let mut out = vec![];
    for (left, top) in [(0, 0), (size - 7, 0), (0, size - 7)] {
        for y in 0..7usize {
            for x in 0..7usize {
                let ring = x.abs_diff(3).max(y.abs_diff(3));
                out.push((left + x, top + y, ring != 2));
            }
        }
    }
    for i in 8..size - 8 {
        out.push((i, 6, i % 2 == 0));
        out.push((6, i, i % 2 == 0));
    }
    let lines = alignment_lines(version);
    for &cy in &lines {
        for &cx in &lines {
            if (cx == 6 || cy == 6) && (cx < 9 || cx > size - 9) && (cy < 9 || cy > size - 9) {
                continue; // a finder pattern is there
            }
            for y in 0..5usize {
                for x in 0..5usize {
                    // On the timing lines both patterns agree, and the square is already listed.
                    if (cx != 6 || x != 2) && (cy != 6 || y != 2) {
                        out.push((cx - 2 + x, cy - 2 + y, x.abs_diff(2).max(y.abs_diff(2)) != 1));
                    }
                }
            }
        }
    }
    out
}

/// The squares that carry no data.
fn reserved(version: usize) -> Grid {
    let size = size_of(version);
    let mut out = Grid::new(size);
    for (x, y, _) in known_squares(version) {
        out.set(x, y, true);
    }
    for i in 0..9 {
        for k in 0..9 {
            out.set(i, k, true);
            if i < 8 {
                out.set(size - 1 - i, k, true);
                out.set(k, size - 1 - i, true);
            }
        }
    }
    if version >= 7 {
        for i in 0..18 {
            out.set(size - 11 + i % 3, i / 3, true);
            out.set(i / 3, size - 11 + i % 3, true);
        }
    }
    out
}

/// The data squares in reading order: two columns at a time from the right, up and down in turn.
pub fn data_path(version: usize) -> Vec<(usize, usize)> {
    let size = size_of(version);
    let taken = reserved(version);
    let mut out = vec![];
    let mut up = true;
    let mut right = size - 1;
    loop {
        for i in 0..size {
            let y = if up { size - 1 - i } else { i };
            for x in [right, right - 1] {
                if !taken.get(x, y) {
                    out.push((x, y));
                }
            }
        }
        up = !up;
        if right == 1 {
            return out;
        }
        right -= if right == 8 { 3 } else { 2 }; // column 6 is all timing pattern
    }
}

pub fn mask_flips(mask: usize, x: usize, y: usize) -> bool {
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => x * y % 2 + x * y % 3,
        6 => (x * y % 2 + x * y % 3) % 2,
        _ => ((x + y) % 2 + x * y % 3) % 2,
    }
}

/// How the bytes of a code are split into separately protected blocks.
pub struct Layout {
    /// Data bytes in each block. Short blocks come first.
    pub data: Vec<usize>,
    /// Check bytes in every block.
    pub checks: usize,
}

pub fn layout(version: usize, level: Level) -> Layout {
    let aligned = alignment_lines(version).len();
    let mut squares = (16 * version + 128) * version + 64;
    if version >= 2 {
        squares -= (25 * aligned - 10) * aligned - 55;
    }
    if version >= 7 {
        squares -= 36;
    }
    let total = squares / 8;
    let blocks = BLOCKS[level as usize][version - 1] as usize;
    let checks = CHECKS[level as usize][version - 1] as usize;
    let data = (0..blocks).map(|i| (total + i) / blocks - checks).collect();
    Layout { data, checks }
}

/// Where byte `i` of block `b` goes: first all first bytes, then all second bytes, and so on.
pub fn interleaving(layout: &Layout) -> Vec<(usize, usize)> {
    let longest = *layout.data.last().unwrap();
    let mut out = vec![];
    for i in 0..longest {
        out.extend((0..layout.data.len()).filter(|&b| i < layout.data[b]).map(|b| (b, i)));
    }
    for i in 0..layout.checks {
        out.extend((0..layout.data.len()).map(|b| (b, layout.data[b] + i)));
    }
    out
}

/// The 15 bits that tell level and mask.
pub fn format_bits(level: Level, mask: usize) -> u32 {
    let data = [1, 0, 3, 2][level as usize] << 3 | mask as u32;
    let mut rest = data;
    for _ in 0..10 {
        rest = rest << 1 ^ (rest >> 9) * 0x537;
    }
    (data << 10 | rest) ^ 0x5412
}

pub fn version_bits(version: usize) -> u32 {
    let mut rest = version as u32;
    for _ in 0..12 {
        rest = rest << 1 ^ (rest >> 11) * 0x1F25;
    }
    (version as u32) << 12 | rest
}

/// The two places where format bit `i` is printed.
pub fn format_squares(size: usize, i: usize) -> [(usize, usize); 2] {
    let first = match i {
        0..=5 => (8, i),
        6 => (8, 7),
        7 => (8, 8),
        8 => (7, 8),
        _ => (14 - i, 8),
    };
    let second = if i < 8 { (size - 1 - i, 8) } else { (8, size - 15 + i) };
    [first, second]
}

fn read_format(grid: &Grid) -> Option<(Level, usize)> {
    let mut best = (99, Level::L, 0);
    for copy in 0..2 {
        let mut seen = 0;
        for i in 0..15 {
            let (x, y) = format_squares(grid.size, i)[copy];
            seen |= (grid.get(x, y) as u32) << i;
        }
        for level in LEVELS {
            for mask in 0..8 {
                let wrong = (seen ^ format_bits(level, mask)).count_ones();
                if wrong < best.0 {
                    best = (wrong, level, mask);
                }
            }
        }
    }
    // Any two of the 32 patterns differ in at least 7 places, so 3 wrong bits are still certain.
    (best.0 <= 3).then_some((best.1, best.2))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub version: usize,
    pub level: Level,
    pub mask: usize,
    /// Bytes that had to be repaired, and how many could have been.
    pub repaired: usize,
    pub repairable: usize,
    pub bytes: Vec<u8>,
    pub text: String,
    /// Things the reader of the text should know.
    pub notes: Vec<String>,
}

pub fn decode(grid: &Grid) -> Option<Message> {
    let version = (grid.size - 17) / 4;
    let (level, mask) = read_format(grid)?;
    let layout = layout(version, level);
    let mut blocks: Vec<Vec<u8>> = layout.data.iter().map(|d| vec![0; d + layout.checks]).collect();
    let path = data_path(version);
    for (byte, (b, i)) in path.chunks_exact(8).zip(interleaving(&layout)) {
        blocks[b][i] = byte
            .iter()
            .fold(0, |acc, &(x, y)| acc << 1 | (grid.get(x, y) ^ mask_flips(mask, x, y)) as u8);
    }
    let mut data = vec![];
    let mut repaired = 0;
    for (block, &len) in blocks.iter_mut().zip(&layout.data) {
        repaired += reed_solomon::repair(block, layout.checks)?;
        data.extend_from_slice(&block[..len]);
    }
    let repairable = reed_solomon::max_errors(layout.checks) * blocks.len();
    let (bytes, text, notes) = read_segments(&data, version)?;
    Some(Message { version, level, mask, repaired, repairable, bytes, text, notes })
}

pub const ALPHANUMERIC: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Bits in the length field of a numeric, alphanumeric, byte or kanji segment.
pub fn length_bits(mode: u32, version: usize) -> usize {
    let class = if version < 10 { 0 } else if version < 27 { 1 } else { 2 };
    match mode {
        1 => [10, 12, 14][class],
        2 => [9, 11, 13][class],
        4 => [8, 16, 16][class],
        _ => [8, 10, 12][class],
    }
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn left(&self) -> usize {
        self.data.len() * 8 - self.at
    }
    fn take(&mut self, n: usize) -> Option<u32> {
        if self.left() < n {
            return None;
        }
        let mut out = 0;
        for _ in 0..n {
            out = out << 1 | (self.data[self.at / 8] >> (7 - self.at % 8) & 1) as u32;
            self.at += 1;
        }
        Some(out)
    }
}

fn read_segments(data: &[u8], version: usize) -> Option<(Vec<u8>, String, Vec<String>)> {
    let mut bits = Bits { data, at: 0 };
    let (mut all, mut text, mut notes) = (vec![], String::new(), vec![]);
    // Byte segments are collected before they are read as text: a letter may be split between two.
    let mut pending: Vec<u8> = vec![];
    let mut charset: Option<u32> = None;
    let mut gs1 = false;
    while bits.left() >= 4 {
        let mode = bits.take(4)?;
        if mode != 4 {
            flush(&mut pending, charset, &mut text, &mut notes);
        }
        let mut plain = vec![];
        match mode {
            0 => break,
            1 => {
                let mut count = bits.take(length_bits(1, version))? as usize;
                while count > 0 {
                    let digits = count.min(3);
                    let value = bits.take([0, 4, 7, 10][digits])?;
                    if value >= 10u32.pow(digits as u32) {
                        return None;
                    }
                    plain.extend(format!("{value:0digits$}").bytes());
                    count -= digits;
                }
            }
            2 => {
                let mut count = bits.take(length_bits(2, version))? as usize;
                while count > 0 {
                    let value = bits.take(if count > 1 { 11 } else { 6 })? as usize;
                    if count > 1 {
                        plain.push(*ALPHANUMERIC.get(value / 45)?);
                    }
                    plain.push(*ALPHANUMERIC.get(if count > 1 { value % 45 } else { value })?);
                    count -= count.min(2);
                }
                if gs1 {
                    plain = unescape_percent(&plain);
                }
            }
            3 => {
                let (index, total) = (bits.take(4)? + 1, bits.take(4)? + 1);
                bits.take(8)?;
                notes.push(format!("part {index} of {total} of a longer text"));
            }
            4 => {
                let count = bits.take(length_bits(4, version))? as usize;
                if bits.left() < count * 8 {
                    return None;
                }
                for _ in 0..count {
                    pending.push(bits.take(8)? as u8);
                }
                all.extend_from_slice(&pending[pending.len() - count..]);
            }
            5 => gs1 = true,
            9 => {
                gs1 = true;
                bits.take(8)?;
            }
            7 => {
                let first = bits.take(8)?;
                charset = Some(match first {
                    0..=0x7F => first,
                    0x80..=0xBF => (first & 0x3F) << 8 | bits.take(8)?,
                    0xC0..=0xDF => (first & 0x1F) << 16 | bits.take(16)?,
                    _ => return None,
                });
            }
            8 => {
                let count = bits.take(length_bits(8, version))? as usize;
                for _ in 0..count {
                    let value = bits.take(13)?;
                    let code = (value / 0xC0) << 8 | (value % 0xC0);
                    let code = code + if code < 0x1F00 { 0x8140 } else { 0xC140 };
                    all.extend([(code >> 8) as u8, code as u8]);
                    text.push(from_shift_jis(code));
                }
                if text.contains('\u{FFFD}') {
                    notes.push("contains kanji this program can't name; --raw gives them as Shift JIS".into());
                }
            }
            _ => return None,
        }
        all.extend_from_slice(&plain);
        text.extend(plain.iter().map(|&b| b as char));
    }
    flush(&mut pending, charset, &mut text, &mut notes);
    Some((all, text, notes))
}

/// In GS1 codes a lone % is a separator and %% is a percent sign.
fn unescape_percent(plain: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut i = 0;
    while i < plain.len() {
        if plain[i] == b'%' {
            if plain.get(i + 1) == Some(&b'%') {
                out.push(b'%');
                i += 1;
            } else {
                out.push(0x1D);
            }
        } else {
            out.push(plain[i]);
        }
        i += 1;
    }
    out
}

fn flush(pending: &mut Vec<u8>, charset: Option<u32>, text: &mut String, notes: &mut Vec<String>) {
    let bytes = std::mem::take(pending);
    if bytes.is_empty() {
        return;
    }
    match (charset, std::str::from_utf8(&bytes)) {
        // The standard says Latin-1 unless told otherwise, but nearly everybody writes UTF-8.
        (None | Some(26) | Some(27), Ok(s)) => text.push_str(s),
        (None | Some(1) | Some(3), _) => text.extend(bytes.iter().map(|&b| b as char)),
        (_, Ok(s)) if s.is_ascii() => text.push_str(s),
        (other, _) => {
            let name = other.unwrap();
            notes.push(format!("text in character set {name}, which this program can't read; --raw gives the bytes"));
            text.extend(bytes.iter().map(|&b| if b < 128 { b as char } else { '\u{FFFD}' }));
        }
    }
}

/// Only the parts of Shift JIS that follow a rule. The kanji need a table of 7,000 entries.
fn from_shift_jis(code: u32) -> char {
    let (high, low) = (code >> 8, code & 0xFF);
    let unicode = match (high, low) {
        (0x81, 0x40) => 0x3000,
        (0x81, 0x41) => 0x3001,
        (0x81, 0x42) => 0x3002,
        (0x81, 0x5B) => 0x30FC,
        (0x82, 0x4F..=0x58) => 0xFF10 + low - 0x4F,
        (0x82, 0x60..=0x79) => 0xFF21 + low - 0x60,
        (0x82, 0x81..=0x9A) => 0xFF41 + low - 0x81,
        (0x82, 0x9F..=0xF1) => 0x3041 + low - 0x9F,
        (0x83, 0x40..=0x7E) => 0x30A1 + low - 0x40,
        (0x83, 0x80..=0x96) => 0x30A1 + low - 0x41,
        _ => 0xFFFD,
    };
    char::from_u32(unicode).unwrap_or('\u{FFFD}')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds the data bytes of a version 1 code from "bits" like "0100 00000001 ...".
    fn read(bits: &str) -> Option<(Vec<u8>, String, Vec<String>)> {
        let bits: Vec<u8> = bits.bytes().filter(|b| *b != b' ').map(|b| b - b'0').collect();
        let data: Vec<u8> =
            bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |acc, (i, b)| acc | b << (7 - i))).collect();
        read_segments(&data, 1)
    }

    #[test]
    fn a_letter_split_between_two_byte_segments_survives() {
        let (_, text, _) = read("0100 00000001 11000011 0100 00000001 10101001 0000").unwrap();
        assert_eq!(text, "é");
    }

    #[test]
    fn bytes_that_are_not_utf8_are_latin_1() {
        assert_eq!(read("0100 00000001 11101001 0000").unwrap().1, "é");
        // Told to be Latin-1, a valid UTF-8 pair is still two letters.
        assert_eq!(read("0111 00000011 0100 00000010 11000011 10101001 0000").unwrap().1, "Ã©");
        // Told to be Cyrillic: say so instead of guessing.
        let (bytes, text, notes) = read("0111 00000111 0100 00000001 11101001 0000").unwrap();
        assert_eq!((bytes, text.as_str()), (vec![0xE9], "\u{FFFD}"));
        assert!(notes[0].contains("character set 7"));
    }

    #[test]
    fn kana_and_unknown_kanji() {
        // Katakana TE (8365), hiragana A (82A0), and the kanji 点 (935F, example from the standard).
        let (bytes, text, notes) = read("1000 00000011 0000110100101 0000100100000 0110110011111 0000").unwrap();
        assert_eq!(bytes, [0x83, 0x65, 0x82, 0xA0, 0x93, 0x5F]);
        assert_eq!(text, "テあ\u{FFFD}");
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn gs1_percent_signs() {
        // "A%" then "%%": in GS1, separator and percent sign only within one segment.
        let pair = |a: usize, b: usize| format!("{:011b}", a * 45 + b);
        let body = format!("0010 000000100 {} {} 0000", pair(10, 38), pair(11, 38));
        assert_eq!(read(&format!("0101 {body}")).unwrap().1, "A\x1dB\x1d");
        assert_eq!(read(&body).unwrap().1, "A%B%");
        let body = format!("0101 0010 000000100 {} {} 0000", pair(10, 38), pair(38, 11));
        assert_eq!(read(&body).unwrap().1, "A%B");
    }

    #[test]
    fn part_of_a_series_is_noted() {
        let (_, text, notes) = read("0011 0001 0010 00000000 0001 0000000001 0111 0000").unwrap();
        assert_eq!((text.as_str(), notes[0].as_str()), ("7", "part 2 of 3 of a longer text"));
    }

    #[test]
    fn nonsense_is_refused() {
        assert_eq!(read("0001 0000000011 1111111111 0000"), None); // 1023 in three digits
        assert_eq!(read("0010 000000010 11111111111 0000"), None);
        assert_eq!(read("0100 11111111 00000000"), None); // longer than the code
        assert_eq!(read("1111 0000"), None);
    }

    #[test]
    fn a_code_filled_to_the_brim_needs_no_end_mark() {
        assert_eq!(read("0100 00000001 01000001 000").unwrap().1, "A");
        assert_eq!(read("0100 00000001 01000001").unwrap().1, "A");
    }

    #[test]
    fn data_squares_match_the_capacity() {
        for version in 1..=40 {
            let l = layout(version, Level::H);
            let bytes = l.data.iter().sum::<usize>() + l.checks * l.data.len();
            let squares = data_path(version).len();
            assert!(squares >= bytes * 8 && squares < bytes * 8 + 8, "version {version}");
        }
    }
}
