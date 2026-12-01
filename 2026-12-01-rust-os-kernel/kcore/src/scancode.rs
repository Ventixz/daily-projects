//! PS/2 keyboard decoding, scancode set 1, US QWERTY layout.
//!
//! The keyboard controller hands the kernel one byte per interrupt. A key
//! press sends its "make" code, the release sends the same code with bit 7
//! set. Keys added after the original IBM PC keyboard (arrows, right Ctrl,
//! ...) send an `0xE0` prefix first. Pause sends a six-byte sequence starting
//! with `0xE1` and has no release.
//!
//! [`Keyboard::feed`] turns bytes into press/release events and
//! [`Keyboard::decode`] turns presses into characters, tracking Shift, Ctrl
//! and Caps Lock along the way.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A key that types a character. `letter` keys honour Caps Lock.
    Char {
        normal: char,
        shifted: char,
        letter: bool,
    },
    /// A numeric keypad key. Num Lock is not modelled: they always type.
    Keypad(char),
    Escape,
    Backspace,
    Tab,
    Enter,
    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    CapsLock,
    NumLock,
    ScrollLock,
    F(u8),
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub pressed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodedKey {
    Unicode(char),
    Raw(Key),
}

#[derive(Debug, Default)]
pub struct Keyboard {
    extended: bool,
    /// Bytes still to swallow from a Pause (`E1 ...`) sequence.
    skip: u8,
    left_shift: bool,
    right_shift: bool,
    left_ctrl: bool,
    right_ctrl: bool,
    caps_lock: bool,
}

const fn ch(normal: char, shifted: char) -> Option<Key> {
    Some(Key::Char {
        normal,
        shifted,
        letter: false,
    })
}

const fn letter(c: char) -> Option<Key> {
    Some(Key::Char {
        normal: c,
        shifted: c.to_ascii_uppercase(),
        letter: true,
    })
}

fn base_key(code: u8) -> Option<Key> {
    use Key::*;
    match code {
        0x01 => Some(Escape),
        0x02 => ch('1', '!'),
        0x03 => ch('2', '@'),
        0x04 => ch('3', '#'),
        0x05 => ch('4', '$'),
        0x06 => ch('5', '%'),
        0x07 => ch('6', '^'),
        0x08 => ch('7', '&'),
        0x09 => ch('8', '*'),
        0x0a => ch('9', '('),
        0x0b => ch('0', ')'),
        0x0c => ch('-', '_'),
        0x0d => ch('=', '+'),
        0x0e => Some(Backspace),
        0x0f => Some(Tab),
        0x10 => letter('q'),
        0x11 => letter('w'),
        0x12 => letter('e'),
        0x13 => letter('r'),
        0x14 => letter('t'),
        0x15 => letter('y'),
        0x16 => letter('u'),
        0x17 => letter('i'),
        0x18 => letter('o'),
        0x19 => letter('p'),
        0x1a => ch('[', '{'),
        0x1b => ch(']', '}'),
        0x1c => Some(Enter),
        0x1d => Some(LeftCtrl),
        0x1e => letter('a'),
        0x1f => letter('s'),
        0x20 => letter('d'),
        0x21 => letter('f'),
        0x22 => letter('g'),
        0x23 => letter('h'),
        0x24 => letter('j'),
        0x25 => letter('k'),
        0x26 => letter('l'),
        0x27 => ch(';', ':'),
        0x28 => ch('\'', '"'),
        0x29 => ch('`', '~'),
        0x2a => Some(LeftShift),
        0x2b => ch('\\', '|'),
        0x2c => letter('z'),
        0x2d => letter('x'),
        0x2e => letter('c'),
        0x2f => letter('v'),
        0x30 => letter('b'),
        0x31 => letter('n'),
        0x32 => letter('m'),
        0x33 => ch(',', '<'),
        0x34 => ch('.', '>'),
        0x35 => ch('/', '?'),
        0x36 => Some(RightShift),
        0x37 => Some(Keypad('*')),
        0x38 => Some(LeftAlt),
        0x39 => ch(' ', ' '),
        0x3a => Some(CapsLock),
        0x3b..=0x44 => Some(F(code - 0x3a)),
        0x45 => Some(NumLock),
        0x46 => Some(ScrollLock),
        0x47 => Some(Keypad('7')),
        0x48 => Some(Keypad('8')),
        0x49 => Some(Keypad('9')),
        0x4a => Some(Keypad('-')),
        0x4b => Some(Keypad('4')),
        0x4c => Some(Keypad('5')),
        0x4d => Some(Keypad('6')),
        0x4e => Some(Keypad('+')),
        0x4f => Some(Keypad('1')),
        0x50 => Some(Keypad('2')),
        0x51 => Some(Keypad('3')),
        0x52 => Some(Keypad('0')),
        0x53 => Some(Keypad('.')),
        0x57 => Some(F(11)),
        0x58 => Some(F(12)),
        _ => None,
    }
}

