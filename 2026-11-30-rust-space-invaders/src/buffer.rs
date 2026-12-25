//! The software framebuffer and 1-bit sprites (tutorial Part 2).

/// A 1-bit image: a pixel is either drawn in the sprite's colour or left alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub w: usize,
    pub h: usize,
    px: Vec<bool>,
}

impl Sprite {
    /// Builds a sprite from ASCII rows, where `#` is a lit pixel and anything else is empty.
    pub fn from_rows(rows: &[&str]) -> Sprite {
        assert!(!rows.is_empty(), "sprite needs at least one row");
        let w = rows[0].len();
        let mut px = Vec::with_capacity(w * rows.len());
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row.len(), w, "sprite row {i} has width {} (expected {w})", row.len());
            px.extend(row.bytes().map(|b| b == b'#'));
        }
        Sprite { w, h: rows.len(), px }
    }

    pub fn get(&self, x: usize, y: usize) -> bool {
        x < self.w && y < self.h && self.px[y * self.w + x]
    }
}

/// An RGB framebuffer, colours packed as 0xRRGGBB. (0, 0) is the top-left corner.
#[derive(Clone, Debug)]
pub struct Buffer {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Buffer {
    pub fn new(w: usize, h: usize) -> Buffer {
        Buffer { w, h, px: vec![0; w * h] }
    }

    pub fn clear(&mut self, color: u32) {
        self.px.fill(color);
    }

    /// Sets one pixel; coordinates outside the buffer are ignored.
    pub fn set(&mut self, x: i32, y: i32, color: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = color;
        }
    }

    pub fn get(&self, x: usize, y: usize) -> u32 {
        self.px[y * self.w + x]
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: usize, h: usize, color: u32) {
        for dy in 0..h as i32 {
            for dx in 0..w as i32 {
                self.set(x + dx, y + dy, color);
            }
        }
    }

    /// Draws a sprite with its top-left corner at (x, y). Parts off-screen are clipped.
    pub fn draw_sprite(&mut self, s: &Sprite, x: i32, y: i32, color: u32) {
        for sy in 0..s.h {
            for sx in 0..s.w {
                if s.get(sx, sy) {
                    self.set(x + sx as i32, y + sy as i32, color);
                }
            }
        }
    }
}

/// Pixel-perfect collision: true when a lit pixel of `a` at (ax, ay) lands on a lit
/// pixel of `b` at (bx, by). The bounding-box test runs first and rejects most pairs.
pub fn overlap(a: &Sprite, ax: i32, ay: i32, b: &Sprite, bx: i32, by: i32) -> bool {
    let left = ax.max(bx);
    let right = (ax + a.w as i32).min(bx + b.w as i32);
    let top = ay.max(by);
    let bottom = (ay + a.h as i32).min(by + b.h as i32);
    if left >= right || top >= bottom {
        return false;
    }
    for y in top..bottom {
        for x in left..right {
            if a.get((x - ax) as usize, (y - ay) as usize) && b.get((x - bx) as usize, (y - by) as usize) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rows() {
        let s = Sprite::from_rows(&["#.", ".#", "##"]);
        assert_eq!((s.w, s.h), (2, 3));
        assert!(s.get(0, 0) && !s.get(1, 0) && s.get(1, 1) && s.get(0, 2));
        assert!(!s.get(5, 5), "out of range reads are empty");
    }

    #[test]
    #[should_panic(expected = "sprite row 1")]
    fn rejects_ragged_rows() {
        Sprite::from_rows(&["##", "#"]);
    }

    #[test]
    fn draw_clips_at_every_edge() {
        let mut b = Buffer::new(4, 4);
        let s = Sprite::from_rows(&["###", "###", "###"]);
        b.draw_sprite(&s, -2, -2, 1); // only the bottom-right pixel of the sprite lands
        b.draw_sprite(&s, 3, 3, 2); // only the top-left pixel lands
        b.draw_sprite(&s, 100, -100, 3); // fully off-screen: nothing, and no panic
        let lit: Vec<_> = b.px.iter().enumerate().filter(|(_, &c)| c != 0).map(|(i, &c)| (i, c)).collect();
        assert_eq!(lit, vec![(0, 1), (15, 2)]);
    }

    #[test]
    fn transparent_pixels_do_not_overwrite() {
        let mut b = Buffer::new(2, 1);
        b.clear(9);
        b.draw_sprite(&Sprite::from_rows(&["#."]), 0, 0, 5);
        assert_eq!(b.px, vec![5, 9]);
    }

    #[test]
    fn overlap_needs_lit_pixels_not_just_boxes() {
        let ring = Sprite::from_rows(&["###", "#.#", "###"]);
        let dot = Sprite::from_rows(&["#"]);
        assert!(!overlap(&ring, 0, 0, &dot, 1, 1), "dot sits in the ring's hole");
        assert!(overlap(&ring, 0, 0, &dot, 2, 1));
        assert!(!overlap(&ring, 0, 0, &dot, 3, 1), "boxes touch edge-to-edge only");
        assert!(overlap(&dot, 2, 1, &ring, 0, 0), "symmetric");
    }
}
