//! Finds QR codes in a picture and reads their squares.
//!
//! 1. Find the big square eyes. Any straight line through the middle of one crosses dark, light, dark,
//!    light, dark in the proportion 1:1:3:1:1, however the code is turned.
//! 2. Pick three eyes that could belong together, and work out the size of the code between them.
//! 3. Fit a perspective grid to the corners of the eyes, then nudge it until the squares whose colour is
//!    known in advance look right.

use crate::geometry::{pt, Perspective, Point};
use crate::qr::{self, Grid, Message};
use crate::view::View;

/// One finder pattern: its middle and the outer corners of its ring.
#[derive(Clone, Debug)]
pub struct Eye {
    pub middle: Point,
    pub corners: [Point; 4],
    /// Width of one square of the code, in pixels.
    pub module: f64,
}

/// Touching dark pixels, numbered from 1. Light pixels are 0.
struct Blobs {
    label: Vec<u32>,
    area: Vec<u32>,
    /// left, top, right, bottom (inclusive)
    bounds: Vec<[u32; 4]>,
    sum: Vec<(u64, u64)>,
}

fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

fn blobs(view: &View) -> Blobs {
    let (w, h) = (view.gray.width, view.gray.height);
    let mut label = vec![0u32; w * h];
    let mut parent = vec![0u32];
    for y in 0..h {
        for x in 0..w {
            if !view.dark(x, y) {
                continue;
            }
            // Diagonal neighbours count, or a turned ring of thin lines would fall apart.
            let mut near = [0u32; 4];
            if x > 0 {
                near[0] = label[y * w + x - 1];
            }
            if y > 0 {
                near[1] = label[(y - 1) * w + x];
                if x > 0 {
                    near[2] = label[(y - 1) * w + x - 1];
                }
                if x + 1 < w {
                    near[3] = label[(y - 1) * w + x + 1];
                }
            }
            let mut mine = 0;
            for n in near.into_iter().filter(|&n| n != 0) {
                let n = root(&mut parent, n);
                if mine == 0 {
                    mine = n;
                } else if n != mine {
                    let (low, high) = (mine.min(n), mine.max(n));
                    parent[high as usize] = low;
                    mine = low;
                }
            }
            if mine == 0 {
                mine = parent.len() as u32;
                parent.push(mine);
            }
            label[y * w + x] = mine;
        }
    }
    let mut area = vec![0u32; parent.len()];
    let mut bounds = vec![[u32::MAX, u32::MAX, 0, 0]; parent.len()];
    let mut sum = vec![(0u64, 0u64); parent.len()];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if label[i] != 0 {
                let n = root(&mut parent, label[i]);
                label[i] = n;
                let n = n as usize;
                area[n] += 1;
                sum[n] = (sum[n].0 + x as u64, sum[n].1 + y as u64);
                let b = &mut bounds[n];
                *b = [b[0].min(x as u32), b[1].min(y as u32), b[2].max(x as u32), b[3].max(y as u32)];
            }
        }
    }
    Blobs { label, area, bounds, sum }
}

pub fn find_eyes(view: &View) -> Vec<Eye> {
    let (w, h) = (view.gray.width, view.gray.height);
    let blobs = blobs(view);
    let mut seen = std::collections::HashSet::new();
    let mut eyes = vec![];
    let mut runs: Vec<(usize, usize)> = vec![]; // start, length; light and dark in turn, light first
    for y in 0..h {
        runs.clear();
        let (mut start, mut dark) = (0, false);
        for x in 0..=w {
            if x == w || view.dark(x, y) != dark {
                runs.push((start, x - start));
                start = x;
                dark = !dark;
            }
        }
        for five in runs.windows(5).skip(1).step_by(2) {
            let total: usize = five.iter().map(|r| r.1).sum();
            let m = total as f64 / 7.0;
            let fits = five
                .iter()
                .zip([1.0, 1.0, 3.0, 1.0, 1.0])
                .all(|(r, n)| (r.1 as f64 - n * m).abs() < 0.7 * m.max(1.0) * f64::max(1.0, n / 2.0));
            if !fits {
                continue;
            }
            let label = |i: usize| blobs.label[y * w + five[i].0] as usize;
            let (ring, core) = (label(0), label(2));
            // The middle must float free inside the ring.
            if ring == core || !seen.insert((ring, core)) {
                continue;
            }
            // 9 squares inside, 24 in the ring.
            let share = blobs.area[core] as f64 / blobs.area[ring] as f64;
            if !(0.2..0.7).contains(&share) {
                continue;
            }
            let n = blobs.area[core] as f64;
            let middle = pt(blobs.sum[core].0 as f64 / n + 0.5, blobs.sum[core].1 as f64 / n + 0.5);
            let [l, t, r, b] = blobs.bounds[ring].map(|v| v as f64);
            if (middle.x - (l + r + 1.0) / 2.0).abs() > (r - l + 1.0) / 6.0
                || (middle.y - (t + b + 1.0) / 2.0).abs() > (b - t + 1.0) / 6.0
            {
                continue;
            }
            if let Some(corners) = corners(&blobs, w, ring, middle) {
                let around: f64 = (0..4).map(|i| corners[(i + 1) % 4].minus(corners[i]).length()).sum();
                eyes.push(Eye { middle, corners, module: around / 28.0 });
            }
        }
    }
    eyes
}

