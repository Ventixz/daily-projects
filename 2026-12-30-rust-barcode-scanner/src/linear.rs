//! Reads striped barcodes: EAN-13, UPC-A, EAN-8 and Code 128.
//!
//! One straight line across all the stripes is enough. So: draw many lines over the picture, in four
//! directions, and measure the widths of the stripes along each.

use crate::geometry::{pt, Point};
use crate::view::View;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ean13,
    UpcA,
    Ean8,
    Code128,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub kind: Kind,
    pub text: String,
    /// The first and the last line that read this code, each from its first to its last stripe.
    pub corners: [Point; 4],
    pub lines: usize,
}

/// Widths of the four stripes of a digit, seven units in all.
const DIGITS: [[u8; 4]; 10] = [
    [3, 2, 1, 1],
    [2, 2, 2, 1],
    [2, 1, 2, 2],
    [1, 4, 1, 1],
    [1, 1, 3, 2],
    [1, 2, 3, 1],
    [1, 1, 1, 4],
    [1, 3, 1, 2],
    [1, 2, 1, 3],
    [3, 1, 1, 2],
];

/// The first of the 13 digits has no stripes. It is told by which of the next six are written backwards.
const FIRST: [&[u8; 6]; 10] =
    [b"000000", b"001011", b"001101", b"001110", b"010011", b"011001", b"011100", b"010101", b"010110", b"011010"];

pub const CODE128: [&[u8]; 107] = [
    b"212222", b"222122", b"222221", b"121223", b"121322", b"131222", b"122213", b"122312", b"132212", b"221213",
    b"221312", b"231212", b"112232", b"122132", b"122231", b"113222", b"123122", b"123221", b"223211", b"221132",
    b"221231", b"213212", b"223112", b"312131", b"311222", b"321122", b"321221", b"312212", b"322112", b"322211",
    b"212123", b"212321", b"232121", b"111323", b"131123", b"131321", b"112313", b"132113", b"132311", b"211313",
    b"231113", b"231311", b"112133", b"112331", b"132131", b"113123", b"113321", b"133121", b"313121", b"211331",
    b"231131", b"213113", b"213311", b"213131", b"311123", b"311321", b"331121", b"312113", b"312311", b"332111",
    b"314111", b"221411", b"431111", b"111224", b"111422", b"121124", b"121421", b"141122", b"141221", b"112214",
    b"112412", b"122114", b"122411", b"142112", b"142211", b"241211", b"221114", b"413111", b"241112", b"134111",
    b"111242", b"121142", b"121241", b"114212", b"124112", b"124211", b"411212", b"421112", b"421211", b"212141",
    b"214121", b"412121", b"111143", b"111341", b"131141", b"114113", b"114311", b"411113", b"411311", b"113141",
    b"114131", b"311141", b"411131", b"211412", b"211214", b"211232", b"2331112",
];

/// How badly measured widths fit a pattern, as the total error in units.
fn misfit(widths: &[f64], pattern: impl Iterator<Item = u8>, units: f64) -> f64 {
    let scale = units / widths.iter().sum::<f64>();
    widths.iter().zip(pattern).map(|(w, p)| (w * scale - p as f64).abs()).sum()
}

/// Dark and light in turn, starting with dark. `quiet` is the blank space before the first stripe.
struct Stripes<'a> {
    widths: &'a [f64],
    quiet: f64,
}

