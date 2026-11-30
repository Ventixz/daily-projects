//! Showing the framebuffer in a terminal and reading the keyboard, std only.
//!
//! * Output: each character cell shows two vertical pixels using the upper half
//!   block `▀` (foreground = top pixel, background = bottom pixel) with 24-bit colour.
//! * Input: the terminal is put in non-canonical, no-echo mode (`stty` on Unix,
//!   `SetConsoleMode` on Windows), and a thread turns raw bytes (including
//!   arrow-key escape sequences) into `Key`s.
//! * Terminals report key presses, never releases, so `Held` treats a key as held
//!   for a short window after each press (long enough to bridge the auto-repeat delay).

use crate::buffer::Buffer;
use std::fmt::Write as _;
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Fire,
    Pause,
    Restart,
    Quit,
}

/// Turns a byte stream into keys. Handles `ESC [ C` / `ESC [ D` (and `ESC O x`) arrows.
#[derive(Default)]
pub struct KeyParser {
    state: u8, // 0 = normal, 1 = after ESC, 2 = after ESC [ or ESC O
}

impl KeyParser {
    pub fn feed(&mut self, b: u8) -> Option<Key> {
        match (self.state, b) {
            (0, 0x1b) => {
                self.state = 1;
                None
            }
            (1, b'[') | (1, b'O') => {
                self.state = 2;
                None
            }
            (2, b'C') => {
                self.state = 0;
                Some(Key::Right)
            }
            (2, b'D') => {
                self.state = 0;
                Some(Key::Left)
            }
            (2, b'A') | (2, b'B') => {
                self.state = 0;
                None
            }
            (2, b'0'..=b'9') | (2, b';') => None, // parameters of a longer sequence
            (1, _) | (2, _) => {
                // Unknown sequence: drop it and treat this byte normally.
                self.state = 0;
                self.feed(b)
            }
            (_, b) => match b {
                b'a' | b'A' | b'h' => Some(Key::Left),
                b'd' | b'D' | b'l' => Some(Key::Right),
                b' ' | b'w' | b'W' | b'k' => Some(Key::Fire),
                b'p' | b'P' => Some(Key::Pause),
                b'r' | b'R' => Some(Key::Restart),
                b'q' | b'Q' | 3 => Some(Key::Quit), // 3 = Ctrl-C (we turn off ISIG)
                _ => None,
            },
        }
    }
}

/// "Is this key held?" from press events alone, using millisecond timestamps.
pub struct Held {
    last: [Option<u64>; 3],
    until: [u64; 3],
    /// Window after the first press: must outlast the keyboard's auto-repeat delay.
    pub first_ms: u64,
    /// Window after a repeat: auto-repeat arrives every ~30 ms, so a little slack.
    pub repeat_ms: u64,
}

impl Default for Held {
    fn default() -> Self {
        Held { last: [None; 3], until: [0; 3], first_ms: 520, repeat_ms: 90 }
    }
}

impl Held {
    fn slot(k: Key) -> Option<usize> {
        match k {
            Key::Left => Some(0),
            Key::Right => Some(1),
            Key::Fire => Some(2),
            _ => None,
        }
    }

    pub fn press(&mut self, k: Key, now_ms: u64) {
        let Some(i) = Self::slot(k) else { return };
        let repeat = matches!(self.last[i], Some(t) if now_ms.saturating_sub(t) < self.first_ms + 50);
        self.until[i] = now_ms + if repeat { self.repeat_ms } else { self.first_ms };
        self.last[i] = Some(now_ms);
        // Pressing one direction cancels the other, so turning around is instant.
        if k == Key::Left {
            self.until[1] = 0;
        } else if k == Key::Right {
            self.until[0] = 0;
        }
    }

    pub fn is_held(&self, k: Key, now_ms: u64) -> bool {
        Self::slot(k).is_some_and(|i| now_ms < self.until[i])
    }
}

/// Picks every `scale`-th block of pixels, keeping any lit pixel so 1-px shots survive.
fn sample(buf: &Buffer, x: usize, y: usize, scale: usize) -> u32 {
    if y * scale >= buf.h {
        return 0;
    }
    let mut c = 0;
    for dy in 0..scale {
        for dx in 0..scale {
            let (px, py) = (x * scale + dx, y * scale + dy);
            if px < buf.w && py < buf.h {
                let v = buf.get(px, py);
                if v != 0 {
                    c = v;
                }
            }
        }
    }
    c
}