/// The four corners of a ring, in order around it.
fn corners(blobs: &Blobs, w: usize, ring: usize, middle: Point) -> Option<[Point; 4]> {
    let [l, t, r, b] = blobs.bounds[ring].map(|v| v as usize);
    // Only the first and last pixel of a row can be a corner. Use their outer edges.
    let mut edge = vec![];
    for y in t..=b {
        let row = &blobs.label[y * w + l..=y * w + r];
        let first = row.iter().position(|&n| n as usize == ring);
        let last = row.iter().rposition(|&n| n as usize == ring);
        if let (Some(first), Some(last)) = (first, last) {
            for yy in [y, y + 1] {
                edge.push(pt((l + first) as f64, yy as f64));
                edge.push(pt((l + last + 1) as f64, yy as f64));
            }
        }
    }
    let far = |score: &dyn Fn(Point) -> f64| edge.iter().copied().max_by(|a, b| score(*a).total_cmp(&score(*b)));
    let a = far(&|p| p.minus(middle).length())?;
    let c = far(&|p| p.minus(a).length())?;
    let across = c.minus(a);
    let b = far(&|p| across.cross(p.minus(a)))?;
    let d = far(&|p| -across.cross(p.minus(a)))?;
    let size = across.length();
    // The other two must stand well clear of the diagonal, or this is no square.
    let clear = |p: Point| across.cross(p.minus(a)).abs() / size > size * 0.2;
    (size > 0.0 && clear(b) && clear(d)).then_some([a, b, c, d])
}

pub struct Found {
    pub message: Message,
    /// Outer corners: top left, top right, bottom right, bottom left, as printed.
    pub corners: [Point; 4],
}

pub fn find_codes(view: &View) -> Vec<Found> {
    let mut eyes = find_eyes(view);
    eyes.truncate(120); // a picture full of false eyes must not take forever
    let mut threes = vec![];
    for i in 0..eyes.len() {
        for j in 0..eyes.len() {
            for k in j + 1..eyes.len() {
                if i != j && i != k {
                    if let Some(doubt) = doubt(&eyes[i], &eyes[j], &eyes[k]) {
                        threes.push((doubt, i, j, k));
                    }
                }
            }
        }
    }
    threes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used = vec![false; eyes.len()];
    let mut out = vec![];
    for (_, i, j, k) in threes {
        if used[i] || used[j] || used[k] {
            continue;
        }
        let turn = eyes[j].middle.minus(eyes[i].middle).cross(eyes[k].middle.minus(eyes[i].middle));
        let (j, k) = if turn > 0.0 { (j, k) } else { (k, j) };
        if let Some(found) = read(view, [&eyes[i], &eyes[j], &eyes[k]]) {
            (used[i], used[j], used[k]) = (true, true, true);
            out.push(found);
        }
    }
    out
}

/// How unlikely it is that `a` is the corner between `b` and `c`. None: impossible.
fn doubt(a: &Eye, b: &Eye, c: &Eye) -> Option<f64> {
    let (u, v) = (b.middle.minus(a.middle), c.middle.minus(a.middle));
    let (lu, lv) = (u.length(), v.length());
    let small = a.module.min(b.module).min(c.module);
    let large = a.module.max(b.module).max(c.module);
    let slant = (u.dot(v) / (lu * lv)).abs();
    let uneven = (lu / lv).ln().abs();
    if large > small * 3.0 || lu.min(lv) < small * 8.0 || slant > 0.75 || uneven > 1.2 {
        return None;
    }
    Some(slant + uneven + (large / small).ln())
}

