//! Points, and the perspective mapping between a flat grid and its picture.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

impl Point {
    pub fn minus(self, o: Point) -> Point {
        pt(self.x - o.x, self.y - o.y)
    }
    pub fn plus(self, o: Point, times: f64) -> Point {
        pt(self.x + o.x * times, self.y + o.y * times)
    }
    /// Positive if `o` is clockwise from `self` on the screen, where y points down.
    pub fn cross(self, o: Point) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn dot(self, o: Point) -> f64 {
        self.x * o.x + self.y * o.y
    }
    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }
}

/// Maps the plane as a camera does: straight lines stay straight, parallels may meet.
#[derive(Clone, Debug)]
pub struct Perspective([f64; 8]);

impl Perspective {
    /// The best fit for pairs of (flat, picture) points. Needs four or more.
    pub fn fit(pairs: &[(Point, Point)]) -> Option<Perspective> {
        // Least squares: each pair gives two linear equations for the eight numbers.
        let mut m = [[0f64; 9]; 8];
        for (from, to) in pairs {
            let rows = [
                [from.x, from.y, 1.0, 0.0, 0.0, 0.0, -from.x * to.x, -from.y * to.x, to.x],
                [0.0, 0.0, 0.0, from.x, from.y, 1.0, -from.x * to.y, -from.y * to.y, to.y],
            ];
            for row in rows {
                for i in 0..8 {
                    for k in 0..9 {
                        m[i][k] += row[i] * row[k];
                    }
                }
            }
        }
        // Gauss-Jordan.
        for c in 0..8 {
            let best = (c..8).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs())).unwrap();
            m.swap(c, best);
            if m[c][c].abs() < 1e-12 {
                return None;
            }
            for r in 0..8 {
                if r != c {
                    let factor = m[r][c] / m[c][c];
                    for k in c..9 {
                        m[r][k] -= factor * m[c][k];
                    }
                }
            }
        }
        let mut out = [0.0; 8];
        for i in 0..8 {
            out[i] = m[i][8] / m[i][i];
        }
        out.iter().all(|v| v.is_finite()).then_some(Perspective(out))
    }

    /// Maps the unit square's corners (0,0), (1,0), (1,1), (0,1) to `corners`.
    pub fn from_square(corners: &[Point; 4]) -> Option<Perspective> {
        let [a, b, c, d] = *corners;
        let (p, q) = (b.minus(c), d.minus(c));
        let s = a.minus(b).plus(c, 1.0).minus(d);
        let det = p.cross(q);
        if det.abs() < 1e-9 {
            return None;
        }
        let (g, h) = (s.cross(q) / det, p.cross(s) / det);
        Some(Perspective([
            b.x - a.x + g * b.x,
            d.x - a.x + h * d.x,
            a.x,
            b.y - a.y + g * b.y,
            d.y - a.y + h * d.y,
            a.y,
            g,
            h,
        ]))
    }

    pub fn map(&self, x: f64, y: f64) -> Point {
        let m = &self.0;
        let w = m[6] * x + m[7] * y + 1.0;
        pt((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w)
    }
}

/// Is `p` inside the convex shape?
pub fn inside(shape: &[Point; 4], p: Point) -> bool {
    let sides = (0..4).map(|i| shape[(i + 1) % 4].minus(shape[i]).cross(p.minus(shape[i])));
    let (mut left, mut right) = (false, false);
    for s in sides {
        left |= s < 0.0;
        right |= s > 0.0;
    }
    !(left && right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_to_build_a_mapping_agree() {
        let flat = [pt(0.0, 0.0), pt(1.0, 0.0), pt(1.0, 1.0), pt(0.0, 1.0)];
        let seen = [pt(10.0, 12.0), pt(95.0, 20.0), pt(80.0, 90.0), pt(5.0, 70.0)];
        let exact = Perspective::from_square(&seen).unwrap();
        let pairs: Vec<_> = flat.into_iter().zip(seen).collect();
        let fitted = Perspective::fit(&pairs).unwrap();
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.3, 0.8), (1.4, -0.2)] {
            let (a, b) = (exact.map(x, y), fitted.map(x, y));
            assert!(a.minus(b).length() < 1e-6, "{a:?} {b:?}");
        }
        for (f, s) in pairs {
            assert!(exact.map(f.x, f.y).minus(s).length() < 1e-9);
        }
    }

    #[test]
    fn inside_works_for_both_directions() {
        let mut shape = [pt(0.0, 0.0), pt(4.0, 0.0), pt(4.0, 4.0), pt(0.0, 4.0)];
        for _ in 0..2 {
            assert!(inside(&shape, pt(1.0, 3.0)));
            assert!(!inside(&shape, pt(5.0, 3.0)));
            shape.reverse();
        }
    }
}
