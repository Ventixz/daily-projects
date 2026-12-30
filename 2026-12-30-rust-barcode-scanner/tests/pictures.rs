//! Whole pictures. Those in tests/pictures come from tools/fixtures.py; the rest are drawn here.

use barcode::geometry::{pt, Point};
use barcode::image::Gray;
use barcode::qr::Level;
use barcode::scan::{scan, Code};
use barcode::{encode, png};

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/pictures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn see(name: &str) -> Vec<Code> {
    scan(&Gray::read(&bytes(name)).unwrap())
}

#[test]
fn reads_each_picture() {
    for (name, kind, text) in [
        ("qr-tilted.png", "QR", "https://example.com/tilted"),
        ("qr-blurred.png", "QR", "A blurred picture"),
        ("qr-blurred-more.png", "QR", &"0123456789abcdef".repeat(6)),
        ("qr-steep.png", "QR", &"steep ".repeat(20)),
        ("qr-nudge.png", "QR", &"needs a nudge ".repeat(6)),
        ("qr-small.png", "QR", "two pixels per square"),
        ("qr-shadow.png", "QR", "half in the dark"),
        ("qr-mirror.png", "QR", "through the window"),
        ("qr-light-on-dark.png", "QR", "night mode"),
        ("qr-version-20.png", "QR", &"version twenty ".repeat(20)),
        ("qr-stained.png", "QR", "coffee stain"),
        ("ean13.jpg", "EAN-13", "4006381333931"),
        ("ean13-upside-down.png", "EAN-13", "9780306406157"),
        ("ean13-thin.png", "EAN-13", "4006381333931"),
        ("upca.png", "UPC-A", "036000291452"),
        ("ean8.png", "EAN-8", "73513537"),
        ("code128.png", "Code 128", "Parcel 0042-1234567890"),
    ] {
        let codes = see(name);
        let seen: Vec<_> = codes.iter().map(|c| (c.kind, c.text.as_str())).collect();
        assert_eq!(seen, [(kind, text)], "{name}");
    }
}

#[test]
fn says_what_is_special() {
    assert_eq!(see("qr-mirror.png")[0].notes, ["seen in a mirror"]);
    assert_eq!(see("qr-light-on-dark.png")[0].notes, ["light on dark"]);
    assert!(see("qr-tilted.png")[0].notes.is_empty());
    let kanji = &see("qr-kanji.png")[0];
    assert_eq!(kanji.bytes, [0x93, 0x5F, 0xE4, 0xAA]); // Shift JIS
    assert!(kanji.notes[0].contains("--raw"));
    assert!(!see("qr-stained.png")[0].detail.contains("repaired 0 "));
}

#[test]
fn finds_all_codes_in_a_picture_and_keeps_twins_apart() {
    let mut seen: Vec<_> = see("several.png").into_iter().map(|c| (c.kind, c.text)).collect();
    seen.sort();
    let twin = ("EAN-13", "4006381333931".to_string());
    assert_eq!(seen, [twin.clone(), twin, ("QR", "https://example.com/shelf".to_string())]);
}

fn drawn(text: &str, scale: usize) -> Gray {
    let grid = encode::make(text.as_bytes(), Level::M).unwrap();
    let (width, rgb) = encode::draw(&grid, scale);
    Gray::read(&png::write(width, width, &rgb)).unwrap()
}

fn close(a: Point, b: Point, limit: f64) {
    assert!(a.minus(b).length() < limit, "{a:?} is not {b:?}");
}

#[test]
fn corners_are_where_the_code_is() {
    let codes = scan(&drawn("corners", 6));
    // 21 squares and a margin of 4.
    let (near, far) = (24.0, 24.0 + 21.0 * 6.0);
    for (seen, want) in codes[0].corners.into_iter().zip([pt(near, near), pt(far, near), pt(far, far), pt(near, far)]) {
        close(seen, want, 1.0);
    }
}

#[test]
fn a_photo_is_shrunk_for_large_codes_but_not_for_small_ones() {
    let (large, small) = (drawn("large", 40), drawn("small", 2));
    let mut photo = Gray::new(3000, 2000, 200);
    let mut rng = Random(3);
    // Strong noise on the large code. Averaging nine pixels calms it.
    for (code, left, top, noise) in [(&large, 100, 100, 210), (&small, 2500, 1500, 1)] {
        for y in 0..code.height {
            for x in 0..code.width {
                let light = code.at(x, y) as i32 / 2 + 64 + rng.below(noise) as i32 - noise as i32 / 2;
                photo.pixels[(top + y) * 3000 + left + x] = light.clamp(0, 255) as u8;
            }
        }
    }
    let codes = scan(&photo);
    assert_eq!(codes.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["large", "small"]);
    close(codes[0].corners[0], pt(260.0, 260.0), 6.0);
    close(codes[1].corners[0], pt(2508.0, 1508.0), 1.0);
}