fn extended_key(code: u8) -> Option<Key> {
    use Key::*;
    match code {
        0x1c => Some(Enter),
        0x1d => Some(RightCtrl),
        0x35 => Some(Keypad('/')),
        0x38 => Some(RightAlt),
        0x47 => Some(Home),
        0x48 => Some(Up),
        0x49 => Some(PageUp),
        0x4b => Some(Left),
        0x4d => Some(Right),
        0x4f => Some(End),
        0x50 => Some(Down),
        0x51 => Some(PageDown),
        0x52 => Some(Insert),
        0x53 => Some(Delete),
        // E0 2A / E0 36 are "fake shifts" around Print Screen; ignore them.
        _ => None,
    }
}

impl Keyboard {
    pub const fn new() -> Self {
        Keyboard {
            extended: false,
            skip: 0,
            left_shift: false,
            right_shift: false,
            left_ctrl: false,
            right_ctrl: false,
            caps_lock: false,
        }
    }

    pub fn shift(&self) -> bool {
        self.left_shift || self.right_shift
    }

    pub fn ctrl(&self) -> bool {
        self.left_ctrl || self.right_ctrl
    }

    pub fn caps_lock(&self) -> bool {
        self.caps_lock
    }

    /// Consumes one byte from the controller. Returns an event once a whole
    /// scancode has arrived and it names a key we know.
    pub fn feed(&mut self, byte: u8) -> Option<KeyEvent> {
        if self.skip > 0 {
            self.skip -= 1;
            return None;
        }
        match byte {
            0xe0 => {
                self.extended = true;
                return None;
            }
            0xe1 => {
                self.skip = 5;
                return None;
            }
            _ => {}
        }
        let extended = core::mem::replace(&mut self.extended, false);
        let pressed = byte & 0x80 == 0;
        let code = byte & 0x7f;
        let key = if extended { extended_key(code) } else { base_key(code) }?;
        Some(KeyEvent { key, pressed })
    }

    /// Updates modifier state and, for presses of keys that produce text,
    /// returns the character.
    pub fn decode(&mut self, event: KeyEvent) -> Option<DecodedKey> {
        let KeyEvent { key, pressed } = event;
        match key {
            Key::LeftShift => self.left_shift = pressed,
            Key::RightShift => self.right_shift = pressed,
            Key::LeftCtrl => self.left_ctrl = pressed,
            Key::RightCtrl => self.right_ctrl = pressed,
            Key::CapsLock if pressed => self.caps_lock = !self.caps_lock,
            _ => {}
        }
        if !pressed {
            return None;
        }
        let decoded = match key {
            Key::Char { normal, shifted, letter } => {
                let upper = if letter { self.shift() != self.caps_lock } else { self.shift() };
                let c = if upper { shifted } else { normal };
                if self.ctrl() && letter {
                    // Ctrl+A..Z are the ASCII control codes 1..26.
                    DecodedKey::Unicode(((c as u8) & 0x1f) as char)
                } else {
                    DecodedKey::Unicode(c)
                }
            }
            Key::Keypad(c) => DecodedKey::Unicode(c),
            Key::Enter => DecodedKey::Unicode('\n'),
            Key::Backspace => DecodedKey::Unicode('\x08'),
            Key::Tab => DecodedKey::Unicode('\t'),
            Key::Escape => DecodedKey::Unicode('\x1b'),
            Key::LeftShift | Key::RightShift | Key::LeftCtrl | Key::RightCtrl | Key::CapsLock => return None,
            other => DecodedKey::Raw(other),
        };
        Some(decoded)
    }