fn read(view: &View, eyes: [&Eye; 3]) -> Option<Found> {
    let (u, v) = (eyes[1].middle.minus(eyes[0].middle), eyes[2].middle.minus(eyes[0].middle));
    let area = u.cross(v);
    if area.abs() < 1.0 {
        return None;
    }
    // Sort the corners of each eye into the order they have on the printed code: measured along the
    // sides of the code, each corner lies in a quarter of its own.
    let mut quads = [[pt(0.0, 0.0); 4]; 3];
    for (quad, eye) in quads.iter_mut().zip(eyes) {
        let mut sorted = eye.corners.map(|c| {
            let d = c.minus(eye.middle);
            let (a, b) = (d.cross(v) / area, u.cross(d) / area);
            (b.atan2(a), c) // top left is at -135 degrees, then clockwise
        });
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        *quad = sorted.map(|s| s.1);
    }

    // How many squares lie between two eyes? Seen at an angle the near ones are larger than the far
    // ones. Under perspective, their geometric mean gives the exact count; the plain average does not.
    let side = |q: &[Point; 4], a: usize, b: usize| q[b].minus(q[a]).length();
    let wide = quads.map(|q| (side(&q, 0, 1) + side(&q, 3, 2)) / 14.0);
    let tall = quads.map(|q| (side(&q, 0, 3) + side(&q, 1, 2)) / 14.0);
    let guess = (u.length() / (wide[0] * wide[1]).sqrt() + v.length() / (tall[0] * tall[2]).sqrt()) / 2.0 + 7.0;

    let mut candidates = vec![];
    for version in 1..=40 {
        let size = qr::size_of(version) as f64;
        if (size - guess).abs() > 4.0 + guess * 0.15 {
            continue;
        }
        let mut pairs = vec![];
        for (quad, (x, y)) in quads.iter().zip([(0.0, 0.0), (size - 7.0, 0.0), (0.0, size - 7.0)]) {
            for (corner, (dx, dy)) in quad.iter().zip([(0.0, 0.0), (7.0, 0.0), (7.0, 7.0), (0.0, 7.0)]) {
                pairs.push((pt((x + dx) / size, (y + dy) / size), *corner));
            }
        }
        let Some(p) = Perspective::fit(&pairs) else { continue };
        // The timing lines between the eyes alternate: only the right size falls into step with them.
        let timing: Vec<_> = qr::known_squares(version)
            .into_iter()
            .filter(|&(x, y, _)| (x == 6 || y == 6) && x.max(y) >= 8 && x.max(y) < qr::size_of(version) - 8)
            .collect();
        let score = agreement(view, &p, version, &timing);
        if score > 0.25 {
            candidates.push((score, version, p));
        }
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
    candidates.truncate(3);
    for (_, version, p) in candidates {
        let corners = refine(view, &p, version);
        let Some(values) = sample(view, &corners, version) else { continue };
        for sharpen in [0.0, 0.2, 0.4] {
            let grid = decide(&values, qr::size_of(version), sharpen);
            // In a mirror image, rows and columns are swapped.
            let (message, mirrored) = match qr::decode(&grid) {
                Some(m) => (Some(m), false),
                None => (qr::decode(&grid.mirrored()), true),
            };
            if let Some(mut message) = message {
                if mirrored {
                    message.notes.push("seen in a mirror".into());
                }
                return Some(Found { message, corners });
            }
        }
    }
    None
}

/// Differences in brightness count up to this much, so that a few strong pixels can't outvote many.
const FULL: f64 = 30.0;

/// How well the picture matches squares of known colour: 1 is perfect, 0 is chance.
fn agreement(view: &View, p: &Perspective, version: usize, squares: &[(usize, usize, bool)]) -> f64 {
    let size = qr::size_of(version) as f64;
    let mut sum = 0.0;
    for &(x, y, dark) in squares {
        // Points off the middle notice a shift before the middle itself lands in the wrong square.
        for (dx, dy) in [(0.5, 0.5), (0.2, 0.2), (0.8, 0.2), (0.2, 0.8), (0.8, 0.8)] {
            let spot = p.map((x as f64 + dx) / size, (y as f64 + dy) / size);
            let value = view.darkness(spot).unwrap_or(0.0).clamp(-FULL, FULL);
            sum += if dark { value } else { -value };
        }
    }
    sum / (squares.len() * 5) as f64 / FULL
}

/// Moves the four corners of the code until the known squares match best.
fn refine(view: &View, start: &Perspective, version: usize) -> [Point; 4] {
    let size = qr::size_of(version);
    let mut corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, y)| start.map(x, y));
    let module = corners[1].minus(corners[0]).length().min(corners[3].minus(corners[0]).length()) / size as f64;
    let known = qr::known_squares(version);
    let score = |corners: &[Point; 4]| {
        Perspective::from_square(corners).map_or(-1.0, |p| agreement(view, &p, version, &known))
    };

    let mut best = score(&corners);
    let mut step = module;
    while step > module * 0.03 {
        let mut better = false;
        for i in 0..4 {
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let mut moved = corners;
                moved[i] = moved[i].plus(pt(dx, dy), step);
                let value = score(&moved);
                if value > best {
                    (best, corners, better) = (value, moved, true);
                }
            }
        }
        if !better {
            step /= 2.0;
        }
    }
    corners
}