/// Renders the whole frame as one string, starting with "cursor home".
/// Colour escape codes are only emitted when the colour changes.
pub fn frame_to_ansi(buf: &Buffer, scale: usize) -> String {
    let scale = scale.max(1);
    let cols = buf.w.div_ceil(scale);
    let rows = buf.h.div_ceil(scale).div_ceil(2);
    let mut out = String::with_capacity(cols * rows * 4);
    out.push_str("\x1b[H");
    for row in 0..rows {
        let (mut fg, mut bg): (Option<u32>, Option<u32>) = (None, None);
        for col in 0..cols {
            let top = sample(buf, col, row * 2, scale);
            let bot = sample(buf, col, row * 2 + 1, scale);
            if bg != Some(bot) {
                let _ = write!(out, "\x1b[48;2;{};{};{}m", bot >> 16, (bot >> 8) & 0xff, bot & 0xff);
                bg = Some(bot);
            }
            if top == bot {
                out.push(' ');
                continue;
            }
            if fg != Some(top) {
                let _ = write!(out, "\x1b[38;2;{};{};{}m", top >> 16, (top >> 8) & 0xff, top & 0xff);
                fg = Some(top);
            }
            out.push('▀');
        }
        out.push_str("\x1b[0m\r\n");
    }
    out
}

/// The smallest downscale factor at which the game fits in a `rows` x `cols` terminal.
pub fn fit_scale(buf_w: usize, buf_h: usize, rows: usize, cols: usize) -> Option<usize> {
    (1..=4).find(|&s| buf_w.div_ceil(s) <= cols && buf_h.div_ceil(s).div_ceil(2) < rows)
}

pub use platform::{size, RawTerminal};

/// Linux / macOS / WSL: drive the terminal with `stty` on the controlling tty.
#[cfg(unix)]
mod platform {
    use std::io;
    use std::process::{Command, Stdio};