    pub fn process_byte(&mut self, byte: u8) -> Option<DecodedKey> {
        let event = self.feed(byte)?;
        self.decode(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_bytes(bytes: &[u8]) -> (String, Vec<Key>) {
        let mut kb = Keyboard::new();
        let mut text = String::new();
        let mut raw = Vec::new();
        for &b in bytes {
            match kb.process_byte(b) {
                Some(DecodedKey::Unicode(c)) => text.push(c),
                Some(DecodedKey::Raw(k)) => raw.push(k),
                None => {}
            }
        }
        (text, raw)
    }

    #[test]
    fn plain_letters_and_release_codes() {
        // h e l l o, each followed by its release (code | 0x80)
        let (text, _) = type_bytes(&[0x23, 0xa3, 0x12, 0x92, 0x26, 0xa6, 0x26, 0xa6, 0x18, 0x98]);
        assert_eq!(text, "hello");
    }

    #[test]
    fn shift_applies_while_held() {
        // LShift down, 1, a, LShift up, a
        let (text, _) = type_bytes(&[0x2a, 0x02, 0x1e, 0xaa, 0x1e]);
        assert_eq!(text, "!Aa");
    }

    #[test]
    fn caps_lock_toggles_letters_only_and_shift_inverts_it() {
        // Caps on, a, 1, Shift+a, Caps off, a
        let (text, _) = type_bytes(&[0x3a, 0xba, 0x1e, 0x02, 0x36, 0x1e, 0xb6, 0x3a, 0xba, 0x1e]);
        assert_eq!(text, "A1aa");
    }

    #[test]
    fn extended_prefix_selects_the_second_table() {
        let (text, raw) = type_bytes(&[0xe0, 0x48, 0xe0, 0xc8, 0xe0, 0x4b, 0xe0, 0x1c]);
        assert_eq!(raw, vec![Key::Up, Key::Left]);
        assert_eq!(text, "\n", "keypad Enter types a newline");
    }

    #[test]
    fn prefix_only_applies_to_the_next_byte() {
        // E0 48 is Up; a bare 48 afterwards is keypad 8.
        let (text, raw) = type_bytes(&[0xe0, 0x48, 0x48]);
        assert_eq!(raw, vec![Key::Up]);
        assert_eq!(text, "8");
    }

    #[test]
    fn ctrl_letter_gives_control_code() {
        let (text, _) = type_bytes(&[0x1d, 0x2e, 0x9d, 0x2e]);
        assert_eq!(text, "\x03c");
        let (text, _) = type_bytes(&[0xe0, 0x1d, 0x2e]);
        assert_eq!(text, "\x03", "right Ctrl works too");
    }

    #[test]
    fn pause_sequence_is_swallowed() {
        let (text, raw) = type_bytes(&[0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5, 0x1e]);
        assert_eq!(text, "a");
        assert!(raw.is_empty());
    }

    #[test]
    fn function_keys_and_unknown_codes() {
        let (text, raw) = type_bytes(&[0x3b, 0x44, 0x57, 0x58, 0x59, 0x7f]);
        assert_eq!(raw, vec![Key::F(1), Key::F(10), Key::F(11), Key::F(12)]);
        assert!(text.is_empty());
    }

    #[test]
    fn every_printable_ascii_character_is_reachable() {
        let mut found = std::collections::HashSet::new();
        for shift in [false, true] {
            for code in 0..0x58u8 {
                let mut kb = Keyboard::new();
                if shift {
                    kb.process_byte(0x2a);
                }
                if let Some(DecodedKey::Unicode(c)) = kb.process_byte(code) {
                    found.insert(c);
                }
            }
        }
        for c in ' '..='~' {
            assert!(found.contains(&c), "cannot type {c:?}");
        }
    }
}