/// Returns the digits and the number of stripes used.
fn read_ean(s: &Stripes) -> Option<(Kind, String, usize)> {
    'length: for (count, half) in [(59, 6), (43, 4)] {
        let Some(w) = s.widths.get(..count) else { continue };
        // Seen at an angle, the stripes grow from one end to the other. So nothing is compared with the
        // whole code, only with its neighbours: guards and quiet space with the digit next to them.
        let middle = 3 + half * 4;
        let unit = |from: usize| w[from..from + 4].iter().sum::<f64>() / 7.0;
        let (first, last) = (unit(3), unit(count - 7));
        let after = s.widths.get(count).copied().unwrap_or(f64::MAX);
        if s.quiet < 5.0 * first || after < 5.0 * last {
            continue;
        }
        let center = (unit(middle - 4) + unit(middle + 5)) / 2.0;
        let guard = |part: &[f64], unit: f64| part.iter().all(|g| (0.3..2.0).contains(&(g / unit)));
        if !guard(&w[..3], first) || !guard(&w[middle..middle + 5], center) || !guard(&w[count - 3..], last) {
            continue;
        }
        let mut before = first;
        let mut digits: Vec<u8> = vec![];
        let mut backwards = vec![];
        for i in 0..half * 2 {
            let from = 3 + i * 4 + if i < half { 0 } else { 5 };
            let part = &w[from..from + 4];
            let size = unit(from);
            if !(0.7..1.4).contains(&(size / before)) {
                continue 'length;
            }
            before = size;
            let mut best = (1.5, 0, false);
            for (digit, pattern) in DIGITS.iter().enumerate() {
                let fit = misfit(part, pattern.iter().copied(), 7.0);
                if fit < best.0 {
                    best = (fit, digit as u8, false);
                }
                let fit = misfit(part, pattern.iter().rev().copied(), 7.0);
                if fit < best.0 {
                    best = (fit, digit as u8, true);
                }
            }
            if best.0 == 1.5 {
                continue 'length;
            }
            digits.push(best.1);
            backwards.push(best.2 as u8 + b'0');
        }
        if backwards[half..].contains(&b'1') {
            continue;
        }
        if count == 59 {
            let Some(first) = FIRST.iter().position(|f| f[..] == backwards[..6]) else { continue };
            digits.insert(0, first as u8);
        } else if backwards[..half].contains(&b'1') {
            continue;
        }
        // From the right, every second digit counts three times. The sum must end in 0.
        let sum: u32 = digits.iter().rev().enumerate().map(|(i, &d)| d as u32 * if i % 2 == 1 { 3 } else { 1 }).sum();
        if sum % 10 != 0 {
            continue;
        }
        let text: String = digits.iter().map(|d| (d + b'0') as char).collect();
        return Some(match (count, digits[0]) {
            (43, _) => (Kind::Ean8, text, count),
            (_, 0) => (Kind::UpcA, text[1..].to_string(), count), // the same stripes, printed with 12 digits
            _ => (Kind::Ean13, text, count),
        });
    }
    None
}

fn read_code128(s: &Stripes) -> Option<(Kind, String, usize)> {
    let mut values: Vec<usize> = vec![];
    let mut unit = 0.0;
    let mut at = 0;
    loop {
        let six = s.widths.get(at..at + 6)?;
        let width = six.iter().sum::<f64>() / 11.0;
        if values.is_empty() {
            if s.quiet < 5.0 * width {
                return None;
            }
        } else if !(0.7..1.4).contains(&(width / unit)) {
            return None;
        }
        unit = width; // may drift slowly, as it does when seen at an angle
        let best = (0..107)
            .map(|i| (misfit(six, CODE128[i].iter().map(|b| b - b'0'), 11.0), i))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        if best.0 > 2.0 || (values.is_empty() && !(103..=105).contains(&best.1)) {
            return None;
        }
        at += 6;
        if best.1 == 106 {
            break;
        }
        values.push(best.1);
    }
    // The end mark has a seventh stripe, then blank space.
    let last = s.widths.get(at)? / unit;
    let after = s.widths.get(at + 1).copied().unwrap_or(f64::MAX);
    if !(1.0..3.2).contains(&last) || after < 5.0 * unit {
        return None;
    }
    let check = values.pop()?;
    if values.len() < 2 || (values[0] + values.iter().enumerate().map(|(i, v)| i * v).sum::<usize>()) % 103 != check {
        return None;
    }
    Some((Kind::Code128, code128_text(&values)?, at + 1))
}