#[test]
fn a_code_cut_out_without_any_margin_is_read() {
    // "AB" in Code 128: start B, 33, 34, check value, end.
    let check = (104 + 33 + 2 * 34) % 103;
    let widths: Vec<u8> = [104, 33, 34, check, 106].iter().flat_map(|&v| barcode::linear::CODE128[v]).copied().collect();
    let mut row = vec![];
    for (i, w) in widths.into_iter().enumerate() {
        row.extend(vec![if i % 2 == 0 { 0u8 } else { 255 }; (w - b'0') as usize * 3]);
    }
    let picture = Gray { width: row.len(), height: 30, pixels: row.repeat(30) };
    let codes = scan(&picture);
    assert_eq!(codes.len(), 1);
    assert_eq!(codes[0].text, "AB");
}

#[test]
fn one_or_two_lines_are_not_enough() {
    let picture = Gray::read(&bytes("ean13-thin.png")).unwrap();
    let row = picture.height / 2 * picture.width;
    let strip = |height: usize| Gray {
        width: picture.width,
        height,
        pixels: picture.pixels[row..row + height * picture.width].to_vec(),
    };
    assert_eq!(scan(&strip(8)).len(), 1);
    assert_eq!(scan(&strip(2)).len(), 0);
}

#[test]
fn sees_nothing_where_there_is_nothing() {
    let mut rng = Random(5);
    assert!(scan(&Gray::new(300, 200, 255)).is_empty());
    assert!(scan(&Gray::new(1, 1, 0)).is_empty());
    assert!(scan(&Gray::new(5000, 1, 9)).is_empty());
    let noise = Gray { width: 500, height: 400, pixels: (0..200_000).map(|_| rng.below(256) as u8).collect() };
    assert!(scan(&noise).is_empty());
}

/// Tiles, fences and text look like barcodes. These stripes have the right number and the right widths.
#[test]
fn random_stripes_are_rarely_a_barcode() {
    let mut rng = Random(77);
    let mut fooled = 0;
    for i in 0..3000 {
        let count = [59, 43, 43 + 6 * (i % 4)][i % 3];
        let mut row = vec![255u8; 40];
        for n in 0..count {
            row.extend(vec![if n % 2 == 0 { 0 } else { 255 }; (1 + rng.below(4)) * 3]);
        }
        row.extend([255; 40]);
        let picture = Gray { width: row.len(), height: 12, pixels: row.repeat(12) };
        fooled += scan(&picture).len();
    }
    assert!(fooled <= 1, "{fooled} of 3000");
}

#[test]
fn every_kind_of_png_and_jpeg() {
    let mut count = 0;
    for entry in std::fs::read_dir(format!("{}/tests/formats", env!("CARGO_MANIFEST_DIR"))).unwrap() {
        let path = entry.unwrap().path();
        let name = path.display().to_string();
        if name.ends_with(".pgm") {
            continue;
        }
        count += 1;
        let seen = Gray::read(&std::fs::read(&path).unwrap());
        if name.ends_with("progressive.jpg") {
            assert!(seen.unwrap_err().contains("progressive"));
            continue;
        }
        let (seen, want) = (seen.unwrap(), Gray::read(&std::fs::read(name.clone() + ".pgm").unwrap()).unwrap());
        assert_eq!((seen.width, seen.height), (want.width, want.height));
        // JPEG leaves the last bit of rounding open.
        let allowed = if name.ends_with("jpg") { 1 } else { 0 };
        let off = seen.pixels.iter().zip(&want.pixels).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off <= allowed, "{name}: off by {off}");
    }
    assert_eq!(count, 22);
}

/// Damaged files must give an error or some picture, but never a crash or an endless wait.
#[test]
fn damaged_files_are_survived() {
    let mut rng = Random(11);
    for name in ["ean13.jpg", "qr-small.png"] {
        let good = bytes(name);
        for cut in (0..good.len()).step_by(97) {
            assert!(Gray::read(&good[..cut]).is_err(), "{name} cut at {cut}");
        }
        for _ in 0..1500 {
            let mut bad = good.clone();
            for _ in 0..1 + rng.below(4) {
                // Half of the damage goes into the headers.
                let at = if rng.below(2) == 0 { rng.below(700.min(bad.len())) } else { rng.below(bad.len()) };
                bad[at] = rng.below(256) as u8;
            }
            if let Ok(g) = Gray::read(&bad) {
                assert!(bad == good || name.ends_with("jpg"), "PNG checksums cover every byte");
                assert_eq!(g.pixels.len(), g.width * g.height);
            }
        }
    }
}
