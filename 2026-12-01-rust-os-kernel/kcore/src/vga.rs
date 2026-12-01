//! VGA text mode: an 80x25 grid of 16-bit cells at physical address 0xb8000.
//!
//! Each cell is an ASCII byte (code page 437, really) plus an attribute byte
//! that holds the foreground colour in the low nibble and the background in
//! the high nibble. [`Writer`] is a tiny terminal on top of that grid: it
//! always writes to the bottom row and scrolls everything up on newline.
//!
//! The grid itself is behind the [`TextBuffer`] trait. The kernel implements
//! it with volatile reads and writes to real video memory; the tests below use
//! an array.

use core::fmt;

pub const WIDTH: usize = 80;
pub const HEIGHT: usize = 25;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Color {
    Black = 0,
    Blue = 1,
    Green = 2,
    Cyan = 3,
    Red = 4,
    Magenta = 5,
    Brown = 6,
    LightGray = 7,
    DarkGray = 8,
    LightBlue = 9,
    LightGreen = 10,
    LightCyan = 11,
    LightRed = 12,
    Pink = 13,
    Yellow = 14,
    White = 15,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorCode(u8);

impl ColorCode {
    pub const fn new(foreground: Color, background: Color) -> ColorCode {
        ColorCode(((background as u8) << 4) | foreground as u8)
    }

    pub const fn byte(self) -> u8 {
        self.0
    }
}

/// Packs a character byte and its colour into one cell.
pub const fn cell(ascii: u8, color: ColorCode) -> u16 {
    ((color.0 as u16) << 8) | ascii as u16
}

/// Code page 437 has no glyph for most of Unicode; this is the "■" it does have.
pub const UNPRINTABLE: u8 = 0xfe;

pub trait TextBuffer {
    fn write_cell(&mut self, row: usize, col: usize, cell: u16);
    fn read_cell(&self, row: usize, col: usize) -> u16;
}

pub struct Writer<B: TextBuffer> {
    column: usize,
    color: ColorCode,
    buffer: B,
}

impl<B: TextBuffer> Writer<B> {
    pub const fn new(buffer: B, color: ColorCode) -> Self {
        Writer { column: 0, color, buffer }
    }

    pub fn buffer(&self) -> &B {
        &self.buffer
    }

    /// Direct access to the grid, for drawing outside the scrolling text.
    pub fn buffer_mut(&mut self) -> &mut B {
        &mut self.buffer
    }

    pub fn color(&self) -> ColorCode {
        self.color
    }

    pub fn set_color(&mut self, color: ColorCode) {
        self.color = color;
    }

    pub fn column(&self) -> usize {
        self.column
    }

    pub fn write_byte(&mut self, byte: u8) {
        match byte {
            b'\n' => self.new_line(),
            // Backspace: step back and blank the cell, but never past the
            // start of the line (the previous line has already scrolled).
            0x08 => {
                if self.column > 0 {
                    self.column -= 1;
                    self.buffer.write_cell(HEIGHT - 1, self.column, cell(b' ', self.color));
                }
            }
            byte => {
                if self.column >= WIDTH {
                    self.new_line();
                }
                self.buffer.write_cell(HEIGHT - 1, self.column, cell(byte, self.color));
                self.column += 1;
            }
        }
    }

    /// Writes a string. Printable ASCII, newline and backspace go through as
    /// they are; anything else becomes one [`UNPRINTABLE`] per character.
    pub fn write_string(&mut self, s: &str) {
        for ch in s.chars() {
            match ch {
                ' '..='~' | '\n' | '\x08' => self.write_byte(ch as u8),
                _ => self.write_byte(UNPRINTABLE),
            }
        }
    }

    pub fn clear_screen(&mut self) {
        for row in 0..HEIGHT {
            self.clear_row(row);
        }
        self.column = 0;
    }

    /// The text of one row, without colours, for tests and diagnostics.
    pub fn row_bytes(&self, row: usize) -> [u8; WIDTH] {
        let mut out = [0u8; WIDTH];
        for (col, b) in out.iter_mut().enumerate() {
            *b = self.buffer.read_cell(row, col) as u8;
        }
        out
    }

    fn new_line(&mut self) {
        for row in 1..HEIGHT {
            for col in 0..WIDTH {
                let c = self.buffer.read_cell(row, col);
                self.buffer.write_cell(row - 1, col, c);
            }
        }
        self.clear_row(HEIGHT - 1);
        self.column = 0;
    }

    fn clear_row(&mut self, row: usize) {
        for col in 0..WIDTH {
            self.buffer.write_cell(row, col, cell(b' ', self.color));
        }
    }
}

impl<B: TextBuffer> fmt::Write for Writer<B> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.write_string(s);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write;

    struct Grid([[u16; WIDTH]; HEIGHT]);
    impl TextBuffer for Grid {
        fn write_cell(&mut self, row: usize, col: usize, cell: u16) {
            self.0[row][col] = cell;
        }
        fn read_cell(&self, row: usize, col: usize) -> u16 {
            self.0[row][col]
        }
    }

    fn writer() -> Writer<Grid> {
        let mut w = Writer::new(Grid([[0; WIDTH]; HEIGHT]), ColorCode::new(Color::Yellow, Color::Black));
        w.clear_screen();
        w
    }

    fn text(w: &Writer<Grid>, row: usize) -> String {
        String::from_utf8(w.row_bytes(row).to_vec()).unwrap().trim_end().to_string()
    }

    #[test]
    fn colour_code_packs_background_high() {
        let c = ColorCode::new(Color::Yellow, Color::Blue);
        assert_eq!(c.byte(), 0x1e);
        assert_eq!(cell(b'A', c), 0x1e41);
    }

    #[test]
    fn writes_go_to_the_bottom_row_and_newline_scrolls() {
        let mut w = writer();
        write!(w, "first\nsecond").unwrap();
        assert_eq!(text(&w, HEIGHT - 2), "first");
        assert_eq!(text(&w, HEIGHT - 1), "second");
        assert_eq!(w.buffer().read_cell(HEIGHT - 1, 0), cell(b's', w.color()));
    }

    #[test]
    fn long_lines_wrap() {
        let mut w = writer();
        let line: String = std::iter::repeat_n('x', WIDTH + 3).collect();
        w.write_string(&line);
        assert_eq!(text(&w, HEIGHT - 2).len(), WIDTH);
        assert_eq!(text(&w, HEIGHT - 1), "xxx");
    }

    #[test]
    fn many_lines_scroll_old_text_off_the_top() {
        let mut w = writer();
        for i in 0..200 {
            writeln!(w, "line {i}").unwrap();
        }
        assert_eq!(text(&w, HEIGHT - 2), "line 199");
        assert_eq!(text(&w, 0), format!("line {}", 200 - (HEIGHT - 1)));
    }

    #[test]
    fn non_ascii_becomes_one_block_per_character() {
        let mut w = writer();
        w.write_string("é→x");
        assert_eq!(&w.row_bytes(HEIGHT - 1)[..3], &[UNPRINTABLE, UNPRINTABLE, b'x']);
        assert_eq!(w.column(), 3);
    }

    #[test]
    fn backspace_erases_but_stops_at_line_start() {
        let mut w = writer();
        w.write_string("ab\x08\x08\x08c");
        assert_eq!(text(&w, HEIGHT - 1), "c");
    }

    #[test]
    fn colour_change_applies_to_later_text_only() {
        let mut w = writer();
        w.write_string("a");
        let red = ColorCode::new(Color::Red, Color::Black);
        w.set_color(red);
        w.write_string("b");
        assert_eq!(
            w.buffer().read_cell(HEIGHT - 1, 0) >> 8,
            ColorCode::new(Color::Yellow, Color::Black).byte() as u16
        );
        assert_eq!(w.buffer().read_cell(HEIGHT - 1, 1) >> 8, red.byte() as u16);
    }
}