/// `values`: the start mark and the content, without the check value.
pub fn code128_text(values: &[usize]) -> Option<String> {
    let mut out = String::new();
    let mut set = match values.first()? {
        103 => 'A',
        104 => 'B',
        105 => 'C',
        _ => return None,
    };
    let mut once = None; // a "shift" changes the set for one letter
    let (mut high, mut high_once) = (false, false); // FNC4: letters above 127
    for (i, &v) in values.iter().enumerate().skip(1) {
        let now = once.take().unwrap_or(set);
        match (now, v) {
            ('C', 0..=99) => out.push_str(&format!("{v:02}")),
            (_, 102) if i == 1 => {} // marks a GS1 code
            (_, 102) => out.push('\x1d'),
            ('A' | 'B', 0..=95) => {
                let byte = if now == 'A' && v >= 64 { v - 64 } else { v + 32 } as u8;
                let byte = if high != high_once { byte | 128 } else { byte };
                high_once = false;
                out.push(byte as char);
            }
            ('A' | 'B', 96 | 97) => {} // FNC3 and FNC2 are for the scanner, not for the text
            ('A', 98) => once = Some('B'),
            ('B', 98) => once = Some('A'),
            ('A' | 'B', 99) => set = 'C',
            ('A', 101) | ('B', 100) => {
                if high_once {
                    high = !high;
                }
                high_once = !high_once;
            }
            ('A' | 'C', 100) => set = 'B',
            ('B' | 'C', 101) => set = 'A',
            _ => return None,
        }
    }
    Some(out)
}

pub fn find(view: &View) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    let (w, h) = (view.gray.width as f64, view.gray.height as f64);
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let step = (w.max(h) / 400.0).max(1.0);
    for along in [pt(1.0, 0.0), pt(0.0, 1.0), pt(half, half), pt(half, -half)] {
        let aside = pt(-along.y, along.x);
        // How far the picture reaches along both directions, seen from its middle.
        let long = (w * along.x.abs() + h * along.y.abs()) / 2.0;
        let wide = (w * aside.x.abs() + h * aside.y.abs()) / 2.0;
        let mut at = -wide + step / 2.0;
        while at < wide {
            let start = pt(w / 2.0, h / 2.0).plus(aside, at).plus(along, -long);
            for (kind, text, from, to) in read_line(view, start, along, long * 2.0) {
                add(&mut out, kind, text, from, to);
            }
            at += step;
        }
    }
    // A single line may be fooled. Nothing has been seen to fool several in the same way.
    out.retain(|f| f.lines >= 3);
    out
}

fn add(out: &mut Vec<Found>, kind: Kind, text: String, from: Point, to: Point) {
    let middle = from.plus(to, 1.0);
    let size = to.minus(from).length();
    let same = |f: &&mut Found| {
        let m = f.corners[2].plus(f.corners[3], 1.0);
        f.kind == kind && f.text == text && m.minus(middle).length() / 2.0 < size / 2.0
    };
    if let Some(f) = out.iter_mut().find(same) {
        f.lines += 1;
        // Lines in another direction confirm the code but don't outline it.
        let d = f.corners[1].minus(f.corners[0]);
        if d.cross(to.minus(from)).abs() < 0.1 * d.length() * size {
            (f.corners[2], f.corners[3]) = (to, from);
        }
    } else {
        out.push(Found { kind, text, corners: [from, to, to, from], lines: 1 });
    }
}