/// The darkness of every square.
fn sample(view: &View, corners: &[Point; 4], version: usize) -> Option<Vec<f64>> {
    let p = Perspective::from_square(corners)?;
    let size = qr::size_of(version);
    let mut out = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let mut sum = 0.0;
            for (dx, dy) in [(0.5, 0.5), (0.35, 0.5), (0.65, 0.5), (0.5, 0.35), (0.5, 0.65)] {
                let spot = p.map((x as f64 + dx) / size as f64, (y as f64 + dy) / size as f64);
                sum += view.darkness(spot).unwrap_or(0.0);
            }
            out.push(sum);
        }
    }
    Some(out)
}

/// Dark or light? In a blurred picture every square has taken on some of its neighbours' colour, and a
/// single light square among dark ones ends up dark. `sharpen` takes that share out again.
fn decide(values: &[f64], size: usize, sharpen: f64) -> Grid {
    let mut grid = Grid::new(size);
    // The margin around the code is light.
    let paper = values.iter().copied().fold(0.0, f64::min) / 2.0;
    let at = |x: usize, y: usize| if x < size && y < size { values[y * size + x] } else { paper };
    for y in 0..size {
        for x in 0..size {
            let around = at(x.wrapping_sub(1), y) + at(x + 1, y) + at(x, y.wrapping_sub(1)) + at(x, y + 1);
            grid.set(x, y, at(x, y) - sharpen * around > 0.0);
        }
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Gray;

    /// '#' is dark. Every sign becomes 5x5 pixels.
    fn eyes(rows: &[&str]) -> Vec<Eye> {
        let (w, h) = (rows[0].len() * 5, rows.len() * 5);
        let pixels = (0..w * h).map(|i| if rows[i / w / 5].as_bytes()[i % w / 5] == b'#' { 0 } else { 255 }).collect();
        let gray = Gray { width: w, height: h, pixels };
        find_eyes(&View { gray: &gray, limit: vec![128; w * h] })
    }

    #[test]
    fn an_eye_and_things_that_only_look_like_one() {
        let ring = ["         ", " ####### ", " #     # "];
        let one = eyes(&[
            ring[0], ring[1], ring[2], " # ### # ", " # ### # ", " # ### # ", ring[2], ring[1], ring[0],
        ]);
        assert_eq!(one.len(), 1);
        assert_eq!((one[0].middle, one[0].module), (pt(22.5, 22.5), 5.0));
        let mut corners = one[0].corners.map(|c| (c.x as i32, c.y as i32));
        corners.sort();
        assert_eq!(corners, [(5, 5), (5, 40), (40, 5), (40, 40)]);

        // Just stripes, and a dash in a ring.
        assert!(eyes(&[" # ### # "; 9]).is_empty());
        let dash = eyes(&[
            ring[0], ring[1], ring[2], ring[2], " # ### # ", ring[2], ring[2], ring[1], ring[0],
        ]);
        assert!(dash.is_empty());
    }

    #[test]
    fn pixels_that_touch_at_a_corner_belong_together() {
        let gray = Gray { width: 3, height: 2, pixels: vec![0, 255, 0, 255, 0, 255] };
        let b = blobs(&View { gray: &gray, limit: vec![128; 6] });
        assert_eq!(b.label, [1, 0, 1, 0, 1, 0]);
        assert_eq!((b.area[1], b.bounds[1], b.sum[1]), (3, [0, 0, 2, 1], (3, 1)));
    }
}
