//! QR codes as grids of squares, without pictures.

use barcode::encode;
use barcode::qr::{self, Grid, Level, LEVELS};

pub fn text(mode: &str, length: usize) -> Vec<u8> {
    let letters: &[u8] = match mode {
        "numeric" => b"0123456789",
        "alphanumeric" => qr::ALPHANUMERIC,
        _ => b"abcdefghijklmnopqrstuvwxyz",
    };
    (0..length).map(|i| letters[(i * 7 + i / 5) % letters.len()]).collect()
}

fn hash(grid: &Grid) -> u64 {
    grid.cells.iter().fold(0xCBF29CE484222325, |acc, &c| (acc ^ c as u64).wrapping_mul(0x100000001B3))
}

/// Every version at every level, square for square as the qrcode library draws them, and read back.
#[test]
fn all_160_kinds_match_an_independent_generator() {
    let mut count = 0;
    for line in include_str!("codes.txt").lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let (version, mask, length): (usize, usize, usize) =
            (f[0].parse().unwrap(), f[2].parse().unwrap(), f[4].parse().unwrap());
        let level = LEVELS["LMQH".find(f[1]).unwrap()];
        let text = text(f[3], length);
        let grid = encode::make_version(&text, level, version, Some(mask)).unwrap();
        assert_eq!(format!("{:016x}", hash(&grid)), f[5], "{line}");
        let m = qr::decode(&grid).unwrap();
        assert_eq!((m.version, m.level, m.mask, m.repaired), (version, level, mask, 0));
        assert_eq!(m.bytes, text);
        count += 1;
    }
    assert_eq!(count, 160);
}

#[test]
fn picks_the_smallest_version_that_fits() {
    // The limits printed in the standard.
    for (length, level, version) in [(41, Level::L, 1), (42, Level::L, 2), (17, Level::H, 1), (18, Level::H, 2)] {
        assert_eq!(encode::make(&text("numeric", length), level).unwrap().size, qr::size_of(version));
    }
    assert_eq!(encode::make(&text("numeric", 7089), Level::L).unwrap().size, 177);
    assert!(encode::make(&text("numeric", 7090), Level::L).is_none());
    assert_eq!(encode::make(&text("byte", 2953), Level::L).unwrap().size, 177);
    assert!(encode::make(&text("byte", 2954), Level::L).is_none());
    assert_eq!(qr::decode(&encode::make(b"", Level::M).unwrap()).unwrap().text, "");
}

#[test]
fn survives_exactly_as_much_damage_as_promised() {
    // Version 5-Q: 4 blocks with 18 check bytes each, so 9 wrong bytes per block.
    let grid = encode::make_version(&text("byte", 50), Level::Q, 5, None).unwrap();
    let path = qr::data_path(5);
    // Neighbouring bytes belong to different blocks: 36 in a row are 9 for each.
    for (bytes, readable) in [(36, true), (37, false)] {
        let mut hurt = grid.clone();
        for &(x, y) in &path[80 * 8..(80 + bytes) * 8] {
            hurt.set(x, y, !grid.get(x, y));
        }
        let m = qr::decode(&hurt);
        assert_eq!(m.as_ref().map(|m| m.repaired), readable.then_some(36));
        assert!(m.is_none_or(|m| m.bytes == text("byte", 50) && m.repairable == 36));
    }
}

#[test]
fn either_copy_of_the_format_is_enough() {
    let grid = encode::make(b"HELLO", Level::Q).unwrap();
    for copy in 0..2 {
        let mut hurt = grid.clone();
        for i in 0..15 {
            let (x, y) = qr::format_squares(grid.size, i)[copy];
            hurt.set(x, y, false);
        }
        // And three wrong squares in the other copy.
        for i in [0, 6, 13] {
            let (x, y) = qr::format_squares(grid.size, i)[1 - copy];
            hurt.set(x, y, !grid.get(x, y));
        }
        assert_eq!(qr::decode(&hurt).unwrap().text, "HELLO");
    }
}

#[test]
fn random_squares_are_never_a_message() {
    let mut rng = 99u64;
    for i in 0..20_000 {
        let mut grid = Grid::new(qr::size_of(1 + i % 3));
        for c in &mut grid.cells {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            *c = rng >> 40 & 1 == 1;
        }
        assert_eq!(qr::decode(&grid), None);
    }
}
