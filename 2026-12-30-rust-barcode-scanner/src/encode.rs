//! Makes QR codes.

use crate::qr::*;
use crate::reed_solomon;

struct BitWriter(Vec<bool>);

impl BitWriter {
    fn put(&mut self, value: u32, n: usize) {
        self.0.extend((0..n).rev().map(|i| value >> i & 1 == 1));
    }
}

/// The tightest of the three ways to store the whole text.
fn mode_for(text: &[u8]) -> u32 {
    if text.iter().all(u8::is_ascii_digit) {
        1
    } else if text.iter().all(|b| ALPHANUMERIC.contains(b)) {
        2
    } else {
        4
    }
}

fn data_bits(text: &[u8], version: usize) -> Option<Vec<bool>> {
    let mode = mode_for(text);
    let mut out = BitWriter(vec![]);
    out.put(mode, 4);
    let len = length_bits(mode, version);
    if text.len() >> len != 0 {
        return None;
    }
    out.put(text.len() as u32, len);
    match mode {
        1 => {
            for c in text.chunks(3) {
                out.put(c.iter().fold(0, |acc, d| acc * 10 + (d - b'0') as u32), [0, 4, 7, 10][c.len()]);
            }
        }
        2 => {
            for c in text.chunks(2) {
                let value = c.iter().fold(0, |acc, b| acc * 45 + ALPHANUMERIC.iter().position(|a| a == b).unwrap());
                out.put(value as u32, if c.len() == 2 { 11 } else { 6 });
            }
        }
        _ => text.iter().for_each(|&b| out.put(b as u32, 8)),
    }
    Some(out.0)
}

/// The smallest code that holds `text`. None if it is too long for any.
pub fn make(text: &[u8], level: Level) -> Option<Grid> {
    (1..=40).find_map(|version| make_version(text, level, version, None))
}

/// `mask`: None picks the one that is easiest to scan.
pub fn make_version(text: &[u8], level: Level, version: usize, mask: Option<usize>) -> Option<Grid> {
    let layout = layout(version, level);
    let room = layout.data.iter().sum::<usize>() * 8;
    let mut bits = data_bits(text, version)?;
    if bits.len() > room {
        return None;
    }
    bits.resize((bits.len() + 4).min(room), false);
    bits.resize(bits.len().next_multiple_of(8), false);
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |acc, &b| acc << 1 | b as u8)).collect();
    let padding = room / 8 - data.len();
    data.extend([0xEC, 0x11].iter().cycle().take(padding));

    let mut blocks = vec![];
    let mut rest = &data[..];
    for &len in &layout.data {
        let (block, tail) = rest.split_at(len);
        blocks.push([block, &reed_solomon::checks(block, layout.checks)].concat());
        rest = tail;
    }
    let mut grid = Grid::new(size_of(version));
    for (x, y, dark) in known_squares(version) {
        grid.set(x, y, dark);
    }
    if version >= 7 {
        let bits = version_bits(version);
        for i in 0..18 {
            let (a, b) = (grid.size - 11 + i % 3, i / 3);
            grid.set(a, b, bits >> i & 1 == 1);
            grid.set(b, a, bits >> i & 1 == 1);
        }
    }
    let path = data_path(version);
    let order = interleaving(&layout);
    let finish = |mask: usize| {
        let mut grid = grid.clone();
        for (i, &(x, y)) in path.iter().enumerate() {
            let bit = order.get(i / 8).is_some_and(|&(b, k)| blocks[b][k] >> (7 - i % 8) & 1 == 1);
            grid.set(x, y, bit ^ mask_flips(mask, x, y));
        }
        let bits = format_bits(level, mask);
        for i in 0..15 {
            for (x, y) in format_squares(grid.size, i) {
                grid.set(x, y, bits >> i & 1 == 1);
            }
        }
        grid.set(8, grid.size - 8, true);
        grid
    };
    Some(match mask {
        Some(mask) => finish(mask),
        None => (0..8).map(finish).min_by_key(penalty).unwrap(),
    })
}

/// The standard's measure of how confusing a code is for a scanner. Low is good.
fn penalty(grid: &Grid) -> usize {
    let size = grid.size;
    let mut total = 0;
    for across in [true, false] {
        for a in 0..size {
            let line: Vec<bool> = (0..size).map(|b| if across { grid.get(b, a) } else { grid.get(a, b) }).collect();
            // Long runs of one colour.
            for run in line.chunk_by(|a, b| a == b) {
                if run.len() >= 5 {
                    total += run.len() - 2;
                }
            }
            // Anything that looks like a finder pattern with white beside it.
            for w in line.windows(11) {
                let look = w.iter().fold(0, |acc, &d| acc << 1 | d as u32);
                if look == 0b10111010000 || look == 0b00001011101 {
                    total += 40;
                }
            }
        }
    }
    for y in 1..size {
        for x in 1..size {
            let c = grid.get(x, y);
            if c == grid.get(x - 1, y) && c == grid.get(x, y - 1) && c == grid.get(x - 1, y - 1) {
                total += 3;
            }
        }
    }
    let dark = grid.cells.iter().filter(|&&c| c).count();
    let percent = dark * 100 / grid.cells.len();
    total + percent.abs_diff(50) / 5 * 10
}

/// Draws the code with the white margin it needs, as RGB.
pub fn draw(grid: &Grid, scale: usize) -> (usize, Vec<u8>) {
    let width = (grid.size + 8) * scale;
    let mut rgb = vec![255u8; width * width * 3];
    for y in 0..grid.size * scale {
        for x in 0..grid.size * scale {
            if grid.get(x / scale, y / scale) {
                let at = ((y + 4 * scale) * width + x + 4 * scale) * 3;
                rgb[at..at + 3].fill(0);
            }
        }
    }
    (width, rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_confusing_mask_wins() {
        // Blank: 42 lines of 21, 400 blocks of four, and no dark at all.
        assert_eq!(penalty(&Grid::new(21)), 42 * 19 + 400 * 3 + 100);
        let mut board = Grid::new(21);
        board.cells.iter_mut().enumerate().for_each(|(i, c)| *c = i % 2 == 0);
        assert_eq!(penalty(&board), 0);

        let choices: Vec<Grid> = (0..8).map(|m| make_version(b"mask", Level::M, 1, Some(m)).unwrap()).collect();
        let chosen = make(b"mask", Level::M).unwrap();
        assert!(choices.contains(&chosen));
        assert!(choices.iter().all(|c| penalty(c) >= penalty(&chosen)));
        assert!(choices.iter().any(|c| penalty(c) > penalty(&chosen)));
    }
}
