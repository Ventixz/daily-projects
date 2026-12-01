//! The global VGA text console, and the `print!`/`println!` macros.
//!
//! Console output goes to both the screen and the serial port, so whatever
//! you see in the QEMU window also reaches the terminal (and the tests).

use core::fmt;

use kcore::spin::Mutex;
use kcore::vga::{Color, ColorCode, HEIGHT, TextBuffer, WIDTH, Writer};

use crate::cpu::{outb, without_interrupts};

/// VGA text memory, accessed with volatile reads and writes so the compiler
/// can't decide the stores are dead (nothing in the program reads them back;
/// the video hardware does).
pub struct VgaMemory {
    base: *mut u16,
}

// SAFETY: there is one VGA buffer and it is only reached through the WRITER lock.
unsafe impl Send for VgaMemory {}

impl TextBuffer for VgaMemory {
    fn write_cell(&mut self, row: usize, col: usize, cell: u16) {
        assert!(row < HEIGHT && col < WIDTH);
        unsafe { self.base.add(row * WIDTH + col).write_volatile(cell) }
    }

    fn read_cell(&self, row: usize, col: usize) -> u16 {
        assert!(row < HEIGHT && col < WIDTH);
        unsafe { self.base.add(row * WIDTH + col).read_volatile() }
    }
}

pub const DEFAULT_COLOR: ColorCode = ColorCode::new(Color::LightGreen, Color::Black);

pub static WRITER: Mutex<Writer<VgaMemory>> = Mutex::new(Writer::new(VgaMemory { base: 0xb8000 as *mut u16 }, DEFAULT_COLOR));

pub fn clear() {
    without_interrupts(|| {
        WRITER.lock().clear_screen();
        move_cursor(0);
    });
}

/// The text of the last finished line on screen (the row above the cursor).
pub fn last_line() -> [u8; WIDTH] {
    without_interrupts(|| WRITER.lock().row_bytes(HEIGHT - 2))
}

/// Moves the blinking hardware cursor (a CRT controller register pair
/// holding a cell index) to where the next character will go.
fn move_cursor(column: usize) {
    let pos = ((HEIGHT - 1) * WIDTH + column.min(WIDTH - 1)) as u16;
    unsafe {
        outb(0x3d4, 0x0f);
        outb(0x3d5, pos as u8);
        outb(0x3d4, 0x0e);
        outb(0x3d5, (pos >> 8) as u8);
    }
}

#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    use fmt::Write;
    without_interrupts(|| {
        let mut w = WRITER.lock();
        w.write_fmt(args).unwrap();
        move_cursor(w.column());
        crate::serial::SERIAL1.lock().write_fmt(args).unwrap();
    });
}

#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => ($crate::vga_buffer::_print(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! println {
    () => ($crate::print!("\n"));
    ($($arg:tt)*) => ($crate::print!("{}\n", format_args!($($arg)*)));
}

/// Writes a short string into the top-right corner without moving the cursor.
/// Scrolling will push it up and away; the heartbeat task redraws it.
pub fn write_status(args: fmt::Arguments, color: ColorCode) {
    struct Buf([u8; 32], usize);
    impl fmt::Write for Buf {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            for b in s.bytes() {
                if self.1 < self.0.len() {
                    self.0[self.1] = b;
                    self.1 += 1;
                }
            }
            Ok(())
        }
    }
    let mut buf = Buf([0; 32], 0);
    let _ = fmt::write(&mut buf, args);
    let start = WIDTH - buf.1;
    without_interrupts(|| {
        let mut w = WRITER.lock();
        for (i, &b) in buf.0[..buf.1].iter().enumerate() {
            w.buffer_mut().write_cell(0, start + i, kcore::vga::cell(b, color));
        }
    });
}