    fn stty(args: &[&str]) -> io::Result<String> {
        let tty = std::fs::File::open("/dev/tty")?;
        let out = Command::new("stty").args(args).stdin(tty).stderr(Stdio::inherit()).output()?;
        if !out.status.success() {
            return Err(io::Error::other(format!("stty {args:?} failed")));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// Terminal size in (rows, cols), via `stty size`.
    pub fn size() -> Option<(usize, usize)> {
        let s = stty(&["size"]).ok()?;
        let mut it = s.split_whitespace().map(|v| v.parse::<usize>().ok());
        Some((it.next()??, it.next()??))
    }

    /// Puts the terminal into game mode; restores everything when dropped (even on panic).
    pub struct RawTerminal {
        saved: String,
    }

    impl RawTerminal {
        pub fn enter() -> io::Result<RawTerminal> {
            let saved = stty(&["-g"])?;
            // No line buffering, no echo, and Ctrl-C/Ctrl-S arrive as bytes instead of signals.
            stty(&["-icanon", "-echo", "-isig", "-ixon", "min", "1", "time", "0"])?;
            print!("\x1b[?1049h\x1b[?25l\x1b[2J");
            Ok(RawTerminal { saved })
        }
    }

    impl Drop for RawTerminal {
        fn drop(&mut self) {
            print!("\x1b[0m\x1b[?25h\x1b[?1049l");
            let _ = io::Write::flush(&mut io::stdout());
            let _ = stty(&[&self.saved]);
        }
    }
}

/// Windows 10+ console: the same escape codes work once virtual-terminal mode is switched on.
/// The few kernel32 calls needed are declared by hand so the project stays dependency-free.
#[cfg(windows)]
mod platform {
    use std::io;
    use std::os::raw::c_void;

    type Handle = *mut c_void;
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const ENABLE_PROCESSED_INPUT: u32 = 0x0001;
    const ENABLE_LINE_INPUT: u32 = 0x0002;
    const ENABLE_ECHO_INPUT: u32 = 0x0004;
    const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;
    const ENABLE_PROCESSED_OUTPUT: u32 = 0x0001;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    #[repr(C)]
    #[derive(Default)]
    struct Coord {
        x: i16,
        y: i16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct SmallRect {
        left: i16,
        top: i16,
        right: i16,
        bottom: i16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct ScreenBufferInfo {
        size: Coord,
        cursor: Coord,
        attributes: u16,
        window: SmallRect,
        max_window: Coord,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(h: Handle, mode: u32) -> i32;
        fn GetConsoleScreenBufferInfo(h: Handle, info: *mut ScreenBufferInfo) -> i32;
    }

    fn mode(h: Handle) -> io::Result<u32> {
        let mut m = 0;
        // SAFETY: `m` is a valid out-pointer; an invalid handle just makes the call fail.
        if unsafe { GetConsoleMode(h, &mut m) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(m)
    }

    fn set_mode(h: Handle, m: u32) -> io::Result<()> {
        // SAFETY: plain FFI call on a console handle.
        if unsafe { SetConsoleMode(h, m) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Console window size in (rows, cols).
    pub fn size() -> Option<(usize, usize)> {
        let mut info = ScreenBufferInfo::default();
        // SAFETY: `info` is a valid, correctly laid out out-pointer.
        let ok = unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) };
        if ok == 0 {
            return None;
        }
        let w = &info.window;
        Some(((w.bottom - w.top + 1) as usize, (w.right - w.left + 1) as usize))
    }

    pub struct RawTerminal {
        input: Handle,
        output: Handle,
        saved_in: u32,
        saved_out: u32,
    }

    impl RawTerminal {
        pub fn enter() -> io::Result<RawTerminal> {
            // SAFETY: GetStdHandle has no preconditions.
            let (input, output) = unsafe { (GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE)) };
            let saved_in = mode(input)?;
            let saved_out = mode(output)?;
            // Key presses arrive one by one, unechoed, with arrows as ESC [ C / ESC [ D and
            // Ctrl-C as byte 3, exactly like the Unix path, so `KeyParser` works unchanged.
            let new_in =
                (saved_in & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_PROCESSED_INPUT)) | ENABLE_VIRTUAL_TERMINAL_INPUT;
            set_mode(input, new_in)?;
            if let Err(e) = set_mode(output, saved_out | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING) {
                let _ = set_mode(input, saved_in);
                return Err(e);
            }
            print!("\x1b[?1049h\x1b[?25l\x1b[2J");
            Ok(RawTerminal { input, output, saved_in, saved_out })
        }
    }

    impl Drop for RawTerminal {
        fn drop(&mut self) {
            print!("\x1b[0m\x1b[?25h\x1b[?1049l");
            let _ = io::Write::flush(&mut io::stdout());
            let _ = set_mode(self.input, self.saved_in);
            let _ = set_mode(self.output, self.saved_out);
        }
    }
}

/// Reads stdin on a background thread and sends parsed keys down a channel.
pub fn spawn_key_reader() -> std::sync::mpsc::Receiver<Key> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut parser = KeyParser::default();
        let mut stdin = io::stdin().lock();
        let mut byte = [0u8; 1];
        while let Ok(1) = stdin.read(&mut byte) {
            if let Some(k) = parser.feed(byte[0]) {
                if tx.send(k).is_err() {
                    break;
                }
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(bytes: &[u8]) -> Vec<Key> {
        let mut p = KeyParser::default();
        bytes.iter().filter_map(|&b| p.feed(b)).collect()
    }

    #[test]
    fn parses_letters_and_arrow_sequences() {
        assert_eq!(parse(b"a d q"), vec![Key::Left, Key::Fire, Key::Right, Key::Fire, Key::Quit]);
        assert_eq!(parse(b"\x1b[D\x1b[C\x1bOD"), vec![Key::Left, Key::Right, Key::Left]);
        assert_eq!(parse(b"\x1b[A\x1b[1;5C"), vec![Key::Right], "up ignored; ctrl-right still right");
        assert_eq!(parse(b"\x1bq"), vec![Key::Quit], "lone ESC then a key");
        assert_eq!(parse(&[3]), vec![Key::Quit]);
    }

    #[test]
    fn held_bridges_the_repeat_delay_then_releases_quickly() {
        let mut h = Held::default();
        h.press(Key::Left, 1000);
        assert!(h.is_held(Key::Left, 1400), "still held during the ~500 ms repeat delay");
        h.press(Key::Left, 1500); // auto-repeat begins
        h.press(Key::Left, 1530);
        assert!(h.is_held(Key::Left, 1600));
        assert!(!h.is_held(Key::Left, 1700), "released ~90 ms after the last repeat");
        assert!(!h.is_held(Key::Pause, 1000));
    }

    #[test]
    fn opposite_direction_cancels() {
        let mut h = Held::default();
        h.press(Key::Left, 0);
        h.press(Key::Right, 10);
        assert!(!h.is_held(Key::Left, 20) && h.is_held(Key::Right, 20));
    }

    #[test]
    fn ansi_frame_shape_and_colours() {
        let mut b = Buffer::new(4, 4);
        b.set(0, 0, 0xFF0000); // top half of cell (0,0) red
        b.set(3, 3, 0x00FF00); // bottom half of cell (3,1) green
        let s = frame_to_ansi(&b, 1);
        assert!(s.starts_with("\x1b[H"));
        assert_eq!(s.matches("\r\n").count(), 2, "4 pixel rows -> 2 text rows");
        assert_eq!(s.matches('▀').count(), 2);
        assert!(s.contains("\x1b[38;2;255;0;0m▀"));
        assert!(s.contains("\x1b[48;2;0;255;0m"));
        assert_eq!(s.matches("\x1b[48;2;0;0;0m").count(), 2, "bg sent once per row, then only when it changes");
    }

    #[test]
    fn downscale_keeps_thin_lines() {
        let mut b = Buffer::new(4, 4);
        b.set(1, 1, 7); // would vanish under naive top-left sampling
        assert_eq!(sample(&b, 0, 0, 2), 7);
        let s = frame_to_ansi(&b, 2);
        assert_eq!(s.matches("\r\n").count(), 1);
    }

    #[test]
    fn picks_the_largest_view_that_fits() {
        assert_eq!(fit_scale(224, 256, 140, 230), Some(1));
        assert_eq!(fit_scale(224, 256, 70, 120), Some(2));
        assert_eq!(fit_scale(224, 256, 50, 80), Some(3));
        assert_eq!(fit_scale(224, 256, 10, 10), None);
    }
}
