//! The keyboard table: from the codes of a PC keyboard to keys.
//!
//! The kernel hands every code of the keyboard on as it came (KEY, section
//! 7): scan code set 1, where a key that goes down sends its code and the
//! same key going up sends the code plus 0x80. The layout is the US one
//! (section 13.2).
//!
//! What the table does not know, because nothing needs it:
//! - Keys that do nothing here: Tab, F1 to F12 (the kernel acts on F12 by
//!   itself, section 7.1), left and right.
//! - Ctrl and Alt are not followed. G with Ctrl held is still G.
//! - Num Lock is not followed: the number block always gives digits and
//!   signs, never arrows.

/// A key that went down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable ASCII character, after Shift and Caps Lock.
    Char(u8),
    Enter,
    Esc,
    Backspace,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

impl Key {
    /// Where the arrows and their like move to from line `at`, if `last` is
    /// the last one and `page` of them are on the screen.
    pub fn moves(self, at: usize, last: usize, page: usize) -> usize {
        let to = match self {
            Key::Up => at.saturating_sub(1),
            Key::Down => at + 1,
            Key::PageUp => at.saturating_sub(page),
            Key::PageDown => at + page,
            Key::Home => 0,
            Key::End => last,
            _ => at,
        };
        to.min(last)
    }
}

// The codes 0x00 to 0x39 without and with Shift. 0 = no character there
// (Tab 0x0f, Ctrl 0x1d, the Shift keys 0x2a and 0x36, Alt 0x38).
const PLAIN: &[u8; 0x3A] =
    b"\0\x1b1234567890-=\x08\0qwertyuiop[]\n\0asdfghjkl;'`\0\\zxcvbnm,./\0*\0 ";
const SHIFT: &[u8; 0x3A] =
    b"\0\x1b!@#$%^&*()_+\x08\0QWERTYUIOP{}\n\0ASDFGHJKL:\"~\0|ZXCVBNM<>?\0*\0 ";

/// What the keyboard has sent so far and still matters for the next code.
#[derive(Default)]
pub struct Keyboard {
    shift: u8,       // bit 0 = the left Shift key is down, bit 1 = the right one
    caps: bool,      // Caps Lock is on
    caps_down: bool, // its key is down; a key that is held sends its code again and again
    extended: bool,  // the code before was 0xE0
    skip: u8,        // codes still to drop after 0xE1 (the Pause key)
}

impl Keyboard {
    /// Takes the next code. Gives a key if one went down.
    pub fn code(&mut self, code: u8) -> Option<Key> {
        if self.skip > 0 {
            self.skip -= 1;
            return None;
        }
        let extended = core::mem::take(&mut self.extended);
        match code {
            0xE0 => self.extended = true,
            0xE1 => self.skip = 2,
            _ if extended => return extended_key(code),
            0x2A => self.shift |= 1,
            0x36 => self.shift |= 2,
            0xAA => self.shift &= !1,
            0xB6 => self.shift &= !2,
            0x3A => {
                self.caps ^= !self.caps_down;
                self.caps_down = true;
            }
            0xBA => self.caps_down = false,
            // The number block. The arrows beside it send 0xE0 first, so its
            // keys can always be numbers, whatever Num Lock says.
            0x47..=0x53 => return Some(Key::Char(b"789-456+1230."[usize::from(code - 0x47)])),
            _ => return self.character(code),
        }
        None
    }

    /// The character keys, and the three keys that old tables keep among them.
    fn character(&self, code: u8) -> Option<Key> {
        let code = usize::from(code);
        let plain = *PLAIN.get(code)?;
        // Caps Lock turns letters round and nothing else.
        let shifted = (self.shift != 0) != (self.caps && plain.is_ascii_lowercase());
        match if shifted { SHIFT[code] } else { plain } {
            0 => None,
            0x1B => Some(Key::Esc),
            0x08 => Some(Key::Backspace),
            b'\n' => Some(Key::Enter),
            character => Some(Key::Char(character)),
        }
    }
}

/// The keys whose code follows 0xE0. A keyboard also sends 0xE0 0x2A and
/// 0xE0 0x36 around some of them; these are not Shift keys and give nothing.
fn extended_key(code: u8) -> Option<Key> {
    Some(match code {
        0x1C => Key::Enter,
        0x35 => Key::Char(b'/'),
        0x47 => Key::Home,
        0x48 => Key::Up,
        0x49 => Key::PageUp,
        0x4F => Key::End,
        0x50 => Key::Down,
        0x51 => Key::PageDown,
        _ => return None,
    })
}
