//! A picture together with a threshold for every pixel: what counts as dark *here*.

use crate::geometry::Point;
use crate::image::Gray;

pub struct View<'a> {
    pub gray: &'a Gray,
    pub limit: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub enum Threshold {
    /// The average of the surroundings. Sees faint codes, but also finds "dark" specks on blank paper.
    Mean,
    /// Sauvola's rule: the average, lowered where the surroundings are nearly uniform. Blank paper stays blank.
    Sauvola,
}

impl View<'_> {
    /// `reach`: how far, in pixels, the surroundings go in each direction.
    pub fn new(gray: &Gray, reach: usize, kind: Threshold) -> View<'_> {
        let (w, h) = (gray.width, gray.height);
        // Running sums over whole columns make every window equally cheap, whatever its size.
        let mut sums = vec![0u64; w];
        let mut squares = vec![0u64; w];
        let add = |sums: &mut [u64], squares: &mut [u64], y: usize, plus: bool| {
            for (x, &p) in gray.pixels[y * w..(y + 1) * w].iter().enumerate() {
                let p = p as u64;
                if plus {
                    sums[x] += p;
                    squares[x] += p * p;
                } else {
                    sums[x] -= p;
                    squares[x] -= p * p;
                }
            }
        };
        for y in 0..reach.min(h) {
            add(&mut sums, &mut squares, y, true);
        }
        let mut limit = vec![0u8; w * h];
        for y in 0..h {
            if y + reach < h {
                add(&mut sums, &mut squares, y + reach, true);
            }
            if y > reach {
                add(&mut sums, &mut squares, y - reach - 1, false);
            }
            let rows = (y + reach).min(h - 1) - y.saturating_sub(reach) + 1;
            let mut sum: u64 = sums[..reach.min(w)].iter().sum();
            let mut square: u64 = squares[..reach.min(w)].iter().sum();
            for x in 0..w {
                if x + reach < w {
                    sum += sums[x + reach];
                    square += squares[x + reach];
                }
                if x > reach {
                    sum -= sums[x - reach - 1];
                    square -= squares[x - reach - 1];
                }
                let n = (rows * ((x + reach).min(w - 1) - x.saturating_sub(reach) + 1)) as f32;
                let mean = sum as f32 / n;
                let value = match kind {
                    Threshold::Mean => mean - 2.0,
                    Threshold::Sauvola => {
                        let spread = (square as f32 / n - mean * mean).max(0.0).sqrt();
                        mean * (1.0 + 0.2 * (spread / 128.0 - 1.0))
                    }
                };
                limit[y * w + x] = value.clamp(0.0, 255.0) as u8;
            }
        }
        View { gray, limit }
    }

    pub fn dark(&self, x: usize, y: usize) -> bool {
        let i = y * self.gray.width + x;
        self.gray.pixels[i] < self.limit[i]
    }

    /// How dark a spot between the pixels is: above 0 is dark. None outside the picture.
    pub fn darkness(&self, p: Point) -> Option<f64> {
        let (w, h) = (self.gray.width, self.gray.height);
        // The middle of pixel 0 is at 0.5.
        let (x, y) = (p.x - 0.5, p.y - 0.5);
        if !(x > -1.0 && y > -1.0 && x < w as f64 && y < h as f64) {
            return None;
        }
        let (x, y) = (x.clamp(0.0, (w - 1) as f64), y.clamp(0.0, (h - 1) as f64));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let at = |x: usize, y: usize| {
            let i = y * w + x;
            self.limit[i] as f64 - self.gray.pixels[i] as f64
        };
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        Some(top * (1.0 - fy) + bottom * fy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::pt;

    #[test]
    fn the_window_sums_are_right_at_every_edge() {
        let (w, h, reach) = (23, 17, 4);
        let pixels: Vec<u8> = (0..w * h).map(|i| (i * i * 31 % 251) as u8).collect();
        let gray = Gray { width: w, height: h, pixels };
        for kind in [Threshold::Mean, Threshold::Sauvola] {
            let view = View::new(&gray, reach, kind);
            for y in 0..h {
                for x in 0..w {
                    let mut near = vec![];
                    for yy in y.saturating_sub(reach)..=(y + reach).min(h - 1) {
                        for xx in x.saturating_sub(reach)..=(x + reach).min(w - 1) {
                            near.push(gray.at(xx, yy) as f32);
                        }
                    }
                    let n = near.len() as f32;
                    let mean = near.iter().sum::<f32>() / n;
                    let spread = (near.iter().map(|p| (p - mean).powi(2)).sum::<f32>() / n).sqrt();
                    let want = match kind {
                        Threshold::Mean => mean - 2.0,
                        Threshold::Sauvola => mean * (1.0 + 0.2 * (spread / 128.0 - 1.0)),
                    };
                    assert!((view.limit[y * w + x] as f32 - want).abs() <= 1.1, "{x},{y}");
                }
            }
        }
    }

    #[test]
    fn darkness_is_measured_at_pixel_middles() {
        let gray = Gray { width: 2, height: 1, pixels: vec![0, 100] };
        let view = View { gray: &gray, limit: vec![50, 50] };
        assert_eq!(view.darkness(pt(0.5, 0.5)), Some(50.0));
        assert_eq!(view.darkness(pt(1.0, 0.5)), Some(0.0));
        assert_eq!(view.darkness(pt(1.5, 0.5)), Some(-50.0));
        assert_eq!(view.darkness(pt(3.0, 0.5)), None);
        assert_eq!(view.darkness(pt(f64::NAN, 0.5)), None);
    }
}
