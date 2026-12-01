//! The first serial port (COM1), a 16550-compatible UART at I/O port 0x3F8.
//!
//! QEMU connects it to whatever `-serial` says; the runner uses stdio, which
//! is how tests read the kernel's output.

use core::fmt;

use kcore::spin::Mutex;

use crate::cpu::{inb, outb, without_interrupts};

const COM1: u16 = 0x3f8;

pub struct SerialPort {
    base: u16,
}

impl SerialPort {
    pub const fn new(base: u16) -> Self {
        SerialPort { base }
    }

    pub fn init(&mut self) {
        let b = self.base;
        unsafe {
            outb(b + 1, 0x00); // no UART interrupts
            outb(b + 3, 0x80); // DLAB on: next two registers set the baud divisor
            outb(b, 0x03); //     115200 / 3 = 38400 baud
            outb(b + 1, 0x00);
            outb(b + 3, 0x03); // DLAB off; 8 data bits, no parity, 1 stop bit
            outb(b + 2, 0xc7); // enable and clear FIFOs, 14-byte threshold
            outb(b + 4, 0x03); // DTR + RTS
        }
    }

    pub fn write_byte(&mut self, byte: u8) {
        unsafe {
            // Wait until the transmit holding register is empty.
            while inb(self.base + 5) & 0x20 == 0 {
                core::hint::spin_loop();
            }
            outb(self.base, byte);
        }
    }
}

impl fmt::Write for SerialPort {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            self.write_byte(b);
        }
        Ok(())
    }
}

pub static SERIAL1: Mutex<SerialPort> = Mutex::new(SerialPort::new(COM1));

pub fn init() {
    SERIAL1.lock().init();
}

#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    use fmt::Write;
    without_interrupts(|| SERIAL1.lock().write_fmt(args).unwrap());
}

/// Prints to the serial port only.
#[macro_export]
macro_rules! serial_print {
    ($($arg:tt)*) => ($crate::serial::_print(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! serial_println {
    () => ($crate::serial_print!("\n"));
    ($($arg:tt)*) => ($crate::serial_print!("{}\n", format_args!($($arg)*)));
}