fn read_line(view: &View, start: Point, along: Point, length: f64) -> Vec<(Kind, String, Point, Point)> {
    // Where does the colour change? Placed between the pixels, which matters when stripes are thin.
    let mut edges: Vec<f64> = vec![];
    let mut before = -1.0; // outside the picture is light
    // One step further than the picture, so that a stripe touching its edge ends there.
    for i in 0..=length.ceil() as usize {
        let t = i as f64 + 0.5;
        let value = view.darkness(start.plus(along, t)).unwrap_or(-1.0);
        if (value > 0.0) != (before > 0.0) {
            edges.push(t - 1.0 + before / (before - value));
        }
        before = value;
    }
    let widths: Vec<f64> = edges.windows(2).map(|e| e[1] - e[0]).collect();
    let mirrored: Vec<f64> = widths.iter().rev().copied().collect();
    let mut out = vec![];
    // The line may cross the code from its end. Both guards of an EAN look alike, but not its digits.
    for (widths, reversed) in [(&widths, false), (&mirrored, true)] {
        // With an odd number of widths both ends are dark, and so every even position is, either way.
        let first = if reversed && widths.len() % 2 == 0 { 1 } else { 0 };
        for i in (first..widths.len()).step_by(2) {
            let quiet = if i == 0 { f64::MAX } else { widths[i - 1] };
            // Cheap test first: this loop runs for every stripe in the picture.
            if widths.len() < i + 20 || quiet < widths[i] {
                continue;
            }
            let stripes = Stripes { widths: &widths[i..], quiet };
            if let Some((kind, text, n)) = read_ean(&stripes).or_else(|| read_code128(&stripes)) {
                let (a, b) = if reversed {
                    (edges[edges.len() - 1 - i], edges[edges.len() - 1 - i - n])
                } else {
                    (edges[i], edges[i + n])
                };
                out.push((kind, text, start.plus(along, a), start.plus(along, b)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_128_pattern_is_eleven_units_and_unlike_the_others() {
        for (i, p) in CODE128.iter().enumerate() {
            assert_eq!(p.iter().map(|b| (b - b'0') as usize).sum::<usize>(), if i == 106 { 13 } else { 11 });
            assert!(!CODE128[..i].contains(p));
        }
    }

    #[test]
    fn a_wrong_check_digit_is_refused() {
        let ean8 = |digits: [usize; 8], quiet: f64| {
            let mut widths = vec![1.0; 3];
            for (i, d) in digits.into_iter().enumerate() {
                if i == 4 {
                    widths.extend([1.0; 5]);
                }
                widths.extend(DIGITS[d].map(|w| w as f64));
            }
            widths.extend([1.0; 3]);
            read_ean(&Stripes { widths: &widths, quiet }).map(|r| r.1)
        };
        assert_eq!(ean8([7, 3, 5, 1, 3, 5, 3, 7], 4.0), None, "too close to its neighbour");
        assert_eq!(ean8([7, 3, 5, 1, 3, 5, 3, 7], 9.0).unwrap(), "73513537");
        for last in [0, 1, 2, 3, 4, 5, 6, 8, 9] {
            assert_eq!(ean8([7, 3, 5, 1, 3, 5, 3, last], 9.0), None);
        }
    }

    #[test]
    fn ean_digits_must_be_written_the_right_way_round() {
        // 73513537 with its last digit backwards, as no printer would.
        let mut widths = vec![1.0; 3];
        for (i, d) in [7, 3, 5, 1, 3, 5, 3, 7].into_iter().enumerate() {
            let mut digit = DIGITS[d].map(|w| w as f64);
            if i == 7 {
                digit.reverse();
            }
            widths.extend(if i == 4 { vec![1.0; 5] } else { vec![] });
            widths.extend(digit);
        }
        widths.extend([1.0; 3]);
        assert!(read_ean(&Stripes { widths: &widths, quiet: 9.0 }).is_none());
    }

    #[test]
    fn a_wrong_check_value_in_code_128_is_refused() {
        let read = |check: usize| {
            let widths: Vec<f64> =
                [104, 33, 34, check, 106].iter().flat_map(|&v| CODE128[v]).map(|b| (b - b'0') as f64).collect();
            read_code128(&Stripes { widths: &widths, quiet: 9.0 }).map(|r| r.1)
        };
        assert_eq!(read((104 + 33 + 2 * 34) % 103).unwrap(), "AB");
        assert_eq!(read(5), None);
    }

    #[test]
    fn code_128_sets_and_shifts() {
        // Start B, "a", shift, NUL in set A, "b", to C, 05, to A, 0x1F.
        assert_eq!(code128_text(&[104, 65, 98, 64, 66, 99, 5, 101, 95]).unwrap(), "a\0b05\x1f");
        // FNC1 first marks GS1; later it is a separator.
        assert_eq!(code128_text(&[105, 102, 12, 102, 34]).unwrap(), "12\x1d34");
        // FNC4 once: one letter. FNC4 twice: until the next two; a single one then makes an exception.
        assert_eq!(code128_text(&[104, 100, 73, 73]).unwrap(), "éi");
        assert_eq!(code128_text(&[104, 100, 100, 73, 73, 100, 73, 73, 100, 100, 73]).unwrap(), "ééiéi");
        assert_eq!(code128_text(&[105, 103]), None);
    }
}
